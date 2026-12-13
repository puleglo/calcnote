# Stage 3B ODE backend decision

Keep the existing Rust integrator and faer 0.24.4; no dependencies or license
allowlist changes are needed. BDF uses a Radau starter followed by the two-step
BDF2 recurrence, with step doubling for error control.

Reviewed APIs:

- [differential-equations 0.7.0 manifest](https://docs.rs/crate/differential-equations/0.7.0/source/Cargo.toml):
  Apache-2.0, optional faer 0.24.4 matches our version.
  Its [ODE callback](https://docs.rs/differential-equations/0.7.0/src/differential_equations/ode/ode.rs.html)
  is `diff(&self, t, y, dydt)` returning `()`, rather than our fallible mutable
  AST callback. Preserving immediate `Result<_, String>` propagation would need
  an out-of-band error channel and interior mutability.
- [diffsol callback API](https://docs.rs/diffsol/latest/diffsol/op/struct.ParameterisedOp.html):
  `call_inplace(&self, x, t, y)` likewise returns `()`. Its faer backend does not
  remove this error propagation friction, so no adapter or additional dependency
  tree was introduced. MIT and Apache-2.0 are both allowed by `deny.toml`.

Radau and implicit BDF stages now freeze and reuse the partial-pivot LU within
each Newton solve. Residual reduction worse than 0.8 triggers a Jacobian refresh.
Shooting uses the same faer factor/solve helpers. AST errors still propagate
directly through `?`.
