use crate::math::{self, Binding, Env, Expr, ProgStmt, SymMod, Value};
use std::collections::{BTreeMap, HashMap};

mod algebra;
mod calculus;
mod egraph;
mod precision;
#[cfg(test)]
mod tests;
mod transforms;

use algebra::{coefficients, collect, expand, factor, fraction, parfrac, solve};
use calculus::{differentiate, integrate, series};

type ResultExpr = Result<Expr, String>;
const LIMIT: usize = 20_000;

fn n(x: i64) -> Expr {
    Expr::Num(x as f64)
}
fn var(x: &str) -> Expr {
    Expr::Var(x.into())
}
fn bin(op: char, a: Expr, b: Expr) -> Expr {
    Expr::Bin(op, Box::new(a), Box::new(b))
}
fn pow(a: Expr, b: Expr) -> Expr {
    Expr::Pow(Box::new(a), Box::new(b))
}
fn call(name: &str, a: Expr) -> Expr {
    Expr::Call(name.into(), vec![a])
}
fn negative(a: Expr) -> Expr {
    Expr::Neg(Box::new(a))
}
fn column(data: Vec<Expr>) -> Expr {
    Expr::Matrix(data.into_iter().map(|x| vec![x]).collect())
}
fn sum(a: Expr, b: Expr) -> Expr {
    bin('+', a, b)
}
fn sub(a: Expr, b: Expr) -> Expr {
    bin('-', a, b)
}
fn mul(a: Expr, b: Expr) -> Expr {
    bin('*', a, b)
}
fn div(a: Expr, b: Expr) -> Expr {
    bin('/', a, b)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Rat(i128, i128);

const ZERO: Rat = Rat(0, 1);
const ONE: Rat = Rat(1, 1);
const MAX_EXACT: i128 = 1_i128 << 53;

fn gcd(mut a: i128, mut b: i128) -> i128 {
    a = a.abs();
    b = b.abs();
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl Rat {
    fn new(a: i128, b: i128) -> Option<Self> {
        if b == 0 {
            return None;
        }
        let g = gcd(a, b) * b.signum();
        let (a, b) = (a / g, b / g);
        (a.abs() <= MAX_EXACT && b <= MAX_EXACT).then_some(Self(a, b))
    }

    fn from(e: &Expr) -> Option<Self> {
        match e {
            Expr::Num(v) if v.fract() == 0.0 && v.abs() <= MAX_EXACT as f64 => {
                Some(Self(*v as i128, 1))
            }
            Expr::Num(v) if v.is_finite() && v.fract() != 0.0 => {
                let text = v.to_string();
                let (whole, digits) = text.split_once('.')?;
                if digits.len() > 15 {
                    return None;
                }
                let denominator = 10_i128.pow(digits.len() as u32);
                let numerator = whole
                    .strip_prefix('-')
                    .unwrap_or(whole)
                    .parse::<i128>()
                    .ok()?
                    * denominator
                    + digits.parse::<i128>().ok()?;
                Self::new(
                    if v.is_sign_negative() {
                        -numerator
                    } else {
                        numerator
                    },
                    denominator,
                )
            }
            Expr::Neg(a) => Self::from(a).map(Self::neg),
            Expr::Paren(a) => Self::from(a),
            Expr::Bin('/', a, b) => Self::from(a)?.div(Self::from(b)?),
            _ => None,
        }
    }

    fn neg(self) -> Self {
        Self(-self.0, self.1)
    }
    fn add(self, b: Self) -> Option<Self> {
        Self::new(self.0 * b.1 + b.0 * self.1, self.1 * b.1)
    }
    fn mul(self, b: Self) -> Option<Self> {
        Self::new(self.0 * b.0, self.1 * b.1)
    }
    fn div(self, b: Self) -> Option<Self> {
        Self::new(self.0 * b.1, self.1 * b.0)
    }

    fn power(self, k: i64) -> Option<Self> {
        if k.unsigned_abs() > 53 {
            return None;
        }
        let mut result = ONE;
        let base = if k < 0 { ONE.div(self)? } else { self };
        for _ in 0..k.unsigned_abs() {
            result = result.mul(base)?;
        }
        Some(result)
    }

    fn expr(self) -> Expr {
        if self.1 == 1 {
            n(self.0 as i64)
        } else {
            div(n(self.0 as i64), n(self.1 as i64))
        }
    }
}

fn integer(e: &Expr) -> Option<i64> {
    let Rat(a, 1) = Rat::from(e)? else {
        return None;
    };
    Some(a as i64)
}

fn zero(e: &Expr) -> bool {
    Rat::from(e) == Some(ZERO)
}
fn one(e: &Expr) -> bool {
    Rat::from(e) == Some(ONE)
}

fn children(e: &Expr) -> Vec<&Expr> {
    match e {
        Expr::Neg(a) | Expr::Fact(a) | Expr::Paren(a) | Expr::Abs(a) => vec![a],
        Expr::Bin(_, a, b) | Expr::ImplMul(a, b) | Expr::Pow(a, b) | Expr::Cmp(_, a, b) => {
            vec![a, b]
        }
        Expr::Call(_, args) => args.iter().collect(),
        Expr::Index(a, args) => std::iter::once(a.as_ref()).chain(args).collect(),
        Expr::Range(a, b, c) => std::iter::once(a.as_ref())
            .chain(b.as_deref())
            .chain(std::iter::once(c.as_ref()))
            .collect(),
        Expr::Matrix(rows) => rows.iter().flatten().collect(),
        _ => vec![],
    }
}

fn node_count(e: &Expr) -> Result<usize, String> {
    let mut seen = 0;
    let mut stack = vec![(e, 0)];
    while let Some((e, depth)) = stack.pop() {
        seen += 1;
        if seen > LIMIT || depth > 192 {
            return Err("symbolic expression exceeds its size limit".into());
        }
        if let Expr::Matrix(rows) = e
            && (rows.is_empty()
                || rows[0].is_empty()
                || rows.iter().any(|r| r.len() != rows[0].len()))
        {
            return Err("expected a nonempty rectangular symbolic matrix".into());
        }
        stack.extend(children(e).into_iter().map(|c| (c, depth + 1)));
    }
    Ok(seen)
}

fn size(e: &Expr) -> Result<(), String> {
    node_count(e).map(|_| ())
}

fn validate_result(e: &Expr) -> Result<(), String> {
    size(e)?;
    let mut stack = vec![e];
    while let Some(e) = stack.pop() {
        match e {
            Expr::Bin('/', _, b) if zero(b) => {
                return Err("division by zero in symbolic result".into());
            }
            Expr::Call(name, args)
                if matches!(name.as_str(), "ln" | "log") && args.first().is_some_and(zero) =>
            {
                return Err("logarithm of zero in symbolic result".into());
            }
            Expr::Pow(a, k) if integer(k) == Some(-1) && matches!(a.as_ref(), Expr::Matrix(_)) => {
                return Err(
                    "symbolic inversion requires a nonsingular square matrix of size 1 through 6"
                        .into(),
                );
            }
            Expr::Bin(op @ ('+' | '-' | '*'), a, b)
                if matches!((a.as_ref(), b.as_ref()), (Expr::Matrix(_), Expr::Matrix(_))) =>
            {
                return Err(format!("invalid symbolic matrix dimensions for {op}"));
            }
            _ => {}
        }
        stack.extend(children(e));
    }
    Ok(())
}

fn visit(e: Expr, f: &mut impl FnMut(Expr) -> Expr) -> Expr {
    match e {
        Expr::Neg(a) => negative(f(*a)),
        Expr::Fact(a) => Expr::Fact(Box::new(f(*a))),
        Expr::Paren(a) => Expr::Paren(Box::new(f(*a))),
        Expr::Abs(a) => Expr::Abs(Box::new(f(*a))),
        Expr::Bin(op, a, b) => bin(op, f(*a), f(*b)),
        Expr::ImplMul(a, b) => Expr::ImplMul(Box::new(f(*a)), Box::new(f(*b))),
        Expr::Pow(a, b) => pow(f(*a), f(*b)),
        Expr::Cmp(op, a, b) => Expr::Cmp(op, Box::new(f(*a)), Box::new(f(*b))),
        Expr::Call(name, args) => Expr::Call(name, args.into_iter().map(f).collect()),
        Expr::Index(a, args) => Expr::Index(Box::new(f(*a)), args.into_iter().map(f).collect()),
        Expr::Range(a, b, c) => {
            Expr::Range(Box::new(f(*a)), b.map(|x| Box::new(f(*x))), Box::new(f(*c)))
        }
        Expr::Matrix(rows) => Expr::Matrix(
            rows.into_iter()
                .map(|row| row.into_iter().map(&mut *f).collect())
                .collect(),
        ),
        leaf => leaf,
    }
}

fn depends(e: &Expr, x: &str) -> bool {
    matches!(e, Expr::Var(v) if v == x) || children(e).into_iter().any(|e| depends(e, x))
}

pub(crate) fn can_define_symbolically(e: &Expr) -> bool {
    !matches!(e, Expr::Program(_))
        && !matches!(e, Expr::Call(name, _) if matches!(name.as_str(),
            "READWAV" | "READCSV" | "READPRN" | "READFILE" | "READ_IMAGE" | "WRITECSV" | "WRITEPRN" | "APPENDPRN"
            | "Find" | "Minerr" | "Odesolve" | "odesolve" | "Seed" | "rnd"))
        && children(e).into_iter().all(can_define_symbolically)
}

pub(crate) fn exact_definition(e: &Expr, env: &Env) -> Option<Expr> {
    fn exact(e: &Expr) -> bool {
        !matches!(e, Expr::Program(_) | Expr::Range(..) | Expr::Index(..))
            && !matches!(e,Expr::Call(name,_) if !matches!(name.as_str(),
                "sqrt"|"abs"|"sin"|"cos"|"tan"|"cot"|"asin"|"acos"|"atan"|"sinh"|"cosh"|"tanh"|"ln"|"log"|"exp"))
            && children(e).into_iter().all(exact)
    }
    if !exact(e) || size(e).is_err() {
        return None;
    }
    let e = Resolver::new(&Env::standard(), None)
        .resolve(e.clone(), env, &[], 0)
        .ok()?;
    size(&e).ok()?;
    Some(simplify(e))
}

fn replace(e: Expr, bindings: &HashMap<String, Expr>) -> Expr {
    if let Expr::Var(x) = &e {
        return bindings.get(x).cloned().unwrap_or(e);
    }
    visit(e, &mut |a| replace(a, bindings))
}

fn replace_checked(e: Expr, bindings: &HashMap<String, Expr>) -> ResultExpr {
    let counts = bindings
        .iter()
        .map(|(name, e)| Ok((name.as_str(), node_count(e)?)))
        .collect::<Result<HashMap<_, _>, String>>()?;
    let mut budget = LIMIT;
    let mut stack = vec![&e];
    while let Some(expr) = stack.pop() {
        let cost = match expr {
            Expr::Var(name) => counts.get(name.as_str()).copied().unwrap_or(1),
            _ => 1,
        };
        budget = budget
            .checked_sub(cost)
            .ok_or("symbolic substitution exceeds the expression size limit")?;
        stack.extend(children(expr));
    }
    let result = replace(e, bindings);
    size(&result)?;
    Ok(result)
}

fn at(e: Expr, x: &str, value: Expr) -> Expr {
    replace(e, &HashMap::from([(x.into(), value)]))
}

fn value_expr(v: &Value) -> Expr {
    let scalar = |r, i| {
        if i == 0.0 {
            Expr::Num(r)
        } else if r == 0.0 {
            Expr::Imag(i)
        } else {
            sum(Expr::Num(r), Expr::Imag(i))
        }
    };
    match v {
        Value::Num(x, _) => Expr::Num(*x),
        Value::Complex(r, i, _) => scalar(*r, *i),
        Value::Str(s) => Expr::Str(s.clone()),
        Value::StrMat {cols,data,..} => Expr::Matrix(data.chunks(*cols).map(|r|r.iter().map(|s|Expr::Str(s.clone())).collect()).collect()),
        Value::Mat(m) => Expr::Matrix(
            (0..m.rows)
                .map(|r| {
                    (0..m.cols)
                        .map(|c| scalar(m.get(r, c), m.get_imag(r, c)))
                        .collect()
                })
                .collect(),
        ),
    }
}

struct Resolver<'a> {
    standard: &'a Env,
    selected: Option<&'a [String]>,
    remaining: usize,
}

impl<'a> Resolver<'a> {
    fn new(standard: &'a Env, selected: Option<&'a [String]>) -> Self {
        Self {
            standard,
            selected,
            remaining: LIMIT,
        }
    }

    fn resolve(&mut self, e: Expr, env: &Env, blocked: &[String], depth: usize) -> ResultExpr {
        if self.remaining == 0 || depth >= 64 {
            return Err("symbolic definitions exceed their expansion limit".into());
        }
        self.remaining -= 1;
        Ok(match e {
            Expr::Var(ref x)
                if self.selected.is_none_or(|names| names.contains(x))
                    && !blocked.contains(x)
                    && !matches!(x.as_str(), "π" | "pi" | "e") =>
            {
                if let Some(definition) = env.symbolic_defs.get(x) {
                    let cost = node_count(definition)?;
                    if env.vars.contains_key(x) {
                        self.remaining = self
                            .remaining
                            .checked_sub(cost - 1)
                            .ok_or("symbolic definitions exceed their expansion limit")?;
                        return Ok(definition.clone());
                    }
                    let mut blocked = blocked.to_vec();
                    blocked.push(x.clone());
                    self.resolve(definition.clone(), env, &blocked, depth + 1)?
                } else if let Some(Binding::Val(v)) = env.vars.get(x) {
                    if let Value::Mat(m) = v {
                        self.remaining = self
                            .remaining
                            .checked_sub(m.len().saturating_mul(if m.is_complex() { 3 } else { 1 }))
                            .ok_or("symbolic matrix exceeds the expression size limit")?;
                    }
                    let value = value_expr(v);
                    if let Some(Binding::Val(default)) = self.standard.vars.get(x)
                        && value == value_expr(default)
                        && math::dims_eq(&v.dims(), &default.dims())
                    {
                        return Ok(e);
                    }
                    if !math::is_dimless(&v.dims()) {
                        return Ok(math::unit_parts_for(&v.dims())
                            .into_iter()
                            .fold(value, |a, (unit, k)| mul(a, pow(var(&unit), Expr::Num(k)))));
                    }
                    value
                } else {
                    e
                }
            }
            Expr::Call(ref name, ref args)
                if matches!(name.as_str(), "deriv" | "derivn" | "int" | "∫")
                    && matches!(args.get(1), Some(Expr::Var(_))) =>
            {
                let Expr::Call(name, mut args) = e else {
                    unreachable!()
                };
                let mut local = blocked.to_vec();
                if let Expr::Var(x) = &args[1] {
                    local.push(x.clone());
                }
                args[0] = self.resolve(args[0].clone(), env, &local, depth)?;
                for arg in &mut args[2..] {
                    *arg = self.resolve(arg.clone(), env, blocked, depth)?;
                }
                Expr::Call(name, args)
            }
            Expr::Call(ref name, ref args)
                if env
                    .get_func(name)
                    .is_some_and(|f| f.params.len() == args.len()) =>
            {
                let Some(f) = env.get_func(name) else {
                    unreachable!()
                };
                if matches!(f.body, Expr::Program(_)) || name.starts_with('\0') {
                    return Ok(e);
                }
                let values = f
                    .params
                    .iter()
                    .zip(args)
                    .map(|(p, a)| Ok((p.clone(), self.resolve(a.clone(), env, blocked, depth)?)))
                    .collect::<Result<HashMap<_, _>, String>>()?;
                let local = blocked
                    .iter()
                    .chain(f.params.iter())
                    .cloned()
                    .collect::<Vec<_>>();
                let body = self.resolve(f.body.clone(), &f.env, &local, depth + 1)?;
                replace_checked(body, &values)?
            }
            Expr::Pow(base, exponent) if matches!(exponent.as_ref(),Expr::Var(id) if id == "T") => {
                let base = self.resolve(*base, env, blocked, depth)?;
                let exponent = if matches!(base, Expr::Matrix(_)) {
                    *exponent
                } else {
                    self.resolve(*exponent, env, blocked, depth)?
                };
                pow(base, exponent)
            }
            e => recurse_result(e, |a| self.resolve(a, env, blocked, depth))?,
        })
    }
}

fn arithmetic(op: char, a: Expr, b: Expr) -> Expr {
    match op {
        '+' | '-' => simplify_sum(bin(op, a, b)),
        '*' | '/' => simplify_product(bin(op, a, b)),
        _ => bin(op, a, b),
    }
}

fn terms(e: Expr, sign: bool, out: &mut Vec<(bool, Expr)>) {
    match e {
        Expr::Bin('+', a, b) => {
            terms(*a, sign, out);
            terms(*b, sign, out);
        }
        Expr::Bin('-', a, b) => {
            terms(*a, sign, out);
            terms(*b, !sign, out);
        }
        Expr::Neg(a) => terms(*a, !sign, out),
        a => out.push((sign, a)),
    }
}

fn factors(e: Expr, numerator: bool, out: &mut Vec<(bool, Expr)>) {
    match e {
        Expr::Bin('*', a, b) | Expr::ImplMul(a, b) => {
            factors(*a, numerator, out);
            factors(*b, numerator, out);
        }
        Expr::Bin('/', a, b) if !zero(&b) => {
            factors(*a, numerator, out);
            factors(*b, !numerator, out);
        }
        Expr::Neg(a) => {
            out.push((true, n(-1)));
            factors(*a, numerator, out);
        }
        a => out.push((numerator, a)),
    }
}

fn product(list: impl IntoIterator<Item = Expr>) -> Expr {
    list.into_iter().reduce(mul).unwrap_or_else(|| n(1))
}

fn coefficient(e: Expr) -> (Rat, Expr) {
    let mut flat = Vec::new();
    factors(e, true, &mut flat);
    let mut scalar = ONE;
    let mut top = vec![];
    let mut bottom = vec![];
    for (up, item) in flat {
        if let Some(r) = Rat::from(&item)
            && let Some(s) = if up { scalar.mul(r) } else { scalar.div(r) }
        {
            scalar = s;
        } else if up {
            top.push(item);
        } else {
            bottom.push(item);
        }
    }
    let body = if bottom.is_empty() {
        product(top)
    } else {
        div(product(top), product(bottom))
    };
    (scalar, body)
}

fn times_coefficient(c: Rat, body: Expr) -> Expr {
    if one(&body) || c == ZERO {
        return c.expr();
    }
    let (a, denominator) = match body {
        Expr::Bin('/', a, b) => (*a, Some(*b)),
        e => (e, None),
    };
    let top = if c.0.unsigned_abs() == 1 {
        a
    } else if one(&a) {
        n(c.0.abs() as i64)
    } else {
        mul(n(c.0.abs() as i64), a)
    };
    let bottom = match (c.1, denominator) {
        (1, rhs) => rhs,
        (k, None) => Some(n(k as i64)),
        (k, Some(rhs)) => Some(mul(n(k as i64), rhs)),
    };
    let unsigned = if let Some(b) = bottom {
        div(top, b)
    } else {
        top
    };
    if c.0 < 0 {
        negative(unsigned)
    } else {
        unsigned
    }
}

fn degree(e: &Expr) -> i64 {
    match e {
        Expr::Var(v) if !matches!(v.as_str(), "π" | "pi" | "e") => 1,
        Expr::Pow(a, k) => integer(k).unwrap_or(1).saturating_mul(degree(a)),
        Expr::Bin('*', a, b) => degree(a).saturating_add(degree(b)),
        Expr::Bin('/', a, b) => degree(a).saturating_sub(degree(b)),
        Expr::Neg(a) => degree(a),
        _ => 0,
    }
}

fn assemble_sum(mut parts: Vec<(bool, Expr)>) -> Expr {
    if parts.is_empty() {
        return n(0);
    }
    let (sign, first) = parts.remove(0);
    parts.into_iter().fold(
        if sign {
            first
        } else if let Expr::Num(v) = first {
            Expr::Num(-v)
        } else {
            negative(first)
        },
        |a, (sign, b)| bin(if sign { '+' } else { '-' }, a, b),
    )
}

fn simplify_sum(e: Expr) -> Expr {
    let mut flat = vec![];
    terms(e, true, &mut flat);
    let mut grouped: BTreeMap<String, (Rat, Expr)> = BTreeMap::new();
    let mut rest = vec![];
    for (positive, item) in flat {
        let (mut value, body) = coefficient(item);
        if !positive {
            value = value.neg();
        }
        let key = format_expr(&body);
        let entry = grouped.entry(key).or_insert_with(|| (ZERO, body));
        if let Some(c) = entry.0.add(value) {
            entry.0 = c;
        } else {
            rest.push((value, entry.1.clone()));
        }
    }
    // Combine matched squared sine and cosine terms, including a common scalar coefficient.
    let mut identities = Vec::new();
    for (key, (weight, e)) in &grouped {
        if *weight == ZERO {
            continue;
        }
        if let Expr::Pow(base, k) = e
            && integer(k) == Some(2)
            && let Expr::Call(name, args) = base.as_ref()
            && name == "sin"
            && args.len() == 1
        {
            let other = format_expr(&pow(call("cos", args[0].clone()), n(2)));
            if grouped.get(&other).is_some_and(|(c, _)| c == weight) {
                identities.push((key.clone(), other, *weight));
            }
        }
    }
    for (a, b, weight) in identities {
        grouped.remove(&a);
        grouped.remove(&b);
        let entry = grouped.entry("1".into()).or_insert((ZERO, n(1)));
        if let Some(value) = entry.0.add(weight) {
            entry.0 = value;
        } else {
            rest.push((weight, n(1)));
        }
    }
    rest.extend(grouped.into_values().filter(|(r, _)| *r != ZERO));
    rest.sort_by(|(r, a), (s, b)| {
        degree(b)
            .cmp(&degree(a))
            .then_with(|| one(a).cmp(&one(b)))
            .then_with(|| (r.0 < 0).cmp(&(s.0 < 0)))
            .then_with(|| format_expr(a).cmp(&format_expr(b)))
    });
    assemble_sum(
        rest.into_iter()
            .map(|(r, b)| {
                (
                    r.0 >= 0,
                    times_coefficient(if r.0 < 0 { r.neg() } else { r }, b),
                )
            })
            .collect(),
    )
}

fn simplify_product(e: Expr) -> Expr {
    if matches!(&e, Expr::Bin('/', _, b) if zero(b)) {
        return e;
    }
    let mut flat = vec![];
    factors(e, true, &mut flat);
    let mut scalar = ONE;
    let mut powers: BTreeMap<String, (Expr, Expr)> = BTreeMap::new();
    for (up, item) in flat {
        if let Some(r) = Rat::from(&item)
            && let Some(s) = if up { scalar.mul(r) } else { scalar.div(r) }
        {
            scalar = s;
            continue;
        }
        let (base, e) = match item {
            Expr::Pow(base, e) => (*base, *e),
            x => (x, n(1)),
        };
        let e = if up { e } else { simplify_sum(negative(e)) };
        let key = format_expr(&base);
        let entry = powers.entry(key).or_insert_with(|| (base, n(0)));
        entry.1 = simplify_sum(sum(entry.1.clone(), e));
    }
    if scalar == ZERO {
        return n(0);
    }
    let mut top = vec![];
    let mut bottom = vec![];
    let mut powers: Vec<_> = powers.into_values().collect();
    powers.sort_by_key(|(base, _)| match base {
        Expr::Imag(_) => 0,
        Expr::Var(_) => 1,
        _ => 2,
    });
    for (base, exponent) in powers {
        if zero(&exponent) {
            continue;
        }
        match exponent {
            Expr::Num(k) if k < 0.0 => bottom.push(simplify_power(base, Expr::Num(-k))),
            Expr::Neg(k) => bottom.push(simplify_power(base, *k)),
            k => top.push(simplify_power(base, k)),
        }
    }
    let body = if bottom.is_empty() {
        product(top)
    } else {
        div(product(top), product(bottom))
    };
    times_coefficient(scalar, body)
}

fn simplify_power(base: Expr, power: Expr) -> Expr {
    if zero(&power) || one(&base) {
        return n(1);
    }
    if one(&power) {
        return base;
    }
    if let Some(q) = Rat::from(&base)
        && let Some(k) = integer(&power)
        && let Some(r) = q.power(k)
    {
        return r.expr();
    }
    if let Expr::Pow(a, b) = base {
        return simplify_power(*a, simplify_product(mul(*b, power)));
    }
    pow(base, power)
}

fn is_e(e: &Expr) -> bool {
    matches!(e, Expr::Var(x) if x == "e")
}

fn simplify_call(name: &str, args: Vec<Expr>) -> Expr {
    let [a] = args.as_slice() else {
        return Expr::Call(name.into(), args);
    };
    if matches!(name, "sin" | "cos" | "tan") {
        let (scale, part) = coefficient(a.clone());
        if zero(a) || matches!(part, Expr::Var(x) if x == "π" || x == "pi") {
            let r = if zero(a) { ZERO } else { scale };
            if let Some(Rat(k, 1)) = r.mul(Rat(2, 1)) {
                let (s, c) = match k.rem_euclid(4) {
                    0 => (0, 1),
                    1 => (1, 0),
                    2 => (0, -1),
                    _ => (-1, 0),
                };
                return match name {
                    "sin" => n(s),
                    "cos" => n(c),
                    _ if c != 0 => n(0),
                    _ => Expr::Call(name.into(), args),
                };
            }
        }
    }
    if zero(a) {
        match name {
            "exp" | "cosh" => return n(1),
            "sqrt" | "sinh" | "tanh" | "asin" | "atan" | "abs" => return n(0),
            "acos" => return div(var("π"), n(2)),
            _ => {}
        }
    }
    if name == "ln" && (one(a) || is_e(a)) {
        return n(if is_e(a) { 1 } else { 0 });
    }
    if name == "log" && one(a) {
        return n(0);
    }
    if let Expr::Call(inner, params) = a
        && params.len() == 1
        && ((name == "exp" && inner == "ln") || (name == "ln" && inner == "exp"))
    {
        return params[0].clone();
    }
    if name == "sqrt" {
        if let Expr::Pow(base, k) = a
            && integer(k) == Some(2)
        {
            return base.as_ref().clone();
        }
        if let Some(Rat(p, q)) = Rat::from(a) {
            let square = |x: i128| {
                let k = (x as f64).sqrt() as i128;
                (k * k == x).then_some(k)
            };
            if let (Some(u), Some(v)) = (square(p.abs()), square(q)) {
                let root = Rat(u, v).expr();
                return if p < 0 {
                    simplify_product(mul(root, Expr::Imag(1.0)))
                } else {
                    root
                };
            }
        }
    }
    Expr::Call(name.into(), args)
}

fn simplify(e: Expr) -> Expr {
    match visit(e, &mut simplify) {
        Expr::Paren(a) => *a,
        Expr::Neg(a) => {
            if let Expr::Matrix(rows) = *a {
                Expr::Matrix(
                    rows.into_iter()
                        .map(|r| r.into_iter().map(|e| simplify(negative(e))).collect())
                        .collect(),
                )
            } else {
                simplify_product(mul(n(-1), *a))
            }
        }
        Expr::Bin(op, a, b) => {
            algebra::matrix_binary(op, &a, &b).unwrap_or_else(|| arithmetic(op, *a, *b))
        }
        Expr::ImplMul(a, b) => {
            algebra::matrix_binary('*', &a, &b).unwrap_or_else(|| arithmetic('*', *a, *b))
        }
        Expr::Pow(a, b) => algebra::matrix_power(&a, &b).unwrap_or_else(|| simplify_power(*a, *b)),
        Expr::Abs(a) => {
            if let Expr::Matrix(rows) = a.as_ref()
                && rows.len() <= 6
                && rows.iter().all(|r| r.len() == rows.len())
            {
                algebra::determinant(rows)
            } else if let Some(q) = Rat::from(&a) {
                Rat(q.0.abs(), q.1).expr()
            } else {
                Expr::Abs(a)
            }
        }
        Expr::Call(name, args) => simplify_call(&name, args),
        e => e,
    }
}

fn variable(e: &Expr) -> Result<&str, String> {
    match e {
        Expr::Var(x) => Ok(x),
        Expr::Paren(a) => variable(a),
        _ => Err("expected a symbolic variable name".into()),
    }
}

fn order(e: &Expr, min: i64, max: i64) -> Result<i64, String> {
    integer(&simplify(e.clone()))
        .filter(|x| (min..=max).contains(x))
        .ok_or_else(|| format!("expected an integer between {min} and {max}"))
}

fn calculus(e: Expr) -> ResultExpr {
    let e = recurse_result(e, calculus)?;
    match e {
        Expr::Call(ref name, ref args)
            if matches!(name.as_str(), "deriv" | "derivn") && (2..=3).contains(&args.len()) =>
        {
            let x = variable(&args[1])?;
            let k = match args.get(2) {
                Some(at) if name == "deriv" && variable(at).ok() == Some(x) => 1,
                Some(k) => order(k, 0, 20)?,
                None => 1,
            };
            let mut result = simplify(args[0].clone());
            for _ in 0..k {
                result = simplify(differentiate(&result, x)?);
                size(&result)?;
            }
            Ok(result)
        }
        Expr::Call(ref name, ref args)
            if matches!(name.as_str(), "int" | "∫") && matches!(args.len(), 2 | 4) =>
        {
            let x = variable(&args[1])?;
            let f = integrate(&simplify(args[0].clone()), x)?;
            Ok(if args.len() == 4 {
                simplify(sub(
                    at(f.clone(), x, args[3].clone()),
                    at(f, x, args[2].clone()),
                ))
            } else {
                f
            })
        }
        _ => Ok(e),
    }
}

fn recurse_result(e: Expr, mut f: impl FnMut(Expr) -> ResultExpr) -> ResultExpr {
    let mut error = None;
    let result = visit(e, &mut |e| {
        if error.is_some() {
            return e;
        }
        match f(e) {
            Ok(e) => e,
            Err(err) => {
                error = Some(err);
                n(0)
            }
        }
    });
    if let Some(err) = error {
        Err(err)
    } else {
        Ok(result)
    }
}

fn float(e: Expr, digits: i64) -> Expr {
    if digits > 15 {
        return precision::float(e, digits as usize);
    }
    let constant = match &e {
        Expr::Num(_) | Expr::Imag(_) => true,
        Expr::Var(name) => matches!(name.as_str(), "pi" | "π" | "e"),
        Expr::Bin(..)
        | Expr::Pow(..)
        | Expr::Paren(_)
        | Expr::Neg(_)
        | Expr::Abs(_)
        | Expr::Fact(_) => children(&e).into_iter().all(float_constant),
        Expr::Call(..) => float_constant(&e),
        _ => false,
    };
    if constant && let Ok(v) = math::eval(&e, &Env::standard()) {
        let round = |x: f64| {
            if x == 0.0 || !x.is_finite() {
                x
            } else {
                format!("{:.*e}", digits as usize - 1, x)
                    .parse::<f64>()
                    .unwrap_or(x)
            }
        };
        return match v {
            Value::Num(r, _) if r.is_finite() => Expr::Num(round(r)),
            Value::Complex(r, i, _) if r.is_finite() && i.is_finite() => {
                value_expr(&Value::Complex(round(r), round(i), math::NODIM))
            }
            _ => e,
        };
    }
    visit(e, &mut |a| float(a, digits))
}

fn float_constant(e: &Expr) -> bool {
    match e {
        Expr::Num(_) | Expr::Imag(_) => true,
        Expr::Var(v) => matches!(v.as_str(), "π" | "pi" | "e"),
        Expr::Call(name, args) => {
            matches!(
                name.as_str(),
                "sqrt"
                    | "abs"
                    | "sin"
                    | "cos"
                    | "tan"
                    | "cot"
                    | "sec"
                    | "csc"
                    | "asin"
                    | "acos"
                    | "atan"
                    | "sinh"
                    | "cosh"
                    | "tanh"
                    | "ln"
                    | "log"
                    | "exp"
                    | "Γ"
                    | "lnΓ"
                    | "erf"
                    | "erfc"
            ) && args.iter().all(float_constant)
        }
        Expr::Bin(..)
        | Expr::ImplMul(..)
        | Expr::Pow(..)
        | Expr::Neg(_)
        | Expr::Paren(_)
        | Expr::Abs(_)
        | Expr::Fact(_) => children(e).into_iter().all(float_constant),
        _ => false,
    }
}

pub fn eval_symbolic(expr: &Expr, modifiers: &[SymMod], env: &Env) -> ResultExpr {
    size(expr)?;
    if modifiers.len() > 24 {
        return Err("too many symbolic modifiers".into());
    }
    for a in modifiers.iter().flat_map(|m| &m.args) {
        size(a)?;
    }
    let standard = Env::standard();
    let blocked: Vec<_> = modifiers
        .iter()
        .filter(|m| {
            matches!(
                m.keyword.as_str(),
                "solve"
                    | "collect"
                    | "coeffs"
                    | "parfrac"
                    | "series"
                    | "substitute"
                    | "laplace"
                    | "ztrans"
                    | "invztrans"
                    | "invlaplace"
                    | "fourier"
                    | "invfourier"
            )
        })
        .flat_map(|m| &m.args)
        .filter_map(|a| match a {
            Expr::Var(x) => Some(x.clone()),
            Expr::Cmp("==", a, _) => variable(a).ok().map(str::to_string),
            _ => None,
        })
        .collect();
    let selected = modifiers
        .iter()
        .find(|m| m.keyword == "explicit")
        .map(|m| {
            m.args
                .iter()
                .map(|e| variable(e).map(str::to_string))
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    let expr = Resolver::new(&standard, selected.as_deref().filter(|a| !a.is_empty())).resolve(
        expr.clone(),
        env,
        &blocked,
        0,
    )?;
    size(&expr)?;
    let mut result = calculus(expr)?;
    if modifiers.first().is_none_or(|m| m.keyword != "explicit") {
        result = simplify(result);
    }
    for m in modifiers {
        let args = m.args.as_slice();
        let arg = || {
            args.first()
                .ok_or_else(|| format!("{} requires a variable", m.keyword))
                .and_then(variable)
        };
        result = match m.keyword.as_str() {
            "simplify" if args.is_empty() => {
                let result = egraph::simplify_with_egg(&result).unwrap_or(result);
                algebra::factor_symbolic_sum(simplify(result))
            },
            "expand" if args.is_empty() => expand(result)?,
            "factor" if args.is_empty() => factor(result)?,
            "numer" | "denom" if args.is_empty() => {
                let (a, b) = fraction(simplify(result));
                if m.keyword == "numer" { a } else { b }
            }
            "collect" if args.len() == 1 => collect(result, arg()?)?,
            "coeffs" if args.len() == 1 => column(coefficients(&result, arg()?)?),
            "parfrac" if args.len() == 1 => parfrac(result, arg()?)?,
            "solve" if args.len() == 1 => solve(simplify(result), arg()?)?,
            "explicit" => result,
            "float" if args.len() <= 1 => float(
                result,
                args.first()
                    .map(|a| order(a, 1, 250))
                    .transpose()?
                    .unwrap_or(10),
            ),
            "substitute" if !args.is_empty() => {
                let mut map = HashMap::new();
                for a in args {
                    let Expr::Cmp("==", x, value) = a else {
                        return Err("substitute expects assignments such as x = 2".into());
                    };
                    let replacement = Resolver::new(&standard, None).resolve(
                        value.as_ref().clone(),
                        env,
                        &blocked,
                        0,
                    )?;
                    map.insert(variable(x)?.into(), replacement);
                }
                simplify(replace_checked(result, &map)?)
            }
            "series" if (1..=2).contains(&args.len()) => {
                let (x, a) = if let Expr::Cmp("==", x, a) = &args[0] {
                    (
                        variable(x)?,
                        Resolver::new(&standard, None).resolve(
                            a.as_ref().clone(),
                            env,
                            &blocked,
                            0,
                        )?,
                    )
                } else {
                    (arg()?, n(0))
                };
                if depends(&a, x) {
                    return Err("series center must be independent of its variable".into());
                }
                series(
                    simplify(result),
                    x,
                    a,
                    args.get(1)
                        .map(|n| order(n, 1, 30))
                        .transpose()?
                        .unwrap_or(6) as usize,
                )?
            }
            "laplace" | "ztrans" | "invztrans" | "invlaplace" | "fourier" | "invfourier"
                if (1..=2).contains(&args.len()) =>
            {
                let default = match m.keyword.as_str() {
                    "laplace" => "s",
                    "ztrans" => "z",
                    "invztrans" => "n",
                    "fourier" => "w",
                    _ => "t",
                };
                transforms::apply(
                    &m.keyword,
                    simplify(result),
                    arg()?,
                    args.get(1).map(variable).transpose()?.unwrap_or(default),
                )?
            }
            _ => {
                return Err(format!(
                    "unknown symbolic keyword or invalid arguments: {}",
                    m.keyword
                ));
            }
        };
        size(&result)?;
    }
    let result = if modifiers.is_empty() {
        algebra::factor_symbolic_sum(result)
    } else {
        result
    };
    if modifiers.last().is_none_or(|m| m.keyword != "explicit") {
        validate_result(&result)?;
    }
    Ok(result)
}

pub(crate) fn prepare_xml_expression(e: Expr) -> Expr {
    let e = visit(e, &mut prepare_xml_expression);
    if let Expr::Call(name, args) = &e
        && matches!(name.as_str(), "deriv" | "derivn")
        && (2..=3).contains(&args.len())
        && matches!(args[1], Expr::Var(_))
    {
        let mut args = args.clone();
        if name == "deriv" && args.get(2) == args.get(1) {
            args.pop();
        }
        return Expr::Call("\0symbolic_derivative".into(), args);
    }
    e
}

pub fn format_modifiers(modifiers: &[SymMod]) -> String {
    modifiers
        .iter()
        .map(|m| {
            let mut keyword = m.keyword.clone();
            for arg in &m.args {
                keyword.push_str(", ");
                keyword.push_str(&format_expr(arg));
            }
            keyword
        })
        .collect::<Vec<_>>()
        .join("; ")
}

pub fn format_expr(expr: &Expr) -> String {
    fn format(e: &Expr, outer: u8) -> String {
        let (prec, s) = match e {
            Expr::Num(x) => (
                if *x < 0.0 { 6 } else { 10 },
                if x.is_infinite() {
                    if x.is_sign_negative() {
                        "-∞".into()
                    } else {
                        "∞".into()
                    }
                } else {
                    format!("{x}")
                },
            ),
            Expr::Imag(x) => (if *x < 0.0 { 6 } else { 10 }, format!("{x}i")),
            Expr::Var(x) => (10, x.clone()),
            Expr::Str(s) => (10, math::quote_string(s)),
            Expr::Neg(a) => (6, format!("-{}", format(a, 6))),
            Expr::Bin(op, a, b) => {
                let p = if matches!(op, '+' | '-') { 4 } else { 5 };
                let output = if matches!(op, '+' | '-') {
                    format!("{} {op} {}", format(a, p), format(b, p + 1))
                } else {
                    let outer = if *op == '*' && matches!(b.as_ref(), Expr::Bin('*', ..)) {
                        p
                    } else {
                        p + 1
                    };
                    format!("{}{op}{}", format(a, p), format(b, outer))
                };
                (p, output)
            }
            Expr::ImplMul(a, b) => (5, format!("{}*{}", format(a, 5), format(b, 6))),
            Expr::Pow(a, b) => (7, format!("{}^{}", format(a, 8), format(b, 7))),
            Expr::Paren(a) => (10, format!("({})", format(a, 0))),
            Expr::Fact(a) => (8, format!("{}!", format(a, 8))),
            Expr::Abs(a) => (10, format!("|{}|", format(a, 0))),
            Expr::Cmp(op, a, b) => (2, format!("{} {op} {}", format(a, 3), format(b, 3))),
            Expr::Call(name, args) => (
                10,
                format!(
                    "{name}({})",
                    args.iter().map(format_expr).collect::<Vec<_>>().join(", ")
                ),
            ),
            Expr::Index(a, args) => (
                9,
                format!(
                    "{}[{}]",
                    format(a, 9),
                    args.iter().map(format_expr).collect::<Vec<_>>().join(", ")
                ),
            ),
            Expr::Matrix(rows) => (
                10,
                format!(
                    "[{}]",
                    rows.iter()
                        .map(|r| r.iter().map(format_expr).collect::<Vec<_>>().join(", "))
                        .collect::<Vec<_>>()
                        .join("; ")
                ),
            ),
            Expr::Range(a, b, c) => (
                1,
                format!(
                    "{}{}..{}",
                    format(a, 2),
                    b.as_ref()
                        .map(|b| format!(", {}", format(b, 2)))
                        .unwrap_or_default(),
                    format(c, 2)
                ),
            ),
            Expr::Program(list) => (
                10,
                format!(
                    "prog({})",
                    list.iter().map(program).collect::<Vec<_>>().join("; ")
                ),
            ),
        };
        if prec < outer { format!("({s})") } else { s }
    }
    fn program(p: &ProgStmt) -> String {
        match p {
            ProgStmt::LocalDestructure(names, e) => format!("[{}] <- {}", names.join("; "), format_expr(e)),
            ProgStmt::LocalDef(x, e) => format!("{x} <- {}", format_expr(e)),
            ProgStmt::LocalIndexDef(x, a, e) => format!(
                "{x}[{}] <- {}",
                a.iter().map(format_expr).collect::<Vec<_>>().join(", "),
                format_expr(e)
            ),
            ProgStmt::If(e, b) => format!("if({}, {})", format_expr(e), program(b)),
            ProgStmt::Otherwise(b) => format!("otherwise({})", program(b)),
            ProgStmt::For(x, e, b) => format!("for({x}, {}, {})", format_expr(e), program(b)),
            ProgStmt::While(e, b) => format!("while({}, {})", format_expr(e), program(b)),
            ProgStmt::Return(e) => format!("return({})", format_expr(e)),
            ProgStmt::Break => "break".into(),
            ProgStmt::Continue => "continue".into(),
            ProgStmt::OnError(a, b) => format!("on_error({}, {})", program(a), program(b)),
            ProgStmt::Expr(e) => format_expr(e),
        }
    }
    format(expr, 0)
}

// Decimal integer leaves preserve every factorial digit without f64 rounding.
fn big_integer(value: dashu::integer::IBig) -> Expr {
    let text = value.to_string();
    if let Ok(k) = text.parse::<i64>()
        && k.unsigned_abs() <= (1u64 << 53)
    {
        n(k)
    } else {
        var(&text)
    }
}
