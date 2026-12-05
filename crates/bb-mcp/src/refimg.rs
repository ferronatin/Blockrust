//! Colours from a reference image (a drawing, screenshot or photo): k-means
//! on the pixels, background removed, then mapped to the template colour
//! roles (main, dark, belly, accent, eye) so a mob can match its reference.

use image::RgbaImage;
use serde_json::{Value, json};

fn hex(c: [f64; 3]) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        c[0].round().clamp(0.0, 255.0) as u8,
        c[1].round().clamp(0.0, 255.0) as u8,
        c[2].round().clamp(0.0, 255.0) as u8
    )
}

fn lum(c: [f64; 3]) -> f64 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

fn sat(c: [f64; 3]) -> f64 {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    if max < 1.0 { 0.0 } else { (max - min) / max }
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>()
}

/// Extracts `k` colours with their share of the subject's pixels.
pub fn extract(img: &RgbaImage, k: usize) -> Vec<([f64; 3], f64)> {
    let small = image::imageops::thumbnail(img, 96, 96);
    let (w, h) = small.dimensions();
    // Background: the most common corner colour (when opaque).
    let corners = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].map(|(x, y)| {
        let p = small.get_pixel(x, y).0;
        [p[0] as f64, p[1] as f64, p[2] as f64, p[3] as f64]
    });
    let bg = corners
        .iter()
        .find(|c| {
            corners
                .iter()
                .filter(|d| dist([c[0], c[1], c[2]], [d[0], d[1], d[2]]) < 600.0)
                .count()
                >= 3
        })
        .filter(|c| c[3] > 200.0)
        .map(|c| [c[0], c[1], c[2]]);
    let px: Vec<[f64; 3]> = small
        .pixels()
        .filter(|p| p.0[3] > 128)
        .map(|p| [p.0[0] as f64, p.0[1] as f64, p.0[2] as f64])
        .filter(|c| bg.is_none_or(|b| dist(*c, b) > 900.0))
        .collect();
    if px.is_empty() {
        return Vec::new();
    }
    let k = k.clamp(2, 12).min(px.len());
    // k-means++-ish seeding: spread the seeds by luminance.
    let mut sorted = px.clone();
    sorted.sort_by(|a, b| lum(*a).total_cmp(&lum(*b)));
    let mut centers: Vec<[f64; 3]> = (0..k)
        .map(|i| sorted[(i * 2 + 1) * sorted.len() / (2 * k)])
        .collect();
    let mut assign = vec![0usize; px.len()];
    for _ in 0..20 {
        for (i, p) in px.iter().enumerate() {
            assign[i] = (0..k)
                .min_by(|a, b| dist(*p, centers[*a]).total_cmp(&dist(*p, centers[*b])))
                .unwrap_or(0);
        }
        let mut sums = vec![[0.0; 4]; k];
        for (i, p) in px.iter().enumerate() {
            let s = &mut sums[assign[i]];
            s[0] += p[0];
            s[1] += p[1];
            s[2] += p[2];
            s[3] += 1.0;
        }
        for (c, s) in centers.iter_mut().zip(&sums) {
            if s[3] > 0.0 {
                *c = [s[0] / s[3], s[1] / s[3], s[2] / s[3]];
            }
        }
    }
    let mut counts = vec![0usize; k];
    for a in &assign {
        counts[*a] += 1;
    }
    let mut out: Vec<([f64; 3], f64)> = centers
        .into_iter()
        .zip(counts)
        .filter(|(_, n)| *n > 0)
        .map(|(c, n)| (c, n as f64 / px.len() as f64))
        .collect();
    // Merge near-duplicates.
    let mut merged: Vec<([f64; 3], f64)> = Vec::new();
    for (c, s) in out.drain(..) {
        if let Some(m) = merged.iter_mut().find(|(d, _)| dist(*d, c) < 250.0) {
            let t = m.1 + s;
            m.0 = [0, 1, 2].map(|i| (m.0[i] * m.1 + c[i] * s) / t);
            m.1 = t;
        } else {
            merged.push((c, s));
        }
    }
    merged.sort_by(|a, b| b.1.total_cmp(&a.1));
    merged
}

/// Maps extracted colours to template roles.
pub fn roles(colors: &[([f64; 3], f64)]) -> Value {
    if colors.is_empty() {
        return json!({});
    }
    let main = colors[0].0;
    let darkest = colors
        .iter()
        .map(|c| c.0)
        .min_by(|a, b| lum(*a).total_cmp(&lum(*b)))
        .unwrap_or(main);
    let lightest = colors
        .iter()
        .map(|c| c.0)
        .max_by(|a, b| lum(*a).total_cmp(&lum(*b)))
        .unwrap_or(main);
    let accent = colors
        .iter()
        .skip(1)
        .map(|c| c.0)
        .max_by(|a, b| {
            (sat(*a) + dist(*a, main).sqrt() / 400.0)
                .total_cmp(&(sat(*b) + dist(*b, main).sqrt() / 400.0))
        })
        .unwrap_or(main);
    let dark = colors
        .iter()
        .skip(1)
        .map(|c| c.0)
        .filter(|c| lum(*c) < lum(main) - 15.0 && *c != darkest)
        .max_by(|a, b| lum(*a).total_cmp(&lum(*b)))
        .unwrap_or([main[0] * 0.65, main[1] * 0.62, main[2] * 0.6]);
    let mut r = json!({
        "main": hex(main),
        "dark": hex(dark),
        "belly": hex(if lum(lightest) > lum(main) + 15.0 { lightest } else { [ (main[0] + 255.0) / 2.0 * 0.95, (main[1] + 255.0) / 2.0 * 0.92, (main[2] + 255.0) / 2.0 * 0.85 ] }),
        "accent": hex(accent),
    });
    if lum(darkest) < 70.0 {
        r["ink"] = json!(hex(darkest));
    }
    r
}

pub fn from_image(img: &RgbaImage, k: usize) -> Value {
    let colors = extract(img, k);
    json!({
        "colors": colors.iter().map(|(c, s)| json!({"hex": hex(*c), "share": (s * 1000.0).round() / 1000.0})).collect::<Vec<_>>(),
        "palette": roles(&colors),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_subject_colours_not_background() {
        let mut img = RgbaImage::from_pixel(64, 64, image::Rgba([255, 255, 255, 255]));
        for y in 16..48 {
            for x in 16..48 {
                let c = if y < 40 {
                    [200, 120, 60, 255]
                } else {
                    [240, 220, 190, 255]
                };
                img.put_pixel(x, y, image::Rgba(c));
            }
        }
        for x in 24..28 {
            img.put_pixel(x, 24, image::Rgba([20, 20, 20, 255]));
        }
        let v = from_image(&img, 6);
        let main = v["palette"]["main"].as_str().unwrap();
        assert_eq!(&main[..3], "#c8", "{v}");
        assert!(
            v["colors"]
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c["hex"] != "#ffffff")
        );
    }
}
