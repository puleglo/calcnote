//! Wavelet filter banks and periodic, separable transforms. Indices are zero based.
use super::{Matrix, NODIM, Value, is_dimless};
include!("wavelet_tables.rs");
fn mat(v: &Value) -> Result<&Matrix, String> {
    match v {
        Value::Mat(m)
            if m.len() > 0 && !m.is_complex() && m.real_data().iter().all(|x| x.is_finite()) =>
        {
            Ok(m)
        }
        _ => Err("expected a finite nonempty real array".into()),
    }
}
fn int(v: &Value, max: usize) -> Result<usize, String> {
    let x = v.plain_scalar("integer")?;
    if x.is_finite() && x >= 0. && x <= max as f64 && x.fract() == 0. {
        Ok(x as usize)
    } else {
        Err(format!("expected integer in 0..={max}"))
    }
}
fn output(r: usize, c: usize, d: Vec<f64>) -> Value {
    Value::Mat(Matrix::real(r, c, d, NODIM))
}
fn basis(j: usize, dim: usize, full: bool) -> Value {
    let mut d = Vec::new();
    if full {
        let n = 1 << j;
        for r in 0..n {
            for c in 0..if dim == 2 { n } else { 1 } {
                d.extend([j as f64, r as f64]);
                if dim == 2 {
                    d.push(c as f64);
                }
            }
        }
    } else {
        d.extend(vec![j as f64; 1]);
        d.extend(vec![0.; dim]);
        for l in (1..=j).rev() {
            for (r, c) in if dim == 2 {
                vec![(0, 1), (1, 0), (1, 1)]
            } else {
                vec![(1, 0)]
            } {
                d.extend([l as f64, r as f64]);
                if dim == 2 {
                    d.push(c as f64);
                }
            }
        }
    }
    output(d.len() / (dim + 1), dim + 1, d)
}
fn choose(n: usize, k: usize) -> f64 {
    (0..k).fold(1., |a, i| a * (n - i) as f64 / (i + 1) as f64)
}
fn spline(m: usize, n: usize) -> Result<Value, String> {
    if !(1..=3).contains(&m) || n == 0 || n > 9 || (m + n) % 2 != 0 {
        return Err("Bspline requires m=1..3, n=1..9 of matching parity (even n >= 2)".into());
    }
    let p = (m + n) / 2;
    let len = m + 2 * n - 1;
    let size = len + len % 2;
    let mut a = vec![0.; size];
    let mut b = vec![0.; size];
    for k in 0..p {
        let factor = choose(p - 1 + k, k) * (-0.25f64).powi(k as i32);
        for i in 0..=n {
            for t in 0..=2 * k {
                let idx = p - 1 - k + i + t;
                a[idx] +=
                    factor * choose(n, i) * choose(2 * k, t) * if t % 2 == 0 { 1. } else { -1. };
            }
        }
    }
    let scale = 2f64.sqrt() / 2f64.powi(n as i32);
    for x in &mut a {
        *x *= scale;
    }
    for i in 0..=m {
        b[(len - 1 - m) / 2 + i] = choose(m, i) * 2f64.sqrt() / 2f64.powi(m as i32);
    }
    Ok(output(
        size,
        2,
        a.into_iter().zip(b).flat_map(|(x, y)| [x, y]).collect(),
    ))
}
fn battle(n: usize) -> Vec<f64> {
    if n == 0 {
        let mut h = vec![0.; 40];
        h[19] = std::f64::consts::FRAC_1_SQRT_2;
        h[20] = std::f64::consts::FRAC_1_SQRT_2;
        return h;
    }
    let len = if n % 2 == 0 { 40 } else { 39 };
    let center = (len - 1) as f64 / 2.;
    let samples = 4096;
    let power = 2 * (n + 1) as i32;
    let energy = |w: f64| -> f64 {
        (-32..=32)
            .map(|k| {
                let x = w / 2. + std::f64::consts::PI * k as f64;
                if x.abs() < 1e-12 {
                    1.
                } else {
                    (x.sin() / x).powi(power)
                }
            })
            .sum()
    };
    (0..len)
        .map(|i| {
            (0..samples)
                .map(|k| {
                    let w = 2. * std::f64::consts::PI * (k as f64 / samples as f64 - 0.5);
                    let h = 2f64.sqrt()
                        * (w / 2.).cos().powi((n + 1) as i32)
                        * (energy(w) / energy(2. * w)).sqrt();
                    h * (w * (i as f64 - center)).cos()
                })
                .sum::<f64>()
                / samples as f64
        })
        .collect()
}
struct Bank {
    a: Vec<f64>,
    b: Vec<f64>,
    symmetric: bool,
    boundary: std::cell::RefCell<
        std::collections::HashMap<usize, (nalgebra::DMatrix<f64>, nalgebra::DMatrix<f64>)>,
    >,
}
impl Bank {
    fn from(v: &Value) -> Result<Self, String> {
        let m = mat(v)?;
        if !is_dimless(&m.dims) {
            return Err("filter must be dimensionless".into());
        }
        let (a, b) = if m.rows == 1 || m.cols == 1 {
            (m.real_data().clone(), m.real_data().clone())
        } else if m.cols == 2 {
            (
                m.real_data().chunks(2).map(|x| x[0]).collect(),
                m.real_data().chunks(2).map(|x| x[1]).collect(),
            )
        } else {
            return Err("filter must be a vector or two-column bank".into());
        };
        if a.len() < 2 || a.len() > 1024 {
            return Err("invalid filter length".into());
        }
        Ok(Self {
            a,
            b,
            symmetric: false,
            boundary: Default::default(),
        })
    }
    fn step(&self, x: &mut [f64], inverse: bool) -> Result<(), String> {
        let n = x.len();
        if self.symmetric {
            // Select a critically sampled independent boundary basis from the
            // symmetric-extension analysis rows. Interior filters are unchanged.
            let mut cache = self.boundary.borrow_mut();
            if !cache.contains_key(&n) {
                let pair = (|| -> Result<_, String> {
                    let mut rows: Vec<Vec<f64>> = Vec::new();
                    let mut orth: Vec<Vec<f64>> = Vec::new();
                    let reflect = |k: isize| {
                        let k = k.rem_euclid(2 * n as isize) as usize;
                        if k < n { k } else { 2 * n - 1 - k }
                    };
                    for high in [false, true, false] {
                        for i in 0..n {
                            if rows.len() == n || (!high && rows.len() == n / 2) {
                                break;
                            }
                            let mut row = vec![0.; n];
                            for j in 0..self.a.len() {
                                let v = if high {
                                    self.b[self.b.len() - 1 - j] * if j % 2 == 0 { 1. } else { -1. }
                                } else {
                                    self.a[j]
                                };
                                row[reflect(
                                    2 * i as isize + j as isize - (self.a.len() / 2 - 1) as isize,
                                )] += v;
                            }
                            let mut q = row.clone();
                            for _ in 0..2 {
                                for u in &orth {
                                    let dot = q.iter().zip(u).map(|(a, b)| a * b).sum::<f64>();
                                    for (a, b) in q.iter_mut().zip(u) {
                                        *a -= dot * b;
                                    }
                                }
                            }
                            let norm = q.iter().map(|x| x * x).sum::<f64>().sqrt();
                            if norm > 1e-10 {
                                for x in &mut q {
                                    *x /= norm;
                                }
                                orth.push(q);
                                rows.push(row);
                            }
                        }
                    }
                    if rows.len() != n {
                        return Err("symmetric filter bank is rank deficient".into());
                    }
                    let a = nalgebra::DMatrix::from_fn(n, n, |i, j| rows[i][j]);
                    let inverse = a
                        .clone()
                        .try_inverse()
                        .ok_or("singular symmetric boundary bank")?;
                    Ok((a, inverse))
                })()?;
                cache.insert(n, pair);
            }
            let (analysis, synthesis) = cache.get(&n).unwrap();
            let input = nalgebra::DVector::from_column_slice(x);
            let y = if inverse {
                &*synthesis * input
            } else {
                &*analysis * input
            };
            x.copy_from_slice(y.as_slice());
            return Ok(());
        }
        let half = n / 2;
        let mut y = vec![0.; n];
        let (lo, dual) = if inverse {
            (&self.b, &self.a)
        } else {
            (&self.a, &self.b)
        };
        for i in 0..half {
            for j in 0..lo.len() {
                let k = (2 * i + j) % n;
                let hi = dual[dual.len() - 1 - j] * if j % 2 == 0 { 1. } else { -1. };
                if inverse {
                    y[k] += lo[j] * x[i] + hi * x[i + half];
                } else {
                    y[i] += lo[j] * x[k];
                    y[i + half] += hi * x[k];
                }
            }
        }
        x.copy_from_slice(&y);
        Ok(())
    }
}
fn block(
    d: &mut [f64],
    rows: usize,
    cols: usize,
    r: usize,
    c: usize,
    h: usize,
    w: usize,
    b: &Bank,
    inv: bool,
) -> Result<(), String> {
    let _ = rows;
    let rowpass = |d: &mut [f64]| -> Result<(), String> {
        if w > 1 {
            for i in r..r + h {
                b.step(&mut d[i * cols + c..i * cols + c + w], inv)?;
            }
        }
        Ok(())
    };
    let colpass = |d: &mut [f64]| -> Result<(), String> {
        if h > 1 {
            for j in c..c + w {
                let mut x = (r..r + h).map(|i| d[i * cols + j]).collect::<Vec<_>>();
                b.step(&mut x, inv)?;
                for (i, x) in (r..r + h).zip(x) {
                    d[i * cols + j] = x;
                }
            }
        }
        Ok(())
    };
    if inv {
        colpass(d)?;
        rowpass(d)?;
    } else {
        rowpass(d)?;
        colpass(d)?;
    }
    Ok(())
}
fn maxlevel(m: &Matrix) -> usize {
    if m.rows == 1 || m.cols == 1 {
        m.len().trailing_zeros() as usize
    } else {
        m.rows.trailing_zeros().min(m.cols.trailing_zeros()) as usize
    }
}
pub(super) fn call(name: &str, a: &[Value]) -> Option<Result<Value, String>> {
    if matches!(name, "wave" | "iwave") && a.len() == 1 {
        return None;
    }
    if !matches!(
        name,
        "daublet"
            | "symmlet"
            | "coiflet"
            | "Bspline"
            | "bl"
            | "wavebs"
            | "create_level"
            | "MaxDWTLevel"
            | "Concentration"
            | "get_subband2d"
            | "put_subband2d"
            | "dwt"
            | "idwt"
            | "dwts"
            | "idwts"
            | "wpt"
            | "iwpt"
            | "wpts"
            | "iwpts"
            | "wave"
            | "iwave"
    ) {
        return None;
    }
    Some(run(name, a))
}
fn run(name: &str, a: &[Value]) -> Result<Value, String> {
    match name {
        "daublet" | "symmlet" | "coiflet" => {
            let [v] = a else {
                return Err("filter expects n".into());
            };
            let n = int(v, 30)?;
            let h = orthogonal(name, n).ok_or("unsupported filter order")?;
            Ok(output(h.len(), 1, h))
        }
        "Bspline" => {
            let [m, n] = a else {
                return Err("Bspline expects m,n".into());
            };
            spline(int(m, 3)?, int(n, 9)?)
        }
        "bl" => {
            let [n] = a else {
                return Err("bl expects n".into());
            };
            let h = battle(int(n, 6)?);
            Ok(output(h.len(), 1, h))
        }
        "wavebs" | "create_level" => {
            let [j, d] = a else {
                return Err("basis expects level,dim".into());
            };
            let j = int(j, 16)?;
            let d = int(d, 2)?;
            if d == 0 || j * d > 20 {
                return Err("invalid basis size or dimension".into());
            }
            Ok(basis(j, d, name == "create_level"))
        }
        "MaxDWTLevel" | "Concentration" => {
            let [v] = a else {
                return Err("expected one array".into());
            };
            let m = mat(v)?;
            if name == "MaxDWTLevel" {
                return Ok(Value::num(maxlevel(m) as f64));
            }
            let scale = m.real_data().iter().fold(0f64, |a, x| a.max(x.abs()));
            if scale == 0. {
                return Err("Concentration requires nonzero energy".into());
            }
            let mut x = m
                .real_data()
                .iter()
                .map(|x| (x / scale).powi(2))
                .collect::<Vec<_>>();
            x.sort_by(|a, b| b.total_cmp(a));
            let sum = x.iter().sum::<f64>();
            let mut s = 0.;
            for x in &mut x {
                s += *x;
                *x = s / sum;
            }
            Ok(output(x.len(), 1, x))
        }
        "get_subband2d" | "put_subband2d" => {
            if a.len() != if name == "get_subband2d" { 4 } else { 5 } {
                return Err("subband expects M,level,row,col[,replacement]".into());
            }
            let m = mat(&a[0])?;
            let l = int(&a[1], maxlevel(m))?;
            let n = 1 << l;
            let r = int(&a[2], n - 1)?;
            let c = int(&a[3], n - 1)?;
            let h = m.rows / n;
            let w = m.cols / n;
            if h == 0 || w == 0 {
                return Err("invalid subband size".into());
            }
            if a.len() == 4 {
                let data = m.real_data();
                let d = (r * h..(r + 1) * h)
                    .flat_map(|i| {
                        data[i * m.cols + c * w..i * m.cols + (c + 1) * w]
                            .iter()
                            .copied()
                    })
                    .collect();
                return Ok(Value::Mat(Matrix::real(h, w, d, m.dims)));
            }
            let v = mat(&a[4])?;
            if (v.rows, v.cols) != (h, w) || v.dims != m.dims {
                return Err("replacement shape or units mismatch".into());
            }
            let mut d = m.real_data().clone();
            for i in 0..h {
                d[(r * h + i) * m.cols + c * w..(r * h + i) * m.cols + (c + 1) * w]
                    .copy_from_slice(&v.real_data()[i * w..(i + 1) * w]);
            }
            Ok(Value::Mat(Matrix::real(m.rows, m.cols, d, m.dims)))
        }
        _ => transform(name, a),
    }
}
fn transform(name: &str, a: &[Value]) -> Result<Value, String> {
    if a.len() < 2 || a.len() > 3 {
        return Err("transform expects data,level,filter (wave accepts data,filter)".into());
    }
    let m = mat(&a[0])?;
    let mut bank = Bank::from(a.last().unwrap())?;
    bank.symmetric = matches!(name, "dwts" | "idwts" | "wpts" | "iwpts");
    let inv = name.starts_with('i');
    let packet = name.contains("wpt");
    let dim = if m.rows > 1 && m.cols > 1 { 2 } else { 1 };
    let max = maxlevel(m);
    let mut d = m.real_data();
    if packet && a.len() == 3 && matches!(&a[1], Value::Mat(_)) {
        let b = mat(&a[1])?;
        if b.cols != dim + 1 {
            return Err("basis has wrong dimension".into());
        }
        let bd = b.real_data();
        let mut leaves = std::collections::BTreeSet::new();
        for row in bd.chunks(b.cols) {
            let mut v = Vec::new();
            for &x in row {
                v.push(int(&Value::num(x), 1 << max)?);
            }
            let l = v[0];
            if l > max
                || v[1] >= 1 << l
                || (dim == 2 && v[2] >= 1 << l)
                || !leaves.insert((l, v[1], if dim == 2 { v[2] } else { 0 }))
            {
                return Err("invalid packet basis".into());
            }
        }
        fn visit(
            d: &mut [f64],
            m: &Matrix,
            b: &Bank,
            inv: bool,
            dim: usize,
            l: usize,
            r: usize,
            c: usize,
            max: usize,
            leaves: &std::collections::BTreeSet<(usize, usize, usize)>,
            used: &mut usize,
        ) -> Result<(), String> {
            if leaves.contains(&(l, r, c)) {
                *used += 1;
                return Ok(());
            }
            if l == max {
                return Err("packet basis leaves gaps".into());
            }
            let h = if m.rows > 1 { m.rows >> l } else { 1 };
            let w = if m.cols > 1 { m.cols >> l } else { 1 };
            let rr = if m.rows > 1 { r * h } else { 0 };
            let cc = if m.cols > 1 {
                if dim == 1 { r * w } else { c * w }
            } else {
                0
            };
            if !inv {
                block(d, m.rows, m.cols, rr, cc, h, w, b, false)?;
            }
            if dim == 1 {
                for q in 0..2 {
                    visit(d, m, b, inv, dim, l + 1, 2 * r + q, 0, max, leaves, used)?;
                }
            } else {
                for i in 0..2 {
                    for j in 0..2 {
                        visit(
                            d,
                            m,
                            b,
                            inv,
                            dim,
                            l + 1,
                            2 * r + i,
                            2 * c + j,
                            max,
                            leaves,
                            used,
                        )?;
                    }
                }
            }
            if inv {
                block(d, m.rows, m.cols, rr, cc, h, w, b, true)?;
            }
            Ok(())
        }
        let mut used = 0;
        visit(&mut d, m, &bank, inv, dim, 0, 0, 0, max, &leaves, &mut used)?;
        if used != leaves.len() {
            return Err("packet basis overlaps".into());
        }
    } else {
        let j = if a.len() == 2 { max } else { int(&a[1], max)? };
        for t in 0..j {
            let l = if inv { j - 1 - t } else { t };
            let nr = if m.rows > 1 { 1 << l } else { 1 };
            let nc = if m.cols > 1 { 1 << l } else { 1 };
            let h = m.rows / nr;
            let w = m.cols / nc;
            for r in 0..if packet { nr } else { 1 } {
                for c in 0..if packet { nc } else { 1 } {
                    block(&mut d, m.rows, m.cols, r * h, c * w, h, w, &bank, inv)?;
                }
            }
        }
    }
    Ok(Value::Mat(Matrix::real(m.rows, m.cols, d, m.dims)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn symmetric_roundtrips() {
        for f in [
            run("daublet", &[Value::num(4.)]).unwrap(),
            spline(3, 3).unwrap(),
        ] {
            for (r, c) in [(16, 1), (8, 8)] {
                let x = output(r, c, (0..r * c).map(|i| (i as f64).sin()).collect());
                for (fw, bw) in [("dwts", "idwts"), ("wpts", "iwpts")] {
                    let y = transform(fw, &[x.clone(), Value::num(2.), f.clone()]).unwrap();
                    let z = transform(bw, &[y, Value::num(2.), f.clone()]).unwrap();
                    for (a, b) in mat(&x)
                        .unwrap()
                        .real_data()
                        .iter()
                        .zip(mat(&z).unwrap().real_data())
                    {
                        assert!((a - b).abs() < 1e-8);
                    }
                }
            }
        }
    }
    #[test]
    fn dispatch_and_packet_bases_in_two_dimensions() {
        use crate::math::{Env, eval, parse_expr};
        let value = eval(
            &parse_expr("idwt(dwt([1;2;3;4], 2, daublet(4)), 2, daublet(4))").unwrap(),
            &Env::standard(),
        )
        .unwrap();
        for (x, y) in mat(&value)
            .unwrap()
            .real_data()
            .iter()
            .zip([1., 2., 3., 4.])
        {
            assert!((x - y).abs() < 1e-10);
        }
        let x = Value::Mat(Matrix::real(
            8,
            16,
            (0..128).map(|i| (i as f64).sin()).collect(),
            NODIM,
        ));
        for basis in [basis(3, 2, true), basis(3, 2, false)] {
            let f = run("coiflet", &[Value::num(12.)]).unwrap();
            let y = transform("wpt", &[x.clone(), basis.clone(), f.clone()]).unwrap();
            let z = transform("iwpt", &[y, basis, f]).unwrap();
            for (a, b) in mat(&x)
                .unwrap()
                .real_data()
                .iter()
                .zip(mat(&z).unwrap().real_data())
            {
                assert!((a - b).abs() < 1e-9);
            }
        }
        assert!(run("daublet", &[Value::num(3.)]).is_err());
        assert!(run("Concentration", &[output(2, 1, vec![0., 0.])]).is_err());
        assert!(
            transform(
                "dwt",
                &[
                    v(7),
                    Value::num(1.),
                    run("daublet", &[Value::num(4.)]).unwrap()
                ]
            )
            .is_err()
        );
    }
    fn v(n: usize) -> Value {
        output(
            n,
            1,
            (0..n)
                .map(|i| (i as f64 * 0.7).sin() + i as f64 / 17.)
                .collect(),
        )
    }
    #[test]
    fn filters_and_roundtrips() {
        for (name, orders) in [
            ("daublet", (2..=20).step_by(2).collect::<Vec<_>>()),
            ("symmlet", (4..=20).step_by(2).collect()),
            ("coiflet", (6..=30).step_by(6).collect()),
        ] {
            for n in orders {
                let f = run(name, &[Value::num(n as f64)]).unwrap();
                let h = mat(&f).unwrap().real_data();
                assert_eq!(h.len(), n);
                assert!((h.iter().sum::<f64>() - 2f64.sqrt()).abs() < 1e-9);
                for k in 0..n / 2 {
                    let dot = h
                        .iter()
                        .skip(2 * k)
                        .zip(h.iter())
                        .map(|(x, y)| x * y)
                        .sum::<f64>();
                    assert!((dot - if k == 0 { 1. } else { 0. }).abs() < 1e-9);
                }
                let x = v(64);
                let y = transform("dwt", &[x.clone(), Value::num(4.), f.clone()]).unwrap();
                let z = transform("idwt", &[y, Value::num(4.), f]).unwrap();
                for (a, b) in mat(&x)
                    .unwrap()
                    .real_data()
                    .iter()
                    .zip(mat(&z).unwrap().real_data())
                {
                    assert!((a - b).abs() < 1e-8, "{name} {n}: {a} {b}");
                }
            }
        }
    }
    #[test]
    fn spline_roundtrip() {
        for m in 1..=3 {
            for n in 1..=9 {
                if (m + n) % 2 != 0 {
                    continue;
                }
                let f = spline(m, n).unwrap();
                let x = v(64);
                let y = transform("dwt", &[x.clone(), Value::num(3.), f.clone()]).unwrap();
                let z = transform("idwt", &[y, Value::num(3.), f]).unwrap();
                for (a, b) in mat(&x)
                    .unwrap()
                    .real_data()
                    .iter()
                    .zip(mat(&z).unwrap().real_data())
                {
                    assert!((a - b).abs() < 1e-8, "{m} {n}: {a} {b}");
                }
            }
        }
    }
    #[test]
    fn utilities() {
        assert_eq!(
            mat(&basis(4, 1, false)).unwrap().real_data(),
            vec![4., 0., 4., 1., 3., 1., 2., 1., 1., 1.]
        );
        assert_eq!(
            (
                mat(&basis(2, 2, true)).unwrap().rows,
                mat(&basis(2, 2, true)).unwrap().cols
            ),
            (16, 3)
        );
        assert_eq!(maxlevel(mat(&v(24)).unwrap()), 3);
        let c = run("Concentration", &[output(3, 1, vec![1., 2., 2.])]).unwrap();
        assert_eq!(mat(&c).unwrap().real_data(), vec![4. / 9., 8. / 9., 1.]);
        let m = output(4, 4, (0..16).map(|x| x as f64).collect());
        let a = [m.clone(), Value::num(1.), Value::num(1.), Value::num(0.)];
        let sub = run("get_subband2d", &a).unwrap();
        assert_eq!(mat(&sub).unwrap().real_data(), vec![8., 9., 12., 13.]);
        let mut a = a.to_vec();
        a.push(sub);
        assert_eq!(
            mat(&run("put_subband2d", &a).unwrap()).unwrap().real_data(),
            mat(&m).unwrap().real_data()
        );
    }
}
