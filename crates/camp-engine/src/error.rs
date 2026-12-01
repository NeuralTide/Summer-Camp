use serde::Serialize;

/// What went wrong, in the same three parts the TS API used: a kind that maps
/// onto an HTTP status, a message for a person, and an optional `detail` with
/// validation failures an agent can act on line by line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(rename_all = "camelCase")]
pub struct EngineError {
    pub kind: ErrorKind,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    /// 400
    Invalid,
    /// 403
    Forbidden,
    /// 404
    NotFound,
    /// 409
    Conflict,
    /// 422
    Unprocessable,
    /// 500
    Internal,
}

impl ErrorKind {
    pub fn status(self) -> u16 {
        match self {
            Self::Invalid => 400,
            Self::Forbidden => 403,
            Self::NotFound => 404,
            Self::Conflict => 409,
            Self::Unprocessable => 422,
            Self::Internal => 500,
        }
    }
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.detail {
            // The detail is the whole point of the round trip for an agent, so
            // it survives into the display form verbatim.
            Some(d) => write!(f, "{}\n{}", self.message, d),
            None => f.write_str(&self.message),
        }
    }
}

impl EngineError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            detail: None,
        }
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Invalid, message)
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::NotFound, message)
    }
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Conflict, message)
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Internal, message)
    }
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
    /// A schema failure, formatted as `Invalid <what>` plus one line per issue.
    pub fn validation(what: &str, err: impl std::fmt::Display) -> Self {
        Self::invalid(format!("Invalid {what}")).with_detail(err.to_string())
    }
}

impl From<camp_core::store::StoreError> for EngineError {
    fn from(e: camp_core::store::StoreError) -> Self {
        match e {
            camp_core::store::StoreError::NotFound(id) => {
                Self::not_found(format!("No course \"{id}\"."))
            }
            other => Self::internal(other.to_string()),
        }
    }
}

impl From<serde_json::Error> for EngineError {
    fn from(e: serde_json::Error) -> Self {
        Self::invalid(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, EngineError>;
