use super::*;
use crate::xmcd::{XmlElem, parse_xml};
use image::{DynamicImage, ImageFormat, RgbImage};
use std::collections::BTreeMap;
use std::io::Cursor;

const MAX_CELLS: usize = 250_000;
const MAX_IMAGE_SAMPLES: usize = 16_000_000;
const MAX_XML: u64 = 32 * 1024 * 1024;

pub(super) fn call(name: &str, path: &Path, args: &[Value]) -> Option<Result<Value, String>> {
    if !matches!(
        name,
        "READEXCEL" | "READBMP" | "WRITEBMP" | "READRGB" | "WRITERGB" | "READBIN" | "WRITEBIN"
    ) {
        return None;
    }
    Some((|| match (name, args) {
        ("READEXCEL", []) => excel(path, None),
        ("READEXCEL", [selector]) => excel(path, Some(strings::as_str(selector)?)),
        ("READBMP" | "READRGB", []) => read_pixels(path, name == "READRGB"),
        ("WRITEBMP" | "WRITERGB", [m]) => write_pixels(path, m, name == "WRITERGB"),
        ("READBIN", [kind, optional @ ..]) if optional.len() <= 4 => {
            read_binary(path, Format::parse(kind)?, optional)
        }
        ("WRITEBIN", [kind, endian, m]) => {
            write_binary(path, Format::parse(kind)?, byte_order(endian)?, m)
        }
        _ => Err(format!("invalid arguments for {name}")),
    })())
}

fn io_err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn xml<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
) -> Result<Option<XmlElem>, String> {
    let member = match zip.by_name(name) {
        Ok(member) => member,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    if member.size() > MAX_XML {
        return Err(format!("Excel part {name} exceeds 32 MiB"));
    }
    let mut text = String::new();
    member
        .take(MAX_XML + 1)
        .read_to_string(&mut text)
        .map_err(io_err)?;
    if text.len() as u64 > MAX_XML {
        return Err(format!("Excel part {name} exceeds 32 MiB"));
    }
    parse_xml(text.trim_start_matches('\u{feff}'))
        .map(Some)
        .map_err(|e| format!("{name}: {e}"))
}

fn a1(s: &str) -> Option<(usize, usize)> {
    let s = s.trim().trim_start_matches('$');
    let i = s.find(|c: char| !c.is_ascii_alphabetic())?;
    if i == 0 {
        return None;
    }
    let cols = s.as_bytes()[..i].iter().try_fold(0usize, |x, &c| {
        x.checked_mul(26)?
            .checked_add((c.to_ascii_uppercase() - b'A' + 1) as usize)
    })?;
    let rows = s[i..].trim_start_matches('$').parse::<usize>().ok()?;
    (rows > 0 && rows <= 1_048_576 && cols > 0 && cols <= 16_384).then_some((rows - 1, cols - 1))
}

type Position = (usize, usize);
type Range = (Position, Position);

fn range(s: &str) -> Option<Range> {
    let (a, b) = s.split_once(':').unwrap_or((s, s));
    let (a, b) = (a1(a)?, a1(b)?);
    (a.0 <= b.0 && a.1 <= b.1).then_some((a, b))
}

fn target_path(target: &str) -> Result<String, String> {
    let combined = if target.starts_with('/') {
        target.trim_start_matches('/').to_string()
    } else {
        format!("xl/{target}")
    };
    let mut parts = Vec::new();
    for piece in combined.split('/') {
        match piece {
            "" | "." => {}
            ".." => {
                parts.pop().ok_or("invalid worksheet relationship target")?;
            }
            _ => parts.push(piece),
        }
    }
    let path = parts.join("/");
    if path.starts_with("xl/") && !path.contains(['\\', ':']) {
        Ok(path)
    } else {
        Err("invalid worksheet relationship target".into())
    }
}

#[derive(Clone)]
enum Cell {
    Number(f64),
    Text(String),
}
impl Cell {
    fn number(&self) -> f64 {
        match self {
            Self::Number(x) => *x,
            Self::Text(t) => t.trim().parse().unwrap_or(0.0),
        }
    }
}

fn rich_text(e: &XmlElem) -> String {
    e.elems()
        .filter_map(|part| match part.name.as_str() {
            "t" => Some(part.text_content()),
            "r" => part.child("t").map(XmlElem::text_content),
            _ => None,
        })
        .collect()
}

fn excel(path: &Path, selector: Option<&str>) -> Result<Value, String> {
    let mut book = zip::ZipArchive::new(fs::File::open(path).map_err(io_err)?).map_err(io_err)?;
    let workbook = xml(&mut book, "xl/workbook.xml")?.ok_or("Excel workbook.xml is missing")?;
    let relations = xml(&mut book, "xl/_rels/workbook.xml.rels")?
        .ok_or("Excel workbook relationships are missing")?;
    let sheets = workbook
        .child("sheets")
        .ok_or("Excel workbook has no sheets")?;
    let sheet_by_name = |name: &str| {
        sheets.elems().find(|e| {
            e.name == "sheet" && e.attr("name").is_some_and(|s| s.eq_ignore_ascii_case(name))
        })
    };
    let (named, area) = match selector.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) if s.contains('!') => {
            let (name, range_text) = s.rsplit_once('!').unwrap();
            let name = name.trim().trim_matches('\'').replace("''", "'");
            (
                Some(name),
                Some(range(range_text).ok_or("invalid Excel A1 range")?),
            )
        }
        Some(s) if sheet_by_name(s).is_some() => (Some(s.to_string()), None),
        Some(s) if range(s).is_some() => (None, range(s)),
        Some(s) if s.contains(':') => return Err("invalid Excel A1 range".into()),
        Some(s) => (Some(s.into()), None),
        None => (None, None),
    };
    let sheet = if let Some(name) = &named {
        sheet_by_name(name).ok_or_else(|| format!("Excel sheet {name:?} was not found"))?
    } else {
        sheets
            .elems()
            .find(|e| e.name == "sheet")
            .ok_or("Excel workbook has no sheets")?
    };
    let id = sheet
        .attr("id")
        .ok_or("Excel sheet is missing its relationship id")?;
    let relation = relations
        .elems()
        .find(|r| r.attr("Id") == Some(id))
        .ok_or("Excel worksheet relationship is missing")?;
    if relation
        .attr("TargetMode")
        .is_some_and(|v| v.eq_ignore_ascii_case("external"))
    {
        return Err("external Excel worksheet relationships are unsupported".into());
    }
    let target = target_path(
        relation
            .attr("Target")
            .ok_or("missing Excel worksheet target")?,
    )?;
    let sheet = xml(&mut book, &target)?.ok_or("Excel worksheet part is missing")?;
    let shared = xml(&mut book, "xl/sharedStrings.xml")?
        .map(|e| {
            e.elems()
                .filter(|x| x.name == "si")
                .map(rich_text)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let mut cells = BTreeMap::new();
    if let Some(content) = sheet.child("sheetData") {
        let mut next_row = 0;
        for row in content.elems().filter(|r| r.name == "row") {
            let r = row
                .attr("r")
                .and_then(|s| s.parse::<usize>().ok())
                .and_then(|k| k.checked_sub(1))
                .unwrap_or(next_row);
            next_row = r.saturating_add(1);
            let mut next_col = 0;
            for cell in row.elems().filter(|c| c.name == "c") {
                let (r, c) = match cell.attr("r") {
                    Some(s) => a1(s).ok_or("invalid Excel cell reference")?,
                    None => (r, next_col),
                };
                next_col = c.saturating_add(1);
                if area.is_some_and(|(lo, hi)| r < lo.0 || r > hi.0 || c < lo.1 || c > hi.1) {
                    continue;
                }
                let stored = cell.child("v").map(XmlElem::text_content);
                let value = match cell.attr("t").unwrap_or("n") {
                    "s" => {
                        let key = stored
                            .as_deref()
                            .and_then(|s| s.trim().parse::<usize>().ok())
                            .ok_or("invalid Excel shared string index")?;
                        Cell::Text(
                            shared
                                .get(key)
                                .ok_or("Excel shared string index is out of bounds")?
                                .clone(),
                        )
                    }
                    "inlineStr" => Cell::Text(cell.child("is").map(rich_text).unwrap_or_default()),
                    "str" | "e" | "d" => Cell::Text(stored.unwrap_or_default()),
                    "b" => Cell::Number(
                        if stored
                            .as_deref()
                            .is_some_and(|s| matches!(s.trim(), "1" | "true"))
                        {
                            1.0
                        } else {
                            0.0
                        },
                    ),
                    _ => {
                        let Some(s) = stored else {
                            continue;
                        };
                        if s.trim().is_empty() {
                            continue;
                        }
                        Cell::Number(s.trim().parse().map_err(|_| {
                            format!(
                                "invalid numeric Excel cell at row {}, column {}",
                                r + 1,
                                c + 1
                            )
                        })?)
                    }
                };
                cells.insert((r, c), value);
                if cells.len() > MAX_CELLS {
                    return Err("Excel data exceeds 250,000 cells".into());
                }
            }
        }
    }
    let (mut lo, hi) = area.unwrap_or_else(|| {
        let r0 = cells.keys().map(|p| p.0).min().unwrap_or(0);
        let c0 = cells.keys().map(|p| p.1).min().unwrap_or(0);
        let r1 = cells.keys().map(|p| p.0).max().unwrap_or(0);
        let c1 = cells.keys().map(|p| p.1).max().unwrap_or(0);
        ((r0, c0), (r1, c1))
    });
    if area.is_none() && hi.0 > lo.0 {
        let row = cells.range((lo.0, 0)..=(lo.0, usize::MAX));
        if row
            .clone()
            .any(|(_, v)| matches!(v,Cell::Text(x) if x.trim().parse::<f64>().is_err()))
            && row.clone().all(|(_, v)| matches!(v, Cell::Text(_)))
            && cells
                .iter()
                .any(|(&(r, _), v)| r > lo.0 && matches!(v, Cell::Number(_)))
        {
            lo.0 += 1;
        }
    }
    if lo == hi {
        return Ok(match cells.get(&lo) {
            Some(Cell::Text(s)) => s
                .trim()
                .parse()
                .map(Value::num)
                .unwrap_or_else(|_| Value::Str(s.clone())),
            Some(Cell::Number(x)) => Value::num(*x),
            None => Value::num(0.0),
        });
    }
    let (nr, nc) = (hi.0 - lo.0 + 1, hi.1 - lo.1 + 1);
    if nr.saturating_mul(nc) > MAX_CELLS {
        return Err("Excel range exceeds 250,000 cells".into());
    }
    let mut result = vec![0.0; nr * nc];
    for ((r, c), value) in cells {
        if (lo.0..=hi.0).contains(&r) && (lo.1..=hi.1).contains(&c) {
            result[(r - lo.0) * nc + c - lo.1] = value.number();
        }
    }
    Ok(Value::Mat(Matrix::real(nr, nc, result, NODIM)))
}

fn read_pixels(path: &Path, rgb: bool) -> Result<Value, String> {
    let reader = image::ImageReader::open(path)
        .map_err(io_err)?
        .with_guessed_format()
        .map_err(io_err)?;
    if !rgb && reader.format() != Some(ImageFormat::Bmp) {
        return Err("expected a BMP image".into());
    }
    let image = reader.decode().map_err(io_err)?;
    let (w, h) = (image.width() as usize, image.height() as usize);
    let channels = if rgb { 3 } else { 1 };
    if w.saturating_mul(h).saturating_mul(channels) > MAX_IMAGE_SAMPLES {
        return Err("image exceeds 16 million samples".into());
    }
    let data = if rgb {
        let mut samples = vec![0.0; w * h * 3];
        for (x, y, pixel) in image.to_rgb8().enumerate_pixels() {
            for c in 0..3 {
                samples[y as usize * w * 3 + c * w + x as usize] = f64::from(pixel[c]);
            }
        }
        samples
    } else {
        image
            .to_luma8()
            .into_raw()
            .into_iter()
            .map(f64::from)
            .collect()
    };
    Ok(Value::Mat(Matrix::real(h, w * channels, data, NODIM)))
}

fn real_matrix(v: &Value) -> Result<&Matrix, String> {
    if let Value::Mat(m) = v
        && !m.is_complex()
        && super::super::is_dimless(&m.dims)
        && m.rows > 0
        && m.cols > 0
    {
        Ok(m)
    } else {
        Err("expected a nonempty dimensionless real matrix".into())
    }
}

fn write_pixels(path: &Path, value: &Value, rgb: bool) -> Result<Value, String> {
    let m = real_matrix(value)?;
    if m.data.len() > MAX_IMAGE_SAMPLES || m.data.iter().any(|x| !x.is_finite()) {
        return Err("image samples must be finite and at most 16 million".into());
    }
    let byte = |x: f64| x.round().clamp(0.0, 255.0) as u8;
    let (image, format) = if rgb {
        if m.cols % 3 != 0 {
            return Err("RGB matrix expects three equally wide channels [R | G | B]".into());
        }
        let w = m.cols / 3;
        let pixels = RgbImage::from_fn(w as u32, m.rows as u32, |x, y| {
            let r = y as usize * m.cols + x as usize;
            image::Rgb([
                byte(m.data[r]),
                byte(m.data[r + w]),
                byte(m.data[r + 2 * w]),
            ])
        });
        let format = match ImageFormat::from_path(path).map_err(io_err)? {
            f @ (ImageFormat::Bmp | ImageFormat::Png | ImageFormat::Jpeg) => f,
            _ => return Err("WRITERGB requires .png, .jpg, .jpeg or .bmp".into()),
        };
        (DynamicImage::ImageRgb8(pixels), format)
    } else {
        let pixels = image::GrayImage::from_raw(
            m.cols as u32,
            m.rows as u32,
            m.data.iter().copied().map(byte).collect(),
        )
        .ok_or("invalid grayscale matrix")?;
        (DynamicImage::ImageLuma8(pixels), ImageFormat::Bmp)
    };
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, format).map_err(io_err)?;
    replace_table(path, bytes.get_ref()).map_err(io_err)?;
    Ok(value.clone())
}

#[derive(Clone, Copy)]
enum Format {
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    F32,
    F64,
}
impl Format {
    fn parse(value: &Value) -> Result<Self, String> {
        Ok(match strings::as_str(value)?.trim().to_ascii_lowercase().as_str() {
            "uint8"=>Self::U8,"int8"=>Self::I8,"uint16"=>Self::U16,"int16"=>Self::I16,
            "uint32"=>Self::U32,"int32"=>Self::I32,"float"=>Self::F32,"double"=>Self::F64,
            _=>return Err("binary type must be uint8, int8, uint16, int16, uint32, int32, float or double".into()),
        })
    }
    fn width(self) -> usize {
        match self {
            Self::U8 | Self::I8 => 1,
            Self::U16 | Self::I16 => 2,
            Self::F64 => 8,
            _ => 4,
        }
    }
    fn decode(self, bytes: &[u8], big: bool) -> f64 {
        macro_rules! read {
            ($t:ty) => {{
                let raw = bytes.try_into().unwrap();
                (if big {
                    <$t>::from_be_bytes(raw)
                } else {
                    <$t>::from_le_bytes(raw)
                }) as f64
            }};
        }
        match self {
            Self::U8 => read!(u8),
            Self::I8 => read!(i8),
            Self::U16 => read!(u16),
            Self::I16 => read!(i16),
            Self::U32 => read!(u32),
            Self::I32 => read!(i32),
            Self::F32 => read!(f32),
            Self::F64 => read!(f64),
        }
    }
    fn encode(self, x: f64, big: bool, out: &mut Vec<u8>) -> Result<(), String> {
        macro_rules! raw {
            ($t:ty) => {{
                let value = x as $t;
                out.extend(if big {
                    value.to_be_bytes()
                } else {
                    value.to_le_bytes()
                });
            }};
        }
        macro_rules! int {
            ($t:ty) => {{
                if x.fract() != 0.0 || !(<$t>::MIN as f64..=<$t>::MAX as f64).contains(&x) {
                    return Err(format!("{x} cannot be represented as {}", stringify!($t)));
                }
                raw!($t);
            }};
        }
        match self {
            Self::U8 => int!(u8),
            Self::I8 => int!(i8),
            Self::U16 => int!(u16),
            Self::I16 => int!(i16),
            Self::U32 => int!(u32),
            Self::I32 => int!(i32),
            Self::F64 => raw!(f64),
            Self::F32 => {
                if x.is_finite() && !(x as f32).is_finite() {
                    return Err("value exceeds float32 range".into());
                }
                raw!(f32);
            }
        }
        Ok(())
    }
}

fn byte_order(v: &Value) -> Result<bool, String> {
    match v.plain_scalar("endian")? {
        0.0 => Ok(false),
        1.0 => Ok(true),
        _ => Err("endian must be 0 (little) or 1 (big)".into()),
    }
}

fn read_binary(path: &Path, kind: Format, opt: &[Value]) -> Result<Value, String> {
    let big = opt.first().map(byte_order).transpose()?.unwrap_or(false);
    let option = |i, label, default| {
        opt.get(i)
            .map(|v| strings::unsigned(v, label))
            .transpose()
            .map(|n| n.unwrap_or(default))
    };
    let cols = option(1, "columns", 1)?;
    let skip = option(2, "skip", 0)? as u64;
    let rows = option(3, "maxrows", 0)?;
    if !(1..=MAX_CELLS).contains(&cols) {
        return Err("column count must be between 1 and 250,000".into());
    }
    let mut file = fs::File::open(path).map_err(io_err)?;
    let len = file
        .metadata()
        .map_err(io_err)?
        .len()
        .checked_sub(skip)
        .ok_or("skip exceeds binary file length")?;
    let bytes_per_row = (cols * kind.width()) as u64;
    let wanted = if rows == 0 {
        len
    } else {
        len.min((rows as u64).saturating_mul(bytes_per_row))
    };
    if wanted % bytes_per_row != 0 {
        return Err("binary input ends with an incomplete row".into());
    }
    if wanted / kind.width() as u64 > MAX_CELLS as u64 {
        return Err("binary result exceeds 250,000 elements".into());
    }
    file.seek(SeekFrom::Start(skip)).map_err(io_err)?;
    let mut bytes = vec![0; wanted as usize];
    file.read_exact(&mut bytes).map_err(io_err)?;
    let data = bytes
        .chunks_exact(kind.width())
        .map(|b| kind.decode(b, big))
        .collect();
    Ok(Value::Mat(Matrix::real(
        (wanted / bytes_per_row) as usize,
        cols,
        data,
        NODIM,
    )))
}

fn write_binary(path: &Path, kind: Format, big: bool, value: &Value) -> Result<Value, String> {
    let m = real_matrix(value)?;
    let mut raw = Vec::with_capacity(
        m.data
            .len()
            .checked_mul(kind.width())
            .ok_or("binary output too large")?,
    );
    for &x in &m.data {
        kind.encode(x, big, &mut raw)?;
    }
    replace_table(path, &raw).map_err(io_err)?;
    Ok(Value::num(m.data.len() as f64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{eval, parse_expr};

    #[test]
    fn spreadsheet_image_and_binary_roundtrips() {
        let dir = std::env::temp_dir().join(format!("calcnote-extra-io-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut book = zip::ZipWriter::new(fs::File::create(dir.join("book.xlsx")).unwrap());
        for (part, xml) in [
            (
                "xl/workbook.xml",
                r#"<workbook><sheets><sheet name="Sheet1" r:id="r1"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<Relationships><Relationship Id="r1" Target="/xl/worksheets/custom.xml"/></Relationships>"#,
            ),
            (
                "xl/sharedStrings.xml",
                r#"<sst><si><r><t>Head</t></r><r><t>er</t></r></si></sst>"#,
            ),
            (
                "xl/worksheets/custom.xml",
                r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="inlineStr"><is><t>Yes</t></is></c></row><row r="2"><c r="A2"><v>4.5</v></c><c r="B2" t="b"><v>1</v></c></row><row r="3"><c r="B3"><v>7</v></c></row></sheetData></worksheet>"#,
            ),
        ] {
            book.start_file(part, zip::write::SimpleFileOptions::default())
                .unwrap();
            book.write_all(xml.as_bytes()).unwrap();
        }
        book.finish().unwrap();
        let mut env = Env::standard();
        env.base_dir = Some(dir.clone());
        let calc = |s: &str| eval(&parse_expr(s).unwrap(), &env).unwrap();
        assert_eq!(
            calc(r#"READEXCEL("book.xlsx")"#).real_vec().unwrap(),
            [4.5, 1.0, 0.0, 7.0]
        );
        assert_eq!(
            calc(r#"READEXCEL("book.xlsx","Sheet1!A1:B2")"#)
                .real_vec()
                .unwrap(),
            [0.0, 0.0, 4.5, 1.0]
        );
        assert!(matches!(calc(r#"READEXCEL("book.xlsx","A1")"#),Value::Str(x) if x=="Header"));
        calc(r#"WRITEBMP("g.bmp",[0,40;120,255])"#);
        assert_eq!(
            calc(r#"READBMP("g.bmp")"#).real_vec().unwrap(),
            [0., 40., 120., 255.]
        );
        calc(r#"WRITERGB("rgb.png",[10,20,30,40,50,60])"#);
        assert_eq!(
            calc(r#"READRGB("rgb.png")"#).real_vec().unwrap(),
            [10., 20., 30., 40., 50., 60.]
        );
        for kind in ["int16", "float", "double"] {
            for endian in [0, 1] {
                assert_eq!(
                    calc(&format!(
                        r#"WRITEBIN("values.bin","{kind}",{endian},[-12,0;7,240])"#
                    ))
                    .scalar()
                    .unwrap(),
                    4.0
                );
                assert_eq!(
                    calc(&format!(r#"READBIN("values.bin","{kind}",{endian},2)"#))
                        .real_vec()
                        .unwrap(),
                    [-12., 0., 7., 240.]
                );
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
