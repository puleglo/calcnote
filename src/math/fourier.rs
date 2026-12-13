use super::{Complex, Matrix, Value};
use num_complex::Complex64;
use rustfft::{FftDirection, FftPlanner};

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
    if m.is_empty() {
        return Err(format!("{name} expects a nonempty vector"));
    }
    let matrix = m.rows > 1 && m.cols > 1;
    let half_spectrum = !matrix && matches!(name, "fft" | "ifft" | "FFT" | "IFFT");
    let inverse = matches!(name, "icfft" | "ICFFT" | "ifft" | "IFFT");
    let engineering = name.as_bytes()[0].is_ascii_uppercase();
    let mut data: Vec<Complex> = m.complex_values().collect();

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
        }
    } else if half_spectrum && (m.is_complex() || !data.len().is_power_of_two()) {
        return Err(format!("{name} requires real input of power-of-two length"));
    }

    let n = if half_spectrum && inverse {
        (2 * (data.len() - 1)).max(1)
    } else {
        data.len()
    };
    let direction = if inverse == engineering {
        FftDirection::Inverse
    } else {
        FftDirection::Forward
    };
    let mut fft_data: Vec<Complex64> = data.iter().map(|z| Complex64::new(z.re, z.im)).collect();
    if half_spectrum {
        let mut planner = realfft::RealFftPlanner::<f64>::new();
        if inverse {
            if !engineering {
                for z in &mut fft_data {
                    *z = z.conj();
                }
            }
            let mut output = vec![0.0; n];
            planner
                .plan_fft_inverse(n)
                .process(&mut fft_data, &mut output)
                .map_err(|e| e.to_string())?;
            fft_data = output.into_iter().map(|x| Complex64::new(x, 0.0)).collect();
        } else {
            let mut input = m.real_data().clone();
            fft_data = vec![Complex64::default(); n / 2 + 1];
            planner
                .plan_fft_forward(n)
                .process(&mut input, &mut fft_data)
                .map_err(|e| e.to_string())?;
            if !engineering {
                for z in &mut fft_data {
                    *z = z.conj();
                }
            }
        }
    } else {
        let mut planner = FftPlanner::<f64>::new();
        if matrix {
            let row = planner.plan_fft(m.cols, direction);
            for x in fft_data.chunks_mut(m.cols) {
                row.process(x);
            }
            let col = planner.plan_fft(m.rows, direction);
            for j in 0..m.cols {
                let mut x: Vec<_> = (0..m.rows).map(|i| fft_data[i * m.cols + j]).collect();
                col.process(&mut x);
                for i in 0..m.rows {
                    fft_data[i * m.cols + j] = x[i];
                }
            }
        } else {
            planner.plan_fft(n, direction).process(&mut fft_data);
        }
    }
    data = fft_data
        .into_iter()
        .map(|z| Complex::new(z.re, z.im))
        .collect();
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
    let (rows, cols) = if matrix {
        (m.rows, m.cols)
    } else if m.rows == 1 && m.cols > 1 {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Env, eval, parse_expr};

    #[test]
    fn fourier_round_trips_and_sinusoid_peaks() {
        let env = Env::standard();
        let calc = |source: &str| eval(&parse_expr(source).unwrap(), &env).unwrap();
        for (inverse, forward, signal) in [
            ("icfft", "cfft", "[1,2i,3;4,5,6]"),
            ("ICFFT", "CFFT", "[1,2;3,4]"),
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
