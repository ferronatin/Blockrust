//! Minecraft-style pixel art: procedural materials (stone, planks, wool,
//! metal, fur, ...) painted at one texel per model unit with hue-shifted
//! colour ramps, crisp bevels, and ASCII pixel art for faces and sprites.

use std::collections::HashMap;

pub type Rgba = [u8; 4];

/// A face image (`w` × `h` texels).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Img {
    pub w: usize,
    pub h: usize,
    pub px: Vec<Rgba>,
}

impl Img {
    pub fn new(w: usize, h: usize, fill: Rgba) -> Img {
        Img {
            w,
            h,
            px: vec![fill; w * h],
        }
    }
    pub fn get(&self, x: usize, y: usize) -> Rgba {
        self.px[y * self.w + x]
    }
    pub fn set(&mut self, x: usize, y: usize, c: Rgba) {
        if x < self.w && y < self.h {
            self.px[y * self.w + x] = c;
        }
    }
}

fn to_hsl([r, g, b]: [u8; 3]) -> (f32, f32, f32) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if max == min {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> [u8; 3] {
    let h = h.rem_euclid(360.0) / 360.0;
    let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    if s == 0.0 {
        let v = (l * 255.0).round() as u8;
        return [v, v, v];
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let f = |mut t: f32| {
        t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v * 255.0).round() as u8
    };
    [f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0)]
}

fn hue_towards(h: f32, target: f32, amount: f32) -> f32 {
    let diff = ((target - h + 540.0) % 360.0) - 180.0;
    h + diff.clamp(-amount, amount)
}

/// A shade of `color`: `k` = 0 is the colour itself, +1/+2 lighter (warmer),
/// -1/-2 darker (cooler and slightly more saturated), like hand-made
/// Minecraft textures.
pub fn shade(color: [u8; 3], k: f32) -> Rgba {
    if k == 0.0 {
        return [color[0], color[1], color[2], 255];
    }
    let (h, s, l) = to_hsl(color);
    let c = if k > 0.0 {
        let l2 = l + (1.0 - l) * 0.11 * k + 0.012 * k;
        from_hsl(hue_towards(h, 55.0, 5.0 * k), s * (1.0 - 0.05 * k), l2)
    } else {
        let a = -k;
        from_hsl(
            hue_towards(h, 250.0, 6.0 * a),
            (s * (1.0 + 0.07 * a)).min(1.0),
            l * (1.0 - 0.13 * a),
        )
    };
    [c[0], c[1], c[2], 255]
}

/// Deterministic random numbers.
#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub fn f(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, n: usize) -> usize {
        (self.next_u64() % n.max(1) as u64) as usize
    }
}

fn hash2(seed: u64, x: i64, y: i64) -> f32 {
    let mut h = seed
        ^ (x as u64).wrapping_mul(0x9E37_79B9)
        ^ (y as u64).wrapping_mul(0x85EB_CA6B).rotate_left(17);
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Smooth value noise in 0..1 with cells of `scale` texels.
fn value_noise(seed: u64, x: f32, y: f32, scale: f32) -> f32 {
    let (fx, fy) = (x / scale, y / scale);
    let (x0, y0) = (fx.floor() as i64, fy.floor() as i64);
    let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (s(tx), s(ty));
    let a = hash2(seed, x0, y0);
    let b = hash2(seed, x0 + 1, y0);
    let c = hash2(seed, x0, y0 + 1);
    let d = hash2(seed, x0 + 1, y0 + 1);
    (a + (b - a) * sx) + ((c + (d - c) * sx) - (a + (b - a) * sx)) * sy
}

/// Quantised speckle levels: mostly 0, some ±1, rare ±2.
fn speckle(r: f32, amount: f32) -> f32 {
    let a = amount.clamp(0.0, 1.0);
    if r < 0.04 * a {
        -2.0
    } else if r < 0.24 * a {
        -1.0
    } else if r > 1.0 - 0.04 * a {
        2.0
    } else if r > 1.0 - 0.22 * a {
        1.0
    } else {
        0.0
    }
}

/// How a face is painted.
#[derive(Clone, Debug)]
pub struct Material {
    pub pattern: String,
    pub color: [u8; 3],
    /// Second colour (grass top, ore, mortar, bark, stripes...).
    pub accent: Option<[u8; 3]>,
    /// `none`, `dark`, `light`, `bevel` (light top/left, dark bottom/right).
    pub border: String,
    /// Noise strength 0..2 (1 = default).
    pub noise: f32,
    pub seed: u64,
}

pub const PATTERNS: &[&str] = &[
    "solid",
    "noise",
    "dirt",
    "sand",
    "stone",
    "cobblestone",
    "planks",
    "log",
    "log_top",
    "bricks",
    "stone_bricks",
    "leaves",
    "grass_top",
    "grass_side",
    "ore",
    "wool",
    "metal",
    "gem",
    "fur",
    "scales",
    "skin",
    "glass",
    "checker",
    "stripes",
    "gradient",
    "obsidian",
    "netherrack",
    "slime",
    "hide",
    "feathers",
    "chitin",
    "cloth",
];

fn default_accent(pattern: &str, color: [u8; 3]) -> [u8; 3] {
    match pattern {
        "grass_side" => [0x79, 0x55, 0x3a],
        "bricks" => [0xb8, 0xb0, 0xa6],
        "stone_bricks" => [0x5c, 0x5c, 0x62],
        "ore" => [0x7d, 0x7d, 0x83],
        "log_top" => [0x5a, 0x40, 0x28],
        "stripes" | "checker" => {
            let s = shade(color, 1.8);
            [s[0], s[1], s[2]]
        }
        _ => {
            let s = shade(color, -1.5);
            [s[0], s[1], s[2]]
        }
    }
}

impl Material {
    pub fn new(pattern: &str, color: [u8; 3]) -> Material {
        Material {
            pattern: pattern.to_owned(),
            color,
            accent: None,
            border: String::new(),
            noise: 1.0,
            seed: 1,
        }
    }

    fn accent(&self) -> [u8; 3] {
        self.accent
            .unwrap_or_else(|| default_accent(&self.pattern, self.color))
    }

    /// Paints a `w` × `h` face. `face` varies the noise between faces.
    #[allow(clippy::needless_range_loop)] // pixel loops read best with x/y indices
    pub fn paint(&self, w: usize, h: usize, face: u64) -> Img {
        let seed = self
            .seed
            .wrapping_mul(31)
            .wrapping_add(face.wrapping_mul(1013));
        let mut rng = Rng::new(seed);
        let mut img = Img::new(w, h, shade(self.color, 0.0));
        let n = self.noise;
        let base = self.color;
        let acc = self.accent();
        let put =
            |img: &mut Img, x: usize, y: usize, c: [u8; 3], k: f32| img.set(x, y, shade(c, k));
        match self.pattern.as_str() {
            "solid" => {
                for y in 0..h {
                    for x in 0..w {
                        put(&mut img, x, y, base, speckle(rng.f(), 0.35 * n));
                    }
                }
            }
            "noise" | "dirt" | "sand" | "skin" | "netherrack" => {
                let amount = match self.pattern.as_str() {
                    "skin" => 0.25,
                    "sand" => 0.7,
                    "netherrack" => 1.4,
                    _ => 1.0,
                } * n;
                for y in 0..h {
                    for x in 0..w {
                        let blob = value_noise(seed, x as f32, y as f32, 3.0);
                        let k = speckle(rng.f(), amount)
                            + if blob > 0.7 {
                                0.6
                            } else if blob < 0.3 {
                                -0.6
                            } else {
                                0.0
                            } * amount;
                        let k = if self.pattern == "skin" {
                            (k * 0.3).clamp(-0.35, 0.35)
                        } else {
                            k.round().clamp(-2.0, 2.0)
                        };
                        put(&mut img, x, y, base, k);
                    }
                }
            }
            "stone" | "obsidian" => {
                for y in 0..h {
                    for x in 0..w {
                        let v = value_noise(seed, x as f32, y as f32, 2.5) * 0.7
                            + value_noise(seed ^ 7, x as f32, y as f32, 6.0) * 0.3;
                        let mut k = if v > 0.66 {
                            1.0
                        } else if v < 0.36 {
                            -1.0
                        } else {
                            0.0
                        };
                        if rng.f() < 0.06 * n {
                            k -= 1.0;
                        }
                        let c = if self.pattern == "obsidian" && v > 0.78 {
                            acc
                        } else {
                            base
                        };
                        put(&mut img, x, y, c, k);
                    }
                }
            }
            "cobblestone" => {
                // Voronoi stones with dark gaps.
                let cells: Vec<(f32, f32, f32)> = (0..((w * h) / 10).max(3))
                    .map(|_| {
                        (
                            rng.f() * w as f32,
                            rng.f() * h as f32,
                            [-1.0, 0.0, 0.0, 1.0][rng.range(4)],
                        )
                    })
                    .collect();
                for y in 0..h {
                    for x in 0..w {
                        let p = (x as f32 + 0.5, y as f32 + 0.5);
                        let mut d: Vec<(f32, f32)> = cells
                            .iter()
                            .map(|c| ((c.0 - p.0).powi(2) + (c.1 - p.1).powi(2), c.2))
                            .collect();
                        d.sort_by(|a, b| a.0.total_cmp(&b.0));
                        let edge = d.len() > 1 && (d[1].0.sqrt() - d[0].0.sqrt()) < 0.9;
                        let k = if edge {
                            -2.0
                        } else {
                            d[0].1 + speckle(rng.f(), 0.4 * n) * 0.5
                        };
                        put(&mut img, x, y, base, k.round());
                    }
                }
            }
            "planks" => {
                let row = 4.min(h.max(1));
                let rows = h.div_ceil(row);
                let seams: Vec<usize> = (0..rows).map(|_| rng.range(w.max(1))).collect();
                let tone: Vec<f32> = (0..rows)
                    .map(|_| [0.0, 0.0, -0.5, 0.5][rng.range(4)])
                    .collect();
                for y in 0..h {
                    let r = y / row;
                    for x in 0..w {
                        let grain = value_noise(seed, x as f32 * 0.35, y as f32 * 2.0, 1.5);
                        let mut k = tone[r]
                            + if grain > 0.72 {
                                1.0
                            } else if grain < 0.25 {
                                -1.0
                            } else {
                                0.0
                            };
                        if y % row == row - 1 {
                            k = -2.0;
                        }
                        if x == seams[r] && y % row != row - 1 {
                            k = -1.6;
                        }
                        put(&mut img, x, y, base, k.round().clamp(-2.0, 2.0));
                    }
                }
            }
            "log" => {
                let cols: Vec<f32> = (0..w)
                    .map(|_| [-1.0, 0.0, 0.0, 1.0, -2.0][rng.range(5)])
                    .collect();
                for y in 0..h {
                    for x in 0..w {
                        let mut k = cols[x];
                        if rng.f() < 0.12 * n {
                            k += [-1.0, 1.0][rng.range(2)];
                        }
                        put(&mut img, x, y, base, k.clamp(-2.0, 2.0));
                    }
                }
            }
            "log_top" => {
                let (cx, cy) = ((w as f32 - 1.0) / 2.0, (h as f32 - 1.0) / 2.0);
                for y in 0..h {
                    for x in 0..w {
                        let d = (x as f32 - cx).abs().max((y as f32 - cy).abs());
                        let ring = d.round() as i32;
                        let outer = x == 0 || y == 0 || x == w - 1 || y == h - 1;
                        if outer {
                            put(&mut img, x, y, acc, speckle(rng.f(), 0.8));
                        } else {
                            let k = if ring % 2 == 0 { 0.0 } else { -1.0 }
                                + speckle(rng.f(), 0.3 * n) * 0.5;
                            put(&mut img, x, y, base, k.round());
                        }
                    }
                }
            }
            "bricks" | "stone_bricks" => {
                let (bw, bh) = (8, 4);
                let tones: HashMap<(usize, usize), f32> = HashMap::new();
                let mut tones = tones;
                for y in 0..h {
                    let r = y / bh;
                    let off = if r % 2 == 1 { bw / 2 } else { 0 };
                    for x in 0..w {
                        let b = (x + off) / bw;
                        let mortar = y % bh == bh - 1 || (x + off) % bw == bw - 1;
                        if mortar {
                            put(
                                &mut img,
                                x,
                                y,
                                acc,
                                if self.pattern == "bricks" { 0.0 } else { -0.5 },
                            );
                            continue;
                        }
                        let t = *tones
                            .entry((r, b))
                            .or_insert_with(|| [-1.0, 0.0, 0.0, 1.0][rng.range(4)]);
                        let top = y % bh == 0;
                        let k = t + if top { 0.8 } else { 0.0 } + speckle(rng.f(), 0.5 * n) * 0.6;
                        put(&mut img, x, y, base, k.round().clamp(-2.0, 2.0));
                    }
                }
            }
            "leaves" => {
                for y in 0..h {
                    for x in 0..w {
                        let v = value_noise(seed, x as f32, y as f32, 2.0);
                        let r = rng.f();
                        let k = if r < 0.12 * n {
                            -2.0
                        } else if v > 0.62 {
                            1.0
                        } else if v < 0.35 {
                            -1.0
                        } else {
                            0.0
                        };
                        put(&mut img, x, y, base, k);
                    }
                }
            }
            "grass_top" | "slime" => {
                for y in 0..h {
                    for x in 0..w {
                        let v = value_noise(seed, x as f32, y as f32, 2.0);
                        let k = speckle(rng.f(), 0.9 * n)
                            + if v > 0.7 {
                                0.5
                            } else if v < 0.3 {
                                -0.5
                            } else {
                                0.0
                            };
                        put(&mut img, x, y, base, k.round().clamp(-2.0, 2.0));
                    }
                }
            }
            "grass_side" => {
                // Dirt (accent) with a fringe of grass (base) hanging from the top.
                let drips: Vec<usize> = (0..w).map(|_| 2 + rng.range(3)).collect();
                for y in 0..h {
                    for x in 0..w {
                        if y < drips[x] || (y == drips[x] && rng.f() < 0.25) {
                            let k = if y + 1 == drips[x] {
                                -1.0
                            } else {
                                speckle(rng.f(), 0.8)
                            };
                            put(&mut img, x, y, base, k);
                        } else {
                            let v = value_noise(seed, x as f32, y as f32, 3.0);
                            let k = speckle(rng.f(), n)
                                + if v > 0.7 {
                                    0.5
                                } else if v < 0.3 {
                                    -0.5
                                } else {
                                    0.0
                                };
                            put(&mut img, x, y, acc, k.round().clamp(-2.0, 2.0));
                        }
                    }
                }
            }
            "ore" => {
                // Stone (accent) with clusters of ore (base).
                for y in 0..h {
                    for x in 0..w {
                        let v = value_noise(seed, x as f32, y as f32, 2.5);
                        let k = if v > 0.66 {
                            1.0
                        } else if v < 0.36 {
                            -1.0
                        } else {
                            0.0
                        };
                        put(&mut img, x, y, acc, k);
                    }
                }
                let clusters = ((w * h) as f32 / 40.0).ceil().max(2.0) as usize;
                for _ in 0..clusters {
                    let (cx, cy) = (rng.range(w), rng.range(h));
                    for (dx, dy, k) in [
                        (0i32, 0i32, 1.0f32),
                        (1, 0, 0.0),
                        (0, 1, -1.0),
                        (1, 1, -2.0),
                        (-1, 0, 0.0),
                    ] {
                        if rng.f() < 0.85 {
                            let (x, y) = (cx as i32 + dx, cy as i32 + dy);
                            if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                                put(&mut img, x as usize, y as usize, base, k);
                            }
                        }
                    }
                }
            }
            "wool" => {
                for y in 0..h {
                    for x in 0..w {
                        let weave = if (x + y) % 4 == 0 {
                            -1.0
                        } else if (x + 2 * y) % 5 == 0 {
                            1.0
                        } else {
                            0.0
                        };
                        let k = weave * 0.8 + speckle(rng.f(), 0.4 * n) * 0.6;
                        put(&mut img, x, y, base, k.round());
                    }
                }
            }
            "metal" => {
                // Brushed metal: light top, dark bottom, a diagonal glint,
                // sparse bright pixels and darker scratches.
                for y in 0..h {
                    for x in 0..w {
                        let t = if h > 1 {
                            y as f32 / (h - 1) as f32
                        } else {
                            0.5
                        };
                        let mut k: f32 = if t < 0.25 {
                            1.0
                        } else if t > 0.75 {
                            -1.0
                        } else {
                            0.0
                        };
                        let diag = (x as i64 - y as i64).rem_euclid(9);
                        if diag == 0 && w > 3 && h > 3 {
                            k += 1.0;
                        }
                        let r = rng.f();
                        if r < 0.05 * n {
                            k += 1.0;
                        } else if r < 0.11 * n {
                            k -= 1.0;
                        }
                        put(&mut img, x, y, base, k.clamp(-2.0, 2.0));
                    }
                }
            }
            "gem" => {
                for y in 0..h {
                    for x in 0..w {
                        let d = (x + y) % 6;
                        let k = match d {
                            0 => 2.0,
                            1 => 1.0,
                            4 | 5 => -1.0,
                            _ => 0.0,
                        };
                        put(&mut img, x, y, base, k);
                    }
                }
            }
            "fur" => {
                // Soft vertical clumps of strands (noise stretched along y), with a
                // few darker strand tips: reads as fur, not as dirt.
                for y in 0..h {
                    for x in 0..w {
                        let v = value_noise(seed, x as f32 * 1.0, y as f32 * 0.35, 2.0);
                        let mut k: f32 = if v > 0.7 {
                            0.8
                        } else if v < 0.3 {
                            -0.8
                        } else {
                            0.0
                        };
                        if rng.f() < 0.07 * n {
                            k -= 0.8;
                        }
                        put(&mut img, x, y, base, k * n.min(1.5));
                    }
                }
            }
            "hide" => {
                // Smooth mob skin: big soft patches of ±1 shade, rare flecks.
                for y in 0..h {
                    for x in 0..w {
                        let v = value_noise(seed, x as f32, y as f32, 4.0);
                        let mut k: f32 = if v > 0.74 {
                            0.6
                        } else if v < 0.26 {
                            -0.6
                        } else {
                            0.0
                        };
                        if rng.f() < 0.04 * n {
                            k += if rng.f() < 0.5 { 0.7 } else { -0.7 };
                        }
                        put(&mut img, x, y, base, k * n.min(1.5));
                    }
                }
            }
            "feathers" => {
                // Overlapping rows of feather tips, each with a shadowed lower edge.
                for y in 0..h {
                    for x in 0..w {
                        let row = y / 3;
                        let xx = (x + if row % 2 == 1 { 2 } else { 0 }) % 4;
                        let yy = y % 3;
                        let k = match (xx, yy) {
                            (_, 2) if xx != 3 => -1.0,
                            (3, _) => -0.5,
                            (1, 0) => 0.8,
                            _ => 0.0,
                        };
                        put(&mut img, x, y, base, k + speckle(rng.f(), 0.2 * n));
                    }
                }
            }
            "chitin" => {
                // Glossy plates: a highlight streak near the top and segment seams.
                for y in 0..h {
                    for x in 0..w {
                        let seam = h >= 6 && y % 4 == 3;
                        let k = if seam {
                            -1.2
                        } else if y % 4 == 0 && (x + y / 4) % 5 < 2 {
                            1.4
                        } else if y % 4 == 0 {
                            0.6
                        } else {
                            0.0
                        };
                        put(&mut img, x, y, base, k);
                    }
                }
            }
            "cloth" => {
                // Fine weave with a seam every few rows (robes, capes, banners).
                for y in 0..h {
                    for x in 0..w {
                        let k = if h >= 8 && y % 6 == 5 {
                            -1.0
                        } else if (x + y) % 2 == 0 && (x / 2 + y) % 3 == 0 {
                            0.35
                        } else {
                            0.0
                        };
                        put(&mut img, x, y, base, k + speckle(rng.f(), 0.25 * n));
                    }
                }
            }
            "scales" => {
                for y in 0..h {
                    for x in 0..w {
                        let row = y / 3;
                        let xx = (x + if row % 2 == 1 { 2 } else { 0 }) % 4;
                        let yy = y % 3;
                        let k = match (xx, yy) {
                            (0, _) | (_, 2) => -1.0,
                            (1, 0) | (2, 0) => 1.0,
                            _ => 0.0,
                        };
                        put(&mut img, x, y, base, k);
                    }
                }
            }
            "glass" => {
                for y in 0..h {
                    for x in 0..w {
                        let frame = x == 0 || y == 0 || x == w - 1 || y == h - 1;
                        let streak = (x + y) % 7 == 3 || (x + y) % 7 == 4 && x % 2 == 0;
                        let k = if frame {
                            -1.0
                        } else if streak {
                            2.0
                        } else {
                            1.0
                        };
                        put(&mut img, x, y, base, k);
                    }
                }
            }
            "checker" => {
                for y in 0..h {
                    for x in 0..w {
                        let c = if (x / 2 + y / 2) % 2 == 0 { base } else { acc };
                        put(&mut img, x, y, c, speckle(rng.f(), 0.3 * n));
                    }
                }
            }
            "stripes" => {
                for y in 0..h {
                    for x in 0..w {
                        let c = if (y / 2) % 2 == 0 { base } else { acc };
                        put(&mut img, x, y, c, speckle(rng.f(), 0.3 * n));
                    }
                }
            }
            "gradient" => {
                for y in 0..h {
                    for x in 0..w {
                        let t = if h > 1 {
                            y as f32 / (h - 1) as f32
                        } else {
                            0.5
                        };
                        put(
                            &mut img,
                            x,
                            y,
                            base,
                            (1.0 - 2.0 * t).round() + speckle(rng.f(), 0.25 * n) * 0.0,
                        );
                    }
                }
            }
            _ => {
                for y in 0..h {
                    for x in 0..w {
                        put(&mut img, x, y, base, speckle(rng.f(), 0.5 * n));
                    }
                }
            }
        }
        // Edges: Minecraft mobs and items have crisp darker outlines or bevels.
        match self.border.as_str() {
            "dark" | "outline" => {
                for y in 0..h {
                    for x in 0..w {
                        if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                            img.set(x, y, shade(base, -2.0));
                        }
                    }
                }
            }
            "light" => {
                for y in 0..h {
                    for x in 0..w {
                        if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                            img.set(x, y, shade(base, 1.0));
                        }
                    }
                }
            }
            "bevel" => {
                for y in 0..h {
                    for x in 0..w {
                        if (y == 0 || x == 0) && w > 2 && h > 2 {
                            img.set(x, y, shade(base, 1.0));
                        } else if (y == h - 1 || x == w - 1) && w > 2 && h > 2 {
                            img.set(x, y, shade(base, -1.0));
                        }
                    }
                }
            }
            _ => {}
        }
        img
    }
}

/// A shade step applied to a pixel, keeping its alpha.
pub fn shift(c: Rgba, k: f32) -> Rgba {
    if c[3] == 0 || k == 0.0 {
        return c;
    }
    let s = shade([c[0], c[1], c[2]], k);
    [s[0], s[1], s[2], c[3]]
}

/// Which way a face points, for painted lighting.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Facing {
    Top,
    Bottom,
    /// A side face; `long` faces run along the creature's length (east/west).
    Side {
        long: bool,
        back: bool,
    },
}

/// Painted mob lighting like vanilla textures: lighter tops, a bright rim on
/// the top row of side faces, darker lower rows (ambient occlusion) and a
/// darker underside. `strength` 1 = default.
pub fn mob_shading(img: &mut Img, facing: Facing, strength: f32) {
    let (w, h) = (img.w, img.h);
    for y in 0..h {
        for x in 0..w {
            let k = match facing {
                Facing::Top => 0.45,
                Facing::Bottom => -1.1,
                Facing::Side { .. } if h >= 3 => {
                    if y == 0 {
                        0.55
                    } else if y == h - 1 {
                        -0.9
                    } else if (y as f32) >= h as f32 * 0.7 {
                        -0.45
                    } else {
                        0.0
                    }
                }
                Facing::Side { .. } => 0.0,
            };
            let c = img.get(x, y);
            img.set(x, y, shift(c, k * strength));
        }
    }
}

/// A lighter (or other colour) underside: the whole bottom face plus the lower
/// `frac` of the side faces, with a dithered edge.
pub fn paint_belly(img: &mut Img, facing: Facing, color: [u8; 3], frac: f32, seed: u64) {
    let (w, h) = (img.w, img.h);
    let mut rng = Rng::new(seed ^ 0xbe11);
    match facing {
        Facing::Bottom => {
            for y in 0..h {
                for x in 0..w {
                    img.set(x, y, shade(color, speckle(rng.f(), 0.3)));
                }
            }
        }
        Facing::Side { .. } => {
            let rows = ((h as f32 * frac).round() as usize).min(h);
            if rows == 0 {
                return;
            }
            let start = h - rows;
            for y in start..h {
                for x in 0..w {
                    // Dither the top row of the belly into the coat.
                    if y == start && rows >= 2 && (x + y) % 2 == 0 {
                        continue;
                    }
                    img.set(x, y, shade(color, speckle(rng.f(), 0.3)));
                }
            }
        }
        Facing::Top => {}
    }
}

/// Coat markings: `spots` (cow patches), `bands` (bee/tiger stripes across the
/// length), `back` (a darker dorsal stripe), `speckles` (sparse dots), `socks`
/// (darker lower part, for legs).
pub fn paint_markings(
    img: &mut Img,
    facing: Facing,
    kind: &str,
    color: [u8; 3],
    amount: f32,
    seed: u64,
) -> Result<(), String> {
    let (w, h) = (img.w, img.h);
    let mut rng = Rng::new(seed ^ 0x5eed);
    for y in 0..h {
        for x in 0..w {
            let paint = match kind {
                "spots" | "patches" => {
                    value_noise(seed ^ 0x77, x as f32, y as f32, 4.0) > 1.0 - 0.32 * amount
                }
                "bands" | "stripes" => {
                    let c = match facing {
                        Facing::Side { long: true, .. } => Some(x),
                        Facing::Top | Facing::Bottom => Some(y),
                        Facing::Side { long: false, .. } => None,
                    };
                    c.is_some_and(|c| (c / 2) % 2 == 1)
                }
                "back" | "dorsal" => match facing {
                    Facing::Top => {
                        let m = w as f32 / 2.0;
                        ((x as f32 + 0.5) - m).abs() <= (w as f32 * 0.18 * amount).max(0.6)
                    }
                    Facing::Side { .. } => y == 0,
                    Facing::Bottom => false,
                },
                "speckles" | "dots" => rng.f() < 0.08 * amount,
                // Hair or a cap: the whole top, the upper rows of the sides (more at
                // the back), with a ragged fringe.
                "cap" | "hair" => match facing {
                    Facing::Top => true,
                    Facing::Bottom => false,
                    Facing::Side { back: true, .. } => y < h * 3 / 4,
                    Facing::Side { long, .. } => {
                        let rows = (h as f32 * 0.22 * amount).round().max(1.0) as usize;
                        let fringe = usize::from((x * 7 + 3) % 5 < 2);
                        let extra = if long {
                            usize::from(x as f32 > w as f32 * 0.6)
                        } else {
                            0
                        };
                        y < rows + fringe + extra
                    }
                },
                "socks" => {
                    matches!(facing, Facing::Side { .. })
                        && y as f32 >= h as f32 * (1.0 - 0.35 * amount)
                }
                other => {
                    return Err(format!(
                        "unknown markings \"{other}\" (spots, bands, back, speckles, socks, cap)"
                    ));
                }
            };
            if paint {
                let k = speckle(rng.f(), 0.3);
                img.set(x, y, shade(color, k));
            }
        }
    }
    Ok(())
}

/// Draws ASCII pixel art over an image. `.` and space keep the pixel.
/// `colors` maps characters to colours.
pub fn draw_art(
    img: &mut Img,
    rows: &[String],
    colors: &HashMap<char, Rgba>,
    at: (i64, i64),
) -> Result<(), String> {
    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            if ch == '.' || ch == ' ' {
                continue;
            }
            let c = colors
                .get(&ch)
                .ok_or_else(|| format!("art uses '{ch}' but \"colors\" does not define it"))?;
            let (px, py) = (at.0 + x as i64, at.1 + y as i64);
            if px >= 0 && py >= 0 {
                img.set(px as usize, py as usize, *c);
            }
        }
    }
    Ok(())
}

/// Texture atlas built with shelf packing.
pub struct Atlas {
    pub w: usize,
    pub h: usize,
    pub img: Img,
}

/// Packs rectangles (`w`, `h`) into the smallest power-of-two atlas
/// (at least `min` square, Minecraft-style 16/32/64/128...). Returns the
/// atlas size and the top-left corner of every rectangle.
pub fn pack(sizes: &[(usize, usize)], min: usize) -> (usize, usize, Vec<(usize, usize)>) {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by(|a, b| {
        sizes[*b]
            .1
            .cmp(&sizes[*a].1)
            .then(sizes[*b].0.cmp(&sizes[*a].0))
    });
    let mut side = min.max(1).next_power_of_two();
    loop {
        for (w, h) in [(side, side), (side * 2, side)] {
            let mut pos = vec![(0, 0); sizes.len()];
            let (mut x, mut y, mut row_h) = (0usize, 0usize, 0usize);
            let mut ok = true;
            for &i in &order {
                let (rw, rh) = sizes[i];
                if rw > w {
                    ok = false;
                    break;
                }
                if x + rw > w {
                    x = 0;
                    y += row_h;
                    row_h = 0;
                }
                if y + rh > h {
                    ok = false;
                    break;
                }
                pos[i] = (x, y);
                x += rw;
                row_h = row_h.max(rh);
            }
            if ok {
                return (w, h, pos);
            }
        }
        side *= 2;
    }
}

impl Atlas {
    pub fn new(w: usize, h: usize) -> Atlas {
        Atlas {
            w,
            h,
            img: Img::new(w, h, [0, 0, 0, 0]),
        }
    }

    /// Copies `face` into the UV rectangle `[u1, v1, u2, v2]` (pixels;
    /// u2 < u1 or v2 < v1 mean a mirrored face, like box UV's up/down).
    pub fn blit(&mut self, face: &Img, uv: [f64; 4]) {
        let (w, h) = (face.w, face.h);
        if w == 0 || h == 0 {
            return;
        }
        let sx = (uv[2] - uv[0]) / w as f64;
        let sy = (uv[3] - uv[1]) / h as f64;
        for y in 0..h {
            for x in 0..w {
                let ax = (uv[0] + (x as f64 + 0.5) * sx).floor();
                let ay = (uv[1] + (y as f64 + 0.5) * sy).floor();
                if ax >= 0.0 && ay >= 0.0 {
                    self.img.set(ax as usize, ay as usize, face.get(x, y));
                }
            }
        }
    }

    pub fn png_data_url(&self) -> String {
        use base64::Engine;
        let mut img = image::RgbaImage::new(self.w as u32, self.h as u32);
        for y in 0..self.h {
            for x in 0..self.w {
                img.put_pixel(x as u32, y as u32, image::Rgba(self.img.get(x, y)));
            }
        }
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("encoding a PNG in memory cannot fail");
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_paints() {
        for p in PATTERNS {
            let m = Material::new(p, [0x8a, 0x5a, 0x3a]);
            let img = m.paint(16, 16, 0);
            assert_eq!(img.px.len(), 256, "{p}");
            let distinct: std::collections::HashSet<_> = img.px.iter().collect();
            assert!(
                distinct.len() > 1 || *p == "solid",
                "{p} should have texture"
            );
        }
    }

    #[test]
    fn shades_order() {
        let c = [120, 160, 80];
        let sum = |c: Rgba| c[0] as u32 + c[1] as u32 + c[2] as u32;
        assert!(sum(shade(c, -2.0)) < sum(shade(c, -1.0)));
        assert!(sum(shade(c, -1.0)) < sum(shade(c, 0.0)));
        assert!(sum(shade(c, 1.0)) > sum(shade(c, 0.0)));
        assert!(sum(shade(c, 2.0)) > sum(shade(c, 1.0)));
    }

    #[test]
    fn packing_fits() {
        let (w, h, pos) = pack(&[(32, 16), (24, 12), (16, 8), (8, 8)], 16);
        assert!(w.is_power_of_two() && h.is_power_of_two());
        for (i, (x, y)) in pos.iter().enumerate() {
            let s = [(32, 16), (24, 12), (16, 8), (8, 8)][i];
            assert!(x + s.0 <= w && y + s.1 <= h);
        }
    }

    #[test]
    fn art_draws() {
        let mut img = Img::new(4, 2, [0; 4]);
        let colors: HashMap<char, Rgba> = [('#', [255, 0, 0, 255])].into();
        draw_art(&mut img, &["#..#".into(), ".##.".into()], &colors, (0, 0)).unwrap();
        assert_eq!(img.get(0, 0), [255, 0, 0, 255]);
        assert_eq!(img.get(1, 0), [0; 4]);
        assert!(draw_art(&mut img, &["x".into()], &colors, (0, 0)).is_err());
    }
}
