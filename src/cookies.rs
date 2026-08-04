//! Cookie jar 解析 / 序列化 / Set-Cookie 合併（含刪除語意）。
//! 移植自 anigamer TS SDK `src/cookies.ts`（行為對齊，含測試）。

use indexmap::IndexMap;

/// Cookie jar：保序 map（round-trip parse→serialize 要保留插入序）。
pub type CookieJar = IndexMap<String, String>;

/// Bahamut 認證所需的 7 個 cookie。
pub const REQUIRED_BAHAMUT_COOKIES: [&str; 7] = [
    "BAHAID",
    "BAHAHASHID",
    "BAHANICK",
    "BAHALV",
    "BAHAFLT",
    "BAHAENUR",
    "BAHARUNE",
];

/// 解析 `a=b; c=d` 形式的 cookie 字串（值內含 `=` 保留；malformed 段跳過）。
pub fn parse_cookie_string(s: Option<&str>) -> CookieJar {
    let mut out = CookieJar::new();
    let Some(s) = s else { return out };
    for kv in s.split(';') {
        let Some(idx) = kv.find('=') else { continue };
        let k = kv[..idx].trim();
        let v = kv[idx + 1..].trim();
        if !k.is_empty() {
            out.insert(k.to_string(), v.to_string());
        }
    }
    out
}

/// 序列化成 `a=b; c=d`（插入序）。
pub fn serialize_cookies(jar: &CookieJar) -> String {
    jar.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// 解析單條 Set-Cookie 行 → `(name, value, deleted)`；malformed 回 None。
/// 刪除偵測：Max-Age ≤ 0、expires 過去、或值為 `deleted` 且帶任一 expiry 屬性。
fn parse_set_cookie_line(line: &str, now_ms: i64) -> Option<(String, String, bool)> {
    let mut segs = line.split(';');
    let head = segs.next()?;
    let idx = head.find('=')?;
    let name = head[..idx].trim().to_string();
    let value = head[idx + 1..].trim().to_string();
    if name.is_empty() {
        return None;
    }
    let mut max_age_deletion = false;
    let mut expires_in_past = false;
    let mut has_expiry_attr = false;
    for seg in segs {
        if seg.trim().is_empty() {
            continue;
        }
        let (attr_name, attr_value) = match seg.find('=') {
            Some(e) => (seg[..e].trim().to_lowercase(), seg[e + 1..].trim()),
            None => (seg.trim().to_lowercase(), ""),
        };
        if attr_name == "max-age" {
            has_expiry_attr = true;
            // Max-Age 優先於 Expires（RFC 6265 §5.3）；≤ 0 = 立即刪除
            if let Ok(age) = attr_value.trim().parse::<i64>() {
                if age <= 0 {
                    max_age_deletion = true;
                }
            }
        } else if attr_name == "expires" {
            has_expiry_attr = true;
            if let Some(t) = parse_http_date_ms(attr_value) {
                if t <= now_ms {
                    expires_in_past = true;
                }
            }
        }
    }
    let deleted_sentinel = value == "deleted" && has_expiry_attr;
    let deleted = max_age_deletion || expires_in_past || deleted_sentinel;
    Some((name, value, deleted))
}

/// 合併 Set-Cookie 到 jar（原地）；回傳是否有變動。刪除語意會移除對應 cookie。
pub fn merge_set_cookies(jar: &mut CookieJar, set_cookie: &[String], now_ms: i64) -> bool {
    let mut changed = false;
    for line in set_cookie {
        let Some((name, value, deleted)) = parse_set_cookie_line(line, now_ms) else {
            continue;
        };
        if deleted {
            if jar.shift_remove(&name).is_some() {
                changed = true;
            }
            continue;
        }
        if jar.get(&name) != Some(&value) {
            jar.insert(name, value);
            changed = true;
        }
    }
    changed
}

/// 回 `(ok, missing)`。ok=false 表缺必要 Bahamut cookie。
pub fn validate_bahamut_cookies(jar: &CookieJar) -> (bool, Vec<String>) {
    let missing: Vec<String> = REQUIRED_BAHAMUT_COOKIES
        .iter()
        .filter(|k| !jar.contains_key(**k) || jar.get(**k).map(|v| v.is_empty()).unwrap_or(true))
        .map(|k| k.to_string())
        .collect();
    (missing.is_empty(), missing)
}

/// 解析 HTTP 日期（RFC 1123/1036 常見型）→ epoch ms。僅需判「是否過去」，覆蓋 Bahamut 送的格式。
/// 支援 `Wed, 21 Oct 2026 07:28:00 GMT` 與 `Thu, 01-Jan-1970 00:00:01 GMT`。
fn parse_http_date_ms(s: &str) -> Option<i64> {
    let s = s.trim();
    // 去掉星期前綴（到第一個逗號後）
    let rest = s.split_once(',').map(|(_, r)| r.trim()).unwrap_or(s);
    // day sep 可能是空白或 '-'
    let norm = rest.replace('-', " ");
    let mut it = norm.split_whitespace();
    let day: i64 = it.next()?.parse().ok()?;
    let mon = month_num(it.next()?)?;
    let year: i64 = it.next()?.parse().ok()?;
    let time = it.next()?;
    let mut tp = time.split(':');
    let h: i64 = tp.next()?.parse().ok()?;
    let mi: i64 = tp.next()?.parse().ok()?;
    let sec: i64 = tp.next().unwrap_or("0").parse().ok()?;
    // days_from_civil (Hinnant)
    let y = if mon <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (mon + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400_000 + h * 3_600_000 + mi * 60_000 + sec * 1000)
}

fn month_num(m: &str) -> Option<i64> {
    Some(match &m.to_lowercase()[..m.len().min(3)] {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        _ => return None,
    })
}

/// 便利：`merge_set_cookies` 用當下時間。
pub fn merge_set_cookies_now(jar: &mut CookieJar, set_cookie: &[String]) -> bool {
    merge_set_cookies(jar, set_cookie, crate::now_ms())
}
