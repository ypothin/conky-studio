//! Blur and saturation of an image.

use crate::geometry::Image;

use crate::style::Frost;

/// Reduction of the image before a blur: what the blur removes does not need
/// to be computed, stored, nor drawn.
pub fn reduction(blur: u32) -> u32 {
    match blur {
        32.. => 8,
        16.. => 4,
        8.. => 2,
        _ => 1,
    }
}

/// Sizes of three successive box blurs equivalent to a Gaussian blur.
fn boxes(sigma: f64) -> [usize; 3] {
    let ideal = (4.0 * sigma * sigma + 1.0).sqrt();
    let mut low = ideal.floor() as i64;
    if low % 2 == 0 {
        low -= 1;
    }
    let l = low as f64;
    let small = ((12.0 * sigma * sigma - 3.0 * l * l - 12.0 * l - 9.0) / (-4.0 * l - 4.0)).round() as usize;
    [0, 1, 2].map(|i| (if i < small { low } else { low + 2 }).max(1) as usize)
}

/// Blurs one line of `n` RGB pixels, the edge pixels extended.
fn blur_line(src: &[[f32; 3]], dst: &mut [[f32; 3]], size: usize) {
    let (n, r) = (src.len() as isize, (size / 2) as isize);
    let at = |i: isize| src[i.clamp(0, n - 1) as usize];
    let mut sum = [0f64; 3];
    for i in -r..=r {
        let p = at(i);
        (0..3).for_each(|c| sum[c] += f64::from(p[c]));
    }
    for (i, out) in dst.iter_mut().enumerate() {
        *out = sum.map(|s| (s / size as f64) as f32);
        let (gone, new) = (at(i as isize - r), at(i as isize + r + 1));
        (0..3).for_each(|c| sum[c] += f64::from(new[c]) - f64::from(gone[c]));
    }
}

/// Blurred and saturated copy of an opaque image reduced by `reduction`.
pub fn frost(image: &Image, frost: Frost, reduction: u32) -> Image {
    let (w, h) = (image.width as usize, image.height as usize);
    let mut px: Vec<[f32; 3]> = image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| [p[0], p[1], p[2]].map(f32::from))
        .collect();
    if w == 0 || h == 0 || px.len() != w * h {
        return image.clone();
    }
    let sigma = f64::from(frost.blur) / f64::from(reduction.max(1));
    if sigma > 0.0 {
        let mut out = px.clone();
        let (mut column, mut blurred) = (vec![[0f32; 3]; h], vec![[0f32; 3]; h]);
        for size in boxes(sigma) {
            for (src, dst) in px.chunks_exact(w).zip(out.chunks_exact_mut(w)) {
                blur_line(src, dst, size);
            }
            for x in 0..w {
                for y in 0..h {
                    column[y] = out[y * w + x];
                }
                blur_line(&column, &mut blurred, size);
                for y in 0..h {
                    px[y * w + x] = blurred[y];
                }
            }
        }
    }
    let s = frost.saturation as f32 / 100.0;
    let rgba = px
        .iter()
        .flat_map(|p| {
            let grey = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
            let [r, g, b] = p.map(|c| (grey + (c - grey) * s).round().clamp(0.0, 255.0) as u8);
            [r, g, b, 255]
        })
        .collect();
    Image {
        width: image.width,
        height: image.height,
        rgba,
    }
}

/// Made-up wallpaper, for the images of the gallery and the screenshots: the
/// user's own never appears there.
pub fn sample(width: u32, height: u32) -> Image {
    let (w, h) = (width.max(1), height.max(1));
    // Soft spots of colour over a dark blue: (x, y, radius, colour).
    let spots: [(f32, f32, f32, [f32; 3]); 5] = [
        (0.12, 0.10, 0.45, [236.0, 72.0, 153.0]),
        (0.85, 0.18, 0.40, [56.0, 189.0, 248.0]),
        (0.55, 0.55, 0.35, [250.0, 176.0, 80.0]),
        (0.15, 0.88, 0.42, [99.0, 102.0, 241.0]),
        (0.92, 0.90, 0.38, [45.0, 200.0, 170.0]),
    ];
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            let mut c = [30f32, 34.0, 72.0];
            for (sx, sy, r, colour) in spots {
                let d = ((fx - sx).powi(2) + (fy - sy).powi(2)) / (r * r);
                let a = (1.0 - d).clamp(0.0, 1.0);
                (0..3).for_each(|i| c[i] += (colour[i] - c[i]) * a);
            }
            rgba.extend(c.map(|v| v as u8));
            rgba.push(255);
        }
    }
    Image {
        width: w,
        height: h,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 3]) -> Image {
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                rgba.extend(f(x, y));
                rgba.push(255);
            }
        }
        Image {
            width: w,
            height: h,
            rgba,
        }
    }

    #[test]
    fn plain_colours_do_not_change() {
        let plain = image(40, 30, |_, _| [200, 40, 90]);
        for blur in [0, 5, 100] {
            assert_eq!(frost(&plain, Frost::new(blur, 100), 1).rgba, plain.rgba);
        }
    }

    #[test]
    fn blur_has_the_width_of_a_gaussian() {
        // A sharp edge becomes the integral of a Gaussian: 84 % one sigma away.
        let edge = image(200, 3, |x, _| if x < 100 { [0; 3] } else { [255; 3] });
        let out = frost(&edge, Frost::new(10, 100), 1);
        let at = |x: usize| f64::from(out.rgba[(200 + x) * 4]) / 255.0;
        assert!((at(110) - 0.84).abs() < 0.03, "{}", at(110));
        assert!((at(90) - 0.16).abs() < 0.03, "{}", at(90));
        assert!(at(60) < 0.01 && at(140) > 0.99);
    }

    #[test]
    fn saturation() {
        let px = |s| frost(&image(1, 1, |_, _| [180, 100, 60]), Frost::new(0, s), 1).rgba;
        let grey = px(0);
        assert!(grey[0] == grey[1] && grey[1] == grey[2]);
        let vivid = px(200);
        assert!(vivid[0] > 180 && vivid[2] < 60);
    }
}
