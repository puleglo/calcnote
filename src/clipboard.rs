//! Text and XML representations of worksheet clipboard regions.

use crate::{
    math::{self, Expr, Stmt},
    model::{Calc, Kind, Region, Sheet},
    report::{self, Block},
};
use std::{collections::HashSet, fmt::Write};

const SMATH: &str = "http://smath.info/schemas/worksheet/1.0";
const WORKSHEET: &str = "http://schemas.mathsoft.com/worksheet30";
const MATH: &str = "http://schemas.mathsoft.com/math30";

fn selected<'a>(sheet: &'a Sheet, ids: &[u64]) -> impl Iterator<Item = &'a Region> + use<'a> {
    let ids: HashSet<_> = ids.iter().copied().collect();
    sheet
        .order()
        .into_iter()
        .filter_map(move |id| ids.contains(&id).then(|| sheet.get(id)).flatten())
}

pub fn regions_to_plain_text(sheet: &Sheet, calc: &Calc, ids: &[u64]) -> String {
    selected(sheet, ids)
        .map(|r| match r.kind {
            Kind::Text => r.text.clone(),
            Kind::Image => "[Изображение]".into(),
            Kind::Plot => format!("[График: {}]", r.plot.as_ref().map_or("", |p| &p.ys)),
            Kind::Math => match report::formula(r, sheet.decimals, calc.results.get(&r.id)) {
                Block::Formula {
                    mut text, table, ..
                } => {
                    if let Some(rows) = table {
                        for row in rows {
                            text.push('\n');
                            text.push_str(&row.join("\t"));
                        }
                    }
                    text
                }
                _ => unreachable!(),
            },
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn selection_sheet(sheet: &Sheet, ids: &[u64]) -> Sheet {
    let mut regions: Vec<_> = selected(sheet, ids).cloned().collect();
    let x = regions.iter().map(|r| r.x).fold(f32::INFINITY, f32::min);
    let y = regions.iter().map(|r| r.y).fold(f32::INFINITY, f32::min);
    for r in &mut regions {
        r.x += 25.0 - x;
        r.y += 25.0 - y;
    }
    Sheet { version: sheet.version, decimals: sheet.decimals, regions, cache: None }
}

pub fn regions_to_xmcd(sheet: &Sheet, ids: &[u64]) -> String {
    crate::xmcd::export_xmcd(&selection_sheet(sheet, ids))
}

pub fn regions_to_smath_xml(sheet: &Sheet, ids: &[u64]) -> String {
    let mut out = format!("<regions xmlns=\"{SMATH}\">");
    for r in selection_sheet(sheet, ids).regions {
        let _ = write!(
            out,
            "<region left=\"{}\" top=\"{}\" width=\"{}\" height=\"24\">",
            r.x,
            r.y,
            r.width.unwrap_or(200.0)
        );
        if r.kind == Kind::Math {
            let mut xml = String::new();
            if let Ok(stmt) = math::parse_stmt(&r.text)
                && smath_statement(&mut xml, &stmt).is_some()
            {
                out.push_str(&xml);
                out.push_str("</region>");
                continue;
            }
        }
        let text = match r.kind {
            Kind::Plot => format!("[График: {}]", r.plot.as_ref().map_or("", |p| &p.ys)),
            Kind::Image => "[Изображение]".into(),
            _ => r.text,
        };
        out.push_str("<text lang=\"rus\">");
        for line in text.split('\n') {
            let _ = write!(out, "<p>{}</p>", crate::xmcd::xml_escape(line));
        }
        out.push_str("</text></region>");
    }
    out.push_str("</regions>");
    out
}

pub fn regions_to_smath_worksheet(sheet: &Sheet, ids: &[u64]) -> String {
    wrap_xml(&regions_to_smath_xml(sheet, ids), SMATH, "", false)
}

fn token(out: &mut String, kind: &str, args: Option<usize>, text: &str) {
    let _ = write!(out, "<e type=\"{kind}\"");
    if let Some(args) = args {
        let _ = write!(out, " args=\"{args}\"");
    }
    let _ = write!(out, ">{}</e>", crate::xmcd::xml_escape(text));
}

fn smath_statement(out: &mut String, stmt: &Stmt) -> Option<()> {
    out.push_str("<math><input>");
    let (show, unit) = match stmt {
        Stmt::Define {
            name,
            expr,
            show,
            unit,
        }
        | Stmt::IndexDefine {
            name,
            expr,
            show,
            unit,
            ..
        } => {
            token(out, "operand", None, name);
            if let Stmt::IndexDefine { indices, .. } = stmt {
                for index in indices {
                    rpn(out, index)?;
                }
                token(out, "function", Some(indices.len() + 1), "el");
            }
            rpn(out, expr)?;
            token(out, "operator", Some(2), ":");
            (*show, unit.as_ref())
        }
        Stmt::Func { name, params, expr } => {
            for name in params {
                token(out, "operand", None, name);
            }
            token(out, "function", Some(params.len()), name);
            rpn(out, expr)?;
            token(out, "operator", Some(2), ":");
            (false, None)
        }
        Stmt::Eval { expr, unit } => {
            rpn(out, expr)?;
            (true, unit.as_ref())
        }
        Stmt::Bare(expr) => {
            rpn(out, expr)?;
            (false, None)
        }
        Stmt::MultiDefine { .. } | Stmt::SymEval { .. } => return None,
    };
    out.push_str("</input>");
    if let Some(unit) = unit {
        out.push_str("<contract>");
        rpn(out, unit)?;
        out.push_str("</contract>");
    }
    if show {
        out.push_str("<result action=\"numeric\"/>");
    }
    out.push_str("</math>");
    Some(())
}

fn rpn(out: &mut String, expr: &Expr) -> Option<()> {
    let (kind, args, value) = match expr {
        Expr::Num(n) => ("operand", None, n.to_string()),
        Expr::Imag(n) => ("operand", None, format!("{n}i")),
        Expr::Var(name) => ("operand", None, name.clone()),
        Expr::Str(s) => ("operand", None, math::quote_string(s)),
        Expr::Neg(e) | Expr::Fact(e) | Expr::Abs(e) | Expr::Paren(e) => {
            rpn(out, e)?;
            match expr {
                Expr::Neg(_) => ("operator", Some(1), "-".into()),
                Expr::Fact(_) => ("operator", Some(1), "!".into()),
                Expr::Abs(_) => ("operator", Some(1), "|".into()),
                _ => ("bracket", None, "()".into()),
            }
        }
        Expr::Bin(_, a, b) | Expr::ImplMul(a, b) | Expr::Pow(a, b) | Expr::Cmp(_, a, b) => {
            rpn(out, a)?;
            rpn(out, b)?;
            let op = match expr {
                Expr::Bin(op, ..) => op.to_string(),
                Expr::Pow(..) => "^".into(),
                Expr::Cmp(op, ..) => (*op).into(),
                _ => "*".into(),
            };
            ("operator", Some(2), op)
        }
        Expr::Call(name, args) => {
            for arg in args {
                rpn(out, arg)?;
            }
            ("function", Some(args.len()), name.clone())
        }
        Expr::Matrix(rows) => {
            let cols = rows.first()?.len();
            for value in rows.iter().flatten() {
                rpn(out, value)?;
            }
            token(out, "operand", None, &rows.len().to_string());
            token(out, "operand", None, &cols.to_string());
            ("function", Some(rows.len() * cols + 2), "mat".into())
        }
        Expr::Index(base, indices) => {
            rpn(out, base)?;
            for index in indices {
                rpn(out, index)?;
            }
            ("function", Some(indices.len() + 1), "el".into())
        }
        Expr::Range(..) | Expr::Program(..) => return None,
    };
    token(out, kind, args, &value);
    Some(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteOrigin {
    SmathXml,
    MathcadXml,
    NumericTable,
    MathExpression,
    PlainText,
}

pub struct ParsedPaste {
    pub origin: PasteOrigin,
    pub regions: Vec<Region>,
}

pub fn parse_pasted(raw: &str) -> ParsedPaste {
    use PasteOrigin::*;
    let xml = raw.trim().trim_start_matches('\u{feff}');
    let xml = xml
        .strip_prefix("<?xml")
        .and_then(|s| s.split_once("?>"))
        .map_or(xml, |(_, tail)| tail.trim_start());
    if xml.starts_with('<') {
        let smath = xml.contains("smath.info")
            || xml.contains("<math><input>")
            || xml.contains("type=\"operand\"");
        let mathcad = [
            "mathsoft.com",
            "ptc.com/mathcad",
            "<ml:define",
            "<ml:eval",
            "<ml:apply",
            "<ml:symEval",
        ]
        .iter()
        .any(|needle| xml.contains(needle));
        if smath
            && let Ok(sheet) = crate::smath::import_sm(&wrap_xml(xml, SMATH, "", false))
            && !sheet.regions.is_empty()
        {
            return ParsedPaste {
                origin: SmathXml,
                regions: sheet.regions,
            };
        }
        if mathcad
            && let Ok(sheet) = crate::xmcd::import_xmcd(&wrap_xml(xml, WORKSHEET, MATH, true))
            && !sheet.regions.is_empty()
        {
            return ParsedPaste {
                origin: MathcadXml,
                regions: sheet.regions,
            };
        }
    }
    let plain = raw.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<_> = plain.lines().filter(|s| !s.trim().is_empty()).collect();
    if let Some(matrix) = numeric_table(&lines) {
        return single(NumericTable, Kind::Math, &matrix);
    }
    if let [line] = lines.as_slice() {
        let formula = normalize_math(line.trim());
        if math::parse_stmt(&formula).is_ok_and(|stmt| match stmt {
            Stmt::Bare(expr) => !matches!(expr, Expr::Str(_)) && !only_words(&expr),
            _ => true,
        }) {
            return single(MathExpression, Kind::Math, &formula);
        }
    }
    single(PlainText, Kind::Text, &plain)
}

fn only_words(expr: &Expr) -> bool {
    match expr {
        Expr::Var(_) => true,
        Expr::ImplMul(a, b) => only_words(a) && only_words(b),
        _ => false,
    }
}

fn wrap_xml(xml: &str, ns: &str, math: &str, mathcad: bool) -> String {
    let tag = xml
        .trim_start_matches('<')
        .split([' ', '\n', '\r', '\t', '>'])
        .next()
        .unwrap_or("")
        .rsplit(':')
        .next()
        .unwrap_or("");
    if tag == "worksheet" {
        return xml.to_owned();
    }
    let body = match tag {
        "regions" => xml.to_owned(),
        "region" => format!("<regions>{xml}</regions>"),
        _ if mathcad => {
            format!("<regions><region left=\"25\" top=\"25\"><math>{xml}</math></region></regions>")
        }
        _ => format!("<regions>{xml}</regions>"),
    };
    let math_ns = if math.is_empty() {
        String::new()
    } else {
        format!(" xmlns:ml=\"{math}\"")
    };
    format!("<worksheet xmlns=\"{ns}\"{math_ns}>{body}</worksheet>")
}

fn numeric_table(lines: &[&str]) -> Option<String> {
    if lines.len() < 2 {
        return None;
    }
    let tabs = lines[0].contains('\t');
    let mut width = 0;
    let mut rows = Vec::new();
    for line in lines {
        let cells: Vec<_> = if tabs {
            line.split('\t').collect()
        } else {
            line.split_whitespace().collect()
        };
        if cells.len() < 2 || (width != 0 && width != cells.len()) {
            return None;
        }
        width = cells.len();
        let mut row = Vec::new();
        for cell in cells {
            let cell = cell.trim().replace('−', "-");
            let cell = if tabs { cell.replace(',', ".") } else { cell };
            let n = cell.parse::<f64>().ok()?.is_finite().then_some(cell)?;
            row.push(n);
        }
        rows.push(row.join(", "));
    }
    Some(format!("[{}]", rows.join("; ")))
}

fn normalize_math(line: &str) -> String {
    let mut quoted = false;
    let mut escape = false;
    let mut out = String::new();
    for c in line.chars() {
        if quoted {
            out.push(c);
            if c == '"' && !escape {
                quoted = false;
            }
            escape = c == '\\' && !escape;
        } else {
            match c {
                '"' => {
                    quoted = true;
                    out.push(c);
                }
                '−' | '–' => out.push('-'),
                '×' | '·' => out.push('*'),
                '÷' => out.push('/'),
                '≤' => out.push_str("<="),
                '≥' => out.push_str(">="),
                '≠' => out.push_str("!="),
                '→' => out.push_str("->"),
                '²' => out.push_str("^2"),
                '³' => out.push_str("^3"),
                _ => out.push(c),
            }
        }
    }
    out
}

pub fn plain_paste(raw: &str) -> ParsedPaste {
    single(
        PasteOrigin::PlainText,
        Kind::Text,
        &raw.replace("\r\n", "\n").replace('\r', "\n"),
    )
}

fn single(origin: PasteOrigin, kind: Kind, text: &str) -> ParsedPaste {
    let mut sheet = Sheet::default();
    if !text.trim().is_empty() {
        sheet.add(kind, 25.0, 25.0, text);
    }
    ParsedPaste {
        origin,
        regions: sheet.regions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_includes_results_and_tsv() {
        let mut sheet = Sheet::default();
        let ids = [
            sheet.add(Kind::Text, 50.0, 10.0, "Расчёт"),
            sheet.add(Kind::Math, 50.0, 40.0, "a := 5"),
            sheet.add(Kind::Math, 50.0, 70.0, "a/2 ="),
            sheet.add(Kind::Math, 50.0, 100.0, "[1, 2; 3, 4] ="),
            sheet.add(Kind::Math, 50.0, 130.0, "1/2+1/3 ->"),
            sheet.add(Kind::Plot, 50.0, 160.0, ""),
            sheet.add(Kind::Image, 50.0, 190.0, ""),
        ];
        let calc = crate::model::calculate_in_dir(&sheet, None);
        let plain = regions_to_plain_text(&sheet, &calc, &ids);
        for expected in [
            "Расчёт",
            "a := 5",
            "a/2 = 2.5",
            "1\t2\n3\t4",
            "→",
            "[График:",
            "[Изображение]",
        ] {
            assert!(
                plain.contains(expected),
                "{expected:?} missing in {plain:?}"
            );
        }
    }

    #[test]
    fn serialized_xml_round_trips_in_reading_order() {
        let mut sheet = Sheet::default();
        let math = sheet.add(Kind::Math, 100.0, 150.0, "a := sin(2) + 3^2");
        let text = sheet.add(Kind::Text, 80.0, 80.0, "Текст & <tag>\nДва");
        for (origin, xml) in [
            (
                PasteOrigin::SmathXml,
                regions_to_smath_xml(&sheet, &[math, text]),
            ),
            (
                PasteOrigin::MathcadXml,
                regions_to_xmcd(&sheet, &[math, text]),
            ),
        ] {
            let pasted = parse_pasted(&xml);
            assert_eq!(pasted.origin, origin);
            let [a, b] = pasted.regions.as_slice() else {
                panic!("{xml}");
            };
            assert_eq!(
                (a.kind, a.text.as_str()),
                (Kind::Text, "Текст & <tag>\nДва")
            );
            assert_eq!(b.kind, Kind::Math);
            assert!(
                b.text.contains("a :=") && b.text.contains("sin(2)"),
                "{}",
                b.text
            );
            assert!((a.x - 25.0).abs() < 0.1);
        }
    }

    #[test]
    fn detects_external_fragments_tables_math_and_prose() {
        for (raw, origin, kind, expected) in [
            (
                r#"<regions><region><math><input><e type="operand">2</e><e type="operand">3</e><e type="operator" args="2">+</e></input></math></region></regions>"#,
                PasteOrigin::SmathXml,
                Kind::Math,
                "2 + 3",
            ),
            (
                r#"<region><math><ml:define><ml:id>x</ml:id><ml:real>2</ml:real></ml:define></math></region>"#,
                PasteOrigin::MathcadXml,
                Kind::Math,
                "x := 2",
            ),
            (
                "1,5\t2,5\n3,0\t4,0",
                PasteOrigin::NumericTable,
                Kind::Math,
                "[1.5, 2.5; 3.0, 4.0]",
            ),
            (
                "x := 2 × 3 − 1",
                PasteOrigin::MathExpression,
                Kind::Math,
                "x := 2 * 3 - 1",
            ),
            (
                "Русский текст\r\nЕщё строка",
                PasteOrigin::PlainText,
                Kind::Text,
                "Русский текст\nЕщё строка",
            ),
        ] {
            let parsed = parse_pasted(raw);
            assert_eq!(parsed.origin, origin, "{raw}");
            assert_eq!(parsed.regions.len(), 1);
            assert_eq!(
                (parsed.regions[0].kind, parsed.regions[0].text.as_str()),
                (kind, expected)
            );
        }
    }
}
