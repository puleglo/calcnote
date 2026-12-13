use super::{
    Binding, Env, Expr, Matrix, NODIM, UserFunc, Value, eval, is_dimless, named_call,
    sample_user_function, unwrap_var_name,
};
use std::sync::Arc;
use faer::linalg::solvers::Solve;

type Vector = Vec<f64>;
type ResultVector = Result<Vector, String>;
type Derivative<'a> = dyn FnMut(f64, &[f64]) -> ResultVector + 'a;
type Jacobian<'a> = dyn FnMut(f64, &[f64]) -> ResultVector + 'a;

const INTERPOLATE: &str = "\0ode_interpolate";
const TABLE: &str = "\0ode_solution";
const STATE: [&str; 3] = ["\0ode_y", "\0ode_dy", "\0ode_ddy"];

#[derive(Clone, Copy)]
enum Method {
    Explicit,
    BulirschStoer,
    Radau,
    Bdf,
}

pub(super) fn call(name: &str, args: &[Expr], env: &Env) -> Option<Result<Value, String>> {
    match name {
        "Rkadapt" | "rkadapt" => Some(matrix_solver(name, Method::Explicit, args, env)),
        "Bulstoer" => Some(matrix_solver(name, Method::BulirschStoer, args, env)),
        "Radau" | "Stiffb" | "Stiffr" => Some(matrix_solver(name, Method::Radau, args, env)),
        "BDF" => Some(matrix_solver(name, Method::Bdf, args, env)),
        "sbval" => Some(shoot(args, env)),
        "Odesolve" | "odesolve" => Some(Err(
            "Odesolve must be assigned to a solution function after Given".into(),
        )),
        INTERPOLATE => Some(interpolate(args, env)),
        _ => None,
    }
}

fn number(expr: &Expr, label: &str, env: &Env) -> Result<f64, String> {
    let n = eval(expr, env)?.plain_scalar(label)?;
    if n.is_finite() {
        Ok(n)
    } else {
        Err(format!("{label} must be finite"))
    }
}

fn vector(value: Value, label: &str) -> ResultVector {
    if !is_dimless(&value.dims()) || matches!(&value, Value::Mat(m) if m.rows > 1 && m.cols > 1) {
        return Err(format!("{label} must be a dimensionless vector or scalar"));
    }
    let data = value.real_vec()?;
    if data.is_empty() || data.iter().any(|x| !x.is_finite()) {
        return Err(format!("{label} must contain finite values"));
    }
    Ok(data)
}

fn sample(name: &str, t: f64, y: &[f64], env: &Env) -> Result<Value, String> {
    sample_user_function(
        name,
        &[
            Value::num(t),
            Value::Mat(Matrix::real(y.len(), 1, y.to_vec(), NODIM)),
        ],
        env,
    )
}

fn derivative(name: &str, t: f64, y: &[f64], env: &Env) -> ResultVector {
    let data = vector(sample(name, t, y, env)?, name)?;
    if data.len() == y.len() {
        Ok(data)
    } else {
        Err(format!("{name} must return a {}-element vector", y.len()))
    }
}

fn jacobian(name: &str, t: f64, y: &[f64], env: &Env) -> ResultVector {
    let n = y.len();
    let value = sample(name, t, y, env)?;
    match value {
        Value::Mat(m)
            if m.rows == n
                && (m.cols == n || m.cols == n + 1)
                && !m.is_complex()
                && is_dimless(&m.dims)
                && m.real_data().iter().all(|x| x.is_finite()) =>
        {
            if m.cols == n {
                Ok(m.real_data())
            } else {
                // In the augmented Mathcad form the first column is ∂D/∂t.
                Ok(m.real_data()
                    .chunks_exact(n + 1)
                    .flat_map(|row| row[1..].iter().copied())
                    .collect())
            }
        }
        Value::Num(x, dims) if n == 1 && is_dimless(&dims) && x.is_finite() => Ok(vec![x]),
        _ => Err(format!(
            "{name} must return a real {n} × {n} Jacobian or an augmented Jacobian"
        )),
    }
}

fn matrix_solver(name: &str, method: Method, args: &[Expr], env: &Env) -> Result<Value, String> {
    if !(args.len() == 5 || args.len() == 6 && matches!(name, "Stiffb" | "Stiffr")) {
        return Err(format!(
            "{name} expects y0, x1, x2, npoints, D{}",
            if matches!(name, "Stiffb" | "Stiffr") {
                " [, J]"
            } else {
                ""
            }
        ));
    }
    let y = vector(eval(&args[0], env)?, "initial state")?;
    let (a, b) = (number(&args[1], "x1", env)?, number(&args[2], "x2", env)?);
    let points = number(&args[3], "npoints", env)?;
    if !(1.0..=50_000.0).contains(&points) || points.fract() != 0.0 {
        return Err("npoints must be an integer between 1 and 50,000".into());
    }
    let points = points as usize;
    let cols = y.len() + 1;
    if (points + 1).saturating_mul(cols) > 250_000 {
        return Err("ODE solution matrix exceeds 250,000 elements".into());
    }
    if matches!(method, Method::Radau | Method::Bdf) && y.len() > 128 {
        return Err("the dense stiff solver supports up to 128 state variables".into());
    }
    let d = named_call(&args[4], 2, env)?;
    let j = args.get(5).map(|arg| named_call(arg, 2, env)).transpose()?;
    let mut f = |t, state: &[f64]| derivative(&d, t, state, env);
    let mut jac = |t, state: &[f64]| jacobian(j.as_deref().unwrap(), t, state, env);
    let jac: Option<&mut Jacobian<'_>> = j.is_some().then_some(&mut jac);
    let mut solver = Integrator::new(method, &mut f, jac, a, b, env.tol())?;
    let grid = |i| {
        if i == points {
            b
        } else {
            a + (b - a) * (i as f64 / points as f64)
        }
    };
    let mut data = Vec::with_capacity((points + 1) * cols);
    let (mut t, mut y) = (a, y);
    data.push(t);
    data.extend_from_slice(&y);
    for i in 1..=points {
        let target = grid(i);
        solver.advance(&mut t, &mut y, target)?;
        data.push(target);
        data.extend_from_slice(&y);
    }
    Ok(Value::Mat(Matrix::real(points + 1, cols, data, NODIM)))
}

struct Integrator<'a> {
    method: Method,
    f: &'a mut Derivative<'a>,
    jac: Option<&'a mut Jacobian<'a>>,
    step: f64,
    tolerance: f64,
    attempts: usize,
}

impl<'a> Integrator<'a> {
    fn new(
        method: Method,
        f: &'a mut Derivative<'a>,
        jac: Option<&'a mut Jacobian<'a>>,
        a: f64,
        b: f64,
        tolerance: f64,
    ) -> Result<Self, String> {
        let span = (b - a).abs();
        if !span.is_finite() {
            return Err("ODE interval is too large".into());
        }
        Ok(Self {
            method,
            f,
            jac,
            step: (span / 16.0).max(f64::MIN_POSITIVE),
            tolerance: tolerance.clamp(1e-12, 1e-8),
            attempts: 0,
        })
    }

    fn advance(&mut self, time: &mut f64, y: &mut Vector, target: f64) -> Result<(), String> {
        while *time != target {
            let remaining = target - *time;
            let h = remaining.abs().min(self.step).copysign(remaining);
            let end = if h == remaining { target } else { *time + h };
            self.attempts += 1;
            if self.attempts > 250_000 {
                return Err("ODE solver exceeded its step limit".into());
            }
            if end == *time {
                return Err("ODE solver requires a step below machine precision".into());
            }
            let h = end - *time;
            let (trial, power) = match self.method {
                Method::Explicit => (dormand_prince(self.f, *time, h, y).map(Some)?, 0.2),
                Method::BulirschStoer => {
                    (bulirsch_stoer(self.f, *time, h, y).map(Some)?, 1.0 / 7.0)
                }
                Method::Radau | Method::Bdf => {
                    let order = if matches!(self.method, Method::Radau) {
                        3
                    } else {
                        2
                    };
                    (
                        self.implicit_trial(*time, h, y, order)?,
                        1.0 / (order + 1) as f64,
                    )
                }
            };
            let Some((next, error)) = trial else {
                self.step = h.abs() * 0.25;
                continue;
            };
            let ratio = next
                .iter()
                .zip(y.iter())
                .zip(error)
                .map(|((&a, &b), e)| {
                    if a.is_finite() && e.is_finite() {
                        e.abs() / (self.tolerance * (1.0 + a.abs().max(b.abs())))
                    } else {
                        f64::INFINITY
                    }
                })
                .fold(0.0, f64::max);
            let factor = (0.9 * ratio.powf(-power)).clamp(0.1, 4.0);
            if ratio <= 1.0 {
                *y = next;
                *time = end;
                let proposed = (h.abs() * factor).min(f64::MAX);
                self.step = if end == target && h.abs() < self.step && factor >= 1.0 {
                    self.step.max(proposed)
                } else {
                    proposed
                };
            } else {
                self.step = h.abs() * factor.min(0.8);
            }
        }
        Ok(())
    }

    fn implicit_trial(
        &mut self,
        t: f64,
        h: f64,
        y: &[f64],
        order: i32,
    ) -> Result<Option<(Vector, Vector)>, String> {
        let mut step = |at, step, state: &[f64]| match order {
            3 => radau_step(self.f, &mut self.jac, at, step, state),
            _ => bdf_step(self.f, &mut self.jac, at, step, state),
        };
        let Some(coarse) = step(t, h, y)? else {
            return Ok(None);
        };
        let Some(mid) = step(t, h / 2.0, y)? else {
            return Ok(None);
        };
        let Some(fine) = step(t + h / 2.0, h / 2.0, &mid)? else {
            return Ok(None);
        };
        let divisor = (2_i32.pow(order as u32) - 1) as f64;
        let error = fine
            .iter()
            .zip(coarse)
            .map(|(a, b)| (a - b) / divisor)
            .collect();
        Ok(Some((fine, error)))
    }
}

fn combine(y: &[f64], h: f64, terms: &[(f64, &Vector)]) -> Vector {
    y.iter()
        .enumerate()
        .map(|(i, v)| v + h * terms.iter().map(|(w, k)| w * k[i]).sum::<f64>())
        .collect()
}

// Dormand–Prince embedded 5(4) pair for smooth, nonstiff systems.
fn dormand_prince(
    f: &mut Derivative<'_>,
    t: f64,
    h: f64,
    y: &[f64],
) -> Result<(Vector, Vector), String> {
    let k1 = f(t, y)?;
    let k2 = f(t + h / 5.0, &combine(y, h, &[(1.0 / 5.0, &k1)]))?;
    let k3 = f(
        t + 3.0 * h / 10.0,
        &combine(y, h, &[(3.0 / 40.0, &k1), (9.0 / 40.0, &k2)]),
    )?;
    let k4 = f(
        t + 4.0 * h / 5.0,
        &combine(
            y,
            h,
            &[(44.0 / 45.0, &k1), (-56.0 / 15.0, &k2), (32.0 / 9.0, &k3)],
        ),
    )?;
    let k5 = f(
        t + 8.0 * h / 9.0,
        &combine(
            y,
            h,
            &[
                (19372.0 / 6561.0, &k1),
                (-25360.0 / 2187.0, &k2),
                (64448.0 / 6561.0, &k3),
                (-212.0 / 729.0, &k4),
            ],
        ),
    )?;
    let k6 = f(
        t + h,
        &combine(
            y,
            h,
            &[
                (9017.0 / 3168.0, &k1),
                (-355.0 / 33.0, &k2),
                (46732.0 / 5247.0, &k3),
                (49.0 / 176.0, &k4),
                (-5103.0 / 18656.0, &k5),
            ],
        ),
    )?;
    let next = combine(
        y,
        h,
        &[
            (35.0 / 384.0, &k1),
            (500.0 / 1113.0, &k3),
            (125.0 / 192.0, &k4),
            (-2187.0 / 6784.0, &k5),
            (11.0 / 84.0, &k6),
        ],
    );
    let k7 = f(t + h, &next)?;
    let low = combine(
        y,
        h,
        &[
            (5179.0 / 57600.0, &k1),
            (7571.0 / 16695.0, &k3),
            (393.0 / 640.0, &k4),
            (-92097.0 / 339200.0, &k5),
            (187.0 / 2100.0, &k6),
            (1.0 / 40.0, &k7),
        ],
    );
    let error = next.iter().zip(low).map(|(a, b)| a - b).collect();
    Ok((next, error))
}

// Modified midpoint followed by extrapolation in the squared substep size.
fn bulirsch_stoer(
    f: &mut Derivative<'_>,
    t: f64,
    h: f64,
    y: &[f64],
) -> Result<(Vector, Vector), String> {
    let subdivisions = [2, 4, 6, 8];
    let initial = f(t, y)?;
    let mut previous_row: Vec<Vector> = Vec::new();
    for (i, &n) in subdivisions.iter().enumerate() {
        let step = h / n as f64;
        let mut previous = y.to_vec();
        let mut current = combine(y, step, &[(1.0, &initial)]);
        for k in 1..n {
            let slope = f(t + k as f64 * step, &current)?;
            let next = combine(&previous, 2.0 * step, &[(1.0, &slope)]);
            (previous, current) = (current, next);
        }
        let slope = f(t + h, &current)?;
        let midpoint = previous
            .iter()
            .zip(current)
            .zip(slope)
            .map(|((&a, b), d)| (a + b + step * d) / 2.0)
            .collect();
        let mut row: Vec<Vector> = vec![midpoint];
        for j in 0..i {
            let ratio = (n as f64 / subdivisions[i - j - 1] as f64).powi(2) - 1.0;
            let extrapolated = row[j]
                .iter()
                .zip(&previous_row[j])
                .map(|(&fine, &coarse)| fine + (fine - coarse) / ratio)
                .collect();
            row.push(extrapolated);
        }
        previous_row = row;
    }
    let next = previous_row.pop().unwrap();
    let error = next
        .iter()
        .zip(previous_row.last().unwrap())
        .map(|(a, b)| a - b)
        .collect();
    Ok((next, error))
}

fn numerical_jacobian(
    x: &[f64],
    f0: &[f64],
    mut f: impl FnMut(&[f64]) -> ResultVector,
) -> ResultVector {
    let mut result = vec![0.0; f0.len() * x.len()];
    let mut point = x.to_vec();
    for j in 0..x.len() {
        point[j] = x[j] + f64::EPSILON.sqrt() * x[j].abs().max(1.0);
        let dx = point[j] - x[j];
        let f1 = f(&point)?;
        if f1.len() != f0.len() {
            return Err("function changed its output size".into());
        }
        for i in 0..f0.len() {
            result[i * x.len() + j] = (f1[i] - f0[i]) / dx;
        }
        point[j] = x[j];
    }
    Ok(result)
}

fn state_jacobian(
    f: &mut Derivative<'_>,
    jac: &mut Option<&mut Jacobian<'_>>,
    t: f64,
    y: &[f64],
    f0: &[f64],
) -> ResultVector {
    if let Some(j) = jac {
        j(t, y)
    } else {
        numerical_jacobian(y, f0, |v| f(t, v))
    }
}

fn scaled_norm(error: &[f64], state: &[f64]) -> f64 {
    error
        .iter()
        .zip(state)
        .map(|(e, x)| {
            if e.is_finite() && x.is_finite() {
                e.abs() / (1.0 + x.abs())
            } else {
                f64::INFINITY
            }
        })
        .fold(0.0, f64::max)
}

// Keep the factorization for simplified Newton iterations within one step.
fn factor_system(a: &[f64], n: usize) -> faer::linalg::solvers::PartialPivLu<f64> {
    let _parallelism = super::adaptive_faer(n, n);
    faer::Mat::from_fn(n, n, |i, j| a[i * n + j]).partial_piv_lu()
}

fn solve_factored(lu: &faer::linalg::solvers::PartialPivLu<f64>, b: &[f64]) -> Option<Vector> {
    let n = b.len();
    if (0..n).any(|i| lu.U()[(i, i)].abs() < 1e-300) { return None; }
    let _parallelism = super::adaptive_faer(n, n);
    let x = lu.solve(faer::Mat::from_fn(n, 1, |i, _| b[i]));
    let result: Vector = (0..n).map(|i| x[(i, 0)]).collect();
    result.iter().all(|v| v.is_finite()).then_some(result)
}

// Two-stage, third-order, L-stable Radau IIA collocation.
fn radau_step(
    f: &mut Derivative<'_>,
    jac: &mut Option<&mut Jacobian<'_>>,
    t: f64,
    h: f64,
    y: &[f64],
) -> Result<Option<Vector>, String> {
    let n = y.len();
    let times = [t + h / 3.0, t + h];
    let a = [[5.0 / 12.0, -1.0 / 12.0], [3.0 / 4.0, 1.0 / 4.0]];
    let mut stage = [y.to_vec(), y.to_vec()];
    let mut lu = None;
    let mut previous_norm = f64::INFINITY;
    for _ in 0..16 {
        let values = [f(times[0], &stage[0])?, f(times[1], &stage[1])?];
        let residual: Vector = (0..2)
            .flat_map(|i| (0..n).map(move |k| (i, k)))
            .map(|(i, k)| {
                y[k] - stage[i][k] + h * (a[i][0] * values[0][k] + a[i][1] * values[1][k])
            })
            .collect();
        if scaled_norm(&residual[..n], &stage[0]).max(scaled_norm(&residual[n..], &stage[1]))
            <= 2e-13
        {
            return Ok(Some(stage[1].clone()));
        }
        let norm = scaled_norm(&residual[..n], &stage[0])
            .max(scaled_norm(&residual[n..], &stage[1]));
        if lu.is_none() || norm > previous_norm * 0.8 {
            let js = [
                state_jacobian(f, jac, times[0], &stage[0], &values[0])?,
                state_jacobian(f, jac, times[1], &stage[1], &values[1])?,
            ];
            let mut system = vec![0.0; 4 * n * n];
            for i in 0..2 {
                for j in 0..2 {
                    for r in 0..n {
                        for c in 0..n {
                            system[(i * n + r) * 2 * n + j * n + c] =
                                f64::from(i == j && r == c) - h * a[i][j] * js[j][r * n + c];
                        }
                    }
                }
            }
            lu = Some(factor_system(&system, 2 * n));
        }
        previous_norm = norm;
        let Some(delta) = solve_factored(lu.as_ref().unwrap(), &residual) else {
            return Ok(None);
        };
        if delta.iter().any(|d| !d.is_finite()) {
            return Ok(None);
        }
        for (x, dx) in stage.iter_mut().flatten().zip(delta) {
            *x += dx;
        }
    }
    Ok(None)
}

fn implicit_stage(
    f: &mut Derivative<'_>,
    jac: &mut Option<&mut Jacobian<'_>>,
    t: f64,
    h: f64,
    base: &[f64],
) -> Result<Option<Vector>, String> {
    let n = base.len();
    let mut state = base.to_vec();
    let mut lu = None;
    let mut previous_norm = f64::INFINITY;
    for _ in 0..16 {
        let values = f(t, &state)?;
        let residual: Vector = base
            .iter()
            .zip(&state)
            .zip(&values)
            .map(|((&a, &b), &v)| a - b + h * v)
            .collect();
        if scaled_norm(&residual, &state) <= 2e-13 {
            return Ok(Some(state));
        }
        let norm = scaled_norm(&residual, &state);
        if lu.is_none() || norm > previous_norm * 0.8 {
            let mut system = state_jacobian(f, jac, t, &state, &values)?;
            for v in &mut system {
                *v *= -h;
            }
            for i in 0..n {
                system[i * n + i] += 1.0;
            }
            lu = Some(factor_system(&system, n));
        }
        previous_norm = norm;
        let Some(delta) = solve_factored(lu.as_ref().unwrap(), &residual) else {
            return Ok(None);
        };
        if delta.iter().any(|d| !d.is_finite()) {
            return Ok(None);
        }
        for (x, dx) in state.iter_mut().zip(delta) {
            *x += dx;
        }
    }
    Ok(None)
}

// Constant substep BDF2 with a Radau starter for the missing history.
fn bdf_step(
    f: &mut Derivative<'_>,
    jac: &mut Option<&mut Jacobian<'_>>,
    t: f64,
    h: f64,
    y: &[f64],
) -> Result<Option<Vector>, String> {
    let Some(mid) = radau_step(f, jac, t, h / 2.0, y)? else {
        return Ok(None);
    };
    let base: Vector = mid
        .iter()
        .zip(y)
        .map(|(a, b)| (4.0 * a - b) / 3.0)
        .collect();
    implicit_stage(f, jac, t + h, h / 3.0, &base)
}

fn shoot(args: &[Expr], env: &Env) -> Result<Value, String> {
    let [guess, a, b, d, load, score] = args else {
        return Err("sbval expects v, x1, x2, D, load, score".into());
    };
    let mut guess = vector(eval(guess, env)?, "initial guess")?;
    if guess.len() > 128 {
        return Err("sbval supports up to 128 unknown initial values".into());
    }
    let (a, b) = (number(a, "x1", env)?, number(b, "x2", env)?);
    let (d, load, score) = (
        named_call(d, 2, env)?,
        named_call(load, 2, env)?,
        named_call(score, 2, env)?,
    );
    let objective = |v: &[f64]| -> ResultVector {
        let mut y = vector(sample(&load, a, v, env)?, &load)?;
        let mut f = |t, state: &[f64]| derivative(&d, t, state, env);
        let mut solver = Integrator::new(Method::Explicit, &mut f, None, a, b, env.tol())?;
        let mut time = a;
        solver.advance(&mut time, &mut y, b)?;
        let result = vector(sample(&score, b, &y, env)?, &score)?;
        if result.len() != v.len() {
            return Err(format!(
                "{score} must return one residual per unknown initial value"
            ));
        }
        Ok(result)
    };
    let mut residual = objective(&guess)?;
    let norm = |v: &[f64]| v.iter().fold(0.0_f64, |a, b| a.max(b.abs()));
    for _ in 0..30 {
        if norm(&residual) <= env.tol().clamp(1e-12, 1e-8) {
            return Ok(Value::Mat(Matrix::real(guess.len(), 1, guess, NODIM)));
        }
        let j = numerical_jacobian(&guess, &residual, objective)?;
        let delta = solve_factored(&factor_system(&j, guess.len()), &residual)
            .ok_or_else(|| "sbval boundary residuals have a singular Jacobian".to_string())?;
        let mut factor = 1.0;
        let mut accepted = false;
        for _ in 0..12 {
            let trial: Vector = guess
                .iter()
                .zip(&delta)
                .map(|(x, dx)| x - factor * dx)
                .collect();
            if let Ok(error) = objective(&trial)
                && norm(&error) < norm(&residual)
            {
                (guess, residual) = (trial, error);
                accepted = true;
                break;
            }
            factor *= 0.5;
        }
        if !accepted {
            break;
        }
    }
    Err("sbval did not converge to the boundary conditions".into())
}

pub(super) fn bind(name: &str, expr: &Expr, env: &mut Env) -> Option<Result<String, String>> {
    let Expr::Call(function, args) = unparen(expr) else {
        return None;
    };
    (matches!(function.as_str(), "Odesolve" | "odesolve") && env.get_func(function).is_none())
        .then(|| if args.first().is_some_and(|e| matches!(unparen(e), Expr::Matrix(_))) {
            let names = unknown_names(&args[0])?;
            solve_system(Some(name), &names, &args[1..], env)
        } else { solve_given(name, args, env) })
}

pub(super) fn unknown_names(expr: &Expr) -> Result<Vec<String>, String> {
    let Expr::Matrix(rows) = unparen(expr) else { return Err("expected a vector of unknown function names".into()); };
    if rows.is_empty() || !(rows.len() == 1 || rows.iter().all(|r| r.len() == 1)) {
        return Err("unknown functions must be a row or column vector".into());
    }
    let mut names = Vec::new();
    for e in rows.iter().flatten() {
        let Expr::Var(name) = e else { return Err("unknown functions must be names".into()); };
        if names.contains(name) { return Err("duplicate unknown function".into()); }
        names.push(name.clone());
    }
    if names.is_empty() { return Err("unknown function list is empty".into()); }
    Ok(names)
}

pub(super) fn bind_multi(names: &[String], expr: &Expr, env: &mut Env) -> Option<Result<String, String>> {
    let Expr::Call(function, args) = unparen(expr) else { return None; };
    (matches!(function.as_str(), "Odesolve" | "odesolve") && env.get_func(function).is_none()).then(|| {
        let listed = args.first().ok_or("Odesolve requires unknown functions")?;
        if unknown_names(listed)? != names { return Err("Odesolve unknowns must match assignment names".into()); }
        solve_system(None, names, &args[1..], env)
    })
}

// Rewrite one unknown at a time, using unique state slots across the system.
fn rewrite_component(expr: &mut Expr, name: &str, t: &str, env: &Env, i: usize, order: &mut usize) -> Result<(), String> {
    rewrite(expr, name, t, env, order)?;
    fn rename(e: &mut Expr, i: usize) {
        match e {
            Expr::Var(v) => { if let Some(j) = STATE.iter().position(|s| *s == v) { *v = format!("\0system_{i}_{j}"); } }
            Expr::Neg(a) | Expr::Fact(a) | Expr::Paren(a) | Expr::Abs(a) => rename(a, i),
            Expr::Bin(_,a,b) | Expr::ImplMul(a,b) | Expr::Pow(a,b) | Expr::Cmp(_,a,b) => { rename(a,i); rename(b,i); }
            Expr::Call(_,args) => for a in args { rename(a,i); },
            Expr::Index(a,args) => { rename(a,i); for a in args { rename(a,i); } }
            Expr::Matrix(rows) => for a in rows.iter_mut().flatten() { rename(a,i); },
            Expr::Range(a,b,c) => { rename(a,i); if let Some(b)=b { rename(b,i); } rename(c,i); }
            _ => {}
        }
    }
    rename(expr, i);
    Ok(())
}

fn solve_system(binding: Option<&str>, names: &[String], args: &[Expr], env: &mut Env) -> Result<String, String> {
    let [var, end, optional @ ..] = args else { return Err("Odesolve expects unknowns, t, b [, step]".into()); };
    if optional.len() > 1 { return Err("too many Odesolve arguments".into()); }
    if binding.is_some_and(|b| names.iter().any(|n| n == b)) { return Err("solution vector name must differ from component names".into()); }
    let t = unwrap_var_name(var).ok_or("expected independent variable")?;
    let constraints = env.solve_constraints.as_ref().ok_or("Odesolve requires a Given block")?;
    let k = names.len();
    let mut initials = vec![[None; 2]; k];
    let mut equations = Vec::new();
    let mut orders = vec![0; k];
    let mut initial_time = None;
    for constraint in constraints {
        let Expr::Cmp("==", left, right) = unparen(constraint) else { return Err("Odesolve requires equations".into()); };
        let boundary = names.iter().enumerate().find_map(|(i,name)| {
            [(left,right),(right,left)].into_iter().find_map(|(l,r)| {
                let (order, at) = equation_call(l,name,t,env)?;
                (unwrap_var_name(at) != Some(t)).then_some((i,order,at,r))
            })
        });
        if let Some((i,order,at,value)) = boundary {
            let a = number(at,"initial time",env)?;
            if initial_time.is_some_and(|v| v != a) { return Err("initial conditions must share the same time".into()); }
            initial_time = Some(a);
            let slot = initials[i].get_mut(order).ok_or("only function and first derivative initial conditions are supported")?;
            if slot.is_some() { return Err("duplicate initial condition".into()); }
            *slot = Some(number(value,"initial value",env)?);
        } else {
            let mut residual = Expr::Bin('-',left.clone(),right.clone());
            for (i,name) in names.iter().enumerate() { rewrite_component(&mut residual,name,t,env,i,&mut orders[i])?; }
            equations.push(residual);
        }
    }
    if equations.len() != k || orders.iter().any(|o| !(1..=2).contains(o)) { return Err("expected one first- or second-order ODE per unknown".into()); }
    let a = initial_time.ok_or("missing initial conditions")?;
    let b = number(end,"endpoint",env)?;
    let mut state = Vec::new();
    let mut offsets = Vec::new();
    for i in 0..k {
        offsets.push(state.len());
        state.push(initials[i][0].ok_or("missing function initial condition")?);
        if orders[i] == 2 { state.push(initials[i][1].ok_or("missing derivative initial condition")?); }
        else if initials[i][1].is_some() { return Err("extra derivative initial condition".into()); }
    }
    let n = if let [step] = optional {
        let step = number(step,"output step",env)?.abs();
        if step == 0.0 { return Err("output step must be nonzero".into()); }
        ((b-a).abs()/step).ceil().max(1.0)
    } else { 128.0 };
    if n > 49_999.0 { return Err("Odesolve exceeds 50,000 output points".into()); }
    let mut local = env.clone(); local.solve_constraints = None;
    let mut derivative = |at: f64, current: &[f64]| -> ResultVector {
        local.vars.insert(t.into(),Binding::Val(Value::num(at)));
        for i in 0..k { for j in 0..orders[i] {
            local.vars.insert(format!("\0system_{i}_{j}"),Binding::Val(Value::num(current[offsets[i]+j])));
        } }
        let mut residual = |highest: &[f64]| -> ResultVector {
            for i in 0..k { local.vars.insert(format!("\0system_{i}_{}",orders[i]),Binding::Val(Value::num(highest[i]))); }
            equations.iter().map(|e| number(e,"ODE residual",&local)).collect()
        };
        let mut highest = vec![0.0;k];
        for _ in 0..24 {
            let r = residual(&highest)?;
            if r.iter().all(|v| v.abs() < 1e-12) {
                let mut out = Vec::new();
                for i in 0..k { if orders[i]==2 { out.push(current[offsets[i]+1]); } out.push(highest[i]); }
                return Ok(out);
            }
            let jac = numerical_jacobian(&highest,&r,&mut residual)?;
            let delta = solve_factored(&factor_system(&jac,k),&r).ok_or("singular ODE derivative system")?;
            for (x,d) in highest.iter_mut().zip(delta) { *x -= d; }
        }
        Err("could not isolate ODE derivatives".into())
    };
    let mut tables = vec![Vec::new();k];
    let slopes = derivative(a,&state)?;
    for i in 0..k { tables[i].extend([a,state[offsets[i]],slopes[offsets[i]]]); }
    if a != b {
        let mut solver = Integrator::new(Method::Explicit,&mut derivative,None,a,b,env.tol())?;
        let mut time = a;
        for j in 1..=n as usize {
            let target = if j == n as usize { b } else { a+(b-a)*j as f64/n };
            solver.advance(&mut time,&mut state,target)?;
            let slopes = (solver.f)(time,&state)?;
            for i in 0..k { tables[i].extend([time,state[offsets[i]],slopes[offsets[i]]]); }
        }
    }
    for (name,table) in names.iter().zip(tables) {
        let mut closure = Env::default();
        closure.vars.insert(TABLE.into(),Binding::Val(Value::Mat(Matrix::real(table.len()/3,3,table,NODIM))));
        env.funcs.insert(name.clone(),Arc::new(UserFunc { params: vec![t.into()], body: Expr::Call(INTERPOLATE.into(),vec![Expr::Var(t.into())]), env: Arc::new(closure), self_name: None }));
    }
    if let Some(name) = binding {
        let body = Expr::Matrix(names.iter().map(|n| vec![Expr::Call(n.clone(),vec![Expr::Var(t.into())])]).collect());
        env.funcs.insert(name.into(),Arc::new(UserFunc { params: vec![t.into()], body, env: Arc::new(env.clone()), self_name: None }));
    }
    Ok(format!("{}({t})",binding.map(str::to_owned).unwrap_or_else(|| names.join(", "))))
}

fn unparen(mut expression: &Expr) -> &Expr {
    while let Expr::Paren(inner) = expression {
        expression = inner;
    }
    expression
}

// A prime denotes a derivative only for the solved function inside its Given block.
fn equation_call<'a>(expr: &'a Expr, name: &str, t: &str, env: &Env) -> Option<(usize, &'a Expr)> {
    let Expr::Call(function, args) = unparen(expr) else {
        return None;
    };
    if matches!(function.as_str(), "deriv" | "derivn") {
        let [target, variable, extra @ ..] = args.as_slice() else {
            return None;
        };
        let (0, point) = equation_call(target, name, t, env)? else {
            return None;
        };
        if unwrap_var_name(variable) != Some(t) {
            return None;
        }
        let with_order = |at, order| {
            let order = number(order, "derivative order", env).ok()?;
            if order.fract() == 0.0 && order >= 1.0 {
                Some((order as usize, at))
            } else {
                None
            }
        };
        return match (function.as_str(), extra) {
            ("deriv", []) => Some((1, point)),
            ("deriv", [at]) => Some((1, at)),
            ("deriv", [at, order]) => with_order(at, order),
            ("derivn", [order]) => with_order(point, order),
            _ => None,
        };
    }
    let [point] = args.as_slice() else {
        return None;
    };
    let suffix = function.strip_prefix(name)?;
    let order = suffix.chars().try_fold(0, |n, c| match c {
        '\'' | '′' => Some(n + 1),
        '″' => Some(n + 2),
        _ => None,
    })?;
    (order == 0 || env.get_func(function).is_none()).then_some((order, point))
}

fn rewrite(
    expr: &mut Expr,
    name: &str,
    t: &str,
    env: &Env,
    highest: &mut usize,
) -> Result<(), String> {
    if let Some((order, point)) = equation_call(expr, name, t, env) {
        if order > 2 || unwrap_var_name(point) != Some(t) {
            return Err("Odesolve requires first- or second-order derivatives evaluated at its independent variable".into());
        }
        *highest = (*highest).max(order);
        *expr = Expr::Var(STATE[order].into());
        return Ok(());
    }
    match expr {
        Expr::Neg(a) | Expr::Fact(a) | Expr::Paren(a) | Expr::Abs(a) => {
            rewrite(a, name, t, env, highest)?
        }
        Expr::Bin(_, a, b) | Expr::ImplMul(a, b) | Expr::Pow(a, b) | Expr::Cmp(_, a, b) => {
            rewrite(a, name, t, env, highest)?;
            rewrite(b, name, t, env, highest)?;
        }
        Expr::Index(a, args) => {
            rewrite(a, name, t, env, highest)?;
            for e in args {
                rewrite(e, name, t, env, highest)?;
            }
        }
        Expr::Call(_, args) => {
            for e in args {
                rewrite(e, name, t, env, highest)?;
            }
        }
        Expr::Matrix(rows) => {
            for e in rows.iter_mut().flatten() {
                rewrite(e, name, t, env, highest)?;
            }
        }
        Expr::Range(a, b, c) => {
            rewrite(a, name, t, env, highest)?;
            if let Some(b) = b {
                rewrite(b, name, t, env, highest)?;
            }
            rewrite(c, name, t, env, highest)?;
        }
        _ => {}
    }
    Ok(())
}

fn solve_given(name: &str, args: &[Expr], env: &mut Env) -> Result<String, String> {
    let [var, end, optional @ ..] = args else {
        return Err("Odesolve expects x, b [, step]".into());
    };
    if optional.len() > 1 {
        return Err("Odesolve expects x, b [, step]".into());
    }
    let t = unwrap_var_name(var)
        .ok_or("Odesolve expects an independent variable as its first argument")?;
    let constraints = env
        .solve_constraints
        .as_ref()
        .ok_or("Odesolve requires a Given block")?;
    let mut initial: [Option<(f64, f64)>; 2] = [None, None];
    let mut equation = None;
    for constraint in constraints {
        let Expr::Cmp("==", left, right) = unparen(constraint) else {
            return Err("Odesolve requires equations in its Given block".into());
        };
        let boundary = [(left, right), (right, left)]
            .into_iter()
            .find_map(|(lhs, rhs)| {
                let (order, at) = equation_call(lhs, name, t, env)?;
                (unwrap_var_name(at) != Some(t)).then_some((order, at, rhs))
            });
        if let Some((order, at, value)) = boundary {
            let entry = initial
                .get_mut(order)
                .ok_or("Odesolve only accepts initial values of y and y'")?;
            if entry.is_some() {
                return Err("Odesolve has duplicate initial conditions".into());
            }
            *entry = Some((
                number(at, "initial time", env)?,
                number(value, "initial value", env)?,
            ));
        } else if equation
            .replace(((**left).clone(), (**right).clone()))
            .is_some()
        {
            return Err("Odesolve expects one differential equation".into());
        }
    }
    let (mut lhs, mut rhs) = equation.ok_or("Odesolve is missing its differential equation")?;
    let (mut left_order, mut right_order) = (0, 0);
    rewrite(&mut lhs, name, t, env, &mut left_order)?;
    rewrite(&mut rhs, name, t, env, &mut right_order)?;
    let order = left_order.max(right_order);
    let (a, y0) = initial[0].ok_or("Odesolve requires an initial value of y")?;
    let mut y = vec![y0];
    match (order, initial[1]) {
        (1, None) => {}
        (2, Some((at, slope))) if at == a => y.push(slope),
        (0, _) => return Err(format!("Odesolve did not find a derivative of {name}")),
        _ => {
            return Err(
                "Odesolve requires exactly one initial condition per order, at the same time"
                    .into(),
            );
        }
    }
    let b = number(end, "Odesolve endpoint", env)?;
    let n = if let [step] = optional {
        let step = number(step, "Odesolve step", env)?.abs();
        if step == 0.0 {
            return Err("Odesolve step must be nonzero".into());
        }
        (((b - a).abs() / step).ceil()).max(1.0)
    } else {
        128.0
    };
    if n > 50_000.0 {
        return Err("Odesolve requires more than 50,000 output steps".into());
    }
    let n = n as usize;
    let mut local = env.clone();
    local.solve_constraints = None;
    let highest = STATE[order];
    let direct = if unwrap_var_name(&lhs) == Some(highest) && right_order < order {
        Some(&rhs)
    } else if unwrap_var_name(&rhs) == Some(highest) && left_order < order {
        Some(&lhs)
    } else {
        None
    };
    let residual = Expr::Bin('-', Box::new(lhs.clone()), Box::new(rhs.clone()));
    let mut deriv = |at, current: &[f64]| -> ResultVector {
        local.vars.insert(t.into(), Binding::Val(Value::num(at)));
        for (key, &value) in STATE.iter().zip(current) {
            local
                .vars
                .insert((*key).into(), Binding::Val(Value::num(value)));
        }
        let highest_value = if let Some(expr) = direct {
            number(expr, "ODE derivative", &local)?
        } else {
            let mut residual_at = |candidate| {
                local
                    .vars
                    .insert(highest.into(), Binding::Val(Value::num(candidate)));
                number(&residual, "ODE equation residual", &local)
            };
            solve_derivative(&mut residual_at)?
        };
        Ok(if order == 1 {
            vec![highest_value]
        } else {
            vec![current[1], highest_value]
        })
    };

    let mut table = vec![a, y0, deriv(a, &y)?[0]];
    if a != b {
        let mut solver = Integrator::new(Method::Explicit, &mut deriv, None, a, b, env.tol())?;
        let mut time = a;
        for i in 1..=n {
            let target = if i == n {
                b
            } else {
                a + (b - a) * (i as f64 / n as f64)
            };
            if time == target {
                continue;
            }
            solver.advance(&mut time, &mut y, target)?;
            let slope = if order == 2 {
                y[1]
            } else {
                (solver.f)(time, &y)?[0]
            };
            table.extend([time, y[0], slope]);
        }
    }
    let mut closure = Env::default();
    closure.vars.insert(
        TABLE.into(),
        Binding::Val(Value::Mat(Matrix::real(table.len() / 3, 3, table, NODIM))),
    );
    env.funcs.insert(
        name.into(),
        Arc::new(UserFunc {
            params: vec![t.into()],
            body: Expr::Call(INTERPOLATE.into(), vec![Expr::Var(t.into())]),
            env: Arc::new(closure),
            self_name: None,
        }),
    );
    Ok(format!("{name}({t})"))
}

fn solve_derivative(residual: &mut impl FnMut(f64) -> Result<f64, String>) -> Result<f64, String> {
    let (mut x, mut y) = (0.0, residual(0.0)?);
    if y == 0.0 {
        return Ok(x);
    }
    let scale = y.abs().max(1.0);
    for _ in 0..24 {
        let step = f64::EPSILON.sqrt() * x.abs().max(1.0);
        let slope = (residual(x + step)? - y) / step;
        if slope == 0.0 || !slope.is_finite() {
            break;
        }
        x -= y / slope;
        y = residual(x)?;
        if y.abs() <= 1e-12 * scale {
            return Ok(x);
        }
    }
    Err("could not isolate the highest derivative in the ODE".into())
}

fn interpolate(args: &[Expr], env: &Env) -> Result<Value, String> {
    let [arg] = args else {
        return Err("invalid ODE interpolant".into());
    };
    let Some(Binding::Val(Value::Mat(table))) = env.get_var(TABLE) else {
        return Err("missing ODE solution data".into());
    };
    let x = eval(arg, env)?;
    if !is_dimless(&x.dims()) {
        return Err("ODE solution expects a dimensionless argument".into());
    }
    let a = table.real_data()[0];
    let b = table.real_data()[table.len() - 3];
    let sample = |t: f64| -> Result<f64, String> {
        let lo = a.min(b);
        let hi = a.max(b);
        let slack = 4.0 * f64::EPSILON * a.abs().max(b.abs());
        if t < lo - slack || t > hi + slack || !t.is_finite() {
            return Err("ODE solution argument is outside its integration interval".into());
        }
        let t = t.clamp(lo, hi);
        let row_data = table.real_data();
        let rows = row_data.as_chunks::<3>().0;
        let i = rows.partition_point(|row| if a < b { row[0] < t } else { row[0] > t });
        if i == 0 || rows[i][0] == t {
            return Ok(rows[i][1]);
        }
        let ([x0, y0, f0], [x1, y1, f1]) = (rows[i - 1], rows[i]);
        let h = x1 - x0;
        let s = (t - x0) / h;
        let one = 1.0 - s;
        Ok(one * one * ((1.0 + 2.0 * s) * y0 + s * h * f0)
            + s * s * ((3.0 - 2.0 * s) * y1 - one * h * f1))
    };
    match x {
        Value::Mat(mut v) if !v.is_complex() => {
            v = Matrix::real_with_range(v.rows,v.cols,v.real_data().into_iter().map(sample).collect::<Result<_, _>>()?,v.dims,v.range);
            Ok(Value::Mat(v))
        }
        _ => Ok(Value::num(sample(x.scalar()?)?)),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn coupled_system_bindings_and_orders() {
        for binding in ["sol := Odesolve([x, y], t, 2)", "[x, y] := Odesolve([x, y], t, 2)", "[x; y] := Odesolve([x; y], t, 2)"] {
            let mut lines = vec!["Given", "x'(t) == y(t)", "y'(t) == -x(t)", "x(0) == 1", "y(0) == 0", binding, "x(1.5707963267948966) =", "y(1.5707963267948966) ="];
            if binding.starts_with("sol") { lines.push("sol(1.5707963267948966) ="); result(&worksheet(&lines), &[0., -1., 0., -1.]); }
            else { result(&worksheet(&lines), &[0., -1.]); }
        }
        result(&worksheet(&["Given", "x''(t) == -2*x(t)+y(t)", "derivn(y(t), t, 2) == x(t)-2*y(t)", "x(0) == 1", "y(0) == 1", "x'(0) == 0", "y'(0) == 0", "sol := Odesolve([x; y], t, 2, 0.02)", "sol(1) ="]), &[1_f64.cos(),1_f64.cos()]);
        result(&worksheet(&["[a; b] := [2; 3]", "a =", "b ="]), &[2.,3.]);
    }

    #[test]
    fn newton_reuses_jacobian_and_propagates_ast_errors() {
        for radau in [false, true] {
            let mut calls = 0;
            let mut f = |_: f64, y: &[f64]| { calls += 1; Ok(vec![-50.0 * y[0]]) };
            let mut jac = None;
            let value = if radau {
                super::radau_step(&mut f, &mut jac, 0.0, 0.1, &[1.0])
            } else {
                super::implicit_stage(&mut f, &mut jac, 0.1, 0.1, &[1.0])
            }.unwrap().unwrap();
            assert!(value[0].is_finite());
            // Linear residuals need only one numerical Jacobian per stage.
            assert!(calls <= if radau { 8 } else { 4 }, "{calls}");
        }
        let mut f = |_: f64, _: &[f64]| Err("AST evaluation failed".to_string());
        assert_eq!(super::radau_step(&mut f, &mut None, 0.0, 0.1, &[1.0]),
            Err("AST evaluation failed".to_string()));
        assert_eq!(super::implicit_stage(&mut f, &mut None, 0.1, 0.1, &[1.0]),
            Err("AST evaluation failed".to_string()));
    }

    use crate::model::{Kind, PlotSpec, Sheet, calculate};
    use crate::xmcd::{export_xmcd, import_xmcd};

    fn worksheet(lines: &[&str]) -> Sheet {
        let mut sheet = Sheet::default();
        for (i, &text) in lines.iter().enumerate() {
            sheet.add(Kind::Math, 20.0, i as f32 * 60.0, text);
        }
        sheet
    }

    fn result(sheet: &Sheet, expected: &[f64]) {
        let calc = calculate(sheet);
        let mut outputs = Vec::new();
        for id in sheet.order() {
            let result = &calc.results[&id];
            assert!(
                result.error.is_none(),
                "{}: {:?}",
                sheet.get(id).unwrap().text,
                result.error
            );
            if let Some(shown) = &result.shown {
                outputs.extend(shown.value.real_vec().unwrap());
            }
        }
        assert_eq!(outputs.len(), expected.len());
        for (a, &b) in outputs.iter().zip(expected) {
            assert!((a - b).abs() <= 3e-6, "{a} vs {b}");
        }
    }

    #[test]
    fn rkadapt_controls_error_on_a_coarse_output_grid() {
        let sheet = worksheet(&[
            "D(t, y) := -20 * y",
            "Rkadapt(1, 0, 1, 5, D) =",
            "rkadapt(1, 0, 1, 5, D) =",
            "rkfixed(1, 0, 1, 5, D) =",
        ]);
        let calc = calculate(&sheet);
        for (i, id) in sheet.order().into_iter().skip(1).enumerate() {
            let r = &calc.results[&id];
            assert!(r.error.is_none(), "{:?}", r.error);
            let v = r.shown.as_ref().unwrap().value.real_vec().unwrap();
            assert_eq!(v.len(), 12);
            for k in 0..=5 { assert!((v[k * 2] - k as f64 / 5.0).abs() < 1e-14); }
            let error = (v[11] - (-20.0_f64).exp()).abs();
            if i < 2 { assert!(error < 1e-7, "{error}"); }
            else { assert!(error > 0.1, "{error}"); }
        }
    }

    #[test]
    fn ode_given_supports_both_orders_and_plotting() {
        let mut sheet = worksheet(&[
            "p'_0 := 0.5",
            "T'_г := 9",
            "Lст' := 6",
            "y'(t) == -p'_0 * y(t)",
            "y(0) == 10",
            "y := Odesolve(t, 4)",
            "y(2.013) =",
            "Given",
            "z''(x) + z(x) == 0",
            "z(0) == 1",
            "0 == z'(0)",
            "z := Odesolve(x, -4, 0.03)",
            "z(-1.734) =",
            "T'_г + Lст' =",
        ]);
        sheet.add(Kind::Math, 20.0, 170.0, "Given");
        let expected = [10.0 * (-0.5_f64 * 2.013).exp(), 1.734_f64.cos(), 15.0];
        result(&sheet, &expected);
        let id = sheet.add(Kind::Plot, 25.0, 900.0, "");
        sheet.get_mut(id).unwrap().plot = Some(PlotSpec {
            x: "t".into(),
            ys: "y(t)".into(),
            xmin: "0".into(),
            xmax: "4".into(),
            ..PlotSpec::default()
        });
        let calc = calculate(&sheet);
        let plot = calc.results[&id].plot.as_ref().unwrap();
        assert!(plot.error.is_none());
        assert_eq!(plot.series[0].1.len(), 201);
        assert!(
            plot.series[0]
                .1
                .iter()
                .all(|[t, y]| (y - 10.0 * (-0.5 * t).exp()).abs() < 1e-6)
        );
    }

    #[test]
    fn ode_derivative_call_survives_xmcd_round_trip() {
        let sheet = worksheet(&[
            "Given",
            "deriv(y(t), t, t) == -0.5 * y(t)",
            "y(0) == 10",
            "y := odesolve(t, 4)",
            "y(2) =",
            "f'(t) := t^2",
            "f'(3) =",
        ]);
        let expected = [10.0 / std::f64::consts::E, 9.0];
        result(&sheet, &expected);
        result(&import_xmcd(&export_xmcd(&sheet)).unwrap(), &expected);
        let nth = worksheet(&[
            "Given",
            "derivn(g(x), x, 2) + g(x) == 0",
            "g(0) == 1",
            "g′(0) == 0",
            "g := Odesolve(x, 2)",
            "g(1.3) =",
        ]);
        result(&nth, &[1.3_f64.cos()]);
    }

    #[test]
    fn adaptive_and_stiff_solvers_return_the_requested_grid() {
        let mut lines = vec![
            "D(t, y) := -50 * (y - cos(t))",
            "J(t, y) := [-50 * sin(t), -50]",
            "G(t, y) := [y[1]; -y[0]]",
        ];
        let values = [
            "Radau(1, 0, 2, 8, D)",
            "BDF(1, 0, 2, 8, D)",
            "Stiffb(1, 0, 2, 8, D, J)",
            "Stiffr(1, 0, 2, 8, D)",
        ];
        let traces: Vec<_> = values
            .iter()
            .map(|call| format!("{call}[8, 1] ="))
            .collect();
        lines.extend(traces.iter().map(String::as_str));
        lines.extend([
            "M := Bulstoer([1; 0], 0, 2, 8, G)",
            "M[8, 0] =",
            "M[8, 1] =",
            "M[8, 2] =",
        ]);
        let stiff = (2500.0 * 2.0_f64.cos() + 50.0 * 2.0_f64.sin() + (-100.0_f64).exp()) / 2501.0;
        result(
            &worksheet(&lines),
            &[
                stiff,
                stiff,
                stiff,
                stiff,
                2.0,
                2.0_f64.cos(),
                -2.0_f64.sin(),
            ],
        );
    }

    #[test]
    fn shooting_finds_the_missing_initial_slope() {
        let sheet = worksheet(&[
            "D(t, y) := [y[1]; -y[0]]",
            "L(t, v) := [1; v[0]]",
            "S(t, y) := [y[0] - 2]",
            "sbval(0, 0, π/2, D, L, S) =",
        ]);
        result(&sheet, &[2.0]);
    }
}
