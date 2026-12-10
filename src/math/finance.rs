use super::{Value, is_dimless};

pub(super) fn call(name: &str, values: &[Value]) -> Option<Result<Value, String>> {
    let count = match name {
        "pv" | "fv" | "pmt" | "nper" => 3..=5,
        "ipmt" | "ppmt" => 4..=6,
        "cumint" | "cumprn" => 5..=6,
        "rate" => 3..=6,
        "irr" => 1..=2,
        "npv" | "eff" | "nom" => 2..=2,
        "mirr" | "cnper" | "crate" => 3..=3,
        _ => return None,
    };
    Some((|| {
        if !count.contains(&values.len()) {
            return Err(format!("{name} expects {count:?} arguments"));
        }
        let result = if matches!(name, "npv" | "irr" | "mirr") {
            cash_flows(name, values)?
        } else {
            let args = values
                .iter()
                .map(|value| {
                    let x = value.plain_scalar(name)?;
                    if x.is_finite() {
                        Ok(x)
                    } else {
                        Err(format!("{name} requires finite arguments"))
                    }
                })
                .collect::<Result<Vec<_>, _>>()?;
            scalar(name, &args)?
        };
        if result.is_finite() {
            Ok(Value::num(result))
        } else {
            Err(format!(
                "{name}: result is undefined or outside the numeric range"
            ))
        }
    })())
}

fn log_rate(r: f64) -> Result<f64, String> {
    if r.is_finite() && r > -1.0 {
        Ok(r.ln_1p())
    } else {
        Err("rate must be finite and greater than -1".into())
    }
}

fn positive(n: f64) -> Result<f64, String> {
    if n > 0.0 && n.is_finite() {
        Ok(n)
    } else {
        Err("number of periods must be positive".into())
    }
}

fn period(n: f64) -> Result<f64, String> {
    if n.fract() == 0.0 {
        positive(n)
    } else {
        Err("period index must be a positive integer".into())
    }
}

fn timing(t: f64) -> Result<f64, String> {
    if matches!(t, 0.0 | 1.0) {
        Ok(t)
    } else {
        Err("payment type must be 0 (end) or 1 (beginning)".into())
    }
}

#[derive(Clone, Copy)]
struct Annuity {
    rate: f64,
    log: f64,
    kind: f64,
}

impl Annuity {
    fn new(rate: f64, kind: f64) -> Result<Self, String> {
        Ok(Self {
            rate,
            log: log_rate(rate)?,
            kind: timing(kind)?,
        })
    }
    fn growth(self, periods: f64) -> f64 {
        (self.log * periods).exp()
    }
    fn future_factor(self, periods: f64) -> f64 {
        if self.rate == 0.0 {
            periods
        } else {
            (1.0 + self.rate * self.kind) * (self.log * periods).exp_m1() / self.rate
        }
    }
    fn present_factor(self, periods: f64) -> f64 {
        if self.rate == 0.0 {
            periods
        } else {
            -(1.0 + self.rate * self.kind) * (-self.log * periods).exp_m1() / self.rate
        }
    }
    fn payment(self, periods: f64, present: f64, future: f64) -> f64 {
        if self.log >= 0.0 {
            -(present + future * self.growth(-periods)) / self.present_factor(periods)
        } else {
            -(present * self.growth(periods) + future) / self.future_factor(periods)
        }
    }
    fn interest_sum(self, first: f64, last: f64, present: f64, payment: f64) -> f64 {
        let start = first.max(1.0 + self.kind);
        if last < start || self.rate == 0.0 {
            return 0.0;
        }
        let count = last - start + 1.0;
        let before = start - 1.0;
        // I_j = -r*(pv*g^(j-1) + pmt*A(j-1))/g^type.
        let sum_growth = self.growth(before) * (self.log * count).exp_m1() / self.rate;
        let sum_factors = (1.0 + self.rate * self.kind) * (sum_growth - count) / self.rate;
        if count == 1.0 || self.log.abs() * last < 1e-5 {
            // Avoid cancellation when calculating an almost interest-free balance.
            if count == 1.0 {
                return -self.rate
                    * (present * self.growth(before) + payment * self.future_factor(before))
                    * self.growth(-self.kind);
            }
            let mean_k = before + (count - 1.0) / 2.0;
            let mean_k2 = mean_k * mean_k + (count * count - 1.0) / 12.0;
            let mean_k3 = mean_k * (mean_k * mean_k + (count * count - 1.0) / 4.0);
            let log = self.log;
            let terms = count * log * (mean_k + log * (mean_k2 / 2.0 + log * mean_k3 / 6.0));
            return -(self.rate * present * (count + terms)
                + payment * (1.0 + self.rate * self.kind) * terms)
                * self.growth(-self.kind);
        }
        -self.rate * (present * sum_growth + payment * sum_factors) * self.growth(-self.kind)
    }
}

fn scalar(name: &str, a: &[f64]) -> Result<f64, String> {
    let get = |i| a.get(i).copied().unwrap_or(0.0);
    Ok(match name {
        "pv" | "fv" | "pmt" => {
            let n = positive(a[1])?;
            let ann = Annuity::new(a[0], get(4))?;
            match name {
                "pv" => -(get(3) * ann.growth(-n) + a[2] * ann.present_factor(n)),
                "fv" => -(get(3) * ann.growth(n) + a[2] * ann.future_factor(n)),
                _ => ann.payment(n, a[2], get(3)),
            }
        }
        "ipmt" | "ppmt" => {
            let p = period(a[1])?;
            let total = positive(a[2])?;
            if p > total {
                return Err("payment period exceeds nper".into());
            }
            let ann = Annuity::new(a[0], get(5))?;
            let payment = ann.payment(total, a[3], get(4));
            let interest = ann.interest_sum(p, p, a[3], payment);
            if name == "ipmt" {
                interest
            } else {
                payment - interest
            }
        }
        "cumint" | "cumprn" => {
            let (total, start, end) = (positive(a[1])?, period(a[3])?, period(a[4])?);
            if start > end || end > total {
                return Err("expected 1 ≤ start ≤ end ≤ nper".into());
            }
            let ann = Annuity::new(a[0], get(5))?;
            let payment = ann.payment(total, a[2], 0.0);
            let interest = ann.interest_sum(start, end, a[2], payment);
            if name == "cumint" {
                interest
            } else {
                payment * (end - start + 1.0) - interest
            }
        }
        "nper" => {
            let ann = Annuity::new(a[0], get(4))?;
            let payment = a[1] * (1.0 + a[0] * ann.kind);
            let total = a[2] + get(3);
            let ratio = payment + a[2] * a[0];
            positive(if a[0] == 0.0 {
                -total / payment
            } else {
                (-a[0] * total / ratio).ln_1p() / ann.log
            })?
        }
        "cnper" | "crate" => {
            let ratio = a[2] / a[1];
            if ratio <= 0.0 || !ratio.is_finite() {
                return Err("pv and fv must have the same nonzero sign".into());
            }
            if name == "cnper" {
                positive(ratio.ln() / log_rate(a[0])?)?
            } else {
                (ratio.ln() / positive(a[0])?).exp_m1()
            }
        }
        "eff" => (period(a[1])? * log_rate(a[0] / a[1])?).exp_m1(),
        "nom" => period(a[1])? * (log_rate(a[0])? / a[1]).exp_m1(),
        "rate" => {
            let n = positive(a[0])?;
            let kind = timing(get(4))?;
            let scale = a[1].abs().max(a[2].abs()).max(get(3).abs());
            if scale == 0.0 {
                return Err("zero cash flows do not determine a rate".into());
            }
            let (pmt, pv, fv) = (a[1] / scale, a[2] / scale, get(3) / scale);
            root(a.get(5).copied().unwrap_or(0.1), |log| {
                let ann = Annuity {
                    rate: log.exp_m1(),
                    log,
                    kind,
                };
                if log >= 0.0 {
                    pv + pmt * ann.present_factor(n) + fv * ann.growth(-n)
                } else {
                    pv * ann.growth(n) + pmt * ann.future_factor(n) + fv
                }
            })?
        }
        _ => unreachable!(),
    })
}

fn cash_flows(name: &str, a: &[Value]) -> Result<f64, String> {
    let v = &a[usize::from(name == "npv")];
    if !is_dimless(&v.dims()) || matches!(v, Value::Mat(m) if m.rows > 1 && m.cols > 1) {
        return Err("cash flows must be a dimensionless real vector".into());
    }
    let v = v.real_vec()?;
    if v.is_empty() || v.iter().any(|x| !x.is_finite()) {
        return Err("cash flows must be finite and nonempty".into());
    }
    let rate_at = |i: usize| a[i].plain_scalar(name);
    let present = |rate: f64, select: fn(f64) -> f64| -> Result<f64, String> {
        let discount = (-log_rate(rate)?).exp();
        Ok(discount
            * v.iter()
                .rev()
                .fold(0.0_f64, |sum, &x| sum.mul_add(discount, select(x))))
    };
    if name == "npv" {
        return present(rate_at(0)?, |x| x);
    }
    if !v.iter().any(|&x| x < 0.0) || !v.iter().any(|&x| x > 0.0) {
        return Err(format!(
            "{name} requires both positive and negative cash flows"
        ));
    }
    if name == "mirr" {
        let (fin, reinv) = (rate_at(1)?, rate_at(2)?);
        let loss = present(fin, |x| x.min(0.0))?;
        let gain = present(reinv, |x| x.max(0.0))?;
        return Ok(
            ((gain.ln() - (-loss).ln() + v.len() as f64 * log_rate(reinv)? - log_rate(fin)?)
                / (v.len() - 1) as f64)
                .exp_m1(),
        );
    }
    let scale = v.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
    root(if a.len() == 2 { rate_at(1)? } else { 0.1 }, |log| {
        let weight = (-log.abs()).exp();
        let horner = |acc: f64, &x: &f64| acc.mul_add(weight, x / scale);
        if log >= 0.0 {
            v.iter().rev().fold(0.0, horner)
        } else {
            v.iter().fold(0.0, horner)
        }
    })
}

fn root(guess: f64, f: impl Fn(f64) -> f64) -> Result<f64, String> {
    let start = log_rate(guess)?;
    let min = -36.0_f64;
    let max = 709.0_f64;
    let mut x = start.clamp(min, max);
    for _ in 0..64 {
        let value = f(x);
        if value == 0.0 {
            return Ok(x.exp_m1());
        }
        let h = 1e-5 * x.abs().max(1.0);
        let slope = (f(x + h) - f(x - h)) / (2.0 * h);
        let dx = value / slope;
        if !dx.is_finite() || !(min..=max).contains(&(x - dx)) {
            break;
        }
        x -= dx;
        if dx.abs() <= 2e-13 && f(x).abs() <= 1e-10 {
            return Ok(x.exp_m1());
        }
    }
    let mut candidates = Vec::new();
    let mut points = vec![
        min,
        max,
        start.clamp(min, max),
        0.0,
        (-0.9999_f64).ln_1p(),
        10.0_f64.ln_1p(),
    ];
    points.extend((-100..=100).map(|i| i as f64 / 10.0));
    points.extend([20.0, 40.0, 80.0, 160.0, 320.0, 640.0]);
    points.sort_by(f64::total_cmp);
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (fa, fb) = (f(a), f(b));
        if fa.is_finite()
            && fb.is_finite()
            && (fa.signum() != fb.signum() || fa == 0.0 || fb == 0.0)
        {
            candidates.push(((a + b) / 2.0, a, b, fa, fb));
        }
    }
    if let Some((_, mut lo, mut hi, mut fa, fb)) = candidates
        .into_iter()
        .min_by(|a, b| (a.0 - start).abs().total_cmp(&(b.0 - start).abs()))
    {
        if fa == 0.0 {
            return Ok(lo.exp_m1());
        }
        if fb == 0.0 {
            return Ok(hi.exp_m1());
        }
        for _ in 0..100 {
            let mid = (lo + hi) / 2.0;
            let fm = f(mid);
            if !fm.is_finite() {
                break;
            }
            if fm == 0.0 || hi - lo <= 2e-13 {
                return Ok(mid.exp_m1());
            }
            if fm.signum() == fa.signum() {
                lo = mid;
                fa = fm;
            } else {
                hi = mid;
            }
        }
    }
    Err("could not find a finite rate greater than -1".into())
}

#[cfg(test)]
mod tests {
    use crate::math::{Env, eval, parse_expr};

    #[test]
    fn annuity_and_cash_flow_functions() {
        let env = Env::standard();
        for (expr, want) in [
            ("pv(0.07, 12, pmt(0.07, 12, 1000, -50, 1), -50, 1)", 1000.0),
            ("fv(0.07, 12, pmt(0.07, 12, 1000, 0), 1000)", 0.0),
            ("nper(0.07, pmt(0.07, 12, 1000), 1000)", 12.0),
            ("rate(12, pmt(0.07, 12, 1000), 1000)", 0.07),
            ("pmt(0, 10, 100)", -10.0),
            ("ipmt(0.05, 1, 10, 1000, 0, 1)", 0.0),
            (
                "ipmt(0.05, 2, 10, 1000, 0, 1) + (1000+pmt(0.05,10,1000,0,1))*0.05",
                0.0,
            ),
            (
                "ipmt(0.05, 5, 10, 1000)+ppmt(0.05, 5, 10, 1000)-pmt(0.05, 10, 1000)",
                0.0,
            ),
            (
                "cumint(0.05,10,1000,1,10,1)+cumprn(0.05,10,1000,1,10,1)-10*pmt(0.05,10,1000,0,1)",
                0.0,
            ),
            ("cumprn(0.05,10,1000,1,10,1)", -1000.0),
            ("npv(0.1,[110;121])", 200.0),
            ("irr([-100; 0; 121])", 0.1),
            ("mirr([-100; 50; 80], 0.1, 0.2)", 1.4_f64.sqrt() - 1.0),
            ("nom(eff(0.12,12),12)", 0.12),
            ("cnper(crate(7,100,150),100,150)", 7.0),
        ] {
            let actual = eval(&parse_expr(expr).unwrap(), &env)
                .unwrap()
                .scalar()
                .unwrap();
            assert!((actual - want).abs() < 2e-9, "{expr}: {actual} vs {want}");
        }
        for expr in [
            "irr([1;2])",
            "pmt(-1,5,100)",
            "ipmt(0.05, 12, 10, 1000)",
            "pv(0.1,1,2 m)",
        ] {
            assert!(eval(&parse_expr(expr).unwrap(), &env).is_err());
        }
    }
}
