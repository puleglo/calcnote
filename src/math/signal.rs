//! Signal processing, normalized to cycles per sample. IIR columns are paired
//! numerator/denominator polynomials; analog powers descend, digital delays ascend.
use super::{Complex, Matrix, NODIM, Value};
use num_complex::Complex64 as Z;
use rustfft::FftPlanner;
use std::f64::consts::PI;
type R = Result<Value, String>;
thread_local! { static DEFAULT_WINDOW: std::cell::Cell<u8> = const { std::cell::Cell::new(0) }; }
fn err<T>(s: &str) -> Result<T, String> {
    Err(s.into())
}
fn scalar(v: &Value) -> Result<f64, String> {
    let x = v.plain_scalar("signal")?;
    if x.is_finite() {
        Ok(x)
    } else {
        err("expected finite scalar")
    }
}
fn count(v: &Value) -> Result<usize, String> {
    let x = scalar(v)?;
    if x >= 1. && x <= 1_000_000. && x.fract() == 0. {
        Ok(x as usize)
    } else {
        err("expected positive integer <= 1000000")
    }
}
fn mat(v: &Value) -> Result<&Matrix, String> {
    if let Value::Mat(m) = v {
        if !m.is_empty() {
            return Ok(m);
        }
    }
    err("expected nonempty array")
}
fn vec(v: &Value) -> Result<Vec<Z>, String> {
    let m = mat(v)?;
    if m.rows != 1 && m.cols != 1 {
        return err("expected vector");
    };
    Ok(m.complex_values().map(|z| Z::new(z.re, z.im)).collect())
}
fn out(x: Vec<Z>) -> Value {
    array(x.len(), 1, x)
}
fn array(r: usize, c: usize, x: Vec<Z>) -> Value {
    Value::Mat(Matrix::from_complex(
        r,
        c,
        x.into_iter().map(|z| Complex::new(z.re, z.im)),
        NODIM,
        false,
    ))
}
fn real(x: Vec<f64>) -> Value {
    Value::Mat(Matrix::real(x.len(), 1, x, NODIM))
}
fn fft(x: &mut [Z], inv: bool) {
    FftPlanner::new()
        .plan_fft(
            x.len(),
            if inv {
                rustfft::FftDirection::Inverse
            } else {
                rustfft::FftDirection::Forward
            },
        )
        .process(x);
    if inv {
        let n = x.len() as f64;
        for z in x {
            *z /= n;
        }
    }
}
fn conv(a: &[Z], b: &[Z]) -> Vec<Z> {
    if a.len().saturating_mul(b.len()) <= 4096 {
        let mut y = vec![Z::default(); a.len() + b.len() - 1];
        for (i, x) in a.iter().enumerate() {
            for (j, z) in b.iter().enumerate() {
                y[i + j] += x * z;
            }
        }
        return y;
    }

    let len = a.len() + b.len() - 1;
    let n = len.next_power_of_two();
    let mut x = vec![Z::default(); n];
    let mut y = x.clone();
    x[..a.len()].copy_from_slice(a);
    y[..b.len()].copy_from_slice(b);
    fft(&mut x, false);
    fft(&mut y, false);
    for (i, z) in x.iter_mut().enumerate() {
        *z *= y[i]
    }
    fft(&mut x, true);
    x.truncate(len);
    x
}
fn i0(x: f64) -> f64 {
    let (mut s, mut t) = (1., 1.);
    for k in 1..100 {
        t *= x * x / (4. * (k * k) as f64);
        s += t;
        if t < 1e-16 * s {
            break;
        }
    }
    s
}
fn window(name: &str, n: usize, a: f64) -> Vec<f64> {
    (0..n)
        .map(|k| {
            if n == 1 {
                return 1.;
            }
            let t = k as f64 / (n - 1) as f64;
            let q = 2. * PI * t;
            match name {
                "hanning" => 0.5 - 0.5 * q.cos(),
                "hamming" => 0.54 - 0.46 * q.cos(),
                "blackman" => 0.42 - 0.5 * q.cos() + 0.08 * (2. * q).cos(),
                "nuttall" => {
                    0.355768 - 0.487396 * q.cos() + 0.144232 * (2. * q).cos()
                        - 0.012604 * (3. * q).cos()
                }
                "bartlett" => 1. - (2. * t - 1.).abs(),
                "triangular" => {
                    1. - ((k as f64 - (n - 1) as f64 / 2.) / ((n + 1) as f64 / 2.)).abs()
                }
                "kaiser" => i0(a * (1. - (2. * t - 1.).powi(2)).max(0.).sqrt()) / i0(a),
                "gaussian" => (-0.5 * (a * (2. * t - 1.)).powi(2)).exp(),
                _ => {
                    let a = if name == "taprect" { 0.1 } else { a };
                    if a == 0. {
                        1.
                    } else if t < a / 2. {
                        0.5 * (1. - (2. * PI * t / a).cos())
                    } else if t > 1. - a / 2. {
                        0.5 * (1. - (2. * PI * (1. - t) / a).cos())
                    } else {
                        1.
                    }
                }
            }
        })
        .collect()
}
fn win(v: Option<&Value>, n: usize) -> Result<Vec<f64>, String> {
    match v {
        None => DEFAULT_WINDOW.with(|w| win(Some(&Value::num(w.get() as f64)), n)),
        Some(Value::Mat(_)) => {
            let x = vec(v.unwrap())?;
            if x.len() > n || x.iter().any(|z| z.im != 0.) {
                return err("invalid window vector");
            };
            let mut w = vec![0.; n];
            for (i, z) in x.iter().enumerate() {
                w[i] = z.re
            }
            Ok(w)
        }
        Some(v) => {
            let k = scalar(v)?;
            let name = match k as i32 {
                0 | 1 => return Ok(vec![1.; n]),
                2 => "taprect",
                3 => "triangular",
                4 => "hanning",
                5 => "hamming",
                6 => "blackman",
                7 => "nuttall",
                _ => return err("window index must be 0..7"),
            };
            Ok(window(name, n, 3.))
        }
    }
}
fn sections(v: &Value) -> Result<Vec<(Vec<Z>, Vec<Z>)>, String> {
    let m = mat(v)?;
    if m.rows == 1 || m.cols == 1 {
        return Ok(vec![(vec(v)?, vec![Z::new(1., 0.)])]);
    }
    if m.cols % 2 != 0 {
        return err("IIR requires paired columns");
    };
    let d: Vec<_> = m.complex_values().map(|z| Z::new(z.re, z.im)).collect();
    Ok((0..m.cols / 2)
        .map(|j| {
            (
                (0..m.rows).map(|i| d[i * m.cols + 2 * j]).collect(),
                (0..m.rows).map(|i| d[i * m.cols + 2 * j + 1]).collect(),
            )
        })
        .collect())
}
fn pack(s: Vec<(Vec<Z>, Vec<Z>)>) -> Value {
    let r = s.iter().map(|(b, a)| b.len().max(a.len())).max().unwrap();
    let c = s.len() * 2;
    let mut d = vec![Z::default(); r * c];
    for (j, (b, a)) in s.iter().enumerate() {
        for (i, z) in b.iter().enumerate() {
            d[i * c + 2 * j] = *z
        }
        for (i, z) in a.iter().enumerate() {
            d[i * c + 2 * j + 1] = *z
        }
    }
    array(r, c, d)
}
fn filter(mut x: Vec<Z>, h: &Value, n: usize) -> R {
    x.resize(n, Z::default());
    for (b, a) in sections(h)? {
        if a[0].norm() < 1e-30 {
            return err("zero leading denominator");
        };
        let mut y = vec![Z::default(); n];
        for i in 0..n {
            for j in 0..b.len().min(i + 1) {
                y[i] += b[j] * x[i - j]
            }
            for j in 1..a.len().min(i + 1) {
                let prev = y[i - j];
                y[i] -= a[j] * prev
            }
            y[i] /= a[0]
        }
        x = y
    }
    Ok(out(x))
}
fn polyadd(a: &mut Vec<Z>, b: &[Z], s: Z) {
    a.resize(a.len().max(b.len()), Z::default());
    for (i, z) in b.iter().enumerate() {
        a[i] += s * z
    }
}
fn power(p: &[Z], n: usize) -> Vec<Z> {
    let mut a = vec![Z::new(1., 0.)];
    for _ in 0..n {
        a = conv(&a, p)
    }
    a
}
// Substitute a rational polynomial into descending analog coefficients.
fn subst(p: &[Z], u: &[Z], v: &[Z], degree: usize) -> Vec<Z> {
    let mut r = vec![];
    for (i, z) in p.iter().enumerate() {
        polyadd(
            &mut r,
            &conv(
                &power(u, p.len() - 1 - i),
                &power(v, degree - (p.len() - 1 - i)),
            ),
            *z,
        )
    }
    r
}
pub(super) fn call(name: &str, v: &[Value]) -> Option<R> {
    if matches!(name,"phasecor"|"idwavelet"|"dwavelet"|"remez") {return Some(p7b(name,v));}
    if name == "setwindow" {return Some((|| {
        if v.len()!=1 {return err("setwindow expects index");}
        let k=scalar(&v[0])?;if k.fract()!=0. || !(0. ..=7.).contains(&k) {return err("window index must be 0..7");}
        DEFAULT_WINDOW.with(|w|w.set(k as u8));Ok(Value::num(k))
    })());}
    if name == "phase" {
        return Some((|| {
            let [x] = v else { return err("phase expects one argument"); };
            super::map_complex(x, NODIM, |z| Complex::new(z.arg(), 0.))
        })());
    }
    if name == "mag" {
        return Some((|| {
            let [x] = v else {
                return err("mag expects one argument");
            };
            Ok(match x {
                Value::Mat(m) => Value::Mat(Matrix::real(
                    m.rows,
                    m.cols,
                    m.complex_values().map(|z| z.abs()).collect(),
                    m.dims,
                )),
                Value::Complex(r, i, d) => Value::Num(r.hypot(*i), *d),
                Value::Num(x, d) => Value::Num(x.abs(), *d),
                _ => return err("mag expects numeric data"),
            })
        })());
    }
    if name == "timefreq" {
        return Some(timefreq(v));
    }
    let arity = match name {
        "hanning" | "hamming" | "blackman" | "bartlett" | "nuttall" | "triangular" | "taprect"
        | "butter" | "whiten" | "gaussn" | "recenter" | "dht" | "idht" | "ccepstrum" => (1, 1),
        "costaper" | "kaiser" | "gaussian" | "cheby1" | "iirlow" | "iirhigh" | "convol"
        | "twodconvol" | "lcorr" | "correl" | "correl2d" | "covar" | "movavg" | "quantize"
        | "walsh" | "interpolate" | "burg" => (2, 2),
        "bessel" => (1, 2),
        "gain" => (2, 2),
        "cheby2" | "response" | "iirpass" | "iirstop" => (3, 3),
        "lowpass" | "highpass" | "fftfilt" => (2, 3),
        "bandpass" | "bandstop" | "multirate" | "pspectrum" => (3, 4),
        "stft" => (1, 4),
        _ => return None,
    };
    Some((|| {
        if v.len() < arity.0 || v.len() > arity.1 {
            return err("wrong number of signal arguments");
        }
        match name {
            "hanning" | "hamming" | "blackman" | "bartlett" | "nuttall" | "triangular"
            | "taprect" | "costaper" | "kaiser" | "gaussian" => {
                let n = count(&v[0])?;
                let a = if v.len() > 1 { scalar(&v[1])? } else { 0. };
                if (name == "costaper" && !(0. ..=1.).contains(&a))
                    || ((name == "kaiser" || name == "gaussian") && a < 0.)
                {
                    return err("invalid window parameter");
                };
                Ok(real(window(name, n, a)))
            }
            "convol" | "lcorr" | "correl" | "covar" => {
                if name == "convol" || name == "correl" {
                    let a = mat(&v[0])?;
                    let b = mat(&v[1])?;
                    if (a.rows > 1 && a.cols > 1) || (b.rows > 1 && b.cols > 1) {
                        return call(
                            if name == "convol" {
                                "twodconvol"
                            } else {
                                "correl2d"
                            },
                            v,
                        )
                        .unwrap();
                    }
                }
                let mut x = vec(&v[0])?;
                let mut y = vec(&v[1])?;
                if name == "lcorr" && (x.len() != y.len() || x.iter().chain(&y).any(|z| z.im != 0.))
                {
                    return err("lcorr requires equal-length real vectors");
                };
                if name == "covar" || name == "lcorr" {
                    let a = x.iter().sum::<Z>() / x.len() as f64;
                    let b = y.iter().sum::<Z>() / y.len() as f64;
                    for z in &mut x {
                        *z -= a
                    }
                    for z in &mut y {
                        *z -= b
                    }
                }
                if name == "lcorr" {
                    let norm = (x.iter().map(|z| z.norm_sqr()).sum::<f64>()
                        * y.iter().map(|z| z.norm_sqr()).sum::<f64>())
                    .sqrt();
                    if norm == 0. {
                        return err("lcorr requires nonconstant signals");
                    }
                    return Ok(real(
                        (0..x.len())
                            .map(|lag| {
                                (lag..x.len()).map(|i| x[i - lag].re * y[i].re).sum::<f64>() / norm
                            })
                            .collect(),
                    ));
                }
                let offset = y.len() - 1;
                if name != "convol" {
                    y = y.into_iter().rev().map(|z| z.conj()).collect()
                }
                let mut result = conv(&x, &y);
                if name != "convol" {
                    result.rotate_left(offset)
                }
                Ok(out(result))
            }
            "twodconvol" | "correl2d" => {
                let a = mat(&v[0])?;
                let b = mat(&v[1])?;
                let r = a.rows + b.rows - 1;
                let c = a.cols + b.cols - 1;
                if r.checked_mul(c).unwrap_or(usize::MAX) > 1_000_000 {
                    return err("output too large");
                };
                let x: Vec<_> = a.complex_values().collect();
                let y: Vec<_> = b.complex_values().collect();
                let mut z = vec![Z::default(); r * c];
                for i in 0..a.rows {
                    for j in 0..a.cols {
                        for k in 0..b.rows {
                            for l in 0..b.cols {
                                let q = if name == "correl2d" {
                                    y[(b.rows - 1 - k) * b.cols + b.cols - 1 - l].conj()
                                } else {
                                    y[k * b.cols + l]
                                };
                                let p = x[i * a.cols + j];
                                z[(i + k) * c + j + l] += Z::new(p.re, p.im) * Z::new(q.re, q.im)
                            }
                        }
                    }
                }
                Ok(array(r, c, z))
            }
            "recenter" => {
                let m = mat(&v[0])?;
                Ok(Value::Mat(Matrix::from_complex(m.rows, m.cols,
                    (0..m.rows).flat_map(|r| (0..m.cols).map(move |c|
                        m.at(((r + m.rows.div_ceil(2)) % m.rows) * m.cols
                            + (c + m.cols.div_ceil(2)) % m.cols))), m.dims, false)))
            }
            "response" | "fftfilt" => {
                let x = vec(&v[0])?;
                let n = if v.len() == 3 { count(&v[2])? } else { x.len() };
                if name == "fftfilt" {
                    let h = vec(&v[1])?;
                    let mut y = conv(&x, &h);
                    y.resize(n, Z::default());
                    Ok(out(y))
                } else {
                    filter(x, &v[1], n)
                }
            }
            "gain" => {
                let s = sections(&v[0])?;
                let eval = |f: f64| {
                    let z = Z::from_polar(1., -2. * PI * f);
                    s.iter()
                        .map(|(b, a)| {
                            let p =
                                |x: &Vec<Z>| x.iter().rev().fold(Z::default(), |r, c| r * z + c);
                            p(b) / p(a)
                        })
                        .product::<Z>()
                };
                if let Value::Mat(m) = &v[1] {
                    let f = vec(&v[1])?;
                    Ok(array(
                        m.rows,
                        m.cols,
                        f.iter().map(|z| eval(z.re)).collect(),
                    ))
                } else {
                    let z = eval(scalar(&v[1])?);
                    Ok(Value::Complex(z.re, z.im, NODIM))
                }
            }
            "movavg" => {
                let x = vec(&v[0])?;
                let n = count(&v[1])?;
                let h = real(vec![1. / n as f64; n]);
                let len = x.len();
                filter(x, &h, len)
            }
            "whiten" | "gaussn" => {
                let n = count(&v[0])?;
                Ok(real(
                    (0..n)
                        .map(|_| {
                            if name == "whiten" {
                                2. * super::stats::uniform() - 1.
                            } else {
                                (-2. * super::stats::uniform().ln()).sqrt()
                                    * (2. * PI * super::stats::uniform()).cos()
                            }
                        })
                        .collect(),
                ))
            }
            "quantize" => {
                let shape = mat(&v[0])?;
                let x: Vec<Z> = shape.complex_values().map(|z| Z::new(z.re, z.im)).collect();
                let n = count(&v[1])?;
                if x.iter().any(|z| z.im != 0.) {
                    return err("quantize requires real input");
                };
                let lo = x.iter().map(|z| z.re).fold(f64::INFINITY, f64::min);
                let hi = x.iter().map(|z| z.re).fold(f64::NEG_INFINITY, f64::max);
                let d = (hi - lo) / (n.max(2) - 1) as f64;
                Ok(Value::Mat(Matrix::real(
                    shape.rows,
                    shape.cols,
                    x.iter()
                        .map(|z| {
                            if d == 0. || n == 1 {
                                lo
                            } else {
                                lo + ((z.re - lo) / d).round() * d
                            }
                        })
                        .collect(),
                    NODIM,
                )))
            }
            "walsh" => {
                let order = scalar(&v[0])?;
                if !(0. ..=12.).contains(&order) || order.fract() != 0. {
                    return err("Walsh order must be 0..12");
                }
                let n = 1usize << (order as usize);
                let k = scalar(&v[1])?;
                if k < 0. || k >= n as f64 || k.fract() != 0. {
                    return err("invalid Walsh index");
                }
                let g = k as usize;
                Ok(real(
                    (0..n)
                        .map(|i| {
                            if (i & g).count_ones() % 2 == 0 {
                                1.
                            } else {
                                -1.
                            }
                        })
                        .collect(),
                ))
            }
            "dht" | "idht" => {
                let mut x = vec(&v[0])?;
                if x.iter().any(|z| z.im != 0.) {
                    return err("Hartley transform requires real input");
                };
                fft(&mut x, false);
                let scale = if name == "idht" { x.len() as f64 } else { 1. };
                Ok(real(x.iter().map(|z| (z.re - z.im) / scale).collect()))
            }
            "ccepstrum" => {
                let mut x = vec(&v[0])?;
                fft(&mut x, false);
                let (mut prev, mut offset) = (0., 0.);
                for z in &mut x {
                    if z.norm() == 0. {
                        return err("cepstrum undefined at spectral zero");
                    };
                    let p = z.arg();
                    if p - prev > PI {
                        offset -= 2. * PI
                    } else if p - prev < -PI {
                        offset += 2. * PI
                    }
                    prev = p;
                    *z = Z::new(z.norm().ln(), p + offset)
                }
                fft(&mut x, true);
                Ok(out(x))
            }
            "lowpass" | "highpass" | "bandpass" | "bandstop" => {
                let band = name.starts_with("band");
                let f = scalar(&v[0])?;
                let g = if band { scalar(&v[1])? } else { f };
                if f <= 0. || g >= 0.5 || g < f {
                    return err("cutoffs require 0 < f1 <= f2 < 0.5");
                };
                let j = if band { 2 } else { 1 };
                let n = count(&v[j])?;
                let w = win(v.get(j + 1), n)?;
                let lp = |f: f64, t: f64| {
                    if t.abs() < 1e-12 {
                        2. * f
                    } else {
                        (2. * PI * f * t).sin() / (PI * t)
                    }
                };
                Ok(real(
                    (0..n)
                        .map(|i| {
                            let t = i as f64 - (n - 1) as f64 / 2.;
                            let delta = lp(0.5, t);
                            w[i] * match name {
                                "lowpass" => lp(f, t),
                                "highpass" => delta - lp(f, t),
                                "bandpass" => lp(g, t) - lp(f, t),
                                _ => delta - lp(g, t) + lp(f, t),
                            }
                        })
                        .collect(),
                ))
            }
            "interpolate" | "multirate" => {
                let x = vec(&v[0])?;
                let n = count(&v[1])?;
                let m = if name == "multirate" {
                    count(&v[2])?
                } else {
                    1
                };
                let len = x
                    .len()
                    .checked_mul(n)
                    .filter(|l| *l <= 1_000_000)
                    .ok_or("resampled signal too large")?;
                let mut up = vec![Z::default(); len];
                for (i, z) in x.iter().enumerate() {
                    up[i * n] = *z
                }
                let f = if v.len() == 4 {
                    scalar(&v[3])?
                } else {
                    0.5 / n.max(m) as f64
                };
                if f <= 0. || f > 0.5 {
                    return err("invalid resampling cutoff");
                };
                let half = 16 * n.max(m);
                let h: Vec<_> = (0..=2 * half)
                    .map(|i| {
                        let t = i as f64 - half as f64;
                        Z::new(
                            n as f64
                                * if t == 0. {
                                    2. * f
                                } else {
                                    (2. * PI * f * t).sin() / (PI * t)
                                }
                                * (0.54 + 0.46 * (PI * t / half as f64).cos()),
                            0.,
                        )
                    })
                    .collect();
                let y = conv(&up, &h);
                Ok(out((0..len).step_by(m).map(|i| y[i + half]).collect()))
            }
            "stft" | "pspectrum" => {
                let x = vec(&v[0])?;
                let spectrum = name == "pspectrum";
                let n = if spectrum {
                    let parts = count(&v[1])?;
                    if parts > x.len() {
                        return err("too many subdivisions");
                    };
                    x.len() / parts
                } else if v.len() > 1 {
                    count(&v[1])?
                } else {
                    64
                };
                let step = if spectrum {
                    let r = scalar(&v[2])?;
                    if !(0. ..1.).contains(&r) {
                        return err("overlap must be in [0,1)");
                    };
                    ((n as f64 * (1. - r)) as usize).max(1)
                } else if v.len() > 2 {
                    count(&v[2])?
                } else {
                    (n / 2).max(1)
                };
                let w = win(v.get(3), n)?;
                let frames = if x.len() < n {
                    1
                } else {
                    1 + (x.len() - n) / step
                };
                if n * frames > 1_000_000 {
                    return err("STFT too large");
                };
                let mut d = vec![Z::default(); n * frames];
                for j in 0..frames {
                    let mut a: Vec<_> = (0..n)
                        .map(|i| x.get(j * step + i).copied().unwrap_or_default() * w[i])
                        .collect();
                    fft(&mut a, false);
                    for i in 0..n {
                        d[i * frames + j] = a[i]
                    }
                }
                if spectrum {
                    let energy = w.iter().map(|z| z * z).sum::<f64>();
                    if energy == 0. {
                        return err("zero energy window");
                    };
                    Ok(real(
                        (0..=n / 2)
                            .map(|i| {
                                (0..frames)
                                    .map(|j| d[i * frames + j].norm_sqr())
                                    .sum::<f64>()
                                    / (frames as f64 * energy)
                            })
                            .collect(),
                    ))
                } else {
                    Ok(array(n, frames, d))
                }
            }
            "burg" => {
                let x = vec(&v[0])?;
                let n = count(&v[1])?;
                if n >= x.len() {
                    return err("Burg order must be less than signal length");
                };
                let mut f = x.clone();
                let mut b = x;
                let mut a = vec![Z::new(1., 0.)];
                for k in 1..=n {
                    let num = (k..f.len()).map(|i| f[i] * b[i - 1].conj()).sum::<Z>();
                    let den = (k..f.len())
                        .map(|i| f[i].norm_sqr() + b[i - 1].norm_sqr())
                        .sum::<f64>();
                    if den == 0. {
                        return err("degenerate Burg input");
                    };
                    let r = -2. * num / den;
                    let old = a.clone();
                    a.push(r);
                    for i in 1..k {
                        a[i] = old[i] + r * old[k - i].conj()
                    }
                    for i in (k..f.len()).rev() {
                        let t = f[i];
                        f[i] += r * b[i - 1];
                        b[i] = b[i - 1] + r.conj() * t
                    }
                }
                Ok(out(a))
            }
            "butter" | "cheby1" | "cheby2" | "bessel" => prototype(name, v),
            "iirlow" | "iirhigh" | "iirpass" | "iirstop" => digital(name, v),
            _ => unreachable!(),
        }
    })())
}

fn analog_pack(mut s: Vec<(Vec<Z>, Vec<Z>)>) -> Value {
    let rows = s.iter().map(|(b, a)| b.len().max(a.len())).max().unwrap();
    for (b, a) in &mut s {
        for p in [b, a] {
            let mut q = vec![Z::default(); rows - p.len()];
            q.append(p);
            *p = q;
        }
    }
    pack(s)
}
fn prototype(name: &str, v: &[Value]) -> R {
    let n = count(&v[0])?;
    if n > if name == "bessel" { 35 } else { 200 } {
        return err("filter order too large");
    }
    let z = |x| Z::new(x, 0.);
    if name == "bessel" {
        let scale = if v.len() == 2 { scalar(&v[1])? } else { 1. };
        if scale <= 0. {
            return err("scale must be positive");
        };
        let mut a = vec![0.; n + 1];
        a[n] = 1.;
        for k in (0..n).rev() {
            a[k] = a[k + 1] * ((2 * n - k) * (k + 1)) as f64 / (2. * (n - k) as f64)
        }
        let dc = a[0];
        return Ok(analog_pack(vec![(
            vec![z(dc)],
            a.into_iter()
                .enumerate()
                .rev()
                .map(|(k, a)| z(a / scale.powi(k as i32)))
                .collect(),
        )]));
    }
    let e = if name == "cheby1" { scalar(&v[1])? } else { 1. };
    if e <= 0. {
        return err("ripple must be positive");
    };
    let scale = if name == "cheby2" { scalar(&v[1])? } else { 1. };
    let atten = if name == "cheby2" { scalar(&v[2])? } else { 2. };
    if name == "cheby2" && (scale <= 1. || atten <= 1.) {
        return err("Chebyshev II scale and attenuation must exceed one");
    }
    let mu = if name == "cheby2" {
        atten.acosh() / n as f64
    } else {
        (1. / e).asinh() / n as f64
    };
    let mut s = vec![];
    for k in 0..n.div_ceil(2) {
        let t = PI * (2 * k + 1) as f64 / (2 * n) as f64;
        let mut p = if name == "butter" {
            Z::new(-t.sin(), t.cos())
        } else {
            Z::new(-mu.sinh() * t.sin(), mu.cosh() * t.cos())
        };
        if name == "cheby2" {
            p = scale / p
        }
        let odd = k == n / 2;
        let a = if odd {
            vec![z(1.), z(-p.re)]
        } else {
            vec![z(1.), z(-2. * p.re), z(p.norm_sqr())]
        };
        let mut b = if name == "cheby2" && !odd {
            vec![z(1.), z(0.), z((scale / t.cos()).powi(2))]
        } else {
            vec![z(1.)]
        };
        let factor = a.last().unwrap().re / b.last().unwrap().re;
        for x in &mut b {
            *x *= factor
        }
        s.push((b, a));
    }
    if name == "cheby1" && n % 2 == 0 {
        for x in &mut s[0].0 {
            *x /= (1. + e * e).sqrt()
        }
    }
    Ok(analog_pack(s))
}
fn digital(name: &str, v: &[Value]) -> R {
    let f = scalar(&v[1])?;
    let g = if v.len() == 3 { scalar(&v[2])? } else { f };
    if f <= 0. || g >= 0.5 || g < f {
        return err("invalid cutoff frequencies");
    };
    let z = |x| Z::new(x, 0.);
    let w = (PI * f).tan();
    let h = (PI * g).tan();
    let minus = vec![z(1.), z(-1.)];
    let plus = vec![z(1.), z(1.)];
    let (u, t) = match name {
        "iirlow" => (minus.clone(), plus.iter().map(|x| *x * w).collect()),
        "iirhigh" => (plus.iter().map(|x| *x * w).collect(), minus.clone()),
        "iirpass" | "iirstop" => {
            let mut p = conv(&minus, &minus);
            polyadd(&mut p, &conv(&plus, &plus), z(w * h));
            let q = conv(&minus, &plus).iter().map(|x| *x * (h - w)).collect();
            if name == "iirpass" { (p, q) } else { (q, p) }
        }
        _ => unreachable!(),
    };
    let mut result = vec![];
    for (mut b, mut a) in sections(&v[0])? {
        while b.len() > 1 && b[0].norm() < 1e-14 {
            b.remove(0);
        }
        while a.len() > 1 && a[0].norm() < 1e-14 {
            a.remove(0);
        }
        let degree = (b.len() - 1).max(a.len() - 1);
        let mut b = subst(&b, &u, &t, degree);
        let mut a = subst(&a, &u, &t, degree);
        let norm = a[0];
        if norm.norm() < 1e-30 {
            return err("singular filter");
        };
        for x in &mut b {
            *x /= norm
        }
        for x in &mut a {
            *x /= norm
        }
        result.push((b, a))
    }
    Ok(pack(result))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn n(x: f64) -> Value {
        Value::num(x)
    }
    fn run(name: &str, v: Vec<Value>) -> Value {
        call(name, &v).unwrap().unwrap()
    }
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-8, "{a} != {b}")
    }
    #[test]
    fn convolution_correlation() {
        let x = real(vec![1., 2., 3.]);
        let y = real(vec![2., 1.]);
        let c = vec(&run("convol", vec![x.clone(), y.clone()])).unwrap();
        for (a, b) in c.iter().zip([2., 5., 8., 3.]) {
            close(a.re, b)
        }
        let c = vec(&run("correl", vec![x, y])).unwrap();
        close(c[0].re, 4.);
        close(c[3].re, 1.);
    }
    #[test]
    fn windows_and_walsh() {
        for name in [
            "hanning",
            "hamming",
            "blackman",
            "bartlett",
            "nuttall",
            "triangular",
            "taprect",
        ] {
            let w = vec(&run(name, vec![n(9.)])).unwrap();
            close(w[0].re, w[8].re);
            close(w[4].re, 1.)
        }
        let a = vec(&run("walsh", vec![n(3.), n(3.)])).unwrap();
        close(a.iter().map(|z| z.re).sum(), 0.);
    }
    #[test]
    fn transforms() {
        let x = real(vec![1., 2., 3., 4.]);
        let y = run("dht", vec![x]);
        let x = vec(&run("idht", vec![y])).unwrap();
        for (i, z) in x.iter().enumerate() {
            close(z.re, (i + 1) as f64)
        }
        let c = vec(&run("ccepstrum", vec![real(vec![1., 0., 0., 0.])])).unwrap();
        assert!(c.iter().all(|z| z.norm() < 1e-12));
        let s = run("stft", vec![real(vec![1.; 8]), n(4.), n(2.)]);
        let m = mat(&s).unwrap();
        assert_eq!((m.rows, m.cols), (4, 3));
    }
    #[test]
    fn filters() {
        let h = run("lowpass", vec![n(0.1), n(51.), n(4.)]);
        let g = vec(&run("gain", vec![h.clone(), real(vec![0., 0.5])])).unwrap();
        assert!((g[0].norm() - 1.).abs() < 0.01);
        assert!(g[1].norm() < 0.01);
        let y = run("response", vec![real(vec![1.]), h.clone(), n(51.)]);
        for (a, b) in vec(&y).unwrap().iter().zip(vec(&h).unwrap()) {
            close(a.re, b.re)
        }
        for name in ["butter", "cheby1", "cheby2", "bessel"] {
            let args = match name {
                "cheby1" => vec![n(3.), n(0.2)],
                "cheby2" => vec![n(3.), n(2.), n(10.)],
                _ => vec![n(3.)],
            };
            let c = run(name, args);
            let h = run("iirlow", vec![c, n(0.1)]);
            let gain = vec(&run("gain", vec![h.clone(), real(vec![0., 0.5])])).unwrap();
            close(gain[0].norm(), 1.);
            assert!(gain[1].norm() < 1e-6);
            let y = vec(&run("response", vec![real(vec![1.]), h, n(400.)])).unwrap();
            close(y.iter().map(|z| z.re).sum(), 1.);
        }
    }
    #[test]
    fn cascades_and_edges() {
        let c = run("butter", vec![n(4.)]);
        for (name, fs, pass, stop) in [
            ("iirhigh", vec![n(0.1)], 0.5, 0.),
            ("iirpass", vec![n(0.1), n(0.2)], 0.15, 0.),
            ("iirstop", vec![n(0.1), n(0.2)], 0., 0.15),
        ] {
            let mut args = vec![c.clone()];
            args.extend(fs);
            let h = run(name, args);
            let g = vec(&run("gain", vec![h.clone(), real(vec![pass, stop])])).unwrap();
            assert!(g[0].norm() > 0.99, "{name}");
            assert!(g[1].norm() < 0.01, "{name}");
            let y = vec(&run("response", vec![real(vec![1.]), h, n(300.)])).unwrap();
            assert!(y.iter().all(|z| z.norm().is_finite()));
            assert!(y[299].norm() < 1e-5);
        }
        let x = real(vec![1., 2., 3.]);
        let c = vec(&run("lcorr", vec![x.clone(), x])).unwrap();
        assert_eq!(c.len(), 3);
        close(c[0].re, 1.);
        let a = Value::Mat(Matrix::real(2, 2, vec![0., 0.2, 0.8, 1.], NODIM));
        let q = run("quantize", vec![a, n(2.)]);
        assert_eq!(mat(&q).unwrap().cols, 2);
        assert!(call("walsh", &[n(13.), n(0.)]).unwrap().is_err());
        close(vec(&run("walsh", vec![n(0.), n(0.)])).unwrap()[0].re, 1.);
    }
    #[test]
    fn utilities() {
        let x = real(vec![1., 2., 3.]);
        let y = vec(&run("recenter", vec![x.clone()])).unwrap();
        close(y[0].re, 3.);
        let y = vec(&run("movavg", vec![x, n(2.)])).unwrap();
        close(y[2].re, 2.5);
        let q = vec(&run("quantize", vec![real(vec![0., 0.2, 0.8, 1.]), n(2.)])).unwrap();
        close(q[1].re, 0.);
        close(q[2].re, 1.);
        for name in ["interpolate", "multirate"] {
            let args = if name == "interpolate" {
                vec![real(vec![1.; 10]), n(2.)]
            } else {
                vec![real(vec![1.; 10]), n(2.), n(1.)]
            };
            assert_eq!(vec(&run(name, args)).unwrap().len(), 20)
        }
        let b = vec(&run(
            "burg",
            vec![real((0..20).map(|i| 0.8f64.powi(i)).collect()), n(1.)],
        ))
        .unwrap();
        close(b[0].re, 1.);
        assert!(b[1].re < -0.9);
    }
}

// Time-lag distributions: frequency rows, sampled-time columns.
fn timefreq(v: &[Value]) -> R {
    if !(4..=5).contains(&v.len()) {
        return err("timefreq expects signal,method,bins,step[,parameter]");
    }
    let x = vec(&v[0])?;
    let Value::Str(method) = &v[1] else {
        return err("timefreq method must be a string");
    };
    let n = count(&v[2])?;
    let step = count(&v[3])?;
    if method == "stft" {
        return call("stft", &[v[0].clone(), v[2].clone(), v[3].clone()]).unwrap();
    }
    if !matches!(method.as_str(), "wigner" | "marghill") {
        return err("unsupported timefreq method (supported: wigner, marghill, stft)");
    }
    let frames = x.len().div_ceil(step);
    if n.checked_mul(frames).is_none_or(|s| s > 1_000_000) {
        return err("timefreq too large");
    }
    let mut data = vec![Z::default(); n * frames];
    for t in 0..frames {
        let center = (t * step) as isize;
        let sample = |i: isize| {
            if i < 0 {
                Z::default()
            } else {
                x.get(i as usize).copied().unwrap_or_default()
            }
        };
        let mut lag = vec![Z::default(); n];
        for k in 0..n {
            let l = if k <= n / 2 {
                k as isize
            } else {
                k as isize - n as isize
            };
            lag[k] = if method == "wigner" {
                sample(center + l) * sample(center - l).conj()
            } else {
                (sample(center) * sample(center - l).conj()
                    + sample(center + l) * sample(center).conj())
                    * 0.5
            };
        }
        fft(&mut lag, false);
        for k in 0..n {
            data[k * frames + t] = Z::new(lag[k].re, 0.);
        }
    }
    Ok(array(n, frames, data))
}

fn p7b(name: &str, v: &[Value]) -> R {
    if name == "remez" {
        return remez(v);
    }
    if v.len() != 1 {
        return err("expected one argument");
    }
    let m = mat(&v[0])?;
    if m.is_complex() || m.real_data().iter().any(|x| !x.is_finite()) {
        return err("expected finite real data");
    }
    if name == "phasecor" {
        let mut d = m.real_data();
        let (lines, len, stride) = if m.rows == 1 {
            (1, m.cols, 1)
        } else {
            (m.cols, m.rows, m.cols)
        };
        for c in 0..lines {
            let mut prev = d[c];
            let mut offset = 0.;
            for i in 1..len {
                let k = c + i * stride;
                let x = d[k];
                let delta = x - prev;
                let mut wrapped = (delta + PI).rem_euclid(2. * PI) - PI;
                if wrapped == -PI && delta > 0. {
                    wrapped = PI;
                }
                if delta.abs() > PI {
                    offset += wrapped - delta;
                }
                d[k] = x + offset;
                prev = x;
            }
        }
        return Ok(Value::Mat(Matrix::real(m.rows, m.cols, d, m.dims)));
    }
    if (m.rows != 1 && m.cols != 1) || m.len() < 4 || !m.len().is_power_of_two() {
        return err("D4 requires a power-of-two vector of length >= 4");
    }
    let f = super::wavelets::call("daublet", &[Value::num(4.)]).unwrap()?;
    super::wavelets::call(
        if name == "idwavelet" { "idwt" } else { "dwt" },
        &[v[0].clone(), Value::num((m.len().ilog2() - 1) as f64), f],
    )
    .unwrap()
}

/// Discrete weighted minimax design by exchange of alternating extrema.
fn remez(v: &[Value]) -> R {
    if v.len() != 4 {
        return err("remez expects grid,response,weights,length");
    }
    let g = vec(&v[0])?;
    let r = vec(&v[1])?;
    let w = vec(&v[2])?;
    let n = count(&v[3])?;
    if n < 8 || n > 1024 || g.len() != r.len() || g.len() != w.len() {
        return err("invalid remez dimensions or length (8..1024)");
    }
    if g.iter()
        .chain(&r)
        .chain(&w)
        .any(|x| x.im != 0. || !x.re.is_finite())
        || g.iter().any(|x| !(0. ..=0.5).contains(&x.re))
        || g.windows(2).any(|x| x[0].re >= x[1].re)
        || r.iter().any(|x| !(0. ..=1.).contains(&x.re))
        || w.iter().any(|x| !(0. ..=1.).contains(&x.re))
    {
        return err("invalid remez grid, response or weights");
    }
    let k = n.div_ceil(2);
    let ids: Vec<_> = (0..g.len())
        .filter(|&i| w[i].re > 0. && (n % 2 == 1 || g[i].re < 0.5))
        .collect();
    if ids.len() < k + 1 {
        return err("too few weighted grid points");
    }
    let basis = |i: usize, j: usize| {
        (2. * PI * g[i].re * (j as f64 + if n % 2 == 0 { 0.5 } else { 0. })).cos()
    };
    let mut ext: Vec<_> = (0..=k).map(|j| ids[j * (ids.len() - 1) / k]).collect();
    let mut coeff = vec![0.; k];
    for _ in 0..100 {
        let mut a = vec![vec![0.; k + 2]; k + 1];
        for (row, &i) in ext.iter().enumerate() {
            for j in 0..k {
                a[row][j] = basis(i, j);
            }
            a[row][k] = if row % 2 == 0 { 1. } else { -1. } / w[i].re;
            a[row][k + 1] = r[i].re;
        }
        for j in 0..=k {
            let pivot = (j..=k)
                .max_by(|&x, &y| a[x][j].abs().total_cmp(&a[y][j].abs()))
                .unwrap();
            a.swap(j, pivot);
            if a[j][j].abs() < 1e-14 {
                return err("singular remez exchange");
            }
            let q = a[j][j];
            for t in j..k + 2 {
                a[j][t] /= q;
            }
            for i in 0..=k {
                if i != j {
                    let q = a[i][j];
                    for t in j..k + 2 {
                        a[i][t] -= q * a[j][t];
                    }
                }
            }
        }
        for j in 0..k {
            coeff[j] = a[j][k + 1];
        }
        let errors: Vec<_> = ids
            .iter()
            .map(|&i| w[i].re * ((0..k).map(|j| coeff[j] * basis(i, j)).sum::<f64>() - r[i].re))
            .collect();
        let mut peaks: Vec<usize> = Vec::new();
        for t in 0..ids.len() {
            if (t == 0 || errors[t].abs() >= errors[t - 1].abs())
                && (t + 1 == ids.len() || errors[t].abs() >= errors[t + 1].abs())
            {
                if let Some(&last) = peaks.last() {
                    if errors[last].is_sign_positive() == errors[t].is_sign_positive() {
                        if errors[t].abs() > errors[last].abs() {
                            *peaks.last_mut().unwrap() = t;
                        }
                        continue;
                    }
                }
                peaks.push(t);
            }
        }
        while peaks.len() > k + 1 {
            let t = (0..peaks.len())
                .min_by(|&i, &j| errors[peaks[i]].abs().total_cmp(&errors[peaks[j]].abs()))
                .unwrap();
            if t == 0 || t + 1 == peaks.len() || peaks.len() == k + 2 {
                let end = if errors[peaks[0]].abs() < errors[*peaks.last().unwrap()].abs() {
                    0
                } else {
                    peaks.len() - 1
                };
                peaks.remove(end);
            } else {
                let neighbor = if errors[peaks[t - 1]].abs() < errors[peaks[t + 1]].abs() {
                    t - 1
                } else {
                    t + 1
                };
                let high = t.max(neighbor);
                let low = t.min(neighbor);
                peaks.remove(high);
                peaks.remove(low);
            }
        }
        if peaks.len() != k + 1 {
            break;
        }
        let next: Vec<_> = peaks.iter().map(|&t| ids[t]).collect();
        if next == ext {
            break;
        }
        ext = next;
    }
    let mut h = vec![0.; n];
    for j in 0..k {
        if n % 2 == 1 {
            let c = n / 2;
            if j == 0 {
                h[c] = coeff[0];
            } else {
                h[c - j] = coeff[j] / 2.;
                h[c + j] = coeff[j] / 2.;
            }
        } else {
            h[n / 2 - 1 - j] = coeff[j] / 2.;
            h[n / 2 + j] = coeff[j] / 2.;
        }
    }
    Ok(real(h))
}

#[cfg(test)]
mod p7b_tests {
    use super::*;
    #[test]
    fn phase_columns_and_row() {
        for (r, c, d) in [
            (1, 3, vec![0., 3., -3.]),
            (3, 2, vec![0., 0., 3., -3., -3., 3.]),
        ] {
            let x = Value::Mat(Matrix::real(r, c, d, NODIM));
            let y = p7b("phasecor", &[x]).unwrap();
            let m = mat(&y).unwrap();
            assert_eq!((m.rows, m.cols), (r, c));
            if r == 1 {
                assert!((m.real_data()[2] - (2. * PI - 3.)).abs() < 1e-12);
            } else {
                assert!((m.real_data()[4] - (2. * PI - 3.)).abs() < 1e-12);
                assert!((m.real_data()[5] - (3. - 2. * PI)).abs() < 1e-12);
            }
        }
    }
    #[test]
    fn legacy_d4_roundtrip() {
        let x = real((0..32).map(|i| (i as f64).sin()).collect());
        let y = p7b("dwavelet", &[x.clone()]).unwrap();
        let z = p7b("idwavelet", &[y]).unwrap();
        for (a, b) in x.to_vec().iter().zip(z.to_vec()) {
            assert!((a - b).abs() < 1e-12);
        }
        assert!(p7b("idwavelet", &[real(vec![1.; 7])]).is_err());
    }
    #[test]
    fn handbook_remez() {
        let g: Vec<f64> = (0..250).map(|i| i as f64 / 500.).collect();
        let r = g
            .iter()
            .map(|&f| {
                if f < 0.3 {
                    1.
                } else if f > 0.35 {
                    0.
                } else {
                    1. - (f - 0.3) / 0.05
                }
            })
            .collect();
        let w = g
            .iter()
            .map(|&f| if f < 0.3 || f > 0.35 { 1. } else { 0.5 })
            .collect();
        let h = remez(&[real(g), real(r), real(w), Value::num(17.)])
            .unwrap()
            .to_vec();
        assert_eq!(h.len(), 17);
        for i in 0..17 {
            assert!((h[i] - h[16 - i]).abs() < 1e-12);
        }
        let dc = h.iter().sum::<f64>();
        let ny = h
            .iter()
            .enumerate()
            .map(|(i, x)| if i % 2 == 0 { *x } else { -x })
            .sum::<f64>();
        // The supplied discrete grid has a minimax ripple of 0.0845618257;
        // the Handbook's legacy solver reports the larger ~0.096 ripple.
        assert!(((dc - 1.).abs() - 0.0845618256984).abs() < 1e-10, "{dc}");
        assert!(ny.abs() < 0.096, "{ny}");
        let h = remez(&[
            real((0..80).map(|i| i as f64 / 160.).collect()),
            real(vec![1.; 80]),
            real(vec![1.; 80]),
            Value::num(8.),
        ])
        .unwrap();
        assert_eq!(h.to_vec().len(), 8);
        assert!(remez(&[]).is_err());
    }
}

#[cfg(test)]
mod p7b_dispatch_tests {
    #[test]
    fn new_functions_reach_evaluator() {
        use crate::math::{Env, eval, parse_expr};
        for expr in [
            "phasecor([0;3;-3])",
            "idwavelet(dwavelet([1;2;3;4]))",
            "freichen([1,2,3;4,5,6;7,8,9])",
            "laplace4([1,2;3,4])",
            "laplace8([1,2;3,4])",
            "laplace24([1,2;3,4])",
            "immse([1;2],[1;3])",
            "getnoise([1,2;3,4])",
            "makeri([1;2],[3;4])",
            "waveterp2d(0.5,0.5,dwt([1,1;1,1],1,daublet(2)),1,0,0,daublet(2))",
            "tfPlotFromWPT([1;2;3;4],wavebs(1,1),1,1)",
        ] {
            assert!(
                eval(&parse_expr(expr).unwrap(), &Env::standard()).is_ok(),
                "{expr}"
            );
        }
    }
}
