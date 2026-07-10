//! `AniGamer` client。移植自 `src/client.ts`。


use parking_lot::Mutex;

use crate::cookies::{parse_cookie_string, validate_bahamut_cookies, CookieJar};
use crate::endpoints::{
    fetch_all_history, fetch_anime_info, fetch_cover, fetch_history_page, FetchAllHistoryOptions,
};
use crate::errors::Result;
use crate::http::{HttpContext, DEFAULT_USER_AGENT};
use crate::jwt::{check_jwt_expiry_default, JwtExpiry};
use crate::types::{AnimeInfo, HistoryEntry, HistoryPage};

/// Cookie 來源：原始字串或已解析 jar。
pub enum CookieSource {
    Str(String),
    Jar(CookieJar),
}

impl From<&str> for CookieSource {
    fn from(s: &str) -> Self {
        CookieSource::Str(s.to_string())
    }
}
impl From<String> for CookieSource {
    fn from(s: String) -> Self {
        CookieSource::Str(s)
    }
}
impl From<CookieJar> for CookieSource {
    fn from(j: CookieJar) -> Self {
        CookieSource::Jar(j)
    }
}

pub struct ClientOptions {
    pub cookie: CookieSource,
    pub timeout_ms: u64,
    pub user_agent: String,
    pub on_cookies_rotated: Option<crate::http::CookiesRotatedCallback>,
    /// 自訂 reqwest client（共用連線池；預設自建）。
    pub client: Option<reqwest::Client>,
}

impl ClientOptions {
    pub fn new(cookie: impl Into<CookieSource>) -> Self {
        Self {
            cookie: cookie.into(),
            timeout_ms: 8000,
            user_agent: DEFAULT_USER_AGENT.to_string(),
            on_cookies_rotated: None,
            client: None,
        }
    }
    pub fn on_cookies_rotated(mut self, cb: crate::http::CookiesRotatedCallback) -> Self {
        self.on_cookies_rotated = Some(cb);
        self
    }
    pub fn client(mut self, c: reqwest::Client) -> Self {
        self.client = Some(c);
        self
    }
}

pub struct AniGamer {
    ctx: HttpContext,
}

impl AniGamer {
    pub fn new(options: ClientOptions) -> Self {
        let jar = match options.cookie {
            CookieSource::Str(s) => parse_cookie_string(Some(&s)),
            CookieSource::Jar(j) => j,
        };
        let client = options.client.unwrap_or_else(|| {
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::limited(10))
                .build()
                .expect("build reqwest client")
        });
        AniGamer {
            ctx: HttpContext {
                jar: Mutex::new(jar),
                client,
                user_agent: options.user_agent,
                timeout_ms: options.timeout_ms,
                on_cookies_rotated: options.on_cookies_rotated,
            },
        }
    }

    /// 當前 cookie jar 快照。
    pub fn cookies(&self) -> CookieJar {
        self.ctx.jar.lock().clone()
    }

    /// 熱抽換 cookie jar（內部短鎖）。取代 TS SDK 「換整個 client」的模式——
    /// Rust 端內部已是 `Mutex<CookieJar>`，共享一個 `AniGamer` + 換 jar 內容即可，
    /// 呼叫端不必套外層鎖或 ArcSwap。回傳前的舊 jar。
    pub fn set_cookies(&self, jar: CookieJar) -> CookieJar {
        std::mem::replace(&mut self.ctx.jar.lock(), jar)
    }

    /// `(ok, missing)`：ok=false 表缺必要 Bahamut cookie。
    pub fn validate(&self) -> (bool, Vec<String>) {
        validate_bahamut_cookies(&self.ctx.jar.lock())
    }

    /// 解碼 BAHARUNE 回到期狀態（不請求）；缺/壞回 None。
    pub fn jwt_status(&self) -> Option<JwtExpiry> {
        let baharune = self.ctx.jar.lock().get("BAHARUNE").cloned();
        baharune.as_deref().and_then(check_jwt_expiry_default)
    }

    /// 抓單頁觀看歷史。
    pub async fn history(&self, page: i64) -> Result<HistoryPage> {
        fetch_history_page(&self.ctx, page).await
    }

    /// 走完所有頁、回去重扁平陣列。
    pub async fn history_all(&self, options: Option<FetchAllHistoryOptions>) -> Result<Vec<HistoryEntry>> {
        fetch_all_history(&self.ctx, &options.unwrap_or_default()).await
    }

    /// animeRef 頁 og meta 抓取。
    pub async fn anime_info(&self, anime_sn: i64) -> Result<AnimeInfo> {
        fetch_anime_info(&self.ctx, anime_sn).await
    }

    /// 便利：只取 cover。
    pub async fn cover(&self, anime_sn: i64) -> Result<Option<String>> {
        fetch_cover(&self.ctx, anime_sn).await
    }
}
