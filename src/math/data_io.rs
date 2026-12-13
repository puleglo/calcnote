use super::{Env, Matrix, NODIM, Value, strings};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

mod extended;

pub(super) fn resolve_data_path(env: &Env, raw: &str) -> PathBuf {
    let normalized = raw.replace('\\', "/");
    let path = Path::new(&normalized);
    let absolute = if path.is_absolute() { path.to_owned() } else {
        env.effective_base_dir().map(Path::to_owned)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default()).join(path)
    };
    if absolute.exists() { return absolute; }
    let mut resolved = PathBuf::new();
    for component in absolute.components() {
        let candidate = resolved.join(component.as_os_str());
        if candidate.exists() { resolved = candidate; continue; }
        let matched = fs::read_dir(&resolved).ok().and_then(|entries| {
            entries.filter_map(Result::ok).find(|entry|
                entry.file_name().to_string_lossy().eq_ignore_ascii_case(&component.as_os_str().to_string_lossy()))
                .map(|entry| entry.path())
        });
        resolved = matched.unwrap_or(candidate);
    }
    resolved
}

#[derive(Clone, Copy)]
enum TableFormat {
    Csv,
    Whitespace,
    Delimited,
}

fn csv_delimiter(line: &str) -> Option<char> {
    let mut quoted = false;
    let mut commas = 0;
    let mut semicolons = 0;
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => commas += 1,
            ';' if !quoted => semicolons += 1,
            _ => {}
        }
    }
    if commas == 0 && semicolons == 0 { None } else if commas >= semicolons { Some(',') } else { Some(';') }
}

fn number(cell: &str) -> Result<f64, String> {
    let cell = cell.trim();
    let cell = cell.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(cell);
    cell.trim().parse().map_err(|_| format!("expected a number, got {cell:?}"))
}

fn parse_row(line: &str, delimiter: Option<char>) -> Result<Vec<f64>, String> {
    let Some(delimiter) = delimiter else {
        return line.split_whitespace().map(number).collect();
    };
    let mut reader = csv::ReaderBuilder::new().has_headers(false).flexible(true)
        .delimiter(delimiter as u8).from_reader(line.as_bytes());
    reader.records().next().ok_or("empty record")?.map_err(|e| e.to_string())?
        .iter().map(number).collect()
}

fn read_table(path: &Path, format: TableFormat, rows: Option<usize>, cols: Option<usize>) -> Result<Value, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut lines = text.trim_start_matches('\u{feff}').lines().enumerate()
        .filter(|&(_, line)| !line.trim().is_empty()).peekable();
    let Some((_, first)) = lines.peek().copied() else {
        return Err("table is empty".into());
    };
    let detect_delimiter = || {
        csv_delimiter(first).or_else(|| {
            if first.trim().parse::<f64>().is_err() {
                lines.clone().nth(1).and_then(|(_, line)| csv_delimiter(line))
            } else {
                None
            }
        })
    };
    let delimiter = match format {
        TableFormat::Whitespace => None,
        TableFormat::Csv => Some(detect_delimiter().unwrap_or(',')),
        TableFormat::Delimited => detect_delimiter(),
    };
    let mut width = None;
    let mut header_allowed = !matches!(format, TableFormat::Whitespace);
    let mut data = Vec::new();
    let records: Vec<(usize, Result<Vec<f64>, String>)> = if let Some(delimiter) = delimiter {
        csv::ReaderBuilder::new().has_headers(false).flexible(true)
            .delimiter(delimiter as u8).from_reader(text.trim_start_matches('\u{feff}').as_bytes())
            .records().enumerate().map(|(i, row)| (i, row.map_err(|e| e.to_string())
                .and_then(|row| row.iter().map(number).collect()))).collect()
    } else {
        lines.map(|(i, line)| (i, parse_row(line, None))).collect()
    };
    for (index, row) in records {
        let row = match row {
            Ok(row) => row,
            Err(_) if header_allowed => {
                // Skip at most one nonnumeric header, even after leading blank lines.
                header_allowed = false;
                continue;
            }
            Err(error) => return Err(format!("line {}: {error}", index + 1)),
        };
        header_allowed = false;
        let actual = *width.get_or_insert(row.len());
        if actual != row.len() {
            return Err(format!("line {}: expected {actual} columns, got {}", index + 1, row.len()));
        }
        let selected = cols.unwrap_or(actual);
        if selected > actual || selected == 0 {
            return Err(format!("requested {selected} columns, table has {actual}"));
        }
        data.extend_from_slice(&row[..selected]);
        if rows.is_some_and(|limit| data.len() / selected == limit) {
            break;
        }
    }
    let width = cols.or(width).ok_or("table contains no numeric rows")?;
    if data.is_empty() || width == 0 {
        return Err("table contains no numeric rows".into());
    }
    let read = data.len() / width;
    if rows.is_some_and(|rows| rows > read) {
        return Err(format!("requested {} rows, table has {read}", rows.unwrap()));
    }
    Ok(Value::Mat(Matrix::real(read, width, data, NODIM)))
}

fn write_table(path: &Path, value: &Value, sep: char, append: bool) -> Result<(), String> {
    let (data, cols) = match value {
        Value::Mat(m) if !m.is_complex() && m.cols > 0 && m.rows > 0 => (m.real_data(), m.cols),
        Value::Num(x, _) => (vec![*x], 1),
        _ => return Err("expected a nonempty real numeric table".into()),
    };
    let mut writer = csv::WriterBuilder::new().delimiter(sep as u8).from_writer(Vec::new());
    for row in data.chunks(cols) {
        writer.write_record(row.iter().map(f64::to_string)).map_err(|e| e.to_string())?;
    }
    let text = String::from_utf8(writer.into_inner().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let result = if append { append_table(path, text) } else { replace_table(path, text.as_bytes()) };
    result.map_err(|e| e.to_string())
}

pub(crate) fn replace_table(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    // Keep the staging file on the same filesystem for atomic replacement.
    let target = if path.is_symlink() { path.canonicalize()? } else { path.to_owned() };
    let (temp, mut file) = loop {
        let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let name = format!(".calcnote-data-{}-{sequence}.tmp", std::process::id());
        let temp = target.with_file_name(name);
        match OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(file) => break (temp, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };
    let written = file.write_all(bytes);
    drop(file);
    let result = written.and_then(|()| fs::rename(&temp, target));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn append_table(path: &Path, mut text: String) -> io::Result<()> {
    let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)?;
    file.lock()?;
    let original_len = file.seek(SeekFrom::End(0))?;
    if original_len > 0 {
        file.seek(SeekFrom::End(-1))?;
        let mut last = [0];
        file.read_exact(&mut last)?;
        if last[0] != b'\n' {
            text.insert(0, '\n');
        }
    }
    if let Err(error) = file.write_all(text.as_bytes()) {
        file.set_len(original_len)?;
        return Err(error);
    }
    Ok(())
}

fn read_image(path: &Path) -> Result<Value, String> {
    let image = image::ImageReader::open(path).map_err(|e| e.to_string())?
        .with_guessed_format().map_err(|e| e.to_string())?
        .decode().map_err(|e| e.to_string())?.to_luma8();
    let (width, height) = image.dimensions();
    let data = image.into_raw().into_iter().map(f64::from).collect();
    Ok(Value::Mat(Matrix::real(height as usize, width as usize, data, NODIM)))
}

pub(super) fn is_read(name: &str) -> bool {
    matches!(name, "READWAV" | "READCSV" | "READPRN" | "READFILE" | "READ_IMAGE" | "READEXCEL" | "READBMP" | "READRGB" | "READBIN")
}

pub(super) fn is_write(name: &str) -> bool {
    matches!(name, "WRITECSV" | "WRITEPRN" | "APPENDPRN" | "WRITEBMP" | "WRITERGB" | "WRITEBIN")
}

pub(super) fn call(name: &str, args: &[Value], env: &Env) -> Result<Value, String> {
    if env.file_writes_disabled && is_write(name) {
        return Err(format!("{name} is disabled during automatic refresh. Recalculate explicitly to write files."));
    }
    let [path, args @ ..] = args else {
        return Err(format!("{name} expects a file path"));
    };
    let path = resolve_data_path(env, strings::as_str(path)?);
    if let Some(result) = extended::call(name, &path, args) {
        return result.map_err(|error| format!("{name} {}: {error}", path.display()));
    }
    let read_count = |value: &Value, label| {
        let n = strings::unsigned(value, label)?;
        if n == 0 { Err(format!("{label} must be positive")) } else { Ok(n) }
    };
    let result = match (name, args) {
        ("READCSV", []) => read_table(&path, TableFormat::Csv, None, None),
        ("READCSV", [rows]) => read_table(&path, TableFormat::Csv, Some(read_count(rows, "row count")?), None),
        ("READCSV", [rows, cols]) => read_table(
            &path, TableFormat::Csv, Some(read_count(rows, "row count")?), Some(read_count(cols, "column count")?),
        ),
        ("READPRN", []) => read_table(&path, TableFormat::Whitespace, None, None),
        ("READFILE", [format]) => {
            let format = match strings::as_str(format)?.trim().to_ascii_lowercase().as_str() {
                "csv" => TableFormat::Csv,
                "prn" | "fixed" => TableFormat::Whitespace,
                "delimited" => TableFormat::Delimited,
                _ => return Err("READFILE expects csv, prn, delimited or fixed".into()),
            };
            read_table(&path, format, None, None)
        }
        ("WRITECSV" | "WRITEPRN" | "APPENDPRN", [table]) => {
            let sep = if name == "WRITECSV" { ',' } else { '\t' };
            write_table(&path, table, sep, name == "APPENDPRN").map(|()| table.clone())
        }
        ("READ_IMAGE", []) => read_image(&path),
        ("READWAV", []) => read_wav(&path),
        _ => return Err(format!("invalid number of arguments for {name}")),
    };
    result.map_err(|error| format!("{name} {}: {error}", path.display()))
}

#[cfg(test)]
mod csv_tests {
    use super::*;

    #[test]
    fn quoted_multiline_header_and_numeric_fields() {
        let path = std::env::temp_dir().join(format!("calcnote-csv-{}.csv", std::process::id()));
        fs::write(&path, "\"heading, with \"\"quotes\"\"\nand newline\",other\r\n\"1\",2\r\n3,\"4\"\r\n").unwrap();
        let value = read_table(&path, TableFormat::Csv, None, None).unwrap();
        assert_eq!(value.to_vec(), vec![1.0, 2.0, 3.0, 4.0]);
        write_table(&path, &value, ',', false).unwrap();
        assert_eq!(read_table(&path, TableFormat::Csv, None, None).unwrap().to_vec(), value.to_vec());
        fs::remove_file(path).unwrap();
    }
}

// RIFF/WAVE PCM and IEEE float samples, frames in rows and channels in columns.
fn read_wav(path: &Path) -> Result<Value, String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let u16le = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]);
    let u32le = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("expected a RIFF/WAVE file".into());
    }
    let end = (u32le(&bytes[4..8]) as usize).checked_add(8).ok_or("invalid WAV length")?;
    if end > bytes.len() || end < 12 { return Err("truncated WAV file".into()); }
    let mut offset = 12;
    let (mut format, mut data) = (None, None);
    while offset < end {
        if end - offset < 8 { return Err("truncated WAV chunk".into()); }
        let size = u32le(&bytes[offset + 4..offset + 8]) as usize;
        let start = offset + 8;
        let stop = start.checked_add(size).filter(|&n| n <= end).ok_or("truncated WAV chunk")?;
        match &bytes[offset..offset + 4] {
            b"fmt " => {
                if size < 16 { return Err("invalid WAV format".into()); }
                format = Some((u16le(&bytes[start..]), u16le(&bytes[start+2..]) as usize,
                    u16le(&bytes[start+12..]) as usize, u16le(&bytes[start+14..]) as usize));
            }
            b"data" => data = Some(&bytes[start..stop]),
            _ => {}
        }
        offset = stop.checked_add(size % 2).ok_or("invalid WAV length")?;
    }
    let (encoding, channels, align, bits) = format.ok_or("missing WAV format")?;
    let data = data.ok_or("missing WAV samples")?;
    if channels == 0 || !matches!((encoding, bits), (1, 8 | 16 | 24 | 32) | (3, 32 | 64))
        || align != channels.checked_mul(bits / 8).ok_or("invalid WAV channels")? {
        return Err("unsupported WAV sample format".into());
    }
    if data.len() % align != 0 { return Err("incomplete WAV frame".into()); }
    let samples = data.len() / (bits / 8);
    if samples > 16_000_000 { return Err("WAV exceeds maximum sample count".into()); }
    let values = data.chunks_exact(bits / 8).map(|b| match (encoding, bits) {
        (1, 8) => (b[0] as f64 - 128.0) / 128.0,
        (1, 16) => i16::from_le_bytes(b.try_into().unwrap()) as f64 / 32768.0,
        (1, 24) => ((i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f64) / 8388608.0,
        (1, 32) => i32::from_le_bytes(b.try_into().unwrap()) as f64 / 2147483648.0,
        (3, 32) => f32::from_le_bytes(b.try_into().unwrap()) as f64,
        (3, 64) => f64::from_le_bytes(b.try_into().unwrap()),
        _ => unreachable!(),
    }).collect::<Vec<_>>();
    if values.iter().any(|v| !v.is_finite()) { return Err("nonfinite WAV sample".into()); }
    Ok(Value::Mat(Matrix::real(data.len() / align, channels, values, NODIM)))
}

#[cfg(test)]
mod p1_tests {
    use super::*;

    #[test]
    fn relative_readers_and_pnm_formats() {
        let dir = std::env::temp_dir().join(format!("calcnote-p1-{}", std::process::id()));
        fs::create_dir_all(dir.join("Pixels")).unwrap();
        let mut env = Env::standard();
        env.base_dir = Some(dir.clone());
        let fixtures: &[(&str, &[u8])] = &[
            ("a.pgm", b"P2\n# comment\n2 1\n255\n0 255\n"),
            ("b.pgm", b"P5\n2 1\n255\n\x00\xff"),
            ("a.ppm", b"P3\n2 1\n255\n0 0 0 255 255 255\n"),
            ("b.ppm", b"P6\n2 1\n255\n\x00\x00\x00\xff\xff\xff"),
            ("a.pbm", b"P1\n2 1\n1 0\n"),
            ("b.pbm", b"P4\n2 1\n\x80"),
        ];
        for (file, bytes) in fixtures {
            fs::write(dir.join("Pixels").join(file), bytes).unwrap();
            for reader in ["READ_IMAGE", "READBMP", "READRGB"] {
                let value = call(reader, &[Value::Str(format!("pixels\\{file}"))], &env).unwrap();
                assert_eq!(&value.to_vec()[..2], &[0., 255.], "{reader} {file}");
            }
        }
        fs::write(dir.join("Table.PRN"), "1 2\n3 4\n").unwrap();
        assert_eq!(call("READPRN", &[Value::Str("table.prn".into())], &env).unwrap().to_vec(), vec![1.,2.,3.,4.]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn wav_pcm_stereo_and_truncation() {
        let path = std::env::temp_dir().join(format!("calcnote-p1-{}.wav", std::process::id()));
        let mut bytes = b"RIFF".to_vec();
        bytes.extend(44u32.to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(2u16.to_le_bytes());
        bytes.extend(8000u32.to_le_bytes());
        bytes.extend(32000u32.to_le_bytes());
        bytes.extend(4u16.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(8u32.to_le_bytes());
        for sample in [-32768i16, 0, 16384, 32767] { bytes.extend(sample.to_le_bytes()); }
        fs::write(&path, &bytes).unwrap();
        let mut env = Env::standard();
        env.base_dir = path.parent().map(Path::to_owned);
        let value = call("READWAV", &[Value::Str(path.file_name().unwrap().to_string_lossy().into())], &env).unwrap();
        let Value::Mat(m) = value else { panic!() };
        assert_eq!((m.rows, m.cols), (2, 2));
        assert_eq!(m.real_data(), vec![-1., 0., 0.5, 32767. / 32768.]);
        bytes.pop();
        fs::write(&path, bytes).unwrap();
        assert!(read_wav(&path).is_err());
        fs::remove_file(path).unwrap();
    }
}
