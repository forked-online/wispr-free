use serde::Serialize;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiError {
    pub(crate) kind: ErrorKind,
    /// For logs and details; the UI has its own words for each kind.
    pub(crate) message: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ErrorKind {
    Network,
    Checksum,
    Storage,
    Cancelled,
    Busy,
    ModelInUse,
    NotInstalled,
    UnknownModel,
    /// The desktop build has no such feature.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    Unsupported,
    Internal,
}

pub(crate) type ApiResult<T> = std::result::Result<T, ApiError>;
