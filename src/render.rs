//! Typeset math: turns formulas into boxes (fractions, powers, roots, matrices) and paints them.

use crate::math::{self, Expr, ProgStmt, Shown, Stmt, Value};
use eframe::egui::{self, Color32, FontFamily, FontId, Pos2, Stroke, pos2, text::LayoutJob};

#[derive(Clone, Copy)]
pub enum Tone {
    Var,
    Num,
    Op,
    Unit,
    Func,
    Result,
}

pub struct Palette {
    pub var: Color32,
    pub num: Color32,
    pub op: Color32,
    pub unit: Color32,
    pub func: Color32,
    pub result: Color32,
}

impl Palette {
    fn color(&self, t: Tone) -> Color32 {
        match t {
            Tone::Var => self.var,
            Tone::Num => self.num,
            Tone::Op => self.op,
            Tone::Unit => self.unit,
            Tone::Func => self.func,
            Tone::Result => self.result,
        }
    }
}

pub enum MB {
    T(String, Tone, bool),
    Row(Vec<MB>),
    Frac(Box<MB>, Box<MB>),
    Sup(Box<MB>, Box<MB>),
    Sub(Box<MB>, Box<MB>),
    Sqrt(Box<MB>),
    NthRoot(Box<MB>, Box<MB>),
    Fence(Box<MB>, &'static str, &'static str),
    Mat(Vec<Vec<MB>>, bool),
    BigOp(&'static str, Option<Box<MB>>, Option<Box<MB>>, Box<MB>),
    Prog(Vec<MB>),
    Small(Box<MB>),
    Gap(f32),
}

thread_local! {
    static DEFINED: std::cell::RefCell<std::collections::HashSet<String>> = std::cell::RefCell::new(Default::default());
}

/// Names the worksheet defines itself; those are shown as variables even when they match a unit.
pub fn set_defined(names: impl IntoIterator<Item = String>) {
    DEFINED.with(|d| {
        let mut d = d.borrow_mut();
        d.clear();
        d.extend(names);
    });
}

fn is_unit(n: &str) -> bool {
    math::is_unit_name(n) && !DEFINED.with(|d| d.borrow().contains(n))
}

fn t(s: impl Into<String>, tone: Tone) -> MB {
    MB::T(s.into(), tone, false)
}
fn op(s: &str) -> MB {
    MB::T(s.into(), Tone::Op, false)
}
fn row(v: Vec<MB>) -> MB {
    MB::Row(v)
}
fn bx(m: MB) -> Box<MB> {
    Box::new(m)
}

// ---------------------------------------------------------------- building

fn name_box(name: &str, tone: Tone) -> MB {
    let italic = matches!(tone, Tone::Var);
    if let Some((base, sub)) = name.split_once('.').or_else(|| name.split_once('_')) {
        if !base.is_empty() && !sub.is_empty() {
            return MB::Sub(bx(MB::T(math::greek(base).into(), tone, italic)), bx(MB::T(sub.into(), tone, false)));
        }
    }
    MB::T(math::greek(name).into(), tone, italic)
}

fn strip(e: &Expr) -> &Expr {
    match e {
        Expr::Paren(x) => strip(x),
        x => x,
    }
}

fn num_text(v: f64) -> String {
    let s = format!("{v}");
    if s.len() > 14 { math::fmt_num_text(v, 6) } else { s }
}

pub fn expr_box(e: &Expr) -> MB {
    match e {
        Expr::Num(v) => t(num_text(*v), Tone::Num),
        Expr::Imag(v) => t(format!("{v}i"), Tone::Num),
        Expr::Str(s) => t(math::quote_string(s), Tone::Num),
        Expr::Var(n) => {
            let tone = if is_unit(n) { Tone::Unit } else { Tone::Var };
            name_box(n, tone)
        }
        Expr::Neg(x) => row(vec![op("−"), grouped_sum(x)]),
        Expr::Bin(o, a, b) => match o {
            '/' => MB::Frac(bx(expr_box(strip(a))), bx(expr_box(strip(b)))),
            '+' => row(vec![expr_box(a), MB::Gap(4.0), op("+"), MB::Gap(4.0), expr_box(b)]),
            '-' => row(vec![expr_box(a), MB::Gap(4.0), op("−"), MB::Gap(4.0), grouped_sum(b)]),
            _ => row(vec![grouped_sum(a), op("·"), grouped_sum(b)]),
        },
        Expr::ImplMul(a, b) => {
            let unit_after = matches!(b.as_ref(), Expr::Var(n) if is_unit(n))
                || matches!(b.as_ref(), Expr::Pow(x, _) if matches!(x.as_ref(), Expr::Var(n) if is_unit(n)));
            let num_before = matches!(a.as_ref(), Expr::Num(_));
            if unit_after || (num_before && matches!(b.as_ref(), Expr::Var(_))) {
                row(vec![expr_box(a), MB::Gap(3.0), expr_box(b)])
            } else {
                row(vec![grouped_sum(a), op("·"), grouped_sum(b)])
            }
        }
        Expr::Pow(a, b) => {
            let base = match a.as_ref() {
                Expr::Bin(..) | Expr::Neg(_) | Expr::ImplMul(..) | Expr::Pow(..) => {
                    MB::Fence(bx(expr_box(a)), "(", ")")
                }
                Expr::Num(real) | Expr::Imag(real) if *real < 0.0 => MB::Fence(bx(expr_box(a)), "(", ")"),
                _ => expr_box(a),
            };
            let exp = match strip(b) {
                Expr::Var(t) if t == "T" => op("T"),
                other => expr_box(other),
            };
            MB::Sup(bx(base), bx(exp))
        }
        Expr::Cmp(o, a, b) => {
            let s = match *o {
                "<=" => "≤",
                ">=" => "≥",
                "!=" => "≠",
                "==" => "=",
                "&&" => "∧",
                "||" => "∨",
                x => x,
            };
            row(vec![expr_box(a), MB::Gap(4.0), op(s), MB::Gap(4.0), expr_box(b)])
        }
        Expr::Fact(a) => row(vec![expr_box(a), op("!")]),
        Expr::Paren(x) => MB::Fence(bx(expr_box(x)), "(", ")"),
        Expr::Abs(x) => MB::Fence(bx(expr_box(x)), "|", "|"),
        Expr::Index(b, idx) => {
            let mut parts = vec![];
            for (i, x) in idx.iter().enumerate() {
                if i > 0 {
                    parts.push(op(","));
                }
                parts.push(expr_box(x));
            }
            MB::Sub(bx(expr_box(b)), bx(row(parts)))
        }
        Expr::Matrix(rows) => {
            let row_count = rows.len();
            let col_count = rows.iter().map(|r| r.len()).max().unwrap_or(0);
            if row_count <= 8 && col_count <= 8 {
                MB::Mat(rows.iter().map(|r| r.iter().map(expr_box).collect()).collect(), false)
            } else {
                const MAX_R: usize = 5;
                const MAX_C: usize = 5;
                let show_r = row_count.min(MAX_R);
                let show_c = col_count.min(MAX_C);
                let mut vis: Vec<Vec<MB>> = Vec::with_capacity(show_r + 1);
                for r in &rows[..show_r] {
                    let mut line: Vec<MB> = (0..show_c)
                        .map(|c| r.get(c).map(expr_box).unwrap_or_else(|| t("", Tone::Num)))
                        .collect();
                    if col_count > MAX_C {
                        line.push(t("⋯", Tone::Op));
                    }
                    vis.push(line);
                }
                if row_count > MAX_R {
                    let mut ell: Vec<MB> = (0..show_c).map(|_| t("⋮", Tone::Op)).collect();
                    if col_count > MAX_C {
                        ell.push(t("⋱", Tone::Op));
                    }
                    vis.push(ell);
                }
                row(vec![
                    MB::Mat(vis, true),
                    MB::Gap(5.0),
                    t(format!("{row_count}×{col_count}"), Tone::Op),
                ])
            }
        }
        Expr::Range(a, s, b) => {
            let mut v = vec![expr_box(a)];
            if let Some(s) = s {
                v.push(op(", "));
                v.push(expr_box(s));
            }
            v.push(op(" .. "));
            v.push(expr_box(b));
            row(v)
        }
        Expr::Call(name, args) => call_box(name, args),
        Expr::Program(lines) => program_box(lines),
    }
}

fn prog_body_lines(body: &ProgStmt, out: &mut Vec<MB>) {
    let mut inner = Vec::new();
    match body {
        ProgStmt::Expr(e) => {
            if let Expr::Program(inner_lines) = strip(e) {
                program_lines(inner_lines, &mut inner);
            } else {
                inner.push(prog_stmt_box(body));
            }
        }
        ProgStmt::For(v, iter, inner_body) => prog_for_lines(v, iter, inner_body, &mut inner),
        ProgStmt::While(cond, inner_body) => prog_while_lines(cond, inner_body, &mut inner),
        other => inner.push(prog_stmt_box(other)),
    }
    for line in inner {
        out.push(row(vec![MB::Gap(16.0), line]));
    }
}

fn prog_for_lines(v: &str, iter: &Expr, body: &ProgStmt, out: &mut Vec<MB>) {
    out.push(row(vec![
        t("for", Tone::Func),
        MB::Gap(4.0),
        name_box(v, Tone::Var),
        MB::Gap(4.0),
        op("∈"),
        MB::Gap(4.0),
        expr_box(iter),
    ]));
    prog_body_lines(body, out);
}

fn prog_while_lines(cond: &Expr, body: &ProgStmt, out: &mut Vec<MB>) {
    out.push(row(vec![t("while", Tone::Func), MB::Gap(4.0), expr_box(cond)]));
    prog_body_lines(body, out);
}

fn prog_stmt_box(stmt: &ProgStmt) -> MB {
    match stmt {
        ProgStmt::LocalDestructure(names, e) => row(vec![name_box(&format!("[{}]", names.join("; ")), Tone::Var), op("?"), expr_box(e)]),
        ProgStmt::LocalDef(v, e) => row(vec![name_box(v, Tone::Var), MB::Gap(4.0), op("←"), MB::Gap(4.0), expr_box(e)]),
        ProgStmt::LocalIndexDef(v, idxs, e) => row(vec![
            expr_box(&Expr::Index(Box::new(Expr::Var(v.clone())), idxs.clone())),
            MB::Gap(4.0),
            op("←"),
            MB::Gap(4.0),
            expr_box(e),
        ]),
        ProgStmt::If(cond, body) => row(vec![prog_stmt_box(body), MB::Gap(10.0), t("if", Tone::Func), MB::Gap(4.0), expr_box(cond)]),
        ProgStmt::Otherwise(body) => row(vec![prog_stmt_box(body), MB::Gap(10.0), t("otherwise", Tone::Func)]),
        ProgStmt::For(v, iter, body) => {
            let mut lines = Vec::new();
            prog_for_lines(v, iter, body, &mut lines);
            MB::Prog(lines)
        }
        ProgStmt::While(cond, body) => {
            let mut lines = Vec::new();
            prog_while_lines(cond, body, &mut lines);
            MB::Prog(lines)
        }
        ProgStmt::Return(e) => row(vec![t("return", Tone::Func), MB::Gap(4.0), expr_box(e)]),
        ProgStmt::Break => t("break", Tone::Func),
        ProgStmt::Continue => t("continue", Tone::Func),
        ProgStmt::OnError(body, fallback) => row(vec![
            t("on error", Tone::Func), op("("), prog_stmt_box(body), op(","),
            MB::Gap(4.0), prog_stmt_box(fallback), op(")"),
        ]),
        ProgStmt::Expr(e) => expr_box(e),
    }
}

fn program_lines(lines: &[ProgStmt], out: &mut Vec<MB>) {
    for s in lines {
        match s {
            ProgStmt::For(v, iter, body) => prog_for_lines(v, iter, body, out),
            ProgStmt::While(cond, body) => prog_while_lines(cond, body, out),
            other => out.push(prog_stmt_box(other)),
        }
    }
}

fn program_box(lines: &[ProgStmt]) -> MB {
    let mut out = Vec::with_capacity(lines.len());
    program_lines(lines, &mut out);
    MB::Prog(out)
}

fn call_box(name: &str, args: &[Expr]) -> MB {
    match (name, args.len()) {
        ("sqrt", 1) => return MB::Sqrt(bx(expr_box(&args[0]))),
        ("nthroot", 2) => return MB::NthRoot(bx(expr_box(&args[0])), bx(expr_box(&args[1]))),
        ("cross", 2) => {
            return row(vec![expr_box(&args[0]), MB::Gap(2.5), op("×"), MB::Gap(2.5), expr_box(&args[1])]);
        }
        ("¬", 1) => {
            let inner = match strip(&args[0]) {
                e @ (Expr::Bin(..) | Expr::Cmp(..) | Expr::ImplMul(..)) => MB::Fence(bx(expr_box(e)), "(", ")"),
                e => expr_box(e),
            };
            return row(vec![op("¬"), inner]);
        }
        ("sum" | "Σ" | "prod" | "Π", 1) => {
            let sym = if name == "sum" || name == "Σ" { "Σ" } else { "Π" };
            return MB::BigOp(sym, None, None, bx(expr_box(&args[0])));
        }
        ("sum" | "Σ" | "prod" | "Π", 4) => {
            let sym = if name == "sum" || name == "Σ" { "Σ" } else { "Π" };
            let lo = row(vec![expr_box(&args[1]), op("="), expr_box(&args[2])]);
            return MB::BigOp(sym, Some(bx(lo)), Some(bx(expr_box(&args[3]))), bx(expr_box(&args[0])));
        }
        ("sum" | "Σ" | "prod" | "Π", 2) if matches!(args[1], Expr::Var(_)) => {
            let sym = if name == "sum" || name == "Σ" { "Σ" } else { "Π" };
            return MB::BigOp(sym, Some(bx(expr_box(&args[1]))), None, bx(expr_box(&args[0])));
        }
        ("int" | "∫", 4) => {
            let body = row(vec![expr_box(&args[0]), MB::Gap(4.0), t("d", Tone::Op), expr_box(&args[1])]);
            return MB::BigOp("∫", Some(bx(expr_box(&args[2]))), Some(bx(expr_box(&args[3]))), bx(body));
        }
        ("deriv", 3) => {
            let d = MB::Frac(bx(t("d", Tone::Op)), bx(row(vec![t("d", Tone::Op), expr_box(&args[1])])));
            let body = match strip(&args[0]) {
                e @ (Expr::Bin(..) | Expr::ImplMul(..) | Expr::Neg(_)) => MB::Fence(bx(expr_box(e)), "(", ")"),
                e => expr_box(e),
            };
            let at = row(vec![expr_box(&args[1]), op("="), expr_box(&args[2])]);
            return row(vec![d, body, MB::Sub(bx(op("|")), bx(at))]);
        }
        ("if", 3) => {
            let if_line = |cond: &Expr, then_e: &Expr| {
                row(vec![expr_box(then_e), MB::Gap(10.0), t("if", Tone::Func), MB::Gap(4.0), expr_box(cond)])
            };
            let mut lines = vec![if_line(&args[0], &args[1])];
            let mut cur = &args[2];
            while let Expr::Call(n, a) = strip(cur) {
                if n == "if" && a.len() == 3 {
                    lines.push(if_line(&a[0], &a[1]));
                    cur = &a[2];
                } else {
                    break;
                }
            }
            lines.push(row(vec![expr_box(cur), MB::Gap(10.0), t("otherwise", Tone::Func)]));
            return MB::Prog(lines);
        }
        _ => {}
    }
    let mut parts = vec![];
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            parts.push(op(", "));
        }
        parts.push(expr_box(a));
    }
    let is_builtin = !matches!(name.chars().next(), Some(c) if c.is_uppercase()) && name.len() > 1;
    let tone = if is_builtin { Tone::Func } else { Tone::Var };
    row(vec![name_box(name, tone), MB::Fence(bx(row(parts)), "(", ")")])
}

fn unit_box(parts: &math::UnitParts) -> Option<MB> {
    if parts.is_empty() {
        return None;
    }
    let piece = |n: &str, e: f64| -> MB {
        let b = t(math::greek(n), Tone::Unit);
        if (e - 1.0).abs() < 1e-9 { b } else { MB::Sup(bx(b), bx(t(math::fmt_plain(e), Tone::Unit))) }
    };
    let join = |v: Vec<MB>| -> MB {
        let mut out = vec![];
        for (i, m) in v.into_iter().enumerate() {
            if i > 0 {
                out.push(t("·", Tone::Unit));
            }
            out.push(m);
        }
        row(out)
    };
    let num: Vec<MB> = parts.iter().filter(|p| p.1 > 0.0).map(|p| piece(&p.0, p.1)).collect();
    let den: Vec<MB> = parts.iter().filter(|p| p.1 < 0.0).map(|p| piece(&p.0, -p.1)).collect();
    Some(if den.is_empty() {
        join(num)
    } else if num.is_empty() {
        MB::Frac(bx(t("1", Tone::Unit)), bx(join(den)))
    } else {
        MB::Frac(bx(join(num)), bx(join(den)))
    })
}

fn number_box(x: f64, decimals: usize) -> MB {
    let (m, e) = math::fmt_num(x, decimals);
    match e {
        None => t(m, Tone::Result),
        Some(e) => row(vec![
            t(m, Tone::Result),
            t("×", Tone::Result),
            MB::Sup(bx(t("10", Tone::Result)), bx(t(e.to_string(), Tone::Result))),
        ]),
    }
}

pub fn result_box(s: &Shown, decimals: usize) -> MB {
    let val = match &s.value {
        Value::Num(x, _) => number_box(*x, decimals),
        Value::Complex(re, im, _) => t(math::fmt_complex(*re, *im, decimals), Tone::Num),
        Value::Str(s) => t(math::quote_string(s), Tone::Num),
        Value::StrMat { rows: r_cnt, cols: c_cnt, data } => {
            const MAX_R: usize = 10;
            const MAX_C: usize = 10;
            let show_r = (*r_cnt).min(MAX_R);
            let show_c = (*c_cnt).min(MAX_C);
            let mut vis: Vec<Vec<MB>> = Vec::with_capacity(show_r + 1);
            for r in 0..show_r {
                let mut line: Vec<MB> = Vec::with_capacity(show_c + 1);
                for c in 0..show_c {
                    let cell = data.get(r * *c_cnt + c).map(|v| match v {
                        Value::Num(x, _) => number_box(*x, decimals),
                        Value::Complex(re, im, _) => t(math::fmt_complex(*re, *im, decimals), Tone::Num),
                        Value::Str(st) => {
                            let q = math::quote_string(st);
                            if q.chars().count() > 24 {
                                let short: String = q.chars().take(21).collect();
                                t(format!("{short}...\""), Tone::Num)
                            } else {
                                t(q, Tone::Num)
                            }
                        }
                        Value::Mat(m) => t(format!("[{}×{}]", m.rows, m.cols), Tone::Result),
                        Value::StrMat { rows: mr, cols: mc, .. } => t(format!("[{mr}×{mc}]"), Tone::Result),
                    }).unwrap_or_else(|| t("", Tone::Num));
                    line.push(cell);
                }
                if *c_cnt > MAX_C {
                    line.push(t("⋯", Tone::Result));
                }
                vis.push(line);
            }
            if *r_cnt > MAX_R {
                let mut ell: Vec<MB> = (0..show_c).map(|_| t("⋮", Tone::Result)).collect();
                if *c_cnt > MAX_C {
                    ell.push(t("⋱", Tone::Result));
                }
                vis.push(ell);
            }
            MB::Mat(vis, true)
        }
        Value::Mat(m) => {
            let max_rows = 14;
            let max_cols = 14;
            let mut rows: Vec<Vec<MB>> = vec![];
            for r in 0..m.rows.min(max_rows) {
                let mut row: Vec<_> = (0..m.cols.min(max_cols)).map(|c| {
                    let re = m.get(r, c);
                    let im = m.get_imag(r, c);
                    if im == 0.0 { number_box(re, decimals) }
                    else { t(math::fmt_complex(re, im, decimals), Tone::Num) }
                }).collect();
                if m.cols > max_cols {
                    row.push(t("⋯", Tone::Result));
                }
                rows.push(row);
            }
            if m.rows > max_rows {
                let mut row: Vec<_> = (0..m.cols.min(max_cols)).map(|_| t("⋮", Tone::Result)).collect();
                if m.cols > max_cols {
                    row.push(t("⋱", Tone::Result));
                }
                rows.push(row);
            }
            MB::Mat(rows, m.range)
        }
    };
    match unit_box(&s.unit) {
        Some(u) => row(vec![val, MB::Gap(4.0), u]),
        None => val,
    }
}

/// The whole statement: `x := …`, `f(x) := …`, `… = result`.
fn grouped_sum(e: &Expr) -> MB {
    let b = expr_box(e);
    if matches!(e, Expr::Bin('+' | '-', ..) | Expr::Cmp(..)) { MB::Fence(bx(b), "(", ")") } else { b }
}

pub fn symbolic_box(expr: &Expr, modifiers: &[math::SymMod], result: Option<&Expr>) -> MB {
    let mut parts = vec![expr_box(expr), MB::Gap(6.0)];
    if !modifiers.is_empty() {
        parts.push(MB::Small(bx(op(&calcnote::symbolic::format_modifiers(modifiers)))));
        parts.push(MB::Gap(4.0));
    }
    parts.push(op("→"));
    if let Some(result) = result {
        parts.push(MB::Gap(7.0));
        parts.push(expr_box(result));
    }
    row(parts)
}

pub fn stmt_box(stmt: &Stmt, shown: Option<&Shown>, decimals: usize) -> MB {
    stmt_box_with_assignment(stmt, shown, decimals, ":=")
}

pub fn report_box(stmt: &Stmt, shown: Option<&Shown>, decimals: usize) -> MB {
    stmt_box_with_assignment(stmt, shown, decimals, "=")
}

fn stmt_box_with_assignment(stmt: &Stmt, shown: Option<&Shown>, decimals: usize, assignment: &str) -> MB {
    let assign = || row(vec![MB::Gap(5.0), op(assignment), MB::Gap(5.0)]);
    let equals = || row(vec![MB::Gap(5.0), op("="), MB::Gap(5.0)]);
    let mut v = match stmt {
        Stmt::MultiDefine { names, expr, show, unit } => {
            let target = Expr::Matrix(vec![names.iter().map(|n| Expr::Var(n.clone())).collect()]);
            let mut parts = vec![expr_box(&target), assign(), expr_box(expr)];
            if *show && shown.is_none() {
                parts.push(equals());
                if let Some(u) = unit.as_deref().and_then(|u| crate::math::parse_expr(u).ok()) { parts.push(expr_box(&u)); }
            }
            parts
        }
        Stmt::Define { name, expr, show, unit } => {
            let mut row_v = vec![name_box(name, Tone::Var), assign(), expr_box(expr)];
            if *show && shown.is_none() {
                row_v.push(MB::Gap(14.0));
                row_v.push(equals());
                if let Some(u) = unit {
                    row_v.push(expr_box(u));
                }
            }
            row_v
        }
        Stmt::IndexDefine { name, indices, expr, show, unit } => {
            let mut idx_parts = vec![];
            for (i, ix) in indices.iter().enumerate() {
                if i > 0 {
                    idx_parts.push(op(","));
                }
                idx_parts.push(expr_box(ix));
            }
            let lhs = MB::Sub(bx(name_box(name, Tone::Var)), bx(row(idx_parts)));
            let mut row_v = vec![lhs, assign(), expr_box(expr)];
            if *show && shown.is_none() {
                row_v.push(MB::Gap(14.0));
                row_v.push(equals());
                if let Some(u) = unit {
                    row_v.push(expr_box(u));
                }
            }
            row_v
        }
        Stmt::Func { name, params, expr } => {
            let mut ps = vec![];
            for (i, p) in params.iter().enumerate() {
                if i > 0 {
                    ps.push(op(", "));
                }
                ps.push(name_box(p, Tone::Var));
            }
            vec![name_box(name, Tone::Var), MB::Fence(bx(row(ps)), "(", ")"), assign(), expr_box(expr)]
        }
        Stmt::Eval { expr, unit } => {
            let mut row_v = vec![expr_box(expr), equals()];
            if shown.is_none() {
                if let Some(u) = unit {
                    row_v.push(expr_box(u));
                }
            }
            row_v
        }
        Stmt::Bare(e) => vec![expr_box(e)],
        Stmt::SymEval { expr, modifiers } => return symbolic_box(expr, modifiers, None),
    };
    if let Some(s) = shown {
        if matches!(stmt, Stmt::MultiDefine { .. } | Stmt::Define { .. } | Stmt::IndexDefine { .. }) {
            v.push(MB::Gap(14.0));
            v.push(equals());
        }
        v.push(result_box(s, decimals));
    }
    row(v)
}

#[cfg(test)]
#[test]
fn symbolic_result_retains_two_dimensional_nodes() {
    let Stmt::SymEval { expr, modifiers } = math::parse_stmt("(x^2/2) -> expand").unwrap() else { panic!() };
    let result = calcnote::symbolic::eval_symbolic(&expr, &modifiers, &math::Env::standard()).unwrap();
    let MB::Row(parts) = symbolic_box(&expr, &modifiers, Some(&result)) else { panic!() };
    assert!(parts.iter().any(|b| matches!(b, MB::Small(_))));
    assert!(parts.iter().any(|b| matches!(b, MB::T(text, Tone::Op, _) if text == "→")));
    assert!(matches!(parts.last(), Some(MB::Frac(num, _)) if matches!(num.as_ref(), MB::Sup(..))));
}

// ---------------------------------------------------------------- layout & paint

#[derive(Clone, Copy, Default)]
pub struct Size {
    pub w: f32,
    pub asc: f32,
    pub desc: f32,
}

pub struct Typesetter<'a> {
    pub painter: &'a egui::Painter,
    pub pal: &'a Palette,
}

impl<'a> Typesetter<'a> {
    fn galley(&self, s: &str, size: f32, color: Color32, italic: bool) -> std::sync::Arc<egui::Galley> {
        let mut job = LayoutJob::default();
        job.append(
            s,
            0.0,
            egui::TextFormat { font_id: FontId::new(size, FontFamily::Proportional), color, italics: italic, ..Default::default() },
        );
        self.painter.layout_job(job)
    }

    pub fn measure(&self, m: &MB, size: f32) -> Size {
        match m {
            MB::T(s, tone, it) => {
                let g = self.galley(s, size, self.pal.color(*tone), *it);
                let h = g.size().y;
                Size { w: g.size().x + if *it { size * 0.08 } else { 0.0 }, asc: h * 0.72, desc: h * 0.28 }
            }
            MB::Gap(w) => Size { w: *w * size / 16.0, asc: 0.0, desc: 0.0 },
            MB::Small(child) => self.measure(child, size * 0.8),
            MB::Row(v) => {
                let mut s = Size::default();
                for c in v {
                    let k = self.measure(c, size);
                    s.w += k.w;
                    s.asc = s.asc.max(k.asc);
                    s.desc = s.desc.max(k.desc);
                }
                s
            }
            MB::Frac(a, b) => {
                let fs = (size * 0.9).max(10.0);
                let (sa, sb) = (self.measure(a, fs), self.measure(b, fs));
                let axis = size * 0.3;
                Size { w: sa.w.max(sb.w) + size * 0.4, asc: axis + 2.0 + sa.asc + sa.desc, desc: -axis + 2.0 + sb.asc + sb.desc }
            }
            MB::Sup(a, b) => {
                let sa = self.measure(a, size);
                let sb = self.measure(b, size * 0.68);
                let lift = sa.asc * 0.55;
                Size { w: sa.w + sb.w + 1.0, asc: sa.asc.max(lift + sb.asc), desc: sa.desc }
            }
            MB::Sub(a, b) => {
                let sa = self.measure(a, size);
                let sb = self.measure(b, size * 0.68);
                let drop = size * 0.25;
                Size { w: sa.w + sb.w + 1.0, asc: sa.asc, desc: sa.desc.max(drop + sb.desc) }
            }
            MB::Sqrt(a) => {
                let sa = self.measure(a, size);
                Size { w: sa.w + size * 0.75, asc: sa.asc + 4.0, desc: sa.desc + 1.0 }
            }
            MB::NthRoot(deg, rad) => {
                let sd = self.measure(deg, size * 0.62);
                let sr = self.measure(rad, size);
                let prefix = (size * 0.65).max(sd.w + size * 0.25);
                Size {
                    w: prefix + sr.w + size * 0.15,
                    asc: (sr.asc + 4.0).max(size * 0.35 + sd.asc + sd.desc),
                    desc: sr.desc + 1.0,
                }
            }
            MB::Fence(a, _, _) => {
                let sa = self.measure(a, size);
                Size { w: sa.w + size * 0.7, asc: sa.asc.max(size * 0.72) + 1.0, desc: sa.desc.max(size * 0.28) + 1.0 }
            }
            MB::Mat(rows, _) => {
                let (cw, rh, _) = self.mat_metrics(rows, size);
                let h: f32 = rh.iter().map(|r| r.0 + r.1).sum::<f32>() + 4.0 * rh.len().saturating_sub(1) as f32;
                let w: f32 = cw.iter().sum::<f32>() + 12.0 * cw.len().saturating_sub(1) as f32 + size;
                let axis = size * 0.3;
                Size { w, asc: h / 2.0 + axis + 2.0, desc: h / 2.0 - axis + 2.0 }
            }
            MB::BigOp(_, lo, hi, body) => {
                let ss = size * 0.65;
                let sym = size * 1.6;
                let lw = lo.as_ref().map(|b| self.measure(b, ss)).unwrap_or_default();
                let hw = hi.as_ref().map(|b| self.measure(b, ss)).unwrap_or_default();
                let sb = self.measure(body, size);
                let opw = (sym * 0.7).max(lw.w).max(hw.w);
                Size {
                    w: opw + 4.0 + sb.w,
                    asc: sb.asc.max(sym * 0.6 + hw.asc + hw.desc),
                    desc: sb.desc.max(sym * 0.4 + lw.asc + lw.desc),
                }
            }
            MB::Prog(lines) => {
                let (w, _, content_h, _) = self.prog_metrics(lines, size);
                let axis = size * 0.3;
                let pad_v = 2.0;
                Size {
                    w,
                    asc: content_h / 2.0 + axis + pad_v,
                    desc: (content_h / 2.0 - axis + pad_v).max(size * 0.28),
                }
            }
        }
    }

    fn prog_metrics(&self, lines: &[MB], size: f32) -> (f32, Vec<(f32, f32)>, f32, f32) {
        let line_gap = (4.0 * size / 16.0).max(3.0);
        let mut max_w: f32 = 0.0;
        let mut rh = Vec::with_capacity(lines.len());
        for line in lines {
            let s = self.measure(line, size);
            max_w = max_w.max(s.w);
            rh.push((s.asc, s.desc));
        }
        let content_h = if lines.is_empty() {
            size
        } else {
            rh.iter().map(|(a, d)| a + d).sum::<f32>() + line_gap * lines.len().saturating_sub(1) as f32
        };
        let left_pad = (size * 0.55).max(8.0);
        let total_w = left_pad + max_w.max(size * 0.4) + 3.0;
        (total_w, rh, content_h.max(size), line_gap)
    }

    fn mat_metrics(&self, rows: &[Vec<MB>], size: f32) -> (Vec<f32>, Vec<(f32, f32)>, f32) {
        let ncols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        let mut cw = vec![0.0f32; ncols];
        let mut rh = vec![];
        for r in rows {
            let mut asc: f32 = 0.0;
            let mut desc: f32 = 0.0;
            for (j, c) in r.iter().enumerate() {
                let s = self.measure(c, size);
                cw[j] = cw[j].max(s.w);
                asc = asc.max(s.asc);
                desc = desc.max(s.desc);
            }
            rh.push((asc, desc));
        }
        (cw, rh, size)
    }

    /// Paint at `x` with the baseline at `y`. Returns the width used.
    pub fn paint(&self, m: &MB, x: f32, y: f32, size: f32) -> f32 {
        let p = self.painter;
        match m {
            MB::T(s, tone, it) => {
                let g = self.galley(s, size, self.pal.color(*tone), *it);
                let h = g.size().y;
                let w = g.size().x;
                p.galley(pos2(x, y - h * 0.72), g, Color32::WHITE);
                w + if *it { size * 0.08 } else { 0.0 }
            }
            MB::Gap(w) => *w * size / 16.0,
            MB::Small(child) => self.paint(child, x, y, size * 0.8),
            MB::Row(v) => {
                let mut cx = x;
                for c in v {
                    cx += self.paint(c, cx, y, size);
                }
                cx - x
            }
            MB::Frac(a, b) => {
                let fs = (size * 0.9).max(10.0);
                let (sa, sb) = (self.measure(a, fs), self.measure(b, fs));
                let w = sa.w.max(sb.w) + size * 0.4;
                let axis = y - size * 0.3;
                p.line_segment([pos2(x + 1.0, axis), pos2(x + w - 1.0, axis)], Stroke::new(1.2, self.pal.op));
                self.paint(a, x + (w - sa.w) / 2.0, axis - 2.0 - sa.desc, fs);
                self.paint(b, x + (w - sb.w) / 2.0, axis + 2.0 + sb.asc, fs);
                w
            }
            MB::Sup(a, b) => {
                let sa = self.measure(a, size);
                self.paint(a, x, y, size);
                let lift = sa.asc * 0.55;
                let wb = self.paint(b, x + sa.w + 1.0, y - lift, size * 0.68);
                sa.w + wb + 1.0
            }
            MB::Sub(a, b) => {
                let wa = self.paint(a, x, y, size);
                let wb = self.paint(b, x + wa + 1.0, y + size * 0.25, size * 0.68);
                wa + wb + 1.0
            }
            MB::Sqrt(a) => {
                let sa = self.measure(a, size);
                let top = y - sa.asc - 3.0;
                let bot = y + sa.desc;
                let lx = x + size * 0.6;
                let st = Stroke::new(1.3, self.pal.op);
                p.line_segment([pos2(x + 1.0, y - size * 0.25), pos2(x + size * 0.25, y - size * 0.35)], st);
                p.line_segment([pos2(x + size * 0.25, y - size * 0.35), pos2(x + size * 0.42, bot)], st);
                p.line_segment([pos2(x + size * 0.42, bot), pos2(lx, top)], st);
                p.line_segment([pos2(lx, top), pos2(lx + sa.w + 3.0, top)], st);
                self.paint(a, lx + 2.0, y, size);
                sa.w + size * 0.75
            }
            MB::NthRoot(deg, rad) => {
                let sd = self.measure(deg, size * 0.62);
                let sr = self.measure(rad, size);
                let prefix = (size * 0.65).max(sd.w + size * 0.25);
                let top = y - sr.asc - 3.0;
                let bot = y + sr.desc;
                let lx = x + prefix;
                let st = Stroke::new(1.3, self.pal.op);
                p.line_segment([pos2(lx - size * 0.5, y - size * 0.25), pos2(lx - size * 0.32, y - size * 0.32)], st);
                p.line_segment([pos2(lx - size * 0.32, y - size * 0.32), pos2(lx - size * 0.16, bot)], st);
                p.line_segment([pos2(lx - size * 0.16, bot), pos2(lx, top)], st);
                p.line_segment([pos2(lx, top), pos2(lx + sr.w + 3.0, top)], st);
                self.paint(deg, lx - size * 0.32 - sd.w, y - size * 0.35 - sd.desc, size * 0.62);
                self.paint(rad, lx + 2.0, y, size);
                prefix + sr.w + size * 0.15
            }
            MB::Fence(a, l, r) => {
                let sa = self.measure(a, size);
                let asc = sa.asc.max(size * 0.72);
                let desc = sa.desc.max(size * 0.28);
                let tall = asc + desc > size * 1.25;
                let pw = size * 0.35;
                if tall {
                    self.fence(x, y - asc, y + desc, pw, l, true);
                    self.fence(x + pw + sa.w, y - asc, y + desc, pw, r, false);
                } else {
                    self.paint(&op(l), x, y, size);
                    self.paint(&op(r), x + pw + sa.w, y, size);
                }
                self.paint(a, x + pw, y, size);
                sa.w + size * 0.7
            }
            MB::Mat(rows, table) => {
                let s = self.measure(m, size);
                let (cw, rh, _) = self.mat_metrics(rows, size);
                let top = y - s.asc + 2.0;
                let bot = y + s.desc - 2.0;
                let st = Stroke::new(1.2, self.pal.op);
                let bw = size * 0.3;
                if *table {
                    let r = egui::Rect::from_min_max(pos2(x + 2.0, top - 1.0), pos2(x + s.w - 2.0, bot + 1.0));
                    p.rect_stroke(r, 3.0, Stroke::new(1.0, self.pal.op.gamma_multiply(0.5)), egui::StrokeKind::Inside);
                } else {
                    for (bx0, dir) in [(x + 3.0, 1.0), (x + s.w - 3.0, -1.0)] {
                        p.line_segment([pos2(bx0, top), pos2(bx0, bot)], st);
                        p.line_segment([pos2(bx0, top), pos2(bx0 + dir * bw, top)], st);
                        p.line_segment([pos2(bx0, bot), pos2(bx0 + dir * bw, bot)], st);
                    }
                }
                let mut cy = top;
                for (i, r) in rows.iter().enumerate() {
                    let (asc, desc) = rh[i];
                    let base = cy + asc;
                    let mut cx = x + size * 0.5;
                    for (j, c) in r.iter().enumerate() {
                        let cs = self.measure(c, size);
                        self.paint(c, cx + cw[j] - cs.w, base, size);
                        cx += cw[j] + 12.0;
                    }
                    cy += asc + desc + 4.0;
                }
                s.w
            }
            MB::BigOp(sym, lo, hi, body) => {
                let ss = size * 0.65;
                let symsize = size * 1.6;
                let lw = lo.as_ref().map(|b| self.measure(b, ss)).unwrap_or_default();
                let hw = hi.as_ref().map(|b| self.measure(b, ss)).unwrap_or_default();
                let opw = (symsize * 0.7).max(lw.w).max(hw.w);
                let g = self.galley(sym, symsize, self.pal.op, false);
                let gw = g.size().x;
                let gh = g.size().y;
                let cy = y - size * 0.3;
                p.galley(pos2(x + (opw - gw) / 2.0, cy - gh / 2.0), g, Color32::WHITE);
                if let Some(h) = hi {
                    self.paint(h, x + (opw - hw.w) / 2.0, cy - symsize * 0.55 - hw.desc, ss);
                }
                if let Some(l) = lo {
                    self.paint(l, x + (opw - lw.w) / 2.0, cy + symsize * 0.5 + lw.asc, ss);
                }
                let wb = self.paint(body, x + opw + 4.0, y, size);
                opw + 4.0 + wb
            }
            MB::Prog(lines) => {
                let (w, rh, content_h, line_gap) = self.prog_metrics(lines, size);
                let axis = size * 0.3;
                let pad_v = 2.0;
                let asc = content_h / 2.0 + axis + pad_v;
                let content_top = y - asc + pad_v;
                let content_bot = content_top + content_h;
                let bar_x = x + 3.0;
                p.line_segment(
                    [pos2(bar_x, content_top - pad_v + 1.0), pos2(bar_x, content_bot + pad_v - 1.0)],
                    Stroke::new(1.5, self.pal.op),
                );
                let left_pad = (size * 0.55).max(8.0);
                let mut cy = content_top;
                for (line, (l_asc, l_desc)) in lines.iter().zip(rh.iter()) {
                    let base = cy + *l_asc;
                    self.paint(line, x + left_pad, base, size);
                    cy += *l_asc + *l_desc + line_gap;
                }
                w
            }
        }
    }

    fn fence(&self, x: f32, top: f32, bot: f32, w: f32, kind: &str, left: bool) {
        let st = Stroke::new(1.3, self.pal.op);
        let p = self.painter;
        let mid = (top + bot) / 2.0;
        match kind {
            "|" => {
                let cx = x + w / 2.0;
                p.line_segment([pos2(cx, top), pos2(cx, bot)], st);
            }
            _ => {
                // A smooth parenthesis.
                let (outer, inner) = if left { (x + w * 0.25, x + w * 0.8) } else { (x + w * 0.75, x + w * 0.2) };
                let n = 14;
                let pts: Vec<Pos2> = (0..=n)
                    .map(|k| {
                        let tt = k as f32 / n as f32;
                        let yy = top + (bot - top) * tt;
                        let bulge = 1.0 - ((yy - mid) / ((bot - top) / 2.0)).powi(2);
                        pos2(inner + (outer - inner) * bulge.max(0.0), yy)
                    })
                    .collect();
                p.line(pts, st);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_subscripts_and_mathcad15_boxes() {
        match name_box("x.1", Tone::Var) {
            MB::Sub(a, b) => match (*a, *b) {
                (MB::T(ba, ..), MB::T(su, ..)) => {
                    assert_eq!(ba, "x");
                    assert_eq!(su, "1");
                }
                _ => panic!("expected T in Sub"),
            },
            _ => panic!("expected Sub"),
        }
        match name_box("ξ.0_тр", Tone::Var) {
            MB::Sub(a, b) => match (*a, *b) {
                (MB::T(ba, ..), MB::T(su, ..)) => {
                    assert_eq!(ba, "ξ");
                    assert_eq!(su, "0_тр");
                }
                _ => panic!("expected T in Sub"),
            },
            _ => panic!("expected Sub"),
        }

        let nth = expr_box(&math::parse_expr("nthroot(3, 8)").unwrap());
        assert!(matches!(nth, MB::NthRoot(..)));

        let sv = expr_box(&math::parse_expr("sum(v)").unwrap());
        assert!(matches!(sv, MB::BigOp("Σ", None, None, _)));

        let pv = expr_box(&math::parse_expr("prod(v)").unwrap());
        assert!(matches!(pv, MB::BigOp("Π", None, None, _)));

        let mt = expr_box(&math::parse_expr("M^T").unwrap());
        assert!(matches!(mt, MB::Sup(_, exp) if matches!(*exp, MB::T(ref s, Tone::Op, false) if s == "T")));

        let cr = expr_box(&math::parse_expr("cross(a, b)").unwrap());
        assert!(matches!(cr, MB::Row(ref parts) if parts.iter().any(|p| matches!(p, MB::T(s, Tone::Op, false) if s == "×"))));

        let neg = expr_box(&math::parse_expr("!x").unwrap());
        assert!(matches!(neg, MB::Row(ref parts) if matches!(parts.first(), Some(MB::T(s, Tone::Op, false)) if s == "¬")));

        let stmt = math::parse_stmt("x := 1000 mm = m").unwrap();
        let shown = math::Shown { value: math::Value::num(1.0), unit: vec![("m".into(), 1.0)] };
        let mb = stmt_box(&stmt, Some(&shown), 3);
        assert!(matches!(mb, MB::Row(ref parts) if parts.len() >= 5));

        let prog = expr_box(
            &math::parse_expr("prog(s <- 0; for(i, 1..5, s <- s + i); while(s < 0, s <- 0); if(s > 0, return(s)); otherwise(0))")
                .unwrap(),
        );
        match prog {
            MB::Prog(lines) => {
                // LocalDef, For (2 lines: header + indented body), While (2 lines: header + indented body), If, Otherwise
                assert_eq!(lines.len(), 7);
            }
            _ => panic!("expected MB::Prog"),
        }

        let if_chain = expr_box(&math::parse_expr("if(c1, v1, if(c2, v2, v3))").unwrap());
        match if_chain {
            MB::Prog(lines) => {
                assert_eq!(lines.len(), 3);
                let has_kw = |m: &MB, kw: &str| match m {
                    MB::Row(parts) => parts.iter().any(|p| matches!(p, MB::T(s, Tone::Func, false) if s == kw)),
                    _ => false,
                };
                assert!(has_kw(&lines[0], "if"));
                assert!(has_kw(&lines[1], "if"));
                assert!(has_kw(&lines[2], "otherwise"));
            }
            _ => panic!("expected MB::Prog for 3-arg if chain"),
        }

        fn contains_prog(m: &MB) -> bool {
            match m {
                MB::Prog(_) => true,
                MB::Row(v) => v.iter().any(contains_prog),
                MB::Frac(a, b) | MB::Sup(a, b) | MB::Sub(a, b) | MB::NthRoot(a, b) => contains_prog(a) || contains_prog(b),
                MB::Sqrt(a) | MB::Fence(a, ..) => contains_prog(a),
                MB::Mat(rows, _) => rows.iter().any(|r| r.iter().any(contains_prog)),
                MB::BigOp(_, lo, hi, b) => {
                    lo.as_deref().is_some_and(contains_prog)
                        || hi.as_deref().is_some_and(contains_prog)
                        || contains_prog(b)
                }
                MB::Small(child) => contains_prog(child),
                MB::T(..) | MB::Gap(_) => false,
            }
        }

        let for_prog = expr_box(&math::parse_expr("prog(for(i, 1..5, prog(a <- i; a)))").unwrap());
        match for_prog {
            MB::Prog(lines) => {
                assert_eq!(lines.len(), 3);
                assert!(!lines.iter().any(contains_prog));
            }
            _ => panic!("expected MB::Prog for for-loop with prog body"),
        }
    }
}
