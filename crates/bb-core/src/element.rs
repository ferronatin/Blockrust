//! Outliner elements. Cubes are fully modelled; every other element type
//! (meshes, locators, null objects, ...) is kept as opaque JSON for now so
//! nothing is lost when a project is saved again.

use serde_json::{Value, json};

use crate::mesh::Mesh;
use crate::{Extra, Uuid, Vec3d, new_uuid};

/// The six faces of a cube, in the order Blockbench uses for rendering
/// (`Canvas.face_order`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FaceDirection {
    East,
    West,
    Up,
    Down,
    South,
    North,
}

impl FaceDirection {
    pub const ALL: [FaceDirection; 6] = [
        FaceDirection::East,
        FaceDirection::West,
        FaceDirection::Up,
        FaceDirection::Down,
        FaceDirection::South,
        FaceDirection::North,
    ];

    /// Order in which faces are written to a `.bbmodel` file.
    pub const SAVE_ORDER: [FaceDirection; 6] = [
        FaceDirection::North,
        FaceDirection::East,
        FaceDirection::South,
        FaceDirection::West,
        FaceDirection::Up,
        FaceDirection::Down,
    ];

    pub fn key(self) -> &'static str {
        match self {
            FaceDirection::East => "east",
            FaceDirection::West => "west",
            FaceDirection::Up => "up",
            FaceDirection::Down => "down",
            FaceDirection::South => "south",
            FaceDirection::North => "north",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    /// Outward normal in model space.
    pub fn normal(self) -> [f32; 3] {
        match self {
            FaceDirection::East => [1.0, 0.0, 0.0],
            FaceDirection::West => [-1.0, 0.0, 0.0],
            FaceDirection::Up => [0.0, 1.0, 0.0],
            FaceDirection::Down => [0.0, -1.0, 0.0],
            FaceDirection::South => [0.0, 0.0, 1.0],
            FaceDirection::North => [0.0, 0.0, -1.0],
        }
    }
}

/// Which texture a face shows.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum FaceTexture {
    /// No texture assigned; the face is drawn with the element's marker color.
    #[default]
    Blank,
    /// `texture: null` in Blockbench: the face is disabled and not drawn.
    Disabled,
    /// A texture of the project, referenced by UUID.
    Texture(Uuid),
}

#[derive(Clone, Debug, PartialEq)]
pub struct CubeFace {
    /// `[u1, v1, u2, v2]` in texture pixels (relative to the project resolution).
    pub uv: [f64; 4],
    pub texture: FaceTexture,
    /// 0, 90, 180 or 270 degrees.
    pub rotation: f64,
    pub tint: i64,
    pub cullface: String,
    pub enabled: bool,
    pub extra: Extra,
}

impl Default for CubeFace {
    fn default() -> Self {
        CubeFace {
            uv: [0.0; 4],
            texture: FaceTexture::Blank,
            rotation: 0.0,
            tint: -1,
            cullface: String::new(),
            enabled: true,
            extra: Extra::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cube {
    pub uuid: Uuid,
    pub name: String,
    pub from: Vec3d,
    pub to: Vec3d,
    pub origin: Vec3d,
    /// Euler angles in degrees, applied in Z-Y-X order like Blockbench.
    pub rotation: Vec3d,
    pub inflate: f64,
    pub stretch: Vec3d,
    pub box_uv: bool,
    pub uv_offset: [f64; 2],
    pub mirror_uv: bool,
    pub shade: bool,
    pub rescale: bool,
    pub locked: bool,
    pub visibility: bool,
    pub export: bool,
    pub autouv: i64,
    pub color: i64,
    /// Indexed by [`FaceDirection::index`].
    pub faces: [CubeFace; 6],
    pub extra: Extra,
}

impl Default for Cube {
    fn default() -> Self {
        Cube {
            uuid: new_uuid(),
            name: "cube".into(),
            from: [0.0; 3],
            to: [16.0; 3],
            origin: [0.0; 3],
            rotation: [0.0; 3],
            inflate: 0.0,
            stretch: [1.0; 3],
            box_uv: false,
            uv_offset: [0.0; 2],
            mirror_uv: false,
            shade: true,
            rescale: false,
            locked: false,
            visibility: true,
            export: true,
            autouv: 0,
            color: 0,
            faces: Default::default(),
            extra: Extra::new(),
        }
    }
}

impl Cube {
    pub fn face(&self, dir: FaceDirection) -> &CubeFace {
        &self.faces[dir.index()]
    }

    pub fn face_mut(&mut self, dir: FaceDirection) -> &mut CubeFace {
        &mut self.faces[dir.index()]
    }

    pub fn size(&self) -> Vec3d {
        [
            self.to[0] - self.from[0],
            self.to[1] - self.from[1],
            self.to[2] - self.from[2],
        ]
    }

    /// `from`/`to` after applying `inflate` and `stretch`
    /// (`adjustFromAndToForInflateAndStretch` in Blockbench).
    pub fn adjusted_bounds(&self) -> (Vec3d, Vec3d) {
        let size = self.size();
        let mut from = [0.0; 3];
        let mut to = [0.0; 3];
        for i in 0..3 {
            let half = size[i] / 2.0;
            let center = self.from[i] + half;
            from[i] = center - (half + self.inflate) * self.stretch[i];
            to[i] = center + (half + self.inflate) * self.stretch[i];
        }
        (from, to)
    }

    /// Face UVs of the box UV layout (Blockbench's `updateUV` with
    /// `box_uv` enabled), indexed by [`FaceDirection::index`].
    pub fn box_uv_layout(&self) -> [[f64; 4]; 6] {
        // Blockbench floors the size unless the format allows float sizes.
        let s = self.size().map(|v| v.abs().floor());
        let mut list: [(FaceDirection, [f64; 2], [f64; 2]); 6] = [
            (FaceDirection::East, [0.0, s[2]], [s[2], s[1]]),
            (FaceDirection::West, [s[2] + s[0], s[2]], [s[2], s[1]]),
            (FaceDirection::Up, [s[2] + s[0], s[2]], [-s[0], -s[2]]),
            (FaceDirection::Down, [s[2] + s[0] * 2.0, 0.0], [-s[0], s[2]]),
            (
                FaceDirection::South,
                [s[2] * 2.0 + s[0], s[2]],
                [s[0], s[1]],
            ),
            (FaceDirection::North, [s[2], s[2]], [s[0], s[1]]),
        ];
        if self.mirror_uv {
            for f in list.iter_mut() {
                f.1[0] += f.2[0];
                f.2[0] *= -1.0;
            }
            let (east_from, east_size) = (list[0].1, list[0].2);
            list[0].1 = list[1].1;
            list[0].2 = list[1].2;
            list[1].1 = east_from;
            list[1].2 = east_size;
        }
        let off = self.uv_offset;
        let mut out = [[0.0; 4]; 6];
        for (dir, from, size) in list {
            out[dir.index()] = [
                from[0] + off[0],
                from[1] + off[1],
                from[0] + size[0] + off[0],
                from[1] + size[1] + off[1],
            ];
        }
        out
    }

    /// UVs a face is drawn with: the box UV layout when enabled, otherwise
    /// the face's own UV.
    pub fn effective_uv(&self, dir: FaceDirection) -> [f64; 4] {
        if self.box_uv {
            self.box_uv_layout()[dir.index()]
        } else {
            self.face(dir).uv
        }
    }

    /// Writes the box UV layout into the faces (done before saving so that
    /// files stay compatible with tools that read face UVs directly).
    pub fn apply_box_uv(&mut self) {
        if !self.box_uv {
            return;
        }
        let layout = self.box_uv_layout();
        for dir in FaceDirection::ALL {
            let face = self.face_mut(dir);
            if face.texture != FaceTexture::Disabled {
                face.uv = layout[dir.index()];
            }
        }
    }
}

/// An element type Blockrust does not edit yet (mesh, locator, ...).
#[derive(Clone, Debug, PartialEq)]
pub struct OtherElement {
    pub uuid: Uuid,
    pub kind: String,
    pub name: String,
    /// The complete JSON object as read from the file.
    pub data: Extra,
}

impl OtherElement {
    /// A Blockbench null object (IK target / helper) at `position`.
    pub fn null_object(name: &str, position: Vec3d) -> OtherElement {
        let uuid = crate::new_uuid();
        let mut data = Extra::new();
        data.insert("name".into(), serde_json::json!(name));
        data.insert("type".into(), serde_json::json!("null_object"));
        data.insert("uuid".into(), serde_json::json!(uuid.to_string()));
        data.insert("position".into(), serde_json::json!(position));
        data.insert("ik_target".into(), serde_json::json!(""));
        data.insert("ik_source".into(), serde_json::json!(""));
        data.insert("ik_pole".into(), serde_json::json!(""));
        data.insert("lock_ik_target_rotation".into(), serde_json::json!(false));
        data.insert("visibility".into(), serde_json::json!(true));
        OtherElement {
            uuid,
            kind: "null_object".into(),
            name: name.into(),
            data,
        }
    }

    /// `position` of a null object or locator (`[0, 0, 0]` when missing).
    pub fn position(&self) -> Vec3d {
        let a = self.data.get("position").and_then(|v| v.as_array());
        [0, 1, 2].map(|i| {
            a.and_then(|a| a.get(i))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0)
        })
    }

    pub fn set_position(&mut self, p: Vec3d) {
        self.data.insert("position".into(), serde_json::json!(p));
    }

    /// A string property such as `ik_target`, empty when unset.
    pub fn str_field(&self, key: &str) -> &str {
        self.data.get(key).and_then(|v| v.as_str()).unwrap_or("")
    }

    pub fn set_str_field(&mut self, key: &str, value: &str) {
        self.data
            .insert(key.into(), serde_json::Value::String(value.into()));
    }

    pub fn bool_field(&self, key: &str) -> bool {
        self.data
            .get(key)
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }
}

/// Cubes are by far the most common element, so they are stored inline.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum Element {
    Cube(Cube),
    Mesh(Mesh),
    Other(OtherElement),
}

impl Element {
    pub fn uuid(&self) -> Uuid {
        match self {
            Element::Cube(c) => c.uuid,
            Element::Mesh(m) => m.uuid,
            Element::Other(o) => o.uuid,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Element::Cube(c) => &c.name,
            Element::Mesh(m) => &m.name,
            Element::Other(o) => &o.name,
        }
    }

    pub fn set_name(&mut self, name: String) {
        match self {
            Element::Cube(c) => c.name = name,
            Element::Mesh(m) => m.name = name,
            Element::Other(o) => {
                o.data.insert("name".into(), json!(name));
                o.name = name;
            }
        }
    }

    pub fn kind(&self) -> &str {
        match self {
            Element::Cube(_) => "cube",
            Element::Mesh(_) => "mesh",
            Element::Other(o) => &o.kind,
        }
    }

    pub fn visible(&self) -> bool {
        match self {
            Element::Cube(c) => c.visibility,
            Element::Mesh(m) => m.visibility,
            Element::Other(o) => o
                .data
                .get("visibility")
                .and_then(Value::as_bool)
                .unwrap_or(true),
        }
    }

    pub fn set_visible(&mut self, visible: bool) {
        match self {
            Element::Cube(c) => c.visibility = visible,
            Element::Mesh(m) => m.visibility = visible,
            Element::Other(o) => {
                o.data.insert("visibility".into(), json!(visible));
            }
        }
    }

    pub fn as_cube(&self) -> Option<&Cube> {
        match self {
            Element::Cube(c) => Some(c),
            _ => None,
        }
    }

    pub fn as_cube_mut(&mut self) -> Option<&mut Cube> {
        match self {
            Element::Cube(c) => Some(c),
            _ => None,
        }
    }

    pub fn as_mesh(&self) -> Option<&Mesh> {
        match self {
            Element::Mesh(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_mesh_mut(&mut self) -> Option<&mut Mesh> {
        match self {
            Element::Mesh(m) => Some(m),
            _ => None,
        }
    }

    /// Origin (pivot) and rotation of elements that have them.
    pub fn origin_rotation(&self) -> Option<(Vec3d, Vec3d)> {
        match self {
            Element::Cube(c) => Some((c.origin, c.rotation)),
            Element::Mesh(m) => Some((m.origin, m.rotation)),
            Element::Other(_) => None,
        }
    }

    /// Duplicates the element with a new UUID.
    pub fn duplicate(&self) -> Element {
        let mut copy = self.clone();
        match &mut copy {
            Element::Cube(c) => c.uuid = new_uuid(),
            Element::Mesh(m) => m.uuid = new_uuid(),
            Element::Other(o) => {
                o.uuid = new_uuid();
                o.data.insert("uuid".into(), json!(o.uuid.to_string()));
            }
        }
        copy
    }
}
