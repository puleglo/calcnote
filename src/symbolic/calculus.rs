use super::algebra::{affine, coefficients};
use super::*;

pub(super) fn differentiate(e: &Expr, x: &str) -> ResultExpr {
    if !depends(e, x) {
        return Ok(n(0));
    }
    let d = |e| differentiate(e, x);
    Ok(match e {
        Expr::Var(_) => n(1),
        Expr::Paren(a) => d(a)?,
        Expr::Neg(a) => negative(d(a)?),
        Expr::Bin(op @ ('+' | '-'), a, b) => bin(*op, d(a)?, d(b)?),
        Expr::Bin('*', a, b) | Expr::ImplMul(a, b) => sum(
            mul(d(a)?, b.as_ref().clone()),
            mul(a.as_ref().clone(), d(b)?),
        ),
        Expr::Bin('/', a, b) => div(
            sub(
                mul(d(a)?, b.as_ref().clone()),
                mul(a.as_ref().clone(), d(b)?),
            ),
            pow(b.as_ref().clone(), n(2)),
        ),
        Expr::Pow(a, b) => {
            let (u, v) = (a.as_ref().clone(), b.as_ref().clone());
            if !depends(b, x) {
                mul(mul(v.clone(), pow(u, sub(v, n(1)))), d(a)?)
            } else if !depends(a, x) {
                mul(mul(e.clone(), call("ln", u)), d(b)?)
            } else {
                mul(
                    e.clone(),
                    sum(mul(d(b)?, call("ln", u.clone())), div(mul(v, d(a)?), u)),
                )
            }
        }
        Expr::Abs(a) => mul(div(a.as_ref().clone(), e.clone()), d(a)?),
        Expr::Matrix(rows) => Expr::Matrix(
            rows.iter()
                .map(|r| r.iter().map(d).collect())
                .collect::<Result<_, _>>()?,
        ),
        Expr::Call(name, args) if args.len() == 1 => {
            let u = args[0].clone();
            let square = || pow(u.clone(), n(2));
            let out = match name.as_str() {
                "sin" => call("cos", u.clone()),
                "cos" => negative(call("sin", u.clone())),
                "tan" => div(n(1), pow(call("cos", u.clone()), n(2))),
                "cot" => negative(div(n(1), pow(call("sin", u.clone()), n(2)))),
                "sec" => mul(call("sec", u.clone()), call("tan", u.clone())),
                "csc" => negative(mul(call("csc", u.clone()), call("cot", u.clone()))),
                "asin" => div(n(1), call("sqrt", sub(n(1), square()))),
                "acos" => negative(div(n(1), call("sqrt", sub(n(1), square())))),
                "atan" => div(n(1), sum(n(1), square())),
                "sinh" => call("cosh", u.clone()),
                "cosh" => call("sinh", u.clone()),
                "tanh" => div(n(1), pow(call("cosh", u.clone()), n(2))),
                "exp" => e.clone(),
                "ln" => div(n(1), u.clone()),
                "log" => div(n(1), mul(u.clone(), call("ln", n(10)))),
                "sqrt" => div(n(1), mul(n(2), e.clone())),
                "abs" => div(u.clone(), e.clone()),
                _ => return Err(format!("no symbolic derivative rule for {name}")),
            };
            mul(out, d(&u)?)
        }
        Expr::Call(name, args) if name == "log" && args.len() == 2 => d(&div(
            call("ln", args[0].clone()),
            call("ln", args[1].clone()),
        ))?,
        _ => return Err("no symbolic derivative rule for this expression".into()),
    })
}

pub(super) fn series(e: Expr, x: &str, center: Expr, order: usize) -> ResultExpr {
    let center = simplify(center);
    let offset = simplify(sub(var(x), center.clone()));
    let mut current = e;
    let mut factorial = dashu::integer::IBig::from(1);
    let mut terms_list = vec![];
    for k in 0..order {
        let c = simplify(replace_checked(
            current.clone(),
            &HashMap::from([(x.into(), center.clone())]),
        )?);
        if children_singular(&c) {
            return Err("series is singular at its expansion center".into());
        }
        if !zero(&c) {
            let item = simplify(div(
                mul(c, pow(offset.clone(), n(k as i64))),
                big_integer(factorial.clone()),
            ));
            terms(item, true, &mut terms_list);
        }
        if k + 1 < order {
            factorial *= k as i64 + 1;
            current = simplify(differentiate(&current, x)?);
            size(&current)?;
        }
    }
    Ok(assemble_sum(terms_list))
}

fn children_singular(e: &Expr) -> bool {
    matches!(e,Expr::Bin('/',_,b) if zero(b))
        || matches!(e,Expr::Pow(a,b) if zero(a) && integer(b).is_some_and(|k|k<0))
        || matches!(e,Expr::Call(name,args) if matches!(name.as_str(),"ln"|"log") && args.first().is_some_and(zero))
        || children(e).into_iter().any(children_singular)
}

fn elementary(e: &Expr, x: &str) -> Option<Expr> {
    match e {
        Expr::Call(name, args) if args.len() == 1 => {
            let u = args[0].clone();
            let (slope, _) = affine(&u, x)?;
            let primitive = match name.as_str() {
                "exp" => e.clone(),
                "sin" => negative(call("cos", u.clone())),
                "cos" => call("sin", u.clone()),
                "sinh" => call("cosh", u.clone()),
                "cosh" => call("sinh", u.clone()),
                "ln" => sub(mul(u.clone(), e.clone()), u),
                _ => return None,
            };
            Some(div(primitive, slope))
        }
        Expr::Pow(base, exponent) if !depends(base, x) && depends(exponent, x) => {
            let (slope, _) = affine(exponent, x)?;
            Some(div(
                e.clone(),
                mul(slope, call("ln", base.as_ref().clone())),
            ))
        }
        Expr::Pow(base, k) if !depends(k, x) => {
            if integer(k) == Some(2)
                && let Expr::Call(name, args) = base.as_ref()
                && name == "sec"
                && args.len() == 1
            {
                let (slope, _) = affine(&args[0], x)?;
                return Some(div(call("tan", args[0].clone()), slope));
            }
            if integer(k) == Some(-2)
                && let Expr::Call(name, args) = base.as_ref()
                && name == "cos"
                && args.len() == 1
            {
                let (slope, _) = affine(&args[0], x)?;
                return Some(div(call("tan", args[0].clone()), slope));
            }
            let (slope, _) = affine(base, x)?;
            if integer(k) == Some(-1) {
                Some(div(call("ln", Expr::Abs(base.clone())), slope))
            } else {
                let next = simplify(sum(k.as_ref().clone(), n(1)));
                Some(div(
                    pow(base.as_ref().clone(), next.clone()),
                    mul(slope, next),
                ))
            }
        }
        _ => None,
    }
}

fn rational_table(e: &Expr, x: &str) -> Option<Expr> {
    let Expr::Bin('/', a, b) = e else {
        return None;
    };
    if depends(a, x) {
        return None;
    }
    if let Some((slope, _)) = affine(b, x) {
        return Some(div(
            mul(a.as_ref().clone(), call("ln", Expr::Abs(b.clone()))),
            slope,
        ));
    }
    if let Some(value) = elementary(&pow(b.as_ref().clone(), n(-1)), x) {
        return Some(mul(a.as_ref().clone(), value));
    }
    if let Ok(p) = coefficients(b, x)
        && p.len() == 3
        && zero(&p[1])
        && !zero(&p[0])
    {
        let root = simplify(call("sqrt", div(p[0].clone(), p[2].clone())));
        if !matches!(root, Expr::Imag(_)) {
            return Some(div(
                mul(a.as_ref().clone(), call("atan", div(var(x), root.clone()))),
                mul(p[2].clone(), root),
            ));
        }
    }
    if let Expr::Call(name, args) = b.as_ref()
        && name == "sqrt"
        && args.len() == 1
        && let Ok(p) = coefficients(&args[0], x)
        && p.len() == 3
        && zero(&p[1])
        && integer(&p[2]) == Some(-1)
    {
        return Some(mul(
            a.as_ref().clone(),
            call("asin", div(var(x), call("sqrt", p[0].clone()))),
        ));
    }
    None
}

fn parts_table(e: &Expr, x: &str) -> Option<ResultExpr> {
    let mut factors_list = vec![];
    factors(e.clone(), true, &mut factors_list);
    for (i, (up, element)) in factors_list.iter().enumerate() {
        if !up {
            continue;
        }
        let Expr::Call(name, args) = element else {
            continue;
        };
        if args.len() != 1 || !matches!(name.as_str(), "exp" | "sin" | "cos" | "ln") {
            continue;
        }
        let remainder = product(
            factors_list
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, (up, e))| if *up { e.clone() } else { div(n(1), e.clone()) }),
        );
        let Ok(p) = coefficients(&remainder, x) else {
            continue;
        };
        if p.len() > 5 {
            return Some(Err(
                "integration by parts supports polynomial degree up to four".into(),
            ));
        }
        let result = if name == "ln" && variable(&args[0]).ok() == Some(x) {
            let mut list = vec![];
            for (k, c) in p.into_iter().enumerate() {
                let j = n(k as i64 + 1);
                let poly = pow(var(x), j.clone());
                let term = mul(
                    c,
                    sub(
                        div(mul(poly.clone(), element.clone()), j.clone()),
                        div(poly, pow(j, n(2))),
                    ),
                );
                list.push((true, simplify(term)));
            }
            assemble_sum(list)
        } else {
            let Some((slope, _)) = affine(&args[0], x) else {
                continue;
            };
            if name == "ln" {
                continue;
            }
            let mut result = vec![];
            for (k, c) in p.into_iter().enumerate() {
                if zero(&c) {
                    continue;
                }
                let mut falling = 1i64;
                for j in 0..=k {
                    let primitive = match (name.as_str(), (j + 1) % 4) {
                        ("exp", _) => element.clone(),
                        ("sin", 0) => element.clone(),
                        ("sin", 1) => negative(call("cos", args[0].clone())),
                        ("sin", 2) => negative(element.clone()),
                        ("sin", _) => call("cos", args[0].clone()),
                        ("cos", 0) => element.clone(),
                        ("cos", 1) => call("sin", args[0].clone()),
                        ("cos", 2) => negative(element.clone()),
                        _ => negative(call("sin", args[0].clone())),
                    };
                    let term = div(
                        mul(
                            mul(c.clone(), n(falling)),
                            mul(pow(var(x), n((k - j) as i64)), primitive),
                        ),
                        pow(slope.clone(), n(j as i64 + 1)),
                    );
                    result.push((j % 2 == 0, simplify(term)));
                    falling *= (k - j) as i64;
                }
            }
            assemble_sum(result)
        };
        return Some(Ok(simplify(result)));
    }
    None
}

pub(super) fn integrate(e: &Expr, x: &str) -> ResultExpr {
    let rec = |e| integrate(e, x);
    if !depends(e, x) {
        return Ok(simplify(mul(e.clone(), var(x))));
    }
    if let Expr::Bin(op @ ('+' | '-'), a, b) = e {
        return Ok(simplify(bin(*op, rec(a)?, rec(b)?)));
    }
    if let Expr::Neg(a) = e {
        return Ok(simplify(negative(rec(a)?)));
    }
    if let Some(result) = elementary(e, x).or_else(|| rational_table(e, x)) {
        return Ok(simplify(result));
    }
    if let Ok(p) = coefficients(e, x) {
        let terms_list = p
            .into_iter()
            .enumerate()
            .rev()
            .filter(|(_, c)| !zero(c))
            .map(|(i, c)| {
                let k = n(i as i64 + 1);
                let e = simplify(div(mul(c, pow(var(x), k.clone())), k));
                (true, e)
            })
            .collect();
        return Ok(simplify(assemble_sum(terms_list)));
    }
    if let Some(result) = parts_table(e, x) {
        return result;
    }
    let mut items = vec![];
    factors(e.clone(), true, &mut items);
    if items.iter().any(|(_, a)| !depends(a, x)) && items.len() > 1 {
        let (constants, exprs): (Vec<_>, Vec<_>) =
            items.into_iter().partition(|(_, a)| !depends(a, x));
        let build = |parts: Vec<(bool, Expr)>| {
            simplify(product(
                parts
                    .into_iter()
                    .map(|(up, e)| if up { e } else { div(n(1), e) }),
            ))
        };
        let dependent = build(exprs);
        // Simplification can reintroduce a constant numerator (1 / f(x)).
        // Repeating constant extraction then recurses on the identical expression.
        if dependent != *e {
            return Ok(simplify(mul(build(constants), rec(&dependent)?)));
        }
    }
    Err(format!("no symbolic integration rule applies in {x}"))
}
