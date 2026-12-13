use super::escape;
use crate::math::{self, Expr, ProgStmt, Stmt, Value};
use crate::model::RegionResult;
use std::fmt::Write;

pub(super) fn write_equation(
    out: &mut String,
    stmt: &Stmt,
    result: &RegionResult,
    decimals: usize,
    size: u32,
    number: Option<(usize, u32)>,
) -> bool {
    out.push_str(r#"<w:p><w:pPr><w:pStyle w:val="Formula"/>"#);
    if let Some((_, width)) = number {
        let middle = width / 2;
        let _ = write!(
            out,
            r#"<w:tabs><w:tab w:val="center" w:pos="{middle}"/><w:tab w:val="right" w:pos="{width}"/></w:tabs>"#
        );
    }
    out.push_str("</w:pPr>");
    if number.is_some() {
        out.push_str("<w:r><w:tab/></w:r>");
    }
    out.push_str("<m:oMath>");
    let mut m = Equation { out, size };
    let mut inline_table = false;
    match stmt {
        Stmt::MultiDefine { names, expr, .. } => {
            m.expr(&Expr::Matrix(vec![names.iter().map(|n| Expr::Var(n.clone())).collect()]), 0);
            m.operator(" = ");
            m.expr(expr, 0);
        }
        Stmt::Define { name, expr, .. } => {
            m.name(name);
            m.operator(" = ");
            m.expr(expr, 0);
        }
        Stmt::IndexDefine {
            name,
            indices,
            expr,
            ..
        } => {
            m.index(&Expr::Var(name.clone()), indices);
            m.operator(" = ");
            m.expr(expr, 0);
        }
        Stmt::Func { name, params, expr } => {
            m.name(name);
            m.delimited("(", ")", |m| {
                for (i, p) in params.iter().enumerate() {
                    if i > 0 {
                        m.operator(", ");
                    }
                    m.name(p);
                }
            });
            m.operator(" = ");
            m.expr(expr, 0);
        }
        Stmt::Eval { expr, .. } | Stmt::Bare(expr) => m.expr(expr, 0),
        Stmt::SymEval { expr, modifiers } => {
            m.expr(expr, 0);
            if !modifiers.is_empty() {
                m.operator("  ");
                m.delimited("[", "]", |m| {
                    for (i, modifier) in modifiers.iter().enumerate() {
                        if i > 0 {
                            m.operator("; ");
                        }
                        m.literal(&modifier.keyword);
                        for arg in &modifier.args {
                            m.operator(", ");
                            m.expr(arg, 0);
                        }
                    }
                });
            }
            m.operator(" → ");
            if let Some(value) = &result.sym_shown {
                if let Expr::Matrix(rows) = value {
                    inline_table = rows
                        .first()
                        .is_some_and(|row| fits_matrix(rows.len(), row.len()));
                    if inline_table {
                        m.expr(value, 0);
                    }
                } else {
                    m.expr(value, 0);
                }
            }
        }
    }

    if let Some(shown) = &result.shown {
        m.operator(" = ");
        if let Value::Mat(matrix) = &shown.value {
            inline_table = fits_matrix(matrix.rows, matrix.cols);
            if inline_table {
                m.matrix(matrix.rows, matrix.cols, |m, r, c| {
                    m.operator(&math::fmt_complex(
                        matrix.get(r, c),
                        matrix.get_imag(r, c),
                        decimals,
                    ));
                });
            }
        } else {
            match &shown.value {
                Value::Num(x, _) => m.operator(&math::fmt_num_text(*x, decimals)),
                Value::Complex(a, b, _) => m.operator(&math::fmt_complex(*a, *b, decimals)),
                Value::Str(s) => m.literal(&math::quote_string(s)),
                Value::StrMat {..} => m.literal(&shown.value.string_matrix_text()),
                Value::Mat(_) => unreachable!(),
            }
        }
        if !shown.unit.is_empty() {
            if matches!(shown.value, Value::Mat(_)) && !inline_table {
                m.operator("[");
                m.literal(&math::unit_parts_text(&shown.unit));
                m.operator("]");
            } else {
                m.operator(" ");
                m.literal(&math::unit_parts_text(&shown.unit));
            }
        }
    } else if matches!(
        stmt,
        Stmt::Eval { .. } | Stmt::Define { show: true, .. } | Stmt::IndexDefine { show: true, .. }
    ) {
        m.operator(" = ");
    }
    out.push_str("</m:oMath>");
    if let Some((n, _)) = number {
        let _ = write!(out, r#"<w:r><w:tab/><w:t>({n})</w:t></w:r>"#);
    }
    out.push_str("</w:p>");
    inline_table
}

fn fits_matrix(rows: usize, cols: usize) -> bool {
    (1..=12).contains(&rows) && (1..=6).contains(&cols)
}

struct Equation<'a> {
    out: &'a mut String,
    size: u32,
}

impl Equation<'_> {
    fn run(&mut self, text: &str, kind: &str) {
        let size = self.size;
        let _ = write!(
            self.out,
            r#"<m:r>{kind}<w:rPr><w:sz w:val="{size}"/></w:rPr><m:t xml:space="preserve">{}</m:t></m:r>"#,
            escape(text)
        );
    }
    fn operator(&mut self, text: &str) {
        self.run(text, r#"<m:rPr><m:sty m:val="p"/></m:rPr>"#);
    }
    fn literal(&mut self, text: &str) {
        self.run(text, "<m:rPr><m:nor/></m:rPr>");
    }

    fn name(&mut self, name: &str) {
        if let Some(at) = name
            .find(['_', '.'])
            .filter(|&i| i > 0 && i < name.len() - 1)
        {
            self.out.push_str("<m:sSub><m:e>");
            self.run(math::greek(&name[..at]), "");
            self.out.push_str("</m:e><m:sub>");
            self.run(math::greek(&name[at + 1..]), "");
            self.out.push_str("</m:sub></m:sSub>");
        } else {
            self.run(math::greek(name), "");
        }
    }

    fn delimited(&mut self, left: &str, right: &str, content: impl FnOnce(&mut Self)) {
        let _ = write!(
            self.out,
            r#"<m:d><m:dPr><m:begChr m:val="{}"/><m:endChr m:val="{}"/></m:dPr><m:e>"#,
            escape(left),
            escape(right)
        );
        content(self);
        self.out.push_str("</m:e></m:d>");
    }

    fn fraction(&mut self, numerator: impl FnOnce(&mut Self), denominator: impl FnOnce(&mut Self)) {
        self.out.push_str("<m:f><m:num>");
        numerator(self);
        self.out.push_str("</m:num><m:den>");
        denominator(self);
        self.out.push_str("</m:den></m:f>");
    }

    fn matrix(&mut self, rows: usize, cols: usize, mut cell: impl FnMut(&mut Self, usize, usize)) {
        self.delimited("[", "]", |m| {
            m.out.push_str("<m:m>");
            for row in 0..rows {
                m.out.push_str("<m:mr>");
                for col in 0..cols {
                    m.out.push_str("<m:e>");
                    cell(m, row, col);
                    m.out.push_str("</m:e>");
                }
                m.out.push_str("</m:mr>");
            }
            m.out.push_str("</m:m>");
        });
    }

    fn index(&mut self, base: &Expr, indices: &[Expr]) {
        self.out.push_str("<m:sSub><m:e>");
        self.expr(base, 8);
        self.out.push_str("</m:e><m:sub>");
        self.args(indices);
        self.out.push_str("</m:sub></m:sSub>");
    }

    fn args(&mut self, args: &[Expr]) {
        for (i, arg) in args.iter().enumerate() {
            if i > 0 {
                self.operator(", ");
            }
            self.expr(arg, 0);
        }
    }

    fn radical(&mut self, base: &Expr, degree: Option<&Expr>) {
        self.out.push_str("<m:rad>");
        if degree.is_none() {
            self.out
                .push_str(r#"<m:radPr><m:degHide m:val="1"/></m:radPr>"#);
        }
        self.out.push_str("<m:deg>");
        if let Some(degree) = degree {
            self.expr(degree, 0);
        }
        self.out.push_str("</m:deg><m:e>");
        self.expr(base, 0);
        self.out.push_str("</m:e></m:rad>");
    }

    fn nary(
        &mut self,
        symbol: &str,
        lo: Option<&Expr>,
        hi: Option<&Expr>,
        content: impl FnOnce(&mut Self),
    ) {
        let _ = write!(
            self.out,
            r#"<m:nary><m:naryPr><m:chr m:val="{symbol}"/><m:limLoc m:val="undOvr"/>"#
        );
        if lo.is_none() {
            self.out.push_str(r#"<m:subHide m:val="1"/>"#);
        }
        if hi.is_none() {
            self.out.push_str(r#"<m:supHide m:val="1"/>"#);
        }
        self.out.push_str("</m:naryPr><m:sub>");
        if let Some(lo) = lo {
            self.expr(lo, 0);
        }
        self.out.push_str("</m:sub><m:sup>");
        if let Some(hi) = hi {
            self.expr(hi, 0);
        }
        self.out.push_str("</m:sup><m:e>");
        content(self);
        self.out.push_str("</m:e></m:nary>");
    }

    fn expr(&mut self, e: &Expr, min: u8) {
        let precedence = match e {
            Expr::Range(..) => 1,
            Expr::Cmp(..) => 2,
            Expr::Bin('+' | '-', ..) => 4,
            Expr::Bin('/', ..) => 9,
            Expr::Bin(..) | Expr::ImplMul(..) => 5,
            Expr::Neg(_) => 6,
            Expr::Num(x) | Expr::Imag(x) if *x < 0.0 => 6,
            Expr::Pow(..) => 7,
            Expr::Fact(_) | Expr::Index(..) => 8,
            _ => 9,
        };
        if precedence < min {
            self.delimited("(", ")", |m| m.expr(e, 0));
            return;
        }
        match e {
            Expr::Num(n) => self.operator(&crate::symbolic::format_expr(&Expr::Num(*n))),
            Expr::Imag(n) => self.run(&format!("{n}i"), ""),
            Expr::Var(name) => self.name(name),
            Expr::Str(s) => self.literal(&math::quote_string(s)),
            Expr::Neg(a) => {
                self.operator("−");
                self.expr(a, 6);
            }
            Expr::Bin('/', a, b) => self.fraction(|m| m.expr(a, 0), |m| m.expr(b, 0)),
            Expr::Bin(op, a, b) => {
                self.expr(a, precedence);
                self.operator(match op {
                    '+' => " + ",
                    '-' => " − ",
                    '*' => " · ",
                    _ => " / ",
                });
                self.expr(b, precedence + u8::from(*op == '-'));
            }
            Expr::ImplMul(a, b) => {
                self.expr(a, 5);
                self.operator(" ");
                self.expr(b, 5);
            }
            Expr::Pow(a, b) => {
                self.out.push_str("<m:sSup><m:e>");
                self.expr(a, 8);
                self.out.push_str("</m:e><m:sup>");
                self.expr(b, 0);
                self.out.push_str("</m:sup></m:sSup>");
            }
            Expr::Cmp(op, a, b) => {
                self.expr(a, 3);
                self.operator(match *op {
                    "==" => " = ",
                    "!=" => " ≠ ",
                    "<=" => " ≤ ",
                    ">=" => " ≥ ",
                    "<" => " < ",
                    ">" => " > ",
                    "&&" | "∧" => " ∧ ",
                    "||" | "∨" => " ∨ ",
                    op => op,
                });
                self.expr(b, 3);
            }
            Expr::Fact(a) => {
                self.expr(a, 8);
                self.operator("!");
            }
            Expr::Paren(a) => self.delimited("(", ")", |m| m.expr(a, 0)),
            Expr::Abs(a) => self.delimited("|", "|", |m| m.expr(a, 0)),
            Expr::Call(name, args) => match (name.as_str(), args.as_slice()) {
                ("sqrt", [base]) => self.radical(base, None),
                ("nthroot", [base, degree]) => self.radical(base, Some(degree)),
                ("int" | "∫", [f, x]) => self.nary("∫", None, None, |m| {
                    m.expr(f, 5);
                    m.literal(" d");
                    m.expr(x, 8);
                }),
                ("int" | "∫", [f, x, a, b]) => self.nary("∫", Some(a), Some(b), |m| {
                    m.expr(f, 5);
                    m.literal(" d");
                    m.expr(x, 8);
                }),
                ("sum" | "Σ" | "prod" | "Π", [f, x, a, b]) => {
                    let lo = Expr::Cmp("==", Box::new(x.clone()), Box::new(a.clone()));
                    self.nary(
                        if matches!(name.as_str(), "sum" | "Σ") {
                            "∑"
                        } else {
                            "∏"
                        },
                        Some(&lo),
                        Some(b),
                        |m| m.expr(f, 5),
                    );
                }
                ("deriv", [f, x]) => {
                    self.fraction(
                        |m| m.literal("d"),
                        |m| {
                            m.literal("d");
                            m.expr(x, 8);
                        },
                    );
                    self.expr(f, 5);
                }
                _ => {
                    self.literal(math::greek(name));
                    self.delimited("(", ")", |m| m.args(args));
                }
            },
            Expr::Index(a, indices) => self.index(a, indices),
            Expr::Matrix(rows) => {
                let cols = rows.first().map_or(0, Vec::len);
                if fits_matrix(rows.len(), cols) {
                    self.matrix(rows.len(), cols, |m, r, c| m.expr(&rows[r][c], 0));
                } else {
                    self.delimited("[", "]", |m| {
                        for (i, row) in rows.iter().enumerate() {
                            if i > 0 {
                                m.operator("; ");
                            }
                            m.args(row);
                        }
                    });
                }
            }
            Expr::Range(a, b, c) => {
                self.expr(a, 2);
                if let Some(b) = b {
                    self.operator(", ");
                    self.expr(b, 2);
                }
                self.operator(" … ");
                self.expr(c, 2);
            }
            Expr::Program(lines) => {
                self.literal("prog");
                self.delimited("(", ")", |m| {
                    for (i, s) in lines.iter().enumerate() {
                        if i > 0 {
                            m.operator("; ");
                        }
                        m.program(s);
                    }
                });
            }
        }
    }

    fn program(&mut self, s: &ProgStmt) {
        match s {
            ProgStmt::LocalDestructure(names, e) => { self.name(&format!("[{}]", names.join("; "))); self.operator(" = "); self.expr(e, 0); }
            ProgStmt::LocalDef(name, e) => {
                self.name(name);
                self.operator(" = ");
                self.expr(e, 0);
            }
            ProgStmt::LocalIndexDef(name, indices, e) => {
                self.index(&Expr::Var(name.clone()), indices);
                self.operator(" = ");
                self.expr(e, 0);
            }
            ProgStmt::Break => self.literal("break"),
            ProgStmt::Continue => self.literal("continue"),
            ProgStmt::Return(e) => {
                self.literal("return ");
                self.expr(e, 0);
            }
            ProgStmt::Expr(e) => self.expr(e, 0),
            ProgStmt::If(e, body) | ProgStmt::While(e, body) => {
                self.literal(if matches!(s, ProgStmt::If(..)) {
                    "if "
                } else {
                    "while "
                });
                self.expr(e, 0);
                self.operator(", ");
                self.program(body);
            }
            ProgStmt::Otherwise(s) => {
                self.literal("otherwise ");
                self.program(s);
            }
            ProgStmt::For(var, e, s) => {
                self.literal("for ");
                self.name(var);
                self.operator(" ∈ ");
                self.expr(e, 0);
                self.operator(", ");
                self.program(s);
            }
            ProgStmt::OnError(a, b) => {
                self.literal("on_error");
                self.delimited("(", ")", |m| {
                    m.program(a);
                    m.operator(", ");
                    m.program(b);
                });
            }
        }
    }
}
