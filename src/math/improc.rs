//! Pure Rust image processing. RGB planes are concatenated horizontally; image
//! coordinates are zero based, angles are degrees, and convolution uses zero padding.
use super::{Matrix, NODIM, Value, is_dimless};
use faer::Mat;
trait Pixels {
    fn iter(&self) -> impl Iterator<Item = &f64>;
    fn iter_mut(&mut self) -> impl Iterator<Item = &mut f64>;
}
impl Pixels for Mat<f64> {
    fn iter(&self) -> impl Iterator<Item = &f64> {
        self.col_iter().flat_map(|c| c.iter())
    }
    fn iter_mut(&mut self) -> impl Iterator<Item = &mut f64> {
        self.col_iter_mut().flat_map(|c| c.iter_mut())
    }
}
use rayon::prelude::*;
use std::f64::consts::PI;
type R = Result<Value, String>;
fn out(m: Mat<f64>) -> Value {
    Value::Mat(Matrix::from_faer_real(m, NODIM, false))
}
fn image(v: &Value) -> Result<Mat<f64>, String> {
    if let Value::Mat(m) = v {
        if !m.is_empty()
            && !m.is_complex()
            && is_dimless(&m.dims)
            && m.real_data().iter().all(|x| x.is_finite())
        {
            return Ok(m.as_faer_real().unwrap().to_owned());
        }
    }
    Err("expected a nonempty finite real image without units".into())
}
fn make(r: usize, c: usize, f: impl Fn(usize, usize) -> f64 + Sync) -> Mat<f64> {
    let rows: Vec<Vec<f64>> = (0..r)
        .into_par_iter()
        .map(|i| (0..c).map(|j| f(i, j)).collect())
        .collect();
    Mat::from_fn(r, c, |i, j| rows[i][j])
}
fn sample(a: &Mat<f64>, r: isize, c: isize) -> f64 {
    if r < 0 || c < 0 || r >= a.nrows() as isize || c >= a.ncols() as isize {
        0.
    } else {
        a[(r as usize, c as usize)]
    }
}
fn bilinear(a: &Mat<f64>, y: f64, x: f64) -> f64 {
    let (i, j) = (y.floor() as isize, x.floor() as isize);
    let (dy, dx) = (y - y.floor(), x - x.floor());
    sample(a, i, j) * (1. - dy) * (1. - dx)
        + sample(a, i + 1, j) * dy * (1. - dx)
        + sample(a, i, j + 1) * (1. - dy) * dx
        + sample(a, i + 1, j + 1) * dy * dx
}
fn conv(a: &Mat<f64>, k: &Mat<f64>) -> Mat<f64> {
    make(a.nrows(), a.ncols(), |r, c| {
        let mut s = 0.;
        for i in 0..k.nrows() {
            for j in 0..k.ncols() {
                s += k[(i, j)]
                    * sample(
                        a,
                        r as isize + k.nrows() as isize / 2 - i as isize,
                        c as isize + k.ncols() as isize / 2 - j as isize,
                    );
            }
        }
        s
    })
}
fn morph(
    a: &Mat<f64>,
    k: &Mat<f64>,
    ar: isize,
    ac: isize,
    dilate: bool,
    gray: bool,
    fg: f64,
) -> Mat<f64> {
    make(a.nrows(), a.ncols(), |r, c| {
        let mut v = if dilate {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
        for i in 0..k.nrows() {
            for j in 0..k.ncols() {
                if !gray && k[(i, j)] == 0. {
                    continue;
                }
                let x = sample(
                    a,
                    r as isize
                        + if dilate {
                            ar - i as isize
                        } else {
                            i as isize - ar
                        },
                    c as isize
                        + if dilate {
                            ac - j as isize
                        } else {
                            j as isize - ac
                        },
                );
                let x = if gray {
                    if dilate { x + k[(i, j)] } else { x - k[(i, j)] }
                } else {
                    if x >= fg { fg } else { 0. }
                };
                v = if dilate { v.max(x) } else { v.min(x) };
            }
        }
        v
    })
}
fn histogram(a: &Mat<f64>, n: usize, lo: f64, hi: f64) -> Vec<f64> {
    let mut h = vec![0.; n];
    for x in a.iter() {
        let i = if hi == lo {
            0
        } else {
            ((x - lo) / (hi - lo) * n as f64)
                .floor()
                .clamp(0., (n - 1) as f64) as usize
        };
        h[i] += 1.;
    }
    h
}
// Kittler?Illingworth minimum-error threshold, with between-class variance
// fallback when either class has zero variance (e.g. a two-level image).
fn otsu(a: &Mat<f64>) -> f64 {
    let h = histogram(a, 256, 0., 256.);
    let n = (a.nrows() * a.ncols()) as f64;
    let total: f64 = h.iter().enumerate().map(|(i, x)| i as f64 * x).sum();
    let total2: f64 = h.iter().enumerate().map(|(i, x)| (i * i) as f64 * x).sum();
    let (mut w, mut sum, mut sum2, mut best, mut threshold, mut fallback, mut score) =
        (0., 0., 0., f64::INFINITY, 0., 0., -1.);
    for (i, x) in h.iter().enumerate() {
        w += x;
        sum += i as f64 * x;
        sum2 += (i * i) as f64 * x;
        let z = n - w;
        if w == 0. || z == 0. {
            continue;
        }
        let between = w * z * (sum / w - (total - sum) / z).powi(2);
        if between > score {
            score = between;
            fallback = i as f64
        }
        let (v1, v2) = (
            sum2 / w - (sum / w).powi(2),
            (total2 - sum2) / z - ((total - sum) / z).powi(2),
        );
        if v1 <= 0. || v2 <= 0. {
            continue;
        }
        let (p, q) = (w / n, z / n);
        let criterion = 1. + p * v1.ln() + q * v2.ln() - 2. * (p * p.ln() + q * q.ln());
        if criterion < best {
            best = criterion;
            threshold = i as f64;
        }
    }
    if best.is_finite() {
        threshold
    } else {
        fallback
    }
}
pub(super) fn call(name: &str, args: &[Value]) -> Option<R> {
    if matches!(name,"freichen"|"laplace4"|"laplace8"|"laplace24"|"immse"|"getnoise"|"makeri") {return Some(p7b(name,args));}
    if name=="shape_features" {return Some(shape_features(args));}
    if matches!(name,"wave2d"|"iwave2d") {return Some((|| {
        if args.len()!=2 {return Err("wave2d expects image,level".into());}image(&args[0])?;
        let f=super::wavelets::call("daublet",&[Value::num(4.)]).unwrap()?;
        super::wavelets::call(if name=="wave2d" {"dwt"}else{"idwt"},&[args[0].clone(),args[1].clone(),f]).unwrap()
    })());}
    if name=="gaussdeconv" {return Some((|| {
        if args.len()!=3 {return Err("gaussdeconv expects image,sigma,regularization".into());}
        let a=image(&args[0])?;let sigma=args[1].plain_scalar("sigma")?;
        if !sigma.is_finite() || sigma<=0. {return Err("sigma must be positive".into());}
        let mask=make(a.nrows(),a.ncols(),|i,j| {let y=i.min(a.nrows()-i) as f64/a.nrows() as f64;let x=j.min(a.ncols()-j) as f64/a.ncols() as f64;(-2.*PI*PI*sigma*sigma*(x*x+y*y)).exp()});
        run("matdeconv",&[args[0].clone(),out(mask),args[2].clone()])
    })());}
    if name=="skeleton" {return Some(if args.len()==1 {run("thin",&[args[0].clone(),Value::num(0.)])}else{Err("skeleton expects image".into())});}
    if name=="difedge" {return Some(run("compgrad",args));}
    if name=="extract" {return Some((|| {
        if args.len()!=2 {return Err("extract expects image,channel".into());}
        let a=image(&args[0])?;let ch=args[1].plain_scalar("channel")?;
        if ch.fract()!=0. || !(1. ..=3.).contains(&ch) {return Err("channel must be 1..3".into());}
        let ch=ch as usize-1;
        if a.ncols()%3==0 {let n=a.ncols()/3;Ok(out(make(a.nrows(),n,|i,j|a[(i,j+ch*n)])))}
        else {Ok(out(make(a.nrows(),a.ncols(),|i,j| ((a[(i,j)] as u32 >> (8*(2-ch)))&255) as f64)))}
    })());}
    if name != "mask" && !NAMES.contains(&name) {
        return None;
    }
    Some(run(name, args))
}
fn run(name: &str, args: &[Value]) -> R {
    let expected = match name {
        "binarize2" | "erode" | "dilate" => 5,
        "translate" | "canny" | "gray_erode" | "gray_dilate" => 4,
        "reg_grow" => 4,
        "putregion" => 4,
        "hist2d" | "addnoise" | "scale" | "clip" | "zoom" | "augment3" | "matdeconv"
        | "wiener2d" | "quantfilt" | "open" | "close" | "concomp" => 3,
        "imhist" | "imhist2" | "binarize" | "threshold" | "levelmap" | "imquant" | "imquant2"
        | "blend" | "and" | "or" | "relerror" | "imsnr" | "rotate" | "warp" | "gray_to_rgb"
        | "mask" | "convol2d" | "convolve3" | "convolve5" | "matconv" | "gaussconv" | "erode4"
        | "erode8" | "dilate4" | "dilate8" | "gray_open" | "gray_close" | "distform" | "thin"
        | "skeleton2" | "cnvxhull" => 2,
        _ => 1,
    };
    if args.len() != expected {
        return Err(format!("{name} takes {expected} arguments"));
    }
    // Complex images are displayed by scaling their magnitudes.
    if name == "scale" && matches!(&args[0], Value::Mat(m) if m.is_complex()) {
        let Value::Mat(m)=&args[0] else {unreachable!()};
        let magnitude=Value::Mat(Matrix::real(m.rows,m.cols,m.complex_values().map(|z|z.abs()).collect(),m.dims));
        return run(name,&[magnitude,args[1].clone(),args[2].clone()]);
    }
    if name == "center" {
        if let Value::Mat(m) = &args[0] {
            let values = (0..m.rows).flat_map(|i| {
                (0..m.cols).map(move |j| {
                    m.at(((i + (m.rows + 1) / 2) % m.rows) * m.cols
                        + (j + (m.cols + 1) / 2) % m.cols)
                })
            });
            return Ok(Value::Mat(Matrix::from_complex(
                m.rows, m.cols, values, m.dims, false,
            )));
        }
    }
    if name == "mask" {
        let [Value::Mat(m), Value::Mat(k)] = args else {
            return Err("mask expects two matrices".into());
        };
        if (m.rows, m.cols) != (k.rows, k.cols) {
            return Err("mask shapes must match".into());
        }
        return Ok(Value::Mat(Matrix::from_complex(
            m.rows,
            m.cols,
            m.complex_values().zip(k.complex_values()).map(|(x, k)| {
                if k.re != 0. || k.im != 0. {
                    x
                } else {
                    super::Complex::new(0., 0.)
                }
            }),
            m.dims,
            false,
        )));
    }
    let a = image(args.first().ok_or("missing image")?)?;
    let (r, c) = (a.nrows(), a.ncols());
    let s = |i: usize| -> Result<f64, String> {
        let x = args
            .get(i)
            .ok_or_else(|| format!("{name}: missing argument {}", i + 1))?
            .plain_scalar(name)?;
        if x.is_finite() {
            Ok(x)
        } else {
            Err("expected finite scalar".into())
        }
    };
    let b = |i: usize| -> Result<Mat<f64>, String> {
        image(args.get(i).ok_or("missing image argument")?)
    };
    let count = |i: usize| -> Result<usize, String> {
        let x = s(i)?;
        if x >= 1. && x <= 100000. && x.fract() == 0. {
            Ok(x as usize)
        } else {
            Err("expected positive integer <= 100000".into())
        }
    };
    let same = |z: &Mat<f64>| -> Result<(), String> {
        if z.shape() == a.shape() {
            Ok(())
        } else {
            Err("image dimensions must match".into())
        }
    };
    let map = |f: &(dyn Fn(f64) -> f64 + Sync)| out(make(r, c, |i, j| f(a[(i, j)])));
    match name {
        "imhist" | "imhist2" => {
            let n = count(1)?;
            let (lo, hi) = if name == "imhist" {
                (0., 256.)
            } else {
                (
                    a.iter().copied().fold(f64::INFINITY, f64::min),
                    a.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                )
            };
            let h = histogram(&a, n, lo, hi);
            Ok(out(Mat::from_fn(n, 1, |i, _| h[i])))
        }
        "hist2d" => {
            let z = b(1)?;
            same(&z)?;
            let n = count(2)?;
            if n > 4096 {
                return Err("too many histogram bins".into());
            }
            let mut h = Mat::zeros(n, n);
            for i in 0..r {
                for j in 0..c {
                    h[(
                        (a[(i, j)] / 256. * n as f64).clamp(0., (n - 1) as f64) as usize,
                        (z[(i, j)] / 256. * n as f64).clamp(0., (n - 1) as f64) as usize,
                    )] += 1.;
                }
            }
            Ok(out(h))
        }
        "threshold" => {
            let t = s(1)?;
            Ok(map(&|x| {
                if (t > 0. && x >= t) || (t < 0. && x <= -t) {
                    x
                } else {
                    0.
                }
            }))
        }
        "binarize" | "binarize_auto" => {
            let t = if name == "binarize_auto" {
                otsu(&a)
            } else {
                s(1)?
            };
            Ok(map(&|x| {
                if x > t {
                    if name == "threshold" { x } else { 1. }
                } else {
                    0.
                }
            }))
        }
        "binarize2" => {
            let (lo, hi, inside, outside) = (s(1)?, s(2)?, s(3)?, s(4)?);
            Ok(map(&|x| if x >= lo && x <= hi { inside } else { outside }))
        }
        "invert" => Ok(map(&|x| 255. - x)),
        "clip" | "scale" => {
            let (lo, hi) = (s(1)?, s(2)?);
            if lo > hi {
                return Err("minimum exceeds maximum".into());
            }
            let mn = a.iter().copied().fold(f64::INFINITY, f64::min);
            let mx = a.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            Ok(map(&|x| {
                if name == "clip" {
                    x.clamp(lo, hi)
                } else if mx == mn {
                    lo
                } else {
                    lo + (x - mn) * (hi - lo) / (mx - mn)
                }
            }))
        }
        "imquant" => {
            let n = count(1)?;
            if n < 2 || n > 256 {
                return Err("at least two levels required".into());
            }
            Ok(map(&|x| {
                (x.clamp(0., 255.) / 255. * (n - 1) as f64).round() * 255. / (n - 1) as f64
            }))
        }
        "imquant2" | "levelmap" => {
            let z = b(1)?;
            let v: Vec<f64> = z.iter().copied().collect();
            if z.ncols() != 1 {
                return Err("expected a column vector".into());
            }
            if name == "imquant2" && v.windows(2).any(|p| p[0] >= p[1]) {
                return Err("codebook must be strictly ascending".into());
            }
            if name == "levelmap" && a.iter().any(|x| *x < 0. || *x > (v.len() - 1) as f64) {
                return Err("image intensity outside level map".into());
            }
            Ok(map(&|x| {
                if name == "levelmap" {
                    v[(x.round().max(0.) as usize).min(v.len() - 1)]
                } else {
                    *v.iter()
                        .min_by(|p, q| (*p - x).abs().total_cmp(&(*q - x).abs()))
                        .unwrap()
                }
            }))
        }
        "equalize" => {
            let mut h = histogram(&a, 256, 0., 256.);
            for i in 1..256 {
                h[i] += h[i - 1]
            }
            Ok(map(&|x| {
                255. * h[x.clamp(0., 255.) as usize] / (r * c) as f64
            }))
        }
        "blend" | "and" | "or" | "relerror" | "imsnr" => {
            let z = b(1)?;
            same(&z)?;
            if name == "relerror" || name == "imsnr" {
                let p: f64 = a.iter().map(|x| x * x).sum();
                let e: f64 = (0..r)
                    .flat_map(|i| (0..c).map(move |j| (i, j)))
                    .map(|(i, j)| (a[(i, j)] - z[(i, j)]).powi(2))
                    .sum();
                return Ok(Value::num(if name == "imsnr" {
                    10. * (p / e).log10()
                } else {
                    e / p
                }));
            }
            Ok(out(make(r, c, |i, j| match name {
                "blend" => (a[(i, j)] + z[(i, j)]) / 2.,
                "and" => a[(i, j)].min(z[(i, j)]),
                _ => a[(i, j)].max(z[(i, j)]),
            })))
        }
        "addnoise" => {
            use rand::{Rng, SeedableRng};
            let (p, amp) = (s(1)?, s(2)?);
            if !(0. ..=1.).contains(&p) {
                return Err("noise probability must be in [0,1]".into());
            }
            let mut rng = rand_pcg::Pcg64Mcg::seed_from_u64(0x1a6e);
            let mut z = a.clone();
            for x in z.iter_mut() {
                if rng.r#gen::<f64>() < p {
                    *x = (*x + if rng.r#gen::<bool>() { amp } else { -amp }).clamp(0., 255.);
                }
            }
            Ok(out(z))
        }
        "horzflip" => Ok(out(make(r, c, |i, j| a[(i, c - 1 - j)]))),
        "vertflip" => Ok(out(make(r, c, |i, j| a[(r - 1 - i, j)]))),
        "rotate180" => Ok(out(make(r, c, |i, j| a[(r - 1 - i, c - 1 - j)]))),
        "rotate90" => Ok(out(make(c, r, |i, j| a[(j, c - 1 - i)]))),
        "rotate270" => Ok(out(make(c, r, |i, j| a[(r - 1 - j, i)]))),
        "center" => Ok(out(make(r, c, |i, j| {
            a[((i + (r + 1) / 2) % r, (j + (c + 1) / 2) % c)]
        }))),
        "putregion" => {
            let z = b(1)?;
            let (i, j) = (s(2)? as isize, s(3)? as isize);
            Ok(out(make(r, c, |x, y| {
                if x as isize >= i
                    && y as isize >= j
                    && (x as isize - i) < z.nrows() as isize
                    && (y as isize - j) < z.ncols() as isize
                {
                    z[((x as isize - i) as usize, (y as isize - j) as usize)]
                } else {
                    a[(x, y)]
                }
            })))
        }
        "translate" => {
            let (dy, dx, fill) = (s(1)? as isize, s(2)? as isize, s(3)?);
            Ok(out(make(r, c, |i, j| {
                let (y, x) = (i as isize - dy, j as isize - dx);
                if y < 0 || x < 0 || y >= r as isize || x >= c as isize {
                    fill
                } else {
                    a[(y as usize, x as usize)]
                }
            })))
        }
        "zoom" => {
            let (y, x) = (s(1)?, s(2)?);
            if y <= 0. || x <= 0. || r as f64 * y * c as f64 * x > 16_000_000. {
                return Err("invalid zoom size".into());
            }
            Ok(out(make(
                (r as f64 * y).round().max(1.) as usize,
                (c as f64 * x).round().max(1.) as usize,
                |i, j| {
                    a[(
                        (i as f64 / y).floor().min((r - 1) as f64) as usize,
                        (j as f64 / x).floor().min((c - 1) as f64) as usize,
                    )]
                },
            )))
        }
        "rotate" => {
            let t = s(1)? * PI / 180.;
            let nr = (r as f64 * t.cos().abs() + c as f64 * t.sin().abs()).ceil() as usize;
            let nc = (c as f64 * t.cos().abs() + r as f64 * t.sin().abs()).ceil() as usize;
            Ok(out(make(nr, nc, |i, j| {
                let (y, x) = (
                    i as f64 - (nr - 1) as f64 / 2.,
                    j as f64 - (nc - 1) as f64 / 2.,
                );
                bilinear(
                    &a,
                    y * t.cos() + x * t.sin() + (r - 1) as f64 / 2.,
                    x * t.cos() - y * t.sin() + (c - 1) as f64 / 2.,
                )
            })))
        }
        "warp" => {
            let t = b(1)?;
            if t.shape() != (8, 2) {
                return Err("warp requires an 8 by 2 matrix of tiepoints".into());
            }
            let mut aug = [[0.; 6]; 4];
            for i in 0..4 {
                let (y, x) = (t[(i + 4, 0)], t[(i + 4, 1)]);
                aug[i] = [1., y, x, y * x, t[(i, 0)], t[(i, 1)]];
            }
            for k in 0..4 {
                let pivot = (k..4)
                    .max_by(|&i, &j| aug[i][k].abs().total_cmp(&aug[j][k].abs()))
                    .unwrap();
                aug.swap(k, pivot);
                if aug[k][k].abs() < 1e-12 {
                    return Err("degenerate warp tiepoints".into());
                }
                let d = aug[k][k];
                for j in k..6 {
                    aug[k][j] /= d
                }
                for i in 0..4 {
                    if i != k {
                        let d = aug[i][k];
                        for j in k..6 {
                            aug[i][j] -= d * aug[k][j];
                        }
                    }
                }
            }
            Ok(out(make(r, c, |i, j| {
                let v = [1., i as f64, j as f64, (i * j) as f64];
                let y = (0..4).map(|k| v[k] * aug[k][4]).sum::<f64>();
                let x = (0..4).map(|k| v[k] * aug[k][5]).sum::<f64>();
                bilinear(&a, y, x)
            })))
        }
        "augment3" => {
            let (z, w) = (b(1)?, b(2)?);
            same(&z)?;
            same(&w)?;
            Ok(out(make(r, c * 3, |i, j| {
                if j < c {
                    a[(i, j)]
                } else if j < 2 * c {
                    z[(i, j - c)]
                } else {
                    w[(i, j - 2 * c)]
                }
            })))
        }
        "gray_to_rgb" => {
            let pal = b(1)?;
            if pal.ncols()==4 {
                if (1..pal.nrows()).any(|i| pal[(i,0)]<=pal[(i-1,0)]) {
                    return Err("colormap gray levels must increase".into());
                }
                return Ok(out(make(r,3*c,|i,j| {
                    let x=a[(i,j%c)];
                    let hi=(0..pal.nrows()).find(|&k| pal[(k,0)]>=x).unwrap_or(pal.nrows()-1);
                    if hi==0 || x>=pal[(hi,0)] {return pal[(hi,j/c+1)];}
                    let lo=hi-1; let t=(x-pal[(lo,0)])/(pal[(hi,0)]-pal[(lo,0)]);
                    pal[(lo,j/c+1)]*(1.-t)+pal[(hi,j/c+1)]*t
                })));
            }
            let transposed=pal.ncols()!=3 && pal.nrows()==3;
            if pal.ncols()!=3 && !transposed { return Err("palette must be N x 3, 3 x N, or N x 4".into()); }
            let n=if transposed {pal.ncols()} else {pal.nrows()};
            Ok(out(make(r,3*c,|i,j| {
                let k=(a[(i,j%c)].round().max(0.) as usize).min(n-1);
                if transposed {pal[(j/c,k)]} else {pal[(k,j/c)]}
            })))
        }
        "rgb_to_gray" | "rgb_to_hsv" | "hsv_to_rgb" | "rgb_to_hls" | "hls_to_rgb" => {
            color(name, &a)
        }
        "dct2d" | "idct2d" => {
            let inv = name == "idct2d";
            let basis = |n: usize, k: usize, x: usize| {
                (if k == 0 { 1. / n as f64 } else { 2. / n as f64 }).sqrt()
                    * (PI * (x as f64 + 0.5) * k as f64 / n as f64).cos()
            };
            let tmp = make(r, c, |i, j| {
                (0..r)
                    .map(|k| a[(k, j)] * if inv { basis(r, k, i) } else { basis(r, i, k) })
                    .sum()
            });
            Ok(out(make(r, c, |i, j| {
                (0..c)
                    .map(|k| tmp[(i, k)] * if inv { basis(c, k, j) } else { basis(c, j, k) })
                    .sum()
            })))
        }
        _ => filters(name, args, &a, &s, &b),
    }
}
fn color(name: &str, a: &Mat<f64>) -> R {
    let (r, c) = (a.nrows(), a.ncols() / 3);
    if a.ncols() % 3 != 0 {
        return Err("color image requires three horizontal planes".into());
    }
    let pixel = |i, j| {
        let (x, y, z) = (a[(i, j)], a[(i, j + c)], a[(i, j + 2 * c)]);
        if name == "rgb_to_gray" {
            return [0.299 * x + 0.587 * y + 0.114 * z, 0., 0.];
        }
        if name.starts_with("rgb") {
            let (x, y, z) = (x / 255., y / 255., z / 255.);
            let hi = x.max(y).max(z);
            let lo = x.min(y).min(z);
            let d = hi - lo;
            let h = if d == 0. {
                0.
            } else if hi == x {
                ((y - z) / d).rem_euclid(6.) / 6.
            } else if hi == y {
                ((z - x) / d + 2.) / 6.
            } else {
                ((x - y) / d + 4.) / 6.
            };
            let l = (hi + lo) / 2.;
            if name == "rgb_to_hsv" {
                [h, if hi == 0. { 0. } else { d / hi }, hi]
            } else {
                [
                    h,
                    l,
                    if d == 0. {
                        0.
                    } else {
                        d / (1. - (2. * l - 1.).abs())
                    },
                ]
            }
        } else {
            let (h, s, v) = if name == "hls_to_rgb" {
                (x, z, y)
            } else {
                (x, y, z)
            };
            let chroma = if name == "hls_to_rgb" {
                (1. - (2. * v - 1.).abs()) * s
            } else {
                v * s
            };
            let q = h.rem_euclid(1.) * 6.;
            let t = chroma * (1. - (q % 2. - 1.).abs());
            let m = if name == "hls_to_rgb" {
                v - chroma / 2.
            } else {
                v - chroma
            };
            let p = match q as usize {
                0 => [chroma, t, 0.],
                1 => [t, chroma, 0.],
                2 => [0., chroma, t],
                3 => [0., t, chroma],
                4 => [t, 0., chroma],
                _ => [chroma, 0., t],
            };
            p.map(|x| 255. * (x + m))
        }
    };
    Ok(out(make(
        r,
        if name == "rgb_to_gray" { c } else { 3 * c },
        |i, j| pixel(i, j % c)[j / c],
    )))
}
fn filters(
    name: &str,
    args: &[Value],
    a: &Mat<f64>,
    s: &impl Fn(usize) -> Result<f64, String>,
    b: &impl Fn(usize) -> Result<Mat<f64>, String>,
) -> R {
    let (r, c) = a.shape();
    match name {
        "convol2d" | "convolve3" | "convolve5" => {
            let k = b(1)?;
            if (name == "convolve3" && k.shape() != (3, 3))
                || (name == "convolve5" && k.shape() != (5, 5))
            {
                return Err("incorrect kernel size".into());
            }
            if name == "matconv" {
                Ok(out(make(r + k.nrows() - 1, c + k.ncols() - 1, |i, j| {
                    let mut v = 0.;
                    for x in 0..k.nrows() {
                        for y in 0..k.ncols() {
                            v += k[(x, y)]
                                * sample(a, i as isize - x as isize, j as isize - y as isize)
                        }
                    }
                    v
                })))
            } else {
                Ok(out(conv(a, &k)))
            }
        }
        "matconv" | "matdeconv" => {
            use num_complex::Complex64 as Z;
            use rustfft::FftPlanner;
            let mask = b(1)?;
            let full = mask.shape() == (r, c);
            if !full && mask.shape() != (r / 2 + 1, c / 2 + 1) {
                return Err("frequency mask must be full size or the upper-left quadrant".into());
            }
            let eps = if name == "matdeconv" { s(2)? } else { 0. };
            if eps < 0. {
                return Err("negative regularization".into());
            }
            let mut z: Vec<Z> = (0..r)
                .flat_map(|i| (0..c).map(move |j| Z::new(a[(i, j)], 0.)))
                .collect();
            let transform = |z: &mut Vec<Z>, inverse: bool| {
                let mut planner = FftPlanner::new();
                let dir = if inverse {
                    rustfft::FftDirection::Inverse
                } else {
                    rustfft::FftDirection::Forward
                };
                let rows = planner.plan_fft(c, dir);
                let cols = planner.plan_fft(r, dir);
                for row in z.chunks_mut(c) {
                    rows.process(row)
                }
                for j in 0..c {
                    let mut col: Vec<_> = (0..r).map(|i| z[i * c + j]).collect();
                    cols.process(&mut col);
                    for i in 0..r {
                        z[i * c + j] = col[i];
                    }
                }
            };
            transform(&mut z, false);
            for i in 0..r {
                for j in 0..c {
                    let h = if full {
                        mask[(i, j)]
                    } else {
                        mask[(i.min(r - i), j.min(c - j))]
                    };
                    if name == "matdeconv" {
                        if h + eps == 0. {
                            return Err(
                                "zero frequency denominator; use positive regularization".into()
                            );
                        }
                        z[i * c + j] /= h + eps;
                    } else {
                        z[i * c + j] *= h;
                    }
                }
            }
            transform(&mut z, true);
            Ok(out(make(r, c, |i, j| z[i * c + j].re / (r * c) as f64)))
        }
        "gaussconv" => {
            let sigma = s(1)?;
            if sigma <= 0. || sigma > 100. {
                return Err("sigma must be in (0,100]".into());
            }
            let n = (sigma * 3.).ceil() as usize * 2 + 1;
            let mut k = make(n, n, |i, j| {
                (-((i as f64 - (n / 2) as f64).powi(2) + (j as f64 - (n / 2) as f64).powi(2))
                    / (2. * sigma * sigma))
                    .exp()
            });
            let sum: f64 = k.iter().sum();
            for x in k.iter_mut() {
                *x /= sum
            }
            Ok(out(conv(a, &k)))
        }
        "unismooth" | "unismooth5" | "orthosmooth5" | "orthocrisp" | "orthocrisp5" | "diacrisp"
        | "unicrisp" => {
            let n = if name.ends_with('5') { 5 } else { 3 };
            let crisp = name.contains("crisp");
            let mut k = make(n, n, |i, j| {
                if name.starts_with("ortho") && i != n / 2 && j != n / 2 {
                    0.
                } else if name == "diacrisp" && i != j && i + j != n - 1 {
                    0.
                } else {
                    1.
                }
            });
            let sum: f64 = k.iter().sum();
            for x in k.iter_mut() {
                *x = if crisp { -*x } else { *x / sum }
            }
            if crisp {
                k[(n / 2, n / 2)] += sum + 1.;
            }
            Ok(out(conv(a, &k)))
        }
        "medfilt" | "quantfilt" | "wiener2d" => {
            let k = if name == "quantfilt" {
                b(1)?
            } else if name == "wiener2d" {
                let (n, m) = (s(1)?, s(2)?);
                if n < 1. || m < 1. || n > 255. || m > 255. {
                    return Err("invalid window".into());
                }
                Mat::from_fn(n as usize, m as usize, |_, _| 1.)
            } else {
                Mat::from_fn(3, 3, |_, _| 1.)
            };
            let q = if name == "quantfilt" { s(2)? } else { 0.5 };
            if !(0. ..=1.).contains(&q) {
                return Err("quantile must be in [0,1]".into());
            }
            let noise = a.iter().map(|x| x * x).sum::<f64>() / (r * c) as f64
                - (a.iter().sum::<f64>() / (r * c) as f64).powi(2);
            Ok(out(make(r, c, |i, j| {
                let mut v = Vec::new();
                for x in 0..k.nrows() {
                    for y in 0..k.ncols() {
                        if k[(x, y)] != 0. {
                            if name == "medfilt" && (i as isize + x as isize - 1 < 0
                                || j as isize + y as isize - 1 < 0
                                || i + x >= r + 1 || j + y >= c + 1) { continue; }
                            v.push(sample(
                                a,
                                i as isize + x as isize - k.nrows() as isize / 2,
                                j as isize + y as isize - k.ncols() as isize / 2,
                            ));
                        }
                    }
                }
                if v.is_empty() {
                    return a[(i, j)];
                }
                if name == "wiener2d" {
                    let mean = v.iter().sum::<f64>() / v.len() as f64;
                    let var = v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / v.len() as f64;
                    mean + (a[(i, j)] - mean) * (var - noise).max(0.) / var.max(f64::EPSILON)
                } else {
                    v.sort_by(f64::total_cmp);
                    if name == "medfilt" {(v[(v.len()-1)/2]+v[v.len()/2])/2.}
                    else {v[(q * (v.len() - 1) as f64).round() as usize]}
                }
            })))
        }
        "sobel" | "prewitt" | "rowgrad" | "colgrad" | "compgrad" | "kirsch" | "robinson3"
        | "robinson5" | "canny" => {
            if matches!(name, "kirsch" | "robinson3" | "robinson5") {
                let ring = [
                    (0, 0),
                    (0, 1),
                    (0, 2),
                    (1, 2),
                    (2, 2),
                    (2, 1),
                    (2, 0),
                    (1, 0),
                ];
                let base = if name == "kirsch" {
                    [5., 5., 5., -3., -3., -3., -3., -3.]
                } else if name == "robinson3" {
                    [1., 1., 1., 0., -1., -1., -1., 0.]
                } else {
                    [1., 2., 1., 0., -1., -2., -1., 0.]
                };
                let responses: Vec<_> = (0..8)
                    .map(|d| {
                        let mut k = Mat::zeros(3, 3);
                        for n in 0..8 {
                            let (i, j) = ring[(n + d) % 8];
                            k[(i, j)] = base[n];
                        }
                        conv(a, &k)
                    })
                    .collect();
                return Ok(out(make(r, c, |i, j| {
                    responses.iter().map(|z| z[(i, j)].abs()).fold(0., f64::max)
                })));
            }
            let smoothed;
            if name == "canny" {
                let sigma = s(1)?;
                if sigma <= 0. || sigma > 100. {
                    return Err("invalid Gaussian sigma".into());
                }
                let n = (3. * sigma).ceil() as usize * 2 + 1;
                let mut k = make(n, n, |i, j| {
                    (-((i as f64 - (n / 2) as f64).powi(2) + (j as f64 - (n / 2) as f64).powi(2))
                        / (2. * sigma * sigma))
                        .exp()
                });
                let total: f64 = k.iter().sum();
                for x in k.iter_mut() {
                    *x /= total
                }
                smoothed = conv(a, &k);
            } else {
                smoothed = a.clone();
            }
            let a = &smoothed;
            let w = if name == "prewitt" { 1. } else { 2. };
            let k = Mat::from_fn(3, 3, |i, j| [-1., 0., 1.][j] * if i == 1 { w } else { 1. });
            let x = conv(a, &k);
            let y = conv(a, &make(3, 3, |i, j| k[(j, i)]));
            let g = make(r, c, |i, j| {
                if name == "rowgrad" {
                    y[(i, j)]
                } else if name == "colgrad" {
                    x[(i, j)]
                } else {
                    x[(i, j)].hypot(y[(i, j)])
                }
            });
            if name == "canny" {
                let g = make(r, c, |i, j| {
                    let angle = y[(i, j)].atan2(x[(i, j)]).to_degrees().rem_euclid(180.);
                    let (dy, dx) = if angle < 22.5 || angle >= 157.5 {
                        (0, 1)
                    } else if angle < 67.5 {
                        (1, 1)
                    } else if angle < 112.5 {
                        (1, 0)
                    } else {
                        (1, -1)
                    };
                    let v = g[(i, j)];
                    if v >= sample(&g, i as isize + dy, j as isize + dx)
                        && v >= sample(&g, i as isize - dy, j as isize - dx)
                    {
                        v
                    } else {
                        0.
                    }
                });
                let (lo, hi) = (s(2)?, s(3)?);
                if lo < 0. || hi < lo {
                    return Err("invalid Canny thresholds".into());
                }
                let mut z = make(r, c, |i, j| if g[(i, j)] >= hi { 1. } else { 0. });
                loop {
                    let old = z.clone();
                    for i in 0..r {
                        for j in 0..c {
                            if g[(i, j)] >= lo
                                && (0..3).any(|x| {
                                    (0..3).any(|y| {
                                        sample(&old, i as isize + x - 1, j as isize + y - 1) > 0.
                                    })
                                })
                            {
                                z[(i, j)] = 1.;
                            }
                        }
                    }
                    if z == old {
                        break;
                    }
                }
                Ok(out(z))
            } else {
                Ok(out(g))
            }
        }
        "concomp" | "reg_grow" => {
            let mut z = Mat::zeros(r, c);
            let mut label = 0.;
            let fg = if name == "concomp" { s(2)? } else { 0. };
            let conn = if name == "concomp" { s(1)? as usize } else { 4 };
            if conn != 4 && conn != 8 {
                return Err("connectivity must be 4 or 8".into());
            }
            let seed = if name == "reg_grow" {
                Some((s(1)? as usize, s(2)? as usize, s(3)?))
            } else {
                None
            };
            if let Some((i, j, _)) = seed {
                if i >= r || j >= c {
                    return Err("seed outside image".into());
                }
            }
            for i in 0..r {
                for j in 0..c {
                    let eligible = |x: usize, y: usize| {
                        if let Some((si, sj, t)) = seed {
                            (a[(x, y)] - a[(si, sj)]).abs() <= t
                        } else {
                            a[(x, y)] == fg
                        }
                    };
                    if z[(i, j)] != 0.
                        || !eligible(i, j)
                        || seed.is_some_and(|(x, y, _)| x != i || y != j)
                    {
                        continue;
                    }
                    label += 1.;
                    let mut stack = vec![(i, j)];
                    z[(i, j)] = label;
                    while let Some((x, y)) = stack.pop() {
                        for dx in -1isize..=1 {
                            for dy in -1isize..=1 {
                                if dx == 0 && dy == 0 || conn == 4 && dx != 0 && dy != 0 {
                                    continue;
                                }
                                let (u, v) = (x as isize + dx, y as isize + dy);
                                if u >= 0 && v >= 0 && (u as usize) < r && (v as usize) < c {
                                    let (u, v) = (u as usize, v as usize);
                                    if z[(u, v)] == 0. && eligible(u, v) {
                                        z[(u, v)] = label;
                                        stack.push((u, v));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Ok(out(z))
        }
        "moment_invariant" => {
            let mass: f64 = a.iter().sum();
            if mass == 0. {
                return Err("zero image mass".into());
            }
            let cx = (0..r)
                .map(|i| (0..c).map(|j| j as f64 * a[(i, j)]).sum::<f64>())
                .sum::<f64>()
                / mass;
            let cy = (0..r)
                .map(|i| (0..c).map(|j| i as f64 * a[(i, j)]).sum::<f64>())
                .sum::<f64>()
                / mass;
            let mu = |p: i32, q: i32| {
                (0..r)
                    .map(|i| {
                        (0..c)
                            .map(|j| (j as f64 - cx).powi(p) * (i as f64 - cy).powi(q) * a[(i, j)])
                            .sum::<f64>()
                    })
                    .sum::<f64>()
                    / mass.abs().powf(1. + (p + q) as f64 / 2.)
            };
            let (a, b, c, d, e, f, g) = (
                mu(2, 0),
                mu(0, 2),
                mu(1, 1),
                mu(3, 0),
                mu(1, 2),
                mu(2, 1),
                mu(0, 3),
            );
            let (u, v, w, t) = (d + e, f + g, d - 3. * e, 3. * f - g);
            let h = [
                a + b,
                (a - b).powi(2) + 4. * c * c,
                w * w + t * t,
                u * u + v * v,
                w * u * (u * u - 3. * v * v) + t * v * (3. * u * u - v * v),
                (a - b) * (u * u - v * v) + 4. * c * u * v,
                t * u * (u * u - 3. * v * v) - w * v * (3. * u * u - v * v),
            ];
            Ok(out(Mat::from_fn(7, 1, |i, _| h[i])))
        }
        "cnvxhull" => {
            let fg = s(1)?;
            let mut pts: Vec<(isize, isize)> = (0..r)
                .flat_map(|i| (0..c).map(move |j| (i, j)))
                .filter(|&(i, j)| a[(i, j)] == fg)
                .map(|(i, j)| (j as isize, i as isize))
                .collect();
            pts.sort();
            let cross = |o: (isize, isize), a: (isize, isize), b: (isize, isize)| {
                (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
            };
            let mut hull = Vec::new();
            for &p in &pts {
                while hull.len() >= 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0 {
                    hull.pop();
                }
                hull.push(p);
            }
            let lower = hull.len();
            for &p in pts.iter().rev().skip(1) {
                while hull.len() > lower
                    && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0
                {
                    hull.pop();
                }
                hull.push(p);
            }
            if hull.len() > 1 {
                hull.pop();
            }
            Ok(out(make(r, c, |i, j| {
                let p = (j as isize, i as isize);
                if hull.len() < 3 {
                    if pts.contains(&p) { 1. } else { 0. }
                } else if (0..hull.len())
                    .all(|k| cross(hull[k], hull[(k + 1) % hull.len()], p) >= 0)
                {
                    1.
                } else {
                    0.
                }
            })))
        }
        "distform" => {
            let fg = s(1)?;
            let bg: Vec<_> = (0..r)
                .flat_map(|i| (0..c).map(move |j| (i, j)))
                .filter(|&(i, j)| a[(i, j)] == fg)
                .collect();
            Ok(out(make(r, c, |i, j| {
                bg.iter()
                    .map(|&(x, y)| {
                        ((i as f64 - x as f64).powi(2) + (j as f64 - y as f64).powi(2)).sqrt()
                    })
                    .fold(f64::INFINITY, f64::min)
            })))
        }
        "skeleton2" => {
            let t = s(1)?;
            let bg: Vec<_> = (0..r)
                .flat_map(|i| (0..c).map(move |j| (i, j)))
                .filter(|&(i, j)| a[(i, j)] <= t)
                .collect();
            let d = make(r, c, |i, j| {
                if a[(i, j)] <= t {
                    0.
                } else {
                    bg.iter()
                        .map(|&(x, y)| {
                            ((i as f64 - x as f64).powi(2) + (j as f64 - y as f64).powi(2)).sqrt()
                        })
                        .fold((i + 1).min(j + 1).min(r - i).min(c - j) as f64, f64::min)
                }
            });
            Ok(out(make(r, c, |i, j| {
                if d[(i, j)] > 0.
                    && (-1..=1).all(|x| {
                        (-1..=1).all(|y| sample(&d, i as isize + x, j as isize + y) <= d[(i, j)])
                    })
                {
                    1.
                } else {
                    0.
                }
            })))
        }
        "thin" => {
            let fg = s(1)?;
            let mut z = make(r, c, |i, j| if a[(i, j)] > fg { 1. } else { 0. });
            loop {
                let mut changed = false;
                for phase in 0..2 {
                    let old = z.clone();
                    for i in 0..r {
                        for j in 0..c {
                            if old[(i, j)] == 0. {
                                continue;
                            }
                            let p = [
                                (-1, 0),
                                (-1, 1),
                                (0, 1),
                                (1, 1),
                                (1, 0),
                                (1, -1),
                                (0, -1),
                                (-1, -1),
                            ]
                            .map(|(x, y)| sample(&old, i as isize + x, j as isize + y));
                            let n = p.iter().sum::<f64>();
                            let transitions = (0..8)
                                .filter(|&k| p[k] == 0. && p[(k + 1) % 8] > 0.)
                                .count();
                            let ok = if phase == 0 {
                                p[0] * p[2] * p[4] == 0. && p[2] * p[4] * p[6] == 0.
                            } else {
                                p[0] * p[2] * p[6] == 0. && p[0] * p[4] * p[6] == 0.
                            };
                            if (2. ..=6.).contains(&n) && transitions == 1 && ok {
                                z[(i, j)] = 0.;
                                changed = true;
                            }
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
            Ok(out(make(r, c, |i, j| z[(i, j)])))
        }
        _ => {
            let gray = name.starts_with("gray_");
            let simple = name.ends_with('4') || name.ends_with('8');
            let fg = if gray {
                1.
            } else if simple {
                s(1)?
            } else if name == "open" || name == "close" {
                s(2)?
            } else {
                s(4)?
            };
            let k = if simple {
                make(3, 3, |i, j| {
                    if name.ends_with('4') && i != 1 && j != 1 {
                        0.
                    } else {
                        1.
                    }
                })
            } else {
                b(1)?
            };
            let (ar, ac) = if simple || name.ends_with("open") || name.ends_with("close") {
                (k.nrows() as isize / 2, k.ncols() as isize / 2)
            } else {
                (s(2)? as isize, s(3)? as isize)
            };
            let dil = name.contains("dilate") || name.ends_with("close");
            let z = morph(a, &k, ar, ac, dil, gray, fg);
            if name.ends_with("open") || name.ends_with("close") {
                Ok(out(morph(&z, &k, ar, ac, !dil, gray, fg)))
            } else {
                let _ = args;
                Ok(out(z))
            }
        }
    }
}
const NAMES: &[&str] = &[
    "imhist",
    "imhist2",
    "hist2d",
    "binarize",
    "binarize2",
    "binarize_auto",
    "threshold",
    "addnoise",
    "scale",
    "equalize",
    "invert",
    "clip",
    "levelmap",
    "imquant",
    "imquant2",
    "blend",
    "and",
    "or",
    "relerror",
    "imsnr",
    "center",
    "dct2d",
    "idct2d",
    "putregion",
    "translate",
    "rotate90",
    "rotate180",
    "rotate270",
    "rotate",
    "horzflip",
    "vertflip",
    "zoom",
    "warp",
    "augment3",
    "gray_to_rgb",
    "rgb_to_gray",
    "rgb_to_hsv",
    "hsv_to_rgb",
    "rgb_to_hls",
    "hls_to_rgb",
    "convol2d",
    "convolve3",
    "convolve5",
    "matconv",
    "matdeconv",
    "gaussconv",
    "orthosmooth5",
    "unismooth",
    "unismooth5",
    "orthocrisp",
    "orthocrisp5",
    "diacrisp",
    "unicrisp",
    "wiener2d",
    "medfilt",
    "quantfilt",
    "sobel",
    "prewitt",
    "kirsch",
    "robinson3",
    "robinson5",
    "rowgrad",
    "colgrad",
    "compgrad",
    "canny",
    "erode",
    "dilate",
    "erode4",
    "erode8",
    "dilate4",
    "dilate8",
    "gray_erode",
    "gray_dilate",
    "gray_open",
    "gray_close",
    "open",
    "close",
    "concomp",
    "distform",
    "reg_grow",
    "thin",
    "skeleton2",
    "cnvxhull",
    "moment_invariant",
];
#[cfg(test)]
mod tests {
    use super::*;
    fn m(r: usize, c: usize, v: &[f64]) -> Value {
        out(Mat::from_fn(r, c, |i, j| v[i * c + j]))
    }
    fn apply(n: &str, v: &[Value]) -> Mat<f64> {
        image(&call(n, v).unwrap().unwrap()).unwrap()
    }
    #[test]
    fn histograms_and_thresholds() {
        let a = m(2, 2, &[0., 0., 128., 255.]);
        let h = apply("imhist", &[a.clone(), Value::num(256.)]);
        assert_eq!(h[(0, 0)], 2.);
        assert_eq!(h[(255, 0)], 1.);
        let z = apply("binarize", &[a.clone(), Value::num(100.)]);
        assert_eq!(z[(1, 0)], 1.);
        assert_eq!(z[(0, 0)], 0.);
        assert!(
            call("clip", &[a, Value::num(5.), Value::num(2.)])
                .unwrap()
                .is_err()
        );
    }
    #[test]
    fn geometry_and_color() {
        let a = m(2, 3, &[1., 2., 3., 4., 5., 6.]);
        let z = apply("rotate90", &[a.clone()]);
        assert_eq!(z.shape(), (3, 2));
        assert_eq!(z[(0, 0)], 3.);
        let back = apply("rotate270", &[out(z)]);
        assert_eq!(back, image(&a).unwrap());
        let rgb = m(1, 6, &[255., 30., 0., 70., 0., 120.]);
        for (f, g) in [("rgb_to_hsv", "hsv_to_rgb"), ("rgb_to_hls", "hls_to_rgb")] {
            let z = apply(f, &[rgb.clone()]);
            let back = apply(g, &[out(z)]);
            let orig = image(&rgb).unwrap();
            for j in 0..6 {
                assert!((back[(0, j)] - orig[(0, j)]).abs() < 1e-9);
            }
        }
    }
    #[test]
    fn convolution_and_edges() {
        let a = m(3, 3, &[0., 0., 0., 0., 1., 0., 0., 0., 0.]);
        let k = m(3, 3, &[1.; 9]);
        let z = apply("convol2d", &[a.clone(), k]);
        assert!(z.iter().all(|x| *x == 1.));
        let z = apply("sobel", &[a]);
        assert!(z.iter().any(|x| *x > 0.));
        let zero = m(4, 4, &[0.; 16]);
        assert!(apply("kirsch", &[zero]).iter().all(|x| *x == 0.));
    }
    #[test]
    fn morphology() {
        let a = m(3, 3, &[0., 0., 0., 0., 1., 0., 0., 0., 0.]);
        let z = apply("dilate4", &[a.clone(), Value::num(1.)]);
        assert_eq!(z.iter().sum::<f64>(), 5.);
        let z = apply("dilate8", &[a, Value::num(1.)]);
        assert_eq!(z.iter().sum::<f64>(), 9.);
        let z = apply("erode8", &[out(z), Value::num(1.)]);
        assert_eq!(z.iter().sum::<f64>(), 1.);
    }
    #[test]
    fn dct_roundtrip() {
        let a = m(2, 3, &[1., 2., 4., 8., 16., 32.]);
        let z = apply("dct2d", &[a.clone()]);
        let z = apply("idct2d", &[out(z)]);
        let orig = image(&a).unwrap();
        for i in 0..2 {
            for j in 0..3 {
                assert!((z[(i, j)] - orig[(i, j)]).abs() < 1e-10);
            }
        }
    }
    #[test]
    fn dispatch_and_existing_functions() {
        use super::super::*;
        let env = Env::standard();
        for src in [
            "and([1,0],[1,1])",
            "or([1,0],[0,1])",
            "Scale([1,2],0,255)",
            "scale([1,2],0,255)",
        ] {
            let expr = parse_expr(src).unwrap();
            assert!(eval(&expr, &env).is_ok(), "{src}");
        }
    }
}
#[cfg(test)]
mod compatibility_tests {
    use super::*;
    #[test]
    fn frequency_masks_and_foreground() {
        let a = out(Mat::from_fn(4, 4, |i, j| (i * 4 + j) as f64));
        let mask = out(Mat::from_fn(3, 3, |_, _| 1.));
        let z = call("matconv", &[a.clone(), mask]).unwrap().unwrap();
        let orig = image(&a).unwrap();
        let z = image(&z).unwrap();
        for i in 0..4 {
            for j in 0..4 {
                assert!((z[(i, j)] - orig[(i, j)]).abs() < 1e-10);
            }
        }
        let a = out(Mat::from_fn(
            3,
            3,
            |i, j| if i == 1 && j == 1 { 5. } else { 0. },
        ));
        let z = call("distform", &[a.clone(), Value::num(5.)])
            .unwrap()
            .unwrap();
        let z = image(&z).unwrap();
        assert_eq!(z[(1, 1)], 0.);
        assert_eq!(z[(0, 1)], 1.);
        let z = image(&call("cnvxhull", &[a, Value::num(5.)]).unwrap().unwrap()).unwrap();
        assert_eq!(z[(1, 1)], 1.);
        assert_eq!(z.iter().sum::<f64>(), 1.);
    }
    #[test]
    fn boolean_grayscale_and_negative_threshold() {
        let a = out(Mat::from_fn(1, 2, |_, j| [50., 200.][j]));
        let b = out(Mat::from_fn(1, 2, |_, j| [100., 150.][j]));
        let z = image(&call("and", &[a.clone(), b]).unwrap().unwrap()).unwrap();
        assert_eq!(z[(0, 0)], 50.);
        assert_eq!(z[(0, 1)], 150.);
        let z = image(&call("threshold", &[a, Value::num(-100.)]).unwrap().unwrap()).unwrap();
        assert_eq!(z[(0, 0)], 50.);
        assert_eq!(z[(0, 1)], 0.);
    }
}

#[cfg(test)]
mod tail_tests {
 use super::*;
 #[test] fn channels_and_skeleton(){
 let x=Value::Mat(Matrix::real(1,6,vec![10.,11.,20.,21.,30.,31.],NODIM));
 let z=call("extract",&[x,Value::num(2.)]).unwrap().unwrap();
 assert_eq!(image(&z).unwrap()[(0,1)],21.);
 let x=Value::Mat(Matrix::real(3,3,vec![0.,1.,0.,0.,1.,0.,0.,1.,0.],NODIM));
 let y=call("skeleton",&[x.clone()]).unwrap().unwrap();
 assert_eq!(image(&y).unwrap(),image(&x).unwrap());
 }
}

fn shape_features(args:&[Value])->R {
    if args.len()!=1 {return Err("shape_features expects labeled image".into());}
    let a=image(&args[0])?;let mut labels=std::collections::BTreeMap::<usize,Vec<(f64,f64)>>::new();
    for i in 0..a.nrows() {for j in 0..a.ncols() {let v=a[(i,j)];if v<0. || v.fract()!=0. || v>usize::MAX as f64 {return Err("nonnegative integer labels required".into());}labels.entry(v as usize).or_default().push((j as f64,i as f64));}}
    if labels.keys().enumerate().any(|(i,&k)|i!=k) {return Err("labels must be consecutive starting at zero".into());}
    let mut result=Mat::zeros(labels.len(),51);
    let orders=[(0,0),(0,1),(1,0),(1,1),(0,2),(2,0),(1,2),(2,1),(0,3),(3,0)];
    for (label,pts) in labels {
        let n=pts.len() as f64;let cx=pts.iter().map(|p|p.0).sum::<f64>()/n;let cy=pts.iter().map(|p|p.1).sum::<f64>()/n;
        let moment=|p:i32,q:i32,central:bool|pts.iter().map(|&(x,y)|(x-if central {cx}else{0.}).powi(p)*(y-if central {cy}else{0.}).powi(q)).sum::<f64>();
        let xx=moment(2,0,true)/n;let yy=moment(0,2,true)/n;let xy=moment(1,1,true)/n;
        let delta=((xx-yy).powi(2)+4.*xy*xy).sqrt();let major=(xx+yy+delta)/2.;let minor=(xx+yy-delta).max(0.)/2.;
        let row=[cx,cy,xx,yy,major,minor,n,n/(a.nrows()*a.ncols()) as f64,0.5*(2.*xy).atan2(xx-yy),if major==0. {0.}else{(1.-minor/major).sqrt()},pts.iter().map(|p|p.0).fold(f64::INFINITY,f64::min),pts.iter().map(|p|p.0).fold(0.,f64::max),pts.iter().map(|p|p.1).fold(f64::INFINITY,f64::min),pts.iter().map(|p|p.1).fold(0.,f64::max)];
        for (j,v) in row.into_iter().enumerate(){result[(label,j)]=v;}
        for (j,&(p,q)) in orders.iter().enumerate(){result[(label,14+j)]=moment(p,q,false);result[(label,24+j)]=moment(p,q,true);result[(label,34+j)]=moment(p,q,true)/n.powf(1.+(p+q) as f64/2.);}
        let mask=out(make(a.nrows(),a.ncols(),|i,j|if a[(i,j)]==label as f64 {1.}else{0.}));
        let h=run("moment_invariant",&[mask])?.to_vec();for j in 0..7 {result[(label,44+j)]=h[j];}
    } Ok(out(result))
}

#[cfg(test)] mod p6b_tests {
 use super::*;
 #[test] fn labeled_geometry_and_wave(){
  let m=out(Mat::from_fn(4,4,|i,j|if i<2&&j<2 {1.}else{0.}));
  let v=shape_features(&[m.clone()]).unwrap();let Value::Mat(f)=v else{panic!()};assert_eq!((f.rows,f.cols),(2,51));assert_eq!(f.get(1,0),0.5);assert_eq!(f.get(1,1),0.5);assert_eq!(f.get(1,6),4.);assert_eq!(f.get(1,2),0.25);assert!((f.get(1,44)-0.125).abs()<1e-12);
  let w=call("wave2d",&[m.clone(),Value::num(2.)]).unwrap().unwrap();let z=call("iwave2d",&[w,Value::num(2.)]).unwrap().unwrap();for (x,y) in m.to_vec().iter().zip(z.to_vec()){assert!((x-y).abs()<1e-10);}
 }
}

// Handbook edge kernels leave the perimeter untreated (zero).
fn p7b(name: &str, a: &[Value]) -> R {
    let arity = if matches!(name, "immse" | "makeri") {
        2
    } else {
        1
    };
    if a.len() != arity {
        return Err(format!("{name} expects {arity} arguments"));
    }
    let m = image(&a[0])?;
    let (r, c) = (m.nrows(), m.ncols());
    if arity == 2 {
        let q = image(&a[1])?;
        if (r, c) != (q.nrows(), q.ncols()) {
            return Err("image dimensions must match".into());
        }
        if name == "immse" {
            return Ok(Value::num(
                m.iter()
                    .zip(q.iter())
                    .map(|(x, y)| (x - y).powi(2))
                    .sum::<f64>()
                    / (r * c) as f64,
            ));
        }
        return Ok(Value::Mat(Matrix::from_complex(
            r,
            c,
            (0..r).flat_map(|i| {
                (0..c).map({
                    let m = &m;
                    let q = &q;
                    move |j| super::Complex::new(m[(i, j)], q[(i, j)])
                })
            }),
            NODIM,
            false,
        )));
    }
    if name == "getnoise" {
        let filtered = image(&run("medfilt", a)?)?;
        return Ok(out(make(r, c, |i, j| filtered[(i, j)] - m[(i, j)])));
    }
    let radius = if name == "laplace24" { 2 } else { 1 };
    Ok(out(make(r, c, |i, j| {
        if i < radius || j < radius || i + radius >= r || j + radius >= c {
            return 0.;
        }
        if name == "freichen" {
            let w = [1., 2f64.sqrt(), 1.];
            let (mut x, mut y) = (0., 0.);
            for k in 0..3 {
                x += w[k] * (m[(i - 1, j + k - 1)] - m[(i + 1, j + k - 1)]);
                y += w[k] * (m[(i + k - 1, j + 1)] - m[(i + k - 1, j - 1)]);
            }
            return x.hypot(y) / (2. + 2f64.sqrt());
        }
        let mut sum = 0.;
        let mut n = 0.;
        for y in i - radius..=i + radius {
            for x in j - radius..=j + radius {
                if (y == i && x == j) || (name == "laplace4" && y != i && x != j) {
                    continue;
                }
                sum += m[(y, x)];
                n += 1.;
            }
        }
        m[(i, j)] - sum / n
    })))
}

#[cfg(test)]
mod p7b_tests {
    use super::*;
    fn m(r: usize, c: usize, d: Vec<f64>) -> Value {
        Value::Mat(Matrix::real(r, c, d, NODIM))
    }
    #[test]
    fn normalized_laplacians_and_freichen() {
        let mut d = vec![0.; 49];
        d[24] = 1.;
        let x = m(7, 7, d);
        for (name, n) in [("laplace4", 4.), ("laplace8", 8.), ("laplace24", 24.)] {
            let y = image(&p7b(name, &[x.clone()]).unwrap()).unwrap();
            assert_eq!(y[(3, 3)], 1.);
            assert!((y[(3, 4)] + 1. / n).abs() < 1e-12);
            assert_eq!(y[(0, 0)], 0.);
        }
        let x = m(5, 5, (0..25).map(|i| (i % 5) as f64).collect());
        let y = image(&p7b("freichen", &[x]).unwrap()).unwrap();
        assert!((y[(2, 2)] - 2.).abs() < 1e-12);
    }
    #[test]
    fn error_noise_and_complex_parts() {
        let a = m(3, 3, vec![1.; 9]);
        let mut d = vec![1.; 9];
        d[4] = 10.;
        let b = m(3, 3, d);
        assert_eq!(
            p7b("immse", &[a.clone(), b.clone()]).unwrap().to_vec(),
            vec![9.]
        );
        let noise = image(&p7b("getnoise", &[b]).unwrap()).unwrap();
        assert_eq!(noise[(1, 1)], -9.);
        assert_eq!(noise[(0, 0)], 0.);
        let z = p7b("makeri", &[a.clone(), a.clone()]).unwrap();
        let Value::Mat(z) = z else { panic!() };
        assert!(z.complex_values().all(|z| z.re == 1. && z.im == 1.));
        assert!(p7b("immse", &[a, m(1, 1, vec![1.])]).is_err());
    }
}
