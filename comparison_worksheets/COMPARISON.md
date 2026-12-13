# Comparison: Stage 2B

Both binaries built with `cargo build --release --locked --bin calcnote-mcp`. Baseline uses `../app/Cargo.toml` with all build artifacts in this worktree (`target/baseline`). No baseline sources changed.

One warm-up and seven measured calculations per worksheet; medians in milliseconds. Wall time includes MCP transport; calc time is reported by the engine. Errors are retained because unsupported baseline operations must not be presented as equivalent work.

| Worksheet | Baseline wall ms | Stage 2B wall ms | Baseline calc ms | Stage 2B calc ms | Baseline errors | Stage 2B errors |
|---|---:|---:|---:|---:|---:|---:|
| 01_new_capabilities_faer.calc | 0.5166 | 0.5065 | 0.1600 | 0.1800 | 4 | 0 |
| 02_accuracy_quadrature_stats_roots.calc | 1.3266 | 0.7209 | 0.8800 | 0.4400 | 0 | 0 |
| 03_performance_fft_matrices_units.calc | 18.9244 | 21.4250 | 17.6500 | 20.4300 | 0 | 0 |
| 04_multithreading_and_stage1c.calc | 110.2264 | 39.1213 | 109.6100 | 38.3500 | 3 | 0 |

Validation: `cargo test --lib`: 110 passed, 0 failed, 0 ignored (64.77 s). Baseline worksheet 01 has unsupported SVD and complex eigenvector/solve operations; baseline worksheet 04 rejects all three Bessel matrix arguments. Experimental worksheets have no errors. Worksheet 03 is slower in this run; no universal speedup is claimed.

Full timing samples and worksheet results are in `benchmark_results.json`. Worksheet 04 exercises 120 by 120 multiplication, LU, spectral norm, improper integrals (expected 1 and sqrt(pi)), Bessel batches and smoothing of 1000 samples. Faer uses sequential execution below dimension 64 and Rayon at or above 64; smoothing uses Rayon at 256 samples.
