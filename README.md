<p align="center"><img src="assets/icons/calcnote_app.png" width="128" alt="CalcNote" /></p>

<div align="center">

# CalcNote

**A modern, cross-platform Mathcad-style live mathematical notebook written in Rust.**

[![English](https://img.shields.io/badge/lang-English-8a5cf5?style=flat-square)](README.md)
[![Русский](https://img.shields.io/badge/lang-Русский-2eb8a6?style=flat-square)](README.ru.md)
[![Rust](https://img.shields.io/badge/Rust-2024%20%7C%20egui-orange?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![Release](https://img.shields.io/github/v/release/puleglo/calcnote?style=flat-square&color=blue)](https://github.com/puleglo/calcnote/releases)
[![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux%20%7C%20FreeBSD-informational?style=flat-square)](https://github.com/puleglo/calcnote/releases)

*2D WYSIWYG formula editor · Physical units · 470+ math & extension-pack functions · Multi-threaded `faer`/`rayon` engine · E-graph Symbolic CAS (`→`) · 2D/3D plots · Obsidian-style vaults · Mathcad/SMath/Word GOST 7.32 I/O · Built-in MCP server*

<br>

![CalcNote — Figure-8 Klein Bottle 3D Parametric Surface & Polar Rose](docs/screenshots/klein-bottle.png)

</div>

---

## Overview

**CalcNote** brings the interactive, free-canvas engineering calculation workflow of Mathcad into a fast, native desktop application built with **Rust** and **`egui`/`eframe`**, wrapped in a clean **Obsidian-inspired** dark/light workspace.

Click anywhere on a dotted canvas, type equations in natural 2D mathematical notation (`:=` to define, `=` to evaluate, `->` for symbolic computation), attach physical units, and watch every dependent formula and plot below update instantaneously.

---

## Showcase

### Experimental Dataset Analysis & Contour Heatmaps
Load real CSV, PRN, and Excel (`.xlsx`/`.xls`) datasets directly with `READCSV` / `READPRN` / `READEXCEL`, compute descriptive statistics (`mean`, `Stdev`, `max`, `corr`, `kendltau`), apply Gaussian kernel smoothing (`ksmooth`) and moving medians (`medsmooth`), and inspect multi-curve 2D plots alongside 2D contour/energy maps.

![CalcNote — Solar Sunspots Dataset Analysis & Contour Plot](docs/screenshots/dataset-analysis.png)

### Physical Units, Symbolic CAS (`→`), Matrices & Phase Space
Work natively with dimensional units and automatic conversions (`437.4 kJ`, `97.2 km/hr`), run e-graph symbolic algebra and integral transforms (`expand`, `factor`, `solve`, `laplace`, `ztrans`), compute matrix inverses, SVD, and complex eigenvalues on `faer`, and visualize dynamical systems with vector fields and 3D surfaces.

![CalcNote — Units, Symbolic Engine, Matrices, Vector Field & 3D Surface](docs/screenshots/symbolic-units-fields.png)

---

## Features

### 2D Live Math Editor & High-Performance Engine
- **Natural 2D mathematical typesetting**: fractions, powers, roots, subscripts, integrals, sums, products, derivatives, nested/mixed & string matrices (with smart preview capping for large matrices), Greek symbols, and structured programming blocks (`prog`, `if`/`else`, `for`, `while`, `break`, `continue`, `on error`, `return`).
- **Physical units & dimensional analysis**: SI, imperial, and derived units with automatic unit checking and on-the-fly conversion (e.g. `E_k = kJ`, `v = km/hr`).
- **Multi-threaded scientific backend**:
  - Dense linear algebra powered by **`faer`** + **`rayon`** multithreading (`lu`, `qr`, `svd`, complex `eigenvals`/`eigenvecs`, parallel Monte Carlo).
  - High-accuracy numerical methods: **`rustfft`/`realfft`** (1D & 2D FFT), **`statrs`/`puruspe`** distributions & special functions, adaptive Gauss-Kronrod **`quadrature`** & improper integrals, **`kurbo`** ITP root finding, and **`num-dual`** automatic differentiation.
- **Solve blocks, optimization & ODEs**: `Given` … `Find` / `Minerr` (MINPACK Levenberg-Marquardt), `Minimize` / `Maximize` (COBYLA constrained nonlinear optimization), adaptive **`Rkadapt`**, and **coupled ODE systems** in `Given` … `Odesolve`.
- **Built-in Symbolic Engine (`→`)**: powered by **`egg`** e-graph equality saturation and **`dashu`** arbitrary-precision rationals/floats — supports `simplify`, `expand`, `factor`, `collect`, `coeffs`, `parfrac`, `solve`, `series`, `substitute`, `float`, `explicit`, N×N symbolic matrices, symbolic differentiation & integration, plus integral transforms (`laplace`, `invlaplace`, `fourier`, `invfourier`, `ztrans`, `invztrans`).

### 470+ Built-in Functions & Mathcad Extension Packs
- **Core engineering & math**: trigonometry, hyperbolic, linear algebra, statistics, probability & random distributions, interpolation & curve fitting (`cspline`, `ksmooth`, `medsmooth`, `regress`, `genfit`, `sinfit`, `logfit`), Bessel & special functions, DOE, finance, complex numbers, strings, and file I/O (`READCSV`, `WRITECSV`, `READPRN`, `WRITEPRN`, `READEXCEL`, `READ_IMAGE`).
- **Signal Processing Extension Pack**: FIR/IIR filter design (`remez`), phase correlation (`phasecor`), time-frequency analysis (`timefreq`), convolution (`funconv`), spectral & windowing utilities.
- **Image Processing Extension Pack**: edge & Laplace operators (`freichen`, `laplace*`), morphology & shape descriptors (`shape_features`), image quality & noise metrics (`immse`, `getnoise`), and broad image format I/O (`PNG`, `JPEG`, `BMP`, `PNM`, `GIF`, `TGA`, `TIFF`).
- **Wavelets Extension Pack**: Daubechies/Symlet/Coiflet/Biorthogonal filter banks, `dwts`/`idwts`, `dwti`, `best_basis`, `extract_basis`, `waveshrink`, `waveterp2d`, and wavelet packet plots (`tfPlotFromWPT`).
- **Data Analysis Extension Pack**: `kendltau`, `Nipals`, multivariate regression, nonlinear fitting, and tabular data utilities.

### Interactive 2D & 3D Plotting (7 Plot Types)
- **2D X-Y plots**: multi-curve plotting over continuous ranges or experimental data vectors.
- **3D Surface plots**: explicit `z(x, y)`, matrix heightmaps, and **parametric 3D surfaces `X(u,v); Y(u,v); Z(u,v)`** with interactive mouse orbiting.
- **3D Scatter & 3D Bar plots**: point clouds, parametric 3D scatter, and matrix bar charts.
- **Polar plots**, **2D Contour / Heatmaps**, and **2D Vector Fields**.

### Obsidian-Style Workspace & Desktop Integration
- **Multi-vault switcher** with persistent vault registry, folder tree, drag-and-drop file management, and full-text search across all worksheets (`Ctrl+Shift+F`).
- **Tabs & split workspace**: view and edit multiple worksheets side by side.
- **Command Palette (`Ctrl+P`)**, **Quick Switcher (`Ctrl+O`)**, and searchable **Function Catalog (`Ctrl+E`)**.
- **Right sidebar**: interactive Math & Symbolic Palette, live Variables inspector, and Heading Outline.
- **Dark & Light themes**, built-in **Word Report Preview (`Ctrl+Shift+P`)**, **Windows Explorer `.calc` file association** with custom purple app/file icons, and automatic **in-app GitHub release update notifications**.

### Interoperability & Report Export
- **Import**: Mathcad 15 (`.xmcd`, including **embedded OLE2/CFB component data tables**), Mathcad Prime (`.mcdx`), and SMath Studio (`.sm`).
- **Export**:
  - **Mathcad 15 (`.xmcd`)**
  - **Microsoft Word (`.docx`)** with native OMML equations, embedded high-res plots, and **GOST 7.32** academic/engineering formatting
  - **PDF (`.pdf`)**
- **Clipboard XML bridge**: copy/export selected regions directly as Mathcad XML or SMath XML.

### AI Agent Integration (`calcnote-mcp`)
Ships with a standalone **Model Context Protocol (MCP)** stdio server (`calcnote-mcp`) exposing 13 tools (`list_worksheets`, `read_worksheet`, `create_worksheet`, `add_region`, `update_region`, `delete_region`, `calculate_worksheet`, `eval_expression`, `import_file`, `export_xmcd`, `render_plot`, `export_docx`, `export_pdf`), allowing AI assistants to author, verify, plot, and export worksheets using CalcNote's native math engine.

---

## Installation

### Prebuilt Binaries
Download the archive for your platform from the [Releases](https://github.com/puleglo/calcnote/releases) page:
- **Windows**: `windows-x64`, `windows-arm64` (`.zip`)
- **macOS**: `macos-arm64` (Apple Silicon), `macos-x64` (`.tar.gz`)
- **Linux**: `linux-x64`, `linux-arm64` (`.tar.gz`, X11 & Wayland)
- **FreeBSD**: `freebsd-x64` (`.tar.gz`)

Each archive contains both `calcnote` (GUI) and `calcnote-mcp` (MCP server), plus `SHA256SUMS.txt` on the release page for checksum verification.

### Build from Source

Requires the [Rust toolchain](https://rustup.rs/) (Edition 2024).

On **Linux (Debian/Ubuntu)**, install the GUI development libraries first:
```bash
sudo apt-get install -y \
  pkg-config libgtk-3-dev libxcb-render0-dev libxcb-shape0-dev \
  libxcb-xfixes0-dev libxkbcommon-dev libgl1-mesa-dev libwayland-dev
```

Then build both binaries:
```bash
git clone https://github.com/puleglo/calcnote.git
cd calcnote
cargo build --release --locked --bins
```

Binaries will be placed in `target/release/calcnote(.exe)` and `target/release/calcnote-mcp(.exe)`.

### CLI Options
```bash
calcnote [<file.calc>] [--vault <folder>] [--screenshot <file.png>]
calcnote-mcp [--vault <folder>]
```

---

## MCP Server Configuration

Add `calcnote-mcp` to your MCP-compatible client (e.g. Claude Desktop, Cursor, or Antigravity):

```json
{
  "mcpServers": {
    "calcnote": {
      "command": "/path/to/calcnote-mcp",
      "args": ["--vault", "/path/to/your/calcnote-vault"]
    }
  }
}
```

---

## Keyboard Shortcuts

| Action | Shortcut |
| :--- | :--- |
| Command Palette | `Ctrl+P` |
| Quick Open Worksheet | `Ctrl+O` |
| New Worksheet | `Ctrl+N` |
| Search Across Vault | `Ctrl+Shift+F` |
| Insert Function Catalog (`f(x)`) | `Ctrl+E` |
| Insert Matrix | `Ctrl+M` |
| Insert X-Y Plot | `Ctrl+2` or `@` |
| Insert Text Region | `"` |
| Toggle Word Report Preview | `Ctrl+Shift+P` |
| Toggle Left / Right Sidebar | `Ctrl+[` / `Ctrl+]` |
| Recalculate Worksheet | `F9` |
| Undo / Redo | `Ctrl+Z` / `Ctrl+Y` |

---

## Known Issues & Limitations

- **Legacy Mathcad / SMath compatibility**: While `.xmcd`, `.mcdx`, `.sm`, and embedded Mathcad OLE2/CFB data tables are supported, worksheets containing scripted UI controls, external C/C++ user DLLs, or rare legacy layout extensions may still import partially. Legacy binary `.mcd` files (Mathcad ≤ 11) are not supported.
- **Symbolic engine scope**: The built-in Rust CAS (`egg` + `dashu`) covers algebra, N×N symbolic matrices, differentiation/integration, Taylor series, and Laplace/Fourier/Z transforms, but is not yet a full replacement for heavy CAS backends (MuPAD / Maple / SymPy) on arbitrary transcendental equations or non-elementary integrals.
- **Software-projected 3D renderer**: 3D plots use painter's-algorithm quad sorting on top of `egui` meshes rather than a hardware GPU depth buffer. Self-intersecting parametric surfaces (such as the Klein bottle) can exhibit minor quad-sorting artifacts at grazing angles, and very dense grids may reduce frame rate while orbiting.
- **Unsigned release binaries**: Prebuilt Windows and macOS binaries are not yet code-signed, so Windows SmartScreen or macOS Gatekeeper may display a warning on first launch.
- **Linux font fallbacks**: Cyrillic, Greek, and extended Unicode math glyphs rely on installed system fonts (e.g. `DejaVu Sans`, `Noto Sans Math`, `Liberation Serif`). Missing system fonts can result in placeholder boxes on minimal Linux installations.
- **Long breadcrumb paths**: Very long nested folder/worksheet names can visually crowd the top toolbar at narrower window widths.

Found a bug or have a feature request? Please open an issue on [GitHub Issues](https://github.com/puleglo/calcnote/issues).
