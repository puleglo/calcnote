# CalcNote

Mathcad-style mathematical notebook written in Rust (`egui`): 2D formula editor, units, matrices, plots (2D/3D/polar/contour/vector field), symbolic engine (`->`), Obsidian-like vault with tabs and split view.

- Import: Mathcad 15 `.xmcd`, Mathcad Prime `.mcdx`, SMath `.sm`
- Export: `.xmcd`, Word `.docx` (GOST 7.32), `.pdf`
- `calcnote-mcp` - MCP server so AI agents can read/edit/calculate worksheets

## Build
```
cargo build --release
```
Binaries: `target/release/calcnote(.exe)` and `calcnote-mcp(.exe)`. Prebuilt Windows x64 binaries are on the Releases page.
