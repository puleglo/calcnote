//! SMath Studio (`.sm`) XML import.
//!
//! Parses SMath Studio `.sm` worksheets into CalcNote's [`Sheet`] using
//! [`crate::xmcd::parse_xml`] and an RPN-to-AST translator for `<math>`,
//! `<plot>`, `<text>`, `<picture>`, and nested `<area>` regions.

use crate::model::{ImageSpec, Kind, PlotSpec, Region, Sheet};
use crate::xmcd::{base64_decode, parse_xml, XmlChild, XmlElem};

/// Import an SMath Studio `.sm` XML string into a [`Sheet`].
pub fn import_sm(xml: &str) -> Result<Sheet, String> {
    let root = parse_xml(xml)?;
    let ws = if root.name == "worksheet" {
        &root
    } else {
        root.find_descendant("worksheet")
            .ok_or_else(|| "missing <worksheet> root element".to_string())?
    };

    let (decimals, origin) = parse_settings(ws);

    let regions_el = ws
        .child("regions")
        .or_else(|| ws.find_descendant("regions"))
        .ok_or_else(|| "missing <regions> element".to_string())?;

    let mut raw = Vec::new();
    collect_regions(regions_el, 0.0, 0.0, &mut raw);

    raw.sort_by(|a, b| {
        a.top
            .partial_cmp(&b.top)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.left.partial_cmp(&b.left).unwrap_or(std::cmp::Ordering::Equal))
    });

    let min_y = raw.iter().map(|r| r.top).fold(f32::INFINITY, f32::min);
    let shift = if origin.is_some() && min_y < 24.0 { 24.0 } else { 0.0 };

    let mut sheet = Sheet {
        version: 1,
        decimals,
        regions: Vec::with_capacity(raw.len() + usize::from(origin.is_some())),
        cache: None,
    };

    let mut next_id = 1u64;
    if let Some(ao) = origin {
        sheet.regions.push(Region {
            id: next_id,
            kind: Kind::Math,
            x: 20.0,
            y: 4.0,
            text: format!("ORIGIN := {ao}"),
            plot: None,
            image: None,
            width: None,
            decimals: None,
            disable_calc: None,
        });
        next_id += 1;
    }

    for r in raw {
        sheet.regions.push(Region {
            id: next_id,
            kind: r.kind,
            x: r.left.max(0.0),
            y: r.top.max(0.0) + shift,
            text: r.text,
            plot: r.plot,
            image: r.image,
            width: r.width,
            decimals: r.decimals,
            disable_calc: r.disable_calc,
        });
        next_id += 1;
    }

    Ok(sheet)
}

// ---------------------------------------------------------------------------
// Settings & Region Collection
// ---------------------------------------------------------------------------

fn parse_settings(ws: &XmlElem) -> (usize, Option<String>) {
    let mut decimals = 3usize;
    let mut origin: Option<String> = None;

    let Some(settings) = ws.child("settings") else {
        return (decimals, origin);
    };

    let mut search_elems: Vec<&XmlElem> = Vec::new();
    if let Some(calc) = settings.child("calculation").or_else(|| settings.find_descendant("calculation")) {
        search_elems.push(calc);
    }
    if let Some(pres) = settings.child("presentation").or_else(|| settings.find_descendant("presentation")) {
        search_elems.push(pres);
    }
    search_elems.push(settings);

    for el in &search_elems {
        for key in ["precision", "decimalPlaces"] {
            if let Some(v) = el.attr(key).and_then(|s| s.trim().parse::<usize>().ok()) {
                decimals = v.min(15);
                break;
            }
            if let Some(child) = el.child(key) {
                if let Some(v) = child.text_content().trim().parse::<usize>().ok() {
                    decimals = v.min(15);
                    break;
                }
            }
        }
        if decimals != 3 {
            break;
        }
    }

    for el in &search_elems {
        for key in ["origin", "indexOrigin"] {
            let val = el
                .attr(key)
                .map(|s| s.trim().to_string())
                .or_else(|| el.child(key).map(|c| c.text_content().trim().to_string()));
            if let Some(v) = val {
                if !v.is_empty() && v != "0" {
                    origin = Some(v);
                    break;
                }
            }
        }
        if origin.is_some() {
            break;
        }
    }

    (decimals, origin)
}

struct RawRegion {
    left: f32,
    top: f32,
    kind: Kind,
    text: String,
    plot: Option<PlotSpec>,
    image: Option<ImageSpec>,
    width: Option<f32>,
    decimals: Option<usize>,
    disable_calc: Option<bool>,
}

fn attr_f32(el: &XmlElem, key: &str) -> Option<f32> {
    el.attr(key)
        .and_then(|s| s.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite())
}

fn collect_regions(container: &XmlElem, off_x: f32, off_y: f32, out: &mut Vec<RawRegion>) {
    for child in container.elems() {
        match child.name.as_str() {
            "region" => {
                let left = off_x + attr_f32(child, "left").unwrap_or(0.0);
                let top = off_y + attr_f32(child, "top").unwrap_or(0.0);
                let width_opt = attr_f32(child, "width").filter(|v| *v > 0.0);
                let height_opt = attr_f32(child, "height").filter(|v| *v > 0.0);
                let reg_font_size = attr_f32(child, "fontSize").or_else(|| attr_f32(child, "font-size"));

                for inner in child.elems() {
                    match inner.name.as_str() {
                        "area" => {
                            let ax = left + attr_f32(inner, "left").unwrap_or(0.0);
                            let ay = top + attr_f32(inner, "top").unwrap_or(0.0);
                            collect_regions(inner, ax, ay, out);
                        }
                        "regions" => {
                            collect_regions(inner, left, top, out);
                        }
                        "math" => {
                            if let Some(r) = parse_math_region(inner, left, top) {
                                out.push(r);
                            }
                        }
                        "text" => {
                            let text_w = attr_f32(inner, "width")
                                .filter(|v| *v > 0.0)
                                .or(width_opt);
                            let md = parse_text_region(inner, reg_font_size);
                            if !md.is_empty() {
                                out.push(RawRegion {
                                    left,
                                    top,
                                    kind: Kind::Text,
                                    text: md,
                                    plot: None,
                                    image: None,
                                    width: text_w,
                                    decimals: None,
                                    disable_calc: None,
                                });
                            }
                        }
                        "plot" => {
                            let spec = parse_plot_region(inner, width_opt, height_opt);
                            out.push(RawRegion {
                                left,
                                top,
                                kind: Kind::Plot,
                                text: String::new(),
                                plot: Some(spec),
                                image: None,
                                width: None,
                                decimals: None,
                                disable_calc: None,
                            });
                        }
                        "picture" => {
                            if let Some(r) = parse_picture_region(inner, left, top, width_opt, height_opt) {
                                out.push(r);
                            }
                        }
                        _ => {}
                    }
                }
            }
            "area" => {
                let ax = off_x + attr_f32(child, "left").unwrap_or(0.0);
                let ay = off_y + attr_f32(child, "top").unwrap_or(0.0);
                collect_regions(child, ax, ay, out);
            }
            "regions" => {
                collect_regions(child, off_x, off_y, out);
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Math Region & RPN Parser
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum SmExpr {
    Num(String),
    Ident(String),
    Str(String),
    Paren(Box<SmExpr>),
    Neg(Box<SmExpr>),
    Fact(Box<SmExpr>),
    Abs(Box<SmExpr>),
    Bin(&'static str, Box<SmExpr>, Box<SmExpr>),
    Assign {
        lhs: Box<SmExpr>,
        rhs: Box<SmExpr>,
    },
    Index(Box<SmExpr>, Vec<SmExpr>),
    Call(String, Vec<SmExpr>),
    Matrix(Vec<Vec<SmExpr>>),
    Range(Box<SmExpr>, Option<Box<SmExpr>>, Box<SmExpr>),
    Line(Vec<SmExpr>),
    Sys(Vec<SmExpr>),
    For3 {
        var: Box<SmExpr>,
        range: Box<SmExpr>,
        body: Box<SmExpr>,
    },
    For4 {
        init: Box<SmExpr>,
        cond: Box<SmExpr>,
        step: Box<SmExpr>,
        body: Box<SmExpr>,
    },
    While(Box<SmExpr>, Box<SmExpr>),
    If {
        cond: Box<SmExpr>,
        t: Box<SmExpr>,
        f: Option<Box<SmExpr>>,
    },
    Return(Box<SmExpr>),
}

fn parse_math_region(math_el: &XmlElem, left: f32, top: f32) -> Option<RawRegion> {
    let input_el = math_el.child("input")?;
    let expr = parse_rpn_elem(input_el)?;

    let has_result = math_el.child("result").is_some();
    let contract_unit = math_el
        .child("contract")
        .and_then(parse_rpn_elem)
        .map(|u| format_expr(&u, false))
        .filter(|s| !s.is_empty());

    let is_func_def = matches!(
        &expr,
        SmExpr::Assign { lhs, .. } if matches!(unwrap_paren(lhs), SmExpr::Call(..))
    );

    let mut text = format_top_stmt(&expr);
    if text.is_empty() {
        return None;
    }

    if !is_func_def && (has_result || contract_unit.is_some()) {
        match contract_unit {
            Some(u) => {
                text.push_str(" = ");
                text.push_str(&u);
            }
            None => {
                text.push_str(" =");
            }
        }
    }

    let reg_decimals = ["decimalPlaces", "precision"]
        .iter()
        .find_map(|k| {
            math_el
                .attr(k)
                .or_else(|| math_el.child("result").and_then(|r| r.attr(k)))
                .and_then(|s| s.trim().parse::<usize>().ok())
        })
        .map(|p| p.min(15));

    let disable_calc = math_el
        .attr("disableCalculation")
        .or_else(|| math_el.attr("disable-calc"))
        .map(|v| v.trim().eq_ignore_ascii_case("true"))
        .filter(|&b| b);

    Some(RawRegion {
        left,
        top,
        kind: Kind::Math,
        text,
        plot: None,
        image: None,
        width: None,
        decimals: reg_decimals,
        disable_calc,
    })
}

fn parse_rpn_elem(container: &XmlElem) -> Option<SmExpr> {
    let mut stack: Vec<SmExpr> = Vec::new();
    for tok in container.elems() {
        if tok.name != "e" {
            continue;
        }
        let kind = tok.attr("type").unwrap_or("").trim();
        let style = tok.attr("style").unwrap_or("").trim();
        let raw_text = tok.text_content();
        let text = raw_text.trim();

        match kind {
            "operand" => {
                if style.eq_ignore_ascii_case("string") {
                    if text.starts_with('"') && text.ends_with('"') && text.len() >= 2 {
                        stack.push(SmExpr::Str(text.to_string()));
                    } else {
                        stack.push(SmExpr::Str(format!("\"{text}\"")));
                    }
                } else if text.starts_with('"') && text.ends_with('"') && text.len() >= 2 {
                    stack.push(SmExpr::Str(text.to_string()));
                } else if style.eq_ignore_ascii_case("unit") || text.starts_with('\'') {
                    let is_unit_style = style.eq_ignore_ascii_case("unit") || text.starts_with('\'');
                    let u = normalize_unit(text, is_unit_style);
                    stack.push(SmExpr::Ident(u));
                } else if looks_like_number(text) {
                    stack.push(SmExpr::Num(text.to_string()));
                } else {
                    stack.push(SmExpr::Ident(normalize_ident(text)));
                }
            }
            "bracket" => {
                if let Some(top) = stack.pop() {
                    if matches!(top, SmExpr::Paren(_)) {
                        stack.push(top);
                    } else {
                        stack.push(SmExpr::Paren(Box::new(top)));
                    }
                }
            }
            "operator" => {
                let args_n = tok
                    .attr("args")
                    .and_then(|s| s.trim().parse::<usize>().ok())
                    .unwrap_or(2);
                let mut popped = pop_n(&mut stack, args_n);
                match popped.len() {
                    1 => {
                        let a = popped.pop().unwrap();
                        let expr = match text {
                            "-" | "−" => SmExpr::Neg(Box::new(a)),
                            "+" => a,
                            "!" => SmExpr::Fact(Box::new(a)),
                            "|" | "abs" => SmExpr::Abs(Box::new(a)),
                            "√" | "sqrt" => SmExpr::Call("sqrt".into(), vec![a]),
                            "¬" | "not" => SmExpr::Call("¬".into(), vec![a]),
                            other => SmExpr::Call(normalize_ident(other), vec![a]),
                        };
                        stack.push(expr);
                    }
                    2 => {
                        let rhs = popped.pop().unwrap();
                        let lhs = popped.pop().unwrap();
                        let expr = match text {
                            ":" | ":=" | "≔" | "<-" | "←" => SmExpr::Assign {
                                lhs: Box::new(lhs),
                                rhs: Box::new(rhs),
                            },
                            "=" | "≡" | "==" => SmExpr::Bin("==", Box::new(lhs), Box::new(rhs)),
                            "≠" | "!=" => SmExpr::Bin("!=", Box::new(lhs), Box::new(rhs)),
                            "≤" | "<=" => SmExpr::Bin("<=", Box::new(lhs), Box::new(rhs)),
                            "≥" | ">=" => SmExpr::Bin(">=", Box::new(lhs), Box::new(rhs)),
                            "<" => SmExpr::Bin("<", Box::new(lhs), Box::new(rhs)),
                            ">" => SmExpr::Bin(">", Box::new(lhs), Box::new(rhs)),
                            "&" | "&&" | "∧" => SmExpr::Bin("&&", Box::new(lhs), Box::new(rhs)),
                            "|" | "||" | "∨" => SmExpr::Bin("||", Box::new(lhs), Box::new(rhs)),
                            "+" => SmExpr::Bin("+", Box::new(lhs), Box::new(rhs)),
                            "-" | "−" => SmExpr::Bin("-", Box::new(lhs), Box::new(rhs)),
                            "*" | "·" | "×" => SmExpr::Bin("*", Box::new(lhs), Box::new(rhs)),
                            "/" | "÷" => SmExpr::Bin("/", Box::new(lhs), Box::new(rhs)),
                            "^" | "**" => SmExpr::Bin("^", Box::new(lhs), Box::new(rhs)),
                            ".." | "range" => SmExpr::Range(Box::new(lhs), None, Box::new(rhs)),
                            "el" => SmExpr::Index(Box::new(lhs), vec![rhs]),
                            "√" => SmExpr::Call("nthroot".into(), vec![rhs, lhs]),
                            other => SmExpr::Call(normalize_ident(other), vec![lhs, rhs]),
                        };
                        stack.push(expr);
                    }
                    n if n >= 3 && text == "el" => {
                        let base = popped.remove(0);
                        stack.push(SmExpr::Index(Box::new(base), popped));
                    }
                    _ => {
                        stack.push(SmExpr::Call(normalize_ident(text), popped));
                    }
                }
            }
            "function" => {
                let args_n = tok
                    .attr("args")
                    .and_then(|s| s.trim().parse::<usize>().ok())
                    .unwrap_or(1);
                let mut args = pop_n(&mut stack, args_n);
                let expr = build_function_expr(text, &mut args);
                stack.push(expr);
            }
            _ => {}
        }
    }
    stack.pop()
}

fn pop_n(stack: &mut Vec<SmExpr>, n: usize) -> Vec<SmExpr> {
    let take = n.min(stack.len());
    let split_at = stack.len() - take;
    stack.split_off(split_at)
}

fn unwrap_paren(mut e: &SmExpr) -> &SmExpr {
    while let SmExpr::Paren(inner) = e {
        e = inner;
    }
    e
}

fn expr_usize(e: &SmExpr) -> Option<usize> {
    match unwrap_paren(e) {
        SmExpr::Num(s) => s.trim().parse::<usize>().ok(),
        _ => None,
    }
}

fn build_function_expr(fname: &str, args: &mut Vec<SmExpr>) -> SmExpr {
    let args_owned = std::mem::take(args);
    match fname {
        "mat" => {
            if args_owned.len() >= 3 {
                let n = args_owned.len();
                if let (Some(rows), Some(cols)) = (expr_usize(&args_owned[n - 2]), expr_usize(&args_owned[n - 1])) {
                    if rows > 0 && cols > 0 && rows * cols + 2 == n {
                        let mut grid = Vec::with_capacity(rows);
                        for r in 0..rows {
                            let start = r * cols;
                            grid.push(args_owned[start..start + cols].to_vec());
                        }
                        return SmExpr::Matrix(grid);
                    }
                }
            }
            SmExpr::Call("mat".into(), args_owned)
        }
        "el" => {
            if args_owned.len() >= 2 {
                let mut it = args_owned.into_iter();
                let base = it.next().unwrap();
                let idxs: Vec<SmExpr> = it.collect();
                SmExpr::Index(Box::new(base), idxs)
            } else {
                SmExpr::Call("el".into(), args_owned)
            }
        }
        "line" => SmExpr::Line(args_owned),
        "sys" => {
            let n = args_owned.len();
            if n >= 3 {
                if let (Some(rows), Some(cols)) = (expr_usize(&args_owned[n - 2]), expr_usize(&args_owned[n - 1])) {
                    if rows > 0 && cols == 1 && rows + 2 == n {
                        return SmExpr::Sys(args_owned[..rows].to_vec());
                    }
                }
            }
            SmExpr::Sys(args_owned)
        }
        "if" => {
            if args_owned.len() == 3 {
                let mut it = args_owned.into_iter();
                SmExpr::If {
                    cond: Box::new(it.next().unwrap()),
                    t: Box::new(it.next().unwrap()),
                    f: Some(Box::new(it.next().unwrap())),
                }
            } else if args_owned.len() == 2 {
                let mut it = args_owned.into_iter();
                SmExpr::If {
                    cond: Box::new(it.next().unwrap()),
                    t: Box::new(it.next().unwrap()),
                    f: None,
                }
            } else {
                SmExpr::Call("if".into(), args_owned)
            }
        }
        "for" => {
            if args_owned.len() == 3 {
                let mut it = args_owned.into_iter();
                SmExpr::For3 {
                    var: Box::new(it.next().unwrap()),
                    range: Box::new(it.next().unwrap()),
                    body: Box::new(it.next().unwrap()),
                }
            } else if args_owned.len() == 4 {
                let mut it = args_owned.into_iter();
                SmExpr::For4 {
                    init: Box::new(it.next().unwrap()),
                    cond: Box::new(it.next().unwrap()),
                    step: Box::new(it.next().unwrap()),
                    body: Box::new(it.next().unwrap()),
                }
            } else {
                SmExpr::Call("for".into(), args_owned)
            }
        }
        "while" if args_owned.len() == 2 => {
            let mut it = args_owned.into_iter();
            SmExpr::While(Box::new(it.next().unwrap()), Box::new(it.next().unwrap()))
        }
        "return" if args_owned.len() == 1 => {
            SmExpr::Return(Box::new(args_owned.into_iter().next().unwrap()))
        }
        "range" => {
            if args_owned.len() == 2 {
                let mut it = args_owned.into_iter();
                SmExpr::Range(
                    Box::new(it.next().unwrap()),
                    None,
                    Box::new(it.next().unwrap()),
                )
            } else if args_owned.len() == 3 {
                let mut it = args_owned.into_iter();
                let a = it.next().unwrap();
                let b = it.next().unwrap();
                let step_next = it.next().unwrap();
                SmExpr::Range(Box::new(a), Some(Box::new(step_next)), Box::new(b))
            } else {
                SmExpr::Call("range".into(), args_owned)
            }
        }
        "product" => SmExpr::Call("prod".into(), args_owned),
        "diff" => {
            if args_owned.len() == 2 {
                let mut it = args_owned.into_iter();
                let expr = it.next().unwrap();
                let var = it.next().unwrap();
                SmExpr::Call("deriv".into(), vec![expr, var.clone(), var])
            } else {
                SmExpr::Call("deriv".into(), args_owned)
            }
        }
        "det" if args_owned.len() == 1 => {
            SmExpr::Abs(Box::new(args_owned.into_iter().next().unwrap()))
        }
        "transpose" if args_owned.len() == 1 => SmExpr::Bin(
            "^",
            Box::new(args_owned.into_iter().next().unwrap()),
            Box::new(SmExpr::Ident("T".into())),
        ),
        "eval" if args_owned.len() == 1 => args_owned.into_iter().next().unwrap(),
        "root" if args_owned.len() == 2 => {
            let mut it = args_owned.into_iter();
            SmExpr::Call(
                "root".into(),
                vec![it.next().unwrap(), it.next().unwrap(), SmExpr::Num("0".into())],
            )
        }
        _ => {
            let mapped = match fname {
                "log10" | "lg" => "log".to_string(),
                "tg" => "tan".to_string(),
                "ctg" => "cot".to_string(),
                "arctg" => "atan".to_string(),
                "arcctg" => "acot".to_string(),
                "arcsin" => "asin".to_string(),
                "arccos" => "acos".to_string(),
                "sh" => "sinh".to_string(),
                "ch" => "cosh".to_string(),
                "th" => "tanh".to_string(),
                "cth" => "coth".to_string(),
                "not" => "¬".to_string(),
                other => normalize_ident(other),
            };
            SmExpr::Call(mapped, args_owned)
        }
    }
}

fn looks_like_number(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let first = s.as_bytes()[0];
    (first.is_ascii_digit() || first == b'.') && s.parse::<f64>().is_ok()
}

fn normalize_ident(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed == "infinity" {
        return "∞".to_string();
    }
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if ch.is_alphanumeric() || ch == '_' || ch == '\'' || ch == '.' || ch == '°' || ch == '∞' || ch == '%' || ch == '¬' {
            out.push(ch);
        } else if ch.is_whitespace() {
            out.push('_');
        }
    }
    while out.ends_with('.') {
        out.pop();
    }
    if out.is_empty() {
        trimmed.to_string()
    } else {
        out
    }
}

fn normalize_unit(raw: &str, had_unit_marker: bool) -> String {
    let stripped = raw.trim().strip_prefix('\'').unwrap_or(raw.trim());
    match stripped {
        "°" | "deg" | "град" => "deg".into(),
        "rad" | "рад" => "rad".into(),
        "g" | "gr" | "гр" if had_unit_marker => "gm".into(),
        "l" | "л" => "L".into(),
        "ml" | "мл" => "mL".into(),
        "t" | "т" => "tonne".into(),
        "h" | "ч" => "hr".into(),
        "d" | "д" => "day".into(),
        "sec" | "с" => "s".into(),
        "мин" => "min".into(),
        "м" => "m".into(),
        "дм" => "dm".into(),
        "см" => "cm".into(),
        "мм" => "mm".into(),
        "км" => "km".into(),
        "мкм" => "um".into(),
        "нм" => "nm".into(),
        "кг" => "kg".into(),
        "мг" => "mg".into(),
        "Н" => "N".into(),
        "кН" => "kN".into(),
        "МН" => "MN".into(),
        "ГН" => "GN".into(),
        "Па" => "Pa".into(),
        "кПа" => "kPa".into(),
        "МПа" => "MPa".into(),
        "ГПа" => "GPa".into(),
        "Дж" | "дж" => "J".into(),
        "кДж" => "kJ".into(),
        "МДж" => "MJ".into(),
        "ГДж" => "GJ".into(),
        "Вт" => "W".into(),
        "мВт" => "mW".into(),
        "кВт" => "kW".into(),
        "МВт" => "MW".into(),
        "ГВт" => "GW".into(),
        "Гц" => "Hz".into(),
        "кГц" => "kHz".into(),
        "МГц" => "MHz".into(),
        "ГГц" => "GHz".into(),
        "К" => "K".into(),
        "А" => "A".into(),
        "мА" => "mA".into(),
        "кА" => "kA".into(),
        "В" => "V".into(),
        "мВ" => "mV".into(),
        "кВ" => "kV".into(),
        "Ом" | "Ohm" => "ohm".into(),
        "кОм" => "kΩ".into(),
        "МОм" => "MΩ".into(),
        "Ф" => "F".into(),
        "мкФ" => "uF".into(),
        "нФ" => "nF".into(),
        "пФ" => "pF".into(),
        "Гн" => "H".into(),
        "Тл" => "T".into(),
        "Вб" => "Wb".into(),
        "моль" => "mol".into(),
        "кд" => "cd".into(),
        "лм" => "lm".into(),
        "лк" => "lx".into(),
        "атм" => "atm".into(),
        "бар" => "bar".into(),
        "мбар" => "mbar".into(),
        "кгс" => "kgf".into(),
        "тс" => "tonnef".into(),
        "га" => "ha".into(),
        "кал" => "cal".into(),
        "эВ" => "eV".into(),
        "%" => "%".into(),
        other => normalize_ident(other),
    }
}

// ---------------------------------------------------------------------------
// AST Formatting to CalcNote Syntax
// ---------------------------------------------------------------------------

fn op_prec(op: &str) -> u8 {
    match op {
        ".." => 1,
        "||" => 2,
        "&&" => 3,
        "<" | ">" | "<=" | ">=" | "==" | "!=" => 4,
        "+" | "-" => 5,
        "*" | "/" => 6,
        "neg" => 7,
        "^" => 8,
        "post" => 9,
        _ => 10,
    }
}

fn expr_prec(e: &SmExpr) -> u8 {
    match e {
        SmExpr::Assign { .. } => 0,
        SmExpr::Range(..) => 1,
        SmExpr::Bin(op, ..) => op_prec(op),
        SmExpr::Neg(_) => 7,
        SmExpr::Fact(_) | SmExpr::Index(..) => 9,
        _ => 10,
    }
}

fn contains_prog_only(e: &SmExpr) -> bool {
    match e {
        SmExpr::Assign { .. }
        | SmExpr::Return(_)
        | SmExpr::For3 { .. }
        | SmExpr::For4 { .. }
        | SmExpr::While(..)
        | SmExpr::Line(_) => true,
        SmExpr::Paren(x) | SmExpr::Neg(x) | SmExpr::Fact(x) | SmExpr::Abs(x) => contains_prog_only(x),
        SmExpr::Bin(_, a, b) => contains_prog_only(a) || contains_prog_only(b),
        SmExpr::If { cond, t, f } => {
            contains_prog_only(cond)
                || contains_prog_only(t)
                || f.as_ref().is_some_and(|x| contains_prog_only(x))
        }
        SmExpr::Call(_, args) | SmExpr::Sys(args) => args.iter().any(contains_prog_only),
        SmExpr::Index(base, idxs) => contains_prog_only(base) || idxs.iter().any(contains_prog_only),
        SmExpr::Matrix(rows) => rows.iter().flatten().any(contains_prog_only),
        SmExpr::Range(a, s, b) => {
            contains_prog_only(a)
                || s.as_ref().is_some_and(|x| contains_prog_only(x))
                || contains_prog_only(b)
        }
        SmExpr::Num(_) | SmExpr::Ident(_) | SmExpr::Str(_) => false,
    }
}

fn format_top_stmt(e: &SmExpr) -> String {
    match e {
        SmExpr::Assign { lhs, rhs, .. } => {
            let lhs_s = format_lhs(lhs);
            let rhs_s = match unwrap_paren(rhs) {
                SmExpr::For3 { .. } | SmExpr::For4 { .. } | SmExpr::While(..) => {
                    let stmts = format_prog_stmts(rhs);
                    format!("prog({})", stmts.join("; "))
                }
                _ => format_expr(rhs, false),
            };
            format!("{lhs_s} := {rhs_s}")
        }
        SmExpr::For3 { .. } | SmExpr::For4 { .. } | SmExpr::While(..) | SmExpr::Return(_) => {
            let stmts = format_prog_stmts(e);
            format!("prog({})", stmts.join("; "))
        }
        _ => format_expr(e, false),
    }
}

fn format_lhs(e: &SmExpr) -> String {
    match unwrap_paren(e) {
        SmExpr::Ident(n) => n.clone(),
        SmExpr::Index(base, idxs) => {
            let idx_str: Vec<String> = idxs.iter().map(|i| format_expr(i, false)).collect();
            format!("{}[{}]", format_atom(base, false), idx_str.join(", "))
        }
        SmExpr::Call(name, params) => {
            let p_str: Vec<String> = params.iter().map(|p| format_lhs(p)).collect();
            format!("{name}({})", p_str.join(", "))
        }
        other => format_expr(other, false),
    }
}

fn format_atom(e: &SmExpr, in_prog: bool) -> String {
    let s = format_expr(e, in_prog);
    if expr_prec(e) < 9 {
        format!("({s})")
    } else {
        s
    }
}

fn format_child(e: &SmExpr, min_prec: u8, in_prog: bool) -> String {
    let s = format_expr(e, in_prog);
    if expr_prec(e) < min_prec {
        format!("({s})")
    } else {
        s
    }
}

fn format_expr(e: &SmExpr, in_prog: bool) -> String {
    match e {
        SmExpr::Num(s) | SmExpr::Ident(s) | SmExpr::Str(s) => s.clone(),
        SmExpr::Paren(inner) => {
            let inner_s = format_expr(inner, in_prog);
            if inner_s.starts_with('(') && inner_s.ends_with(')') && is_single_paren_group(&inner_s) {
                inner_s
            } else {
                format!("({inner_s})")
            }
        }
        SmExpr::Neg(inner) => {
            let p = expr_prec(inner);
            let s = format_expr(inner, in_prog);
            if p < 7 {
                format!("-({s})")
            } else {
                format!("-{s}")
            }
        }
        SmExpr::Fact(inner) => format!("{}!", format_child(inner, 9, in_prog)),
        SmExpr::Abs(inner) => {
            let inner_unwrapped = unwrap_paren(inner);
            if expr_prec(inner_unwrapped) >= 5 && !contains_prog_only(inner_unwrapped) {
                format!("|{}|", format_expr(inner_unwrapped, in_prog))
            } else {
                format!("abs({})", format_expr(inner_unwrapped, in_prog))
            }
        }
        SmExpr::Bin(op, a, b) => {
            let prec = op_prec(op);
            let left_min = match *op {
                "^" => prec + 1,
                _ => prec,
            };
            let right_min = match *op {
                "-" | "/" => prec + 1,
                "^" => 7, // allow unary - on exponent right side if not compound
                _ => prec,
            };
            let ls = format_child(a, left_min, in_prog);
            let rs = match *op {
                "^" if matches!(unwrap_paren(b), SmExpr::Neg(_)) => {
                    format!("({})", format_expr(unwrap_paren(b), in_prog))
                }
                _ => format_child(b, right_min, in_prog),
            };
            if *op == "^" && matches!(unwrap_paren(b), SmExpr::Ident(t) if t == "T") {
                format!("{ls}^T")
            } else if *op == "^" {
                format!("{ls}^{rs}")
            } else {
                format!("{ls} {op} {rs}")
            }
        }
        SmExpr::Assign { lhs, rhs, .. } => {
            let arrow = if in_prog { "<-" } else { ":=" };
            let lhs_s = format_lhs(lhs);
            let rhs_s = format_expr(rhs, in_prog);
            format!("{lhs_s} {arrow} {rhs_s}")
        }
        SmExpr::Index(base, idxs) => {
            let idx_str: Vec<String> = idxs.iter().map(|i| format_expr(i, in_prog)).collect();
            format!("{}[{}]", format_atom(base, in_prog), idx_str.join(", "))
        }
        SmExpr::Call(name, args) => {
            let arg_str: Vec<String> = args.iter().map(|a| format_expr(a, in_prog)).collect();
            format!("{name}({})", arg_str.join(", "))
        }
        SmExpr::Matrix(rows) => {
            let row_strs: Vec<String> = rows
                .iter()
                .map(|r| r.iter().map(|c| format_expr(c, in_prog)).collect::<Vec<_>>().join(", "))
                .collect();
            format!("[{}]", row_strs.join("; "))
        }
        SmExpr::Range(a, step_next, b) => {
            let sa = format_child(a, 2, in_prog);
            let sb = format_child(b, 2, in_prog);
            match step_next {
                Some(sn) => format!("{sa}, {} .. {sb}", format_child(sn, 2, in_prog)),
                None => format!("{sa}..{sb}"),
            }
        }
        SmExpr::Line(items) => {
            let mut stmts = Vec::new();
            for item in items {
                stmts.extend(format_prog_stmts(item));
            }
            format!("prog({})", stmts.join("; "))
        }
        SmExpr::Sys(items) => {
            if items.len() == 1 {
                format_expr(&items[0], in_prog)
            } else if items.iter().any(contains_prog_only) {
                let mut stmts = Vec::new();
                for item in items {
                    stmts.extend(format_prog_stmts(item));
                }
                format!("prog({})", stmts.join("; "))
            } else {
                let parts: Vec<String> = items.iter().map(|i| format_expr(i, in_prog)).collect();
                format!("[{}]", parts.join("; "))
            }
        }
        SmExpr::For3 { .. } | SmExpr::For4 { .. } | SmExpr::While(..) | SmExpr::Return(_) => {
            let stmts = format_prog_stmts(e);
            if in_prog && stmts.len() == 1 {
                stmts.into_iter().next().unwrap()
            } else {
                format!("prog({})", stmts.join("; "))
            }
        }
        SmExpr::If { cond, t, f } => {
            let has_prog = contains_prog_only(t) || f.as_ref().is_some_and(|x| contains_prog_only(x));
            if !has_prog {
                if let Some(f_expr) = f {
                    return format!(
                        "if({}, {}, {})",
                        format_expr(cond, in_prog),
                        format_expr(t, in_prog),
                        format_expr(f_expr, in_prog)
                    );
                }
            }
            let stmts = format_prog_stmts(e);
            format!("prog({})", stmts.join("; "))
        }
    }
}

fn is_single_paren_group(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() < 2 || bytes[0] != b'(' || bytes[bytes.len() - 1] != b')' {
        return false;
    }
    let mut depth = 0i32;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth -= 1;
            if depth == 0 && i + 1 < bytes.len() {
                return false;
            }
        }
    }
    depth == 0
}

fn format_prog_body(e: &SmExpr) -> String {
    let stmts = format_prog_stmts(e);
    if stmts.len() == 1 {
        stmts.into_iter().next().unwrap()
    } else {
        format!("prog({})", stmts.join("; "))
    }
}

fn format_prog_stmts(e: &SmExpr) -> Vec<String> {
    match unwrap_paren(e) {
        SmExpr::Line(items) => {
            let mut out = Vec::new();
            for item in items {
                out.extend(format_prog_stmts(item));
            }
            out
        }
        SmExpr::Assign { lhs, rhs, .. } => {
            vec![format!("{} <- {}", format_lhs(lhs), format_expr(rhs, true))]
        }
        SmExpr::Return(inner) => vec![format!("return({})", format_expr(inner, true))],
        SmExpr::While(cond, body) => {
            vec![format!("while({}, {})", format_expr(cond, true), format_prog_body(body))]
        }
        SmExpr::For3 { var, range, body } => {
            let v = format_lhs(var);
            let r = format_expr(range, true);
            let b = format_prog_body(body);
            vec![format!("for({v}, {r}, {b})")]
        }
        SmExpr::For4 { init, cond, step, body } => format_for4_stmts(init, cond, step, body),
        SmExpr::If { cond, t, f } => {
            let has_prog = contains_prog_only(t) || f.as_ref().is_some_and(|x| contains_prog_only(x));
            if !has_prog {
                if let Some(f_expr) = f {
                    return vec![format!(
                        "if({}, {}, {})",
                        format_expr(cond, true),
                        format_expr(t, true),
                        format_expr(f_expr, true)
                    )];
                }
            }
            let mut out = vec![format!("if({}, {})", format_expr(cond, true), format_prog_body(t))];
            if let Some(f_expr) = f {
                if !is_placeholder_expr(f_expr) {
                    out.push(format!("otherwise({})", format_prog_body(f_expr)));
                }
            }
            out
        }
        other => vec![format_expr(other, true)],
    }
}

fn is_placeholder_expr(e: &SmExpr) -> bool {
    matches!(unwrap_paren(e), SmExpr::Ident(s) if s == "#" || s.is_empty())
}

fn format_for4_stmts(init: &SmExpr, cond: &SmExpr, step: &SmExpr, body: &SmExpr) -> Vec<String> {
    if let Some((var, range_str)) = try_for4_as_range(init, cond, step) {
        let b = format_prog_body(body);
        return vec![format!("for({var}, {range_str}, {b})")];
    }

    // Fallback: init; while(cond, prog(body; step))
    let mut out = format_prog_stmts(init);
    let mut loop_stmts = format_prog_stmts(body);
    loop_stmts.extend(format_prog_stmts(step));
    let loop_body = if loop_stmts.len() == 1 {
        loop_stmts.into_iter().next().unwrap()
    } else {
        format!("prog({})", loop_stmts.join("; "))
    };
    out.push(format!("while({}, {loop_body})", format_expr(cond, true)));
    out
}

fn try_for4_as_range(init: &SmExpr, cond: &SmExpr, step: &SmExpr) -> Option<(String, String)> {
    // Variant 1: init is `var`, cond is already a `range`
    if let SmExpr::Ident(var) = unwrap_paren(init) {
        if let SmExpr::Range(..) = unwrap_paren(cond) {
            return Some((var.clone(), format_expr(cond, true)));
        }
    }

    // Standard SMath 4-arg for: init `v := start`, cond `v <= end` / `<` / `>=` / `>`, step `v := v + d`
    let (var, start_expr) = match unwrap_paren(init) {
        SmExpr::Assign { lhs, rhs, .. } => match unwrap_paren(lhs) {
            SmExpr::Ident(v) => (v.as_str(), rhs.as_ref()),
            _ => return None,
        },
        _ => return None,
    };

    let (cmp_op, end_expr) = match unwrap_paren(cond) {
        SmExpr::Bin(op @ ("<=" | "<" | ">=" | ">"), a, b) => match unwrap_paren(a) {
            SmExpr::Ident(v) if v == var => (*op, b.as_ref()),
            _ => return None,
        },
        _ => return None,
    };

    let step_rhs = match unwrap_paren(step) {
        SmExpr::Assign { lhs, rhs, .. } => match unwrap_paren(lhs) {
            SmExpr::Ident(v) if v == var => rhs.as_ref(),
            _ => return None,
        },
        other => other,
    };

    let (step_sign, delta_expr) = match unwrap_paren(step_rhs) {
        SmExpr::Bin("+", a, b) => match (unwrap_paren(a), unwrap_paren(b)) {
            (SmExpr::Ident(v), _) if v == var => (1i8, b.as_ref()),
            (_, SmExpr::Ident(v)) if v == var => (1i8, a.as_ref()),
            _ => return None,
        },
        SmExpr::Bin("-", a, b) => match unwrap_paren(a) {
            SmExpr::Ident(v) if v == var => (-1i8, b.as_ref()),
            _ => return None,
        },
        _ => return None,
    };

    let delta_num = match unwrap_paren(delta_expr) {
        SmExpr::Num(s) => s.parse::<f64>().ok(),
        _ => None,
    };

    let is_unit_step = delta_num.is_some_and(|d| (d - 1.0).abs() < 1e-12);
    let ascending = matches!(cmp_op, "<=" | "<") && step_sign > 0;
    let descending = matches!(cmp_op, ">=" | ">") && step_sign < 0;
    if !ascending && !descending {
        return None;
    }

    // Strict `<` / `>` only converts cleanly to inclusive `..` for integer unit step.
    let end_str = match cmp_op {
        "<=" | ">=" => format_child(end_expr, 2, true),
        "<" if is_unit_step => adjust_int_bound(end_expr, -1),
        ">" if is_unit_step => adjust_int_bound(end_expr, 1),
        _ => return None,
    };

    let start_str = format_child(start_expr, 2, true);
    if is_unit_step {
        Some((var.to_string(), format!("{start_str}..{end_str}")))
    } else {
        let second_str = combine_start_step(start_expr, step_sign, delta_expr);
        Some((var.to_string(), format!("{start_str}, {second_str} .. {end_str}")))
    }
}

fn adjust_int_bound(e: &SmExpr, delta: i64) -> String {
    if let SmExpr::Num(s) = unwrap_paren(e) {
        if let Ok(v) = s.parse::<i64>() {
            return (v + delta).to_string();
        }
    }
    let s = format_child(e, 5, true);
    if delta >= 0 {
        format!("{s} + {delta}")
    } else {
        format!("{s} - {}", -delta)
    }
}

fn combine_start_step(start: &SmExpr, sign: i8, delta: &SmExpr) -> String {
    if let (SmExpr::Num(sa), SmExpr::Num(sd)) = (unwrap_paren(start), unwrap_paren(delta)) {
        if let (Ok(a), Ok(d)) = (sa.parse::<f64>(), sd.parse::<f64>()) {
            let res = a + (sign as f64) * d;
            if (res - res.round()).abs() < 1e-12 {
                return (res.round() as i64).to_string();
            }
            return res.to_string();
        }
    }
    let s = format_child(start, 5, true);
    let d = format_child(delta, 6, true);
    if sign >= 0 {
        format!("{s} + {d}")
    } else {
        format!("{s} - {d}")
    }
}

// ---------------------------------------------------------------------------
// Text Region -> Markdown
// ---------------------------------------------------------------------------

fn parse_text_region(text_el: &XmlElem, reg_font_size: Option<f32>) -> String {
    let base_font_size = attr_f32(text_el, "fontSize")
        .or_else(|| attr_f32(text_el, "font-size"))
        .or(reg_font_size);

    let container = select_text_content(text_el);
    let mut lines = Vec::new();
    let mut has_p = false;

    for child in container.elems() {
        if child.name == "p" {
            has_p = true;
            let p_text = format_paragraph(child, base_font_size);
            if !p_text.is_empty() || !lines.is_empty() {
                lines.push(p_text);
            }
        }
    }

    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }

    if has_p {
        lines.join("\n")
    } else {
        format_paragraph(container, base_font_size)
    }
}

fn select_text_content(text_el: &XmlElem) -> &XmlElem {
    let lang = text_el.attr("lang").unwrap_or("eng");
    let contents: Vec<&XmlElem> = text_el.elems().filter(|e| e.name == "content").collect();
    if contents.is_empty() {
        return text_el;
    }
    contents
        .iter()
        .copied()
        .find(|c| c.attr("lang").is_some_and(|l| l.eq_ignore_ascii_case(lang)))
        .or_else(|| contents.iter().copied().find(|c| c.attr("lang").is_some_and(|l| l.eq_ignore_ascii_case("eng"))))
        .unwrap_or(contents[0])
}

#[derive(Default, Clone, Copy)]
struct TextStyle {
    bold: bool,
    italic: bool,
    font_size: Option<f32>,
    heading_level: Option<u8>,
}

fn parse_css_style(el: &XmlElem) -> TextStyle {
    let mut st = TextStyle::default();
    if el.name == "b" || el.name == "strong" {
        st.bold = true;
    }
    if el.name == "i" || el.name == "em" {
        st.italic = true;
    }
    if el.attr("bold").is_some_and(|v| v.trim().eq_ignore_ascii_case("true")) {
        st.bold = true;
    }
    if el.attr("italic").is_some_and(|v| v.trim().eq_ignore_ascii_case("true")) {
        st.italic = true;
    }
    if let Some(fs) = attr_f32(el, "fontSize").or_else(|| attr_f32(el, "font-size")) {
        st.font_size = Some(fs);
    }

    if let Some(style_attr) = el.attr("style") {
        let lower = style_attr.trim().to_ascii_lowercase();
        if lower == "heading 1" {
            st.heading_level = Some(1);
        } else if lower == "heading 2" {
            st.heading_level = Some(2);
        } else if lower == "heading 3" {
            st.heading_level = Some(3);
        } else {
            for decl in style_attr.split(';') {
                let Some((k, v)) = decl.split_once(':') else {
                    continue;
                };
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim().to_ascii_lowercase();
                match key.as_str() {
                    "font-weight" => {
                        if val == "bold"
                            || val == "bolder"
                            || val.parse::<u32>().is_ok_and(|w| w >= 600)
                        {
                            st.bold = true;
                        }
                    }
                    "font-style" => {
                        if val == "italic" || val == "oblique" {
                            st.italic = true;
                        }
                    }
                    "font-size" => {
                        let num_part = val
                            .trim_end_matches("pt")
                            .trim_end_matches("px")
                            .trim_end_matches("em")
                            .trim();
                        if let Ok(sz) = num_part.parse::<f32>() {
                            if sz.is_finite() && sz > 0.0 {
                                st.font_size = Some(sz);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    st
}

fn format_paragraph(p: &XmlElem, base_font_size: Option<f32>) -> String {
    let p_style = parse_css_style(p);
    let mut eff_size = p_style.font_size.or(base_font_size);

    // If `<p>` wraps a single styled `<span>`, let its font-size drive heading detection.
    let elem_children: Vec<&XmlElem> = p.elems().collect();
    let has_direct_text = p.children.iter().any(|c| matches!(c, XmlChild::Text(t) if !t.trim().is_empty()));
    let single_span = if !has_direct_text && elem_children.len() == 1 && elem_children[0].name == "span" {
        Some(parse_css_style(elem_children[0]))
    } else {
        None
    };
    if let Some(ss) = single_span {
        if ss.font_size.is_some() {
            eff_size = ss.font_size;
        }
    }

    let heading_prefix = match p_style.heading_level {
        Some(1) => "# ",
        Some(2) => "## ",
        Some(3) => "### ",
        _ => match eff_size {
            Some(sz) if sz >= 18.0 => "# ",
            Some(sz) if sz >= 14.0 => "## ",
            Some(sz) if sz >= 12.0 && (p_style.bold || single_span.is_some_and(|s| s.bold)) => "### ",
            _ => "",
        },
    };

    let mut out = String::new();
    // Avoid wrapping an entire heading in redundant `**...**` when boldness is just the heading style.
    let suppress_outer_bold = !heading_prefix.is_empty();
    collect_inline(p, &mut out, suppress_outer_bold, false, suppress_outer_bold);
    let body = out.trim().to_string();
    if body.is_empty() {
        String::new()
    } else if !heading_prefix.is_empty() && !body.starts_with('#') {
        format!("{heading_prefix}{body}")
    } else {
        body
    }
}

fn collect_inline(el: &XmlElem, out: &mut String, in_bold: bool, in_italic: bool, suppress_span_bold: bool) {
    match el.name.as_str() {
        "br" => {
            out.push('\n');
            return;
        }
        "tab" => {
            out.push('\t');
            return;
        }
        _ => {}
    }

    let st = parse_css_style(el);
    let is_p = el.name == "p" || el.name == "text" || el.name == "content";
    let add_bold = !in_bold && st.bold && !(suppress_span_bold && (is_p || el.name == "span"));
    let add_italic = !in_italic && st.italic;

    if add_bold || add_italic {
        let mut inner = String::new();
        collect_inline_children(
            el,
            &mut inner,
            in_bold || add_bold,
            in_italic || add_italic,
            false,
        );
        let marker = match (add_bold, add_italic) {
            (true, true) => "***",
            (true, false) => "**",
            (false, true) => "*",
            (false, false) => "",
        };
        push_wrapped_inline(out, &inner, marker);
    } else {
        collect_inline_children(el, out, in_bold, in_italic, suppress_span_bold && is_p);
    }
}

fn collect_inline_children(
    el: &XmlElem,
    out: &mut String,
    in_bold: bool,
    in_italic: bool,
    suppress_span_bold: bool,
) {
    for child in &el.children {
        match child {
            XmlChild::Text(t) => {
                if el.name == "p" && t.trim().is_empty() && (t.contains('\n') || t.contains('\t')) {
                    continue;
                }
                out.push_str(t);
            }
            XmlChild::Elem(sub) => {
                collect_inline(sub, out, in_bold, in_italic, suppress_span_bold);
            }
        }
    }
}

fn push_wrapped_inline(out: &mut String, inner: &str, marker: &str) {
    for (idx, seg) in inner.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let trimmed_start = seg.trim_start_matches([' ', '\t']);
        let leading = &seg[..seg.len() - trimmed_start.len()];
        let core = trimmed_start.trim_end_matches([' ', '\t']);
        let trailing = &trimmed_start[core.len()..];
        if core.is_empty() {
            out.push_str(seg);
        } else {
            out.push_str(leading);
            out.push_str(marker);
            out.push_str(core);
            out.push_str(marker);
            out.push_str(trailing);
        }
    }
}

// ---------------------------------------------------------------------------
// Plot & Picture Regions
// ---------------------------------------------------------------------------

fn parse_plot_region(plot_el: &XmlElem, width: Option<f32>, height: Option<f32>) -> PlotSpec {
    let is_3d = plot_el
        .attr("type")
        .is_some_and(|t| t.trim().eq_ignore_ascii_case("3d"));

    let mut curves = Vec::new();
    for inp in plot_el.elems().filter(|e| e.name == "input") {
        if let Some(expr) = parse_rpn_elem(inp) {
            match expr {
                SmExpr::Sys(items) | SmExpr::Line(items) => {
                    for item in items {
                        let s = format_expr(&item, false);
                        if !s.is_empty() {
                            curves.push(s);
                        }
                    }
                }
                other => {
                    let s = format_expr(&other, false);
                    if !s.is_empty() {
                        curves.push(s);
                    }
                }
            }
        }
    }

    let mut spec = if is_3d {
        PlotSpec::default_3d()
    } else {
        PlotSpec::default()
    };

    if !curves.is_empty() {
        spec.ys = curves.join("; ");
    }
    if let Some(x) = plot_el.attr("x").map(str::trim).filter(|s| !s.is_empty()) {
        spec.x = x.to_string();
    }
    if let Some(y) = plot_el.attr("y").map(str::trim).filter(|s| !s.is_empty()) {
        spec.y = y.to_string();
    }
    if let Some(xmin) = plot_el.attr("xmin").map(str::trim).filter(|s| !s.is_empty()) {
        spec.xmin = xmin.to_string();
    }
    if let Some(xmax) = plot_el.attr("xmax").map(str::trim).filter(|s| !s.is_empty()) {
        spec.xmax = xmax.to_string();
    }
    if let Some(ymin) = plot_el.attr("ymin").map(str::trim).filter(|s| !s.is_empty()) {
        spec.ymin = ymin.to_string();
    }
    if let Some(ymax) = plot_el.attr("ymax").map(str::trim).filter(|s| !s.is_empty()) {
        spec.ymax = ymax.to_string();
    }

    if is_3d {
        spec.w = width.unwrap_or(spec.w).clamp(320.0, 640.0);
        spec.h = height.unwrap_or(spec.h).clamp(240.0, 460.0);
    } else {
        spec.w = width.unwrap_or(spec.w).clamp(240.0, 640.0);
        spec.h = height.unwrap_or(spec.h).clamp(160.0, 420.0);
    }

    spec
}

fn parse_picture_region(
    pic_el: &XmlElem,
    left: f32,
    top: f32,
    width: Option<f32>,
    height: Option<f32>,
) -> Option<RawRegion> {
    let raw_b64 = pic_el
        .child("raw")
        .or_else(|| pic_el.child("png"))
        .or_else(|| pic_el.child("image"))
        .map(|el| el.text_content())
        .unwrap_or_else(|| pic_el.text_content());

    let clean_b64: String = raw_b64.split_whitespace().collect();
    if clean_b64.is_empty() {
        return None;
    }
    if base64_decode(&clean_b64).is_err() {
        return None;
    }

    Some(RawRegion {
        left,
        top,
        kind: Kind::Image,
        text: String::new(),
        plot: None,
        image: Some(ImageSpec {
            png_b64: clean_b64,
            w: width.unwrap_or(200.0),
            h: height.unwrap_or(150.0),
        }),
        width: None,
        decimals: None,
        disable_calc: None,
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::calculate;

    fn sample_sm_path() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("test_worksheets")
            .join("06_smath_sample.sm")
    }

    #[test]
    fn import_and_calculate_sample_sm() {
        let xml = std::fs::read_to_string(sample_sm_path()).expect("read 06_smath_sample.sm");
        let sheet = import_sm(&xml).expect("import_sm failed");
        assert_eq!(sheet.decimals, 4);

        let calc = calculate(&sheet);
        for id in sheet.order() {
            let r = sheet.get(id).unwrap();
            let res = calc.results.get(&id).unwrap();
            assert!(
                res.error.is_none(),
                "region #{id} ({:?}: {:?}) failed: {:?}",
                r.kind,
                r.text,
                res.error
            );
            if let Some(pd) = &res.plot {
                assert!(
                    pd.error.is_none(),
                    "plot region #{id} failed: {:?}",
                    pd.error
                );
                assert!(!pd.series.is_empty(), "plot region #{id} has no series");
            }
        }

        // Verify key text regions
        let texts: Vec<&str> = sheet
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Text)
            .map(|r| r.text.as_str())
            .collect();
        assert!(texts.iter().any(|t| t.starts_with("# ")), "expected heading in {texts:?}");
        assert!(
            texts.iter().any(|t| t.contains("**point load**") && t.contains("*rectangular section*")),
            "expected rich text in {texts:?}"
        );

        // Verify specific calculated results
        let find_val = |prefix: &str| -> f64 {
            let r = sheet
                .regions
                .iter()
                .find(|r| r.kind == Kind::Math && r.text.starts_with(prefix))
                .unwrap_or_else(|| panic!("missing math region starting with {prefix}"));
            calc.results[&r.id]
                .shown
                .as_ref()
                .unwrap_or_else(|| panic!("no shown result for {}", r.text))
                .value
                .scalar()
                .unwrap()
        };

        // sigma.max = 13.5 MPa (displayed in MPa)
        let sigma_mpa = find_val("sigma.max :=");
        assert!((sigma_mpa - 13.5).abs() < 1e-9, "got sigma_mpa = {sigma_mpa}");

        // rect_stress(M.max, b, h) = 13.5 MPa
        let r_stress = find_val("rect_stress(M.max, b, h)");
        assert!((r_stress - 13.5).abs() < 1e-9, "got {r_stress}");

        // det(K) = 10
        let det_k = find_val("|K|");
        assert!((det_k - 10.0).abs() < 1e-9, "got det(K) = {det_k}");

        // K[1, 2] = 1 (with ORIGIN := 1)
        let k12 = find_val("K[1, 2]");
        assert!((k12 - 1.0).abs() < 1e-9, "got K[1, 2] = {k12}");

        // piece_sum(5) = 1 + 1 + 3 + 4 + 5 = 14
        let ps = find_val("piece_sum(5)");
        assert!((ps - 14.0).abs() < 1e-9, "got piece_sum(5) = {ps}");

        // Verify nested <area> flattened region exists and evaluates: K^T
        assert!(
            sheet.regions.iter().any(|r| r.text.starts_with("K^T")),
            "expected flattened <area> region K^T"
        );
    }

    #[test]
    fn rpn_operators_and_precedence() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
        <worksheet>
          <settings><calculation><precision>3</precision></calculation></settings>
          <regions>
            <region left="10" top="10">
              <math>
                <input>
                  <e type="operand">a</e>
                  <e type="operand">2</e>
                  <e type="operand">3</e>
                  <e type="operator" args="2">+</e>
                  <e type="bracket">(</e>
                  <e type="operand">4</e>
                  <e type="operator" args="2">*</e>
                  <e type="operator" args="2">:</e>
                </input>
                <result action="numeric"><e type="operand">20</e></result>
              </math>
            </region>
            <region left="10" top="40">
              <math>
                <input>
                  <e type="operand">b</e>
                  <e type="operand">3</e>
                  <e type="operator" args="1">-</e>
                  <e type="operand">2</e>
                  <e type="operator" args="2">^</e>
                  <e type="operator" args="2">:</e>
                </input>
                <result action="numeric"><e type="operand">9</e></result>
              </math>
            </region>
            <region left="10" top="70">
              <math>
                <input>
                  <e type="operand">c</e>
                  <e type="operand">5</e>
                  <e type="operator" args="1">!</e>
                  <e type="operator" args="2">:</e>
                </input>
                <result action="numeric"><e type="operand">120</e></result>
              </math>
            </region>
          </regions>
        </worksheet>"#;

        let sheet = import_sm(xml).unwrap();
        let calc = calculate(&sheet);
        assert_eq!(sheet.regions[0].text, "a := (2 + 3) * 4 =");
        assert_eq!(sheet.regions[1].text, "b := (-3)^2 =");
        assert_eq!(sheet.regions[2].text, "c := 5! =");
        assert!((calc.results[&1].shown.as_ref().unwrap().value.scalar().unwrap() - 20.0).abs() < 1e-9);
        assert!((calc.results[&2].shown.as_ref().unwrap().value.scalar().unwrap() - 9.0).abs() < 1e-9);
        assert!((calc.results[&3].shown.as_ref().unwrap().value.scalar().unwrap() - 120.0).abs() < 1e-9);
    }

    #[test]
    fn rpn_units_and_contract() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
        <worksheet>
          <regions>
            <region left="10" top="10">
              <math>
                <input>
                  <e type="operand">d</e>
                  <e type="operand">2.5</e>
                  <e type="operand" style="unit">'м</e>
                  <e type="operator" args="2">*</e>
                  <e type="operator" args="2">:</e>
                </input>
                <contract><e type="operand" style="unit">'mm</e></contract>
                <result action="numeric"><e type="operand">2500</e></result>
              </math>
            </region>
            <region left="10" top="40">
              <math>
                <input>
                  <e type="operand">ang</e>
                  <e type="operand">90</e>
                  <e type="operand" style="unit">'°</e>
                  <e type="operator" args="2">*</e>
                  <e type="function" args="1">sin</e>
                  <e type="operator" args="2">:</e>
                </input>
                <result action="numeric"><e type="operand">1</e></result>
              </math>
            </region>
          </regions>
        </worksheet>"#;

        let sheet = import_sm(xml).unwrap();
        assert_eq!(sheet.regions[0].text, "d := 2.5 * m = mm");
        assert_eq!(sheet.regions[1].text, "ang := sin(90 * deg) =");
        let calc = calculate(&sheet);
        assert!(calc.results[&1].error.is_none());
        assert!((calc.results[&1].shown.as_ref().unwrap().value.scalar().unwrap() - 2500.0).abs() < 1e-9);
        assert!((calc.results[&2].shown.as_ref().unwrap().value.scalar().unwrap() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn rpn_mat_el_for_while_if() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
        <worksheet>
          <settings><calculation><precision>3</precision></calculation></settings>
          <regions>
            <region left="10" top="10">
              <math>
                <input>
                  <e type="operand">M</e>
                  <e type="operand">10</e>
                  <e type="operand">20</e>
                  <e type="operand">30</e>
                  <e type="operand">40</e>
                  <e type="operand">2</e>
                  <e type="operand">2</e>
                  <e type="function" args="6">mat</e>
                  <e type="operator" args="2">:</e>
                </input>
              </math>
            </region>
            <region left="10" top="40">
              <math>
                <input>
                  <e type="operand">M</e>
                  <e type="operand">1</e>
                  <e type="operand">0</e>
                  <e type="function" args="3">el</e>
                </input>
                <result action="numeric"><e type="operand">30</e></result>
              </math>
            </region>
            <region left="10" top="70">
              <math>
                <input>
                  <e type="operand">s</e>
                  <e type="operand">0</e>
                  <e type="operator" args="2">:</e>
                  <e type="operand">i</e>
                  <e type="operand">1</e>
                  <e type="operator" args="2">:</e>
                  <e type="operand">i</e>
                  <e type="operand">4</e>
                  <e type="operator" args="2">≤</e>
                  <e type="operand">i</e>
                  <e type="operand">i</e>
                  <e type="operand">1</e>
                  <e type="operator" args="2">+</e>
                  <e type="operator" args="2">:</e>
                  <e type="operand">s</e>
                  <e type="operand">s</e>
                  <e type="operand">i</e>
                  <e type="operator" args="2">+</e>
                  <e type="operator" args="2">:</e>
                  <e type="function" args="4">for</e>
                  <e type="operand">s</e>
                  <e type="function" args="3">line</e>
                </input>
                <result action="numeric"><e type="operand">10</e></result>
              </math>
            </region>
            <region left="10" top="100">
              <math>
                <input>
                  <e type="operand">k</e>
                  <e type="operand">1</e>
                  <e type="operator" args="2">:</e>
                  <e type="operand">k</e>
                  <e type="operand">10</e>
                  <e type="operator" args="2">&lt;</e>
                  <e type="operand">k</e>
                  <e type="operand">k</e>
                  <e type="operand">2</e>
                  <e type="operator" args="2">*</e>
                  <e type="operator" args="2">:</e>
                  <e type="function" args="2">while</e>
                  <e type="operand">k</e>
                  <e type="function" args="1">return</e>
                  <e type="function" args="3">line</e>
                </input>
                <result action="numeric"><e type="operand">16</e></result>
              </math>
            </region>
            <region left="10" top="130">
              <math>
                <input>
                  <e type="operand">3</e>
                  <e type="operand">5</e>
                  <e type="operator" args="2">&gt;</e>
                  <e type="operand">100</e>
                  <e type="operand">200</e>
                  <e type="function" args="3">if</e>
                </input>
                <result action="numeric"><e type="operand">200</e></result>
              </math>
            </region>
          </regions>
        </worksheet>"#;

        let sheet = import_sm(xml).unwrap();
        let calc = calculate(&sheet);
        for (id, res) in &calc.results {
            assert!(res.error.is_none(), "region {id} error: {:?}", res.error);
        }
        assert!((calc.results[&2].shown.as_ref().unwrap().value.scalar().unwrap() - 30.0).abs() < 1e-9);
        assert!((calc.results[&3].shown.as_ref().unwrap().value.scalar().unwrap() - 10.0).abs() < 1e-9);
        assert!((calc.results[&4].shown.as_ref().unwrap().value.scalar().unwrap() - 16.0).abs() < 1e-9);
        assert!((calc.results[&5].shown.as_ref().unwrap().value.scalar().unwrap() - 200.0).abs() < 1e-9);
    }

    #[test]
    fn rpn_calculus_range_area_and_picture() {
        // 1x1 transparent PNG in base64
        let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
        let xml = format!(r#"<?xml version="1.0" encoding="utf-8"?>
        <worksheet>
          <regions>
            <region left="20" top="10">
              <math>
                <input>
                  <e type="operand">i</e>
                  <e type="operand">1</e>
                  <e type="operand">4</e>
                  <e type="function" args="2">range</e>
                  <e type="operator" args="2">:</e>
                </input>
              </math>
            </region>
            <region left="20" top="40" width="300" height="100">
              <area collapsed="false">
                <region left="10" top="20">
                  <math>
                    <input>
                      <e type="operand">k</e>
                      <e type="operand">2</e>
                      <e type="operator" args="2">^</e>
                      <e type="operand">k</e>
                      <e type="operand">1</e>
                      <e type="operand">4</e>
                      <e type="function" args="4">sum</e>
                    </input>
                    <result action="numeric"><e type="operand">30</e></result>
                  </math>
                </region>
              </area>
            </region>
            <region left="20" top="160" width="120" height="80">
              <picture>
                <raw format="png" encoding="base64">{png_b64}</raw>
              </picture>
            </region>
            <region left="20" top="260" width="400" height="260">
              <plot type="3d">
                <input>
                  <e type="operand">x</e>
                  <e type="function" args="1">sin</e>
                  <e type="operand">y</e>
                  <e type="function" args="1">cos</e>
                  <e type="operator" args="2">*</e>
                </input>
              </plot>
            </region>
          </regions>
        </worksheet>"#);

        let sheet = import_sm(&xml).unwrap();
        assert_eq!(sheet.regions.len(), 4);
        assert_eq!(sheet.regions[1].x, 30.0);
        assert_eq!(sheet.regions[1].y, 60.0);
        assert_eq!(sheet.regions[2].kind, Kind::Image);
        assert_eq!(sheet.regions[2].image.as_ref().unwrap().png_b64, png_b64);
        assert_eq!(sheet.regions[3].kind, Kind::Plot);
        assert!(sheet.regions[3].plot.as_ref().unwrap().is_3d);

        let calc = calculate(&sheet);
        assert!((calc.results[&2].shown.as_ref().unwrap().value.scalar().unwrap() - 30.0).abs() < 1e-9);
        let p3d = calc.results[&4].plot.as_ref().unwrap();
        assert!(p3d.error.is_none());
        assert!(p3d.surface.is_some());
    }

    #[test]
    fn rpn_calculus_lsolve_for_variants_and_text_width() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
        <worksheet>
          <settings><presentation decimalPlaces="5" /></settings>
          <regions>
            <region left="10" top="10" width="350">
              <text>
                <p><span style="font-size: 16pt; font-weight: bold;">Subheading</span></p>
              </text>
            </region>
            <region left="10" top="40">
              <text>
                <p>Dynamic width with <span style="font-weight: bold; font-style: italic;">bold italic</span> text.</p>
              </text>
            </region>
            <region left="10" top="70">
              <math>
                <input>
                  <e type="operand">x</e>
                  <e type="operand">2</e>
                  <e type="operator" args="2">^</e>
                  <e type="operand">x</e>
                  <e type="operand">0</e>
                  <e type="operand">3</e>
                  <e type="function" args="4">int</e>
                </input>
                <result action="numeric"><e type="operand">9</e></result>
              </math>
            </region>
            <region left="10" top="100">
              <math>
                <input>
                  <e type="operand">x</e>
                  <e type="operand">3</e>
                  <e type="operator" args="2">^</e>
                  <e type="operand">x</e>
                  <e type="operand">2</e>
                  <e type="function" args="3">diff</e>
                </input>
                <result action="numeric"><e type="operand">12</e></result>
              </math>
            </region>
            <region left="10" top="130">
              <math>
                <input>
                  <e type="operand">k</e>
                  <e type="operand">k</e>
                  <e type="operand">1</e>
                  <e type="operand">5</e>
                  <e type="function" args="4">product</e>
                </input>
                <result action="numeric"><e type="operand">120</e></result>
              </math>
            </region>
            <region left="10" top="160">
              <math>
                <input>
                  <e type="operand">2</e>
                  <e type="operand">1</e>
                  <e type="operand">1</e>
                  <e type="operand">3</e>
                  <e type="operand">2</e>
                  <e type="operand">2</e>
                  <e type="function" args="6">mat</e>
                  <e type="operand">5</e>
                  <e type="operand">10</e>
                  <e type="operand">2</e>
                  <e type="operand">1</e>
                  <e type="function" args="4">mat</e>
                  <e type="function" args="2">lsolve</e>
                </input>
                <result action="numeric"><e type="operand">1</e></result>
              </math>
            </region>
            <region left="10" top="190">
              <math>
                <input>
                  <e type="operand">s</e>
                  <e type="operand">0</e>
                  <e type="operator" args="2">:</e>
                  <e type="operand">i</e>
                  <e type="operand">0</e>
                  <e type="operator" args="2">:</e>
                  <e type="operand">i</e>
                  <e type="operand">6</e>
                  <e type="operator" args="2">≤</e>
                  <e type="operand">i</e>
                  <e type="operand">i</e>
                  <e type="operand">2</e>
                  <e type="operator" args="2">+</e>
                  <e type="operator" args="2">:</e>
                  <e type="operand">s</e>
                  <e type="operand">s</e>
                  <e type="operand">i</e>
                  <e type="operator" args="2">+</e>
                  <e type="operator" args="2">:</e>
                  <e type="function" args="4">for</e>
                  <e type="operand">s</e>
                  <e type="function" args="3">line</e>
                </input>
                <result action="numeric"><e type="operand">12</e></result>
              </math>
            </region>
            <region left="10" top="220">
              <math>
                <input>
                  <e type="operand">s</e>
                  <e type="operand">0</e>
                  <e type="operator" args="2">:</e>
                  <e type="operand">i</e>
                  <e type="operand">1</e>
                  <e type="operand">3</e>
                  <e type="function" args="2">range</e>
                  <e type="operand">s</e>
                  <e type="operand">s</e>
                  <e type="operand">i</e>
                  <e type="operator" args="2">+</e>
                  <e type="operator" args="2">:</e>
                  <e type="function" args="3">for</e>
                  <e type="operand">s</e>
                  <e type="function" args="3">line</e>
                </input>
                <result action="numeric"><e type="operand">6</e></result>
              </math>
            </region>
            <region left="10" top="250">
              <math>
                <input>
                  <e type="operand">r</e>
                  <e type="operand">0</e>
                  <e type="operand">6</e>
                  <e type="operand">2</e>
                  <e type="function" args="3">range</e>
                  <e type="operator" args="2">:</e>
                </input>
                <result action="numeric"><e type="operand">0</e></result>
              </math>
            </region>
          </regions>
        </worksheet>"#;

        let sheet = import_sm(xml).unwrap();
        assert_eq!(sheet.decimals, 5);
        assert_eq!(sheet.regions[0].text, "## Subheading");
        assert_eq!(sheet.regions[0].width, Some(350.0));
        assert_eq!(sheet.regions[1].text, "Dynamic width with ***bold italic*** text.");
        assert_eq!(sheet.regions[1].width, None);

        let calc = calculate(&sheet);
        for (id, res) in &calc.results {
            assert!(res.error.is_none(), "region {id} ({}) error: {:?}", sheet.get(*id).unwrap().text, res.error);
        }
        assert!((calc.results[&3].shown.as_ref().unwrap().value.scalar().unwrap() - 9.0).abs() < 1e-6);
        assert!((calc.results[&4].shown.as_ref().unwrap().value.scalar().unwrap() - 12.0).abs() < 1e-6);
        assert!((calc.results[&5].shown.as_ref().unwrap().value.scalar().unwrap() - 120.0).abs() < 1e-6);
        assert_eq!(calc.results[&6].shown.as_ref().unwrap().value.to_vec(), vec![1.0, 3.0]);
        assert!((calc.results[&7].shown.as_ref().unwrap().value.scalar().unwrap() - 12.0).abs() < 1e-9);
        assert!((calc.results[&8].shown.as_ref().unwrap().value.scalar().unwrap() - 6.0).abs() < 1e-9);
        assert_eq!(calc.results[&9].shown.as_ref().unwrap().value.to_vec(), vec![0.0, 2.0, 4.0, 6.0]);
    }
}
