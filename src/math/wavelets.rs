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
// Sparse elimination selects the same independent reflected rows without dense
// orthogonalization or an explicit inverse. Each elimination records its RHS update.
struct Boundary {
    rows: Vec<Vec<(usize, f64)>>,
    triangular: Vec<Vec<(usize, f64)>>,
    updates: Vec<Vec<(usize, f64)>>,
    pivots: Vec<usize>,
}
impl Boundary {
    fn new(n: usize, a: &[f64], b: &[f64]) -> Result<Self, String> {
        let mut out = Self { rows: vec![], triangular: vec![], updates: vec![], pivots: vec![] };

        for high in [false, true, false] {
            for i in 0..n {
                if out.rows.len() == n || (!high && out.rows.len() == n/2) { break; }
                let mut row = std::collections::BTreeMap::new();
                for j in 0..a.len() {
                    let k = (2*i as isize+j as isize-(a.len()/2-1) as isize).rem_euclid(2*n as isize) as usize;
                    let k = if k<n {k} else {2*n-1-k};
                    *row.entry(k).or_insert(0.0) += if high { b[b.len()-1-j]*if j%2==0 {1.} else {-1.} } else {a[j]};
                }
                let original = row.iter().map(|(&k,&v)|(k,v)).collect();
                let mut updates = vec![];
                for (owner,basis) in out.triangular.iter().enumerate() {
                    let pivot=out.pivots[owner];
                    let value=row.remove(&pivot).unwrap_or(0.);
                    if value.abs()<1e-14 {continue;}
                    let factor=value/basis[0].1;
                    updates.push((owner,factor));
                    for &(k,v) in &basis[1..] { *row.entry(k).or_insert(0.)-=factor*v; }
                }
                row.retain(|_,v|v.abs()>1e-12);
                if let Some((&pivot,&value))=row.iter().max_by(|a,b|a.1.abs().total_cmp(&b.1.abs())) {
                    row.remove(&pivot);
                    let mut basis=vec![(pivot,value)]; basis.extend(row);
                    out.rows.push(original); out.pivots.push(pivot);
                    out.updates.push(updates); out.triangular.push(basis);
                }
            }
        }
        if out.rows.len()!=n { return Err("symmetric filter bank is rank deficient".into()); }
        Ok(out)
    }
    fn apply(&self, x: &mut [f64], inverse: bool) {
        if !inverse {
            let y: Vec<f64> = self.rows.iter().map(|r| r.iter().map(|&(k,v)|v*x[k]).sum()).collect();
            x.copy_from_slice(&y);
        } else {
            let mut rhs=x.to_vec();
            for (i,ops) in self.updates.iter().enumerate() {
                for &(j,f) in ops { rhs[i]-=f*rhs[j]; }
            }
            for i in (0..rhs.len()).rev() {
                let row=&self.triangular[i];
                x[self.pivots[i]]=(rhs[i]-row[1..].iter().map(|&(k,v)|v*x[k]).sum::<f64>())/row[0].1;
            }
        }
    }
}
struct Bank {
    a: Vec<f64>,
    b: Vec<f64>,
    symmetric: bool,
    boundary: std::cell::RefCell<std::collections::HashMap<usize, Boundary>>,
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
            let mut cache = self.boundary.borrow_mut();
            if !cache.contains_key(&n) { cache.insert(n, Boundary::new(n, &self.a, &self.b)?); }
            cache[&n].apply(x, inverse);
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
            let mut x = vec![0.; h];
            for j in c..c + w {
                for (k,i) in (r..r+h).enumerate() { x[k]=d[i*cols+j]; }
                b.step(&mut x, inv)?;
                for (i, &x) in (r..r + h).zip(&x) {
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
    if matches!(name, "get_smooth" | "put_smooth" | "get_detail" | "put_detail" | "get_subband" | "put_subband" | "get_smooth2d" | "put_smooth2d") { return Some(tail(name,a)); }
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
            let mut d = m.real_data();
            let replacement = v.real_data();
            for i in 0..h {
                d[(r * h + i) * m.cols + c * w..(r * h + i) * m.cols + (c + 1) * w]
                    .copy_from_slice(&replacement[i * w..(i + 1) * w]);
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
    fn large_symmetric_roundtrip() {
        let start=std::time::Instant::now();
        let x=v(4096); let f=spline(3,3).unwrap();
        let y=transform("dwts", &[x.clone(),Value::num(4.),f.clone()]).unwrap();
        let z=transform("idwts", &[y,Value::num(4.),f]).unwrap();
        for (a,b) in x.to_vec().iter().zip(z.to_vec()) { assert!((a-b).abs()<1e-7); }
        eprintln!("4096 symmetric roundtrip: {:?}",start.elapsed());
    }
    #[test]
    fn symmetric_2d_subband_roundtrip() {
        let x=output(128,256,(0..128*256).map(|i|(i as f64*0.01).sin()).collect());
        let f=spline(3,3).unwrap();
        let y=transform("dwts",&[x.clone(),Value::num(4.),f.clone()]).unwrap();
        let mut args=vec![y.clone(),Value::num(2.),Value::num(1.),Value::num(2.)];
        args.push(run("get_subband2d",&args).unwrap());
        let replaced=run("put_subband2d",&args).unwrap();
        assert_eq!(y.to_vec(),replaced.to_vec());
        let z=transform("idwts",&[replaced,Value::num(4.),f]).unwrap();
        for (a,b) in x.to_vec().iter().zip(z.to_vec()) {assert!((a-b).abs()<1e-8);}
    }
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

fn tail(name: &str, a: &[Value]) -> Result<Value,String> {
    let put=name.starts_with("put"); let sub=name.ends_with("subband");
    let expected=2+usize::from(sub)+usize::from(put);
    if a.len()!=expected {return Err(format!("{name} expects {expected} arguments"));}
    let m=mat(&a[0])?; let l=int(&a[1],maxlevel(m))?;
    if name.ends_with("2d") {
        let mut args=vec![a[0].clone(),a[1].clone(),Value::num(0.),Value::num(0.)];
        if put {args.push(a[2].clone());}
        return run(if put {"put_subband2d"} else {"get_subband2d"},&args);
    }
    if m.rows!=1 && m.cols!=1 {return Err("expected vector".into());}
    let k=if sub {int(&a[2],(1<<l)-1)?} else {usize::from(name.contains("detail"))};
    if k>=1<<l {return Err("detail requires positive level".into());}
    let n=m.len()>>l; let start=k*n; let mut d=m.real_data();
    if put {let v=mat(a.last().unwrap())?; if v.len()!=n || v.dims!=m.dims {return Err("replacement shape or units mismatch".into());} d[start..start+n].copy_from_slice(&v.real_data()); Ok(Value::Mat(Matrix::real(m.rows,m.cols,d,m.dims)))}
    else {Ok(Value::Mat(Matrix::real(if m.rows==1 {1}else{n},if m.rows==1 {n}else{1},d[start..start+n].to_vec(),m.dims)))}
}

#[cfg(test)]
mod tail_tests {
 use super::*;
 #[test] fn subbands_roundtrip(){
 let x=output(8,1,(0..8).map(|i|i as f64).collect());
 for name in ["smooth","detail","subband"] {
 let mut a=vec![x.clone(),Value::num(2.)];if name=="subband" {a.push(Value::num(2.));}
 let y=tail(&format!("get_{name}"),&a).unwrap();a.push(y);
 assert_eq!(mat(&tail(&format!("put_{name}"),&a).unwrap()).unwrap().real_data(),mat(&x).unwrap().real_data());
 }
 }
}
