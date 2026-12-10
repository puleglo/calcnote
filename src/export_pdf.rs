//! PDF 1.4 writer for worksheet reports.
use crate::{
    model::Sheet,
    report::{self, Block, Heading},
};
use flate2::{Compression, write::ZlibEncoder};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct PdfExportOptions {
    pub include_plots: bool,
    pub title: Option<String>,
}

const PAGE_W: f64 = 595.28;
const PAGE_H: f64 = 841.89;
#[derive(Clone, Copy)]
struct PageStyle {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
    gost: bool,
}

impl PageStyle {
    fn width(self) -> f64 {
        PAGE_W - self.left - self.right
    }
}

pub fn export_sheet_pdf(sheet: &Sheet, opts: &PdfExportOptions) -> Result<Vec<u8>, String> {
    export_sheet_pdf_in_dir(sheet, opts, None)
}

pub fn export_sheet_pdf_in_dir(
    sheet: &Sheet,
    opts: &PdfExportOptions,
    base: Option<PathBuf>,
) -> Result<Vec<u8>, String> {
    export(
        sheet,
        opts,
        base,
        PageStyle {
            left: 70.0,
            right: 45.0,
            top: 56.0,
            bottom: 58.0,
            gost: false,
        },
        "СОДЕРЖАНИЕ",
    )
}

pub fn export_sheet_pdf_for_report(
    sheet: &Sheet,
    opts: &PdfExportOptions,
    base: Option<PathBuf>,
    gost: bool,
) -> Result<Vec<u8>, String> {
    let (left, right, top, bottom) = report::margins(gost);
    export(
        sheet,
        opts,
        base,
        PageStyle {
            left: left.into(),
            right: right.into(),
            top: top.into(),
            bottom: bottom.into(),
            gost,
        },
        if gost {
            "СОДЕРЖАНИЕ"
        } else {
            "Оглавление"
        },
    )
}

fn export(
    sheet: &Sheet,
    opts: &PdfExportOptions,
    base: Option<PathBuf>,
    style: PageStyle,
    toc_title: &str,
) -> Result<Vec<u8>, String> {
    let (blocks, _) = report::blocks(sheet, opts.include_plots, base)?;
    let (marker, headings) = report::outline(&blocks);
    let mut font = Font::load();
    let mut pdf = Pdf::new();
    let catalog = pdf.reserve();
    let pages = pdf.reserve();
    let mut layout = Layout {
        font: &mut font,
        pdf: &mut pdf,
        body: String::new(),
        images: vec![],
        pages: vec![],
        toc_lines: vec![],
        y: PAGE_H - style.top,
        style,
    };
    if let Some(title) = &opts.title {
        layout.paragraph(title, 19.0, true, 12.0);
    }
    if marker.is_none() {
        layout.contents(&headings, toc_title);
    }
    let mut destinations = Vec::with_capacity(headings.len());
    for (index, block) in blocks.iter().enumerate() {
        match block {
            Block::Text { .. } if marker == Some(index) && !headings.is_empty() => {
                layout.contents(&headings, toc_title);
            }
            Block::Text {
                text,
                heading: Some(level),
            } => {
                let size = if style.gost {
                    14.0
                } else {
                    18.0 - 2.0 * f64::from(*level)
                };
                let destination = layout.paragraph(text, size, false, 8.0);
                if marker != Some(index) {
                    destinations.push(destination);
                }
            }
            Block::Text {
                text,
                heading: None,
            } => {
                layout.paragraph_with_indent(
                    text,
                    if style.gost { 14.0 } else { 12.0 },
                    false,
                    4.0,
                    if style.gost { 35.43 } else { 0.0 },
                );
            }
            Block::Formula { text, table, .. } => {
                layout.paragraph(text, if style.gost { 14.0 } else { 12.0 }, style.gost, 5.0);
                if let Some(rows) = table {
                    layout.table(rows);
                }
            }
            Block::Figure {
                png,
                width,
                height,
                caption,
            } => layout.figure(png, *width, *height, caption)?,
        }
    }
    layout.end_page();
    let Layout {
        pages: mut page_data,
        toc_lines,
        ..
    } = layout;
    let ids: Vec<_> = (0..page_data.len()).map(|_| pdf.reserve()).collect();
    let mut annotations = vec![Vec::new(); ids.len()];
    // Work backwards so inserting the page number does not move earlier offsets.
    for line in toc_lines.iter().rev() {
        let destination = destinations[line.heading];
        if let Some((offset, title_right)) = line.number_position {
            let number = (destination.page + 1).to_string();
            let x = PAGE_W - style.right - font.width(&number, TOC_SIZE);
            let dot = font.width(".", TOC_SIZE);
            let count = ((x - title_right) / dot).floor() as usize;
            let mut end = text_command(&mut font, x, line.baseline, TOC_SIZE, &number);
            if count > 2 {
                end.insert_str(
                    0,
                    &text_command(
                        &mut font,
                        x - dot * (count - 1) as f64,
                        line.baseline,
                        TOC_SIZE,
                        &".".repeat(count - 2),
                    ),
                );
            }
            page_data[line.page].0.insert_str(offset, &end);
        }
        let dest = destination.reference(&ids);
        let id = pdf.object(format!(
            "<< /Type /Annot /Subtype /Link /Rect [{:.2} {:.2} {:.2} {:.2}] /Border [0 0 0] /Dest {dest} >>",
            line.x,
            line.baseline - 3.0,
            PAGE_W - style.right,
            line.baseline + TOC_SIZE,
        ));
        annotations[line.page].push(id);
    }
    let font_id = font.write(&mut pdf)?;
    for ((id, (commands, images)), annotations) in ids.iter().zip(page_data).zip(annotations) {
        let contents = pdf.stream("", commands.as_bytes())?;
        let mut xobjects = String::new();
        for (i, id) in images.into_iter().enumerate() {
            let _ = write!(xobjects, "/Im{i} {id} 0 R ");
        }
        let annotations = if annotations.is_empty() {
            String::new()
        } else {
            format!(
                " /Annots [{}]",
                annotations
                    .iter()
                    .rev()
                    .map(|id| format!("{id} 0 R"))
                    .collect::<Vec<_>>()
                    .join(" ")
            )
        };
        pdf.set(*id, format!(
            "<< /Type /Page /Parent {pages} 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] /Resources << /Font << /F1 {font_id} 0 R >> /XObject << {xobjects} >> >> /Contents {contents} 0 R{annotations} >>"
        ).into_bytes());
    }
    pdf.set(
        pages,
        format!(
            "<< /Type /Pages /Count {} /Kids [{}] >>",
            ids.len(),
            ids.iter()
                .map(|id| format!("{id} 0 R"))
                .collect::<Vec<_>>()
                .join(" ")
        )
        .into_bytes(),
    );
    let outline = if headings.is_empty() {
        String::new()
    } else {
        let id = write_outline(&mut pdf, &headings, &destinations, &ids);
        format!(" /Outlines {id} 0 R")
    };
    pdf.set(
        catalog,
        format!("<< /Type /Catalog /Pages {pages} 0 R{outline} >>").into_bytes(),
    );
    Ok(pdf.finish(catalog))
}

#[derive(Clone, Copy)]
struct Destination {
    page: usize,
    top: f64,
}

impl Destination {
    fn reference(self, pages: &[usize]) -> String {
        format!("[{} 0 R /XYZ null {:.2} null]", pages[self.page], self.top)
    }
}

const TOC_SIZE: f64 = 12.0;

struct TocLine {
    heading: usize,
    page: usize,
    x: f64,
    baseline: f64,
    number_position: Option<(usize, f64)>,
}

struct Layout<'a> {
    font: &'a mut Font,
    pdf: &'a mut Pdf,
    body: String,
    images: Vec<usize>,
    pages: Vec<(String, Vec<usize>)>,
    toc_lines: Vec<TocLine>,
    y: f64,
    style: PageStyle,
}

impl Layout<'_> {
    fn end_page(&mut self) {
        let page = (self.pages.len() + 1).to_string();
        let x = (PAGE_W - self.font.width(&page, 10.0)) / 2.0;
        self.text(x, 32.0, 10.0, &page);
        self.pages.push((
            std::mem::take(&mut self.body),
            std::mem::take(&mut self.images),
        ));
        self.y = PAGE_H - self.style.top;
    }
    fn room(&mut self, h: f64) {
        if self.y - h < self.style.bottom {
            self.end_page();
        }
    }
    fn text(&mut self, x: f64, y: f64, size: f64, line: &str) {
        self.body
            .push_str(&text_command(self.font, x, y, size, line));
    }
    fn paragraph(&mut self, s: &str, size: f64, center: bool, gap: f64) -> Destination {
        self.paragraph_with_indent(s, size, center, gap, 0.0)
    }
    fn paragraph_with_indent(
        &mut self,
        s: &str,
        size: f64,
        center: bool,
        gap: f64,
        indent: f64,
    ) -> Destination {
        self.room(size * 1.50);
        let destination = Destination {
            page: self.pages.len(),
            top: self.y,
        };
        for (index, line) in wrapped_with_indent(self.font, s, size, self.style.width(), indent)
            .into_iter()
            .enumerate()
        {
            self.room(size * 1.50);
            self.y -= size;
            let x = if center {
                self.style.left + (self.style.width() - self.font.width(&line, size)) / 2.0
            } else {
                self.style.left + if index == 0 { indent } else { 0.0 }
            };
            self.text(x, self.y, size, &line);
            self.y -= size * 0.50;
        }
        self.y -= gap;
        destination
    }
    fn contents(&mut self, headings: &[Heading<'_>], title: &str) {
        if headings.is_empty() {
            return;
        }
        const LINE_HEIGHT: f64 = 18.0;
        const NUMBER_COLUMN: f64 = 42.0;
        self.room(24.0 + 8.0 + LINE_HEIGHT);
        self.paragraph(title, 16.0, true, 8.0);
        for (heading, entry) in headings.iter().enumerate() {
            let indent = f64::from(entry.level - 1) * 14.0;
            let x = self.style.left + indent;
            let lines = wrapped(
                self.font,
                entry.title,
                TOC_SIZE,
                self.style.width() - indent - NUMBER_COLUMN,
            );
            let height = lines.len() as f64 * LINE_HEIGHT;
            if heading != 0 && height <= PAGE_H - self.style.top - self.style.bottom {
                self.room(height);
            }
            for (index, line) in lines.iter().enumerate() {
                self.room(LINE_HEIGHT);
                let baseline = self.y - TOC_SIZE;
                let last = index + 1 == lines.len();
                self.text(x, baseline, TOC_SIZE, line);
                self.toc_lines.push(TocLine {
                    heading,
                    page: self.pages.len(),
                    x,
                    baseline,
                    number_position: last
                        .then(|| (self.body.len(), x + self.font.width(line, TOC_SIZE))),
                });
                self.y -= LINE_HEIGHT;
            }
        }
        self.y -= 12.0;
    }
    fn table(&mut self, rows: &[Vec<String>]) {
        let count = rows[0].len().max(1);
        // Wide matrices use consecutive column panels to keep numbers readable.
        for start in (0..count).step_by(8) {
            let end = (start + 8).min(count);
            let col = self.style.width() / (end - start) as f64;
            for row in rows {
                let cells: Vec<_> = row[start..end]
                    .iter()
                    .map(|s| wrapped(self.font, s, 10.0, col - 10.0))
                    .collect();
                let height = 8.0 + 12.0 * cells.iter().map(Vec::len).max().unwrap_or(1) as f64;
                self.room(height);
                for (i, lines) in cells.iter().enumerate() {
                    let x = self.style.left + i as f64 * col;
                    let _ = writeln!(
                        self.body,
                        "q 0.72 G 0.4 w {x:.2} {:.2} {col:.2} {height:.2} re S Q",
                        self.y - height
                    );
                    for (j, text) in lines.iter().enumerate() {
                        self.text(
                            x + col - 5.0 - self.font.width(text, 10.0),
                            self.y - 12.0 - j as f64 * 12.0,
                            10.0,
                            text,
                        );
                    }
                }
                self.y -= height;
            }
            self.y -= 8.0;
        }
    }
    fn figure(&mut self, png: &[u8], w: u32, h: u32, caption: &str) -> Result<(), String> {
        let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
            .map_err(|e| e.to_string())?
            .to_rgba8();
        let rgb: Vec<_> = image
            .pixels()
            .flat_map(|p| {
                let a = p[3] as u16;
                [0, 1, 2].map(|i| ((p[i] as u16 * a + 255 * (255 - a) + 127) / 255) as u8)
            })
            .collect();
        let id=self.pdf.stream(&format!(" /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8"),&rgb)?;
        let (w, h) = report::figure_size(w, h, self.style.width(), 410.0);
        let lines = wrapped(self.font, caption, 11.0, self.style.width()).len();
        self.room(h + 18.0 + lines.min(12) as f64 * 16.5);
        let x = self.style.left + (self.style.width() - w) / 2.0;
        let y = self.y - h - 8.0;
        let name = self.images.len();
        self.images.push(id);
        let _ = writeln!(
            self.body,
            "q {w:.2} 0 0 {h:.2} {x:.2} {y:.2} cm /Im{name} Do Q"
        );
        self.y = y - 4.0;
        self.paragraph(caption, 11.0, true, 9.0);
        Ok(())
    }
}

fn text_command(font: &mut Font, x: f64, y: f64, size: f64, line: &str) -> String {
    let source = font.encode(line);
    format!("BT /F1 {size:.2} Tf 1 0 0 1 {x:.2} {y:.2} Tm <{source}> Tj ET\n")
}

fn write_outline(
    pdf: &mut Pdf,
    headings: &[Heading<'_>],
    destinations: &[Destination],
    pages: &[usize],
) -> usize {
    let root = headings.len();
    let mut children = vec![Vec::new(); root + 1];
    let mut parents = Vec::with_capacity(root);
    let mut ancestors: Vec<usize> = Vec::new();
    for (index, heading) in headings.iter().enumerate() {
        while ancestors
            .last()
            .is_some_and(|&i| headings[i].level >= heading.level)
        {
            ancestors.pop();
        }
        let parent = ancestors.last().copied().unwrap_or(root);
        parents.push(parent);
        children[parent].push(index);
        ancestors.push(index);
    }

    let mut descendants = vec![0; root + 1];
    for (index, &parent) in parents.iter().enumerate().rev() {
        descendants[parent] += 1 + descendants[index];
    }
    let ids: Vec<_> = (0..=root).map(|_| pdf.reserve()).collect();
    let child_refs = |index: usize| {
        if let [first, ..] = children[index].as_slice() {
            let last = children[index].last().unwrap();
            format!(
                " /First {} 0 R /Last {} 0 R /Count {}",
                ids[*first], ids[*last], descendants[index]
            )
        } else {
            String::new()
        }
    };
    pdf.set(
        ids[root],
        format!("<< /Type /Outlines{} >>", child_refs(root)).into_bytes(),
    );
    for (parent, siblings) in children.iter().enumerate() {
        for (position, &index) in siblings.iter().enumerate() {
            let mut title = String::from("FEFF");
            for unit in headings[index].title.encode_utf16() {
                let _ = write!(title, "{unit:04X}");
            }
            let dest = destinations[index].reference(pages);
            let mut entry = format!(
                "<< /Title <{title}> /Parent {} 0 R /Dest {dest}",
                ids[parent]
            );
            if position > 0 {
                let _ = write!(entry, " /Prev {} 0 R", ids[siblings[position - 1]]);
            }
            if let Some(&next) = siblings.get(position + 1) {
                let _ = write!(entry, " /Next {} 0 R", ids[next]);
            }
            entry.push_str(&child_refs(index));
            entry.push_str(" >>");
            pdf.set(ids[index], entry.into_bytes());
        }
    }
    ids[root]
}

fn wrapped(font: &Font, s: &str, size: f64, max: f64) -> Vec<String> {
    wrapped_with_indent(font, s, size, max, 0.0)
}

fn wrapped_with_indent(font: &Font, s: &str, size: f64, max: f64, indent: f64) -> Vec<String> {
    let mut lines = Vec::new();
    for raw in s.split('\n') {
        let text = font.text(raw);
        let mut line = String::new();
        let mut width = if lines.is_empty() { indent } else { 0.0 };
        for word in text.split_whitespace() {
            let word_width = font.width(word, size);
            let space = if line.is_empty() {
                0.0
            } else {
                font.width(" ", size)
            };
            if !line.is_empty() && width + space + word_width > max {
                lines.push(std::mem::take(&mut line));
                width = 0.0;
            }
            if width + word_width > max {
                for ch in word.chars() {
                    let step = font.advance(ch) * size / 1000.0;
                    if width + step > max && !line.is_empty() {
                        lines.push(std::mem::take(&mut line));
                        width = 0.0;
                    }
                    line.push(ch);
                    width += step;
                }
            } else {
                if !line.is_empty() {
                    line.push(' ');
                    width += space;
                }
                line.push_str(word);
                width += word_width;
            }
        }
        lines.push(line);
    }
    lines
}

struct Pdf {
    objects: Vec<Vec<u8>>,
}
impl Pdf {
    fn new() -> Self {
        Self { objects: vec![] }
    }
    fn reserve(&mut self) -> usize {
        self.object(String::new())
    }
    fn object(&mut self, text: String) -> usize {
        self.objects.push(text.into_bytes());
        self.objects.len()
    }
    fn set(&mut self, id: usize, bytes: Vec<u8>) {
        self.objects[id - 1] = bytes;
    }
    fn stream(&mut self, dict: &str, data: &[u8]) -> Result<usize, String> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data).map_err(|e| e.to_string())?;
        let encoded = encoder.finish().map_err(|e| e.to_string())?;
        let mut object = format!(
            "<< /Length {} /Filter /FlateDecode{dict} >>\nstream\n",
            encoded.len()
        )
        .into_bytes();
        object.extend(encoded);
        object.extend(b"\nendstream");
        self.objects.push(object);
        Ok(self.objects.len())
    }
    fn finish(self, catalog: usize) -> Vec<u8> {
        let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offsets = Vec::with_capacity(self.objects.len());
        for (i, body) in self.objects.into_iter().enumerate() {
            offsets.push(out.len());
            let _ = writeln!(out, "{} 0 obj", i + 1);
            out.extend(body);
            out.extend(b"\nendobj\n");
        }
        let start = out.len();
        let total = offsets.len() + 1;
        let _ = write!(out, "xref\n0 {total}\n0000000000 65535 f \n");
        for offset in offsets {
            let _ = writeln!(out, "{offset:010} 00000 n ");
        }
        let _ = writeln!(
            out,
            "trailer\n<< /Size {total} /Root {catalog} 0 R >>\nstartxref\n{start}\n%%EOF"
        );
        out
    }
}

struct Ttf {
    bytes: Vec<u8>,
    maps: Vec<usize>,
    metrics: usize,
    metric_count: u16,
    units: f64,
    bbox: [i16; 4],
    ascent: i16,
    descent: i16,
}
fn u16be(data: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        data.get(i..i.checked_add(2)?)?.try_into().ok()?,
    ))
}
fn u32be(data: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        data.get(i..i.checked_add(4)?)?.try_into().ok()?,
    ))
}
fn i16be(data: &[u8], i: usize) -> Option<i16> {
    u16be(data, i).map(|v| v as i16)
}

impl Ttf {
    fn read(path: &str) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        if bytes.get(..4)? != [0, 1, 0, 0] {
            return None;
        }
        let table = |tag: &[u8; 4]| {
            (0..u16be(&bytes, 4)? as usize).find_map(|i| {
                let at = 12 + i * 16;
                if bytes.get(at..at + 4)? != tag {
                    return None;
                }
                let offset = u32be(&bytes, at + 8)? as usize;
                let len = u32be(&bytes, at + 12)? as usize;
                (offset.checked_add(len)? <= bytes.len()).then_some(offset)
            })
        };
        if let Some(os2) = table(b"OS/2")
            && u16be(&bytes, os2 + 8)? & 0x0202 != 0
        {
            return None;
        }
        let cmap = table(b"cmap")?;
        let head = table(b"head")?;
        let hhea = table(b"hhea")?;
        let metrics = table(b"hmtx")?;
        let units = u16be(&bytes, head + 18)? as f64;
        let bbox = [
            i16be(&bytes, head + 36)?,
            i16be(&bytes, head + 38)?,
            i16be(&bytes, head + 40)?,
            i16be(&bytes, head + 42)?,
        ];
        let (ascent, descent) = (i16be(&bytes, hhea + 4)?, i16be(&bytes, hhea + 6)?);
        let metric_count = u16be(&bytes, hhea + 34)?;
        let mut maps = Vec::new();
        for i in 0..u16be(&bytes, cmap + 2)? as usize {
            let offset = cmap.checked_add(u32be(&bytes, cmap + 4 + 8 * i + 4)? as usize)?;
            if matches!(u16be(&bytes, offset), Some(4 | 12)) {
                maps.push(offset);
            }
        }
        maps.sort_by_key(|&p| std::cmp::Reverse(u16be(&bytes, p)));
        let f = Self {
            bytes,
            maps,
            metrics,
            metric_count,
            units,
            bbox,
            ascent,
            descent,
        };
        (units > 0.0 && metric_count > 0 && ['A', 'я', 'π', '→'].iter().all(|&c| f.glyph(c) != 0))
            .then_some(f)
    }
    fn glyph(&self, ch: char) -> u16 {
        let code = ch as u32;
        for &map in &self.maps {
            if let Some(g) = self.lookup(map, code)
                && g != 0
            {
                return g;
            }
        }
        0
    }
    fn lookup(&self, m: usize, code: u32) -> Option<u16> {
        let b = &self.bytes;
        match u16be(b, m)? {
            12 => {
                let mut lo = 0;
                let mut hi = u32be(b, m + 12)? as usize;
                while lo < hi {
                    let i = lo + (hi - lo) / 2;
                    let p = m + 16 + i * 12;
                    let start = u32be(b, p)?;
                    let end = u32be(b, p + 4)?;
                    if code < start {
                        hi = i;
                    } else if code > end {
                        lo = i + 1;
                    } else {
                        return u16::try_from(u32be(b, p + 8)?.checked_add(code - start)?).ok();
                    }
                }
                None
            }
            4 if code <= 0xffff => {
                let count = u16be(b, m + 6)? as usize / 2;
                let end = m + 14;
                let start = end + 2 * count + 2;
                let delta = start + 2 * count;
                let offsets = delta + 2 * count;
                let mut lo = 0;
                let mut hi = count;
                while lo < hi {
                    let i = (lo + hi) / 2;
                    if (u16be(b, end + 2 * i)? as u32) < code {
                        lo = i + 1;
                    } else {
                        hi = i;
                    }
                }
                if lo == count {
                    return None;
                }
                let first = u16be(b, start + 2 * lo)? as u32;
                if code < first {
                    return None;
                }
                let shift = u16be(b, delta + 2 * lo)?;
                let word = offsets + 2 * lo;
                let offset = u16be(b, word)? as usize;
                if offset == 0 {
                    return Some((code as u16).wrapping_add(shift));
                }
                let glyph = u16be(b, word + offset + 2 * (code - first) as usize)?;
                (glyph != 0).then(|| glyph.wrapping_add(shift))
            }
            _ => None,
        }
    }
    fn metric(&self, glyph: u16) -> u16 {
        u16be(
            &self.bytes,
            self.metrics + 4 * glyph.min(self.metric_count - 1) as usize,
        )
        .unwrap_or(self.units as u16 / 2)
    }
    fn pdf_units(&self, n: i32) -> i32 {
        (1000.0 * n as f64 / self.units).round() as i32
    }
}

struct Font {
    face: Option<Ttf>,
    used: BTreeMap<char, u16>,
}
impl Font {
    fn load() -> Self {
        let face = [
            "C:/Windows/Fonts/times.ttf",
            "C:/Windows/Fonts/segoeui.ttf",
            "C:/Windows/Fonts/arial.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/liberation2/LiberationSerif-Regular.ttf",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
        ]
        .into_iter()
        .find_map(Ttf::read);
        Self {
            face,
            used: BTreeMap::new(),
        }
    }
    fn text(&self, s: &str) -> String {
        let mut out = String::new();
        for c in s.chars() {
            if c.is_control() {
                out.push(' ');
            } else if c.is_ascii() || self.face.as_ref().is_some_and(|f| f.glyph(c) != 0) {
                out.push(c);
            } else {
                out.push_str(transliterate(c));
            }
        }
        out
    }
    fn advance(&self, c: char) -> f64 {
        if let Some(face) = &self.face {
            return face.pdf_units(face.metric(face.glyph(c)) as i32) as f64;
        }
        match c {
            'i' | 'l' | 'I' | '.' | ',' | ' ' | ':' | ';' => 278.0,
            'M' | 'W' | 'm' | 'w' => 850.0,
            _ if c.is_ascii_uppercase() => 667.0,
            _ => 556.0,
        }
    }
    fn width(&self, s: &str, size: f64) -> f64 {
        s.chars().map(|c| self.advance(c)).sum::<f64>() * size / 1000.0
    }
    fn encode(&mut self, s: &str) -> String {
        let mut out = String::new();
        for c in s.chars() {
            if self.face.is_none() {
                let _ = write!(out, "{:02X}", c as u32);
                continue;
            }
            let next = self.used.len() + 1;
            let cid = if next >= 65535 && !self.used.contains_key(&c) {
                self.used.get(&'?').copied().unwrap_or(0)
            } else {
                *self.used.entry(c).or_insert(next as u16)
            };
            let _ = write!(out, "{cid:04X}");
        }
        out
    }
    fn write(self, pdf: &mut Pdf) -> Result<usize, String> {
        let Some(face) = self.face else {
            return Ok(pdf.object(
                "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
                    .into(),
            ));
        };
        let embedded = pdf.stream(&format!(" /Length1 {}", face.bytes.len()), &face.bytes)?;
        let mut characters: Vec<_> = self.used.into_iter().collect();
        characters.sort_by_key(|e| e.1);
        let mut gidmap = vec![0u8; 2 * (characters.len() + 1)];
        let mut widths = String::new();
        let mut cmap = String::from(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /CalcNoteUnicode def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
        );
        for chunk in characters.chunks(100) {
            let _ = writeln!(cmap, "{} beginbfchar", chunk.len());
            for &(ch, cid) in chunk {
                let glyph = face.glyph(ch);
                let idx = cid as usize * 2;
                gidmap[idx..idx + 2].copy_from_slice(&glyph.to_be_bytes());
                let _ = write!(widths, "{} ", face.pdf_units(face.metric(glyph) as i32));
                let _ = write!(cmap, "<{cid:04X}> <");
                let mut utf16 = [0; 2];
                for unit in ch.encode_utf16(&mut utf16) {
                    let _ = write!(cmap, "{unit:04X}");
                }
                cmap.push_str(">\n");
            }
            cmap.push_str("endbfchar\n");
        }
        cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        let glyphs = pdf.stream("", &gidmap)?;
        let unicode = pdf.stream("", cmap.as_bytes())?;
        let [x0, y0, x1, y1] = face.bbox.map(|n| face.pdf_units(n as i32));
        let ascent = face.pdf_units(face.ascent as i32);
        let descent = face.pdf_units(face.descent as i32);
        let descriptor=pdf.object(format!("<< /Type /FontDescriptor /FontName /CalcNoteText /Flags 32 /FontBBox [{x0} {y0} {x1} {y1}] /ItalicAngle 0 /Ascent {ascent} /Descent {descent} /CapHeight {ascent} /StemV 80 /FontFile2 {embedded} 0 R >>"));
        let cid=pdf.object(format!("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /CalcNoteText /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {descriptor} 0 R /DW 600 /W [1 [{widths}]] /CIDToGIDMap {glyphs} 0 R >>"));
        Ok(pdf.object(format!("<< /Type /Font /Subtype /Type0 /BaseFont /CalcNoteText /Encoding /Identity-H /DescendantFonts [{cid} 0 R] /ToUnicode {unicode} 0 R >>")))
    }
}

fn transliterate(c: char) -> &'static str {
    match c {
        'А' => "A",
        'а' => "a",
        'Б' => "B",
        'б' => "b",
        'В' => "V",
        'в' => "v",
        'Г' => "G",
        'г' => "g",
        'Д' => "D",
        'д' => "d",
        'Е' | 'Ё' => "E",
        'е' | 'ё' => "e",
        'Ж' => "Zh",
        'ж' => "zh",
        'З' => "Z",
        'з' => "z",
        'И' | 'Й' => "I",
        'и' | 'й' => "i",
        'К' => "K",
        'к' => "k",
        'Л' => "L",
        'л' => "l",
        'М' => "M",
        'м' => "m",
        'Н' => "N",
        'н' => "n",
        'О' => "O",
        'о' => "o",
        'П' => "P",
        'п' => "p",
        'Р' => "R",
        'р' => "r",
        'С' => "S",
        'с' => "s",
        'Т' => "T",
        'т' => "t",
        'У' => "U",
        'у' => "u",
        'Ф' => "F",
        'ф' => "f",
        'Х' => "Kh",
        'х' => "kh",
        'Ц' => "Ts",
        'ц' => "ts",
        'Ч' => "Ch",
        'ч' => "ch",
        'Ш' => "Sh",
        'ш' => "sh",
        'Щ' => "Shch",
        'щ' => "shch",
        'Ы' => "Y",
        'ы' => "y",
        'Э' => "E",
        'э' => "e",
        'Ю' => "Yu",
        'ю' => "yu",
        'Я' => "Ya",
        'я' => "ya",
        'Ъ' | 'ъ' | 'Ь' | 'ь' => "",
        'α' => "alpha",
        'β' => "beta",
        'γ' => "gamma",
        'δ' => "delta",
        'θ' => "theta",
        'λ' => "lambda",
        'μ' => "mu",
        'π' | 'Π' => "pi",
        'σ' | 'Σ' => "sigma",
        'φ' | 'Φ' => "phi",
        'ω' | 'Ω' => "omega",
        '→' => "->",
        '←' => "<-",
        '∞' => "inf",
        '√' => "sqrt",
        '≤' => "<=",
        '≥' => ">=",
        '≠' => "!=",
        '±' => "+/-",
        '×' | '·' => "*",
        '÷' => "/",
        '—' | '–' | '−' => "-",
        '«' | '»' | '“' | '”' => "\"",
        '…' => "...",
        '\u{a0}' => " ",
        _ => "?",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worksheet_headings_create_linked_contents_and_bookmarks() {
        let mut sheet = Sheet::default();
        sheet.add(
            crate::model::Kind::Text,
            25.0,
            20.0,
            "# Оглавление\n# First\n## Child\n### Detail\n# Last",
        );
        let opts = PdfExportOptions {
            include_plots: false,
            title: None,
        };
        let bytes = export_sheet_pdf(&sheet, &opts).unwrap();
        let pdf = String::from_utf8_lossy(&bytes);
        assert!(pdf.contains("/Type /Outlines"));
        assert!(pdf.contains("/Count 4"));
        assert_eq!(pdf.matches("/Subtype /Link").count(), 4);
        assert_eq!(pdf.matches("/Title <FEFF").count(), 4);

        let bytes = export_sheet_pdf(&Sheet::default(), &opts).unwrap();
        let pdf = String::from_utf8_lossy(&bytes);
        assert!(!pdf.contains("/Outlines"));
        assert!(!pdf.contains("/Annots"));
    }

    #[test]
    fn report_has_valid_objects_images_and_pagination() {
        let mut sheet = report::example_sheet();
        sheet.add(
            crate::model::Kind::Text,
            25.0,
            800.0,
            &"Русский текст, формула π и стрелка →.\n".repeat(90),
        );
        let bytes = export_sheet_pdf(
            &sheet,
            &PdfExportOptions {
                include_plots: true,
                title: Some("Отчёт".into()),
            },
        )
        .unwrap();
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.ends_with(b"%%EOF\n"));
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("xref") && text.contains("/Subtype /Image"));
        let pages = text
            .split_once("/Type /Pages /Count ")
            .unwrap()
            .1
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert!(pages >= 3);
        let raw = text
            .rsplit_once("startxref\n")
            .unwrap()
            .1
            .lines()
            .next()
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert_eq!(&bytes[raw..raw + 4], b"xref");
        if Font::load().face.is_some() {
            assert!(text.contains("/ToUnicode") && text.contains("/CIDFontType2"));
        }
    }
}
