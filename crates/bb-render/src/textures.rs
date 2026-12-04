//! Decoding texture pixels from a project texture.

use std::path::Path;

use base64::Engine;
use bb_core::Texture;
use image::RgbaImage;

/// Decodes a `data:image/...;base64,` URL.
pub fn decode_data_url(url: &str) -> Option<RgbaImage> {
    let (_, data) = url.split_once(";base64,")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .ok()?;
    image::load_from_memory(&bytes).ok().map(|i| i.to_rgba8())
}

/// Loads a texture's pixels: from a file next to the project (relative path),
/// then from its absolute path, then from the embedded data URL — the same
/// order Blockbench uses when opening a project.
pub fn load_texture_image(texture: &Texture, project_dir: Option<&Path>) -> Option<RgbaImage> {
    let from_file = |p: &Path| image::open(p).ok().map(|i| i.to_rgba8());
    if let (Some(rel), Some(dir)) = (
        texture.relative_path.as_deref().filter(|s| !s.is_empty()),
        project_dir,
    ) && let Some(img) = from_file(&dir.join(rel))
    {
        return Some(img);
    }
    if let Some(path) = texture.path.as_deref().filter(|s| !s.is_empty())
        && let Some(img) = from_file(Path::new(path))
    {
        return Some(img);
    }
    texture.source.as_deref().and_then(decode_data_url)
}

/// Cheap fingerprint to notice when a texture's pixels changed.
pub fn fingerprint(texture: &Texture) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    texture.path.hash(&mut h);
    texture.relative_path.hash(&mut h);
    if let Some(s) = &texture.source {
        s.len().hash(&mut h);
        // Hash a sample of the data instead of megabytes of base64.
        let bytes = s.as_bytes();
        let step = (bytes.len() / 256).max(1);
        for b in bytes.iter().step_by(step) {
            b.hash(&mut h);
        }
        bytes[bytes.len().saturating_sub(64)..].hash(&mut h);
    }
    h.finish()
}
