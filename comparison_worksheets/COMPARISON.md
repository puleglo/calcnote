# Comparison: Stage 4B

Stage 4B adds bounded egg equality saturation and a sixth worksheet covering symbolic identities, 40-digit evaluation, matrix inversion and Z-transforms. The experimental binary is built with `cargo build --release --locked --bin calcnote-mcp`. The existing baseline executable is reused from `target/baseline/release`; no baseline files are modified.

One warm-up and seven measured calculations per worksheet; medians in milliseconds. Wall time includes MCP transport; calc time is reported by the engine. Errors are retained because unsupported baseline operations must not be presented as equivalent work.

| Worksheet | Baseline wall ms | Stage 4B wall ms | Baseline calc ms | Stage 4B calc ms | Baseline errors | Stage 4B errors |
|---|---:|---:|---:|---:|---:|---:|
| 01_new_capabilities_faer.calc | 0.4187 | 0.5698 | 0.1400 | 0.2000 | 4 | 0 |
| 02_accuracy_quadrature_stats_roots.calc | 1.3361 | 0.8713 | 0.8400 | 0.5400 | 0 | 0 |
| 03_performance_fft_matrices_units.calc | 23.8450 | 17.1003 | 22.7900 | 15.9900 | 0 | 0 |
| 04_multithreading_and_stage1c.calc | 145.3981 | 38.4859 | 144.8300 | 37.7200 | 3 | 0 |
| 05_stage3_solvers_ad_ode.calc | 49.6517 | 41.8293 | 49.0900 | 41.2700 | 0 | 0 |
| 06_stage4_symbolic_cas.calc | 1.1156 | 1.7317 | 0.7500 | 1.3500 | 5 | 0 |

Worksheet 05 compares adaptive and fixed integration on a coarse grid; its baseline may use fixed RK4 for Rkadapt. Baseline worksheet 01 has unsupported SVD and complex eigenvector/solve operations; baseline worksheet 04 rejects all three Bessel matrix arguments. Worksheet 06 includes five operations unsupported by the baseline (40-digit floats, 4 by 4 symbolic inversion and Z-transforms), plus two symbolic identities. The supplied baseline already reduces sin(x)^2 + cos(x)^2 to 1; it leaves the hyperbolic identity unchanged. Experimental worksheets have no errors. Timings are a single local run and include different supported work on worksheets 01, 04 and 06; no universal speedup is claimed.

Full timing samples and worksheet results are in `benchmark_results.json`. Worksheet 04 exercises 120 by 120 multiplication, LU, spectral norm, improper integrals (expected 1 and sqrt(pi)), Bessel batches and smoothing of 1000 samples. Faer uses sequential execution below dimension 64 and Rayon at or above 64; smoothing uses Rayon at 256 samples.
