//! Bahamut 端點：觀看歷史（分頁 + 去重）、animeRef 頁 og meta 抓取。
//! 移植自 `src/endpoints/history.ts` + `anime-info.ts`。

use std::collections::HashSet;
use std::time::Duration;

use crate::errors::Result;
use crate::http::{bahamut_get, bahamut_get_json, HttpContext};
use crate::types::{AnimeInfo, HistoryEntry, HistoryPage};

// ── history ────────────────────────────────────────────────────────────────

fn normalize_entry(raw: &serde_json::Value) -> HistoryEntry {
    let mut entry = HistoryEntry {
        anime_sn: raw.get("animeSn").and_then(|v| v.as_i64()).unwrap_or(0),
        video_sn: raw.get("videoSn").and_then(|v| v.as_i64()).unwrap_or(0),
        title: raw
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        episode: None,
        cover: None,
        duration: None,
        watched_at: None,
        raw: raw.clone(),
    };
    // episode != null → String(episode)（Bahamut 可能給數字或字串）
    match raw.get("episode") {
        Some(serde_json::Value::String(s)) => entry.episode = Some(s.clone()),
        Some(serde_json::Value::Number(n)) => entry.episode = Some(n.to_string()),
        _ => {}
    }
    if let Some(c) = raw
        .get("cover")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        entry.cover = Some(c.to_string());
    }
    if let Some(d) = raw.get("duration").and_then(|v| v.as_f64()) {
        entry.duration = Some(d);
    }
    if let Some(w) = raw
        .get("watchTime")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        entry.watched_at = Some(w.to_string());
    }
    entry
}

/// 抓單頁觀看歷史。Bahamut 每頁約 24 筆；`total_page` 告訴何時停。
pub async fn fetch_history_page(ctx: &HttpContext, page: i64) -> Result<HistoryPage> {
    let url = format!("{}/anime/v3/history.php?page={page}", ctx.api_base);
    let data = bahamut_get_json(ctx, &url, None).await?;
    let raw_entries = data.pointer("/data/history").and_then(|v| v.as_array());
    let entries = raw_entries
        .map(|a| a.iter().map(normalize_entry).collect())
        .unwrap_or_default();
    let total_page = data
        .pointer("/data/totalPage")
        .and_then(|v| v.as_i64())
        .unwrap_or(page);
    Ok(HistoryPage {
        entries,
        page,
        total_page,
    })
}

#[derive(Debug, Clone)]
pub struct FetchAllHistoryOptions {
    /// 走訪頁數上限，預設 20。
    pub max_pages: i64,
    /// 每頁間隔 ms，預設 500。
    pub delay_ms: u64,
}

impl Default for FetchAllHistoryOptions {
    fn default() -> Self {
        Self {
            max_pages: 20,
            delay_ms: 500,
        }
    }
}

/// 走完所有頁、回扁平去重陣列（key = `animeSn:videoSn`，首見為準＝最新觀看序）。
pub async fn fetch_all_history(
    ctx: &HttpContext,
    opts: &FetchAllHistoryOptions,
) -> Result<Vec<HistoryEntry>> {
    let mut seen: HashSet<(i64, i64)> = HashSet::new();
    let mut out: Vec<HistoryEntry> = Vec::new();
    let mut page = 1;
    while page <= opts.max_pages {
        let result = fetch_history_page(ctx, page).await?;
        if result.entries.is_empty() {
            break;
        }
        for entry in result.entries {
            let key = (entry.anime_sn, entry.video_sn);
            if seen.insert(key) {
                out.push(entry);
            }
        }
        if page >= result.total_page {
            break;
        }
        if opts.delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(opts.delay_ms)).await;
        }
        page += 1;
    }
    Ok(out)
}

// ── anime info（og meta 抓取）────────────────────────────────────────────────

/// 抓 animeRef 公開頁、擷取 og meta（cover/title/description）。
pub async fn fetch_anime_info(ctx: &HttpContext, anime_sn: i64) -> Result<AnimeInfo> {
    let url = format!("{}/animeRef.php?sn={anime_sn}", ctx.web_base);
    let html = bahamut_get(ctx, &url, Some(6000)).await?;
    Ok(AnimeInfo {
        anime_sn,
        cover: extract_meta(&html, "og:image"),
        title: extract_meta(&html, "og:title"),
        description: extract_meta(&html, "og:description"),
    })
}

/// 便利：只取 cover。
pub async fn fetch_cover(ctx: &HttpContext, anime_sn: i64) -> Result<Option<String>> {
    Ok(fetch_anime_info(ctx, anime_sn).await?.cover)
}

/// 擷取 `<meta property|name="X" content="Y">`（等價 TS regex；不引入 regex 依賴，手寫掃描）。
pub(crate) fn extract_meta(html: &str, property: &str) -> Option<String> {
    let hay = html.to_lowercase();
    let needle = property.to_lowercase();
    let mut from = 0;
    while let Some(pos) = hay[from..].find("<meta") {
        let start = from + pos;
        // meta tag 到 '>'
        let end = hay[start..]
            .find('>')
            .map(|e| start + e + 1)
            .unwrap_or(html.len());
        let tag_lower = &hay[start..end];
        let tag_orig = &html[start..end];
        // 需同時含 property|name="X" 與 content="Y"，且 property 在 content 前（TS regex 語意）
        let has_prop = tag_lower.contains(&format!("property=\"{needle}\""))
            || tag_lower.contains(&format!("property='{needle}'"))
            || tag_lower.contains(&format!("name=\"{needle}\""))
            || tag_lower.contains(&format!("name='{needle}'"));
        if has_prop {
            if let Some(v) = extract_content_after(tag_orig, tag_lower, &needle) {
                return Some(v);
            }
        }
        from = end;
    }
    None
}

/// 在 property 之後找第一個 content="..."（對齊 TS regex 的 property→content 順序要求）。
fn extract_content_after(tag_orig: &str, tag_lower: &str, needle: &str) -> Option<String> {
    let prop_pos = ["property=\"", "property='", "name=\"", "name='"]
        .iter()
        .filter_map(|p| tag_lower.find(&format!("{p}{needle}")))
        .min()?;
    let after = &tag_lower[prop_pos..];
    let cpos = after.find("content=")?;
    let cabs = prop_pos + cpos + "content=".len();
    let bytes = tag_orig.as_bytes();
    let quote = *bytes.get(cabs)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let val_start = cabs + 1;
    let rel_end = tag_orig[val_start..].find(quote as char)?;
    Some(tag_orig[val_start..val_start + rel_end].to_string())
}

#[cfg(test)]
mod tests {
    use super::extract_meta;
    #[test]
    fn og_image_basic() {
        let html = r#"<html><head><meta property="og:image" content="https://x/cover.jpg"><meta property="og:title" content="標題"></head></html>"#;
        assert_eq!(
            extract_meta(html, "og:image").as_deref(),
            Some("https://x/cover.jpg")
        );
        assert_eq!(extract_meta(html, "og:title").as_deref(), Some("標題"));
    }
    #[test]
    fn name_variant_and_single_quotes() {
        let html = r#"<meta name='og:description' content='desc here'>"#;
        assert_eq!(
            extract_meta(html, "og:description").as_deref(),
            Some("desc here")
        );
    }
    #[test]
    fn missing_returns_none() {
        assert_eq!(extract_meta("<html></html>", "og:image"), None);
    }
}
