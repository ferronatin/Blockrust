//! Import/export codecs. Each format implements [`Codec`]; the native format
//! is [`bbmodel::BbModelCodec`], ported from `js/formats/bbmodel.js`.

pub mod bbmodel;
pub mod bedrock;
pub mod java_block;

use bb_core::Project;

#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("not a valid {format} file: {reason}")]
    Invalid {
        format: &'static str,
        reason: String,
    },
    #[error("unsupported: {0}")]
    Unsupported(String),
}

pub type Result<T> = std::result::Result<T, FormatError>;

/// A file format that can be read into and/or written from a [`Project`].
pub trait Codec {
    /// Stable id, e.g. `"bbmodel"`.
    fn id(&self) -> &'static str;
    /// File extension without the dot.
    fn extension(&self) -> &'static str;
    fn import(&self, bytes: &[u8]) -> Result<Project>;
    fn export(&self, project: &Project) -> Result<Vec<u8>>;
}
