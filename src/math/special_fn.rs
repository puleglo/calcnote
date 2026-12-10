use super::{Matrix, NODIM, Value, d, dims_eq, is_dimless};
use std::f64::consts::{FRAC_1_SQRT_2, PI};

const HALF_LOG_TAU: f64 = 0.918_938_533_204_672_7;
const LANCZOS: [f64; 9] = [
    0.999_999_999_999_809_9,
    676.520_368_121_885_1,
    -1259.139_216_722_402_8,
    771.323_428_777_653_1,
    -176.615_029_162_140_6,
    12.507_343_278_686_905,
    -0.138_571_095_265_720_12,
    9.984_369_578_019_572e-6,
    1.505_632_735_149_311_6e-7,
];

pub(super) fn log_gamma(x: f64) -> f64 {
    if x == f64::INFINITY {
        return x;
    }
    if x < 0.5 {
        return PI.ln() - (PI * x).sin().ln() - log_gamma(1.0 - x);
    }
    let z = x - 1.0;
    let sum = LANCZOS
        .iter()
        .enumerate()
        .skip(1)
        .fold(LANCZOS[0], |sum, (i, c)| sum + c / (z + i as f64));
    let t = z + 7.5;
    HALF_LOG_TAU + (z + 0.5) * t.ln() - t + sum.ln()
}

fn gamma(x: f64) -> f64 {
    if (1.0..=23.0).contains(&x) && x.fract() == 0.0 {
        return (1..x as u64).fold(1.0, |p, n| p * n as f64);
    }
    if x >= 0.5 {
        return log_gamma(x).exp();
    }
    let integer = x.round();
    let sin = (PI * (x - integer)).sin() * if integer % 2.0 == 0.0 { 1.0 } else { -1.0 };
    (PI.ln() - sin.abs().ln() - log_gamma(1.0 - x))
        .exp()
        .copysign(sin)
}

fn nonzero(x: f64) -> f64 {
    if x.abs() >= 1e-300 {
        x
    } else {
        1e-300_f64.copysign(x)
    }
}

// Returns the lower and upper regularized incomplete gamma ratios.
pub(super) fn gamma_ratios(a: f64, x: f64) -> (f64, f64) {
    if x == 0.0 {
        return (0.0, 1.0);
    }
    if x == f64::INFINITY {
        return (1.0, 0.0);
    }
    let scale = (a * x.ln() - x - log_gamma(a)).exp();
    if x < a + 1.0 {
        let mut term = 1.0 / a;
        let mut sum = term;
        for i in 1..=100_000 {
            term *= x / (a + i as f64);
            sum += term;
            if term <= sum * f64::EPSILON {
                break;
            }
        }
        let p = (sum * scale).clamp(0.0, 1.0);
        (p, 1.0 - p)
    } else {
        let mut b = x + 1.0 - a;
        let mut c = 1e300;
        let mut d = 1.0 / b;
        let mut h = d;
        for i in 1..=100_000 {
            let k = i as f64;
            let coefficient = k * (a - k);
            b += 2.0;
            d = 1.0 / nonzero(coefficient * d + b);
            c = nonzero(b + coefficient / c);
            let delta = c * d;
            h *= delta;
            if (delta - 1.0).abs() <= 4.0 * f64::EPSILON {
                break;
            }
        }
        let q = (h * scale).clamp(0.0, 1.0);
        (1.0 - q, q)
    }
}

pub(super) fn error_ratios(x: f64) -> (f64, f64) {
    let a = x.abs();
    let (p, q) = if a < 1.0 {
        let mut term = a;
        let mut sum = term;
        for n in 1..32 {
            term *= -a * a / n as f64;
            sum += term / (2 * n + 1) as f64;
            if term.abs() <= sum * f64::EPSILON {
                break;
            }
        }
        let p = 2.0 / PI.sqrt() * sum;
        (p, 1.0 - p)
    } else {
        gamma_ratios(0.5, a * a)
    };
    (p.copysign(x), if x < 0.0 { 2.0 - q } else { q })
}

pub(super) fn log_beta(a: f64, b: f64) -> f64 {
    log_gamma(a) + log_gamma(b) - log_gamma(a + b)
}

pub(super) fn beta_ratio(x: f64, a: f64, b: f64) -> f64 {
    beta_ratios(x, a, b).0
}

pub(super) fn beta_ratios(x: f64, a: f64, b: f64) -> (f64, f64) {
    if x <= 0.0 {
        return (0.0, 1.0);
    }
    if x >= 1.0 {
        return (1.0, 0.0);
    }
    let scale = a.max(b).max(1.0);
    let switch = ((a + 1.0) / scale) / (a / scale + b / scale + 2.0 / scale);
    if x > switch {
        let upper = beta_fraction(1.0 - x, b, a);
        (1.0 - upper, upper)
    } else {
        let lower = beta_fraction(x, a, b);
        (lower, 1.0 - lower)
    }
}

fn beta_fraction(x: f64, a: f64, b: f64) -> f64 {
    let mut c = 1.0;
    let mut d = 1.0 / nonzero(1.0 - (a + b) * x / (a + 1.0));
    let mut h = d;
    let mut update = |coefficient| {
        d = 1.0 / nonzero(1.0 + coefficient * d);
        c = nonzero(1.0 + coefficient / c);
        let delta = d * c;
        h *= delta;
        delta
    };
    for m in 1..=20_000 {
        let m = m as f64;
        let am = a + 2.0 * m;
        update(m * (b - m) * x / ((am - 1.0) * am));
        let delta = update(-(a + m) * (a + b + m) * x / (am * (am + 1.0)));
        if (delta - 1.0).abs() <= 4.0 * f64::EPSILON {
            break;
        }
    }
    (h / a * (a * x.ln() + b * (-x).ln_1p() - log_beta(a, b)).exp()).clamp(0.0, 1.0)
}

pub(super) fn call(name: &str, values: &[Value]) -> Option<Result<Value, String>> {
    let arity = match name {
        "Γ" | "lnΓ" | "gammaln" | "ln0" | "erf" | "erfc" | "J0" | "J1" | "Y0" | "Y1" | "I0"
        | "I1" | "K0" | "K1" | "Ai" | "Bi" | "DMS" | "hhmmss" => 1,
        "Leg" | "Tcheb" | "Ucheb" | "Lag" | "Her" | "Jn" | "Yn" | "In" | "Kn" => 2,
        "ibeta" => 3,
        "Jac" => 4,
        _ => return None,
    };
    Some((|| {
        if values.len() != arity {
            return Err(format!("{name} expects {arity} argument(s)"));
        }
        if matches!(name, "DMS" | "hhmmss") {
            return sexagesimal(name, &values[0]);
        }
        let args = values
            .iter()
            .map(|v| v.plain_scalar(name))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Value::num(evaluate(name, &args)?))
    })())
}

fn evaluate(name: &str, args: &[f64]) -> Result<f64, String> {
    let x = args[0];
    let domain = || format!("{name}: arguments outside the function domain");
    if args.iter().any(|a| a.is_nan()) {
        return Err(domain());
    }
    Ok(match name {
        "Γ" if x > 0.0 || (x.is_finite() && x.fract() != 0.0) => gamma(x),
        "lnΓ" | "gammaln" if x > 0.0 => log_gamma(x),
        "ln0" if x >= 0.0 => x.ln(),
        "erf" => error_ratios(x).0,
        "erfc" => error_ratios(x).1,
        "ibeta"
            if (0.0..=1.0).contains(&x) && args[1..].iter().all(|a| a.is_finite() && *a > 0.0) =>
        {
            beta_ratio(x, args[1], args[2])
        }
        "Leg" | "Tcheb" | "Ucheb" | "Lag" | "Her" | "Jac" => {
            if x.fract() != 0.0
                || !(0.0..=100_000.0).contains(&x)
                || args[1..].iter().any(|a| !a.is_finite())
                || (name == "Jac" && (args[1] <= -1.0 || args[2] <= -1.0))
            {
                return Err(domain());
            }
            polynomial(name, x as usize, &args[1..])
        }
        "Ai" | "Bi" if x.is_finite() => airy(x, name == "Bi"),
        "J0" | "J1" | "Jn" | "Y0" | "Y1" | "Yn" | "I0" | "I1" | "In" | "K0" | "K1" | "Kn" => {
            let (n, argument) = match name.as_bytes()[1] {
                b'n' if x.fract() == 0.0 && x.abs() <= 10_000.0 => (x as i32, args[1]),
                b'0' => (0, x),
                b'1' => (1, x),
                _ => return Err(domain()),
            };
            let kind = name.as_bytes()[0];
            if !argument.is_finite() || (matches!(kind, b'Y' | b'K') && argument <= 0.0) {
                return Err(domain());
            }
            bessel(kind, n, argument)
        }
        _ => return Err(domain()),
    })
}

fn polynomial(name: &str, n: usize, args: &[f64]) -> f64 {
    if n == 0 {
        return 1.0;
    }
    let x = *args.last().unwrap();
    let mut previous = 1.0;
    let mut current = match name {
        "Ucheb" | "Her" => 2.0 * x,
        "Lag" => 1.0 - x,
        "Jac" => (args[1].mul_add(-1.0, args[0]) + (2.0 + args[0] + args[1]) * x) / 2.0,
        _ => x,
    };
    for k in 2..=n {
        let k = k as f64;
        let next = match name {
            "Leg" => ((2.0 * k - 1.0) * x * current - (k - 1.0) * previous) / k,
            "Tcheb" | "Ucheb" => 2.0 * x * current - previous,
            "Lag" => ((2.0 * k - 1.0 - x) * current - (k - 1.0) * previous) / k,
            "Her" => 2.0 * x * current - 2.0 * (k - 1.0) * previous,
            _ => {
                let (a, b) = (args[0], args[1]);
                let s = 2.0 * k + a + b;
                ((s - 1.0) * (s * (s - 2.0) * x + (a - b) * (a + b)) * current
                    - 2.0 * (k + a - 1.0) * (k + b - 1.0) * s * previous)
                    / (2.0 * k * (k + a + b) * (s - 2.0))
            }
        };
        (previous, current) = (current, next);
    }
    current
}

fn sexagesimal(name: &str, value: &Value) -> Result<Value, String> {
    let (scale, dims) = if name == "DMS" {
        (180.0 / PI, NODIM)
    } else {
        (1.0 / 3600.0, d(0., 0., 1., 0., 0.))
    };
    if let Value::Mat(m) = value
        && (m.rows == 1 || m.cols == 1)
        && m.data.len() == 3
        && !m.is_complex()
        && is_dimless(&m.dims)
        && m.data.iter().all(|x| x.is_finite())
    {
        let [major, minutes, seconds] = m.data[..] else {
            unreachable!()
        };
        return Ok(Value::Num(
            (major + minutes / 60.0 + seconds / 3600.0) / scale,
            dims,
        ));
    }
    if let Value::Str(s) = value
        && name == "hhmmss"
    {
        let parts = s
            .split(':')
            .map(|part| part.trim().parse::<f64>())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "hhmmss expects hours:minutes:seconds".to_string())?;
        return if parts.len() == 3 {
            sexagesimal(name, &Value::Mat(Matrix::real(3, 1, parts, NODIM)))
        } else {
            Err("hhmmss expects hours:minutes:seconds".into())
        };
    }
    if !is_dimless(&value.dims()) && !dims_eq(&value.dims(), &dims) {
        return Err(format!(
            "{name} expects a scalar in base units or a three-element vector"
        ));
    }
    let x = value.scalar()? * scale;
    if !x.is_finite() {
        return Err(format!("{name} expects finite values"));
    }
    let mut major = x.trunc();
    let rest = (x - major) * 60.0;
    let mut minutes = rest.trunc();
    let mut seconds = (rest - minutes) * 60.0;
    // Correct roundoff at exact arcseconds, in particular when crossing a degree or hour.
    if (seconds - seconds.round()).abs() <= 8.0 * f64::EPSILON * 3600.0 * x.abs().max(1.0)
        && x.abs() < 1e6
    {
        seconds = seconds.round();
        if seconds.abs() == 60.0 {
            minutes += seconds.signum();
            seconds = 0.0;
        }
        if minutes.abs() == 60.0 {
            major += minutes.signum();
            minutes = 0.0;
        }
    }
    Ok(Value::Mat(Matrix::real(
        3,
        1,
        vec![major, minutes, seconds],
        NODIM,
    )))
}

// Simpson panels are refined together to avoid missing peaks of oscillatory integrands.
fn integrate(f: impl Fn(f64) -> f64, end: f64, initial: usize) -> f64 {
    let mut n = initial;
    let mut h = end / n as f64;
    let mut trapezoid =
        h * ((f(0.0) + f(end)) / 2.0 + (1..n).map(|i| f(i as f64 * h)).sum::<f64>());
    let mut last = f64::INFINITY;
    for _ in 0..9 {
        let refined = 0.5 * (trapezoid + h * (0..n).map(|i| f((i as f64 + 0.5) * h)).sum::<f64>());
        let simpson = (4.0 * refined - trapezoid) / 3.0;
        if (simpson - last).abs() <= 3e-15 * simpson.abs().max(1.0) {
            return simpson;
        }
        last = simpson;
        trapezoid = refined;
        n *= 2;
        h *= 0.5;
    }
    last
}

fn j_series(n: usize, x: f64) -> f64 {
    let mut term = 1.0;
    let mut sum = term;
    for k in 1..1000 {
        term *= -(x / 2.0).powi(2) / (k as f64 * (n + k) as f64);
        sum += term;
        if term.abs() <= f64::EPSILON * sum.abs() {
            break;
        }
    }
    if n == 0 {
        return sum;
    }
    sum * (n as f64 * (x / 2.0).ln() - log_gamma(n as f64 + 1.0)).exp()
}

// P and Q in the Hankel expansions for fixed small order.
fn hankel(n: usize, x: f64) -> (f64, f64) {
    let mut p = 1.0;
    let mut q = 0.0;
    let mut term = 1.0;
    for k in 1..=80 {
        let factor =
            (4.0 * (n as f64).powi(2) - ((2 * k - 1) as f64).powi(2)) / (8.0 * x * k as f64);
        if factor.abs() >= 1.0 {
            break;
        }
        term *= factor;
        let signed = if k % 4 >= 2 { -term } else { term };
        if k % 2 == 0 {
            p += signed;
        } else {
            q += signed;
        }
        if term.abs() <= f64::EPSILON {
            break;
        }
    }
    let (sx, cx) = x.sin_cos();
    let (sin, cos) = if n == 0 {
        ((sx - cx) * FRAC_1_SQRT_2, (sx + cx) * FRAC_1_SQRT_2)
    } else {
        (-(sx + cx) * FRAC_1_SQRT_2, (sx - cx) * FRAC_1_SQRT_2)
    };
    let scale = (2.0 / PI).sqrt() / x.sqrt();
    (scale * (p * cos - q * sin), scale * (p * sin + q * cos))
}

fn j_anchor(n: usize, x: f64) -> f64 {
    if x <= 7.0 {
        j_series(n, x)
    } else if x >= 18.0 {
        hankel(n, x).0
    } else {
        integrate(|t| (n as f64 * t - x * t.sin()).cos(), PI, 64) / PI
    }
}

fn y_anchor(n: usize, x: f64) -> f64 {
    if x >= 18.0 {
        return hankel(n, x).1;
    }
    if x >= 3.0 {
        let oscillatory = integrate(|t| (x * t.sin() - n as f64 * t).sin(), PI, 64);
        let tail = integrate(
            |t| {
                let shape = if n == 0 { 2.0 } else { 2.0 * t.sinh() };
                shape * (-x * t.sinh()).exp()
            },
            (48.0 / x).asinh(),
            64,
        );
        return (oscillatory - tail) / PI;
    }
    const EULER: f64 = 0.577_215_664_901_532_9;
    let squared = (x / 2.0).powi(2);
    let mut harmonic = 0.0;
    let mut term = 1.0;
    let mut correction = 0.0;
    let mut derivative = 0.0;
    for k in 1..=32 {
        harmonic += 1.0 / k as f64;
        term *= -squared / (k as f64).powi(2);
        correction -= harmonic * term;
        derivative -= 2.0 * k as f64 * harmonic * term / x;
    }
    let log = x.ln() - 2.0_f64.ln() + EULER;
    (2.0 / PI)
        * if n == 0 {
            log * j_series(0, x) + correction
        } else {
            log * j_series(1, x) - j_series(0, x) / x - derivative
        }
}

fn modified_asymptotic(n: f64, x: f64, first_kind: bool) -> f64 {
    let mut term = 1.0;
    let mut sum = 1.0;
    for k in 1..=80 {
        let factor =
            (2.0 * n - (2 * k - 1) as f64) * (2.0 * n + (2 * k - 1) as f64) / (8.0 * k as f64) / x;
        if factor.abs() >= 1.0 {
            break;
        }
        term *= if first_kind { -factor } else { factor };
        sum += term;
        if term.abs() <= f64::EPSILON {
            break;
        }
    }
    sum
}

fn modified_i(n: f64, x: f64) -> f64 {
    if x >= 2.0 * n + 1500.0 {
        return f64::INFINITY;
    }
    if x > 25.0_f64.max(n * n) {
        let log = x - 0.5 * x.ln() - HALF_LOG_TAU;
        return (log + modified_asymptotic(n, x, true).ln()).exp();
    }
    let mut log_term = n * (x.ln() - 2.0_f64.ln()) - log_gamma(n + 1.0);
    let mut log_max = log_term;
    let mut sum = 1.0;
    let squared = (x / 2.0).powi(2);
    for k in 1..=50_000 {
        let ratio = squared / (k as f64 * (n + k as f64));
        log_term += ratio.ln();
        if log_term > log_max {
            sum *= (log_max - log_term).exp();
            log_max = log_term;
        }
        let contribution = (log_term - log_max).exp();
        sum += contribution;
        if ratio < 1.0 && contribution <= f64::EPSILON * sum {
            break;
        }
    }
    (log_max + sum.ln()).exp()
}

fn scaled_k(n: f64, x: f64) -> f64 {
    if x >= 24.0 {
        return (PI / 2.0).sqrt() / x.sqrt() * modified_asymptotic(n, x, false);
    }
    let limit = if x < 1.0 {
        5.0 - x.ln()
    } else {
        (50.0 / x + 1.0).acosh()
    };
    let log_x = x.ln();
    let normalize = -n * log_x.min(0.0);
    let integral = integrate(
        |t| {
            // Compute x cosh(t) without overflowing for subnormal x.
            let plus = (log_x + t - 2.0_f64.ln()).exp();
            let minus = x * (-t).exp() / 2.0;
            let scale = x - plus - minus - normalize;
            0.5 * (scale + n * t).exp() + 0.5 * (scale - n * t).exp()
        },
        limit,
        32,
    );
    (integral.ln() + normalize).exp()
}

fn bessel(kind: u8, order: i32, argument: f64) -> f64 {
    let n = order.unsigned_abs() as usize;
    let x = argument.abs();
    if x == 0.0 {
        return if n == 0 { 1.0 } else { 0.0 };
    }
    let value = match kind {
        b'J' if n <= 1 => j_anchor(n, x),
        b'J' if x <= 7.0 || x * x <= n as f64 => j_series(n, x),
        b'J' if x >= n as f64 => upward(n, x, j_anchor(0, x), j_anchor(1, x), -1.0),
        b'J' => {
            let start = n + 32 + (40.0 * n as f64).sqrt() as usize;
            let (mut current, mut next, mut target) = (1.0, 0.0, 0.0);
            for k in (1..=start).rev() {
                if k == n {
                    target = current;
                }
                (current, next) = (2.0 * k as f64 / x * current - next, current);
                if current.abs() > 1e150 {
                    current *= 1e-150;
                    next *= 1e-150;
                    target *= 1e-150;
                }
            }
            if current.abs() > next.abs() {
                target / current * j_anchor(0, x)
            } else {
                target / next * j_anchor(1, x)
            }
        }
        b'Y' => upward(n, x, y_anchor(0, x), y_anchor(1, x), -1.0),
        b'I' => modified_i(n as f64, x),
        _ if x > 2.0 * n as f64 + 1500.0 => 0.0,
        _ => {
            let (mut previous, mut current) = (scaled_k(0.0, x).ln(), scaled_k(1.0, x).ln());
            for k in 1..n {
                if current.is_infinite() {
                    return f64::INFINITY;
                }
                let term = (2.0 * k as f64).ln() - x.ln() + current;
                let top = previous.max(term);
                (previous, current) = (current, top + (-(previous - term).abs()).exp().ln_1p());
            }
            ((if n == 0 { previous } else { current }) - x).exp()
        }
    };
    let reverse_order = order < 0 && matches!(kind, b'J' | b'Y');
    if n % 2 == 1 && (reverse_order != (argument < 0.0)) {
        -value
    } else {
        value
    }
}

fn upward(n: usize, x: f64, mut a: f64, mut b: f64, sign: f64) -> f64 {
    if n == 0 {
        return a;
    }
    for k in 1..n {
        if b.is_infinite() {
            return b;
        }
        let next = (2.0 * k as f64 / x) * b + sign * a;
        (a, b) = (b, next);
    }
    b
}

fn airy(x: f64, second_kind: bool) -> f64 {
    let mut value = if second_kind {
        0.614_926_627_446_000_7
    } else {
        0.355_028_053_887_817_2
    };
    let mut slope = if second_kind {
        0.448_288_357_353_826_36
    } else {
        -0.258_819_403_792_806_8
    };
    let z = (2.0 / 3.0) * x.abs().sqrt() * x.abs();
    if x > 4.0 {
        let factor = (x / 3.0).sqrt();
        return if second_kind {
            factor * (modified_i(1.0 / 3.0, z) + modified_i(-1.0 / 3.0, z))
        } else {
            factor / PI * scaled_k(1.0 / 3.0, z) * (-z).exp()
        };
    }
    if x < -4.0 && z >= 20.0 {
        let mut term = 1.0;
        let (mut p, mut q) = (1.0, 0.0);
        for k in 1..=80 {
            let kf = k as f64;
            let factor = (6.0 * kf - 5.0) * (6.0 * kf - 1.0) / (72.0 * kf) / z;
            if factor >= 1.0 {
                break;
            }
            term *= factor;
            let signed = if k % 4 >= 2 { -term } else { term };
            if k % 2 == 0 {
                p += signed;
            } else {
                q += signed;
            }
            if term < f64::EPSILON {
                break;
            }
        }
        let (sz, cz) = z.sin_cos();
        let (sin, cos) = ((sz + cz) * FRAC_1_SQRT_2, (cz - sz) * FRAC_1_SQRT_2);
        return if second_kind {
            p * cos + q * sin
        } else {
            p * sin - q * cos
        } / (PI.sqrt() * (-x).sqrt().sqrt());
    }
    // Analytic continuation of the Taylor series using y'' = x*y.
    let steps = (x.abs() * 4.0).ceil().max(1.0) as usize;
    let h = x / steps as f64;
    for k in 0..steps {
        let center = k as f64 * h;
        let (mut a, mut b, mut c) = (0.0, value, slope);
        let mut power = h;
        value += h * slope;
        for n in 2..=24 {
            let next = (center * b + a) / (n * (n - 1)) as f64;
            slope += n as f64 * power * next;
            power *= h;
            value += power * next;
            (a, b, c) = (b, c, next);
        }
    }
    value
}

#[cfg(test)]
mod tests {
    use crate::math::{Env, eval, parse_expr};

    #[test]
    fn special_functions_match_reference_values() {
        let env = Env::standard();
        for (expr, expected, tolerance) in [
            ("Γ(5)", 24.0, 0.0),
            ("Γ(0.5)", std::f64::consts::PI.sqrt(), 1e-13),
            ("Γ(-0.5)", -2.0 * std::f64::consts::PI.sqrt(), 1e-13),
            ("lnΓ(5)", 24.0_f64.ln(), 1e-13),
            ("erf(1)", 0.842_700_792_949_714_9, 1e-12),
            ("erfc(8)", 1.122_429_717_298_292_8e-29, 1e-41),
            ("J0(0)", 1.0, 0.0),
            ("J0(2.4048255577)", 0.0, 1e-10),
            ("J1(20)", 0.066_833_124_175_850_05, 2e-13),
            ("Jn(20, 10)", 1.151_336_924_781_339_7e-5, 1e-15),
            ("Y0(1)", 0.088_256_964_215_676_97, 1e-12),
            ("Y1(4)", 0.397_925_710_557_1, 1e-12),
            ("I0(0)", 1.0, 0.0),
            ("K0(1)", 0.421_024_438_240_708_33, 1e-12),
            ("K1(1)", 0.601_907_230_197_234_6, 1e-12),
            ("Ai(0)", 0.355_028_053_887_817_2, 1e-12),
            ("Ai(5)", 0.000_108_344_428_136_074_4, 1e-14),
            ("Bi(-10)", -0.314_679_829_643_838_6, 1e-12),
            ("Leg(2, 0.3)", (3.0 * 0.3 * 0.3 - 1.0) / 2.0, 1e-14),
            ("Tcheb(3, 0.3)", 4.0 * 0.3_f64.powi(3) - 0.9, 1e-14),
            ("Jac(3, 0, 0, 0.3) - Leg(3, 0.3)", 0.0, 1e-14),
            ("ibeta(0.5, 2, 3)", 0.6875, 1e-13),
            ("DMS(DMS(-0.4))", -0.4, 1e-13),
            ("DMS(π/6)[0]", 30.0, 0.0),
            ("hhmmss(hhmmss(3661)) / s", 3661.0, 1e-13),
        ] {
            let actual = eval(&parse_expr(expr).unwrap(), &env)
                .unwrap()
                .scalar()
                .unwrap();
            assert!(
                (actual - expected).abs() <= tolerance,
                "{expr}: {actual} vs {expected}"
            );
        }
    }
}
