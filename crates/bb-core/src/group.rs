use crate::{Extra, Uuid, Vec3d, new_uuid};

/// A folder in the outliner. In bone-rig formats (Bedrock, modded entity,
/// generic) it is also a bone: its origin is the pivot and its rotation is
/// inherited by the children.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub uuid: Uuid,
    pub name: String,
    pub origin: Vec3d,
    pub rotation: Vec3d,
    pub color: i64,
    pub visibility: bool,
    pub export: bool,
    pub locked: bool,
    pub mirror_uv: bool,
    pub extra: Extra,
}

impl Default for Group {
    fn default() -> Self {
        Group {
            uuid: new_uuid(),
            name: "group".into(),
            origin: [0.0; 3],
            rotation: [0.0; 3],
            color: 0,
            visibility: true,
            export: true,
            locked: false,
            mirror_uv: false,
            extra: Extra::new(),
        }
    }
}
