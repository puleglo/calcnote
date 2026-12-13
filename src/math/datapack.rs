//! Pure Rust data analysis extensions. Model tags 23 and 24 are private to this engine.
use super::{Dims, Matrix, NODIM, Value, is_dimless};
use statrs::distribution::{ChiSquared, ContinuousCDF, Normal, StudentsT};
fn vec(v: &Value) -> Result<Vec<f64>, String> {
    match v {
        Value::Mat(m)
            if !m.is_complex()
                && (m.rows == 1 || m.cols == 1)
                && !m.is_empty()
                && is_dimless(&m.dims) =>
        {
            let a = m.real_data();
            if a.iter().all(|x| x.is_finite()) {
                Ok(a)
            } else {
                Err("finite data required".into())
            }
        }
        Value::Num(x, d) if x.is_finite() && is_dimless(d) => Ok(vec![*x]),
        _ => Err("expected a finite dimensionless real vector".into()),
    }
}
fn out(a: Vec<f64>) -> Value {
    Value::Mat(Matrix::real(a.len(), 1, a, NODIM))
}
fn scalar(v: &Value) -> Result<f64, String> {
    let x = v.plain_scalar("datapack argument")?;
    if x.is_finite() {
        Ok(x)
    } else {
        Err("finite scalar required".into())
    }
}
fn integer(v: &Value, lo: usize, hi: usize) -> Result<usize, String> {
    let x = scalar(v)?;
    if x.fract() != 0. || x < lo as f64 || x > hi as f64 {
        Err(format!("integer in {lo}..={hi} required"))
    } else {
        Ok(x as usize)
    }
}
fn pair(a: &[Value]) -> Result<(Vec<f64>, Vec<f64>), String> {
    let x = vec(&a[0])?;
    let y = vec(&a[1])?;
    if x.len() != y.len() || x.len() < 2 {
        return Err("equal vectors of length >= 2 required".into());
    }
    Ok((x, y))
}
fn knots(x: &[f64]) -> Result<(), String> {
    if x.windows(2).any(|w| w[0] >= w[1]) {
        Err("strictly increasing nodes required".into())
    } else {
        Ok(())
    }
}
fn ranks(x: &[f64]) -> Vec<f64> {
    let mut ix: Vec<usize> = (0..x.len()).collect();
    ix.sort_by(|&i, &j| x[i].total_cmp(&x[j]));
    let mut r = vec![0.; x.len()];
    let mut i = 0;
    while i < x.len() {
        let mut j = i + 1;
        while j < x.len() && x[ix[j]] == x[ix[i]] {
            j += 1
        }
        for k in i..j {
            r[ix[k]] = (i + j + 1) as f64 / 2.;
        }
        i = j;
    }
    r
}
fn median(x: &[f64]) -> f64 {
    let mut a = x.to_vec();
    a.sort_by(f64::total_cmp);
    (a[(a.len() - 1) / 2] + a[a.len() / 2]) / 2.
}
fn neville(x: &[f64], y: &[f64], q: f64) -> f64 {
    let mut a = y.to_vec();
    for k in 1..x.len() {
        for i in 0..x.len() - k {
            a[i] = ((q - x[i + k]) * a[i] + (x[i] - q) * a[i + 1]) / (x[i] - x[i + k]);
        }
    }
    a[0]
}
fn unique(x: &[f64]) -> Result<(), String> {
    let mut a = x.to_vec();
    a.sort_by(f64::total_cmp);
    if a.windows(2).any(|w| w[0] == w[1]) {
        Err("duplicate interpolation nodes".into())
    } else {
        Ok(())
    }
}
fn thiele(x: &[f64], y: &[f64]) -> Result<Vec<f64>, String> {
    let mut a = y.to_vec();
    let mut c = vec![a[0]];
    for k in 1..x.len() {
        for i in k..x.len() {
            let den = a[i] - c[k - 1];
            if den.abs() < 1e-14 {
                return Err("singular Thiele reciprocal differences".into());
            }
            a[i] = (x[i] - x[k - 1]) / den;
        }
        c.push(a[k]);
    }
    Ok(c)
}
fn rational(x: &[f64], c: &[f64], q: f64) -> f64 {
    let mut v = *c.last().unwrap();
    for i in (0..c.len() - 1).rev() {
        v = c[i] + (q - x[i]) / v;
    }
    v
}
fn local(x: &[f64], y: &[f64], q: f64, span: f64, omit: Option<usize>) -> f64 {
    let mut ix: Vec<_> = (0..x.len()).filter(|i| Some(*i) != omit).collect();
    ix.sort_by(|&i, &j| (x[i] - q).abs().total_cmp(&(x[j] - q).abs()));
    let n = ((span * x.len() as f64).ceil() as usize)
        .max(3)
        .min(ix.len());
    ix.truncate(n);
    let h = ix.iter().map(|&i| (x[i] - q).abs()).fold(0., f64::max) * 1.000001;
    let (mut sw, mut sx, mut sy, mut sxx, mut sxy) = (0., 0., 0., 0., 0.);
    for i in ix {
        let t = x[i] - q;
        let w = if h == 0. {
            1.
        } else {
            (1. - (t.abs() / h).powi(3)).powi(3)
        };
        sw += w;
        sx += w * t;
        sy += w * y[i];
        sxx += w * t * t;
        sxy += w * t * y[i];
    }
    let det = sw * sxx - sx * sx;
    if det.abs() < 1e-20 {
        sy / sw
    } else {
        (sy * sxx - sx * sxy) / det
    }
}
fn basis(t: &[f64], d: usize, q: f64) -> Vec<f64> {
    let n = t.len() - d - 1;
    let mut b = vec![0.; t.len() - 1];
    for i in 0..b.len() {
        if (q >= t[i] && q < t[i + 1]) || (q == t[t.len() - 1] && i == n - 1) {
            b[i] = 1.;
        }
    }
    for k in 1..=d {
        for i in 0..t.len() - k - 1 {
            b[i] = if t[i + k] > t[i] {
                (q - t[i]) / (t[i + k] - t[i]) * b[i]
            } else {
                0.
            } + if t[i + k + 1] > t[i + 1] {
                (t[i + k + 1] - q) / (t[i + k + 1] - t[i + 1]) * b[i + 1]
            } else {
                0.
            };
        }
    }
    b.truncate(n);
    b
}
pub(super) fn spline_interp(
    rest: &[f64],
    d: usize,
    q: &Value,
    dims: Dims,
) -> Result<Value, String> {
    let nt = rest[0] as usize;
    if rest.len() < nt + 2 {
        return Err("invalid spline model".into());
    }
    let t = &rest[1..=nt];
    let c = &rest[nt + 1..];
    super::map(q, dims, |q| {
        basis(t, d, q).iter().zip(c).map(|(a, b)| a * b).sum()
    })
}
pub(super) fn call(name: &str, a: &[Value], origin: f64) -> Option<Result<Value, String>> {
    if name=="Nipals" { return Some(nipals(a)); }

    if matches!(name, "kendltau" | "sinfit" | "logfit") { return Some((|| {
        let narg=if name=="kendltau" {2}else{3};
        if a.len()!=narg {return Err(format!("{name} expects {narg} arguments"));}
        let (x,y)=pair(a)?;
        if name=="kendltau" {
            let (mut score,mut nx,mut ny)=(0f64,0f64,0f64);
            for i in 0..x.len() {for j in 0..i {
                let dx=if x[i]==x[j] {0.}else if x[i]>x[j] {1.}else{-1.};
                let dy=if y[i]==y[j] {0.}else if y[i]>y[j] {1.}else{-1.};
                score+=dx*dy; nx+=dx*dx; ny+=dy*dy;
            }}
            if nx*ny==0. {return Err("constant ranks".into());}
            let tau=score/(nx*ny).sqrt(); let n=x.len() as f64;
            let z=tau/((4.*n+10.)/(9.*n*(n-1.))).sqrt();
            return Ok(out(vec![tau,z,2.*Normal::new(0.,1.).unwrap().sf(z.abs())]));
        }
        let g=vec(&a[2])?; let n=if name=="sinfit" && g.len()==4 {4}else{3};
        if g.len()!=n || x.len()<n {return Err("invalid guess length or insufficient samples".into());}
        let residual=|p:&[f64]| -> Result<Vec<f64>,String> {
            x.iter().zip(&y).map(|(&x,&y)| {
                let v=if name=="sinfit" {p[0]*(p[1]*x+p[2]).sin()+p.get(3).copied().unwrap_or(0.)}else{
                    if x+p[1]<=0. {return Err("logfit requires x+b > 0".into());}
                    p[0]*(x+p[1]).ln()+p[2]
                }; if v.is_finite() {Ok(v-y)}else{Err("nonfinite fit".into())}
            }).collect()
        };
        let (p,_,_,ok)=super::levenberg_marquardt(g,1000,residual)?;
        if !ok {return Err("nonlinear fit did not converge".into());} Ok(out(p))
    })()); }
    if name=="Binterp" {return Some((|| {if a.len()!=2 {return Err("Binterp expects query,model".into());} {let c=vec(&a[1])?; if c.len()<4 || c[0]!=23. {return Err("invalid spline model".into());} spline_interp(&c[2..],integer(&Value::num(c[1]),0,20)?,&a[0],NODIM)}})());}
    if name=="Thiele" {return Some((|| {if a.len()!=3 {return Err("Thiele expects nodes,coefficients,query".into());} let x=vec(&a[0])?;let c=vec(&a[1])?;if x.len()!=c.len() {return Err("node and coefficient lengths differ".into());} super::map(&a[2],NODIM,|q| rational(&x,&c,q))})());}
    if name=="qqplot" {return Some((|| {
        if a.is_empty() || a.len()>2 {return Err("qqplot expects data[,distribution or data]".into());}
        let mut x=vec(&a[0])?; x.sort_by(f64::total_cmp);
        let y=if a.len()==1 || matches!(&a[1],Value::Str(_)) {
            let law=if a.len()==1 {"normal"} else if let Value::Str(s)=&a[1] {s.as_str()}else{unreachable!()};
            if !matches!(law,"normal"|"weibull") {return Err("unsupported qqplot distribution".into());}
            (0..x.len()).map(|i| {let p=(i as f64+0.5)/x.len() as f64;if law=="normal" {Normal::new(0.,1.).unwrap().inverse_cdf(p)}else{(-(1.-p).ln()).ln()}}).collect::<Vec<_>>()
        }else{let mut y=vec(&a[1])?;y.sort_by(f64::total_cmp);if y.len()!=x.len(){return Err("qqplot data lengths differ".into());}y};
        Ok(Value::Mat(Matrix::real(x.len(),2,y.into_iter().zip(x).flat_map(|(y,x)|[y,x]).collect(),NODIM)))
    })());}
    let arity = match name {
        "Rank" | "order" | "Thielecoeff" | "polycoeff" | "kendltau2" | "contingtbl" => {
            if matches!(name, "Thielecoeff" | "polycoeff") {
                2
            } else {
                1
            }
        }
        "stderr" | "percentile" | "trim" | "VSmooth" | "Spear" | "medfit" | "supsmooth"
        | "Grubbs" => 2,
        "predict" | "rationalint" | "polyint" | "Scale" | "localmin" | "localmax" | "loess"
        | "Spline2" => 3,
        "bspline" => 4,
        "polyiter" | "Bicubic2D" | "rationalfit" | "rationalfitnp" => 5,
        _ => return None,
    };
    Some((|| {
        if a.len() != arity && !(name=="rationalfitnp" && a.len()==6) {
            return Err(format!("{name} expects {arity} arguments"));
        }
        if name=="rationalfitnp" && a.len()==6 && scalar(&a[5])?<=0. {return Err("fit accuracy must be positive".into());}
        let x = if matches!(name, "Scale" | "kendltau2" | "contingtbl") {
            Vec::new()
        } else {
            vec(&a[0])?
        };
        match name {
            "Rank" => Ok(out(ranks(&x))),
            "order" => {
                let mut ix: Vec<_> = (0..x.len()).collect();
                ix.sort_by(|&i, &j| x[i].total_cmp(&x[j]));
                Ok(out(ix.iter().map(|&i| i as f64 + origin).collect()))
            }
            "percentile" => {
                let p = scalar(&a[1])?;
                if !(0. ..=1.).contains(&p) {
                    return Err("percentile probability must be in [0,1]".into());
                }
                let mut x = x;
                x.sort_by(f64::total_cmp);
                let q = p * (x.len() - 1) as f64;
                let i = q.floor() as usize;
                Ok(Value::num(
                    x[i] + (q - i as f64) * (x[q.ceil() as usize] - x[i]),
                ))
            }
            "trim" => {
                let ix = vec(&a[1])?;
                if ix
                    .iter()
                    .any(|i| i.fract() != 0. || *i < origin || *i >= origin + x.len() as f64)
                {
                    return Err("trim index out of bounds".into());
                }
                Ok(out(x
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !ix.contains(&(*i as f64 + origin)))
                    .map(|(_, v)| *v)
                    .collect()))
            }
            "Scale" => {
                let Value::Mat(m) = &a[0] else {
                    return Err("Scale requires a real matrix".into());
                };
                if m.is_complex() || m.is_empty() || !is_dimless(&m.dims) {
                    return Err("Scale requires dimensionless real data".into());
                }
                let v = m.real_data();
                let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
                let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let b = scalar(&a[1])?;
                let c = scalar(&a[2])?;
                if hi == lo || b >= c || v.iter().any(|v| !v.is_finite()) {
                    return Err("invalid scaling range".into());
                }
                Ok(Value::Mat(Matrix::real(
                    m.rows,
                    m.cols,
                    v.iter()
                        .map(|v| b + (v - lo) / (hi - lo) * (c - b))
                        .collect(),
                    NODIM,
                )))
            }
            "VSmooth" => {
                let w = vec(&a[1])?;
                if w.len() != 1 && w.len() != x.len() {
                    return Err("window vector must match data".into());
                }
                let mut y = Vec::new();
                for i in 0..x.len() {
                    let z = w[if w.len() == 1 { 0 } else { i }];
                    if z < 1. || z.fract() != 0. || z > x.len() as f64 {
                        return Err("invalid smoothing window".into());
                    }
                    let h = z as usize / 2;
                    let lo = i.saturating_sub(h);
                    let hi = (i + h + 1).min(x.len());
                    y.push(x[lo..hi].iter().sum::<f64>() / (hi - lo) as f64);
                }
                Ok(out(y))
            }
            "predict" => {
                let m = integer(&a[1], 1, x.len() - 1)?;
                let n = integer(&a[2], 1, 250000)?;
                let coefficients =
                    super::signal::call("burg", &[a[0].clone(), Value::num(m as f64)]).unwrap()?;
                let c: Vec<_> = vec(&coefficients)?[1..].iter().map(|v| -*v).collect();
                let mut y = x;
                let mut z = Vec::new();
                for _ in 0..n {
                    let v = (0..m).map(|j| c[j] * y[y.len() - 1 - j]).sum();
                    y.push(v);
                    z.push(v);
                }
                Ok(out(z))
            }
            "Grubbs" => grubbs(&x, &a[1], origin),
            "kendltau2" | "contingtbl" => table(name, &a[0]),
            _ => {
                let (x, y) = if name == "Bicubic2D" {
                    (vec(&a[0])?, vec(&a[1])?)
                } else {
                    pair(a)?
                };
                match name {
                    "polyint" | "polyiter" | "polycoeff" | "Thielecoeff" | "rationalint" => {
                        unique(&x)?;
                        if name == "Thielecoeff" {
                            return Ok(out(thiele(&x, &y)?));
                        }
                        if name == "polycoeff" {
                            let c = super::polynomial_fit(&x, &y, x.len() - 1)?;
                            let center = c[1];
                            let scale = c[2];
                            let mut p = vec![0.; x.len()];
                            for &v in c[3..].iter().rev() {
                                for j in (1..p.len()).rev() {
                                    p[j] = (p[j - 1] - center * p[j]) / scale;
                                }
                                p[0] = v - center * p[0] / scale;
                            }
                            return Ok(out(p));
                        }
                        let q = scalar(&a[2])?;
                        if name == "polyiter" {
                            let n = integer(&a[3], 1, x.len() - 1)?;
                            let e = scalar(&a[4])?;
                            if e <= 0. {
                                return Err("positive tolerance required".into());
                            }
                            let mut ix: Vec<_> = (0..x.len()).collect();
                            ix.sort_by(|&i, &j| (x[i] - q).abs().total_cmp(&(x[j] - q).abs()));
                            let xx: Vec<_> = ix.iter().map(|&i| x[i]).collect();
                            let yy: Vec<_> = ix.iter().map(|&i| y[i]).collect();
                            let mut prev = yy[0];
                            for k in 1..=n {
                                let v = neville(&xx[..=k], &yy[..=k], q);
                                if (v - prev).abs() < e {
                                    return Ok(out(vec![1., k as f64, v]));
                                }
                                prev = v;
                            }
                            return Ok(out(vec![0., n as f64, prev]));
                        }
                        let v = if name == "polyint" {
                            neville(&x, &y, q)
                        } else if let Some(i) = x.iter().position(|v| *v == q) {
                            y[i]
                        } else {
                            rat_value(&x, &y, q)?
                        };
                        if !v.is_finite() {
                            return Err("interpolation pole".into());
                        }
                        let error = if x.iter().any(|x| *x == q) {
                            0.
                        } else if name == "polyint" {
                            v - neville(&x[..x.len() - 1], &y[..y.len() - 1], q)
                        } else {
                            v - rat_value(&x[..x.len() - 1], &y[..y.len() - 1], q)?
                        };
                        Ok(out(vec![v, error]))
                    }
                    "stderr" => {
                        if x.len() < 3 {
                            return Err("stderr needs at least 3 samples".into());
                        }
                        let c = super::polynomial_fit(&x, &y, 1)?;
                        let rss = x
                            .iter()
                            .zip(&y)
                            .map(|(x, y)| (y - c[3] - c[4] * (x - c[1]) / c[2]).powi(2))
                            .sum::<f64>();
                        Ok(Value::num((rss / (x.len() - 2) as f64).sqrt()))
                    }
                    "medfit" => {
                        let mut ix: Vec<_> = (0..x.len()).collect();
                        ix.sort_by(|&i, &j| x[i].total_cmp(&x[j]));
                        if x.len() < 3 {
                            return Err("medfit needs 3 samples".into());
                        }
                        let n = x.len();
                        let k = n / 3;
                        let groups = [&ix[..k], &ix[k..n - k], &ix[n - k..]];
                        let mx: Vec<_> = groups
                            .iter()
                            .map(|g| median(&g.iter().map(|&i| x[i]).collect::<Vec<_>>()))
                            .collect();
                        let my: Vec<_> = groups
                            .iter()
                            .map(|g| median(&g.iter().map(|&i| y[i]).collect::<Vec<_>>()))
                            .collect();
                        if mx[2] == mx[0] {
                            return Err("degenerate x data".into());
                        }
                        let b = (my[2] - my[0]) / (mx[2] - mx[0]);
                        Ok(out(vec![
                            (0..3).map(|i| my[i] - b * mx[i]).sum::<f64>() / 3.,
                            b,
                        ]))
                    }
                    "loess" | "supsmooth" => {
                        knots(&x)?;
                        let s = if name == "loess" {
                            scalar(&a[2])?
                        } else {
                            let mut best = (f64::INFINITY, 0.5);
                            for s in [0.05, 0.2, 0.5] {
                                let err = (0..x.len())
                                    .map(|i| (y[i] - local(&x, &y, x[i], s, Some(i))).powi(2))
                                    .sum();
                                if err < best.0 {
                                    best = (err, s)
                                }
                            }
                            best.1
                        };
                        if s <= 0. || s > 1. {
                            return Err("span must be in (0,1]".into());
                        }
                        let fitted: Vec<_> = x.iter().map(|q| local(&x, &y, *q, s, None)).collect();
                        if name == "loess" {
                            let mut model = vec![24.];
                            model.extend(fitted);
                            Ok(out(model))
                        } else {
                            Ok(out(fitted))
                        }
                    }
                    "localmin" | "localmax" => {
                        let g = integer(&a[2], 1, x.len())?;
                        let mut z = Vec::new();
                        for i in g..x.len().saturating_sub(g) {
                            if (i - g..=i + g).filter(|j| *j != i).all(|j| {
                                if name == "localmin" {
                                    y[i] < y[j]
                                } else {
                                    y[i] > y[j]
                                }
                            }) {
                                z.extend([x[i], y[i]]);
                            }
                        }
                        Ok(Value::Mat(Matrix::real(z.len() / 2, 2, z, NODIM)))
                    }
                    "Spear" => {
                        let r = ranks(&x);
                        let s = ranks(&y);
                        let n = x.len() as f64;
                        let d = r.iter().zip(&s).map(|(r, s)| (r - s).powi(2)).sum::<f64>();
                        let avg = (n + 1.) / 2.;
                        let cov = r
                            .iter()
                            .zip(&s)
                            .map(|(r, s)| (r - avg) * (s - avg))
                            .sum::<f64>();
                        let var = |r: &[f64]| r.iter().map(|r| (r - avg).powi(2)).sum::<f64>();
                        let rho = cov / (var(&r) * var(&s)).sqrt();
                        if !rho.is_finite() {
                            return Err("constant ranks".into());
                        }
                        let z =
                            (d - var(&r) - var(&s)) / (4. * var(&r) * var(&s) / (n - 1.)).sqrt();
                        let p = 2. * Normal::new(0., 1.).unwrap().sf(z.abs());
                        let pr = if n > 2. {
                            2. * StudentsT::new(0., 1., n - 2.)
                                .unwrap()
                                .sf((rho * ((n - 2.) / (1. - rho * rho)).sqrt()).abs())
                        } else {
                            1.
                        };
                        Ok(out(vec![d, z, p, rho, pr]))
                    }
                    "Grubbs" => unreachable!(),
                    "Bicubic2D" => {
                        knots(&x)?;
                        knots(&y)?;
                        let Value::Mat(z) = &a[2] else {
                            return Err("Z must be a matrix".into());
                        };
                        if z.rows != x.len() || z.cols != y.len() || z.is_complex() {
                            return Err("Z shape must match grid".into());
                        }
                        let q = scalar(&a[3])?;
                        let r = scalar(&a[4])?;
                        let select = |v: &[f64], q: f64| {
                            let i = v
                                .partition_point(|v| *v < q)
                                .saturating_sub(2)
                                .min(v.len().saturating_sub(4));
                            i..(i + 4).min(v.len())
                        };
                        let ix = select(&x, q);
                        let iy = select(&y, r);
                        let xx = x[ix.clone()].to_vec();
                        let yy = y[iy.clone()].to_vec();
                        let row: Vec<_> = ix
                            .map(|i| {
                                neville(
                                    &yy,
                                    &iy.clone().map(|j| z.get(i, j)).collect::<Vec<_>>(),
                                    r,
                                )
                            })
                            .collect();
                        Ok(Value::num(neville(&xx, &row, q)))
                    }
                    "bspline" | "Spline2" => {
                        knots(&x)?;
                        let d = integer(
                            &a[if name == "bspline" { 3 } else { 2 }],
                            1,
                            3.min(x.len() - 1),
                        )?;
                        let u = if name == "bspline" {
                            vec(&a[2])?
                        } else {
                            let mut u = vec![x[0]];
                            for i in 1..x.len() - d - 1 {
                                u.push(x[i + d / 2]);
                            }
                            u.push(x[x.len() - 1]);
                            u
                        };
                        knots(&u)?;
                        if u.len() != x.len() - d + 1 && u.len() != x.len() - d {
                            return Err("invalid number of spline knots".into());
                        }
                        let mut t = vec![x[0]; d + 1];
                        t.extend(u.into_iter().filter(|v| *v > x[0] && *v < x[x.len() - 1]));
                        t.extend(vec![x[x.len() - 1]; d + 1]);
                        let nc = t.len() - d - 1;
                        let design = x.iter().flat_map(|q| basis(&t, d, *q)).collect();
                        let c = super::least_squares(design, x.len(), nc, &y)?;
                        let mut model = vec![23., d as f64, t.len() as f64];
                        model.extend(t);
                        model.extend(c);
                        Ok(out(model))
                    }
                    "rationalfit" | "rationalfitnp" => fit(name, a, &x, &y),
                    _ => Err(format!("{name}: unsupported input")),
                }
            }
        }
    })())
}
fn table(name: &str, v: &Value) -> Result<Value, String> {
    let Value::Mat(t) = v else {
        return Err("contingency matrix required".into());
    };
    if t.rows < 2
        || t.cols < 2
        || t.is_complex()
        || !is_dimless(&t.dims)
        || t.real_data().iter().any(|v| !v.is_finite() || *v < 0.)
    {
        return Err("nonnegative contingency matrix required".into());
    }
    let r: Vec<f64> = (0..t.rows)
        .map(|i| (0..t.cols).map(|j| t.get(i, j)).sum())
        .collect();
    let c: Vec<f64> = (0..t.cols)
        .map(|j| (0..t.rows).map(|i| t.get(i, j)).sum())
        .collect();
    let n = r.iter().sum::<f64>();
    if n <= 1. {
        return Err("insufficient counts".into());
    }
    if name == "contingtbl" {
        let mut chi = 0.;
        for i in 0..t.rows {
            for j in 0..t.cols {
                let e = r[i] * c[j] / n;
                if e > 0. {
                    chi += (t.get(i, j) - e).powi(2) / e;
                }
            }
        }
        let nr = r.iter().filter(|v| **v > 0.).count();
        let nc = c.iter().filter(|v| **v > 0.).count();
        if nr < 2 || nc < 2 {
            return Err("empty contingency margins".into());
        }
        let df = ((nr - 1) * (nc - 1)) as f64;
        Ok(out(vec![
            chi,
            df,
            ChiSquared::new(df).unwrap().sf(chi),
            (chi / (n * (nr.min(nc) - 1) as f64)).sqrt(),
            (chi / (chi + n)).sqrt(),
        ]))
    } else {
        let mut score = 0.;
        for i in 0..t.rows {
            for j in 0..t.cols {
                for k in i + 1..t.rows {
                    for l in 0..t.cols {
                        score += t.get(i, j)
                            * t.get(k, l)
                            * if l > j {
                                1.
                            } else if l < j {
                                -1.
                            } else {
                                0.
                            };
                    }
                }
            }
        }
        let pairs = n * (n - 1.) / 2.;
        let tx = r.iter().map(|v| v * (v - 1.) / 2.).sum::<f64>();
        let ty = c.iter().map(|v| v * (v - 1.) / 2.).sum::<f64>();
        let tau = score / ((pairs - tx) * (pairs - ty)).sqrt();
        if !tau.is_finite() {
            return Err("degenerate table".into());
        }
        let z = tau / ((4. * n + 10.) / (9. * n * (n - 1.))).sqrt();
        Ok(out(vec![
            tau,
            z,
            2. * Normal::new(0., 1.).unwrap().sf(z.abs()),
        ]))
    }
}
fn grubbs(x: &[f64], a: &Value, origin: f64) -> Result<Value, String> {
    let alpha = scalar(a)?;
    if x.len() < 3 || alpha <= 0. || alpha >= 1. {
        return Err("Grubbs requires n>=3 and alpha in (0,1)".into());
    }
    let n = x.len() as f64;
    let avg = x.iter().sum::<f64>() / n;
    let sd = (x.iter().map(|v| (v - avg).powi(2)).sum::<f64>() / (n - 1.)).sqrt();
    if sd == 0. {
        return Err("constant data".into());
    }
    let t = StudentsT::new(0., 1., n - 2.)
        .unwrap()
        .inverse_cdf(1. - alpha / (2. * n));
    let critical = (n - 1.) / n.sqrt() * (t * t / (n - 2. + t * t)).sqrt();
    let g: Vec<_> = x.iter().map(|v| (v - avg).abs() / sd).collect();
    let mut ix: Vec<_> = (0..x.len()).filter(|&i| g[i] > critical).collect();
    if ix.is_empty() {
        ix.push((0..x.len()).max_by(|&i, &j| g[i].total_cmp(&g[j])).unwrap());
    }
    let data = ix
        .iter()
        .flat_map(|&i| [i as f64 + origin, g[i], g[i] - critical])
        .collect();
    Ok(Value::Mat(Matrix::real(ix.len(), 3, data, NODIM)))
}
fn fit(name: &str, a: &[Value], x: &[f64], y: &[f64]) -> Result<Value, String> {
    let conf = scalar(&a[2])?;
    if conf <= 0. || conf >= 1. {
        return Err("confidence must be in (0,1)".into());
    }
    let m = integer(&a[3], 0, 20)?;
    let n = integer(&a[4], 0, 20)?;
    let k = m + n + 1;
    if x.len() <= k {
        return Err("insufficient samples for confidence limits".into());
    }
    let mut design = Vec::new();
    for (&x, &y) in x.iter().zip(y) {
        design.extend((0..=m).map(|j| x.powi(j as i32)));
        design.extend((1..=n).map(|j| -y * x.powi(j as i32)));
    }
    let mut c = super::least_squares(design, x.len(), k, y)?;
    let evaluate = |c: &[f64], x: f64| {
        let p = (0..=m).map(|j| c[j] * x.powi(j as i32)).sum::<f64>();
        let q = 1. + (1..=n).map(|j| c[m + j] * x.powi(j as i32)).sum::<f64>();
        (p, q)
    };
    for _ in 0..100 {
        let mut jac = Vec::new();
        let mut residual = Vec::new();
        for (&x, &y) in x.iter().zip(y) {
            let (p, q) = evaluate(&c, x);
            if q.abs() < 1e-12 {
                return Err("fit encountered denominator pole".into());
            }
            residual.push(y - p / q);
            jac.extend((0..=m).map(|j| x.powi(j as i32) / q));
            jac.extend((1..=n).map(|j| -p * x.powi(j as i32) / (q * q)));
        }
        let delta = super::least_squares(jac, x.len(), k, &residual)?;
        let rss = residual.iter().map(|r| r * r).sum::<f64>();
        let mut step = 1.;
        let mut accepted = false;
        for _ in 0..25 {
            let next: Vec<_> = c.iter().zip(&delta).map(|(c, d)| c + step * d).collect();
            let err = x
                .iter()
                .zip(y)
                .map(|(&x, &y)| {
                    let (p, q) = evaluate(&next, x);
                    (y - p / q).powi(2)
                })
                .sum::<f64>();
            if err < rss {
                c = next;
                accepted = true;
                break;
            }
            step *= 0.5;
        }
        if !accepted || delta.iter().map(|d| d.abs() * step).fold(0., f64::max) < 1e-9 {
            break;
        }
    }
    if name == "rationalfitnp" {
        let lo = x.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = x.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let mut last = evaluate(&c, lo).1;
        for i in 1..=4096 {
            let q = evaluate(&c, lo + (hi - lo) * i as f64 / 4096.).1;
            if q * last <= 0. || q.abs() < 1e-10 {
                return Err("no-pole rational fit could not be found".into());
            }
            last = q;
        }
    }
    let mut jac = Vec::new();
    let mut rss = 0.;
    for (&x, &y) in x.iter().zip(y) {
        let (p, q) = evaluate(&c, x);
        rss += (y - p / q).powi(2);
        jac.extend((0..=m).map(|j| x.powi(j as i32) / q));
        jac.extend((1..=n).map(|j| -p * x.powi(j as i32) / (q * q)));
    }
    let factor = StudentsT::new(0., 1., (x.len() - k) as f64)
        .unwrap()
        .inverse_cdf((1. + conf) / 2.)
        * (rss / (x.len() - k) as f64).sqrt();
    let mut variance = vec![0.; k];
    for i in 0..x.len() {
        let mut unit = vec![0.; x.len()];
        unit[i] = 1.;
        let col = super::least_squares(jac.clone(), x.len(), k, &unit)?;
        for j in 0..k {
            variance[j] += col[j] * col[j];
        }
    }
    let data = (0..k)
        .flat_map(|j| {
            let e = factor * variance[j].sqrt();
            [c[j], c[j] - e, c[j] + e]
        })
        .collect();
    Ok(Value::Mat(Matrix::real(k, 3, data, NODIM)))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn v(x: &[f64]) -> Value {
        out(x.to_vec())
    }
    fn run(n: &str, a: Vec<Value>) -> Value {
        call(n, &a, 0.).unwrap().unwrap()
    }
    fn data(v: Value) -> Vec<f64> {
        match v {
            Value::Mat(m) => m.real_data(),
            Value::Num(x, _) => vec![x],
            _ => panic!(),
        }
    }
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-7, "{a} != {b}")
    }
    #[test]
    fn ranks_order_quantiles_trim() {
        let x = v(&[30., 10., 10., 20.]);
        assert_eq!(data(run("Rank", vec![x.clone()])), [4., 1.5, 1.5, 3.]);
        assert_eq!(data(run("order", vec![x.clone()])), [1., 2., 3., 0.]);
        close(
            data(run("percentile", vec![x.clone(), Value::num(0.5)]))[0],
            15.,
        );
        assert_eq!(data(run("trim", vec![x, v(&[1., 3.])])), [30., 10.]);
        assert_eq!(
            data(call("order", &[v(&[2., 1.])], 1.).unwrap().unwrap()),
            [2., 1.]
        );
    }
    #[test]
    fn polynomial_interpolation() {
        let x = v(&[0., 1., 2., 3.]);
        let y = v(&[1., 4., 9., 16.]);
        close(
            data(run("polyint", vec![x.clone(), y.clone(), Value::num(1.5)]))[0],
            6.25,
        );
        let c = data(run("polycoeff", vec![x.clone(), y.clone()]));
        for (a, b) in c.iter().zip([1., 2., 1., 0.]) {
            close(*a, b)
        }
        let a = data(run(
            "polyiter",
            vec![x, y, Value::num(1.5), Value::num(3.), Value::num(1e-8)],
        ));
        close(a[2], 6.25);
    }
    #[test]
    fn rational_interpolation() {
        let x = v(&[0., 1., 2.]);
        let y = v(&[1., 0.5, 1. / 3.]);
        let c = data(run("Thielecoeff", vec![x.clone(), y.clone()]));
        close(rational(&[0., 1., 2.], &c, 0.5), 2. / 3.);
        close(
            data(run("rationalint", vec![x, y, Value::num(0.5)]))[0],
            2. / 3.,
        );
    }
    #[test]
    fn regression_and_prediction() {
        let x = v(&[0., 1., 2., 3., 4., 5.]);
        let y = v(&[1., 3., 5., 7., 9., 11.]);
        close(data(run("stderr", vec![x.clone(), y.clone()]))[0], 0.);
        let c = data(run("medfit", vec![x.clone(), y.clone()]));
        close(c[0], 1.);
        close(c[1], 2.);
        let c = data(run("Spear", vec![x.clone(), y.clone()]));
        close(c[3], 1.);
        let c = data(run(
            "predict",
            vec![v(&[1., 1., 1., 1., 1.]), Value::num(1.), Value::num(2.)],
        ));
        close(c[0], 1.);
        close(c[1], 1.);
        for name in ["rationalfit", "rationalfitnp"] {
            let c = data(run(
                name,
                vec![
                    x.clone(),
                    y.clone(),
                    Value::num(0.95),
                    Value::num(1.),
                    Value::num(0.),
                ],
            ));
            close(c[0], 1.);
            close(c[3], 2.);
        }
    }
    #[test]
    fn smoothing_scaling_extrema() {
        let x = v(&[0., 1., 2., 3., 4., 5.]);
        let y = v(&[1., 3., 5., 7., 9., 11.]);
        let c = data(run("supsmooth", vec![x.clone(), y.clone()]));
        for (a, b) in c.iter().zip([1., 3., 5., 7., 9., 11.]) {
            close(*a, b)
        }
        let c = data(run("loess", vec![x, y, Value::num(0.8)]));
        close(c[1], 1.);
        let c = data(run("VSmooth", vec![v(&[0., 3., 0.]), Value::num(3.)]));
        close(c[1], 1.);
        let c = data(run(
            "Scale",
            vec![v(&[2., 4., 6.]), Value::num(-1.), Value::num(1.)],
        ));
        assert_eq!(c, [-1., 0., 1.]);
        let c = data(run(
            "localmax",
            vec![v(&[0., 1., 2.]), v(&[0., 2., 0.]), Value::num(1.)],
        ));
        assert_eq!(c, [1., 2.]);
        let c = data(run(
            "localmin",
            vec![v(&[0., 1., 2.]), v(&[2., 0., 2.]), Value::num(1.)],
        ));
        assert_eq!(c, [1., 0.]);
    }
    #[test]
    fn splines_and_grid() {
        let x = v(&[0., 1., 2., 3.]);
        let y = v(&[1., 3., 5., 7.]);
        for (name, args) in [
            (
                "bspline",
                vec![x.clone(), y.clone(), v(&[0., 3.]), Value::num(3.)],
            ),
            ("Spline2", vec![x.clone(), y, Value::num(3.)]),
        ] {
            let c = data(run(name, args));
            close(
                data(spline_interp(&c[2..], c[1] as usize, &Value::num(1.5), NODIM).unwrap())[0],
                4.,
            );
        }
        let z = Value::Mat(Matrix::real(
            4,
            4,
            (0..4)
                .flat_map(|i| (0..4).map(move |j| i as f64 + 2. * j as f64))
                .collect(),
            NODIM,
        ));
        close(
            data(run(
                "Bicubic2D",
                vec![x.clone(), x, z, Value::num(1.5), Value::num(2.5)],
            ))[0],
            6.5,
        );
    }
    #[test]
    fn tables_and_outliers() {
        let t = Value::Mat(Matrix::real(2, 2, vec![10., 0., 0., 10.], NODIM));
        let c = data(run("contingtbl", vec![t.clone()]));
        close(c[0], 20.);
        close(c[3], 1.);
        close(data(run("kendltau2", vec![t]))[0], 1.);
        let c = data(run(
            "Grubbs",
            vec![v(&[0., 0., 0., 0., 0., 0., 0., 10.]), Value::num(0.05)],
        ));
        close(c[0], 7.);
        assert!(c[2] > 0.);
    }
    #[test]
    fn rejects_invalid_inputs() {
        for (name, a) in [
            ("polyint", vec![v(&[1., 1.]), v(&[2., 3.]), Value::num(1.)]),
            ("percentile", vec![v(&[1., 2.]), Value::num(2.)]),
            ("trim", vec![v(&[1., 2.]), Value::num(2.)]),
            (
                "predict",
                vec![v(&[1., 2.]), Value::num(-1.), Value::num(1.)],
            ),
        ] {
            assert!(call(name, &a, 0.).unwrap().is_err());
        }
        assert!(call("sin", &[], 0.).is_none());
    }
}
// Solve the balanced numerator/denominator interpolation equations directly.
fn rat_value(x: &[f64], y: &[f64], q: f64) -> Result<f64, String> {
    if let Some(i) = x.iter().position(|v| *v == q) {
        return Ok(y[i]);
    }
    let m = (x.len() - 1) / 2;
    let n = x.len() - 1 - m;
    let center = (x[0] + x[x.len() - 1]) / 2.;
    let scale = x.iter().map(|v| (v - center).abs()).fold(1., f64::max);
    let mut design = Vec::new();
    for (&x, &y) in x.iter().zip(y) {
        let t = (x - center) / scale;
        design.extend((0..=m).map(|j| t.powi(j as i32)));
        design.extend((1..=n).map(|j| -y * t.powi(j as i32)));
    }
    let c = super::least_squares(design, x.len(), x.len(), y)?;
    let t = (q - center) / scale;
    let p = (0..=m).map(|j| c[j] * t.powi(j as i32)).sum::<f64>();
    let d = 1. + (1..=n).map(|j| c[m + j] * t.powi(j as i32)).sum::<f64>();
    if d.abs() < 1e-14 {
        Err("rational interpolation pole".into())
    } else {
        Ok(p / d)
    }
}

#[cfg(test)]
mod tail_tests {
 use super::*;
 #[test] fn normal_qqplot(){let x=out(vec![3.,1.,2.]);let v=call("qqplot",&[x,Value::Str("normal".into())],0.).unwrap().unwrap();if let Value::Mat(m)=v {assert_eq!(m.cols,2);assert_eq!(m.get(1,1),2.);assert!(m.get(1,0).abs()<1e-12);}else{panic!()}}
 #[test] fn thiele_nodes(){let x=out(vec![0.,1.,2.]);let y=out(vec![1.,2.,4.]);let c=call("Thielecoeff",&[x.clone(),y],0.).unwrap().unwrap();let v=call("Thiele",&[x,c,Value::num(1.)],0.).unwrap().unwrap();assert!((v.scalar().unwrap()-2.).abs()<1e-12);}
}

#[cfg(test)] mod p6b_tests {
 use super::*;
 #[test] fn kendall_and_nonlinear_fits(){
  let x=out((0..60).map(|i|i as f64/10.).collect());
  let t=call("kendltau",&[x.clone(),x.clone()],0.).unwrap().unwrap().to_vec();assert_eq!(t[0],1.);assert_eq!(t.len(),3);
  assert!(call("kendltau",&[out(vec![1.,1.]),out(vec![1.,2.])],0.).unwrap().is_err());
  for (name,p,g) in [("sinfit",vec![2.,1.3,0.2,0.7],vec![1.8,1.2,0.1,0.5]),("logfit",vec![2.,1.3,0.2],vec![1.8,1.2,0.1])] {
   let y=out(x.to_vec().iter().map(|x|if name=="sinfit" {p[0]*(p[1]*x+p[2]).sin()+p.get(3).copied().unwrap_or(0.)}else{p[0]*(x+p[1]).ln()+p[2]}).collect());
   let fit=call(name,&[x.clone(),y,out(g)],0.).unwrap().unwrap().to_vec();for (a,b) in fit.iter().zip(p){assert!((a-b).abs()<1e-6,"{name}: {fit:?}");}
  }
 }
}

// NIPALS returns scores, loadings, cumulative explained variance and residuals.
fn nipals(a: &[Value]) -> Result<Value,String> {
    if !(4..=5).contains(&a.len()) {return Err("Nipals expects data,components,maxiter,[scaling],accuracy".into());}
    let Value::Mat(m)=&a[0] else {return Err("Nipals requires a real matrix".into());};
    if m.is_empty() || m.is_complex() || !is_dimless(&m.dims) || !m.real_data().iter().all(|v|v.is_finite()) {return Err("Nipals requires finite real data without units".into());}
    let k=integer(&a[1],1,m.rows.min(m.cols))?;
    let maxiter=integer(&a[2],1,100000)?;
    let scale=if a.len()==5 {match &a[3] {Value::Str(s) if s=="scale"=>true,Value::Str(s) if s=="noscale"=>false,_=>return Err("scaling must be scale or noscale".into())}}else{false};
    let acc=a.last().unwrap().plain_scalar("accuracy")?;
    if !acc.is_finite() || acc<=0. {return Err("accuracy must be positive".into());}
    let (n,d)=(m.rows,m.cols); let mut e=m.real_data();
    for c in 0..d {
        let mean=(0..n).map(|r|e[r*d+c]).sum::<f64>()/n as f64;
        let sd=if scale && n>1 {((0..n).map(|r|(e[r*d+c]-mean).powi(2)).sum::<f64>()/(n-1) as f64).sqrt()}else{1.};
        for r in 0..n {e[r*d+c]=if sd==0. {0.}else{(e[r*d+c]-mean)/sd};}
    }
    let total=e.iter().map(|x|x*x).sum::<f64>();
    let mut scores=vec![0.;n*k];let mut loadings=vec![0.;d*k];let mut variance=Vec::new();
    for component in 0..k {
        let c=(0..d).max_by(|&a,&b| (0..n).map(|r|e[r*d+a].powi(2)).sum::<f64>().total_cmp(&(0..n).map(|r|e[r*d+b].powi(2)).sum::<f64>())).unwrap();
        let mut t:Vec<_>=(0..n).map(|r|e[r*d+c]).collect();let mut p=vec![0.;d];
        let mut converged=false;
        for _ in 0..maxiter {
            for c in 0..d {p[c]=(0..n).map(|r|e[r*d+c]*t[r]).sum();}
            let norm=p.iter().map(|x|x*x).sum::<f64>().sqrt();
            if norm==0. {t.fill(0.);converged=true;break;}
            for x in &mut p {*x/=norm;}
            let next:Vec<_>=(0..n).map(|r|(0..d).map(|c|e[r*d+c]*p[c]).sum::<f64>()).collect();
            let delta=next.iter().zip(&t).map(|(a,b)|(a-b).powi(2)).sum::<f64>();t=next;
            if delta.sqrt()<=acc*(1.+t.iter().map(|x|x*x).sum::<f64>().sqrt()) {converged=true;break;}
        }
        if !converged {return Err("Nipals did not converge".into());}
        for r in 0..n {scores[r*k+component]=t[r];for c in 0..d {e[r*d+c]-=t[r]*p[c];}}
        for c in 0..d {loadings[c*k+component]=p[c];}
        variance.push(if total==0. {0.}else{1.-e.iter().map(|x|x*x).sum::<f64>()/total});
    }
    Ok(Value::StrMat{rows:4,cols:1,data:vec![out_matrix(n,k,scores),out_matrix(d,k,loadings),out(variance),out_matrix(n,d,e)]})
}
fn out_matrix(r:usize,c:usize,v:Vec<f64>)->Value {Value::Mat(Matrix::real(r,c,v,NODIM))}
