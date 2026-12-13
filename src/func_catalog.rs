//! Reference and insertion templates for the worksheet's built-in functions.

pub struct FuncDoc {
    pub name: &'static str,
    pub category: &'static str,
    pub signature: &'static str,
    pub insert: &'static str,
    pub description: &'static str,
    pub example: &'static str,
}

macro_rules! catalog {
    ($($category:literal => {
        $($name:literal, $args:literal, $insert:literal, $description:literal, $example:literal;)+
    })+) => {
        pub const CATEGORIES: &[&str] = &[$($category),+];
        pub const FUNCTIONS: &[FuncDoc] = &[
            $($(FuncDoc {
                name: $name,
                category: $category,
                signature: concat!($name, "(", $args, ")"),
                insert: concat!($name, "(", $insert, ")"),
                description: $description,
                example: $example,
            },)+)+
        ];
    };
}

catalog! {
    "Image Processing" => {
        "imhist", "M, n", "M, n", "These functions show you the intensity levels in an image, divided into n bins.", "imhist(M, n)";
        "imhist2", "M, n", "M, n", "These functions show you the intensity levels in an image, divided into n bins.", "imhist2(M, n)";
        "hist2d", "M, N, n", "M, N, n", "These functions show you the intensity levels in an image, divided into n bins.", "hist2d(M, N, n)";
        "binarize", "M, thresh", "M, thresh", "These functions allow you to change the number of gray (or color) levels in an image.", "binarize(M, thresh)";
        "binarize2", "M, lowThresh, highThresh, inValue, outValue", "M, lowThresh, highThresh, inValue, outValue", "These functions allow you to change the number of gray (or color) levels in an image.", "binarize2(M, lowThresh, highThresh, inValue, outValue)";
        "binarize_auto", "M", "M", "These functions allow you to change the number of gray (or color) levels in an image.", "binarize_auto(M)";
        "threshold", "M, thresh", "M, thresh", "These functions allow you to discard all of an image's intensity levels below or above a threshold, or to invert them.", "threshold(M, thresh)";
        "addnoise", "M, p, n", "M, p, n", "This function adds random (salt-and-pepper) noise of a given intensity to an existing image.", "addnoise(M, p, n)";
        "scale", "M, min, max", "M, min, max", "These functions scale an image's intensity levels to lie between a minimum and maximum, or truncate them to a minimum and maximum.", "scale(M, min, max)";
        "equalize", "M", "M", "This function performs a histogram equalization.", "equalize(M)";
        "invert", "M", "M", "These functions allow you to discard all of an image's intensity levels below or above a threshold, or to invert them.", "invert(M)";
        "clip", "M, min, max", "M, min, max", "These functions scale an image's intensity levels to lie between a minimum and maximum, or truncate them to a minimum and maximum.", "clip(M, min, max)";
        "levelmap", "M, vec", "M, vec", "These functions map a function of intensity, or a vector of new intensity levels, onto an existing image.", "levelmap(M, vec)";
        "imquant", "M, n", "M, n", "These functions allow you to change the number of gray (or color) levels in an image.", "imquant(M, n)";
        "imquant2", "M, v", "M, v", "These functions allow you to change the number of gray (or color) levels in an image.", "imquant2(M, v)";
        "blend", "M, N", "M, N", "This function combines two images M and Nof the same size, using the formula.", "blend(M, N)";
        "and", "M, N", "M, N", "These functions combine two binary (pixel intensities of 0 and 255 only) images according to the Boolean AND and OR functions.", "and(M, N)";
        "or", "M, N", "M, N", "These functions combine two binary (pixel intensities of 0 and 255 only) images according to the Boolean AND and OR functions.", "or(M, N)";
        "relerror", "M, N", "M, N", "These functions calculate the relative error (squared error ratio), the mean squared error, and the signal-to-noise ratio between two images.", "relerror(M, N)";
        "imsnr", "M, N", "M, N", "These functions calculate the relative error (squared error ratio), the mean squared error, and the signal-to-noise ratio between two images.", "imsnr(M, N)";
        "center", "M", "M", "This function recenters a Fourier-transformed image so that the DC component is in the center.", "center(M)";
        "dct2d", "M", "M", "These functions calculate the 2D discrete cosine transform and the inverse transform, respectively.", "dct2d(M)";
        "idct2d", "M", "M", "These functions calculate the 2D discrete cosine transform and the inverse transform, respectively.", "idct2d(M)";
        "putregion", "M, N, row, col", "M, N, row, col", "This function replaces part of one image with another by inserting a matrix N into M at position (row, col)..", "putregion(M, N, row, col)";
        "translate", "M, rows, cols, fill", "M, rows, cols, fill", "This function allows you to translate, or move, an image within its matrix..", "translate(M, rows, cols, fill)";
        "rotate90", "M", "M", "These functions allow you to rotate an image counterclockwise through a specified angle..", "rotate90(M)";
        "rotate180", "M", "M", "These functions allow you to rotate an image counterclockwise through a specified angle..", "rotate180(M)";
        "rotate270", "M", "M", "These functions allow you to rotate an image counterclockwise through a specified angle..", "rotate270(M)";
        "rotate", "M, angle", "M, angle", "These functions allow you to rotate an image counterclockwise through a specified angle..", "rotate(M, angle)";
        "horzflip", "M", "M", "These functions allow you to flip a whole image.", "horzflip(M)";
        "vertflip", "M", "M", "These functions allow you to flip a whole image.", "vertflip(M)";
        "zoom", "M, rowFactor, colFactor", "M, rowFactor, colFactor", "This function scales an image, with independent scales in the horizontal and vertical dimensions..", "zoom(M, rowFactor, colFactor)";
        "warp", "M, T", "M, T", "This function performs image warping, a geometric transformation akin to projecting an image on a sheet of rubber and then stretching the sheet.", "warp(M, T)";
        "augment3", "R, G, B", "R, G, B", "Apply augment3 to the image.", "augment3(R, G, B)";
        "gray_to_rgb", "M, palette", "M, palette", "These functions convert between grayscale and color in images.", "gray_to_rgb(M, palette)";
        "rgb_to_gray", "M", "M", "These functions convert between grayscale and color in images.", "rgb_to_gray(M)";
        "rgb_to_hsv", "M", "M", "Apply rgb_to_hsv to the image.", "rgb_to_hsv(M)";
        "hsv_to_rgb", "M", "M", "Apply hsv_to_rgb to the image.", "hsv_to_rgb(M)";
        "rgb_to_hls", "M", "M", "Apply rgb_to_hls to the image.", "rgb_to_hls(M)";
        "hls_to_rgb", "M", "M", "Apply hls_to_rgb to the image.", "hls_to_rgb(M)";
        "convol2d", "M, K", "M, K", "These functions perform the convolution of a square kernel of specified size with the image matrix M.", "convol2d(M, K)";
        "convolve3", "M, K", "M, K", "These functions perform the convolution of a square kernel of specified size with the image matrix M.", "convolve3(M, K)";
        "convolve5", "M, K", "M, K", "These functions perform the convolution of a square kernel of specified size with the image matrix M.", "convolve5(M, K)";
        "matconv", "M, K", "M, K", "These functions convolve, or deconvolve, an image with a function, f, or mask, E, by multiplying the two together in spatial frequency (the Fourier transform domain).", "matconv(M, K)";
        "matdeconv", "M, K, tol", "M, K, tol", "These functions convolve, or deconvolve, an image with a function, f, or mask, E, by multiplying the two together in spatial frequency (the Fourier transform domain).", "matdeconv(M, K, tol)";
        "gaussconv", "M, sigma", "M, sigma", "These functions convolve (or deconvolve) an image with a Gaussian kernel with half-widths.", "gaussconv(M, sigma)";
        "orthosmooth5", "M", "M", "These functions perform the convolution of a specified smoothing kernel with an image matrix M.", "orthosmooth5(M)";
        "unismooth", "M", "M", "These functions perform the convolution of a specified smoothing kernel with an image matrix M.", "unismooth(M)";
        "unismooth5", "M", "M", "These functions perform the convolution of a specified smoothing kernel with an image matrix M.", "unismooth5(M)";
        "orthocrisp", "M", "M", "These functions perform the convolution of a specific crisping kernel with an image matrix M.", "orthocrisp(M)";
        "orthocrisp5", "M", "M", "These functions perform the convolution of a specific crisping kernel with an image matrix M.", "orthocrisp5(M)";
        "diacrisp", "M", "M", "These functions perform the convolution of a specific crisping kernel with an image matrix M.", "diacrisp(M)";
        "unicrisp", "M", "M", "These functions perform the convolution of a specific crisping kernel with an image matrix M.", "unicrisp(M)";
        "wiener2d", "M, rows, cols", "M, rows, cols", "This function performs pixel-by-pixel 2D adaptive Wiener filtering.", "wiener2d(M, rows, cols)";
        "medfilt", "M", "M", "Apply medfilt to the image.", "medfilt(M)";
        "quantfilt", "M, K, q", "M, K, q", "Apply quantfilt to the image.", "quantfilt(M, K, q)";
        "sobel", "M", "M", "These functions detect edges in an image, M, by convolving various kernels in sequence over the matrix.", "sobel(M)";
        "prewitt", "M", "M", "These functions detect edges in an image, M, by convolving various kernels in sequence over the matrix.", "prewitt(M)";
        "kirsch", "M", "M", "These functions detect edges in image M by convolving eight kernels in sequence over the matrix and then comparing the results.", "kirsch(M)";
        "robinson3", "M", "M", "These functions detect edges in image M by convolving eight kernels in sequence over the matrix and then comparing the results.", "robinson3(M)";
        "robinson5", "M", "M", "These functions detect edges in image M by convolving eight kernels in sequence over the matrix and then comparing the results.", "robinson5(M)";
        "rowgrad", "M", "M", "These functions find the row and column gradients of an image, M, resulting in a horizontally or vertically selective edge detection.", "rowgrad(M)";
        "colgrad", "M", "M", "These functions find the row and column gradients of an image, M, resulting in a horizontally or vertically selective edge detection.", "colgrad(M)";
        "compgrad", "M", "M", "These functions detect edges in image M by convolving eight kernels in sequence over the matrix and then comparing the results.", "compgrad(M)";
        "canny", "M, sigma, low, high", "M, sigma, low, high", "This function uses Canny's algorithm for detecting edges in an image.", "canny(M, sigma, low, high)";
        "erode", "M, K, rowOrigin, colOrigin, threshold", "M, K, rowOrigin, colOrigin, threshold", "These functions perform erosion or dilation, wearing away or adding to the edges of an image.", "erode(M, K, rowOrigin, colOrigin, threshold)";
        "dilate", "M, K, rowOrigin, colOrigin, threshold", "M, K, rowOrigin, colOrigin, threshold", "These functions perform erosion or dilation, wearing away or adding to the edges of an image.", "dilate(M, K, rowOrigin, colOrigin, threshold)";
        "erode4", "M, threshold", "M, threshold", "These functions perform erosion or dilation, wearing away or adding to the edges of an image.", "erode4(M, threshold)";
        "erode8", "M, threshold", "M, threshold", "These functions perform erosion or dilation, wearing away or adding to the edges of an image.", "erode8(M, threshold)";
        "dilate4", "M, threshold", "M, threshold", "These functions perform erosion or dilation, wearing away or adding to the edges of an image.", "dilate4(M, threshold)";
        "dilate8", "M, threshold", "M, threshold", "These functions perform erosion or dilation, wearing away or adding to the edges of an image.", "dilate8(M, threshold)";
        "gray_erode", "M, K, rowOrigin, colOrigin", "M, K, rowOrigin, colOrigin", "Apply gray_erode to the image.", "gray_erode(M, K, rowOrigin, colOrigin)";
        "gray_dilate", "M, K, rowOrigin, colOrigin", "M, K, rowOrigin, colOrigin", "Apply gray_dilate to the image.", "gray_dilate(M, K, rowOrigin, colOrigin)";
        "gray_open", "M, K", "M, K", "Apply gray_open to the image.", "gray_open(M, K)";
        "gray_close", "M, K", "M, K", "Apply gray_close to the image.", "gray_close(M, K)";
        "open", "M, K, threshold", "M, K, threshold", "These functions perform binary morphological opening and closing.", "open(M, K, threshold)";
        "close", "M, K, threshold", "M, K, threshold", "These functions perform binary morphological opening and closing.", "close(M, K, threshold)";
        "concomp", "M, connectivity, fg", "M, connectivity, fg", "This function performs connected component labeling of an image.", "concomp(M, connectivity, fg)";
        "distform", "M, fg", "M, fg", "This function performs a Euclidean distance transform of a binary image.", "distform(M, fg)";
        "reg_grow", "M, row, col, tolerance", "M, row, col, tolerance", "This function divides an image into several homogenous connected regions using a region-growing algorithm.", "reg_grow(M, row, col, tolerance)";
        "thin", "M, fg", "M, fg", "These functions transform objects in an image into a set of lines that run roughly down the center of each object.", "thin(M, fg)";
        "skeleton2", "M, fg", "M, fg", "These functions transform objects in an image into a set of lines that run roughly down the center of each object.", "skeleton2(M, fg)";
        "cnvxhull", "M, fg", "M, fg", "This function computes the convex hull of an image.", "cnvxhull(M, fg)";
        "moment_invariant", "M", "M", "This function computes seven invariant spatial moments for an image M.", "moment_invariant(M)";
    }

    "Data Analysis" => {
        "predict", "v, m, n", "v, m, n", "Burg linear prediction of n future samples using order m.", "predict(v, m, n)";
        "rationalint", "vx, vy, x", "vx, vy, x", "Balanced rational interpolation; returns [value; error estimate].", "rationalint(vx, vy, x)";
        "Thielecoeff", "vx, vy", "vx, vy", "Reciprocal difference coefficients for a Thiele continued fraction.", "Thielecoeff(vx, vy)";
        "Rank", "v", "v", "One-based average ranks, with averaged ties.", "Rank(v)";
        "order", "v", "v", "Stable sorted indices using ORIGIN.", "order(v)";
        "stderr", "vx, vy", "vx, vy", "Residual standard error of a least squares straight line.", "stderr(vx, vy)";
        "percentile", "v, p", "v, p", "Linearly interpolated quantile with probability p in [0,1].", "percentile(v, p)";
        "polyint", "vx, vy, x", "vx, vy, x", "Neville polynomial interpolation; returns [value; error estimate].", "polyint(vx, vy, x)";
        "polyiter", "vx, vy, x, N, e", "vx, vy, x, N, e", "Iterated interpolation; returns [converged; degree; value].", "polyiter(vx, vy, x, N, e)";
        "polycoeff", "vx, vy", "vx, vy", "Interpolating polynomial coefficients in ascending powers.", "polycoeff(vx, vy)";
        "bspline", "vx, vy, u, d", "vx, vy, u, d", "Least squares B-spline model for interp with supplied knots.", "bspline(vx, vy, u, d)";
        "Spline2", "vx, vy, d", "vx, vy, d", "B-spline model for interp with automatically spaced knots.", "Spline2(vx, vy, d)";
        "trim", "v, indices", "v, indices", "Remove entries at the supplied ORIGIN-based indices.", "trim(v, indices)";
        "Scale", "M, min, max", "M, min, max", "Rescale a real matrix to the requested range.", "Scale(M, min, max)";
        "VSmooth", "v, w", "v, w", "Centered moving averages with scalar or per-sample window widths.", "VSmooth(v, w)";
        "Spear", "vx, vy", "vx, vy", "Rank correlation statistics: D, z, p(D), rho, p(rho).", "Spear(vx, vy)";
        "kendltau2", "T", "T", "Contingency table Kendall tau, normal statistic and probability.", "kendltau2(T)";
        "contingtbl", "T", "T", "Chi-square, degrees of freedom, probability, Cramer V and contingency coefficient.", "contingtbl(T)";
        "localmin", "vx, vy, g", "vx, vy, g", "Strict local minima as rows [x, y], with g neighbors on each side.", "localmin(vx, vy, g)";
        "localmax", "vx, vy, g", "vx, vy, g", "Strict local maxima as rows [x, y], with g neighbors on each side.", "localmax(vx, vy, g)";
        "medfit", "vx, vy", "vx, vy", "Median-median line intercept and slope.", "medfit(vx, vy)";
        "loess", "vx, vy, span", "vx, vy, span", "Tricube local linear smoothing model for interp.", "loess(vx, vy, span)";
        "supsmooth", "vx, vy", "vx, vy", "Local linear smoothing with cross-validated span selection.", "supsmooth(vx, vy)";
        "Grubbs", "v, alpha", "v, alpha", "Outlier candidate rows [index, statistic, excess over critical value].", "Grubbs(v, alpha)";
        "Bicubic2D", "vx, vy, Z, x, y", "vx, vy, Z, x, y", "Tensor cubic interpolation on a rectangular grid.", "Bicubic2D(vx, vy, Z, x, y)";
        "rationalfit", "vx, vy, conf, m, n", "vx, vy, conf, m, n", "Rational least squares coefficients with lower and upper confidence limits.", "rationalfit(vx, vy, conf, m, n)";
        "rationalfitnp", "vx, vy, conf, m, n", "vx, vy, conf, m, n", "Rational fit with a denominator pole check over the data range.", "rationalfitnp(vx, vy, conf, m, n)";
    }

    "Signal Processing" => {
        "hanning", "n", "n", "Hanning window.", "hanning(n)";
        "hamming", "n", "n", "Hamming window.", "hamming(n)";
        "blackman", "n", "n", "Blackman window.", "blackman(n)";
        "bartlett", "n", "n", "Bartlett window.", "bartlett(n)";
        "nuttall", "n", "n", "Nuttall window.", "nuttall(n)";
        "triangular", "n", "n", "Triangular window.", "triangular(n)";
        "taprect", "n", "n", "Taprect window.", "taprect(n)";
        "butter", "n", "n", "Butter filter design; frequencies are cycles per sample.", "butter(n)";
        "whiten", "n", "n", "Uniform white noise in [-1, 1].", "whiten(n)";
        "gaussn", "n", "n", "Standard normal white noise.", "gaussn(n)";
        "costaper", "n, a", "n, a", "Costaper window.", "costaper(n, a)";
        "kaiser", "n, a", "n, a", "Kaiser window.", "kaiser(n, a)";
        "gaussian", "n, a", "n, a", "Gaussian window.", "gaussian(n, a)";
        "lowpass", "f, n [, w]", "f, n", "Lowpass filter design; frequencies are cycles per sample.", "lowpass(f, n)";
        "highpass", "f, n [, w]", "f, n", "Highpass filter design; frequencies are cycles per sample.", "highpass(f, n)";
        "bandpass", "f1, f2, n [, w]", "f1, f2, n", "Bandpass filter design; frequencies are cycles per sample.", "bandpass(f1, f2, n)";
        "bandstop", "f1, f2, n [, w]", "f1, f2, n", "Bandstop filter design; frequencies are cycles per sample.", "bandstop(f1, f2, n)";
        "response", "x, h, n", "x, h, n", "Zero-state FIR or cascaded IIR response of length n.", "response(x, h, n)";
        "gain", "C, f", "C, f", "Complex filter gain at frequencies in cycles per sample.", "gain(C, f)";
        "fftfilt", "x, h [, n]", "x, h", "Filter a signal with an FIR impulse response.", "fftfilt(x, h)";
        "movavg", "x, n", "x, n", "Causal moving average over n samples.", "movavg(x, n)";
        "quantize", "x, n", "x, n", "Quantize a real array to n equally spaced levels between its extrema.", "quantize(x, n)";
        "interpolate", "x, n", "x, n", "Upsample by n with a windowed sinc interpolation filter.", "interpolate(x, n)";
        "burg", "x, n", "x, n", "Burg autoregressive coefficients, including the leading one.", "burg(x, n)";
        "recenter", "x", "x", "Rotate zero lag to the center of a vector.", "recenter(x)";
        "dht", "x", "x", "Discrete Hartley transform.", "dht(x)";
        "idht", "x", "x", "Inverse discrete Hartley transform.", "idht(x)";
        "ccepstrum", "x", "x", "Inverse FFT of the unwrapped complex logarithm of the spectrum.", "ccepstrum(x)";
        "cheby1", "n, r", "n, r", "Cheby1 filter design; frequencies are cycles per sample.", "cheby1(n, r)";
        "cheby2", "n, s, a", "n, s, a", "Cheby2 filter design; frequencies are cycles per sample.", "cheby2(n, s, a)";
        "bessel", "n [, s]", "n", "Bessel filter design; frequencies are cycles per sample.", "bessel(n)";
        "iirlow", "C, f", "C, f", "Iirlow filter design; frequencies are cycles per sample.", "iirlow(C, f)";
        "iirhigh", "C, f", "C, f", "Iirhigh filter design; frequencies are cycles per sample.", "iirhigh(C, f)";
        "iirpass", "C, f1, f2", "C, f1, f2", "Iirpass filter design; frequencies are cycles per sample.", "iirpass(C, f1, f2)";
        "iirstop", "C, f1, f2", "C, f1, f2", "Iirstop filter design; frequencies are cycles per sample.", "iirstop(C, f1, f2)";
        "convol", "x, y", "x, y", "Convol filter design; frequencies are cycles per sample.", "convol(x, y)";
        "lcorr", "x, y", "x, y", "Normalized covariance at nonnegative lags for equal real vectors.", "lcorr(x, y)";
        "correl", "x, y", "x, y", "Linear correlation with zero lag first.", "correl(x, y)";
        "covar", "x, y", "x, y", "Linear correlation after subtracting the input means.", "covar(x, y)";
        "twodconvol", "A, B", "A, B", "Twodconvol filter design; frequencies are cycles per sample.", "twodconvol(A, B)";
        "correl2d", "A, B", "A, B", "Correl2d filter design; frequencies are cycles per sample.", "correl2d(A, B)";
        "walsh", "n, k", "n, k", "Walsh basis vector of length 2^n, for order n from 0 to 12.", "walsh(n, k)";
        "stft", "v [, n, s, w]", "v", "Short-time Fourier transform; columns are frames. Defaults: n=64, s=n/2.", "stft(v)";
        "pspectrum", "x, n, r [, w]", "x, n, r", "Averaged periodogram from n subdivisions with overlap fraction r.", "pspectrum(x, n, r)";
        "multirate", "x, n, m [, f]", "x, n, m", "Resample by interpolation factor n and decimation factor m.", "multirate(x, n, m)";
    }
    "Trigonometry" => {
        "sin", "x", "‸", "Синус угла x в радианах.", "sin(π/6)";
        "cos", "x", "‸", "Косинус угла x в радианах.", "cos(π/3)";
        "tan", "x", "‸", "Тангенс угла x в радианах.", "tan(π/4)";
        "cot", "x", "‸", "Котангенс угла x в радианах.", "cot(π/4)";
        "sec", "x", "‸", "Величина, обратная косинусу угла x.", "sec(π/3)";
        "csc", "x", "‸", "Величина, обратная синусу угла x.", "csc(π/6)";
        "asin", "x", "‸", "Арксинус числа x от −1 до 1 в радианах.", "asin(0.5)";
        "acos", "x", "‸", "Арккосинус числа x от −1 до 1 в радианах.", "acos(0.5)";
        "atan", "x", "‸", "Арктангенс числа x в радианах.", "atan(1)";
        "atan2", "x, y", "‸, y", "Угол от положительной оси x до точки (x, y) в диапазоне от −π до π.", "atan2(1, -1)";
        "acot", "x", "‸", "Арктангенс 1/x в радианах. При x = 0 возвращает π/2.", "acot(1)";
        "asec", "x", "‸", "Арккосинус 1/x в радианах при |x| ≥ 1.", "asec(2)";
        "acsc", "x", "‸", "Арксинус 1/x в радианах при |x| ≥ 1.", "acsc(2)";
        "sinc", "x", "‸", "Отношение sin(x)/x. При x = 0 возвращает 1.", "sinc(0)";
        "angle", "x, y", "‸, y", "Угол от положительной оси x до точки (x, y) в диапазоне [0, 2π).", "angle(1, -1)";
    }
    "Hyperbolic" => {
        "sinh", "x", "‸", "Гиперболический синус числа x.", "sinh(1)";
        "cosh", "x", "‸", "Гиперболический косинус числа x.", "cosh(1)";
        "tanh", "x", "‸", "Гиперболический тангенс числа x.", "tanh(1)";
        "coth", "x", "‸", "Величина, обратная гиперболическому тангенсу x.", "coth(1)";
        "sech", "x", "‸", "Величина, обратная гиперболическому косинусу x.", "sech(1)";
        "csch", "x", "‸", "Величина, обратная гиперболическому синусу x.", "csch(1)";
        "asinh", "x", "‸", "Обратный гиперболический синус числа x.", "asinh(1)";
        "acosh", "x", "‸", "Обратный гиперболический косинус при x ≥ 1.", "acosh(2)";
        "atanh", "x", "‸", "Обратный гиперболический тангенс при |x| < 1.", "atanh(0.5)";
        "acoth", "x", "‸", "Обратный гиперболический котангенс при |x| > 1.", "acoth(2)";
        "asech", "x", "‸", "Обратный гиперболический секанс при 0 < x ≤ 1.", "asech(0.5)";
        "acsch", "x", "‸", "Обратный гиперболический косеканс при x ≠ 0.", "acsch(2)";
    }
    "Log & Powers" => {
        "exp", "x", "‸", "Возводит число e в степень x.", "exp(1)";
        "ln", "x", "‸", "Натуральный логарифм положительного числа x.", "ln(2)";
        "log", "x [, base]", "‸", "Логарифм x по основанию base, по умолчанию 10.", "log(8, 2)";
        "sqrt", "x", "‸", "Квадратный корень из x.", "sqrt(25)";
        "nthroot", "n, x", "‸, x", "Корень степени n из x. Для отрицательного x можно взять нечётный целый корень.", "nthroot(3, -8)";
        "abs", "x", "‸", "Абсолютная величина x. Для массива применяется поэлементно.", "abs(-3)";
        "sign", "x", "‸", "Возвращает −1, 0 или 1 в зависимости от знака x.", "sign(-5)";
    }
    "Rounding & Number Theory" => {
        "round", "x [, digits]", "‸", "Округляет x до указанного числа десятичных знаков, по умолчанию до целого.", "round(3.14159, 2)";
        "Round", "x [, step]", "‸, step", "Округляет x до ближайшего кратного шагу step. Без шага округляет до целого.", "Round(12 m, 5 m)";
        "ceil", "x", "‸", "Округляет x вверх до целого.", "ceil(-2.7)";
        "Ceil", "x, step", "‸, step", "Округляет отношение x/step вверх и умножает результат на step.", "Ceil(12 m, 5 m)";
        "floor", "x", "‸", "Округляет x вниз до целого.", "floor(-2.7)";
        "Floor", "x, step", "‸, step", "Округляет отношение x/step вниз и умножает результат на step.", "Floor(12 m, 5 m)";
        "trunc", "x", "‸", "Отбрасывает дробную часть x, округляя к нулю.", "trunc(-2.7)";
        "Trunc", "x, step", "‸, step", "Отбрасывает дробную часть x/step и умножает результат на step.", "Trunc(-12 m, 5 m)";
        "mod", "x, y", "‸, y", "Остаток от деления x на ненулевое y с теми же единицами.", "mod(17, 5)";
        "gcd", "a [, b, …]", "‸, b", "Наибольший общий делитель целых чисел.", "gcd(12, 18, 30)";
        "lcm", "a [, b, …]", "‸, b", "Наименьшее общее кратное целых чисел.", "lcm(4, 6, 10)";
        "combin", "n, k", "‸, k", "Количество способов выбрать k элементов из n без учёта порядка.", "combin(5, 2)";
        "permut", "n, k", "‸, k", "Количество способов выбрать и упорядочить k элементов из n.", "permut(5, 2)";
    }
    "Vectors & Matrices" => {
        "rows", "M", "‸", "Число строк матрицы M.", "rows([1, 2; 3, 4])";
        "cols", "M", "‸", "Число столбцов матрицы M.", "cols([1, 2; 3, 4])";
        "length", "v", "‸", "Количество элементов массива v.", "length([3; 5; 7])";
        "last", "v", "‸", "Индекс последнего элемента вектора v с учётом ORIGIN.", "last([3; 5; 7])";
        "col", "M, j", "‸, j", "Возвращает столбец матрицы M с индексом j с учётом ORIGIN.", "col([1, 2; 3, 4], 0)";
        "diag", "A", "‸", "Строит диагональную матрицу из вектора или извлекает диагональ матрицы.", "diag([2; 3; 4])";
        "identity", "n", "‸", "Строит единичную матрицу размера n × n.", "identity(3)";
        "matrix", "m, n, f", "‸, n, f", "Строит матрицу из m строк и n столбцов, вычисляя f(i, j) для индексов с учётом ORIGIN.", "f(i, j) := i + j\nmatrix(2, 3, f)";
        "augment", "A, B [, …]", "‸, B", "Соединяет матрицы по горизонтали. Число строк должно совпадать.", "augment([1; 2], [3; 4])";
        "stack", "A, B [, …]", "‸, B", "Соединяет матрицы по вертикали. Число столбцов должно совпадать.", "stack([1, 2], [3, 4])";
        "submatrix", "M, r0, r1, c0, c1", "‸, r0, r1, c0, c1", "Выбирает строки от r0 до r1 и столбцы от c0 до c1 включительно, с учётом ORIGIN.", "submatrix([1, 2; 3, 4], 0, 1, 0, 0)";
        "transpose", "M", "‸", "Меняет местами строки и столбцы матрицы M.", "transpose([1; 2; 3])";
        "tr", "M", "‸", "След квадратной матрицы M, то есть сумма её диагональных элементов.", "tr([1, 2; 3, 4])";
        "det", "M", "‸", "Определитель квадратной матрицы M.", "det([1, 2; 3, 4])";
        "inv", "M", "‸", "Обратная матрица для невырожденной квадратной матрицы M.", "inv([2, 0; 0, 4])";
        "dot", "a, b", "‸, b", "Скалярное произведение массивов с одинаковым количеством элементов.", "dot([1; 2], [3; 4])";
        "cross", "a, b", "‸, b", "Векторное произведение двух трёхмерных векторов.", "cross([1; 0; 0], [0; 1; 0])";
        "norm", "A", "‸", "Квадратный корень из суммы квадратов элементов массива A.", "norm([3; 4])";
        "norm1", "M", "‸", "Максимальная сумма модулей элементов по столбцам матрицы.", "norm1([1, -2; 3, 4])";
        "norm2", "M", "‸", "Спектральная норма матрицы M, равная её наибольшему сингулярному числу.", "norm2([3, 0; 0, 4])";
        "norme", "M", "‸", "Норма Фробениуса матрицы M, равная квадратному корню из суммы квадратов элементов.", "norme([1, 2; 3, 4])";
        "normi", "M", "‸", "Максимальная сумма модулей элементов по строкам матрицы.", "normi([1, -2; 3, 4])";
        "max", "a [, b, …]", "‸", "Наибольший элемент среди переданных чисел или массивов.", "max([2; 7; 3])";
        "min", "a [, b, …]", "‸", "Наименьший элемент среди переданных чисел или массивов.", "min(6, 2, 9)";
        "sum", "a [, b, …]", "‸", "Суммирует числа или элементы массивов. В форме sum(expr, i, lo, hi) суммирует expr по i от lo до hi.", "sum(i^2, i, 1, 4)";
        "prod", "a [, b, …]", "‸", "Перемножает числа или элементы массивов. В форме prod(expr, i, lo, hi) вычисляет произведение expr по i от lo до hi.", "prod([2; 3; 4])";
        "linspace", "a, b, n", "‸, b, n", "Вектор из n равномерно распределённых точек от a до b включительно.", "linspace(0, 1, 5)";
        "logspace", "a, b, n", "‸, b, n", "Вектор из n значений 10 в степенях, равномерно распределённых от a до b.", "logspace(0, 2, 3)";
    }
    "Linear Algebra" => {
        "lsolve", "A, B", "‸, B", "Решает систему A·X = B для квадратной A и одного или нескольких столбцов правой части B.", "lsolve([2, 0; 0, 4], [6; 8])";
        "lu", "A", "‸", "Возвращает расположенные рядом блоки P, L и U разложения P·A = L·U.", "lu([0, 2; 3, 4])";
        "qr", "A", "‸", "Возвращает расположенные рядом блоки Q и R разложения A = Q·R.", "qr([1, 2; 3, 4])";
        "cholesky", "A", "‸", "Возвращает нижний треугольный множитель Холецкого симметричной положительно определённой матрицы.", "cholesky([4, 2; 2, 3])";
        "eigenvals", "A", "‸", "Sorted eigenvalues of a real or complex square matrix (real part, then imaginary part).", "eigenvals([0, -1; 1, 0])";
        "eigenvecs", "A", "‸", "Real or complex eigenvectors as columns, in the same order as eigenvals(A).", "eigenvecs([0, -1; 1, 0])";
        "rank", "A", "‸", "Численный ранг матрицы A, то есть число линейно независимых строк или столбцов.", "rank([1, 2; 2, 4])";
        "rref", "A", "‸", "Приведённая ступенчатая форма матрицы A.", "rref([1, 2; 2, 4])";
        "cond1", "A", "‸", "Число обусловленности A по норме максимальной суммы модулей в столбце.", "cond1([1, 0; 0, 4])";
        "cond2", "A", "‸", "Отношение наибольшего сингулярного числа матрицы A к наименьшему.", "cond2([1, 0; 0, 4])";
        "conde", "A", "‸", "Число обусловленности A по норме Фробениуса.", "conde([1, 0; 0, 4])";
        "condi", "A", "‸", "Число обусловленности A по норме максимальной суммы модулей в строке.", "condi([1, 0; 0, 4])";
        "svds", "A", "‸", "Singular values in descending order (column vector), with the units of A.", "svds([3, 0; 0, 4])";
        "svd", "A", "‸", "Thin SVD of dimensionless real or complex A (m by n): stacked [U; S; V], with k=min(m,n) columns and m+k+n rows. U is m by k, S is k by k diagonal, V is n by k. A=U*S*conjugate(transpose(V)).", "svd([1, 2; 3, 4; 5, 6])";
        "geninv", "A", "‸", "Псевдообратная матрица Мура — Пенроуза для A.", "geninv([1, 2; 2, 4])";
    }
    "Interpolation & Fitting" => {
        "linterp", "vx, vy, x", "‸, vy, x", "Линейная интерполяция значений vy на возрастающих узлах vx в точках x.", "linterp([0; 1; 2], [0; 2; 4], 1.5)";
        "cspline", "vx, vy", "‸, vy", "Готовит кубический сплайн с кубическими условиями на концах для вызова interp. Узлы vx должны возрастать.", "cspline([0; 1; 2; 3], [0; 1; 4; 9])";
        "lspline", "vx, vy", "‸, vy", "Готовит кубический сплайн с нулевой кривизной на концах для interp. Узлы vx должны возрастать.", "lspline([0; 1; 2], [0; 1; 4])";
        "pspline", "vx, vy", "‸, vy", "Готовит кубический сплайн с параболическими условиями на концах для interp. Узлы vx должны возрастать.", "pspline([0; 1; 2], [0; 1; 4])";
        "interp", "model, vx, vy, x", "‸, vx, vy, x", "Вычисляет сплайн или полиномиальную регрессию в точках x, используя модель и исходные векторы vx и vy.", "vx := [0; 1; 2; 3]\nvy := [0; 1; 4; 9]\ninterp(cspline(vx, vy), vx, vy, 2.5)";
        "line", "vx, vy", "‸, vy", "Возвращает свободный член и наклон прямой, аппроксимирующей пары (vx, vy) методом наименьших квадратов.", "line([1; 2; 3], [3; 5; 7])";
        "slope", "vx, vy", "‸, vy", "Угловой коэффициент линейной регрессии по парам (vx, vy).", "slope([1; 2; 3], [3; 5; 7])";
        "intercept", "vx, vy", "‸, vy", "Свободный член линейной регрессии по парам (vx, vy).", "intercept([1; 2; 3], [3; 5; 7])";
        "regress", "vx, vy, degree", "‸, vy, degree", "Строит модель полиномиальной регрессии степени degree для interp.", "regress([0; 1; 2; 3], [0; 1; 4; 9], 2)";
        "linfit", "vx, vy, f", "‸, vy, f", "Находит коэффициенты линейной комбинации базисных функций. f(x) должна возвращать столбец значений базиса.", "f(x) := [1; x]\nlinfit([0; 1; 2], [1; 3; 5], f)";
        "expfit", "vx, vy [, guess]", "‸, vy", "Подбирает коэффициенты [a; b; c] модели a·exp(b·x) + c. В guess можно задать начальные значения.", "expfit([0; 1; 2], [2; 3; 5], [1; ln(2); 1])";
        "pwrfit", "vx, vy [, guess]", "‸, vy", "Подбирает коэффициенты [a; b; c] модели a·x^b + c. В guess можно задать начальные значения.", "pwrfit([1; 2; 3], [2; 5; 10], [1; 2; 1])";
        "lnfit", "vx, vy [, guess]", "‸, vy", "Подбирает коэффициенты [a; b; c] модели a·ln(x + b) + c. В guess можно задать начальные значения.", "lnfit([1; 2; 4], [1; 1 + ln(2); 1 + ln(4)], [1; 0; 1])";
        "ksmooth", "vx, vy, bandwidth", "‸, vy, bandwidth", "Сглаживает vy в точках vx гауссовым ядром с положительной шириной bandwidth.", "ksmooth([0; 1; 2], [0; 4; 0], 0.5)";
        "medsmooth", "vy, window", "‸, window", "Сглаживает вектор vy скользящей медианой. Размер окна window должен быть нечётным.", "medsmooth([1; 2; 20; 3; 4], 3)";
    }
    "Statistics" => {
        "mode", "data", "‸", "Возвращает самое частое значение. При равной частоте выбирает наименьшее из этих значений.", "mode([1; 3; 3; 4])";
        "hist", "bins, data", "‸, data", "Подсчитывает частоты. bins — число равных интервалов или вектор их границ.", "hist(3, [0; 1; 1; 2; 3])";
        "histogram", "bins, data", "‸, data", "Возвращает два столбца с серединами интервалов и их частотами.", "histogram([0; 2; 5], [0; 1; 2; 3])";
        "mean", "a [, b, …]", "‸", "Среднее арифметическое чисел или элементов массивов.", "mean([2; 4; 6])";
        "median", "a [, b, …]", "‸", "Медиана чисел или элементов массивов.", "median(1, 10, 4)";
        "gmean", "v", "‸", "Среднее геометрическое положительных элементов вектора v.", "gmean([2; 8])";
        "hmean", "v", "‸", "Среднее гармоническое ненулевых элементов вектора v.", "hmean([2; 6])";
        "stdev", "a [, b, …]", "‸", "Стандартное отклонение генеральной совокупности с делением на N.", "stdev([2; 4; 6])";
        "Stdev", "a [, b, …]", "‸", "Выборочное стандартное отклонение с делением на N−1.", "Stdev([2; 4; 6])";
        "var", "a [, b, …]", "‸", "Дисперсия генеральной совокупности с делением на N.", "var([2; 4; 6])";
        "Var", "a [, b, …]", "‸", "Выборочная дисперсия с делением на N−1.", "Var([2; 4; 6])";
        "skew", "v", "‸", "Скорректированный выборочный коэффициент асимметрии вектора из трёх или более элементов.", "skew([1; 2; 3; 8])";
        "kurt", "v", "‸", "Скорректированный выборочный эксцесс вектора из четырёх или более элементов.", "kurt([1; 2; 3; 8])";
        "corr", "vx, vy", "‸, vy", "Коэффициент корреляции Пирсона между двумя непостоянными векторами одинаковой длины.", "corr([1; 2; 3], [2; 4; 6])";
        "cvar", "vx, vy", "‸, vy", "Ковариация пар (vx, vy) с делением на N.", "cvar([1; 2; 3], [2; 4; 6])";
    }
    "Fourier Transforms" => {
        "fft", "v", "‸", "Возвращает половину спектра вещественного вектора длины N = 2ᵐ. Использует положительный знак фазы и деление на √N.", "fft([0; 1; 0; -1])";
        "ifft", "u", "‸", "Восстанавливает вещественный вектор по половине спектра, полученной через fft.", "ifft(fft([0; 1; 0; -1]))";
        "FFT", "v", "‸", "Возвращает половину спектра вещественного вектора длины N = 2ᵐ. Использует отрицательный знак фазы и деление на N.", "FFT([0; 1; 0; -1])";
        "IFFT", "u", "‸", "Восстанавливает вещественный вектор по половине спектра, полученной через FFT.", "IFFT(FFT([0; 1; 0; -1]))";
        "cfft", "v", "‸", "Преобразует комплексный вектор любой длины N с положительным знаком фазы и делением на √N.", "cfft([1; 2i; 3])";
        "icfft", "u", "‸", "Обращает cfft с отрицательным знаком фазы и делением на √N.", "icfft(cfft([1; 2i; 3]))";
        "CFFT", "v", "‸", "Преобразует комплексный вектор любой длины N с отрицательным знаком фазы и делением на N.", "CFFT([1; 2i; 3])";
        "ICFFT", "u", "‸", "Обращает CFFT с положительным знаком фазы и без дополнительного деления.", "ICFFT(CFFT([1; 2i; 3]))";
    }
    "Special & Bessel" => {
        "Γ", "x", "‸", "Гамма-функция Эйлера. Для положительного целого x она равна (x − 1)!.", "Γ(5)";
        "lnΓ", "x", "‸", "Натуральный логарифм гамма-функции для положительного x.", "lnΓ(5)";
        "gammaln", "x", "‸", "Другое имя lnΓ для натурального логарифма гамма-функции.", "gammaln(5)";
        "ln0", "x", "‸", "Натуральный логарифм. Для x = 0 возвращает −∞.", "ln0(2)";
        "erf", "x", "‸", "Функция ошибок Гаусса.", "erf(1)";
        "erfc", "x", "‸", "Дополнительная функция ошибок с прямым вычислением малых значений в хвосте.", "erfc(3)";
        "ibeta", "a, x, y", "‸, x, y", "Регуляризованная неполная бета-функция в точке a от 0 до 1 с положительными параметрами x и y.", "ibeta(0.5, 2, 3)";
        "Leg", "n, x", "‸, x", "Полином Лежандра степени n в точке x.", "Leg(3, 0.5)";
        "Tcheb", "n, x", "‸, x", "Полином Чебышёва первого рода степени n в точке x.", "Tcheb(3, 0.5)";
        "Ucheb", "n, x", "‸, x", "Полином Чебышёва второго рода степени n в точке x.", "Ucheb(3, 0.5)";
        "Lag", "n, x", "‸, x", "Полином Лагерра степени n в точке x.", "Lag(3, 0.5)";
        "Her", "n, x", "‸, x", "Полином Эрмита степени n в точке x.", "Her(3, 0.5)";
        "Jac", "n, a, b, x", "‸, a, b, x", "Полином Якоби степени n в точке x с параметрами a, b > −1.", "Jac(3, 1, 2, 0.5)";
        "J0", "x", "‸", "Функция Бесселя первого рода порядка 0 в точке x.", "J0(1)";
        "J1", "x", "‸", "Функция Бесселя первого рода порядка 1 в точке x.", "J1(1)";
        "Jn", "n, x", "‸, x", "Функция Бесселя первого рода порядка n в точке x.", "Jn(3, 1)";
        "Y0", "x", "‸", "Функция Бесселя второго рода порядка 0 в точке x. Требуется x > 0.", "Y0(1)";
        "Y1", "x", "‸", "Функция Бесселя второго рода порядка 1 в точке x. Требуется x > 0.", "Y1(1)";
        "Yn", "n, x", "‸, x", "Функция Бесселя второго рода порядка n в точке x. Требуется x > 0.", "Yn(3, 1)";
        "I0", "x", "‸", "Модифицированная функция Бесселя первого рода порядка 0 в точке x.", "I0(1)";
        "I1", "x", "‸", "Модифицированная функция Бесселя первого рода порядка 1 в точке x.", "I1(1)";
        "In", "n, x", "‸, x", "Модифицированная функция Бесселя первого рода порядка n в точке x.", "In(3, 1)";
        "K0", "x", "‸", "Модифицированная функция Бесселя второго рода порядка 0 в точке x. Требуется x > 0.", "K0(1)";
        "K1", "x", "‸", "Модифицированная функция Бесселя второго рода порядка 1 в точке x. Требуется x > 0.", "K1(1)";
        "Kn", "n, x", "‸, x", "Модифицированная функция Бесселя второго рода порядка n в точке x. Требуется x > 0.", "Kn(3, 1)";
        "Ai", "x", "‸", "Функция Эйри Ai в вещественной точке x.", "Ai(0)";
        "Bi", "x", "‸", "Функция Эйри Bi в вещественной точке x.", "Bi(0)";
        "DMS", "x", "‸", "Переводит радианы в вектор градусов, минут и секунд. Для вектора выполняет обратное преобразование.", "DMS(π/6)";
        "hhmmss", "x", "‸", "Переводит секунды в вектор часов, минут и секунд. Для вектора или строки h:m:s возвращает время в секундах.", "hhmmss(3661)";
    }
    "Probability & Random" => {
        "rnd", "x", "‸", "Возвращает равномерно распределённое случайное число от 0 включительно до x, где x положительно.", "rnd(10)";
        "Seed", "n", "‸", "Устанавливает начальное состояние генератора. Одинаковое целое n воспроизводит ту же последовательность.", "Seed(42)";
        "cnorm", "x", "‸", "Функция стандартного нормального распределения с нулевым средним и единичным отклонением.", "cnorm(1.96)";
        "dnorm", "x, μ, σ", "‸, μ, σ", "Плотность нормального распределения.", "dnorm(1, 0, 1)";
        "pnorm", "x, μ, σ", "‸, μ, σ", "Накопленная вероятность нормального распределения.", "pnorm(1, 0, 1)";
        "qnorm", "p, μ, σ", "‸, μ, σ", "Квантиль нормального распределения при накопленной вероятности p.", "qnorm(0.95, 0, 1)";
        "rnorm", "m, μ, σ", "‸, μ, σ", "Генерирует столбец из m значений нормального распределения.", "rnorm(4, 0, 1)";
        "dunif", "x, a, b", "‸, a, b", "Плотность равномерного распределения.", "dunif(1, 0, 2)";
        "punif", "x, a, b", "‸, a, b", "Накопленная вероятность равномерного распределения.", "punif(1, 0, 2)";
        "qunif", "p, a, b", "‸, a, b", "Квантиль равномерного распределения при накопленной вероятности p.", "qunif(0.95, 0, 2)";
        "runif", "m, a, b", "‸, a, b", "Генерирует столбец из m значений равномерного распределения.", "runif(4, 0, 2)";
        "dexp", "x, rate", "‸, rate", "Плотность экспоненциального распределения.", "dexp(1, 2)";
        "pexp", "x, rate", "‸, rate", "Накопленная вероятность экспоненциального распределения.", "pexp(1, 2)";
        "qexp", "p, rate", "‸, rate", "Квантиль экспоненциального распределения при накопленной вероятности p.", "qexp(0.95, 2)";
        "rexp", "m, rate", "‸, rate", "Генерирует столбец из m значений экспоненциального распределения.", "rexp(4, 2)";
        "dweibull", "x, shape", "‸, shape", "Плотность Вейбулла распределения.", "dweibull(1, 2)";
        "pweibull", "x, shape", "‸, shape", "Накопленная вероятность Вейбулла распределения.", "pweibull(1, 2)";
        "qweibull", "p, shape", "‸, shape", "Квантиль Вейбулла распределения при накопленной вероятности p.", "qweibull(0.95, 2)";
        "rweibull", "m, shape", "‸, shape", "Генерирует столбец из m значений Вейбулла распределения.", "rweibull(4, 2)";
        "dt", "x, d", "‸, d", "Плотность Стьюдента распределения.", "dt(1, 10)";
        "pt", "x, d", "‸, d", "Накопленная вероятность Стьюдента распределения.", "pt(1, 10)";
        "qt", "p, d", "‸, d", "Квантиль Стьюдента распределения при накопленной вероятности p.", "qt(0.95, 10)";
        "rt", "m, d", "‸, d", "Генерирует столбец из m значений Стьюдента распределения.", "rt(4, 10)";
        "dchisq", "x, d", "‸, d", "Плотность хи-квадрат распределения.", "dchisq(3, 4)";
        "pchisq", "x, d", "‸, d", "Накопленная вероятность хи-квадрат распределения.", "pchisq(3, 4)";
        "qchisq", "p, d", "‸, d", "Квантиль хи-квадрат распределения при накопленной вероятности p.", "qchisq(0.95, 4)";
        "rchisq", "m, d", "‸, d", "Генерирует столбец из m значений хи-квадрат распределения.", "rchisq(4, 4)";
        "dF", "x, d1, d2", "‸, d1, d2", "Плотность Фишера распределения.", "dF(1, 5, 10)";
        "pF", "x, d1, d2", "‸, d1, d2", "Накопленная вероятность Фишера распределения.", "pF(1, 5, 10)";
        "qF", "p, d1, d2", "‸, d1, d2", "Квантиль Фишера распределения при накопленной вероятности p.", "qF(0.95, 5, 10)";
        "rF", "m, d1, d2", "‸, d1, d2", "Генерирует столбец из m значений Фишера распределения.", "rF(4, 5, 10)";
        "dbinom", "k, n, q", "‸, n, q", "Вероятность ровно k событий биномиального распределения.", "dbinom(2, 4, 0.5)";
        "pbinom", "k, n, q", "‸, n, q", "Накопленная вероятность биномиального распределения.", "pbinom(2, 4, 0.5)";
        "qbinom", "p, n, q", "‸, n, q", "Квантиль биномиального распределения при накопленной вероятности p.", "qbinom(0.95, 4, 0.5)";
        "rbinom", "m, n, q", "‸, n, q", "Генерирует столбец из m значений биномиального распределения.", "rbinom(4, 4, 0.5)";
        "dpois", "k, λ", "‸, λ", "Вероятность ровно k событий Пуассона распределения.", "dpois(2, 2)";
        "ppois", "k, λ", "‸, λ", "Накопленная вероятность Пуассона распределения.", "ppois(2, 2)";
        "qpois", "p, λ", "‸, λ", "Квантиль Пуассона распределения при накопленной вероятности p.", "qpois(0.95, 2)";
        "rpois", "m, λ", "‸, λ", "Генерирует столбец из m значений Пуассона распределения.", "rpois(4, 2)";
        "pbeta", "x, a, b", "‸, a, b", "Накопленная вероятность бета-распределения с параметрами формы a и b.", "pbeta(0.5, 2, 3)";
    }
    "Calculus" => {
        "deriv", "expr, x, at [, order]", "‸, x, at", "Численная производная expr по переменной x в точке at. По умолчанию порядок равен 1.", "deriv(x^3, x, 2)";
        "int", "expr, x, a, b", "‸, x, a, b", "Численный интеграл expr по переменной x от a до b.", "int(x^2, x, 0, 1)";
        "lim", "expr, x, at", "‸, x, at", "Численный двусторонний предел expr при x, стремящемся к at.", "lim(sin(x)/x, x, 0)";
        "lim_r", "expr, x, at", "‸, x, at", "Численный предел expr при приближении x к at справа.", "lim_r(abs(x)/x, x, 0)";
        "lim_l", "expr, x, at", "‸, x, at", "Численный предел expr при приближении x к at слева.", "lim_l(abs(x)/x, x, 0)";
        "grad", "expr, x [, y, …]", "‸, x", "Столбец частных производных expr по указанным переменным при их текущих значениях.", "x := 2\ny := 3\ngrad(x^2 + y^2, x, y)";
    }
    "Solving & Optimization" => {
        "root", "expr, x, guess", "‸, x, guess", "Ищет ноль expr по x вблизи guess. В форме root(expr, x, lo, hi) ищет корень между границами lo и hi.", "root(x^2 - 2, x, 1, 2)";
        "polyroots", "v", "‸", "Находит вещественные и комплексные корни полинома. Вещественные коэффициенты в v идут от свободного члена к старшей степени.", "polyroots([1; 0; 1])";
        "Find", "x [, y, …]", "‸", "Решает систему ограничений после Given, используя текущие значения переменных как начальное приближение.", "x := 1\nGiven\nx^2 == 4\nFind(x)";
        "Minerr", "x [, y, …]", "‸", "Приближённо решает систему после Given, минимизируя невязку ограничений.", "x := 0\nGiven\nx == 1\nx == 2\nMinerr(x)";
        "Maximize", "expr, x [, y, …]", "‸, x", "Ищет локальный максимум expr. Возвращает значения переменных, начиная поиск с их текущих значений.", "x := 0\nMaximize(-(x - 3)^2, x)";
        "Minimize", "expr, x [, y, …]", "‸, x", "Ищет локальный минимум expr. Возвращает значения переменных, начиная поиск с их текущих значений.", "x := 0\nMinimize((x - 3)^2, x)";
    }
    "Differential Equations" => {
        "Odesolve", "x, b [, step]", "‸, b", "После Given регистрирует решение ОДУ первого или второго порядка как функцию на отрезке до b.", "Given\ny'(t) == -0.5 * y(t)\ny(0) == 10\ny := Odesolve(t, 4)\ny(2)";
        "Bulstoer", "y0, a, b, n, D", "‸, a, b, n, D", "Решает нежёсткие ОДУ методом Булирша — Штёра и возвращает решение на равномерной сетке.", "D(t, y) := y\nBulstoer(1, 0, 1, 8, D)";
        "Radau", "y0, a, b, n, D", "‸, a, b, n, D", "Решает жёсткие системы ОДУ неявным методом Radau IIA с численным якобианом.", "D(t, y) := -50 * (y - cos(t))\nRadau(1, 0, 2, 8, D)";
        "BDF", "y0, a, b, n, D", "‸, a, b, n, D", "Решает жёсткие системы ОДУ неявным методом обратного дифференцирования второго порядка.", "D(t, y) := -50 * (y - cos(t))\nBDF(1, 0, 2, 8, D)";
        "Stiffb", "y0, a, b, n, D [, J]", "‸, a, b, n, D", "Решает жёсткие ОДУ. Принимает пользовательский якобиан J(t, y) или вычисляет его численно.", "D(t, y) := -50 * (y - cos(t))\nJ(t, y) := [-50]\nStiffb(1, 0, 2, 8, D, J)";
        "Stiffr", "y0, a, b, n, D [, J]", "‸, a, b, n, D", "Решает жёсткие ОДУ с обычным или расширенным якобианом. Аргумент J можно опустить.", "D(t, y) := -50 * (y - cos(t))\nStiffr(1, 0, 2, 8, D)";
        "sbval", "v, a, b, D, load, score", "‸, a, b, D, load, score", "Методом стрельбы подбирает v, для которого load(a, v) задаёт начальное состояние, а score(b, y) обращается в ноль.", "D(t, y) := y\nL(t, v) := v\nS(t, y) := y - 2\nsbval(1, 0, 1, D, L, S)";
        "rkfixed", "y0, a, b, n, D", "‸, a, b, n, D", "Решает задачу y′ = D(t, y) от a до b методом Рунге — Кутты 4-го порядка с n равными шагами.", "D(t, y) := y\nrkfixed(1, 0, 1, 10, D)";
        "Rkadapt", "y0, a, b, n, D", "‸, a, b, n, D", "Адаптивный метод Дормана–Принса 5(4) с контролем локальной ошибки. Возвращает n + 1 точек равномерной сетки.", "D(t, y) := y\nRkadapt(1, 0, 1, 10, D)";
        "rkadapt", "y0, a, b, n, D", "‸, a, b, n, D", "Адаптивный метод Дормана–Принса 5(4), вариант имени Rkadapt. Возвращает n + 1 точек равномерной сетки.", "D(t, y) := y\nrkadapt(1, 0, 1, 10, D)";
    }
    "Lookup & Sorting" => {
        "lookup", "z, A, B", "‸, A, B", "Ищет z в A и возвращает элементы B на всех совпавших позициях.", "lookup(2, [1; 2; 2], [10; 20; 30])";
        "vlookup", "z, M, j", "‸, M, j", "Ищет z в первом столбце M и возвращает значения из столбца j в совпавших строках.", "vlookup(2, [1, 10; 2, 20], 1)";
        "hlookup", "z, M, i", "‸, M, i", "Ищет z в первой строке M и возвращает значения из строки i в совпавших столбцах.", "hlookup(2, [1, 2; 10, 20], 1)";
        "match", "z, A", "‸, A", "Возвращает индексы всех совпадений z в векторе или пары индексов в матрице A.", "match(2, [1; 2; 2])";
        "sort", "v", "‸", "Сортирует элементы вектора v по возрастанию.", "sort([3; 1; 2])";
        "rsort", "M, i", "‸, i", "Переставляет столбцы матрицы M по возрастанию значений в строке i.", "rsort([3, 1; 10, 20], 0)";
        "csort", "M, j", "‸, j", "Переставляет строки матрицы M по возрастанию значений в столбце j.", "csort([2, 20; 1, 10], 0)";
        "reverse", "A", "‸", "Меняет порядок элементов вектора или порядок строк матрицы A на обратный.", "reverse([1; 2; 3])";
    }
    "Logic, Piecewise & Types" => {
        "if", "condition, a, b", "‸, a, b", "Выбирает a при ненулевом условии, иначе b. Для массива условий применяет выбор поэлементно.", "if(3 > 2, 10, 20)";
        "not", "x", "‸", "Логическое отрицание. Возвращает 1 для нуля и 0 для остальных значений.", "not(0)";
        "xor", "a, b", "‸, b", "Возвращает 1, если ровно один из двух скаляров ненулевой.", "xor(1, 0)";
        "Φ", "x", "‸", "Ступенчатая функция. Возвращает 1 при x ≥ 0 и 0 при x < 0.", "Φ(-1)";
        "δ", "a, b", "‸, b", "Возвращает 1, если два скаляра в одинаковых единицах совпадают с точностью 10⁻¹².", "δ(2, 2)";
        "IsScalar", "x", "‸", "Возвращает 1, если x является скаляром, иначе 0.", "IsScalar(2)";
        "IsArray", "x", "‸", "Возвращает 1, если x является массивом, иначе 0.", "IsArray([1; 2])";
        "IsNaN", "x", "‸", "Возвращает 1, если x является скалярным значением NaN.", "IsNaN(0/0)";
        "SIUnitsOf", "x", "‸", "Возвращает единицу с размерностью x в базовых единицах СИ.", "SIUnitsOf(3 cm)";
    }
    "Coordinates & Meshes" => {
        "pol2xy", "r, θ", "‸, θ", "Преобразует полярные координаты (r, θ) в столбец [x; y]. Угол задаётся в радианах.", "pol2xy(2, π/2)";
        "xy2pol", "x, y", "‸, y", "Возвращает столбец [r; θ] для безразмерных декартовых координат x и y.", "xy2pol(1, 1)";
        "cyl2xyz", "r, θ, z", "‸, θ, z", "Преобразует цилиндрические координаты в столбец [x; y; z]. Угол θ задаётся в радианах.", "cyl2xyz(2, π/2, 3)";
        "sph2xyz", "r, θ, φ", "‸, θ, φ", "Преобразует сферические координаты в столбец [x; y; z]. θ — азимут, φ — угол от оси z.", "sph2xyz(2, π/2, π/2)";
        "CreateMesh", "f [, xmin, xmax, ymin, ymax] [, nx, ny]", "‸", "Вычисляет f(x, y) на прямоугольной сетке. Без заданных границ и размеров использует [−5, 5] и 20 точек по каждой оси.", "f(x, y) := x + y\nCreateMesh(f, 0, 1, 0, 1, 3, 3)";
    }
    "Complex" => {
        "Re", "z", "‸", "Возвращает вещественную часть числа или каждого элемента массива с сохранением единиц.", "Re(3 + 4i)";
        "Im", "z", "‸", "Возвращает мнимую часть числа или каждого элемента массива с сохранением единиц.", "Im([1 + 2i; 3 - 4i])";
        "arg", "z", "‸", "Возвращает аргумент комплексного числа в радианах в диапазоне от −π (исключая) до π.", "arg(1 + 1i)";
        "conj", "z", "‸", "Меняет знак мнимой части комплексного числа или каждого элемента массива.", "conj(3 + 4i)";
        "csgn", "z", "‸", "Возвращает знак первой ненулевой компоненты числа: сначала вещественной, затем мнимой. Для нуля результат равен 0.", "csgn(-2i)";
        "signum", "z", "‸", "Возвращает z, делённое на его модуль. Для нуля результат равен 1.", "signum(3 + 4i)";
    }
    "Strings" => {
        "IsString", "x", "‸", "Возвращает 1 для строкового значения и 0 для остальных типов.", "IsString(\"текст\")";
        "strlen", "s", "‸", "Возвращает длину строки в символах Unicode.", "strlen(\"Привет\")";
        "concat", "s1, s2 [, …]", "‸, s2", "Соединяет две или более строки в одну.", "concat(\"Calc\", \"Note\")";
        "substr", "s, pos, len", "‸, pos, len", "Возвращает len символов из строки s, начиная с позиции pos. Нумерация с нуля.", "substr(\"Привет\", 0, 3)";
        "search", "s, sub, start", "‸, sub, start", "Ищет sub в s с позиции start. Возвращает индекс с нуля или −1, если совпадений нет.", "search(\"абвба\", \"ба\", 1)";
        "num2str", "x", "‸", "Преобразует вещественное или комплексное число в строку.", "num2str(3 + 4i)";
        "str2num", "s", "‸", "Читает вещественное число из строки s.", "str2num(\"-12.5\")";
        "str2vec", "s", "‸", "Преобразует строку в столбец кодовых точек Unicode.", "str2vec(\"АБ\")";
        "vec2str", "v", "‸", "Создаёт строку из вектора кодовых точек Unicode.", "vec2str([1040; 1041])";
        "format", "fmt [, x1, …]", "‸, x1", "Подставляет числа или строки в шаблон fmt по позициям {0}, {1} и так далее.", "format(\"x = {0}, y = {1}\", 3, 4)";
        "error", "s", "‸", "Прерывает вычисление и передаёт строку s как сообщение об ошибке.", "prog(on_error(error(\"нет данных\"), \"запасное значение\"))";
    }
    "Financial" => {
        "pv", "rate, nper, pmt [, fv, type]", "‸, nper, pmt", "Приведённая стоимость платежей при заданной периодической ставке.", "pv(0.05, 10, -120)";
        "fv", "rate, nper, pmt [, pv, type]", "‸, nper, pmt", "Будущая стоимость платежей и начального остатка.", "fv(0.05, 10, -120)";
        "pmt", "rate, nper, pv [, fv, type]", "‸, nper, pv", "Равный периодический платёж. type=1 задаёт платежи в начале периода.", "pmt(0.05, 10, 1000)";
        "ipmt", "rate, per, nper, pv [, fv, type]", "‸, per, nper, pv", "Процентная часть платежа в периоде per, считая с единицы.", "ipmt(0.05, 2, 10, 1000)";
        "ppmt", "rate, per, nper, pv [, fv, type]", "‸, per, nper, pv", "Часть платежа, погашающая основной долг в периоде per.", "ppmt(0.05, 2, 10, 1000)";
        "cumint", "rate, nper, pv, start, end [, type]", "‸, nper, pv, start, end", "Сумма процентных платежей с периода start по end включительно.", "cumint(0.05, 10, 1000, 1, 5)";
        "cumprn", "rate, nper, pv, start, end [, type]", "‸, nper, pv, start, end", "Сумма погашений основного долга за указанные периоды.", "cumprn(0.05, 10, 1000, 1, 5)";
        "nper", "rate, pmt, pv [, fv, type]", "‸, pmt, pv", "Число периодов аннуитета.", "nper(0.05, -150, 1000)";
        "cnper", "rate, pv, fv", "‸, pv, fv", "Число периодов капитализации без промежуточных платежей.", "cnper(0.05, 100, 150)";
        "crate", "nper, pv, fv", "‸, pv, fv", "Периодическая ставка сложного процента без платежей.", "crate(10, 100, 150)";
        "rate", "nper, pmt, pv [, fv, type, guess]", "‸, pmt, pv", "Подбирает ставку аннуитета. guess задаёт начальное приближение.", "rate(10, -150, 1000)";
        "npv", "rate, v", "‸, v", "Приведённая стоимость потоков. Первый поток относится к концу первого периода.", "npv(0.1, [110; 121])";
        "irr", "v [, guess]", "‸", "Внутренняя норма доходности. Первый поток относится к моменту 0.", "irr([-100; 0; 121])";
        "mirr", "v, fin_rate, reinv_rate", "‸, fin_rate, reinv_rate", "Внутренняя норма доходности со ставками финансирования и реинвестирования.", "mirr([-100; 50; 80], 0.1, 0.2)";
        "eff", "nom_rate, npery", "‸, npery", "Эффективная годовая ставка по номинальной ставке и числу начислений в год.", "eff(0.12, 12)";
        "nom", "eff_rate, npery", "‸, npery", "Номинальная годовая ставка по эффективной ставке и числу начислений в год.", "nom(0.126825, 12)";
    }
    "DOE & Wavelets" => {
        "fullfact", "n или levels", "‸", "Полный факторный план. Скаляр задаёт число двухуровневых факторов, вектор задаёт уровни.", "fullfact([2, 3])";
        "fracfact", "n, p", "‸, p", "Дробный двухуровневый план с n факторами и p генераторами.", "fracfact(4, 1)";
        "anova", "M", "‸", "Однофакторный ANOVA по столбцам. Строки результата содержат межгрупповую, внутригрупповую и общую статистику.", "anova([1, 4, 7; 2, 5, 8; 3, 6, 9])";
        "montecarlo", "f, specs, n", "‸, specs, n", "Вычисляет f на случайных входах. Строки specs задают распределения аргументов.", "f(x) := x^2\nSeed(5)\nmontecarlo(f, [0, 1], 4)";
        "pareto", "data", "‸", "Сортирует категории по частоте и возвращает частоты, проценты и накопленные проценты.", "pareto([3; 9; 1])";
        "boxplot", "M", "‸", "Возвращает минимум, квартиль 25%, медиану, квартиль 75% и максимум.", "boxplot([1, 2; 3, 4; 5, 6])";
        "daublet", "n", "", "Daubechies low-pass filter D2..D20.", "daublet(4)";
        "symmlet", "n", "", "Symmlet low-pass filter S4..S20.", "symmlet(8)";
        "coiflet", "n", "", "Coiflet low-pass filter C6..C30.", "coiflet(6)";
        "Bspline", "m, n", "", "CDF analysis and synthesis low-pass filter columns.", "Bspline(3, 3)";
        "bl", "n", "", "Truncated Battle-Lemarie low-pass filter, degree 0..6.", "bl(2)";
        "wavebs", "J, dim", "", "DWT packet basis; zero-based packet indices.", "wavebs(3, 1)";
        "create_level", "level, dim", "", "Complete packet basis at a level.", "create_level(2, 2)";
        "MaxDWTLevel", "v", "", "Largest dyadic decomposition level.", "MaxDWTLevel([1;2;3;4])";
        "Concentration", "v", "", "Cumulative fraction of energy sorted by magnitude.", "Concentration([1;2;2])";
        "get_subband2d", "M, level, row, col", "", "Extract a zero-based rectangular packet subband.", "get_subband2d([1,2;3,4], 1, 0, 0)";
        "put_subband2d", "M, level, row, col, N", "", "Replace a rectangular packet subband.", "put_subband2d([1,2;3,4], 1, 0, 0, [9])";
        "dwt", "data, level_or_basis, filter", "", "Periodic separable transform; packet coefficients use packed arrays.", "dwt([1;2;3;4], 1, daublet(2))";
        "idwt", "data, level_or_basis, filter", "", "Periodic separable transform; packet coefficients use packed arrays.", "idwt([1;2;3;4], 1, daublet(2))";
        "wpt", "data, level_or_basis, filter", "", "Periodic separable transform; packet coefficients use packed arrays.", "wpt([1;2;3;4], 1, daublet(2))";
        "iwpt", "data, level_or_basis, filter", "", "Periodic separable transform; packet coefficients use packed arrays.", "iwpt([1;2;3;4], 1, daublet(2))";
        "wave", "v", "‸", "Вейвлет-преобразование Добеши D4 для вектора длины 2ᵏ.", "wave([1; 2; 3; 4; 5; 6; 7; 8])";
        "iwave", "w", "‸", "Обратное вейвлет-преобразование Добеши D4.", "iwave(wave([1; 2; 3; 4]))";
    }
    "Debugging" => {
        "trace", "[msg,] val", "‸", "Добавляет значение в журнал вычислений и возвращает val.", "trace(\"Шаг\", 2 + 3)";
        "pause", "[msg,] val", "‸", "Отмечает точку проверки в журнале и пропускает val дальше без остановки расчёта.", "pause(\"Проверка\", 42)";
    }
    "File Access" => {
        "READEXCEL", "file [, range_or_sheet]", "‸", "Читает данные XLSX. Можно указать имя листа, диапазон A1:B5 или Лист!A1:B5.", "READEXCEL(\"data.xlsx\", \"Sheet1!A1:B5\")";
        "READBMP", "file", "‸", "Читает BMP как матрицу яркостей от 0 до 255.", "READBMP(\"image.bmp\")";
        "WRITEBMP", "file, M", "‸, M", "Сохраняет матрицу яркостей как BMP.", "WRITEBMP(\"image.bmp\", [0, 128; 192, 255])";
        "READRGB", "file", "‸", "Читает PNG, JPEG или BMP как три блока столбцов [R | G | B].", "READRGB(\"image.png\")";
        "WRITERGB", "file, M", "‸, M", "Сохраняет матрицу [R | G | B] в PNG, JPEG или BMP.", "WRITERGB(\"image.png\", [200, 80, 10])";
        "READBIN", "file, type [, endian, cols, skip, maxrows]", "‸, type", "Читает типизированные числа из бинарного файла с заданным порядком байтов.", "READBIN(\"values.bin\", \"float\", 0, 2)";
        "WRITEBIN", "file, type, endian, M", "‸, type, endian, M", "Записывает элементы матрицы построчно, возвращает число записанных элементов.", "WRITEBIN(\"values.bin\", \"int16\", 1, [1, 2; 3, 4])";
        "READCSV", "file [, rows [, cols]]", "‸", "Читает числовую таблицу из CSV с запятыми или точками с запятой. Пропускает заголовок и позволяет ограничить число строк и столбцов.", "READCSV(\"data.csv\", 2, 2)";
        "WRITECSV", "file, M", "‸, M", "Записывает вещественную матрицу M в CSV с запятыми и возвращает M.", "WRITECSV(\"output.csv\", [1, 2; 3, 4])";
        "READPRN", "file", "‸", "Читает таблицу вещественных чисел, разделённых пробелами или табуляцией.", "READPRN(\"data.prn\")";
        "WRITEPRN", "file, M", "‸, M", "Записывает вещественную матрицу M как таблицу с табуляцией и возвращает M.", "WRITEPRN(\"output.prn\", [1, 2; 3, 4])";
        "APPENDPRN", "file, M", "‸, M", "Дописывает строки вещественной матрицы M в конец PRN и возвращает M.", "APPENDPRN(\"output.prn\", [5, 6])";
        "READFILE", "file, type", "‸, type", "Читает числовую таблицу. Формат задаётся строкой csv, prn, delimited или fixed.", "READFILE(\"data.csv\", \"csv\")";
        "READ_IMAGE", "file", "‸", "Читает PNG, JPEG или BMP как матрицу яркости от 0 до 255.", "READ_IMAGE(\"sample.png\")";
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Kind, Sheet, calculate};
    use std::collections::HashSet;

    #[test]
    fn catalog_has_all_named_builtins_and_complete_entries() {
        let names: HashSet<_> = FUNCTIONS.iter().map(|doc| doc.name).collect();
        assert_eq!(names.len(), FUNCTIONS.len());
        assert_eq!(names.len(), 296);
        for doc in FUNCTIONS {
            for field in [doc.name, doc.category, doc.signature, doc.insert, doc.description, doc.example] {
                assert!(!field.trim().is_empty(), "{}", doc.name);
            }
            assert!(CATEGORIES.contains(&doc.category), "{}", doc.name);
            assert_eq!(doc.insert.matches('‸').count(), 1, "{}", doc.name);
        }
        for name in [
            "cspline", "interp", "regress", "eigenvals", "lu", "qr", "Maximize", "Minimize",
            "lim", "grad", "sinc", "vlookup", "CreateMesh",
        ] {
            assert!(names.contains(name), "{name}");
        }
        for (category, expected) in [
            ("Complex", &["Re", "Im", "arg", "conj", "csgn", "signum"][..]),
            ("Strings", &["IsString", "strlen", "concat", "substr", "search", "num2str", "str2num",
                "str2vec", "vec2str", "format", "error"]),
            ("File Access", &["READCSV", "WRITECSV", "READPRN", "WRITEPRN", "APPENDPRN", "READFILE", "READ_IMAGE",
                "READEXCEL", "READBMP", "WRITEBMP", "READRGB", "WRITERGB", "READBIN", "WRITEBIN"]),
            ("Fourier Transforms", &["fft", "ifft", "FFT", "IFFT", "cfft", "icfft", "CFFT", "ICFFT"]),
        ] {
            assert!(CATEGORIES.contains(&category));
            let actual: HashSet<_> = FUNCTIONS.iter().filter(|doc| doc.category == category).map(|doc| doc.name).collect();
            assert_eq!(actual, expected.iter().copied().collect());
        }
    }

    #[test]
    fn catalog_examples_calculate_on_a_worksheet() {
        for doc in FUNCTIONS.iter().filter(|doc| doc.category != "File Access") {
            let mut sheet = Sheet::default();
            let count = doc.example.lines().count();
            for (row, example) in doc.example.lines().enumerate() {
                let text = if row + 1 == count { format!("{example} =") } else { example.into() };
                sheet.add(Kind::Math, 20.0, row as f32 * 30.0, &text);
            }
            let calc = calculate(&sheet);
            for region in sheet.regions {
                let error = &calc.results[&region.id].error;
                assert!(error.is_none(), "{}: {}: {error:?}", doc.name, region.text);
            }
        }
    }

    #[test]
    fn catalog_templates_open_at_the_argument_placeholder() {
        use crate::editor::{EditNode, EditState, EditorEvent};

        for doc in FUNCTIONS {
            let mut editor = EditState::new();
            assert_eq!(editor.insert_snippet(doc.insert), EditorEvent::Changed, "{}", doc.name);
            assert_eq!(editor.selected_node(), Some(&EditNode::Placeholder), "{}", doc.name);
        }

        let mut conditional = EditState::new();
        assert_eq!(conditional.insert_snippet("if(‸, a, b)"), EditorEvent::Changed);
        assert_eq!(conditional.to_source(), "if(▪, a, b)");
        assert_eq!(
            EditState::from_source("if([1; 0], 10, 20)").to_source(),
            "if([1; 0], 10, 20)"
        );
    }
}
