use std::f64::consts::{FRAC_PI_2, PI};
use std::ops::{Add, Div, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub const I: Self = Self::new(0.0, 1.0);
    pub const ONE: Self = Self::new(1.0, 0.0);

    pub const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    pub fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }

    pub fn arg(self) -> f64 {
        let angle = self.im.atan2(self.re);
        if angle == -PI { PI } else { angle }
    }

    pub fn conj(self) -> Self {
        Self::new(self.re, -self.im)
    }

    pub fn scale(self, factor: f64) -> Self {
        Self::new(self.re * factor, self.im * factor)
    }

    pub fn exp(self) -> Self {
        let (sin, cos) = self.im.sin_cos();
        let magnitude = self.re.exp();
        if self.im == 0.0 {
            Self::new(magnitude, 0.0)
        } else {
            Self::new(magnitude * cos, magnitude * sin)
        }
    }

    pub fn ln(self) -> Self {
        let scale = self.re.abs().max(self.im.abs());
        let log_abs = if scale > 0.0 && scale.is_finite() {
            scale.ln() + (self.re / scale).hypot(self.im / scale).ln()
        } else {
            self.abs().ln()
        };
        Self::new(log_abs, self.arg())
    }

    pub fn sqrt(self) -> Self {
        if self.im == 0.0 {
            return if self.re < 0.0 {
                Self::new(0.0, (-self.re).sqrt())
            } else {
                Self::new(self.re.sqrt(), 0.0)
            };
        }
        let scale = self.re.abs().max(self.im.abs());
        let scaled_re = self.re / scale;
        let scaled_im = self.im / scale;
        let major = scale.sqrt() * ((scaled_re.hypot(scaled_im) + scaled_re.abs()) / 2.0).sqrt();
        if self.re >= 0.0 {
            Self::new(major, self.im / (2.0 * major))
        } else {
            Self::new(self.im.abs() / (2.0 * major), major.copysign(self.im))
        }
    }

    pub fn pow(self, exponent: Self) -> Self {
        if exponent.im == 0.0 {
            if self.im == 0.0 && (self.re >= 0.0 || exponent.re.fract() == 0.0) {
                return Self::new(self.re.powf(exponent.re), 0.0);
            }
            if exponent.re.fract() == 0.0 && exponent.re.abs() <= i32::MAX as f64 {
                let mut n = (exponent.re as i32).unsigned_abs();
                let mut base = if exponent.re < 0.0 { Self::ONE / self } else { self };
                let mut result = Self::ONE;
                while n > 0 {
                    if n % 2 == 1 {
                        result = result * base;
                    }
                    n /= 2;
                    if n > 0 {
                        base = base * base;
                    }
                }
                return result;
            }
        }
        (exponent * self.ln()).exp()
    }

    pub fn sin(self) -> Self {
        if self.im == 0.0 {
            return Self::new(self.re.sin(), 0.0);
        }
        Self::new(self.re.sin() * self.im.cosh(), self.re.cos() * self.im.sinh())
    }

    pub fn cos(self) -> Self {
        if self.im == 0.0 {
            return Self::new(self.re.cos(), 0.0);
        }
        Self::new(self.re.cos() * self.im.cosh(), -self.re.sin() * self.im.sinh())
    }

    pub fn tan(self) -> Self {
        if self.im == 0.0 {
            return Self::new(self.re.tan(), 0.0);
        }
        let decay = -2.0 * self.im.abs();
        let weight = decay.exp();
        if weight == 0.0 {
            return Self::new(0.0, self.im.signum());
        }
        let loss = -decay.exp_m1();
        let scaled = loss * loss + 4.0 * weight * self.re.cos().powi(2);
        Self::new(2.0 * weight * (2.0 * self.re).sin() / scaled, (loss * (1.0 + weight)).copysign(self.im) / scaled)
    }

    pub fn sinh(self) -> Self {
        if self.im == 0.0 {
            return Self::new(self.re.sinh(), 0.0);
        }
        Self::new(self.re.sinh() * self.im.cos(), self.re.cosh() * self.im.sin())
    }

    pub fn cosh(self) -> Self {
        if self.im == 0.0 {
            return Self::new(self.re.cosh(), 0.0);
        }
        Self::new(self.re.cosh() * self.im.cos(), self.re.sinh() * self.im.sin())
    }

    pub fn tanh(self) -> Self {
        if self.im == 0.0 {
            return Self::new(self.re.tanh(), 0.0);
        }
        let w = (Self::I * self).tan();
        Self::new(w.im, -w.re)
    }

    pub fn asin(self) -> Self {
        if self.im == 0.0 && self.re.abs() <= 1.0 {
            return Self::new(self.re.asin(), 0.0);
        }
        // Distances to ±1 give the principal branch without subtracting
        // nearly equal complex numbers near the cuts.
        let plus = (self.re + 1.0).hypot(self.im);
        let minus = (self.re - 1.0).hypot(self.im);
        let mean = 0.5 * plus + 0.5 * minus;
        let side = if self.im == 0.0 && self.re > 1.0 { -1.0 } else { self.im.signum() };
        Self::new((self.re / mean).clamp(-1.0, 1.0).asin(), side * mean.max(1.0).acosh())
    }

    pub fn acos(self) -> Self {
        if self.im == 0.0 && self.re.abs() <= 1.0 {
            return Self::new(self.re.acos(), 0.0);
        }
        let z = self.asin();
        Self::new(FRAC_PI_2 - z.re, -z.im)
    }

    pub fn atan(self) -> Self {
        if self.im == 0.0 {
            return Self::new(self.re.atan(), 0.0);
        }
        let re = 0.5 * (2.0 * self.re).atan2(1.0 - self.re * self.re - self.im * self.im);
        let im = 0.5 * (self.re.hypot(self.im + 1.0).ln() - self.re.hypot(self.im - 1.0).ln());
        Self::new(re, im)
    }

    pub fn signum(self) -> Self {
        let scale = self.re.abs().max(self.im.abs());
        if scale == 0.0 {
            return Self::ONE;
        }
        let normalized = Self::new(self.re / scale, self.im / scale);
        normalized.scale(1.0 / normalized.abs())
    }
}

impl Add for Complex {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.re + rhs.re, self.im + rhs.im)
    }
}

impl Sub for Complex {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        self + -rhs
    }
}

impl Neg for Complex {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.re, -self.im)
    }
}

impl Mul for Complex {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self {
        Self::new(self.re * rhs.re - self.im * rhs.im, self.re * rhs.im + self.im * rhs.re)
    }
}

impl Div for Complex {
    type Output = Self;
    fn div(self, rhs: Self) -> Self {
        let scale = rhs.re.abs().max(rhs.im.abs());
        if scale == 0.0 {
            return Self::new(self.re / scale, self.im / scale);
        }
        let (br, bi) = (rhs.re / scale, rhs.im / scale);
        let (ar, ai) = (self.re / scale, self.im / scale);
        let norm = br * br + bi * bi;
        Self::new((ar * br + ai * bi) / norm, (ai * br - ar * bi) / norm)
    }
}
