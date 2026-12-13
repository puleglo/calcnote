use super::{Env, Matrix, NODIM, Value, strings};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

mod extended;

pub(super) fn resolve_data_path(env: &Env, raw: &str) -> PathBuf {
    let path = Path::new(raw);
    if path.is_absolute() {
        return path.to_owned();
    }
    if let Some(base) = env.effective_base_dir() {
        return base.join(path);
    }
    std::env::current_dir().map_or_else(|_| path.to_owned(), |base| base.join(path))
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
        Value::Mat(m) if !m.is_complex() && m.cols > 0 && m.rows > 0 => (m.data.as_slice(), m.cols),
        Value::Num(x, _) => (std::slice::from_ref(x), 1),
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
    matches!(name, "READCSV" | "READPRN" | "READFILE" | "READ_IMAGE" | "READEXCEL" | "READBMP" | "READRGB" | "READBIN")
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
