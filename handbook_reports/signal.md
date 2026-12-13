# signal Handbook report

Stats: 48 files; 8 clean; 40 error; 0 timeout; 0 crash; 2672 regions; 376 errors.

## Grouped root causes

Errors include parser/import, unresolved names and functions, matrix/index/type mismatches, and numerical failures. The scan records no external data-path category separately.

## Failing file breakdown

- `signal/110202i.xmcd` (ok, 5 errors): CFFT expects a nonempty vector; CB is not defined
- `signal/110203i.xmcd` (ok, 4 errors): CFFT expects a nonempty vector; CC is not defined; ICC is not defined
- `signal/110204i.xmcd` (ok, 2 errors): expected a number, got a matrix; index 9 is outside the vector
- `signal/110301i.xmcd` (ok, 1 errors): IFFT expects one vector
- `signal/110302i.xmcd` (ok, 2 errors): unknown functions must be names; index 1 is outside the vector
- `signal/110303i.xmcd` (ok, 4 errors): cfft expects a nonempty vector; IW is not defined; I2 is not defined; DC is not defined
- `signal/Cepstrum.xmcd` (ok, 10 errors): cepstrum is not a known function; y is not defined; response is not a known function; ccepstrum is not a known function; Xccep is not defined; Pccep is not defined; Vccep is not defined; X2 is not defined
- `signal/Chirpz.xmcd` (ok, 1 errors): chirpz is not a known function
- `signal/Conv.xmcd` (ok, 14 errors): convol is not a known function; d is not defined; Y is not defined; correl is not a known function; an exponent must not have units; recenter is not a known function; covar is not a known function; lcorr is not a known function; icfft expects one vector; c is not defined
- `signal/Corr.xmcd` (ok, 12 errors): hanning is not a known function; only vectors and matrices can be indexed; lcorr is not a known function; detect is not defined; movavg is not a known function; Y is not defined; R is not defined; index 6 is outside the vector; plcorr is not a known function
- `signal/correl2d.xmcd` (ok, 1 errors): correl2d is not a known function
- `signal/Detrend.xmcd` (ok, 5 errors): whiten is not a known function; detrend is not a known function; slope requires vectors of equal length (>= 2); intercept requires vectors of equal length (>= 2); CFFT expects one vector
- `signal/Filters.xmcd` (ok, 22 errors): lowpass is not a known function; c1 is not defined; c2 is not defined; r1 is not defined; r2 is not defined; highpass is not a known function; bandstop is not a known function; bandpass is not a known function; convol is not a known function; response is not a known function; P is not defined; Lout is not defined; Pout is not defined; Sout is not defined; setwindow is not a known function
- `signal/filtfilt.xmcd` (ok, 5 errors): Nb is not defined; analogb is not defined; filtb is not defined; y is not defined
- `signal/Funcs.xmcd` (ok, 18 errors): mag requires real numeric arguments; phase requires real numeric arguments; Mag is not defined; θ is not defined; whiten is not a known function; recenter is not a known function; ph is not defined; pr is not defined; f2 is not defined; x2 is not defined
- `signal/Gain.xmcd` (ok, 8 errors): butter is not a known function; bandpass is not a known function; only vectors and matrices can be indexed; gain is not a known function; lowpass is not a known function
- `signal/groupdel.xmcd` (ok, 5 errors): Nb is not defined; analogb is not defined; filtb is not defined; expected ')'; grpdelay is not a known function
- `signal/Hartley.xmcd` (ok, 11 errors): dht is not a known function; recenter requires real numeric arguments; dft is not defined; hv is not defined; E is not defined; O is not defined; φ is not defined
- `signal/Hilbert.xmcd` (ok, 13 errors): hilbert is not a known function; y is not defined; z is not defined; expected a number, got a matrix; h is not defined; index 201 is outside the vector; a is not defined
- `signal/Iir.xmcd` (ok, 22 errors): cheby1 is not a known function; expected ')'; r is not defined; response is not a known function; cheby2 is not a known function; C3 is not defined; bessel is not a known function; B is not defined; BA is not defined; B1 is not defined; butter is not a known function; D is not defined
- `signal/Linpred.xmcd` (ok, 19 errors): yulew is not a known function; c is not defined; PE is not defined; index 20 is outside the vector; SS is not defined; c1 is not defined; P1 is not defined; index 6 is outside the vector; burg is not a known function; response is not a known function; FE is not defined; gaussn is not a known function
- `signal/music.xmcd` (ok, 9 errors): lcorr is not a known function; ycorr is not defined; Phiy is not defined; Evy is not defined; expected ')'; Evecy is not defined; Musicy is not defined
- `signal/Noise.xmcd` (ok, 21 errors): whiten is not a known function; wn is not defined; gaussn is not a known function; gn is not defined; onefn is not a known function; ofn is not defined; only vectors and matrices can be indexed; t is not defined; expected a number, got a matrix; lcorr is not a known function
- `signal/Quant.xmcd` (ok, 6 errors): quantize is not a known function; y is not defined; lowpass is not a known function; filter is not defined
- `signal/Recenter.xmcd` (ok, 2 errors): CFFT expects a nonempty vector; recenter is not a known function
- `signal/Remez.xmcd` (ok, 6 errors): remez is not a known function; gain is not a known function; δ_1 is not defined; δ_2 is not defined
- `signal/Resample.xmcd` (ok, 20 errors): multirate is not a known function; y is not defined; lowpass is not a known function; filt is not defined; y1 is not defined; filt2 is not defined; y3 is not defined; interpolate is not a known function; resample is not a known function; Y is not defined
- `signal/Response.xmcd` (ok, 19 errors): butter is not a known function; response is not a known function; bandpass is not a known function; lowpass is not a known function; G is not defined; expected a number, got a matrix; convol is not a known function; Y1 is not defined; Y2 is not defined; fftfilt is not a known function; y_f is not defined
- `signal/ScriptFuns.xmcd` (ok, 2 errors): expected ')'
- `signal/Sintr.xmcd` (ok, 9 errors): expected ')'; C1 is not defined; C3 is not defined; C4 is not defined; C6 is not defined
- `signal/Smooth.xmcd` (ok, 8 errors): movavg is not a known function; expsmooth is not a known function; whiten is not a known function; noisy is not defined
- `signal/Spectrum.xmcd` (ok, 7 errors): pspectrum is not a known function; Rp is not defined; cspectrum is not a known function; coherence is not a known function; snr is not a known function
- `signal/stft.xmcd` (ok, 9 errors): stft is not a known function; V_stft is not defined; V_nb is not defined; costaper is not a known function; win is not defined; Vstft2 is not defined
- `signal/timeFreq1.xmcd` (ok, 10 errors): timefreq expects numeric arguments; s_w is not defined; range ends have different units; stft is not a known function; batchirp_stft is not defined
- `signal/timeFreq2.xmcd` (ok, 5 errors): timefreq expects numeric arguments; timecorr expects numeric arguments
- `signal/Twod.xmcd` (ok, 4 errors): twodconvol is not a known function; cfft expects a nonempty vector
- `signal/Walsh.xmcd` (ok, 18 errors): walsh is not a known function; left side of := must be a name or f(x); expected ')'; Wv is not defined; WT is not defined; only vectors and matrices can be indexed; matrix elements must have matching units
- `signal/Wavelets.xmcd` (ok, 7 errors): dwavelet is not a known function; TP is not defined; units don't match: no unit and m⁻²·kg⁻¹·s³·A²; quantize is not a known function; units don't match: no unit and C; idwavelet is not a known function
- `signal/WavIO_SP.xmcd` (ok, 13 errors): GETWAVINFO expects numeric arguments; NumChannels is not defined; SampleRate is not defined; Resolution is not defined; AvgBytesPerSecond is not defined; READWAV expects numeric arguments; expected ')'; WavData is not defined; n is not defined; bad function parameters
- `signal/Windows.xmcd` (ok, 17 errors): triangular is not a known function; hanning is not a known function; Hn is not defined; hamming is not a known function; Hm is not defined; blackman is not a known function; B is not defined; nuttall is not a known function; Nu is not defined; taprect is not a known function; Tr is not defined; gaussian is not a known function; G is a function; call it like G(x); kaiser is not a known function; cheby is not a known function; costaper is not a known function; RC is not defined

## Recommended fixes

- Parser/import: inspect `src/xmcd.rs` and expression dispatch in `src/math.rs`.
- Missing functions and signatures: extend dispatch in `src/math.rs` and domain implementations in `src/math/` (`stats.rs`, `fourier.rs`, `data_io.rs`).
- Data path errors: inspect `resolve_data_path` and IO dispatch in `src/math/data_io.rs`.