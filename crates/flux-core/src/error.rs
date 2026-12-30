use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", content = "message")]
pub enum FluxError {
    #[error("network timeout: {0}")]
    NetworkTimeout(String),

    #[error("network error: {0}")]
    Network(String),

    #[error("anti-bot challenge triggered: {0}")]
    AntiBotChallenge(String),

    #[error("cdn url expired or forbidden: {0}")]
    CdnExpired(String),

    #[error("drm/cenc key error: {0}")]
    DrmKeyError(String),

    #[error("parse error: {0}")]
    ParseError(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("authentication required: {0}")]
    AuthRequired(String),

    #[error("plugin permission denied: {0}")]
    PluginPermissionDenied(String),

    #[error("invalid argument: {0}")]
    InvalidArgument(String),

    #[error("internal error: {0}")]
    Internal(String),
}

pub type FluxResult<T> = Result<T, FluxError>;
