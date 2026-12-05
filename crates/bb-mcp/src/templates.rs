//! Body templates: ready-made skeletons with vanilla Minecraft proportions
//! (quadruped, biped, bird, fish, insect, slime) and block shapes (crate,
//! machine, pillar, chest, plant, slab, stairs, ore). A template expands into
//! a normal Minecraft spec (parts + animations + palette) that the agent
//! customises with overrides, so every mob starts from a body that works.

use serde_json::{Map, Value, json};

use crate::palette::parse_color;
use crate::pixel::shade;

type Res<T> = Result<T, String>;

pub const TEMPLATES: &[(&str, &[&str])] = &[
    ("quadruped", &["pig", "cow", "wolf", "cat", "bear"]),
    ("biped", &["humanoid", "villager", "chibi", "golem"]),
    ("bird", &["chicken", "parrot"]),
    ("fish", &["cod", "tropical"]),
    ("insect", &["bee", "spider"]),
    ("slime", &["slime"]),
    ("item", &["sword", "pickaxe", "axe", "shovel", "hoe", "gem"]),
    (
        "block",
        &[
            "crate", "machine", "pillar", "chest", "plant", "slab", "stairs", "ore",
        ],
    ),
];

pub const FACES: &[&str] = &["normal", "cute", "angry", "sleepy", "glow", "beady", "none"];

fn hex(c: [u8; 4]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// Fills the template colour roles the spec did not set, derived from `main`.
fn fill_palette(root: &mut Map<String, Value>, template: &str, build: &str) -> Res<()> {
    let pal = root
        .entry("palette")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("\"palette\" must be an object")?;
    let default_main = match (template, build) {
        (_, "pig") => "#f0a5a2",
        (_, "cow") => "#4a3426",
        (_, "wolf") => "#d6d0c8",
        (_, "cat") => "#e8b25a",
        (_, "bear") => "#f2f0ea",
        (_, "villager") => "#bd8b72",
        (_, "golem") => "#c9c3b8",
        (_, "chicken") => "#f4f4f0",
        (_, "parrot") => "#d8342c",
        (_, "cod") => "#b39b72",
        (_, "tropical") => "#ff8a3d",
        (_, "bee") => "#f2c037",
        (_, "spider") => "#4a3d34",
        ("block", "pillar") => "#7a5a38",
        ("slime", _) => "#6cc24a",
        ("block", "crate") | ("block", "chest") => "#a87a46",
        ("block", "plant") => "#4f9a3a",
        ("item", "gem") => "#3ee0c4",
        ("item", _) => "#d8dde3",
        ("block", _) => "#8f9198",
        _ => "#c48a5a",
    };
    let main = pal
        .get("main")
        .and_then(Value::as_str)
        .and_then(parse_color)
        .unwrap_or_else(|| parse_color(default_main).unwrap_or([200, 140, 90]));
    pal.entry("main").or_insert_with(|| json!(default_main));
    let defaults: [(&str, String); 12] = [
        ("hair", "#4a3020".into()),
        (
            "dark",
            match build {
                "humanoid" | "chibi" => "#3b3f6b".into(),
                "pig" => "#c4737c".into(),
                _ => hex(shade(main, -2.2)),
            },
        ),
        ("belly", hex(shade(main, 1.6))),
        (
            "accent",
            match build {
                "chicken" | "parrot" | "bee" => "#f2a93b".into(),
                "humanoid" => "#3d8bd6".into(),
                "chibi" => "#7a5cd6".into(),
                "villager" => "#6b4a2f".into(),
                "machine" => "#ff9a2e".into(),
                "ore" => "#3ee0c4".into(),
                "plant" => "#ff5d8f".into(),
                "chest" => "#d9b14a".into(),
                "golem" => "#5f9c3e".into(),
                "sword" => "#f2c14e".into(),
                _ => hex(shade(main, -1.0)),
            },
        ),
        (
            "eye",
            match build {
                "spider" => "#ff3b3b".into(),
                "golem" => "#c8402e".into(),
                _ => "#3b2a20".into(),
            },
        ),
        ("ink", "#1b1512".into()),
        ("white", "#f4f1ea".into()),
        (
            "nose",
            match build {
                "pig" => hex(shade(main, -1.2)),
                "cow" => "#c99a86".into(),
                "chicken" => "#d8342c".into(),
                _ => hex(shade(main, -1.4)),
            },
        ),
        ("horn", "#e8dcc0".into()),
        ("wood", "#8a5a33".into()),
        ("wood_dark", "#5a3a22".into()),
        ("trim", hex(shade(main, -3.5))),
    ];
    for (k, v) in defaults {
        pal.entry(k).or_insert_with(|| json!(v));
    }
    Ok(())
}

/// Eye/face pixel art for a front face `w` wide and `h` tall, eyes on `row`.
pub fn face_art(style: &str, w: usize, h: usize, row: usize) -> Res<Vec<String>> {
    if !FACES.contains(&style) {
        return Err(format!(
            "unknown face \"{style}\" (use one of: {})",
            FACES.join(", ")
        ));
    }
    let mut g = vec![vec!['.'; w]; h];
    let mut put = |x: i64, y: i64, c: char| {
        if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
            g[y as usize][x as usize] = c;
        }
    };
    let (w_i, r) = (w as i64, row as i64);
    let (l, rr) = if w >= 6 {
        // Two-pixel eyes; left eye at (l, l+1), right at (rr, rr+1).
        let l = w_i / 2 - 3 + i64::from(w >= 10);
        (l, w_i - 2 - l)
    } else {
        (w_i / 2 - 2, w_i / 2 + 1)
    };
    let small = w < 6;
    match style {
        "normal" => {
            if small {
                put(l, r, '#');
                put(rr, r, '#');
            } else {
                put(l, r, 'w');
                put(l + 1, r, '#');
                put(rr, r, '#');
                put(rr + 1, r, 'w');
            }
        }
        "cute" => {
            if small {
                put(l, r, '#');
                put(rr, r, '#');
            } else {
                for (x, hl) in [(l, l + 1), (rr, rr + 1)] {
                    put(x, r, '#');
                    put(x + 1, r, '#');
                    put(x, r + 1, '#');
                    put(x + 1, r + 1, '#');
                    put(hl, r, 'w');
                }
                put(l - 1, r + 2, 'p');
                put(rr + 2, r + 2, 'p');
            }
        }
        "angry" => {
            put(l, r, if small { '#' } else { 'w' });
            put(rr + i64::from(!small), r, if small { '#' } else { 'w' });
            if !small {
                put(l + 1, r, 'e');
                put(rr, r, 'e');
            }
            put(l, r - 1, 'b');
            put(l + 1, r - 1, 'b');
            put(rr, r - 1, 'b');
            put(rr + 1, r - 1, 'b');
            put(l + 1, r, '#');
            put(rr, r, '#');
        }
        "sleepy" => {
            put(l, r, 'b');
            put(rr, r, 'b');
            if !small {
                put(l + 1, r, 'b');
                put(rr + 1, r, 'b');
            }
        }
        "glow" => {
            put(l, r, 'e');
            put(rr, r, 'e');
            if !small {
                put(l + 1, r, 'e');
                put(rr + 1, r, 'e');
            }
        }
        "beady" => {
            put(l + i64::from(!small), r, '#');
            put(rr, r, '#');
        }
        _ => {}
    }
    Ok(g.into_iter().map(|r| r.into_iter().collect()).collect())
}

fn bx(name: &str, from: [f64; 3], to: [f64; 3], color: &str, material: &str) -> Value {
    json!({"name": name, "type": "box", "from": from, "to": to, "color": color, "material": material})
}

fn with(mut v: Value, extra: Value) -> Value {
    if let (Value::Object(a), Value::Object(b)) = (&mut v, extra) {
        for (k, x) in b {
            a.insert(k, x);
        }
    }
    v
}

fn part(name: &str, parent: Option<&str>, pivot: [f64; 3], shapes: Vec<Value>) -> Value {
    let mut p = json!({"name": name, "pivot": pivot, "shapes": shapes});
    if let Some(par) = parent {
        p["parent"] = json!(par);
    }
    p
}

fn mirrored(mut p: Value) -> Value {
    p["mirror_x"] = json!(true);
    p
}

struct Ctx {
    face: String,
    coat: String,
    markings: Option<Value>,
    belly: bool,
}

impl Ctx {
    /// The main coat of a body/head shape: material, markings, belly.
    fn coat(&self, v: Value, belly: bool) -> Value {
        let mut v = with(v, json!({"material": self.coat}));
        if let Some(m) = &self.markings {
            v["markings"] = m.clone();
        }
        if belly && self.belly {
            v["belly"] = json!("belly");
        }
        v
    }

    fn head(&self, v: Value, w: usize, h: usize, row: usize) -> Res<Value> {
        let art = face_art(&self.face, w, h, row)?;
        Ok(with(
            self.coat(v, false),
            json!({"faces": {"north": {"art": art, "at": [0, 0]}}}),
        ))
    }
}

fn anim(name: &str, preset: &str, extra: Value) -> Value {
    with(json!({"name": name, "preset": preset}), extra)
}

type Built = (Vec<Value>, Vec<Value>);

fn quadruped(c: &Ctx, build: &str) -> Res<Built> {
    let legs4 = json!([
        "leg_front_right",
        "leg_front_left",
        "leg_back_right",
        "leg_back_left"
    ]);
    let leg = |name: &str, pivot: [f64; 3], from: [f64; 3], to: [f64; 3], color: &str| {
        mirrored(part(
            name,
            Some("body"),
            pivot,
            vec![with(
                c.coat(bx(name, from, to, color, ""), false),
                json!({"markings": {"type": "socks", "color": "dark", "amount": 0.6}}),
            )],
        ))
    };
    let mut parts = Vec::new();
    let mut has_tail = true;
    let mut ears = vec![];
    match build {
        "pig" => {
            parts.push(part(
                "body",
                None,
                [0.0, 10.0, 0.0],
                vec![c.coat(
                    bx("body", [-5.0, 6.0, -8.0], [5.0, 14.0, 8.0], "main", ""),
                    true,
                )],
            ));
            parts.push(part("head", Some("body"), [0.0, 12.0, -7.0], vec![
                c.head(bx("head", [-4.0, 8.0, -15.0], [4.0, 16.0, -7.0], "main", ""), 8, 8, 3)?,
                with(bx("snout", [-2.0, 9.0, -16.0], [2.0, 12.0, -15.0], "nose", "hide"), json!({"faces": {"north": {"art": ["....", "#..#"], "colors": {"#": "trim"}, "at": [0, 1]}}})),
            ]));
            parts.push(mirrored(part(
                "ear_right",
                Some("head"),
                [3.0, 16.0, -12.0],
                vec![with(
                    bx(
                        "ear",
                        [1.5, 15.0, -13.0],
                        [4.5, 17.0, -12.0],
                        "nose",
                        "hide",
                    ),
                    json!({"rotation": [-25, 0, -20], "origin": [3.0, 16.0, -12.5]}),
                )],
            )));
            parts.push(leg(
                "leg_front_right",
                [3.0, 6.0, -5.0],
                [1.0, 0.0, -7.0],
                [5.0, 6.0, -3.0],
                "main",
            ));
            parts.push(leg(
                "leg_back_right",
                [3.0, 6.0, 5.0],
                [1.0, 0.0, 3.0],
                [5.0, 6.0, 7.0],
                "main",
            ));
            parts.push(part(
                "tail",
                Some("body"),
                [0.0, 12.0, 8.0],
                vec![bx(
                    "tail",
                    [-0.5, 11.0, 8.0],
                    [0.5, 13.0, 9.0],
                    "nose",
                    "hide",
                )],
            ));
            ears.push("ear_right");
        }
        "cow" => {
            parts.push(part(
                "body",
                None,
                [0.0, 15.0, 0.0],
                vec![c.coat(
                    bx("body", [-6.0, 10.0, -9.0], [6.0, 20.0, 9.0], "main", ""),
                    false,
                )],
            ));
            parts.push(part("head", Some("body"), [0.0, 19.0, -9.0], vec![
                c.head(bx("head", [-4.0, 15.0, -15.0], [4.0, 23.0, -9.0], "main", ""), 8, 8, 3)?,
                with(bx("muzzle", [-3.0, 15.0, -16.0], [3.0, 19.0, -15.0], "nose", "hide"), json!({"faces": {"north": {"art": ["......", ".#..#."], "colors": {"#": "trim"}, "at": [0, 1]}}})),
                with(bx("horn", [4.0, 21.0, -12.0], [5.0, 24.0, -11.0], "horn", "solid"), json!({"mirror_x": true, "border": "bevel"})),
            ]));
            parts.push(mirrored(part(
                "ear_right",
                Some("head"),
                [4.0, 20.0, -11.0],
                vec![bx(
                    "ear",
                    [4.0, 19.0, -12.0],
                    [6.0, 21.0, -11.0],
                    "main",
                    "hide",
                )],
            )));
            parts.push(leg(
                "leg_front_right",
                [4.0, 10.0, -6.0],
                [2.0, 0.0, -8.0],
                [6.0, 10.0, -4.0],
                "main",
            ));
            parts.push(leg(
                "leg_back_right",
                [4.0, 10.0, 6.0],
                [2.0, 0.0, 5.0],
                [6.0, 10.0, 9.0],
                "main",
            ));
            parts.push(part(
                "tail",
                Some("body"),
                [0.0, 19.0, 9.0],
                vec![bx(
                    "tail",
                    [-0.5, 11.0, 9.0],
                    [0.5, 19.0, 10.0],
                    "main",
                    "hide",
                )],
            ));
            ears.push("ear_right");
        }
        "wolf" => {
            parts.push(part(
                "body",
                None,
                [0.0, 10.0, 0.0],
                vec![
                    c.coat(
                        bx("body", [-3.0, 8.0, -2.0], [3.0, 13.0, 7.0], "main", ""),
                        true,
                    ),
                    c.coat(
                        bx("mane", [-4.0, 7.0, -6.0], [4.0, 14.0, -1.0], "main", ""),
                        true,
                    ),
                ],
            ));
            parts.push(part("head", Some("body"), [0.0, 12.0, -6.0], vec![
                c.head(bx("head", [-3.0, 9.0, -10.0], [3.0, 15.0, -6.0], "main", ""), 6, 6, 2)?,
                with(bx("snout", [-1.5, 9.0, -13.0], [1.5, 12.0, -10.0], "belly", "hide"), json!({"faces": {"north": {"art": ["...", "###"], "colors": {"#": "ink"}, "at": [0, 0]}}})),
            ]));
            parts.push(mirrored(part(
                "ear_right",
                Some("head"),
                [2.0, 15.0, -8.0],
                vec![bx(
                    "ear",
                    [1.0, 15.0, -8.0],
                    [3.0, 17.0, -7.0],
                    "main",
                    "fur",
                )],
            )));
            parts.push(leg(
                "leg_front_right",
                [2.0, 8.0, -3.0],
                [1.0, 0.0, -4.0],
                [3.0, 8.0, -2.0],
                "main",
            ));
            parts.push(leg(
                "leg_back_right",
                [2.0, 8.0, 5.0],
                [1.0, 0.0, 4.0],
                [3.0, 8.0, 6.0],
                "main",
            ));
            parts.push(part(
                "tail",
                Some("body"),
                [0.0, 12.0, 7.0],
                vec![with(
                    c.coat(
                        bx("tail", [-1.0, 4.0, 7.0], [1.0, 12.0, 9.0], "main", ""),
                        false,
                    ),
                    json!({"rotation": [35, 0, 0], "origin": [0.0, 12.0, 8.0]}),
                )],
            ));
            ears.push("ear_right");
        }
        "cat" => {
            parts.push(part(
                "body",
                None,
                [0.0, 8.0, 0.0],
                vec![c.coat(
                    bx("body", [-2.0, 6.0, -8.0], [2.0, 11.0, 8.0], "main", ""),
                    true,
                )],
            ));
            parts.push(part("head", Some("body"), [0.0, 10.0, -8.0], vec![
                c.head(bx("head", [-3.0, 8.0, -13.0], [3.0, 12.0, -8.0], "main", ""), 6, 4, 1)?,
                with(bx("nose", [-1.5, 8.0, -14.0], [1.5, 10.0, -13.0], "belly", "hide"), json!({"faces": {"north": {"art": [".#."], "colors": {"#": "nose"}, "at": [0, 0]}}})),
            ]));
            parts.push(mirrored(part(
                "ear_right",
                Some("head"),
                [2.0, 12.0, -10.0],
                vec![bx(
                    "ear",
                    [1.0, 12.0, -11.0],
                    [3.0, 13.0, -9.0],
                    "main",
                    "fur",
                )],
            )));
            parts.push(leg(
                "leg_front_right",
                [1.5, 6.0, -6.0],
                [0.5, 0.0, -7.0],
                [2.5, 6.0, -5.0],
                "main",
            ));
            parts.push(leg(
                "leg_back_right",
                [1.5, 6.0, 6.0],
                [0.5, 0.0, 5.0],
                [2.5, 6.0, 7.0],
                "main",
            ));
            parts.push(part(
                "tail",
                Some("body"),
                [0.0, 10.0, 8.0],
                vec![with(
                    c.coat(
                        bx("tail", [-0.5, 9.5, 8.0], [0.5, 10.5, 15.0], "main", ""),
                        false,
                    ),
                    json!({"rotation": [-25, 0, 0], "origin": [0.0, 10.0, 8.0]}),
                )],
            ));
            parts.push(part(
                "tail_tip",
                Some("tail"),
                [0.0, 12.9, 14.3],
                vec![with(
                    bx(
                        "tail_tip",
                        [-0.5, 12.4, 14.3],
                        [0.5, 13.4, 19.3],
                        "dark",
                        "fur",
                    ),
                    json!({"rotation": [-55, 0, 0], "origin": [0.0, 12.9, 14.3]}),
                )],
            ));
            ears.push("ear_right");
        }
        "bear" => {
            parts.push(part(
                "body",
                None,
                [0.0, 14.0, 0.0],
                vec![
                    c.coat(
                        bx("body", [-6.0, 9.0, -6.0], [6.0, 19.0, 10.0], "main", ""),
                        true,
                    ),
                    c.coat(
                        bx(
                            "shoulders",
                            [-7.0, 8.0, -9.0],
                            [7.0, 20.0, -3.0],
                            "main",
                            "",
                        ),
                        true,
                    ),
                ],
            ));
            parts.push(part("head", Some("body"), [0.0, 17.0, -9.0], vec![
                c.head(bx("head", [-4.0, 13.0, -16.0], [4.0, 20.0, -9.0], "main", ""), 8, 7, 2)?,
                with(bx("snout", [-2.0, 13.0, -18.0], [2.0, 16.0, -16.0], "belly", "hide"), json!({"faces": {"north": {"art": [".##.", "....", ".bb."], "colors": {"#": "ink"}, "at": [0, 0]}}})),
            ]));
            parts.push(mirrored(part(
                "ear_right",
                Some("head"),
                [3.0, 20.0, -12.0],
                vec![bx(
                    "ear",
                    [2.0, 20.0, -13.0],
                    [5.0, 22.0, -12.0],
                    "main",
                    "fur",
                )],
            )));
            parts.push(leg(
                "leg_front_right",
                [4.0, 9.0, -6.0],
                [2.0, 0.0, -8.0],
                [6.0, 9.0, -4.0],
                "main",
            ));
            parts.push(leg(
                "leg_back_right",
                [4.0, 9.0, 6.0],
                [2.0, 0.0, 5.0],
                [6.0, 9.0, 9.0],
                "main",
            ));
            has_tail = false;
            ears.push("ear_right");
        }
        other => return Err(unknown_build("quadruped", other)),
    }
    let tail = if !has_tail {
        json!([])
    } else if build == "cat" {
        json!(["tail", "tail_tip"])
    } else {
        json!(["tail"])
    };
    let ears_v = json!(
        ears.iter()
            .flat_map(|e| [e.to_string(), e.replace("right", "left")])
            .collect::<Vec<_>>()
    );
    let anims = vec![
        anim(
            "walk",
            "walk",
            json!({"legs": legs4, "body": "body", "head": "head", "tail": tail, "ears": ears_v}),
        ),
        anim(
            "idle",
            "idle",
            json!({"body": "body", "head": "head", "tail": tail, "ears": ears_v}),
        ),
        anim(
            "graze",
            "graze",
            json!({"head": "head", "body": "body", "tail": tail}),
        ),
        anim("look_around", "look", json!({"head": "head"})),
    ];
    Ok((parts, anims))
}

fn biped(c: &Ctx, build: &str) -> Res<Built> {
    let mut parts = Vec::new();
    let arms = json!(["arm_right", "arm_left"]);
    let legs = json!(["leg_right", "leg_left"]);
    let cloth = |v: Value| with(v, json!({"material": "cloth"}));
    match build {
        "humanoid" => {
            parts.push(part(
                "body",
                None,
                [0.0, 24.0, 0.0],
                vec![cloth(bx(
                    "body",
                    [-4.0, 12.0, -2.0],
                    [4.0, 24.0, 2.0],
                    "accent",
                    "",
                ))],
            ));
            parts.push(part(
                "head",
                Some("body"),
                [0.0, 24.0, 0.0],
                vec![with(
                    c.head(
                        bx("head", [-4.0, 24.0, -4.0], [4.0, 32.0, 4.0], "main", ""),
                        8,
                        8,
                        4,
                    )?,
                    json!({"markings": {"type": "cap", "color": "hair"}}),
                )],
            ));
            parts.push(mirrored(part(
                "arm_right",
                Some("body"),
                [5.0, 22.0, 0.0],
                vec![
                    c.coat(
                        bx("arm", [4.0, 12.0, -2.0], [8.0, 20.0, 2.0], "main", ""),
                        false,
                    ),
                    cloth(bx(
                        "sleeve",
                        [4.0, 20.0, -2.0],
                        [8.0, 24.0, 2.0],
                        "accent",
                        "",
                    )),
                ],
            )));
            parts.push(mirrored(part(
                "leg_right",
                Some("body"),
                [2.0, 12.0, 0.0],
                vec![with(
                    cloth(bx("leg", [0.0, 0.0, -2.0], [4.0, 12.0, 2.0], "dark", "")),
                    json!({"markings": {"type": "socks", "color": "ink", "amount": 0.4}}),
                )],
            )));
        }
        "villager" => {
            parts.push(part(
                "body",
                None,
                [0.0, 24.0, 0.0],
                vec![cloth(bx(
                    "robe",
                    [-4.0, 6.0, -3.0],
                    [4.0, 24.0, 3.0],
                    "accent",
                    "",
                ))],
            ));
            parts.push(part(
                "head",
                Some("body"),
                [0.0, 24.0, 0.0],
                vec![
                    c.head(
                        bx("head", [-4.0, 24.0, -4.0], [4.0, 34.0, 4.0], "main", ""),
                        8,
                        10,
                        4,
                    )?,
                    with(
                        bx(
                            "nose",
                            [-1.0, 23.0, -6.0],
                            [1.0, 27.0, -4.0],
                            "main",
                            "hide",
                        ),
                        json!({"shading": 0.6}),
                    ),
                ],
            ));
            parts.push(part(
                "arms",
                Some("body"),
                [0.0, 21.0, -3.0],
                vec![
                    with(
                        cloth(bx(
                            "arms_mid",
                            [-4.0, 16.0, -6.0],
                            [4.0, 20.0, -2.0],
                            "accent",
                            "",
                        )),
                        json!({"rotation": [-40, 0, 0], "origin": [0.0, 20.0, -3.0]}),
                    ),
                    with(
                        c.coat(
                            bx("hands", [-2.0, 17.0, -7.0], [2.0, 20.0, -5.0], "main", ""),
                            false,
                        ),
                        json!({"rotation": [-40, 0, 0], "origin": [0.0, 20.0, -3.0]}),
                    ),
                ],
            ));
            parts.push(mirrored(part(
                "leg_right",
                Some("body"),
                [2.0, 6.0, 0.0],
                vec![cloth(bx(
                    "leg",
                    [0.0, 0.0, -2.0],
                    [4.0, 6.0, 2.0],
                    "dark",
                    "",
                ))],
            )));
        }
        "chibi" => {
            parts.push(part(
                "body",
                None,
                [0.0, 10.0, 0.0],
                vec![cloth(bx(
                    "body",
                    [-3.0, 4.0, -2.0],
                    [3.0, 10.0, 2.0],
                    "accent",
                    "",
                ))],
            ));
            parts.push(part(
                "head",
                Some("body"),
                [0.0, 10.0, 0.0],
                vec![with(
                    c.head(
                        bx("head", [-4.0, 10.0, -4.0], [4.0, 18.0, 4.0], "main", ""),
                        8,
                        8,
                        4,
                    )?,
                    json!({"markings": {"type": "cap", "color": "hair", "amount": 1.3}}),
                )],
            ));
            parts.push(mirrored(part(
                "arm_right",
                Some("body"),
                [4.0, 9.5, 0.0],
                vec![c.coat(
                    bx("arm", [3.0, 4.0, -1.0], [5.0, 10.0, 1.0], "main", ""),
                    false,
                )],
            )));
            parts.push(mirrored(part(
                "leg_right",
                Some("body"),
                [1.5, 4.0, 0.0],
                vec![cloth(bx(
                    "leg",
                    [0.0, 0.0, -1.0],
                    [3.0, 4.0, 2.0],
                    "dark",
                    "",
                ))],
            )));
        }
        "golem" => {
            parts.push(part(
                "body",
                None,
                [0.0, 26.0, 0.0],
                vec![
                    c.coat(
                        bx("chest", [-9.0, 21.0, -6.0], [9.0, 33.0, 5.0], "main", ""),
                        false,
                    ),
                    c.coat(
                        bx("waist", [-5.0, 15.0, -3.0], [5.0, 21.0, 3.0], "main", ""),
                        false,
                    ),
                    with(
                        bx(
                            "vines",
                            [-9.0, 26.0, -6.5],
                            [-5.0, 33.0, -6.0],
                            "accent",
                            "leaves",
                        ),
                        json!({"shading": 0.5}),
                    ),
                ],
            ));
            parts.push(part(
                "head",
                Some("body"),
                [0.0, 33.0, -2.0],
                vec![
                    c.head(
                        bx("head", [-4.0, 32.0, -8.0], [4.0, 42.0, 0.0], "main", ""),
                        8,
                        10,
                        4,
                    )?,
                    with(
                        bx(
                            "nose",
                            [-1.0, 33.0, -10.0],
                            [1.0, 37.0, -8.0],
                            "main",
                            "hide",
                        ),
                        json!({"shading": 0.6}),
                    ),
                ],
            ));
            parts.push(mirrored(part(
                "arm_right",
                Some("body"),
                [11.0, 31.0, 0.0],
                vec![c.coat(
                    bx("arm", [9.0, 3.0, -3.0], [13.0, 33.0, 3.0], "main", ""),
                    false,
                )],
            )));
            parts.push(mirrored(part(
                "leg_right",
                Some("body"),
                [4.0, 15.0, 0.0],
                vec![c.coat(
                    bx("leg", [1.0, 0.0, -3.0], [7.0, 15.0, 2.0], "main", ""),
                    false,
                )],
            )));
        }
        other => return Err(unknown_build("biped", other)),
    }
    let arms_list = if build == "villager" { json!([]) } else { arms };
    let anims = vec![
        anim(
            "walk",
            "walk",
            json!({"legs": legs, "arms": arms_list, "body": "body", "head": "head"}),
        ),
        anim(
            "idle",
            "idle",
            json!({"arms": arms_list, "head": "head", "body": "body"}),
        ),
        if build == "villager" {
            anim("look_around", "look", json!({"head": "head"}))
        } else {
            anim(
                "attack",
                "attack",
                json!({"arms": arms_list, "body": "body", "head": "head"}),
            )
        },
    ];
    Ok((parts, anims))
}

fn bird(c: &Ctx, build: &str) -> Res<Built> {
    let mut parts = Vec::new();
    let leg = |pivot: [f64; 3], x0: f64| {
        mirrored(part(
            "leg_right",
            Some("body"),
            pivot,
            vec![
                bx(
                    "leg",
                    [x0, 1.0, 0.0],
                    [x0 + 1.0, pivot[1], 1.0],
                    "accent",
                    "solid",
                ),
                bx(
                    "toes",
                    [x0 - 1.0, 0.0, -1.0],
                    [x0 + 2.0, 1.0, 1.0],
                    "accent",
                    "solid",
                ),
            ],
        ))
    };
    match build {
        "chicken" => {
            parts.push(part(
                "body",
                None,
                [0.0, 8.0, 0.0],
                vec![with(
                    c.coat(
                        bx("body", [-3.0, 5.0, -3.0], [3.0, 11.0, 5.0], "main", ""),
                        true,
                    ),
                    json!({"material": "feathers"}),
                )],
            ));
            parts.push(part(
                "head",
                Some("body"),
                [0.0, 10.0, -3.0],
                vec![
                    c.head(
                        bx("head", [-2.0, 9.0, -6.0], [2.0, 15.0, -3.0], "main", ""),
                        4,
                        6,
                        1,
                    )?,
                    bx(
                        "beak",
                        [-2.0, 11.0, -8.0],
                        [2.0, 13.0, -6.0],
                        "accent",
                        "solid",
                    ),
                    bx(
                        "wattle",
                        [-1.0, 9.0, -7.0],
                        [1.0, 11.0, -6.0],
                        "nose",
                        "solid",
                    ),
                ],
            ));
            parts.push(mirrored(part(
                "wing_right",
                Some("body"),
                [3.0, 11.0, 0.0],
                vec![with(
                    bx(
                        "wing",
                        [3.0, 6.0, -2.0],
                        [4.0, 10.0, 4.0],
                        "main",
                        "feathers",
                    ),
                    json!({}),
                )],
            )));
            parts.push(leg([1.5, 5.0, 1.0], 1.0));
            parts.push(part(
                "tail",
                Some("body"),
                [0.0, 9.0, 5.0],
                vec![with(
                    bx(
                        "tail",
                        [-2.0, 8.0, 5.0],
                        [2.0, 13.0, 7.0],
                        "main",
                        "feathers",
                    ),
                    json!({"rotation": [-15, 0, 0], "origin": [0.0, 9.0, 5.0]}),
                )],
            ));
        }
        "parrot" => {
            parts.push(part("body", None, [0.0, 7.0, 0.0], vec![with(c.coat(bx("body", [-2.0, 3.0, -2.0], [2.0, 10.0, 2.0], "main", ""), true), json!({"material": "feathers", "rotation": [15, 0, 0], "origin": [0.0, 6.0, 0.0]}))]));
            parts.push(part(
                "head",
                Some("body"),
                [0.0, 10.0, 0.0],
                vec![
                    c.head(
                        bx("head", [-2.0, 10.0, -3.0], [2.0, 14.0, 1.0], "main", ""),
                        4,
                        4,
                        1,
                    )?,
                    bx(
                        "beak",
                        [-1.0, 11.0, -5.0],
                        [1.0, 13.0, -3.0],
                        "accent",
                        "solid",
                    ),
                    with(
                        bx(
                            "crest",
                            [-0.5, 14.0, -1.0],
                            [0.5, 17.0, 2.0],
                            "main",
                            "feathers",
                        ),
                        json!({"rotation": [-25, 0, 0], "origin": [0.0, 14.0, 0.0]}),
                    ),
                ],
            ));
            parts.push(mirrored(part(
                "wing_right",
                Some("body"),
                [2.0, 9.0, 0.0],
                vec![bx(
                    "wing",
                    [2.0, 3.0, -2.0],
                    [3.0, 9.0, 2.0],
                    "dark",
                    "feathers",
                )],
            )));
            parts.push(leg([1.5, 3.0, 0.0], 1.0));
            parts.push(part(
                "tail",
                Some("body"),
                [0.0, 4.0, 1.0],
                vec![with(
                    bx(
                        "tail",
                        [-1.0, 1.0, 1.0],
                        [1.0, 5.0, 2.0],
                        "dark",
                        "feathers",
                    ),
                    json!({"rotation": [20, 0, 0], "origin": [0.0, 4.0, 1.0]}),
                )],
            ));
        }
        other => return Err(unknown_build("bird", other)),
    }
    let wings = json!(["wing_right", "wing_left"]);
    let legs = json!(["leg_right", "leg_left"]);
    let anims = vec![
        anim(
            "walk",
            "walk",
            json!({"legs": legs, "body": "body", "head": "head", "tail": ["tail"]}),
        ),
        anim(
            "fly",
            "fly",
            json!({"wings": wings, "legs": legs, "body": "body"}),
        ),
        anim(
            "idle",
            "idle",
            json!({"head": "head", "wings": wings, "tail": ["tail"], "body": "body"}),
        ),
    ];
    Ok((parts, anims))
}

fn fish(c: &Ctx, build: &str) -> Res<Built> {
    let (body_from, body_to, head_from, head_to, tail_h) = match build {
        "cod" => (
            [-1.0, 2.0, -3.0],
            [1.0, 6.0, 4.0],
            [-1.0, 2.0, -6.0],
            [1.0, 6.0, -3.0],
            4.0,
        ),
        "tropical" => (
            [-1.0, 1.0, -2.0],
            [1.0, 8.0, 3.0],
            [-1.0, 2.0, -4.0],
            [1.0, 7.0, -2.0],
            6.0,
        ),
        other => return Err(unknown_build("fish", other)),
    };
    let eye = json!({"art": [".#"], "colors": {"#": "ink"}, "at": [0, 1]});
    let eye_w = json!({"art": ["#."], "colors": {"#": "ink"}, "at": [0, 1]});
    let mid_y = (body_from[1] + body_to[1]) / 2.0;
    let parts = vec![
        part(
            "body",
            None,
            [0.0, mid_y, 0.0],
            vec![with(
                c.coat(bx("body", body_from, body_to, "main", ""), true),
                json!({"material": "scales"}),
            )],
        ),
        part(
            "head",
            Some("body"),
            [0.0, mid_y, -3.0],
            vec![with(
                c.coat(bx("head", head_from, head_to, "main", ""), true),
                json!({"material": "scales", "faces": {"east": eye_w, "west": eye}}),
            )],
        ),
        part(
            "tail",
            Some("body"),
            [0.0, mid_y, body_to[2]],
            vec![with(
                bx(
                    "tail_fin",
                    [0.0, mid_y - tail_h / 2.0, body_to[2]],
                    [0.0, mid_y + tail_h / 2.0, body_to[2] + 4.0],
                    "accent",
                    "solid",
                ),
                json!({"border": "dark"}),
            )],
        ),
        part(
            "fin_top",
            Some("body"),
            [0.0, body_to[1], 0.0],
            vec![bx(
                "dorsal_fin",
                [0.0, body_to[1], body_from[2] + 1.0],
                [0.0, body_to[1] + 2.0, body_to[2] - 1.0],
                "accent",
                "solid",
            )],
        ),
        mirrored(part(
            "fin_right",
            Some("body"),
            [1.0, body_from[1] + 1.0, -1.0],
            vec![with(
                bx(
                    "side_fin",
                    [1.0, body_from[1] + 1.0, -2.0],
                    [3.0, body_from[1] + 1.0, 0.0],
                    "accent",
                    "solid",
                ),
                json!({"rotation": [0, 0, -30], "origin": [1.0, body_from[1] + 1.0, -1.0]}),
            )],
        )),
    ];
    let anims = vec![
        anim(
            "swim",
            "swim",
            json!({"body": "body", "tail": ["tail"], "fins": ["fin_right", "fin_left"]}),
        ),
        anim(
            "idle",
            "swim",
            json!({"body": "body", "tail": ["tail"], "fins": ["fin_right", "fin_left"], "speed": 0.4, "amplitude": 0.5}),
        ),
    ];
    Ok((parts, anims))
}

fn insect(c: &Ctx, build: &str) -> Res<Built> {
    match build {
        "bee" => {
            let parts = vec![
                part(
                    "body",
                    None,
                    [0.0, 5.0, 0.0],
                    vec![
                        with(
                            c.coat(
                                bx("body", [-3.0, 2.0, -5.0], [3.0, 8.0, 5.0], "main", ""),
                                false,
                            ),
                            json!({"material": "hide", "markings": {"type": "bands", "color": "trim"}, "faces": {"north": {"art": face_art(&c.face, 6, 6, 2)?, "at": [0, 0]}}}),
                        ),
                        bx(
                            "stinger",
                            [-0.5, 4.0, 5.0],
                            [0.5, 5.0, 7.0],
                            "trim",
                            "solid",
                        ),
                        with(
                            bx(
                                "antenna",
                                [1.0, 8.0, -5.0],
                                [2.0, 11.0, -4.0],
                                "trim",
                                "solid",
                            ),
                            json!({"mirror_x": true, "rotation": [-20, 0, 0], "origin": [1.5, 8.0, -4.5]}),
                        ),
                    ],
                ),
                mirrored(part(
                    "wing_right",
                    Some("body"),
                    [1.0, 8.5, -1.0],
                    vec![with(
                        bx("wing", [1.0, 8.5, -2.0], [8.0, 8.5, 3.0], "white", "glass"),
                        json!({"shading": "none"}),
                    )],
                )),
                part(
                    "legs",
                    Some("body"),
                    [0.0, 2.0, 0.0],
                    vec![
                        bx(
                            "legs_front",
                            [-3.0, 0.0, -2.0],
                            [3.0, 2.0, -2.0],
                            "trim",
                            "solid",
                        ),
                        bx(
                            "legs_mid",
                            [-3.0, 0.0, 0.0],
                            [3.0, 2.0, 0.0],
                            "trim",
                            "solid",
                        ),
                        bx(
                            "legs_back",
                            [-3.0, 0.0, 2.0],
                            [3.0, 2.0, 2.0],
                            "trim",
                            "solid",
                        ),
                    ],
                ),
            ];
            let wings = json!(["wing_right", "wing_left"]);
            let anims = vec![
                anim(
                    "fly",
                    "fly",
                    json!({"wings": wings, "legs": ["legs"], "body": "body", "speed": 4.0, "amplitude": 0.8}),
                ),
                anim("idle", "bob", json!({"bones": ["body"], "length": 2.0})),
                anim("attack", "attack", json!({"body": "body", "head": "body"})),
            ];
            Ok((parts, anims))
        }
        "spider" => {
            let mut parts = vec![
                part(
                    "body",
                    None,
                    [0.0, 8.0, 0.0],
                    vec![
                        c.coat(
                            bx("thorax", [-3.0, 5.0, -3.0], [3.0, 11.0, 3.0], "main", ""),
                            false,
                        ),
                        c.coat(
                            bx("abdomen", [-5.0, 4.0, 3.0], [5.0, 12.0, 15.0], "main", ""),
                            false,
                        ),
                    ],
                ),
                part(
                    "head",
                    Some("body"),
                    [0.0, 8.0, -3.0],
                    vec![c.head(
                        bx("head", [-4.0, 4.0, -11.0], [4.0, 12.0, -3.0], "main", ""),
                        8,
                        8,
                        3,
                    )?],
                ),
            ];
            let mut legs = Vec::new();
            for (i, z) in [-3.0, -1.0, 1.0, 3.0].into_iter().enumerate() {
                let name = format!("leg_{}_right", i + 1);
                let yaw = [30.0, 10.0, -10.0, -30.0][i];
                let mut leg = part(
                    &name,
                    Some("body"),
                    [3.0, 8.0, z],
                    vec![with(
                        bx(
                            "leg",
                            [3.0, 7.0, z - 1.0],
                            [18.0, 9.0, z + 1.0],
                            "main",
                            "fur",
                        ),
                        json!({"markings": {"type": "speckles", "color": "trim", "amount": 3.0}}),
                    )],
                );
                leg["rotation"] = json!([0, yaw, -28]);
                parts.push(mirrored(leg));
                legs.push(name.clone());
                legs.push(name.replace("right", "left"));
            }
            let anims = vec![
                anim(
                    "walk",
                    "walk",
                    json!({"legs": legs, "body": "body", "axis": "y", "amplitude": 0.6}),
                ),
                anim("idle", "idle", json!({"body": "body", "head": "head"})),
                anim("attack", "attack", json!({"body": "body", "head": "head"})),
            ];
            Ok((parts, anims))
        }
        other => Err(unknown_build("insect", other)),
    }
}

fn slime(c: &Ctx) -> Res<Built> {
    let parts = vec![part(
        "body",
        None,
        [0.0, 0.0, 0.0],
        vec![with(
            c.head(
                bx("body", [-4.0, 0.0, -4.0], [4.0, 8.0, 4.0], "main", ""),
                8,
                8,
                2,
            )?,
            json!({"material": "slime", "noise": 0.5}),
        )],
    )];
    // Mouth under the eyes.
    let mut parts = parts;
    if let Some(Value::Array(rows)) = parts[0]["shapes"][0]["faces"]["north"].get_mut("art")
        && let Some(r) = rows.get_mut(5)
    {
        *r = json!("....#...");
    }
    let anims = vec![
        anim("hop", "hop", json!({"body": "body"})),
        anim("idle", "idle", json!({"body": "body"})),
    ];
    Ok((parts, anims))
}

/// Default flower sprite for the plant block (16×16).
fn flower_art() -> Vec<String> {
    let rows = [
        "................",
        "................",
        "......aaa.......",
        ".....aAyAa......",
        ".....ayyya......",
        ".....aAyAa......",
        "......aaa.......",
        ".......g........",
        ".......g..ll....",
        "...ll..g.lLl....",
        "...lLl.g.l......",
        ".....l.gg.......",
        ".......g........",
        ".......g........",
        ".......g........",
        ".......g........",
    ];
    rows.iter().map(|r| r.to_string()).collect()
}

fn block(c: &Ctx, build: &str) -> Res<Built> {
    let full = |mat: &str| bx("block", [0.0, 0.0, 0.0], [16.0, 16.0, 16.0], "main", mat);
    let shapes = match build {
        "crate" => {
            let mut brace = vec![String::new(); 16];
            for (y, row) in brace.iter_mut().enumerate() {
                *row = (0..16)
                    .map(|x| {
                        let frame = x <= 1 || y <= 1 || x >= 14 || y >= 14;
                        let brace = (x as i64 - y as i64).abs() <= 1;
                        if frame || brace { 'f' } else { '.' }
                    })
                    .collect();
            }
            let face = json!({"art": brace, "colors": {"f": "dark"}, "at": [0, 0]});
            vec![with(
                full("planks"),
                json!({"faces": {"north": face, "south": face, "east": face, "west": face, "up": face, "down": face}}),
            )]
        }
        "machine" => {
            let front = json!({"art": [
                "................",
                "................",
                "................",
                "................",
                "...dddddddddd...",
                "...d########d...",
                "...d########d...",
                "...d###aa###d...",
                "...d##aAAa##d...",
                "...d#aAyyAa#d...",
                "...dddddddddd...",
                "................",
                "................",
                "................",
                "................",
                "................"
            ], "colors": {"d": "dark", "#": "trim", "a": "accent", "A": "accent+1", "y": "#fff2a8"}, "at": [0, 0]});
            vec![with(
                full("cobblestone"),
                json!({"faces": {"north": front, "up": {"material": "stone", "border": "bevel"}, "down": {"material": "stone"}}}),
            )]
        }
        "pillar" => vec![with(
            full("log"),
            json!({"faces": {"up": {"material": "log_top", "accent": "dark"}, "down": {"material": "log_top", "accent": "dark"}}}),
        )],
        "chest" => vec![
            with(
                bx(
                    "base",
                    [1.0, 0.0, 1.0],
                    [15.0, 10.0, 15.0],
                    "main",
                    "planks",
                ),
                json!({"border": "dark"}),
            ),
            with(
                bx(
                    "lid",
                    [1.0, 10.0, 1.0],
                    [15.0, 14.0, 15.0],
                    "main",
                    "planks",
                ),
                json!({"border": "dark"}),
            ),
            with(
                bx(
                    "latch",
                    [7.0, 7.0, 0.0],
                    [9.0, 11.0, 1.0],
                    "accent",
                    "metal",
                ),
                json!({"border": "bevel"}),
            ),
        ],
        "plant" => {
            let art = json!({"art": flower_art(), "colors": {"a": "accent", "A": "accent+1", "y": "#ffe066", "g": "main", "l": "main", "L": "main+1"}, "at": [0, 0]});
            let plane = |name: &str, yaw: f64| {
                json!({"name": name, "type": "box", "from": [0.8, 0.0, 8.0], "to": [15.2, 16.0, 8.0], "color": "main", "material": "solid",
                    "rotation": [0, yaw, 0], "origin": [8.0, 8.0, 8.0],
                    "transparent": true,
                    "faces": {"north": art.clone(), "south": art.clone(), "east": null, "west": null, "up": null, "down": null}})
            };
            vec![plane("cross_a", 45.0), plane("cross_b", -45.0)]
        }
        "slab" => vec![bx(
            "slab",
            [0.0, 0.0, 0.0],
            [16.0, 8.0, 16.0],
            "main",
            &c.coat,
        )],
        "stairs" => vec![
            bx(
                "bottom",
                [0.0, 0.0, 0.0],
                [16.0, 8.0, 16.0],
                "main",
                &c.coat,
            ),
            bx("top", [0.0, 8.0, 8.0], [16.0, 16.0, 16.0], "main", &c.coat),
        ],
        "ore" => vec![with(
            full("ore"),
            json!({"color": "accent", "accent": "main"}),
        )],
        other => return Err(unknown_build("block", other)),
    };
    Ok((
        vec![part("block", None, [8.0, 0.0, 8.0], shapes)],
        Vec::new(),
    ))
}

/// Original 16×16 tool sprites (fill only: the outline is added
/// automatically). `l` light, `m` main, `d` dark, `g` accent (guard,
/// pommel), `h`/`H` handle.
fn item_art(build: &str) -> Option<&'static [&'static str]> {
    Some(match build {
        "sword" => &[
            "................",
            "..............l.",
            ".............lm.",
            "............lmd.",
            "...........lmd..",
            "..........lmd...",
            ".........lmd....",
            "........lmd.....",
            "...g...lmd......",
            "....g.lmd.......",
            ".....gmd........",
            "....hHg.........",
            "...hH..g........",
            "..gh............",
            ".gg.............",
            "................",
        ],
        "pickaxe" => &[
            "................",
            "................",
            "................",
            ".....mmmmm......",
            "....mllllmmd....",
            "...md....hmmd...",
            "..md....h..mmd..",
            "..d....h....md..",
            "......h.....md..",
            ".....H.......d..",
            "....h...........",
            "...H............",
            "..h.............",
            ".H..............",
            "................",
            "................",
        ],
        "axe" => &[
            "................",
            ".........mm.....",
            "........mllm....",
            ".......mllmmh...",
            "......mllmmh....",
            "......mlmmh.....",
            ".......dmh......",
            "........H.......",
            ".......h........",
            "......H.........",
            ".....h..........",
            "....H...........",
            "...h............",
            "..H.............",
            "................",
            "................",
        ],
        "shovel" => &[
            "................",
            "...........mm...",
            "..........mllm..",
            ".........mllmm..",
            ".........dlmmd..",
            "..........hdd...",
            ".........h......",
            "........H.......",
            ".......h........",
            "......H.........",
            ".....h..........",
            "....H...........",
            "...h............",
            "..H.............",
            "................",
            "................",
        ],
        "hoe" => &[
            "................",
            ".....mmmmmmm....",
            ".....mlllllmm...",
            ".....md....hm...",
            ".....d....h.....",
            ".........H......",
            "........h.......",
            ".......H........",
            "......h.........",
            ".....H..........",
            "....h...........",
            "...H............",
            "..h.............",
            ".H..............",
            "................",
            "................",
        ],
        "gem" => &[
            "................",
            "................",
            "................",
            "................",
            "......mmmm......",
            ".....mllllm.....",
            "....mlllmmmd....",
            "....dmlmmmdd....",
            ".....dmmmdd.....",
            "......dmdd......",
            ".......dd.......",
            "................",
            "................",
            "................",
            "................",
            "................",
        ],
        _ => return None,
    })
}

/// Adds a 1-pixel outline around the filled pixels: `o` next to the head,
/// `O` next to the handle.
fn outlined(rows: &[&str]) -> Vec<String> {
    let g: Vec<Vec<char>> = rows.iter().map(|r| r.chars().collect()).collect();
    let (h, w) = (g.len(), g.first().map_or(0, Vec::len));
    let at = |x: i64, y: i64| {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            '.'
        } else {
            g[y as usize][x as usize]
        }
    };
    (0..h)
        .map(|y| {
            (0..w)
                .map(|x| {
                    let c = g[y][x];
                    if c != '.' {
                        return c;
                    }
                    let n = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                        .map(|(dx, dy)| at(x as i64 + dx, y as i64 + dy));
                    if n.iter().any(|c| *c == 'h' || *c == 'H')
                        && !n.iter().any(|c| matches!(c, 'l' | 'm' | 'd' | 'g'))
                    {
                        'O'
                    } else if n.iter().any(|c| *c != '.') {
                        'o'
                    } else {
                        '.'
                    }
                })
                .collect()
        })
        .collect()
}

fn item(build: &str) -> Res<Built> {
    let art = item_art(build).ok_or_else(|| unknown_build("item", build))?;
    let parts = vec![part(
        build,
        None,
        [8.0, 8.0, 8.0],
        vec![json!({
            "name": build,
            "type": "sprite",
            "art": outlined(art),
            "colors": {"o": "trim", "O": "wood_dark-2", "l": "belly", "m": "main", "d": "dark", "g": "accent", "h": "wood", "H": "wood_dark"}
        })],
    )];
    Ok((parts, Vec::new()))
}

fn unknown_build(t: &str, b: &str) -> String {
    let builds = TEMPLATES
        .iter()
        .find(|(n, _)| *n == t)
        .map(|(_, b)| b.join(", "))
        .unwrap_or_default();
    format!("template \"{t}\": unknown build \"{b}\" (use one of: {builds})")
}

/// Merges user parts over template parts by name: keys override, `shapes`
/// replace, `add_shapes` append; new names are added.
fn merge_parts(base: Vec<Value>, user: &[Value], remove: &[String]) -> Res<Vec<Value>> {
    let mut out: Vec<Value> = base
        .into_iter()
        .filter(|p| {
            let n = p["name"].as_str().unwrap_or("");
            !remove.iter().any(|r| r == n)
        })
        .collect();
    for u in user {
        let name = u
            .get("name")
            .and_then(Value::as_str)
            .ok_or("parts: every part needs a \"name\"")?;
        if let Some(existing) = out.iter_mut().find(|p| p["name"] == name) {
            if let (Value::Object(e), Value::Object(o)) = (existing, u) {
                for (k, v) in o {
                    if k == "add_shapes" {
                        if let (Some(Value::Array(s)), Value::Array(extra)) =
                            (e.get_mut("shapes"), v)
                        {
                            s.extend(extra.iter().cloned());
                        }
                    } else {
                        e.insert(k.clone(), v.clone());
                    }
                }
            }
        } else {
            let mut p = u.clone();
            if let Some(Value::Array(extra)) =
                p.as_object_mut().and_then(|o| o.remove("add_shapes"))
            {
                let shapes = p
                    .as_object_mut()
                    .and_then(|o| o.get_mut("shapes"))
                    .and_then(Value::as_array_mut);
                match shapes {
                    Some(s) => s.extend(extra),
                    None => p["shapes"] = Value::Array(extra),
                }
            }
            out.push(p);
        }
    }
    Ok(out)
}

/// Expands `"template"` into parts, animations and palette roles.
pub fn expand(spec: &Value) -> Res<Value> {
    let Some(root) = spec.as_object() else {
        return Ok(spec.clone());
    };
    let Some(template) = root.get("template").and_then(Value::as_str) else {
        return Ok(spec.clone());
    };
    let Some((_, builds)) = TEMPLATES.iter().find(|(n, _)| *n == template) else {
        return Err(format!(
            "unknown template \"{template}\" (use one of: {})",
            TEMPLATES.iter().map(|t| t.0).collect::<Vec<_>>().join(", ")
        ));
    };
    let build = root
        .get("build")
        .and_then(Value::as_str)
        .unwrap_or(builds[0])
        .to_owned();
    let mut out = root.clone();
    fill_palette(&mut out, template, &build)?;
    let coat_default = match (template, build.as_str()) {
        ("biped", "golem") => "stone_bricks",
        ("biped", _) => "skin",
        ("quadruped", "wolf" | "cat" | "bear") => "fur",
        ("bird", _) => "feathers",
        ("fish", _) => "scales",
        ("slime", _) => "slime",
        ("block", _) => "stone",
        _ => "hide",
    };
    let markings = root
        .get("markings")
        .cloned()
        .or_else(|| match build.as_str() {
            "cow" => Some(json!({"type": "spots", "color": "white"})),
            "tropical" => Some(json!({"type": "bands", "color": "white"})),
            _ => None,
        });
    let ctx = Ctx {
        face: root
            .get("face")
            .and_then(Value::as_str)
            .unwrap_or(match build.as_str() {
                "spider" | "golem" => "glow",
                "chibi" | "bee" | "slime" => "cute",
                "chicken" | "parrot" | "cat" => "beady",
                _ => "normal",
            })
            .to_owned(),
        coat: root
            .get("material")
            .and_then(Value::as_str)
            .unwrap_or(coat_default)
            .to_owned(),
        markings,
        belly: root.get("belly").and_then(Value::as_bool).unwrap_or(true),
    };
    let (parts, anims) = match template {
        "quadruped" => quadruped(&ctx, &build)?,
        "biped" => biped(&ctx, &build)?,
        "bird" => bird(&ctx, &build)?,
        "fish" => fish(&ctx, &build)?,
        "insect" => insect(&ctx, &build)?,
        "slime" => slime(&ctx)?,
        "block" => block(&ctx, &build)?,
        "item" => item(&build)?,
        _ => unreachable!(),
    };
    let user_parts = root
        .get("parts")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let remove: Vec<String> = root
        .get("remove")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    out.insert(
        "parts".into(),
        Value::Array(merge_parts(parts, &user_parts, &remove)?),
    );
    // Template animations unless the spec brings its own; `extra_animations` adds.
    let mut animations = match root.get("animations") {
        Some(Value::Array(a)) => a.clone(),
        _ => anims
            .into_iter()
            .map(|mut a| {
                // Drop references to removed parts.
                if let Value::Object(o) = &mut a {
                    for v in o.values_mut() {
                        if let Value::Array(list) = v {
                            list.retain(|x| {
                                x.as_str().is_none_or(|n| !remove.iter().any(|r| r == n))
                            });
                        }
                    }
                }
                a
            })
            .collect(),
    };
    if let Some(Value::Array(extra)) = root.get("extra_animations") {
        animations.extend(extra.iter().cloned());
    }
    out.insert("animations".into(), Value::Array(animations));
    if !out.contains_key("kind") {
        out.insert(
            "kind".into(),
            json!(match template {
                "block" => "block",
                "item" => "item",
                _ => "entity",
            }),
        );
    }
    if template == "item" && !out.contains_key("display") {
        out.insert(
            "display".into(),
            json!(if build == "gem" {
                "generated"
            } else {
                "handheld"
            }),
        );
    }
    out.insert("style".into(), json!("minecraft"));
    let mut colors = Map::new();
    for (k, v) in [
        ("#", "ink"),
        ("w", "white"),
        ("e", "eye"),
        ("b", "trim"),
        ("p", "nose"),
    ] {
        colors.insert(k.into(), json!(v));
    }
    if let Some(Value::Object(user)) = root.get("colors") {
        for (k, v) in user {
            colors.insert(k.clone(), v.clone());
        }
    }
    out.insert("colors".into(), Value::Object(colors));
    out.remove("template");
    out.insert("_template".into(), json!(format!("{template}/{build}")));
    Ok(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_builds() {
        for (t, builds) in TEMPLATES {
            for b in *builds {
                let spec = json!({"name": format!("{t} {b}"), "template": t, "build": b});
                let full = expand(&spec).unwrap_or_else(|e| panic!("{t}/{b}: {e}"));
                crate::minecraft::build(&full).unwrap_or_else(|e| panic!("{t}/{b}: {e}"));
            }
        }
    }

    #[test]
    fn overrides_merge_by_name() {
        let spec = json!({"template": "quadruped", "build": "pig", "remove": ["tail"],
            "parts": [{"name": "head", "add_shapes": [{"type": "box", "from": [-1, 16, -12], "to": [1, 18, -10], "color": "accent"}]},
                      {"name": "hat", "parent": "head", "pivot": [0, 16, -11], "shapes": [{"type": "box", "from": [-3, 16, -14], "to": [3, 17, -8], "color": "dark"}]}]});
        let full = expand(&spec).unwrap();
        let parts = full["parts"].as_array().unwrap();
        assert!(parts.iter().all(|p| p["name"] != "tail"));
        let head = parts.iter().find(|p| p["name"] == "head").unwrap();
        assert_eq!(head["shapes"].as_array().unwrap().len(), 3);
        assert!(parts.iter().any(|p| p["name"] == "hat"));
        crate::minecraft::build(&full).unwrap();
    }

    #[test]
    fn faces_fit() {
        for f in FACES {
            for w in [4, 6, 8, 10] {
                let rows = face_art(f, w, 8, 3).unwrap();
                assert!(rows.iter().all(|r| r.chars().count() == w));
            }
        }
    }
}
