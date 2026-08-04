//! # anigamer
//!
//! Unofficial Rust SDK for ani.gamer.com.tw (Bahamut animation).
//! 移植自同名 TypeScript SDK（<https://github.com/timo9378/anigamer>），行為對齊。
//!
//! - watch history（分頁 + 去重）
//! - cover URL（animeRef og:image 抓取）
//! - cookie 自動輪替（Set-Cookie 合併 + rotation callback 供持久化）
//! - BAHARUNE JWT 到期檢查（不驗簽）
//! - Bahamut `{error:{status:"NO_LOGIN"}}`（HTTP 200）→ [`BahamutApiError`]

pub mod client;
pub mod cookies;
pub mod endpoints;
pub mod errors;
pub mod http;
pub mod jwt;
pub mod types;

pub use client::{AniGamer, ClientOptions, CookieSource};
pub use cookies::{
    merge_set_cookies, parse_cookie_string, serialize_cookies, validate_bahamut_cookies, CookieJar,
    REQUIRED_BAHAMUT_COOKIES,
};
pub use endpoints::FetchAllHistoryOptions;
pub use errors::{BahamutApiError, Error, Result};
pub use http::{DEFAULT_API_BASE, DEFAULT_WEB_BASE};
pub use jwt::{check_jwt_expiry, check_jwt_expiry_default, decode_jwt_payload, JwtExpiry};
pub use types::{AnimeInfo, HistoryEntry, HistoryPage};

/// 現在 epoch 毫秒（測試會覆寫時間的部分改用參數版）。
pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 測試用的 now_ms（公開）。
#[doc(hidden)]
pub fn now_ms_pub() -> i64 {
    now_ms()
}
