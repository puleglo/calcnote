# ТЗ: План исправлений по результатам анализа Handbook (`exp/math-libs`)

## 1. Базовая метрика и критерии приёмки
- **Базовый скан (`scan_results.json`)**: 261 файл `.xmcd`, 65 чистых, 194 с ошибками, 1 краш (`datapack/scale.xmcd`), 1 таймаут (`improc/wiener.xmcd`), 14 021 регион, 2 622 ошибки.
- **Критерии приёмки**:
  - 0 крашей и 0 таймаутов (порог 15 с на лист).
  - 0 регрессий в `cargo test --lib` и сравнительных worksheet-ах.
  - 100% Pure Rust, только пермиссивные лицензии (`MIT`/`Apache-2.0`/`BSD`).
  - После каждого этапа: `cargo build --release --bin calcnote-mcp`, повторный прогон `python handbook_reports/scan_handbook.py`, фиксация дельты и коммит в `exp/math-libs`.

## 2. Этап P0 — Стабильность и главный баг импорта XMCD
- **P0.1 (`src/xmcd.rs`, `src/math.rs`, `src/model.rs`)**: исправить импорт `<ml:matcol/>` (сейчас даёт `0(M, j)` и 250 ошибок `expected ')'` в 57 файлах) на `col(M, j)`, плюс `<ml:matrow/>` -> `row(M, i)`, и поддержать присваивание столбца `col(X, j) := v` и `col(X, j) <- v` (в `prog`).
- **P0.2**: устранить краш `datapack/scale.xmcd` и таймаут >15 с в `improc/wiener.xmcd`.

## 3. Этап P1 — Range-индексы, индексация и Data IO
- **P1.1 (`src/model.rs`)**: поддержать range-переменные внутри выражений индексов в `eval_index_define` (`x1d[k + delay] := x1[k]`).
- **P1.2 (`src/math.rs`, `src/model.rs`)**: исправить базовые причины `only vectors and matrices can be indexed` и `expected a number, got a matrix` (включая вложенные матрицы / векторизацию).
- **P1.3 (`src/math/data_io.rs`)**: проверить относительные/регистронезависимые пути к внешним данным рядом с `.xmcd` и добавить чистые Rust-ридеры для `.wav` (`READWAV`) и `.pgm`/`.ppm`/`.pbm`.

## 4. Этап P2 — Недостающие функции пакетов
- **P2.1 (`src/math/wavelets.rs`)**: `daublet`, `symmlet`, `Bspline`, `coiflet`, `wavebs`, `create_level`.
- **P2.2 (`src/math/signal.rs` / `fourier.rs`)**: `lowpass`, `bandpass`, `highpass`, `bandstop`, `butter`, `response`, `lcorr`, `whiten`, `convol`, `recenter`, `correl2d`.
- **P2.3 (`src/math/stats.rs`)**: `Rank`, `rationalint`, `polyint`, `bspline`, `predict`, `percentile`.
- **P2.4 (`src/math/improc.rs`)**: `imhist`, `imhist2`/`hist2d`, `binarize`, `binarize_auto`, `threshold`, `addnoise`, `scale`, `equalize`, `invert`, `clip`, `levelmap`, `imquant`, `putregion`, `translate`, `rotate90`, `rotate`, `zoom`, `warp`, `augment3`, `gray_to_rgb`, `orthosmooth5`, `convol2d`, `matconv`, `sobel`, `kirsch`, `rowgrad`, `colgrad`, `canny`, `medfilt`, `concomp`.
