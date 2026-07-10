//! 錯誤型別。移植自 `src/errors.ts` + Rust 慣例的傳輸錯誤。

use thiserror::Error;

/// Bahamut JSON 端點的錯誤信封（HTTP 200 + `{error:{code,status,message}}`）。
#[derive(Debug, Clone)]
pub struct BahamutApiError {
    pub code: Option<i64>,
    pub status: Option<String>,
    pub message: Option<String>,
}

impl BahamutApiError {
    /// session 失效（NO_LOGIN / 401）→ 需重抓 cookie。
    pub fn is_auth_error(&self) -> bool {
        self.status.as_deref() == Some("NO_LOGIN") || self.code == Some(401)
    }
}

impl std::fmt::Display for BahamutApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let label = self
            .status
            .clone()
            .or_else(|| self.code.map(|c| c.to_string()))
            .unwrap_or_else(|| "unknown".to_string());
        write!(f, "Bahamut API error: {label}")?;
        if let Some(m) = &self.message {
            write!(f, " — {m}")?;
        }
        Ok(())
    }
}

impl std::error::Error for BahamutApiError {}

/// SDK 對外錯誤。
#[derive(Debug, Error)]
pub enum Error {
    #[error("Bahamut request failed: {status} ({url})")]
    Http { status: u16, url: String },
    #[error("network/transport error: {0}")]
    Transport(String),
    #[error(transparent)]
    Api(#[from] BahamutApiError),
    #[error("failed to parse response JSON")]
    Parse,
}

pub type Result<T> = std::result::Result<T, Error>;
