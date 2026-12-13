# Missing functions

`top_missing_functions` is empty in `scan_results.json`, so there are no rows from that list. The rows below cover every `top_errors` entry matching “is not a known function”. Those errors do not include example expressions; example cells are marked `—`. Counts are the exact region and file counts reported for each error.

Source status is based on searching `src/math.rs` and `src/math/*.rs` for the names and close aliases. No matching implementation or alias was found for these names.

## Data Analysis & Statistics (`datapack`)

| Function name | Regions / Files | Example expression | Source status | Target module |
|---|---:|---|---|---|
| `predict` | 13 / 1 | — | Not found | `src/math/stats.rs` |
| `rationalint` | 12 / 3 | — | Not found | `src/math/stats.rs` |
| `percentile` | 7 / 1 | — | Not found | `src/math/stats.rs` |

## Image Processing (`improc`)

| Function name | Regions / Files | Example expression | Source status | Target module |
|---|---:|---|---|---|
| `imhist` | 13 / 8 | — | Not found | `src/math/improc.rs` (new) |
| `warp` | 8 / 1 | — | Not found | `src/math/improc.rs` (new) |

## Signal Processing (`signal`)

| Function name | Regions / Files | Example expression | Source status | Target module |
|---|---:|---|---|---|
| `addnoise` | 10 / 5 | — | Not found | `src/math/signal.rs` |
| `response` | 10 / 5 | — | Not found | `src/math/signal.rs` |
| `lowpass` | 8 / 5 | — | Not found | `src/math/signal.rs` |

## Wavelets (`wavelets`)

| Function name | Regions / Files | Example expression | Source status | Target module |
|---|---:|---|---|---|
| `daublet` | 25 / 15 | — | Not found | `src/math/wavelets.rs` (new) |
| `wavebs` | 14 / 6 | — | Not found | `src/math/wavelets.rs` (new) |
| `Bspline` | 14 / 8 | — | Not found | `src/math/wavelets.rs` (new) |
| `symmlet` | 12 / 8 | — | Not found | `src/math/wavelets.rs` (new) |
| `coiflet` | 9 / 7 | — | Not found | `src/math/wavelets.rs` (new) |

## General Math / IO / Plotting

No matching “is not a known function” entries were reported in `top_errors` for this section.
