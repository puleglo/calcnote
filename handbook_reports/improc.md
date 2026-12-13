# improc Handbook report

Stats: 99 files; 28 clean; 70 error; 1 timeout; 0 crash; 4250 regions; 686 errors.

## Grouped root causes

Errors include parser/import, unresolved names and functions, matrix/index/type mismatches, and numerical failures. The scan records no external data-path category separately.

## Failing file breakdown

- `improc/andor.xmcd` (ok, 7 errors): and is not a known function; binarize is not a known function; or is not a known function
- `improc/art.xmcd` (ok, 13 errors): rnd must not have units; units don't match in comparison: no unit and N; mask2 is not defined; AA is not defined; B is not defined; BB is not defined; CC is not defined; left side of := must be a name or f(x)
- `improc/binquan.xmcd` (ok, 7 errors): binarize is not a known function; READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\part.gif: The image format Gif is not supported; partgray is not defined; binarize2 is not a known function; imquant is not a known function; imquant2 is not a known function
- `improc/Blend.xmcd` (ok, 7 errors): blend is not a known function; READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\brain.gif: The image format Gif is not supported; head is not defined
- `improc/Blur.xmcd` (ok, 13 errors): putregion is not a known function; CFFT expects a nonempty vector; transB is not defined; specB is not defined; Tmat is not defined; letter is not defined; transI is not defined; U is not defined
- `improc/BrainSeg.xmcd` (ok, 10 errors): READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\anat45.pgm: The image format Pnm is not supported; head is not defined; binhead is not defined; binhead2 is not defined; conhead is not defined; brain is not defined; brain2 is not defined; brain3 is not defined
- `improc/canny.xmcd` (ok, 6 errors): canny is not a known function; READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\brain.gif: The image format Gif is not supported; READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\fingerp.gif: The image format Gif is not supported
- `improc/Center.xmcd` (ok, 5 errors): cfft expects a nonempty vector; scale is not a known function; equalize is not a known function; center is not a known function; R is not defined
- `improc/cnvxhull.xmcd` (ok, 7 errors): cnvxhull is not a known function; D1 is not defined; binarize_auto is not a known function; Mbin is not defined; Mcvx is not defined
- `improc/Colmap.xmcd` (ok, 7 errors): M is not defined; READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\jupiter.gif: The image format Gif is not supported; pix is not defined; expected ')'; gray_to_rgb is not a known function
- `improc/Complex.xmcd` (ok, 4 errors): units don't match: F and no unit; M is not defined; units don't match in comparison: F and no unit
- `improc/concomp.xmcd` (ok, 8 errors): concomp is not a known function; binarize is not a known function; cimg is not defined; size is not defined
- `improc/Construc.xmcd` (ok, 17 errors): expected ')'; Unwrap is not a known function; Locate is not a known function; can't multiply 8×6 by 8×6; c_max is a function; call it like c_max(x); ind is not defined; SubP is not defined; Reg is not defined
- `improc/Convol.xmcd` (ok, 8 errors): convolve3 is not a known function; CONV is not defined; convolve5 is not a known function; READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\bear.gif: The image format Gif is not supported; convol2d is not a known function
- `improc/Corn.xmcd` (ok, 18 errors): kirsch is not a known function; binarize_auto is not a known function; B is not defined; kernelMask is not defined; edgeIM is not defined; stressEdges is not defined; bEdges is not defined; n is not defined; p is not defined; count_H is not defined; count_V is not defined
- `improc/correlat.xmcd` (ok, 7 errors): correl2d is not a known function; READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\bear.gif: The image format Gif is not supported; submatrix indices out of range (ORIGIN=0); convol2d is not a known function; CONV is not defined
- `improc/Crisp.xmcd` (ok, 7 errors): orthocrisp is not a known function; orthosmooth5 is not a known function; orthogonal is not defined; diacrisp is not a known function; unicrisp is not a known function; orthocrisp5 is not a known function
- `improc/dct.xmcd` (ok, 7 errors): dct2d is not a known function; Mt is not defined; Mdct is not defined; imhist is not a known function
- `improc/Destripe.xmcd` (ok, 29 errors): expected a number, got a matrix; SI1 is not defined; SI2 is not defined; SI3 is not defined; SI4 is not defined; H1 is not defined; H2 is not defined; H3 is not defined; H4 is not defined; C1 is not defined; C2 is not defined; C3 is not defined; C4 is not defined; imhist is not a known function; only vectors and matrices can be indexed; cpf1 is not defined; LUT is not defined
- `improc/distform.xmcd` (ok, 17 errors): distform is not a known function; dimg is not defined; translate is not a known function; D1dist is not defined; canny is not a known function; sobel is not a known function; E1 is not defined
- `improc/Downsamp.xmcd` (ok, 18 errors): READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\ice.gif: The image format Gif is not supported; M is not defined; imax is not defined; jmax is not defined; i is not defined; xform is not defined; thing is not defined; newimg is not defined; P is not defined; final is not defined
- `improc/Edges.xmcd` (ok, 6 errors): READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\brain.gif: The image format Gif is not supported; R is not defined
- `improc/Equalize.xmcd` (ok, 7 errors): imhist is not a known function; only vectors and matrices can be indexed; equalize is not a known function; Requal is not defined; D is not defined
- `improc/Eroddil.xmcd` (ok, 17 errors): erode4 is not a known function; erode8 is not a known function; binarize is not a known function; G is not defined; dilate4 is not a known function; dilate8 is not a known function; dilate is not a known function; erode is not a known function; e4 is not defined; d8 is not defined
- `improc/Fadein.xmcd` (ok, 9 errors): READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\weederma.tga: The image format Tga is not supported; FRAME is not defined; submatrix indices out of range (ORIGIN=0); WF is not defined
- `improc/Flip.xmcd` (ok, 4 errors): horzflip is not a known function; vertflip is not a known function
- `improc/Funconv.xmcd` (ok, 8 errors): cfft expects a nonempty vector; MT is not defined; output is not defined; f is a function; call it like f(x); DE is not defined; matconv is not a known function; matdeconv is not a known function
- `improc/Gauss.xmcd` (ok, 8 errors): gaussconv is not a known function; G is not defined; f is a function; call it like f(x); gaussf is not defined; I is not defined; G1 is not defined
- `improc/Grad.xmcd` (ok, 4 errors): rowgrad is not a known function; colgrad is not a known function
- `improc/Graymorp.xmcd` (ok, 18 errors): gray_erode is not a known function; M1 is not defined; gray_dilate is not a known function; gray_open is not a known function; gray_close is not a known function
- `improc/Hist.xmcd` (ok, 10 errors): imhist is not a known function; imhist2 is not a known function; expected a number, got a matrix; hist2d is not a known function; READRGB C:\Users\andrei\Calcnote Vault\Handbook\improc\smallwar.gif: The image format Gif is not supported; test is not defined; G is not defined; units don't match: H and no unit
- `improc/Hlsv.xmcd` (ok, 24 errors): rgb_to_hsv is not a known function; rgb_to_hls is not a known function; MAXH is not defined; augment3 is not a known function; HSV is not defined; expected ')'; RGB is not defined; PAL is not defined; threshold is not a known function; rotate90 is not a known function; READRGB C:\Users\andrei\Calcnote Vault\Handbook\improc\strike.tif: The image format Tiff is not supported; rgbimg is not defined; hlsimg is not defined; hsvimg is not defined
- `improc/Hmorph.xmcd` (ok, 4 errors): a is not defined; f is a function; call it like f(x); matconv is not a known function
- `improc/Jupiter.xmcd` (ok, 6 errors): scale is not a known function; medfilt is not a known function; imhist is not a known function; invert is not a known function; f is a function; call it like f(x); sobel is not a known function
- `improc/Laplace.xmcd` (ok, 4 errors): READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\fingerp.gif: The image format Gif is not supported; R is not defined
- `improc/Lserror.xmcd` (ok, 18 errors): addnoise is not a known function; only vectors and matrices can be indexed; ratio is not defined; relerror is not a known function; err is not defined; Q is not defined; imquant is not a known function; MSE is not defined; MSE2 is not defined; SNR is not defined; imsnr is not a known function; SNR0 is not defined
- `improc/Machine.xmcd` (ok, 16 errors): READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\part.gif: The image format Gif is not supported; part is not defined; binpart is not defined; cleanpart is not defined; clabfg is not defined; clabbg is not defined; num_holes is not defined; fea is not defined; hole1 is not defined; hole2 is not defined; hole3 is not defined
- `improc/Maps.xmcd` (ok, 4 errors): f is a function; call it like f(x); levelmap is not a known function
- `improc/Median.xmcd` (ok, 10 errors): addnoise is not a known function; noisy is not defined; noisy2 is not defined; quantfilt is not a known function
- `improc/Medvssm.xmcd` (ok, 15 errors): addnoise is not a known function; noisy is not defined; imhist is not a known function; smooth is not defined; med is not defined; intensity1 is not defined; prewitt is not a known function; clip is not a known function; gnoisy is not defined
- `improc/Moment.xmcd` (ok, 24 errors): moment_invariant is not a known function; P is not defined; translate is not a known function; zoom is not a known function; rotate is not a known function; M1 is not defined; M2 is not defined; M3 is not defined; Φ is not defined; Φ1 is not defined; Φ2 is not defined; Φ3 is not defined
- `improc/Moredge.xmcd` (ok, 4 errors): kirsch is not a known function; robinson3 is not a known function; robinson5 is not a known function; compgrad is not a known function
- `improc/Mormaps.xmcd` (ok, 8 errors): imhist is not a known function; equalize is not a known function; hj is not defined; levelmap is not a known function; binarize is not a known function
- `improc/Noise.xmcd` (ok, 9 errors): addnoise is not a known function; imhist is not a known function; H1 is not defined; hist2d is not a known function; his is not defined
- `improc/ocr.xmcd` (ok, 20 errors): imhist2 is not a known function; hist is not defined; binarize is not a known function; M1 is not defined; concomp is not a known function; Mcomp is not defined; Ccomp is not defined; i is not defined; j is not defined; dist_8 is not defined; dist_M is not defined; mobj is not defined
- `improc/Opencls.xmcd` (ok, 6 errors): close is not a known function; open is not a known function; M1 is not defined; M2 is not defined; Melem is not defined
- `improc/Pcfx.xmcd` (ok, 5 errors): READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\weederma.tga: The image format Tga is not supported; expected ')'; submatrix indices out of range (ORIGIN=0); only vectors and matrices can be indexed
- `improc/Potato.xmcd` (ok, 14 errors): READRGB C:\Users\andrei\Calcnote Vault\Handbook\improc\potato.gif: The image format Gif is not supported; potato is not defined; hue_potato is not defined; bin_potato is not defined; bin_potato1 is not defined; bin_potato2 is not defined; nr is not defined; area is not defined; hue_potato1 is not defined; green_area is not defined; fraction_green_area is not defined
- `improc/Putreg.xmcd` (ok, 1 errors): putregion is not a known function
- `improc/Readwr.xmcd` (ok, 5 errors): READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\planet.ppm: The image format Pnm is not supported; READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\strike.tif: The image format Tiff is not supported; READRGB C:\Users\andrei\Calcnote Vault\Handbook\improc\planet.ppm: The image format Pnm is not supported; READRGB C:\Users\andrei\Calcnote Vault\Handbook\improc\strike.tif: The image format Tiff is not supported; READRAW expects numeric arguments
- `improc/reggrow.xmcd` (ok, 14 errors): reg_grow is not a known function; M1 is not defined; an exponent must not have units; READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\brain.gif: The image format Gif is not supported; head is not defined; T1 is not defined; spoint is not defined; T1s is not defined; T2 is not defined
- `improc/rgbgray.xmcd` (ok, 3 errors): READRGB C:\Users\andrei\Calcnote Vault\Handbook\improc\smallwar.gif: The image format Gif is not supported; rgbimg is not defined; gray_to_rgb is not a known function
- `improc/Rgbtool.xmcd` (ok, 12 errors): READRGB C:\Users\andrei\Calcnote Vault\Handbook\improc\strike.tif: The image format Tiff is not supported; M is not defined; red is not defined; new is not defined; threshold is not a known function; rotate90 is not a known function; subcolor is not a known function; augment3 is not a known function
- `improc/Rotate.xmcd` (ok, 8 errors): rotate90 is not a known function; rotate180 is not a known function; rotate270 is not a known function; rotate is not a known function
- `improc/Scale.xmcd` (ok, 4 errors): scale is not a known function; clip is not a known function; Mclip is not defined
- `improc/Shapefea.xmcd` (ok, 16 errors): READ_IMAGE C:\Users\andrei\Calcnote Vault\Handbook\improc\part.gif: The image format Gif is not supported; M is not defined; Mclean is not defined; Mcomp is not defined; expected ')'; Xcent is not defined; Ycent is not defined; Xvar is not defined; Yvar is not defined; Area is not defined; M1 is not defined
- `improc/Skeleton.xmcd` (ok, 9 errors): thin is not a known function; S1 is not defined; binarize is not a known function; skeleton2 is not a known function
- `improc/Smooth.xmcd` (ok, 9 errors): unismooth is not a known function; addnoise is not a known function; RS is not defined; centsmooth is not a known function; orthosmooth is not a known function; unismooth5 is not a known function; orthosmooth5 is not a known function
- `improc/Spectro.xmcd` (ok, 22 errors): data is not defined; times is not defined; j is not defined; expected ')'; spectra is not defined; sim is not defined; clipSim is not defined; scClSim is not defined; equal is not defined; bsim is not defined
- `improc/Synth.xmcd` (ok, 3 errors): or is not a known function; only vectors and matrices can be indexed; units don't match: H and no unit
- `improc/Thresh.xmcd` (ok, 6 errors): threshold is not a known function; invert is not a known function; READRGB C:\Users\andrei\Calcnote Vault\Handbook\improc\apecolor.gif: The image format Gif is not supported; Q is not defined; Qs is not defined
- `improc/track.xmcd` (ok, 20 errors): reg_grow is not a known function; RM1 is not defined; mask1 is not defined; mask2 is not defined; RM2 is not defined; i is not defined; dist1 is not defined; dist2 is not defined; idx1 is not defined; idx2 is not defined; reg is not defined
- `improc/Translate.xmcd` (ok, 2 errors): translate is not a known function
- `improc/TVColor.xmcd` (ok, 5 errors): READRGB C:\Users\andrei\Calcnote Vault\Handbook\improc\planet.ppm: The image format Pnm is not supported; rgbplan is not defined; yiqplan is not defined; ycbcrplan is not defined
- `improc/Type.xmcd` (ok, 7 errors): putregion is not a known function; scale is not a known function; CFFT expects a nonempty vector; rowgrad is not a known function; colgrad is not a known function; GR is not defined; index -4677 is below ORIGIN (0)
- `improc/Viewer.xmcd` (ok, 8 errors): augment3 is not a known function; READRGB C:\Users\andrei\Calcnote Vault\Handbook\improc\strike.tif: The image format Tiff is not supported; rgbimg is not defined; grayimg is not defined; outcoords is not defined; outmatrix is not defined
- `improc/warp.xmcd` (ok, 12 errors): warp is not a known function; M1 is not defined
- `improc/Wavedemo.xmcd` (ok, 6 errors): expected a number, got a matrix; wave2d is not a known function; Q is not defined; temp is not defined; orthosmooth5 is not a known function; medfilt is not a known function
- `improc/Wavelet.xmcd` (ok, 8 errors): READRGB C:\Users\andrei\Calcnote Vault\Handbook\improc\jupiter2.gif: The image format Gif is not supported; Mfull is not defined; M is not defined; iwave2d is not a known function; Rec is not defined; maxErr is not defined; wavescale is not a known function
- `improc/wiener.xmcd` (timeout, 1 errors): timeout after 15s
- `improc/Zoom.xmcd` (ok, 2 errors): zoom is not a known function

## Recommended fixes

- Parser/import: inspect `src/xmcd.rs` and expression dispatch in `src/math.rs`.
- Missing functions and signatures: extend dispatch in `src/math.rs` and domain implementations in `src/math/` (`stats.rs`, `fourier.rs`, `data_io.rs`).
- Data path errors: inspect `resolve_data_path` and IO dispatch in `src/math/data_io.rs`.