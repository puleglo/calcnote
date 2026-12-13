# Comparison: Stage 2C

Stage 2C uses native `faer::Mat` storage and row-major serde compatibility. The experimental binary is built with `cargo build --release --locked --bin calcnote-mcp`. The existing baseline executable is reused from `target/baseline/release`; no baseline files are modified.

One warm-up and seven measured calculations per worksheet; medians in milliseconds. Wall time includes MCP transport; calc time is reported by the engine. Errors are retained because unsupported baseline operations must not be presented as equivalent work.

| Worksheet | Baseline wall ms | Stage 2C wall ms | Baseline calc ms | Stage 2C calc ms | Baseline errors | Stage 2C errors |
|---|---:|---:|---:|---:|---:|---:|
| 01_new_capabilities_faer.calc | 0.5095 | 0.3967 | 0.1600 | 0.1500 | 4 | 0 |
| 02_accuracy_quadrature_stats_roots.calc | 1.1173 | 0.8982 | 0.8100 | 0.5100 | 0 | 0 |
| 03_performance_fft_matrices_units.calc | 21.3464 | 17.1210 | 20.1700 | 15.8100 | 0 | 0 |
| 04_multithreading_and_stage1c.calc | 104.1261 | 39.4587 | 103.4300 | 38.7600 | 3 | 0 |

Baseline worksheet 01 has unsupported SVD and complex eigenvector/solve operations; baseline worksheet 04 rejects all three Bessel matrix arguments. Experimental worksheets have no errors. Timings are a single local run and include different supported work on worksheets 01 and 04; no universal speedup is claimed.

Full timing samples and worksheet results are in `benchmark_results.json`. Worksheet 04 exercises 120 by 120 multiplication, LU, spectral norm, improper integrals (expected 1 and sqrt(pi)), Bessel batches and smoothing of 1000 samples. Faer uses sequential execution below dimension 64 and Rayon at or above 64; smoothing uses Rayon at 256 samples.
