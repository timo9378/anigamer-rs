//! `ClientOptions::base_urls` —— 把兩個上游指到 mock server。
//!
//! 這個選項存在的唯一理由是可測性，所以它自己更需要被測到：如果 `base_url` 沒有真的
//! 被用上（例如哪天有人在 endpoints 裡新加一支 API 又把位址寫死回去），症狀是
//! **測試會安靜地打到真的 Bahamut**——在 CI 上甚至可能成功，於是測試結果取決於
//! 別人的服務今天有沒有掛。那比沒有測試更糟。
//!
//! 所以下面每一條都用 `expect(1)` 驗「mock 真的被呼叫了」，而不只是驗回傳值。

use anigamer::{AniGamer, ClientOptions};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// cookie 齊全的 jar（缺 cookie 不影響請求送出，但讓測試更貼近實際用法）。
fn client(api: &str, web: &str) -> AniGamer {
    AniGamer::new(ClientOptions::new("BAHARUNE=a.b.c; BAHAID=x; BAHANICK=y").base_urls(api, web))
}

#[tokio::test]
async fn 歷史紀錄會打到指定的_api_base() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/anime/v3/history.php"))
        .and(query_param("page", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": {
                "history": [{ "animeSn": 123, "videoSn": 456, "title": "測試動畫 [01]", "watchTime": "2026-01-01 00:00:00" }],
                "totalPage": 1,
            }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let page = client(&server.uri(), &server.uri())
        .history(1)
        .await
        .expect("應該抓得到");
    assert_eq!(page.total_page, 1);
    assert_eq!(page.entries.len(), 1);
    assert_eq!(page.entries[0].anime_sn, 123);
    // server drop 時驗 expect(1)——沒打到的話這裡會 panic
}

#[tokio::test]
async fn 封面會打到指定的_web_base() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/animeRef.php"))
        .and(query_param("sn", "999"))
        .respond_with(ResponseTemplate::new(200).set_body_string(
            r#"<html><head><meta property="og:image" content="https://p2.bahamut.com.tw/c.jpg"></head></html>"#,
        ))
        .expect(1)
        .mount(&server)
        .await;

    let cover = client(&server.uri(), &server.uri())
        .cover(999)
        .await
        .expect("應該抓得到");
    assert_eq!(cover.as_deref(), Some("https://p2.bahamut.com.tw/c.jpg"));
}

#[tokio::test]
async fn 兩個_base_是分開的_不會互相蓋掉() {
    // 實務上會分別指到兩台（或只換其中一台）。共用同一個欄位的話，
    // 只換 api 的測試會連帶把封面抓取也導走，而那不是呼叫端要求的。
    let api = MockServer::start().await;
    let web = MockServer::start().await;
    Mock::given(path("/anime/v3/history.php"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "data": { "history": [], "totalPage": 1 } })),
        )
        .expect(1)
        .mount(&api)
        .await;
    Mock::given(path("/animeRef.php"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html></html>"))
        .expect(1)
        .mount(&web)
        .await;

    let c = client(&api.uri(), &web.uri());
    c.history(1).await.expect("history");
    c.cover(1).await.expect("cover");
}

#[tokio::test]
async fn 尾端斜線會被去掉() {
    let server = MockServer::start().await;
    // 不去掉的話網址會變成 `…//anime/v3/history.php`，多數伺服器回 404 而不是報錯，
    // 於是呼叫端看到的是「抓不到資料」而不是「位址寫錯了」
    Mock::given(path("/anime/v3/history.php"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "data": { "history": [], "totalPage": 1 } })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let base = format!("{}/", server.uri());
    client(&base, &base)
        .history(1)
        .await
        .expect("帶尾端斜線也要打得到");
}
