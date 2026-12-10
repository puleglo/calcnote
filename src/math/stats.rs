use super::special_fn::{beta_ratio, beta_ratios, error_ratios, gamma_ratios, log_beta, log_gamma};
use super::{Matrix, NODIM, Value, dims_eq, is_dimless};
use std::cell::Cell;
use std::f64::consts::{FRAC_1_SQRT_2, PI, TAU};

const MAX_SAMPLES: usize = 250_000;
const HALF_LOG_TAU: f64 = 0.918_938_533_204_672_7;

thread_local! {
    static RNG_STATE: Cell<u64> = const { Cell::new(0) };
}

pub(super) fn uniform() -> f64 {
    RNG_STATE.with(|state| {
        let next = state.get().wrapping_add(0x9e3779b97f4a7c15);
        state.set(next);
        let z = (next ^ (next >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        // Keep both endpoints open, including after rounding to f64.
        (((z ^ (z >> 31)) >> 12) as f64 + 0.5) * (1.0 / (1_u64 << 52) as f64)
    })
}

pub(super) fn call(name: &str, values: &[Value]) -> Option<Result<Value, String>> {
    match name {
        "mode" => return Some(mode(values)),
        "hist" | "histogram" => return Some(histogram(name, values)),
        "Seed" | "rnd" | "cnorm" => return Some(scalar_call(name, values)),
        "pbeta" => return Some(beta_cdf(values)),
        _ => {}
    }
    let (operation, family) = name.split_at_checked(1)?;
    if !matches!(operation, "d" | "p" | "q" | "r")
        || !matches!(
            family,
            "norm" | "unif" | "exp" | "weibull" | "t" | "chisq" | "F" | "binom" | "pois"
        )
    {
        return None;
    }
    Some((|| {
        let law = Distribution::from_args(family, values)?;
        if operation == "r" {
            let count = values[0].plain_scalar(name)?;
            if !(1.0..=MAX_SAMPLES as f64).contains(&count) || count.fract() != 0.0 {
                return Err(format!(
                    "{name} expects a sample count between 1 and {MAX_SAMPLES}"
                ));
            }
            let count = count as usize;
            let data = (0..count).map(|_| law.sample()).collect();
            return Ok(Value::Mat(Matrix::real(count, 1, data, NODIM)));
        }
        let x = values[0].plain_scalar(name)?;
        if x.is_nan() || (operation == "q" && !(0.0..=1.0).contains(&x)) {
            return Err(format!("{name}: invalid argument"));
        }
        Ok(Value::num(match operation {
            "d" => law.density(x),
            "p" => law.cdf(x),
            _ => law.quantile(x),
        }))
    })())
}

fn scalar_call(name: &str, values: &[Value]) -> Result<Value, String> {
    let [value] = values else {
        return Err(format!("{name} expects one argument"));
    };
    let x = value.plain_scalar(name)?;
    Ok(Value::num(match name {
        "Seed"
            if x.is_finite()
                && x.fract() == 0.0
                && (-2.0_f64.powi(63)..2.0_f64.powi(64)).contains(&x) =>
        {
            RNG_STATE.with(|state| state.set(if x < 0.0 { x as i64 as u64 } else { x as u64 }));
            x
        }
        "rnd" if x >= 0.0 && x.is_finite() => {
            let sample = x * uniform();
            if sample == x && x != 0.0 {
                x.next_down()
            } else {
                sample
            }
        }
        "cnorm" if !x.is_nan() => normal_cdf(x),
        _ => return Err(format!("{name}: invalid argument")),
    }))
}

fn finite_data(value: &Value) -> Result<Vec<f64>, String> {
    let data = value.real_vec()?;
    if data.is_empty() || data.iter().any(|x| !x.is_finite()) {
        Err("expected nonempty finite real data".into())
    } else {
        Ok(data)
    }
}

fn mode(values: &[Value]) -> Result<Value, String> {
    let [value] = values else {
        return Err("mode expects one vector or matrix".into());
    };
    let mut data = finite_data(value)?;
    data.sort_unstable_by(f64::total_cmp);
    let mut best = (0, data[0]);
    for group in data.chunk_by(|a, b| a == b) {
        if group.len() > best.0 {
            best = (group.len(), group[0]);
        }
    }
    Ok(Value::Num(best.1, value.dims()))
}

fn histogram(name: &str, values: &[Value]) -> Result<Value, String> {
    let [intervals, data] = values else {
        return Err(format!("{name} expects intervals and data"));
    };
    let samples = finite_data(data)?;
    let edges: Vec<f64> = match intervals {
        Value::Mat(m) if m.rows == 1 || m.cols == 1 => {
            let edges = finite_data(intervals)?;
            if edges.len() < 2
                || edges.windows(2).any(|p| p[0] >= p[1])
                || !dims_eq(&data.dims(), &m.dims)
            {
                return Err(
                    "histogram edges must be increasing and have the units of the data".into(),
                );
            }
            edges
        }
        _ => {
            let count = intervals.plain_scalar(name)?;
            if !(1.0..=125_000.0).contains(&count) || count.fract() != 0.0 {
                return Err("histogram bin count must be an integer between 1 and 125,000".into());
            }
            let min = samples.iter().copied().fold(f64::INFINITY, f64::min);
            let max = samples.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            (0..=count as usize)
                .map(|i| lerp(min, max, i as f64 / count))
                .collect()
        }
    };
    let count = edges.len() - 1;
    let mut bins = vec![0.0; count];
    for x in samples {
        if x < edges[0] || x > edges[count] {
            continue;
        }
        let bin = if edges[0] == edges[count] {
            0
        } else {
            (edges.partition_point(|edge| *edge <= x) - 1).min(count - 1)
        };
        bins[bin] += 1.0;
    }
    if name == "hist" {
        return Ok(Value::Mat(Matrix::real(count, 1, bins, NODIM)));
    }
    if !is_dimless(&data.dims()) {
        return Err(
            "histogram requires dimensionless data for its mixed midpoint and count columns".into(),
        );
    }
    let data = edges
        .windows(2)
        .zip(bins)
        .flat_map(|(e, count)| [lerp(e[0], e[1], 0.5), count])
        .collect();
    Ok(Value::Mat(Matrix::real(count, 2, data, NODIM)))
}

fn lerp(a: f64, b: f64, fraction: f64) -> f64 {
    (1.0 - fraction) * a + fraction * b
}

fn beta_cdf(values: &[Value]) -> Result<Value, String> {
    let [x, a, b] = values else {
        return Err("pbeta expects x, a, b".into());
    };
    let (x, a, b) = (
        x.plain_scalar("pbeta")?,
        a.plain_scalar("pbeta")?,
        b.plain_scalar("pbeta")?,
    );
    if x.is_nan() || !positive(a) || !positive(b) {
        return Err("pbeta: invalid argument or shape".into());
    }
    Ok(Value::num(beta_ratio(x, a, b)))
}

#[derive(Clone, Copy)]
enum Distribution {
    Normal(f64, f64),
    Uniform(f64, f64),
    Exponential(f64),
    Weibull(f64),
    Student(f64),
    ChiSquare(f64),
    Fisher(f64, f64),
    Binomial(f64, f64),
    Poisson(f64),
}

fn positive(x: f64) -> bool {
    x > 0.0 && x.is_finite()
}

impl Distribution {
    fn from_args(family: &str, values: &[Value]) -> Result<Self, String> {
        let arity = if matches!(family, "norm" | "unif" | "F" | "binom") {
            3
        } else {
            2
        };
        if values.len() != arity {
            return Err(format!("{family} distribution expects {arity} arguments"));
        }
        let a = values[1].plain_scalar(family)?;
        let b = if arity == 3 {
            values[2].plain_scalar(family)?
        } else {
            0.0
        };
        Ok(match family {
            "norm" if a.is_finite() && positive(b) => Self::Normal(a, b),
            "unif" if a.is_finite() && b.is_finite() && a < b => Self::Uniform(a, b),
            "exp" if positive(a) => Self::Exponential(a),
            "weibull" if positive(a) => Self::Weibull(a),
            "t" if positive(a) => Self::Student(a),
            "chisq" if positive(a) => Self::ChiSquare(a),
            "F" if positive(a) && positive(b) => Self::Fisher(a, b),
            "binom"
                if a.is_finite() && a >= 0.0 && a.fract() == 0.0 && (0.0..=1.0).contains(&b) =>
            {
                Self::Binomial(a, b)
            }
            "pois" if a.is_finite() && a >= 0.0 => Self::Poisson(a),
            _ => return Err(format!("{family} distribution: invalid parameters")),
        })
    }

    fn density(self, x: f64) -> f64 {
        if !x.is_finite() {
            return 0.0;
        }
        match self {
            Self::Normal(mean, sd) => {
                (-0.5 * ((x - mean) / sd).powi(2) - HALF_LOG_TAU - sd.ln()).exp()
            }
            Self::Uniform(a, b) if a <= x && x <= b => {
                let width = b - a;
                if width.is_finite() {
                    1.0 / width
                } else {
                    0.5 / (0.5 * b - 0.5 * a)
                }
            }
            Self::Exponential(rate) if x >= 0.0 => rate * (-rate * x).exp(),
            Self::Weibull(shape) if x > 0.0 => {
                (shape.ln() + (shape - 1.0) * x.ln() - x.powf(shape)).exp()
            }
            Self::Weibull(shape) if x == 0.0 => density_at_zero(shape, 1.0),
            Self::Student(d) => {
                let a = d / 2.0;
                let norm = -log_beta(a, 0.5) - 0.5 * d.ln();
                (norm - (a + 0.5) * (x / d.sqrt()).powi(2).ln_1p()).exp()
            }
            Self::ChiSquare(d) if x > 0.0 => {
                let a = d / 2.0;
                ((a - 1.0) * x.ln() - x / 2.0 - log_gamma(a) - a * 2.0_f64.ln()).exp()
            }
            Self::ChiSquare(d) if x == 0.0 => density_at_zero(d / 2.0, 0.5),
            Self::Fisher(d1, d2) if x > 0.0 => {
                let (a, b) = (d1 / 2.0, d2 / 2.0);
                let log_odds = d1.ln() - d2.ln() + x.ln();
                let (log_z, log_tail) = if log_odds > 0.0 {
                    let log_scale = (-log_odds).exp().ln_1p();
                    (-log_scale, -log_odds - log_scale)
                } else {
                    let log_scale = log_odds.exp().ln_1p();
                    (log_odds - log_scale, -log_scale)
                };
                (a * log_z + b * log_tail - log_beta(a, b) - x.ln()).exp()
            }
            Self::Fisher(d1, _) if x == 0.0 => density_at_zero(d1 / 2.0, 1.0),
            Self::Binomial(n, p) if integer_in(x, n) => {
                if p == 0.0 {
                    return f64::from(x == 0.0);
                }
                if p == 1.0 {
                    return f64::from(x == n);
                }
                (-log_beta(x + 1.0, n - x + 1.0) - (n + 1.0).ln()
                    + x * p.ln()
                    + (n - x) * (-p).ln_1p())
                .exp()
            }
            Self::Poisson(rate) if integer_in(x, f64::INFINITY) => {
                if rate == 0.0 {
                    return f64::from(x == 0.0);
                }
                (x * rate.ln() - rate - log_gamma(x + 1.0)).exp()
            }
            _ => 0.0,
        }
    }

    fn cdf(self, x: f64) -> f64 {
        if x == f64::NEG_INFINITY {
            return 0.0;
        }
        if x == f64::INFINITY {
            return 1.0;
        }
        match self {
            Self::Normal(mean, sd) => normal_cdf((x - mean) / sd),
            Self::Uniform(a, b) if a < x && x < b => {
                let width = b - a;
                if width.is_finite() {
                    (x - a) / width
                } else {
                    (0.5 * x - 0.5 * a) / (0.5 * b - 0.5 * a)
                }
            }
            Self::Uniform(_, b) => f64::from(x >= b),
            Self::Exponential(rate) => -(-rate * x.max(0.0)).exp_m1(),
            Self::Weibull(shape) => -(-x.max(0.0).powf(shape)).exp_m1(),
            Self::Student(d) => {
                let tail = student_tail(x.abs(), d);
                if x < 0.0 { tail } else { 1.0 - tail }
            }
            Self::ChiSquare(d) => gamma_ratios(d / 2.0, x.max(0.0) / 2.0).0,
            Self::Fisher(d1, d2) if x > 0.0 => fisher_ratios(x, d1, d2).0,
            Self::Binomial(n, p) if x >= 0.0 => {
                if x >= n || p == 0.0 {
                    return 1.0;
                }
                let k = x.floor();
                if p < 0.5 {
                    beta_ratios(p, k + 1.0, n - k).1
                } else {
                    beta_ratio(1.0 - p, n - k, k + 1.0)
                }
            }
            Self::Poisson(rate) if x >= 0.0 => gamma_ratios(x.floor() + 1.0, rate).1,
            _ => 0.0,
        }
    }

    fn quantile(self, p: f64) -> f64 {
        match self {
            Self::Normal(mean, sd) => sd.mul_add(normal_quantile(p), mean),
            Self::Uniform(a, b) => lerp(a, b, p),
            Self::Exponential(rate) => -(-p).ln_1p() / rate,
            Self::Weibull(shape) => (-(-p).ln_1p()).powf(1.0 / shape),
            Self::Student(d) => {
                if p == 0.5 {
                    return 0.0;
                }
                let target = p.min(1.0 - p);
                if target == 0.0 {
                    return f64::INFINITY.copysign(p - 0.5);
                }
                if d == 1.0 {
                    return (1.0 / (PI * target).tan()).copysign(p - 0.5);
                }
                positive_quantile(1.0, |x| student_tail(x, d) <= target).copysign(p - 0.5)
            }
            Self::ChiSquare(d) => {
                if p == 0.0 {
                    return 0.0;
                }
                if p == 1.0 {
                    return f64::INFINITY;
                }
                positive_quantile(d, |x| {
                    let (lo, hi) = gamma_ratios(d / 2.0, x / 2.0);
                    if p <= 0.5 { lo >= p } else { hi <= 1.0 - p }
                })
            }
            Self::Fisher(d1, d2) => {
                if p == 0.0 {
                    return 0.0;
                }
                if p == 1.0 {
                    return f64::INFINITY;
                }
                positive_quantile(1.0, |x| {
                    let (lo, hi) = fisher_ratios(x, d1, d2);
                    if p <= 0.5 { lo >= p } else { hi <= 1.0 - p }
                })
            }
            Self::Binomial(n, probability) => {
                if p == 0.0 || probability == 0.0 {
                    return 0.0;
                }
                if p == 1.0 || probability == 1.0 {
                    return n;
                }
                integer_quantile(n, |x| self.cdf(x) >= p)
            }
            Self::Poisson(rate) => {
                if p == 0.0 || rate == 0.0 {
                    return 0.0;
                }
                if p == 1.0 {
                    return f64::INFINITY;
                }
                let mut hi = rate.ceil().max(1.0);
                while self.cdf(hi) < p && hi.is_finite() {
                    hi *= 2.0;
                }
                integer_quantile(hi, |x| self.cdf(x) >= p)
            }
        }
    }

    fn sample(self) -> f64 {
        match self {
            Self::Normal(mean, sd) => sd.mul_add(standard_sample(), mean),
            Self::Student(d) => standard_sample() / (gamma_sample(d / 2.0) * (2.0 / d)).sqrt(),
            Self::ChiSquare(d) => 2.0 * gamma_sample(d / 2.0),
            Self::Fisher(d1, d2) => (gamma_sample(d1 / 2.0) / d1) / (gamma_sample(d2 / 2.0) / d2),
            _ => self.quantile(uniform()),
        }
    }
}

fn integer_in(x: f64, n: f64) -> bool {
    x >= 0.0 && x <= n && x.fract() == 0.0
}

fn density_at_zero(shape: f64, when_one: f64) -> f64 {
    if shape < 1.0 {
        f64::INFINITY
    } else if shape == 1.0 {
        when_one
    } else {
        0.0
    }
}

fn normal_cdf(x: f64) -> f64 {
    0.5 * error_ratios(-x * FRAC_1_SQRT_2).1
}

fn normal_quantile(p: f64) -> f64 {
    if p == 0.0 {
        return f64::NEG_INFINITY;
    }
    if p == 1.0 {
        return f64::INFINITY;
    }
    if p == 0.5 {
        return 0.0;
    }
    let tail = p.min(1.0 - p);
    // Acklam's rational approximation, followed by Newton corrections in the lower tail.
    let polynomial = |x, coeffs: &[f64]| coeffs.iter().fold(0.0_f64, |sum, &c| sum.mul_add(x, c));
    let mut z = if tail < 0.02425 {
        let t = (-2.0 * tail.ln()).sqrt();
        polynomial(
            t,
            &[
                -7.784894002430293e-3,
                -0.3223964580411365,
                -2.400758277161838,
                -2.549732539343734,
                4.374664141464968,
                2.938163982698783,
            ],
        ) / polynomial(
            t,
            &[
                7.784695709041462e-3,
                0.3224671290700398,
                2.445134137142996,
                3.754408661907416,
                1.0,
            ],
        )
    } else {
        let q = tail - 0.5;
        let r = q * q;
        q * polynomial(
            r,
            &[
                -39.69683028665376,
                220.9460984245205,
                -275.9285104469687,
                138.3577518672690,
                -30.66479806614716,
                2.506628277459239,
            ],
        ) / polynomial(
            r,
            &[
                -54.47609879822406,
                161.5858368580409,
                -155.6989798598866,
                66.80131188771972,
                -13.28068155288572,
                1.0,
            ],
        )
    };
    if tail > 1e-300 {
        for _ in 0..2 {
            z -= (normal_cdf(z) - tail) / (-0.5 * z * z - HALF_LOG_TAU).exp();
        }
    } else {
        // Mills ratio in log space keeps the derivative usable for subnormal probabilities.
        for _ in 0..2 {
            let s = 1.0 / (z * z);
            let ratio = (1.0 + s * (-1.0 + s * (3.0 + s * (-15.0 + s * 105.0)))) / -z;
            let log_cdf = -0.5 * z * z - HALF_LOG_TAU + ratio.ln();
            z -= (log_cdf - tail.ln()) * ratio;
        }
    }
    z.abs().copysign(p - 0.5)
}

fn student_tail(x: f64, d: f64) -> f64 {
    if d == 1.0 {
        return (1.0 / x).atan() / PI;
    }
    let ratio = x / d.sqrt();
    let square = ratio * ratio;
    if square < 3.0 / (d + 2.0) {
        0.5 * beta_ratios(square / (1.0 + square), 0.5, d / 2.0).1
    } else {
        0.5 * beta_ratio(1.0 / (1.0 + square), d / 2.0, 0.5)
    }
}

pub(super) fn fisher_ratios(x: f64, d1: f64, d2: f64) -> (f64, f64) {
    let log_odds = x.ln() + d1.ln() - d2.ln();
    if log_odds >= 0.0 {
        let t = (-log_odds).exp();
        let (upper, lower) = beta_ratios(t / (1.0 + t), d2 / 2.0, d1 / 2.0);
        (lower, upper)
    } else {
        let t = log_odds.exp();
        beta_ratios(t / (1.0 + t), d1 / 2.0, d2 / 2.0)
    }
}

fn positive_quantile(initial: f64, passes: impl Fn(f64) -> bool) -> f64 {
    let mut hi = initial.max(f64::MIN_POSITIVE);
    let mut lo = 0.0;
    if passes(hi) {
        // Find a local bracket even when the answer is near zero.
        for _ in 0..1075 {
            let mid = hi * 0.5;
            if mid == 0.0 || !passes(mid) {
                lo = mid;
                break;
            }
            hi = mid;
        }
    } else {
        while !passes(hi) {
            lo = hi;
            hi *= 2.0;
            if hi.is_infinite() {
                hi = f64::MAX;
                if !passes(hi) {
                    return f64::INFINITY;
                }
                break;
            }
        }
    }
    for _ in 0..60 {
        let mid = lo + 0.5 * (hi - lo);
        if mid == lo || mid == hi {
            break;
        }
        if passes(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi
}

fn integer_quantile(mut hi: f64, passes: impl Fn(f64) -> bool) -> f64 {
    if !hi.is_finite() {
        return hi;
    }
    let mut lo = 0.0;
    while lo < hi {
        let mid = (lo + (hi - lo) * 0.5).floor();
        if mid == hi {
            break;
        }
        if passes(mid) {
            hi = mid;
        } else {
            let next = mid + 1.0;
            lo = if next > mid { next } else { mid.next_up() };
        }
    }
    hi
}

pub(super) fn standard_sample() -> f64 {
    (-2.0 * uniform().ln()).sqrt() * (TAU * uniform()).cos()
}

fn gamma_sample(shape: f64) -> f64 {
    let a = if shape < 1.0 { shape + 1.0 } else { shape };
    let d = a - 1.0 / 3.0;
    let c = 1.0 / (9.0 * d).sqrt();
    loop {
        let x = standard_sample();
        let v = 1.0 + c * x;
        if v <= 0.0 {
            continue;
        }
        let v = v.powi(3);
        let u = uniform();
        if u < 1.0 - 0.0331 * x.powi(4) || u.ln() < x * x / 2.0 + d * (1.0 - v + v.ln()) {
            return d
                * v
                * if shape < 1.0 {
                    uniform().powf(1.0 / shape)
                } else {
                    1.0
                };
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::math::{Env, Value, eval, parse_expr};

    #[test]
    fn statistics_histograms_and_seed() {
        let env = Env::standard();
        let calc = |source| eval(&parse_expr(source).unwrap(), &env).unwrap();
        assert_eq!(calc("mode([4, 2; 4, 3])").scalar().unwrap(), 4.0);
        let Value::Mat(counts) = calc("hist(2, [0; 1; 2; 3; 4])") else {
            panic!()
        };
        assert_eq!(counts.data, [2.0, 3.0]);
        let Value::Mat(histogram) = calc("histogram([0; 2; 5], [-1; 0; 2; 5; 6])") else {
            panic!()
        };
        assert_eq!((histogram.rows, histogram.cols), (2, 2));
        assert_eq!(histogram.data, [1.0, 1.0, 3.5, 2.0]);
        calc("Seed(42)");
        let first = calc("rnd(3)").scalar().unwrap();
        let second = calc("rnd(3)").scalar().unwrap();
        calc("Seed(42)");
        assert_eq!(first, calc("rnd(3)").scalar().unwrap());
        assert_eq!(second, calc("rnd(3)").scalar().unwrap());
        assert_ne!(first, second);
        let Value::Mat(sample) = calc("rbinom(3, 4, 1)") else {
            panic!()
        };
        assert_eq!(sample.data, [4.0; 3]);
    }

    #[test]
    fn distributions_and_quantiles() {
        let env = Env::standard();
        for (expr, expected) in [
            ("pnorm(1.96, 0, 1)", 0.975_002_104_851_779_5),
            ("qnorm(pnorm(2.7, 2, 3), 2, 3)", 2.7),
            ("qnorm(1e-20, 0, 1)", -9.262_340_089_798_409),
            ("qt(pt(-1.7, 10), 10)", -1.7),
            ("pt(1, 1)", 0.75),
            ("qchisq(pchisq(4.5, 4), 4)", 4.5),
            ("qchisq(0.95, 4)", 9.487_729_036_781_154),
            ("qF(pF(2.75, 4, 7), 4, 7)", 2.75),
            ("qF(0.95, 5, 10)", 3.325_834_530_413_011),
            ("dbinom(2, 4, 0.5)", 0.375),
            ("pbinom(2, 4, 0.5)", 0.6875),
            ("qbinom(0.65, 4, 0.5)", 2.0),
            ("dpois(2, 2)", 2.0 * (-2.0_f64).exp()),
            ("ppois(2, 2)", 5.0 * (-2.0_f64).exp()),
            ("qpois(0.6, 2)", 2.0),
            ("pbeta(0.5, 2, 3)", 0.6875),
            ("pweibull(qweibull(0.8, 2), 2)", 0.8),
            ("pexp(qexp(0.4, 3), 3)", 0.4),
            ("punif(qunif(0.6, -2, 4), -2, 4)", 0.6),
        ] {
            let actual = eval(&parse_expr(expr).unwrap(), &env)
                .unwrap()
                .scalar()
                .unwrap();
            assert!(
                (actual - expected).abs() < 1e-9,
                "{expr}: {actual} vs {expected}"
            );
        }
    }
}
