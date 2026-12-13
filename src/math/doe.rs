use rayon::prelude::*;

use super::{
    Env, Expr, Matrix, NODIM, Value, eval, is_dimless, named_call, sample_user_function, stats,
};

pub(super) fn call(name: &str, a: &[Value]) -> Option<Result<Value, String>> {
    if !matches!(
        name,
        "fullfact" | "fracfact" | "anova" | "pareto" | "boxplot" | "wave" | "iwave"
    ) {
        return None;
    }
    Some((|| {
        if name == "fracfact" {
            let [n, p] = a else {
                return Err("fracfact expects n, p".into());
            };
            return fraction(integer(n, "n", 2, 12)?, integer(p, "p", 1, 11)?);
        }
        let [v] = a else {
            return Err(format!("{name} expects one argument"));
        };
        match name {
            "fullfact" => full(v),
            "anova" => anova(v),
            "pareto" => pareto(v),
            "boxplot" => boxes(v),
            _ => wave(v, name == "iwave"),
        }
    })())
}

fn integer(v: &Value, label: &str, min: usize, max: usize) -> Result<usize, String> {
    let n = v.plain_scalar(label)?;
    if n.fract() == 0.0 && (min as f64..=max as f64).contains(&n) {
        Ok(n as usize)
    } else {
        Err(format!(
            "{label} must be an integer between {min} and {max}"
        ))
    }
}

fn matrix(v: &Value) -> Result<&Matrix, String> {
    match v {
        Value::Mat(m) if !m.is_complex() && m.cols > 0 && m.rows > 0 => Ok(m),
        _ => Err("expected a nonempty real matrix or vector".into()),
    }
}

fn output(rows: usize, cols: usize, data: Vec<f64>) -> Value {
    Value::Mat(Matrix::real(rows, cols, data, NODIM))
}

fn full(v: &Value) -> Result<Value, String> {
    if !matches!(v, Value::Mat(_)) {
        let n = integer(v, "number of factors", 1, 12)?;
        return Ok(two_level(n, &[]));
    }
    let m = matrix(v)?;
    if (m.rows > 1 && m.cols > 1) || !is_dimless(&m.dims) || m.len() > 256 {
        return Err("levels must be a dimensionless vector of up to 256 factors".into());
    }
    let levels = m
        .real_data()
        .iter()
        .map(|&x| integer(&Value::num(x), "level count", 1, 65_536))
        .collect::<Result<Vec<_>, _>>()?;
    let rows = levels
        .iter()
        .try_fold(1usize, |n, &k| n.checked_mul(k).filter(|n| *n <= 65_536))
        .ok_or("factorial design exceeds 65,536 rows")?;
    if rows * levels.len() > 250_000 {
        return Err("factorial design exceeds 250,000 elements".into());
    }
    let data = (0..rows)
        .flat_map(|i| {
            levels.iter().scan(i, |row, &k| {
                let level = *row % k;
                *row /= k;
                Some((level + 1) as f64)
            })
        })
        .collect();
    Ok(output(rows, levels.len(), data))
}

fn two_level(k: usize, masks: &[usize]) -> Value {
    let row_count = 1 << k;
    let data = (0usize..row_count)
        .flat_map(|i| {
            (0..k)
                .map(move |bit| if i & (1 << bit) == 0 { -1.0 } else { 1.0 })
                .chain(masks.iter().map(move |&m| {
                    if (m & !i).count_ones() % 2 == 0 {
                        1.0
                    } else {
                        -1.0
                    }
                }))
        })
        .collect();
    output(row_count, k + masks.len(), data)
}

fn fraction(n: usize, p: usize) -> Result<Value, String> {
    if p >= n {
        return Err("fracfact requires 1 ≤ p < n".into());
    }
    let k = n - p;
    let mut candidates: Vec<_> = (1usize..1 << k).filter(|m| m.count_ones() > 1).collect();
    candidates.sort_by_key(|m| (std::cmp::Reverse(m.count_ones()), *m));
    // For fractions with too few independent columns, repeat generators only after
    // all distinct nonconstant effects (including main effects) have been used.
    candidates.extend((0..k).map(|i| 1 << i));
    let mut selected: Vec<usize> = Vec::new();
    let mut span = vec![(0usize, 0u32)];
    for _ in 0..p {
        let mask = *candidates
            .iter()
            .max_by_key(|&&candidate| {
                let resolution = span
                    .iter()
                    .map(|&(mask, len)| (mask ^ candidate).count_ones() + len + 1)
                    .min()
                    .unwrap();
                (
                    !selected.contains(&candidate),
                    resolution,
                    candidate.count_ones(),
                    std::cmp::Reverse(candidate),
                )
            })
            .unwrap();
        selected.push(mask);
        span.extend_from_within(..);
        let half = span.len() / 2;
        for (sum, length) in &mut span[half..] {
            *sum ^= mask;
            *length += 1;
        }
    }
    Ok(two_level(k, &selected))
}

#[derive(Default)]
struct Moments {
    n: usize,
    mean: f64,
    ss: f64,
}
impl Moments {
    fn push(&mut self, x: f64) {
        self.n += 1;
        let delta = x - self.mean;
        self.mean += delta / self.n as f64;
        self.ss += delta * (x - self.mean);
    }
}

fn anova(v: &Value) -> Result<Value, String> {
    let m = matrix(v)?;
    if m.cols < 2 {
        return Err("anova requires at least two groups in columns".into());
    }
    let mut groups: Vec<_> = (0..m.cols).map(|_| Moments::default()).collect();
    let mut all = Moments::default();
    for row in m.real_data().chunks_exact(m.cols) {
        for (col, &x) in groups.iter_mut().zip(row) {
            if x.is_nan() {
                continue;
            }
            if !x.is_finite() {
                return Err("anova observations must be finite or NaN".into());
            }
            col.push(x);
            all.push(x);
        }
    }
    if groups.iter().any(|g| g.n == 0) || all.n <= m.cols {
        return Err(
            "anova requires observations in every group and positive residual degrees of freedom"
                .into(),
        );
    }
    let between = groups
        .iter()
        .map(|g| g.n as f64 * (g.mean - all.mean).powi(2))
        .sum::<f64>();
    let within = groups.iter().map(|g| g.ss).sum::<f64>().max(0.0);
    let df1 = (m.cols - 1) as f64;
    let df2 = (all.n - m.cols) as f64;
    let ms1 = between / df1;
    let ms2 = within / df2;
    let f = if ms1 == 0.0 && ms2 == 0.0 {
        0.0
    } else {
        ms1 / ms2
    };
    let p = stats::fisher_ratios(f, df1, df2).1;
    Ok(output(
        3,
        5,
        vec![
            between,
            df1,
            ms1,
            f,
            p,
            within,
            df2,
            ms2,
            0.0,
            0.0,
            between + within,
            df1 + df2,
            (between + within) / (df1 + df2),
            0.0,
            0.0,
        ],
    ))
}

enum Sample {
    Normal(f64, f64),
    Uniform(f64, f64),
    Triangular(f64, f64),
}
impl Sample {
    fn draw(&self) -> f64 {
        match *self {
            Self::Normal(a, b) => b.mul_add(stats::standard_sample(), a),
            Self::Uniform(a, b) => {
                let u = stats::uniform();
                (1.0 - u) * a + u * b
            }
            Self::Triangular(a, b) => {
                let u = stats::uniform();
                let t = if u <= 0.5 {
                    (u * 0.5).sqrt()
                } else {
                    1.0 - ((1.0 - u) * 0.5).sqrt()
                };
                (1.0 - t) * a + t * b
            }
        }
    }
}

pub(super) fn montecarlo(args: &[Expr], env: &Env) -> Result<Value, String> {
    let [f, spec, n] = args else {
        return Err("montecarlo expects f, specs, n".into());
    };
    let specs = eval(spec, env)?;
    let m = matrix(&specs)?;
    if !is_dimless(&m.dims) || !matches!(m.cols, 2 | 3) {
        return Err("specs must be a dimensionless k × 2 or k × 3 matrix".into());
    }
    let f = named_call(f, m.rows, env)?;
    let n = integer(&eval(n, env)?, "trial count", 1, 200_000)?;
    let samples = m
        .real_data()
        .chunks_exact(m.cols)
        .map(|r| {
            let (kind, a, b) = if r.len() == 2 {
                (0.0, r[0], r[1])
            } else {
                (r[0], r[1], r[2])
            };
            if a.is_finite() && b.is_finite() {
                match kind {
                    0.0 if b >= 0.0 => return Ok(Sample::Normal(a, b)),
                    1.0 if a < b => return Ok(Sample::Uniform(a, b)),
                    2.0 if a < b => return Ok(Sample::Triangular(a, b)),
                    _ => {}
                }
            }
            Err("invalid Monte Carlo distribution or parameters".to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    // Draw on the caller's seeded RNG before scheduling work, keeping inputs
    // and output order independent of Rayon's worker count and scheduling.
    let inputs: Vec<Vec<Value>> = (0..n)
        .map(|_| samples.iter().map(|spec| Value::num(spec.draw())).collect())
        .collect();
    let evaluate = |x: &Vec<Value>| sample_user_function(&f, x, env);
    let values = if n >= 256 {
        inputs.par_iter().map(evaluate).collect::<Result<Vec<_>, String>>()?
    } else {
        inputs.iter().map(evaluate).collect::<Result<Vec<_>, String>>()?
    };
    let dims = values[0].dims();
    let data = values.iter().map(|value| {
        if !super::dims_eq(&value.dims(), &dims) {
            return Err("Monte Carlo outputs must have matching units".into());
        }
        value.scalar()
    }).collect::<Result<Vec<_>, String>>()?;
    Ok(Value::Mat(Matrix::real(n, 1, data, dims)))
}

fn pareto(v: &Value) -> Result<Value, String> {
    let m = matrix(v)?;
    if !is_dimless(&m.dims) || (m.cols > 2 && m.rows > 1) {
        return Err("pareto expects frequencies or [category, count] columns".into());
    }
    let mut items: Vec<_> = if m.cols == 2 && m.rows > 1 {
        m.real_data().chunks_exact(2).map(|r| (r[0], r[1])).collect()
    } else {
        m.real_data()
            .iter()
            .enumerate()
            .map(|(i, &n)| ((i + 1) as f64, n))
            .collect()
    };
    if items
        .iter()
        .any(|(i, c)| !i.is_finite() || !c.is_finite() || *c < 0.0)
    {
        return Err("pareto requires finite categories and nonnegative counts".into());
    }
    items.sort_by(|a, b| b.1.total_cmp(&a.1));
    let scale = items[0].1;
    if scale == 0.0 {
        return Err("pareto requires a positive total count".into());
    }
    let total = items.iter().map(|(_, c)| c / scale).sum::<f64>();
    let mut cumulative = 0.0;
    let len = items.len();
    let data = items
        .into_iter()
        .enumerate()
        .flat_map(|(i, (id, count))| {
            let pct = (count / scale) / total * 100.0;
            cumulative += pct;
            [
                id,
                count,
                pct,
                if i + 1 == len {
                    100.0
                } else {
                    cumulative.min(100.0)
                },
            ]
        })
        .collect();
    Ok(output(len, 4, data))
}

fn boxes(v: &Value) -> Result<Value, String> {
    let m = matrix(v)?;
    let cols = if m.rows == 1 { 1 } else { m.cols };
    let mut data = vec![0.0; 5 * cols];
    for c in 0..cols {
        let mut sample: Vec<_> = m
            .real_data()
            .iter()
            .skip(c)
            .step_by(cols)
            .copied()
            .filter(|x| !x.is_nan())
            .collect();
        if sample.is_empty() || sample.iter().any(|x| !x.is_finite()) {
            return Err("boxplot requires finite observations in every group".into());
        }
        sample.sort_by(f64::total_cmp);
        for i in 0..5 {
            let pos = (sample.len() - 1) as f64 * i as f64 / 4.0;
            let f = pos.fract();
            data[i * cols + c] =
                (1.0 - f) * sample[pos.floor() as usize] + f * sample[pos.ceil() as usize];
        }
    }
    Ok(Value::Mat(Matrix::real(5, cols, data, m.dims)))
}

fn wave(v: &Value, inverse: bool) -> Result<Value, String> {
    let m = matrix(v)?;
    let n = m.len();
    if (m.rows > 1 && m.cols > 1) || n < 2 || !n.is_power_of_two() {
        return Err("wave and iwave require a vector of power-of-two length ≥ 2".into());
    }
    let sqrt3 = 3.0_f64.sqrt();
    let scale = 1.0 / (4.0 * 2.0_f64.sqrt());
    let low = [1.0 + sqrt3, 3.0 + sqrt3, 3.0 - sqrt3, 1.0 - sqrt3].map(|x| x * scale);
    let high = [low[3], -low[2], low[1], -low[0]];
    let mut data = m.real_data().clone();
    let mut work = vec![0.0; n];
    let levels = n.trailing_zeros().saturating_sub(1).max(1);
    for j in 0..levels {
        let level = if inverse { levels - 1 - j } else { j };
        let size = n >> level;
        let half = size / 2;
        work[..size].fill(0.0);
        for i in 0..half {
            for j in 0..4 {
                let k = (2 * i + j) % size;
                if inverse {
                    work[k] += low[j] * data[i] + high[j] * data[i + half];
                } else {
                    work[i] += low[j] * data[k];
                    work[i + half] += high[j] * data[k];
                }
            }
        }
        data[..size].copy_from_slice(&work[..size]);
    }
    Ok(Value::Mat(Matrix::real(m.rows, m.cols, data, m.dims)))
}

#[cfg(test)]
mod tests {
    use crate::{
        math::{Env, Value, eval, parse_expr},
        model::{self, Kind, Sheet},
    };

    #[test]
    fn env_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Env>();
    }

    #[test]
    fn parallel_monte_carlo_statistics_reproducibility_and_errors() {
        use std::sync::Arc;
        use crate::math::UserFunc;

        let mut env = Env::standard();
        env.funcs.insert("f".into(), Arc::new(UserFunc::new(
            vec!["x".into()], parse_expr("x").unwrap(), &env,
        )));
        let run = || {
            eval(&parse_expr("Seed(73)").unwrap(), &env).unwrap();
            let Value::Mat(m) = eval(
                &parse_expr("montecarlo(f, [5,2], 1000)").unwrap(), &env,
            ).unwrap() else { panic!("expected sample matrix") };
            m
        };
        let samples = run();
        assert_eq!((samples.rows, samples.cols), (1000, 1));
        assert_eq!(samples.real_data(), run().real_data());
        let data = samples.real_data();
        let mean = data.iter().sum::<f64>() / data.len() as f64;
        let std = (data.iter().map(|x| (x - mean).powi(2)).sum::<f64>()
            / (data.len() - 1) as f64).sqrt();
        assert!((mean - 5.0).abs() < 0.2, "mean: {mean}");
        assert!((std - 2.0).abs() < 0.2, "std: {std}");

        env.funcs.insert("bad".into(), Arc::new(UserFunc::new(
            vec!["x".into()], parse_expr("missing_variable").unwrap(), &env,
        )));
        assert!(eval(&parse_expr("montecarlo(bad, [5,2], 1000)").unwrap(), &env).is_err());
    }

    #[test]
    fn designs_statistics_wavelets_and_monte_carlo() {
        let env = Env::standard();
        let calc = |s: &str| {
            let Value::Mat(m) = eval(&parse_expr(s).unwrap(), &env).unwrap() else {
                panic!()
            };
            m
        };
        let m = calc("fullfact(3)");
        assert_eq!((m.rows, m.cols), (8, 3));
        assert_eq!(&m.real_data()[..6], &[-1.0, -1.0, -1.0, 1.0, -1.0, -1.0]);
        let m = calc("fullfact([2,3])");
        assert_eq!((m.rows, m.cols), (6, 2));
        let m = calc("fracfact(4,1)");
        assert_eq!((m.rows, m.cols), (8, 4));
        for row in m.real_data().chunks_exact(4) {
            assert_eq!(row[3], row[0] * row[1] * row[2]);
        }
        let m = calc("anova([1,4,7;2,5,8;3,6,9])");
        assert!((m.real_data()[3] - 27.0).abs() < 1e-10);
        assert!((m.real_data()[4] - 0.001).abs() < 1e-12);
        let p = calc("pareto([3;9;1])");
        assert_eq!(p.real_data()[0], 2.0);
        assert_eq!(p.real_data()[11], 100.0);
        assert!((p.real_data().chunks_exact(4).map(|r| r[2]).sum::<f64>() - 100.0).abs() < 1e-12);
        let b = calc("boxplot([1,2;3,4;5,6])");
        assert_eq!((b.rows, b.cols), (5, 2));
        assert_eq!(b.real_data(), [1., 2., 2., 3., 3., 4., 4., 5., 5., 6.]);
        let m = calc("iwave(wave([1;2;3;4;5;6;7;8;9;10;11;12;13;14;15;16]))");
        assert!(
            m.real_data()
                .iter()
                .enumerate()
                .all(|(i, &x)| (x - (i + 1) as f64).abs() < 1e-11)
        );
        let mut sheet = Sheet::default();
        for (i, s) in [
            "f(x,y) := x+y",
            "Seed(73)",
            "u := montecarlo(f, [1,0,1;2,2,4], 20)",
            "Seed(73)",
            "montecarlo(f, [1,0,1;2,2,4], 20)-u =",
        ]
        .iter()
        .enumerate()
        {
            sheet.add(Kind::Math, 0.0, i as f32 * 25.0, s);
        }
        let result = model::calculate(&sheet);
        for r in result.results.values() {
            assert!(r.error.is_none(), "{:?}", r.error);
        }
        assert!(
            result.results[&sheet.order()[4]]
                .shown
                .as_ref()
                .unwrap()
                .value
                .real_vec()
                .unwrap()
                .iter()
                .all(|x| *x == 0.0)
        );
    }
}
