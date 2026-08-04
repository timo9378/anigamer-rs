//! HTTP 層：注入 cookie jar、捕捉 Set-Cookie 回 jar、觸發 rotation callback。
//! 移植自 `src/http.ts`。

use std::time::Duration;

use parking_lot::Mutex;

use crate::cookies::{merge_set_cookies_now, serialize_cookies, CookieJar};
use crate::errors::{BahamutApiError, Error, Result};

pub const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

/// 共享 HTTP context（cookie jar 用 Mutex 以支援跨請求輪替 + 熱抽換）。
/// cookie rotation 持久化 callback（收到 Set-Cookie 合併後觸發）。
pub type CookiesRotatedCallback = std::sync::Arc<dyn Fn(&CookieJar) + Send + Sync>;

/// API 服務的 base URL（`/anime/v3/*`）。
pub const DEFAULT_API_BASE: &str = "https://api.gamer.com.tw";
/// 公開網站的 base URL（`animeRef.php` 等 HTML 頁）。
pub const DEFAULT_WEB_BASE: &str = "https://ani.gamer.com.tw";

pub struct HttpContext {
    pub jar: Mutex<CookieJar>,
    pub client: reqwest::Client,
    pub user_agent: String,
    pub timeout_ms: u64,
    /// Bahamut 輪替 cookie 時呼叫（用來持久化到磁碟）。
    pub on_cookies_rotated: Option<CookiesRotatedCallback>,
    /// 見 [`DEFAULT_API_BASE`]。存在的理由是**可測性**——位址寫死在 `format!` 裡的話，
    /// 呼叫端沒有任何辦法用 mock server 攔下來（改 DNS 也不行，這兩個都是 https，
    /// 憑證對不上）。預設值就是正式位址、編譯進去，所以正式路徑的行為完全不變。
    pub api_base: String,
    /// 見 [`DEFAULT_WEB_BASE`]。
    pub web_base: String,
}

/// GET：塞當前 cookie jar、抓 Set-Cookie 回寫 jar、變動時觸發 callback。非 2xx → Err。
pub async fn bahamut_get(ctx: &HttpContext, url: &str, timeout_ms: Option<u64>) -> Result<String> {
    let cookie_header = serialize_cookies(&ctx.jar.lock());
    let resp = ctx
        .client
        .get(url)
        .header("Cookie", cookie_header)
        .header("User-Agent", &ctx.user_agent)
        .header("Accept", "*/*")
        .header("Accept-Language", "zh-TW,zh;q=0.9")
        .header("Referer", "https://ani.gamer.com.tw/")
        .header("Origin", "https://ani.gamer.com.tw")
        .timeout(Duration::from_millis(timeout_ms.unwrap_or(ctx.timeout_ms)))
        .send()
        .await
        .map_err(|e| Error::Transport(e.to_string()))?;

    // 捕捉 Set-Cookie（reqwest 保留多筆）
    let set_cookies: Vec<String> = resp
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok().map(String::from))
        .collect();
    if !set_cookies.is_empty() {
        let changed = {
            let mut jar = ctx.jar.lock();
            merge_with_destructive_guard(&mut jar, &set_cookies)
        };
        if changed {
            if let Some(cb) = &ctx.on_cookies_rotated {
                cb(&ctx.jar.lock());
            }
        }
    }

    let status = resp.status();
    if !status.is_success() {
        return Err(Error::Http {
            status: status.as_u16(),
            url: url.to_string(),
        });
    }
    resp.text()
        .await
        .map_err(|e| Error::Transport(e.to_string()))
}

/// `bahamut_get` + JSON parse + 錯誤信封處理（HTTP 200 + `{error:...}` → BahamutApiError）。
pub async fn bahamut_get_json(
    ctx: &HttpContext,
    url: &str,
    timeout_ms: Option<u64>,
) -> Result<serde_json::Value> {
    let text = bahamut_get(ctx, url, timeout_ms).await?;
    let data: serde_json::Value = serde_json::from_str(&text).map_err(|_| Error::Parse)?;
    if let Some(err) = data.get("error").filter(|e| !e.is_null()) {
        return Err(Error::Api(BahamutApiError {
            code: err.get("code").and_then(|v| v.as_i64()),
            status: err.get("status").and_then(|v| v.as_str()).map(String::from),
            message: err
                .get("message")
                .and_then(|v| v.as_str())
                .map(String::from),
        }));
    }
    Ok(data)
}

/// merge + **破壞性 rotation 守門**：Bahamut 偶發用 `deleted; Max-Age=0` 掏空 web cookie
/// （TS 端 live 曾因此把記憶體 jar 清空、之後每輪 sync 皆 skip 直到重啟）。
/// merge 後若必要 cookie「從齊變缺」→ 還原快照、回 false（不觸發 persist callback）。
/// 若 session 真的死了，保留舊 jar 也只是繼續收 NO_LOGIN（告警照發），無害。
pub(crate) fn merge_with_destructive_guard(jar: &mut CookieJar, set_cookies: &[String]) -> bool {
    let before_ok = crate::cookies::validate_bahamut_cookies(jar).0;
    let snapshot = if before_ok { Some(jar.clone()) } else { None };
    let changed = merge_set_cookies_now(jar, set_cookies);
    if changed && before_ok && !crate::cookies::validate_bahamut_cookies(jar).0 {
        if let Some(snap) = snapshot {
            *jar = snap;
        }
        return false; // 已還原＝視為未變動
    }
    changed
}

#[cfg(test)]
mod guard_tests {
    use super::merge_with_destructive_guard;
    use crate::cookies::{parse_cookie_string, REQUIRED_BAHAMUT_COOKIES};

    fn full_jar() -> crate::cookies::CookieJar {
        let s = REQUIRED_BAHAMUT_COOKIES
            .iter()
            .map(|k| format!("{k}=v.x"))
            .collect::<Vec<_>>()
            .join("; ");
        parse_cookie_string(Some(&s))
    }

    #[test]
    fn destructive_rotation_restores_snapshot() {
        let mut jar = full_jar();
        let before = jar.clone();
        // Bahamut 式掏空：BAHARUNE deleted
        let sc = vec!["BAHARUNE=deleted; Max-Age=0; Path=/".to_string()];
        let changed = merge_with_destructive_guard(&mut jar, &sc);
        assert!(!changed, "破壞性 rotation 應視為未變動");
        assert_eq!(jar, before, "jar 應還原快照");
    }

    #[test]
    fn benign_rotation_passes_through() {
        let mut jar = full_jar();
        let sc = vec!["BAHARUNE=new.value; Path=/".to_string()];
        let changed = merge_with_destructive_guard(&mut jar, &sc);
        assert!(changed);
        assert_eq!(jar.get("BAHARUNE").map(String::as_str), Some("new.value"));
    }

    #[test]
    fn already_broken_jar_merges_normally() {
        // 原本就缺 → 不啟動守門（照常 merge，例如登入流程逐步補 cookie）
        let mut jar = parse_cookie_string(Some("BAHAID=x"));
        let sc = vec!["BAHANICK=n; Path=/".to_string()];
        assert!(merge_with_destructive_guard(&mut jar, &sc));
        assert_eq!(jar.get("BAHANICK").map(String::as_str), Some("n"));
    }
}
