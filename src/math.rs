//! The calculation engine: parsing, units, values and evaluation.
use rayon::prelude::*;

use faer::linalg::solvers::Solve;

use rustc_hash::FxHashMap;
use std::sync::OnceLock;
use std::sync::Arc;

// ---------------------------------------------------------------- units

/// Exponents of the SI base units: m, kg, s, A, K, mol, cd.
pub type Dims = [f64; 7];
pub const NODIM: Dims = [0.0; 7];
const BASE_NAMES: [&str; 7] = ["m", "kg", "s", "A", "K", "mol", "cd"];

fn dims_add(a: &Dims, b: &Dims, sign: f64) -> Dims {
    let mut r = NODIM;
    for i in 0..7 {
        r[i] = a[i] + sign * b[i];
    }
    r
}
fn dims_scale(a: &Dims, k: f64) -> Dims {
    let mut r = NODIM;
    for i in 0..7 {
        r[i] = a[i] * k;
    }
    r
}
pub fn dims_eq(a: &Dims, b: &Dims) -> bool {
    (0..7).all(|i| (a[i] - b[i]).abs() < 1e-9)
}
pub fn is_dimless(d: &Dims) -> bool {
    dims_eq(d, &NODIM)
}

fn d(m: f64, kg: f64, s: f64, a: f64, k: f64) -> Dims {
    [m, kg, s, a, k, 0.0, 0.0]
}

/// Built-in units: name, factor to SI, dimensions.
pub fn unit_table() -> Vec<(&'static str, f64, Dims)> {
    static TABLE: OnceLock<Vec<(&'static str, f64, Dims)>> = OnceLock::new();
    TABLE.get_or_init(|| vec![
        // Length
        ("m", 1.0, d(1., 0., 0., 0., 0.)),
        ("dm", 0.1, d(1., 0., 0., 0., 0.)),
        ("cm", 0.01, d(1., 0., 0., 0., 0.)),
        ("mm", 0.001, d(1., 0., 0., 0., 0.)),
        ("um", 1e-6, d(1., 0., 0., 0., 0.)),
        ("μm", 1e-6, d(1., 0., 0., 0., 0.)),
        ("nm", 1e-9, d(1., 0., 0., 0., 0.)),
        ("km", 1000.0, d(1., 0., 0., 0., 0.)),
        ("in", 0.0254, d(1., 0., 0., 0., 0.)),
        ("ft", 0.3048, d(1., 0., 0., 0., 0.)),
        ("yd", 0.9144, d(1., 0., 0., 0., 0.)),
        ("mi", 1609.344, d(1., 0., 0., 0., 0.)),
        // Area & Volume
        ("ha", 1e4, d(2., 0., 0., 0., 0.)),
        ("L", 0.001, d(3., 0., 0., 0., 0.)),
        ("mL", 1e-6, d(3., 0., 0., 0., 0.)),
        ("gal", 0.003785411784, d(3., 0., 0., 0., 0.)),
        // Mass (`g` is standard gravity; `gm` is gram)
        ("kg", 1.0, d(0., 1., 0., 0., 0.)),
        ("gm", 0.001, d(0., 1., 0., 0., 0.)),
        ("mg", 1e-6, d(0., 1., 0., 0., 0.)),
        ("ug", 1e-9, d(0., 1., 0., 0., 0.)),
        ("μg", 1e-9, d(0., 1., 0., 0., 0.)),
        ("tonne", 1000.0, d(0., 1., 0., 0., 0.)),
        ("lb", 0.45359237, d(0., 1., 0., 0., 0.)),
        ("oz", 0.028349523125, d(0., 1., 0., 0., 0.)),
        ("slug", 14.5939029372, d(0., 1., 0., 0., 0.)),
        // Time
        ("s", 1.0, d(0., 0., 1., 0., 0.)),
        ("ms", 0.001, d(0., 0., 1., 0., 0.)),
        ("us", 1e-6, d(0., 0., 1., 0., 0.)),
        ("μs", 1e-6, d(0., 0., 1., 0., 0.)),
        ("ns", 1e-9, d(0., 0., 1., 0., 0.)),
        ("min", 60.0, d(0., 0., 1., 0., 0.)),
        ("hr", 3600.0, d(0., 0., 1., 0., 0.)),
        ("day", 86400.0, d(0., 0., 1., 0., 0.)),
        // Temperature, Amount, Luminous
        ("K", 1.0, d(0., 0., 0., 0., 1.)),
        ("mol", 1.0, [0., 0., 0., 0., 0., 1., 0.]),
        ("cd", 1.0, [0., 0., 0., 0., 0., 0., 1.]),
        ("lm", 1.0, [0., 0., 0., 0., 0., 0., 1.]),
        ("lx", 1.0, [-2., 0., 0., 0., 0., 0., 1.]),
        // Frequency & Radioactivity
        ("Hz", 1.0, d(0., 0., -1., 0., 0.)),
        ("kHz", 1e3, d(0., 0., -1., 0., 0.)),
        ("MHz", 1e6, d(0., 0., -1., 0., 0.)),
        ("GHz", 1e9, d(0., 0., -1., 0., 0.)),
        ("rpm", 1.0 / 60.0, d(0., 0., -1., 0., 0.)),
        ("Bq", 1.0, d(0., 0., -1., 0., 0.)),
        // Force
        ("N", 1.0, d(1., 1., -2., 0., 0.)),
        ("kN", 1e3, d(1., 1., -2., 0., 0.)),
        ("MN", 1e6, d(1., 1., -2., 0., 0.)),
        ("GN", 1e9, d(1., 1., -2., 0., 0.)),
        ("dyn", 1e-5, d(1., 1., -2., 0., 0.)),
        ("kgf", 9.80665, d(1., 1., -2., 0., 0.)),
        ("tonnef", 9806.65, d(1., 1., -2., 0., 0.)),
        ("lbf", 4.4482216152605, d(1., 1., -2., 0., 0.)),
        ("kip", 4448.2216152605, d(1., 1., -2., 0., 0.)),
        // Energy & Power
        ("J", 1.0, d(2., 1., -2., 0., 0.)),
        ("kJ", 1e3, d(2., 1., -2., 0., 0.)),
        ("MJ", 1e6, d(2., 1., -2., 0., 0.)),
        ("GJ", 1e9, d(2., 1., -2., 0., 0.)),
        ("cal", 4.184, d(2., 1., -2., 0., 0.)),
        ("kWh", 3.6e6, d(2., 1., -2., 0., 0.)),
        ("eV", 1.602176634e-19, d(2., 1., -2., 0., 0.)),
        ("BTU", 1055.05585262, d(2., 1., -2., 0., 0.)),
        ("W", 1.0, d(2., 1., -3., 0., 0.)),
        ("mW", 1e-3, d(2., 1., -3., 0., 0.)),
        ("uW", 1e-6, d(2., 1., -3., 0., 0.)),
        ("μW", 1e-6, d(2., 1., -3., 0., 0.)),
        ("kW", 1e3, d(2., 1., -3., 0., 0.)),
        ("MW", 1e6, d(2., 1., -3., 0., 0.)),
        ("GW", 1e9, d(2., 1., -3., 0., 0.)),
        ("hp", 745.69987, d(2., 1., -3., 0., 0.)),
        // Pressure & Stress
        ("Pa", 1.0, d(-1., 1., -2., 0., 0.)),
        ("kPa", 1e3, d(-1., 1., -2., 0., 0.)),
        ("MPa", 1e6, d(-1., 1., -2., 0., 0.)),
        ("GPa", 1e9, d(-1., 1., -2., 0., 0.)),
        ("bar", 1e5, d(-1., 1., -2., 0., 0.)),
        ("mbar", 100.0, d(-1., 1., -2., 0., 0.)),
        ("atm", 101325.0, d(-1., 1., -2., 0., 0.)),
        ("torr", 101325.0 / 760.0, d(-1., 1., -2., 0., 0.)),
        ("psi", 6894.757293168361, d(-1., 1., -2., 0., 0.)),
        ("ksi", 6894757.293168361, d(-1., 1., -2., 0., 0.)),
        ("psf", 47.88025898033584, d(-1., 1., -2., 0., 0.)),
        // Electrical & Magnetic
        ("A", 1.0, d(0., 0., 0., 1., 0.)),
        ("mA", 0.001, d(0., 0., 0., 1., 0.)),
        ("uA", 1e-6, d(0., 0., 0., 1., 0.)),
        ("μA", 1e-6, d(0., 0., 0., 1., 0.)),
        ("kA", 1e3, d(0., 0., 0., 1., 0.)),
        ("V", 1.0, d(2., 1., -3., -1., 0.)),
        ("kV", 1e3, d(2., 1., -3., -1., 0.)),
        ("mV", 1e-3, d(2., 1., -3., -1., 0.)),
        ("uV", 1e-6, d(2., 1., -3., -1., 0.)),
        ("μV", 1e-6, d(2., 1., -3., -1., 0.)),
        ("C", 1.0, d(0., 0., 1., 1., 0.)),
        ("ohm", 1.0, d(2., 1., -3., -2., 0.)),
        ("Ω", 1.0, d(2., 1., -3., -2., 0.)),
        ("mΩ", 1e-3, d(2., 1., -3., -2., 0.)),
        ("kΩ", 1e3, d(2., 1., -3., -2., 0.)),
        ("MΩ", 1e6, d(2., 1., -3., -2., 0.)),
        ("GΩ", 1e9, d(2., 1., -3., -2., 0.)),
        ("S", 1.0, d(-2., -1., 3., 2., 0.)),
        ("F", 1.0, d(-2., -1., 4., 2., 0.)),
        ("mF", 1e-3, d(-2., -1., 4., 2., 0.)),
        ("uF", 1e-6, d(-2., -1., 4., 2., 0.)),
        ("μF", 1e-6, d(-2., -1., 4., 2., 0.)),
        ("nF", 1e-9, d(-2., -1., 4., 2., 0.)),
        ("pF", 1e-12, d(-2., -1., 4., 2., 0.)),
        ("H", 1.0, d(2., 1., -2., -2., 0.)),
        ("mH", 1e-3, d(2., 1., -2., -2., 0.)),
        ("uH", 1e-6, d(2., 1., -2., -2., 0.)),
        ("μH", 1e-6, d(2., 1., -2., -2., 0.)),
        ("Wb", 1.0, d(2., 1., -2., -1., 0.)),
        ("T", 1.0, d(0., 1., -2., -1., 0.)),
        // Angle, Dimensionless, Speed
        ("rad", 1.0, NODIM),
        ("mrad", 1e-3, NODIM),
        ("deg", std::f64::consts::PI / 180.0, NODIM),
        ("°", std::f64::consts::PI / 180.0, NODIM),
        ("rev", 2.0 * std::f64::consts::PI, NODIM),
        ("%", 0.01, NODIM),
        ("mph", 0.44704, d(1., 0., -1., 0., 0.)),
        ("kph", 1.0 / 3.6, d(1., 0., -1., 0., 0.)),
        // Russian SI unit aliases
        ("м", 1.0, d(1., 0., 0., 0., 0.)),
        ("см", 0.01, d(1., 0., 0., 0., 0.)),
        ("мм", 0.001, d(1., 0., 0., 0., 0.)),
        ("км", 1000.0, d(1., 0., 0., 0., 0.)),
        ("кг", 1.0, d(0., 1., 0., 0., 0.)),
        ("гр", 0.001, d(0., 1., 0., 0., 0.)),
        ("с", 1.0, d(0., 0., 1., 0., 0.)),
        ("мин", 60.0, d(0., 0., 1., 0., 0.)),
        ("ч", 3600.0, d(0., 0., 1., 0., 0.)),
        ("К", 1.0, d(0., 0., 0., 0., 1.)),
        ("Н", 1.0, d(1., 1., -2., 0., 0.)),
        ("кН", 1e3, d(1., 1., -2., 0., 0.)),
        ("МН", 1e6, d(1., 1., -2., 0., 0.)),
        ("Дж", 1.0, d(2., 1., -2., 0., 0.)),
        ("дж", 1.0, d(2., 1., -2., 0., 0.)),
        ("кДж", 1e3, d(2., 1., -2., 0., 0.)),
        ("МДж", 1e6, d(2., 1., -2., 0., 0.)),
        ("Вт", 1.0, d(2., 1., -3., 0., 0.)),
        ("кВт", 1e3, d(2., 1., -3., 0., 0.)),
        ("МВт", 1e6, d(2., 1., -3., 0., 0.)),
        ("Па", 1.0, d(-1., 1., -2., 0., 0.)),
        ("кПа", 1e3, d(-1., 1., -2., 0., 0.)),
        ("МПа", 1e6, d(-1., 1., -2., 0., 0.)),
        ("ГПа", 1e9, d(-1., 1., -2., 0., 0.)),
        ("Гц", 1.0, d(0., 0., -1., 0., 0.)),
        ("град", std::f64::consts::PI / 180.0, NODIM),
    ]).clone()
}

pub fn is_unit_name(n: &str) -> bool {
    unit_table().iter().any(|(u, _, _)| *u == n)
}

/// Names used when showing a result without an explicit unit.
fn display_units() -> Vec<(&'static str, Dims)> {
    vec![
        ("N", d(1., 1., -2., 0., 0.)),
        ("J", d(2., 1., -2., 0., 0.)),
        ("W", d(2., 1., -3., 0., 0.)),
        ("Pa", d(-1., 1., -2., 0., 0.)),
        ("Hz", d(0., 0., -1., 0., 0.)),
        ("V", d(2., 1., -3., -1., 0.)),
        ("C", d(0., 0., 1., 1., 0.)),
        ("Ω", d(2., 1., -3., -2., 0.)),
        ("F", d(-2., -1., 4., 2., 0.)),
        ("H", d(2., 1., -2., -2., 0.)),
        ("T", d(0., 1., -2., -1., 0.)),
    ]
}

/// One unit factor in a displayed unit, e.g. ("m", 2.0).
pub type UnitParts = Vec<(String, f64)>;

pub fn unit_parts_for(dims: &Dims) -> UnitParts {
    if is_dimless(dims) {
        return vec![];
    }
    for (name, dd) in display_units() {
        if dims_eq(dims, &dd) {
            return vec![(name.to_string(), 1.0)];
        }
    }
    let mut out = vec![];
    for i in 0..7 {
        if dims[i].abs() > 1e-9 {
            out.push((BASE_NAMES[i].to_string(), dims[i]));
        }
    }
    out
}

pub fn unit_parts_text(parts: &UnitParts) -> String {
    let mut s = String::new();
    for (i, (n, e)) in parts.iter().enumerate() {
        if i > 0 {
            s.push('·');
        }
        s.push_str(n);
        if (*e - 1.0).abs() > 1e-9 {
            s.push_str(&superscript(&fmt_plain(*e)));
        }
    }
    s
}

pub fn superscript(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '0' => '⁰',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            '4' => '⁴',
            '5' => '⁵',
            '6' => '⁶',
            '7' => '⁷',
            '8' => '⁸',
            '9' => '⁹',
            '-' => '⁻',
            '.' => '·',
            c => c,
        })
        .collect()
}

mod complex;
mod data_io;
pub(crate) use data_io::replace_table as replace_file;
mod doe;
mod wavelets;
mod finance;
mod fourier;
mod signal;
mod improc;
mod ode;
mod special_fn;
mod stats;
mod datapack;
mod strings;

use self::complex::Complex;
use std::path::PathBuf;

// ---------------------------------------------------------------- values

#[derive(Clone, Debug)]
enum MatrixStorage {
    Real(faer::Mat<f64>),
    Complex(faer::Mat<num_complex::Complex64>),
}
#[derive(Clone, Debug)]
pub struct Matrix {
    pub rows: usize,
    pub cols: usize,
    storage: MatrixStorage,
    pub dims: Dims,
    pub range: bool,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct MatrixWire {
    rows: usize, cols: usize, data: Vec<f64>, imag: Option<Vec<f64>>, dims: Dims, range: bool,
}
impl serde::Serialize for Matrix {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        MatrixWire { rows: self.rows, cols: self.cols, data: self.real_data(), imag: self.imag_data(), dims: self.dims, range: self.range }.serialize(serializer)
    }
}
impl<'de> serde::Deserialize<'de> for Matrix {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let w = MatrixWire::deserialize(deserializer)?;
        let len = w.rows.checked_mul(w.cols).ok_or_else(|| serde::de::Error::custom("matrix size overflow"))?;
        if w.data.len() != len || w.imag.as_ref().is_some_and(|im| im.len() != len) { return Err(serde::de::Error::custom("matrix data length mismatch")); }
        let storage = if let Some(im) = w.imag {
            MatrixStorage::Complex(faer::Mat::from_fn(w.rows,w.cols,|r,c| num_complex::Complex64::new(w.data[r*w.cols+c],im[r*w.cols+c])))
        } else { MatrixStorage::Real(faer::Mat::from_fn(w.rows,w.cols,|r,c| w.data[r*w.cols+c])) };
        Ok(Self { rows: w.rows, cols: w.cols, storage, dims: w.dims, range: w.range })
    }
}
impl Matrix {
    pub fn real(rows: usize, cols: usize, data: Vec<f64>, dims: Dims) -> Self {
        Self::from_faer_real(faer::Mat::from_fn(rows,cols,|r,c| data[r*cols+c]),dims,false)
    }
    pub fn from_faer_real(mat: faer::Mat<f64>, dims: Dims, range: bool) -> Self {
        Self { rows: mat.nrows(), cols: mat.ncols(), storage: MatrixStorage::Real(mat), dims, range }
    }
    pub fn from_faer_complex(mat: faer::Mat<num_complex::Complex64>, dims: Dims, range: bool) -> Self {
        if (0..mat.nrows()).all(|r| (0..mat.ncols()).all(|c| mat[(r,c)].im == 0.0)) {
            let mut real = faer::Mat::zeros(mat.nrows(),mat.ncols());
            for r in 0..mat.nrows() { for c in 0..mat.ncols() { real[(r,c)] = mat[(r,c)].re; } }
            Self::from_faer_real(real,dims,range)
        } else { Self { rows: mat.nrows(), cols: mat.ncols(), storage: MatrixStorage::Complex(mat), dims, range } }
    }
    pub fn as_faer_real(&self) -> Option<faer::MatRef<'_, f64>> { if let MatrixStorage::Real(m) = &self.storage { Some(m.as_ref()) } else { None } }
    pub fn as_faer_complex(&self) -> Option<faer::MatRef<'_, num_complex::Complex64>> { if let MatrixStorage::Complex(m) = &self.storage { Some(m.as_ref()) } else { None } }
    pub fn len(&self) -> usize { self.rows * self.cols }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
    pub fn is_complex(&self) -> bool { matches!(self.storage,MatrixStorage::Complex(_)) }
    pub fn get(&self,r:usize,c:usize) -> f64 { match &self.storage { MatrixStorage::Real(m)=>m[(r,c)], MatrixStorage::Complex(m)=>m[(r,c)].re } }
    pub fn get_imag(&self,r:usize,c:usize) -> f64 { match &self.storage { MatrixStorage::Real(_)=>0.0, MatrixStorage::Complex(m)=>m[(r,c)].im } }
    fn at(&self,index:usize) -> Complex { Complex::new(self.get(index/self.cols,index%self.cols), self.get_imag(index/self.cols,index%self.cols)) }
    fn complex_values(&self) -> impl Iterator<Item=Complex> + '_ { (0..self.len()).map(|i| self.at(i)) }
    pub fn real_data(&self) -> Vec<f64> {
        let mut out = Vec::with_capacity(self.len());
        match &self.storage {
            MatrixStorage::Real(m) => {
                for r in 0..self.rows {
                    for c in 0..self.cols {
                        out.push(m[(r, c)]);
                    }
                }
            }
            MatrixStorage::Complex(m) => {
                for r in 0..self.rows {
                    for c in 0..self.cols {
                        out.push(m[(r, c)].re);
                    }
                }
            }
        }
        out
    }
    pub fn imag_data(&self) -> Option<Vec<f64>> {
        let MatrixStorage::Complex(m) = &self.storage else {
            return None;
        };
        let mut out = Vec::with_capacity(self.len());
        for r in 0..self.rows {
            for c in 0..self.cols {
                out.push(m[(r, c)].im);
            }
        }
        Some(out)
    }
    fn from_complex(rows:usize,cols:usize,values:impl IntoIterator<Item=Complex>,dims:Dims,range:bool)->Self {
        let mut mat=faer::Mat::zeros(rows,cols);
        for (i,z) in values.into_iter().enumerate() { mat[(i/cols,i%cols)]=num_complex::Complex64::new(z.re,z.im); }
        Self::from_faer_complex(mat,dims,range)
    }
    pub fn resize_grow(&mut self, rows: usize, cols: usize) {
        if rows == self.rows && cols == self.cols {
            return;
        }
        let rcap = if rows > self.rows { rows.next_power_of_two().max(8) } else { rows };
        let ccap = if cols > self.cols { cols.next_power_of_two() } else { cols };
        match &mut self.storage {
            MatrixStorage::Real(m) => {
                if rows > self.rows || cols > self.cols {
                    m.reserve(rcap, ccap);
                }
                m.resize_with(rows, cols, |_, _| 0.0);
            }
            MatrixStorage::Complex(m) => {
                if rows > self.rows || cols > self.cols {
                    m.reserve(rcap, ccap);
                }
                m.resize_with(rows, cols, |_, _| num_complex::Complex64::new(0.0, 0.0));
            }
        }
        self.rows = rows;
        self.cols = cols;
    }
    fn set_rc(&mut self,r:usize,c:usize,val:Complex) {
        if val.im != 0.0 && !self.is_complex() { self.storage=MatrixStorage::Complex(dense(self).into_owned()); }
        match &mut self.storage { MatrixStorage::Real(m)=>m[(r,c)]=val.re, MatrixStorage::Complex(m)=>m[(r,c)]=num_complex::Complex64::new(val.re,val.im) }
    }
    fn normalize(&mut self) {
        if self.is_complex() && self.complex_values().all(|z|z.im==0.0) { *self=Self::real_with_range(self.rows,self.cols,self.real_data(),self.dims,self.range); }
    }
    pub fn real_with_range(rows:usize,cols:usize,data:Vec<f64>,dims:Dims,range:bool)->Self { let mut m=Self::real(rows,cols,data,dims); m.range=range; m }
}

#[cfg(test)]
mod matrix_serde_tests {
    use super::*;
    #[test]
    fn legacy_row_major_json_roundtrip() {
        for (rows,cols,data,imag) in [(2,3,vec![1.,2.,3.,4.,5.,6.],None),(2,2,vec![1.,2.,3.,4.],Some(vec![0.,2.,-3.,0.])),(0,3,vec![],None),(3,0,vec![],Some(vec![])),(1,2,vec![1.,2.],Some(vec![0.,0.]))] {
            let old=serde_json::json!({"rows":rows,"cols":cols,"data":data,"imag":imag,"dims":NODIM,"range":true});
            let m:Matrix=serde_json::from_value(old.clone()).unwrap();
            assert_eq!(m.is_complex(),imag.is_some());
            for i in 0..m.len() { assert_eq!(m.at(i).re,data[i]); assert_eq!(m.at(i).im,imag.as_ref().map_or(0.,|v|v[i])); }
            assert_eq!(serde_json::to_value(&m).unwrap(),old);
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Value {
    Num(f64, Dims),
    Complex(f64, f64, Dims),
    Mat(Matrix),
    Str(String),
    StrMat { rows: usize, cols: usize, data: Vec<Value> },
}

impl Value {
    pub fn string_matrix_text(&self) -> String {
        if let Value::StrMat {cols,data,..}=self { format!("[{}]",data.chunks(*cols).map(|r|r.iter().map(|s|s.cell_text()).collect::<Vec<_>>().join(", ")).collect::<Vec<_>>().join("; ")) } else { String::new() }
    }
    pub fn cell_text(&self) -> String {
        match self { Self::Str(s) => quote_string(s), Self::StrMat {..} => self.string_matrix_text(), Self::Mat(m) => format!("[{}]", (0..m.rows).map(|r| (0..m.cols).map(|c| fmt_complex(m.get(r,c),m.get_imag(r,c),8)).collect::<Vec<_>>().join(", ")).collect::<Vec<_>>().join("; ")), Self::Num(x,_) => x.to_string(), Self::Complex(r,i,_) => format!("{r}+{i}i") }
    }
    fn cells(rows: usize, cols: usize, data: Vec<Value>) -> Result<Value,String> {
        if data.iter().all(|v| matches!(v, Self::Num(..) | Self::Complex(..))) {
            let dims = data.first().map(Value::dims).unwrap_or(NODIM);
            if data.iter().all(|v| dims_eq(&dims,&v.dims())) {
                return Ok(Self::Mat(Matrix::from_complex(rows,cols,data.iter().map(|v| v.as_complex().unwrap()),dims,false)));
            }
        }
        Ok(Self::StrMat { rows, cols, data })
    }
    pub fn num(v: f64) -> Value {
        Value::Num(v, NODIM)
    }
    pub fn complex(re: f64, im: f64, dims: Dims) -> Value {
        if im == 0.0 || (re.is_finite() && im.abs() <= 1e-14 * re.abs().max(1.0)) {
            Value::Num(re, dims)
        } else {
            Value::Complex(re, im, dims)
        }
    }
    fn from_complex(z: Complex, dims: Dims) -> Value {
        Self::complex(z.re, z.im, dims)
    }
    pub fn dims(&self) -> Dims {
        match self {
            Value::Num(_, d) | Value::Complex(_, _, d) => *d,
            Value::Mat(m) => m.dims,
            Value::Str(_) | Value::StrMat { .. } => NODIM,
        }
    }
    pub fn scalar(&self) -> Result<f64, String> {
        let (re, im, _) = self.complex_scalar()?;
        if im.abs() < 1e-12 {
            Ok(re)
        } else {
            Err("expected a real number, got a complex number".into())
        }
    }
    pub fn complex_scalar(&self) -> Result<(f64, f64, Dims), String> {
        match self {
            Value::Num(v, d) => Ok((*v, 0.0, *d)),
            Value::Complex(re, im, d) => Ok((*re, *im, *d)),
            Value::Mat(m) if m.len() == 1 => {
                let z = m.at(0);
                Ok((z.re, z.im, m.dims))
            }
            Value::Mat(_) => Err("expected a number, got a matrix".into()),
            Value::Str(_) | Value::StrMat { .. } => Err("expected a number, got a string".into()),
        }
    }
    fn as_complex(&self) -> Result<Complex, String> {
        let (re, im, _) = self.complex_scalar()?;
        Ok(Complex::new(re, im))
    }
    pub fn is_complex(&self) -> bool {
        match self {
            Value::Complex(..) => true,
            Value::Mat(m) => m.is_complex(),
            _ => false,
        }
    }
    pub fn plain_scalar(&self, what: &str) -> Result<f64, String> {
        let v = self.scalar()?;
        if !is_dimless(&self.dims()) {
            return Err(format!("{what} must not have units"));
        }
        Ok(v)
    }
    /// The real components as a flat list (scalars are one-element lists).
    pub fn to_vec(&self) -> Vec<f64> {
        match self {
            Value::Num(v, _) | Value::Complex(v, _, _) => vec![*v],
            Value::Mat(m) => m.real_data(),
            Value::Str(_) | Value::StrMat { .. } => vec![],
        }
    }

    pub fn real_vec(&self) -> Result<Vec<f64>, String> {
        if self.is_complex() || matches!(self, Value::Str(_) | Value::StrMat { .. }) {
            return Err("expected real numeric values".into());
        }
        Ok(self.to_vec())
    }
}

// ---------------------------------------------------------------- tokens

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    SymArrow,
    Num(f64),
    Imag(f64),
    Str(String),
    Ident(String),
    Op(&'static str),
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '°' || c == '∞'
}
fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '\'' | '′' | '″')
}

pub fn string_end(chars: &[char], start: usize) -> Option<usize> {
    let mut i = start + 1;
    while let Some(&c) = chars.get(i) {
        match c {
            '"' => return Some(i + 1),
            '\\' => i += 2,
            _ => i += 1,
        }
    }
    None
}

pub fn imaginary_suffix(chars: &[char], i: usize) -> bool {
    matches!(chars.get(i), Some('i' | 'j')) && !chars.get(i + 1).is_some_and(|c| is_ident_char(*c))
}

fn tokenize(src: &str) -> Result<Vec<Tok>, String> {
    let cs: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut out = vec![];
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '"' {
            let end = string_end(&cs, i).ok_or("unterminated string literal")?;
            let quoted: String = cs[i..end].iter().collect();
            let value = serde_json::from_str(&quoted).map_err(|error| format!("invalid string literal: {error}"))?;
            out.push(Tok::Str(value));
            i = end;
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && i + 1 < cs.len() && cs[i + 1].is_ascii_digit()) {
            let st = i;
            while i < cs.len() && cs[i].is_ascii_digit() {
                i += 1;
            }
            if i < cs.len() && cs[i] == '.' && !(i + 1 < cs.len() && cs[i + 1] == '.') {
                i += 1;
                while i < cs.len() && cs[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if i < cs.len() && (cs[i] == 'e' || cs[i] == 'E') {
                let mut j = i + 1;
                if j < cs.len() && (cs[j] == '+' || cs[j] == '-') {
                    j += 1;
                }
                if j < cs.len() && cs[j].is_ascii_digit() {
                    i = j;
                    while i < cs.len() && cs[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let s: String = cs[st..i].iter().collect();
            let v = s.parse().map_err(|_| format!("bad number {s}"))?;
            if imaginary_suffix(&cs, i) {
                out.push(Tok::Imag(v));
                i += 1;
            } else {
                out.push(Tok::Num(v));
            }
            continue;
        }
        if is_ident_start(c) {
            let st = i;
            i += 1;
            while i < cs.len() {
                if is_ident_char(cs[i]) {
                    i += 1;
                } else if cs[i] == '.' && i + 1 < cs.len() && is_ident_char(cs[i + 1]) {
                    // Literal subscript separator like `x.1` or `ξ.0_тр`, not `..` range operator.
                    i += 1;
                } else {
                    break;
                }
            }
            let s: String = cs[st..i].iter().collect();
            out.push(Tok::Ident(s));
            continue;
        }
        if c == '%' {
            out.push(Tok::Ident("%".into()));
            i += 1;
            continue;
        }
        let two: String = cs[i..(i + 2).min(cs.len())].iter().collect();
        if c == '→' || two == "->" {
            out.push(Tok::SymArrow);
            i += if c == '→' { 1 } else { 2 };
            continue;
        }
        let op2 = match two.as_str() {
            ":=" => Some(":="),
            "<-" => Some("<-"),
            ".." => Some(".."),
            "<=" => Some("<="),
            ">=" => Some(">="),
            "==" => Some("=="),
            "!=" => Some("!="),
            "&&" => Some("∧"),
            "||" => Some("∨"),
            "**" => Some("^"),
            _ => None,
        };
        if let Some(o) = op2 {
            out.push(Tok::Op(o));
            i += 2;
            continue;
        }
        let op = match c {
            '+' => "+",
            '-' | '−' => "-",
            '*' | '·' | '×' => "*",
            '/' | '÷' => "/",
            '^' => "^",
            '(' => "(",
            ')' => ")",
            '[' => "[",
            ']' => "]",
            ',' => ",",
            ';' => ";",
            '=' => "=",
            '<' => "<",
            '>' => ">",
            '!' => "!",
            '|' => "|",
            '≔' => ":=",
            '←' => "<-",
            '≤' => "<=",
            '≥' => ">=",
            '≠' => "!=",
            '∧' => "∧",
            '⊕' => "⊕",
            '∨' => "∨",
            '¬' => "¬",
            '√' => "√",
            '…' => "..",
            _ => return Err(format!("unexpected character '{c}'")),
        };
        out.push(Tok::Op(op));
        i += 1;
    }
    Ok(out)
}

pub(crate) fn contains_file_read(src: &str) -> bool {
    src.contains("READ") && tokenize(src).is_ok_and(|tokens| {
        tokens.windows(2).any(|pair| {
            matches!(pair, [Tok::Ident(name), Tok::Op("(")] if data_io::is_read(name))
        })
    })
}

// ---------------------------------------------------------------- syntax

#[derive(Clone, Debug, PartialEq)]
pub enum ProgStmt {
    Break,
    Continue,
    OnError(Box<ProgStmt>, Box<ProgStmt>),
    LocalDef(String, Expr),
    LocalDestructure(Vec<String>, Expr),
    LocalIndexDef(String, Vec<Expr>, Expr),
    If(Expr, Box<ProgStmt>),
    Otherwise(Box<ProgStmt>),
    For(String, Expr, Box<ProgStmt>),
    While(Expr, Box<ProgStmt>),
    Return(Expr),
    Expr(Expr),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Num(f64),
    Imag(f64),
    Str(String),
    Var(String),
    Neg(Box<Expr>),
    Bin(char, Box<Expr>, Box<Expr>),
    /// Multiplication that was written without an operator (e.g. `5 m`).
    ImplMul(Box<Expr>, Box<Expr>),
    Pow(Box<Expr>, Box<Expr>),
    Cmp(&'static str, Box<Expr>, Box<Expr>),
    Fact(Box<Expr>),
    Paren(Box<Expr>),
    Abs(Box<Expr>),
    Call(String, Vec<Expr>),
    Index(Box<Expr>, Vec<Expr>),
    Matrix(Vec<Vec<Expr>>),
    Range(Box<Expr>, Option<Box<Expr>>, Box<Expr>),
    Program(Vec<ProgStmt>),
}

#[derive(Clone, Debug)]
pub enum Stmt {
    MultiDefine { names: Vec<String>, expr: Expr, show: bool, unit: Option<String> },
    /// `x := expr`, optionally followed by `=` or `= unit` to also show the value.
    Define { name: String, expr: Expr, show: bool, unit: Option<Expr> },
    /// `v[i] := expr` or `M[i, j] := expr`
    IndexDefine { name: String, indices: Vec<Expr>, expr: Expr, show: bool, unit: Option<Expr> },
    /// `f(a, b) := expr`
    Func { name: String, params: Vec<String>, expr: Expr },
    /// `expr =` or `expr = unit`
    Eval { expr: Expr, unit: Option<Expr> },
    SymEval { expr: Expr, modifiers: Vec<SymMod> },
    /// Just an expression with nothing to do.
    Bare(Expr),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SymMod {
    pub keyword: String,
    pub args: Vec<Expr>,
}

fn split_tokens<'a>(tokens: &'a [Tok], delimiter: &Tok) -> Vec<&'a [Tok]> {
    let mut depth = 0;
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, token) in tokens.iter().enumerate() {
        match token {
            Tok::Op("(" | "[") => depth += 1,
            Tok::Op(")" | "]") => depth -= 1,
            _ if token == delimiter && depth == 0 => {
                parts.push(&tokens[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&tokens[start..]);
    parts
}

fn symbolic_expr(tokens: &[Tok]) -> Result<Expr, String> {
    let mut tokens = tokens.to_vec();
    for token in &mut tokens {
        if *token == Tok::Op("=") {
            *token = Tok::Op("==");
        }
    }
    parse_all(tokens)
}

struct Parser {
    t: Vec<Tok>,
    p: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.p)
    }
    fn is_op(&self, o: &str) -> bool {
        matches!(self.peek(), Some(Tok::Op(x)) if *x == o)
    }
    fn eat(&mut self, o: &str) -> bool {
        if self.is_op(o) {
            self.p += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, o: &str) -> Result<(), String> {
        if self.eat(o) { Ok(()) } else { Err(format!("expected '{o}'")) }
    }

    fn expr(&mut self) -> Result<Expr, String> {
        let a = self.logic_or()?;
        if self.eat("..") {
            let b = self.logic_or()?;
            return Ok(Expr::Range(Box::new(a), None, Box::new(b)));
        }
        Ok(a)
    }

    /// An expression, or a range written as `a .. c` or `a, b .. c`.
    fn range_or_expr(&mut self) -> Result<Expr, String> {
        let a = self.logic_or()?;
        let save = self.p;
        if self.eat(",") {
            if let Ok(b) = self.logic_or() {
                if self.eat("..") {
                    let c = self.logic_or()?;
                    return Ok(Expr::Range(Box::new(a), Some(Box::new(b)), Box::new(c)));
                }
            }
            self.p = save;
            return Ok(a);
        }
        if self.eat("..") {
            let b = self.logic_or()?;
            return Ok(Expr::Range(Box::new(a), None, Box::new(b)));
        }
        Ok(a)
    }

    fn logic_or(&mut self) -> Result<Expr, String> {
        let mut a = self.logic_xor()?;
        while self.eat("∨") {
            let b = self.logic_xor()?;
            a = Expr::Cmp("∨", Box::new(a), Box::new(b));
        }
        Ok(a)
    }

    fn logic_xor(&mut self) -> Result<Expr, String> {
        let mut a = self.logic_and()?;
        while self.eat("⊕") {
            a = Expr::Cmp("⊕", Box::new(a), Box::new(self.logic_and()?));
        }
        Ok(a)
    }

    fn logic_and(&mut self) -> Result<Expr, String> {
        let mut a = self.cmp()?;
        while self.eat("∧") {
            let b = self.cmp()?;
            a = Expr::Cmp("∧", Box::new(a), Box::new(b));
        }
        Ok(a)
    }

    fn cmp(&mut self) -> Result<Expr, String> {
        let a = self.add()?;
        for o in ["<=", ">=", "==", "!=", "<", ">"] {
            if self.eat(o) {
                let b = self.add()?;
                return Ok(Expr::Cmp(o, Box::new(a), Box::new(b)));
            }
        }
        Ok(a)
    }

    fn add(&mut self) -> Result<Expr, String> {
        let mut a = self.mul()?;
        loop {
            if self.eat("+") {
                a = Expr::Bin('+', Box::new(a), Box::new(self.mul()?));
            } else if self.eat("-") {
                a = Expr::Bin('-', Box::new(a), Box::new(self.mul()?));
            } else {
                return Ok(a);
            }
        }
    }

    fn starts_primary(&self) -> bool {
        match self.peek() {
            Some(Tok::Num(_) | Tok::Imag(_) | Tok::Ident(_)) => true,
            Some(Tok::Op(o)) => *o == "(" || *o == "√",
            Some(Tok::Str(_) | Tok::SymArrow) | None => false,
        }
    }

    fn mul(&mut self) -> Result<Expr, String> {
        let mut a = self.unary()?;
        loop {
            if self.eat("*") {
                a = Expr::Bin('*', Box::new(a), Box::new(self.unary()?));
            } else if self.eat("/") {
                a = Expr::Bin('/', Box::new(a), Box::new(self.unary()?));
            } else if self.starts_primary() {
                a = Expr::ImplMul(Box::new(a), Box::new(self.pow()?));
            } else {
                return Ok(a);
            }
        }
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat("-") {
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        if self.eat("+") {
            return self.unary();
        }
        if self.eat("¬") || self.eat("!") {
            return Ok(Expr::Call("¬".into(), vec![self.unary()?]));
        }
        self.pow()
    }

    fn pow(&mut self) -> Result<Expr, String> {
        let base = self.postfix()?;
        if self.eat("^") {
            let e = self.unary()?;
            return Ok(Expr::Pow(Box::new(base), Box::new(e)));
        }
        Ok(base)
    }

    fn postfix(&mut self) -> Result<Expr, String> {
        let mut e = self.primary()?;
        loop {
            if self.eat("!") {
                e = Expr::Fact(Box::new(e));
            } else if self.is_op("[") {
                self.p += 1;
                let mut idx = vec![self.expr()?];
                while self.eat(",") {
                    idx.push(self.expr()?);
                }
                self.expect("]")?;
                e = Expr::Index(Box::new(e), idx);
            } else {
                return Ok(e);
            }
        }
    }

    fn primary(&mut self) -> Result<Expr, String> {
        match self.peek().cloned() {
            Some(Tok::Num(v)) => {
                self.p += 1;
                Ok(Expr::Num(v))
            }
            Some(Tok::Imag(v)) => {
                self.p += 1;
                Ok(Expr::Imag(v))
            }
            Some(Tok::Str(s)) => {
                self.p += 1;
                Ok(Expr::Str(s))
            }
            Some(Tok::Ident(name)) => {
                self.p += 1;
                if self.is_op("(") {
                    self.p += 1;
                    if name == "prog" {
                        return Ok(Expr::Program(self.prog_block()?));
                    }
                    let mut args = vec![];
                    if !self.is_op(")") {
                        args.push(self.range_or_expr()?);
                        while self.eat(",") {
                            args.push(self.range_or_expr()?);
                        }
                    }
                    self.expect(")")?;
                    return Ok(Expr::Call(name, args));
                }
                Ok(Expr::Var(name))
            }
            Some(Tok::Op("(")) => {
                self.p += 1;
                let e = self.expr()?;
                if self.eat(",") {
                    let mut items=vec![e];
                    loop { items.push(self.expr()?); if !self.eat(",") {break;} }
                    self.expect(")")?;
                    return Ok(Expr::Matrix(vec![items]));
                }
                self.expect(")")?;
                Ok(Expr::Paren(Box::new(e)))
            }
            Some(Tok::Op("|")) => {
                self.p += 1;
                let e = self.add()?;
                self.expect("|")?;
                Ok(Expr::Abs(Box::new(e)))
            }
            Some(Tok::Op("√")) => {
                self.p += 1;
                let e = self.postfix()?;
                let e = match e {
                    Expr::Paren(x) => *x,
                    x => x,
                };
                Ok(Expr::Call("sqrt".into(), vec![e]))
            }
            Some(Tok::Op("[")) => {
                self.p += 1;
                let mut rows = vec![vec![]];
                if !self.is_op("]") {
                    loop {
                        rows.last_mut().unwrap().push(self.expr()?);
                        if self.eat(",") {
                            continue;
                        }
                        if self.eat(";") {
                            rows.push(vec![]);
                            continue;
                        }
                        break;
                    }
                }
                self.expect("]")?;
                let w = rows[0].len();
                if w == 0 || rows.iter().any(|r| r.len() != w) {
                    return Err("matrix rows have different lengths".into());
                }
                Ok(Expr::Matrix(rows))
            }
            Some(Tok::Op(o)) => Err(format!("unexpected '{o}'")),
            Some(Tok::SymArrow) => Err("symbolic evaluation arrow must follow a complete expression".into()),
            None => Err("expression is incomplete".into()),
        }
    }

    fn prog_block(&mut self) -> Result<Vec<ProgStmt>, String> {
        let mut stmts = vec![];
        if !self.is_op(")") {
            loop {
                if self.is_op(")") {
                    break;
                }
                stmts.push(self.prog_stmt()?);
                if !self.eat(";") {
                    break;
                }
            }
        }
        self.expect(")")?;
        Ok(stmts)
    }

    fn prog_stmt(&mut self) -> Result<ProgStmt, String> {
        if let Some(Tok::Ident(keyword)) = self.peek() {
            match (keyword.as_str(), self.t.get(self.p + 1)) {
                ("break" | "continue", Some(Tok::Op(";" | ")" | ","))) => {
                    let stmt = if keyword == "break" { ProgStmt::Break } else { ProgStmt::Continue };
                    self.p += 1;
                    return Ok(stmt);
                }
                ("on_error" | "try_catch", Some(Tok::Op("("))) => {
                    self.p += 2;
                    let body = self.prog_stmt()?;
                    self.expect(",")?;
                    let fallback = self.prog_stmt()?;
                    self.expect(")")?;
                    return Ok(ProgStmt::OnError(Box::new(body), Box::new(fallback)));
                }
                _ => {}
            }
        }
        let saved = self.p;
        if self.eat("[") {
            let mut names = Vec::new();
            loop {
                if let Some(Tok::Ident(name)) = self.peek().cloned() {
                    names.push(name);
                    self.p += 1;
                } else { break; }
                if self.eat("]") {
                    if self.eat("<-") {
                        return Ok(ProgStmt::LocalDestructure(names, self.range_or_expr()?));
                    }
                    break;
                }
                if !(self.eat(";") || self.eat(",")) { break; }
            }
            self.p = saved;
        }
        if matches!(self.peek(), Some(Tok::Ident(_))) && matches!(self.t.get(self.p + 1), Some(Tok::Op("<-"))) {
            let name = match self.peek().cloned() {
                Some(Tok::Ident(n)) => n,
                _ => unreachable!(),
            };
            self.p += 2;
            let expr = self.range_or_expr()?;
            return Ok(ProgStmt::LocalDef(name, expr));
        }
        if matches!(self.peek(), Some(Tok::Ident(n)) if n == "col") {
            let save = self.p;
            if let Ok(Expr::Call(_, args)) = self.expr() {
                if self.eat("<-") {
                    let (name, indices) = column_target(&args)?;
                    return Ok(ProgStmt::LocalIndexDef(name, indices, self.range_or_expr()?));
                }
            }
            self.p = save;
        }
        if matches!(self.peek(), Some(Tok::Ident(_))) && matches!(self.t.get(self.p + 1), Some(Tok::Op("["))) {
            let save = self.p;
            let name = match self.peek().cloned() {
                Some(Tok::Ident(n)) => n,
                _ => unreachable!(),
            };
            self.p += 2;
            if let Ok(first_idx) = self.range_or_expr() {
                let mut indices = vec![first_idx];
                let ok_second = if self.eat(",") {
                    match self.range_or_expr() {
                        Ok(second_idx) => {
                            indices.push(second_idx);
                            true
                        }
                        Err(_) => false,
                    }
                } else {
                    true
                };
                if ok_second && self.eat("]") && self.eat("<-") {
                    let expr = self.range_or_expr()?;
                    return Ok(ProgStmt::LocalIndexDef(name, indices, expr));
                }
            }
            self.p = save;
        }
        if matches!(self.peek(), Some(Tok::Ident(n)) if n == "if") && matches!(self.t.get(self.p + 1), Some(Tok::Op("("))) {
            let save = self.p;
            self.p += 2;
            let cond = self.expr()?;
            if self.eat(",") {
                if let Ok(body) = self.prog_stmt() {
                    if self.eat(")") {
                        return Ok(ProgStmt::If(cond, Box::new(body)));
                    }
                }
            }
            self.p = save;
        }
        if matches!(self.peek(), Some(Tok::Ident(n)) if n == "otherwise") && matches!(self.t.get(self.p + 1), Some(Tok::Op("("))) {
            self.p += 2;
            let body = self.prog_stmt()?;
            self.expect(")")?;
            return Ok(ProgStmt::Otherwise(Box::new(body)));
        }
        if matches!(self.peek(), Some(Tok::Ident(n)) if n == "for") && matches!(self.t.get(self.p + 1), Some(Tok::Op("("))) {
            self.p += 2;
            let var = match self.peek().cloned() {
                Some(Tok::Ident(v)) => {
                    self.p += 1;
                    v
                }
                _ => return Err("for(...) expects a variable name as first argument".into()),
            };
            self.expect(",")?;
            let iter = self.range_or_expr()?;
            self.expect(",")?;
            let body = self.prog_stmt()?;
            self.expect(")")?;
            return Ok(ProgStmt::For(var, iter, Box::new(body)));
        }
        if matches!(self.peek(), Some(Tok::Ident(n)) if n == "while") && matches!(self.t.get(self.p + 1), Some(Tok::Op("("))) {
            self.p += 2;
            let cond = self.expr()?;
            self.expect(",")?;
            let body = self.prog_stmt()?;
            self.expect(")")?;
            return Ok(ProgStmt::While(cond, Box::new(body)));
        }
        if matches!(self.peek(), Some(Tok::Ident(n)) if n == "return") && matches!(self.t.get(self.p + 1), Some(Tok::Op("("))) {
            self.p += 2;
            let e = self.range_or_expr()?;
            self.expect(")")?;
            return Ok(ProgStmt::Return(e));
        }
        Ok(ProgStmt::Expr(self.range_or_expr()?))
    }
}

fn parse_all(t: Vec<Tok>) -> Result<Expr, String> {
    let mut p = Parser { t, p: 0 };
    let e = p.range_or_expr()?;
    if p.p != p.t.len() {
        return Err("unexpected text at the end".into());
    }
    Ok(e)
}

pub fn parse_expr(src: &str) -> Result<Expr, String> {
    parse_all(tokenize(src)?)
}

pub fn parse_stmt(src: &str) -> Result<Stmt, String> {
    let toks = tokenize(src)?;
    if toks.is_empty() {
        return Err("empty".into());
    }
    match split_tokens(&toks, &Tok::SymArrow).as_slice() {
        [left, right] => {
            let expr = symbolic_expr(left)?;
            let mut modifiers = Vec::new();
            if !right.is_empty() {
                for modifier in split_tokens(right, &Tok::Op(";")) {
                    let parts = split_tokens(modifier, &Tok::Op(","));
                    let [Tok::Ident(keyword)] = parts[0] else {
                        return Err("expected a symbolic keyword after the arrow or semicolon".into());
                    };
                    let args = parts[1..].iter().map(|arg| symbolic_expr(arg)).collect::<Result<_, _>>()?;
                    modifiers.push(SymMod { keyword: keyword.clone(), args });
                }
            }
            return Ok(Stmt::SymEval { expr, modifiers });
        }
        [_] => {}
        _ => return Err("use a single symbolic evaluation arrow".into()),
    }
    // Definition?
    if let Some(pos) = toks.iter().position(|t| *t == Tok::Op(":=")) {
        let lhs = &toks[..pos];
        let rhs = &toks[pos + 1..];
        let mut depth = 0i32;
        let mut eq_pos = None;
        for (idx, t) in rhs.iter().enumerate() {
            match t {
                Tok::Op("(") | Tok::Op("[") => depth += 1,
                Tok::Op(")") | Tok::Op("]") => depth -= 1,
                Tok::Op("=") if depth == 0 => {
                    eq_pos = Some(idx);
                    break;
                }
                _ => {}
            }
        }
        let (expr_toks, show, unit) = match eq_pos {
            Some(ep) => {
                let utoks = rhs[ep + 1..].to_vec();
                let u = if utoks.is_empty() { None } else { Some(parse_all(utoks)?) };
                (rhs[..ep].to_vec(), true, u)
            }
            None => (rhs.to_vec(), false, None),
        };
        let expr = parse_all(expr_toks)?;
        if matches!(lhs.first(), Some(Tok::Op("["))) {
            let target = parse_all(lhs.to_vec())?;
            let names = ode::unknown_names(&target)?;
            return Ok(Stmt::MultiDefine { names, expr, show, unit: unit.map(|u| crate::symbolic::format_expr(&u)) });
        }
        if matches!(lhs.first(), Some(Tok::Ident(n)) if n == "col") {
            if let Expr::Call(_, args) = parse_all(lhs.to_vec())? {
                let (name, indices) = column_target(&args)?;
                return Ok(Stmt::IndexDefine { name, indices, expr, show, unit });
            }
        }
        return match lhs {
            [Tok::Ident(n)] => Ok(Stmt::Define { name: n.clone(), expr, show, unit }),
            [Tok::Ident(n), Tok::Op("["), rest @ .., Tok::Op("]")] => {
                let mut ip = Parser { t: rest.to_vec(), p: 0 };
                let mut indices = vec![ip.expr()?];
                while ip.eat(",") {
                    indices.push(ip.expr()?);
                }
                if ip.p != ip.t.len() || indices.is_empty() || indices.len() > 2 {
                    return Err("bad indexed assignment target".into());
                }
                Ok(Stmt::IndexDefine { name: n.clone(), indices, expr, show, unit })
            }
            [Tok::Ident(n), Tok::Op("("), rest @ .., Tok::Op(")")] => {
                if show || unit.is_some() {
                    return Err("function definitions cannot be evaluated inline with =".into());
                }
                let mut params = vec![];
                for (i, t) in rest.iter().enumerate() {
                    match (i % 2, t) {
                        (0, Tok::Ident(p)) => params.push(p.clone()),
                        (1, Tok::Op(",")) => {}
                        _ => return Err("bad function parameters".into()),
                    }
                }
                Ok(Stmt::Func { name: n.clone(), params, expr })
            }
            _ => Err("left side of := must be a name or f(x)".into()),
        };
    }
    // Evaluation?
    if let Some(pos) = toks.iter().position(|t| *t == Tok::Op("=")) {
        let expr = parse_all(toks[..pos].to_vec())?;
        let rest = toks[pos + 1..].to_vec();
        let unit = if rest.is_empty() { None } else { Some(parse_all(rest)?) };
        return Ok(Stmt::Eval { expr, unit });
    }
    Ok(Stmt::Bare(parse_all(toks)?))
}

// ---------------------------------------------------------------- environment

#[derive(Clone)]
pub enum Binding {
    Val(Value),
    Func(Arc<UserFunc>),
}

pub struct UserFunc {
    pub params: Vec<String>,
    pub body: Expr,
    pub env: Arc<Env>,
    pub self_name: Option<String>,
}

impl UserFunc {
    pub fn new(params: Vec<String>, body: Expr, env: &Env) -> Self {
        Self { params, body, env: env.snapshot_for_closure(), self_name: None }
    }

    pub fn new_named(name: String, params: Vec<String>, body: Expr, env: &Env) -> Self {
        Self { params, body, env: env.snapshot_for_closure(), self_name: Some(name) }
    }
}

#[derive(Clone, Default)]
pub struct Env {
    pub vars: FxHashMap<String, Binding>,
    pub symbolic_defs: FxHashMap<String, Expr>,
    pub funcs: FxHashMap<String, Arc<UserFunc>>,
    pub solve_constraints: Option<Vec<Expr>>,
    pub base_dir: Option<PathBuf>,
    pub(crate) file_writes_disabled: bool,
    pub trace_log: Arc<std::sync::Mutex<Vec<(String, String)>>>,
    pub(crate) parent: Option<Arc<Env>>,
    pub(crate) call_frame: Option<(Arc<UserFunc>, Vec<Binding>)>,
}

impl Env {
    pub fn snapshot_for_closure(&self) -> Arc<Env> {
        Arc::new(Env {
            vars: self.vars.clone(),
            symbolic_defs: FxHashMap::default(),
            funcs: self.funcs.clone(),
            solve_constraints: self.solve_constraints.clone(),
            base_dir: self.base_dir.clone(),
            file_writes_disabled: self.file_writes_disabled,
            trace_log: self.trace_log.clone(),
            parent: self.parent.clone(),
            call_frame: self.call_frame.clone(),
        })
    }

    pub fn child_of(parent: Arc<Env>, trace_log: Arc<std::sync::Mutex<Vec<(String, String)>>>) -> Env {
        let file_writes_disabled = parent.file_writes_disabled;
        let solve_constraints = parent.solve_constraints.clone();
        Env {
            vars: FxHashMap::default(),
            symbolic_defs: FxHashMap::default(),
            funcs: FxHashMap::default(),
            solve_constraints,
            base_dir: None,
            file_writes_disabled,
            trace_log,
            parent: Some(parent),
            call_frame: None,
        }
    }

    pub(crate) fn effective_base_dir(&self) -> Option<&std::path::Path> {
        if let Some(b) = &self.base_dir {
            return Some(b.as_path());
        }
        self.parent.as_deref().and_then(|p| p.effective_base_dir())
    }

    pub fn get_var(&self, name: &str) -> Option<&Binding> {
        if !self.vars.is_empty() {
            if let Some(b) = self.vars.get(name) {
                return Some(b);
            }
        }
        if let Some((f, args)) = &self.call_frame {
            for (p, b) in f.params.iter().zip(args.iter()) {
                if p == name {
                    return Some(b);
                }
            }
        }
        self.parent.as_deref().and_then(|p| p.get_var(name))
    }

    pub fn has_func(&self, name: &str) -> bool {
        if !self.funcs.is_empty() && self.funcs.contains_key(name) {
            return true;
        }
        if let Some((f, args)) = &self.call_frame {
            if f.self_name.as_deref() == Some(name) {
                return true;
            }
            for (p, b) in f.params.iter().zip(args.iter()) {
                if p == name && matches!(b, Binding::Func(_)) {
                    return true;
                }
            }
        }
        self.parent.as_deref().is_some_and(|p| p.has_func(name))
    }

    pub fn get_func(&self, name: &str) -> Option<Arc<UserFunc>> {
        if !self.funcs.is_empty() {
            if let Some(f) = self.funcs.get(name) {
                return Some(f.clone());
            }
        }
        if let Some((f, args)) = &self.call_frame {
            for (p, b) in f.params.iter().zip(args.iter()) {
                if p == name {
                    if let Binding::Func(uf) = b {
                        return Some(uf.clone());
                    }
                    return None;
                }
            }
            if f.self_name.as_deref() == Some(name) {
                return Some(f.clone());
            }
        }
        if !self.vars.is_empty() {
            if let Some(Binding::Func(f)) = self.vars.get(name) {
                return Some(f.clone());
            }
        }
        self.parent.as_deref().and_then(|p| p.get_func(name))
    }

    pub fn standard() -> Env {
        let mut e = Env::default();
        e.vars.insert("π".into(), Binding::Val(Value::num(std::f64::consts::PI)));
        e.vars.insert("pi".into(), Binding::Val(Value::num(std::f64::consts::PI)));
        e.vars.insert("e".into(), Binding::Val(Value::num(std::f64::consts::E)));
        e.vars.insert("∞".into(), Binding::Val(Value::num(f64::INFINITY)));
        e.vars.insert("FRAME".into(), Binding::Val(Value::num(0.0)));
        e.vars.insert("ORIGIN".into(), Binding::Val(Value::num(0.0)));
        e.vars.insert("TOL".into(), Binding::Val(Value::num(0.001)));
        e.vars.insert("g".into(), Binding::Val(Value::Num(9.80665, d(1., 0., -2., 0., 0.))));
        for (n, f, dd) in unit_table() {
            e.vars.insert(n.into(), Binding::Val(Value::Num(f, dd)));
        }
        e
    }

    pub fn origin(&self) -> f64 {
        match self.get_var("ORIGIN") {
            Some(Binding::Val(v)) => v.scalar().unwrap_or(0.0),
            _ => 0.0,
        }
    }

    pub fn tol(&self) -> f64 {
        match self.get_var("TOL") {
            Some(Binding::Val(v)) => {
                let t = v.scalar().unwrap_or(0.001);
                if t.is_finite() && t > 0.0 { t } else { 0.001 }
            }
            _ => 0.001,
        }
    }
}

fn prog_stmt_contains_solve_call(s: &ProgStmt) -> bool {
    match s {
        ProgStmt::LocalDef(_, e) | ProgStmt::LocalDestructure(_, e) | ProgStmt::Return(e) | ProgStmt::Expr(e) => contains_solve_call(e),
        ProgStmt::LocalIndexDef(_, idxs, e) => idxs.iter().any(contains_solve_call) || contains_solve_call(e),
        ProgStmt::If(c, b) | ProgStmt::For(_, c, b) | ProgStmt::While(c, b) => {
            contains_solve_call(c) || prog_stmt_contains_solve_call(b)
        }
        ProgStmt::Otherwise(b) => prog_stmt_contains_solve_call(b),
        ProgStmt::Break | ProgStmt::Continue => false,
        ProgStmt::OnError(body, fallback) => prog_stmt_contains_solve_call(body) || prog_stmt_contains_solve_call(fallback),
    }
}

pub fn contains_solve_call(e: &Expr) -> bool {
    match e {
        Expr::Call(n, args) => {
            matches!(n.as_str(), "Find" | "Minerr" | "Maximize" | "Minimize" | "Odesolve" | "odesolve")
                || args.iter().any(contains_solve_call)
        }
        Expr::Neg(a) | Expr::Fact(a) | Expr::Paren(a) | Expr::Abs(a) => contains_solve_call(a),
        Expr::Bin(_, a, b) | Expr::ImplMul(a, b) | Expr::Pow(a, b) | Expr::Cmp(_, a, b) => {
            contains_solve_call(a) || contains_solve_call(b)
        }
        Expr::Index(a, idx) => contains_solve_call(a) || idx.iter().any(contains_solve_call),
        Expr::Matrix(rows) => rows.iter().any(|r| r.iter().any(contains_solve_call)),
        Expr::Range(a, s, b) => {
            contains_solve_call(a)
                || s.as_ref().is_some_and(|x| contains_solve_call(x))
                || contains_solve_call(b)
        }
        Expr::Program(stmts) => stmts.iter().any(prog_stmt_contains_solve_call),
        Expr::Num(_) | Expr::Imag(_) | Expr::Str(_) | Expr::Var(_) => false,
    }
}

// ---------------------------------------------------------------- arithmetic

fn elementwise(a: &Value, b: &Value, dims: Dims, f: impl Fn(f64, f64) -> f64) -> Result<Value, String> {
    if a.is_complex() || b.is_complex() {
        return Err("expected real numeric values".into());
    }
    match (a, b) {
        (Value::Num(x, _), Value::Num(y, _)) => Ok(Value::Num(f(*x, *y), dims)),
        (Value::Mat(m), Value::Num(y, _)) => {
            let mr = m.as_faer_real().unwrap();
            Ok(Value::Mat(Matrix::from_faer_real(faer::Mat::from_fn(m.rows, m.cols, |r, c| f(mr[(r, c)], *y)), dims, m.range)))
        }
        (Value::Num(x, _), Value::Mat(m)) => {
            let mr = m.as_faer_real().unwrap();
            Ok(Value::Mat(Matrix::from_faer_real(faer::Mat::from_fn(m.rows, m.cols, |r, c| f(*x, mr[(r, c)])), dims, m.range)))
        }
        (Value::Mat(m), Value::Mat(n)) => {
            if m.rows != n.rows || m.cols != n.cols {
                return Err(format!(
                    "sizes don't match ({}×{} and {}×{})",
                    m.rows, m.cols, n.rows, n.cols
                ));
            }
            let mr = m.as_faer_real().unwrap();
            let nr = n.as_faer_real().unwrap();
            Ok(Value::Mat(Matrix::from_faer_real(faer::Mat::from_fn(m.rows, m.cols, |r, c| f(mr[(r, c)], nr[(r, c)])), dims, m.range || n.range)))
        }
        _ => Err("expected numeric values".into()),
    }
}

fn map(a: &Value, dims: Dims, f: impl Fn(f64) -> f64) -> Result<Value, String> {
    match a {
        Value::Num(x, _) => Ok(Value::Num(f(*x), dims)),
        Value::Mat(m) if !m.is_complex() => {
            let mr = m.as_faer_real().unwrap();
            Ok(Value::Mat(Matrix::from_faer_real(faer::Mat::from_fn(m.rows, m.cols, |r, c| f(mr[(r, c)])), dims, m.range)))
        }
        _ => Err("expected real numeric values".into()),
    }
}

fn map_complex(value: &Value, dims: Dims, f: impl Fn(Complex) -> Complex) -> Result<Value, String> {
    match value {
        Value::Mat(m) => Ok(Value::Mat(Matrix::from_complex(m.rows, m.cols, m.complex_values().map(f), dims, m.range))),
        _ => Ok(Value::from_complex(f(value.as_complex()?), dims)),
    }
}

fn zip_complex(a: &Value, b: &Value, dims: Dims, f: impl Fn(Complex, Complex) -> Complex) -> Result<Value, String> {
    match (a, b) {
        (Value::Mat(m), Value::Mat(n)) => {
            if m.rows != n.rows || m.cols != n.cols {
                return Err(format!("sizes don't match ({}×{} and {}×{})", m.rows, m.cols, n.rows, n.cols));
            }
            let values = m.complex_values().zip(n.complex_values()).map(|(x, y)| f(x, y));
            Ok(Value::Mat(Matrix::from_complex(m.rows, m.cols, values, dims, m.range || n.range)))
        }
        (Value::Mat(_), _) => {
            let y = b.as_complex()?;
            map_complex(a, dims, |x| f(x, y))
        }
        (_, Value::Mat(_)) => {
            let x = a.as_complex()?;
            map_complex(b, dims, |y| f(x, y))
        }
        _ => Ok(Value::from_complex(f(a.as_complex()?, b.as_complex()?), dims)),
    }
}

fn add(a: &Value, b: &Value, sign: f64) -> Result<Value, String> {
    let (da, db) = (a.dims(), b.dims());
    if !dims_eq(&da, &db) {
        return Err(format!("units don't match: {} and {}", show_dims(&da), show_dims(&db)));
    }
    if a.is_complex() || b.is_complex() {
        zip_complex(a, b, da, |x, y| x + y.scale(sign))
    } else {
        elementwise(a, b, da, |x, y| x + sign * y)
    }
}

fn show_dims(d: &Dims) -> String {
    let p = unit_parts_for(d);
    if p.is_empty() { "no unit".into() } else { unit_parts_text(&p) }
}

fn mul(a: &Value, b: &Value) -> Result<Value, String> {
    let dims = dims_add(&a.dims(), &b.dims(), 1.0);
    if let (Value::Mat(m), Value::Mat(n)) = (a, b) {
        if !(m.range || n.range) {
            // Matrix product, or dot product for two same-length column vectors.
            if m.cols == 1 && n.cols == 1 && m.rows == n.rows {
                if m.is_complex() || n.is_complex() {
                    let sum = m.complex_values().zip(n.complex_values())
                        .fold(Complex::default(), |acc, (a, b)| acc + a * b);
                    return Ok(Value::from_complex(sum, dims));
                }
                let s = (0..m.rows).map(|r| m.get(r,0) * n.get(r,0)).sum();
                return Ok(Value::Num(s, dims));
            }
            if m.cols != n.rows {
                return Err(format!("can't multiply {}×{} by {}×{}", m.rows, m.cols, n.rows, n.cols));
            }
            let _parallelism = adaptive_faer(m.rows.max(n.rows), m.cols.max(n.cols));
            if m.is_complex() || n.is_complex() {
                return Ok(Value::Mat(Matrix::from_faer_complex(dense(m).as_ref().as_ref() * dense(n).as_ref().as_ref(), dims, false)));
            }
            let product = dense_real(m) * dense_real(n);
            return Ok(Value::Mat(Matrix::from_faer_real(product,dims,false)));
        }
    }
    if a.is_complex() || b.is_complex() {
        zip_complex(a, b, dims, |x, y| x * y)
    } else {
        elementwise(a, b, dims, |x, y| x * y)
    }
}

fn div(a: &Value, b: &Value) -> Result<Value, String> {
    let dims = dims_add(&a.dims(), &b.dims(), -1.0);
    if let Value::Mat(n) = b {
        if !n.range && n.rows == n.cols && n.rows > 1 {
            return mul(a, &Value::Mat(invert(n)?));
        }
    }
    if a.is_complex() || b.is_complex() {
        zip_complex(a, b, dims, |x, y| x / y)
    } else {
        elementwise(a, b, dims, |x, y| x / y)
    }
}




// High-level faer solvers read a process-wide setting. Hold this guard for
// the complete operation and restore the previous setting, including on unwind.
static FAER_PAR_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
struct FaerParallelism {
    previous: faer::Par,
    _lock: std::sync::MutexGuard<'static, ()>,
}
impl Drop for FaerParallelism {
    fn drop(&mut self) { faer::set_global_parallelism(self.previous); }
}
fn adaptive_faer(rows: usize, cols: usize) -> FaerParallelism {
    let lock = FAER_PAR_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let previous = faer::get_global_parallelism();
    faer::set_global_parallelism(if rows.max(cols) < 64 { faer::Par::Seq } else { faer::Par::rayon(0) });
    FaerParallelism { previous, _lock: lock }
}

fn dense_real(m: &Matrix) -> faer::MatRef<'_, f64> { m.as_faer_real().expect("real matrix") }
fn dense(m: &Matrix) -> std::borrow::Cow<'_, faer::Mat<num_complex::Complex64>> {
    match &m.storage {
        MatrixStorage::Complex(a) => std::borrow::Cow::Borrowed(a),
        MatrixStorage::Real(a) => {
            let mut out=faer::Mat::zeros(m.rows,m.cols);
            for r in 0..m.rows { for c in 0..m.cols { out[(r,c)]=num_complex::Complex64::new(a[(r,c)],0.0); } }
            std::borrow::Cow::Owned(out)
        }
    }
}
fn from_dense(a: faer::MatRef<'_, num_complex::Complex64>, dims: Dims) -> Matrix { Matrix::from_faer_complex(a.to_owned(),dims,false) }
fn real_data(a: faer::MatRef<'_, f64>) -> Vec<f64> {
    (0..a.nrows()).flat_map(|i| (0..a.ncols()).map(move |j| a[(i,j)])).collect()
}
fn dense_solve(a: &Matrix, b: &Matrix) -> Result<Matrix,String> {
    let _parallelism = adaptive_faer(a.rows, a.cols);
    let dims=dims_add(&b.dims,&a.dims,-1.0);
    if let (Some(a),Some(b))=(a.as_faer_real(),b.as_faer_real()) {
        let lu=a.partial_piv_lu();
        if (0..a.nrows()).any(|i| lu.U()[(i,i)].abs()<1e-300) { return Err("matrix is singular".into()); }
        return Ok(Matrix::from_faer_real(lu.solve(b),dims,false));
    }
    let lu=dense(a).partial_piv_lu();
    if (0..a.rows).any(|i| lu.U()[(i,i)].norm()<1e-300) { return Err("matrix is singular".into()); }
    Ok(Matrix::from_faer_complex(lu.solve(dense(b).as_ref().as_ref()),dims,false))
}

fn invert(m: &Matrix) -> Result<Matrix, String> {
    if m.rows != m.cols { return Err("only square matrices can be inverted".into()); }
    dense_solve(m, &Matrix::from_faer_real(faer::Mat::identity(m.rows,m.cols),NODIM,false))
}

fn det(m: &Matrix) -> Result<f64, String> {
    let _parallelism = adaptive_faer(m.rows, m.cols);
    if m.rows != m.cols { return Err("determinant needs a square matrix".into()); }
    Ok(dense_real(m).determinant())
}

fn transpose(m: &Matrix) -> Matrix {
    if m.is_complex() {
        let values = (0..m.cols).flat_map(|c| (0..m.rows).map(move |r| m.at(r * m.cols + c)));
        return Matrix::from_complex(m.cols, m.rows, values, m.dims, false);
    }
    let mut data = vec![0.0; m.len()];
    for i in 0..m.rows {
        for j in 0..m.cols {
            data[j * m.rows + i] = m.get(i, j);
        }
    }
    Matrix::real_with_range(m.cols, m.rows, data, m.dims, false)
}

fn pow(a: &Value, b: &Value) -> Result<Value, String> {
    if !is_dimless(&b.dims()) {
        return Err("an exponent must not have units".into());
    }
    if matches!(b, Value::Mat(m) if m.len() != 1) && is_dimless(&a.dims()) {
        return zip_complex(a, b, NODIM, Complex::pow);
    }
    let e = b.as_complex()?;
    if e.im != 0.0 && !is_dimless(&a.dims()) {
        return Err("a complex exponent requires a base without units".into());
    }
    if let Value::Mat(m) = a {
        if e.im == 0.0 && !m.range && m.rows == m.cols && m.rows > 1 {
            if e.re == -1.0 {
                return Ok(Value::Mat(invert(m)?));
            }
            if e.re.fract() == 0.0 {
                let mut result = Value::Mat(Matrix::real(m.rows, m.cols, identity_data(m.rows), NODIM));
                let mut base = if e.re < 0.0 { Value::Mat(invert(m)?) } else { a.clone() };
                let mut power = e.re.abs() as usize;
                while power > 0 {
                    if power % 2 == 1 {
                        result = mul(&result, &base)?;
                    }
                    power /= 2;
                    if power > 0 {
                        base = mul(&base, &base)?;
                    }
                }
                return Ok(result);
            }
        }
    }
    let dims = if e.im == 0.0 { dims_scale(&a.dims(), e.re) } else { NODIM };
    map_complex(a, dims, |x| x.pow(e))
}




fn determinant(m: &Matrix) -> Result<Value, String> {
    if m.rows != m.cols { return Err("determinant needs a square matrix".into()); }
    if !m.is_complex() { return Ok(Value::Num(det(m)?,dims_scale(&m.dims,m.rows as f64))); }
    let _parallelism = adaptive_faer(m.rows, m.cols);
    let z=dense(m).determinant();
    Ok(Value::from_complex(Complex::new(z.re,z.im),dims_scale(&m.dims,m.rows as f64)))
}

fn factorial(n: f64) -> f64 {
    if n < 0.0 || n.fract() != 0.0 || n > 170.0 {
        return f64::NAN;
    }
    (1..=n as u64).map(|k| k as f64).product()
}

fn range_value(a: f64, step: f64, b: f64, dims: Dims) -> Result<Value, String> {
    if step == 0.0 || (b - a) / step < 0.0 {
        return Err("range never reaches its end".into());
    }
    let n = ((b - a) / step + 1e-9).floor() as usize + 1;
    if n > 1_000_000 {
        return Err("range is too long".into());
    }
    let data: Vec<f64> = (0..n).map(|k| a + step * k as f64).collect();
    Ok(Value::Mat(Matrix::real_with_range(n, 1, data, dims, true)))
}

// ---------------------------------------------------------------- evaluation

thread_local! {
    static EVAL_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

struct EvalDepthGuard;

impl EvalDepthGuard {
    fn enter() -> Result<Self, String> {
        let d = EVAL_DEPTH.with(|c| c.get());
        if d >= 256 {
            return Err("maximum evaluation depth exceeded".into());
        }
        EVAL_DEPTH.with(|c| c.set(d + 1));
        Ok(EvalDepthGuard)
    }
}

impl Drop for EvalDepthGuard {
    fn drop(&mut self) {
        EVAL_DEPTH.with(|c| c.set(c.get().saturating_sub(1)));
    }
}

pub fn eval(e: &Expr, env: &Env) -> Result<Value, String> {
    let _guard = EvalDepthGuard::enter()?;
    match e {
        Expr::Num(v) => Ok(Value::num(*v)),
        Expr::Imag(v) => Ok(Value::Complex(0.0, *v, NODIM)),
        Expr::Str(s) => Ok(Value::Str(s.clone())),
        Expr::Var(n) => match env.get_var(n) {
            Some(Binding::Val(v)) => Ok(v.clone()),
            Some(Binding::Func(_)) => Err(format!("{n} is a function; call it like {n}(x)")),
            None => {
                let g = greek(n);
                if g != n.as_str() {
                    if let Some(Binding::Val(v)) = env.get_var(g) {
                        return Ok(v.clone());
                    }
                }
                if env.has_func(n) {
                    return Err(format!("{n} is a function; call it like {n}(x)"));
                }
                Err(format!("{n} is not defined"))
            }
        },
        Expr::Paren(x) => eval(x, env),
        Expr::Neg(x) => {
            let v = eval(x, env)?;
            if v.is_complex() { map_complex(&v, v.dims(), |z| -z) } else { map(&v, v.dims(), |a| -a) }
        }
        Expr::Bin(op, a, b) => {
            let (va, vb) = (eval(a, env)?, eval(b, env)?);
            match op {
                '+' => add(&va, &vb, 1.0),
                '-' => add(&va, &vb, -1.0),
                '*' => mul(&va, &vb),
                _ => div(&va, &vb),
            }
        }
        Expr::ImplMul(a, b) => mul(&eval(a, env)?, &eval(b, env)?),
        Expr::Pow(a, b) => {
            let va = eval(a, env)?;
            if let (Value::Mat(m), Expr::Var(t)) = (&va, b.as_ref()) {
                if t == "T" {
                    return Ok(Value::Mat(transpose(m)));
                }
            }
            pow(&va, &eval(b, env)?)
        }
        Expr::Cmp(o, a, b) => {
            if *o == "⊕" {
                let (a, b) = (eval(a, env)?, eval(b, env)?);
                return elementwise(&a, &b, NODIM, |x, y| f64::from(u8::from((x != 0.0) ^ (y != 0.0))));
            }
            if *o == "∧" || *o == "∨" {
                let is_and = *o == "∧";
                let va = eval(a, env)?;
                if let Value::Num(x, _) = va {
                    let ax = x != 0.0;
                    if is_and && !ax {
                        return Ok(Value::num(0.0));
                    }
                    if !is_and && ax {
                        return Ok(Value::num(1.0));
                    }
                    let vb = eval(b, env)?;
                    return map(&vb, NODIM, |y| {
                        let by = y != 0.0;
                        if if is_and { ax && by } else { ax || by } { 1.0 } else { 0.0 }
                    });
                }
                let vb = eval(b, env)?;
                return elementwise(&va, &vb, NODIM, move |x, y| {
                    let (ax, by) = (x != 0.0, y != 0.0);
                    if if is_and { ax && by } else { ax || by } { 1.0 } else { 0.0 }
                });
            }
            let (va, vb) = (eval(a, env)?, eval(b, env)?);
            if let (Value::Str(a), Value::Str(b)) = (&va, &vb) {
                return match *o {
                    "==" => Ok(Value::num(u8::from(a == b).into())),
                    "!=" => Ok(Value::num(u8::from(a != b).into())),
                    _ => Err("strings support only equality comparisons".into()),
                };
            }
            if !dims_eq(&va.dims(), &vb.dims()) {
                return Err(format!(
                    "units don't match in comparison: {} and {}",
                    show_dims(&va.dims()),
                    show_dims(&vb.dims())
                ));
            }
            let o = *o;
            if va.is_complex() || vb.is_complex() {
                if !matches!(o, "==" | "!=") {
                    return Err("complex numbers support only equality comparisons".into());
                }
                return zip_complex(&va, &vb, NODIM, |a, b| {
                    let equal = (a - b).abs() <= 1e-12 * a.abs().max(b.abs());
                    Complex::new(u8::from(equal == (o == "==")).into(), 0.0)
                });
            }
            elementwise(&va, &vb, NODIM, move |x, y| {
                let tol = 1e-12 * x.abs().max(y.abs());
                let r = match o {
                    "<" => x < y,
                    ">" => x > y,
                    "<=" => x <= y,
                    ">=" => x >= y,
                    "==" => (x - y).abs() <= tol,
                    _ => (x - y).abs() > tol,
                };
                if r { 1.0 } else { 0.0 }
            })
        }
        Expr::Fact(a) => {
            let v = eval(a, env)?;
            map(&v, NODIM, factorial)
        }
        Expr::Abs(a) => {
            let v = eval(a, env)?;
            match &v {
                Value::Mat(m) if !m.range && m.rows == m.cols && m.rows > 1 => {
                    determinant(m)
                }
                Value::Mat(m) if !m.range && (m.cols == 1 || m.rows == 1) => {
                    Ok(Value::Num(euclidean(m.complex_values().map(Complex::abs)), m.dims))
                }
                _ => map_complex(&v, v.dims(), |z| Complex::new(z.abs(), 0.0)),
            }
        }
        Expr::Matrix(rows) => {
            let values = rows.iter().flatten().map(|e| eval(e, env)).collect::<Result<Vec<_>,_>>()?;
            return Value::cells(rows.len(), rows.first().map_or(0, Vec::len), values);
        }

        Expr::Range(a, step, b) => {
            let va = eval(a, env)?;
            let vb = eval(b, env)?;
            if !dims_eq(&va.dims(), &vb.dims()) {
                return Err("range ends have different units".into());
            }
            let (x0, x1) = (va.scalar()?, vb.scalar()?);
            let st = match step {
                Some(s) => eval(s, env)?.scalar()? - x0,
                None => {
                    if x1 >= x0 { 1.0 } else { -1.0 }
                }
            };
            range_value(x0, st, x1, va.dims())
        }
        Expr::Index(base, idx) => {
            let string_value = match unwrap_var_name(base).and_then(|n|env.get_var(n)) {
                Some(Binding::Val(v @ Value::StrMat {..})) => Some(v.clone()),
                Some(_) => None,
                None => Some(eval(base, env)?),
            };
            if let Some(Value::StrMat { rows, cols, data }) = &string_value {
                if idx.is_empty() || idx.len()>2 { return Err("expected one or two indices".into()); }
                let check = |e: &Expr, limit: usize| -> Result<usize,String> {
                    let x=eval(e,env)?.plain_scalar("index")?.round()-env.origin();
                    if !x.is_finite() || x<0. || x>=limit as f64 { return Err("string matrix index out of bounds".into()); }
                    Ok(x as usize)
                };
                let k=if idx.len()==1 && (*rows==1 || *cols==1) { check(&idx[0],data.len())? } else { check(&idx[0],*rows)?*cols+if idx.len()==2 {check(&idx[1],*cols)?} else {0} };
                return Ok(data[k].clone());
            }
            let owned;
            let bound = unwrap_var_name(base).and_then(|name| env.get_var(name));
            let m = match bound {
                Some(Binding::Val(Value::Mat(m))) => m,
                _ => {
                    owned = match string_value { Some(v)=>v, None=>eval(base, env)? };
                    let Value::Mat(m) = &owned else { return Err("only vectors and matrices can be indexed".into()); };
                    m
                }
            };
            if idx.is_empty() || idx.len() > 2 { return Err("only 1D and 2D indexing is supported".into()); }
            let origin = env.origin().round() as i64;
            let row = eval(&idx[0], env)?;
            let col = idx.get(1).map(|e| eval(e, env)).transpose()?;
            if !is_dimless(&row.dims()) || col.as_ref().is_some_and(|v| !is_dimless(&v.dims())) {
                return Err("an index must not have units".into());
            }
            let rows = row.real_vec()?;
            let cols = col.as_ref().map(Value::real_vec).transpose()?.unwrap_or_else(|| vec![origin as f64]);
            let flat = col.is_none() && (m.rows == 1 || m.cols == 1);
            let checked = |raw: f64, limit: usize| -> Result<usize, String> {
                if !raw.is_finite() { return Err("an index must be finite".into()); }
                let offset = raw.round() - origin as f64;
                if offset < 0.0 { return Err(format!("index {raw} is below ORIGIN ({origin})")); }
                if offset >= limit as f64 { return Err(format!("index {raw} is outside the matrix or vector")); }
                Ok(offset as usize)
            };
            if rows.len().saturating_mul(cols.len()) > 250_000 {
                return Err("indexed result exceeds maximum size (250,000 elements)".into());
            }
            let mut out = Vec::new();
            for &r in &rows {
                for &c in &cols {
                    let offset = if flat { checked(r, m.len())? } else {
                        checked(r, m.rows)? * m.cols + checked(c, m.cols)?
                    };
                    out.push(m.at(offset));
                }
            }
            Ok(match (&row, &col) {
                (_, Some(Value::Mat(_))) => Value::Mat(Matrix::from_complex(rows.len(), cols.len(), out, m.dims, false)),
                (Value::Mat(rm), _) => Value::Mat(Matrix::from_complex(rm.rows, rm.cols, out, m.dims, rm.range)),
                _ => Value::from_complex(out[0], m.dims),
            })
        }

        Expr::Call(name, args) => call(name, args, env),
        Expr::Program(stmts) => eval_program(stmts, env),
    }
}

enum ProgFlow {
    Break,
    Continue,
    Next(Option<Value>),
    Return(Value),
}

fn checked_program_value(flow: ProgFlow) -> Result<ProgFlow, String> {
    let finite = match &flow {
        ProgFlow::Return(value) | ProgFlow::Next(Some(value)) => match value {
            Value::Num(value, _) => value.is_finite(),
            Value::Complex(re, im, _) => re.is_finite() && im.is_finite(),
            Value::Mat(matrix) => matrix.complex_values().all(|z| z.re.is_finite() && z.im.is_finite()),
            Value::Str(_) | Value::StrMat { .. } => true,
        },
        _ => true,
    };
    if finite { Ok(flow) } else { Err("program produced a nonfinite value".into()) }
}

fn prog_stmt_mutates_env(stmt: &ProgStmt) -> bool {
    match stmt {
        ProgStmt::LocalDef(..) | ProgStmt::LocalDestructure(..) | ProgStmt::LocalIndexDef(..) | ProgStmt::For(..) => true,
        ProgStmt::If(_, body) | ProgStmt::Otherwise(body) | ProgStmt::While(_, body) => prog_stmt_mutates_env(body),
        ProgStmt::Expr(Expr::Program(inner)) => prog_mutates_env(inner),
        ProgStmt::Break | ProgStmt::Continue => false,
        ProgStmt::OnError(body, fallback) => prog_stmt_mutates_env(body) || prog_stmt_mutates_env(fallback),
        ProgStmt::Return(_) | ProgStmt::Expr(_) => false,
    }
}

fn prog_mutates_env(stmts: &[ProgStmt]) -> bool {
    stmts.iter().any(prog_stmt_mutates_env)
}

fn eval_program(stmts: &[ProgStmt], env: &Env) -> Result<Value, String> {
    let flow = if prog_mutates_env(stmts) {
        let mut local_env = env.clone();
        exec_prog_block(stmts, &mut local_env)?
    } else {
        exec_prog_block_ro(stmts, env)?
    };
    match flow {
        ProgFlow::Return(v) => Ok(v),
        ProgFlow::Next(Some(v)) => Ok(v),
        ProgFlow::Next(None) => Err("program produced no value".into()),
        ProgFlow::Break => Err("break must be used inside a loop".into()),
        ProgFlow::Continue => Err("continue must be used inside a loop".into()),
    }
}

fn exec_prog_block_ro(stmts: &[ProgStmt], env: &Env) -> Result<ProgFlow, String> {
    let mut last_val: Option<Value> = None;
    let mut last_if_taken = false;
    for stmt in stmts {
        match stmt {
            ProgStmt::If(cond, body) => {
                if eval(cond, env)?.scalar()? != 0.0 {
                    last_if_taken = true;
                    match exec_prog_stmt_ro(body, env)? {
                        flow @ (ProgFlow::Return(_) | ProgFlow::Break | ProgFlow::Continue) => return Ok(flow),
                        ProgFlow::Next(Some(v)) => last_val = Some(v),
                        ProgFlow::Next(None) => {}
                    }
                } else {
                    last_if_taken = false;
                }
            }
            ProgStmt::Otherwise(body) => {
                if !last_if_taken {
                    match exec_prog_stmt_ro(body, env)? {
                        flow @ (ProgFlow::Return(_) | ProgFlow::Break | ProgFlow::Continue) => return Ok(flow),
                        ProgFlow::Next(Some(v)) => last_val = Some(v),
                        ProgFlow::Next(None) => {}
                    }
                }
                last_if_taken = false;
            }
            _ => {
                last_if_taken = false;
                match exec_prog_stmt_ro(stmt, env)? {
                    flow @ (ProgFlow::Return(_) | ProgFlow::Break | ProgFlow::Continue) => return Ok(flow),
                    ProgFlow::Next(Some(v)) => last_val = Some(v),
                    ProgFlow::Next(None) => {}
                }
            }
        }
    }
    Ok(ProgFlow::Next(last_val))
}

fn exec_prog_stmt_ro(stmt: &ProgStmt, env: &Env) -> Result<ProgFlow, String> {
    const MAX_LOOP_STEPS: usize = 100_000;
    match stmt {
        ProgStmt::Break => Ok(ProgFlow::Break),
        ProgStmt::Continue => Ok(ProgFlow::Continue),
        ProgStmt::OnError(body, fallback) => {
            exec_prog_stmt_ro(body, env).and_then(checked_program_value)
                .or_else(|_| exec_prog_stmt_ro(fallback, env))
        }
        ProgStmt::If(cond, body) => {
            if eval(cond, env)?.scalar()? != 0.0 {
                exec_prog_stmt_ro(body, env)
            } else {
                Ok(ProgFlow::Next(None))
            }
        }
        ProgStmt::Otherwise(_) => Ok(ProgFlow::Next(None)),
        ProgStmt::While(cond, body) => {
            let mut steps = 0usize;
            let mut last_val = None;
            while eval(cond, env)?.scalar()? != 0.0 {
                steps += 1;
                if steps > MAX_LOOP_STEPS {
                    return Err("program loop limit exceeded".into());
                }
                match exec_prog_stmt_ro(body, env)? {
                    ProgFlow::Break => break,
                    ProgFlow::Continue => continue,
                    ProgFlow::Return(v) => return Ok(ProgFlow::Return(v)),
                    ProgFlow::Next(Some(v)) => last_val = Some(v),
                    ProgFlow::Next(None) => {}
                }
            }
            Ok(ProgFlow::Next(last_val))
        }
        ProgStmt::Return(expr) => Ok(ProgFlow::Return(eval(expr, env)?)),
        ProgStmt::Expr(Expr::Program(inner)) => exec_prog_block_ro(inner, env),
        ProgStmt::Expr(expr) => Ok(ProgFlow::Next(Some(eval(expr, env)?))),
        ProgStmt::LocalDef(..) | ProgStmt::LocalDestructure(..) | ProgStmt::LocalIndexDef(..) | ProgStmt::For(..) => unreachable!(),
    }
}

fn exec_prog_block(stmts: &[ProgStmt], local_env: &mut Env) -> Result<ProgFlow, String> {
    let mut last_val: Option<Value> = None;
    let mut last_if_taken = false;
    for stmt in stmts {
        match stmt {
            ProgStmt::If(cond, body) => {
                if eval(cond, local_env)?.scalar()? != 0.0 {
                    last_if_taken = true;
                    match exec_prog_stmt(body, local_env)? {
                        flow @ (ProgFlow::Return(_) | ProgFlow::Break | ProgFlow::Continue) => return Ok(flow),
                        ProgFlow::Next(Some(v)) => last_val = Some(v),
                        ProgFlow::Next(None) => {}
                    }
                } else {
                    last_if_taken = false;
                }
            }
            ProgStmt::Otherwise(body) => {
                if !last_if_taken {
                    match exec_prog_stmt(body, local_env)? {
                        flow @ (ProgFlow::Return(_) | ProgFlow::Break | ProgFlow::Continue) => return Ok(flow),
                        ProgFlow::Next(Some(v)) => last_val = Some(v),
                        ProgFlow::Next(None) => {}
                    }
                }
                last_if_taken = false;
            }
            _ => {
                last_if_taken = false;
                match exec_prog_stmt(stmt, local_env)? {
                    flow @ (ProgFlow::Return(_) | ProgFlow::Break | ProgFlow::Continue) => return Ok(flow),
                    ProgFlow::Next(Some(v)) => last_val = Some(v),
                    ProgFlow::Next(None) => {}
                }
            }
        }
    }
    Ok(ProgFlow::Next(last_val))
}

/// Assign to a 1D vector or 2D matrix variable (creating or growing it as needed).
// A column target shares the indexed-assignment statement and execution path.
fn column_target(args: &[Expr]) -> Result<(String, Vec<Expr>), String> {
    match args {
        [Expr::Var(name), index] => Ok((name.clone(), vec![Expr::Call("__column_target".into(), vec![index.clone()])])),
        _ => Err("column assignment expects col(variable, index)".into()),
    }
}

pub fn assign_index(name: &str, indices: &[Expr], expr: &Expr, env: &mut Env) -> Result<Value, String> {
    assign_index_impl(name, indices, expr, env, true)
}

fn assign_index_impl(name: &str, indices: &[Expr], expr: &Expr, env: &mut Env, return_matrix: bool) -> Result<Value,String> {
    // Bind each distinct range variable once, even when it occurs in both indices.
    fn ranges(e: &Expr, env: &Env, out: &mut Vec<(String, Value)>) {
        match e {
            Expr::Var(n) => {
                if let Some(Binding::Val(Value::Mat(m))) = env.get_var(n) {
                    if m.range && !out.iter().any(|(name, _)| name == n) {
                        out.push((n.clone(), Value::Mat(m.clone())));
                    }
                }
            }
            Expr::Neg(a) | Expr::Fact(a) | Expr::Paren(a) | Expr::Abs(a) => ranges(a, env, out),
            Expr::Bin(_, a, b) | Expr::ImplMul(a, b) | Expr::Pow(a, b) | Expr::Cmp(_, a, b) => {
                ranges(a, env, out); ranges(b, env, out);
            }
            Expr::Call(_, args) => { for a in args { ranges(a, env, out); } }
            Expr::Index(a, args) => { ranges(a, env, out); for a in args { ranges(a, env, out); } }
            Expr::Matrix(rows) => { for a in rows.iter().flatten() { ranges(a, env, out); } }
            Expr::Range(a, b, c) => { ranges(a, env, out); if let Some(b) = b { ranges(b, env, out); } ranges(c, env, out); }
            _ => {}
        }
    }
    let mut bindings = Vec::new();
    for index in indices { ranges(index, env, &mut bindings); }
    if !bindings.is_empty() {
        fn step(name: &str, indices: &[Expr], expr: &Expr, env: &mut Env,
                bindings: &[(String, Value)]) -> Result<Value, String> {
            let Some(((var, value), rest)) = bindings.split_first() else {
                return assign_index(name, indices, expr, env);
            };
            let mut last = None;
            for x in value.real_vec()? {
                env.vars.insert(var.clone(), Binding::Val(Value::Num(x, value.dims())));
                last = Some(step(name, indices, expr, env, rest)?);
            }
            last.ok_or_else(|| "assignment requires a nonempty index".into())
        }
        // Transactional: neither range bindings nor partial writes escape on failure.
        let mut local = env.clone();
        let result = step(name, indices, expr, &mut local, &bindings)?;
        if let Some(value) = local.vars.get(name) { env.vars.insert(name.to_owned(), value.clone()); }
        return Ok(result);
    }

    if let [Expr::Call(tag, args)] = indices {
        if tag == "__column_target" {
            let raw = eval(&args[0], env)?.plain_scalar("column index")? - env.origin();
            if !raw.is_finite() || raw < 0.0 || raw.fract() != 0.0 || raw >= 250_000.0 {
                return Err("column index out of range".into());
            }
            let value = eval(expr, env)?;
            let Value::Mat(v) = &value else { return Err("column assignment requires a vector".into()); };
            if v.cols != 1 || v.rows == 0 { return Err("column assignment requires a column vector".into()); }
            let mut m = match env.get_var(name) {
                Some(Binding::Val(Value::Mat(m))) => m.clone(),
                None | Some(Binding::Val(Value::Num(..))) => Matrix::real(0, 0, vec![], v.dims),
                _ => return Err("column assignment requires a matrix variable".into()),
            };
            if !m.is_empty() && !dims_eq(&m.dims, &v.dims) { return Err("matrix elements must have matching units".into()); }
            let (rows, cols) = (m.rows.max(v.rows), m.cols.max(raw as usize + 1));
            if rows.saturating_mul(cols) > 250_000 { return Err("matrix exceeds maximum size (250,000 elements)".into()); }
            m.dims = v.dims;
            m.resize_grow(rows, cols);
            for r in 0..v.rows { m.set_rc(r, raw as usize, v.at(r)); }
            env.vars.insert(name.to_owned(), Binding::Val(Value::Mat(m)));
            return Ok(value);
        }
    }

    if indices.is_empty() || indices.len() > 2 {
        return Err("only 1D and 2D indexing is supported".into());
    }
    let origin = env.origin().round() as i64;
    let iv0 = eval(&indices[0], env)?;
    if !is_dimless(&iv0.dims()) {
        return Err("an index must not have units".into());
    }
    let idx0_vals = iv0.real_vec()?;
    let var0 = match &indices[0] {
        Expr::Var(n) => Some(n.clone()),
        _ => None,
    };

    let (idx1_vals, var1) = if indices.len() == 2 {
        let iv1 = eval(&indices[1], env)?;
        if !is_dimless(&iv1.dims()) {
            return Err("an index must not have units".into());
        }
        let v1 = match &indices[1] {
            Expr::Var(n) => Some(n.clone()),
            _ => None,
        };
        (Some(iv1.real_vec()?), v1)
    } else {
        (None, None)
    };
    if idx0_vals.is_empty() || idx1_vals.as_ref().is_some_and(Vec::is_empty) {
        return Err("assignment requires a nonempty index".into());
    }

    fn set_elem(mat: &mut Matrix, r: usize, c: usize, val: Complex, dims: Dims) -> Result<(), String> {
        if mat.is_empty() {
            mat.dims = dims;
        } else if !dims_eq(&mat.dims, &dims) {
            return Err("matrix elements must have matching units".into());
        }
        let new_rows = mat.rows.max(r + 1);
        let new_cols = mat.cols.max(c + 1);
        if new_rows.saturating_mul(new_cols) > 250_000 {
            return Err("matrix exceeds maximum size (250,000 elements)".into());
        }
        mat.resize_grow(new_rows, new_cols);
        mat.set_rc(r, c, val);
        Ok(())
    }

    let range_bound = var0.is_some() || var1.is_some();
    if range_bound && idx0_vals.len() > 1 || idx1_vals.as_ref().is_some_and(|v| v.len() > 1) {
        let mut mat = match env.get_var(name) {
            Some(Binding::Val(Value::Mat(m))) => m.clone(),
            _ => Matrix::real_with_range(0, 0, vec![], NODIM, false),
        };
        let mut local = env.clone();
        for raw0 in idx0_vals {
            let i0_raw = raw0.round() as i64;
            let i0 = i0_raw - origin;
            if i0 < 0 {
                return Err(format!("index {i0_raw} is below ORIGIN ({origin})"));
            }
            if let Some(vn) = &var0 {
                local.vars.insert(vn.clone(), Binding::Val(Value::num(raw0)));
            }
            if let Some(vals1) = &idx1_vals {
                for &raw1 in vals1 {
                    let i1_raw = raw1.round() as i64;
                    let i1 = i1_raw - origin;
                    if i1 < 0 {
                        return Err(format!("index {i1_raw} is below ORIGIN ({origin})"));
                    }
                    if let Some(vn1) = &var1 {
                        local.vars.insert(vn1.clone(), Binding::Val(Value::num(raw1)));
                    }
                    let v = eval(expr, &local)?;
                    let s = v.as_complex()?;
                    set_elem(&mut mat, i0 as usize, i1 as usize, s, v.dims())?;
                }
            } else {
                let v = eval(expr, &local)?;
                let s = v.as_complex()?;
                if mat.rows == 1 && mat.cols > 1 {
                    set_elem(&mut mat, 0, i0 as usize, s, v.dims())?;
                } else {
                    set_elem(&mut mat, i0 as usize, 0, s, v.dims())?;
                }
            }
        }
        mat.normalize();
        let out = Value::Mat(mat);
        env.vars.insert(name.to_string(), Binding::Val(out.clone()));
        Ok(out)
    } else {
        // Scalar index fast path (mutates local matrix in-place without cloning inside tight `for` loops).
        let i0_raw = idx0_vals[0].round() as i64;
        let i0 = i0_raw - origin;
        if i0 < 0 {
            return Err(format!("index {i0_raw} is below ORIGIN ({origin})"));
        }
        let c_idx = if let Some(vals1) = &idx1_vals {
            let i1_raw = vals1[0].round() as i64;
            let i1 = i1_raw - origin;
            if i1 < 0 {
                return Err(format!("index {i1_raw} is below ORIGIN ({origin})"));
            }
            Some(i1 as usize)
        } else {
            None
        };
        let v = eval(expr, env)?;
        if matches!(v, Value::Mat(_) | Value::Str(_) | Value::StrMat {..}) || matches!(env.get_var(name), Some(Binding::Val(Value::StrMat {..}))) {
            let (old_rows,old_cols,old_data)=match env.get_var(name) {
                Some(Binding::Val(Value::StrMat {rows,cols,data})) => (*rows,*cols,data.clone()),
                Some(Binding::Val(Value::Mat(m))) => (m.rows,m.cols,m.complex_values().map(|z|Value::from_complex(z,m.dims)).collect()),
                None => (0,1,Vec::new()),
                _ => return Err("indexed assignment requires a matrix".into())
            };
            let (r,c)=if c_idx.is_none() && old_rows==1 && old_cols>1 {(0,i0 as usize)} else {(i0 as usize,c_idx.unwrap_or(0))};
            let (rows,cols)=(old_rows.max(r+1),old_cols.max(c+1));
            if rows.saturating_mul(cols)>250_000 {return Err("matrix exceeds maximum size (250,000 elements)".into());}
            let mut data=vec![Value::num(0.);rows*cols];
            for i in 0..old_rows {for j in 0..old_cols {data[i*cols+j]=old_data[i*old_cols+j].clone();}}
            data[r*cols+c]=v.clone();
            env.vars.insert(name.to_owned(),Binding::Val(Value::StrMat {rows,cols,data}));
            return Ok(v);
        }
        let s = v.as_complex()?;
        let v_dims = v.dims();
        if let Some(Binding::Val(Value::Mat(mat))) = env.vars.get_mut(name) {
            if let Some(ci) = c_idx {
                set_elem(mat, i0 as usize, ci, s, v_dims)?;
            } else if mat.rows == 1 && mat.cols > 1 {
                set_elem(mat, 0, i0 as usize, s, v_dims)?;
            } else {
                set_elem(mat, i0 as usize, 0, s, v_dims)?;
            }
            mat.normalize();
            return Ok(if return_matrix { Value::Mat(mat.clone()) } else { v });
        }
        let mut mat = match env.get_var(name) {
            Some(Binding::Val(Value::Mat(m))) => m.clone(),
            _ => Matrix::real_with_range(0, 0, vec![], NODIM, false),
        };
        if let Some(ci) = c_idx {
            set_elem(&mut mat, i0 as usize, ci, s, v_dims)?;
        } else if mat.rows == 1 && mat.cols > 1 {
            set_elem(&mut mat, 0, i0 as usize, s, v_dims)?;
        } else {
            set_elem(&mut mat, i0 as usize, 0, s, v_dims)?;
        }
        mat.normalize();
        let out = Value::Mat(mat);
        env.vars.insert(name.to_string(), Binding::Val(out.clone()));
        Ok(out)
    }
}

fn exec_prog_stmt(stmt: &ProgStmt, local_env: &mut Env) -> Result<ProgFlow, String> {
    const MAX_LOOP_STEPS: usize = 100_000;
    match stmt {
        ProgStmt::Break => Ok(ProgFlow::Break),
        ProgStmt::Continue => Ok(ProgFlow::Continue),
        ProgStmt::OnError(body, fallback) => {
            exec_prog_stmt(body, local_env).and_then(checked_program_value)
                .or_else(|_| exec_prog_stmt(fallback, local_env))
        }
        ProgStmt::LocalDestructure(names, expr) => {
            let v = eval(expr, local_env)?;
            let Value::Mat(m) = &v else { return Err("destructuring requires a vector".into()); };
            if (m.rows != 1 && m.cols != 1) || m.len() != names.len() {
                return Err("destructuring vector length must match the names".into());
            }
            for (i, name) in names.iter().enumerate() {
                local_env.vars.insert(name.clone(), Binding::Val(Value::from_complex(m.at(i), m.dims)));
            }
            Ok(ProgFlow::Next(Some(v)))
        }
        ProgStmt::LocalDef(name, expr) => {
            let v = eval(expr, local_env)?;
            local_env.vars.insert(name.clone(), Binding::Val(v.clone()));
            Ok(ProgFlow::Next(Some(v)))
        }
        ProgStmt::LocalIndexDef(name, indices, expr) => {
            let v = assign_index_impl(name, indices, expr, local_env, false)?;
            Ok(ProgFlow::Next(Some(v)))
        }
        ProgStmt::If(cond, body) => {
            if eval(cond, local_env)?.scalar()? != 0.0 {
                exec_prog_stmt(body, local_env)
            } else {
                Ok(ProgFlow::Next(None))
            }
        }
        ProgStmt::Otherwise(_) => Ok(ProgFlow::Next(None)),
        ProgStmt::For(var, iter_expr, body) => {
            let iv = eval(iter_expr, local_env)?;
            let dims = iv.dims();
            let vals = iv.real_vec()?;
            let mut last_val = None;
            for (step, x) in vals.into_iter().enumerate() {
                if step >= MAX_LOOP_STEPS {
                    return Err("program loop limit exceeded".into());
                }
                local_env.vars.insert(var.clone(), Binding::Val(Value::Num(x, dims)));
                match exec_prog_stmt(body, local_env)? {
                    ProgFlow::Break => break,
                    ProgFlow::Continue => continue,
                    ProgFlow::Return(v) => return Ok(ProgFlow::Return(v)),
                    ProgFlow::Next(Some(v)) => last_val = Some(v),
                    ProgFlow::Next(None) => {}
                }
            }
            Ok(ProgFlow::Next(last_val))
        }
        ProgStmt::While(cond, body) => {
            let mut steps = 0usize;
            let mut last_val = None;
            while eval(cond, local_env)?.scalar()? != 0.0 {
                steps += 1;
                if steps > MAX_LOOP_STEPS {
                    return Err("program loop limit exceeded".into());
                }
                match exec_prog_stmt(body, local_env)? {
                    ProgFlow::Break => break,
                    ProgFlow::Continue => continue,
                    ProgFlow::Return(v) => return Ok(ProgFlow::Return(v)),
                    ProgFlow::Next(Some(v)) => last_val = Some(v),
                    ProgFlow::Next(None) => {}
                }
            }
            Ok(ProgFlow::Next(last_val))
        }
        ProgStmt::Return(expr) => Ok(ProgFlow::Return(eval(expr, local_env)?)),
        ProgStmt::Expr(Expr::Program(inner)) => exec_prog_block(inner, local_env),
        ProgStmt::Expr(expr) => Ok(ProgFlow::Next(Some(eval(expr, local_env)?))),
    }
}

fn bound_var(e: &Expr) -> Result<String, String> {
    match e {
        Expr::Var(n) => Ok(n.clone()),
        _ => Err("expected a variable name".into()),
    }
}

fn with_var(env: &Env, name: &str, v: Value) -> Env {
    let mut e = env.clone();
    e.vars.insert(name.to_string(), Binding::Val(v));
    e
}

/// Calls that bind a variable: sums, products, integrals, derivatives, roots and `if`.
fn special(name: &str, args: &[Expr], env: &Env) -> Option<Result<Value, String>> {
    let r = match name {
        "lct" => (|| {
            if args.len()!=3 {return Err("lct expects data,level,bell function".into());}
            let y=eval(&args[0],env)?;let level=eval(&args[1],env)?;
            let f=unwrap_var_name(&args[2]).ok_or("expected bell function name")?;
            wavelets::local_cosine(&y,&level,&|x| {
                if f=="trig" && env.get_func(f).is_none() {Ok((std::f64::consts::PI*(1.+x)/4.).sin())}
                else {sample_user_function(f,&[Value::num(x)],env)?.plain_scalar("bell")}
            })
        })(),
        "trig" => (|| {
            if args.len()!=1 {return Err("trig expects one argument".into());}
            map(&eval(&args[0],env)?,NODIM,|x|if x<=-1. {0.}else if x>=1. {1.}else{(std::f64::consts::PI*(1.+x)/4.).sin()})
        })(),
        "genfit" => (|| {
            if args.len()!=4 {return Err("genfit expects x,y,guess,function".into());}
            let x=eval(&args[0],env)?.real_vec()?;
            let y=eval(&args[1],env)?.real_vec()?;
            let g=eval(&args[2],env)?.real_vec()?;
            paired_samples(&x,&y,g.len(),"genfit")?;
            if g.is_empty() {return Err("genfit requires a nonempty guess".into());}
            let f=unwrap_var_name(&args[3]).ok_or("expected fit function name")?;
            let uf=env.get_func(f).ok_or("undefined fit function")?;
            let residual=|p:&[f64]| -> Result<Vec<f64>,String> {
                x.iter().zip(&y).map(|(&x,&y)| {
                    let arguments=if uf.params.len()==2 {
                        vec![Value::num(x),Value::Mat(Matrix::real(p.len(),1,p.to_vec(),NODIM))]
                    } else {std::iter::once(Value::num(x)).chain(p.iter().map(|&v|Value::num(v))).collect()};
                    let v=sample_user_function(f,&arguments,env)?.real_vec()?;
                    let prediction=*v.first().ok_or("empty fit function result")?;
                    if !prediction.is_finite() {return Err("nonfinite fit function".into());}
                    Ok(prediction-y)
                }).collect()
            };
            let (p,_,_,ok)=levenberg_marquardt(g,1000,residual)?;
            if !ok {return Err("genfit did not converge".into());}
            Ok(Value::Mat(Matrix::real(p.len(),1,p,NODIM)))
        })(),
        "best_basis" => (|| {
            if args.len()!=2 {return Err("best_basis expects packet table,cost function".into());}
            let w=eval(&args[0],env)?;
            let f=unwrap_var_name(&args[1]).ok_or("expected cost function name")?;
            wavelets::best_basis(&w, &|x| {
                if env.get_func(f).is_some() {sample_user_function(f,&[Value::num(x)],env)?.plain_scalar("cost")}
                else {match f {"entropy" => Ok(if x==0. {0.}else{-x*x*(x*x).ln()}),"abs"=>Ok(x.abs()),_=>Err(format!("unknown cost function {f}"))}}
            })
        })(),
        "funmap" => (|| {
            if args.len()!=2 { return Err("funmap expects M,f".into()); }
            let Value::Mat(m)=eval(&args[0],env)? else {return Err("funmap expects matrix".into());};
            let name=unwrap_var_name(&args[1]).ok_or("funmap expects function name")?;
            let f=env.get_func(name).ok_or("undefined mapping function")?;
            if f.params.len()!=1 {return Err("funmap function must take one argument".into());}
            let values=m.complex_values().map(|z| sample_user_function(name,&[Value::Complex(z.re,z.im,m.dims)],env)).collect::<Result<Vec<_>,_>>()?;
            Value::cells(m.rows,m.cols,values)
        })(),
        "funconv" => (|| {
            if args.len() != 2 { return Err("funconv expects M,f".into()); }
            let Value::Mat(m) = eval(&args[0],env)? else { return Err("funconv expects matrix".into()); };
            let fname = unwrap_var_name(&args[1]).ok_or("funconv expects function name")?;
            let f = env.get_func(fname).ok_or("undefined convolution function")?;
            if !(1..=2).contains(&f.params.len()) { return Err("kernel must take r or i,j".into()); }
            let mut kernel = Vec::new();
            for i in 0..m.rows { for j in 0..m.cols {
                let norm = ((m.rows/2) as f64).hypot((m.cols/2) as f64).max(1.);
                let y = i.min(m.rows-i) as f64 / norm;
                let x = j.min(m.cols-j) as f64 / norm;
                let values = if f.params.len()==1 { vec![Value::num(x.hypot(y))] } else { vec![Value::num(y),Value::num(x)] };
                kernel.push(sample_user_function(fname,&values,env)?.plain_scalar("kernel")?);
            }}
            improc::call("matconv", &[Value::Mat(m.clone()),Value::Mat(Matrix::real(m.rows,m.cols,kernel,NODIM))]).unwrap()
        })(),
        "sum" | "prod" | "Σ" | "Π" if args.len() == 4 || (args.len() == 2 && matches!(args[1], Expr::Var(_))) => {
            (|| {
                let var = bound_var(&args[1])?;
                let values: Vec<f64> = if args.len() == 4 {
                    let a = eval(&args[2], env)?.plain_scalar("a limit")?.round() as i64;
                    let b = eval(&args[3], env)?.plain_scalar("a limit")?.round() as i64;
                    if b - a > 10_000_000 {
                        return Err("too many terms".into());
                    }
                    (a..=b).map(|k| k as f64).collect()
                } else {
                    eval(&Expr::Var(var.clone()), env)?.real_vec()?
                };
                let is_sum = name == "sum" || name == "Σ";
                let mut local = Env::child_of(Arc::new(env.clone()), env.trace_log.clone());
                let mut acc: Option<Value> = None;
                for k in values {
                    local.vars.insert(var.clone(), Binding::Val(Value::num(k)));
                    let v = eval(&args[0], &local)?;
                    acc = Some(match acc {
                        None => v,
                        Some(a) => {
                            if is_sum { add(&a, &v, 1.0)? } else { mul(&a, &v)? }
                        }
                    });
                }
                Ok(acc.unwrap_or(Value::num(if is_sum { 0.0 } else { 1.0 })))
            })()
        }
        "int" | "∫" if args.len() == 4 => (|| {
            let var = bound_var(&args[1])?;
            let va = eval(&args[2], env)?;
            let vb = eval(&args[3], env)?;
            let dx = va.dims();
            let (a, b) = (va.scalar()?, vb.scalar()?);
            let mut local = env.clone();
            local.vars.insert(var.clone(), Binding::Val(Value::Num(0.5 * (a + b), dx)));
            let mut f = |x: f64| -> Result<Value, String> {
                if let Some(Binding::Val(Value::Num(v, _))) = local.vars.get_mut(&var) {
                    *v = x;
                }
                eval(&args[0], &local)
            };
            let probe = if a.is_finite() && b.is_finite() { 0.5 * (a + b) } else if a.is_finite() { a + 1.0 } else if b.is_finite() { b - 1.0 } else { 0.0 };
            let mid = f(probe)?;
            let fd = mid.dims();
            if a == b {
                return Ok(Value::Num(0.0, dims_add(&fd, &dx, 1.0)));
            }
            let tol = (env.tol() * 0.01).clamp(1e-12, 1e-4);
            let val = integrate_gk15(a, b, tol, &mut |x| f(x)?.scalar())?;
            Ok(Value::Num(val, dims_add(&fd, &dx, 1.0)))
        })(),
        "deriv" if args.len() == 3 => (|| {
            let var = bound_var(&args[1])?;
            let vx = eval(&args[2], env)?;
            first_derivative(&args[0], &var, &vx, env)
        })(),
        "deriv" if args.len() == 4 => (|| {
            let var = bound_var(&args[1])?;
            let at = eval(&args[2], env)?;
            let order = eval(&args[3], env)?.plain_scalar("the derivative order")?;
            if order.fract() != 0.0 || !(1.0..=5.0).contains(&order) {
                return Err("deriv order must be an integer from 1 to 5".into());
            }
            if order == 1.0 { first_derivative(&args[0], &var, &at, env) }
            else { finite_derivative(&args[0], &var, &at, order as usize, env) }
        })(),
        "lim" | "lim_r" | "lim_l" => numerical_limit(name, args, env),
        "grad" => gradient(args, env),
        "linfit" => fit_basis(args, env),
        "matrix" => generate_matrix(args, env),
        "CreateMesh" => create_mesh(args, env),
        "root" if args.len() == 2 || args.len() == 3 || args.len() == 4 => (|| {
            let var = bound_var(&args[1])?;
            let v0 = if args.len() == 2 {
                match env.get_var(&var) {
                    Some(Binding::Val(v)) => v.clone(),
                    _ => return Err(format!("guess value for {var} is not defined")),
                }
            } else {
                eval(&args[2], env)?
            };
            let dx = v0.dims();
            let tol = (env.tol() * 1e-4).clamp(1e-12, 1e-7);
            let mut local = env.clone();
            local.vars.insert(var.clone(), Binding::Val(Value::Num(0.0, dx)));
            let mut f = |x: f64| -> Result<f64, String> {
                if let Some(Binding::Val(Value::Num(v, _))) = local.vars.get_mut(&var) {
                    *v = x;
                }
                eval(&args[0], &local)?.scalar()
            };
            if args.len() == 4 {
                let mut a = v0.scalar()?;
                let mut b = eval(&args[3], env)?.scalar()?;
                if a > b { std::mem::swap(&mut a, &mut b); }
                if !a.is_finite() || !b.is_finite() || !(b - a).is_finite() {
                    return Err("root requires finite bounds".into());
                }
                let (fa, fb) = (f(a)?, f(b)?);
                if fa == 0.0 { return Ok(Value::Num(a, dx)); }
                if fb == 0.0 { return Ok(Value::Num(b, dx)); }
                if !fa.is_finite() || !fb.is_finite() {
                    return Err("root encountered a non-finite value".into());
                }
                if fa.is_sign_positive() == fb.is_sign_positive() {
                    return Err("the function has the same sign at both bounds".into());
                }
                // ITP requires increasing signs, independently of the order of the bounds.
                let sign = if fa < 0.0 { 1.0 } else { -1.0 };
                let mut error = None;
                let result = kurbo::common::solve_itp(|x| {
                    if error.is_some() { return 0.0; }
                    match f(x) {
                        Ok(y) if y.is_finite() => sign * y,
                        Ok(_) => { error = Some("root encountered a non-finite value".into()); 0.0 }
                        Err(e) => { error = Some(e); 0.0 }
                    }
                }, a, b, tol, 1, 0.2 / (b - a), sign * fa, sign * fb);
                if let Some(e) = error { return Err(e); }
                return Ok(Value::Num(result, dx));
            }
            // Secant method from a guess.
            let mut x0 = v0.scalar()?;
            let mut x1 = x0 + 1e-4 * x0.abs().max(1.0);
            let (mut f0, mut f1) = (f(x0)?, f(x1)?);
            let accept_tol = env.tol().min(1e-6).max(1e-12);
            for _ in 0..200 {
                if f1.abs() < tol {
                    break;
                }
                let den = f1 - f0;
                if den == 0.0 || !den.is_finite() {
                    break;
                }
                let x2 = x1 - f1 * (x1 - x0) / den;
                if !x2.is_finite() {
                    x1 = x2;
                    break;
                }
                let step = (x2 - x1).abs();
                x0 = x1;
                f0 = f1;
                x1 = x2;
                f1 = f(x1)?;
                if step < 1e-12 * (1.0 + x1.abs()) && f1.abs() <= accept_tol * (1.0 + f0.abs()) {
                    break;
                }
            }
            if !x1.is_finite() || f1.abs() > accept_tol * (1.0 + f0.abs()) {
                return Err("no root found near the guess".into());
            }
            Ok(Value::Num(x1, dx))
        })(),
        "if" if args.len() == 3 => (|| {
            let c = eval(&args[0], env)?;
            let truth = |z: Complex| z.re != 0.0 || z.im != 0.0;
            if let Value::Mat(cm) = &c {
                if cm.len() != 1 {
                    let mask: Vec<_> = cm.complex_values().map(truth).collect();
                    let yes = mask.contains(&true).then(|| eval(&args[1], env)).transpose()?;
                    let no = mask.contains(&false).then(|| eval(&args[2], env)).transpose()?;
                    let dims = yes.as_ref().or(no.as_ref()).map_or(NODIM, Value::dims);
                    let pick = |value: &Value, k| match value {
                        Value::Mat(m) if !m.is_empty() => Ok(m.at(if k < m.len() { k } else { 0 })),
                        Value::Mat(_) => Ok(Complex::new(f64::NAN, 0.0)),
                        _ => value.as_complex(),
                    };
                    let data = mask.iter().enumerate().map(|(k, &condition)| {
                        pick(if condition { yes.as_ref().unwrap() } else { no.as_ref().unwrap() }, k)
                    }).collect::<Result<Vec<_>, _>>()?;
                    return Ok(Value::Mat(Matrix::from_complex(cm.rows, cm.cols, data, dims, cm.range)));
                }
            }
            if truth(c.as_complex()?) { eval(&args[1], env) } else { eval(&args[2], env) }
        })(),
        "Find" | "Minerr" => solve_block(args, env, name == "Minerr"),
        "Minimize" | "Maximize" => optimize(args, env, name == "Maximize"),
        "rkfixed" if args.len() == 5 => solve_ode_rk4(args, env),
        _ => return None,
    };
    Some(r)
}

fn unwrap_var_name(e: &Expr) -> Option<&str> {
    match e {
        Expr::Var(n) => Some(n.as_str()),
        Expr::Paren(inner) => unwrap_var_name(inner),
        _ => None,
    }
}

fn named_call(arg: &Expr, arity: usize, env: &Env) -> Result<String, String> {
    let name = bound_var(arg)?;
    let function = env.get_func(&name).ok_or_else(|| format!("{name} is not a user-defined function"))?;
    if function.params.len() != arity {
        return Err(format!("{name} must take {arity} argument(s)"));
    }
    Ok(name)
}

fn sample_user_function(name: &str, values: &[Value], env: &Env) -> Result<Value, String> {
    let function = env.get_func(name).ok_or_else(|| format!("{name} is not a user-defined function"))?;
    let mut local = Env::child_of(function.env.clone(), env.trace_log.clone());
    local.funcs.insert(name.into(), function.clone());
    for (param, value) in function.params.iter().zip(values) {
        local.vars.insert(param.clone(), Binding::Val(value.clone()));
    }
    eval(&function.body, &local)
}

fn fit_basis(args: &[Expr], env: &Env) -> Result<Value, String> {
    let [x, y, basis] = args else { return Err("linfit takes 3 arguments".into()); };
    let (x, y) = (eval(x, env)?, eval(y, env)?);
    if [&x, &y].iter().any(|v| matches!(v, Value::Mat(m) if m.rows > 1 && m.cols > 1)) {
        return Err("linfit expects vectors".into());
    }
    let (xs, ys) = (x.real_vec()?, y.real_vec()?);
    paired_samples(&xs, &ys, 1, "linfit")?;
    let name = named_call(basis, 1, env)?;
    let mut design = Vec::new();
    let mut cols = 0;
    for value in xs {
        let basis = sample_user_function(&name, &[Value::Num(value, x.dims())], env)?;
        let Value::Mat(basis) = basis else { return Err("linfit basis must be a column vector".into()); };
        if basis.is_complex() || basis.cols != 1 || basis.is_empty() || !basis.real_data().iter().all(|v| v.is_finite())
            || !is_dimless(&basis.dims) || (cols != 0 && cols != basis.rows)
        {
            return Err("linfit requires a fixed-size column of finite, dimensionless basis functions".into());
        }
        cols = basis.rows;
        design.extend(basis.real_data());
    }
    let data = least_squares(design, ys.len(), cols, &ys)?;
    Ok(Value::Mat(Matrix::real_with_range(cols, 1, data, y.dims(), false)))
}

fn matrix_count(arg: &Expr, what: &str, env: &Env) -> Result<usize, String> {
    let n = eval(arg, env)?.plain_scalar(what)?;
    if !(1.0..=1e6).contains(&n) || n.fract() != 0.0 {
        return Err(format!("{what} must be a positive integer"));
    }
    Ok(n as usize)
}

fn sample_matrix(
    rows: usize, cols: usize, name: &str, env: &Env,
    mut arguments: impl FnMut(usize, usize) -> [Value; 2],
) -> Result<Value, String> {
    if rows.checked_mul(cols).is_none_or(|size| size > 1_000_000) {
        return Err("matrix exceeds 1000000 cells".into());
    }
    let mut data = Vec::with_capacity(rows * cols);
    let mut dims = None;
    for r in 0..rows {
        for c in 0..cols {
            let value = sample_user_function(name, &arguments(r, c), env)?;
            let value_dims = value.dims();
            if !dims_eq(dims.get_or_insert(value_dims), &value_dims) {
                return Err("generated matrix values must have matching units".into());
            }
            data.push(value.scalar()?);
        }
    }
    Ok(Value::Mat(Matrix::real_with_range(rows, cols, data, dims.unwrap_or(NODIM), false)))
}

fn generate_matrix(args: &[Expr], env: &Env) -> Result<Value, String> {
    let [rows, cols, function] = args else { return Err("matrix takes 3 arguments".into()); };
    let rows = matrix_count(rows, "the row count", env)?;
    let cols = matrix_count(cols, "the column count", env)?;
    let function = named_call(function, 2, env)?;
    let origin = env.origin().round();
    sample_matrix(rows, cols, &function, env, |r, c| [
        Value::num(origin + r as f64), Value::num(origin + c as f64),
    ])
}

fn create_mesh(args: &[Expr], env: &Env) -> Result<Value, String> {
    let (function, bounds, counts) = match args {
        [f] => (f, &[][..], &[][..]),
        [f, counts @ ..] if counts.len() == 2 => (f, &[][..], counts),
        [f, bounds @ ..] if bounds.len() == 4 => (f, bounds, &[][..]),
        [f, _, _, _, _, _, _] => (f, &args[1..5], &args[5..]),
        _ => return Err("CreateMesh takes 1, 3, 5 or 7 arguments".into()),
    };
    let function = named_call(function, 2, env)?;
    let mut edges = [(-5.0, NODIM), (5.0, NODIM), (-5.0, NODIM), (5.0, NODIM)];
    for (edge, expr) in edges.iter_mut().zip(bounds) {
        let v = eval(expr, env)?;
        *edge = (v.scalar()?, v.dims());
    }
    for axis in edges.chunks_exact(2) {
        if !dims_eq(&axis[0].1, &axis[1].1) || !axis[0].0.is_finite() || !axis[1].0.is_finite() {
            return Err("CreateMesh requires finite bounds with matching units on each axis".into());
        }
    }
    let (cols, rows) = if let [x, y] = counts {
        (matrix_count(x, "the x grid count", env)?, matrix_count(y, "the y grid count", env)?)
    } else {
        (20, 20)
    };
    let axis_at = |axis: usize, index: usize, count: usize| {
        let (lo, dims) = edges[2 * axis];
        let (hi, _) = edges[2 * axis + 1];
        let t = index as f64 / count.saturating_sub(1).max(1) as f64;
        Value::Num((1.0 - t) * lo + t * hi, dims)
    };
    sample_matrix(rows, cols, &function, env, |row, col| [
        axis_at(0, col, cols), axis_at(1, row, rows),
    ])
}

/// Evaluate only smooth real scalar syntax. Unsupported syntax uses the numerical path.
fn ad_eval(expr: &Expr, env: &Env, seeds: &FxHashMap<String, num_dual::Dual64>, depth: usize) -> Result<num_dual::Dual64, String> {
    use num_dual::{Dual64, DualNum};
    if depth > 128 { return Err("AD recursion limit".into()); }
    let run = |e: &Expr| ad_eval(e, env, seeds, depth + 1);
    let unsupported = || "unsupported AD expression".to_string();
    let value = match expr {
        Expr::Num(x) => Dual64::new(*x, 0.0),
        Expr::Var(n) => if let Some(x) = seeds.get(n) { *x } else {
            match eval(expr, env)? { Value::Num(x, _) => Dual64::new(x, 0.0), _ => return Err(unsupported()) }
        },
        Expr::Paren(e) => run(e)?,
        Expr::Neg(e) => -run(e)?,
        Expr::Abs(e) => { let x = run(e)?; if x.re == 0.0 { return Err(unsupported()); } if x.re < 0.0 { -x } else { x } },
        Expr::ImplMul(a,b) => run(a)? * run(b)?,
        Expr::Bin(op,a,b) => { let (a,b) = (run(a)?,run(b)?); match op {
            '+' => a+b, '-' => a-b, '*' => a*b, '/' => a/b, _ => return Err(unsupported())
        } },
        Expr::Pow(a,b) => { let (a,b) = (run(a)?,run(b)?);
            if b.eps == 0.0 { a.powf(b.re) } else { (b*a.ln()).exp() }
        },
        Expr::Call(n,args) => {
            let xs = args.iter().map(run).collect::<Result<Vec<_>,_>>()?;
            if let Some(f) = env.get_func(n) {
                if xs.len() != f.params.len() { return Err(unsupported()); }
                let mut local = (*f.env).clone();
                let mut bindings = FxHashMap::default();
                for ((name,x),arg) in f.params.iter().zip(&xs).zip(args) {
                    bindings.insert(name.clone(), *x);
                    local.vars.insert(name.clone(), Binding::Val(eval(arg,env)?));
                }
                ad_eval(&f.body, &local, &bindings, depth+1)?
            } else if xs.len() == 2 && n == "log" { xs[0].ln()/xs[1].ln() }
            else if xs.len() == 1 { let x=xs[0]; match n.as_str() {
                "sqrt" => x.sqrt(), "abs" if x.re != 0.0 => if x.re < 0.0 {-x} else {x},
                "exp" => x.exp(), "ln" => x.ln(), "log" => x.ln()/10.0_f64.ln(),
                "sin" => x.sin(), "cos" => x.cos(), "tan" => x.tan(),
                "sinh" => x.sinh(), "cosh" => x.cosh(), "tanh" => x.tanh(),
                "asin" => x.asin(), "acos" => x.acos(), "atan" => x.atan(),
                "asinh" => x.asinh(), "acosh" => x.acosh(), "atanh" => x.atanh(),
                _ => return Err(unsupported())
            }} else { return Err(unsupported()); }
        },
        _ => return Err(unsupported())
    };
    if value.re.is_finite() && value.eps.is_finite() { Ok(value) } else { Err("non-finite AD value".into()) }
}

fn first_derivative(expr: &Expr, var: &str, at: &Value, env: &Env) -> Result<Value, String> {
    let automatic = || -> Result<Value,String> {
        let local = with_var(env, var, at.clone());
        let value = eval(expr, &local)?;
        if !matches!(value, Value::Num(..)) || !matches!(at, Value::Num(..)) { return Err("AD needs real scalars".into()); }
        let mut seeds = FxHashMap::default();
        seeds.insert(var.into(), num_dual::Dual64::new(at.scalar()?, 1.0));
        let d = ad_eval(expr, &local, &seeds, 0)?;
        Ok(Value::Num(d.eps, dims_add(&value.dims(), &at.dims(), -1.0)))
    };
    automatic().or_else(|_| finite_derivative(expr, var, at, 1, env))
}

fn finite_derivative(expr: &Expr, var: &str, at: &Value, order: usize, env: &Env) -> Result<Value, String> {
    const POINTS: usize = 9;
    let x = at.scalar()?;
    if !x.is_finite() {
        return Err("deriv needs a finite evaluation point".into());
    }
    // The weights differentiate each polynomial of degree < POINTS exactly
    // on the centered stencil in units of h.
    let offsets: Vec<_> = (0..POINTS).map(|i| i as f64 - (POINTS / 2) as f64).collect();
    let powers: Vec<_> = (0..POINTS).flat_map(|k| offsets.iter().map(move |d| d.powi(k as i32))).collect();
    let mut rhs = vec![0.0; POINTS];
    rhs[order] = (1..=order).product::<usize>() as f64;
    let weights = solve_linear_sys(&powers, &rhs, POINTS, 1)?;
    let h = f64::EPSILON.powf(1.0 / POINTS as f64) * x.abs().max(1.0);
    let mut local = env.clone();
    let mut result = Complex::new(0.0, 0.0);
    let mut dims = None;
    for (&offset, weight) in offsets.iter().zip(weights) {
        if weight.abs() < f64::EPSILON {
            continue;
        }
        local.vars.insert(var.into(), Binding::Val(Value::Num(x + offset * h, at.dims())));
        let value = eval(expr, &local)?;
        let value_dims = value.dims();
        if !dims_eq(dims.get_or_insert(value_dims), &value_dims) {
            return Err("derivative samples must have matching units".into());
        }
        result = result + value.as_complex()?.scale(weight);
    }
    Ok(Value::from_complex(result.scale(1.0 / h.powi(order as i32)), dims_add(&dims.unwrap_or(NODIM), &at.dims(), -(order as f64))))
}

fn gradient(args: &[Expr], env: &Env) -> Result<Value, String> {
    let [expr, vars @ ..] = args else { return Err("grad requires an expression and variables".into()); };
    if vars.is_empty() {
        return Err("grad requires at least one variable".into());
    }
    let mut data = Vec::with_capacity(vars.len());
    let mut dims = None;
    for var in vars {
        let name = bound_var(var)?;
        let at = eval(var, env)?;
        let value = first_derivative(expr, &name, &at, env)?;
        let value_dims = value.dims();
        if !dims_eq(dims.get_or_insert(value_dims), &value_dims) {
            return Err("gradient components must have matching units".into());
        }
        data.push(value.scalar()?);
    }
    Ok(Value::Mat(Matrix::real_with_range(data.len(), 1, data, dims.unwrap_or(NODIM), false)))
}

fn limit_side(expr: &Expr, var: &str, at: f64, dims: Dims, side: f64, env: &Env) -> Result<Value, String> {
    let mut local = env.clone();
    let mut values = Vec::new();
    let mut out_dims = None;
    for k in 2..=45 {
        let scale = 2f64.powi(k);
        let x = if at.is_infinite() { at.signum() * scale } else { at + side * at.abs().max(1.0) / scale };
        if x == at {
            break;
        }
        local.vars.insert(var.into(), Binding::Val(Value::Num(x, dims)));
        match eval(expr, &local).and_then(|v| Ok((v.scalar()?, v.dims()))) {
            Ok((value, value_dims)) if !value.is_nan() => {
                if !dims_eq(out_dims.get_or_insert(value_dims), &value_dims) {
                    return Err("limit samples must have matching units".into());
                }
                values.push(value);
            }
            _ => values.clear(),
        }
    }
    if values.len() < 5 {
        return Err("limit has too few defined samples".into());
    }
    let tail = &values[values.len() - 5..];
    let close = |a: f64, b: f64| {
        a == b || (a.is_finite() && b.is_finite() && (a - b).abs() <= 1e-8 * a.abs().max(b.abs()).max(1.0))
    };
    let last = tail[4];
    let dims = out_dims.unwrap_or(NODIM);
    if tail.iter().all(|&v| close(v, last)) {
        return Ok(Value::Num(last, dims));
    }
    let diffs: Vec<_> = tail.windows(2).map(|w| w[1] - w[0]).collect();
    if diffs.iter().all(|&d| d.is_finite() && d.signum() == diffs[0].signum()) {
        // Aitken extrapolation accelerates geometric convergence, including
        // slowly converging fractional powers.
        let estimates: Vec<_> = tail.windows(3).filter_map(|w| {
            let previous = w[1] - w[0];
            let current = w[2] - w[1];
            let ratio = current / previous;
            (0.0..0.98).contains(&ratio).then_some(w[2] + current * ratio / (1.0 - ratio))
        }).collect();
        if estimates.len() == 3 && estimates.iter().all(|&v| close(v, estimates[2])) {
            return Ok(Value::Num(estimates[2], dims));
        }
        if diffs.iter().all(|d| d.abs() >= diffs[0].abs() * 0.999)
            && last.signum() == diffs[0].signum() && last.abs() > 5.0
        {
            return Ok(Value::Num(f64::INFINITY.copysign(last), dims));
        }
    }
    if last.is_infinite() && tail[2..].iter().all(|&v| v == last) {
        return Ok(Value::Num(last, dims));
    }
    Err("limit did not converge".into())
}

fn numerical_limit(name: &str, args: &[Expr], env: &Env) -> Result<Value, String> {
    let [expr, var, bound] = args else { return Err(format!("{name} takes 3 arguments")); };
    let var = bound_var(var)?;
    let bound = eval(bound, env)?;
    let at = bound.scalar()?;
    if at.is_nan() {
        return Err("limit requires a number or infinity".into());
    }
    let sample = |side| limit_side(expr, &var, at, bound.dims(), side, env);
    match name {
        "lim_r" => sample(1.0),
        "lim_l" => sample(-1.0),
        _ if at.is_infinite() => sample(1.0),
        _ => {
            let (left, right) = (sample(-1.0)?, sample(1.0)?);
            let (a, b) = (left.scalar()?, right.scalar()?);
            let equal = a == b || (a.is_finite() && b.is_finite() && (a - b).abs() <= 1e-7 * a.abs().max(b.abs()).max(1.0));
            if !equal || !dims_eq(&left.dims(), &right.dims()) {
                return Err("left and right limits differ".into());
            }
            Ok(Value::Num(a * 0.5 + b * 0.5, left.dims()))
        }
    }
}

fn solve_ode_rk4(args: &[Expr], env: &Env) -> Result<Value, String> {
    let y0_val = eval(&args[0], env)?;
    if !is_dimless(&y0_val.dims()) {
        return Err("rkfixed initial state must be dimensionless".into());
    }
    let y0 = y0_val.real_vec()?;
    if y0.is_empty() {
        return Err("rkfixed initial state cannot be empty".into());
    }
    let m = y0.len();
    let x1 = eval(&args[1], env)?.plain_scalar("rkfixed x1")?;
    let x2 = eval(&args[2], env)?.plain_scalar("rkfixed x2")?;
    let npts_f = eval(&args[3], env)?.plain_scalar("rkfixed npoints")?;
    if !npts_f.is_finite() || npts_f < 1.0 || npts_f > 50_000.0 {
        return Err("rkfixed npoints must be between 1 and 50,000".into());
    }
    let npoints = npts_f.round() as usize;

    let fn_name = unwrap_var_name(&args[4])
        .ok_or_else(|| "rkfixed 5th argument must be a derivative function name D(t, y)".to_string())?;
    let func = match env.get_func(fn_name) {
        Some(f) => f,
        None if env.get_var(fn_name).is_some() => return Err(format!("{fn_name} is not a function")),
        None => return Err(format!("{fn_name} is not defined")),
    };
    if func.params.len() != 2 {
        return Err(format!("{fn_name} must take 2 arguments: {fn_name}(t, y)"));
    }

    let mut f_env = Env::child_of(func.env.clone(), env.trace_log.clone());
    f_env.funcs.insert(fn_name.to_string(), func.clone());
    let eval_deriv = |t: f64, y: &[f64], f_env: &mut Env| -> Result<Vec<f64>, String> {
        let y_mat = Matrix::real_with_range(m, 1, y.to_vec(), NODIM, false);
        f_env.vars.insert(func.params[0].clone(), Binding::Val(Value::num(t)));
        f_env.vars.insert(func.params[1].clone(), Binding::Val(Value::Mat(y_mat)));
        let dv = eval(&func.body, f_env)?;
        let out = match dv {
            Value::Num(x, _) if m == 1 => vec![x],
            Value::Mat(dm) if !dm.is_complex() && dm.len() == m => dm.real_data(),
            _ => return Err(format!("{fn_name} must return a {m}-element vector")),
        };
        Ok(out)
    };

    let h = (x2 - x1) / npoints as f64;
    let cols = m + 1;
    let mut data = Vec::with_capacity((npoints + 1) * cols);
    let mut t = x1;
    let mut y = y0;
    data.push(t);
    data.extend_from_slice(&y);

    let mut tmp = vec![0.0; m];
    for step in 0..npoints {
        let k1 = eval_deriv(t, &y, &mut f_env)?;
        for i in 0..m {
            tmp[i] = y[i] + 0.5 * h * k1[i];
        }
        let k2 = eval_deriv(t + 0.5 * h, &tmp, &mut f_env)?;
        for i in 0..m {
            tmp[i] = y[i] + 0.5 * h * k2[i];
        }
        let k3 = eval_deriv(t + 0.5 * h, &tmp, &mut f_env)?;
        for i in 0..m {
            tmp[i] = y[i] + h * k3[i];
        }
        let k4 = eval_deriv(t + h, &tmp, &mut f_env)?;
        for i in 0..m {
            y[i] += (h / 6.0) * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]);
        }
        t = x1 + (step + 1) as f64 * h;
        data.push(t);
        data.extend_from_slice(&y);
    }

    Ok(Value::Mat(Matrix::real_with_range(npoints + 1, cols, data, NODIM, false)))
}

pub fn bind_odesolve_multi(names: &[String], expr: &Expr, env: &mut Env) -> Option<Result<String, String>> {
    ode::bind_multi(names, expr, env)
}

pub fn bind_odesolve(name: &str, expr: &Expr, env: &mut Env) -> Option<Result<String, String>> {
    ode::bind(name, expr, env)
}

fn match_coordinates(found: Vec<f64>) -> Value {
    Value::StrMat { rows: found.len()/2, cols: 1, data: found.chunks_exact(2)
        .map(|pair| Value::Mat(Matrix::real(2,1,pair.to_vec(),NODIM))).collect() }
}

fn call(name: &str, args: &[Expr], env: &Env) -> Result<Value, String> {
    if matches!(name,"col"|"row") && args.len()==2 && env.get_func(name).is_none() {
        if let Some(Binding::Val(Value::Mat(m)))=unwrap_var_name(&args[0]).and_then(|n|env.get_var(n)) {
            let x=eval(&args[1],env)?.plain_scalar("index")?.round()-env.origin();
            let limit=if name=="col" {m.cols} else {m.rows};
            if !x.is_finite() || x<0. || x>=limit as f64 {return Err(format!("{} index out of range",if name=="col" {"column"} else {"row"}));}
            let k=x as usize;
            return Ok(if name=="col" {Value::Mat(Matrix::from_complex(m.rows,1,(0..m.rows).map(|r|m.at(r*m.cols+k)),m.dims,false))} else {Value::Mat(Matrix::from_complex(1,m.cols,(0..m.cols).map(|c|m.at(k*m.cols+c)),m.dims,false))});
        }
    }
    // Shape queries must not copy the entire matrix in per-element expressions.
    if matches!(name, "submatrix" | "rows" | "cols" | "length") && args.len() == 1 && env.get_func(name).is_none() {
        if let Some(Binding::Val(Value::Mat(m))) = unwrap_var_name(&args[0]).and_then(|n| env.get_var(n)) {
            return Ok(Value::num(match name { "rows" => m.rows, "cols" => m.cols, _ => m.len() } as f64));
        }
    }
    // User-defined function?
    if let Some(f) = env.get_func(name) {
        if f.params.len() != args.len() {
            return Err(format!("{name} takes {} argument(s)", f.params.len()));
        }
        let mut bound_args = Vec::with_capacity(args.len());
        for a in args {
            if let Some(vn) = unwrap_var_name(a) {
                if let Some(uf) = env.get_func(vn) {
                    bound_args.push(Binding::Func(uf));
                    continue;
                }
            }
            bound_args.push(Binding::Val(eval(a, env)?));
        }
        let mut fe = Env::child_of(f.env.clone(), env.trace_log.clone());
        if f.self_name.as_deref() != Some(name) {
            fe.funcs.insert(name.to_string(), f.clone());
        }
        fe.call_frame = Some((f.clone(), bound_args));
        return eval(&f.body, &fe);
    }

    if let Some(r) = special(name, args, env) {
        return r;
    }

    if let Some(result) = ode::call(name, args, env) {
        return result;
    }
    if name == "montecarlo" {
        return doe::montecarlo(args, env);
    }
    let vals: Vec<Value> = args.iter().map(|a| eval(a, env)).collect::<Result<_, _>>()?;
    if let Some(result) = fourier::call(name, &vals)
        .or_else(|| signal::call(name, &vals))
        .or_else(|| improc::call(name, &vals))
        .or_else(|| special_fn::call(name, &vals))
        .or_else(|| stats::call(name, &vals))
        .or_else(|| datapack::call(name, &vals, env.origin() as f64))
        .or_else(|| finance::call(name, &vals))
        .or_else(|| wavelets::call(name, &vals))
        .or_else(|| doe::call(name, &vals)) {
        return result;
    }
    let need = |n: usize| -> Result<(), String> {
        if vals.len() != n { Err(format!("{name} takes {n} argument(s)")) } else { Ok(()) }
    };
    match name {
        "IsString" | "strlen" | "concat" | "substr" | "search" | "num2str" | "str2num"
        | "str2vec" | "vec2str" | "format" | "error" => return strings::call(name, &vals),
        name if data_io::is_read(name) || data_io::is_write(name) => {
            return data_io::call(name, &vals, env);
        }
        "trace" | "pause" => {
            let (label, value) = match vals.as_slice() {
                [value] => (name, value),
                [Value::Str(label), value] => (label.as_str(), value),
                _ => return Err(format!("{name} expects a value or a string label and value")),
            };
            let mut trace = env.trace_log.lock().unwrap_or_else(|e| e.into_inner());
            if trace.len() < 500 {
                let mut label: String = label.chars().take(512).collect();
                if name == "pause" { label.insert_str(0, "[PAUSE] "); }
                trace.push((label, crate::model::trace_value(value)));
            }
            return Ok(value.clone());
        }
        "IsScalar" | "IsArray" | "IsNaN" => {
            need(1)?;
            let result = match name {
                "IsScalar" => matches!(vals[0], Value::Num(..) | Value::Complex(..)),
                "IsArray" => matches!(vals[0], Value::Mat(..)),
                _ => match vals[0] {
                    Value::Num(x, _) => x.is_nan(),
                    Value::Complex(re, im, _) => re.is_nan() || im.is_nan(),
                    _ => false,
                },
            };
            return Ok(Value::num(u8::from(result).into()));
        }
        "Re" | "Im" | "conj" | "abs" | "sqrt" | "arg" | "csgn" | "signum" => {
            need(1)?;
            let value = &vals[0];
            let (f, dims): (fn(Complex) -> Complex, Dims) = match name {
                "Re" => (|z| Complex::new(z.re, 0.0), value.dims()),
                "Im" => (|z| Complex::new(z.im, 0.0), value.dims()),
                "conj" => (Complex::conj, value.dims()),
                "abs" => (|z| Complex::new(z.abs(), 0.0), value.dims()),
                "sqrt" => (Complex::sqrt, dims_scale(&value.dims(), 0.5)),
                "arg" => (|z| Complex::new(z.arg(), 0.0), NODIM),
                "csgn" => (
                    |z| {
                        let sign = if z.re == 0.0 && z.im == 0.0 { 0.0 }
                            else if z.re > 0.0 || (z.re == 0.0 && z.im > 0.0) { 1.0 }
                            else { -1.0 };
                        Complex::new(sign, 0.0)
                    },
                    NODIM,
                ),
                _ => (Complex::signum, NODIM),
            };
            return map_complex(value, dims, f);
        }
        "exp" | "ln" | "log" | "sin" | "cos" | "tan" | "sinh" | "cosh" | "tanh" | "asin" | "acos" | "atan" => {
            if name == "log" && vals.len() == 2 {
                if vals.iter().any(|v| !is_dimless(&v.dims())) {
                    return Err("log needs values without units".into());
                }
                let base = vals[1].as_complex()?.ln();
                return map_complex(&vals[0], NODIM, |z| z.ln() / base);
            }
            need(1)?;
            if !is_dimless(&vals[0].dims()) {
                return Err(format!("{name} needs a value without units"));
            }
            let f = match name {
                "exp" => Complex::exp,
                "ln" => Complex::ln,
                "log" => |z: Complex| if z.im == 0.0 && z.re >= 0.0 {
                    Complex::new(z.re.log10(), 0.0)
                } else {
                    z.ln().scale(std::f64::consts::LOG10_E)
                },
                "sin" => Complex::sin,
                "cos" => Complex::cos,
                "tan" => Complex::tan,
                "sinh" => Complex::sinh,
                "cosh" => Complex::cosh,
                "tanh" => Complex::tanh,
                "asin" => Complex::asin,
                "acos" => Complex::acos,
                _ => Complex::atan,
            };
            return map_complex(&vals[0], NODIM, f);
        }
        _ => {}
    }

    if name=="match" && vals.len()==2 {
        if let (Value::Str(needle), Value::StrMat{rows:_,cols,data})=(&vals[0],&vals[1]) {
            let mut found=Vec::new();
            for (i,v) in data.iter().enumerate() {
                if matches!(v,Value::Str(x) if x==needle) {
                    if *cols==1 { found.push(i as f64+env.origin()); }
                    else {found.extend([ (i/cols) as f64+env.origin(), (i%cols) as f64+env.origin() ]);}
                }
            }
            if found.is_empty() {return Err("no match found".into());}
            if *cols==1 {return Ok(Value::Mat(Matrix::real(found.len(),1,found,NODIM)));}
            return Ok(match_coordinates(found));
        }
    }
    if let Some(Value::StrMat {rows,cols,data}) = vals.first() {
        match name {
            "rows" | "cols" | "length" | "last" if vals.len()==1 => return Ok(Value::num(match name { "rows"=>*rows as f64, "cols"=>*cols as f64, "last"=>data.len() as f64-1.0+env.origin(), _=>data.len() as f64 })),
            "submatrix" | "row" | "col" => {
                need(if name=="submatrix" {5} else {2})?;
                let index = |i:usize, limit:usize| -> Result<usize,String> {
                    let x=vals[i].plain_scalar("index")?.round()-env.origin();
                    if !x.is_finite() || x<0. || x>=limit as f64 {return Err("matrix index out of bounds".into());} Ok(x as usize)
                };
                let (r0,r1,c0,c1)=match name {
                    "row" => {let r=index(1,*rows)?;(r,r,0,cols-1)},
                    "col" => {let c=index(1,*cols)?;(0,rows-1,c,c)},
                    _ => (index(1,*rows)?,index(2,*rows)?,index(3,*cols)?,index(4,*cols)?)
                };
                let mut out=Vec::new();
                for i in 0..=r0.abs_diff(r1) {let r=if r0<=r1 {r0+i} else {r0-i}; for j in 0..=c0.abs_diff(c1) {let c=if c0<=c1 {c0+j} else {c0-j}; out.push(data[r*cols+c].clone());}}
                return Value::cells(r0.abs_diff(r1)+1,c0.abs_diff(c1)+1,out);
            }
            _=>{}
        }
    }
    if vals.iter().any(|v| matches!(v, Value::Str(_) | Value::StrMat { .. })) {
        return Err(format!("{name} expects numeric arguments"));
    }
    if vals.iter().any(Value::is_complex) && !matches!(
        name, "submatrix" | "rows" | "cols" | "length" | "last" | "transpose" | "det" | "inv" | "norm" | "norme" | "tr" | "SIUnitsOf" | "lsolve" | "eigenvals" | "eigenvecs" | "lu" | "qr" | "cholesky" | "svd" | "svds" | "geninv" | "cond2" | "norm2" | "diag"
    ) {
        return Err(format!("{name} requires real numeric arguments"));
    }

    let plain1 = |f: fn(f64) -> f64| -> Result<Value, String> {
        need(1)?;
        if !is_dimless(&vals[0].dims()) {
            return Err(format!("{name} needs a value without units"));
        }
        map(&vals[0], NODIM, f)
    };
    let same1 = |f: fn(f64) -> f64| -> Result<Value, String> {
        need(1)?;
        map(&vals[0], vals[0].dims(), f)
    };
    let mat = |v: &Value| -> Matrix {
        match v {
            Value::Mat(m) => m.clone(),
            Value::Num(x, d) => Matrix::real(1, 1, vec![*x], *d),
            Value::Complex(re, im, d) => Matrix::from_complex(1, 1, [Complex::new(*re, *im)], *d, false),
            Value::Str(_) | Value::StrMat { .. } => unreachable!("strings are rejected above"),
        }
    };
    let column = |data: Vec<f64>, dims| {
        Value::Mat(Matrix::real_with_range(data.len(), 1, data, dims, false))
    };
    let vector_data: Vec<Vec<f64>> = vals.iter().map(Value::to_vec).collect();
    let vector = |index: usize| -> Result<&[f64], String> {
        match &vals[index] {
            Value::Num(_, _) => Ok(&vector_data[index]),
            Value::Mat(m) if m.rows == 1 || m.cols == 1 => Ok(&vector_data[index]),
            _ => Err(format!("{name} expects vectors")),
        }
    };
    let axis_index = |v: &Value, axis: &str, len: usize| -> Result<usize, String> {
        let origin = env.origin().round();
        let index = v.plain_scalar(axis)?.round() - origin;
        if !(0.0..len as f64).contains(&index) {
            return Err(format!("{axis} index out of range (ORIGIN={origin})"));
        }
        Ok(index as usize)
    };
    match name {
        "¬" | "not" => {
            need(1)?;
            map(&vals[0], NODIM, |x| if x == 0.0 { 1.0 } else { 0.0 })
        }
        "sec" => plain1(|x| 1.0 / x.cos()),
        "csc" => plain1(|x| 1.0 / x.sin()),
        "cot" => plain1(|x| 1.0 / x.tan()),
        "asec" => plain1(|x| (1.0 / x).acos()),
        "acsc" => plain1(|x| (1.0 / x).asin()),
        "acot" => plain1(|x| if x == 0.0 { std::f64::consts::FRAC_PI_2 } else { (1.0 / x).atan() }),
        "asinh" => plain1(f64::asinh),
        "acosh" => plain1(f64::acosh),
        "atanh" => plain1(f64::atanh),
        "sech" => plain1(|x| 1.0 / x.cosh()),
        "csch" => plain1(|x| 1.0 / x.sinh()),
        "coth" => plain1(|x| 1.0 / x.tanh()),
        "sinc" => plain1(|x| if x == 0.0 { 1.0 } else { x.sin() / x }),
        "acoth" | "acsch" | "asech" => {
            need(1)?;
            if !is_dimless(&vals[0].dims()) {
                return Err(format!("{name} needs a value without units"));
            }
            let (valid, evaluate, domain): (fn(f64) -> bool, fn(f64) -> f64, &str) = match name {
                "acoth" => (|x| x.abs() > 1.0, |x| x.recip().atanh(), "|x| > 1"),
                "acsch" => (
                    |x| x != 0.0,
                    |x| {
                        let magnitude = x.abs();
                        // Equivalent to asinh(1/x), without overflowing the reciprocal.
                        if magnitude < 1.0 {
                            (magnitude.hypot(1.0).ln_1p() - magnitude.ln()).copysign(x)
                        } else {
                            x.recip().asinh()
                        }
                    },
                    "x != 0",
                ),
                _ => (
                    |x| x > 0.0 && x <= 1.0,
                    |x| ((1.0 - x) * (1.0 + x)).sqrt().ln_1p() - x.ln(),
                    "0 < x <= 1",
                ),
            };
            if !vals[0].to_vec().into_iter().all(valid) {
                return Err(format!("{name} requires {domain}"));
            }
            map(&vals[0], NODIM, evaluate)
        }
        "atan2" | "angle" => {
            // Mathcad 15 `atan2(x, y)` returns angle from +x axis to (x, y), i.e. Rust `y.atan2(x)`.
            need(2)?;
            if !dims_eq(&vals[0].dims(), &vals[1].dims()) {
                return Err(format!(
                    "units don't match in {name}: {} and {}",
                    show_dims(&vals[0].dims()),
                    show_dims(&vals[1].dims())
                ));
            }
            elementwise(&vals[0], &vals[1], NODIM, |x, y| {
                let angle = y.atan2(x);
                if name == "angle" && angle < 0.0 {
                    use std::f64::consts::TAU;
                    (angle + TAU).min(TAU.next_down())
                } else {
                    angle
                }
            })
        }
        "nthroot" => {
            need(2)?;
            let n = vals[0].plain_scalar("the root degree")?;
            if n == 0.0 {
                return Err("nthroot degree cannot be zero".into());
            }
            let odd_int = n.fract() == 0.0 && (n as i64).abs() % 2 == 1;
            let dims = dims_scale(&vals[1].dims(), 1.0 / n);
            map(&vals[1], dims, move |x| {
                if x < 0.0 && odd_int { -((-x).powf(1.0 / n)) } else { x.powf(1.0 / n) }
            })
        }
        "floor" => same1(f64::floor),
        "ceil" => same1(f64::ceil),
        "trunc" => same1(f64::trunc),
        "sign" => {
            need(1)?;
            map(&vals[0], NODIM, |x| if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 })
        }
        "round" => {
            if vals.len() != 1 && vals.len() != 2 {
                return Err("round takes 1 or 2 argument(s)".into());
            }
            let n = if vals.len() == 2 { vals[1].plain_scalar("digits")? } else { 0.0 };
            let k = 10f64.powf(n);
            map(&vals[0], vals[0].dims(), move |x| (x * k).round() / k)
        }
        "Round" => {
            if vals.len() == 1 {
                return map(&vals[0], vals[0].dims(), f64::round);
            }
            need(2)?;
            if !dims_eq(&vals[0].dims(), &vals[1].dims()) {
                return Err(format!(
                    "units don't match in Round: {} and {}",
                    show_dims(&vals[0].dims()),
                    show_dims(&vals[1].dims())
                ));
            }
            elementwise(&vals[0], &vals[1], vals[0].dims(), |z, y| {
                if y == 0.0 { z } else { (z / y).round() * y }
            })
        }
        "Ceil" | "Floor" | "Trunc" => {
            need(2)?;
            let dims = vals[0].dims();
            if !dims_eq(&dims, &vals[1].dims()) {
                return Err(format!("units don't match in {name}"));
            }
            if vals[1].to_vec().contains(&0.0) {
                return Err(format!("{name} requires a nonzero step"));
            }
            let snap = match name {
                "Ceil" => f64::ceil,
                "Floor" => f64::floor,
                _ => f64::trunc,
            };
            elementwise(&vals[0], &vals[1], dims, |x, step| snap(x / step) * step)
        }
        "Φ" => plain1(|x| if x >= 0.0 { 1.0 } else { 0.0 }),
        "δ" | "xor" => {
            need(2)?;
            let a = vals[0].scalar()?;
            let b = vals[1].scalar()?;
            let result = if name == "δ" {
                if !dims_eq(&vals[0].dims(), &vals[1].dims()) {
                    return Err("units don't match in δ".into());
                }
                (a - b).abs() < 1e-12
            } else {
                (a != 0.0) ^ (b != 0.0)
            };
            Ok(Value::num(u8::from(result).into()))
        }
        "SIUnitsOf" => {
            need(1)?;
            Ok(Value::Num(1.0, vals[0].dims()))
        }
        "mod" => {
            need(2)?;
            if !dims_eq(&vals[0].dims(), &vals[1].dims()) {
                return Err(format!(
                    "units don't match in mod: {} and {}",
                    show_dims(&vals[0].dims()),
                    show_dims(&vals[1].dims())
                ));
            }
            elementwise(&vals[0], &vals[1], vals[0].dims(), |a, b| a - b * (a / b).trunc())
        }
        "gcd" | "lcm" => {
            if vals.is_empty() {
                return Err(format!("{name} needs at least one integer argument"));
            }
            let mut ints = vec![];
            for v in &vals {
                if !is_dimless(&v.dims()) {
                    return Err(format!("{name} needs values without units"));
                }
                for x in v.to_vec() {
                    if !x.is_finite() || x.fract() != 0.0 || x.abs() > 1e15 {
                        return Err(format!("{name} requires integer arguments"));
                    }
                    ints.push(x.abs() as u64);
                }
            }
            let acc = if name == "gcd" {
                ints.into_iter().fold(0u64, gcd_u64)
            } else {
                ints.into_iter().reduce(lcm_u64).unwrap_or(0)
            };
            Ok(Value::num(acc as f64))
        }
        "combin" | "permut" => {
            need(2)?;
            let nf = vals[0].plain_scalar("n")?;
            let kf = vals[1].plain_scalar("k")?;
            if nf < 0.0 || kf < 0.0 || nf.fract() != 0.0 || kf.fract() != 0.0 || kf > nf {
                return Err(format!("{name} requires integers 0 <= k <= n"));
            }
            let (n, k) = (nf as u64, kf as u64);
            let r = if name == "combin" {
                let k = k.min(n - k);
                let mut res = 1.0f64;
                for i in 1..=k {
                    res = res * (n - k + i) as f64 / i as f64;
                }
                res.round()
            } else {
                ((n - k + 1)..=n).map(|x| x as f64).product()
            };
            Ok(Value::num(r))
        }
        "prod" => {
            if vals.is_empty() {
                return Err("prod needs values".into());
            }
            let mut prod_val = 1.0f64;
            let mut out_dims = NODIM;
            for v in &vals {
                let elems = v.to_vec();
                out_dims = dims_add(&out_dims, &dims_scale(&v.dims(), elems.len() as f64), 1.0);
                for x in elems {
                    prod_val *= x;
                }
            }
            Ok(Value::Num(prod_val, out_dims))
        }
        "min" | "max" | "mean" | "median" | "stdev" | "Stdev" | "var" | "Var" | "sum" => {
            if vals.is_empty() {
                return Err(format!("{name} needs values"));
            }
            let dims = vals[0].dims();
            for v in &vals[1..] {
                if !dims_eq(&dims, &v.dims()) {
                    return Err(format!(
                        "units don't match in {name}: {} and {}",
                        show_dims(&dims),
                        show_dims(&v.dims())
                    ));
                }
            }
            let mut all: Vec<f64> = vals.iter().flat_map(|v| v.to_vec()).collect();
            if all.is_empty() {
                return Err(format!("{name} needs values"));
            }
            let n = all.len() as f64;
            let mut out_dims = dims;
            let r = match name {
                "min" => all.iter().cloned().fold(f64::INFINITY, f64::min),
                "max" => all.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
                "sum" => all.iter().sum(),
                "mean" => all.iter().sum::<f64>() / n,
                "median" => {
                    all.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                    let k = all.len();
                    if k % 2 == 1 { all[k / 2] } else { 0.5 * (all[k / 2 - 1] + all[k / 2]) }
                }
                "stdev" => {
                    let m = all.iter().sum::<f64>() / n;
                    (all.iter().map(|x| (x - m).powi(2)).sum::<f64>() / n).sqrt()
                }
                "Stdev" => {
                    if all.len() < 2 {
                        return Err("Stdev requires at least 2 values".into());
                    }
                    let m = all.iter().sum::<f64>() / n;
                    (all.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (n - 1.0)).sqrt()
                }
                "var" => {
                    out_dims = dims_scale(&dims, 2.0);
                    let m = all.iter().sum::<f64>() / n;
                    all.iter().map(|x| (x - m).powi(2)).sum::<f64>() / n
                }
                _ => {
                    // "Var"
                    if all.len() < 2 {
                        return Err("Var requires at least 2 values".into());
                    }
                    out_dims = dims_scale(&dims, 2.0);
                    let m = all.iter().sum::<f64>() / n;
                    all.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (n - 1.0)
                }
            };
            Ok(Value::Num(r, out_dims))
        }
        "gmean" | "hmean" | "skew" | "kurt" => {
            need(1)?;
            let values = vector(0)?;
            let min_len = match name {
                "skew" => 3,
                "kurt" => 4,
                _ => 1,
            };
            if values.len() < min_len {
                return Err(format!("{name} requires at least {min_len} values"));
            }
            let n = values.len() as f64;
            let dims = vals[0].dims();
            match name {
                "gmean" => {
                    if !values.iter().all(|&x| x > 0.0) {
                        return Err("gmean requires positive values".into());
                    }
                    Ok(Value::Num((values.iter().map(|x| x.ln()).sum::<f64>() / n).exp(), dims))
                }
                "hmean" => {
                    if values.contains(&0.0) {
                        return Err("hmean requires nonzero values".into());
                    }
                    let reciprocal_sum = values.iter().map(|x| x.recip()).sum::<f64>();
                    if reciprocal_sum == 0.0 {
                        return Err("hmean requires a nonzero sum of reciprocals".into());
                    }
                    Ok(Value::Num(n / reciprocal_sum, dims))
                }
                _ => {
                    let mean = values.iter().sum::<f64>() / n;
                    let squares = values.iter().map(|x| (x - mean).powi(2)).sum::<f64>();
                    let stdev = (squares / (n - 1.0)).sqrt();
                    if stdev == 0.0 || values.iter().all(|x| *x == values[0]) {
                        return Err(format!("{name} requires nonconstant values"));
                    }
                    let standardized = values.iter().map(|x| (x - mean) / stdev);
                    let denominator = (n - 1.0) * (n - 2.0);
                    let result = if name == "skew" {
                        (n / denominator) * standardized.map(|x| x.powi(3)).sum::<f64>()
                    } else {
                        (n * (n + 1.0) / (denominator * (n - 3.0)))
                            * standardized.map(|x| x.powi(4)).sum::<f64>()
                            - 3.0 * (n - 1.0).powi(2) / ((n - 2.0) * (n - 3.0))
                    };
                    Ok(Value::num(result))
                }
            }
        }
        "corr" | "cvar" | "slope" | "intercept" | "line" => {
            need(2)?;
            let x = vector(0)?;
            let y = vector(1)?;
            let min_len = if name == "cvar" { 1 } else { 2 };
            if x.len() != y.len() || x.len() < min_len {
                return Err(format!("{name} requires vectors of equal length (>= {min_len})"));
            }
            let n = x.len() as f64;
            let x_mean = x.iter().sum::<f64>() / n;
            let y_mean = y.iter().sum::<f64>() / n;
            let cross = x.iter().zip(y).map(|(x, y)| (x - x_mean) * (y - y_mean)).sum::<f64>();
            let x_dims = vals[0].dims();
            let y_dims = vals[1].dims();
            if name == "cvar" {
                return Ok(Value::Num(cross / n, dims_add(&x_dims, &y_dims, 1.0)));
            }
            let x_squares = x.iter().map(|x| (x - x_mean).powi(2)).sum::<f64>();
            if x_squares == 0.0 || x.iter().all(|x_i| *x_i == x[0]) {
                return Err(format!("{name} requires nonconstant x values"));
            }
            if name == "corr" {
                let y_squares = y.iter().map(|y| (y - y_mean).powi(2)).sum::<f64>();
                if y_squares == 0.0 || y.iter().all(|y_i| *y_i == y[0]) {
                    return Err("corr requires nonconstant y values".into());
                }
                return Ok(Value::num(cross / x_squares.sqrt() / y_squares.sqrt()));
            }
            let slope = cross / x_squares;
            let intercept = y_mean - slope * x_mean;
            let slope_dims = dims_add(&y_dims, &x_dims, -1.0);
            match name {
                "slope" => Ok(Value::Num(slope, slope_dims)),
                "intercept" => Ok(Value::Num(intercept, y_dims)),
                _ => {
                    if !dims_eq(&y_dims, &slope_dims) {
                        return Err("line requires intercept and slope to have matching units".into());
                    }
                    Ok(column(vec![intercept, slope], y_dims))
                }
            }
        }
        "length" => {
            need(1)?;
            Ok(Value::num(vals[0].to_vec().len() as f64))
        }
        "rows" => {
            need(1)?;
            Ok(Value::num(mat(&vals[0]).rows as f64))
        }
        "cols" => {
            need(1)?;
            Ok(Value::num(mat(&vals[0]).cols as f64))
        }
        "last" => {
            need(1)?;
            let origin = env.origin();
            Ok(Value::num(vals[0].to_vec().len() as f64 - 1.0 + origin))
        }
        "submatrix" => {
            need(5)?;
            let orig = env.origin().round() as i64;
            let m = mat(&vals[0]);
            let ir = vals[1].plain_scalar("ir")?.round() as i64 - orig;
            let jr = vals[2].plain_scalar("jr")?.round() as i64 - orig;
            let ic = vals[3].plain_scalar("ic")?.round() as i64 - orig;
            let jc = vals[4].plain_scalar("jc")?.round() as i64 - orig;
            if ir.min(jr) < 0 || ic.min(jc) < 0 || (ir.max(jr) as usize) >= m.rows || (ic.max(jc) as usize) >= m.cols {
                return Err(format!("submatrix indices out of range (ORIGIN={orig})"));
            }
            let rows = ir.abs_diff(jr) as usize + 1;
            let cols = ic.abs_diff(jc) as usize + 1;
            let values=(0..rows).flat_map(|i| {let r=ir+(i as i64)*(jr-ir).signum(); let m=&m;
                (0..cols).map(move |j| {let c=ic+(j as i64)*(jc-ic).signum(); m.at(r as usize*m.cols+c as usize)})});
            Ok(Value::Mat(Matrix::from_complex(rows,cols,values,m.dims,false)))
        }
        "augment" => {
            if vals.is_empty() {
                return Err("augment needs at least one matrix or vector".into());
            }
            let mats: Vec<Matrix> = vals.iter().map(mat).collect();
            let rows = mats[0].rows;
            let dims = mats[0].dims;
            for m in &mats[1..] {
                if m.rows != rows {
                    return Err("augment requires matrices with the same number of rows".into());
                }
                if !dims_eq(&dims, &m.dims) {
                    return Err("augment requires matrices with matching units".into());
                }
            }
            let cols: usize = mats.iter().map(|m| m.cols).sum();
            let mut data = Vec::with_capacity(rows * cols);
            for r in 0..rows {
                for m in &mats {
                    for c in 0..m.cols {
                        data.push(m.get(r, c));
                    }
                }
            }
            Ok(Value::Mat(Matrix::real_with_range(rows, cols, data, dims, false)))
        }
        "stack" => {
            if vals.is_empty() {
                return Err("stack needs at least one matrix or vector".into());
            }
            let mats: Vec<Matrix> = vals.iter().map(mat).collect();
            let cols = mats[0].cols;
            let dims = mats[0].dims;
            for m in &mats[1..] {
                if m.cols != cols {
                    return Err("stack requires matrices with the same number of columns".into());
                }
                if !dims_eq(&dims, &m.dims) {
                    return Err("stack requires matrices with matching units".into());
                }
            }
            let rows: usize = mats.iter().map(|m| m.rows).sum();
            let mut data = Vec::with_capacity(rows * cols);
            for m in &mats {
                data.extend_from_slice(&m.real_data());
            }
            Ok(Value::Mat(Matrix::real_with_range(rows, cols, data, dims, false)))
        }
        "reverse" => {
            need(1)?;
            let m = mat(&vals[0]);
            let mut data = Vec::with_capacity(m.len());
            if m.rows == 1 {
                data.extend(m.real_data().iter().rev().copied());
            } else {
                for r in (0..m.rows).rev() {
                    for c in 0..m.cols {
                        data.push(m.get(r, c));
                    }
                }
            }
            Ok(Value::Mat(Matrix::real_with_range(m.rows, m.cols, data, m.dims, false)))
        }
        "sort" => {
            need(1)?;
            let m = mat(&vals[0]);
            if m.rows > 1 && m.cols > 1 {
                return Err("sort requires a vector (use csort or rsort for matrices)".into());
            }
            let mut data = m.real_data();
            data.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            Ok(Value::Mat(Matrix::real_with_range(m.rows, m.cols, data, m.dims, false)))
        }
        "csort" => {
            need(2)?;
            let orig = env.origin().round() as i64;
            let m = mat(&vals[0]);
            let c = vals[1].plain_scalar("column")?.round() as i64 - orig;
            if c < 0 || (c as usize) >= m.cols {
                return Err(format!("column index out of range (ORIGIN={orig})"));
            }
            let col = c as usize;
            let mut order: Vec<usize> = (0..m.rows).collect();
            order.sort_by(|&a, &b| m.get(a, col).partial_cmp(&m.get(b, col)).unwrap_or(std::cmp::Ordering::Equal));
            let mut data = Vec::with_capacity(m.len());
            for r in order {
                for j in 0..m.cols {
                    data.push(m.get(r, j));
                }
            }
            Ok(Value::Mat(Matrix::real_with_range(m.rows, m.cols, data, m.dims, false)))
        }
        "rsort" => {
            need(2)?;
            let orig = env.origin().round() as i64;
            let m = mat(&vals[0]);
            let r = vals[1].plain_scalar("row")?.round() as i64 - orig;
            if r < 0 || (r as usize) >= m.rows {
                return Err(format!("row index out of range (ORIGIN={orig})"));
            }
            let row = r as usize;
            let mut order: Vec<usize> = (0..m.cols).collect();
            order.sort_by(|&a, &b| m.get(row, a).partial_cmp(&m.get(row, b)).unwrap_or(std::cmp::Ordering::Equal));
            let mut data = Vec::with_capacity(m.len());
            for i in 0..m.rows {
                for &c in &order {
                    data.push(m.get(i, c));
                }
            }
            Ok(Value::Mat(Matrix::real_with_range(m.rows, m.cols, data, m.dims, false)))
        }
        "diag" => {
            need(1)?;
            let m = mat(&vals[0]);
            if m.is_complex() {
                let a=dense(&m);
                let d=if m.rows==1 || m.cols==1 {
                    let n=m.len();
                    faer::Mat::from_fn(n,n,|i,j| if i==j {let z=m.at(i); num_complex::Complex64::new(z.re,z.im)} else {num_complex::Complex64::new(0.0,0.0)})
                } else {faer::Mat::from_fn(m.rows.min(m.cols),1,|i,_| a[(i,i)])};
                return Ok(Value::Mat(from_dense(d.as_ref(),m.dims)));
            }
            if m.rows == 1 || m.cols == 1 {
                let n = m.len();
                let mut data = vec![0.0; n * n];
                for i in 0..n {
                    data[i * n + i] = m.real_data()[i];
                }
                Ok(Value::Mat(Matrix::real_with_range(n, n, data, m.dims, false)))
            } else {
                let n = m.rows.min(m.cols);
                let data = (0..n).map(|i| m.get(i, i)).collect();
                Ok(Value::Mat(Matrix::real_with_range(n, 1, data, m.dims, false)))
            }
        }
        "tr" => {
            need(1)?;
            let m = mat(&vals[0]);
            if m.rows != m.cols {
                return Err("tr requires a square matrix".into());
            }
            let sum = (0..m.rows).fold(Complex::default(), |sum, i| sum + m.at(i * m.cols + i));
            Ok(Value::from_complex(sum, m.dims))
        }
        "det" => {
            need(1)?;
            let m = mat(&vals[0]);
            determinant(&m)
        }
        "inv" => {
            need(1)?;
            Ok(Value::Mat(invert(&mat(&vals[0]))?))
        }
        "lsolve" => {
            need(2)?;
            let a = mat(&vals[0]);
            let b = mat(&vals[1]);
            if a.rows != a.cols {
                return Err("lsolve requires a square matrix A".into());
            }
            if b.rows != a.rows {
                return Err("lsolve requires b to have the same number of rows as A".into());
            }
            Ok(Value::Mat(dense_solve(&a,&b)?))
        }
        "polyroots" => {
            need(1)?;
            if !is_dimless(&vals[0].dims()) {
                return Err("polyroots coefficients must not have units".into());
            }
            let roots = polyroots_impl(&vals[0].to_vec())?;
            Ok(Value::Mat(Matrix::from_complex(roots.len(), 1, roots, NODIM, false)))
        }
        "transpose" => {
            need(1)?;
            Ok(Value::Mat(transpose(&mat(&vals[0]))))
        }
        "identity" => {
            need(1)?;
            let n = vals[0].plain_scalar("the size")?.clamp(1.0, 500.0) as usize;
            let data = (0..n * n).map(|k| if k / n == k % n { 1.0 } else { 0.0 }).collect();
            Ok(Value::Mat(Matrix::real_with_range(n, n, data, NODIM, false)))
        }
        "dot" => {
            need(2)?;
            let (a, b) = (vals[0].to_vec(), vals[1].to_vec());
            if a.len() != b.len() {
                return Err("vectors have different lengths".into());
            }
            Ok(Value::Num(
                a.iter().zip(&b).map(|(x, y)| x * y).sum(),
                dims_add(&vals[0].dims(), &vals[1].dims(), 1.0),
            ))
        }
        "cross" => {
            need(2)?;
            let (a, b) = (vals[0].to_vec(), vals[1].to_vec());
            if a.len() != 3 || b.len() != 3 {
                return Err("cross product needs two 3-element vectors".into());
            }
            Ok(Value::Mat(Matrix::real_with_range(3, 1, vec![a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]], dims_add(&vals[0].dims(), &vals[1].dims(), 1.0), false)))
        }
        "norm" | "norme" => {
            need(1)?;
            let dims = vals[0].dims();
            let value = match &vals[0] {
                Value::Mat(m) => euclidean(m.complex_values().map(Complex::abs)),
                scalar => scalar.as_complex()?.abs(),
            };
            Ok(Value::Num(value, dims))
        }
        "norm1" => {
            need(1)?;
            let m = mat(&vals[0]);
            let v = (0..m.cols)
                .map(|c| (0..m.rows).map(|r| m.get(r, c).abs()).sum::<f64>())
                .fold(0.0f64, f64::max);
            Ok(Value::Num(v, m.dims))
        }
        "normi" => {
            need(1)?;
            let m = mat(&vals[0]);
            let v = (0..m.rows)
                .map(|r| (0..m.cols).map(|c| m.get(r, c).abs()).sum::<f64>())
                .fold(0.0f64, f64::max);
            Ok(Value::Num(v, m.dims))
        }
        "norm2" => {
            need(1)?;
            let m = mat(&vals[0]);
            let v = spectral_norm(&m);
            Ok(Value::Num(v, m.dims))
        }
        "lu" | "qr" | "cholesky" | "eigenvals" | "eigenvecs" | "rank" | "rref"
        | "cond1" | "cond2" | "conde" | "condi" | "geninv" | "svd" | "svds" => {
            need(1)?;
            matrix_algorithm(name, mat(&vals[0]))
        }
        "linterp" => {
            need(3)?;
            let vx = vals[0].to_vec();
            let vy = vals[1].to_vec();
            if vx.len() != vy.len() || vx.len() < 2 {
                return Err("linterp requires two vectors of equal length (>= 2)".into());
            }
            if !vx.windows(2).all(|w| w[1] > w[0]) {
                return Err("linterp x-vector must be strictly increasing".into());
            }
            if !dims_eq(&vals[0].dims(), &vals[2].dims()) {
                return Err(format!(
                    "units don't match in linterp: {} and {}",
                    show_dims(&vals[0].dims()),
                    show_dims(&vals[2].dims())
                ));
            }
            map(&vals[2], vals[1].dims(), |xq| linterp_impl(&vx, &vy, xq))
        }
        "cspline" | "lspline" | "pspline" | "regress" | "ksmooth" => {
            need(if matches!(name, "regress" | "ksmooth") { 3 } else { 2 })?;
            if name == "regress" {
                if let Value::Mat(x) = &vals[0] {
                    if x.cols > 1 && x.rows > 1 {
                        return multivariate_fit(x, vector(1)?, vals[2].plain_scalar("the polynomial degree")?)
                            .map(|data| column(data, NODIM));
                    }
                }
            }
            let (x, y) = (vector(0)?, vector(1)?);
            let min_len = if matches!(name, "regress" | "ksmooth") { 1 } else { 2 };
            paired_samples(x, y, min_len, name)?;
            match name {
                "regress" => {
                    let degree = vals[2].plain_scalar("the polynomial degree")?;
                    if degree.fract() != 0.0 || !(0.0..x.len() as f64).contains(&degree) {
                        return Err("regress requires a nonnegative degree smaller than the sample count".into());
                    }
                    Ok(column(polynomial_fit(x, y, degree as usize)?, NODIM))
                }
                "ksmooth" => {
                    if !dims_eq(&vals[0].dims(), &vals[2].dims()) {
                        return Err("ksmooth bandwidth must have the same units as x".into());
                    }
                    let bandwidth = vals[2].scalar()?;
                    if !bandwidth.is_finite() || bandwidth <= 0.0 {
                        return Err("ksmooth requires a positive finite bandwidth".into());
                    }
                    let smooth = |query: &f64| {
                        let (mut weighted, mut weights) = (0.0, 0.0);
                        for (&sample, &value) in x.iter().zip(y) {
                            let weight = (-0.5 * ((sample - query) / bandwidth).powi(2)).exp();
                            weighted += weight * value;
                            weights += weight;
                        }
                        weighted / weights
                    };
                    let smoothed = if x.len() >= 256 { x.par_iter().map(smooth).collect() } else { x.iter().map(smooth).collect() };
                    Ok(column(smoothed, vals[1].dims()))
                }
                _ => {
                    let mut data = vec![match name { "cspline" => 1.0, "lspline" => 2.0, _ => 3.0 }];
                    data.extend(spline_second_derivatives(x, y, name)?);
                    Ok(column(data, NODIM))
                }
            }
        }
        "interp" => {
            need(4)?;
            let model = vector(0)?;
            if let Value::Mat(x) = &vals[1] {
                if x.cols > 1 && x.rows > 1 {
                    if !dims_eq(&x.dims, &vals[3].dims()) { return Err("interp query must have the same units as x".into()); }
                    return multivariate_interp(model, x, vector(2)?, vector(3)?, vals[2].dims());
                }
            }
            let (x, y) = (vector(1)?, vector(2)?);
            paired_samples(x, y, 1, name)?;
            if !dims_eq(&vals[1].dims(), &vals[3].dims()) {
                return Err("interp query must have the same units as x".into());
            }
            let dims = vals[2].dims();
            match model {
                [23.0, degree, rest @ ..] => datapack::spline_interp(rest, *degree as usize, &vals[3], dims),
                [24.0, fitted @ ..] if fitted.len() == x.len() => map(&vals[3], dims, |q| linterp_impl(x, fitted, q)),
                [4.0, center, scale, coefficients @ ..] if !coefficients.is_empty() && *scale > 0.0 => {
                    map(&vals[3], dims, |query| {
                        let x = (query - center) / scale;
                        coefficients.iter().rev().fold(0.0, |v, &a| x.mul_add(v, a))
                    })
                }
                [1.0 | 2.0 | 3.0, second @ ..] if second.len() == x.len() && x.len() >= 2 => {
                    check_knots(x, name)?;
                    map(&vals[3], dims, |query| spline_sample(x, y, second, query))
                }
                _ => Err("interp expects a model from cspline, lspline, pspline, or regress".into()),
            }
        }
        "medsmooth" => {
            need(2)?;
            let y = vector(0)?;
            let size = vals[1].plain_scalar("the window size")?;
            if size.fract() != 0.0 || !(1.0..=y.len() as f64).contains(&size) || size as usize % 2 == 0 {
                return Err("medsmooth requires an odd window within the sample count".into());
            }
            if !y.iter().all(|v| v.is_finite()) {
                return Err("medsmooth requires finite samples".into());
            }
            let half = size as usize / 2;
            let mut window = Vec::with_capacity(size as usize);
            let mut smoothed = Vec::with_capacity(y.len());
            for i in 0..y.len() {
                let half = half.min(i).min(y.len() - 1 - i);
                window.clear();
                window.extend_from_slice(&y[i - half..=i + half]);
                let (_, &mut median, _) = window.select_nth_unstable_by(half, f64::total_cmp);
                smoothed.push(median);
            }
            Ok(column(smoothed, vals[0].dims()))
        }
        "expfit" | "pwrfit" | "lnfit" => {
            if vals.len() != 2 && vals.len() != 3 {
                return Err(format!("{name} takes 2 or 3 arguments"));
            }
            if vals.iter().any(|v| !is_dimless(&v.dims())) {
                return Err(format!("{name} requires samples and guesses without units"));
            }
            let (x, y) = (vector(0)?, vector(1)?);
            paired_samples(x, y, 3, name)?;
            let guess = if vals.len() == 3 { Some(vector(2)?) } else { None };
            Ok(column(nonlinear_fit(name, x, y, guess)?, NODIM))
        }
        "col" | "row" => {
            need(2)?;
            let m = mat(&vals[0]);
            let is_col = name == "col";
            let i = axis_index(&vals[1], if is_col { "column" } else { "row" }, if is_col { m.cols } else { m.rows })?;
            let (rows, cols) = if is_col { (m.rows, 1) } else { (1, m.cols) };
            Ok(Value::Mat(Matrix::from_complex(rows, cols, (0..rows*cols).map(|k| if is_col { m.at(k*m.cols+i) } else { m.at(i*m.cols+k) }), m.dims, false)))
        }
        "vlookup" | "hlookup" => {
            need(3)?;
            let m = mat(&vals[1]);
            if !dims_eq(&vals[0].dims(), &m.dims) {
                return Err(format!("units don't match in {name}"));
            }
            let z = vals[0].scalar()?;
            let vertical = name == "vlookup";
            let (axis, limit, count) = if vertical {
                ("column", m.cols, m.rows)
            } else {
                ("row", m.rows, m.cols)
            };
            let index = axis_index(&vals[2], axis, limit)?;
            let tol = env.tol();
            let mut found = Vec::new();
            for i in 0..count {
                let key = if vertical { m.get(i, 0) } else { m.get(0, i) };
                // Use lookup's scale-dependent comparison with the worksheet tolerance.
                let close = z.is_finite() && key.is_finite()
                    && (key - z).abs() <= tol * (1.0 + z.abs().max(key.abs()));
                if key == z || close {
                    let value = if vertical { m.get(i, index) } else { m.get(index, i) };
                    found.push(value);
                }
            }
            if found.is_empty() {
                return Err(format!("no match found in {name}"));
            }
            Ok(column(found, m.dims))
        }
        "lookup" => {
            need(3)?;
            if !dims_eq(&vals[0].dims(), &vals[1].dims()) {
                return Err(format!(
                    "units don't match in lookup: {} and {}",
                    show_dims(&vals[0].dims()),
                    show_dims(&vals[1].dims())
                ));
            }
            let z = vals[0].scalar()?;
            let a = vals[1].to_vec();
            let b = vals[2].to_vec();
            if a.len() != b.len() {
                return Err("lookup requires A and B to have the same length".into());
            }
            let mut found = vec![];
            for (x, y) in a.iter().zip(&b) {
                let tol = 1e-9 * (1.0 + z.abs().max(x.abs()));
                if (*x - z).abs() <= tol {
                    found.push(*y);
                }
            }
            if found.is_empty() {
                return Err("no match found in lookup".into());
            }
            Ok(Value::Mat(Matrix::real_with_range(found.len(), 1, found, vals[2].dims(), false)))
        }
        "match" => {
            need(2)?;
            if !dims_eq(&vals[0].dims(), &vals[1].dims()) {
                return Err(format!(
                    "units don't match in match: {} and {}",
                    show_dims(&vals[0].dims()),
                    show_dims(&vals[1].dims())
                ));
            }
            let z = vals[0].scalar()?;
            let origin = env.origin();
            let m = mat(&vals[1]);
            if m.cols == 1 {
                let mut found = vec![];
                for (k, x) in m.real_data().iter().enumerate() {
                    let tol = 1e-9 * (1.0 + z.abs().max(x.abs()));
                    if (*x - z).abs() <= tol {
                        found.push(k as f64 + origin);
                    }
                }
                if found.is_empty() {
                    return Err("no match found".into());
                }
                Ok(Value::Mat(Matrix::real_with_range(found.len(), 1, found, NODIM, false)))
            } else {
                let mut found = vec![];
                for r in 0..m.rows {
                    for c in 0..m.cols {
                        let x = m.get(r, c);
                        let tol = 1e-9 * (1.0 + z.abs().max(x.abs()));
                        if (x - z).abs() <= tol {
                            found.push(r as f64 + origin);
                            found.push(c as f64 + origin);
                        }
                    }
                }
                if found.is_empty() {
                    return Err("no match found".into());
                }
                Ok(match_coordinates(found))
            }
        }
        "linspace" => {
            need(3)?;
            let a = vals[0].scalar()?;
            let b = vals[1].scalar()?;
            let n = vals[2].plain_scalar("the count")?.clamp(2.0, 1e6) as usize;
            let data = (0..n).map(|k| a + (b - a) * k as f64 / (n - 1) as f64).collect();
            Ok(Value::Mat(Matrix::real_with_range(n, 1, data, vals[0].dims(), false)))
        }
        "logspace" => {
            need(3)?;
            let a = vals[0].plain_scalar("the start exponent")?;
            let b = vals[1].plain_scalar("the end exponent")?;
            let count = vals[2].plain_scalar("the count")?;
            if !(1.0..=1e6).contains(&count) || count.fract() != 0.0 {
                return Err("logspace count must be an integer from 1 to 1000000".into());
            }
            let n = count as usize;
            let mut data = Vec::with_capacity(n);
            data.push(10f64.powf(a));
            for i in 1..n - 1 {
                let t = i as f64 / (n - 1) as f64;
                data.push(10f64.powf((1.0 - t) * a + t * b));
            }
            if n > 1 {
                data.push(10f64.powf(b));
            }
            Ok(column(data, NODIM))
        }
        "pol2xy" | "cyl2xyz" | "sph2xyz" => {
            need(if name == "pol2xy" { 2 } else { 3 })?;
            let radius = vals[0].scalar()?;
            let dims = vals[0].dims();
            let (sin_theta, cos_theta) = vals[1].plain_scalar("theta")?.sin_cos();
            let data = match name {
                "pol2xy" => vec![radius * cos_theta, radius * sin_theta],
                "cyl2xyz" => {
                    if !dims_eq(&dims, &vals[2].dims()) {
                        return Err("units don't match in cyl2xyz".into());
                    }
                    vec![radius * cos_theta, radius * sin_theta, vals[2].scalar()?]
                }
                _ => {
                    let (sin_phi, cos_phi) = vals[2].plain_scalar("phi")?.sin_cos();
                    let projection = radius * sin_phi;
                    vec![projection * cos_theta, projection * sin_theta, radius * cos_phi]
                }
            };
            Ok(column(data, dims))
        }
        "xy2pol" => {
            need(2)?;
            // A matrix has one dimension for all elements, including the angle.
            let x = vals[0].plain_scalar("x")?;
            let y = vals[1].plain_scalar("y")?;
            Ok(column(vec![x.hypot(y), y.atan2(x)], NODIM))
        }
        _ => {
            if let Some(Binding::Val(v)) = env.get_var(name) {
                if vals.len() == 1 {
                    // `a(b)` where `a` is a value: multiplication.
                    return mul(v, &vals[0]);
                }
            }
            Err(format!("{name} is not a known function"))
        }
    }
}

fn identity_data(n: usize) -> Vec<f64> {
    let mut data = vec![0.0; n * n];
    for i in 0..n {
        data[i * n + i] = 1.0;
    }
    data
}

fn euclidean(values: impl Iterator<Item = f64>) -> f64 {
    values.fold(0.0, f64::hypot)
}

fn householder(mut u: Vec<f64>) -> Option<Vec<f64>> {
    let norm = euclidean(u.iter().copied());
    if norm == 0.0 {
        return None;
    }
    for entry in &mut u {
        *entry /= norm;
    }
    u[0] += 1.0f64.copysign(u[0]);
    let norm = euclidean(u.iter().copied());
    for entry in &mut u {
        *entry /= norm;
    }
    Some(u)
}

fn reflect_columns(data: &mut [f64], width: usize, row: usize, first_col: usize, u: &[f64]) {
    for col in first_col..width {
        let twice_dot = 2.0 * u.iter().enumerate().map(|(i, a)| a * data[(row + i) * width + col]).sum::<f64>();
        for (i, a) in u.iter().enumerate() {
            data[(row + i) * width + col] -= twice_dot * a;
        }
    }
}

fn householder_reduce(data: &mut [f64], rows: usize, cols: usize, rhs: &mut [f64], rhs_cols: usize) {
    for i in 0..rows.min(cols) {
        let Some(u) = householder((i..rows).map(|row| data[row * cols + i]).collect()) else { continue };
        reflect_columns(data, cols, i, i, &u);
        reflect_columns(rhs, rhs_cols, i, 0, &u);
        for row in i + 1..rows {
            data[row * cols + i] = 0.0;
        }
    }
}

fn least_squares(mut design: Vec<f64>, rows: usize, cols: usize, y: &[f64]) -> Result<Vec<f64>, String> {
    if rows < cols {
        return Err("least squares requires at least as many samples as coefficients".into());
    }
    let mut rhs = y.to_vec();
    householder_reduce(&mut design, rows, cols, &mut rhs, 1);
    let max_diag = (0..cols).map(|i| design[i * cols + i].abs()).fold(0.0, f64::max);
    let tol = max_diag * f64::EPSILON * rows.max(cols) as f64;
    rhs.truncate(cols);
    for i in (0..cols).rev() {
        let diag = design[i * cols + i];
        if !diag.is_finite() || diag.abs() <= tol {
            return Err("least-squares design matrix has dependent columns".into());
        }
        let tail = (i + 1..cols).map(|j| design[i * cols + j] * rhs[j]).sum::<f64>();
        rhs[i] = (rhs[i] - tail) / diag;
    }
    Ok(rhs)
}

fn matrix_rref(data: &mut [f64], rows: usize, cols: usize, tol: f64) -> usize {
    let mut rank = 0;
    for col in 0..cols {
        let Some(p) = (rank..rows).max_by(|&a, &b| data[a * cols + col].abs().total_cmp(&data[b * cols + col].abs())) else {
            break;
        };
        if data[p * cols + col].abs() <= tol {
            for r in rank..rows {
                data[r * cols + col] = 0.0;
            }
            continue;
        }
        for j in 0..cols {
            data.swap(p * cols + j, rank * cols + j);
        }
        let pivot = data[rank * cols + col];
        for j in col..cols {
            data[rank * cols + j] /= pivot;
        }
        for i in 0..rows {
            if i == rank {
                continue;
            }
            let factor = data[i * cols + col];
            data[i * cols + col] = 0.0;
            for j in col + 1..cols {
                data[i * cols + j] -= factor * data[rank * cols + j];
            }
        }
        rank += 1;
    }
    rank
}

fn matrix_norm(data: &[f64], rows: usize, cols: usize, name: &str) -> f64 {
    match name {
        "conde" => euclidean(data.iter().copied()),
        "condi" => data.chunks_exact(cols).map(|r| r.iter().map(|v| v.abs()).sum()).fold(0.0, f64::max),
        _ => (0..cols).map(|c| (0..rows).map(|r| data[r * cols + c].abs()).sum()).fold(0.0, f64::max),
    }
}

// Assemble combined decomposition factors directly in native storage.
fn assemble_matrix<T: faer::traits::ComplexField>(rows: usize, cols: usize, mut value: impl FnMut(usize,usize)->T) -> faer::Mat<T> {
    let mut out=faer::Mat::zeros(rows,cols);
    for c in 0..cols { for r in 0..rows { out[(r,c)]=value(r,c); } }
    out
}
fn matrix_algorithm_real(name: &str, m: &Matrix) -> Result<Value, String> {
    let (rows,cols)=(m.rows,m.cols);
    if rows==0 || cols==0 || !m.complex_values().all(|z| z.re.is_finite() && z.im.is_finite()) {
        return Err(format!("{name} requires a nonempty finite matrix"));
    }
    if matches!(name,"lu"|"cholesky"|"eigenvals"|"eigenvecs") && rows!=cols { return Err(format!("{name} requires a square matrix")); }
    if matches!(name,"lu"|"qr"|"svd") && !is_dimless(&m.dims) { return Err(format!("{name} requires a dimensionless matrix to combine the factors")); }
    let a=m.as_faer_real().unwrap();
    let output=|a: faer::Mat<f64>,d| Ok(Value::Mat(Matrix::from_faer_real(a,d,false)));
    match name {
        "rank"|"rref" => {
            if m.is_complex() { return Err(format!("{name} requires a real matrix")); }
            let scale=m.real_data().iter().map(|x| x.abs()).fold(0.0,f64::max);
            let scale=if scale==0.0 {1.0} else {scale};
            let mut data:Vec<_>=m.real_data().iter().map(|x| x/scale).collect();
            let rank=matrix_rref(&mut data,rows,cols,f64::EPSILON*rows.max(cols) as f64*8.0);
            if name=="rank" { Ok(Value::num(rank as f64)) } else { Ok(Value::Mat(Matrix::real(rows,cols,data,NODIM))) }
        }
        "lu" => {
            let lu=a.partial_piv_lu();
            let (p,_)=lu.P().arrays();
            output(assemble_matrix(rows,3*cols,|i,j| {
                if j<cols { if p[i]==j {1.0} else {0.0} }
                else if j<2*cols { lu.L()[(i,j-cols)] } else { lu.U()[(i,j-2*cols)] }
            }),NODIM)
        }
        "qr" => {
            let qr=a.qr(); let q=qr.compute_Q(); let r=qr.R();
            output(assemble_matrix(rows,rows+cols,|i,j| if j<rows {q[(i,j)]} else if i<r.nrows() {r[(i,j-rows)]} else {0.0}),NODIM)
        }
        "cholesky" => {
            let tol=f64::EPSILON*rows as f64*8.0*a.norm_max();
            if (0..rows).any(|i| (0..rows).any(|j| (a[(i,j)]-a[(j,i)]).abs()>tol)) { return Err("cholesky requires a symmetric matrix".into()); }
            let c=a.llt(faer::Side::Lower).map_err(|_| "cholesky requires a positive definite matrix")?;
            output(c.L().to_owned(),dims_scale(&m.dims,0.5))
        }
        _ => {
            let svd=a.thin_svd().map_err(|_| "singular value decomposition did not converge")?;
            let k=rows.min(cols);
            let sigma:Vec<_>=(0..k).map(|i| svd.S()[i]).collect();
            if name=="svds" { return Ok(Value::Mat(Matrix::from_faer_real(assemble_matrix(k,1,|i,_| sigma[i]),m.dims,false))); }
            if name=="svd" {
                return output(assemble_matrix(rows+k+cols,k,|i,j| {
                    if i<rows {svd.U()[(i,j)]} else if i<rows+k {if i-rows==j {svd.S()[j]} else {0.0}} else {svd.V()[(i-rows-k,j)]}
                }),NODIM);
            }
            let singular=sigma[k-1]<=f64::EPSILON*rows.max(cols) as f64*8.0*sigma[0];
            if name!="geninv" && singular { return Ok(Value::num(f64::INFINITY)); }
            if name=="cond2" { return Ok(Value::num(sigma[0]/sigma[k-1])); }
            let inverse=svd.pseudoinverse();
            if name=="geninv" { output(inverse,dims_scale(&m.dims,-1.0)) }
            else { Ok(Value::num(matrix_norm(&m.real_data(),rows,cols,name)*matrix_norm(&Matrix::from_faer_real(inverse,NODIM,false).real_data(),cols,rows,name))) }
        }
    }
}

fn matrix_eigen(name:&str,m:&Matrix)->Result<Value,String> {
 let (rows,cols)=(m.rows,m.cols);
 let output=|a,d| Ok(Value::Mat(Matrix::from_faer_complex(a,d,false)));
            let e=if let Some(a)=m.as_faer_real() { a.eigen() } else { m.as_faer_complex().unwrap().eigen() }.map_err(|_| "eigenvalue decomposition did not converge")?;
            let norm=if let Some(a)=m.as_faer_real() {a.norm_max()} else {m.as_faer_complex().unwrap().norm_max()};
            let clean=|x:f64| if (x-x.round()).abs()<=32.0*f64::EPSILON*norm {if x.round()==0.0 {0.0} else {x.round()}} else {x};
            let values:Vec<_>=(0..rows).map(|i| num_complex::Complex64::new(clean(e.S()[i].re),clean(e.S()[i].im))).collect();
            let mut order:Vec<_>=(0..rows).collect();
            order.sort_by(|&i,&j| values[i].re.total_cmp(&values[j].re).then(values[i].im.total_cmp(&values[j].im)));
            if name=="eigenvals" {
                output(assemble_matrix(rows,1,|i,_| values[order[i]]),m.dims)
            } else { output(assemble_matrix(rows,cols,|i,j| e.U()[(i,order[j])]),NODIM) }

}
fn matrix_algorithm(name: &str, m: Matrix) -> Result<Value, String> {
    let (rows,cols)=(m.rows,m.cols);
    if rows==0 || cols==0 || !m.complex_values().all(|z| z.re.is_finite() && z.im.is_finite()) {
        return Err(format!("{name} requires a nonempty finite matrix"));
    }
    if matches!(name,"lu"|"cholesky"|"eigenvals"|"eigenvecs") && rows!=cols { return Err(format!("{name} requires a square matrix")); }
    if matches!(name,"lu"|"qr"|"svd") && !is_dimless(&m.dims) { return Err(format!("{name} requires a dimensionless matrix to combine the factors")); }
    let _parallelism = adaptive_faer(rows, cols);
    if m.as_faer_real().is_some() && !matches!(name,"eigenvals"|"eigenvecs") { return matrix_algorithm_real(name,&m); }
    if matches!(name,"eigenvals"|"eigenvecs") { return matrix_eigen(name,&m); }
    let a=dense(&m);
    let output=|a: faer::Mat<num_complex::Complex64>,d| Ok(Value::Mat(Matrix::from_faer_complex(a,d,false)));
    match name {
        "rank"|"rref" => {
            if m.is_complex() { return Err(format!("{name} requires a real matrix")); }
            let scale=m.real_data().iter().map(|x| x.abs()).fold(0.0,f64::max);
            let scale=if scale==0.0 {1.0} else {scale};
            let mut data:Vec<_>=m.real_data().iter().map(|x| x/scale).collect();
            let rank=matrix_rref(&mut data,rows,cols,f64::EPSILON*rows.max(cols) as f64*8.0);
            if name=="rank" { Ok(Value::num(rank as f64)) } else { Ok(Value::Mat(Matrix::real(rows,cols,data,NODIM))) }
        }
        "lu" => {
            let lu=a.partial_piv_lu();
            let (p,_)=lu.P().arrays();
            output(assemble_matrix(rows,3*cols,|i,j| {
                if j<cols { num_complex::Complex64::new(if p[i]==j {1.0} else {0.0},0.0) }
                else if j<2*cols { lu.L()[(i,j-cols)] } else { lu.U()[(i,j-2*cols)] }
            }),NODIM)
        }
        "qr" => {
            let qr=a.qr(); let q=qr.compute_Q(); let r=qr.R();
            output(assemble_matrix(rows,rows+cols,|i,j| if j<rows {q[(i,j)]} else if i<r.nrows() {r[(i,j-rows)]} else {num_complex::Complex64::new(0.0,0.0)}),NODIM)
        }
        "cholesky" => {
            let tol=f64::EPSILON*rows as f64*8.0*a.norm_max();
            if (0..rows).any(|i| (0..rows).any(|j| (a[(i,j)]-a[(j,i)].conj()).norm()>tol)) { return Err("cholesky requires a symmetric matrix".into()); }
            let c=a.llt(faer::Side::Lower).map_err(|_| "cholesky requires a positive definite matrix")?;
            output(c.L().to_owned(),dims_scale(&m.dims,0.5))
        }
        _ => {
            let svd=a.thin_svd().map_err(|_| "singular value decomposition did not converge")?;
            let k=rows.min(cols);
            let sigma:Vec<_>=(0..k).map(|i| svd.S()[i].re).collect();
            if name=="svds" { return Ok(Value::Mat(Matrix::from_faer_real(assemble_matrix(k,1,|i,_| sigma[i]),m.dims,false))); }
            if name=="svd" {
                return output(assemble_matrix(rows+k+cols,k,|i,j| {
                    if i<rows {svd.U()[(i,j)]} else if i<rows+k {if i-rows==j {svd.S()[j]} else {num_complex::Complex64::new(0.0,0.0)}} else {svd.V()[(i-rows-k,j)]}
                }),NODIM);
            }
            let singular=sigma[k-1]<=f64::EPSILON*rows.max(cols) as f64*8.0*sigma[0];
            if name!="geninv" && singular { return Ok(Value::num(f64::INFINITY)); }
            if name=="cond2" { return Ok(Value::num(sigma[0]/sigma[k-1])); }
            let inverse=svd.pseudoinverse();
            if name=="geninv" { output(inverse,dims_scale(&m.dims,-1.0)) }
            else { Ok(Value::num(matrix_norm(&m.real_data(),rows,cols,name)*matrix_norm(&from_dense(inverse.as_ref(),NODIM).real_data(),cols,rows,name))) }
        }
    }
}

fn paired_samples(x: &[f64], y: &[f64], min_len: usize, name: &str) -> Result<(), String> {
    if x.len() != y.len() || x.len() < min_len {
        return Err(format!("{name} requires vectors of equal length (>= {min_len})"));
    }
    if !x.iter().chain(y).all(|v| v.is_finite()) {
        return Err(format!("{name} requires finite samples"));
    }
    Ok(())
}

fn check_knots(x: &[f64], name: &str) -> Result<(), String> {
    if !x.windows(2).all(|w| w[0] < w[1] && (w[1] - w[0]).is_finite()) {
        return Err(format!("{name} requires strictly increasing knots"));
    }
    Ok(())
}

fn spline_second_derivatives(x: &[f64], y: &[f64], name: &str) -> Result<Vec<f64>, String> {
    check_knots(x, name)?;
    let n = x.len();
    if n == 2 {
        return Ok(vec![0.0; 2]);
    }
    let h: Vec<_> = x.windows(2).map(|w| w[1] - w[0]).collect();
    let slopes: Vec<_> = y.windows(2).zip(&h).map(|(w, h)| (w[1] - w[0]) / h).collect();
    if n == 3 && name != "lspline" {
        return Ok(vec![2.0 * (slopes[1] - slopes[0]) / (h[1] + h[0]); n]);
    }

    // Solve for the interior second derivatives. Express the two endpoints
    // in terms of adjacent interior derivatives using the boundary conditions.
    let last = n - 2;
    let (a, b, c, d) = match name {
        "cspline" => (1.0 + h[0] / h[1], -h[0] / h[1],
            1.0 + h[last] / h[last - 1], -h[last] / h[last - 1]),
        "pspline" => (1.0, 0.0, 1.0, 0.0),
        _ => (0.0, 0.0, 0.0, 0.0),
    };
    let (mut diagonal, mut upper, mut second) = (vec![0.0; n], vec![0.0; n], vec![0.0; n]);
    for i in 1..=last {
        let lower = h[i - 1];
        diagonal[i] = 2.0 * (lower + h[i]);
        upper[i] = h[i];
        second[i] = 6.0 * (slopes[i] - slopes[i - 1]);
        if i == 1 {
            diagonal[i] += lower * a;
            upper[i] += lower * b;
        }
        if i == last {
            diagonal[i] += h[i] * c;
            upper[i] = 0.0;
        }
        if i > 1 {
            let lower = if i == last { lower + h[i] * d } else { lower };
            let ratio = lower / diagonal[i - 1];
            diagonal[i] -= ratio * upper[i - 1];
            second[i] -= ratio * second[i - 1];
        }
    }
    for i in (1..=last).rev() {
        second[i] = (second[i] - upper[i] * second[i + 1]) / diagonal[i];
    }
    second[0] = a * second[1] + b * second[2];
    second[n - 1] = c * second[last] + d * second[last - 1];
    if !second.iter().all(|v| v.is_finite()) {
        return Err(format!("{name} could not calculate finite spline coefficients"));
    }
    Ok(second)
}

fn spline_sample(x: &[f64], y: &[f64], second: &[f64], query: f64) -> f64 {
    let i = x.partition_point(|&knot| knot <= query).saturating_sub(1).min(x.len() - 2);
    let h = x[i + 1] - x[i];
    let t = (query - x[i]) / h;
    let s = 1.0 - t;
    s * y[i] + t * y[i + 1]
        + ((s * s * s - s) * second[i] + (t * t * t - t) * second[i + 1]) * h * h / 6.0
}

// Enumerate all monomials with total degree <= k, including cross terms.
fn polynomial_powers(d: usize, k: usize) -> Vec<Vec<usize>> {
    fn visit(d: usize, left: usize, prefix: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if d == 0 { out.push(prefix.clone()); return; }
        for power in 0..=left {
            prefix.push(power);
            visit(d - 1, left - power, prefix, out);
            prefix.pop();
        }
    }
    let mut out = Vec::new();
    visit(d, k, &mut Vec::new(), &mut out);
    out
}

fn multivariate_fit(x: &Matrix, y: &[f64], degree: f64) -> Result<Vec<f64>, String> {
    if !degree.is_finite() || degree.fract() != 0.0 || degree < 0.0 || degree >= x.rows as f64 {
        return Err("regress requires a nonnegative degree smaller than the sample count".into());
    }
    if x.rows != y.len() || x.is_complex() || !y.iter().all(|v| v.is_finite()) || !x.real_data().iter().all(|v| v.is_finite()) {
        return Err("regress requires finite real samples and one y per row".into());
    }
    // Bound the basis size before enumerating it.
    let mut terms = 1usize;
    for i in 1..=degree as usize {
        terms = terms.checked_mul(x.cols + i).ok_or("regress basis too large")? / i;
        if terms > x.rows { return Err("regress needs at least as many samples as polynomial terms".into()); }
    }
    let powers = polynomial_powers(x.cols, degree as usize);
    let mut model = vec![5.0, x.cols as f64, degree];
    for j in 0..x.cols {
        let lo = (0..x.rows).map(|i| x.get(i,j)).fold(f64::INFINITY, f64::min);
        let hi = (0..x.rows).map(|i| x.get(i,j)).fold(f64::NEG_INFINITY, f64::max);
        let center = lo * 0.5 + hi * 0.5;
        model.extend([center, if lo == hi { 1.0 } else { (hi-center).max(center-lo) }]);
    }
    let mut design = Vec::new();
    for i in 0..x.rows {
        for powers in &powers {
            design.push(powers.iter().enumerate().map(|(j,&p)| ((x.get(i,j)-model[3+2*j])/model[4+2*j]).powi(p as i32)).product());
        }
    }
    model.extend(least_squares(design, x.rows, powers.len(), y)?);
    Ok(model)
}

fn multivariate_interp(model: &[f64], x: &Matrix, y: &[f64], query: &[f64], dims: Dims) -> Result<Value, String> {
    let d = x.cols;
    if x.rows != y.len() || query.len() != d || !query.iter().all(|v| v.is_finite()) {
        return Err("interp requires one query coordinate per predictor and one y per row".into());
    }
    if model.len() < 3+2*d || model[0] != 5.0 || model[1] != d as f64 || !model[2].is_finite() || model[2] < 0.0 || model[2].fract() != 0.0 || model[2] >= x.rows as f64 {
        return Err("interp expects a multivariate regress model".into());
    }
    let powers = polynomial_powers(d, model[2] as usize);
    if model.len() != 3+2*d+powers.len() || (0..d).any(|j| !model[4+2*j].is_finite() || model[4+2*j] <= 0.0) {
        return Err("invalid multivariate regress model".into());
    }
    let value = powers.iter().zip(&model[3+2*d..]).map(|(powers, &a)| {
        a * powers.iter().enumerate().map(|(j,&p)| ((query[j]-model[3+2*j])/model[4+2*j]).powi(p as i32)).product::<f64>()
    }).sum();
    Ok(Value::Num(value, dims))
}

fn polynomial_fit(x: &[f64], y: &[f64], degree: usize) -> Result<Vec<f64>, String> {
    let min = x.iter().copied().fold(f64::INFINITY, f64::min);
    let max = x.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let center = min * 0.5 + max * 0.5;
    let scale = if min == max { 1.0 } else { (max - center).max(center - min) };
    let cols = degree + 1;
    let mut design = Vec::with_capacity(x.len() * cols);
    for &value in x {
        let normalized = (value - center) / scale;
        let mut power = 1.0;
        for _ in 0..cols {
            design.push(power);
            power *= normalized;
        }
    }
    let mut model = vec![4.0, center, scale];
    model.extend(least_squares(design, x.len(), cols, y)?);
    Ok(model)
}

fn nonlinear_fit(name: &str, x: &[f64], y: &[f64], guess: Option<&[f64]>) -> Result<Vec<f64>, String> {
    let min = x.iter().copied().fold(f64::INFINITY, f64::min);
    let max = x.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if !x.iter().any(|&v| min < v && v < max) {
        return Err(format!("{name} needs at least three distinct x values"));
    }
    if name == "pwrfit" && min < 0.0 {
        return Err("pwrfit needs nonnegative x values for a real exponent".into());
    }
    let basis = |x: f64, b: f64| match name {
        "expfit" => (b * x).exp(),
        "pwrfit" => x.powf(b),
        _ => (x + b).ln(),
    };
    let residuals = |p: &[f64]| -> Result<Vec<f64>, String> {
        let [a, b, c] = *p else { return Err(format!("{name} needs three parameters")); };
        let residual: Vec<_> = x.iter().zip(y).map(|(&x, &y)| a.mul_add(basis(x, b), c) - y).collect();
        if residual.iter().all(|v| v.is_finite()) {
            Ok(residual)
        } else {
            Err(format!("{name} parameters are outside the real-valued domain"))
        }
    };
    if let Some(guess) = guess {
        if guess.len() != 3 || !guess.iter().all(|v| v.is_finite()) {
            return Err(format!("{name} needs a finite three-element guess"));
        }
        let (parameters, cost, _, _) = levenberg_marquardt(guess.to_vec(), 300, residuals)?;
        return if cost.is_finite() { Ok(parameters) } else { Err(format!("{name} residuals overflowed")) };
    }

    // At a fixed b, least squares gives a and c. Try several b values on
    // the scale of the data before refining all three parameters by LM.
    let span = max - min;
    let candidates: Vec<_> = match name {
        "expfit" => [-4.0, -2.0, -1.0, -0.5, 0.5, 1.0, 2.0, 4.0].map(|k| k / span).into(),
        "pwrfit" => vec![-4.0, -2.0, -1.0, -0.5, 0.5, 1.0, 2.0, 4.0],
        _ => [0.01, 0.1, 0.5, 1.0, 3.0, 10.0].map(|k| -min + k * span).into(),
    };
    let mut best = None;
    for b in candidates {
        let design: Vec<_> = x.iter().flat_map(|&x| [basis(x, b), 1.0]).collect();
        if !design.iter().all(|v| v.is_finite()) {
            continue;
        }
        let Ok(linear) = least_squares(design, x.len(), 2, y) else { continue };
        let Ok((params, cost, max_r, _)) = levenberg_marquardt(vec![linear[0], b, linear[1]], 300, residuals) else {
            continue;
        };
        if cost.is_finite() && best.as_ref().is_none_or(|(_, previous)| cost < *previous) {
            best = Some((params, cost));
        }
        if max_r < 1e-12 && best.is_some() {
            break;
        }
    }
    best.map(|(params, _)| params).ok_or_else(|| format!("{name} could not find a finite fit"))
}

fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

fn lcm_u64(a: u64, b: u64) -> u64 {
    if a == 0 || b == 0 { 0 } else { (a / gcd_u64(a, b)) * b }
}

/// Faer partial-pivot LU solve for `A X = B` (`A` is `n × n`, `B` is `n × m_cols`).
fn solve_linear_sys(a: &[f64], b: &[f64], n: usize, m_cols: usize) -> Result<Vec<f64>, String> {
    let _parallelism = adaptive_faer(n, n);
    let lu=faer::Mat::from_fn(n,n,|i,j| a[i*n+j]).partial_piv_lu();
    if (0..n).any(|i| lu.U()[(i,i)].abs()<1e-300) { return Err("matrix is singular".into()); }
    Ok(real_data(lu.solve(faer::Mat::from_fn(n,m_cols,|i,j| b[i*m_cols+j])).as_ref()))
}

/// Spectral norm: largest singular value, without forming a Gram matrix.
fn spectral_norm(m: &Matrix) -> f64 {
    let _parallelism = adaptive_faer(m.rows, m.cols);
    if m.rows.min(m.cols)==0 { return 0.0; }
    if m.is_complex() {
        dense(m).singular_values().map(|s| s[0]).unwrap_or(f64::NAN)
    } else {
        dense_real(m).singular_values().map(|s| s[0]).unwrap_or(f64::NAN)
    }
}

/// Real polynomial roots for `c[0] + c[1]*x + ... + c[n]*x^n = 0`.
fn polyroots_impl(coeffs: &[f64]) -> Result<Vec<Complex>, String> {
    if coeffs.iter().any(|c| !c.is_finite()) {
        return Err("polyroots requires finite coefficients".into());
    }
    let n = coeffs.iter().rposition(|&c| c != 0.0).filter(|&n| n > 0)
        .ok_or("polyroots requires a polynomial of degree >= 1")?;
    let first = coeffs.iter().position(|&c| c != 0.0).unwrap();
    let mut out = vec![Complex::default(); first];
    out.extend(nonzero_polyroots(&coeffs[first..=n])?);
    out.sort_by(|a, b| a.re.total_cmp(&b.re).then(a.im.total_cmp(&b.im)));
    Ok(out)
}

fn nonzero_polyroots(coeffs: &[f64]) -> Result<Vec<Complex>, String> {
    let n = coeffs.len() - 1;
    let lead = coeffs[n];
    if n == 0 {
        return Ok(vec![]);
    }
    if n == 1 {
        return Ok(vec![Complex::new(-coeffs[0] / lead, 0.0)]);
    }
    if n == 2 {
        let scale = coeffs.iter().map(|x| x.abs()).fold(0.0, f64::max);
        let (c0, c1, c2) = (coeffs[0] / scale, coeffs[1] / scale, lead / scale);
        let disc = c1.mul_add(c1, -4.0 * c2 * c0);
        if disc < 0.0 {
            let re = -0.5 * (c1 / c2);
            let im = 0.5 * (-disc).sqrt() / c2.abs();
            return Ok(vec![Complex::new(re, -im), Complex::new(re, im)]);
        }
        let q = -0.5 * (c1 + disc.sqrt().copysign(c1));
        if q == 0.0 {
            return Ok(vec![Complex::default(); 2]);
        }
        return Ok(vec![Complex::new(q / c2, 0.0), Complex::new(c0 / q, 0.0)]);
    }
    // Scale the variable before applying Durand–Kerner to the monic polynomial.
    let log_lead = lead.abs().ln();
    let log_scale = coeffs[..n].iter().enumerate()
        .map(|(i, c)| (c.abs().ln() - log_lead) / (n - i) as f64)
        .fold(f64::NEG_INFINITY, f64::max);
    let scale = log_scale.exp();
    if !scale.is_finite() || scale == 0.0 {
        return Err("polyroots coefficients are outside the numeric range".into());
    }
    let a: Vec<_> = coeffs[..n].iter().enumerate().map(|(i, c)| {
        let magnitude = (c.abs().ln() - log_lead - (n - i) as f64 * log_scale).exp();
        magnitude.copysign(c.signum() * lead.signum())
    }).collect();
    let polynomial = |z: Complex| a.iter().rev().fold(Complex::ONE, |p, &coefficient| {
        p * z + Complex::new(coefficient, 0.0)
    });
    let mut roots: Vec<_> = (0..n)
        .map(|k| {
            let angle = std::f64::consts::TAU * k as f64 / n as f64 + 0.137;
            Complex::new(1.5 * angle.cos(), 1.5 * angle.sin())
        })
        .collect();
    for _ in 0..800 {
        let mut max_step = 0.0f64;
        for i in 0..n {
            let z = roots[i];
            let p = polynomial(z);
            if p.abs() == 0.0 {
                continue;
            }
            let denom = roots.iter().enumerate().filter(|(j, _)| *j != i)
                .fold(Complex::ONE, |product, (_, &other)| product * (z - other));
            let delta = if denom.abs() == 0.0 { Complex::new(1e-10, 1e-10) } else { p / denom };
            roots[i] = z - delta;
            max_step = max_step.max(delta.abs());
        }
        if max_step < 1e-13 {
            break;
        }
    }
    for z in &mut roots {
        let magnitude = a.iter().rev().fold(1.0, |p, &c| p * z.abs() + c.abs());
        let residual = polynomial(*z).abs();
        if !residual.is_finite() || residual > 1e-8 * magnitude {
            return Err("polyroots iteration did not converge".into());
        }
        // Remove roundoff around truly real roots while retaining resolvable pairs.
        if z.im.abs() <= 1e-10 * z.re.abs().max(1.0) {
            z.im = 0.0;
        }
        *z = z.scale(scale);
    }
    Ok(roots)
}

fn linterp_impl(vx: &[f64], vy: &[f64], xq: f64) -> f64 {
    let i = if xq <= vx[0] {
        0
    } else if xq >= vx[vx.len() - 1] {
        vx.len() - 2
    } else {
        vx.partition_point(|&x| x <= xq).saturating_sub(1).min(vx.len() - 2)
    };
    vy[i] + (xq - vx[i]) * (vy[i + 1] - vy[i]) / (vx[i + 1] - vx[i])
}

fn collect_constraint_residuals(e: &Expr, env: &Env, out: &mut Vec<f64>) -> Result<(), String> {
    match e {
        Expr::Cmp("∧", a, b) => {
            collect_constraint_residuals(a, env, out)?;
            collect_constraint_residuals(b, env, out)?;
            Ok(())
        }
        Expr::Cmp(o @ ("==" | "<=" | "<" | ">=" | ">"), a, b) => {
            let va = eval(a, env)?;
            let vb = eval(b, env)?;
            if !dims_eq(&va.dims(), &vb.dims()) {
                return Err(format!(
                    "units don't match in constraint: {} and {}",
                    show_dims(&va.dims()),
                    show_dims(&vb.dims())
                ));
            }
            let av = va.to_vec();
            let bv = vb.to_vec();
            let len = av.len().max(bv.len());
            if av.len() != 1 && bv.len() != 1 && av.len() != bv.len() {
                return Err("constraint sides have incompatible sizes".into());
            }
            for k in 0..len {
                let x = *av.get(k).or(av.first()).unwrap_or(&0.0);
                let y = *bv.get(k).or(bv.first()).unwrap_or(&0.0);
                let d = x - y;
                match *o {
                    "==" => out.push(d),
                    "<=" | "<" => out.push(d.max(0.0)),
                    ">=" | ">" => out.push((-d).max(0.0)),
                    _ => unreachable!(),
                }
            }
            Ok(())
        }
        Expr::Paren(x) => collect_constraint_residuals(x, env, out),
        other => {
            let v = eval(other, env)?;
            out.extend(v.to_vec());
            Ok(())
        }
    }
}

/// Signed margins for COBYLA, whose feasible region is margin >= 0.
fn constraint_margins(e: &Expr, env: &Env, out: &mut Vec<f64>) -> Result<(), String> {
    match e {
        Expr::Paren(e) => constraint_margins(e, env, out),
        Expr::Cmp("?",a,b) => { constraint_margins(a,env,out)?; constraint_margins(b,env,out) },
        Expr::Cmp(op @ ("==" | "<=" | "<" | ">=" | ">"),a,b) => {
            let a=eval(a,env)?; let b=eval(b,env)?;
            if !dims_eq(&a.dims(), &b.dims()) { return Err("constraint units don't match".into()); }
            let av=a.to_vec(); let bv=b.to_vec();
            if av.len()!=1 && bv.len()!=1 && av.len()!=bv.len() { return Err("constraint sizes don't match".into()); }
            for i in 0..av.len().max(bv.len()) {
                let d=av[i.min(av.len()-1)]-bv[i.min(bv.len()-1)];
                match *op { "==" => { out.push(d); out.push(-d); }, "<=" | "<" => out.push(-d), _ => out.push(d) }
            }
            Ok(())
        },
        _ => { for d in eval(e,env)?.to_vec() { out.push(d); out.push(-d); } Ok(()) }
    }
}

fn residual_cost(r: &[f64]) -> (f64, f64) {
    let s = r.iter().map(|v| v * v).sum::<f64>();
    let max_r = r.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
    (0.5 * s, max_r)
}

fn integrate_gk15(
    a: f64,
    b: f64,
    tol: f64,
    f: &mut dyn FnMut(f64) -> Result<f64, String>,
) -> Result<f64, String> {
    if a.is_nan() || b.is_nan() || (a == b && a.is_infinite()) {
        return Err("integration requires valid bounds".into());
    }
    if a == b { return Ok(0.0); }
    let (a, b, sign) = if a < b { (a, b, 1.0) } else { (b, a, -1.0) };
    if a.is_infinite() || b.is_infinite() {
        let value = integrate_gk15(0.0, 1.0, tol, &mut |t| {
            let (x, jacobian) = if a.is_infinite() && b.is_infinite() {
                let u = 2.0 * t - 1.0;
                let d = 1.0 - u * u;
                (u / d, 2.0 * (1.0 + u * u) / (d * d))
            } else {
                let d = 1.0 - t;
                (if b.is_infinite() { a + t / d } else { b - t / d }, 1.0 / (d * d))
            };
            Ok(f(x)? * jacobian)
        })?;
        return Ok(sign * value);
    }
    // quadrature accepts Fn; interior mutability preserves evaluator errors.
    let f = std::cell::RefCell::new(f);
    let error = std::cell::RefCell::new(None);
    let result = quadrature::integrate(|x| {
        if error.borrow().is_some() { return 0.0; }
        match f.borrow_mut()(x) {
            Ok(y) if y.is_finite() => y,
            Ok(_) => { *error.borrow_mut() = Some("integration encountered a non-finite value".into()); 0.0 }
            Err(e) => { *error.borrow_mut() = Some(e); 0.0 }
        }
    }, a, b, tol);
    if let Some(e) = error.into_inner() { return Err(e); }
    if !result.integral.is_finite() || !result.error_estimate.is_finite()
        || result.error_estimate > tol * (1.0 + result.integral.abs()) {
        return adaptive_gk15(a, b, tol, &mut **f.borrow_mut(), 24).map(|v| sign*v);
    }
    Ok(sign * result.integral)
}

// Embedded Gauss 7 / Kronrod 15 rule; subdivide only where the error requires it.
fn adaptive_gk15(a:f64,b:f64,tol:f64,f:&mut dyn FnMut(f64)->Result<f64,String>,depth:usize)->Result<f64,String>{
    const X:[f64;8]=[0.9914553711208126,0.9491079123427585,0.8648644233597691,0.7415311855993945,0.5860872354676911,0.4058451513773972,0.2077849550078985,0.];
    const K:[f64;8]=[0.02293532201052922,0.06309209262997855,0.1047900103222502,0.1406532597155259,0.1690047266392679,0.1903505780647854,0.2044329400752989,0.2094821410847278];
    const G:[f64;4]=[0.1294849661688697,0.2797053914892766,0.3818300505051189,0.4179591836734694];
    let mid=a+(b-a)*0.5;let h=(b-a)*0.5;let y=f(mid)?;let mut k=K[7]*y;let mut g=G[3]*y;
    for i in 0..7 {let y=f(mid-h*X[i])?+f(mid+h*X[i])?;k+=K[i]*y;if i%2==1 {g+=G[i/2]*y;}}
    k*=h;g*=h;
    if !k.is_finite(){return Err("integration encountered a non-finite value".into());}
    if (k-g).abs()<=tol*(1.+k.abs()){return Ok(k);}
    if depth==0 {return Err("integration did not converge".into());}
    Ok(adaptive_gk15(a,mid,tol/2.,f,depth-1)?+adaptive_gk15(mid,b,tol/2.,f,depth-1)?)
}

fn levenberg_marquardt(
    x: Vec<f64>, max_iters: usize,
    eval_res: impl Fn(&[f64]) -> Result<Vec<f64>, String>,
) -> Result<(Vec<f64>, f64, f64, bool), String> {
    use nalgebra::{DVector, DMatrix, Dyn, Owned};
    use levenberg_marquardt::{LeastSquaresProblem, LevenbergMarquardt};
    let r0 = eval_res(&x)?;
    let (cost0, max0) = residual_cost(&r0);
    let m = r0.len();
    struct Problem<F> {
        x: DVector<f64>,
        f: F,
        m: usize,
        best: std::cell::RefCell<(Vec<f64>, f64, f64)>,
    }
    impl<F: Fn(&[f64]) -> Result<Vec<f64>, String>> LeastSquaresProblem<f64, Dyn, Dyn> for Problem<F> {
        type ResidualStorage = Owned<f64, Dyn>;
        type JacobianStorage = Owned<f64, Dyn, Dyn>;
        type ParameterStorage = Owned<f64, Dyn>;
        fn set_params(&mut self, x: &DVector<f64>) { self.x = x.clone(); }
        fn params(&self) -> DVector<f64> { self.x.clone() }
        fn residuals(&self) -> Option<DVector<f64>> {
            let out_len = self.m.max(self.x.len());
            if let Ok(mut r) = (self.f)(self.x.as_slice()) {
                if r.len() == self.m && r.iter().all(|v| v.is_finite()) {
                    let (cost, max) = residual_cost(&r);
                    let mut best = self.best.borrow_mut();
                    if cost < best.1 {
                        *best = (self.x.as_slice().to_vec(), cost, max);
                    }
                    // MINPACK requires at least as many residuals as parameters.
                    r.resize(out_len, 0.0);
                    return Some(DVector::from_vec(r));
                }
            }
            // Penalize out-of-domain or non-finite trial steps instead of aborting MINPACK.
            Some(DVector::from_element(out_len, 1e50))
        }
        fn jacobian(&self) -> Option<DMatrix<f64>> {
            let base = (self.f)(self.x.as_slice()).ok()?;
            if base.len() != self.m || !base.iter().all(|v| v.is_finite()) {
                return None;
            }
            let mut jac = DMatrix::zeros(self.m.max(self.x.len()), self.x.len());
            for j in 0..self.x.len() {
                let h = 1e-7 * self.x[j].abs().max(1.0);
                let mut p = self.x.clone();
                let mut mv = self.x.clone();
                p[j] += h;
                mv[j] -= h;
                let rp = (self.f)(p.as_slice());
                let rm = (self.f)(mv.as_slice());
                for i in 0..self.m {
                    let d = match (&rp, &rm) {
                        (Ok(p), Ok(m)) if p.len() == self.m && m.len() == self.m => (p[i] - m[i]) / (2.0 * h),
                        (Ok(p), _) if p.len() == self.m => (p[i] - base[i]) / h,
                        (_, Ok(m)) if m.len() == self.m => (base[i] - m[i]) / h,
                        _ => 0.0,
                    };
                    jac[(i, j)] = if d.is_finite() { d } else { 0.0 };
                }
            }
            Some(jac)
        }
    }
    let problem = Problem {
        x: DVector::from_vec(x.clone()),
        f: &eval_res,
        m,
        best: std::cell::RefCell::new((x, cost0, max0)),
    };
    let (result, report) = LevenbergMarquardt::new().with_tol(1e-12).with_patience(max_iters.max(1)).minimize(problem);
    let (mut best_x, mut best_cost, mut best_max) = result.best.into_inner();
    let mut final_valid = false;
    if let Ok(r) = eval_res(result.x.as_slice()) {
        if r.len() == m && r.iter().all(|v| v.is_finite()) {
            final_valid = true;
            let (c, mr) = residual_cost(&r);
            if c <= best_cost {
                best_x = result.x.as_slice().to_vec();
                best_cost = c;
                best_max = mr;
            }
        }
    }
    Ok((best_x, best_cost, best_max, report.termination.was_successful() && final_valid))
}

fn nelder_mead(
    start: &[f64], start_cost: f64, obj: impl Fn(&[f64]) -> f64,
    max_iters: usize, target: Option<f64>,
) -> (Vec<f64>, f64) {
    let n = start.len();
    let mut simp: Vec<(Vec<f64>, f64)> = Vec::with_capacity(n + 1);
    simp.push((start.to_vec(), start_cost));
    for j in 0..n {
        let mut v = start.to_vec();
        v[j] += if v[j].abs() > 1e-3 { 0.05 * v[j] } else { 0.05 * (j as f64 + 1.0) };
        let c = obj(&v);
        simp.push((v, c));
    }
    for _ in 0..max_iters {
        simp.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        if target.is_some_and(|target| simp[0].1 < target) {
            break;
        }
        if simp[1..].iter().all(|(point, _)| {
            point.iter().zip(&simp[0].0).all(|(a, b)| (a - b).abs() <= 1e-10 * b.abs().max(1.0))
        }) {
            break;
        }
        let mut cent = vec![0.0; n];
        for i in 0..n {
            for j in 0..n {
                cent[j] += simp[i].0[j];
            }
        }
        for j in 0..n {
            cent[j] /= n as f64;
        }
        let worst = &simp[n].0;
        let xr: Vec<f64> = (0..n).map(|j| cent[j] + (cent[j] - worst[j])).collect();
        let fr = obj(&xr);
        if fr < simp[n - 1].1 && fr >= simp[0].1 {
            simp[n] = (xr, fr);
        } else if fr < simp[0].1 {
            let xe: Vec<f64> = (0..n).map(|j| cent[j] + 2.0 * (xr[j] - cent[j])).collect();
            let fe = obj(&xe);
            simp[n] = if fe < fr { (xe, fe) } else { (xr, fr) };
        } else {
            let (endpoint, threshold) = if fr < simp[n].1 { (&xr[..], fr) } else { (&worst[..], simp[n].1) };
            let xc: Vec<f64> = (0..n).map(|j| cent[j] + 0.5 * (endpoint[j] - cent[j])).collect();
            let fc = obj(&xc);
            if fc < threshold {
                simp[n] = (xc, fc);
            } else {
                let b = simp[0].0.clone();
                for i in 1..=n {
                    for j in 0..n {
                        simp[i].0[j] = b[j] + 0.5 * (simp[i].0[j] - b[j]);
                    }
                    simp[i].1 = obj(&simp[i].0);
                }
            }
        }
    }
    simp.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    simp.swap_remove(0)
}

fn optimize(args: &[Expr], env: &Env, maximize: bool) -> Result<Value, String> {
    let [expr, vars @ ..] = args else { return Err("optimization requires an objective and guess variables".into()); };
    if vars.is_empty() {
        return Err("optimization requires at least one guess variable".into());
    }
    let mut names = Vec::with_capacity(vars.len());
    let mut dims = Vec::with_capacity(vars.len());
    let mut start = Vec::with_capacity(vars.len());
    for var in vars {
        let name = bound_var(var)?;
        if names.contains(&name) {
            return Err(format!("duplicate optimization variable {name}"));
        }
        let value = eval(var, env)?;
        let guess = value.scalar()?;
        if !guess.is_finite() {
            return Err(format!("guess for {name} must be finite"));
        }
        names.push(name);
        dims.push(value.dims());
        start.push(guess);
    }
    if dims.iter().any(|dim| !dims_eq(dim, &dims[0])) {
        return Err("optimization result variables must have matching units".into());
    }
    let objective = if let Some(name) = unwrap_var_name(expr).filter(|n| env.get_func(n).is_some()) {
        Expr::Call(name.into(), vars.to_vec())
    } else {
        expr.clone()
    };
    let sign = if maximize { -1.0 } else { 1.0 };
    let constraints = env.solve_constraints.as_deref().unwrap_or(&[]);
    let assess = |point: &[f64]| -> Result<(f64, f64, f64), String> {
        let mut local = env.clone();
        local.solve_constraints = None;
        for ((name, &dims), &value) in names.iter().zip(&dims).zip(point) {
            local.vars.insert(name.clone(), Binding::Val(Value::Num(value, dims)));
        }
        let raw = eval(&objective, &local)?.scalar()? * sign;
        let mut violations = Vec::new();
        for constraint in constraints {
            collect_constraint_residuals(constraint, &local, &mut violations)?;
        }
        let (cost, max) = residual_cost(&violations);
        if raw.is_finite() && cost.is_finite() {
            Ok((raw, cost, max))
        } else {
            Err("objective or constraints have no finite value".into())
        }
    };
    if !constraints.is_empty() {
        let margins = |point: &[f64]| -> Result<Vec<f64>,String> {
            let mut local=env.clone(); local.solve_constraints=None;
            for ((name,&dim),&x) in names.iter().zip(&dims).zip(point) {
                local.vars.insert(name.clone(),Binding::Val(Value::Num(x,dim)));
            }
            let mut out=Vec::new();
            for e in constraints { constraint_margins(e,&local,&mut out)?; }
            Ok(out)
        };
        let count=margins(&start)?.len();
        let cons: Vec<_>=(0..count).map(|i| {
            let margins=&margins;
            move |x: &[f64], _: &mut ()| margins(x).ok().and_then(|v| v.get(i).copied()).unwrap_or(-1e100)
        }).collect();
        let result=cobyla::minimize(
            |x: &[f64], _: &mut ()| assess(x).map_or(1e100, |v| v.0),
            &start, &vec![(f64::NEG_INFINITY,f64::INFINITY);start.len()], &cons, (),
            10000, cobyla::RhoBeg::All(0.5),
            Some(cobyla::StopTols { xtol_abs: vec![1e-10;start.len()], ..Default::default() }),
        );
        let point=match result { Ok((_,x,_)) | Err((_,x,_)) => x };
        if assess(&point).is_ok_and(|(_,_,r)| r <= env.tol().clamp(1e-10,1e-8)) {
            return if point.len()==1 { Ok(Value::Num(point[0],dims[0])) }
            else { Ok(Value::Mat(Matrix::real_with_range(point.len(),1,point,dims[0],false))) };
        }
    }
    let scale = assess(&start).map_or(1.0, |(value, _, _)| value.abs().max(1.0));
    let mut penalty = if constraints.is_empty() { 0.0 } else { 10.0 };
    let passes = if constraints.is_empty() { 1 } else { 8 };
    let mut point = start;
    for _ in 0..passes {
        let objective = |x: &[f64]| {
            assess(x).map_or(1e300, |(value, cost, _)| {
                let score = value / scale + penalty * cost;
                if score.is_finite() { score } else { 1e300 }
            })
        };
        point = nelder_mead(&point, objective(&point), objective, 1000, None).0;
        penalty *= 100.0;
        if let Ok((_, _, residual)) = assess(&point) {
            if residual <= env.tol().clamp(1e-10, 1e-8) {
                if point.len() == 1 {
                    return Ok(Value::Num(point[0], dims[0]));
                }
                return Ok(Value::Mat(Matrix::real_with_range(point.len(), 1, point, dims[0], false)));
            }
        }
    }
    Err("optimization did not find a feasible point".into())
}

/// Numerical solver for `Given` ... `Find(...)` / `Minerr(...)` blocks.
fn solve_block(args: &[Expr], env: &Env, is_minerr: bool) -> Result<Value, String> {
    let constraints = env
        .solve_constraints
        .as_ref()
        .ok_or_else(|| "Find/Minerr must follow a Given block".to_string())?;
    if args.is_empty() {
        return Err("Find/Minerr requires at least one variable".into());
    }
    struct VarSlot {
        name: String,
        offset: usize,
        len: usize,
        dims: Dims,
        shape: Option<(usize, usize)>,
        elem_idx: Option<(usize, usize)>,
    }
    let origin = env.origin().round() as i64;
    let mut slots = Vec::with_capacity(args.len());
    let mut x0 = Vec::new();
    for a in args {
        if let Expr::Index(base, idx_exprs) = a {
            let name = bound_var(base)?;
            let mat = match env.get_var(&name) {
                Some(Binding::Val(Value::Mat(m))) if !m.is_complex() => m,
                Some(Binding::Val(Value::Mat(_))) => return Err(format!("{name} must be a real matrix")),
                Some(Binding::Val(Value::Num(..))) => {
                    return Err(format!("{name} is a scalar, not a vector/matrix"));
                }
                _ => return Err(format!("guess value for {name} is not defined")),
            };
            if idx_exprs.is_empty() || idx_exprs.len() > 2 {
                return Err("Find index must have 1 or 2 indices".into());
            }
            let r_raw = eval(&idx_exprs[0], env)?.plain_scalar("index")?.round() as i64 - origin;
            let c_raw = if idx_exprs.len() == 2 {
                eval(&idx_exprs[1], env)?.plain_scalar("index")?.round() as i64 - origin
            } else {
                0
            };
            if r_raw < 0 || c_raw < 0 {
                return Err("index out of bounds".into());
            }
            let (ri, ci) = (r_raw as usize, c_raw as usize);
            if ri >= mat.rows || ci >= mat.cols {
                return Err(format!("guess value for {name}[{r_raw}] is out of bounds"));
            }
            let offset = x0.len();
            x0.push(mat.real_data()[ri * mat.cols + ci]);
            slots.push(VarSlot {
                name,
                offset,
                len: 1,
                dims: mat.dims,
                shape: None,
                elem_idx: Some((ri, ci)),
            });
            continue;
        }
        let name = bound_var(a)?;
        let val = match env.get_var(&name) {
            Some(Binding::Val(v)) => v,
            _ => return Err(format!("guess value for {name} is not defined")),
        };
        let offset = x0.len();
        match val {
            Value::Num(v, d) => {
                x0.push(*v);
                slots.push(VarSlot { name, offset, len: 1, dims: *d, shape: None, elem_idx: None });
            }
            Value::Mat(m) if !m.is_complex() => {
                x0.extend_from_slice(&m.real_data());
                slots.push(VarSlot {
                    name,
                    offset,
                    len: m.len(),
                    dims: m.dims,
                    shape: Some((m.rows, m.cols)),
                    elem_idx: None,
                });
            }
            _ => return Err(format!("{name} must be a real numeric value")),
        }
    }
    let n = x0.len();
    if n == 0 {
        return Err("Find/Minerr has no scalar unknowns".into());
    }

    let eval_res = |x: &[f64]| -> Result<Vec<f64>, String> {
        let mut local = env.clone();
        local.solve_constraints = None;
        for s in &slots {
            let slice = &x[s.offset..s.offset + s.len];
            if let Some((ri, ci)) = s.elem_idx {
                if !local.vars.contains_key(&s.name) {
                    if let Some(b) = local.get_var(&s.name).cloned() {
                        local.vars.insert(s.name.clone(), b);
                    }
                }
                if let Some(Binding::Val(Value::Mat(m))) = local.vars.get_mut(&s.name) {
                    if ri < m.rows && ci < m.cols {
                        m.set_rc(ri,ci,Complex::new(slice[0],0.0));
                    }
                }
                continue;
            }
            let v = match s.shape {
                None => Value::Num(slice[0], s.dims),
                Some((rows, cols)) => Value::Mat(Matrix::real_with_range(rows, cols, slice.to_vec(), s.dims, false)),
            };
            local.vars.insert(s.name.clone(), Binding::Val(v));
        }
        let mut res = Vec::new();
        for c in constraints {
            collect_constraint_residuals(c, &local, &mut res)?;
        }
        if res.is_empty() {
            return Err("solve block has no constraints".into());
        }
        Ok(res)
    };

    let (mut best_x, mut best_cost, mut best_max_r, stationary) = levenberg_marquardt(x0, 200, eval_res)?;
    let tol = env.tol().max(1e-9);
    if best_max_r > tol && !(is_minerr && stationary) {
        // Fallback Nelder-Mead simplex search (breaks symmetry traps and handles non-smooth constraints).
        let obj = |x: &[f64]| -> f64 {
            match eval_res(x) {
                Ok(r) => {
                    let (c, _) = residual_cost(&r);
                    if c.is_finite() { c } else { 1e300 }
                }
                Err(_) => 1e300,
            }
        };
        let (candidate, candidate_cost) = nelder_mead(&best_x, best_cost, obj, 500, Some(1e-24));
        if candidate_cost < best_cost {
            if let Ok((lx, lc, lmr, _)) = levenberg_marquardt(candidate.clone(), 120, eval_res) {
                if lc < best_cost {
                    best_x = lx;
                    best_cost = lc;
                    best_max_r = lmr;
                }
            }
            if let Ok(r) = eval_res(&candidate) {
                let (c, mr) = residual_cost(&r);
                if c < best_cost {
                    best_x = candidate;
                    best_max_r = mr;
                }
            }
        }
    }

    if !best_x.iter().all(|v| v.is_finite()) || (!is_minerr && best_max_r > tol) {
        return Err("no solution found in solve block".into());
    }

    if slots.len() == 1 {
        let s = &slots[0];
        return Ok(match s.shape {
            None => Value::Num(best_x[0], s.dims),
            Some((rows, cols)) => Value::Mat(Matrix::real_with_range(rows, cols, best_x, s.dims, false)),
        });
    }
    let dims0 = slots[0].dims;
    let common_dims = if slots.iter().all(|s| dims_eq(&s.dims, &dims0)) { dims0 } else { NODIM };
    Ok(Value::Mat(Matrix::real_with_range(best_x.len(), 1, best_x, common_dims, false)))
}

pub fn greek(name: &str) -> &str {
    match name {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" => "θ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" => "π",
        "rho" => "ρ",
        "sigma" => "σ",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Alpha" => "Α",
        "Beta" => "Β",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Epsilon" => "Ε",
        "Zeta" => "Ζ",
        "Eta" => "Η",
        "Theta" => "Θ",
        "Iota" => "Ι",
        "Kappa" => "Κ",
        "Lambda" => "Λ",
        "Mu" => "Μ",
        "Nu" => "Ν",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Rho" => "Ρ",
        "Sigma" => "Σ",
        "Tau" => "Τ",
        "Upsilon" => "Υ",
        "Phi" => "Φ",
        "Chi" => "Χ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        _ => name,
    }
}

// ---------------------------------------------------------------- formatting

pub fn fmt_plain(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 { format!("{}", x as i64) } else { trim(format!("{:.3}", x)) }
}

/// A number split into mantissa and an optional power of ten.
pub fn fmt_num(x: f64, decimals: usize) -> (String, Option<i32>) {
    if x.is_nan() {
        return ("NaN".into(), None);
    }
    if x.is_infinite() {
        return (if x > 0.0 { "∞".into() } else { "-∞".into() }, None);
    }
    if x == 0.0 {
        return ("0".into(), None);
    }
    let ax = x.abs();
    let thresh = 10f64.powi(-(decimals as i32));
    if ax >= 1e15 || ax < thresh * 0.5 {
        let mut exp = ax.log10().floor() as i32;
        let mut m = x / 10f64.powi(exp);
        let r = 10f64.powi(decimals as i32);
        m = (m * r).round() / r;
        if m.abs() >= 10.0 {
            m /= 10.0;
            exp += 1;
        }
        return (trim(format!("{:.*}", decimals, m)), Some(exp));
    }
    let s = trim(format!("{:.*}", decimals, x));
    (if s == "-0" { "0".into() } else { s }, None)
}

fn trim(s: String) -> String {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

pub fn fmt_num_text(x: f64, decimals: usize) -> String {
    let (m, e) = fmt_num(x, decimals);
    match e {
        Some(e) => format!("{m}×10{}", superscript(&e.to_string())),
        None => m,
    }
}

pub fn fmt_complex(re: f64, im: f64, decimals: usize) -> String {
    fmt_complex_with(re, im, |x| fmt_num_text(x, decimals))
}

fn fmt_complex_with(re: f64, im: f64, number: impl Fn(f64) -> String) -> String {
    if im == 0.0 {
        return number(re);
    }
    let magnitude = number(im.abs());
    let imaginary = if magnitude == "1" { "i".into() } else { format!("{magnitude}i") };
    if re == 0.0 || (im.is_finite() && re.abs() <= 1e-12 * im.abs()) {
        if im.is_sign_negative() { format!("-{imaginary}") } else { imaginary }
    } else {
        let sign = if im.is_sign_negative() { '-' } else { '+' };
        format!("{} {sign} {imaginary}", number(re))
    }
}

pub fn quote_string(s: &str) -> String {
    serde_json::to_string(s).expect("serializing a string cannot fail")
}

/// What to show for a result: the number(s), scaled to the display unit, and that unit.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Shown {
    pub value: Value,
    pub unit: UnitParts,
}

pub fn display_value(v: &Value, unit: Option<(&Expr, &Env)>) -> Result<Shown, String> {
    if let Some((ue, env)) = unit {
        if let Expr::Var(name) = ue
            && matches!(name.as_str(), "DMS" | "hhmmss")
            && (name == "DMS" && is_dimless(&v.dims()) || name == "hhmmss" && dims_eq(&v.dims(), &d(0., 0., 1., 0., 0.)))
            && matches!(v, Value::Num(..))
            && !env.vars.contains_key(name)
        {
            let value = special_fn::call(name, std::slice::from_ref(v)).unwrap()?;
            return Ok(Shown { value, unit: unit_expr_parts(ue) });
        }
        let uv = eval(ue, env)?;
        let f = uv.scalar()?;
        let ud = uv.dims();
        if !dims_eq(&ud, &v.dims()) {
            return Err(format!("the result is in {}, not {}", show_dims(&v.dims()), show_dims(&ud)));
        }
        let value = if v.is_complex() {
            map_complex(v, NODIM, |z| Complex::new(z.re / f, z.im / f))?
        } else {
            map(v, NODIM, |x| x / f)?
        };
        return Ok(Shown { value, unit: unit_expr_parts(ue) });
    }
    Ok(Shown { value: v.clone(), unit: unit_parts_for(&v.dims()) })
}

/// Turn a unit expression like `km/hr` or `N*m` into display parts.
fn unit_expr_parts(e: &Expr) -> UnitParts {
    fn go(e: &Expr, sign: f64, out: &mut UnitParts) {
        match e {
            Expr::Var(n) => out.push((n.clone(), sign)),
            Expr::Paren(x) => go(x, sign, out),
            Expr::Bin('*', a, b) | Expr::ImplMul(a, b) => {
                go(a, sign, out);
                go(b, sign, out);
            }
            Expr::Bin('/', a, b) => {
                go(a, sign, out);
                go(b, -sign, out);
            }
            Expr::Pow(a, b) => {
                if let (Expr::Var(n), Ok(Value::Num(x, _))) = (a.as_ref(), eval(b, &Env::default())) {
                    out.push((n.clone(), sign * x));
                    return;
                }
                out.push(("?".into(), sign));
            }
            _ => out.push(("?".into(), sign)),
        }
    }
    let mut out = vec![];
    go(e, 1.0, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn p7a_regressions() {
        assert_column(&["F(x,C) := [C[0]*x+C[1];x;1]", "genfit([0;1;2;3],[1;3;5;7],[1;0],F)"], &[2.,1.]);
        assert_eq!(run(&["match(2,[1,2;2,3])[0][1]"]).scalar().unwrap(),1.);
        assert_eq!(run(&["match(2,[1,2;2,3])[1][0]"]).scalar().unwrap(),1.);
        assert_column(&["prog(L <- 0; col(L,1) <- [4;5]; col(L,1))"], &[4.,5.]);
        assert_eq!(run(&["Re(center(scale([3i,4i],0,255)))"]).to_vec(), vec![255.,0.]);
        assert_column(&["sinfit([0;1;2;3;4],[0;sin(1);sin(2);sin(3);sin(4)],[1;1;0])"], &[1.,1.,0.]);
        for flag in ["scale","noscale"] {
            let src=format!("Nipals([1,2;2,4;3,6],1,1000,\"{flag}\",0.00000001)[2]");
            assert_close(run(&[&src]).to_vec()[0],1.);
        }
        let t=run(&["B(x) := trig(x)","lct([1;2;3;4;5;6;7;8],2,B)"]);
        let Value::StrMat{data,..}=t else {panic!()};
        for v in data {assert_close(v.to_vec().iter().map(|x|x*x).sum::<f64>(),204.);}
    }
    #[test]
    fn piecewise_int_fallback() {
        let v=run(&["TOL := 0.00000001", "lin(x) := if(x < 0.2, x, 0.2)", "int(lin(x), x, 0, 0.5) ="]);
        assert!((v.scalar().unwrap()-0.08).abs()<1e-8);
    }
    fn run(lines: &[&str]) -> Value {
        let mut env = Env::standard();
        let mut last = None;
        for l in lines {
            match parse_stmt(l).unwrap() {
                Stmt::Define { name, expr, .. } => {
                    let v = eval(&expr, &env).unwrap();
                    env.vars.insert(name, Binding::Val(v));
                }
                Stmt::Func { name, params, expr } => {
                    env.funcs.insert(name.clone(), Arc::new(UserFunc::new_named(name, params, expr, &env)));
                }
                Stmt::Eval { expr, .. } | Stmt::Bare(expr) => last = Some(eval(&expr, &env).unwrap()),
                Stmt::IndexDefine { name, indices, expr, .. } => { assign_index(&name, &indices, &expr, &mut env).unwrap(); }
                Stmt::MultiDefine { .. } | Stmt::SymEval { .. } => {}
            }
        }
        last.unwrap()
    }

    #[test]
    fn p5a_function_arguments_and_dispatch() {
        assert_eq!(run(&["entropy(x) := x^2", "apply(f,x) := f(x)", "apply(entropy,3)"]).scalar().unwrap(),9.);
        assert_eq!(run(&["Residuals(x) := x-1", "apply(f,x) := f(x)", "apply(Residuals,3)"]).scalar().unwrap(),2.);
        assert_eq!(run(&["sum(f,x) := f(x)", "entropy(x) := x^2", "sum(entropy,3)"]).scalar().unwrap(),9.);
    }
    #[test]
    fn p5a_index_write_hot_path() {
        let t=std::time::Instant::now();
        let v=run(&["prog(for(k,0..65535,prog(W[k,0] <- k; W[k,1] <- k+1; W[k,2] <- k+2)); W)"]);
        assert!(matches!(v,Value::Mat(m) if m.rows==65536 && m.get(65535,2)==65537.));
        assert!(t.elapsed().as_secs_f64()<5., "indexed writes took {:?}",t.elapsed());
    }

    #[test]
    fn program_destructuring() {
        for lhs in ["[a; b]", "[a, b]"] {
            assert_close(run(&[&format!("prog({lhs} <- [1; 2]; a + b)")]).scalar().unwrap(), 3.0);
        }
        assert_eval_error("prog([a; b] <- [1; 2; 3]; a)", "length");
        assert_eval_error("prog([a; b] <- 1; a)", "vector");
        assert_close(run(&["a := 9", "prog([a; b] <- [1; 2]; a+b)", "a"]).scalar().unwrap(), 9.0);
    }

    #[test]
    fn multivariate_quadratic_regression() {
        let x = "X := [0,0; 1,0; 0,1; 1,1; 2,0; 0,2; 2,1; 1,2; 2,2]";
        // 1 + 2*x + 3*y + 4*x^2 + 5*x*y + 6*y^2
        let y = "y := [1; 7; 10; 21; 21; 31; 40; 47; 71]";
        assert_close(run(&[x, y, "p := regress(X,y,2)", "interp(p,X,y,[0.5; 1.5])"]).scalar().unwrap(), 24.75);
        assert_close(run(&[x, y, "p := regress(X,y,2)", "interp(p,X,y,[2, 1])"]).scalar().unwrap(), 40.0);
        assert_eval_error("regress([0,0; 1,0; 0,1], [1;2;3], 2)", "samples");
    }

    #[test]
    fn image_shape_query_in_index_assignment() {
        let mut env = Env::standard();
        env.vars.insert("M".into(), Binding::Val(Value::Mat(Matrix::real(200, 200, vec![0.; 40_000], NODIM))));
        env.vars.insert("noise".into(), Binding::Val(Value::Mat(Matrix::real(40_000, 1, (0..40_000).map(|i| i as f64).collect(), NODIM))));
        for name in ["i", "j"] { env.vars.insert(name.into(), Binding::Val(eval(&parse_expr("0..199").unwrap(), &env).unwrap())); }
        let v = assign_index("N", &[Expr::Var("i".into()), Expr::Var("j".into())], &parse_expr("noise[i * cols(M) + j]").unwrap(), &mut env).unwrap();
        let Value::Mat(m) = v else { panic!() };
        assert_eq!(m.get(199, 199), 39_999.);
    }

    #[test]
    fn column_assignment_origin_and_program() {
        assert_column(&["col(X, 2) := [3; 4]", "col(X, 2)"], &[3., 4.]);
        assert_column(&["ORIGIN := 1", "col(X, 2) := [3; 4]", "col(X, 2)"], &[3., 4.]);
        assert_column(&["prog(col(X, 2) <- [3; 4]; col(X, 2))"], &[3., 4.]);
        assert_column(&["ORIGIN := 1", "prog(col(X, 2) <- [3; 4]; col(X, 2))"], &[3., 4.]);
    }

    fn assert_close(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 1e-12, "expected {expected}, got {actual}");
    }

    fn assert_column(lines: &[&str], expected: &[f64]) {
        let Value::Mat(result) = run(lines) else {
            panic!("expected a column vector: {lines:?}");
        };
        assert_eq!((result.rows, result.cols), (expected.len(), 1), "{lines:?}");
        for (&actual, &expected) in result.real_data().iter().zip(expected) {
            assert_close(actual, expected);
        }
    }

    fn assert_eval_error(src: &str, message: &str) {
        let error = eval(&parse_expr(src).unwrap(), &Env::standard()).unwrap_err();
        assert!(error.contains(message), "{src}: {error}");
    }

    #[test]
    fn faer_singular_values_and_norm() {
        assert_column(&["svds([3, 0; 0, 4; 0, 0])"], &[4.0, 3.0]);
        assert_close(run(&["norm2([3, 0; 0, 4; 0, 0])"]).scalar().unwrap(),4.0);
        assert_close(run(&["norm2([1e200, 0; 0, 1e-200])"]).scalar().unwrap()/1e200,1.0);
        assert_column(&["svds([0, 0; 0, 0])"], &[0.0,0.0]);
    }

    #[test]
    fn faer_svd_reconstructs_rectangular_and_complex() {
        for (expr,m,n) in [("[1, 2; 3, 4; 5, 6]",3,2),("[1, 2, 3; 4, 5, 6]",2,3),("[1+1i, 2; 0, 3-1i]",2,2)] {
            let a=match run(&[expr]) {Value::Mat(m)=>m,_=>panic!()};
            let b=match matrix_algorithm("svd",a.clone()).unwrap() {Value::Mat(m)=>dense(&m).into_owned(),_=>panic!()};
            let k=m.min(n);
            let u=b.as_ref().submatrix(0,0,m,k);
            let sigma=b.as_ref().submatrix(m,0,k,k);
            let v=b.as_ref().submatrix(m+k,0,n,k);
            assert!((&u*&sigma*v.adjoint()-dense(&a).as_ref()).norm_l2()<1e-10);
            assert!((&u.adjoint()*u-faer::Mat::<num_complex::Complex64>::identity(k,k)).norm_l2()<1e-10);
        }
    }

    #[test]
    fn faer_complex_eigenvectors_and_solve() {
        for expr in ["[0, -1; 1, 0]","[1+1i, 2; 0, 3-1i]","[2, 0; 0, 2]"] {
            let a=match run(&[expr]) {Value::Mat(m)=>m,_=>panic!()};
            let v=match matrix_algorithm("eigenvecs",a.clone()).unwrap() {Value::Mat(m)=>dense(&m).into_owned(),_=>panic!()};
            let e=match matrix_algorithm("eigenvals",a.clone()).unwrap() {Value::Mat(m)=>dense(&m).into_owned(),_=>panic!()};
            let d=faer::Mat::from_fn(2,2,|i,j| if i==j {e[(i,0)]} else {num_complex::Complex64::new(0.0,0.0)});
            assert!((dense(&a).as_ref()*&v-&v*&d).norm_l2()<1e-10);
        }
        assert_close(run(&["A := [1+1i, 2; 0, 3-1i]", "B := [2-1i, 3; 4, 5+1i]", "norm2(A*lsolve(A,B)-B)"]).scalar().unwrap(),0.0);
        assert_eval_error("lsolve([1, 2; 2, 4], [1; 2])", "singular");
    }

    #[test]
    fn negative_integer_matrix_powers_use_the_inverse() {
        let Value::Mat(diagonal) = run(&["[2, 0; 0, 3]^-2"]) else {
            panic!("expected a matrix");
        };
        assert_eq!((diagonal.rows, diagonal.cols), (2, 2));
        for (&actual, expected) in diagonal.real_data().iter().zip([0.25, 0.0, 0.0, 1.0 / 9.0]) {
            assert_close(actual, expected);
        }

        let Value::Mat(upper) = run(&["[1 m, 2 m; 0 m, 1 m]^-3"]) else {
            panic!("expected a matrix");
        };
        assert_eq!(upper.real_data(), [1.0, -6.0, 0.0, 1.0]);
        assert_eq!(upper.dims, dims_scale(&run(&["1 m"]).dims(), -3.0));
        assert_eval_error("[1, 2; 2, 4]^-2", "singular");
        assert_close(run(&["2^-2"]).scalar().unwrap(), 0.25);
        assert_column(&["(1..2)^-2"], &[1.0, 0.25]);
    }

    #[test]
    fn complex_literals_arithmetic_and_functions() {
        let ln2 = 2.0_f64.ln();
        for (src, expected_re, expected_im) in [
            ("(3 + 4i) + (1 - 2i)", 4.0, 2.0),
            ("(3 + 4i) * (3 - 4i)", 25.0, 0.0),
            ("1 / (1 + 1i)", 0.5, -0.5),
            ("|3 + 4i|", 5.0, 0.0),
            ("abs(3 + 4i)", 5.0, 0.0),
            ("sqrt(-4)", 0.0, 2.0),
            ("ln(-2)", ln2, std::f64::consts::PI),
            ("log(-100)", 2.0, std::f64::consts::PI * std::f64::consts::LOG10_E),
            ("exp(1i * π)", -1.0, 0.0),
            ("(1 + 1i)^2", 0.0, 2.0),
            ("(-4)^0.5", 0.0, 2.0),
            ("2^1i", ln2.cos(), ln2.sin()),
            ("3e-2i + 2.5j + 1j", 0.0, 3.53),
            ("Re(3 + 4i)", 3.0, 0.0),
            ("Im(3 + 4i)", 4.0, 0.0),
            ("arg(-1)", std::f64::consts::PI, 0.0),
            ("conj(3 + 4i)", 3.0, -4.0),
            ("csgn(-2i)", -1.0, 0.0),
            ("csgn(3i)", 1.0, 0.0),
            ("csgn(0)", 0.0, 0.0),
            ("signum(3 + 4i)", 0.6, 0.8),
            ("signum(0)", 1.0, 0.0),
            ("sin(1i)", 0.0, 1.0_f64.sinh()),
            ("cos(1i)", 1.0_f64.cosh(), 0.0),
            ("tan(1i)", 0.0, 1.0_f64.tanh()),
            ("sinh(1i)", 0.0, 1.0_f64.sin()),
            ("cosh(1i)", 1.0_f64.cos(), 0.0),
            ("tanh(1i)", 0.0, 1.0_f64.tan()),
            ("asin(1i)", 0.0, 1.0_f64.asinh()),
            ("acos(1i)", std::f64::consts::FRAC_PI_2, -1.0_f64.asinh()),
            ("atan(0.5i)", 0.0, 0.5_f64.atanh()),
        ] {
            let (re, im, _) = run(&[src]).complex_scalar().unwrap();
            assert!((re - expected_re).abs() < 1e-12 && (im - expected_im).abs() < 1e-12, "{src}: {re} + {im}i");
        }
        assert!(matches!(run(&["exp(1i * π)"]), Value::Num(..)));
        assert!(run(&["1i"]).scalar().unwrap_err().contains("complex number"));
        assert!(matches!(parse_expr("2index"), Ok(Expr::ImplMul(_, name)) if matches!(name.as_ref(), Expr::Var(n) if n == "index")));
        assert!(matches!(parse_expr("1j_0"), Ok(Expr::ImplMul(_, name)) if matches!(name.as_ref(), Expr::Var(n) if n == "j_0")));
        let v = run(&["sqrt(-4 m^2)"]);
        assert!(dims_eq(&v.dims(), &run(&["1 m"]).dims()));
        assert_eq!(fmt_complex(3.0, -4.0, 6), "3 - 4i");
        assert_eq!(fmt_complex(0.0, -1.0, 6), "-i");
    }

    #[test]
    fn complex_matrices_roots_and_range_indexing() {
        for src in ["polyroots([1; 0; 1])", "eigenvals([0, -1; 1, 0])"] {
            let Value::Mat(m) = run(&[src]) else { panic!("{src}: expected a matrix") };
            assert_eq!(m.real_data(), [0.0, 0.0], "{src}");
            assert_eq!(m.imag_data().as_deref(), Some(&[-1.0, 1.0][..]), "{src}");
        }
        let Value::Mat(roots) = run(&["polyroots([-1; 0; 0; 1])"]) else { panic!("expected cubic roots") };
        assert_eq!(roots.imag_data().as_ref().unwrap().iter().filter(|&&im| im != 0.0).count(), 2);
        for z in roots.complex_values() {
            assert!((z * z * z - Complex::ONE).abs() < 1e-12);
        }
        let Value::Mat(eigen) = run(&["eigenvals([0, 0, -1; 1, 0, 0; 0, 1, 0])"]) else {
            panic!("expected three eigenvalues");
        };
        assert_eq!(eigen.imag_data().as_ref().unwrap().iter().filter(|&&im| im != 0.0).count(), 2);
        for z in eigen.complex_values() {
            assert!((z * z * z + Complex::ONE).abs() < 1e-12);
        }
        assert_column(&["Re([1 m; (2 + 3i) m])"], &[1.0, 2.0]);
        assert_column(&["Im([1 m; (2 + 3i) m])"], &[0.0, 3.0]);
        assert_eq!(run(&["(polyroots([1; 0; 1]))[1]"]).complex_scalar().unwrap().1, 1.0);
        assert_eq!(run(&["[1i, 0; 0, 2]^-1"]).to_vec(), [0.0, 0.0, 0.0, 0.5]);
        assert_close(run(&["arg(1i)"]).scalar().unwrap(), std::f64::consts::FRAC_PI_2);

        let mut env = Env::standard();
        env.vars.insert("i".into(), Binding::Val(run(&["1..3"])));
        let value = assign_index("v", &[parse_expr("i").unwrap()], &parse_expr("i^2").unwrap(), &mut env).unwrap();
        assert_eq!(value.to_vec(), [0.0, 1.0, 4.0, 9.0]);
        let value = assign_index("v", &[parse_expr("1").unwrap()], &parse_expr("2i").unwrap(), &mut env).unwrap();
        let Value::Mat(m) = value else { panic!("expected an indexed vector") };
        assert_eq!(m.imag_data().as_deref(), Some(&[0.0, 2.0, 0.0, 0.0][..]));
        assert_eq!(eval(&parse_expr("1i").unwrap(), &env).unwrap().complex_scalar().unwrap().1, 1.0);
    }

    #[test]
    fn unicode_string_functions_and_on_error() {
        for (src, expected) in [
            (r#"IsString("тест")"#, 1.0),
            ("IsString(1i)", 0.0),
            (r#"strlen("А😀я")"#, 3.0),
            (r#"search("А😀Б😀", "😀", 2)"#, 3.0),
            (r#"search("А😀", "в", 0)"#, -1.0),
            (r#"str2num(" -1.25e2 ")"#, -125.0),
        ] {
            assert_close(run(&[src]).scalar().unwrap(), expected);
        }
        for (src, expected) in [
            (r#""hello \"world\"\n""#, "hello \"world\"\n"),
            (r#"concat("а", "б", "в")"#, "абв"),
            (r#"substr("А😀Б", 1, 2)"#, "😀Б"),
            ("num2str(3 + 4i)", "3 + 4i"),
            (r#"vec2str(str2vec("А😀"))"#, "А😀"),
            (r#"format("x = {0}, y = {1}", 3, 4)"#, "x = 3, y = 4"),
            (r#"format("{{{0}}}", "текст")"#, "{текст}"),
            (r#"prog(on_error(error("fail"), "fallback"))"#, "fallback"),
        ] {
            assert!(matches!(run(&[src]), Value::Str(value) if value == expected), "{src}");
        }
        assert_column(&[r#"str2vec("А😀")"#], &[1040.0, 128512.0]);
        assert_eval_error(r#"error("custom message")"#, "custom message");
        assert_eval_error(r#"substr("abc", 2, 2)"#, "outside");
        assert_eval_error(r#"str2num("not numeric")"#, "does not contain a number");
        assert_eval_error("vec2str([55296])", "Unicode");
        assert_eval_error(r#"format("{1}", 1)"#, "no argument");
    }

    #[test]
    fn data_files_round_trip_relative_to_the_worksheet() {
        use crate::model::{Kind, Sheet, calculate_in_dir};
        use std::{fs, time::{SystemTime, UNIX_EPOCH}};

        let base = std::env::temp_dir().join(format!(
            "calcnote-data-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir(&base).unwrap();
        struct TestDir(PathBuf);
        impl Drop for TestDir {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _dir = TestDir(base.clone());
        let mut sheet = Sheet::default();
        let definitions = [
            r#"WRITECSV("roundtrip.csv", [1, 2; 3, 4]) ="#,
            r#"READCSV("roundtrip.csv") ="#,
            r#"WRITEPRN("roundtrip.prn", [10, 20]) ="#,
            r#"APPENDPRN("roundtrip.prn", [30, 40]) ="#,
            r#"READPRN("roundtrip.prn") ="#,
            r#"READFILE("roundtrip.prn", "fixed") ="#,
            r#"READFILE("header.csv", "delimited") ="#,
            r#"READCSV("header.csv", 2, 1) ="#,
            r#"READ_IMAGE("pixels.png") ="#,
            r#"READ_IMAGE("pixels.bmp") ="#,
            r#"READ_IMAGE("pixels.jpg") ="#,
            r#"READ_IMAGE("pixels.gif") ="#,
            r#"READ_IMAGE("pixels.tga") ="#,
            r#"READ_IMAGE("pixels.tif") ="#,
            r#"READRGB("pixels.gif") ="#,
            r#"READRGB("pixels.tga") ="#,
            r#"READRGB("pixels.tif") ="#,
        ];
        let ids: Vec<_> = definitions.iter().enumerate().map(|(i, src)| {
            sheet.add(Kind::Math, 20.0, i as f32 * 32.0, src)
        }).collect();
        fs::write(base.join("header.csv"), "\u{feff}\"alpha\";\"beta\"\r\n1;2\r\n3;4\r\n").unwrap();
        let image = image::GrayImage::from_raw(2, 2, vec![0, 64, 128, 255]).unwrap();
        for ext in ["png", "bmp", "jpg", "gif", "tga", "tif"] {
            image::DynamicImage::ImageLuma8(image.clone()).to_rgb8().save(base.join(format!("pixels.{ext}"))).unwrap();
        }
        let calc = calculate_in_dir(&sheet, Some(base.clone()));
        let values: Vec<_> = ids.iter().enumerate().map(|(i, id)| {
            let result = &calc.results[id];
            assert!(result.error.is_none(), "{}: {:?}", definitions[i], result.error);
            result.shown.as_ref().unwrap().value.to_vec()
        }).collect();
        assert_eq!(values[1], [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(values[4], [10.0, 20.0, 30.0, 40.0]);
        assert_eq!(values[5], values[4]);
        assert_eq!(values[6], values[1]);
        assert_eq!(values[7], [1.0, 3.0]);
        assert_eq!(values[8], [0.0, 64.0, 128.0, 255.0]);
        assert_eq!(values[9], values[8]);
        for i in 11..14 { assert_eq!(values[i], values[8]); }
        for i in 14..17 { assert_eq!(values[i].len(),12); }
        assert_eq!(values[10].len(), 4);
        assert!(values[10].iter().all(|x| (0.0..=255.0).contains(x)));

        let absolute = quote_string(&base.join("roundtrip.csv").to_string_lossy());
        assert_eq!(run(&[&format!("READFILE({absolute}, \"csv\")")]).to_vec(), values[1]);
    }

    #[test]
    fn p3a_image_and_signal_dispatch() {
        let env=Env::standard();
        let calc=|s:&str|eval(&parse_expr(s).unwrap(),&env).unwrap();
        assert_eq!(calc("mask([1,2;3,4],[1,0;0,-1])").to_vec(),vec![1.,0.,0.,4.]);
        assert_eq!(calc("mag([3+4i, -2; 0, 5i])").to_vec(),vec![5.,2.,0.,5.]);
        assert_eq!(calc("mag(3+4i)").scalar().unwrap(),5.);
        assert!(eval(&parse_expr("mask([1,2],[1])").unwrap(),&env).is_err());
        for method in ["wigner","marghill","stft"] {
            let Value::Mat(m)=calc(&format!("timefreq([1;1;1;1;1;1;1;1], \"{method}\",4,2)")) else { panic!() };
            assert_eq!(m.rows,4);
        }
        let mut env=env;
        env.funcs.insert("identity_kernel".into(),Arc::new(UserFunc::new_named("identity_kernel".into(),vec!["r".into()],parse_expr("1").unwrap(),&env)));
        let v=eval(&parse_expr("funconv([1,2;3,4],identity_kernel)").unwrap(),&env).unwrap();
        for (a,b) in v.to_vec().iter().zip([1.,2.,3.,4.]) {assert!((a-b).abs()<1e-10);}
    }

    #[test]
    fn sinc_angle_and_inverse_hyperbolic_functions() {
        use std::f64::consts::{FRAC_PI_2, PI, TAU};

        for (src, expected) in [
            ("sinc(0)", 1.0),
            ("sinc(π / 2)", FRAC_PI_2.recip()),
            ("angle(-1, 0)", PI),
            ("angle(0 m, -2 m)", TAU - FRAC_PI_2),
            ("acoth(2)", 0.5 * 3f64.ln()),
            ("acoth(-2)", -0.5 * 3f64.ln()),
            ("acsch(0.5)", 2f64.asinh()),
            ("acsch(-2)", -0.5f64.asinh()),
            ("asech(0.5)", 2f64.acosh()),
            ("asech(1)", 0.0),
        ] {
            assert_close(run(&[src]).scalar().unwrap(), expected);
        }
        assert!(run(&["angle(1, -1e-20)"]).scalar().unwrap() < TAU);
        assert!(is_dimless(&run(&["angle(1 m, 1 m)"]).dims()));
        for (src, message) in [
            ("sinc(1 m)", "without units"),
            ("angle(1 m, 1 s)", "units don't match"),
            ("acoth(-1)", "|x| > 1"),
            ("acoth(0)", "|x| > 1"),
            ("acsch(0)", "x != 0"),
            ("asech(0)", "0 < x <= 1"),
            ("asech(2)", "0 < x <= 1"),
        ] {
            assert_eval_error(src, message);
        }
    }

    #[test]
    fn rounding_to_multiples() {
        assert_close(run(&["Ceil(1.2, 0.5)"]).scalar().unwrap(), 1.5);
        assert_close(run(&["Floor(-1.2, 0.5)"]).scalar().unwrap(), -1.5);
        assert_close(run(&["Trunc(-1.2, 0.5)"]).scalar().unwrap(), -1.0);
        assert_column(&["Floor([1.2; 2.8], 0.5)"], &[1.0, 2.5]);
        let result = run(&["Ceil(120 cm, 0.5 m)"]);
        assert_close(result.scalar().unwrap(), 1.5);
        assert!(dims_eq(&result.dims(), &d(1., 0., 0., 0., 0.)));
        assert_eval_error("Floor(1, 0)", "nonzero step");
        assert_eval_error("Trunc(1 m, 1 s)", "units don't match");
    }

    #[test]
    fn piecewise_logic_and_value_inspection() {
        for (src, expected) in [
            ("Φ(0)", 1.0),
            ("Φ(-1)", 0.0),
            ("δ(2, 2)", 1.0),
            ("δ(2, 2 + 5e-13)", 1.0),
            ("δ(2, 3)", 0.0),
            ("xor(0, -2)", 1.0),
            ("xor(-2, 0)", 1.0),
            ("xor(1, 2)", 0.0),
            ("xor(0, 0)", 0.0),
            ("IsScalar(2 m)", 1.0),
            ("IsScalar([2])", 0.0),
            ("IsArray([2])", 1.0),
            ("IsArray(2)", 0.0),
            ("IsNaN(0/0)", 1.0),
            ("IsNaN([0/0])", 0.0),
            ("IsNaN(2)", 0.0),
        ] {
            assert_eq!(run(&[src]).scalar().unwrap(), expected, "{src}");
        }
        let units = run(&["SIUnitsOf([2; 3] * cm)"]);
        assert_eq!(units.scalar().unwrap(), 1.0);
        assert!(dims_eq(&units.dims(), &d(1., 0., 0., 0., 0.)));
        assert_eval_error("Φ(1 m)", "without units");
        assert_eval_error("δ([1; 2], 2)", "expected a number");
    }

    #[test]
    fn means_and_sample_moments() {
        for (src, expected) in [
            ("gmean([1, 4])", 2.0),
            ("hmean([1; 4])", 1.6),
            ("skew([1; 1; 2])", 3f64.sqrt()),
            ("kurt([1; 2; 3; 4])", -1.2),
        ] {
            assert_close(run(&[src]).scalar().unwrap(), expected);
        }
        let result = run(&["gmean([1; 4] * m)"]);
        assert!(dims_eq(&result.dims(), &d(1., 0., 0., 0., 0.)));
        for (src, message) in [
            ("gmean([0; 1])", "positive values"),
            ("gmean([1, 2; 3, 4])", "expects vectors"),
            ("hmean([0; 1])", "nonzero values"),
            ("hmean([-1; 1])", "nonzero sum"),
            ("skew([1; 2])", "at least 3"),
            ("skew([0.1; 0.1; 0.1])", "nonconstant values"),
            ("kurt([1; 2; 3])", "at least 4"),
            ("kurt([1; 1; 1; 1])", "nonconstant values"),
        ] {
            assert_eval_error(src, message);
        }
    }

    #[test]
    fn correlation_covariance_and_linear_regression() {
        let x = "vx := [1; 2; 3]";
        let y = "vy := [3; 5; 7]";
        assert_close(run(&[x, y, "corr(vx, vy)"]).scalar().unwrap(), 1.0);
        assert_close(run(&[x, "corr(vx, [3, 1, 2])"]).scalar().unwrap(), -0.5);
        assert_close(run(&[x, y, "cvar(vx, vy)"]).scalar().unwrap(), 4.0 / 3.0);
        assert_close(run(&[x, y, "slope(vx, vy)"]).scalar().unwrap(), 2.0);
        assert_close(run(&[x, y, "intercept(vx, vy)"]).scalar().unwrap(), 1.0);
        assert_column(&[x, y, "line(vx, vy)"], &[1.0, 2.0]);

        let slope = run(&[x, y, "slope(vx * s, vy * m)"]);
        assert_close(slope.scalar().unwrap(), 2.0);
        assert!(dims_eq(&slope.dims(), &d(1., 0., -1., 0., 0.)));
        let covariance = run(&[x, y, "cvar(vx * s, vy * m)"]);
        assert!(dims_eq(&covariance.dims(), &d(1., 0., 1., 0., 0.)));
        assert_eval_error("corr([1; 2], [1; 1])", "nonconstant y");
        assert_eval_error("cvar([1; 2], [1; 2; 3])", "equal length");
        assert_eval_error("slope([1; 1], [1; 2])", "nonconstant x");
        assert_eval_error("line([1; 2] * s, [1; 2] * m)", "matching units");
    }

    #[test]
    fn matrix_column_and_directional_lookup() {
        let matrix = "A := [2, 2, 5; 2, 20, 30; 5, 40, 50]";
        assert_column(&[matrix, "col(A, 2)"], &[5.0, 30.0, 50.0]);
        assert_column(&["ORIGIN := 1", matrix, "col(A, 3)"], &[5.0, 30.0, 50.0]);
        assert_column(&["ORIGIN := 1", matrix, "vlookup(2, A, 3)"], &[5.0, 30.0]);
        assert_column(&["ORIGIN := 1", matrix, "hlookup(2, A, 3)"], &[5.0, 40.0]);
        assert_column(&["TOL := 0.01", matrix, "vlookup(2.02, A, 2)"], &[5.0, 30.0]);
        assert_column(&["TOL := 0.01", matrix, "hlookup(2.02, A, 2)"], &[5.0, 40.0]);
        let result = run(&[matrix, "vlookup(2 m, A * m, 2)"]);
        assert!(dims_eq(&result.dims(), &d(1., 0., 0., 0., 0.)));
        assert_eval_error("col([1, 2], 2)", "column index out of range");
        assert_eval_error("vlookup(3, [1, 2], 1)", "no match found");
        assert_eval_error("hlookup(1, [1, 2], -1)", "row index out of range");
    }

    #[test]
    fn logarithmic_spacing_and_coordinate_conversions() {
        assert_column(&["logspace(-1, 2, 4)"], &[0.1, 1.0, 10.0, 100.0]);
        assert_column(&["logspace(2, 0, 3)"], &[100.0, 10.0, 1.0]);
        assert_column(&["logspace(2, 0, 1)"], &[100.0]);
        assert_eval_error("logspace(0, 2, 2.5)", "count must be an integer");
        assert_eval_error("logspace(0, 2, 0)", "count must be an integer");

        let angle = std::f64::consts::FRAC_PI_2;
        assert_column(&["pol2xy(2, π / 2)"], &[0.0, 2.0]);
        assert_column(&["xy2pol(0, -2)"], &[2.0, -angle]);
        assert_column(&["cyl2xyz(2, π / 2, 3)"], &[0.0, 2.0, 3.0]);
        assert_column(&["sph2xyz(3, π / 2, π / 2)"], &[0.0, 3.0, 0.0]);
        assert_column(&["sph2xyz(3, π / 2, 0)"], &[0.0, 0.0, 3.0]);
        let result = run(&["pol2xy(2 m, π / 2)"]);
        assert!(dims_eq(&result.dims(), &d(1., 0., 0., 0., 0.)));
        assert_eval_error("cyl2xyz(2 m, 0, 3 s)", "units don't match");
        assert_eval_error("xy2pol(1 m, 2 m)", "must not have units");
    }

    #[test]
    fn cubic_splines_and_polynomial_regression() {
        let x = "vx := [-1; 0; 1; 3; 4]";
        let y = "vy := [-1; 0; 1; 27; 64]";
        assert_column(&[x, y, "interp(cspline(vx, vy), vx, vy, [-0.5; 2; 3.5])"],
            &[-0.125, 8.0, 42.875]);
        assert_close(run(&["vx := [0; 1; 2]", "vy := [0; 1; 0]",
            "interp(lspline(vx, vy), vx, vy, 0.5)"]).scalar().unwrap(), 0.6875);
        assert_close(run(&["vx := [0; 1; 3; 4]", "vy := [0; 1; 9; 16]",
            "interp(pspline(vx, vy), vx, vy, 2)"]).scalar().unwrap(), 4.0);
        assert_column(&[x, y, "fit := regress(vx, vy, 3)", "interp(fit, vx, vy, [0.5; 2; 5])"],
            &[0.125, 8.0, 125.0]);
        assert_close(run(&["interp(regress([0], [3], 0), [0], [3], 7)"]).scalar().unwrap(), 3.0);
        assert_eval_error("cspline([0; 1; 1], [1; 2; 3])", "strictly increasing");
        assert_eval_error("regress([0; 1], [0; 1], 2)", "degree");
    }

    #[test]
    fn fitting_and_smoothing() {
        let x = "vx := [1; 2; 3; 4; 5]";
        assert_column(&[x, "F(t) := [1; t; t^2]", "linfit(vx, [4; 9; 16; 25; 36], F)"],
            &[1.0, 2.0, 1.0]);
        for (src, expected) in [
            ("expfit(vx, 2 * exp(0.6 * vx) + 1)", [2.0, 0.6, 1.0]),
            ("expfit(vx, 2 * exp(0.6 * vx) + 1, [1; 0.5; 0])", [2.0, 0.6, 1.0]),
            ("pwrfit(vx, [3; 9; 19; 33; 51])", [2.0, 2.0, 1.0]),
            ("lnfit(vx, 2 * ln(vx + 1) + 3)", [2.0, 1.0, 3.0]),
        ] {
            let result = run(&[x, src]);
            for (actual, expected) in result.to_vec().into_iter().zip(expected) {
                assert!((actual - expected).abs() < 1e-6, "{src}: expected {expected}, got {actual}");
            }
        }
        let w = (-0.5f64).exp();
        assert_column(&["ksmooth([0; 1], [0; 10], 1)"], &[10.0 * w / (1.0 + w), 10.0 / (1.0 + w)]);
        assert_column(&["ksmooth([0], [10], 1)"], &[10.0]);
        assert_column(&["medsmooth([1; 2; 99; 3; 4], 3)"], &[1.0, 2.0, 3.0, 4.0, 4.0]);
        assert_eval_error("medsmooth([1; 2; 3], 2)", "odd window");
        assert_eval_error("pwrfit([-1; 1; 2], [1; 2; 3])", "nonnegative");
    }

    #[test]
    fn matrix_factorizations_preserve_the_input() {
        let a = "A := [0, 2; 1, 3]";
        let lu = "B := lu(A)";
        let p = "P := submatrix(B, 0, 1, 0, 1)";
        let l = "L := submatrix(B, 0, 1, 2, 3)";
        let u = "U := submatrix(B, 0, 1, 4, 5)";
        let err = run(&[a, lu, p, l, u, "norm2(P * A - L * U)"]);
        assert_close(err.scalar().unwrap(), 0.0);

        let a = "A := [1, 2; 3, 5; 7, 11]";
        let qr = "B := qr(A)";
        let q = "Q := submatrix(B, 0, 2, 0, 2)";
        let r = "R := submatrix(B, 0, 2, 3, 4)";
        assert_close(run(&[a, qr, q, r, "norm2(Q * R - A)"]).scalar().unwrap(), 0.0);
        assert_close(run(&[a, qr, q, "norm2(Q^T * Q - identity(3))"]).scalar().unwrap(), 0.0);
        assert_eq!(run(&["cholesky([4, 2; 2, 10])"]).to_vec(), vec![2.0, 0.0, 1.0, 3.0]);
        assert_eval_error("cholesky([1, 2; 2, 1])", "positive definite");
    }

    #[test]
    fn real_eigenpairs_of_symmetric_and_general_matrices() {
        for (a, expected) in [
            ("A := [2, 1; 1, 2]", &[1.0, 3.0][..]),
            ("A := [0, 0, 6; 1, 0, -11; 0, 1, 6]", &[1.0, 2.0, 3.0][..]),
        ] {
            let eigenvalues = "λ := eigenvals(A)";
            assert_column(&[a, eigenvalues, "λ"], expected);
            let vectors = "V := eigenvecs(A)";
            let residual = run(&[a, eigenvalues, vectors, "norm2(A * V - V * diag(λ))"]);
            assert!(residual.scalar().unwrap() < 1e-8, "{a}: {residual:?}");
        }
        assert!(matches!(run(&["eigenvecs([0, -1; 1, 0])"]), Value::Mat(m) if m.is_complex()));
    }

    #[test]
    fn echelon_forms_condition_numbers_and_pseudoinverse() {
        assert_eq!(run(&["rank([1, 2; 2, 4])"]).scalar().unwrap(), 1.0);
        assert_eq!(run(&["rref([1, 2, 1; 2, 4, 3])"]).to_vec(), vec![1.0, 2.0, 0.0, 0.0, 0.0, 1.0]);
        for (src, expected) in [
            ("cond1(A)", 2.0), ("cond2(A)", 2.0), ("conde(A)", 2.5), ("condi(A)", 2.0),
        ] {
            assert_close(run(&["A := [2, 0; 0, 1]", src]).scalar().unwrap(), expected);
        }
        assert!(run(&["cond2([1, 2; 2, 4])"]).scalar().unwrap().is_infinite());
        for a in ["A := [1, 2, 3; 2, 4, 6]", "A := [1, 2; 3, 4; 5, 6]"] {
            let b = "B := geninv(A)";
            assert_close(run(&[a, b, "norm2(A * B * A - A)"]).scalar().unwrap(), 0.0);
            assert_close(run(&[a, b, "norm2(B * A * B - B)"]).scalar().unwrap(), 0.0);
        }
    }

    #[test]
    fn matrix_and_mesh_from_user_functions() {
        let m = run(&["ORIGIN := 1", "f(i, j) := 10 i + j", "matrix(2, 3, f)"]);
        assert_eq!(m.to_vec(), vec![11.0, 12.0, 13.0, 21.0, 22.0, 23.0]);
        let f = "f(x, y) := x + 10 y";
        assert_eq!(run(&[f, "CreateMesh(f, 0, 1, 1, 2, 3, 2)"]).to_vec(),
            vec![10.0, 10.5, 11.0, 20.0, 20.5, 21.0]);
        assert_eq!(run(&[f, "CreateMesh(f, 3, 2)"]).to_vec(), vec![-55.0, -50.0, -45.0, 45.0, 50.0, 55.0]);
        assert_eq!(run(&[f, "CreateMesh(f)"]).to_vec().len(), 400);
        assert_eq!(run(&[f, "CreateMesh(f, 0, 1, 1, 2)"]).to_vec().len(), 400);
    }

    #[test]
    fn optimization_with_and_without_given_constraints() {
        let result = run(&["x := 0", "y := 0", "f(a, b) := (a - 3)^2 + (b + 2)^2", "Minimize(f, x, y)"]);
        for (actual, expected) in result.to_vec().into_iter().zip([3.0, -2.0]) {
            assert!((actual - expected).abs() < 1e-6);
        }
        let mut sheet = crate::model::Sheet::default();
        for (i, src) in ["x := 0", "Given", "x <= 2"].into_iter().enumerate() {
            sheet.add(crate::model::Kind::Math, 0.0, i as f32 * 25.0, src);
        }
        let output = sheet.add(crate::model::Kind::Math, 0.0, 80.0, "Maximize(-(x - 3)^2, x) =");
        let calc = crate::model::calculate(&sheet);
        let region = &calc.results[&output];
        assert!(region.error.is_none(), "{:?}", region.error);
        assert!((region.shown.as_ref().unwrap().value.scalar().unwrap() - 2.0).abs() < 1e-6);
    }

    #[test]
    fn stage3a_machine_precision_ad() {
        let x=1.2_f64;
        let expected=2.0*x*(x*x).exp()*((x*x).exp()).cos();
        for expr in ["deriv(sin(exp(x^2)), x, 1.2)", "deriv(sin(exp(x^2)), x, 1.2, 1)"] {
            assert!((run(&[expr]).scalar().unwrap()-expected).abs()<1e-13);
        }
        let (x,y)=(0.7_f64,0.9_f64);
        let actual=run(&["x := 0.7", "y := 0.9", "grad(x^2 * sin(y) + exp(x * y), x, y)"]).to_vec();
        for (a,e) in actual.iter().zip([2.0*x*y.sin()+y*(x*y).exp(), x*x*y.cos()+x*(x*y).exp()]) {
            assert!((a-e).abs()<1e-13, "{a} != {e}");
        }
        assert_close(run(&["f(t) := sin(t^2)", "deriv(f(x), x, 0.7)"]).scalar().unwrap(),1.4*0.49_f64.cos());
    }

    #[test]
    fn stage3a_nonlinear_constrained_optimization() {
        use crate::model::{Sheet,Kind,calculate};
        for objective in ["Minimize((x-3)^2+(y-4)^2,x,y) =", "Maximize(-((x-3)^2+(y-4)^2),x,y) ="] {
            let mut s=Sheet::default();
            for (i,e) in ["x := 0", "y := 0", "Given", "x^2+y^2 <= 4"].iter().enumerate() {
                s.add(Kind::Math,0.0,i as f32*30.0,*e);
            }
            let id=s.add(Kind::Math,0.0,150.0,objective);
            let c=calculate(&s); let r=&c.results[&id];
            assert!(r.error.is_none(), "{:?}",r.error);
            let v=r.shown.as_ref().unwrap().value.to_vec();
            for (a,e) in v.iter().zip([1.2,1.6]) { assert!((a-e).abs()<1e-6,"{v:?}"); }
        }
    }

    #[test]
    fn stage3a_minpack_residuals() {
        let (x,c,r,ok)=levenberg_marquardt(vec![1.0,1.0],500,|x| Ok(vec![x[0]+x[1]-3.0,x[0]*x[0]+x[1]*x[1]-5.0,x[1]-1.0])).unwrap();
        assert!(ok && c<1e-20 && r<1e-10,"{x:?} {c} {r}");
        use crate::model::{Sheet,Kind,calculate};
        for solver in ["Find(x) =", "Minerr(x) ="] {
            let mut s=Sheet::default();
            for (i,e) in ["x := 1", "Given", "x^2 == 9"].iter().enumerate() {
                s.add(Kind::Math,0.0,i as f32*30.0,*e);
            }
            let id=s.add(Kind::Math,0.0,100.0,solver);
            let c=calculate(&s); let r=&c.results[&id];
            assert!(r.error.is_none(), "{:?}",r.error);
            assert!((r.shown.as_ref().unwrap().value.scalar().unwrap()-3.0).abs()<1e-10);
        }
        let fit=run(&["vx := [1;2;3;4;5]", "expfit(vx, 2*exp(0.6*vx)+1)"]).to_vec();
        for (a,e) in fit.iter().zip([2.0,0.6,1.0]) { assert!((a-e).abs()<1e-8); }
    }

    #[test]
    fn minerr_piecewise_out_of_domain() {
        use crate::model::{Sheet, Kind, calculate};
        // Case 1: target 10000 is above max value on bounded domain (0, 0.092]; Minerr should
        // converge to the domain boundary without propagating "program produced no value".
        let mut s = Sheet::default();
        for (i, e) in [
            "M_c(x) := prog(if(x > 0, if(x <= 0.092, 505 * x)))",
            "x := 0.05",
            "Given",
            "M_c(x) == 10000",
        ].iter().enumerate() {
            s.add(Kind::Math, 0.0, i as f32 * 30.0, *e);
        }
        let id = s.add(Kind::Math, 0.0, 150.0, "x_max := Minerr(x) =");
        let c = calculate(&s);
        let r = &c.results[&id];
        assert!(r.error.is_none(), "{:?}", r.error);
        let x_max = r.shown.as_ref().unwrap().value.scalar().unwrap();
        assert!((x_max - 0.092).abs() < 1e-3, "expected ~0.092, got {x_max}");

        // Case 2: reachable target inside domain when initial step might overshoot.
        let mut s2 = Sheet::default();
        for (i, e) in [
            "M_c(x) := prog(if(x > 0, if(x <= 0.092, 505 * x)))",
            "x := 0.01",
            "Given",
            "M_c(x) == 40.4",
        ].iter().enumerate() {
            s2.add(Kind::Math, 0.0, i as f32 * 30.0, *e);
        }
        let id2 = s2.add(Kind::Math, 0.0, 150.0, "Minerr(x) =");
        let c2 = calculate(&s2);
        let r2 = &c2.results[&id2];
        assert!(r2.error.is_none(), "{:?}", r2.error);
        let x_sol = r2.shown.as_ref().unwrap().value.scalar().unwrap();
        assert!((x_sol - 0.08).abs() < 1e-6, "expected 0.08, got {x_sol}");
    }

    #[test]
    fn higher_derivatives_limits_and_gradient() {
        for (src, expected) in [
            ("deriv(x^2, x, 3, 1)", 6.0),
            ("deriv(x^3, x, 2, 2)", 12.0),
            ("deriv(x^4, x, 2, 3)", 48.0),
            ("deriv(x^4, x, 0, 4)", 24.0),
            ("deriv(x^5, x, 0.8, 5)", 120.0),
            ("lim(sin(x)/x, x, 0)", 1.0),
            ("lim_r(abs(x)/x, x, 0)", 1.0),
            ("lim_l(abs(x)/x, x, 0)", -1.0),
            ("lim((2*x + 1)/x, x, ∞)", 2.0),
            ("lim((2*x + 1)/x, x, -∞)", 2.0),
        ] {
            let actual = run(&[src]).scalar().unwrap();
            assert!((actual - expected).abs() < 1e-5, "{src}: {actual}");
        }
        assert!((run(&["lim_r(1/x, x, 0)"]).scalar().unwrap()) == f64::INFINITY);
        assert_eval_error("lim(abs(x)/x, x, 0)", "left and right");
        assert_eval_error("deriv(x^2, x, 0, 6)", "order");
        let result = run(&["x := 2", "y := 3", "grad(x^2 + x*y + y^2, x, y)"]);
        for (actual, expected) in result.to_vec().into_iter().zip([7.0, 8.0]) {
            assert!((actual - expected).abs() < 1e-9);
        }
    }

    #[test]
    fn program_loop_control_error_handling_and_xor() {
        for (src, expected) in [
            ("prog(s <- 0; for(i, 1..6, prog(if(i == 2, continue); if(i == 5, break); s <- s + i)); s)", 8.0),
            ("prog(i <- 0; s <- 0; while(i < 5, prog(i <- i + 1; if(i == 2, continue); s <- s + i)); s)", 13.0),
            ("prog(while(1, break); 9)", 9.0),
            ("prog(on_error(unknown, 42))", 42.0),
            ("prog(on_error(1 / 0, 42))", 42.0),
            ("prog(on_error(0 / 0, 42))", 42.0),
            ("prog(on_error(13, unknown))", 13.0),
            ("prog(on_error(unknown, x <- 6); x)", 6.0),
            ("prog(on_error(return(8), unknown); 3)", 8.0),
            ("0 ⊕ 1", 1.0),
            ("1 ⊕ 1", 0.0),
            ("1 ⊕ 1 ∧ 0", 1.0),
            ("1 ∨ 1 ⊕ 1", 1.0),
        ] {
            assert_eq!(run(&[src]).scalar().unwrap(), expected, "{src}");
        }
        assert_eval_error("prog(continue; 0)", "inside a loop");
        assert_column(&["[0; 1] ⊕ [1; 1]"], &[1.0, 0.0]);
    }

    #[test]
    fn pi_constant_coexists_with_pi_function_and_greek_capital_pi() {
        let v = run(&[
            "Π'_т := 3.5",
            "π(x) := 2 * x",
            "π(4) + π + Π'_т =",
        ])
        .scalar()
        .unwrap();
        assert!((v - (8.0 + std::f64::consts::PI + 3.5)).abs() < 1e-12);
    }
    #[test]
    fn basics() {
        assert_eq!(run(&["x := 3", "x^2 + 1 ="]).scalar().unwrap(), 10.0);
        assert_eq!(run(&["f(x) := 2x + 1", "f(4) ="]).scalar().unwrap(), 9.0);
        let v = run(&["F := 10 kg * 2 m/s^2", "F ="]);
        assert!(dims_eq(&v.dims(), &d(1., 1., -2., 0., 0.)));
        assert!((run(&["int(x^2, x, 0, 3) ="]).scalar().unwrap() - 9.0).abs() < 1e-9);
        assert_eq!(run(&["sum(i, i, 1, 10) ="]).scalar().unwrap(), 55.0);
        assert_eq!(run(&["|[1,2;3,4]| ="]).scalar().unwrap(), -2.0);
        assert!((run(&["root(x^2 - 2, x, 1) ="]).scalar().unwrap() - 2f64.sqrt()).abs() < 1e-9);
        assert_eq!(run(&["i := 0..4", "i^2 ="]).to_vec(), vec![0., 1., 4., 9., 16.]);
        assert_eq!(run(&["x := 0, 0.5 .. 2", "x ="]).to_vec(), vec![0., 0.5, 1., 1.5, 2.]);
        assert_eq!(run(&["v := [1;2;3]", "v[2] ="]).scalar().unwrap(), 3.0);
        assert_eq!(run(&["max(3, 7, 2) ="]).scalar().unwrap(), 7.0);
    }

    #[test]
    fn origin_and_tol() {
        assert_eq!(run(&["ORIGIN ="]).scalar().unwrap(), 0.0);
        assert_eq!(run(&["TOL ="]).scalar().unwrap(), 0.001);
        assert_eq!(
            run(&["ORIGIN := 1", "v := [10; 20; 30]", "v[1] ="]).scalar().unwrap(),
            10.0
        );
        assert_eq!(
            run(&["ORIGIN := 1", "v := [10; 20; 30]", "last(v) ="]).scalar().unwrap(),
            3.0
        );
        assert_eq!(
            run(&["ORIGIN := 1", "M := [1, 2, 3; 4, 5, 6; 7, 8, 9]", "M[2, 3] ="]).scalar().unwrap(),
            6.0
        );
        assert_eq!(
            run(&["ORIGIN := 1", "M := [1, 2, 3; 4, 5, 6; 7, 8, 9]", "submatrix(M, 2, 3, 2, 3) ="]).to_vec(),
            vec![5.0, 6.0, 8.0, 9.0]
        );
        assert_eq!(
            run(&["ORIGIN := 1", "v := [5; 8; 5; 9]", "match(5, v) ="]).to_vec(),
            vec![1.0, 3.0]
        );
        let mut env = Env::standard();
        env.vars.insert("ORIGIN".into(), Binding::Val(Value::num(1.0)));
        env.vars.insert("v".into(), Binding::Val(Value::Mat(Matrix::real_with_range(3, 1, vec![1.0, 2.0, 3.0], NODIM, false))));
        assert!(eval(&parse_expr("v[0]").unwrap(), &env).is_err());
        assert!(eval(&parse_expr("v[4]").unwrap(), &env).is_err());
    }

    #[test]
    fn combined_define_and_unit_display() {
        use crate::model::{calculate, Kind, Sheet};
        let mut s = Sheet::default();
        let id1 = s.add(Kind::Math, 10.0, 10.0, "x := 1000 mm = m");
        let id2 = s.add(Kind::Math, 10.0, 40.0, "y := 2 * x =");
        let id3 = s.add(Kind::Math, 10.0, 70.0, "p := 0.25 = %");
        let id4 = s.add(Kind::Math, 10.0, 100.0, "bad := 10 m = s");
        let c = calculate(&s);
        let r1 = c.results.get(&id1).unwrap();
        assert!(r1.error.is_none());
        let sh1 = r1.shown.as_ref().unwrap();
        assert!((sh1.value.scalar().unwrap() - 1.0).abs() < 1e-12);
        assert_eq!(unit_parts_text(&sh1.unit), "m");

        let r2 = c.results.get(&id2).unwrap();
        assert!((r2.shown.as_ref().unwrap().value.scalar().unwrap() - 2.0).abs() < 1e-12);

        let r3 = c.results.get(&id3).unwrap();
        let sh3 = r3.shown.as_ref().unwrap();
        assert!((sh3.value.scalar().unwrap() - 25.0).abs() < 1e-12);
        assert_eq!(unit_parts_text(&sh3.unit), "%");

        let r4 = c.results.get(&id4).unwrap();
        assert!(r4.error.is_some());
    }

    #[test]
    fn lexer_units_greek_and_booleans() {
        assert_eq!(run(&["ξ.0_тр := 4", "x.1 := 5", "ξ.0_тр + x.1 ="]).scalar().unwrap(), 9.0);
        assert_eq!(run(&["UR.c_max := 2", "p'_0 := 3", "UR.c_max * p'_0 ="]).scalar().unwrap(), 6.0);
        assert!((run(&["50% ="]).scalar().unwrap() - 0.5).abs() < 1e-12);
        assert!((run(&["200 * 15% ="]).scalar().unwrap() - 30.0).abs() < 1e-12);
        assert!((run(&["F := 2 MN", "F = kN"]).scalar().unwrap() - 2e6).abs() < 1e-6);
        assert!((run(&["P := 100 kPa", "P ="]).scalar().unwrap() - 1e5).abs() < 1e-6);
        assert_eq!(greek("xi"), "ξ");
        assert_eq!(greek("Omega"), "Ω");
        assert_eq!(greek("Lambda"), "Λ");
        assert_eq!(greek("psi"), "ψ");
        assert_eq!(run(&["∞ ="]).scalar().unwrap(), f64::INFINITY);
        assert_eq!(run(&["(1 < 2) && (3 < 4) ="]).scalar().unwrap(), 1.0);
        assert_eq!(run(&["(1 > 2) || (3 < 4) ="]).scalar().unwrap(), 1.0);
        assert_eq!(run(&["(1 < 2) ∧ (3 > 4) ="]).scalar().unwrap(), 0.0);
        assert_eq!(run(&["¬(1 < 2) ="]).scalar().unwrap(), 0.0);
        assert_eq!(run(&["!(1 > 2) ="]).scalar().unwrap(), 1.0);
        assert_eq!(run(&["5! ="]).scalar().unwrap(), 120.0);
    }

    #[test]
    fn mathcad15_functions() {
        // nthroot
        assert!((run(&["nthroot(3, -8) ="]).scalar().unwrap() + 2.0).abs() < 1e-12);
        let nr = run(&["nthroot(3, 27 m^3) ="]);
        assert!((nr.scalar().unwrap() - 3.0).abs() < 1e-12);
        assert!(dims_eq(&nr.dims(), &d(1., 0., 0., 0., 0.)));

        // Round vs round
        assert!((run(&["Round(12.37, 0.25) ="]).scalar().unwrap() - 12.25).abs() < 1e-12);
        assert!((run(&["round(3.14159, 2) ="]).scalar().unwrap() - 3.14).abs() < 1e-12);

        // atan2(x, y) in Mathcad 15 is angle from +x axis to (x, y), i.e. atan(y/x)
        assert!((run(&["atan2(1, 0) ="]).scalar().unwrap() - 0.0).abs() < 1e-12);
        assert!((run(&["atan2(0, 1) ="]).scalar().unwrap() - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert!((run(&["atan2(1, sqrt(3)) ="]).scalar().unwrap() - std::f64::consts::FRAC_PI_3).abs() < 1e-12);

        // log(x, b) & combinatorics
        assert!((run(&["log(8, 2) ="]).scalar().unwrap() - 3.0).abs() < 1e-12);
        assert!((run(&["log(100) ="]).scalar().unwrap() - 2.0).abs() < 1e-12);
        assert_eq!(run(&["gcd(48, 18) ="]).scalar().unwrap(), 6.0);
        assert_eq!(run(&["lcm(12, 18) ="]).scalar().unwrap(), 36.0);
        assert_eq!(run(&["combin(5, 2) ="]).scalar().unwrap(), 10.0);
        assert_eq!(run(&["permut(5, 2) ="]).scalar().unwrap(), 20.0);

        // Lazy if
        assert_eq!(run(&["x := -4", "if(x > 0, sqrt(x) + nope, 42) ="]).scalar().unwrap(), 42.0);

        // Matrix & vector functions
        assert_eq!(run(&["v := [2; 3; 4]", "prod(v) ="]).scalar().unwrap(), 24.0);
        assert_eq!(run(&["rows([1,2;3,4;5,6]) ="]).scalar().unwrap(), 3.0);
        assert_eq!(run(&["cols([1,2;3,4;5,6]) ="]).scalar().unwrap(), 2.0);
        assert_eq!(run(&["length([1;2;3;4]) ="]).scalar().unwrap(), 4.0);
        assert_eq!(run(&["augment([1;2], [3;4]) ="]).to_vec(), vec![1.0, 3.0, 2.0, 4.0]);
        assert_eq!(run(&["stack([1,2], [3,4]) ="]).to_vec(), vec![1.0, 2.0, 3.0, 4.0]);
        assert_eq!(run(&["reverse([1; 2; 3]) ="]).to_vec(), vec![3.0, 2.0, 1.0]);
        assert_eq!(run(&["sort([3; 1; 2]) ="]).to_vec(), vec![1.0, 2.0, 3.0]);
        assert_eq!(run(&["csort([3, 10; 1, 20; 2, 30], 0) ="]).to_vec(), vec![1.0, 20.0, 2.0, 30.0, 3.0, 10.0]);
        assert_eq!(run(&["diag([2; 5]) ="]).to_vec(), vec![2.0, 0.0, 0.0, 5.0]);
        assert_eq!(run(&["diag([2, 1; 0, 5]) ="]).to_vec(), vec![2.0, 5.0]);
        assert_eq!(run(&["tr([2, 1; 3, 5]) ="]).scalar().unwrap(), 7.0);
        assert_eq!(run(&["norm1([1, -2; 3, 4]) ="]).scalar().unwrap(), 6.0);
        assert_eq!(run(&["normi([1, -2; 3, 4]) ="]).scalar().unwrap(), 7.0);
        assert!((run(&["norm2([3, 0; 0, -5]) ="]).scalar().unwrap() - 5.0).abs() < 1e-12);

        // lsolve & polyroots
        let sol = run(&["A := [2, 1; 1, 3]", "b := [5; 10]", "lsolve(A, b) ="]).to_vec();
        assert!((sol[0] - 1.0).abs() < 1e-12 && (sol[1] - 3.0).abs() < 1e-12);

        let roots2 = run(&["polyroots([-2, 0, 1]) ="]).to_vec();
        assert!((roots2[0] + 2f64.sqrt()).abs() < 1e-12 && (roots2[1] - 2f64.sqrt()).abs() < 1e-12);

        // (x-1)(x-2)(x-3) = -6 + 11x - 6x^2 + x^3
        let roots3 = run(&["polyroots([-6, 11, -6, 1]) ="]).to_vec();
        assert!((roots3[0] - 1.0).abs() < 1e-9);
        assert!((roots3[1] - 2.0).abs() < 1e-9);
        assert!((roots3[2] - 3.0).abs() < 1e-9);

        // linterp & lookup
        assert!((run(&["vx := [0; 1; 2]", "vy := [0; 10; 30]", "linterp(vx, vy, 1.5) ="]).scalar().unwrap() - 20.0).abs() < 1e-12);
        assert!((run(&["vx := [0; 1; 2]", "vy := [0; 10; 30]", "linterp(vx, vy, 3) ="]).scalar().unwrap() - 50.0).abs() < 1e-12);
        assert_eq!(run(&["a := [10; 20; 30]", "b := [100; 200; 300]", "lookup(20, a, b) ="]).scalar().unwrap(), 200.0);

        // mean, stdev (population), Stdev (sample), var, Var, median
        assert!((run(&["v := [2; 4; 4; 4; 5; 5; 7; 9]", "mean(v) ="]).scalar().unwrap() - 5.0).abs() < 1e-12);
        assert!((run(&["v := [2; 4; 4; 4; 5; 5; 7; 9]", "stdev(v) ="]).scalar().unwrap() - 2.0).abs() < 1e-12);
        assert!((run(&["v := [2; 4; 4; 4; 5; 5; 7; 9]", "Stdev(v) ="]).scalar().unwrap() - (32.0f64 / 7.0).sqrt()).abs() < 1e-12);
        assert!((run(&["v := [2; 4; 4; 4; 5; 5; 7; 9]", "var(v) ="]).scalar().unwrap() - 4.0).abs() < 1e-12);
        assert!((run(&["v := [2; 4; 4; 4; 5; 5; 7; 9]", "Var(v) ="]).scalar().unwrap() - 32.0 / 7.0).abs() < 1e-12);
        assert!((run(&["median([1, 5, 2, 4]) ="]).scalar().unwrap() - 3.0).abs() < 1e-12);

        // Reciprocal trig & inverse hyperbolics
        assert!((run(&["sec(0) ="]).scalar().unwrap() - 1.0).abs() < 1e-12);
        assert!((run(&["csc(π/2) ="]).scalar().unwrap() - 1.0).abs() < 1e-12);
        assert!((run(&["cot(π/4) ="]).scalar().unwrap() - 1.0).abs() < 1e-12);
        assert!((run(&["asinh(sinh(1.2)) ="]).scalar().unwrap() - 1.2).abs() < 1e-12);
        assert!((run(&["acosh(cosh(1.2)) ="]).scalar().unwrap() - 1.2).abs() < 1e-12);
        assert!((run(&["atanh(tanh(0.5)) ="]).scalar().unwrap() - 0.5).abs() < 1e-12);
    }

    #[test]
    fn given_find_solve_blocks() {
        use crate::model::{calculate, Kind, Sheet};
        // 1. Nonlinear 2-variable solve block with symmetric guess (1, 1) and inequality
        let mut s = Sheet::default();
        s.add(Kind::Math, 10.0, 10.0, "x := 1");
        s.add(Kind::Math, 10.0, 30.0, "y := 1");
        s.add(Kind::Math, 10.0, 50.0, "Given");
        s.add(Kind::Math, 10.0, 70.0, "x + y == 3");
        s.add(Kind::Math, 10.0, 90.0, "x^2 + y^2 == 5");
        s.add(Kind::Math, 10.0, 110.0, "x > y");
        let id_sol = s.add(Kind::Math, 10.0, 130.0, "sol := Find(x, y) =");

        // 2. Parameterized solve block `f(p) := Find(z)`
        s.add(Kind::Math, 10.0, 160.0, "z := 1");
        s.add(Kind::Math, 10.0, 180.0, "Given");
        s.add(Kind::Math, 10.0, 200.0, "z^2 == p");
        s.add(Kind::Math, 10.0, 220.0, "z >= 0");
        s.add(Kind::Math, 10.0, 240.0, "f(p) := Find(z)");
        let id_fp = s.add(Kind::Math, 10.0, 260.0, "f(9) =");

        let c = calculate(&s);
        for (id, r) in &c.results {
            assert!(r.error.is_none(), "region {id} failed: {:?}", r.error);
        }
        let sol = c.results.get(&id_sol).unwrap().shown.as_ref().unwrap().value.to_vec();
        assert!((sol[0] - 2.0).abs() < 1e-6, "got x = {}", sol[0]);
        assert!((sol[1] - 1.0).abs() < 1e-6, "got y = {}", sol[1]);

        let f9 = c.results.get(&id_fp).unwrap().shown.as_ref().unwrap().value.scalar().unwrap();
        assert!((f9 - 3.0).abs() < 1e-6, "got f(9) = {f9}");

        // 3. Indexed solve block `lam[i] := Find(lam[i])` + scalar-to-vector reassignment
        let mut s2 = Sheet::default();
        s2.add(Kind::Math, 10.0, 10.0, "i := 1 .. 2");
        s2.add(Kind::Math, 10.0, 30.0, "q[1] := 4");
        s2.add(Kind::Math, 10.0, 50.0, "q[2] := 9");
        s2.add(Kind::Math, 10.0, 70.0, "lam[1] := 1");
        s2.add(Kind::Math, 10.0, 90.0, "lam[2] := 1");
        s2.add(Kind::Math, 10.0, 110.0, "Given");
        s2.add(Kind::Math, 10.0, 130.0, "lam[i]^2 == q[i]");
        let id_lam = s2.add(Kind::Math, 10.0, 150.0, "lam[i] := Find(lam[i]) =");
        s2.add(Kind::Math, 10.0, 180.0, "phi := 0.96");
        let id_phi = s2.add(Kind::Math, 10.0, 200.0, "phi[i] := lam[i] + 1 =");
        let c2 = calculate(&s2);
        for (id, r) in &c2.results {
            assert!(r.error.is_none(), "s2 region {id} failed: {:?}", r.error);
        }
        let lv = c2.results.get(&id_lam).unwrap().shown.as_ref().unwrap().value.to_vec();
        assert!((lv[1] - 2.0).abs() < 1e-5 && (lv[2] - 3.0).abs() < 1e-5, "lv={lv:?}");
        let pv = c2.results.get(&id_phi).unwrap().shown.as_ref().unwrap().value.to_vec();
        assert!((pv[1] - 3.0).abs() < 1e-5 && (pv[2] - 4.0).abs() < 1e-5, "pv={pv:?}");
    }

    #[test]
    fn program_blocks() {
        assert_eq!(run(&["prog(a <- 2; b <- a + 3; a * b) ="]).scalar().unwrap(), 10.0);
        assert_eq!(
            run(&["f(x) := prog(if(x > 0, x^2); otherwise(-x))", "f(3) ="]).scalar().unwrap(),
            9.0
        );
        assert_eq!(
            run(&["f(x) := prog(if(x > 0, x^2); otherwise(-x))", "f(-4) ="]).scalar().unwrap(),
            4.0
        );
        assert_eq!(
            run(&["prog(s <- 0; for(i, 1..5, s <- s + i); s) ="]).scalar().unwrap(),
            15.0
        );
        assert_eq!(
            run(&["prog(k <- 1; while(k < 10, k <- k * 2); return(k)) ="]).scalar().unwrap(),
            16.0
        );
        assert_eq!(
            run(&["prog(a ← 2; b ← a + 3; a * b) ="]).scalar().unwrap(),
            10.0
        );
        assert_eq!(
            run(&["prog(for(i, 1..10, if(i == 4, return(i * 10))); 0) ="]).scalar().unwrap(),
            40.0
        );
        assert_eq!(
            run(&["prog(x <- -5; y <- if(x > 0, 1, 2); y) ="]).scalar().unwrap(),
            2.0
        );
        assert_eq!(
            run(&["prog(x <- -5; if(x > 0, 1, 2) + 10) ="]).scalar().unwrap(),
            12.0
        );
    }

    #[test]
    fn p6a_arrays_and_function_mapping() {
        assert_eq!(run(&["submatrix([1,2;3,4],1,0,1,0)"]).to_vec(),vec![4.,3.,2.,1.]);
        assert_eq!(run(&["match(\"degrees\",[\"x\",\"degrees\";1,2])[0]"]).to_vec(),vec![0.,1.]);
        assert_eq!(run(&["match(\"a\",[\"a\";\"b\";\"a\"])"]).to_vec(),vec![0.,2.]);
        assert_eq!(run(&["f(x) := x^2", "funmap([1,2;3,4],f)"]).to_vec(),vec![1.,4.,9.,16.]);
        assert_eq!(run(&["recenter([1,2;3,4])"]).to_vec(),vec![4.,3.,2.,1.]);
        let x=run(&["center([1i,2i;3i,4i])"]);
        assert!(matches!(x,Value::Mat(m) if m.get_imag(0,0)==4.));
        assert_eq!(run(&["scale([3i,4i],0,10)"]).to_vec(),vec![0.,10.]);
        assert!((run(&["phase(1i)"]).scalar().unwrap()-std::f64::consts::FRAC_PI_2).abs()<1e-12);
        assert_eq!(run(&["phase([1,-1;1i,-1i])"]).to_vec(),vec![0.,std::f64::consts::PI,std::f64::consts::FRAC_PI_2,-std::f64::consts::FRAC_PI_2]);
        assert_eq!(run(&["gray_to_rgb([0,1],[10,20;30,40;50,60])"]).to_vec(),vec![10.,20.,30.,40.,50.,60.]);
        assert_eq!(run(&["gray_to_rgb([5],[0,0,10,20;10,100,110,120])"]).to_vec(),vec![50.,60.,70.]);
    }

    #[test]
    fn disable_calc_skips_eval() {
        use crate::model::{calculate, Kind, Sheet};
        let mut s = Sheet::default();
        let id_ok = s.add(Kind::Math, 10.0, 10.0, "a := 7 =");
        let id_dis = s.add(Kind::Math, 10.0, 40.0, "b := undefined_var + 1 =");
        s.get_mut(id_dis).unwrap().disable_calc = Some(true);
        let id_use = s.add(Kind::Math, 10.0, 70.0, "b =");

        let c = calculate(&s);
        let r_ok = c.results.get(&id_ok).unwrap();
        assert!(r_ok.error.is_none());
        assert_eq!(r_ok.shown.as_ref().unwrap().value.scalar().unwrap(), 7.0);

        let r_dis = c.results.get(&id_dis).unwrap();
        assert!(r_dis.stmt.is_some());
        assert!(r_dis.error.is_none());
        assert!(r_dis.shown.is_none());

        let r_use = c.results.get(&id_use).unwrap();
        assert!(r_use.error.is_some());
    }

    #[test]
    fn russian_si_units_work() {
        assert!((run(&["(500 кПа) / (10 Па) ="]).scalar().unwrap() - 50000.0).abs() < 1e-6);
        assert!((run(&["p := 200 кПа", "m := 5 кг", "s := 2 с", "(p * 10 см^2) / Н ="]).scalar().unwrap() - 200.0).abs() < 1e-6);
        assert!((run(&["(100 Дж / кг) / (1 J / kg) ="]).scalar().unwrap() - 100.0).abs() < 1e-6);
    }

    #[test]
    fn rkfixed_ode_and_prog_local_index_def() {
        let ode1 = run(&[
            "y0 := [10]",
            "D1(t, y) := [-0.5 * y[0]]",
            "S1 := rkfixed(y0, 0, 4, 40, D1)",
            "S1[40, 1] =",
        ])
        .scalar()
        .unwrap();
        assert!((ode1 - 10.0 * (-2.0f64).exp()).abs() < 1e-5, "ode1={ode1}");

        let ode2 = run(&[
            "Y0 := [1; 0]",
            "D2(t, Y) := [Y[1]; -Y[0]]",
            "S2 := rkfixed(Y0, 0, π, 100, D2)",
            "S2[100, 1] =",
        ])
        .scalar()
        .unwrap();
        assert!((ode2 + 1.0).abs() < 1e-6, "ode2={ode2}");

        // Higher-order function passing works too:
        let ho = run(&[
            "wrap(x0, Dfn) := rkfixed(x0, 0, 4, 40, Dfn)",
            "D1(t, y) := [-0.5 * y[0]]",
            "S := wrap([10], D1)",
            "S[40, 1] =",
        ])
        .scalar()
        .unwrap();
        assert!((ho - ode1).abs() < 1e-12);

        // 1D & 2D local indexed assignment inside prog(...)
        let mat_prog = run(&[
            "M := prog(for(i, 0..2, for(j, 0..2, Z[i, j] <- i * 10 + j)); return(Z))",
            "M[2, 1] =",
        ])
        .scalar()
        .unwrap();
        assert_eq!(mat_prog, 21.0);
    }
}

#[cfg(test)]
mod stage1b_tests {
    use super::*;

    #[test]
    fn improper_integrals() {
        let env = Env::standard();
        let run = |sources: &[&str]| eval(&parse_expr(sources[0]).unwrap(), &env).unwrap();
        assert!((run(&["int(exp(-x), x, 0, \u{221e})"]).scalar().unwrap() - 1.0).abs() < 1e-8);
        assert!((run(&["int(exp(-x^2), x, -\u{221e}, \u{221e})"]).scalar().unwrap() - std::f64::consts::PI.sqrt()).abs() < 1e-8);

        assert!((integrate_gk15(0.0, f64::INFINITY, 1e-10, &mut |x| Ok((-x).exp())).unwrap() - 1.0).abs() < 1e-9);
        assert!((integrate_gk15(f64::NEG_INFINITY, f64::INFINITY, 1e-10, &mut |x| Ok((-x*x).exp())).unwrap() - std::f64::consts::PI.sqrt()).abs() < 1e-9);
    }

    #[test]
    fn quadrature_and_itp_compatibility() {
        assert!((integrate_gk15(1.0, 0.0, 1e-10, &mut |x| Ok(x*x)).unwrap() + 1.0/3.0).abs() < 1e-10);
        assert!(integrate_gk15(0.0, 1.0, 1e-10, &mut |_| Ok(f64::NAN)).is_err());
        assert_eq!(integrate_gk15(0.0, 1.0, 1e-10, &mut |_| Err("evaluation failed".into())).unwrap_err(), "evaluation failed");
        let env = Env::standard();
        for (expr, expected) in [("root(x^2-2,x,0,2)", 2f64.sqrt()),
            ("root(2-x^2,x,2,0)", 2f64.sqrt()), ("root(x,x,0,2)", 0.0),
            ("root(x-2,x,0,2)", 2.0), ("root(x,x,0,0)", 0.0)] {
            let actual = eval(&parse_expr(expr).unwrap(), &env).unwrap().scalar().unwrap();
            assert!((actual-expected).abs() < 1e-7, "{expr}: {actual}");
        }
    }
}

#[cfg(test)]
mod comparison_worksheet_tests {
    #[test]
    fn comparison_vault_calculates_without_errors() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures").join("worksheets");
        for name in [
            "01_new_capabilities_faer.calc",
            "02_accuracy_quadrature_stats_roots.calc",
            "03_performance_fft_matrices_units.calc",
            "04_multithreading_and_stage1c.calc",
            "05_stage3_solvers_ad_ode.calc",
            "06_stage4_symbolic_cas.calc",
        ] {
            let path = base.join(name);
            let sheet = crate::vault::load(&path).expect("load comparison worksheet");
            assert_eq!(sheet.decimals, 10);
            let calc = crate::model::calculate_in_dir(&sheet, Some(base.clone()));
            for region in &sheet.regions {
                if region.kind == crate::model::Kind::Math {
                    let result = calc.results.get(&region.id).expect("math region calculated");
                    assert!(result.error.is_none(), "{name}, region {} ({}): {:?}", region.id, region.text, result.error);
                }
            }
        }
    }
}

#[cfg(test)]
mod p4_tests {
 use super::*;
 #[test] fn strings_and_tuple() {
 let env=Env::standard();
 for (src,want) in [("[\"a\";\"b\"][0]","a"),("[\"a\",\"b\"][0,1]","b")] { assert!(matches!(eval(&parse_expr(src).unwrap(),&env).unwrap(),Value::Str(s) if s==want)); }
 for (src,want) in [("rows([\"a\";\"b\"])",2.),("cols([\"a\";\"b\"])",1.),("length([\"a\";\"b\"])",2.)] { assert_eq!(eval(&parse_expr(src).unwrap(),&env).unwrap().scalar().unwrap(),want); }
 assert_eq!(eval(&parse_expr("((1+2+3)/3,(4+5+6)/3)").unwrap(),&env).unwrap().to_vec(),vec![2.,5.]);
 }
}

#[cfg(test)]
mod p5a_tests {
    use super::*;
    fn expr(s:&str, env:&Env)->Value {eval(&parse_expr(s).unwrap(),env).unwrap()}
    #[test]
    fn mixed_and_numeric_extraction() {
        let mut env=Env::standard();
        env.vars.insert("Data".into(),Binding::Val(expr(r#"["time", "degrees"; 1, 96.5; 2, 97]"#,&env)));
        assert!(matches!(expr("Data[0,1]",&env),Value::Str(s) if s=="degrees"));
        for (s,want) in [("rows(Data)",3.),("cols(Data)",2.),("length(Data)",6.),("last(Data)",5.)] {assert_eq!(expr(s,&env).scalar().unwrap(),want);}
        for s in ["submatrix(Data,1,2,0,1)","row(Data,1)","col(submatrix(Data,1,2,0,1),1)"] {assert!(matches!(expr(s,&env),Value::Mat(_)));}
        assert!(matches!(expr("row(Data,0)",&env),Value::StrMat{..}));
        let v=expr("[1;2]",&env);
        assign_index("spots", &[Expr::Num(0.)], &parse_expr("augment([1;2],[3;4])").unwrap(), &mut env).unwrap();
        assert!(matches!(expr("spots[0]",&env),Value::Mat(m) if m.rows==2 && m.cols==2));
        assert!(matches!(expr("[spots[0]; [5;6]]",&env),Value::StrMat{..}));
        env.vars.insert("v".into(),Binding::Val(v));
    }
    #[test]
    fn defaults() {
        let mut env=Env::standard();
        assert_eq!(expr("FRAME",&env).scalar().unwrap(),0.);
        assert_eq!(expr("mrad",&env).scalar().unwrap(),0.001);
        env.vars.insert("FRAME".into(),Binding::Val(Value::num(8.)));
        assert_eq!(expr("FRAME",&env).scalar().unwrap(),8.);
    }
}

#[cfg(test)]
mod p5b_tests {
 use super::*;
 #[test] fn piecewise_gk15(){let v=adaptive_gk15(0.,0.5,1e-10,&mut |x|Ok(if x<0.2 {x}else{0.2}),24).unwrap();assert!((v-0.08).abs()<1e-9);}
}
