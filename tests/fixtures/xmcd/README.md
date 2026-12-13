These decompressed component payloads come from the corresponding Handbook/datapack worksheets. They retain the Mathcad envelope and complete embedded CFB so tests exercise signature discovery and stream parsing without depending on a local vault.

Observed layouts:

- linfit, association, PCA: CFB at offset 220, matrix in /Contents.
- refrindex: CFB at offset 500, matrix in /Contents (Unicode UI metadata).
- dispersion: CFB at offset 220, legacy File Read /Contents, CString filename at offset 66 (ceramic.txt).
- histogram: CFB at offset 220, Data Import /Contents, string matrix containing ceramic.txt.
- Optional /\x02OlePres000 streams contain presentation metadata, not cells.

The input matrix record starts with GUID 00548cc93163d011a68d00a024cf05d1. Nine little-endian u32 fields follow: version (1), array count (1), element size (8), type (2 numeric / 1 string), two reserved fields, last column index, last row index, cell count. Cells are column-major IEEE f64 values. String arrays retain the numeric placeholders, followed by a flag byte and MFC CStrings. Remaining bytes describe UI state and source metadata.

The a6cfc4d6 input tables share this record with older components lacking clsid-buddy. 125988ef is Data Import; 577d93c8 is File Read. 62e334b8 and 013500E0 are graph components and retain the existing graph importer. The datapack scan found no root Workbook/Book streams; Excel support uses calamine and is not covered by a real Excel fixture here. Unknown records fall back to the existing component preview.
