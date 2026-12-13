# wavelets Handbook report

Stats: 47 files; 16 clean; 31 error; 0 timeout; 0 crash; 2566 regions; 479 errors.

## Grouped root causes

Errors include parser/import, unresolved names and functions, matrix/index/type mismatches, and numerical failures. The scan records no external data-path category separately.

## Failing file breakdown

- `wavelets/Approx1.xmcd` (ok, 14 errors): unexpected character '.'; daublet is not a known function; filter is not defined; R is not defined; ε is not defined; only vectors and matrices can be indexed
- `wavelets/Approx2.xmcd` (ok, 17 errors): expected ')'; daublet is not a known function; filter is not defined; vbox_a is not defined; QQ is not defined
- `wavelets/best.xmcd` (ok, 35 errors): expected ')'; symmlet is not a known function; filter is not defined; w is not defined; b_entropy is not defined; w_bb is not defined; lc_rbb is not defined; create_level is not a known function; w_lb is not defined; lc_rlb is not defined; wavebs is not a known function; w_db is not defined; lc_rdb is not defined; b_thresh is not defined; b_abs is not defined; daublet is not a known function; entropy is a function; call it like entropy(x); b_bbe is not defined; b_dwt is not defined; b_L is not defined; w_bbe is not defined; vbox_r is not defined
- `wavelets/Compress.xmcd` (ok, 60 errors): expected ')'; v is not defined; coiflet is not a known function; units don't match: N and no unit; w is not defined; Concentration is not a known function; Compress is not a known function; wt is not defined; Tw is not defined; wp is not defined; Tc is not defined; wc is not defined; cL5 is not defined; y is not defined; daublet is not a known function; entropy is a function; call it like entropy(x); basis is not defined; only vectors and matrices can be indexed; thresh is a function; call it like thresh(x); threshold is not defined; QQ_lct is not defined; symmlet is not a known function; filter is not defined; W_L is not defined; W_s is not defined; W'_1 is not defined; W'_2 is not defined
- `wavelets/Denoise.xmcd` (ok, 9 errors): nmr is not defined; MaxDWTLevel is not a known function; coiflet is not a known function; filter is not defined; Concentration is not a known function
- `wavelets/Dwt.xmcd` (ok, 16 errors): daublet is not a known function; w is not defined; x is not defined; Bspline is not a known function; r is not defined; symmlet is not a known function
- `wavelets/Dwt2.xmcd` (ok, 4 errors): daublet is not a known function; wave is not defined; w is not defined; vbox_r is not defined
- `wavelets/Evalbs.xmcd` (ok, 11 errors): wavebs is not a known function; b is not defined; READBMP C:\Users\andrei\Calcnote Vault\Handbook\wavelets\lena: Не удается найти указанный файл. (os error 2); M is not defined
- `wavelets/Evaltbl.xmcd` (ok, 9 errors): daublet is not a known function; stv is a function; call it like stv(x); READBMP C:\Users\andrei\Calcnote Vault\Handbook\wavelets\clown: Не удается найти указанный файл. (os error 2); M is not defined; vmean is a function; call it like vmean(x); f is a function; call it like f(x)
- `wavelets/Family1.xmcd` (ok, 3 errors): daublet is not a known function; Bspline is not a known function; coiflet is not a known function
- `wavelets/Family2.xmcd` (ok, 9 errors): daublet is not a known function; filt is not defined; Bspline is not a known function; father2d expects numeric arguments; mother2d expects numeric arguments; dlfather2d expects numeric arguments
- `wavelets/Fbm.xmcd` (ok, 23 errors): symmlet is not a known function; filter is not defined; w is not defined; index 1 is outside the vector; P is not defined; km1 is not defined; wd is not defined; index 1024 is outside the vector; expected ')'; myRnorm is not a known function; Noise is not defined; M is not defined; Nb is not defined
- `wavelets/Filters.xmcd` (ok, 16 errors): daublet is not a known function; symmlet is not a known function; unexpected text at the end; coiflet is not a known function; Bspline is not a known function; bl is not a known function
- `wavelets/fingerpr.xmcd` (ok, 38 errors): daublet is not a known function; Haar is not defined; F_dwt is not defined; F_reduced is not defined; submatrix indices out of range (ORIGIN=0); FBIbasis is not defined; expected ')'; symmlet is not a known function; filter is not defined; F1_wpt is not defined; w_FBI is not defined; wavebs is not a known function; w_dwt is not defined; w_BBE is not defined; x is not defined; P_keep is not defined; N_keep is not defined; units don't match: N and no unit; i3 is not defined; lin_fbi is not defined; lin_dwt is not defined; lin_bbe is not defined; w'_FBI is not defined; w'_dwt is not defined; w'_bbe is not defined
- `wavelets/Get_subb.xmcd` (ok, 13 errors): daublet is not a known function; w is not defined; sbf is not defined; READBMP C:\Users\andrei\Calcnote Vault\Handbook\wavelets\clown: Не удается найти указанный файл. (os error 2); M is not defined; get_subband2d is not a known function; get_detail2d expects numeric arguments; get_smooth2d is not a known function
- `wavelets/Iwpt.xmcd` (ok, 21 errors): symmlet is not a known function; entropy is a function; call it like entropy(x); b is not defined; Q is not defined; X is not defined; filter is not defined; wavebs is not a known function; b_dwt is not defined; w_dwt is not defined; y_r is not defined; create_level is not a known function; b_L3 is not defined; w_L3 is not defined; bl is not a known function
- `wavelets/Lct.xmcd` (ok, 12 errors): B is a function; call it like B(x); cpt is not a known function; Tcpt is not defined; MaxDWTLevel is not a known function; entropy is a function; call it like entropy(x); b is not defined; w is not defined; r_ilct is not defined; r_icpt is not defined
- `wavelets/Mra1.xmcd` (ok, 36 errors): unexpected character '.'; coiflet is not a known function; expected ')'; thisWave is not defined; M is not defined; MR is not defined; only vectors and matrices can be indexed; MRN is not defined
- `wavelets/Mra2.xmcd` (ok, 18 errors): expected ')'; daublet is not a known function; filter is not defined; M is not defined; unexpected character '.'; Q is not defined
- `wavelets/mri.xmcd` (ok, 2 errors): Brain is not defined
- `wavelets/popups/biorth.xmcd` (ok, 1 errors): unexpected character '.'
- `wavelets/popups/parents.xmcd` (ok, 4 errors): father expects numeric arguments; only vectors and matrices can be indexed; mother expects numeric arguments; M is not defined
- `wavelets/Put_subb.xmcd` (ok, 11 errors): Bspline is not a known function; w is not defined; get_subband2d is not a known function; put_subband2d is not a known function; put_smooth2d is not a known function
- `wavelets/Tapers.xmcd` (ok, 16 errors): B is a function; call it like B(x); entropy is a function; call it like entropy(x); b_bbe is not defined; w_bbe is not defined; W_lin is not defined; W_sh is not defined; y_r is not defined
- `wavelets/testsigs.xmcd` (ok, 1 errors): expected ')'
- `wavelets/Timefreq.xmcd` (ok, 50 errors): daublet is not a known function; filter is not defined; w is not defined; entropy is a function; call it like entropy(x); basis is not defined; trig is not defined; sec is not defined; c is not defined; Interval is not defined; t is not defined; wavebs is not a known function; ice is not defined; box is not defined
- `wavelets/Wavedef.xmcd` (ok, 2 errors): expected ')'
- `wavelets/Wavete2d.xmcd` (ok, 10 errors): coiflet is not a known function; thisWave is not defined; w is not defined; Bspline is not a known function
- `wavelets/Waveterp.xmcd` (ok, 2 errors): coiflet is not a known function; Bspline is not a known function
- `wavelets/Wpbases.xmcd` (ok, 8 errors): create_level is not a known function; wavebs is not a known function; b_L3 is not defined; b_dwt is not defined
- `wavelets/Wpt.xmcd` (ok, 8 errors): daublet is not a known function; w is not defined; Bspline is not a known function; only vectors and matrices can be indexed; symmlet is not a known function

## Recommended fixes

- Parser/import: inspect `src/xmcd.rs` and expression dispatch in `src/math.rs`.
- Missing functions and signatures: extend dispatch in `src/math.rs` and domain implementations in `src/math/` (`stats.rs`, `fourier.rs`, `data_io.rs`).
- Data path errors: inspect `resolve_data_path` and IO dispatch in `src/math/data_io.rs`.