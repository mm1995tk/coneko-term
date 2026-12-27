//! OKLCH と CIE Lab の色を RGB にする計算。式と、RGB で表せない色の切り詰め方は kitty と同じ。

/// これより小さい彩度は、無彩色として扱う。
const ACHROMATIC: f64 = 0.00001;

/// OKLCH の色を、1 つの値が 8 ビットの RGB にする。`lightness` は 0〜1、`hue` は度。RGB で表せない色は、いちばん近い端の値に切り詰める。
pub(crate) fn oklch_to_rgb(lightness: f64, chroma: f64, hue: f64) -> [u8; 3] {
    let chroma = chroma.max(0.0);
    let (sin, cos) = (hue % 360.0).to_radians().sin_cos();
    oklab_to_rgb(lightness, chroma * cos, chroma * sin)
}

/// OKLab の色を RGB にする。`lightness` は 0〜1。
fn oklab_to_rgb(lightness: f64, a: f64, b: f64) -> [u8; 3] {
    let lightness = unit(lightness);
    if !a.is_finite() || !b.is_finite() || lightness <= 0.0 {
        return [0; 3];
    }
    if lightness >= 1.0 {
        return [255; 3];
    }
    if a * a + b * b < ACHROMATIC * ACHROMATIC {
        return [lightness.powi(3); 3].map(encode);
    }
    let l = (lightness + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let m = (lightness - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let s = (lightness - 0.0894841775 * a - 1.2914855480 * b).powi(3);
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    ]
    .map(encode)
}

/// CIE Lab（白は D65）の色を RGB にする。`lightness` は 0〜100。
pub(crate) fn lab_to_rgb(lightness: f64, a: f64, b: f64) -> [u8; 3] {
    const DELTA: f64 = 6.0 / 29.0;
    let linear = |t: f64| {
        if t > DELTA {
            t.powi(3)
        } else {
            3.0 * DELTA * DELTA * (t - 4.0 / 29.0)
        }
    };
    let y = (lightness.clamp(0.0, 100.0) + 16.0) / 116.0;
    let z = 1.08883 * linear(y - b / 200.0);
    let x = 0.95047 * linear(a / 500.0 + y);
    let y = linear(y);
    // 負の光は 0 にし、1 を超える光は残す
    let [red, green, blue] = [
        3.2404542 * x - 1.5371385 * y - 0.4985314 * z,
        -0.9692660 * x + 1.8760108 * y + 0.0415560 * z,
        0.0556434 * x - 0.2040259 * y + 1.0572252 * z,
    ]
    .map(|light| light.max(0.0));

    let l = (0.4122214708 * red + 0.5363325363 * green + 0.0514459929 * blue).cbrt();
    let m = (0.2119034982 * red + 0.6806995451 * green + 0.1073969566 * blue).cbrt();
    let s = (0.0883024619 * red + 0.2817188376 * green + 0.6299787005 * blue).cbrt();
    let lightness = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s;
    let a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
    let b = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
    oklab_to_rgb(lightness, a, b)
}

/// 0〜1 に切り詰める。NaN は、kitty と同じく 1 にする（`clamp` は NaN のまま返す）。
#[expect(clippy::manual_clamp)]
fn unit(value: f64) -> f64 {
    value.min(1.0).max(0.0)
}

/// 光の強さ（0〜1）を、sRGB の 8 ビットの値にする。
fn encode(light: f64) -> u8 {
    let light = unit(light);
    let value = if light <= 0.0031308 {
        light * 12.92
    } else {
        1.055 * light.powf(1.0 / 2.4) - 0.055
    };
    (value * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklch_colours() {
        for (oklch, rgb) in [
            ([0.628, 0.2577, 29.23], [255, 0, 0]),
            ([0.5, 0.1, 200.0], [0, 116, 122]),
            ([0.5, 0.1, -160.0], [0, 116, 122]),
            ([0.7, 0.4, 150.0], [0, 214, 0]),
            ([0.5, 0.0, 0.0], [99, 99, 99]),
            ([0.5, -1.0, 0.0], [99, 99, 99]),
            ([2.0, 0.2, 0.0], [255, 255, 255]),
            ([-1.0, 0.2, 0.0], [0, 0, 0]),
            ([0.5, f64::INFINITY, 0.0], [0, 0, 0]),
        ] {
            let [lightness, chroma, hue] = oklch;
            assert_eq!(oklch_to_rgb(lightness, chroma, hue), rgb, "{oklch:?}");
        }
    }

    #[test]
    fn lab_colours() {
        for (lab, rgb) in [
            ([50.0, 40.0, -20.0], [169, 92, 154]),
            ([53.24, 80.09, 67.2], [255, 0, 0]),
            ([50.0, 0.0, 0.0], [119, 119, 119]),
            ([200.0, 0.0, 0.0], [255, 255, 255]),
            ([0.0, 0.0, 0.0], [0, 0, 0]),
        ] {
            let [lightness, a, b] = lab;
            assert_eq!(lab_to_rgb(lightness, a, b), rgb, "{lab:?}");
        }
    }
}
