use super::*;

const DEGREE: usize = 128;

fn checked_degree(n: usize) -> Result<(), String> {
    if n > DEGREE {
        Err(format!("polynomial degree exceeds {DEGREE}"))
    } else {
        Ok(())
    }
}

fn trim(mut p: Vec<Expr>) -> Vec<Expr> {
    while p.len() > 1 && p.last().is_some_and(zero) {
        p.pop();
    }
    p
}

fn poly_sum(a: Vec<Expr>, b: Vec<Expr>, sign: char) -> Vec<Expr> {
    let len = a.len().max(b.len());
    trim(
        (0..len)
            .map(|i| {
                arithmetic(
                    sign,
                    a.get(i).cloned().unwrap_or_else(|| n(0)),
                    b.get(i).cloned().unwrap_or_else(|| n(0)),
                )
            })
            .collect(),
    )
}

fn poly_product(a: &[Expr], b: &[Expr]) -> Result<Vec<Expr>, String> {
    let len = a.len() + b.len() - 1;
    checked_degree(len - 1)?;
    let mut result = vec![n(0); len];
    for (i, u) in a.iter().enumerate().filter(|(_, a)| !zero(a)) {
        for (j, v) in b.iter().enumerate().filter(|(_, b)| !zero(b)) {
            result[i + j] = arithmetic(
                '+',
                result[i + j].clone(),
                arithmetic('*', u.clone(), v.clone()),
            );
            size(&result[i + j])?;
        }
    }
    Ok(trim(result))
}

pub(super) fn coefficients(e: &Expr, x: &str) -> Result<Vec<Expr>, String> {
    if !depends(e, x) {
        return Ok(vec![simplify(e.clone())]);
    }
    let recurse = |e| coefficients(e, x);
    match e {
        Expr::Var(_) => Ok(vec![n(0), n(1)]),
        Expr::Paren(a) => recurse(a),
        Expr::Neg(a) => Ok(recurse(a)?
            .into_iter()
            .map(|e| simplify(negative(e)))
            .collect()),
        Expr::Bin(op @ ('+' | '-'), a, b) => Ok(poly_sum(recurse(a)?, recurse(b)?, *op)),
        Expr::Bin('*', a, b) | Expr::ImplMul(a, b) => poly_product(&recurse(a)?, &recurse(b)?),
        Expr::Bin('/', a, b) if !depends(b, x) && !zero(b) => Ok(recurse(a)?
            .into_iter()
            .map(|e| arithmetic('/', e, b.as_ref().clone()))
            .collect()),
        Expr::Pow(a, k) if integer(k).is_some_and(|k| (0..=DEGREE as i64).contains(&k)) => {
            let mut k = integer(k).unwrap() as usize;
            let mut value = vec![n(1)];
            let mut base = recurse(a)?;
            while k > 0 {
                if k % 2 == 1 {
                    value = poly_product(&value, &base)?;
                }
                k /= 2;
                if k > 0 {
                    base = poly_product(&base, &base)?;
                }
            }
            Ok(value)
        }
        _ => Err(format!("expression is not a polynomial in {x}")),
    }
}

fn polynomial(p: &[Expr], x: Expr) -> Expr {
    let mut parts = Vec::new();
    for (k, c) in p.iter().enumerate().rev() {
        if zero(c) {
            continue;
        }
        let (q, body) = coefficient(c.clone());
        let power = simplify_power(x.clone(), n(k as i64));
        let body = if one(&body) {
            power
        } else if one(&power) {
            body
        } else {
            mul(body, power)
        };
        parts.push((
            q.0 >= 0,
            times_coefficient(if q.0 >= 0 { q } else { q.neg() }, body),
        ));
    }
    assemble_sum(parts)
}

pub(super) fn collect(e: Expr, x: &str) -> ResultExpr {
    Ok(polynomial(&coefficients(&e, x)?, var(x)))
}

pub(super) fn expand(e: Expr) -> ResultExpr {
    fn distribution(a: Expr, b: Expr) -> ResultExpr {
        let (mut aa, mut bb) = (vec![], vec![]);
        terms(a, true, &mut aa);
        terms(b, true, &mut bb);
        if aa.len().saturating_mul(bb.len()) > 1024 {
            return Err("symbolic expansion has too many terms".into());
        }
        let mut list = Vec::new();
        for (sa, a) in &aa {
            for (sb, b) in &bb {
                list.push((sa == sb, arithmetic('*', a.clone(), b.clone())));
            }
        }
        let result = arithmetic('+', assemble_sum(list), n(0));
        size(&result)?;
        Ok(result)
    }
    let e = recurse_result(e, expand)?;
    match e {
        Expr::Bin('*', a, b) | Expr::ImplMul(a, b) => distribution(*a, *b),
        Expr::Neg(a) => distribution(n(-1), *a),
        Expr::Pow(a, k) if integer(&k).is_some_and(|k| (0..=12).contains(&k)) => {
            let exponent = integer(&k).unwrap();
            let mut result = n(1);
            for _ in 0..exponent {
                result = distribution(result, a.as_ref().clone())?;
            }
            Ok(result)
        }
        e => Ok(simplify(e)),
    }
}

pub(super) fn fraction(e: Expr) -> (Expr, Expr) {
    fn normalize(a: Expr, b: Expr) -> (Expr, Expr) {
        let ratio = arithmetic('/', a, b);
        match ratio {
            Expr::Bin('/', a, b) => (*a, *b),
            Expr::Neg(a) if matches!(a.as_ref(), Expr::Bin('/', ..)) => {
                let Expr::Bin('/', a, b) = *a else {
                    unreachable!()
                };
                (simplify(negative(*a)), *b)
            }
            a => (a, n(1)),
        }
    }
    match e {
        Expr::Bin(op @ ('*' | '/'), a, b) => {
            let ((a, b), (mut c, mut d)) = (fraction(*a), fraction(*b));
            if op == '/' {
                std::mem::swap(&mut c, &mut d);
            }
            normalize(arithmetic('*', a, c), arithmetic('*', b, d))
        }
        Expr::Pow(a, k) if integer(&k).is_some_and(|k| k < 0) => {
            (n(1), simplify_power(*a, n(-integer(&k).unwrap())))
        }
        Expr::Neg(a) => {
            let (a, b) = fraction(*a);
            (simplify(negative(a)), b)
        }
        Expr::Bin(op @ ('+' | '-'), a, b) => {
            let ((a, b), (c, d)) = (fraction(*a), fraction(*b));
            if b == d {
                return (arithmetic(op, a, c), b);
            }
            let shared =
                common_factors(&sum(b.clone(), d.clone())).map_or_else(|| n(1), |(a, _)| a);
            let left = arithmetic('/', b.clone(), shared.clone());
            let right = arithmetic('/', d, shared);
            let a = arithmetic(
                op,
                arithmetic('*', a, right.clone()),
                arithmetic('*', c, left),
            );
            let b = arithmetic('*', b, right);
            normalize(a, b)
        }
        e => (e, n(1)),
    }
}

fn common_factors(e: &Expr) -> Option<(Expr, Expr)> {
    let mut list = vec![];
    terms(e.clone(), true, &mut list);
    if list.len() < 2 {
        return None;
    }
    let mut scalar = ZERO;
    let mut common: Option<BTreeMap<String, (Expr, i64)>> = None;
    for (_, term) in list {
        let (value, body) = coefficient(term);
        let denominator = gcd(scalar.1, value.1);
        let lcm = scalar.1 / denominator * value.1;
        scalar = Rat::new(gcd(scalar.0, value.0), lcm)?;
        let mut flat = vec![];
        factors(body, true, &mut flat);
        let mut map = BTreeMap::new();
        for (up, base) in flat {
            if !up || one(&base) {
                continue;
            }
            let (base, k) = if let Expr::Pow(a, b) = base {
                (*a, integer(&b).unwrap_or(0))
            } else {
                (base, 1)
            };
            if k > 0 {
                map.insert(format_expr(&base), (base, k));
            }
        }
        if let Some(total) = &mut common {
            total.retain(|key, (_, k)| {
                if let Some((_, count)) = map.get(key) {
                    *k = (*k).min(*count);
                    true
                } else {
                    false
                }
            });
        } else {
            common = Some(map);
        }
    }
    let common = common?;
    if scalar == ONE && common.is_empty() {
        return None;
    }
    let shared = times_coefficient(
        scalar,
        product(common.into_values().map(|(e, k)| simplify_power(e, n(k)))),
    );
    if zero(&shared) || one(&shared) {
        return None;
    }
    let mut list = vec![];
    terms(e.clone(), true, &mut list);
    let remaining = assemble_sum(
        list.into_iter()
            .map(|(s, e)| (s, arithmetic('/', e, shared.clone())))
            .collect(),
    );
    Some((shared, simplify(remaining)))
}

pub(super) fn factor_symbolic_sum(e: Expr) -> Expr {
    // Collect a common symbolic multiplier when the remaining coefficients are symbolic.
    // Polynomial sums retain their usual expanded form until the factor command.
    if let Some((a, b)) = common_factors(&e)
        && Rat::from(&a).is_none()
    {
        let mut terms_list = vec![];
        terms(b.clone(), true, &mut terms_list);
        if terms_list.iter().all(|(_, term)| Rat::from(term).is_none()) {
            return mul(a, b);
        }
    }
    e
}

fn root_power(e: &Expr, k: i64) -> Option<Expr> {
    if let Expr::Pow(a, b) = e
        && let Some(p) = integer(b)
        && p % k == 0
    {
        return Some(simplify_power(a.as_ref().clone(), n(p / k)));
    }
    if let Some(Rat(a, b)) = Rat::from(e)
        && a >= 0
    {
        let int_root = |z: i128| {
            let r = (z as f64).powf(1.0 / k as f64).round() as i128;
            (r.pow(k as u32) == z).then_some(r)
        };
        return Some(Rat(int_root(a)?, int_root(b)?).expr());
    }
    None
}

fn difference_or_cubes(e: &Expr) -> Option<Expr> {
    let Expr::Bin(op @ ('+' | '-'), a, b) = e else {
        return None;
    };
    if *op == '-'
        && let (Some(a), Some(b)) = (root_power(a, 2), root_power(b, 2))
    {
        return Some(mul(sub(a.clone(), b.clone()), sum(a, b)));
    }
    let (a, b) = (root_power(a, 3)?, root_power(b, 3)?);
    let cross = mul(a.clone(), b.clone());
    let tail = simplify(sum(
        bin(
            if *op == '+' { '-' } else { '+' },
            pow(a.clone(), n(2)),
            cross,
        ),
        pow(b.clone(), n(2)),
    ));
    Some(mul(bin(*op, a, b), tail))
}

fn symbols(e: &Expr, out: &mut BTreeMap<String, usize>) {
    if let Expr::Var(x) = e
        && !matches!(x.as_str(), "e" | "π" | "pi" | "T")
    {
        *out.entry(x.clone()).or_default() += 1;
    }
    for a in children(e) {
        symbols(a, out);
    }
}

pub(super) fn factor(e: Expr) -> ResultExpr {
    if let Some((shared, rest)) = common_factors(&e) {
        return Ok(mul(shared, factor(rest)?));
    }
    if let Some(result) = difference_or_cubes(&e) {
        return Ok(result);
    }
    match e {
        Expr::Bin('/', a, b) => Ok(div(factor(*a)?, factor(*b)?)),
        Expr::Bin('*', a, b) => Ok(mul(factor(*a)?, factor(*b)?)),
        e => {
            let mut variables = BTreeMap::new();
            symbols(&e, &mut variables);
            if variables.len() != 1 {
                return Ok(e);
            }
            let x = variables.into_keys().next().unwrap();
            let Ok(p) = coefficients(&e, &x) else {
                return Ok(e);
            };
            if !(3..=7).contains(&p.len()) {
                return Ok(e);
            }
            let (mut roots, rest) = rational_roots(p);
            if rest.len() == 3
                && let Ok(solution) = quadratic(&rest)
                && solution.iter().all(|r| !has_imaginary(r))
            {
                roots.extend(solution);
                let mut out = roots_to_factors(roots, &x);
                if !one(&rest[2]) {
                    out = mul(rest[2].clone(), out);
                }
                return Ok(out);
            }
            if roots.is_empty() {
                return Ok(e);
            }
            let mut result = roots_to_factors(roots, &x);
            let tail = polynomial(&rest, var(&x));
            if !one(&tail) {
                result = mul(result, tail);
            }
            Ok(result)
        }
    }
}

fn root_order(a: &Expr, b: &Expr) -> std::cmp::Ordering {
    match (Rat::from(a), Rat::from(b)) {
        (Some(a), Some(b)) => (a.0 * b.1).cmp(&(b.0 * a.1)),
        _ => format_expr(a).cmp(&format_expr(b)),
    }
}

fn roots_to_factors(mut roots: Vec<Expr>, x: &str) -> Expr {
    roots.sort_by(|a, b| {
        if let (Some(a), Some(b)) = (Rat::from(a), Rat::from(b)) {
            (a.0 < 0)
                .cmp(&(b.0 < 0))
                .then_with(|| (a.0.abs() * b.1).cmp(&(b.0.abs() * a.1)))
        } else {
            root_order(a, b)
        }
    });
    let groups = roots.chunk_by(|a, b| a == b);
    product(groups.map(|roots| {
        simplify_power(
            arithmetic('-', var(x), roots[0].clone()),
            n(roots.len() as i64),
        )
    }))
}

fn divisors(value: i128) -> Vec<i128> {
    let a = value.abs();
    let mut out = vec![];
    let max = (a as f64).sqrt().floor() as i128;
    for k in 1..=max.min(100_000) {
        if a % k == 0 {
            out.push(k);
            if k != a / k {
                out.push(a / k);
            }
        }
    }
    out
}

fn divide_root(p: &[Expr], root: Expr) -> (Vec<Expr>, Expr) {
    let mut quotient = vec![n(0); p.len() - 1];
    let last = quotient.len() - 1;
    quotient[last] = p[last + 1].clone();
    for i in (0..last).rev() {
        quotient[i] = arithmetic(
            '+',
            p[i + 1].clone(),
            arithmetic('*', root.clone(), quotient[i + 1].clone()),
        );
    }
    let remainder = arithmetic(
        '+',
        p[0].clone(),
        arithmetic('*', root, quotient[0].clone()),
    );
    (quotient, remainder)
}

fn rational_roots(mut p: Vec<Expr>) -> (Vec<Expr>, Vec<Expr>) {
    let mut roots = vec![];
    while p.len() >= 2 {
        if p.len() == 2 {
            if p.iter().all(|e| Rat::from(e).is_some()) {
                roots.push(simplify(div(negative(p[0].clone()), p[1].clone())));
                p = vec![p[1].clone()];
            }
            break;
        }
        let Some(q) = p.iter().map(Rat::from).collect::<Option<Vec<_>>>() else {
            break;
        };
        let common = q.iter().try_fold(1i128, |m, r| {
            (m / gcd(m, r.1))
                .checked_mul(r.1)
                .filter(|k| *k <= MAX_EXACT)
        });
        let Some(common) = common else {
            break;
        };
        let integers: Vec<_> = q.iter().map(|r| r.0 * (common / r.1)).collect();
        let content = integers.iter().fold(0, |g, &x| gcd(g, x)).max(1);
        let mut found = None;
        if zero(&p[0]) {
            found = Some(n(0));
        } else {
            let top = divisors(integers[0] / content);
            let bottom = divisors(integers.last().unwrap() / content);
            let mut tried = std::collections::BTreeSet::new();
            'candidates: for &a in &top {
                for &b in &bottom {
                    for sign in [1, -1] {
                        let Some(r) = Rat::new(sign * a, b) else {
                            continue;
                        };
                        if !tried.insert((r.0, r.1)) {
                            continue;
                        }
                        if tried.len() > 100_000 {
                            break 'candidates;
                        }
                        let value = q
                            .iter()
                            .rev()
                            .try_fold(ZERO, |value, coefficient| value.mul(r)?.add(*coefficient));
                        if value == Some(ZERO) {
                            found = Some(r.expr());
                            break 'candidates;
                        }
                    }
                }
            }
        }
        let Some(root) = found else {
            break;
        };
        let (quotient, _) = divide_root(&p, root.clone());
        roots.push(root);
        p = quotient;
    }
    (roots, p)
}

fn has_imaginary(e: &Expr) -> bool {
    matches!(e, Expr::Imag(_)) || children(e).into_iter().any(has_imaginary)
}

fn quadratic(p: &[Expr]) -> Result<Vec<Expr>, String> {
    let [c, b, a] = p else {
        return Err("expected quadratic coefficients".into());
    };
    let d = simplify(sub(
        pow(b.clone(), n(2)),
        mul(n(4), mul(a.clone(), c.clone())),
    ));
    let denominator = simplify(mul(n(2), a.clone()));
    let mid = simplify(negative(b.clone()));
    if zero(&d) {
        return Ok(vec![simplify(div(mid, denominator))]);
    }
    let root = simplify_call("sqrt", vec![d]);
    Ok(vec![
        simplify(div(sub(mid.clone(), root.clone()), denominator.clone())),
        simplify(div(sum(mid, root), denominator)),
    ])
}

fn linear(p: &[Expr]) -> Option<(Expr, Expr)> {
    if let [b, a] = p
        && !zero(a)
    {
        Some((a.clone(), b.clone()))
    } else {
        None
    }
}

pub(super) fn affine(e: &Expr, x: &str) -> Option<(Expr, Expr)> {
    linear(&coefficients(e, x).ok()?)
}

pub(super) fn solve(e: Expr, x: &str) -> ResultExpr {
    let e = if let Expr::Cmp("==", a, b) = e {
        simplify(sub(*a, *b))
    } else {
        e
    };
    let mut roots = solve_roots(&e, x)?;
    roots.sort_by(root_order);
    roots.dedup();
    Ok(match roots.len() {
        1 => roots.remove(0),
        _ => column(roots),
    })
}

fn solve_roots(e: &Expr, x: &str) -> Result<Vec<Expr>, String> {
    if let Expr::Bin('*', a, b) = e {
        let mut roots = if depends(a, x) {
            solve_roots(a, x)?
        } else {
            vec![]
        };
        if depends(b, x) {
            roots.extend(solve_roots(b, x)?);
        }
        if depends(e, x) {
            return Ok(roots);
        }
    }
    if let Ok(p) = coefficients(e, x) {
        match p.len() {
            1 => {
                return Err(if zero(&p[0]) {
                    "equation holds for every value"
                } else {
                    "equation has no solution"
                }
                .into());
            }
            2 => return Ok(vec![simplify(div(negative(p[0].clone()), p[1].clone()))]),
            3 => return quadratic(&p),
            5 if zero(&p[1]) && zero(&p[3]) => {
                let roots = quadratic(&[p[0].clone(), p[2].clone(), p[4].clone()])?;
                return Ok(roots
                    .into_iter()
                    .flat_map(|x| {
                        let r = simplify_call("sqrt", vec![x]);
                        [simplify(negative(r.clone())), r]
                    })
                    .collect());
            }
            4..=7 => {
                let (mut roots, rest) = rational_roots(p);
                match rest.len() {
                    1 => return Ok(roots),
                    2 => roots.push(simplify(div(negative(rest[0].clone()), rest[1].clone()))),
                    3 => roots.extend(quadratic(&rest)?),
                    _ => return Err("could not solve the remaining polynomial factor".into()),
                }
                return Ok(roots);
            }
            _ => {}
        }
    }
    // Isolate an elementary function or power before applying its inverse.
    let mut list = vec![];
    terms(e.clone(), true, &mut list);
    let (mut dependent, mut constant): (Vec<_>, Vec<_>) =
        list.into_iter().partition(|(_, a)| depends(a, x));
    if dependent.len() != 1 {
        return Err(format!("no symbolic solve rule applies in {x}"));
    }
    let (sign, atom) = dependent.pop().unwrap();
    let mut factors_list = vec![];
    factors(atom, true, &mut factors_list);
    let (mut atoms, scale): (Vec<_>, Vec<_>) =
        factors_list.into_iter().partition(|(_, a)| depends(a, x));
    if atoms.len() != 1 || !atoms[0].0 {
        return Err("could not isolate the elementary expression".into());
    }
    for (s, _) in &mut constant {
        *s = *s == !sign;
    }
    let rhs = assemble_sum(constant);
    let scale = product(
        scale
            .into_iter()
            .map(|(u, e)| if u { e } else { div(n(1), e) }),
    );
    let rhs = simplify(div(rhs, scale));
    let build = |a: &Expr, b: Expr| -> Result<Expr, String> {
        let (s, c) = affine(a, x).ok_or("expected an affine function of the solve variable")?;
        Ok(simplify(div(sub(b, c), s)))
    };
    let (_, atom) = atoms.pop().unwrap();
    match atom {
        Expr::Call(name, args) if args.len() == 1 && name == "exp" => {
            if matches!(Rat::from(&rhs),Some(Rat(a,_)) if a<=0) {
                return Err("exponential equation has no real solution".into());
            }
            Ok(vec![build(&args[0], call("ln", rhs))?])
        }
        Expr::Call(name, args) if args.len() == 1 && name == "ln" => {
            Ok(vec![build(&args[0], call("exp", rhs))?])
        }
        Expr::Call(name, args) if args.len() == 1 && name == "sqrt" => {
            if matches!(Rat::from(&rhs),Some(Rat(a,_)) if a<0) {
                return Err("square-root equation has no real solution".into());
            }
            Ok(vec![build(&args[0], pow(rhs, n(2)))?])
        }
        Expr::Pow(a, b) if !depends(&a, x) && depends(&b, x) => {
            let top = call("ln", rhs);
            Ok(vec![build(
                &b,
                if is_e(&a) {
                    top
                } else {
                    div(top, call("ln", *a))
                },
            )?])
        }
        Expr::Pow(a, b) if integer(&b).is_some_and(|k| k != 0) => {
            let k = integer(&b).unwrap();
            let exponent = Rat::new(1, k.into()).unwrap().expr();
            let root = if k == 2 {
                call("sqrt", rhs)
            } else if k % 2 != 0 && matches!(Rat::from(&rhs),Some(Rat(c,_)) if c<0) {
                negative(pow(simplify(negative(rhs)), exponent))
            } else {
                pow(rhs, exponent)
            };
            let mut roots = vec![build(&a, root.clone())?];
            if k % 2 == 0 {
                roots.push(build(&a, negative(root))?);
            }
            Ok(roots)
        }
        _ => Err("no symbolic rule for this equation".into()),
    }
}

type LinearFactors = (Expr, Vec<(Expr, usize)>);

fn linear_factors(e: Expr, x: &str) -> Result<LinearFactors, String> {
    let mut flat = vec![];
    factors(e.clone(), true, &mut flat);
    let mut scale = n(1);
    let mut roots: Vec<(Expr, usize)> = vec![];
    let mut push = |r: Expr, m: usize| {
        if let Some((_, count)) = roots.iter_mut().find(|(root, _)| *root == r) {
            *count += m;
        } else {
            roots.push((r, m));
        }
    };
    for (up, part) in flat {
        if !depends(&part, x) {
            scale = arithmetic(if up { '*' } else { '/' }, scale, part);
            continue;
        }
        if !up {
            return Err("expected a polynomial denominator".into());
        }
        let (base, m) = if let Expr::Pow(a, b) = part {
            let m = order(&b, 1, 24)? as usize;
            (*a, m)
        } else {
            (part, 1)
        };
        let p = coefficients(&base, x)?;
        if let Some((a, b)) = linear(&p) {
            push(simplify(div(negative(b), a.clone())), m);
            scale = arithmetic('*', scale, simplify_power(a, n(m as i64)));
        } else {
            let (mut found, rest) = rational_roots(p);
            if rest.len() == 3 {
                found.extend(quadratic(&rest)?);
            } else if rest.len() != 1 {
                return Err(
                    "partial fractions require a denominator split into linear factors".into(),
                );
            }
            for r in found {
                push(r, m);
            }
            scale = arithmetic(
                '*',
                scale,
                simplify_power(rest.last().unwrap().clone(), n(m as i64)),
            );
        }
    }
    Ok((scale, roots))
}

pub(super) fn parfrac(e: Expr, x: &str) -> ResultExpr {
    let (a, b) = fraction(simplify(e));
    let top = coefficients(&a, x)?;
    let bottom = coefficients(&b, x)?;
    if top.len() >= bottom.len() {
        return Err("parfrac requires a proper rational fraction".into());
    }
    let (scale, mut roots) = linear_factors(b, x)?;
    roots.sort_by(|(a, _), (b, _)| root_order(b, a));
    let mut parts = vec![];
    let local = "\0shift";
    for (r, m) in &roots {
        let mut denominator = vec![scale.clone()];
        for (other, k) in &roots {
            if other == r {
                continue;
            }
            let factor = arithmetic('-', r.clone(), other.clone());
            for _ in 0..*k {
                denominator = poly_product(&denominator, &[factor.clone(), n(1)])?;
            }
        }
        if zero(&denominator[0]) {
            return Err("partial fraction poles are not distinct".into());
        }
        let numerator = coefficients(
            &simplify(at(a.clone(), x, sum(var(local), r.clone()))),
            local,
        )?;
        let mut series: Vec<Expr> = vec![];
        let pole = arithmetic('-', var(x), r.clone());
        for j in 0..*m {
            let mut c = numerator.get(j).cloned().unwrap_or_else(|| n(0));
            for i in 1..=j.min(denominator.len() - 1) {
                c = arithmetic(
                    '-',
                    c,
                    arithmetic('*', series[j - i].clone(), denominator[i].clone()),
                );
            }
            let c = arithmetic('/', c, denominator[0].clone());
            if !zero(&c) {
                let (q, body) = coefficient(c.clone());
                let d = simplify_power(pole.clone(), n((m - j) as i64));
                let absolute = if q.0 < 0 { q.neg() } else { q };
                parts.push((q.0 >= 0, times_coefficient(absolute, div(body, d))));
            }
            series.push(c);
        }
    }
    Ok(assemble_sum(parts))
}

pub(super) fn matrix_binary(op: char, a: &Expr, b: &Expr) -> Option<Expr> {
    match (a, b) {
        (Expr::Matrix(a), Expr::Matrix(b))
            if matches!(op, '+' | '-') && a.len() == b.len() && a[0].len() == b[0].len() =>
        {
            Some(Expr::Matrix(
                a.iter()
                    .zip(b)
                    .map(|(r, s)| {
                        r.iter()
                            .zip(s)
                            .map(|(a, b)| arithmetic(op, a.clone(), b.clone()))
                            .collect()
                    })
                    .collect(),
            ))
        }
        (Expr::Matrix(a), Expr::Matrix(b))
            if op == '*'
                && a[0].len() == b.len()
                && a.len().saturating_mul(b[0].len()).saturating_mul(b.len()) <= 4096 =>
        {
            Some(Expr::Matrix(
                a.iter()
                    .map(|r| {
                        (0..b[0].len())
                            .map(|j| {
                                let items = r
                                    .iter()
                                    .enumerate()
                                    .map(|(k, a)| {
                                        (true, arithmetic('*', a.clone(), b[k][j].clone()))
                                    })
                                    .collect();
                                simplify_sum(assemble_sum(items))
                            })
                            .collect()
                    })
                    .collect(),
            ))
        }
        (Expr::Matrix(a), b) if !matches!(b, Expr::Matrix(_)) && matches!(op, '*' | '/') => {
            Some(Expr::Matrix(
                a.iter()
                    .map(|r| {
                        r.iter()
                            .map(|a| arithmetic(op, a.clone(), b.clone()))
                            .collect()
                    })
                    .collect(),
            ))
        }
        (a, Expr::Matrix(b)) if !matches!(a, Expr::Matrix(_)) && op == '*' => {
            matrix_binary(op, &Expr::Matrix(b.clone()), a)
        }
        _ => None,
    }
}

// Fraction-free Bareiss elimination, with row pivoting.
pub(super) fn determinant(a: &[Vec<Expr>]) -> Expr {
    let mut a = a.to_vec();
    let len = a.len();
    let mut previous = n(1);
    let mut sign = false;
    for k in 0..len.saturating_sub(1) {
        let Some(p) = (k..len).find(|&i| !zero(&a[i][k])) else {
            return n(0);
        };
        if p != k {
            a.swap(p, k);
            sign = !sign;
        }
        let pivot = a[k][k].clone();
        for i in k + 1..len {
            for j in k + 1..len {
                a[i][j] = simplify(div(
                    sub(
                        mul(pivot.clone(), a[i][j].clone()),
                        mul(a[i][k].clone(), a[k][j].clone()),
                    ),
                    previous.clone(),
                ));
            }
            a[i][k] = n(0);
        }
        previous = pivot;
    }
    let d = a[len - 1][len - 1].clone();
    if sign { simplify(negative(d)) } else { d }
}

pub(super) fn matrix_power(a: &Expr, k: &Expr) -> Option<Expr> {
    let Expr::Matrix(a) = a else {
        return None;
    };
    if matches!(k,Expr::Var(t) if t=="T") {
        return Some(Expr::Matrix(
            (0..a[0].len())
                .map(|i| a.iter().map(|r| r[i].clone()).collect())
                .collect(),
        ));
    }
    if integer(k) == Some(-1) && (1..=6).contains(&a.len()) && a[0].len() == a.len() {
        let len = a.len();
        let mut left = a.clone();
        let mut right: Vec<Vec<Expr>> = (0..len)
            .map(|i| (0..len).map(|j| n(i64::from(i == j))).collect())
            .collect();
        for k in 0..len {
            let p = (k..len).find(|&i| !zero(&left[i][k]))?;
            left.swap(k, p);
            right.swap(k, p);
            let pivot = left[k][k].clone();
            for j in 0..len {
                left[k][j] = arithmetic('/', left[k][j].clone(), pivot.clone());
                right[k][j] = arithmetic('/', right[k][j].clone(), pivot.clone());
            }
            for i in 0..len {
                if i == k {
                    continue;
                }
                let c = left[i][k].clone();
                for j in 0..len {
                    left[i][j] = arithmetic(
                        '-',
                        left[i][j].clone(),
                        arithmetic('*', c.clone(), left[k][j].clone()),
                    );
                    right[i][j] = arithmetic(
                        '-',
                        right[i][j].clone(),
                        arithmetic('*', c.clone(), right[k][j].clone()),
                    );
                }
            }
        }
        return Some(Expr::Matrix(right));
    }
    None
}
