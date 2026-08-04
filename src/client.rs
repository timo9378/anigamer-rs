//! `AniGamer` client。移植自 `src/client.ts`。

use parking_lot::Mutex;

use crate::cookies::{parse_cookie_string, validate_bahamut_cookies, CookieJar};
use crate::endpoints::{
    fetch_all_history, fetch_anime_info, fetch_cover, fetch_history_page, FetchAllHistoryOptions,
};
use crate::errors::Result;
use crate::http::{HttpContext, DEFAULT_API_BASE, DEFAULT_USER_AGENT, DEFAULT_WEB_BASE};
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
    /// 上游 base URL。`None` = 正式位址（[`DEFAULT_API_BASE`] / [`DEFAULT_WEB_BASE`]）。
    /// 只有測試需要動它——見 [`ClientOptions::base_urls`]。
    pub api_base: Option<String>,
    pub web_base: Option<String>,
}

impl ClientOptions {
    pub fn new(cookie: impl Into<CookieSource>) -> Self {
        Self {
            cookie: cookie.into(),
            timeout_ms: 8000,
            user_agent: DEFAULT_USER_AGENT.to_string(),
            on_cookies_rotated: None,
            client: None,
            api_base: None,
            web_base: None,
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
    /// 把兩個上游指到別的地方。**只有測試該用它**——把 mock server 的位址傳進來，
    /// `history*` 與 `anime_info`/`cover` 就打得到本機。
    ///
    /// 兩個分開是因為它們本來就是兩個不同的服務：`api` 是 JSON API（歷史紀錄），
    /// `web` 是公開網站的 HTML 頁（封面圖的 og meta）。測試通常只需要其中一個，
    /// 但同一個 mock server 兩個都指過去也可以。
    ///
    /// 尾端的斜線會被去掉，所以傳 `http://127.0.0.1:1234` 或 `http://127.0.0.1:1234/` 都行。
    pub fn base_urls(mut self, api: impl Into<String>, web: impl Into<String>) -> Self {
        self.api_base = Some(api.into());
        self.web_base = Some(web.into());
        self
    }
}

/// base URL 正規化：`None` → 預設；尾端斜線去掉（路徑一律以 `/` 開頭串上去，
/// 不去掉的話會變成 `//anime/v3/...`，多數伺服器會 404 而不是報錯）。
fn trim_base(given: Option<String>, default: &str) -> String {
    given
        .map(|s| s.trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default.to_string())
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
                api_base: trim_base(options.api_base, DEFAULT_API_BASE),
                web_base: trim_base(options.web_base, DEFAULT_WEB_BASE),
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
    pub async fn history_all(
        &self,
        options: Option<FetchAllHistoryOptions>,
    ) -> Result<Vec<HistoryEntry>> {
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
