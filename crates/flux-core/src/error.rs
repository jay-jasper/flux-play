use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", content = "message")]
pub enum FluxError {
    #[error("网络超时：{0}")]
    NetworkTimeout(String),

    #[error("网络错误：{0}")]
    Network(String),

    #[error("平台拦截了请求：{0}")]
    AntiBotChallenge(String),

    #[error("播放地址已失效：{0}")]
    CdnExpired(String),

    #[error("解密失败：{0}")]
    DrmKeyError(String),

    #[error("无法识别平台返回的数据：{0}")]
    ParseError(String),

    #[error("{0}")]
    NotFound(String),

    #[error("需要登录：{0}")]
    AuthRequired(String),

    #[error("{0}")]
    InvalidArgument(String),

    #[error("内部错误：{0}")]
    Internal(String),
}

pub type FluxResult<T> = Result<T, FluxError>;

/// How FFmpeg is installed on this system, for errors that ask for it.
pub const GET_FFMPEG: &str = if cfg!(target_os = "macos") {
    "brew install ffmpeg"
} else if cfg!(windows) {
    "winget install Gyan.FFmpeg"
} else {
    "用系统的软件包管理器"
};
