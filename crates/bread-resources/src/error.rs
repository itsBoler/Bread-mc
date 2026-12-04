use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum ResourceError {
    /// Filesystem failure while reading a pack member.
    #[error("io error reading {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },

    /// JSON/JSONC syntax failure after comment stripping.
    #[error("jsonc parse failed in {path}: {message}")]
    Jsonc { path: PathBuf, message: String },

    /// A required key is absent from a well-formed document.
    #[error("missing field `{field}` in {path}")]
    MissingField { path: PathBuf, field: &'static str },

    /// A field carried an unexpected value.
    #[error("invalid value `{value}` for field `{field}` in {path}")]
    InvalidValue {
        path: PathBuf,
        field: String,
        value: String,
    },

    /// A `/* ... */` comment was never closed.
    #[error("unterminated block comment in {path}")]
    UnterminatedComment { path: PathBuf },

    /// An image referenced by a resource failed to decode.
    #[error("image decode failed for {path}: {message}")]
    Image { path: PathBuf, message: String },

    /// A JSON document failed to parse.
    #[error("invalid json in {path}: {message}")]
    InvalidJson { path: PathBuf, message: String },
}

impl ResourceError {
    pub(crate) fn at(path: &std::path::Path, message: impl Into<String>) -> Self {
        ResourceError::Jsonc {
            path: path.to_path_buf(),
            message: message.into(),
        }
    }
}
