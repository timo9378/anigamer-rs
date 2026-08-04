//! 解碼 BAHARUNE JWT payload（不驗簽）以讀取 exp。移植自 `src/jwt.ts`。

use base64::Engine;
use serde::Deserialize;

/// 解碼 JWT payload（不驗簽）；任何解析失敗回 None。
pub fn decode_jwt_payload(jwt: &str) -> Option<serde_json::Value> {
    let parts: Vec<&str> = jwt.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    let payload = parts[1];
    if payload.is_empty() {
        return None;
    }
    // base64url → base64 → decode（補 padding）
    let b64 = payload.replace('-', "+").replace('_', "/");
    let pad = (4 - b64.len() % 4) % 4;
    let padded = format!("{b64}{}", "=".repeat(pad));
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(padded)
        .ok()?;
    let json = String::from_utf8(bytes).ok()?;
    serde_json::from_str(&json).ok()
}

#[derive(Debug, Clone, PartialEq)]
pub struct JwtExpiry {
    /// exp（epoch ms）
    pub expires_at_ms: i64,
    pub seconds_until_expiry: i64,
    pub is_expired: bool,
    /// 剩 < soon 門檻（預設 24h）
    pub is_expiring_soon: bool,
}

#[derive(Deserialize)]
struct ExpClaim {
    exp: Option<f64>,
}

/// 檢查 BAHARUNE 到期狀態；malformed 或無 exp 回 None。
pub fn check_jwt_expiry(jwt: &str, soon_threshold_sec: i64) -> Option<JwtExpiry> {
    let payload = decode_jwt_payload(jwt)?;
    let exp = serde_json::from_value::<ExpClaim>(payload).ok()?.exp?;
    // JS `typeof exp === 'number'`：整數才有意義；這裡取整
    let exp = exp as i64;
    if exp == 0 {
        return None;
    }
    let now_sec = crate::now_ms() / 1000;
    let secs = exp - now_sec;
    Some(JwtExpiry {
        expires_at_ms: exp * 1000,
        seconds_until_expiry: secs,
        is_expired: secs <= 0,
        is_expiring_soon: secs > 0 && secs < soon_threshold_sec,
    })
}

/// 預設 24h soon 門檻。
pub fn check_jwt_expiry_default(jwt: &str) -> Option<JwtExpiry> {
    check_jwt_expiry(jwt, 86_400)
}
