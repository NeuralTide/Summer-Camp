use thiserror::Error;

#[derive(Debug, Error)]
pub enum VoiceError {
    #[error("{0} is not configured")]
    NotConfigured(&'static str),
    #[error("could not reach {url}: {message}")]
    Unreachable { url: String, message: String },
    #[error("{url} answered {status}: {body}")]
    Http {
        url: String,
        status: u16,
        body: String,
    },
    #[error("timed out waiting for {0}")]
    Timeout(&'static str),
    #[error("cancelled")]
    Cancelled,
    #[error("unexpected response: {0}")]
    Protocol(String),
    #[error("audio: {0}")]
    Audio(String),
    #[error("the voice session has shut down")]
    Closed,
}

pub type Result<T, E = VoiceError> = std::result::Result<T, E>;

impl VoiceError {
    pub(crate) fn from_reqwest(url: &str, e: reqwest::Error) -> Self {
        if e.is_timeout() {
            VoiceError::Timeout("server")
        } else {
            VoiceError::Unreachable {
                url: url.to_string(),
                message: e.to_string(),
            }
        }
    }
}

/// Turn a non-2xx response into [`VoiceError::Http`], keeping a short body.
pub(crate) async fn check_status(url: &str, resp: reqwest::Response) -> Result<reqwest::Response> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let mut body = resp.text().await.unwrap_or_default();
    if body.len() > 500 {
        let mut cut = 500;
        while !body.is_char_boundary(cut) {
            cut -= 1;
        }
        body.truncate(cut);
    }
    Err(VoiceError::Http {
        url: url.to_string(),
        status: status.as_u16(),
        body,
    })
}

/// Join a configured base URL and a route, tolerating a trailing slash or a
/// base that already ends in `/v1`.
pub(crate) fn join_url(base: &str, route: &str) -> String {
    let base = base.trim_end_matches('/');
    if let Some(rest) = route.strip_prefix("/v1/")
        && base.ends_with("/v1")
    {
        return format!("{base}/{rest}");
    }
    format!("{base}{route}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn join_url_handles_v1_suffix() {
        assert_eq!(
            super::join_url("http://h:1/", "/v1/models"),
            "http://h:1/v1/models"
        );
        assert_eq!(
            super::join_url("http://h:1/v1", "/v1/models"),
            "http://h:1/v1/models"
        );
        assert_eq!(
            super::join_url("http://h:1", "/api/tags"),
            "http://h:1/api/tags"
        );
    }
}
