use super::{Matrix, NODIM, Value, dims_eq, is_dimless};
use rand::{RngCore, SeedableRng};
use rand_pcg::Pcg64Mcg;
use statrs::distribution::{
    Binomial, ChiSquared, Continuous, ContinuousCDF, Discrete, DiscreteCDF, Exp, FisherSnedecor,
    Normal, Poisson, StudentsT, Uniform, Weibull,
};
use statrs::function::beta;
use std::cell::RefCell;
use rand_distr::Distribution as RandDistribution;

const MAX_SAMPLES: usize = 250_000;

thread_local! {
    static RNG_STATE: RefCell<Pcg64Mcg> = RefCell::new(Pcg64Mcg::seed_from_u64(0));
}

pub(super) fn uniform() -> f64 {
    RNG_STATE.with(|state| {
        // Open endpoints are needed by the logarithms in the sampling helpers.
        ((state.borrow_mut().next_u64() >> 12) as f64 + 0.5) / (1_u64 << 52) as f64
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
            RNG_STATE.with(|state| {
                *state.borrow_mut() =
                    Pcg64Mcg::seed_from_u64(if x < 0.0 { x as i64 as u64 } else { x as u64 })
            });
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
    Ok(Value::num(beta::beta_reg(a, b, x.clamp(0.0, 1.0))))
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
            Self::Normal(m, s) => Normal::new(m, s).unwrap().pdf(x),
            // Scaling avoids overflow for finite bounds whose difference is infinite.
            Self::Uniform(a, b) if !(b - a).is_finite() => {
                Uniform::new(a * 0.5, b * 0.5).unwrap().pdf(x * 0.5) * 0.5
            }
            Self::Uniform(a, b) => Uniform::new(a, b).unwrap().pdf(x),
            Self::Exponential(r) => Exp::new(r).unwrap().pdf(x),
            Self::Weibull(k) if x == 0.0 => density_at_zero(k, 1.0),
            Self::Weibull(k) => Weibull::new(k, 1.0).unwrap().pdf(x),
            Self::Student(d) => StudentsT::new(0.0, 1.0, d).unwrap().pdf(x),
            Self::ChiSquare(d) if x == 0.0 => density_at_zero(d / 2.0, 0.5),
            Self::ChiSquare(d) => ChiSquared::new(d).unwrap().pdf(x),
            Self::Fisher(d, _) if x == 0.0 => density_at_zero(d / 2.0, 1.0),
            Self::Fisher(a, b) => FisherSnedecor::new(a, b).unwrap().ln_pdf(x).exp(),
            Self::Binomial(n, p) if integer_in(x, n) => {
                if p == 0.0 {
                    return f64::from(x == 0.0);
                }
                if p == 1.0 {
                    return f64::from(x == n);
                }
                if n < u64::MAX as f64 {
                    Binomial::new(p, n as u64).unwrap().pmf(x as u64)
                } else {
                    // The language historically accepts integral f64 counts beyond u64.
                    (-beta::ln_beta(x + 1.0, n - x + 1.0) - (n + 1.0).ln()
                        + x * p.ln()
                        + (n - x) * (-p).ln_1p())
                    .exp()
                }
            }
            Self::Poisson(r) if integer_in(x, f64::INFINITY) => {
                if r == 0.0 {
                    return f64::from(x == 0.0);
                }
                if x < u64::MAX as f64 {
                    Poisson::new(r).unwrap().pmf(x as u64)
                } else {
                    (x * r.ln() - r - statrs::function::gamma::ln_gamma(x + 1.0)).exp()
                }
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
            Self::Normal(m, s) => Normal::new(m, s).unwrap().cdf(x),
            Self::Uniform(a, b) if !(b - a).is_finite() => {
                Uniform::new(a * 0.5, b * 0.5).unwrap().cdf(x * 0.5)
            }
            Self::Uniform(a, b) => Uniform::new(a, b).unwrap().cdf(x),
            Self::Exponential(r) => Exp::new(r).unwrap().cdf(x),
            Self::Weibull(k) => Weibull::new(k, 1.0).unwrap().cdf(x),
            Self::Student(d) => StudentsT::new(0.0, 1.0, d).unwrap().cdf(x),
            Self::ChiSquare(d) => ChiSquared::new(d).unwrap().cdf(x),
            Self::Fisher(a, b) => fisher_ratios(x, a, b).0,
            Self::Binomial(n, p) if x >= 0.0 => {
                if x >= n || p == 0.0 {
                    return 1.0;
                }
                if p == 1.0 {
                    return 0.0;
                }
                if n < u64::MAX as f64 {
                    Binomial::new(p, n as u64).unwrap().cdf(x.floor() as u64)
                } else {
                    beta::beta_reg(n - x.floor(), x.floor() + 1.0, 1.0 - p)
                }
            }
            Self::Poisson(r) if x >= 0.0 => {
                if r == 0.0 {
                    return 1.0;
                }
                if x < u64::MAX as f64 {
                    Poisson::new(r).unwrap().cdf(x.floor() as u64)
                } else {
                    statrs::function::gamma::gamma_ur(x.floor() + 1.0, r)
                }
            }
            _ => 0.0,
        }
    }

    fn quantile(self, p: f64) -> f64 {
        match self {
            Self::Normal(m, s) => Normal::new(m, s).unwrap().inverse_cdf(p),
            Self::Uniform(a, b) => {
                if !(b - a).is_finite() {
                    lerp(a, b, p)
                } else {
                    Uniform::new(a, b).unwrap().inverse_cdf(p)
                }
            }
            Self::Exponential(r) => Exp::new(r).unwrap().inverse_cdf(p),
            Self::Weibull(k) => Weibull::new(k, 1.0).unwrap().inverse_cdf(p),
            Self::Student(d) => StudentsT::new(0.0, 1.0, d).unwrap().inverse_cdf(p),
            Self::ChiSquare(d) => ChiSquared::new(d).unwrap().inverse_cdf(p),
            Self::Fisher(a, b) => FisherSnedecor::new(a, b).unwrap().inverse_cdf(p),
            Self::Binomial(n, probability) => {
                if p == 0.0 || probability == 0.0 {
                    return 0.0;
                }
                if p == 1.0 || probability == 1.0 {
                    return n;
                }
                integer_quantile(n, |x| self.cdf(x) >= p)
            }
            Self::Poisson(r) => {
                if p == 0.0 || r == 0.0 {
                    return 0.0;
                }
                if p == 1.0 {
                    return f64::INFINITY;
                }
                let mut hi = r.ceil().max(1.0);
                while self.cdf(hi) < p && hi.is_finite() {
                    hi *= 2.0;
                }
                integer_quantile(hi, |x| self.cdf(x) >= p)
            }
        }
    }

    fn sample(self) -> f64 {
        RNG_STATE.with(|state| {
            let rng = &mut *state.borrow_mut();
            match self {
                Self::Normal(a, b) => rand_distr::Normal::new(a, b).unwrap().sample(rng),
                Self::Uniform(a, b) => a + (b - a) * rand::Rng::r#gen::<f64>(rng),
                Self::Exponential(a) => rand_distr::Exp::new(a).unwrap().sample(rng),
                Self::Weibull(a) => rand_distr::Weibull::new(1.0, a).unwrap().sample(rng),
                Self::Student(a) => rand_distr::StudentT::new(a).unwrap().sample(rng),
                Self::ChiSquare(a) => rand_distr::ChiSquared::new(a).unwrap().sample(rng),
                Self::Fisher(a, b) => rand_distr::FisherF::new(a, b).unwrap().sample(rng),
                Self::Binomial(n, p) if n < u64::MAX as f64 => rand_distr::Binomial::new(n as u64, p).unwrap().sample(rng) as f64,
                Self::Poisson(0.0) => 0.0,
                Self::Poisson(a) => rand_distr::Poisson::new(a).unwrap().sample(rng),
                // Preserve support for trial counts beyond the sampler's u64 domain.
                _ => self.quantile(rand::Rng::r#gen::<f64>(rng)),
            }
        })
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
    Normal::new(0.0, 1.0).unwrap().cdf(x)
}

pub(super) fn fisher_ratios(x: f64, d1: f64, d2: f64) -> (f64, f64) {
    if x <= 0.0 {
        return (0.0, 1.0);
    }
    let log_odds = x.ln() + d1.ln() - d2.ln();
    // Evaluate each tail directly; subtraction loses DOE's small p values.
    let (z, tail) = if log_odds >= 0.0 {
        let t = (-log_odds).exp();
        (1.0 / (1.0 + t), t / (1.0 + t))
    } else {
        let t = log_odds.exp();
        (t / (1.0 + t), 1.0 / (1.0 + t))
    };
    (
        beta::beta_reg(d1 / 2.0, d2 / 2.0, z),
        beta::beta_reg(d2 / 2.0, d1 / 2.0, tail),
    )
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
    RNG_STATE.with(|state| rand_distr::StandardNormal.sample(&mut *state.borrow_mut()))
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
        assert_eq!(counts.real_data(), [2.0, 3.0]);
        let Value::Mat(histogram) = calc("histogram([0; 2; 5], [-1; 0; 2; 5; 6])") else {
            panic!()
        };
        assert_eq!((histogram.rows, histogram.cols), (2, 2));
        assert_eq!(histogram.real_data(), [1.0, 1.0, 3.5, 2.0]);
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
        assert_eq!(sample.real_data(), [4.0; 3]);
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

#[cfg(test)]
mod compatibility_tests {
    use super::*;

    #[test]
    fn endpoints_and_degenerate_laws() {
        for law in [
            Distribution::Normal(0.0, 1.0),
            Distribution::Uniform(-1.0, 1.0),
            Distribution::Exponential(2.0),
            Distribution::Weibull(2.0),
            Distribution::Student(5.0),
            Distribution::ChiSquare(4.0),
            Distribution::Fisher(4.0, 7.0),
            Distribution::Binomial(4.0, 0.5),
            Distribution::Poisson(2.0),
        ] {
            assert_eq!(law.cdf(f64::NEG_INFINITY), 0.0);
            assert_eq!(law.cdf(f64::INFINITY), 1.0);
            assert_eq!(law.density(f64::INFINITY), 0.0);
            assert!(!law.quantile(0.0).is_nan());
            assert!(!law.quantile(1.0).is_nan());
        }
        for law in [Distribution::Poisson(0.0), Distribution::Binomial(4.0, 0.0)] {
            assert_eq!(law.density(0.0), 1.0);
            assert_eq!(law.cdf(0.0), 1.0);
            assert_eq!(law.quantile(1.0), 0.0);
        }
        assert_eq!(Distribution::Binomial(4.0, 1.0).quantile(0.0), 0.0);
        assert_eq!(Distribution::Binomial(4.0, 1.0).density(4.0), 1.0);
        assert!(Distribution::Weibull(0.5).density(0.0).is_infinite());
        assert_eq!(Distribution::ChiSquare(2.0).density(0.0), 0.5);
    }

    #[test]
    fn negative_seed_mapping_and_open_uniform() {
        scalar_call("Seed", &[Value::num(-1.0)]).unwrap();
        let expected = Pcg64Mcg::seed_from_u64(u64::MAX).next_u64();
        assert_eq!(
            uniform(),
            ((expected >> 12) as f64 + 0.5) / (1_u64 << 52) as f64
        );
        for _ in 0..1000 {
            let u = uniform();
            assert!(u > 0.0 && u < 1.0);
        }
        assert!(scalar_call("Seed", &[Value::num(2.0_f64.powi(64))]).is_err());
        assert!(scalar_call("Seed", &[Value::num(-2.0_f64.powi(63))]).is_ok());
    }
}
