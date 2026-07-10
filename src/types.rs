//! 對外資料型別。移植自 `src/types.ts`。

use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    pub anime_sn: i64,
    pub video_sn: i64,
    pub title: String,
    /// 集數（Bahamut 有時非數字，如 "OVA"）
    pub episode: Option<String>,
    /// history 回應內附的縮圖 cover（比 og:image 低解，但免額外請求）
    pub cover: Option<String>,
    /// 片長（分鐘）
    pub duration: Option<f64>,
    /// 觀看時間 "2026-05-27 13:20:00"（Bahamut 本地時間，非 ISO）
    pub watched_at: Option<String>,
    /// 原始 entry（保留尚未 typed 的欄位，如 raw.history 的 nested 集數）
    pub raw: Value,
}

#[derive(Debug, Clone)]
pub struct HistoryPage {
    pub entries: Vec<HistoryEntry>,
    pub page: i64,
    pub total_page: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnimeInfo {
    pub anime_sn: i64,
    /// og:image URL
    pub cover: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
}
