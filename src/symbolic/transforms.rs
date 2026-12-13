use super::algebra::{affine, coefficients};
use super::*;

pub(super) fn apply(name: &str, e: Expr, x: &str, y: &str) -> ResultExpr {
    if x == y {
        return Err("transform input and output variables must differ".into());
    }
    let mut list = vec![];
    terms(e, true, &mut list);
    let mut result = vec![];
    for (sign, e) in list {
        let values = match name {
            "ztrans" => ztransform(&e, x, y, false),
            "invztrans" => ztransform(&e, x, y, true),
            "laplace" => laplace(&e, x, y),
            "invlaplace" => invlaplace(&e, x, y, true),
            "fourier" => fourier(&e, x, y, false),
            "invfourier" => fourier(&e, x, y, true),
            _ => unreachable!(),
        }?;
        result.push((sign, values));
    }
    Ok(simplify(assemble_sum(result)))
}

fn factorial(k: i64) -> Expr {
    big_integer((1..=k).fold(dashu::integer::IBig::from(1), |a, b| a * b))
}

fn exponent(e: &Expr) -> Option<&Expr> {
    match e {
        Expr::Call(name, args) if name == "exp" && args.len() == 1 => Some(&args[0]),
        Expr::Pow(base, p) if is_e(base) => Some(p),
        _ => None,
    }
}

fn slope(e: &Expr, x: &str) -> Option<Expr> {
    let (a, b) = affine(e, x)?;
    zero(&b).then_some(a)
}

fn exponential_shift(e: &Expr, x: &str) -> Option<(Expr, Expr)> {
    let (a, b) = affine(exponent(e)?, x)?;
    Some((a, simplify_call("exp", vec![b])))
}

fn laplace(e: &Expr, x: &str, s: &str) -> ResultExpr {
    let y = var(s);
    if !depends(e, x) {
        return Ok(div(e.clone(), y));
    }
    let mut flat = vec![];
    factors(e.clone(), true, &mut flat);
    let mut scale = n(1);
    let mut shift = n(0);
    let mut k = 0;
    let mut atom = None;
    for (up, item) in flat {
        if !depends(&item, x) {
            scale = arithmetic(if up { '*' } else { '/' }, scale, item);
        } else if !up {
            return Err("no Laplace table entry for a time-dependent denominator".into());
        } else if variable(&item).ok() == Some(x) {
            k += 1;
        } else if let Expr::Pow(a, p) = &item
            && variable(a).ok() == Some(x)
            && let Some(n) = integer(p)
            && (0..=18).contains(&n)
        {
            k += n;
        } else if let Some((a, c)) = exponential_shift(&item, x) {
            shift = arithmetic('+', shift, a);
            scale = arithmetic('*', scale, c);
        } else if atom.replace(item).is_some() {
            return Err("no Laplace table entry for this product".into());
        }
    }
    let z = simplify(sub(y, shift));
    let out = if let Some(atom) = atom {
        if k == 0 && matches!(atom, Expr::Bin('+' | '-', ..)) {
            return Ok(mul(scale, at(apply("laplace", atom, x, s)?, s, z)));
        }
        let Expr::Call(name, args) = atom else {
            return Err("no Laplace table entry for this expression".into());
        };
        let [u] = args.as_slice() else {
            return Err("invalid transform function arguments".into());
        };
        if name == "δ" || name == "delta" {
            if variable(u).ok() == Some(x) && k == 0 {
                n(1)
            } else {
                return Err("Laplace delta entry expects delta(t)".into());
            }
        } else if matches!(name.as_str(), "Φ" | "Heaviside" | "heaviside") {
            if variable(u).ok() != Some(x) {
                return Err("Laplace step entry expects Φ(t)".into());
            }
            if k > 18 {
                return Err("Laplace monomial order exceeds 18".into());
            }
            div(factorial(k), pow(z, n(k + 1)))
        } else if k == 0 {
            let a = slope(u, x).ok_or("Laplace table expects a linear argument through zero")?;
            let neg = matches!(name.as_str(), "sinh" | "cosh");
            let top = match name.as_str() {
                "sin" | "sinh" => a.clone(),
                "cos" | "cosh" => z.clone(),
                _ => return Err(format!("no Laplace table entry for {name}")),
            };
            div(
                top,
                bin(if neg { '-' } else { '+' }, pow(z, n(2)), pow(a, n(2))),
            )
        } else {
            return Err("no Laplace table entry for this time-weighted term".into());
        }
    } else {
        if k > 18 {
            return Err("Laplace monomial order exceeds 18".into());
        }
        div(factorial(k), pow(z, n(k + 1)))
    };
    Ok(mul(scale, out))
}

fn invlaplace(e: &Expr, s: &str, t: &str, decompose: bool) -> ResultExpr {
    if !depends(e, s) {
        return Ok(mul(e.clone(), delta(var(t))));
    }
    let (a, b) = fraction(e.clone());
    if !depends(&b, s) {
        return Err("inverse Laplace expects a rational transform with a pole".into());
    }
    let time = var(t);
    let (base, k) = if let Expr::Pow(a, k) = &b {
        (a.as_ref(), integer(k).unwrap_or(0))
    } else {
        (&b, 1)
    };
    if (1..=19).contains(&k)
        && !depends(&a, s)
        && let Some((m, c)) = affine(base, s)
    {
        let shift = simplify(div(negative(c), m.clone()));
        let poly = div(pow(time.clone(), n(k - 1)), factorial(k - 1));
        return Ok(simplify(mul(
            div(a, pow(m, n(k))),
            mul(poly, call("exp", mul(shift, time))),
        )));
    }
    if let (Ok(p), Ok(q)) = (coefficients(&a, s), coefficients(&b, s))
        && q.len() == 3
        && p.len() <= 2
    {
        let (lead, linear, constant) = (q[2].clone(), q[1].clone(), q[0].clone());
        let shift = simplify(div(negative(linear), mul(n(2), lead.clone())));
        let omega2 = algebra::expand(sub(div(constant, lead.clone()), pow(shift.clone(), n(2))))?;
        let b1 = simplify(div(p.get(1).cloned().unwrap_or_else(|| n(0)), lead.clone()));
        let b0 = simplify(sum(div(p[0].clone(), lead), mul(b1.clone(), shift.clone())));
        let decay = call("exp", mul(shift, time.clone()));
        if zero(&omega2) {
            return Ok(simplify(mul(decay, sum(b1, mul(b0, time)))));
        }
        let negative = coefficient(omega2.clone()).0.0 < 0;
        let omega = simplify(call(
            "sqrt",
            if negative {
                simplify(super::negative(omega2))
            } else {
                omega2
            },
        ));
        let arg = mul(omega.clone(), time);
        let c = mul(b1, call(if negative { "cosh" } else { "cos" }, arg.clone()));
        let s = mul(
            div(b0, omega),
            call(if negative { "sinh" } else { "sin" }, arg),
        );
        return Ok(simplify(mul(decay, sum(c, s))));
    }
    if decompose {
        let expanded = parfrac(e.clone(), s)?;
        if expanded != *e {
            let mut list = vec![];
            terms(expanded, true, &mut list);
            return Ok(assemble_sum(
                list.into_iter()
                    .map(|(sign, e)| Ok((sign, invlaplace(&e, s, t, false)?)))
                    .collect::<Result<_, String>>()?,
            ));
        }
    }
    Err("no inverse Laplace table entry for this fraction".into())
}

fn imaginary_coefficient(e: Expr) -> Option<Expr> {
    let mut flat = vec![];
    factors(e, true, &mut flat);
    let mut units = 0;
    let mut coefficient_list = vec![];
    for (up, item) in flat {
        if let Some(m) = match item {
            Expr::Imag(m) => Some(m),
            Expr::Var(ref id) if matches!(id.as_str(), "i" | "j") => Some(1.0),
            _ => None,
        } {
            units += if up { 1i32 } else { -1 };
            coefficient_list.push(if up {
                Expr::Num(m)
            } else {
                div(n(1), Expr::Num(m))
            });
        } else {
            coefficient_list.push(if up { item } else { div(n(1), item) });
        }
    }
    match units.rem_euclid(4) {
        1 => Some(simplify(product(coefficient_list))),
        3 => Some(simplify(negative(product(coefficient_list)))),
        _ => None,
    }
}

fn delta(a: Expr) -> Expr {
    call("δ", a)
}

fn delta_shift(e: &Expr, x: &str) -> Option<(Expr, Expr)> {
    let Expr::Call(name, args) = e else {
        return None;
    };
    if !matches!(name.as_str(), "delta" | "δ") || args.len() != 1 {
        return None;
    }
    let (m, c) = affine(&args[0], x)?;
    Some((
        simplify(div(negative(c), m.clone())),
        simplify(Expr::Abs(Box::new(m))),
    ))
}

fn fourier(e: &Expr, x: &str, y: &str, inverse: bool) -> ResultExpr {
    let output = var(y);
    let tau = mul(n(2), var("π"));
    let sign = if inverse { 1.0 } else { -1.0 };
    let normalize = |e| if inverse { div(e, tau.clone()) } else { e };
    if let Expr::Bin(op @ ('+' | '-'), a, b) = e {
        if let (Some((ra, ma)), Some((rb, mb))) = (delta_shift(a, x), delta_shift(b, x))
            && ma == mb
            && zero(&simplify(sum(ra.clone(), rb)))
        {
            let phase = mul(ra, output);
            let wave = if *op == '+' {
                call("cos", phase)
            } else {
                mul(Expr::Imag(sign), call("sin", phase))
            };
            return Ok(normalize(div(mul(n(2), wave), ma)));
        }
        return Ok(bin(
            *op,
            fourier(a, x, y, inverse)?,
            fourier(b, x, y, inverse)?,
        ));
    }
    if !depends(e, x) {
        return Ok(normalize(mul(tau.clone(), mul(e.clone(), delta(output)))));
    }
    if let Some(a) = exponent(e) {
        let (scale, body) = coefficient(a.clone());
        if scale.0 < 0
            && let Expr::Abs(arg) = &body
            && variable(arg).ok() == Some(x)
        {
            let a = scale.neg().expr();
            return Ok(normalize(div(
                mul(n(2), a.clone()),
                sum(pow(a, n(2)), pow(output, n(2))),
            )));
        }
        let mut list = vec![];
        factors(a.clone(), true, &mut list);
        if let Some(i)=list.iter().position(|(up,e)| *up && (matches!(e,Expr::Abs(v) if variable(v).ok()==Some(x)) || matches!(e,Expr::Call(n,a) if n=="abs" && a.len()==1 && variable(&a[0]).ok()==Some(x)))) {
            list.remove(i);
            let scale=simplify(negative(product(list.into_iter().map(|(up,e)|if up {e} else {div(n(1),e)}))));
            if !depends(&scale,x) {
                return Ok(normalize(div(mul(n(2),scale.clone()),sum(pow(scale,n(2)),pow(output,n(2))))));
            }
        }
        if let Ok(p) = coefficients(a, x)
            && p.len() == 3
            && zero(&p[1])
        {
            let scale = simplify(negative(p[2].clone()));
            let prefactor = call("sqrt", div(var("π"), scale.clone()));
            let gaussian = call("exp", negative(div(pow(output, n(2)), mul(n(4), scale))));
            return Ok(normalize(mul(
                call("exp", p[0].clone()),
                mul(prefactor, gaussian),
            )));
        }
        if let Some((frequency, offset)) = affine(a, x)
            && let Some(omega) = imaginary_coefficient(frequency)
        {
            return Ok(normalize(mul(
                tau.clone(),
                mul(
                    call("exp", offset),
                    delta(sub(output, mul(Expr::Num(-sign), omega))),
                ),
            )));
        }
    }
    if let Expr::Call(name, args) = e
        && args.len() == 1
    {
        if name == "delta" || name == "δ" {
            let (m, c) = affine(&args[0], x).ok_or("delta transform expects an affine argument")?;
            let shift = simplify(div(negative(c), m.clone()));
            return Ok(normalize(div(
                call("exp", mul(Expr::Imag(sign), mul(shift, output))),
                Expr::Abs(Box::new(m)),
            )));
        }
        if matches!(name.as_str(), "sin" | "cos") {
            let omega = slope(&args[0], x)
                .ok_or("Fourier harmonics expect a linear argument through zero")?;
            let a = delta(sub(output.clone(), omega.clone()));
            let b = delta(sum(output, omega));
            return Ok(normalize(if name == "cos" {
                mul(var("π"), sum(a, b))
            } else {
                mul(Expr::Imag(sign), mul(var("π"), sub(a, b)))
            }));
        }
    }
    // The Lorentzian and the delta pairs cover the forward table's non-Gaussian spectra.
    if inverse
        && let Expr::Bin('/', a, b) = e
        && !depends(a, x)
        && let Ok(p) = coefficients(b, x)
        && p.len() == 3
        && zero(&p[1])
    {
        let k = simplify(call("sqrt", div(p[0].clone(), p[2].clone())));
        let prefactor = div(a.as_ref().clone(), mul(n(2), mul(k.clone(), p[2].clone())));
        return Ok(mul(
            prefactor,
            call("exp", negative(mul(k, Expr::Abs(Box::new(output))))),
        ));
    }
    let mut list = vec![];
    factors(e.clone(), true, &mut list);
    if list.len() > 1 && list.iter().any(|(_, a)| !depends(a, x)) {
        let (c, b): (Vec<_>, Vec<_>) = list.into_iter().partition(|(_, a)| !depends(a, x));
        let build = |parts: Vec<(bool, Expr)>| {
            simplify(product(
                parts
                    .into_iter()
                    .map(|(up, e)| if up { e } else { div(n(1), e) }),
            ))
        };
        return Ok(mul(build(c), fourier(&build(b), x, y, inverse)?));
    }
    Err("no Fourier table entry for this expression".into())
}

// Unilateral Z transform (sequences start at n=0).
fn ztransform(e: &Expr, x: &str, y: &str, inverse: bool) -> ResultExpr {
    let out = var(y);
    if let Expr::Bin(op @ ('+' | '-'), a, b) = e {
        return Ok(bin(
            *op,
            ztransform(a, x, y, inverse)?,
            ztransform(b, x, y, inverse)?,
        ));
    }
    if let Expr::Neg(a) = e {
        return Ok(negative(ztransform(a, x, y, inverse)?));
    }
    let mut f = vec![];
    factors(e.clone(), true, &mut f);
    if f.len() > 1 && f.iter().any(|(_, a)| !depends(a, x)) {
        let (c, b): (Vec<_>, Vec<_>) = f.into_iter().partition(|(_, a)| !depends(a, x));
        let build = |v: Vec<(bool, Expr)>| {
            simplify(product(
                v.into_iter()
                    .map(|(up, a)| if up { a } else { div(n(1), a) }),
            ))
        };
        let scalar = build(c);
        if !one(&scalar) {
            return Ok(mul(scalar, ztransform(&build(b), x, y, inverse)?));
        }
    }
    if inverse && !depends(e, x) {
        return Ok(mul(e.clone(), call("delta", out)));
    }
    if inverse {
        if one(e) {
            return Ok(call("delta", out));
        }
        let (top, bottom) = fraction(e.clone());
        let (base, k) = if let Expr::Pow(a, b) = &bottom {
            (a.as_ref().clone(), integer(b).unwrap_or(0))
        } else {
            (bottom.clone(), 1)
        };
        if let Some((m, c)) = affine(&base, x)
            && one(&m)
            && (1..=2).contains(&k)
        {
            let a = simplify(negative(c));
            if zero(&a) && !depends(&top, x) {
                return Ok(mul(top, call("delta", sub(out, n(k)))));
            }
            if !depends(&top, x) && k == 2 {
                return Ok(mul(
                    top,
                    mul(
                        pow(a, sub(out.clone(), n(2))),
                        sum(sub(out.clone(), n(1)), call("delta", out)),
                    ),
                ));
            }
            if top == var(x) {
                return Ok(if k == 1 {
                    pow(a, out)
                } else {
                    mul(out.clone(), pow(a, sub(out, n(1))))
                });
            }
            if !depends(&top, x) && k == 1 {
                return Ok(mul(
                    top,
                    sub(
                        pow(a.clone(), sub(out.clone(), n(1))),
                        mul(div(n(1), a), call("delta", out)),
                    ),
                ));
            }
        }
        let parts = parfrac(e.clone(), x)?;
        if parts != *e {
            return ztransform(&parts, x, y, true);
        }
    } else {
        if !depends(e, x) {
            return Ok(div(mul(e.clone(), out.clone()), sub(out, n(1))));
        }
        if *e == var(x) {
            return Ok(div(out.clone(), pow(sub(out, n(1)), n(2))));
        }
        if let Expr::Pow(a, b) = e
            && **b == var(x)
            && !depends(a, x)
        {
            return Ok(div(out.clone(), sub(out, a.as_ref().clone())));
        }
        if let Expr::Call(name, args) = e
            && args.len() == 1
        {
            if name == "delta" && args[0] == var(x) {
                return Ok(n(1));
            }
            if matches!(name.as_str(), "sin" | "cos")
                && let Some(w) = slope(&args[0], x)
            {
                let c = call("cos", w.clone());
                let den = sum(
                    sub(
                        pow(out.clone(), n(2)),
                        mul(n(2), mul(out.clone(), c.clone())),
                    ),
                    n(1),
                );
                return Ok(div(
                    if name == "sin" {
                        mul(out, call("sin", w))
                    } else {
                        mul(out.clone(), sub(out, c))
                    },
                    den,
                ));
            }
        }
        let mut f = vec![];
        factors(e.clone(), true, &mut f);
        if f.len() == 2 && f.iter().all(|(up, _)| *up) {
            for i in 0..2 {
                if f[i].1 == var(x)
                    && let Expr::Pow(a, b) = &f[1 - i].1
                    && **b == var(x)
                    && !depends(a, x)
                {
                    return Ok(div(
                        mul(a.as_ref().clone(), out.clone()),
                        pow(sub(out, a.as_ref().clone()), n(2)),
                    ));
                }
            }
        }
    }
    Err("no Z transform table entry for this expression".into())
}
