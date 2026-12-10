//! OOXML worksheet report export.
use crate::{
    model::Sheet,
    report::{self, Block},
};
use std::fmt::Write as _;
use std::{
    io::{Cursor, Write},
    path::PathBuf,
};
use zip::{ZipWriter, write::SimpleFileOptions};

mod equation;

#[derive(Clone, Debug)]
pub struct DocxExportOptions {
    pub gost_style: bool,
    pub include_plots: bool,
    pub title: Option<String>,
}

pub fn export_sheet_docx(sheet: &Sheet, opts: &DocxExportOptions) -> Result<Vec<u8>, String> {
    export_sheet_docx_in_dir(sheet, opts, None)
}

pub fn export_sheet_docx_in_dir(
    sheet: &Sheet,
    opts: &DocxExportOptions,
    base_dir: Option<PathBuf>,
) -> Result<Vec<u8>, String> {
    let (left, right, font, line, size, indent, align) = if opts.gost_style {
        (1701, 850, "Times New Roman", 360, 28, 709, "both")
    } else {
        (1134, 1134, "Calibri", 276, 24, 0, "left")
    };
    let (top, bottom) = (1134, 1134);
    let width = 11906 - left - right;
    let formula_gap = if opts.gost_style { 420 } else { 80 };
    let mut body = String::new();
    let mut files = Vec::new();
    let mut formula_no = 0;
    if let Some(title) = &opts.title {
        paragraph(&mut body, title, Some("Title"), None);
    }
    let (blocks, calc) = report::blocks(sheet, opts.include_plots, base_dir)?;
    let (toc_marker, headings) = report::outline(&blocks);
    let toc = (!headings.is_empty()).then(|| table_of_contents(&headings, opts.gost_style));
    if let Some(toc) = &toc
        && toc_marker.is_none()
    {
        body.push_str(toc);
    }
    for (i, block) in blocks.into_iter().enumerate() {
        match block {
            Block::Text { text, heading } => {
                if toc_marker == Some(i)
                    && let Some(toc) = &toc
                {
                    body.push_str(toc);
                } else if let Some(level) = heading {
                    heading_paragraph(&mut body, i + 1, level, &text);
                } else {
                    paragraph(&mut body, &text, None, None);
                }
            }
            Block::Formula {
                id,
                text,
                table: rows,
            } => {
                let mut inline_table = false;
                let r = sheet.get(id).unwrap();
                if let Some(result) = calc.results.get(&id)
                    && let Some(stmt) = &result.stmt
                    && !matches!(stmt, crate::math::Stmt::Bare(crate::math::Expr::Var(name)) if name == "Given")
                {
                    formula_no += 1;
                    inline_table = equation::write_equation(
                        &mut body,
                        stmt,
                        result,
                        r.decimals.unwrap_or(sheet.decimals),
                        size,
                        opts.gost_style.then_some((formula_no, width)),
                    );
                    if let Some(error) = &result.error {
                        paragraph(&mut body, error, None, None);
                    }
                } else {
                    paragraph(&mut body, &text, None, None);
                }
                if let Some(rows) = rows.filter(|_| !inline_table) {
                    for start in (0..rows[0].len()).step_by(8) {
                        let end = (start + 8).min(rows[0].len());
                        table(
                            &mut body,
                            &rows.iter().map(|r| &r[start..end]).collect::<Vec<_>>(),
                            width,
                        );
                    }
                }
            }
            Block::Figure {
                png,
                width: w,
                height: h,
                caption,
            } => {
                let id = files.len() + 1;
                let (w, h) = report::figure_size(w, h, width as f64 / 20.0, 410.0);
                let (cx, cy) = ((w * 12_700.0).round() as u64, (h * 12_700.0).round() as u64);
                drawing(&mut body, id, cx, cy);
                paragraph(&mut body, &caption, Some("Caption"), Some("center"));
                files.push(png);
            }
        }
    }
    let footer_ref = if opts.gost_style {
        r#"<w:footerReference w:type="default" r:id="rIdPageFooter"/>"#
    } else {
        ""
    };
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
 xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
 xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"
 xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
 xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
 xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture">
<w:body>{body}<w:sectPr>{footer_ref}<w:pgSz w:w="11906" w:h="16838"/>
<w:pgMar w:top="{top}" w:right="{right}" w:bottom="{bottom}" w:left="{left}" w:header="567" w:footer="567" w:gutter="0"/>
</w:sectPr></w:body></w:document>"#
    );
    let mut outline_styles = String::new();
    for level in 1..=3 {
        let outline = level - 1;
        let size = if opts.gost_style {
            size
        } else {
            size + (4 - level) * 2
        };
        let toc_indent = outline * (if opts.gost_style { 280 } else { 360 });
        let _ = write!(
            outline_styles,
            r#"
<w:style w:type="paragraph" w:styleId="Heading{level}"><w:name w:val="heading {level}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/>
<w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before="140" w:after="60"/><w:ind w:firstLine="{indent}"/><w:jc w:val="left"/><w:outlineLvl w:val="{outline}"/></w:pPr>
<w:rPr><w:b/><w:sz w:val="{size}"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="TOC{level}"><w:name w:val="toc {level}"/><w:basedOn w:val="Normal"/>
<w:pPr><w:tabs><w:tab w:val="right" w:leader="dot" w:pos="{width}"/></w:tabs><w:ind w:left="{toc_indent}" w:firstLine="0"/><w:jc w:val="left"/></w:pPr></w:style>"#
        );
    }
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="{font}" w:hAnsi="{font}" w:eastAsia="{font}" w:cs="{font}"/>
<w:color w:val="000000"/><w:sz w:val="{size}"/><w:szCs w:val="{size}"/></w:rPr></w:rPrDefault>
<w:pPrDefault><w:pPr><w:spacing w:after="0" w:line="{line}" w:lineRule="auto"/><w:ind w:firstLine="{indent}"/><w:jc w:val="{align}"/></w:pPr></w:pPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/>
<w:pPr><w:keepNext/><w:spacing w:after="240"/><w:ind w:firstLine="0"/><w:jc w:val="center"/></w:pPr><w:rPr><w:b/></w:rPr></w:style>
{outline_styles}
<w:style w:type="paragraph" w:styleId="TOCHeading"><w:name w:val="TOC Heading"/><w:basedOn w:val="Normal"/>
<w:pPr><w:keepNext/><w:spacing w:before="140" w:after="140"/><w:ind w:firstLine="0"/><w:jc w:val="center"/><w:outlineLvl w:val="9"/></w:pPr><w:rPr><w:b/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Caption"><w:name w:val="Caption"/><w:basedOn w:val="Normal"/>
<w:pPr><w:keepLines/><w:spacing w:after="140" w:line="240" w:lineRule="auto"/><w:ind w:firstLine="0"/><w:jc w:val="center"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="Formula"><w:name w:val="Formula"/><w:basedOn w:val="Normal"/>
<w:pPr><w:keepLines/><w:spacing w:before="{formula_gap}" w:after="{formula_gap}"/><w:ind w:firstLine="0"/><w:jc w:val="left"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="MatrixCell"><w:name w:val="Matrix cell"/><w:basedOn w:val="Normal"/>
<w:pPr><w:spacing w:line="240" w:lineRule="auto"/><w:ind w:firstLine="0"/><w:jc w:val="right"/></w:pPr></w:style>
</w:styles>"#
    );
    let mut rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rIdStyles" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#,
    );
    for id in 1..=files.len() {
        let _ = write!(
            rels,
            r#"<Relationship Id="rIdImage{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image{id}.png"/>"#
        );
    }
    if opts.gost_style {
        rels.push_str(r#"<Relationship Id="rIdPageFooter" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer1.xml"/>"#);
    }
    if toc.is_some() {
        rels.push_str(r#"<Relationship Id="rIdSettings" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/>"#);
    }
    rels.push_str("</Relationships>");
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut add = |name: &str, data: &[u8]| -> Result<(), String> {
        zip.start_file(
            name,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
        )
        .map_err(|e| e.to_string())?;
        zip.write_all(data).map_err(|e| e.to_string())
    };
    let footer_type = if opts.gost_style {
        r#"<Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/>"#
    } else {
        ""
    };
    let settings_type = if toc.is_some() {
        r#"<Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/>"#
    } else {
        ""
    };
    let content_types = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Default Extension="png" ContentType="image/png"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
{footer_type}{settings_type}</Types>"#
    );
    add("[Content_Types].xml", content_types.as_bytes())?;
    add("_rels/.rels",br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rIdDocument" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#)?;
    add("word/document.xml", document.as_bytes())?;
    add("word/styles.xml", styles.as_bytes())?;
    add("word/_rels/document.xml.rels", rels.as_bytes())?;
    if toc.is_some() {
        add(
            "word/settings.xml",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:updateFields w:val="true"/>
</w:settings>"#,
        )?;
    }
    if opts.gost_style {
        add(
            "word/footer1.xml",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:p><w:pPr><w:ind w:firstLine="0"/><w:jc w:val="center"/></w:pPr>
<w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p></w:ftr>"#,
        )?;
    }
    for (i, png) in files.iter().enumerate() {
        add(&format!("word/media/image{}.png", i + 1), png)?;
    }
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

fn heading_paragraph(out: &mut String, id: usize, level: u8, title: &str) {
    let _ = write!(
        out,
        r#"<w:p><w:pPr><w:pStyle w:val="Heading{level}"/></w:pPr><w:bookmarkStart w:id="{id}" w:name="_CalcNoteHeading{id}"/><w:r><w:t xml:space="preserve">{}</w:t></w:r><w:bookmarkEnd w:id="{id}"/></w:p>"#,
        escape(title)
    );
}

fn table_of_contents(headings: &[report::Heading<'_>], gost: bool) -> String {
    let mut out = String::new();
    paragraph(
        &mut out,
        if gost {
            "СОДЕРЖАНИЕ"
        } else {
            "Оглавление"
        },
        Some("TOCHeading"),
        None,
    );
    for (i, heading) in headings.iter().enumerate() {
        let report::Heading { block, level, title } = *heading;
        let id = block + 1;
        let _ = write!(out, r#"<w:p><w:pPr><w:pStyle w:val="TOC{level}"/></w:pPr>"#);
        if i == 0 {
            out.push_str(
                r#"<w:r><w:fldChar w:fldCharType="begin" w:dirty="true"/></w:r>
<w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h \z </w:instrText></w:r>
<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
            );
        }
        let _ = write!(
            out,
            r#"<w:hyperlink w:anchor="_CalcNoteHeading{id}" w:history="1"><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:hyperlink>"#,
            escape(title)
        );
        if i + 1 == headings.len() {
            out.push_str(r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#);
        }
        out.push_str("</w:p>");
    }
    out
}

fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(c),
            '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}' => {
                out.push(c)
            }
            _ => out.push('\u{fffd}'),
        }
    }
    out
}

fn paragraph(out: &mut String, text: &str, style: Option<&str>, align: Option<&str>) {
    out.push_str("<w:p>");
    if style.is_some() || align.is_some() {
        out.push_str("<w:pPr>");
        if let Some(s) = style {
            let _ = write!(out, r#"<w:pStyle w:val="{s}"/>"#);
        }
        if let Some(a) = align {
            let _ = write!(out, r#"<w:jc w:val="{a}"/>"#);
        }
        out.push_str("</w:pPr>");
    }
    out.push_str("<w:r>");
    for (i, line) in text.lines().enumerate() {
        if i > 0 {
            out.push_str("<w:br/>");
        }
        let _ = write!(out, r#"<w:t xml:space="preserve">{}</w:t>"#, escape(line));
    }
    out.push_str("</w:r></w:p>");
}

fn table(out: &mut String, rows: &[&[String]], width: u32) {
    let n = rows[0].len().max(1);
    let col = width / n as u32;
    let _ = write!(
        out,
        r#"<w:tbl><w:tblPr><w:tblW w:w="{width}" w:type="dxa"/><w:tblBorders>
<w:top w:val="single" w:sz="4" w:color="B8BBC1"/><w:left w:val="single" w:sz="4" w:color="B8BBC1"/>
<w:bottom w:val="single" w:sz="4" w:color="B8BBC1"/><w:right w:val="single" w:sz="4" w:color="B8BBC1"/>
<w:insideH w:val="single" w:sz="4" w:color="DADCE0"/><w:insideV w:val="single" w:sz="4" w:color="DADCE0"/>
</w:tblBorders><w:tblLayout w:type="fixed"/></w:tblPr><w:tblGrid>"#
    );
    for _ in 0..n {
        let _ = write!(out, r#"<w:gridCol w:w="{col}"/>"#);
    }
    out.push_str("</w:tblGrid>");
    for row in rows {
        out.push_str("<w:tr><w:trPr><w:cantSplit/></w:trPr>");
        for text in *row {
            let _ = write!(
                out,
                r#"<w:tc><w:tcPr><w:tcW w:w="{col}" w:type="dxa"/></w:tcPr>"#
            );
            paragraph(out, text, Some("MatrixCell"), None);
            out.push_str("</w:tc>");
        }
        out.push_str("</w:tr>");
    }
    out.push_str("</w:tbl>");
}

fn drawing(out: &mut String, id: usize, cx: u64, cy: u64) {
    let _ = write!(
        out,
        r#"<w:p><w:pPr><w:keepNext/><w:spacing w:before="160"/><w:ind w:firstLine="0"/><w:jc w:val="center"/></w:pPr>
<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/>
<wp:docPr id="{id}" name="Figure {id}"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr>
<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic>
<pic:nvPicPr><pic:cNvPr id="{id}" name="image{id}.png"/><pic:cNvPicPr/></pic:nvPicPr>
<pic:blipFill><a:blip r:embed="rIdImage{id}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>
<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr>
</pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    #[test]
    fn report_contains_gost_layout_native_equations_and_png() {
        let mut sheet = report::example_sheet();
        sheet.add(
            crate::model::Kind::Math,
            25.0,
            195.0,
            "q_1 := sqrt(4)/(1+1)^2 =",
        );
        sheet.add(
            crate::model::Kind::Math,
            25.0,
            240.0,
            "x^2-5*x+6 -> solve, x",
        );
        sheet.add(crate::model::Kind::Math, 25.0, 285.0, "identity(7) =");
        let bytes = export_sheet_docx(
            &sheet,
            &DocxExportOptions {
                gost_style: true,
                include_plots: true,
                title: Some("Отчёт".into()),
            },
        )
        .unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut text = String::new();
        zip.by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert!(
            text.contains("w:left=\"1701\"")
                && text.contains("<w:tbl>")
                && text.contains("<m:oMath>")
                && text.contains("<m:f><m:num>")
                && text.contains("<m:sSub>")
                && text.contains("<m:sSup>")
                && text.contains("<m:rad>")
                && text.contains("<m:m>")
                && text.contains("> = </m:t>")
                && text.contains("> → </m:t>")
                && text.contains("<w:t>(1)</w:t>")
                && text.contains("w:val=\"center\" w:pos=\"4677\"")
                && text.contains("w:val=\"right\" w:pos=\"9355\"")
                && !text.contains(":=")
                && text.contains("&amp;")
                && text.contains("&lt;")
        );
        assert!(crate::xmcd::parse_xml(&text).is_ok());
        text.clear();
        zip.by_name("word/styles.xml")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert!(
            text.contains("Times New Roman")
                && text.contains("w:firstLine=\"709\"")
                && text.contains("w:line=\"360\"")
                && text.contains("w:before=\"420\" w:after=\"420\"")
        );
        let mut png = Vec::new();
        zip.by_name("word/media/image1.png")
            .unwrap()
            .read_to_end(&mut png)
            .unwrap();
        assert_eq!(image::load_from_memory(&png).unwrap().width(), 800);
        text.clear();
        zip.by_name("word/footer1.xml")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert!(text.contains("w:instr=\" PAGE \"") && text.contains("w:val=\"center\""));
    }

    #[test]
    fn plain_word_export_keeps_equations_and_string_contents() {
        let mut sheet = Sheet::default();
        sheet.add(
            crate::model::Kind::Math,
            25.0,
            25.0,
            "s := \"keep := literal\"",
        );
        sheet.add(
            crate::model::Kind::Math,
            25.0,
            55.0,
            "f(x) := prog(y <- x^2; y + 1)",
        );
        let bytes = export_sheet_docx(
            &sheet,
            &DocxExportOptions {
                gost_style: false,
                include_plots: false,
                title: None,
            },
        )
        .unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut text = String::new();
        zip.by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text.matches(":=").count(), 1);
        assert!(text.contains("keep := literal") && text.contains("<m:sSup>"));
        assert!(!text.contains("<w:t>(1)</w:t>"));
        assert!(zip.by_name("word/footer1.xml").is_err());
        assert!(zip.by_name("word/settings.xml").is_err());
    }

    #[test]
    fn worksheet_headings_build_an_updateable_linked_toc_at_its_marker() {
        let mut sheet = Sheet::default();
        sheet.add(crate::model::Kind::Text, 20.0, 20.0,
            "Текст перед оглавлением\n# Содержание\n# Введение\n## Исходные данные\n### Число A & B\n#без пробела\n# Заключение");
        let bytes = export_sheet_docx(
            &sheet,
            &DocxExportOptions {
                gost_style: true,
                include_plots: false,
                title: None,
            },
        )
        .unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut document = String::new();
        zip.by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut document)
            .unwrap();
        assert_eq!(document.matches("СОДЕРЖАНИЕ").count(), 1);
        assert!(
            document.find("Текст перед оглавлением").unwrap()
                < document.find("СОДЕРЖАНИЕ").unwrap()
        );
        assert!(document.contains(r#"TOC \o "1-3" \h \z"#));
        assert_eq!(document.matches("w:fldCharType=\"begin\"").count(), 1);
        assert_eq!(document.matches("w:fldCharType=\"end\"").count(), 1);
        for id in 3..=5 {
            let level = id - 2;
            assert!(document.contains(&format!("w:val=\"Heading{level}\"")));
            assert!(document.contains(&format!("w:val=\"TOC{level}\"")));
            assert!(document.contains(&format!("w:anchor=\"_CalcNoteHeading{id}\"")));
            assert!(document.contains(&format!("w:name=\"_CalcNoteHeading{id}\"")));
        }
        assert_eq!(document.matches("<w:hyperlink ").count(), 4);
        assert_eq!(document.matches("#без пробела").count(), 1);
        assert_eq!(document.matches("Число A &amp; B").count(), 2);
        let mut settings = String::new();
        zip.by_name("word/settings.xml")
            .unwrap()
            .read_to_string(&mut settings)
            .unwrap();
        assert!(settings.contains(r#"<w:updateFields w:val="true"/>"#));
        let mut styles = String::new();
        zip.by_name("word/styles.xml")
            .unwrap()
            .read_to_string(&mut styles)
            .unwrap();
        assert!(styles.contains(r#"w:outlineLvl w:val="2""#));
        assert!(styles.contains(r#"w:leader="dot""#));
    }
}
