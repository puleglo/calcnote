# Handbook calculation/import error analysis

## Pack summary

| Pack | Files | Clean | Error | Timeout/crash | Regions | Errors | Calc ms |
|---|---:|---:|---:|---:|---:|---:|---:|
| datapack | 67 | 13 | 53 | 0/1 | 4533 | 1081 | 453.57 |
| improc | 99 | 28 | 70 | 1/0 | 4250 | 686 | 3983.14 |
| signal | 48 | 8 | 40 | 0/0 | 2672 | 376 | 515.09 |
| wavelets | 47 | 16 | 31 | 0/0 | 2566 | 479 | 1724.31 |

Overall: 261 files, 65 clean, 194 error, one timeout and one crash.

## Top 20 error categories

| Error | Regions | Files |
|---|---:|---:|
| expected ')' | 250 | 57 |
| w is not defined | 49 | 13 |
| vx is not defined | 43 | 6 |
| M is not defined | 35 | 16 |
| y is not defined | 35 | 10 |
| only vectors and matrices can be indexed | 35 | 15 |
| filter is not defined | 30 | 11 |
| DATA is not defined | 26 | 3 |
| i is not defined | 25 | 14 |
| daublet is not a known function | 25 | 15 |
| b is not defined | 23 | 7 |
| expected a number, got a matrix | 21 | 11 |
| M1 is not defined | 21 | 7 |
| basis is not defined | 19 | 2 |
| X is not defined | 18 | 7 |
| left side of := must be a name or f(x) | 15 | 8 |
| Q is not defined | 15 | 6 |
| R is not defined | 14 | 6 |
| wavebs is not a known function | 14 | 6 |
| Bspline is not a known function | 14 | 8 |

## Prioritized fix roadmap

- **P0:** `expected )` occurs in 250 regions across 57 files; investigate expression parsing in `src/math.rs` and Mathcad import in `src/xmcd.rs`.
- **P1:** Add coverage for frequent missing functions; dispatch in `src/math.rs`, extend relevant `src/math/` modules (stats, fourier, data_io).
- **P2:** Fix indexing/shape and numeric argument errors in `src/math.rs` and `src/math/fourier.rs`.
- **P3:** Resolve undefined worksheet variables and data-file references; inspect path handling in `src/math/data_io.rs` and region import in `src/xmcd.rs`.
