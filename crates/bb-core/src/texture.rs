use crate::{Extra, Uuid, new_uuid};

/// A project texture. The pixels live in `source` as a `data:image/png;base64,`
/// URL when the texture is embedded, or on disk at `path` / `relative_path`.
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    pub uuid: Uuid,
    pub name: String,
    pub path: Option<String>,
    pub relative_path: Option<String>,
    pub source: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// UV size used by formats with per-texture UV size (Bedrock).
    pub uv_width: Option<f64>,
    pub uv_height: Option<f64>,
    pub visible: bool,
    pub internal: bool,
    pub saved: bool,
    pub extra: Extra,
}

impl Default for Texture {
    fn default() -> Self {
        Texture {
            uuid: new_uuid(),
            name: "texture".into(),
            path: None,
            relative_path: None,
            source: None,
            width: None,
            height: None,
            uv_width: None,
            uv_height: None,
            visible: true,
            internal: true,
            saved: true,
            extra: Extra::new(),
        }
    }
}
