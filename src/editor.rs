//! Structured 2D WYSIWYG formula editor inspired by Mathcad 15.
//!
//! Provides an AST (`EditStmt` / `EditNode`), Mathcad 15 cursor & selection (`EditState`),
//! instant operator/template hotkeys, 52-entry Latin <-> Greek toggling (`Ctrl+G`),
//! `calcnote` source serialization/parsing (`to_source` / `from_source`),
//! and 2D layout, blue L-cursor painting, and mouse hit-testing (`layout_and_paint` / `hit_test`).

use crate::math;
use crate::render::{self, Palette, Tone};
use crate::theme::Theme;
use eframe::egui::{self, Color32, FontFamily, FontId, Key, Modifiers, Pos2, Rect, Stroke, StrokeKind, pos2, text::LayoutJob, vec2};
use std::cell::RefCell;

thread_local! {
    static DEFINED: RefCell<std::collections::HashSet<String>> = RefCell::new(Default::default());
}

/// Register defined variable/function names so they render as variables even when matching unit names.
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

fn pal_color(pal: &Palette, tone: Tone) -> Color32 {
    match tone {
        Tone::Var => pal.var,
        Tone::Num => pal.num,
        Tone::Op => pal.op,
        Tone::Unit => pal.unit,
        Tone::Func => pal.func,
        Tone::Result => pal.result,
    }
}

/// Classic Mathcad 15 cursor blue, crisp on both dark and light pages.
const CURSOR_BLUE: Color32 = Color32::from_rgb(0x2e, 0x86, 0xef);

// ---------------------------------------------------------------- AST

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    InlineDiv,
    Cross,
    ImplMul,
    Eq,
    Neq,
    Lt,
    Gt,
    Le,
    Ge,
    And,
    Xor,
    Or,
}

impl BinOp {
    fn prec(self) -> u8 {
        match self {
            BinOp::Or => 1,
            BinOp::Xor => 2,
            BinOp::And => 3,
            BinOp::Eq | BinOp::Neq | BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => 4,
            BinOp::Add | BinOp::Sub => 5,
            BinOp::Mul | BinOp::InlineDiv | BinOp::Cross | BinOp::ImplMul => 6,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BigOpKind {
    Sum,
    Prod,
    DefInt,
    IndefInt,
    VecSum,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditNode {
    Placeholder,
    Atom(String),
    Neg(Box<EditNode>),
    Not(Box<EditNode>),
    Bin { op: BinOp, lhs: Box<EditNode>, rhs: Box<EditNode> },
    Frac(Box<EditNode>, Box<EditNode>),
    Pow(Box<EditNode>, Box<EditNode>),
    Sqrt(Box<EditNode>),
    NthRoot(Box<EditNode>, Box<EditNode>),
    Subscript(Box<EditNode>, Vec<EditNode>),
    Transpose(Box<EditNode>),
    Paren(Box<EditNode>),
    Abs(Box<EditNode>),
    Fact(Box<EditNode>),
    Range { start: Box<EditNode>, second: Option<Box<EditNode>>, end: Box<EditNode> },
    Call { name: Box<EditNode>, args: Vec<EditNode> },
    Matrix { rows: usize, cols: usize, cells: Vec<EditNode> },
    BigOp { kind: BigOpKind, var: Box<EditNode>, lo: Box<EditNode>, hi: Box<EditNode>, body: Box<EditNode> },
    Deriv { body: Box<EditNode>, var: Box<EditNode>, order: Option<Box<EditNode>>, at: Option<Box<EditNode>> },
    Program(Vec<EditNode>),
    LocalDef(Box<EditNode>, Box<EditNode>),
    ProgIf { body: Box<EditNode>, cond: Box<EditNode> },
    ProgOtherwise(Box<EditNode>),
    ProgFor { var: Box<EditNode>, iter: Box<EditNode>, body: Box<EditNode> },
    ProgWhile { cond: Box<EditNode>, body: Box<EditNode> },
    ProgReturn(Box<EditNode>),
    ProgBreak,
    ProgContinue,
    ProgOnError(Box<EditNode>, Box<EditNode>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditStmt {
    Bare(EditNode),
    Define { lhs: EditNode, rhs: EditNode, eval_unit: Option<EditNode> },
    Eval { expr: EditNode, unit: EditNode },
    SymEval { expr: EditNode, modifiers: EditNode },
}

fn is_absent_slot(n: &EditNode) -> bool {
    matches!(n, EditNode::Atom(s) if s.is_empty())
}

fn absent_slot() -> Box<EditNode> {
    Box::new(EditNode::Atom(String::new()))
}

impl EditNode {
    pub fn is_placeholder(&self) -> bool {
        matches!(self, EditNode::Placeholder)
    }

    pub fn is_prog_only_stmt(&self) -> bool {
        matches!(
            self,
            EditNode::LocalDef(..)
                | EditNode::ProgIf { .. }
                | EditNode::ProgOtherwise(_)
                | EditNode::ProgFor { .. }
                | EditNode::ProgWhile { .. }
                | EditNode::ProgReturn(_)
                | EditNode::ProgBreak
                | EditNode::ProgContinue
                | EditNode::ProgOnError(..)
        )
    }

    pub fn is_numeric_atom(s: &str) -> bool {
        if s.is_empty() {
            return false;
        }
        if s == "." {
            return true;
        }
        let mut chars = s.chars();
        let first = chars.next().unwrap();
        first.is_ascii_digit() || (first == '.' && chars.next().is_some_and(|c| c.is_ascii_digit()))
    }

    /// Child node at index `i` according to fixed per-variant child numbering.
    pub fn child(&self, i: usize) -> Option<&EditNode> {
        match self {
            EditNode::Placeholder | EditNode::Atom(_) | EditNode::ProgBreak | EditNode::ProgContinue => None,
            EditNode::Neg(x)
            | EditNode::Not(x)
            | EditNode::Sqrt(x)
            | EditNode::Transpose(x)
            | EditNode::Paren(x)
            | EditNode::Abs(x)
            | EditNode::Fact(x) => (i == 0).then_some(x.as_ref()),
            EditNode::Bin { lhs, rhs, .. } | EditNode::Frac(lhs, rhs) | EditNode::Pow(lhs, rhs) | EditNode::NthRoot(lhs, rhs) => match i {
                0 => Some(lhs.as_ref()),
                1 => Some(rhs.as_ref()),
                _ => None,
            },
            EditNode::Subscript(base, idxs) => {
                if i == 0 {
                    Some(base.as_ref())
                } else {
                    idxs.get(i - 1)
                }
            }
            EditNode::Range { start, second, end } => match (i, second) {
                (0, _) => Some(start.as_ref()),
                (1, Some(s)) => Some(s.as_ref()),
                (2, Some(_)) => Some(end.as_ref()),
                (1, None) => Some(end.as_ref()),
                _ => None,
            },
            EditNode::Call { name, args } => {
                if i == 0 {
                    Some(name.as_ref())
                } else {
                    args.get(i - 1)
                }
            }
            EditNode::Matrix { cells, .. } => cells.get(i),
            EditNode::BigOp { var, lo, hi, body, .. } => match i {
                0 => Some(var.as_ref()),
                1 => Some(lo.as_ref()),
                2 => Some(hi.as_ref()),
                3 => Some(body.as_ref()),
                _ => None,
            },
            EditNode::Deriv { body, var, order, at } => match i {
                0 => Some(body.as_ref()),
                1 => Some(var.as_ref()),
                2 => order.as_deref(),
                3 => at.as_deref(),
                _ => None,
            },
            EditNode::Program(lines) => lines.get(i),
            EditNode::LocalDef(lhs, rhs) | EditNode::ProgOnError(lhs, rhs) => match i {
                0 => Some(lhs.as_ref()),
                1 => Some(rhs.as_ref()),
                _ => None,
            },
            EditNode::ProgIf { body, cond } => match i {
                0 => Some(body.as_ref()),
                1 => Some(cond.as_ref()),
                _ => None,
            },
            EditNode::ProgOtherwise(body) | EditNode::ProgReturn(body) => (i == 0).then_some(body.as_ref()),
            EditNode::ProgFor { var, iter, body } => match i {
                0 => Some(var.as_ref()),
                1 => Some(iter.as_ref()),
                2 => Some(body.as_ref()),
                _ => None,
            },
            EditNode::ProgWhile { cond, body } => match i {
                0 => Some(cond.as_ref()),
                1 => Some(body.as_ref()),
                _ => None,
            },
        }
    }

    pub fn child_mut(&mut self, i: usize) -> Option<&mut EditNode> {
        match self {
            EditNode::Placeholder | EditNode::Atom(_) | EditNode::ProgBreak | EditNode::ProgContinue => None,
            EditNode::Neg(x)
            | EditNode::Not(x)
            | EditNode::Sqrt(x)
            | EditNode::Transpose(x)
            | EditNode::Paren(x)
            | EditNode::Abs(x)
            | EditNode::Fact(x) => (i == 0).then_some(x.as_mut()),
            EditNode::Bin { lhs, rhs, .. } | EditNode::Frac(lhs, rhs) | EditNode::Pow(lhs, rhs) | EditNode::NthRoot(lhs, rhs) => match i {
                0 => Some(lhs.as_mut()),
                1 => Some(rhs.as_mut()),
                _ => None,
            },
            EditNode::Subscript(base, idxs) => {
                if i == 0 {
                    Some(base.as_mut())
                } else {
                    idxs.get_mut(i - 1)
                }
            }
            EditNode::Range { start, second, end } => match (i, second) {
                (0, _) => Some(start.as_mut()),
                (1, Some(s)) => Some(s.as_mut()),
                (2, Some(_)) => Some(end.as_mut()),
                (1, None) => Some(end.as_mut()),
                _ => None,
            },
            EditNode::Call { name, args } => {
                if i == 0 {
                    Some(name.as_mut())
                } else {
                    args.get_mut(i - 1)
                }
            }
            EditNode::Matrix { cells, .. } => cells.get_mut(i),
            EditNode::BigOp { var, lo, hi, body, .. } => match i {
                0 => Some(var.as_mut()),
                1 => Some(lo.as_mut()),
                2 => Some(hi.as_mut()),
                3 => Some(body.as_mut()),
                _ => None,
            },
            EditNode::Deriv { body, var, order, at } => match i {
                0 => Some(body.as_mut()),
                1 => Some(var.as_mut()),
                2 => order.as_deref_mut(),
                3 => at.as_deref_mut(),
                _ => None,
            },
            EditNode::Program(lines) => lines.get_mut(i),
            EditNode::LocalDef(lhs, rhs) | EditNode::ProgOnError(lhs, rhs) => match i {
                0 => Some(lhs.as_mut()),
                1 => Some(rhs.as_mut()),
                _ => None,
            },
            EditNode::ProgIf { body, cond } => match i {
                0 => Some(body.as_mut()),
                1 => Some(cond.as_mut()),
                _ => None,
            },
            EditNode::ProgOtherwise(body) | EditNode::ProgReturn(body) => (i == 0).then_some(body.as_mut()),
            EditNode::ProgFor { var, iter, body } => match i {
                0 => Some(var.as_mut()),
                1 => Some(iter.as_mut()),
                2 => Some(body.as_mut()),
                _ => None,
            },
            EditNode::ProgWhile { cond, body } => match i {
                0 => Some(cond.as_mut()),
                1 => Some(body.as_mut()),
                _ => None,
            },
        }
    }

    /// Active child indices in visual left-to-right / Tab traversal order.
    pub fn visual_child_order(&self) -> Vec<usize> {
        match self {
            EditNode::Placeholder | EditNode::Atom(_) | EditNode::ProgBreak | EditNode::ProgContinue => vec![],
            EditNode::Neg(_)
            | EditNode::Not(_)
            | EditNode::Sqrt(_)
            | EditNode::Transpose(_)
            | EditNode::Paren(_)
            | EditNode::Abs(_)
            | EditNode::Fact(_) => vec![0],
            EditNode::Bin { .. } | EditNode::Frac(..) | EditNode::Pow(..) | EditNode::NthRoot(..) => vec![0, 1],
            EditNode::Subscript(_, idxs) => (0..=idxs.len()).collect(),
            EditNode::Range { second, .. } => {
                if second.is_some() {
                    vec![0, 1, 2]
                } else {
                    vec![0, 1]
                }
            }
            EditNode::Call { args, .. } => (0..=args.len()).collect(),
            EditNode::Matrix { cells, .. } => (0..cells.len()).collect(),
            EditNode::BigOp { kind, lo, hi, .. } => match kind {
                BigOpKind::Sum | BigOpKind::Prod => {
                    if is_absent_slot(lo) && is_absent_slot(hi) {
                        vec![0, 3]
                    } else {
                        vec![0, 1, 2, 3]
                    }
                }
                BigOpKind::VecSum => vec![3],
                BigOpKind::DefInt => vec![1, 2, 3, 0],
                BigOpKind::IndefInt => vec![3, 0],
            },
            EditNode::Deriv { order, at, .. } => {
                let mut v = vec![];
                if order.is_some() {
                    v.push(2);
                }
                v.push(1);
                v.push(0);
                if at.is_some() {
                    v.push(3);
                }
                v
            }
            EditNode::Program(lines) => (0..lines.len()).collect(),
            EditNode::LocalDef(..) | EditNode::ProgIf { .. } | EditNode::ProgWhile { .. } | EditNode::ProgOnError(..) => vec![0, 1],
            EditNode::ProgOtherwise(_) | EditNode::ProgReturn(_) => vec![0],
            EditNode::ProgFor { .. } => vec![0, 1, 2],
        }
    }

    fn has_placeholder_inner(&self) -> bool {
        if matches!(self, EditNode::Placeholder) {
            return true;
        }
        self.visual_child_order().into_iter().any(|i| self.child(i).is_some_and(|c| c.has_placeholder_inner()))
    }
}

impl EditStmt {
    pub fn child(&self, i: usize) -> Option<&EditNode> {
        match self {
            EditStmt::Bare(e) => (i == 0).then_some(e),
            EditStmt::Define { lhs, rhs, eval_unit } => match i {
                0 => Some(lhs),
                1 => Some(rhs),
                2 => eval_unit.as_ref(),
                _ => None,
            },
            EditStmt::Eval { expr, unit } => match i {
                0 => Some(expr),
                1 => Some(unit),
                _ => None,
            },
            EditStmt::SymEval { expr, modifiers } => match i { 0 => Some(expr), 1 => Some(modifiers), _ => None },
        }
    }

    pub fn child_mut(&mut self, i: usize) -> Option<&mut EditNode> {
        match self {
            EditStmt::Bare(e) => (i == 0).then_some(e),
            EditStmt::Define { lhs, rhs, eval_unit } => match i {
                0 => Some(lhs),
                1 => Some(rhs),
                2 => eval_unit.as_mut(),
                _ => None,
            },
            EditStmt::Eval { expr, unit } => match i {
                0 => Some(expr),
                1 => Some(unit),
                _ => None,
            },
            EditStmt::SymEval { expr, modifiers } => match i { 0 => Some(expr), 1 => Some(modifiers), _ => None },
        }
    }

    pub fn child_count(&self) -> usize {
        match self {
            EditStmt::Bare(_) => 1,
            EditStmt::Define { eval_unit, .. } => {
                if eval_unit.is_some() {
                    3
                } else {
                    2
                }
            }
            EditStmt::Eval { .. } | EditStmt::SymEval { .. } => 2,
        }
    }

    pub fn node_at(&self, path: &[usize]) -> Option<&EditNode> {
        let (&first, rest) = path.split_first()?;
        let mut cur = self.child(first)?;
        for &idx in rest {
            cur = cur.child(idx)?;
        }
        Some(cur)
    }

    pub fn node_at_mut(&mut self, path: &[usize]) -> Option<&mut EditNode> {
        let (&first, rest) = path.split_first()?;
        let mut cur = self.child_mut(first)?;
        for &idx in rest {
            cur = cur.child_mut(idx)?;
        }
        Some(cur)
    }

    pub fn has_placeholders(&self) -> bool {
        match self {
            EditStmt::Bare(e) => e.has_placeholder_inner(),
            EditStmt::Define { lhs, rhs, eval_unit } => {
                lhs.has_placeholder_inner() || rhs.has_placeholder_inner() || eval_unit.as_ref().is_some_and(|u| !u.is_placeholder() && u.has_placeholder_inner())
            }
            EditStmt::Eval { expr, unit } => expr.has_placeholder_inner() || (!unit.is_placeholder() && unit.has_placeholder_inner()),
            EditStmt::SymEval { expr, modifiers } => expr.has_placeholder_inner()
                || matches!(modifiers, EditNode::Atom(s) if s.contains('▪')),
        }
    }
}

// ---------------------------------------------------------------- serialization (to_source)

impl EditNode {
    fn prec(&self) -> u8 {
        match self {
            EditNode::Range { .. } => 0,
            EditNode::Bin { op, .. } => op.prec(),
            EditNode::Neg(_) | EditNode::Not(_) => 7,
            EditNode::Frac(..) => 6,
            EditNode::Pow(..) => 8,
            EditNode::Fact(_) | EditNode::Transpose(_) | EditNode::Subscript(..) => 9,
            _ => 10,
        }
    }

    fn is_paren_like(&self) -> bool {
        matches!(self, EditNode::Paren(_) | EditNode::Abs(_) | EditNode::Atom(_) | EditNode::Placeholder | EditNode::Call { .. } | EditNode::Matrix { .. } | EditNode::Sqrt(_) | EditNode::NthRoot(..) | EditNode::Program(_))
    }

    fn fmt_with_prec(&self, min_prec: u8, out: &mut String) {
        let need_paren = self.prec() < min_prec && !self.is_paren_like();
        if need_paren {
            out.push('(');
        }
        match self {
            EditNode::Placeholder => out.push('▪'),
            EditNode::Atom(s) => {
                if !EditNode::is_numeric_atom(s) && !s.starts_with('"') && s.contains('.') {
                    out.push_str(&s.replace('.', "_"));
                } else {
                    out.push_str(s);
                }
            }
            EditNode::Neg(x) => {
                out.push('-');
                x.fmt_with_prec(7, out);
            }
            EditNode::Not(x) => {
                out.push('¬');
                x.fmt_with_prec(7, out);
            }
            EditNode::Bin { op, lhs, rhs } => match op {
                BinOp::Cross => {
                    out.push_str("cross(");
                    lhs.fmt_with_prec(0, out);
                    out.push_str(", ");
                    rhs.fmt_with_prec(0, out);
                    out.push(')');
                }
                BinOp::ImplMul => {
                    lhs.fmt_with_prec(6, out);
                    let need_star = matches!(lhs.as_ref(), EditNode::Atom(s) if !EditNode::is_numeric_atom(s)) && matches!(rhs.as_ref(), EditNode::Paren(_));
                    if need_star {
                        out.push_str(" * ");
                    } else {
                        out.push(' ');
                    }
                    rhs.fmt_with_prec(7, out);
                }
                _ => {
                    let sym = match op {
                        BinOp::Add => " + ",
                        BinOp::Sub => " - ",
                        BinOp::Mul => " * ",
                        BinOp::InlineDiv => " ÷ ",
                        BinOp::Eq => " == ",
                        BinOp::Neq => " != ",
                        BinOp::Lt => " < ",
                        BinOp::Gt => " > ",
                        BinOp::Le => " <= ",
                        BinOp::Ge => " >= ",
                        BinOp::And => " && ",
                        BinOp::Xor => " ⊕ ",
                        BinOp::Or => " || ",
                        BinOp::Cross | BinOp::ImplMul => unreachable!(),
                    };
                    let lp = op.prec();
                    let rp = match op {
                        BinOp::Sub | BinOp::InlineDiv => lp + 1,
                        _ => lp,
                    };
                    lhs.fmt_with_prec(lp, out);
                    out.push_str(sym);
                    rhs.fmt_with_prec(rp, out);
                }
            },
            EditNode::Frac(num, den) => {
                num.fmt_with_prec(6, out);
                out.push_str(" / ");
                let den_needs_paren = matches!(
                    den.as_ref(),
                    EditNode::Bin { .. } | EditNode::Frac(..) | EditNode::Neg(_) | EditNode::Not(_) | EditNode::Range { .. }
                );
                if den_needs_paren {
                    out.push('(');
                    den.fmt_with_prec(0, out);
                    out.push(')');
                } else {
                    den.fmt_with_prec(7, out);
                }
            }
            EditNode::Pow(base, exp) => {
                let base_needs_paren = matches!(
                    base.as_ref(),
                    EditNode::Bin { .. } | EditNode::Frac(..) | EditNode::Neg(_) | EditNode::Not(_) | EditNode::Pow(..) | EditNode::Range { .. }
                );
                if base_needs_paren {
                    out.push('(');
                    base.fmt_with_prec(0, out);
                    out.push(')');
                } else {
                    base.fmt_with_prec(9, out);
                }
                out.push('^');
                let exp_needs_paren = matches!(
                    exp.as_ref(),
                    EditNode::Bin { .. } | EditNode::Frac(..) | EditNode::Neg(_) | EditNode::Not(_) | EditNode::Range { .. }
                );
                if exp_needs_paren {
                    out.push('(');
                    exp.fmt_with_prec(0, out);
                    out.push(')');
                } else {
                    exp.fmt_with_prec(8, out);
                }
            }
            EditNode::Sqrt(x) => {
                out.push_str("sqrt(");
                x.fmt_with_prec(0, out);
                out.push(')');
            }
            EditNode::NthRoot(deg, rad) => {
                out.push_str("nthroot(");
                deg.fmt_with_prec(0, out);
                out.push_str(", ");
                rad.fmt_with_prec(0, out);
                out.push(')');
            }
            EditNode::Subscript(base, idxs) => {
                base.fmt_with_prec(9, out);
                out.push('[');
                for (i, idx) in idxs.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    idx.fmt_with_prec(0, out);
                }
                out.push(']');
            }
            EditNode::Transpose(m) => {
                let wrap = matches!(m.as_ref(), EditNode::Bin { .. } | EditNode::Frac(..) | EditNode::Neg(_) | EditNode::Not(_) | EditNode::Range { .. });
                if wrap {
                    out.push('(');
                    m.fmt_with_prec(0, out);
                    out.push(')');
                } else {
                    m.fmt_with_prec(9, out);
                }
                out.push_str("^T");
            }
            EditNode::Paren(x) => {
                out.push('(');
                x.fmt_with_prec(0, out);
                out.push(')');
            }
            EditNode::Abs(x) => {
                out.push('|');
                x.fmt_with_prec(0, out);
                out.push('|');
            }
            EditNode::Fact(x) => {
                let wrap = matches!(x.as_ref(), EditNode::Bin { .. } | EditNode::Frac(..) | EditNode::Neg(_) | EditNode::Not(_) | EditNode::Range { .. });
                if wrap {
                    out.push('(');
                    x.fmt_with_prec(0, out);
                    out.push(')');
                } else {
                    x.fmt_with_prec(9, out);
                }
                out.push('!');
            }
            EditNode::Range { start, second, end } => {
                start.fmt_with_prec(1, out);
                if let Some(s) = second {
                    out.push_str(", ");
                    s.fmt_with_prec(1, out);
                }
                out.push_str(" .. ");
                end.fmt_with_prec(1, out);
            }
            EditNode::Call { name, args } => {
                name.fmt_with_prec(10, out);
                out.push('(');
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    a.fmt_with_prec(0, out);
                }
                out.push(')');
            }
            EditNode::Matrix { rows, cols, cells } => {
                out.push('[');
                for r in 0..*rows {
                    if r > 0 {
                        out.push_str("; ");
                    }
                    for c in 0..*cols {
                        if c > 0 {
                            out.push_str(", ");
                        }
                        if let Some(cell) = cells.get(r * cols + c) {
                            cell.fmt_with_prec(0, out);
                        } else {
                            out.push('▪');
                        }
                    }
                }
                out.push(']');
            }
            EditNode::BigOp { kind, var, lo, hi, body } => match kind {
                BigOpKind::VecSum => {
                    out.push_str("sum(");
                    body.fmt_with_prec(0, out);
                    out.push(')');
                }
                BigOpKind::Sum | BigOpKind::Prod => {
                    let fname = if *kind == BigOpKind::Sum { "sum" } else { "prod" };
                    out.push_str(fname);
                    out.push('(');
                    body.fmt_with_prec(0, out);
                    out.push_str(", ");
                    var.fmt_with_prec(0, out);
                    if !(is_absent_slot(lo) && is_absent_slot(hi)) {
                        out.push_str(", ");
                        lo.fmt_with_prec(0, out);
                        out.push_str(", ");
                        hi.fmt_with_prec(0, out);
                    }
                    out.push(')');
                }
                BigOpKind::DefInt => {
                    out.push_str("int(");
                    body.fmt_with_prec(0, out);
                    out.push_str(", ");
                    var.fmt_with_prec(0, out);
                    out.push_str(", ");
                    lo.fmt_with_prec(0, out);
                    out.push_str(", ");
                    hi.fmt_with_prec(0, out);
                    out.push(')');
                }
                BigOpKind::IndefInt => {
                    out.push_str("int(");
                    body.fmt_with_prec(0, out);
                    out.push_str(", ");
                    var.fmt_with_prec(0, out);
                    out.push(')');
                }
            },
            EditNode::Deriv { body, var, order, at } => {
                match (order.as_deref(), at.as_deref()) {
                    (Some(ord), None) => {
                        out.push_str("derivn(");
                        body.fmt_with_prec(0, out);
                        out.push_str(", ");
                        var.fmt_with_prec(0, out);
                        out.push_str(", ");
                        ord.fmt_with_prec(0, out);
                        out.push(')');
                    }
                    (Some(ord), Some(a)) => {
                        out.push_str("deriv(");
                        body.fmt_with_prec(0, out);
                        out.push_str(", ");
                        var.fmt_with_prec(0, out);
                        out.push_str(", ");
                        a.fmt_with_prec(0, out);
                        out.push_str(", ");
                        ord.fmt_with_prec(0, out);
                        out.push(')');
                    }
                    (None, Some(a)) => {
                        out.push_str("deriv(");
                        body.fmt_with_prec(0, out);
                        out.push_str(", ");
                        var.fmt_with_prec(0, out);
                        out.push_str(", ");
                        a.fmt_with_prec(0, out);
                        out.push(')');
                    }
                    (None, None) => {
                        out.push_str("deriv(");
                        body.fmt_with_prec(0, out);
                        out.push_str(", ");
                        var.fmt_with_prec(0, out);
                        out.push(')');
                    }
                }
            }
            EditNode::Program(lines) => {
                out.push_str("prog(");
                for (i, line) in lines.iter().enumerate() {
                    if i > 0 {
                        out.push_str("; ");
                    }
                    line.fmt_with_prec(0, out);
                }
                out.push(')');
            }
            EditNode::LocalDef(lhs, rhs) => {
                lhs.fmt_with_prec(0, out);
                out.push_str(" <- ");
                rhs.fmt_with_prec(0, out);
            }
            EditNode::ProgIf { body, cond } => {
                out.push_str("if(");
                cond.fmt_with_prec(0, out);
                out.push_str(", ");
                body.fmt_with_prec(0, out);
                out.push(')');
            }
            EditNode::ProgOtherwise(body) => {
                out.push_str("otherwise(");
                body.fmt_with_prec(0, out);
                out.push(')');
            }
            EditNode::ProgFor { var, iter, body } => {
                out.push_str("for(");
                var.fmt_with_prec(0, out);
                out.push_str(", ");
                iter.fmt_with_prec(0, out);
                out.push_str(", ");
                body.fmt_with_prec(0, out);
                out.push(')');
            }
            EditNode::ProgWhile { cond, body } => {
                out.push_str("while(");
                cond.fmt_with_prec(0, out);
                out.push_str(", ");
                body.fmt_with_prec(0, out);
                out.push(')');
            }
            EditNode::ProgReturn(expr) => {
                out.push_str("return(");
                expr.fmt_with_prec(0, out);
                out.push(')');
            }
            EditNode::ProgBreak => out.push_str("break"),
            EditNode::ProgContinue => out.push_str("continue"),
            EditNode::ProgOnError(body, fallback) => {
                out.push_str("on_error(");
                body.fmt_with_prec(0, out);
                out.push_str(", ");
                fallback.fmt_with_prec(0, out);
                out.push(')');
            }
        }
        if need_paren {
            out.push(')');
        }
    }

    pub fn to_source(&self) -> String {
        let mut s = String::new();
        self.fmt_with_prec(0, &mut s);
        s
    }
}

impl EditStmt {
    pub fn to_source(&self) -> String {
        match self {
            EditStmt::Bare(EditNode::Placeholder) => String::new(),
            EditStmt::Bare(e) => e.to_source(),
            EditStmt::Define { lhs, rhs, eval_unit } => {
                let mut s = format!("{} := {}", lhs.to_source(), rhs.to_source());
                if let Some(u) = eval_unit {
                    if u.is_placeholder() {
                        s.push_str(" =");
                    } else {
                        s.push_str(" = ");
                        s.push_str(&u.to_source());
                    }
                }
                s
            }
            EditStmt::Eval { expr, unit } => {
                if unit.is_placeholder() {
                    format!("{} =", expr.to_source())
                } else {
                    format!("{} = {}", expr.to_source(), unit.to_source())
                }
            }
            EditStmt::SymEval { expr, modifiers } => {
                let mut src = format!("{} ->", expr.to_source());
                if !modifiers.is_placeholder() {
                    let tail = modifiers.to_source();
                    if !tail.trim().is_empty() { src.push(' '); src.push_str(tail.trim()); }
                }
                src
            }
        }
    }
}

// ---------------------------------------------------------------- parser (from_source)

#[derive(Clone, Debug, PartialEq)]
enum SrcTok {
    Atom(String),
    Placeholder,
    Op(&'static str),
}

fn tokenize_src(src: &str) -> Result<Vec<SrcTok>, ()> {
    let cs: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut out = vec![];
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '▪' || c == '‸' {
            out.push(SrcTok::Placeholder);
            i += 1;
            continue;
        }
        if c == '"' {
            let end = math::string_end(&cs, i).unwrap_or(cs.len());
            out.push(SrcTok::Atom(cs[i..end].iter().collect()));
            i = end;
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && i + 1 < cs.len() && cs[i + 1].is_ascii_digit()) {
            let st = i;
            while i < cs.len() && cs[i].is_ascii_digit() {
                i += 1;
            }
            if i < cs.len() && cs[i] == '.' && !(i + 1 < cs.len() && cs[i + 1] == '.') {
                i += 1;
                while i < cs.len() && cs[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if i < cs.len() && (cs[i] == 'e' || cs[i] == 'E') {
                let mut j = i + 1;
                if j < cs.len() && (cs[j] == '+' || cs[j] == '-') {
                    j += 1;
                }
                if j < cs.len() && cs[j].is_ascii_digit() {
                    i = j;
                    while i < cs.len() && cs[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            if math::imaginary_suffix(&cs, i) {
                i += 1;
            }
            out.push(SrcTok::Atom(cs[st..i].iter().collect()));
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == '°' || c == '∞' {
            let st = i;
            i += 1;
            while i < cs.len() && (cs[i].is_alphanumeric() || matches!(cs[i], '_' | '\'' | '′' | '″')) {
                i += 1;
            }
            out.push(SrcTok::Atom(cs[st..i].iter().collect()));
            continue;
        }
        let two: String = cs[i..(i + 2).min(cs.len())].iter().collect();
        let op2 = match two.as_str() {
            ":=" => Some(":="),
            "<-" => Some("<-"),
            ".." => Some(".."),
            "<=" => Some("<="),
            ">=" => Some(">="),
            "==" => Some("=="),
            "!=" => Some("!="),
            "&&" => Some("&&"),
            "||" => Some("||"),
            "**" => Some("^"),
            _ => None,
        };
        if let Some(o) = op2 {
            out.push(SrcTok::Op(o));
            i += 2;
            continue;
        }
        let op = match c {
            '+' => "+",
            '-' | '−' => "-",
            '*' | '·' => "*",
            '×' => "×",
            '/' => "/",
            '÷' => "÷",
            '^' => "^",
            '(' => "(",
            ')' => ")",
            '[' => "[",
            ']' => "]",
            ',' => ",",
            ';' => ";",
            '=' => "=",
            '<' => "<",
            '>' => ">",
            '!' => "!",
            '|' => "|",
            '¬' => "¬",
            '≔' => ":=",
            '←' => "<-",
            '≤' => "<=",
            '≥' => ">=",
            '≠' => "!=",
            '∧' => "&&",
            '⊕' => "⊕",
            '∨' => "||",
            '√' => "√",
            '…' => "..",
            _ => return Err(()),
        };
        out.push(SrcTok::Op(op));
        i += 1;
    }
    Ok(out)
}

struct SrcParser {
    t: Vec<SrcTok>,
    p: usize,
}

impl SrcParser {
    fn peek(&self) -> Option<&SrcTok> {
        self.t.get(self.p)
    }
    fn is_op(&self, o: &str) -> bool {
        matches!(self.peek(), Some(SrcTok::Op(x)) if *x == o)
    }
    fn eat(&mut self, o: &str) -> bool {
        if self.is_op(o) {
            self.p += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, o: &str) -> Result<(), ()> {
        if self.eat(o) { Ok(()) } else { Err(()) }
    }
    fn strip_paren(n: EditNode) -> EditNode {
        match n {
            EditNode::Paren(inner) => Self::strip_paren(*inner),
            other => other,
        }
    }

    fn range_or_expr(&mut self) -> Result<EditNode, ()> {
        let a = self.or_expr()?;
        let save = self.p;
        if self.eat(",") {
            if let Ok(b) = self.or_expr() {
                if self.eat("..") {
                    let c = self.or_expr()?;
                    return Ok(EditNode::Range {
                        start: Box::new(a),
                        second: Some(Box::new(b)),
                        end: Box::new(c),
                    });
                }
            }
            self.p = save;
            return Ok(a);
        }
        if self.eat("..") {
            let b = self.or_expr()?;
            return Ok(EditNode::Range { start: Box::new(a), second: None, end: Box::new(b) });
        }
        Ok(a)
    }

    fn expr(&mut self) -> Result<EditNode, ()> {
        let a = self.or_expr()?;
        if self.eat("..") {
            let b = self.or_expr()?;
            return Ok(EditNode::Range { start: Box::new(a), second: None, end: Box::new(b) });
        }
        Ok(a)
    }

    fn or_expr(&mut self) -> Result<EditNode, ()> {
        let mut a = self.xor_expr()?;
        while self.eat("||") {
            let b = self.xor_expr()?;
            a = EditNode::Bin { op: BinOp::Or, lhs: Box::new(a), rhs: Box::new(b) };
        }
        Ok(a)
    }

    fn xor_expr(&mut self) -> Result<EditNode, ()> {
        let mut a = self.and_expr()?;
        while self.eat("⊕") {
            a = EditNode::Bin { op: BinOp::Xor, lhs: Box::new(a), rhs: Box::new(self.and_expr()?) };
        }
        Ok(a)
    }

    fn and_expr(&mut self) -> Result<EditNode, ()> {
        let mut a = self.cmp()?;
        while self.eat("&&") {
            let b = self.cmp()?;
            a = EditNode::Bin { op: BinOp::And, lhs: Box::new(a), rhs: Box::new(b) };
        }
        Ok(a)
    }

    fn cmp(&mut self) -> Result<EditNode, ()> {
        let a = self.add()?;
        let ops = [
            ("==", BinOp::Eq),
            ("!=", BinOp::Neq),
            ("<=", BinOp::Le),
            (">=", BinOp::Ge),
            ("<", BinOp::Lt),
            (">", BinOp::Gt),
        ];
        for (sym, op) in ops {
            if self.eat(sym) {
                let b = self.add()?;
                return Ok(EditNode::Bin { op, lhs: Box::new(a), rhs: Box::new(b) });
            }
        }
        Ok(a)
    }

    fn add(&mut self) -> Result<EditNode, ()> {
        let mut a = self.mul()?;
        loop {
            if self.eat("+") {
                let b = self.mul()?;
                a = EditNode::Bin { op: BinOp::Add, lhs: Box::new(a), rhs: Box::new(b) };
            } else if self.eat("-") {
                let b = self.mul()?;
                a = EditNode::Bin { op: BinOp::Sub, lhs: Box::new(a), rhs: Box::new(b) };
            } else {
                return Ok(a);
            }
        }
    }

    fn starts_primary(&self) -> bool {
        match self.peek() {
            Some(SrcTok::Atom(_)) | Some(SrcTok::Placeholder) => true,
            Some(SrcTok::Op(o)) => matches!(*o, "(" | "√" | "¬"),
            None => false,
        }
    }

    fn mul(&mut self) -> Result<EditNode, ()> {
        let mut a = self.unary()?;
        loop {
            if self.eat("*") {
                let b = self.unary()?;
                a = EditNode::Bin { op: BinOp::Mul, lhs: Box::new(a), rhs: Box::new(b) };
            } else if self.eat("×") {
                let b = self.unary()?;
                a = EditNode::Bin { op: BinOp::Cross, lhs: Box::new(a), rhs: Box::new(b) };
            } else if self.eat("÷") {
                let b = self.unary()?;
                a = EditNode::Bin { op: BinOp::InlineDiv, lhs: Box::new(a), rhs: Box::new(b) };
            } else if self.eat("/") {
                let b = self.unary()?;
                a = EditNode::Frac(Box::new(Self::strip_paren(a)), Box::new(Self::strip_paren(b)));
            } else if self.starts_primary() {
                let b = self.pow()?;
                a = EditNode::Bin { op: BinOp::ImplMul, lhs: Box::new(a), rhs: Box::new(b) };
            } else {
                return Ok(a);
            }
        }
    }

    fn unary(&mut self) -> Result<EditNode, ()> {
        if self.eat("-") {
            return Ok(EditNode::Neg(Box::new(self.unary()?)));
        }
        if self.eat("¬") {
            return Ok(EditNode::Not(Box::new(self.unary()?)));
        }
        if self.eat("+") {
            return self.unary();
        }
        self.pow()
    }

    fn pow(&mut self) -> Result<EditNode, ()> {
        let base = self.postfix()?;
        if self.eat("^") {
            if matches!(self.peek(), Some(SrcTok::Atom(s)) if s == "T") {
                self.p += 1;
                return Ok(EditNode::Transpose(Box::new(base)));
            }
            let e = Self::strip_paren(self.unary()?);
            return Ok(EditNode::Pow(Box::new(base), Box::new(e)));
        }
        Ok(base)
    }

    fn postfix(&mut self) -> Result<EditNode, ()> {
        let mut e = self.primary()?;
        loop {
            if self.eat("!") {
                e = EditNode::Fact(Box::new(e));
            } else if self.is_op("[") {
                self.p += 1;
                let mut idx = vec![self.expr()?];
                while self.eat(",") {
                    idx.push(self.expr()?);
                }
                self.expect("]")?;
                e = EditNode::Subscript(Box::new(e), idx);
            } else {
                return Ok(e);
            }
        }
    }

    fn build_call(name: String, mut args: Vec<EditNode>) -> EditNode {
        match (name.as_str(), args.len()) {
            ("sqrt", 1) => EditNode::Sqrt(Box::new(args.remove(0))),
            ("nthroot", 2) => {
                let deg = args.remove(0);
                let rad = args.remove(0);
                EditNode::NthRoot(Box::new(deg), Box::new(rad))
            }
            ("cross", 2) => {
                let lhs = args.remove(0);
                let rhs = args.remove(0);
                EditNode::Bin { op: BinOp::Cross, lhs: Box::new(lhs), rhs: Box::new(rhs) }
            }
            ("sum" | "Σ", 1) => EditNode::BigOp {
                kind: BigOpKind::VecSum,
                var: absent_slot(),
                lo: absent_slot(),
                hi: absent_slot(),
                body: Box::new(args.remove(0)),
            },
            ("sum" | "Σ" | "prod" | "Π", 2) if matches!(args[1], EditNode::Atom(_) | EditNode::Placeholder) => {
                let kind = if name == "sum" || name == "Σ" { BigOpKind::Sum } else { BigOpKind::Prod };
                let body = args.remove(0);
                let var = args.remove(0);
                EditNode::BigOp { kind, var: Box::new(var), lo: absent_slot(), hi: absent_slot(), body: Box::new(body) }
            }
            ("sum" | "Σ" | "prod" | "Π", 4) => {
                let kind = if name == "sum" || name == "Σ" { BigOpKind::Sum } else { BigOpKind::Prod };
                let body = args.remove(0);
                let var = args.remove(0);
                let lo = args.remove(0);
                let hi = args.remove(0);
                EditNode::BigOp { kind, var: Box::new(var), lo: Box::new(lo), hi: Box::new(hi), body: Box::new(body) }
            }
            ("int" | "∫", 2) => {
                let body = args.remove(0);
                let var = args.remove(0);
                EditNode::BigOp {
                    kind: BigOpKind::IndefInt,
                    var: Box::new(var),
                    lo: absent_slot(),
                    hi: absent_slot(),
                    body: Box::new(body),
                }
            }
            ("int" | "∫", 4) => {
                let body = args.remove(0);
                let var = args.remove(0);
                let lo = args.remove(0);
                let hi = args.remove(0);
                EditNode::BigOp { kind: BigOpKind::DefInt, var: Box::new(var), lo: Box::new(lo), hi: Box::new(hi), body: Box::new(body) }
            }
            ("deriv", 2) => {
                let body = args.remove(0);
                let var = args.remove(0);
                EditNode::Deriv { body: Box::new(body), var: Box::new(var), order: None, at: None }
            }
            ("deriv", 3) => {
                let body = args.remove(0);
                let var = args.remove(0);
                let at = args.remove(0);
                EditNode::Deriv { body: Box::new(body), var: Box::new(var), order: None, at: Some(Box::new(at)) }
            }
            ("deriv", 4) => {
                let body = args.remove(0);
                let var = args.remove(0);
                let at = args.remove(0);
                let ord = args.remove(0);
                EditNode::Deriv { body: Box::new(body), var: Box::new(var), order: Some(Box::new(ord)), at: Some(Box::new(at)) }
            }
            ("derivn", 3) => {
                let body = args.remove(0);
                let var = args.remove(0);
                let ord = args.remove(0);
                EditNode::Deriv { body: Box::new(body), var: Box::new(var), order: Some(Box::new(ord)), at: None }
            }
            // A standalone if is a function, including for array conditions.
            // Retain the program layout for existing chained conditionals.
            ("if", 3) if matches!(&args[2], EditNode::Call { name, args }
                if matches!(name.as_ref(), EditNode::Atom(name) if name == "if") && args.len() == 3)
                || matches!(&args[2], EditNode::Program(rest)
                    if !rest.is_empty() && rest.iter().all(|n| matches!(n, EditNode::ProgIf { .. } | EditNode::ProgOtherwise(_)))) => {
                let cond = args.remove(0);
                let then_e = args.remove(0);
                let else_e = args.remove(0);
                let mut lines = vec![EditNode::ProgIf { body: Box::new(then_e), cond: Box::new(cond) }];
                match else_e {
                    EditNode::Program(rest) => lines.extend(rest),
                    EditNode::Call { args, .. } => {
                        let [cond, then_e, else_e]: [_; 3] = args.try_into().expect("three arguments in nested if");
                        lines.push(EditNode::ProgIf { body: Box::new(then_e), cond: Box::new(cond) });
                        lines.push(EditNode::ProgOtherwise(Box::new(else_e)));
                    }
                    _ => unreachable!("checked conditional chain"),
                }
                EditNode::Program(lines)
            }
            _ => EditNode::Call { name: Box::new(EditNode::Atom(name)), args },
        }
    }

    fn prog_block(&mut self) -> Result<Vec<EditNode>, ()> {
        let mut stmts = vec![];
        if !self.is_op(")") {
            loop {
                if self.is_op(")") {
                    break;
                }
                stmts.push(self.prog_stmt()?);
                if !self.eat(";") {
                    break;
                }
            }
        }
        self.expect(")")?;
        Ok(stmts)
    }

    fn prog_stmt(&mut self) -> Result<EditNode, ()> {
        if matches!(self.peek(), Some(SrcTok::Atom(_)) | Some(SrcTok::Placeholder)) && matches!(self.t.get(self.p + 1), Some(SrcTok::Op("<-"))) {
            let lhs = match self.peek().cloned() {
                Some(SrcTok::Atom(n)) => EditNode::Atom(n),
                Some(SrcTok::Placeholder) => EditNode::Placeholder,
                _ => unreachable!(),
            };
            self.p += 2;
            let rhs = self.range_or_expr()?;
            return Ok(EditNode::LocalDef(Box::new(lhs), Box::new(rhs)));
        }
        if matches!(self.peek(), Some(SrcTok::Atom(_))) && matches!(self.t.get(self.p + 1), Some(SrcTok::Op("["))) {
            let save = self.p;
            if let Ok(lhs @ EditNode::Subscript(..)) = self.postfix() {
                if self.eat("<-") {
                    let rhs = self.range_or_expr()?;
                    return Ok(EditNode::LocalDef(Box::new(lhs), Box::new(rhs)));
                }
            }
            self.p = save;
        }
        if matches!(self.peek(), Some(SrcTok::Atom(n)) if n == "if") && matches!(self.t.get(self.p + 1), Some(SrcTok::Op("("))) {
            let save = self.p;
            self.p += 2;
            if let Ok(cond) = self.expr() {
                if self.eat(",") {
                    if let Ok(body) = self.prog_stmt() {
                        if self.eat(")") {
                            return Ok(EditNode::ProgIf { body: Box::new(body), cond: Box::new(cond) });
                        }
                    }
                }
            }
            self.p = save;
        }
        if matches!(self.peek(), Some(SrcTok::Atom(n)) if n == "otherwise") && matches!(self.t.get(self.p + 1), Some(SrcTok::Op("("))) {
            self.p += 2;
            let body = self.prog_stmt()?;
            self.expect(")")?;
            return Ok(EditNode::ProgOtherwise(Box::new(body)));
        }
        if matches!(self.peek(), Some(SrcTok::Atom(n)) if n == "for") && matches!(self.t.get(self.p + 1), Some(SrcTok::Op("("))) {
            self.p += 2;
            let var = match self.peek().cloned() {
                Some(SrcTok::Atom(v)) => {
                    self.p += 1;
                    EditNode::Atom(v)
                }
                Some(SrcTok::Placeholder) => {
                    self.p += 1;
                    EditNode::Placeholder
                }
                _ => return Err(()),
            };
            self.expect(",")?;
            let iter = self.range_or_expr()?;
            self.expect(",")?;
            let body = self.prog_stmt()?;
            self.expect(")")?;
            return Ok(EditNode::ProgFor { var: Box::new(var), iter: Box::new(iter), body: Box::new(body) });
        }
        if matches!(self.peek(), Some(SrcTok::Atom(n)) if n == "while") && matches!(self.t.get(self.p + 1), Some(SrcTok::Op("("))) {
            self.p += 2;
            let cond = self.expr()?;
            self.expect(",")?;
            let body = self.prog_stmt()?;
            self.expect(")")?;
            return Ok(EditNode::ProgWhile { cond: Box::new(cond), body: Box::new(body) });
        }
        if let Some(SrcTok::Atom(keyword)) = self.peek() {
            match (keyword.as_str(), self.t.get(self.p + 1)) {
                ("break" | "continue", Some(SrcTok::Op(";" | ")" | ","))) => {
                    let node = if keyword == "break" { EditNode::ProgBreak } else { EditNode::ProgContinue };
                    self.p += 1;
                    return Ok(node);
                }
                ("on_error" | "try_catch", Some(SrcTok::Op("("))) => {
                    self.p += 2;
                    let body = self.prog_stmt()?;
                    self.expect(",")?;
                    let fallback = self.prog_stmt()?;
                    self.expect(")")?;
                    return Ok(EditNode::ProgOnError(Box::new(body), Box::new(fallback)));
                }
                _ => {}
            }
        }
        if matches!(self.peek(), Some(SrcTok::Atom(n)) if n == "return") && matches!(self.t.get(self.p + 1), Some(SrcTok::Op("("))) {
            self.p += 2;
            let e = self.range_or_expr()?;
            self.expect(")")?;
            return Ok(EditNode::ProgReturn(Box::new(e)));
        }
        self.range_or_expr()
    }

    fn primary(&mut self) -> Result<EditNode, ()> {
        match self.peek().cloned() {
            Some(SrcTok::Placeholder) => {
                self.p += 1;
                Ok(EditNode::Placeholder)
            }
            Some(SrcTok::Atom(name)) => {
                self.p += 1;
                if self.is_op("(") && !EditNode::is_numeric_atom(&name) && !name.starts_with('"') {
                    self.p += 1;
                    if name == "prog" {
                        return Ok(EditNode::Program(self.prog_block()?));
                    }
                    let mut args = vec![];
                    if !self.is_op(")") {
                        args.push(self.range_or_expr()?);
                        while self.eat(",") {
                            args.push(self.range_or_expr()?);
                        }
                    }
                    self.expect(")")?;
                    return Ok(Self::build_call(name, args));
                }
                Ok(EditNode::Atom(name))
            }
            Some(SrcTok::Op("(")) => {
                self.p += 1;
                let e = self.expr()?;
                self.expect(")")?;
                Ok(EditNode::Paren(Box::new(e)))
            }
            Some(SrcTok::Op("|")) => {
                self.p += 1;
                let e = self.add()?;
                self.expect("|")?;
                Ok(EditNode::Abs(Box::new(e)))
            }
            Some(SrcTok::Op("√")) => {
                self.p += 1;
                let e = Self::strip_paren(self.postfix()?);
                Ok(EditNode::Sqrt(Box::new(e)))
            }
            Some(SrcTok::Op("[")) => {
                self.p += 1;
                let mut rows = vec![vec![]];
                if !self.is_op("]") {
                    loop {
                        rows.last_mut().unwrap().push(self.expr()?);
                        if self.eat(",") {
                            continue;
                        }
                        if self.eat(";") {
                            rows.push(vec![]);
                            continue;
                        }
                        break;
                    }
                }
                self.expect("]")?;
                let r_cnt = rows.len();
                let c_cnt = rows.iter().map(|r| r.len()).max().unwrap_or(0);
                if c_cnt == 0 {
                    return Err(());
                }
                let mut cells = Vec::with_capacity(r_cnt * c_cnt);
                for mut r in rows {
                    while r.len() < c_cnt {
                        r.push(EditNode::Placeholder);
                    }
                    cells.extend(r);
                }
                Ok(EditNode::Matrix { rows: r_cnt, cols: c_cnt, cells })
            }
            _ => Err(()),
        }
    }
}

fn parse_node_tokens(toks: &[SrcTok]) -> Result<EditNode, ()> {
    let mut p = SrcParser { t: toks.to_vec(), p: 0 };
    let n = p.range_or_expr()?;
    if p.p != p.t.len() {
        return Err(());
    }
    Ok(n)
}

/// Convert a parsed `math::ProgStmt` into an `EditNode`.
pub fn ast_from_prog_stmt(s: &math::ProgStmt) -> EditNode {
    match s {
        math::ProgStmt::LocalDestructure(names, e) => EditNode::LocalDef(Box::new(ast_from_expr(&math::Expr::Matrix(names.iter().map(|n| vec![math::Expr::Var(n.clone())]).collect()))), Box::new(ast_from_expr(e))),
        math::ProgStmt::LocalDef(v, e) => EditNode::LocalDef(Box::new(EditNode::Atom(v.clone())), Box::new(ast_from_expr(e))),
        math::ProgStmt::LocalIndexDef(v, idxs, e) => EditNode::LocalDef(
            Box::new(ast_from_expr(&math::Expr::Index(
                Box::new(math::Expr::Var(v.clone())),
                idxs.clone(),
            ))),
            Box::new(ast_from_expr(e)),
        ),
        math::ProgStmt::If(cond, body) => EditNode::ProgIf {
            body: Box::new(ast_from_prog_stmt(body)),
            cond: Box::new(ast_from_expr(cond)),
        },
        math::ProgStmt::Otherwise(body) => EditNode::ProgOtherwise(Box::new(ast_from_prog_stmt(body))),
        math::ProgStmt::For(v, iter, body) => EditNode::ProgFor {
            var: Box::new(EditNode::Atom(v.clone())),
            iter: Box::new(ast_from_expr(iter)),
            body: Box::new(ast_from_prog_stmt(body)),
        },
        math::ProgStmt::While(cond, body) => EditNode::ProgWhile {
            cond: Box::new(ast_from_expr(cond)),
            body: Box::new(ast_from_prog_stmt(body)),
        },
        math::ProgStmt::Return(e) => EditNode::ProgReturn(Box::new(ast_from_expr(e))),
        math::ProgStmt::Break => EditNode::ProgBreak,
        math::ProgStmt::Continue => EditNode::ProgContinue,
        math::ProgStmt::OnError(body, fallback) => {
            EditNode::ProgOnError(Box::new(ast_from_prog_stmt(body)), Box::new(ast_from_prog_stmt(fallback)))
        }
        math::ProgStmt::Expr(e) => ast_from_expr(e),
    }
}

/// Convert a parsed `math::Expr` into an `EditNode`, flattening 3-arg `if` chains into `EditNode::Program`.
pub fn ast_from_expr(e: &math::Expr) -> EditNode {
    match e {
        math::Expr::Num(v) => EditNode::Atom(v.to_string()),
        math::Expr::Imag(v) => EditNode::Atom(format!("{v}i")),
        math::Expr::Str(s) => EditNode::Atom(math::quote_string(s)),
        math::Expr::Var(s) => EditNode::Atom(s.clone()),
        math::Expr::Neg(x) => EditNode::Neg(Box::new(ast_from_expr(x))),
        math::Expr::Bin(op, a, b) => match op {
            '/' => EditNode::Frac(Box::new(ast_from_expr(a)), Box::new(ast_from_expr(b))),
            '+' | '-' | '*' => EditNode::Bin {
                op: match op {
                    '+' => BinOp::Add,
                    '-' => BinOp::Sub,
                    '*' => BinOp::Mul,
                    _ => unreachable!(),
                },
                lhs: Box::new(ast_from_expr(a)),
                rhs: Box::new(ast_from_expr(b)),
            },
            _ => EditNode::Bin { op: BinOp::Mul, lhs: Box::new(ast_from_expr(a)), rhs: Box::new(ast_from_expr(b)) },
        },
        math::Expr::ImplMul(a, b) => EditNode::Bin {
            op: BinOp::ImplMul,
            lhs: Box::new(ast_from_expr(a)),
            rhs: Box::new(ast_from_expr(b)),
        },
        math::Expr::Pow(a, b) => {
            if matches!(b.as_ref(), math::Expr::Var(s) if s == "T") {
                EditNode::Transpose(Box::new(ast_from_expr(a)))
            } else {
                EditNode::Pow(Box::new(ast_from_expr(a)), Box::new(ast_from_expr(b)))
            }
        }
        math::Expr::Cmp(op, a, b) => {
            let bop = match *op {
                "==" => BinOp::Eq,
                "!=" => BinOp::Neq,
                "<" => BinOp::Lt,
                ">" => BinOp::Gt,
                "<=" => BinOp::Le,
                ">=" => BinOp::Ge,
                "∧" => BinOp::And,
                "⊕" => BinOp::Xor,
                "∨" => BinOp::Or,
                _ => BinOp::Eq,
            };
            EditNode::Bin { op: bop, lhs: Box::new(ast_from_expr(a)), rhs: Box::new(ast_from_expr(b)) }
        }
        math::Expr::Fact(x) => EditNode::Fact(Box::new(ast_from_expr(x))),
        math::Expr::Paren(x) => EditNode::Paren(Box::new(ast_from_expr(x))),
        math::Expr::Abs(x) => EditNode::Abs(Box::new(ast_from_expr(x))),
        math::Expr::Call(name, args) => {
            if name == "¬" && args.len() == 1 {
                EditNode::Not(Box::new(ast_from_expr(&args[0])))
            } else {
                SrcParser::build_call(name.clone(), args.iter().map(ast_from_expr).collect())
            }
        }
        math::Expr::Index(base, idxs) => EditNode::Subscript(Box::new(ast_from_expr(base)), idxs.iter().map(ast_from_expr).collect()),
        math::Expr::Matrix(rows) => {
            let r_cnt = rows.len();
            let c_cnt = rows.first().map(|r| r.len()).unwrap_or(0);
            let cells = rows.iter().flat_map(|r| r.iter().map(ast_from_expr)).collect();
            EditNode::Matrix { rows: r_cnt, cols: c_cnt, cells }
        }
        math::Expr::Range(start, second, end) => EditNode::Range {
            start: Box::new(ast_from_expr(start)),
            second: second.as_ref().map(|s| Box::new(ast_from_expr(s))),
            end: Box::new(ast_from_expr(end)),
        },
        math::Expr::Program(stmts) => EditNode::Program(stmts.iter().map(ast_from_prog_stmt).collect()),
    }
}

/// Convert a parsed `math::Stmt` into an `EditStmt`.
pub fn ast_from_stmt(s: &math::Stmt) -> EditStmt {
    let unit_node = |show: bool, unit: &Option<math::Expr>| -> Option<EditNode> {
        if !show {
            None
        } else {
            Some(match unit {
                Some(u) => ast_from_expr(u),
                None => EditNode::Placeholder,
            })
        }
    };
    match s {
        math::Stmt::MultiDefine { names, expr, show, unit } => EditStmt::Define {
            lhs: ast_from_expr(&math::Expr::Matrix(vec![names.iter().map(|n| math::Expr::Var(n.clone())).collect()])),
            rhs: ast_from_expr(expr),
            eval_unit: unit_node(*show, &unit.as_deref().and_then(|u| math::parse_expr(u).ok())),
        },
        math::Stmt::Define { name, expr, show, unit } => EditStmt::Define {
            lhs: EditNode::Atom(name.clone()),
            rhs: ast_from_expr(expr),
            eval_unit: unit_node(*show, unit),
        },
        math::Stmt::IndexDefine { name, indices, expr, show, unit } => EditStmt::Define {
            lhs: EditNode::Subscript(
                Box::new(EditNode::Atom(name.clone())),
                indices.iter().map(ast_from_expr).collect(),
            ),
            rhs: ast_from_expr(expr),
            eval_unit: unit_node(*show, unit),
        },
        math::Stmt::Func { name, params, expr } => EditStmt::Define {
            lhs: EditNode::Call {
                name: Box::new(EditNode::Atom(name.clone())),
                args: params.iter().map(|p| EditNode::Atom(p.clone())).collect(),
            },
            rhs: ast_from_expr(expr),
            eval_unit: None,
        },
        math::Stmt::Eval { expr, unit } => EditStmt::Eval {
            expr: ast_from_expr(expr),
            unit: match unit {
                Some(u) => ast_from_expr(u),
                None => EditNode::Placeholder,
            },
        },
        math::Stmt::Bare(e) => EditStmt::Bare(ast_from_expr(e)),
        math::Stmt::SymEval { expr, modifiers } => EditStmt::SymEval {
            expr: ast_from_expr(expr),
            modifiers: if modifiers.is_empty() { EditNode::Placeholder }
                else { EditNode::Atom(calcnote::symbolic::format_modifiers(modifiers)) },
        },
    }
}

/// Gracefully parse a `calcnote` statement string into an `EditStmt` without ever failing or panicking.
pub fn from_source(src: &str) -> EditStmt {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return EditStmt::Bare(EditNode::Placeholder);
    }
    if let Some((left, right)) = split_symbolic_source(trimmed) {
        let expr = match math::parse_stmt(trimmed) {
            Ok(math::Stmt::SymEval { expr, .. }) => ast_from_expr(&expr),
            _ => match from_source(left) {
                EditStmt::Bare(e) | EditStmt::Eval { expr: e, .. } => e,
                _ => EditNode::Atom(left.trim().to_string()),
            },
        };
        let modifiers = if right.trim().is_empty() { EditNode::Placeholder } else { EditNode::Atom(right.trim().into()) };
        return EditStmt::SymEval { expr, modifiers };
    }
    let Ok(toks) = tokenize_src(trimmed) else {
        return math::parse_stmt(trimmed)
            .map(|s| ast_from_stmt(&s))
            .unwrap_or_else(|_| EditStmt::Bare(EditNode::Atom(trimmed.to_string())));
    };
    if toks.is_empty() {
        return EditStmt::Bare(EditNode::Placeholder);
    }
    if let Some(def_pos) = toks.iter().position(|t| *t == SrcTok::Op(":=")) {
        let lhs_toks = &toks[..def_pos];
        let rest = &toks[def_pos + 1..];
        let (rhs_toks, eval_toks) = if let Some(eq_pos) = rest.iter().position(|t| *t == SrcTok::Op("=")) {
            (&rest[..eq_pos], Some(&rest[eq_pos + 1..]))
        } else {
            (rest, None)
        };
        if let Ok(lhs) = parse_node_tokens(lhs_toks) {
            let rhs = if rhs_toks.is_empty() {
                Ok(EditNode::Placeholder)
            } else {
                parse_node_tokens(rhs_toks)
            };
            if let Ok(rhs) = rhs {
                let eval_unit = eval_toks.map(|ut| {
                    if ut.is_empty() {
                        EditNode::Placeholder
                    } else {
                        parse_node_tokens(ut).unwrap_or(EditNode::Placeholder)
                    }
                });
                return EditStmt::Define { lhs, rhs, eval_unit };
            }
            if let Ok(stmt) = math::parse_stmt(trimmed) {
                return ast_from_stmt(&stmt);
            }
            let rhs_raw = trimmed.split_once(":=").map(|(_, r)| r.trim()).unwrap_or(trimmed);
            return EditStmt::Define {
                lhs,
                rhs: EditNode::Atom(rhs_raw.to_string()),
                eval_unit: None,
            };
        }
    }
    if let Some(eq_pos) = toks.iter().position(|t| *t == SrcTok::Op("=")) {
        let lhs_toks = &toks[..eq_pos];
        let unit_toks = &toks[eq_pos + 1..];
        if let Ok(expr) = parse_node_tokens(lhs_toks) {
            let unit = if unit_toks.is_empty() {
                EditNode::Placeholder
            } else {
                parse_node_tokens(unit_toks).unwrap_or(EditNode::Placeholder)
            };
            return EditStmt::Eval { expr, unit };
        }
    }
    match parse_node_tokens(&toks) {
        Ok(n) => EditStmt::Bare(n),
        Err(()) => math::parse_stmt(trimmed)
            .map(|s| ast_from_stmt(&s))
            .unwrap_or_else(|_| EditStmt::Bare(EditNode::Atom(trimmed.to_string()))),
    }
}

fn split_symbolic_source(src: &str) -> Option<(&str, &str)> {
    let mut chars = src.char_indices().peekable();
    let (mut quote, mut depth) = (false, 0);
    while let Some((i,c)) = chars.next() {
        match c {
            '\\' if quote => { chars.next(); }
            '"' => quote = !quote,
            _ if quote => (),
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '→' if depth == 0 => return Some((&src[..i], &src[i+c.len_utf8()..])),
            '-' if depth == 0 && chars.peek().is_some_and(|(_,c)| *c == '>') => {
                return Some((&src[..i], &src[i+2..]));
            }
            _ => {}
        }
    }
    None
}

// ---------------------------------------------------------------- Latin <-> Greek table (52 pairs)

const GREEK_PAIRS: [(char, char); 52] = [
    ('a', 'α'), ('b', 'β'), ('c', 'χ'), ('d', 'δ'), ('e', 'ε'), ('f', 'φ'), ('g', 'γ'), ('h', 'η'),
    ('i', 'ι'), ('j', 'ϕ'), ('k', 'κ'), ('l', 'λ'), ('m', 'μ'), ('n', 'ν'), ('o', 'ο'), ('p', 'π'),
    ('q', 'θ'), ('r', 'ρ'), ('s', 'σ'), ('t', 'τ'), ('u', 'υ'), ('v', 'ϖ'), ('w', 'ω'), ('x', 'ξ'),
    ('y', 'ψ'), ('z', 'ζ'),
    ('A', 'Α'), ('B', 'Β'), ('C', 'Χ'), ('D', 'Δ'), ('E', 'Ε'), ('F', 'Φ'), ('G', 'Γ'), ('H', 'Η'),
    ('I', 'Ι'), ('J', 'ϑ'), ('K', 'Κ'), ('L', 'Λ'), ('M', 'Μ'), ('N', 'Ν'), ('O', 'Ο'), ('P', 'Π'),
    ('Q', 'Θ'), ('R', 'Ρ'), ('S', 'Σ'), ('T', 'Τ'), ('U', 'Υ'), ('V', 'ς'), ('W', 'Ω'), ('X', 'Ξ'),
    ('Y', 'Ψ'), ('Z', 'Ζ'),
];

/// Toggle a character using Mathcad 15's 52-entry Latin <-> Greek Unicode table.
pub fn toggle_greek(c: char) -> Option<char> {
    for &(lat, grk) in &GREEK_PAIRS {
        if c == lat {
            return Some(grk);
        }
        if c == grk {
            return Some(lat);
        }
    }
    None
}

// ---------------------------------------------------------------- EditState & Events

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

pub type NodePath = Vec<usize>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorEvent {
    None,
    Changed,
    Commit,
    Cancel,
    TabOut(bool),
    ConvertToText,
    OpenMatrixDialog,
    InsertPlot,
    Copy(String),
    Cut(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditState {
    pub stmt: EditStmt,
    pub path: NodePath,
    pub side: Side,
    pub char_pos: usize,
    pub expand_history: Vec<usize>,
    pub pending_delete: Option<NodePath>,
    /// Selection anchor (char index) inside the current atom; the other end is `char_pos`.
    pub atom_sel: Option<usize>,
    /// Whole statement selected (Ctrl+A).
    pub select_all: bool,
    /// The node at `path` is selected as a whole (mouse drag / Shift+arrows).
    pub node_sel: bool,
}

impl Default for EditState {
    fn default() -> Self {
        Self::new()
    }
}

impl EditState {
    pub fn new() -> Self {
        Self {
            stmt: EditStmt::Bare(EditNode::Placeholder),
            path: vec![0],
            side: Side::Right,
            char_pos: 0,
            expand_history: vec![],
            pending_delete: None,
            atom_sel: None,
            select_all: false,
            node_sel: false,
        }
    }

    pub fn from_source(src: &str) -> Self {
        let stmt = from_source(src);
        let mut s = Self {
            stmt,
            path: vec![0],
            side: Side::Right,
            char_pos: 0,
            expand_history: vec![],
            pending_delete: None,
            atom_sel: None,
            select_all: false,
            node_sel: false,
        };
        s.move_to_end();
        s
    }

    pub fn to_source(&self) -> String {
        self.stmt.to_source()
    }

    pub fn is_empty(&self) -> bool {
        matches!(self.stmt, EditStmt::Bare(EditNode::Placeholder))
    }

    pub fn has_placeholders(&self) -> bool {
        self.stmt.has_placeholders()
    }

    pub fn selected_node(&self) -> Option<&EditNode> {
        self.stmt.node_at(&self.path)
    }

    fn selected_node_mut(&mut self) -> Option<&mut EditNode> {
        self.stmt.node_at_mut(&self.path)
    }

    fn clear_ephemeral(&mut self) {
        self.expand_history.clear();
        self.pending_delete = None;
        self.atom_sel = None;
        self.select_all = false;
        self.node_sel = false;
    }

    fn set_cursor_at_node(&mut self, path: NodePath, side: Side) {
        let char_pos = match self.stmt.node_at(&path) {
            Some(EditNode::Atom(s)) => match side {
                Side::Left => 0,
                Side::Right => s.chars().count(),
            },
            _ => 0,
        };
        self.path = path;
        self.side = side;
        self.char_pos = char_pos;
    }

    fn enter_first(&mut self, mut path: NodePath, side: Side) {
        loop {
            let Some(n) = self.stmt.node_at(&path) else { break };
            let order = n.visual_child_order();
            if order.is_empty() {
                self.set_cursor_at_node(path, side);
                return;
            }
            let idx = if side == Side::Left { order[0] } else { *order.last().unwrap() };
            path.push(idx);
        }
    }

    fn move_to_end(&mut self) {
        let last_top = match &self.stmt {
            EditStmt::Bare(_) => 0,
            EditStmt::Define { eval_unit, .. } => {
                if eval_unit.is_some() {
                    2
                } else {
                    1
                }
            }
            EditStmt::Eval { .. } | EditStmt::SymEval { .. } => 1,
        };
        self.set_cursor_at_node(vec![last_top], Side::Right);
    }

    /// Collect all `Placeholder` paths in document/visual pre-order.
    fn collect_placeholders(&self) -> Vec<NodePath> {
        fn go(node: &EditNode, path: &mut NodePath, out: &mut Vec<NodePath>) {
            match node {
                EditNode::Placeholder => out.push(path.clone()),
                EditNode::Atom(_) => {}
                _ => {
                    for idx in node.visual_child_order() {
                        if let Some(c) = node.child(idx) {
                            path.push(idx);
                            go(c, path, out);
                            path.pop();
                        }
                    }
                }
            }
        }
        let mut out = vec![];
        for top in 0..self.stmt.child_count() {
            if let Some(c) = self.stmt.child(top) {
                let mut p = vec![top];
                go(c, &mut p, &mut out);
            }
        }
        out
    }

    /// Compare two paths in document visual pre-order.
    fn cmp_paths(&self, a: &[usize], b: &[usize]) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        let common = a.len().min(b.len());
        for depth in 0..common {
            if a[depth] == b[depth] {
                continue;
            }
            if depth == 0 {
                return a[0].cmp(&b[0]);
            }
            if let Some(parent) = self.stmt.node_at(&a[..depth]) {
                let ord = parent.visual_child_order();
                let pa = ord.iter().position(|&x| x == a[depth]).unwrap_or(a[depth]);
                let pb = ord.iter().position(|&x| x == b[depth]).unwrap_or(b[depth]);
                return pa.cmp(&pb);
            }
            return a[depth].cmp(&b[depth]);
        }
        a.len().cmp(&b.len())
    }

    fn jump_placeholder(&mut self, forward: bool) -> EditorEvent {
        let phs = self.collect_placeholders();
        if phs.is_empty() {
            return EditorEvent::TabOut(forward);
        }
        let target = if forward {
            phs.into_iter().find(|p| self.cmp_paths(p, &self.path) == std::cmp::Ordering::Greater)
        } else {
            phs.into_iter().rfind(|p| self.cmp_paths(p, &self.path) == std::cmp::Ordering::Less)
        };
        if let Some(p) = target {
            self.clear_ephemeral();
            self.set_cursor_at_node(p, Side::Right);
            EditorEvent::None
        } else {
            EditorEvent::TabOut(forward)
        }
    }

    fn step_sibling(&mut self, forward: bool) {
        self.clear_ephemeral();
        let mut cur = self.path.clone();
        while let Some(&last) = cur.last() {
            let parent_path = &cur[..cur.len() - 1];
            if parent_path.is_empty() {
                let count = self.stmt.child_count();
                if forward && last + 1 < count {
                    self.enter_first(vec![last + 1], Side::Left);
                    return;
                } else if !forward && last > 0 {
                    self.enter_first(vec![last - 1], Side::Right);
                    return;
                }
                return;
            }
            if let Some(parent) = self.stmt.node_at(parent_path) {
                let order = parent.visual_child_order();
                if let Some(pos) = order.iter().position(|&x| x == last) {
                    if forward && pos + 1 < order.len() {
                        let mut next = parent_path.to_vec();
                        next.push(order[pos + 1]);
                        self.enter_first(next, Side::Left);
                        return;
                    } else if !forward && pos > 0 {
                        let mut prev = parent_path.to_vec();
                        prev.push(order[pos - 1]);
                        self.enter_first(prev, Side::Right);
                        return;
                    }
                }
            }
            // Reached edge of parent: select parent on the corresponding side.
            self.set_cursor_at_node(parent_path.to_vec(), if forward { Side::Right } else { Side::Left });
            return;
        }
    }

    fn move_left(&mut self) {
        self.clear_ephemeral();
        match self.selected_node() {
            Some(EditNode::Atom(_)) => {
                if self.char_pos > 0 {
                    self.char_pos -= 1;
                    if self.char_pos == 0 {
                        self.side = Side::Left;
                    }
                    return;
                }
                self.step_sibling(false);
            }
            Some(EditNode::Placeholder) => {
                self.step_sibling(false);
            }
            Some(n) => {
                if self.side == Side::Right && !n.visual_child_order().is_empty() {
                    let p = self.path.clone();
                    self.enter_first(p, Side::Right);
                } else {
                    self.step_sibling(false);
                }
            }
            None => {}
        }
    }

    fn move_right(&mut self) {
        self.clear_ephemeral();
        match self.selected_node() {
            Some(EditNode::Atom(s)) => {
                let len = s.chars().count();
                if self.char_pos < len {
                    self.char_pos += 1;
                    if self.char_pos == len {
                        self.side = Side::Right;
                    }
                    return;
                }
                self.step_sibling(true);
            }
            Some(EditNode::Placeholder) => {
                self.step_sibling(true);
            }
            Some(n) => {
                if self.side == Side::Left && !n.visual_child_order().is_empty() {
                    let p = self.path.clone();
                    self.enter_first(p, Side::Left);
                } else {
                    self.step_sibling(true);
                }
            }
            None => {}
        }
    }

    fn move_vertical(&mut self, up: bool) {
        self.clear_ephemeral();
        for depth in (1..self.path.len()).rev() {
            let parent_path = &self.path[..depth];
            let child_idx = self.path[depth];
            let Some(parent) = self.stmt.node_at(parent_path) else { continue };
            let target_child: Option<usize> = match parent {
                EditNode::Frac(..) => match (up, child_idx) {
                    (false, 0) => Some(1),
                    (true, 1) => Some(0),
                    _ => None,
                },
                EditNode::Pow(..) => match (up, child_idx) {
                    (true, 0) => Some(1),
                    (false, 1) => Some(0),
                    _ => None,
                },
                EditNode::Subscript(..) => match (up, child_idx) {
                    (false, 0) => Some(1),
                    (true, i) if i >= 1 => Some(0),
                    _ => None,
                },
                EditNode::NthRoot(..) => match (up, child_idx) {
                    (true, 1) => Some(0),
                    (false, 0) => Some(1),
                    _ => None,
                },
                EditNode::BigOp { kind, lo, hi, .. } => match kind {
                    BigOpKind::Sum | BigOpKind::Prod => {
                        if is_absent_slot(lo) && is_absent_slot(hi) {
                            match (up, child_idx) {
                                (false, 3) => Some(0),
                                (true, 0) => Some(3),
                                _ => None,
                            }
                        } else {
                            match (up, child_idx) {
                                (true, 0 | 1 | 3) => Some(2),
                                (false, 2) => Some(1),
                                (false, 3) => Some(1),
                                _ => None,
                            }
                        }
                    }
                    BigOpKind::DefInt => match (up, child_idx) {
                        (true, 1 | 3) => Some(2),
                        (false, 2 | 3) => Some(1),
                        _ => None,
                    },
                    BigOpKind::IndefInt | BigOpKind::VecSum => None,
                },
                EditNode::Deriv { order, .. } => match (up, child_idx) {
                    (true, 1) if order.is_some() => Some(2),
                    (false, 2) => Some(1),
                    _ => None,
                },
                EditNode::Matrix { rows, cols, .. } => {
                    let r = child_idx / cols;
                    let c = child_idx % cols;
                    if up && r > 0 {
                        Some((r - 1) * cols + c)
                    } else if !up && r + 1 < *rows {
                        Some((r + 1) * cols + c)
                    } else {
                        None
                    }
                }
                EditNode::Program(lines) => {
                    if up && child_idx > 0 {
                        let prev = child_idx - 1;
                        let mut np = parent_path.to_vec();
                        np.push(prev);
                        match &lines[prev] {
                            EditNode::ProgFor { .. } => np.push(2),
                            EditNode::ProgWhile { .. } => np.push(1),
                            _ => {}
                        }
                        self.set_cursor_at_node(np, Side::Right);
                        return;
                    } else if !up && child_idx + 1 < lines.len() {
                        let next = child_idx + 1;
                        let mut np = parent_path.to_vec();
                        np.push(next);
                        match &lines[next] {
                            EditNode::ProgFor { .. } | EditNode::ProgWhile { .. } => np.push(0),
                            _ => {}
                        }
                        self.set_cursor_at_node(np, Side::Right);
                        return;
                    }
                    None
                }
                EditNode::ProgFor { .. } => match (up, child_idx) {
                    (false, 0 | 1) => Some(2),
                    (true, 2) => Some(0),
                    _ => None,
                },
                EditNode::ProgWhile { .. } => match (up, child_idx) {
                    (false, 0) => Some(1),
                    (true, 1) => Some(0),
                    _ => None,
                },
                _ => None,
            };
            if let Some(tc) = target_child {
                let mut np = parent_path.to_vec();
                np.push(tc);
                self.set_cursor_at_node(np, Side::Right);
                return;
            }
        }
    }

    // ---------------------------------------------------------------- selection & clipboard

    /// True when something is selected (for copy).
    pub fn has_selection(&self) -> bool {
        self.select_all || self.atom_sel.is_some() || self.node_sel || !self.expand_history.is_empty()
    }

    /// Selection that deletion/typing replaces.
    fn has_replaceable_selection(&self) -> bool {
        self.select_all || self.atom_sel.is_some() || self.node_sel
    }

    /// Source text of the current selection (empty if none).
    pub fn selected_text(&self) -> String {
        if self.select_all {
            return self.stmt.to_source();
        }
        if let (Some(a), Some(EditNode::Atom(s))) = (self.atom_sel, self.selected_node()) {
            let (lo, hi) = (a.min(self.char_pos), a.max(self.char_pos));
            return s.chars().skip(lo).take(hi - lo).collect();
        }
        if self.node_sel || !self.expand_history.is_empty() {
            if let Some(n) = self.selected_node() {
                if !matches!(n, EditNode::Placeholder) {
                    return n.to_source();
                }
            }
        }
        String::new()
    }

    /// Expand the selection one AST level up (whole statement at the top).
    pub fn expand_selection(&mut self) {
        self.atom_sel = None;
        if self.path.len() > 1 {
            let popped = self.path.pop().unwrap();
            self.expand_history.push(popped);
            self.node_sel = true;
            self.side = Side::Right;
            self.char_pos = 0;
        } else {
            self.select_all = true;
        }
    }

    /// Shift+Left / Shift+Right: extend selection char-by-char inside atoms, then by AST node.
    fn extend_selection(&mut self, right: bool) {
        if self.select_all {
            return;
        }
        if self.node_sel || !self.expand_history.is_empty() {
            self.expand_selection();
            return;
        }
        if let Some(EditNode::Atom(s)) = self.selected_node() {
            let len = s.chars().count();
            let anchor = self.atom_sel.unwrap_or(self.char_pos);
            let at_edge = if right { self.char_pos >= len } else { self.char_pos == 0 };
            if !at_edge {
                let np = if right { self.char_pos + 1 } else { self.char_pos - 1 };
                self.char_pos = np;
                self.side = if np == 0 { Side::Left } else { Side::Right };
                self.atom_sel = if np == anchor { None } else { Some(anchor) };
                return;
            }
        }
        self.expand_selection();
    }

    /// Replace the selection with nothing (Cut / Backspace / Delete / typing over).
    fn delete_selection(&mut self) -> EditorEvent {
        if self.select_all {
            self.stmt = EditStmt::Bare(EditNode::Placeholder);
            self.path = vec![0];
            self.side = Side::Right;
            self.char_pos = 0;
            self.clear_ephemeral();
            return EditorEvent::Changed;
        }
        if let (Some(a), Some(EditNode::Atom(s))) = (self.atom_sel, self.selected_node().cloned()) {
            let (lo, hi) = (a.min(self.char_pos), a.max(self.char_pos));
            let ns: String = s.chars().take(lo).chain(s.chars().skip(hi)).collect();
            if ns.is_empty() {
                *self.selected_node_mut().unwrap() = EditNode::Placeholder;
            } else {
                *self.selected_node_mut().unwrap() = EditNode::Atom(ns);
            }
            self.char_pos = lo;
            self.side = if lo == 0 { Side::Left } else { Side::Right };
            self.clear_ephemeral();
            return EditorEvent::Changed;
        }
        if self.node_sel {
            if let Some(slot) = self.selected_node_mut() {
                *slot = EditNode::Placeholder;
                self.side = Side::Right;
                self.char_pos = 0;
                self.clear_ephemeral();
                return EditorEvent::Changed;
            }
        }
        self.clear_ephemeral();
        EditorEvent::None
    }

    /// Paste: replaces selection; structured text becomes a real AST node.
    pub fn paste_text(&mut self, text: &str) -> EditorEvent {
        if matches!(self.stmt, EditStmt::SymEval { .. }) && self.path == [1] {
            return self.handle_text(text.trim());
        }
        if self.in_string_literal() {
            let quoted = math::quote_string(text);
            return self.handle_text(&quoted[1..quoted.len() - 1]);
        }
        let t = text.trim();
        if t.is_empty() {
            return EditorEvent::None;
        }
        if self.has_replaceable_selection() {
            self.delete_selection();
        }
        self.clear_ephemeral();
        let single_line = !t.contains('\n');
        if single_line {
            if self.is_empty() {
                *self = EditState::from_source(t);
                return EditorEvent::Changed;
            }
            if matches!(self.selected_node(), Some(EditNode::Placeholder)) {
                if let EditStmt::Bare(node) = from_source(t) {
                    if let Some(slot) = self.selected_node_mut() {
                        *slot = node;
                        let p = self.path.clone();
                        self.enter_first(p, Side::Right);
                        return EditorEvent::Changed;
                    }
                }
            }
        }
        let mut last = EditorEvent::None;
        for ch in t.chars() {
            let ev = self.handle_text(&ch.to_string());
            if ev != EditorEvent::None {
                last = ev;
            }
        }
        last
    }

    /// Mouse drag from `start` to `end` selects a char range or the common sub-expression.
    pub fn drag_select(&mut self, layout: &EditorLayout, start: Pos2, end: Pos2) {
        let (Some((ps, ss, cs)), Some((pe, se, ce))) = (hit_test(layout, start), hit_test(layout, end)) else {
            return;
        };
        if self.stmt.node_at(&ps).is_none() || self.stmt.node_at(&pe).is_none() {
            return;
        }
        self.clear_ephemeral();
        if ps == pe {
            self.path = ps.clone();
            if matches!(self.stmt.node_at(&ps), Some(EditNode::Atom(_))) {
                self.char_pos = ce;
                self.side = se;
                self.atom_sel = if cs == ce { None } else { Some(cs) };
            } else {
                self.side = ss;
                self.char_pos = 0;
            }
            return;
        }
        let n = ps.iter().zip(pe.iter()).take_while(|(a, b)| a == b).count();
        if n == 0 {
            self.path = vec![0];
            self.select_all = true;
        } else {
            self.path = ps[..n].to_vec();
            self.side = Side::Right;
            self.char_pos = 0;
            self.node_sel = true;
        }
    }

    pub fn click_at(&mut self, layout: &EditorLayout, pos: Pos2) -> bool {
        if let Some((path, side, char_pos)) = hit_test(layout, pos) {
            if self.stmt.node_at(&path).is_some() {
                self.clear_ephemeral();
                self.path = path;
                self.side = side;
                self.char_pos = char_pos;
                return true;
            }
        }
        false
    }

    // ---------------------------------------------------------------- mutations

    /// Climb out of right-edge inline operators (`Bin`, `ImplMul`, `Neg`, `Not`, `Fact`, `Transpose`)
    /// whose precedence is >= `incoming_prec`, so `a * b + c` becomes `(a * b) + c`.
    /// Never climbs out of 2D structural containers (`Frac`, `Pow`, `Paren`, `Matrix`, etc.).
    fn climb_for_binop(&mut self, incoming_prec: u8) {
        if self.side != Side::Right {
            return;
        }
        if let Some(EditNode::Atom(s)) = self.selected_node() {
            if self.char_pos < s.chars().count() {
                return;
            }
        }
        while self.path.len() > 1 {
            let parent_path = &self.path[..self.path.len() - 1];
            let child_idx = *self.path.last().unwrap();
            let Some(parent) = self.stmt.node_at(parent_path) else { break };
            let can_climb = match parent {
                EditNode::Bin { op, .. } => child_idx == 1 && op.prec() >= incoming_prec,
                EditNode::Neg(_) | EditNode::Not(_) => child_idx == 0 && 6 >= incoming_prec,
                EditNode::Fact(_) | EditNode::Transpose(_) => child_idx == 0 && 8 >= incoming_prec,
                _ => false,
            };
            if can_climb {
                self.path.pop();
            } else {
                break;
            }
        }
    }

    fn apply_binop(&mut self, op: BinOp) -> EditorEvent {
        self.clear_ephemeral();
        if matches!(self.selected_node(), Some(EditNode::Placeholder)) {
            if let Some(slot) = self.selected_node_mut() {
                *slot = EditNode::Bin {
                    op,
                    lhs: Box::new(EditNode::Placeholder),
                    rhs: Box::new(EditNode::Placeholder),
                };
                self.path.push(0);
                self.side = Side::Right;
                self.char_pos = 0;
                return EditorEvent::Changed;
            }
        }
        self.climb_for_binop(op.prec());
        let side = self.side;
        if let Some(slot) = self.selected_node_mut() {
            let cur = std::mem::replace(slot, EditNode::Placeholder);
            if side == Side::Left {
                *slot = EditNode::Bin {
                    op,
                    lhs: Box::new(EditNode::Placeholder),
                    rhs: Box::new(cur),
                };
                self.path.push(0);
            } else {
                *slot = EditNode::Bin {
                    op,
                    lhs: Box::new(cur),
                    rhs: Box::new(EditNode::Placeholder),
                };
                self.path.push(1);
            }
            self.side = Side::Right;
            self.char_pos = 0;
            return EditorEvent::Changed;
        }
        EditorEvent::None
    }

    fn apply_wrap_unary<F>(&mut self, build: F, enter_child: bool) -> EditorEvent
    where
        F: FnOnce(EditNode) -> EditNode,
    {
        self.clear_ephemeral();
        let was_placeholder = matches!(self.selected_node(), Some(EditNode::Placeholder));
        let Some(slot) = self.selected_node_mut() else { return EditorEvent::None };
        let cur = std::mem::replace(slot, EditNode::Placeholder);
        *slot = build(cur);
        if was_placeholder || enter_child {
            self.path.push(0);
            self.side = Side::Right;
            self.char_pos = 0;
        } else {
            self.side = Side::Right;
            self.char_pos = 0;
        }
        EditorEvent::Changed
    }

    fn apply_frac(&mut self) -> EditorEvent {
        self.clear_ephemeral();
        let was_placeholder = matches!(self.selected_node(), Some(EditNode::Placeholder));
        let side = self.side;
        let Some(slot) = self.selected_node_mut() else { return EditorEvent::None };
        let cur = std::mem::replace(slot, EditNode::Placeholder);
        if was_placeholder {
            *slot = EditNode::Frac(Box::new(EditNode::Placeholder), Box::new(EditNode::Placeholder));
            self.path.push(0);
        } else if side == Side::Left {
            *slot = EditNode::Frac(Box::new(EditNode::Placeholder), Box::new(cur));
            self.path.push(0);
        } else {
            *slot = EditNode::Frac(Box::new(cur), Box::new(EditNode::Placeholder));
            self.path.push(1);
        }
        self.side = Side::Right;
        self.char_pos = 0;
        EditorEvent::Changed
    }

    fn apply_pow(&mut self) -> EditorEvent {
        self.clear_ephemeral();
        let was_placeholder = matches!(self.selected_node(), Some(EditNode::Placeholder));
        let Some(slot) = self.selected_node_mut() else { return EditorEvent::None };
        let cur = std::mem::replace(slot, EditNode::Placeholder);
        *slot = EditNode::Pow(Box::new(cur), Box::new(EditNode::Placeholder));
        self.path.push(if was_placeholder { 0 } else { 1 });
        self.side = Side::Right;
        self.char_pos = 0;
        EditorEvent::Changed
    }

    fn apply_nthroot(&mut self) -> EditorEvent {
        self.clear_ephemeral();
        let Some(slot) = self.selected_node_mut() else { return EditorEvent::None };
        let cur = std::mem::replace(slot, EditNode::Placeholder);
        *slot = EditNode::NthRoot(Box::new(EditNode::Placeholder), Box::new(cur));
        self.path.push(0);
        self.side = Side::Right;
        self.char_pos = 0;
        EditorEvent::Changed
    }

    fn apply_define(&mut self) -> EditorEvent {
        self.clear_ephemeral();
        match &mut self.stmt {
            EditStmt::Bare(_) => {
                let old = std::mem::replace(&mut self.stmt, EditStmt::Bare(EditNode::Placeholder));
                let EditStmt::Bare(lhs) = old else { unreachable!() };
                self.stmt = EditStmt::Define {
                    lhs,
                    rhs: EditNode::Placeholder,
                    eval_unit: None,
                };
                self.path = vec![1];
                self.side = Side::Right;
                self.char_pos = 0;
                EditorEvent::Changed
            }
            EditStmt::Define { .. } => {
                self.set_cursor_at_node(vec![1], Side::Right);
                EditorEvent::None
            }
            EditStmt::Eval { .. } | EditStmt::SymEval { .. } => EditorEvent::None,
        }
    }

    fn apply_eval(&mut self) -> EditorEvent {
        self.clear_ephemeral();
        match &mut self.stmt {
            EditStmt::Bare(_) => {
                let old = std::mem::replace(&mut self.stmt, EditStmt::Bare(EditNode::Placeholder));
                let EditStmt::Bare(expr) = old else { unreachable!() };
                self.stmt = EditStmt::Eval { expr, unit: EditNode::Placeholder };
                self.path = vec![1];
                self.side = Side::Right;
                self.char_pos = 0;
                EditorEvent::Changed
            }
            EditStmt::Define { rhs, eval_unit, .. } => {
                // Guard against typing `:=` character-by-character when rhs is still empty.
                if self.path == [1] && rhs.is_placeholder() && eval_unit.is_none() {
                    return EditorEvent::None;
                }
                if eval_unit.is_none() {
                    *eval_unit = Some(EditNode::Placeholder);
                }
                self.set_cursor_at_node(vec![2], Side::Right);
                EditorEvent::Changed
            }
            EditStmt::Eval { .. } => {
                self.set_cursor_at_node(vec![1], Side::Right);
                EditorEvent::None
            }
            EditStmt::SymEval { .. } => EditorEvent::None,
        }
    }

    fn apply_symbolic(&mut self, command: &str) -> EditorEvent {
        self.clear_ephemeral();
        if matches!(self.stmt, EditStmt::Bare(_) | EditStmt::Eval { .. }) {
            let old = std::mem::replace(&mut self.stmt, EditStmt::Bare(EditNode::Placeholder));
            let expr = match old { EditStmt::Bare(e) | EditStmt::Eval { expr: e, .. } => e, _ => unreachable!() };
            self.stmt = EditStmt::SymEval { expr, modifiers: EditNode::Placeholder };
        }
        let EditStmt::SymEval { modifiers, .. } = &mut self.stmt else { return EditorEvent::None; };
        if !command.is_empty() {
            let prefix = match modifiers {
                EditNode::Atom(current) if !current.trim().is_empty() && !current.contains('▪') => format!("{}; ",current.trim()),
                _ => String::new(),
            };
            let content = prefix + &command.replace('‸', "▪");
            let pos = content.chars().position(|c| c == '▪').unwrap_or_else(|| content.chars().count());
            *modifiers = EditNode::Atom(content);
            self.set_cursor_at_node(vec![1], Side::Right);
            self.char_pos = pos;
        } else {
            self.set_cursor_at_node(vec![1], Side::Right);
        }
        EditorEvent::Changed
    }

    pub fn insert_matrix(&mut self, rows: usize, cols: usize) -> EditorEvent {
        self.clear_ephemeral();
        let rows = rows.max(1);
        let cols = cols.max(1);
        let Some(slot) = self.selected_node_mut() else { return EditorEvent::None };
        *slot = EditNode::Matrix {
            rows,
            cols,
            cells: vec![EditNode::Placeholder; rows * cols],
        };
        self.path.push(0);
        self.side = Side::Right;
        self.char_pos = 0;
        EditorEvent::Changed
    }

    fn apply_bigop(&mut self, kind: BigOpKind, bounded: bool) -> EditorEvent {
        self.clear_ephemeral();
        let was_placeholder = matches!(self.selected_node(), Some(EditNode::Placeholder));
        let Some(slot) = self.selected_node_mut() else { return EditorEvent::None };
        let cur = std::mem::replace(slot, EditNode::Placeholder);
        let (lo, hi) = if bounded {
            (Box::new(EditNode::Placeholder), Box::new(EditNode::Placeholder))
        } else {
            (absent_slot(), absent_slot())
        };
        let var = if kind == BigOpKind::VecSum { absent_slot() } else { Box::new(EditNode::Placeholder) };
        *slot = EditNode::BigOp { kind, var, lo, hi, body: Box::new(cur) };
        let focus_idx = if kind == BigOpKind::VecSum {
            3
        } else if was_placeholder {
            3
        } else {
            0
        };
        if kind == BigOpKind::VecSum && !was_placeholder {
            self.side = Side::Right;
            self.char_pos = 0;
        } else {
            self.path.push(focus_idx);
            self.side = Side::Right;
            self.char_pos = 0;
        }
        EditorEvent::Changed
    }

    fn apply_deriv(&mut self, nth: bool) -> EditorEvent {
        self.clear_ephemeral();
        let was_placeholder = matches!(self.selected_node(), Some(EditNode::Placeholder));
        let Some(slot) = self.selected_node_mut() else { return EditorEvent::None };
        let cur = std::mem::replace(slot, EditNode::Placeholder);
        *slot = EditNode::Deriv {
            body: Box::new(cur),
            var: Box::new(EditNode::Placeholder),
            order: nth.then(|| Box::new(EditNode::Placeholder)),
            at: None,
        };
        self.path.push(if nth { 2 } else if was_placeholder { 0 } else { 1 });
        self.side = Side::Right;
        self.char_pos = 0;
        EditorEvent::Changed
    }

    fn apply_comma(&mut self) -> EditorEvent {
        self.clear_ephemeral();
        // Walk up from current path to see if we're inside Call, Subscript, Range, or Matrix.
        for depth in (1..self.path.len()).rev() {
            let parent_path = self.path[..depth].to_vec();
            let child_idx = self.path[depth];
            match self.stmt.node_at_mut(&parent_path) {
                Some(EditNode::Call { args, .. }) if child_idx >= 1 => {
                    let insert_at = child_idx; // index in args + 1
                    args.insert(insert_at, EditNode::Placeholder);
                    self.path = parent_path;
                    self.path.push(insert_at + 1);
                    self.side = Side::Right;
                    self.char_pos = 0;
                    return EditorEvent::Changed;
                }
                Some(EditNode::Subscript(_, idxs)) if child_idx >= 1 => {
                    let insert_at = child_idx;
                    idxs.insert(insert_at, EditNode::Placeholder);
                    self.path = parent_path;
                    self.path.push(insert_at + 1);
                    self.side = Side::Right;
                    self.char_pos = 0;
                    return EditorEvent::Changed;
                }
                Some(EditNode::Range { second, .. }) => {
                    if second.is_none() {
                        *second = Some(Box::new(EditNode::Placeholder));
                        self.path = parent_path;
                        self.path.push(1);
                        self.side = Side::Right;
                        self.char_pos = 0;
                        return EditorEvent::Changed;
                    }
                    self.path = parent_path;
                    self.path.push(1);
                    self.side = Side::Right;
                    self.char_pos = 0;
                    return EditorEvent::None;
                }
                Some(EditNode::Matrix { rows, cols, cells }) => {
                    let r = child_idx / *cols;
                    let c = child_idx % *cols;
                    if c + 1 < *cols {
                        self.path = parent_path;
                        self.path.push(r * *cols + c + 1);
                        self.set_cursor_at_node(self.path.clone(), Side::Right);
                        return EditorEvent::None;
                    } else {
                        // Insert a new column after `c`.
                        let new_cols = *cols + 1;
                        let mut new_cells = Vec::with_capacity(*rows * new_cols);
                        for rr in 0..*rows {
                            for cc in 0..*cols {
                                new_cells.push(cells[rr * *cols + cc].clone());
                            }
                            new_cells.push(EditNode::Placeholder);
                        }
                        *cols = new_cols;
                        *cells = new_cells;
                        self.path = parent_path;
                        self.path.push(r * new_cols + (new_cols - 1));
                        self.side = Side::Right;
                        self.char_pos = 0;
                        return EditorEvent::Changed;
                    }
                }
                _ => {}
            }
        }
        // Outside Call/Subscript/Range/Matrix: start a stepped range `start, ▪ .. ▪`.
        if let Some(slot) = self.selected_node_mut() {
            let cur = std::mem::replace(slot, EditNode::Placeholder);
            *slot = EditNode::Range {
                start: Box::new(cur),
                second: Some(Box::new(EditNode::Placeholder)),
                end: Box::new(EditNode::Placeholder),
            };
            self.path.push(1);
            self.side = Side::Right;
            self.char_pos = 0;
            return EditorEvent::Changed;
        }
        EditorEvent::None
    }

    fn apply_range(&mut self) -> EditorEvent {
        self.clear_ephemeral();
        // If inside Range.second, `;` jumps to Range.end!
        if self.path.len() >= 2 {
            let parent_path = self.path[..self.path.len() - 1].to_vec();
            let child_idx = *self.path.last().unwrap();
            if let Some(EditNode::Range { second: Some(_), .. }) = self.stmt.node_at(&parent_path) {
                if child_idx == 1 {
                    self.path = parent_path;
                    self.path.push(2);
                    self.set_cursor_at_node(self.path.clone(), Side::Right);
                    return EditorEvent::None;
                }
            }
        }
        let was_placeholder = matches!(self.selected_node(), Some(EditNode::Placeholder));
        let Some(slot) = self.selected_node_mut() else { return EditorEvent::None };
        let cur = std::mem::replace(slot, EditNode::Placeholder);
        *slot = EditNode::Range {
            start: Box::new(cur),
            second: None,
            end: Box::new(EditNode::Placeholder),
        };
        self.path.push(if was_placeholder { 0 } else { 1 });
        self.side = Side::Right;
        self.char_pos = 0;
        EditorEvent::Changed
    }

    fn insert_atom_char(&mut self, ch: char) -> EditorEvent {
        self.clear_ephemeral();
        let cur_char_pos = self.char_pos;
        let is_modifier = matches!(self.stmt, EditStmt::SymEval { .. }) && self.path == [1];
        match self.selected_node_mut() {
            Some(EditNode::Placeholder) => {
                *self.selected_node_mut().unwrap() = EditNode::Atom(ch.to_string());
                self.char_pos = 1;
                self.side = Side::Right;
                EditorEvent::Changed
            }
            Some(EditNode::Atom(s)) => {
                if ch == '.' && !is_modifier && !s.starts_with('"') && s.contains('.') {
                    return EditorEvent::None;
                }
                let pos = cur_char_pos.min(s.chars().count());
                let byte = s.char_indices().nth(pos).map(|(b, _)| b).unwrap_or(s.len());
                s.insert(byte, ch);
                let new_len = s.chars().count();
                self.char_pos = pos + 1;
                if self.char_pos == new_len {
                    self.side = Side::Right;
                }
                EditorEvent::Changed
            }
            Some(_) => {
                let side = self.side;
                let slot = self.selected_node_mut().unwrap();
                let cur = std::mem::replace(slot, EditNode::Placeholder);
                let atom = EditNode::Atom(ch.to_string());
                if side == Side::Left {
                    *slot = EditNode::Bin { op: BinOp::ImplMul, lhs: Box::new(atom), rhs: Box::new(cur) };
                    self.path.push(0);
                } else {
                    *slot = EditNode::Bin { op: BinOp::ImplMul, lhs: Box::new(cur), rhs: Box::new(atom) };
                    self.path.push(1);
                }
                self.char_pos = 1;
                self.side = Side::Right;
                EditorEvent::Changed
            }
            None => EditorEvent::None,
        }
    }

    fn apply_greek_toggle(&mut self) -> EditorEvent {
        self.clear_ephemeral();
        let pos = self.char_pos;
        if let Some(EditNode::Atom(s)) = self.selected_node_mut() {
            if pos > 0 {
                if let Some((byte, ch)) = s.char_indices().nth(pos - 1) {
                    if let Some(toggled) = toggle_greek(ch) {
                        let next_byte = byte + ch.len_utf8();
                        let mut buf = [0u8; 4];
                        let rep = toggled.encode_utf8(&mut buf);
                        s.replace_range(byte..next_byte, rep);
                        return EditorEvent::Changed;
                    }
                }
            }
        }
        EditorEvent::None
    }

    fn apply_backspace_or_delete(&mut self, is_backspace: bool) -> EditorEvent {
        // 1. Inside an Atom: delete character before/at cursor.
        if let Some(EditNode::Atom(s)) = self.selected_node().cloned() {
            let len = s.chars().count();
            if is_backspace && self.char_pos > 0 {
                let mut ns = s;
                let del_idx = self.char_pos - 1;
                if let Some((b, c)) = ns.char_indices().nth(del_idx) {
                    ns.replace_range(b..b + c.len_utf8(), "");
                }
                if ns.is_empty() {
                    *self.selected_node_mut().unwrap() = EditNode::Placeholder;
                    self.char_pos = 0;
                    self.side = Side::Right;
                } else {
                    *self.selected_node_mut().unwrap() = EditNode::Atom(ns);
                    self.char_pos = del_idx;
                    self.side = if self.char_pos == 0 { Side::Left } else { Side::Right };
                }
                self.clear_ephemeral();
                return EditorEvent::Changed;
            }
            if !is_backspace && self.char_pos < len {
                let mut ns = s;
                if let Some((b, c)) = ns.char_indices().nth(self.char_pos) {
                    ns.replace_range(b..b + c.len_utf8(), "");
                }
                if ns.is_empty() {
                    *self.selected_node_mut().unwrap() = EditNode::Placeholder;
                    self.char_pos = 0;
                    self.side = Side::Right;
                } else {
                    *self.selected_node_mut().unwrap() = EditNode::Atom(ns);
                }
                self.clear_ephemeral();
                return EditorEvent::Changed;
            }
            // At left edge of Atom inside Neg/Not: Backspace unwraps Neg/Not.
            if is_backspace && self.char_pos == 0 && self.path.len() > 1 {
                let parent_path = self.path[..self.path.len() - 1].to_vec();
                if matches!(self.stmt.node_at(&parent_path), Some(EditNode::Neg(_) | EditNode::Not(_))) {
                    let inner = self.selected_node().unwrap().clone();
                    *self.stmt.node_at_mut(&parent_path).unwrap() = inner;
                    self.set_cursor_at_node(parent_path, Side::Left);
                    self.clear_ephemeral();
                    return EditorEvent::Changed;
                }
            }
            // If entire Atom is selected with Side::Left/Right at edge and user deletes? Do nothing else unless Placeholder.
            if is_backspace && self.char_pos == 0 {
                return EditorEvent::None;
            }
            if !is_backspace && self.char_pos == len {
                return EditorEvent::None;
            }
        }

        // 2. On a Placeholder: unwrap parent operator / remove slot cleanly.
        if matches!(self.selected_node(), Some(EditNode::Placeholder)) {
            self.clear_ephemeral();
            if self.path.len() == 1 {
                let top = self.path[0];
                match &mut self.stmt {
                    EditStmt::Bare(_) => return EditorEvent::None,
                    EditStmt::Eval { .. } | EditStmt::SymEval { .. } if top == 1 => {
                        let expr = match std::mem::replace(&mut self.stmt, EditStmt::Bare(EditNode::Placeholder)) {
                            EditStmt::Eval { expr, .. } | EditStmt::SymEval { expr, .. } => expr,
                            _ => unreachable!(),
                        };
                        self.stmt = EditStmt::Bare(expr);
                        self.set_cursor_at_node(vec![0], Side::Right);
                        return EditorEvent::Changed;
                    }
                    EditStmt::Define { rhs, eval_unit, .. } if top == 2 && eval_unit.as_ref().is_some_and(|u| u.is_placeholder()) => {
                        let _ = rhs;
                        *eval_unit = None;
                        self.set_cursor_at_node(vec![1], Side::Right);
                        return EditorEvent::Changed;
                    }
                    EditStmt::Define { eval_unit: None, .. } if top == 1 => {
                        let EditStmt::Define { lhs, .. } = std::mem::replace(&mut self.stmt, EditStmt::Bare(EditNode::Placeholder)) else {
                            unreachable!()
                        };
                        self.stmt = EditStmt::Bare(lhs);
                        self.set_cursor_at_node(vec![0], Side::Right);
                        return EditorEvent::Changed;
                    }
                    _ => return EditorEvent::None,
                }
            }

            let parent_path = self.path[..self.path.len() - 1].to_vec();
            let idx = *self.path.last().unwrap();
            let parent_clone = self.stmt.node_at(&parent_path).unwrap().clone();
            match parent_clone {
                EditNode::Neg(_) | EditNode::Not(_) | EditNode::Paren(_) | EditNode::Abs(_) | EditNode::Sqrt(_) | EditNode::Fact(_) | EditNode::Transpose(_) => {
                    *self.stmt.node_at_mut(&parent_path).unwrap() = EditNode::Placeholder;
                    self.set_cursor_at_node(parent_path, Side::Right);
                    return EditorEvent::Changed;
                }
                EditNode::Bin { lhs, rhs, .. } => {
                    let survivor = if idx == 1 { *lhs } else { *rhs };
                    *self.stmt.node_at_mut(&parent_path).unwrap() = survivor;
                    self.set_cursor_at_node(parent_path, Side::Right);
                    return EditorEvent::Changed;
                }
                EditNode::Frac(num, den) => {
                    let survivor = if idx == 1 { *num } else { *den };
                    *self.stmt.node_at_mut(&parent_path).unwrap() = survivor;
                    self.set_cursor_at_node(parent_path, Side::Right);
                    return EditorEvent::Changed;
                }
                EditNode::Pow(base, exp) => {
                    let survivor = if idx == 1 { *base } else if exp.is_placeholder() { EditNode::Placeholder } else { *exp };
                    *self.stmt.node_at_mut(&parent_path).unwrap() = survivor;
                    self.set_cursor_at_node(parent_path, Side::Right);
                    return EditorEvent::Changed;
                }
                EditNode::NthRoot(deg, rad) => {
                    let survivor = if idx == 0 { *rad } else if deg.is_placeholder() { EditNode::Placeholder } else { *deg };
                    *self.stmt.node_at_mut(&parent_path).unwrap() = survivor;
                    self.set_cursor_at_node(parent_path, Side::Right);
                    return EditorEvent::Changed;
                }
                EditNode::Subscript(base, mut idxs) => {
                    if idx >= 1 && idxs.len() > 1 {
                        idxs.remove(idx - 1);
                        let new_idx = (idx - 1).max(1);
                        *self.stmt.node_at_mut(&parent_path).unwrap() = EditNode::Subscript(base, idxs);
                        let mut np = parent_path;
                        np.push(new_idx);
                        self.set_cursor_at_node(np, Side::Right);
                        return EditorEvent::Changed;
                    } else if idx >= 1 {
                        *self.stmt.node_at_mut(&parent_path).unwrap() = *base;
                        self.set_cursor_at_node(parent_path, Side::Right);
                        return EditorEvent::Changed;
                    } else if idxs.iter().all(|x| x.is_placeholder()) {
                        *self.stmt.node_at_mut(&parent_path).unwrap() = EditNode::Placeholder;
                        self.set_cursor_at_node(parent_path, Side::Right);
                        return EditorEvent::Changed;
                    }
                }
                EditNode::Call { name, mut args } => {
                    if idx >= 1 && args.len() > 1 {
                        args.remove(idx - 1);
                        let new_idx = (idx - 1).max(1);
                        *self.stmt.node_at_mut(&parent_path).unwrap() = EditNode::Call { name, args };
                        let mut np = parent_path;
                        np.push(new_idx);
                        self.set_cursor_at_node(np, Side::Right);
                        return EditorEvent::Changed;
                    } else if idx >= 1 {
                        *self.stmt.node_at_mut(&parent_path).unwrap() = *name;
                        self.set_cursor_at_node(parent_path, Side::Right);
                        return EditorEvent::Changed;
                    } else if args.iter().all(|x| x.is_placeholder()) {
                        *self.stmt.node_at_mut(&parent_path).unwrap() = EditNode::Placeholder;
                        self.set_cursor_at_node(parent_path, Side::Right);
                        return EditorEvent::Changed;
                    }
                }
                EditNode::Range { start, second, end } => {
                    if second.is_some() && idx == 1 {
                        *self.stmt.node_at_mut(&parent_path).unwrap() = EditNode::Range { start, second: None, end };
                        let mut np = parent_path;
                        np.push(0);
                        self.set_cursor_at_node(np, Side::Right);
                        return EditorEvent::Changed;
                    } else if second.is_none() && idx == 1 {
                        *self.stmt.node_at_mut(&parent_path).unwrap() = *start;
                        self.set_cursor_at_node(parent_path, Side::Right);
                        return EditorEvent::Changed;
                    } else if idx == 0 && end.is_placeholder() && second.as_ref().is_none_or(|s| s.is_placeholder()) {
                        *self.stmt.node_at_mut(&parent_path).unwrap() = EditNode::Placeholder;
                        self.set_cursor_at_node(parent_path, Side::Right);
                        return EditorEvent::Changed;
                    }
                }
                EditNode::Deriv { body, var, order, at } if idx == 2 && order.is_some() => {
                    *self.stmt.node_at_mut(&parent_path).unwrap() = EditNode::Deriv { body, var, order: None, at };
                    let mut np = parent_path;
                    np.push(1);
                    self.set_cursor_at_node(np, Side::Right);
                    return EditorEvent::Changed;
                }
                EditNode::Program(mut lines) => {
                    if lines.len() > 1 {
                        lines.remove(idx);
                        if lines.len() == 1 && lines[0].is_placeholder() {
                            *self.stmt.node_at_mut(&parent_path).unwrap() = EditNode::Placeholder;
                            self.set_cursor_at_node(parent_path, Side::Right);
                            return EditorEvent::Changed;
                        }
                        if lines.len() == 1 && !lines[0].is_prog_only_stmt() {
                            let single = lines.remove(0);
                            *self.stmt.node_at_mut(&parent_path).unwrap() = single;
                            self.set_cursor_at_node(parent_path, Side::Right);
                            return EditorEvent::Changed;
                        }
                        let new_idx = if is_backspace { idx.saturating_sub(1) } else { idx.min(lines.len() - 1) };
                        *self.stmt.node_at_mut(&parent_path).unwrap() = EditNode::Program(lines);
                        let mut np = parent_path;
                        np.push(new_idx);
                        self.set_cursor_at_node(np, Side::Right);
                        return EditorEvent::Changed;
                    } else {
                        *self.stmt.node_at_mut(&parent_path).unwrap() = EditNode::Placeholder;
                        self.set_cursor_at_node(parent_path, Side::Right);
                        return EditorEvent::Changed;
                    }
                }
                EditNode::LocalDef(lhs, rhs) => {
                    let survivor = if idx == 1 { *lhs } else { *rhs };
                    *self.stmt.node_at_mut(&parent_path).unwrap() = survivor;
                    self.set_cursor_at_node(parent_path, Side::Right);
                    return EditorEvent::Changed;
                }
                EditNode::ProgIf { body, cond } => {
                    let survivor = if idx == 1 { *body } else { *cond };
                    *self.stmt.node_at_mut(&parent_path).unwrap() = survivor;
                    self.set_cursor_at_node(parent_path, Side::Right);
                    return EditorEvent::Changed;
                }
                EditNode::ProgOtherwise(_) | EditNode::ProgReturn(_) => {
                    *self.stmt.node_at_mut(&parent_path).unwrap() = EditNode::Placeholder;
                    self.set_cursor_at_node(parent_path, Side::Right);
                    return EditorEvent::Changed;
                }
                EditNode::Matrix { .. }
                | EditNode::BigOp { .. }
                | EditNode::Deriv { .. }
                | EditNode::ProgFor { .. }
                | EditNode::ProgWhile { .. } => {
                    let all_empty = parent_clone
                        .visual_child_order()
                        .into_iter()
                        .all(|i| parent_clone.child(i).is_none_or(|c| c.is_placeholder() || is_absent_slot(c)));
                    if all_empty {
                        *self.stmt.node_at_mut(&parent_path).unwrap() = EditNode::Placeholder;
                        self.set_cursor_at_node(parent_path, Side::Right);
                        return EditorEvent::Changed;
                    }
                }
                _ => {}
            }
            return EditorEvent::None;
        }

        // 3. Compound node selected: unwrap Paren/Neg/Not/Fact/Transpose directly;
        //    highlight non-empty compound nodes on first press, unwrap/replace on second press.
        let Some(cur) = self.selected_node().cloned() else { return EditorEvent::None };
        match cur {
            EditNode::Paren(inner)
            | EditNode::Neg(inner)
            | EditNode::Not(inner)
            | EditNode::Fact(inner)
            | EditNode::Transpose(inner) => {
                *self.selected_node_mut().unwrap() = *inner;
                self.set_cursor_at_node(self.path.clone(), Side::Right);
                self.clear_ephemeral();
                EditorEvent::Changed
            }
            EditNode::Sqrt(inner) => {
                if self.pending_delete.as_ref() == Some(&self.path) || !self.expand_history.is_empty() {
                    *self.selected_node_mut().unwrap() = *inner;
                    self.set_cursor_at_node(self.path.clone(), Side::Right);
                    self.clear_ephemeral();
                    EditorEvent::Changed
                } else {
                    self.pending_delete = Some(self.path.clone());
                    EditorEvent::None
                }
            }
            EditNode::Bin { ref lhs, ref rhs, .. } if rhs.is_placeholder() => {
                let survivor = (**lhs).clone();
                *self.selected_node_mut().unwrap() = survivor;
                self.set_cursor_at_node(self.path.clone(), Side::Right);
                self.clear_ephemeral();
                EditorEvent::Changed
            }
            EditNode::LocalDef(ref lhs, ref rhs) if rhs.is_placeholder() => {
                let survivor = (**lhs).clone();
                *self.selected_node_mut().unwrap() = survivor;
                self.set_cursor_at_node(self.path.clone(), Side::Right);
                self.clear_ephemeral();
                EditorEvent::Changed
            }
            EditNode::ProgIf { ref body, ref cond } if cond.is_placeholder() => {
                let survivor = (**body).clone();
                *self.selected_node_mut().unwrap() = survivor;
                self.set_cursor_at_node(self.path.clone(), Side::Right);
                self.clear_ephemeral();
                EditorEvent::Changed
            }
            _ => {
                if self.pending_delete.as_ref() == Some(&self.path) {
                    *self.selected_node_mut().unwrap() = EditNode::Placeholder;
                    self.set_cursor_at_node(self.path.clone(), Side::Right);
                    self.clear_ephemeral();
                    EditorEvent::Changed
                } else {
                    self.pending_delete = Some(self.path.clone());
                    EditorEvent::None
                }
            }
        }
    }

    fn is_prog_stmt_slot(&self) -> bool {
        if self.path.len() < 2 {
            return false;
        }
        let parent_path = &self.path[..self.path.len() - 1];
        let idx = *self.path.last().unwrap();
        match self.stmt.node_at(parent_path) {
            Some(EditNode::Program(_) | EditNode::ProgOnError(..)) => true,
            Some(EditNode::ProgIf { .. }) | Some(EditNode::ProgOtherwise(_)) => idx == 0,
            Some(EditNode::ProgFor { .. }) => idx == 2,
            Some(EditNode::ProgWhile { .. }) => idx == 1,
            _ => false,
        }
    }

    fn apply_prog_node<F>(&mut self, build: F) -> EditorEvent
    where
        F: FnOnce(EditNode) -> (EditNode, usize),
    {
        self.clear_ephemeral();
        if let Some(EditNode::Program(lines)) = self.selected_node_mut() {
            let (node, focus_child) = build(EditNode::Placeholder);
            let has_child = node.child(focus_child).is_some();
            lines.push(node);
            let new_idx = lines.len() - 1;
            self.path.push(new_idx);
            if has_child { self.path.push(focus_child); }
            self.side = Side::Right;
            self.char_pos = 0;
            return EditorEvent::Changed;
        }
        let in_prog = self.is_prog_stmt_slot();
        let Some(slot) = self.selected_node_mut() else { return EditorEvent::None };
        let cur = std::mem::replace(slot, EditNode::Placeholder);
        let (node, focus_child) = build(cur);
        let has_child = node.child(focus_child).is_some();
        if in_prog {
            *slot = node;
        } else {
            *slot = EditNode::Program(vec![node]);
            self.path.push(0);
        }
        if has_child { self.path.push(focus_child); }
        self.side = Side::Right;
        self.char_pos = 0;
        EditorEvent::Changed
    }

    fn apply_prog_add_line(&mut self) -> EditorEvent {
        self.clear_ephemeral();
        if let Some(EditNode::Program(lines)) = self.selected_node_mut() {
            lines.push(EditNode::Placeholder);
            let new_idx = lines.len() - 1;
            self.path.push(new_idx);
            self.side = Side::Right;
            self.char_pos = 0;
            return EditorEvent::Changed;
        }
        for depth in (1..self.path.len()).rev() {
            let pp = self.path[..depth].to_vec();
            let line_idx = self.path[depth];
            if let Some(EditNode::Program(lines)) = self.stmt.node_at_mut(&pp) {
                let insert_at = (line_idx + 1).min(lines.len());
                lines.insert(insert_at, EditNode::Placeholder);
                self.path = pp;
                self.path.push(insert_at);
                self.side = Side::Right;
                self.char_pos = 0;
                return EditorEvent::Changed;
            }
        }
        let target_path = if matches!(self.stmt, EditStmt::Define { .. }) && self.path.first() == Some(&1) {
            vec![1]
        } else {
            self.path.clone()
        };
        let Some(slot) = self.stmt.node_at_mut(&target_path) else { return EditorEvent::None };
        let cur = std::mem::replace(slot, EditNode::Placeholder);
        *slot = EditNode::Program(vec![cur, EditNode::Placeholder]);
        self.path = target_path;
        self.path.push(1);
        self.side = Side::Right;
        self.char_pos = 0;
        EditorEvent::Changed
    }

    // ---------------------------------------------------------------- key & text entry points

    pub fn handle_key(&mut self, key: Key, modifiers: Modifiers) -> EditorEvent {
        let ctrl = modifiers.ctrl || modifiers.command;
        let shift = modifiers.shift;
        let alt = modifiers.alt;

        // Any navigation/edit key other than selection keys drops the current selection.
        let keeps_selection = ctrl
            || matches!(key, Key::Space | Key::Backspace | Key::Delete)
            || (shift && matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown))
            || matches!(key, Key::Insert);
        if !keeps_selection {
            self.atom_sel = None;
            self.select_all = false;
            self.node_sel = false;
        }
        if matches!(key, Key::Backspace | Key::Delete) && self.has_replaceable_selection() {
            return self.delete_selection();
        }
        if shift && !ctrl && !alt {
            match key {
                Key::ArrowLeft => {
                    self.extend_selection(false);
                    return EditorEvent::None;
                }
                Key::ArrowRight => {
                    self.extend_selection(true);
                    return EditorEvent::None;
                }
                Key::ArrowUp => {
                    self.expand_selection();
                    return EditorEvent::None;
                }
                Key::ArrowDown => {
                    if let Some(child_idx) = self.expand_history.pop() {
                        if self.stmt.node_at(&self.path).and_then(|n| n.child(child_idx)).is_some() {
                            self.path.push(child_idx);
                            self.set_cursor_at_node(self.path.clone(), Side::Right);
                        }
                        self.node_sel = !self.expand_history.is_empty();
                    } else {
                        self.select_all = false;
                    }
                    return EditorEvent::None;
                }
                _ => {}
            }
        }

        if ctrl && !alt {
            match (shift, key) {
                (false, Key::A) => {
                    self.clear_ephemeral();
                    self.select_all = true;
                    return EditorEvent::None;
                }
                (false, Key::ArrowLeft) => {
                    self.clear_ephemeral();
                    self.side = Side::Left;
                    if matches!(self.selected_node(), Some(EditNode::Atom(_))) {
                        self.char_pos = 0;
                    }
                    return EditorEvent::None;
                }
                (false, Key::ArrowRight) => {
                    self.clear_ephemeral();
                    self.side = Side::Right;
                    if let Some(EditNode::Atom(s)) = self.selected_node() {
                        self.char_pos = s.chars().count();
                    }
                    return EditorEvent::None;
                }
                (false, Key::G) => return self.apply_greek_toggle(),
                (false, Key::M) => return self.insert_matrix(2, 2),
                (false, Key::I) => return self.apply_bigop(BigOpKind::IndefInt, false),
                (false, Key::Period) => return self.apply_symbolic(""),
                (false, Key::Slash) => return self.apply_binop(BinOp::InlineDiv),
                (true, Key::Slash) | (_, Key::Questionmark) => return self.apply_deriv(true),
                (false, Key::Backslash) => return self.apply_nthroot(),
                (true, Key::Backslash) => return self.apply_prog_node(|cur| (EditNode::ProgReturn(Box::new(cur)), 0)),
                (false, Key::CloseBracket) => {
                    return self.apply_prog_node(|cur| {
                        (EditNode::ProgWhile { cond: Box::new(EditNode::Placeholder), body: Box::new(cur) }, 0)
                    });
                }
                (true, Key::CloseBracket) => return self.apply_prog_node(|cur| (EditNode::ProgOtherwise(Box::new(cur)), 0)),
                (true, Key::Quote) => {
                    return self.apply_prog_node(|cur| {
                        (
                            EditNode::ProgFor {
                                var: Box::new(EditNode::Placeholder),
                                iter: Box::new(EditNode::Placeholder),
                                body: Box::new(cur),
                            },
                            0,
                        )
                    });
                }
                (false, Key::Num1) => return self.apply_wrap_unary(|x| EditNode::Transpose(Box::new(x)), false),
                (true, Key::Num1) => return self.apply_wrap_unary(|x| EditNode::Not(Box::new(x)), true),
                (true, Key::Num3) => return self.apply_bigop(BigOpKind::Prod, true),
                (false, Key::Num3) => return self.apply_binop(BinOp::Neq),
                (true, Key::Num4) => return self.apply_bigop(BigOpKind::Sum, true),
                (false, Key::Num4) => return self.apply_bigop(BigOpKind::VecSum, false),
                (true, Key::Num6) => return self.apply_binop(BinOp::Or),
                (true, Key::Num7) => return self.apply_binop(BinOp::And),
                (false, Key::Num8) => return self.apply_binop(BinOp::Cross),
                (false, Key::Num9) => return self.apply_binop(BinOp::Le),
                (false, Key::Num0) => return self.apply_binop(BinOp::Ge),
                (false, Key::Equals) => return self.apply_binop(BinOp::Eq),
                (true, Key::P) => return self.insert_atom_char('π'),
                (true, Key::Z) => return self.insert_atom_char('∞'),
                _ => return EditorEvent::None,
            }
        }

        match key {
            Key::Space => {
                if self.in_string_literal() {
                    return EditorEvent::None;
                }
                self.pending_delete = None;
                if shift {
                    if let Some(child_idx) = self.expand_history.pop() {
                        if self.stmt.node_at(&self.path).and_then(|n| n.child(child_idx)).is_some() {
                            self.path.push(child_idx);
                            self.set_cursor_at_node(self.path.clone(), Side::Right);
                        }
                    }
                    return EditorEvent::None;
                }
                if let EditStmt::Bare(EditNode::Atom(_) | EditNode::Placeholder) = &self.stmt {
                    if self.path == [0] {
                        return EditorEvent::ConvertToText;
                    }
                }
                if self.path.len() > 1 {
                    let popped = self.path.pop().unwrap();
                    self.expand_history.push(popped);
                    self.side = Side::Right;
                    self.char_pos = 0;
                }
                EditorEvent::None
            }
            Key::Insert => {
                self.clear_ephemeral();
                self.side = match self.side {
                    Side::Left => Side::Right,
                    Side::Right => Side::Left,
                };
                if let Some(EditNode::Atom(s)) = self.selected_node() {
                    let len = s.chars().count();
                    self.char_pos = if self.side == Side::Left { 0 } else { len };
                }
                EditorEvent::None
            }
            Key::Tab => self.jump_placeholder(!shift),
            Key::ArrowLeft => {
                self.move_left();
                EditorEvent::None
            }
            Key::ArrowRight => {
                self.move_right();
                EditorEvent::None
            }
            Key::ArrowUp => {
                self.move_vertical(true);
                EditorEvent::None
            }
            Key::ArrowDown => {
                self.move_vertical(false);
                EditorEvent::None
            }
            Key::Home => {
                self.clear_ephemeral();
                if matches!(self.selected_node(), Some(EditNode::Atom(_))) && self.char_pos > 0 {
                    self.char_pos = 0;
                    self.side = Side::Left;
                } else {
                    self.enter_first(vec![0], Side::Left);
                }
                EditorEvent::None
            }
            Key::End => {
                self.clear_ephemeral();
                if let Some(EditNode::Atom(s)) = self.selected_node() {
                    let len = s.chars().count();
                    if self.char_pos < len {
                        self.char_pos = len;
                        self.side = Side::Right;
                        return EditorEvent::None;
                    }
                }
                self.move_to_end();
                EditorEvent::None
            }
            Key::Backspace => self.apply_backspace_or_delete(true),
            Key::Delete => self.apply_backspace_or_delete(false),
            Key::Enter => EditorEvent::Commit,
            Key::Escape => EditorEvent::Cancel,
            _ => EditorEvent::None,
        }
    }

    pub fn handle_text(&mut self, text: &str) -> EditorEvent {
        if matches!(self.stmt, EditStmt::SymEval { .. }) && self.path == [1] {
            if self.has_replaceable_selection() { self.delete_selection(); }
            let mut marker = None;
            if let Some(EditNode::Atom(s)) = self.selected_node_mut() {
                marker = s.chars().position(|c| c == '▪');
                if marker.is_some() {
                    *s = s.replacen('▪', "", 1);
                }
            }
            if marker.is_some_and(|p| p < self.char_pos) { self.char_pos -= 1; }
            let mut last = EditorEvent::None;
            for ch in text.chars().filter(|c| !c.is_control()) {
                last = self.insert_atom_char(ch);
            }
            return last;
        }
        let in_string = self.in_string_literal();
        if text.is_empty() || (text == " " && !in_string) {
            return EditorEvent::None;
        }
        if self.has_replaceable_selection() {
            self.delete_selection();
        }
        // Multi-character operators if passed as a single string.
        match if in_string { "" } else { text } {
            ":=" => return self.apply_define(),
            "==" => return self.apply_binop(BinOp::Eq),
            "!=" => return self.apply_binop(BinOp::Neq),
            "<=" => return self.apply_binop(BinOp::Le),
            ">=" => return self.apply_binop(BinOp::Ge),
            "&&" => return self.apply_binop(BinOp::And),
            "||" => return self.apply_binop(BinOp::Or),
            ".." => return self.apply_range(),
            "->" | "→" => return self.apply_symbolic(""),
            _ => {}
        }

        let mut last_ev = EditorEvent::None;
        for ch in text.chars() {
            let ev = self.handle_char(ch);
            if ev == EditorEvent::ConvertToText {
                return ev;
            }
            if ev != EditorEvent::None {
                last_ev = ev;
            }
        }
        last_ev
    }

    fn in_string_literal(&self) -> bool {
        let Some(EditNode::Atom(s)) = self.selected_node() else { return false };
        if !s.starts_with('"') || self.char_pos == 0 {
            return false;
        }
        let chars: Vec<_> = s.chars().collect();
        math::string_end(&chars, 0).is_none_or(|end| self.char_pos < end)
    }

    fn handle_char(&mut self, ch: char) -> EditorEvent {
        if self.in_string_literal() {
            if ch == '"' {
                let Some(EditNode::Atom(s)) = self.selected_node() else { unreachable!() };
                let escaped = s.chars().take(self.char_pos).collect::<Vec<_>>().into_iter()
                    .rev().take_while(|&c| c == '\\').count() % 2 == 1;
                if !escaped && s.chars().nth(self.char_pos) == Some('"') && self.char_pos + 1 == s.chars().count() {
                    self.char_pos += 1;
                    self.side = Side::Right;
                    return EditorEvent::None;
                }
            }
            return self.insert_atom_char(ch);
        }
        if matches!(ch, '+' | '-')
            && let Some(EditNode::Atom(s)) = self.selected_node()
            && self.char_pos == s.chars().count()
            && s.strip_suffix(['e', 'E']).is_some_and(|n| n.parse::<f64>().is_ok())
        {
            return self.insert_atom_char(ch);
        }
        match ch {
            ' ' => EditorEvent::None,
            '"' if self.is_empty() => EditorEvent::ConvertToText,
            '"' if matches!(self.selected_node(), Some(EditNode::Placeholder)) => {
                self.clear_ephemeral();
                *self.selected_node_mut().unwrap() = EditNode::Atom("\"\"".into());
                self.char_pos = 1;
                self.side = Side::Right;
                EditorEvent::Changed
            }
            ':' => self.apply_define(),
            '=' => self.apply_eval(),
            '/' => self.apply_frac(),
            '÷' => self.apply_binop(BinOp::InlineDiv),
            '^' => self.apply_pow(),
            '\\' | '√' => self.apply_wrap_unary(|x| EditNode::Sqrt(Box::new(x)), false),
            '[' => {
                if matches!(self.selected_node(), Some(EditNode::Placeholder)) {
                    self.insert_matrix(2, 2)
                } else {
                    self.clear_ephemeral();
                    let Some(slot) = self.selected_node_mut() else { return EditorEvent::None };
                    let cur = std::mem::replace(slot, EditNode::Placeholder);
                    *slot = EditNode::Subscript(Box::new(cur), vec![EditNode::Placeholder]);
                    self.path.push(1);
                    self.side = Side::Right;
                    self.char_pos = 0;
                    EditorEvent::Changed
                }
            }
            ']' => {
                for depth in (1..self.path.len()).rev() {
                    let pp = self.path[..depth].to_vec();
                    if matches!(self.stmt.node_at(&pp), Some(EditNode::Subscript(..) | EditNode::Matrix { .. })) {
                        self.clear_ephemeral();
                        self.set_cursor_at_node(pp, Side::Right);
                        return EditorEvent::None;
                    }
                }
                self.apply_prog_add_line()
            }
            '{' => self.apply_prog_node(|cur| {
                let was_ph = cur.is_placeholder();
                (EditNode::LocalDef(Box::new(cur), Box::new(EditNode::Placeholder)), if was_ph { 0 } else { 1 })
            }),
            '}' => self.apply_prog_node(|cur| {
                let was_ph = cur.is_placeholder();
                (EditNode::ProgIf { body: Box::new(cur), cond: Box::new(EditNode::Placeholder) }, if was_ph { 0 } else { 1 })
            }),
            '\'' => self.apply_wrap_unary(|x| EditNode::Paren(Box::new(x)), false),
            '(' => {
                // `f(` turns an identifier atom into a function call `f(▪)`.
                if let Some(EditNode::Atom(s)) = self.selected_node() {
                    if !EditNode::is_numeric_atom(s) && !s.starts_with('"') && self.side == Side::Right && self.char_pos == s.chars().count() {
                        self.clear_ephemeral();
                        let slot = self.selected_node_mut().unwrap();
                        let cur = std::mem::replace(slot, EditNode::Placeholder);
                        *slot = EditNode::Call { name: Box::new(cur), args: vec![EditNode::Placeholder] };
                        self.path.push(1);
                        self.side = Side::Right;
                        self.char_pos = 0;
                        return EditorEvent::Changed;
                    }
                }
                self.apply_wrap_unary(|x| EditNode::Paren(Box::new(x)), false)
            }
            ')' => {
                // Step out of enclosing Paren or Call if currently inside one.
                for depth in (1..self.path.len()).rev() {
                    let pp = self.path[..depth].to_vec();
                    if matches!(self.stmt.node_at(&pp), Some(EditNode::Paren(_) | EditNode::Call { .. })) {
                        self.clear_ephemeral();
                        self.set_cursor_at_node(pp, Side::Right);
                        return EditorEvent::None;
                    }
                }
                EditorEvent::None
            }
            '|' => self.apply_wrap_unary(|x| EditNode::Abs(Box::new(x)), false),
            ';' => self.apply_range(),
            ',' => self.apply_comma(),
            '*' | '·' => self.apply_binop(BinOp::Mul),
            '×' => self.apply_binop(BinOp::Cross),
            '+' => self.apply_binop(BinOp::Add),
            '-' | '−' => {
                let at_left = match self.selected_node() {
                    Some(EditNode::Placeholder) => true,
                    Some(EditNode::Atom(_)) => self.char_pos == 0 || self.side == Side::Left && self.char_pos == 0,
                    _ => self.side == Side::Left,
                };
                if at_left {
                    self.apply_wrap_unary(|x| EditNode::Neg(Box::new(x)), false)
                } else {
                    self.apply_binop(BinOp::Sub)
                }
            }
            '!' => {
                if matches!(self.selected_node(), Some(EditNode::Placeholder)) {
                    self.apply_wrap_unary(|x| EditNode::Fact(Box::new(x)), true)
                } else {
                    self.apply_wrap_unary(|x| EditNode::Fact(Box::new(x)), false)
                }
            }
            '<' => self.apply_binop(BinOp::Lt),
            '>' => self.apply_binop(BinOp::Gt),
            '≤' => self.apply_binop(BinOp::Le),
            '≥' => self.apply_binop(BinOp::Ge),
            '≠' => self.apply_binop(BinOp::Neq),
            '∧' => self.apply_binop(BinOp::And),
            '⊕' => self.apply_binop(BinOp::Xor),
            '∨' => self.apply_binop(BinOp::Or),
            '¬' => self.apply_wrap_unary(|x| EditNode::Not(Box::new(x)), true),
            '$' => self.apply_bigop(BigOpKind::Sum, false),
            '#' => self.apply_bigop(BigOpKind::Prod, false),
            '&' => self.apply_bigop(BigOpKind::DefInt, false),
            '?' => self.apply_deriv(false),
            '.' => self.insert_atom_char('.'),
            c if c.is_alphanumeric() || matches!(c, '_' | '\'' | '′' | '″' | '°' | '∞') => self.insert_atom_char(c),
            _ => EditorEvent::None,
        }
    }

    /// Process all keyboard and text events from an `egui::InputState`.
    pub fn handle_input(&mut self, input: &egui::InputState) -> EditorEvent {
        let mut last = EditorEvent::None;
        for ev in &input.events {
            let res = match ev {
                egui::Event::Key { key, pressed: true, modifiers, .. } => self.handle_key(*key, *modifiers),
                egui::Event::Text(t) if !(input.modifiers.ctrl && !input.modifiers.alt) && !input.modifiers.mac_cmd => self.handle_text(t),
                egui::Event::Paste(t) => self.paste_text(t),
                egui::Event::Copy => {
                    let t = self.selected_text();
                    if t.is_empty() { EditorEvent::None } else { EditorEvent::Copy(t) }
                }
                egui::Event::Cut => {
                    let t = self.selected_text();
                    if t.is_empty() {
                        EditorEvent::None
                    } else {
                        if self.has_replaceable_selection() {
                            self.delete_selection();
                        }
                        EditorEvent::Cut(t)
                    }
                }
                _ => EditorEvent::None,
            };
            if res != EditorEvent::None {
                last = res;
                if matches!(last, EditorEvent::Commit | EditorEvent::Cancel | EditorEvent::ConvertToText | EditorEvent::TabOut(_)) {
                    return last;
                }
            }
        }
        last
    }

    /// Insert a palette snippet (compatible with `chrome.rs` `PALETTE` strings using `‸`).
    pub fn insert_snippet(&mut self, snippet: &str) -> EditorEvent {
        let symbolic = snippet.trim();
        if let Some(command) = symbolic.strip_prefix("->").or_else(|| symbolic.strip_prefix('→')) {
            return self.apply_symbolic(command.trim());
        }
        match snippet {
            "+" => return self.apply_binop(BinOp::Add),
            "-" => return self.handle_char('-'),
            "*" => return self.apply_binop(BinOp::Mul),
            "/" => return self.apply_frac(),
            "^" => return self.apply_pow(),
            "!" => return self.handle_char('!'),
            " := " => return self.apply_define(),
            " =" => return self.apply_eval(),
            " < " => return self.apply_binop(BinOp::Lt),
            " <= " => return self.apply_binop(BinOp::Le),
            " >= " => return self.apply_binop(BinOp::Ge),
            " != " => return self.apply_binop(BinOp::Neq),
            "⊕" => return self.apply_binop(BinOp::Xor),
            "^T" => return self.apply_wrap_unary(|x| EditNode::Transpose(Box::new(x)), false),
            "^-1" => {
                self.clear_ephemeral();
                if let Some(slot) = self.selected_node_mut() {
                    let cur = std::mem::replace(slot, EditNode::Placeholder);
                    *slot = EditNode::Pow(Box::new(cur), Box::new(EditNode::Neg(Box::new(EditNode::Atom("1".into())))));
                    self.side = Side::Right;
                    self.char_pos = 0;
                    return EditorEvent::Changed;
                }
                return EditorEvent::None;
            }
            "[‸]" => return self.handle_char('['),
            "prog(‸)" => {
                let in_prog = self.is_prog_stmt_slot()
                    || matches!(self.selected_node(), Some(EditNode::Program(_)))
                    || (1..self.path.len()).any(|d| matches!(self.stmt.node_at(&self.path[..d]), Some(EditNode::Program(_))));
                if !in_prog && matches!(self.selected_node(), Some(EditNode::Placeholder)) {
                    self.clear_ephemeral();
                    if let Some(slot) = self.selected_node_mut() {
                        *slot = EditNode::Program(vec![EditNode::Placeholder]);
                        self.path.push(0);
                        self.side = Side::Right;
                        self.char_pos = 0;
                        return EditorEvent::Changed;
                    }
                    return EditorEvent::None;
                }
                return self.apply_prog_add_line();
            }
            "x <- ‸" => {
                return self.apply_prog_node(|cur| {
                    let rhs = if cur.is_placeholder() { EditNode::Placeholder } else { cur };
                    (EditNode::LocalDef(Box::new(EditNode::Atom("x".into())), Box::new(rhs)), 1)
                });
            }
            "if(‸, a)" => {
                return self.apply_prog_node(|cur| {
                    let body = if cur.is_placeholder() { EditNode::Atom("a".into()) } else { cur };
                    (EditNode::ProgIf { body: Box::new(body), cond: Box::new(EditNode::Placeholder) }, 1)
                });
            }
            "otherwise(‸)" => return self.apply_prog_node(|cur| (EditNode::ProgOtherwise(Box::new(cur)), 0)),
            "for(i, 1..n, ‸)" => {
                return self.apply_prog_node(|cur| {
                    (
                        EditNode::ProgFor {
                            var: Box::new(EditNode::Atom("i".into())),
                            iter: Box::new(EditNode::Range {
                                start: Box::new(EditNode::Atom("1".into())),
                                second: None,
                                end: Box::new(EditNode::Atom("n".into())),
                            }),
                            body: Box::new(cur),
                        },
                        2,
                    )
                });
            }
            "while(‸, a)" => {
                return self.apply_prog_node(|cur| {
                    let body = if cur.is_placeholder() { EditNode::Atom("a".into()) } else { cur };
                    (EditNode::ProgWhile { cond: Box::new(EditNode::Placeholder), body: Box::new(body) }, 0)
                });
            }
            "return(‸)" => return self.apply_prog_node(|cur| (EditNode::ProgReturn(Box::new(cur)), 0)),
            "break" => return self.apply_prog_node(|_| (EditNode::ProgBreak, 0)),
            "continue" => return self.apply_prog_node(|_| (EditNode::ProgContinue, 0)),
            "on_error(‸, ▪)" => return self.apply_prog_node(|cur| {
                (EditNode::ProgOnError(Box::new(cur), Box::new(EditNode::Placeholder)), 0)
            }),
            "prog(if(‸, a); otherwise(b))" => {
                if self.path.len() >= 2 && matches!(self.selected_node(), Some(EditNode::Placeholder)) {
                    self.clear_ephemeral();
                    let pp = self.path[..self.path.len() - 1].to_vec();
                    let idx = *self.path.last().unwrap();
                    if let Some(EditNode::Program(lines)) = self.stmt.node_at_mut(&pp) {
                        lines[idx] = EditNode::ProgIf {
                            body: Box::new(EditNode::Atom("a".into())),
                            cond: Box::new(EditNode::Placeholder),
                        };
                        lines.insert(idx + 1, EditNode::ProgOtherwise(Box::new(EditNode::Atom("b".into()))));
                        self.path = pp;
                        self.path.push(idx);
                        self.path.push(1);
                        self.side = Side::Right;
                        self.char_pos = 0;
                        return EditorEvent::Changed;
                    }
                }
            }
            _ => {}
        }

        // Unit suffix snippets like `" m"`, `" MPa"`: insert `unit` or `selected * unit`.
        if let Some(unit_name) = snippet.strip_prefix(' ') {
            let unit_name = unit_name.trim();
            if !unit_name.is_empty() && unit_name.chars().all(|c| c.is_alphanumeric() || c == '°' || c == 'μ' || c == 'Ω') {
                self.clear_ephemeral();
                if matches!(self.selected_node(), Some(EditNode::Placeholder)) {
                    *self.selected_node_mut().unwrap() = EditNode::Atom(unit_name.to_string());
                    self.char_pos = unit_name.chars().count();
                    self.side = Side::Right;
                    return EditorEvent::Changed;
                } else if let Some(slot) = self.selected_node_mut() {
                    let cur = std::mem::replace(slot, EditNode::Placeholder);
                    *slot = EditNode::Bin {
                        op: BinOp::ImplMul,
                        lhs: Box::new(cur),
                        rhs: Box::new(EditNode::Atom(unit_name.to_string())),
                    };
                    self.path.push(1);
                    self.char_pos = unit_name.chars().count();
                    self.side = Side::Right;
                    return EditorEvent::Changed;
                }
            }
        }

        let normalized = snippet.replace('‸', "▪");
        match from_source(&normalized) {
            EditStmt::Define { lhs, rhs, eval_unit } => {
                if self.is_empty() {
                    self.clear_ephemeral();
                    self.stmt = EditStmt::Define { lhs, rhs, eval_unit };
                    self.path = vec![0];
                    let phs = self.collect_placeholders();
                    if let Some(p) = phs.into_iter().next() {
                        self.set_cursor_at_node(p, Side::Right);
                    } else {
                        self.move_to_end();
                    }
                    return EditorEvent::Changed;
                }
                EditorEvent::None
            }
            EditStmt::Bare(mut tpl) => {
                self.clear_ephemeral();
                let was_ph = matches!(self.selected_node(), Some(EditNode::Placeholder));
                if let EditNode::Atom(s) = &tpl {
                    let mut ev = EditorEvent::None;
                    for c in s.chars() {
                        ev = self.insert_atom_char(c);
                    }
                    return ev;
                }
                if !was_ph {
                    if let Some(cur) = self.selected_node().cloned() {
                        if !replace_first_placeholder(&mut tpl, cur) {
                            let Some(slot) = self.selected_node_mut() else { return EditorEvent::None };
                            let prev = std::mem::replace(slot, EditNode::Placeholder);
                            *slot = EditNode::Bin { op: BinOp::ImplMul, lhs: Box::new(prev), rhs: Box::new(tpl) };
                            self.path.push(1);
                        } else if let Some(slot) = self.selected_node_mut() {
                            *slot = tpl;
                        }
                    }
                } else if let Some(slot) = self.selected_node_mut() {
                    *slot = tpl;
                }
                // Move cursor to the first Placeholder inside the inserted subtree if any.
                let prefix = self.path.clone();
                let phs = self.collect_placeholders();
                if let Some(p) = phs.into_iter().find(|p| p.starts_with(&prefix)) {
                    self.set_cursor_at_node(p, Side::Right);
                } else {
                    self.set_cursor_at_node(prefix, Side::Right);
                }
                EditorEvent::Changed
            }
            EditStmt::Eval { .. } => self.apply_eval(),
            EditStmt::SymEval { .. } if self.is_empty() => {
                self.stmt = from_source(&normalized);
                self.move_to_end();
                EditorEvent::Changed
            }
            EditStmt::SymEval { .. } => EditorEvent::None,
        }
    }
}

#[cfg(test)]
#[test]
fn symbolic_arrow_editor_loads_and_edits_commands() {
    let mut editor = EditState::from_source("(x + 1)^2");
    assert_eq!(editor.handle_key(Key::Period, Modifiers::CTRL), EditorEvent::Changed);
    assert_eq!(editor.to_source(), "(x + 1)^2 ->");
    editor.handle_text("expand; collect, x");
    assert!(matches!(math::parse_stmt(&editor.to_source()),
        Ok(math::Stmt::SymEval { modifiers, .. }) if modifiers.len() == 2));
    let from_unicode = EditState::from_source("x = 2 → solve, x");
    assert!(matches!(math::parse_stmt(&from_unicode.to_source()), Ok(math::Stmt::SymEval { .. })));
    let mut editor = EditState::from_source("x^2 + 1");
    assert_eq!(editor.insert_snippet(" -> substitute, ‸ = 0"), EditorEvent::Changed);
    assert_eq!(editor.to_source(), "x^2 + 1 -> substitute, ▪ = 0");
    editor.handle_text("x");
    assert_eq!(editor.to_source(), "x^2 + 1 -> substitute, x = 0");
    editor.insert_snippet(" -> float, 6");
    assert_eq!(editor.to_source(), "x^2 + 1 -> substitute, x = 0; float, 6");
    let parsed = math::parse_stmt(&editor.to_source()).unwrap();
    assert_eq!(ast_from_stmt(&parsed).to_source(), "x^2 + 1 -> substitute, x == 0; float, 6");
    assert!(matches!(from_source("prog(a <- 3; a)"), EditStmt::Bare(EditNode::Program(_))));
    assert!(matches!(from_source("\"a -> b\""), EditStmt::Bare(EditNode::Atom(_))));
}

fn replace_first_placeholder(node: &mut EditNode, replacement: EditNode) -> bool {
    if matches!(node, EditNode::Placeholder) {
        *node = replacement;
        return true;
    }
    let order = node.visual_child_order();
    for idx in order {
        if let Some(c) = node.child_mut(idx) {
            if replace_first_placeholder(c, replacement.clone()) {
                return true;
            }
        }
    }
    false
}

// ---------------------------------------------------------------- 2D Layout, Blue L-Cursor & Hit-Testing

#[derive(Clone, Copy, Default)]
struct BoxSize {
    w: f32,
    asc: f32,
    desc: f32,
}

#[derive(Clone, Debug)]
pub struct HitBox {
    pub path: NodePath,
    pub rect: Rect,
    pub baseline: f32,
    pub char_xs: Vec<f32>,
    pub is_atom: bool,
    pub sub_split: Option<(usize, Rect)>,
}

pub struct EditorLayout {
    pub total_size: egui::Vec2,
    pub asc: f32,
    pub desc: f32,
    pub hits: Vec<HitBox>,
}

struct EdTypesetter<'a> {
    painter: &'a egui::Painter,
    pal: &'a Palette,
    th: &'a Theme,
    state: &'a EditState,
    show_cursor: bool,
    hits: Vec<HitBox>,
    cursor_draw: Option<CursorDraw>,
}

struct CursorDraw {
    underline_rect: Rect,
    bar_x: f32,
    bar_top: f32,
    bar_bot: f32,
    highlight: Option<(Rect, Color32)>,
}

impl<'a> EdTypesetter<'a> {
    fn galley(&self, s: &str, size: f32, color: Color32, italic: bool) -> std::sync::Arc<egui::Galley> {
        let mut job = LayoutJob::default();
        let fmt = egui::TextFormat {
            font_id: FontId::new(size, FontFamily::Proportional),
            color,
            italics: italic,
            ..Default::default()
        };
        job.append(s, 0.0, fmt);
        self.painter.layout_job(job)
    }

    fn text_size(&self, s: &str, size: f32, color: Color32, italic: bool) -> BoxSize {
        let g = self.galley(s, size, color, italic);
        let h = g.size().y;
        BoxSize {
            w: g.size().x + if italic { size * 0.08 } else { 0.0 },
            asc: h * 0.72,
            desc: h * 0.28,
        }
    }

    fn atom_style(s: &str, force_tone: Option<Tone>) -> (Tone, bool) {
        if let Some(t) = force_tone {
            return (t, matches!(t, Tone::Var));
        }
        if EditNode::is_numeric_atom(s) || s.starts_with('"') {
            (Tone::Num, false)
        } else if is_unit(s) {
            (Tone::Unit, false)
        } else {
            (Tone::Var, true)
        }
    }

    fn split_atom_sub(s: &str) -> Option<(&str, &str)> {
        if EditNode::is_numeric_atom(s) || s.starts_with('"') {
            return None;
        }
        s.split_once('.').or_else(|| s.split_once('_'))
    }

    fn measure_node(&self, node: &EditNode, size: f32, force_tone: Option<Tone>) -> BoxSize {
        match node {
            EditNode::Placeholder => BoxSize { w: size * 0.56, asc: size * 0.62, desc: size * 0.14 },
            EditNode::Atom(s) => {
                if s.is_empty() {
                    return BoxSize::default();
                }
                let (tone, italic) = Self::atom_style(s, force_tone);
                let col = pal_color(self.pal, tone);
                if let Some((base, sub)) = Self::split_atom_sub(s) {
                    let sb = self.text_size(if base.is_empty() { " " } else { base }, size, col, italic);
                    let ss = if sub.is_empty() {
                        BoxSize { w: size * 0.3, asc: size * 0.45, desc: size * 0.1 }
                    } else {
                        self.text_size(sub, size * 0.68, col, false)
                    };
                    let drop = size * 0.25;
                    return BoxSize { w: sb.w + ss.w + 1.0, asc: sb.asc, desc: sb.desc.max(drop + ss.desc) };
                }
                self.text_size(s, size, col, italic)
            }
            EditNode::Neg(x) => {
                let so = self.text_size("−", size, self.pal.op, false);
                let sx = self.measure_node(x, size, None);
                BoxSize { w: so.w + sx.w, asc: so.asc.max(sx.asc), desc: so.desc.max(sx.desc) }
            }
            EditNode::Not(x) => {
                let so = self.text_size("¬", size, self.pal.op, false);
                let sx = self.measure_node(x, size, None);
                BoxSize { w: so.w + sx.w, asc: so.asc.max(sx.asc), desc: so.desc.max(sx.desc) }
            }
            EditNode::Bin { op, lhs, rhs } => {
                let sl = self.measure_node(lhs, size, None);
                let sr = self.measure_node(rhs, size, None);
                let (sym, gap) = match op {
                    BinOp::Add => ("+", 4.0 * size / 16.0),
                    BinOp::Sub => ("−", 4.0 * size / 16.0),
                    BinOp::Mul => ("·", 1.5 * size / 16.0),
                    BinOp::InlineDiv => ("÷", 3.0 * size / 16.0),
                    BinOp::Cross => ("×", 2.5 * size / 16.0),
                    BinOp::ImplMul => ("", 3.0 * size / 16.0),
                    BinOp::Eq => ("=", 4.0 * size / 16.0),
                    BinOp::Neq => ("≠", 4.0 * size / 16.0),
                    BinOp::Lt => ("<", 4.0 * size / 16.0),
                    BinOp::Gt => (">", 4.0 * size / 16.0),
                    BinOp::Le => ("≤", 4.0 * size / 16.0),
                    BinOp::Ge => ("≥", 4.0 * size / 16.0),
                    BinOp::And => ("∧", 4.0 * size / 16.0),
                    BinOp::Xor => ("⊕", 4.0 * size / 16.0),
                    BinOp::Or => ("∨", 4.0 * size / 16.0),
                };
                if sym.is_empty() {
                    BoxSize { w: sl.w + gap + sr.w, asc: sl.asc.max(sr.asc), desc: sl.desc.max(sr.desc) }
                } else {
                    let so = self.text_size(sym, size, self.pal.op, false);
                    BoxSize {
                        w: sl.w + gap * 2.0 + so.w + sr.w,
                        asc: sl.asc.max(so.asc).max(sr.asc),
                        desc: sl.desc.max(so.desc).max(sr.desc),
                    }
                }
            }
            EditNode::Frac(a, b) => {
                let fs = (size * 0.9).max(10.0);
                let sa = self.measure_node(a, fs, None);
                let sb = self.measure_node(b, fs, None);
                let axis = size * 0.3;
                BoxSize {
                    w: sa.w.max(sb.w) + size * 0.4,
                    asc: axis + 2.0 + sa.asc + sa.desc,
                    desc: -axis + 2.0 + sb.asc + sb.desc,
                }
            }
            EditNode::Pow(base, exp) => {
                let mut sb = self.measure_node(base, size, None);
                if Self::needs_base_parens(base) {
                    sb.w += size * 0.7;
                    sb.asc = sb.asc.max(size * 0.72) + 1.0;
                    sb.desc = sb.desc.max(size * 0.28) + 1.0;
                }
                let se = self.measure_node(exp, size * 0.68, None);
                let lift = sb.asc * 0.55;
                BoxSize { w: sb.w + se.w + 1.0, asc: sb.asc.max(lift + se.asc), desc: sb.desc }
            }
            EditNode::Sqrt(a) => {
                let sa = self.measure_node(a, size, None);
                BoxSize { w: sa.w + size * 0.75, asc: sa.asc + 4.0, desc: sa.desc + 1.0 }
            }
            EditNode::NthRoot(deg, rad) => {
                let sd = self.measure_node(deg, size * 0.62, None);
                let sr = self.measure_node(rad, size, None);
                let prefix = (size * 0.65).max(sd.w + size * 0.25);
                BoxSize {
                    w: prefix + sr.w + size * 0.15,
                    asc: (sr.asc + 4.0).max(size * 0.35 + sd.asc + sd.desc),
                    desc: sr.desc + 1.0,
                }
            }
            EditNode::Subscript(base, idxs) => {
                let sb = self.measure_node(base, size, None);
                let ss = size * 0.68;
                let sc = self.text_size(", ", ss, self.pal.op, false);
                let mut sw = 0.0;
                let mut sdesc: f32 = 0.0;
                for (i, idx) in idxs.iter().enumerate() {
                    if i > 0 {
                        sw += sc.w;
                    }
                    let si = self.measure_node(idx, ss, None);
                    sw += si.w;
                    sdesc = sdesc.max(si.desc);
                }
                let drop = size * 0.25;
                BoxSize { w: sb.w + sw + 1.0, asc: sb.asc, desc: sb.desc.max(drop + sdesc) }
            }
            EditNode::Transpose(m) => {
                let mut sm = self.measure_node(m, size, None);
                if Self::needs_base_parens(m) {
                    sm.w += size * 0.7;
                }
                let st = self.text_size("T", size * 0.68, self.pal.op, false);
                let lift = sm.asc * 0.55;
                BoxSize { w: sm.w + st.w + 1.0, asc: sm.asc.max(lift + st.asc), desc: sm.desc }
            }
            EditNode::Paren(a) | EditNode::Abs(a) => {
                let sa = self.measure_node(a, size, None);
                BoxSize {
                    w: sa.w + size * 0.7,
                    asc: sa.asc.max(size * 0.72) + 1.0,
                    desc: sa.desc.max(size * 0.28) + 1.0,
                }
            }
            EditNode::Fact(a) => {
                let mut sa = self.measure_node(a, size, None);
                if Self::needs_base_parens(a) {
                    sa.w += size * 0.7;
                }
                let sf = self.text_size("!", size, self.pal.op, false);
                BoxSize { w: sa.w + sf.w, asc: sa.asc.max(sf.asc), desc: sa.desc.max(sf.desc) }
            }
            EditNode::Range { start, second, end } => {
                let s1 = self.measure_node(start, size, None);
                let s3 = self.measure_node(end, size, None);
                let sd = self.text_size(" .. ", size, self.pal.op, false);
                let mut w = s1.w + sd.w + s3.w;
                let mut asc = s1.asc.max(s3.asc).max(sd.asc);
                let mut desc = s1.desc.max(s3.desc).max(sd.desc);
                if let Some(sec) = second {
                    let s2 = self.measure_node(sec, size, None);
                    let sc = self.text_size(", ", size, self.pal.op, false);
                    w += sc.w + s2.w;
                    asc = asc.max(s2.asc);
                    desc = desc.max(s2.desc);
                }
                BoxSize { w, asc, desc }
            }
            EditNode::Call { name, args } => {
                let fn_tone = if matches!(name.as_ref(), EditNode::Atom(n) if !matches!(n.chars().next(), Some(c) if c.is_uppercase()) && n.len() > 1) {
                    Some(Tone::Func)
                } else {
                    None
                };
                let sn = self.measure_node(name, size, fn_tone);
                let sc = self.text_size(", ", size, self.pal.op, false);
                let mut aw = 0.0;
                let mut aasc = size * 0.72;
                let mut adesc = size * 0.28;
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        aw += sc.w;
                    }
                    let sa = self.measure_node(a, size, None);
                    aw += sa.w;
                    aasc = aasc.max(sa.asc);
                    adesc = adesc.max(sa.desc);
                }
                BoxSize { w: sn.w + aw + size * 0.7, asc: sn.asc.max(aasc + 1.0), desc: sn.desc.max(adesc + 1.0) }
            }
            EditNode::Matrix { rows, cols, cells } => {
                let (cw, rh) = self.mat_metrics(*rows, *cols, cells, size);
                let h: f32 = rh.iter().map(|r| r.0 + r.1).sum::<f32>() + 4.0 * rows.saturating_sub(1) as f32;
                let w: f32 = cw.iter().sum::<f32>() + 12.0 * cols.saturating_sub(1) as f32 + size;
                let axis = size * 0.3;
                BoxSize { w, asc: h / 2.0 + axis + 2.0, desc: h / 2.0 - axis + 2.0 }
            }
            EditNode::BigOp { kind, var, lo, hi, body } => {
                let ss = size * 0.65;
                let sym_size = size * 1.6;
                let sym = match kind {
                    BigOpKind::Sum | BigOpKind::VecSum => "Σ",
                    BigOpKind::Prod => "Π",
                    BigOpKind::DefInt | BigOpKind::IndefInt => "∫",
                };
                let sym_w = self.galley(sym, sym_size, self.pal.op, false).size().x.max(sym_size * 0.7);
                let mut lo_sz = BoxSize::default();
                let mut hi_sz = BoxSize::default();
                match kind {
                    BigOpKind::Sum | BigOpKind::Prod => {
                        if is_absent_slot(lo) && is_absent_slot(hi) {
                            lo_sz = self.measure_node(var, ss, None);
                        } else {
                            let sv = self.measure_node(var, ss, None);
                            let seq = self.text_size(" = ", ss, self.pal.op, false);
                            let slo = self.measure_node(lo, ss, None);
                            lo_sz = BoxSize {
                                w: sv.w + seq.w + slo.w,
                                asc: sv.asc.max(seq.asc).max(slo.asc),
                                desc: sv.desc.max(seq.desc).max(slo.desc),
                            };
                            hi_sz = self.measure_node(hi, ss, None);
                        }
                    }
                    BigOpKind::DefInt => {
                        lo_sz = self.measure_node(lo, ss, None);
                        hi_sz = self.measure_node(hi, ss, None);
                    }
                    BigOpKind::IndefInt | BigOpKind::VecSum => {}
                }
                let mut sb = self.measure_node(body, size, None);
                if matches!(kind, BigOpKind::DefInt | BigOpKind::IndefInt) {
                    let sd = self.text_size(" d", size, self.pal.op, false);
                    let sv = self.measure_node(var, size, None);
                    sb.w += 4.0 + sd.w + sv.w;
                    sb.asc = sb.asc.max(sd.asc).max(sv.asc);
                    sb.desc = sb.desc.max(sd.desc).max(sv.desc);
                }
                let opw = sym_w.max(lo_sz.w).max(hi_sz.w);
                BoxSize {
                    w: opw + 4.0 + sb.w,
                    asc: sb.asc.max(sym_size * 0.6 + hi_sz.asc + hi_sz.desc),
                    desc: sb.desc.max(sym_size * 0.4 + lo_sz.asc + lo_sz.desc),
                }
            }
            EditNode::Deriv { body, var, order, at } => {
                let fs = (size * 0.9).max(10.0);
                let sd = self.text_size("d", fs, self.pal.op, false);
                let sv = self.measure_node(var, fs, None);
                let ord_sz = order.as_ref().map(|o| self.measure_node(o, fs * 0.68, None)).unwrap_or_default();
                let num_w = sd.w + if order.is_some() { ord_sz.w + 1.0 } else { 0.0 };
                let den_w = sd.w + sv.w + if order.is_some() { ord_sz.w + 1.0 } else { 0.0 };
                let frac_w = num_w.max(den_w) + size * 0.4;
                let axis = size * 0.3;
                let frac_asc = axis + 2.0 + sd.asc + ord_sz.asc * 0.5 + sd.desc;
                let frac_desc = -axis + 2.0 + sd.asc.max(sv.asc) + sd.desc.max(sv.desc);

                let mut sb = self.measure_node(body, size, None);
                if Self::needs_base_parens(body) {
                    sb.w += size * 0.7;
                }
                let mut at_w = 0.0;
                let mut at_desc = 0.0f32;
                if let Some(a) = at {
                    let sbar = self.text_size("|", size, self.pal.op, false);
                    let sv0 = self.measure_node(var, size * 0.68, None);
                    let seq = self.text_size("=", size * 0.68, self.pal.op, false);
                    let sa = self.measure_node(a, size * 0.68, None);
                    at_w = 2.0 + sbar.w + sv0.w + seq.w + sa.w;
                    at_desc = size * 0.25 + sa.desc.max(sv0.desc);
                }
                BoxSize {
                    w: frac_w + 3.0 + sb.w + at_w,
                    asc: frac_asc.max(sb.asc),
                    desc: frac_desc.max(sb.desc).max(at_desc),
                }
            }
            EditNode::Program(lines) => {
                let (w, _, content_h, _) = self.prog_metrics(lines, size);
                let axis = size * 0.3;
                let pad_v = 2.0;
                BoxSize {
                    w,
                    asc: content_h / 2.0 + axis + pad_v,
                    desc: (content_h / 2.0 - axis + pad_v).max(size * 0.28),
                }
            }
            EditNode::LocalDef(lhs, rhs) => {
                let gap = 4.0 * size / 16.0;
                let sl = self.measure_node(lhs, size, None);
                let sop = self.text_size("←", size, self.pal.op, false);
                let sr = self.measure_node(rhs, size, None);
                BoxSize {
                    w: sl.w + gap * 2.0 + sop.w + sr.w,
                    asc: sl.asc.max(sop.asc).max(sr.asc),
                    desc: sl.desc.max(sop.desc).max(sr.desc),
                }
            }
            EditNode::ProgIf { body, cond } => {
                let gap_kw = 10.0 * size / 16.0;
                let gap = 4.0 * size / 16.0;
                let sb = self.measure_node(body, size, None);
                let skw = self.text_size("if", size, self.pal.func, false);
                let sc = self.measure_node(cond, size, None);
                BoxSize {
                    w: sb.w + gap_kw + skw.w + gap + sc.w,
                    asc: sb.asc.max(skw.asc).max(sc.asc),
                    desc: sb.desc.max(skw.desc).max(sc.desc),
                }
            }
            EditNode::ProgOtherwise(body) => {
                let gap_kw = 10.0 * size / 16.0;
                let sb = self.measure_node(body, size, None);
                let skw = self.text_size("otherwise", size, self.pal.func, false);
                BoxSize {
                    w: sb.w + gap_kw + skw.w,
                    asc: sb.asc.max(skw.asc),
                    desc: sb.desc.max(skw.desc),
                }
            }
            EditNode::ProgFor { var, iter, body } => {
                let gap = 4.0 * size / 16.0;
                let line_gap = (4.0 * size / 16.0).max(3.0);
                let indent = 16.0 * size / 16.0;
                let sfor = self.text_size("for", size, self.pal.func, false);
                let svar = self.measure_node(var, size, None);
                let sin = self.text_size("∈", size, self.pal.op, false);
                let siter = self.measure_node(iter, size, None);
                let hdr_w = sfor.w + gap + svar.w + gap + sin.w + gap + siter.w;
                let hdr_asc = sfor.asc.max(svar.asc).max(sin.asc).max(siter.asc);
                let hdr_desc = sfor.desc.max(svar.desc).max(sin.desc).max(siter.desc);
                let sb = self.measure_node(body, size, None);
                BoxSize {
                    w: hdr_w.max(indent + sb.w),
                    asc: hdr_asc,
                    desc: hdr_desc + line_gap + sb.asc + sb.desc,
                }
            }
            EditNode::ProgWhile { cond, body } => {
                let gap = 4.0 * size / 16.0;
                let line_gap = (4.0 * size / 16.0).max(3.0);
                let indent = 16.0 * size / 16.0;
                let swh = self.text_size("while", size, self.pal.func, false);
                let scond = self.measure_node(cond, size, None);
                let hdr_w = swh.w + gap + scond.w;
                let hdr_asc = swh.asc.max(scond.asc);
                let hdr_desc = swh.desc.max(scond.desc);
                let sb = self.measure_node(body, size, None);
                BoxSize {
                    w: hdr_w.max(indent + sb.w),
                    asc: hdr_asc,
                    desc: hdr_desc + line_gap + sb.asc + sb.desc,
                }
            }
            EditNode::ProgBreak => self.text_size("break", size, self.pal.func, false),
            EditNode::ProgContinue => self.text_size("continue", size, self.pal.func, false),
            EditNode::ProgOnError(body, fallback) => {
                let parts = [
                    self.text_size("on error(", size, self.pal.func, false),
                    self.measure_node(body, size, None),
                    self.text_size(", ", size, self.pal.func, false),
                    self.measure_node(fallback, size, None),
                    self.text_size(")", size, self.pal.func, false),
                ];
                BoxSize {
                    w: parts.iter().map(|p| p.w).sum(),
                    asc: parts.iter().map(|p| p.asc).fold(0.0, f32::max),
                    desc: parts.iter().map(|p| p.desc).fold(0.0, f32::max),
                }
            }
            EditNode::ProgReturn(expr) => {
                let gap = 4.0 * size / 16.0;
                let sret = self.text_size("return", size, self.pal.func, false);
                let se = self.measure_node(expr, size, None);
                BoxSize {
                    w: sret.w + gap + se.w,
                    asc: sret.asc.max(se.asc),
                    desc: sret.desc.max(se.desc),
                }
            }
        }
    }

    fn needs_base_parens(n: &EditNode) -> bool {
        matches!(n, EditNode::Bin { .. } | EditNode::Neg(_) | EditNode::Not(_) | EditNode::Frac(..) | EditNode::Pow(..))
    }

    fn prog_metrics(&self, lines: &[EditNode], size: f32) -> (f32, Vec<(f32, f32)>, f32, f32) {
        let line_gap = (4.0 * size / 16.0).max(3.0);
        let mut max_w: f32 = 0.0;
        let mut rh = Vec::with_capacity(lines.len());
        for line in lines {
            let s = self.measure_node(line, size, None);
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

    fn mat_metrics(&self, rows: usize, cols: usize, cells: &[EditNode], size: f32) -> (Vec<f32>, Vec<(f32, f32)>) {
        let mut cw = vec![0.0f32; cols];
        let mut rh = vec![];
        for r in 0..rows {
            let mut asc: f32 = 0.0;
            let mut desc: f32 = 0.0;
            for c in 0..cols {
                if let Some(cell) = cells.get(r * cols + c) {
                    let s = self.measure_node(cell, size, None);
                    cw[c] = cw[c].max(s.w);
                    asc = asc.max(s.asc);
                    desc = desc.max(s.desc);
                }
            }
            rh.push((asc, desc));
        }
        (cw, rh)
    }

    fn paint_text(&self, s: &str, x: f32, y: f32, size: f32, color: Color32, italic: bool, bold: bool) -> f32 {
        let g = self.galley(s, size, color, italic);
        let h = g.size().y;
        let w = g.size().x;
        let p = pos2(x, y - h * 0.72);
        if bold {
            self.painter.galley(pos2(p.x + 0.7, p.y), g.clone(), Color32::WHITE);
        }
        self.painter.galley(p, g, Color32::WHITE);
        w + if italic { size * 0.08 } else { 0.0 }
    }

    fn paint_fence(&self, x: f32, top: f32, bot: f32, w: f32, kind: &str, left: bool) {
        let st = Stroke::new(1.3, self.pal.op);
        let p = self.painter;
        let mid = (top + bot) / 2.0;
        if kind == "|" {
            let cx = x + w / 2.0;
            p.line_segment([pos2(cx, top), pos2(cx, bot)], st);
        } else {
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

    fn maybe_record_cursor(&mut self, path: &[usize], rect: Rect, char_xs: &[f32], sub_split: Option<(usize, Rect)>) {
        if !self.show_cursor || self.state.path != path {
            return;
        }
        let sel_col = self.th.accent.gamma_multiply(0.30);
        let atom_range = match self.state.atom_sel {
            Some(a) if !char_xs.is_empty() && a != self.state.char_pos => {
                let (lo, hi) = (a.min(self.state.char_pos), a.max(self.state.char_pos));
                let lo = lo.min(char_xs.len() - 1);
                let hi = hi.min(char_xs.len() - 1);
                Some(Rect::from_min_max(pos2(char_xs[lo], rect.min.y), pos2(char_xs[hi], rect.max.y)))
            }
            _ => None,
        };
        let highlight = if let Some(r) = atom_range {
            Some((r, sel_col))
        } else if self.state.node_sel || !self.state.expand_history.is_empty() {
            Some((rect.expand(2.0), sel_col))
        } else if self.state.pending_delete.as_deref() == Some(path) {
            Some((rect.expand(2.0), self.th.error.gamma_multiply(0.22)))
        } else if !char_xs.is_empty() {
            None
        } else {
            Some((rect.expand(1.5), CURSOR_BLUE.gamma_multiply(0.10)))
        };

        if !char_xs.is_empty() {
            let idx = self.state.char_pos.min(char_xs.len() - 1);
            let bx = char_xs[idx];
            let (top, bot) = match sub_split {
                Some((split, srect)) if idx > split => (srect.min.y, srect.max.y),
                _ => (rect.min.y, rect.max.y),
            };
            self.cursor_draw = Some(CursorDraw {
                underline_rect: rect,
                bar_x: bx,
                bar_top: top,
                bar_bot: bot.max(rect.max.y),
                highlight,
            });
        } else {
            let bx = match self.state.side {
                Side::Left => rect.min.x,
                Side::Right => rect.max.x,
            };
            self.cursor_draw = Some(CursorDraw {
                underline_rect: rect,
                bar_x: bx,
                bar_top: rect.min.y,
                bar_bot: rect.max.y,
                highlight,
            });
        }
    }

    fn paint_node(&mut self, node: &EditNode, path: &mut NodePath, x: f32, y: f32, size: f32, force_tone: Option<Tone>) -> BoxSize {
        let sz = self.measure_node(node, size, force_tone);
        let rect = Rect::from_min_max(pos2(x, y - sz.asc), pos2(x + sz.w, y + sz.desc));
        let is_selected = self.show_cursor && self.state.path == *path;

        match node {
            EditNode::Placeholder => {
                let box_side = size * 0.48;
                let r = Rect::from_center_size(pos2(x + sz.w / 2.0, y - size * 0.24), vec2(box_side, box_side));
                if is_selected {
                    self.painter.rect_filled(r, 2.0, CURSOR_BLUE.gamma_multiply(0.25));
                    self.painter.rect_stroke(r, 2.0, Stroke::new(1.3, CURSOR_BLUE), StrokeKind::Inside);
                } else {
                    self.painter.rect_filled(r, 2.0, self.pal.op.gamma_multiply(0.08));
                    self.painter.rect_stroke(r, 2.0, Stroke::new(1.0, self.pal.op.gamma_multiply(0.55)), StrokeKind::Inside);
                }
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::Atom(s) => {
                if s.is_empty() {
                    return sz;
                }
                let (tone, italic) = Self::atom_style(s, force_tone);
                let col = pal_color(self.pal, tone);
                if let Some((base, sub)) = Self::split_atom_sub(s) {
                    let bg = self.galley(base, size, col, italic);
                    let bw = bg.size().x + if italic { size * 0.08 } else { 0.0 };
                    let bh = bg.size().y;
                    let mut char_xs = vec![];
                    let base_count = base.chars().count();
                    for k in 0..=base_count {
                        let ox = bg.pos_from_cursor(egui::text::CCursor::new(k)).min.x;
                        char_xs.push(x + ox);
                    }
                    self.painter.galley(pos2(x, y - bh * 0.72), bg, Color32::WHITE);

                    let sx = x + bw + 1.0;
                    let sy = y + size * 0.25;
                    let sg = self.galley(sub, size * 0.68, col, false);
                    let sh = sg.size().y;
                    let sw = sg.size().x.max(size * 0.24);
                    let sub_count = sub.chars().count();
                    for k in 0..=sub_count {
                        let ox = if sub.is_empty() { 0.0 } else { sg.pos_from_cursor(egui::text::CCursor::new(k)).min.x };
                        char_xs.push(sx + ox);
                    }
                    if sub.is_empty() {
                        let ph = Rect::from_min_size(pos2(sx, sy - size * 0.45), vec2(size * 0.28, size * 0.45));
                        self.painter.rect_stroke(ph, 1.5, Stroke::new(0.9, self.pal.op.gamma_multiply(0.45)), StrokeKind::Inside);
                    } else {
                        self.painter.galley(pos2(sx, sy - sh * 0.72), sg, Color32::WHITE);
                    }
                    let sub_rect = Rect::from_min_max(pos2(sx, sy - sh * 0.72), pos2(sx + sw, sy + sh * 0.28));
                    let split = Some((base_count, sub_rect));
                    self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: char_xs.clone(), is_atom: true, sub_split: split });
                    self.maybe_record_cursor(path, rect, &char_xs, split);
                } else {
                    let g = self.galley(s, size, col, italic);
                    let h = g.size().y;
                    let len = s.chars().count();
                    let mut char_xs = Vec::with_capacity(len + 1);
                    for k in 0..=len {
                        char_xs.push(x + g.pos_from_cursor(egui::text::CCursor::new(k)).min.x);
                    }
                    self.painter.galley(pos2(x, y - h * 0.72), g, Color32::WHITE);
                    self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: char_xs.clone(), is_atom: true, sub_split: None });
                    self.maybe_record_cursor(path, rect, &char_xs, None);
                }
            }
            EditNode::Neg(inner) => {
                let wop = self.paint_text("−", x, y, size, self.pal.op, false, false);
                path.push(0);
                self.paint_node(inner, path, x + wop, y, size, None);
                path.pop();
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::Not(inner) => {
                let wop = self.paint_text("¬", x, y, size, self.pal.op, false, false);
                path.push(0);
                self.paint_node(inner, path, x + wop, y, size, None);
                path.pop();
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::Bin { op, lhs, rhs } => {
                path.push(0);
                let sl = self.paint_node(lhs, path, x, y, size, None);
                path.pop();
                let mut cx = x + sl.w;
                let (sym, gap, bold) = match op {
                    BinOp::Add => ("+", 4.0 * size / 16.0, false),
                    BinOp::Sub => ("−", 4.0 * size / 16.0, false),
                    BinOp::Mul => ("·", 1.5 * size / 16.0, false),
                    BinOp::InlineDiv => ("÷", 3.0 * size / 16.0, false),
                    BinOp::Cross => ("×", 2.5 * size / 16.0, false),
                    BinOp::ImplMul => ("", 3.0 * size / 16.0, false),
                    BinOp::Eq => ("=", 4.0 * size / 16.0, true),
                    BinOp::Neq => ("≠", 4.0 * size / 16.0, false),
                    BinOp::Lt => ("<", 4.0 * size / 16.0, false),
                    BinOp::Gt => (">", 4.0 * size / 16.0, false),
                    BinOp::Le => ("≤", 4.0 * size / 16.0, false),
                    BinOp::Ge => ("≥", 4.0 * size / 16.0, false),
                    BinOp::And => ("∧", 4.0 * size / 16.0, false),
                    BinOp::Xor => ("⊕", 4.0 * size / 16.0, false),
                    BinOp::Or => ("∨", 4.0 * size / 16.0, false),
                };
                if sym.is_empty() {
                    cx += gap;
                } else {
                    cx += gap;
                    cx += self.paint_text(sym, cx, y, size, self.pal.op, false, bold);
                    cx += gap;
                }
                path.push(1);
                self.paint_node(rhs, path, cx, y, size, None);
                path.pop();
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::Frac(a, b) => {
                let fs = (size * 0.9).max(10.0);
                let sa = self.measure_node(a, fs, None);
                let sb = self.measure_node(b, fs, None);
                let axis = y - size * 0.3;
                self.painter.line_segment([pos2(x + 1.0, axis), pos2(x + sz.w - 1.0, axis)], Stroke::new(1.2, self.pal.op));
                path.push(0);
                self.paint_node(a, path, x + (sz.w - sa.w) / 2.0, axis - 2.0 - sa.desc, fs, None);
                path.pop();
                path.push(1);
                self.paint_node(b, path, x + (sz.w - sb.w) / 2.0, axis + 2.0 + sb.asc, fs, None);
                path.pop();
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::Pow(base, exp) => {
                let parens = Self::needs_base_parens(base);
                let sb_raw = self.measure_node(base, size, None);
                let pw = size * 0.35;
                let base_asc = if parens { sb_raw.asc.max(size * 0.72) + 1.0 } else { sb_raw.asc };
                let base_desc = if parens { sb_raw.desc.max(size * 0.28) + 1.0 } else { sb_raw.desc };
                if parens {
                    self.paint_fence(x, y - base_asc, y + base_desc, pw, "(", true);
                    self.paint_fence(x + pw + sb_raw.w, y - base_asc, y + base_desc, pw, ")", false);
                }
                path.push(0);
                self.paint_node(base, path, x + if parens { pw } else { 0.0 }, y, size, None);
                path.pop();
                let bw = sb_raw.w + if parens { 2.0 * pw } else { 0.0 };
                let lift = base_asc * 0.55;
                path.push(1);
                self.paint_node(exp, path, x + bw + 1.0, y - lift, size * 0.68, None);
                path.pop();
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::Sqrt(a) => {
                let sa = self.measure_node(a, size, None);
                let top = y - sa.asc - 3.0;
                let bot = y + sa.desc;
                let lx = x + size * 0.6;
                let st = Stroke::new(1.3, self.pal.op);
                self.painter.line_segment([pos2(x + 1.0, y - size * 0.25), pos2(x + size * 0.25, y - size * 0.35)], st);
                self.painter.line_segment([pos2(x + size * 0.25, y - size * 0.35), pos2(x + size * 0.42, bot)], st);
                self.painter.line_segment([pos2(x + size * 0.42, bot), pos2(lx, top)], st);
                self.painter.line_segment([pos2(lx, top), pos2(lx + sa.w + 3.0, top)], st);
                path.push(0);
                self.paint_node(a, path, lx + 2.0, y, size, None);
                path.pop();
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::NthRoot(deg, rad) => {
                let sd = self.measure_node(deg, size * 0.62, None);
                let sr = self.measure_node(rad, size, None);
                let prefix = (size * 0.65).max(sd.w + size * 0.25);
                let top = y - sr.asc - 3.0;
                let bot = y + sr.desc;
                let lx = x + prefix;
                let st = Stroke::new(1.3, self.pal.op);
                self.painter.line_segment([pos2(lx - size * 0.5, y - size * 0.25), pos2(lx - size * 0.32, y - size * 0.32)], st);
                self.painter.line_segment([pos2(lx - size * 0.32, y - size * 0.32), pos2(lx - size * 0.16, bot)], st);
                self.painter.line_segment([pos2(lx - size * 0.16, bot), pos2(lx, top)], st);
                self.painter.line_segment([pos2(lx, top), pos2(lx + sr.w + 3.0, top)], st);
                path.push(0);
                self.paint_node(deg, path, lx - size * 0.32 - sd.w, y - size * 0.35 - sd.desc, size * 0.62, None);
                path.pop();
                path.push(1);
                self.paint_node(rad, path, lx + 2.0, y, size, None);
                path.pop();
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::Subscript(base, idxs) => {
                path.push(0);
                let sb = self.paint_node(base, path, x, y, size, None);
                path.pop();
                let mut cx = x + sb.w + 1.0;
                let ss = size * 0.68;
                let sy = y + size * 0.25;
                for (i, idx) in idxs.iter().enumerate() {
                    if i > 0 {
                        cx += self.paint_text(", ", cx, sy, ss, self.pal.op, false, false);
                    }
                    path.push(i + 1);
                    let si = self.paint_node(idx, path, cx, sy, ss, None);
                    path.pop();
                    cx += si.w;
                }
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::Transpose(m) => {
                let parens = Self::needs_base_parens(m);
                let sm = self.measure_node(m, size, None);
                let pw = size * 0.35;
                if parens {
                    self.paint_fence(x, y - sm.asc, y + sm.desc, pw, "(", true);
                    self.paint_fence(x + pw + sm.w, y - sm.asc, y + sm.desc, pw, ")", false);
                }
                path.push(0);
                self.paint_node(m, path, x + if parens { pw } else { 0.0 }, y, size, None);
                path.pop();
                let bw = sm.w + if parens { 2.0 * pw } else { 0.0 };
                self.paint_text("T", x + bw + 1.0, y - sm.asc * 0.55, size * 0.68, self.pal.op, false, false);
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::Paren(a) | EditNode::Abs(a) => {
                let kind = if matches!(node, EditNode::Abs(_)) { "|" } else { "(" };
                let rkind = if matches!(node, EditNode::Abs(_)) { "|" } else { ")" };
                let sa = self.measure_node(a, size, None);
                let asc = sa.asc.max(size * 0.72);
                let desc = sa.desc.max(size * 0.28);
                let tall = asc + desc > size * 1.25;
                let pw = size * 0.35;
                if tall || kind == "|" {
                    self.paint_fence(x, y - asc, y + desc, pw, kind, true);
                    self.paint_fence(x + pw + sa.w, y - asc, y + desc, pw, rkind, false);
                } else {
                    self.paint_text(kind, x, y, size, self.pal.op, false, false);
                    self.paint_text(rkind, x + pw + sa.w, y, size, self.pal.op, false, false);
                }
                path.push(0);
                self.paint_node(a, path, x + pw, y, size, None);
                path.pop();
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::Fact(a) => {
                let parens = Self::needs_base_parens(a);
                let sa = self.measure_node(a, size, None);
                let pw = size * 0.35;
                if parens {
                    self.paint_fence(x, y - sa.asc, y + sa.desc, pw, "(", true);
                    self.paint_fence(x + pw + sa.w, y - sa.asc, y + sa.desc, pw, ")", false);
                }
                path.push(0);
                self.paint_node(a, path, x + if parens { pw } else { 0.0 }, y, size, None);
                path.pop();
                let bw = sa.w + if parens { 2.0 * pw } else { 0.0 };
                self.paint_text("!", x + bw, y, size, self.pal.op, false, false);
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::Range { start, second, end } => {
                path.push(0);
                let s1 = self.paint_node(start, path, x, y, size, None);
                path.pop();
                let mut cx = x + s1.w;
                if let Some(sec) = second {
                    cx += self.paint_text(", ", cx, y, size, self.pal.op, false, false);
                    path.push(1);
                    let s2 = self.paint_node(sec, path, cx, y, size, None);
                    path.pop();
                    cx += s2.w;
                }
                cx += self.paint_text(" .. ", cx, y, size, self.pal.op, false, false);
                path.push(if second.is_some() { 2 } else { 1 });
                self.paint_node(end, path, cx, y, size, None);
                path.pop();
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::Call { name, args } => {
                let fn_tone = if matches!(name.as_ref(), EditNode::Atom(n) if !matches!(n.chars().next(), Some(c) if c.is_uppercase()) && n.len() > 1) {
                    Some(Tone::Func)
                } else {
                    None
                };
                path.push(0);
                let sn = self.paint_node(name, path, x, y, size, fn_tone);
                path.pop();
                let pw = size * 0.35;
                let mut cx = x + sn.w + pw;
                let mut aw = 0.0;
                let mut aasc = size * 0.72;
                let mut adesc = size * 0.28;
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        let cw = self.paint_text(", ", cx, y, size, self.pal.op, false, false);
                        cx += cw;
                        aw += cw;
                    }
                    path.push(i + 1);
                    let sa = self.paint_node(a, path, cx, y, size, None);
                    path.pop();
                    cx += sa.w;
                    aw += sa.w;
                    aasc = aasc.max(sa.asc);
                    adesc = adesc.max(sa.desc);
                }
                let tall = aasc + adesc > size * 1.25;
                if tall {
                    self.paint_fence(x + sn.w, y - aasc, y + adesc, pw, "(", true);
                    self.paint_fence(x + sn.w + pw + aw, y - aasc, y + adesc, pw, ")", false);
                } else {
                    self.paint_text("(", x + sn.w, y, size, self.pal.op, false, false);
                    self.paint_text(")", x + sn.w + pw + aw, y, size, self.pal.op, false, false);
                }
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::Matrix { rows, cols, cells } => {
                let (cw, rh) = self.mat_metrics(*rows, *cols, cells, size);
                let top = y - sz.asc + 2.0;
                let bot = y + sz.desc - 2.0;
                let st = Stroke::new(1.2, self.pal.op);
                let bw = size * 0.3;
                for (bx0, dir) in [(x + 3.0, 1.0), (x + sz.w - 3.0, -1.0)] {
                    self.painter.line_segment([pos2(bx0, top), pos2(bx0, bot)], st);
                    self.painter.line_segment([pos2(bx0, top), pos2(bx0 + dir * bw, top)], st);
                    self.painter.line_segment([pos2(bx0, bot), pos2(bx0 + dir * bw, bot)], st);
                }
                let mut cy = top;
                for r in 0..*rows {
                    let (asc, desc) = rh[r];
                    let base = cy + asc;
                    let mut cx = x + size * 0.5;
                    for c in 0..*cols {
                        let idx = r * cols + c;
                        if let Some(cell) = cells.get(idx) {
                            let cs = self.measure_node(cell, size, None);
                            path.push(idx);
                            self.paint_node(cell, path, cx + (cw[c] - cs.w) / 2.0, base, size, None);
                            path.pop();
                        }
                        cx += cw[c] + 12.0;
                    }
                    cy += asc + desc + 4.0;
                }
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::BigOp { kind, var, lo, hi, body } => {
                let ss = size * 0.65;
                let sym_size = size * 1.6;
                let sym = match kind {
                    BigOpKind::Sum | BigOpKind::VecSum => "Σ",
                    BigOpKind::Prod => "Π",
                    BigOpKind::DefInt | BigOpKind::IndefInt => "∫",
                };
                let g = self.galley(sym, sym_size, self.pal.op, false);
                let gw = g.size().x;
                let gh = g.size().y;

                let (lo_w, hi_w) = match kind {
                    BigOpKind::Sum | BigOpKind::Prod => {
                        if is_absent_slot(lo) && is_absent_slot(hi) {
                            (self.measure_node(var, ss, None).w, 0.0)
                        } else {
                            let sv = self.measure_node(var, ss, None).w;
                            let seq = self.text_size(" = ", ss, self.pal.op, false).w;
                            let slo = self.measure_node(lo, ss, None).w;
                            (sv + seq + slo, self.measure_node(hi, ss, None).w)
                        }
                    }
                    BigOpKind::DefInt => (self.measure_node(lo, ss, None).w, self.measure_node(hi, ss, None).w),
                    BigOpKind::IndefInt | BigOpKind::VecSum => (0.0, 0.0),
                };
                let opw = (sym_size * 0.7).max(gw).max(lo_w).max(hi_w);
                let cy = y - size * 0.3;
                self.painter.galley(pos2(x + (opw - gw) / 2.0, cy - gh / 2.0), g, Color32::WHITE);

                match kind {
                    BigOpKind::Sum | BigOpKind::Prod => {
                        if is_absent_slot(lo) && is_absent_slot(hi) {
                            let sv = self.measure_node(var, ss, None);
                            path.push(0);
                            self.paint_node(var, path, x + (opw - sv.w) / 2.0, cy + sym_size * 0.5 + sv.asc, ss, None);
                            path.pop();
                        } else {
                            let sh = self.measure_node(hi, ss, None);
                            path.push(2);
                            self.paint_node(hi, path, x + (opw - sh.w) / 2.0, cy - sym_size * 0.55 - sh.desc, ss, None);
                            path.pop();

                            let sv = self.measure_node(var, ss, None);
                            let seq = self.text_size(" = ", ss, self.pal.op, false);
                            let slo = self.measure_node(lo, ss, None);
                            let total_lo = sv.w + seq.w + slo.w;
                            let lbase = cy + sym_size * 0.5 + sv.asc.max(slo.asc);
                            let mut lx = x + (opw - total_lo) / 2.0;
                            path.push(0);
                            self.paint_node(var, path, lx, lbase, ss, None);
                            path.pop();
                            lx += sv.w;
                            lx += self.paint_text(" = ", lx, lbase, ss, self.pal.op, false, false);
                            path.push(1);
                            self.paint_node(lo, path, lx, lbase, ss, None);
                            path.pop();
                        }
                    }
                    BigOpKind::DefInt => {
                        let sh = self.measure_node(hi, ss, None);
                        path.push(2);
                        self.paint_node(hi, path, x + (opw - sh.w) / 2.0, cy - sym_size * 0.55 - sh.desc, ss, None);
                        path.pop();
                        let sl = self.measure_node(lo, ss, None);
                        path.push(1);
                        self.paint_node(lo, path, x + (opw - sl.w) / 2.0, cy + sym_size * 0.5 + sl.asc, ss, None);
                        path.pop();
                    }
                    BigOpKind::IndefInt | BigOpKind::VecSum => {}
                }

                path.push(3);
                let sb = self.paint_node(body, path, x + opw + 4.0, y, size, None);
                path.pop();

                if matches!(kind, BigOpKind::DefInt | BigOpKind::IndefInt) {
                    let mut dx = x + opw + 4.0 + sb.w + 4.0;
                    dx += self.paint_text("d", dx, y, size, self.pal.op, false, false);
                    path.push(0);
                    self.paint_node(var, path, dx, y, size, None);
                    path.pop();
                }

                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::Deriv { body, var, order, at } => {
                let fs = (size * 0.9).max(10.0);
                let sd = self.text_size("d", fs, self.pal.op, false);
                let sv = self.measure_node(var, fs, None);
                let ord_sz = order.as_ref().map(|o| self.measure_node(o, fs * 0.68, None)).unwrap_or_default();
                let num_w = sd.w + if order.is_some() { ord_sz.w + 1.0 } else { 0.0 };
                let den_w = sd.w + sv.w + if order.is_some() { ord_sz.w + 1.0 } else { 0.0 };
                let frac_w = num_w.max(den_w) + size * 0.4;
                let axis = y - size * 0.3;
                self.painter.line_segment([pos2(x + 1.0, axis), pos2(x + frac_w - 1.0, axis)], Stroke::new(1.2, self.pal.op));

                // Numerator: d or d^n
                let num_y = axis - 2.0 - sd.desc;
                let nx = x + (frac_w - num_w) / 2.0;
                self.paint_text("d", nx, num_y, fs, self.pal.op, false, false);
                if let Some(ord) = order {
                    path.push(2);
                    self.paint_node(ord, path, nx + sd.w + 1.0, num_y - sd.asc * 0.5, fs * 0.68, None);
                    path.pop();
                }

                // Denominator: dx or dx^n
                let den_y = axis + 2.0 + sd.asc.max(sv.asc);
                let mut dx = x + (frac_w - den_w) / 2.0;
                dx += self.paint_text("d", dx, den_y, fs, self.pal.op, false, false);
                path.push(1);
                self.paint_node(var, path, dx, den_y, fs, None);
                path.pop();
                if let Some(ord) = order {
                    // Paint order visually on var as superscript as well (without duplicate hitbox).
                    self.paint_text(&ord.to_source(), dx + sv.w + 1.0, den_y - sv.asc * 0.5, fs * 0.68, self.pal.op, false, false);
                }

                // Body
                let bx0 = x + frac_w + 3.0;
                let parens = Self::needs_base_parens(body);
                let sb = self.measure_node(body, size, None);
                let pw = size * 0.35;
                if parens {
                    self.paint_fence(bx0, y - sb.asc, y + sb.desc, pw, "(", true);
                    self.paint_fence(bx0 + pw + sb.w, y - sb.asc, y + sb.desc, pw, ")", false);
                }
                path.push(0);
                self.paint_node(body, path, bx0 + if parens { pw } else { 0.0 }, y, size, None);
                path.pop();

                if let Some(a) = at {
                    let mut ax = bx0 + sb.w + if parens { 2.0 * pw } else { 0.0 } + 2.0;
                    ax += self.paint_text("|", ax, y, size, self.pal.op, false, false);
                    let sy = y + size * 0.25;
                    let ss = size * 0.68;
                    ax += self.paint_text(&var.to_source(), ax, sy, ss, self.pal.var, true, false);
                    ax += self.paint_text("=", ax, sy, ss, self.pal.op, false, false);
                    path.push(3);
                    self.paint_node(a, path, ax, sy, ss, None);
                    path.pop();
                }
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::Program(lines) => {
                let (_, rh, content_h, line_gap) = self.prog_metrics(lines, size);
                let axis = size * 0.3;
                let pad_v = 2.0;
                let asc = content_h / 2.0 + axis + pad_v;
                let content_top = y - asc + pad_v;
                let content_bot = content_top + content_h;
                let bar_x = x + 3.0;
                self.painter.line_segment(
                    [pos2(bar_x, content_top - pad_v + 1.0), pos2(bar_x, content_bot + pad_v - 1.0)],
                    Stroke::new(1.5, self.pal.op),
                );
                let left_pad = (size * 0.55).max(8.0);
                let mut cy = content_top;
                for (i, (line, (l_asc, l_desc))) in lines.iter().zip(rh.iter()).enumerate() {
                    let base = cy + *l_asc;
                    path.push(i);
                    self.paint_node(line, path, x + left_pad, base, size, None);
                    path.pop();
                    cy += *l_asc + *l_desc + line_gap;
                }
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::LocalDef(lhs, rhs) => {
                let gap = 4.0 * size / 16.0;
                path.push(0);
                let sl = self.paint_node(lhs, path, x, y, size, None);
                path.pop();
                let mut cx = x + sl.w + gap;
                cx += self.paint_text("←", cx, y, size, self.pal.op, false, false);
                cx += gap;
                path.push(1);
                self.paint_node(rhs, path, cx, y, size, None);
                path.pop();
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::ProgIf { body, cond } => {
                let gap_kw = 10.0 * size / 16.0;
                let gap = 4.0 * size / 16.0;
                path.push(0);
                let sb = self.paint_node(body, path, x, y, size, None);
                path.pop();
                let mut cx = x + sb.w + gap_kw;
                cx += self.paint_text("if", cx, y, size, self.pal.func, false, false);
                cx += gap;
                path.push(1);
                self.paint_node(cond, path, cx, y, size, None);
                path.pop();
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::ProgOtherwise(body) => {
                let gap_kw = 10.0 * size / 16.0;
                path.push(0);
                let sb = self.paint_node(body, path, x, y, size, None);
                path.pop();
                self.paint_text("otherwise", x + sb.w + gap_kw, y, size, self.pal.func, false, false);
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::ProgFor { var, iter, body } => {
                let gap = 4.0 * size / 16.0;
                let line_gap = (4.0 * size / 16.0).max(3.0);
                let indent = 16.0 * size / 16.0;
                let sfor = self.text_size("for", size, self.pal.func, false);
                let svar = self.measure_node(var, size, None);
                let sin = self.text_size("∈", size, self.pal.op, false);
                let siter = self.measure_node(iter, size, None);
                let hdr_desc = sfor.desc.max(svar.desc).max(sin.desc).max(siter.desc);

                let mut cx = x;
                cx += self.paint_text("for", cx, y, size, self.pal.func, false, false);
                cx += gap;
                path.push(0);
                self.paint_node(var, path, cx, y, size, None);
                path.pop();
                cx += svar.w + gap;
                cx += self.paint_text("∈", cx, y, size, self.pal.op, false, false);
                cx += gap;
                path.push(1);
                self.paint_node(iter, path, cx, y, size, None);
                path.pop();

                let sb = self.measure_node(body, size, None);
                let body_y = y + hdr_desc + line_gap + sb.asc;
                path.push(2);
                self.paint_node(body, path, x + indent, body_y, size, None);
                path.pop();

                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::ProgWhile { cond, body } => {
                let gap = 4.0 * size / 16.0;
                let line_gap = (4.0 * size / 16.0).max(3.0);
                let indent = 16.0 * size / 16.0;
                let swh = self.text_size("while", size, self.pal.func, false);
                let scond = self.measure_node(cond, size, None);
                let hdr_desc = swh.desc.max(scond.desc);

                let mut cx = x;
                cx += self.paint_text("while", cx, y, size, self.pal.func, false, false);
                cx += gap;
                path.push(0);
                self.paint_node(cond, path, cx, y, size, None);
                path.pop();

                let sb = self.measure_node(body, size, None);
                let body_y = y + hdr_desc + line_gap + sb.asc;
                path.push(1);
                self.paint_node(body, path, x + indent, body_y, size, None);
                path.pop();

                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::ProgBreak | EditNode::ProgContinue | EditNode::ProgOnError(..) => {
                if let EditNode::ProgOnError(body, fallback) = node {
                    let mut cx = x + self.paint_text("on error(", x, y, size, self.pal.func, false, false);
                    for (i, node) in [body, fallback].into_iter().enumerate() {
                        if i == 1 {
                            cx += self.paint_text(", ", cx, y, size, self.pal.func, false, false);
                        }
                        path.push(i);
                        cx += self.paint_node(node, path, cx, y, size, None).w;
                        path.pop();
                    }
                    self.paint_text(")", cx, y, size, self.pal.func, false, false);
                } else {
                    let keyword = if matches!(node, EditNode::ProgBreak) { "break" } else { "continue" };
                    self.paint_text(keyword, x, y, size, self.pal.func, false, false);
                }
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
            EditNode::ProgReturn(expr) => {
                let gap = 4.0 * size / 16.0;
                let cx = x + self.paint_text("return", x, y, size, self.pal.func, false, false) + gap;
                path.push(0);
                self.paint_node(expr, path, cx, y, size, None);
                path.pop();
                self.hits.push(HitBox { path: path.clone(), rect, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                self.maybe_record_cursor(path, rect, &[], None);
            }
        }
        sz
    }

    fn measure_stmt(&self, stmt: &EditStmt, shown: Option<&math::Shown>, sym: Option<&math::Expr>, decimals: usize, size: f32) -> BoxSize {
        let gap5 = 5.0 * size / 16.0;
        let ts_res = render::Typesetter { painter: self.painter, pal: self.pal };
        let res_mb = shown.map(|s| {
            let has_explicit_unit = match stmt {
                EditStmt::Eval { unit, .. } => !unit.is_placeholder(),
                EditStmt::Define { eval_unit: Some(u), .. } => !u.is_placeholder(),
                _ => false,
            };
            let s_only = math::Shown {
                value: s.value.clone(),
                unit: if has_explicit_unit { vec![] } else { s.unit.clone() },
            };
            render::result_box(&s_only, decimals)
        });
        let res_sz = res_mb.as_ref().map(|mb| {
            let r = ts_res.measure(mb, size);
            BoxSize { w: r.w, asc: r.asc, desc: r.desc }
        });

        match stmt {
            EditStmt::Bare(e) => self.measure_node(e, size, None),
            EditStmt::SymEval { expr, modifiers } => {
                let lhs = self.measure_node(expr, size, None);
                let label = if modifiers.is_placeholder() && self.state.path != [1] {
                    BoxSize { w: 0.0, asc: 0.0, desc: 0.0 }
                } else {
                    self.measure_node(modifiers, size * 0.8, Some(Tone::Op))
                };
                let arrow = self.text_size("→", size, self.pal.op, false);
                let result = sym.map(|e| ts_res.measure(&render::expr_box(e), size)).unwrap_or_default();
                BoxSize {
                    w: lhs.w + label.w + arrow.w + 3.0 * gap5 + result.w,
                    asc: lhs.asc.max(label.asc).max(arrow.asc).max(result.asc),
                    desc: lhs.desc.max(label.desc).max(arrow.desc).max(result.desc),
                }
            }
            EditStmt::Define { lhs, rhs, eval_unit } => {
                let s0 = self.measure_node(lhs, size, None);
                let s_op = self.text_size(":=", size, self.pal.op, false);
                let s1 = self.measure_node(rhs, size, None);
                let mut w = s0.w + gap5 * 2.0 + s_op.w + s1.w;
                let mut asc = s0.asc.max(s_op.asc).max(s1.asc);
                let mut desc = s0.desc.max(s_op.desc).max(s1.desc);
                if let Some(u) = eval_unit {
                    let s_eq = self.text_size("=", size, self.pal.op, false);
                    w += 14.0 * size / 16.0 + gap5 * 2.0 + s_eq.w;
                    if let Some(rs) = res_sz {
                        w += rs.w + if !u.is_placeholder() || self.state.path == [2] { 4.0 * size / 16.0 } else { 0.0 };
                        asc = asc.max(rs.asc);
                        desc = desc.max(rs.desc);
                    }
                    if !u.is_placeholder() || res_sz.is_none() || self.state.path == [2] {
                        let su = self.measure_node(u, size, if u.is_placeholder() { None } else { Some(Tone::Unit) });
                        w += su.w;
                        asc = asc.max(su.asc);
                        desc = desc.max(su.desc);
                    }
                }
                BoxSize { w, asc, desc }
            }
            EditStmt::Eval { expr, unit } => {
                let s0 = self.measure_node(expr, size, None);
                let s_eq = self.text_size("=", size, self.pal.op, false);
                let mut w = s0.w + gap5 * 2.0 + s_eq.w;
                let mut asc = s0.asc.max(s_eq.asc);
                let mut desc = s0.desc.max(s_eq.desc);
                if let Some(rs) = res_sz {
                    w += rs.w + if !unit.is_placeholder() || self.state.path == [1] { 4.0 * size / 16.0 } else { 0.0 };
                    asc = asc.max(rs.asc);
                    desc = desc.max(rs.desc);
                }
                if !unit.is_placeholder() || res_sz.is_none() || self.state.path == [1] {
                    let su = self.measure_node(unit, size, if unit.is_placeholder() { None } else { Some(Tone::Unit) });
                    w += su.w;
                    asc = asc.max(su.asc);
                    desc = desc.max(su.desc);
                }
                BoxSize { w, asc, desc }
            }
        }
    }

    fn paint_stmt(&mut self, origin: Pos2, shown: Option<&math::Shown>, sym: Option<&math::Expr>, decimals: usize, size: f32) -> BoxSize {
        let total = self.measure_stmt(&self.state.stmt, shown, sym, decimals, size);
        let x = origin.x;
        let y = origin.y + total.asc;
        let gap5 = 5.0 * size / 16.0;
        let ts_res = render::Typesetter { painter: self.painter, pal: self.pal };

        let paint_eval_tail = |this: &mut Self, mut cx: f32, unit_node: &EditNode, unit_idx: usize| {
            cx += gap5;
            cx += this.paint_text("=", cx, y, size, this.pal.op, false, false);
            cx += gap5;
            let has_explicit_unit = !unit_node.is_placeholder();
            let unit_selected = this.show_cursor && this.state.path == [unit_idx];
            if let Some(s) = shown {
                let s_only = math::Shown {
                    value: s.value.clone(),
                    unit: if has_explicit_unit { vec![] } else { s.unit.clone() },
                };
                let mb = render::result_box(&s_only, decimals);
                let rw = ts_res.paint(&mb, cx, y, size);
                if !has_explicit_unit && !unit_selected {
                    // Make the result tail clickable to jump to the unit slot.
                    let rs = ts_res.measure(&mb, size);
                    let r = Rect::from_min_max(pos2(cx, y - rs.asc), pos2(cx + rw, y + rs.desc));
                    this.hits.push(HitBox { path: vec![unit_idx], rect: r, baseline: y, char_xs: vec![], is_atom: false, sub_split: None });
                    return;
                }
                cx += rw + 4.0 * size / 16.0;
            }
            let mut p = vec![unit_idx];
            let tone = if unit_node.is_placeholder() { None } else { Some(Tone::Unit) };
            this.paint_node(unit_node, &mut p, cx, y, size, tone);
        };

        if self.state.select_all && self.show_cursor {
            let r = Rect::from_min_max(pos2(x - 2.0, y - total.asc - 2.0), pos2(x + total.w + 2.0, y + total.desc + 2.0));
            self.painter.rect_filled(r, 3.0, self.th.accent.gamma_multiply(0.30));
        }
        let stmt = self.state.stmt.clone();
        match &stmt {
            EditStmt::Bare(e) => {
                let mut p = vec![0];
                self.paint_node(e, &mut p, x, y, size, None);
            }
            EditStmt::SymEval { expr, modifiers } => {
                let lhs = self.paint_node(expr, &mut vec![0], x, y, size, None);
                let mut cx = x + lhs.w + gap5;
                if !modifiers.is_placeholder() || self.state.path == [1] {
                    cx += self.paint_node(modifiers, &mut vec![1], cx, y, size * 0.8, Some(Tone::Op)).w;
                }
                cx += gap5;
                cx += self.paint_text("→", cx, y, size, self.pal.op, false, false) + gap5;
                if let Some(result) = sym {
                    let typesetter = render::Typesetter { painter: self.painter, pal: self.pal };
                    typesetter.paint(&render::expr_box(result), cx, y, size);
                }
            }
            EditStmt::Define { lhs, rhs, eval_unit } => {
                let mut p0 = vec![0];
                let s0 = self.paint_node(lhs, &mut p0, x, y, size, None);
                let mut cx = x + s0.w + gap5;
                cx += self.paint_text(":=", cx, y, size, self.pal.op, false, false);
                cx += gap5;
                let mut p1 = vec![1];
                let s1 = self.paint_node(rhs, &mut p1, cx, y, size, None);
                cx += s1.w;
                if let Some(u) = eval_unit {
                    cx += 14.0 * size / 16.0;
                    paint_eval_tail(self, cx, u, 2);
                }
            }
            EditStmt::Eval { expr, unit } => {
                let mut p0 = vec![0];
                let s0 = self.paint_node(expr, &mut p0, x, y, size, None);
                paint_eval_tail(self, x + s0.w, unit, 1);
            }
        }

        if let Some(cd) = &self.cursor_draw {
            if let Some((hr, col)) = cd.highlight {
                self.painter.rect_filled(hr, 2.0, col);
            }
            let st = Stroke::new(1.8, CURSOR_BLUE);
            let uy = cd.underline_rect.max.y + 1.5;
            self.painter.line_segment([pos2(cd.underline_rect.min.x, uy), pos2(cd.underline_rect.max.x, uy)], st);
            self.painter.line_segment([pos2(cd.bar_x, cd.bar_top), pos2(cd.bar_x, uy)], st);
        }

        total
    }
}

/// Layout and paint the structured formula editor at `origin` (top-left), including the blue L-cursor.
#[allow(clippy::too_many_arguments)]
pub fn layout_and_paint(
    painter: &egui::Painter,
    origin: Pos2,
    state: &EditState,
    shown: Option<&math::Shown>,
    sym: Option<&math::Expr>,
    error: Option<&str>,
    decimals: usize,
    size: f32,
    pal: &Palette,
    th: &Theme,
    show_cursor: bool,
) -> EditorLayout {
    let mut ts = EdTypesetter {
        painter,
        pal,
        th,
        state,
        show_cursor,
        hits: vec![],
        cursor_draw: None,
    };
    let sz = ts.paint_stmt(origin, shown, sym, decimals, size);
    let mut total_h = sz.asc + sz.desc;
    let mut total_w = sz.w.max(20.0);

    if let Some(err) = error {
        let uy = origin.y + total_h + 3.0;
        painter.line_segment([pos2(origin.x, uy), pos2(origin.x + total_w, uy)], Stroke::new(1.5, th.error));
        let g = painter.layout_no_wrap(err.to_string(), FontId::proportional(11.5), th.error);
        total_w = total_w.max(g.size().x);
        total_h += 6.0 + g.size().y;
        painter.galley(pos2(origin.x, uy + 3.0), g, th.error);
    }

    EditorLayout {
        total_size: vec2(total_w, total_h),
        asc: sz.asc,
        desc: sz.desc,
        hits: ts.hits,
    }
}

/// Hit-test a pointer position against a painted `EditorLayout`, returning `(NodePath, Side, char_pos)`.
pub fn hit_test(layout: &EditorLayout, pos: Pos2) -> Option<(NodePath, Side, usize)> {
    if layout.hits.is_empty() {
        return None;
    }
    // Prefer the deepest/smallest HitBox containing `pos` (expanded slightly for easy clicking).
    let mut best: Option<&HitBox> = None;
    let mut best_area = f32::INFINITY;
    for hb in &layout.hits {
        if hb.rect.expand(3.0).contains(pos) {
            let area = hb.rect.width().max(1.0) * hb.rect.height().max(1.0);
            if area <= best_area {
                best_area = area;
                best = Some(hb);
            }
        }
    }
    // Fallback to nearest HitBox by distance.
    let hit = best.or_else(|| {
        layout.hits.iter().min_by(|a, b| {
            let da = a.rect.distance_sq_to_pos(pos);
            let db = b.rect.distance_sq_to_pos(pos);
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })
    })?;

    if hit.is_atom && !hit.char_xs.is_empty() {
        let mut best_i = 0usize;
        let mut best_d = f32::INFINITY;
        for (i, &cx) in hit.char_xs.iter().enumerate() {
            let d = (pos.x - cx).abs();
            if d < best_d {
                best_d = d;
                best_i = i;
            }
        }
        let side = if best_i == 0 { Side::Left } else { Side::Right };
        Some((hit.path.clone(), side, best_i))
    } else {
        let side = if pos.x < hit.rect.center().x { Side::Left } else { Side::Right };
        Some((hit.path.clone(), side, 0))
    }
}

// ---------------------------------------------------------------- unit tests

#[cfg(test)]
mod tests {
    use super::*;

    fn type_str(ed: &mut EditState, s: &str) {
        for ch in s.chars() {
            ed.handle_text(&ch.to_string());
        }
    }

    #[test]
    fn loop_control_and_xor_from_source_and_palette() {
        let src = "prog(for(i, 0 .. 2, prog(if(i == 1, continue); break)); on_error(unknown, 1 ⊕ 0))";
        assert_eq!(EditState::from_source(src).to_source(), src);
        for keyword in ["break", "continue"] {
            let mut editor = EditState::new();
            assert_eq!(editor.insert_snippet(keyword), EditorEvent::Changed);
            assert_eq!(editor.to_source(), format!("prog({keyword})"));
        }
        let mut editor = EditState::new();
        editor.insert_snippet("on_error(‸, ▪)");
        type_str(&mut editor, "2");
        editor.handle_key(Key::Tab, Modifiers::NONE);
        type_str(&mut editor, "3");
        assert_eq!(editor.to_source(), "prog(on_error(2, 3))");

        let mut editor = EditState::new();
        type_str(&mut editor, "1");
        assert_eq!(editor.insert_snippet("⊕"), EditorEvent::Changed);
        type_str(&mut editor, "0");
        assert_eq!(editor.to_source(), "1 ⊕ 0");
    }

    #[test]
    fn test_selection_copy_cut_paste() {
        let mut ed = EditState::new();
        type_str(&mut ed, "abc");
        let sh = Modifiers { shift: true, ..Default::default() };
        ed.handle_key(Key::ArrowLeft, sh);
        ed.handle_key(Key::ArrowLeft, sh);
        assert_eq!(ed.selected_text(), "bc");
        // typing over selection replaces it
        ed.handle_text("x");
        assert_eq!(ed.to_source(), "ax");
        // select all + copy text
        ed.handle_key(Key::A, Modifiers::CTRL);
        assert_eq!(ed.selected_text(), "ax");
        // paste structured text over everything
        ed.paste_text("x^2 + 1");
        assert_eq!(ed.to_source(), EditState::from_source("x^2 + 1").to_source());
        // cut whole selection
        ed.handle_key(Key::A, Modifiers::CTRL);
        assert_eq!(ed.delete_selection(), EditorEvent::Changed);
        assert!(ed.is_empty());
    }

    #[test]
    fn test_shift_arrow_expands_to_node() {
        let mut ed = EditState::from_source("a + b");
        let sh = Modifiers { shift: true, ..Default::default() };
        // atom "b": select whole atom, then expand to parent node
        ed.set_cursor_at_node(vec![0, 1], Side::Right);
        ed.handle_key(Key::ArrowLeft, sh);
        assert_eq!(ed.selected_text(), "b");
        ed.handle_key(Key::ArrowLeft, sh);
        assert_eq!(EditState::from_source(&ed.selected_text()).to_source(), EditState::from_source("a + b").to_source());
    }
    #[test]
    fn test_define_x_colon_5() {
        let mut ed = EditState::new();
        type_str(&mut ed, "x:5");
        assert_eq!(ed.to_source(), "x := 5");
        assert_eq!(
            ed.stmt,
            EditStmt::Define {
                lhs: EditNode::Atom("x".into()),
                rhs: EditNode::Atom("5".into()),
                eval_unit: None,
            }
        );
    }

    #[test]
    fn test_frac_a_over_b() {
        let mut ed = EditState::new();
        type_str(&mut ed, "a/b");
        assert_eq!(ed.stmt, EditStmt::Bare(EditNode::Frac(Box::new(EditNode::Atom("a".into())), Box::new(EditNode::Atom("b".into())))));
        assert_eq!(ed.to_source(), "a / b");
    }

    #[test]
    fn test_space_expand_then_slash_2() {
        let mut ed = EditState::new();
        type_str(&mut ed, "a+b");
        let ev = ed.handle_key(Key::Space, Modifiers::NONE);
        assert_eq!(ev, EditorEvent::None);
        assert_eq!(ed.path, vec![0]);
        type_str(&mut ed, "/2");
        assert_eq!(ed.to_source(), "(a + b) / 2");
        assert!(matches!(ed.stmt, EditStmt::Bare(EditNode::Frac(..))));
    }

    #[test]
    fn test_space_on_bare_atom_converts_to_text() {
        let mut ed = EditState::new();
        type_str(&mut ed, "hello");
        assert_eq!(ed.handle_key(Key::Space, Modifiers::NONE), EditorEvent::ConvertToText);

        let ed_empty = &mut EditState::new();
        assert_eq!(ed_empty.handle_key(Key::Space, Modifiers::NONE), EditorEvent::ConvertToText);
    }

    #[test]
    fn test_pow_sqrt_nthroot_and_greek() {
        let mut ed = EditState::new();
        type_str(&mut ed, "x^2");
        assert_eq!(ed.to_source(), "x^2");

        let mut ed2 = EditState::new();
        type_str(&mut ed2, "\\x");
        assert_eq!(ed2.to_source(), "sqrt(x)");

        let mut ed3 = EditState::new();
        type_str(&mut ed3, "8");
        ed3.handle_key(Key::Backslash, Modifiers::CTRL);
        type_str(&mut ed3, "3");
        assert_eq!(ed3.to_source(), "nthroot(3, 8)");

        // Ctrl+G 52-entry Latin <-> Greek toggle & toggle back.
        for (latin, greek) in [('a', 'α'), ('f', 'φ'), ('j', 'ϕ'), ('z', 'ζ'), ('J', 'ϑ'), ('V', 'ς')] {
            let mut g = EditState::new();
            type_str(&mut g, &latin.to_string());
            g.handle_key(Key::G, Modifiers::CTRL);
            assert_eq!(g.to_source(), greek.to_string());
            g.handle_key(Key::G, Modifiers::CTRL);
            assert_eq!(g.to_source(), latin.to_string());
        }
    }

    #[test]
    fn test_matrix_ctrl_m_and_tab_navigation() {
        let mut ed = EditState::new();
        ed.handle_key(Key::M, Modifiers::CTRL);
        assert_eq!(ed.path, vec![0, 0]);
        type_str(&mut ed, "1");
        assert_eq!(ed.handle_key(Key::Tab, Modifiers::NONE), EditorEvent::None);
        assert_eq!(ed.path, vec![0, 1]);
        type_str(&mut ed, "2");
        assert_eq!(ed.handle_key(Key::Tab, Modifiers::NONE), EditorEvent::None);
        assert_eq!(ed.path, vec![0, 2]);
        type_str(&mut ed, "3");
        assert_eq!(ed.handle_key(Key::Tab, Modifiers::NONE), EditorEvent::None);
        assert_eq!(ed.path, vec![0, 3]);
        type_str(&mut ed, "4");
        assert_eq!(ed.to_source(), "[1, 2; 3, 4]");
        assert_eq!(ed.handle_key(Key::Tab, Modifiers::NONE), EditorEvent::TabOut(true));
    }

    #[test]
    fn test_backspace_unwrap_and_insert_toggle() {
        // Insert toggles Side::Left <-> Side::Right.
        let mut ed = EditState::new();
        type_str(&mut ed, "abc");
        assert_eq!(ed.side, Side::Right);
        assert_eq!(ed.char_pos, 3);
        ed.handle_key(Key::Insert, Modifiers::NONE);
        assert_eq!(ed.side, Side::Left);
        assert_eq!(ed.char_pos, 0);
        ed.handle_key(Key::Insert, Modifiers::NONE);
        assert_eq!(ed.side, Side::Right);
        assert_eq!(ed.char_pos, 3);

        // Backspace unwrapping binary op with empty rhs.
        let mut b1 = EditState::new();
        type_str(&mut b1, "a+");
        b1.handle_key(Key::Backspace, Modifiers::NONE);
        assert_eq!(b1.to_source(), "a");

        // Backspace unwrapping Paren when selected via Space or postfix `'`.
        let mut b2 = EditState::new();
        type_str(&mut b2, "'a");
        assert_eq!(b2.to_source(), "(a)");
        b2.handle_key(Key::Space, Modifiers::NONE);
        b2.handle_key(Key::Backspace, Modifiers::NONE);
        assert_eq!(b2.to_source(), "a");

        let mut b3 = EditState::new();
        type_str(&mut b3, "a'");
        assert_eq!(b3.to_source(), "(a)");
        b3.handle_key(Key::Backspace, Modifiers::NONE);
        assert_eq!(b3.to_source(), "a");
    }

    #[test]
    fn test_from_source_to_source_round_trip() {
        let cases = [
            ("E_k := 1/2 * M * v^2", "E_k := 1 / 2 * M * v^2"),
            ("int(f(x), x, 0, π) =", "int(f(x), x, 0, π) ="),
            ("A := [2, 1; 1, 3]", "A := [2, 1; 1, 3]"),
            ("x := 1000 * mm = m", "x := 1000 * mm = m"),
            ("M^T", "M^T"),
            ("cross(a, b)", "cross(a, b)"),
            ("sum(i^2, i, 1, n)", "sum(i^2, i, 1, n)"),
            ("sum(v)", "sum(v)"),
            ("nthroot(3, 27)", "nthroot(3, 27)"),
            ("deriv(x^2, x, 3)", "deriv(x^2, x, 3)"),
        ];
        for (input, canonical) in cases {
            let ast = from_source(input);
            let out = ast.to_source();
            assert_eq!(out, canonical, "input: {input}");
            let reparsed = from_source(&out);
            assert_eq!(reparsed, ast, "round-trip AST mismatch for {input}");
        }
    }

    #[test]
    fn test_prog_add_line_and_subscript_bracket() {
        // `x:1` then `]` adds a program line (`x := prog(1; ▪)`).
        let mut ed = EditState::new();
        type_str(&mut ed, "x:1]");
        assert_eq!(ed.to_source(), "x := prog(1; ▪)");
        assert_eq!(ed.path, vec![1, 1]);

        // Typing `2` fills the new line and parses with `math::parse_stmt`.
        type_str(&mut ed, "2");
        assert_eq!(ed.to_source(), "x := prog(1; 2)");
        assert!(math::parse_stmt(&ed.to_source()).is_ok());

        // `]` inside Subscript steps out instead of wrapping in Program.
        let mut sub = EditState::new();
        type_str(&mut sub, "v[i]");
        assert_eq!(sub.to_source(), "v[i]");
        assert_eq!(sub.path, vec![0]);

        // `]` inside Matrix steps out instead of wrapping in Program.
        let mut mat = EditState::new();
        mat.handle_key(Key::M, Modifiers::CTRL);
        type_str(&mut mat, "1]");
        assert_eq!(mat.path, vec![0]);
        assert!(matches!(mat.stmt, EditStmt::Bare(EditNode::Matrix { .. })));
    }

    #[test]
    fn test_prog_hotkeys_and_math_parse() {
        let ctrl_shift = Modifiers { ctrl: true, shift: true, ..Modifiers::NONE };

        // `{` -> LocalDef `<-`
        let mut ed_def = EditState::new();
        type_str(&mut ed_def, "a{5");
        assert_eq!(ed_def.to_source(), "prog(a <- 5)");
        assert!(math::parse_stmt(&ed_def.to_source()).is_ok());

        // `}` -> ProgIf, `]` -> add line, `Ctrl+Shift+]` -> ProgOtherwise
        let mut ed_if = EditState::new();
        type_str(&mut ed_if, "f(x):10}x<1]");
        ed_if.handle_key(Key::CloseBracket, ctrl_shift);
        type_str(&mut ed_if, "0");
        assert_eq!(ed_if.to_source(), "f(x) := prog(if(x < 1, 10); otherwise(0))");
        assert!(math::parse_stmt(&ed_if.to_source()).is_ok());

        // `Ctrl+Shift+'` -> ProgFor
        let mut ed_for = EditState::new();
        ed_for.handle_key(Key::Quote, ctrl_shift);
        type_str(&mut ed_for, "i");
        ed_for.handle_key(Key::Tab, Modifiers::NONE);
        type_str(&mut ed_for, "1;5");
        ed_for.handle_key(Key::Tab, Modifiers::NONE);
        type_str(&mut ed_for, "i^2");
        assert_eq!(ed_for.to_source(), "prog(for(i, 1 .. 5, i^2))");
        assert!(math::parse_stmt(&ed_for.to_source()).is_ok());

        // `Ctrl+]` -> ProgWhile
        let mut ed_while = EditState::new();
        ed_while.handle_key(Key::CloseBracket, Modifiers::CTRL);
        type_str(&mut ed_while, "k<5");
        ed_while.handle_key(Key::Tab, Modifiers::NONE);
        type_str(&mut ed_while, "k{k+1");
        assert_eq!(ed_while.to_source(), "prog(while(k < 5, k <- k + 1))");
        assert!(math::parse_stmt(&ed_while.to_source()).is_ok());

        // `Ctrl+Shift+\` -> ProgReturn
        let mut ed_ret = EditState::new();
        ed_ret.handle_key(Key::Backslash, ctrl_shift);
        type_str(&mut ed_ret, "42");
        assert_eq!(ed_ret.to_source(), "prog(return(42))");
        assert!(math::parse_stmt(&ed_ret.to_source()).is_ok());
    }

    #[test]
    fn test_prog_vertical_nav_and_backspace() {
        let mut ed = EditState::from_source("prog(a <- 1; for(i, 1 .. 3, s <- s + i); return(s))");
        // Put cursor at line 1 `for` var (`[0, 1, 0]`).
        ed.path = vec![0, 1, 0];
        ed.side = Side::Right;
        ed.char_pos = 1;

        // Down inside `for`: header -> body (`[0, 1, 2]`).
        ed.handle_key(Key::ArrowDown, Modifiers::NONE);
        assert_eq!(ed.path, vec![0, 1, 2]);

        // Up inside `for`: body -> header (`[0, 1, 0]`).
        ed.handle_key(Key::ArrowUp, Modifiers::NONE);
        assert_eq!(ed.path, vec![0, 1, 0]);

        // Down twice: header -> body -> line 2 (`return(s)`).
        ed.handle_key(Key::ArrowDown, Modifiers::NONE);
        ed.handle_key(Key::ArrowDown, Modifiers::NONE);
        assert_eq!(ed.path, vec![0, 2]);

        // Up from line 2 into `for` lands on `for` body (`[0, 1, 2]`).
        ed.handle_key(Key::ArrowUp, Modifiers::NONE);
        assert_eq!(ed.path, vec![0, 1, 2]);

        // Up from `for` header moves to line 0 (`[0, 0]`).
        ed.handle_key(Key::ArrowUp, Modifiers::NONE);
        assert_eq!(ed.path, vec![0, 1, 0]);
        ed.handle_key(Key::ArrowUp, Modifiers::NONE);
        assert_eq!(ed.path, vec![0, 0]);

        // Adding empty line and pressing Backspace removes it and unwraps single expr.
        let mut ed2 = EditState::new();
        type_str(&mut ed2, "x:1]");
        assert_eq!(ed2.to_source(), "x := prog(1; ▪)");
        ed2.handle_key(Key::Backspace, Modifiers::NONE);
        assert_eq!(ed2.to_source(), "x := 1");
    }

    #[test]
    fn test_if_chain_flattening_and_snippets() {
        let stmt = from_source("h := if(x < 1, 10, if(x < 2, 20, 0))");
        let EditStmt::Define { lhs, rhs, eval_unit } = &stmt else {
            panic!("expected Define");
        };
        assert_eq!(lhs, &EditNode::Atom("h".into()));
        assert!(eval_unit.is_none());
        let EditNode::Program(lines) = rhs else {
            panic!("expected Program, got {rhs:?}");
        };
        assert_eq!(lines.len(), 3);
        assert!(matches!(lines[0], EditNode::ProgIf { .. }));
        assert!(matches!(lines[1], EditNode::ProgIf { .. }));
        assert!(matches!(lines[2], EditNode::ProgOtherwise(_)));

        let src = stmt.to_source();
        assert_eq!(src, "h := prog(if(x < 1, 10); if(x < 2, 20); otherwise(0))");
        assert_eq!(from_source(&src), stmt);
        assert!(math::parse_stmt(&src).is_ok());

        // Also check `ast_from_expr` on `math::parse_expr`.
        let parsed = math::parse_expr("if(x < 1, 10, if(x < 2, 20, 0))").unwrap();
        assert_eq!(ast_from_expr(&parsed), *rhs);

        // Palette snippets produce valid Program nodes.
        for snip in [
            "prog(if(‸, a); otherwise(b))",
            "prog(‸)",
            "x <- ‸",
            "if(‸, a)",
            "otherwise(‸)",
            "for(i, 1..n, ‸)",
            "while(‸, a)",
            "return(‸)",
        ] {
            let mut s = EditState::new();
            assert_eq!(s.insert_snippet(snip), EditorEvent::Changed, "snippet: {snip}");
            assert!(matches!(s.stmt, EditStmt::Bare(EditNode::Program(_))), "snippet {snip} -> {:?}", s.stmt);
        }
    }

    #[test]
    fn test_prog_local_index_def_and_fallback_ast() {
        let src = "Z_mat := prog(for(i, 0 .. 10, for(j, 0 .. 10, prog(x <- -2 + 0.4 * i; y <- -2 + 0.4 * j; Z[i, j] <- z_surf(x, y)))); return(Z))";
        let ed = EditState::from_source(src);
        let EditStmt::Define { lhs, rhs, .. } = &ed.stmt else {
            panic!("expected Define");
        };
        assert_eq!(lhs, &EditNode::Atom("Z_mat".into()));
        assert!(matches!(rhs, EditNode::Program(_)), "expected Program AST, got {rhs:?}");
        let round = ed.to_source();
        assert!(math::parse_stmt(&round).is_ok(), "roundtrip failed: {round}");
    }
}
    #[test]
    fn string_arguments_edit_as_literals_and_keep_quoted_text() {
        let src = r#"s := concat("a.b_c", " \"д\"")"#;
        assert_eq!(EditState::from_source(src).to_source(), src);
        assert_eq!(EditState::from_source("3e-2i + 1j").to_source(), "3e-2i + 1j");

        let mut editor = EditState::new();
        assert_eq!(editor.handle_text("\""), EditorEvent::ConvertToText);
        editor.handle_text("READCSV(");
        editor.handle_text("\"");
        editor.handle_text("file");
        editor.handle_key(Key::Space, Modifiers::NONE);
        editor.handle_text(" ");
        editor.handle_text("v.1.csv");
        editor.handle_text("\"");
        editor.handle_text(")");
        assert_eq!(editor.to_source(), r#"READCSV("file v.1.csv")"#);
        assert!(math::parse_expr(&editor.to_source()).is_ok());
    }

