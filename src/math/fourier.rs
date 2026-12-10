use super::{Complex, Matrix, Value};
use std::f64::consts::TAU;

pub(super) fn call(name: &str, values: &[Value]) -> Option<Result<Value, String>> {
    if !matches!(
        name,
        "fft" | "ifft" | "FFT" | "IFFT" | "cfft" | "icfft" | "CFFT" | "ICFFT"
    ) {
        return None;
    }
    Some(transform(name, values))
}

fn transform(name: &str, values: &[Value]) -> Result<Value, String> {
    let [Value::Mat(m)] = values else {
        return Err(format!("{name} expects one vector"));
    };
    if m.data.is_empty() || (m.rows != 1 && m.cols != 1) {
        return Err(format!("{name} expects a nonempty vector"));
    }
    let half_spectrum = matches!(name, "fft" | "ifft" | "FFT" | "IFFT");
    let inverse = matches!(name, "icfft" | "ICFFT" | "ifft" | "IFFT");
    let engineering = name.as_bytes()[0].is_ascii_uppercase();
    let mut data: Vec<_> = m.complex_values().collect();

    if half_spectrum && inverse {
        let n = 2 * (data.len() - 1);
        if n != 0 && !n.is_power_of_two() {
            return Err(format!(
                "{name} expects N/2+1 coefficients for a power-of-two N"
            ));
        }
        let edge = |z: Complex| z.im.abs() <= 1e-12 * z.re.abs().max(1.0);
        if !edge(data[0]) || !edge(*data.last().unwrap()) {
            return Err(format!("{name} requires real DC and Nyquist coefficients"));
        }
        data[0].im = 0.0;
        if n > 0 {
            data[n / 2].im = 0.0;
            data.extend((1..n / 2).rev().map(|k| m.at(k).conj()));
        }
    } else if half_spectrum && (m.is_complex() || !data.len().is_power_of_two()) {
        return Err(format!("{name} requires real input of power-of-two length"));
    }

    let n = data.len();
    let direction = if inverse == engineering { 1.0 } else { -1.0 };
    if n.is_power_of_two() {
        radix_two(&mut data, direction);
    } else {
        data = bluestein(&data, direction);
    }
    let scale = if engineering {
        if inverse { 1.0 } else { 1.0 / n as f64 }
    } else {
        1.0 / (n as f64).sqrt()
    };
    if half_spectrum && !inverse {
        data.truncate(n / 2 + 1);
        data[0].im = 0.0;
        data[n / 2].im = 0.0;
    }
    let (rows, cols) = if m.rows == 1 && m.cols > 1 {
        (1, data.len())
    } else {
        (data.len(), 1)
    };
    let samples = data.into_iter().map(|z| z.scale(scale));
    Ok(Value::Mat(if half_spectrum && inverse {
        Matrix::real(rows, cols, samples.map(|z| z.re).collect(), m.dims)
    } else {
        Matrix::from_complex(rows, cols, samples, m.dims, false)
    }))
}

fn phase(angle: f64) -> Complex {
    let (sin, cos) = angle.sin_cos();
    Complex::new(cos, sin)
}

fn radix_two(data: &mut [Complex], direction: f64) {
    let n = data.len();
    if n == 1 {
        return;
    }
    for i in 1..n {
        let j = i.reverse_bits() >> (usize::BITS - n.trailing_zeros());
        if i < j {
            data.swap(i, j);
        }
    }

    let mut size = 2;
    while size <= n {
        let half = size / 2;
        let increment = direction * TAU / size as f64;
        for block in data.chunks_exact_mut(size) {
            let (left, right) = block.split_at_mut(half);
            for (k, (a, b)) in left.iter_mut().zip(right).enumerate() {
                let t = *b * phase(increment * k as f64);
                *b = *a - t;
                *a = *a + t;
            }
        }
        size *= 2;
    }
}

fn bluestein(data: &[Complex], direction: f64) -> Vec<Complex> {
    let n = data.len();
    let size = (2 * n - 1).next_power_of_two();
    let chirp = |k: usize| {
        let square = ((k as u64).pow(2) % (2 * n as u64)) as f64;
        phase(direction * TAU * square / (2 * n) as f64)
    };
    let mut signal = vec![Complex::default(); size];
    let mut kernel = signal.clone();
    kernel[0] = Complex::ONE;
    for (k, z) in data.iter().enumerate() {
        let c = chirp(k);
        signal[k] = *z * c;
        if k != 0 {
            kernel[k] = c.conj();
            kernel[size - k] = c.conj();
        }
    }
    radix_two(&mut signal, -1.0);
    radix_two(&mut kernel, -1.0);
    for (a, b) in signal.iter_mut().zip(kernel) {
        *a = *a * b;
    }
    radix_two(&mut signal, 1.0);
    signal.truncate(n);
    for (k, z) in signal.iter_mut().enumerate() {
        *z = (*z * chirp(k)).scale(1.0 / size as f64);
    }
    signal
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Env, eval, parse_expr};

    #[test]
    fn fourier_round_trips_and_sinusoid_peaks() {
        let env = Env::standard();
        let calc = |source: &str| eval(&parse_expr(source).unwrap(), &env).unwrap();
        for (inverse, forward, signal) in [
            ("icfft", "cfft", "[1; 2i; -3; 4; 5-1i]"),
            ("ICFFT", "CFFT", "[1; 2i; -3; 4; 5-1i]"),
            ("ifft", "fft", "[1; -2; 3; 4]"),
            ("IFFT", "FFT", "[1, -2, 3, 4]"),
            ("ifft", "fft", "[7]"),
        ] {
            let Value::Mat(expected) = calc(signal) else {
                panic!()
            };
            let expression = format!("{inverse}({forward}({signal}))");
            let Value::Mat(actual) = calc(&expression) else {
                panic!()
            };
            assert_eq!((actual.rows, actual.cols), (expected.rows, expected.cols));
            for (a, b) in actual.complex_values().zip(expected.complex_values()) {
                assert!((a - b).abs() < 1e-12);
            }
        }
        for (name, imag) in [("fft", 2.0_f64.sqrt()), ("FFT", -0.5)] {
            let Value::Mat(spectrum) = calc(&format!("{name}([0; 1; 0; -1; 0; 1; 0; -1])")) else {
                panic!()
            };
            assert_eq!(spectrum.rows, 5);
            for (k, z) in spectrum.complex_values().enumerate() {
                assert!((z - Complex::new(0.0, if k == 2 { imag } else { 0.0 })).abs() < 1e-12);
            }
        }
        assert!(eval(&parse_expr("fft([1; 2; 3])").unwrap(), &env).is_err());
    }
}
