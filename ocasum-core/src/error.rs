use thiserror::Error;

#[derive(Debug, Error)]
pub enum OcasumError {
    #[error("failed to read {path}: {source}")]
    IoRead {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to write {path}: {reason}")]
    IoWrite { path: String, reason: String },

    #[error("failed to parse TOML in {path}: {reason}")]
    TomlParse { path: String, reason: String },

    #[error("failed to serialize TOML: {0}")]
    TomlSerialize(#[from] toml::ser::Error),

    #[error("failed to parse YAML in {path}: {reason}")]
    YamlParse { path: String, reason: String },

    #[error("invalid color hex '{0}'")]
    InvalidHexColor(String),

    #[error("registry operation '{op}' failed on '{key}' (code {code})")]
    Registry { op: &'static str, key: String, code: u32 },

    #[error("telemetry error: {0}")]
    Telemetry(String),

    #[error("auto dark mode import failed: {0}")]
    AdmImport(String),

    #[error("external command '{command}' failed: {reason}")]
    CommandFailed { command: String, reason: String },

    #[error("config validation failed: {0}")]
    ConfigValidation(String),

    #[error("control IPC failed: {0}")]
    Control(String),
}

pub type CoreResult<T> = std::result::Result<T, OcasumError>;
