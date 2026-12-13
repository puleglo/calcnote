# Comparison: Stage 3B

Stage 3B adds adaptive Dormand-Prince 5(4), cached Newton LU factors, and a fifth worksheet covering AD, constrained optimization and ODEs. The experimental binary is built with `cargo build --release --locked --bin calcnote-mcp`. The existing baseline executable is reused from `target/baseline/release`; no baseline files are modified.

One warm-up and seven measured calculations per worksheet; medians in milliseconds. Wall time includes MCP transport; calc time is reported by the engine. Errors are retained because unsupported baseline operations must not be presented as equivalent work.

| Worksheet | Baseline wall ms | Stage 3B wall ms | Baseline calc ms | Stage 3B calc ms | Baseline errors | Stage 3B errors |
|---|---:|---:|---:|---:|---:|---:|
| 01_new_capabilities_faer.calc | 0.4096 | 0.4551 | 0.1300 | 0.1800 | 4 | 0 |
| 02_accuracy_quadrature_stats_roots.calc | 1.0750 | 0.8608 | 0.8000 | 0.5000 | 0 | 0 |
| 03_performance_fft_matrices_units.calc | 18.3256 | 16.5657 | 17.2600 | 15.4200 | 0 | 0 |
| 04_multithreading_and_stage1c.calc | 103.6899 | 35.1481 | 103.0700 | 34.4800 | 3 | 0 |
| 05_stage3_solvers_ad_ode.calc | 34.6621 | 23.0264 | 34.0200 | 22.4500 | 0 | 0 |

Worksheet 05 compares adaptive and fixed integration on a coarse grid; its baseline may use fixed RK4 for Rkadapt. Baseline worksheet 01 has unsupported SVD and complex eigenvector/solve operations; baseline worksheet 04 rejects all three Bessel matrix arguments. Experimental worksheets have no errors. Timings are a single local run and include different supported work on worksheets 01 and 04; no universal speedup is claimed.

Full timing samples and worksheet results are in `benchmark_results.json`. Worksheet 04 exercises 120 by 120 multiplication, LU, spectral norm, improper integrals (expected 1 and sqrt(pi)), Bessel batches and smoothing of 1000 samples. Faer uses sequential execution below dimension 64 and Rayon at or above 64; smoothing uses Rayon at 256 samples.
