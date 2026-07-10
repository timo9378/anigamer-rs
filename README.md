# anigamer

Unofficial **Rust** SDK for [ani.gamer.com.tw](https://ani.gamer.com.tw) (Bahamut animation) — watch history, cover URLs, cookie auto-rotation. A port of the [TypeScript SDK](https://github.com/timo9378/anigamer) with matching behaviour (test suites ported 1:1).

## Features

- **Watch history** — paginated fetch + de-dup (`animeSn:videoSn`, most-recent wins)
- **Cover URLs** — scrapes `animeRef.php` `og:image` (Bahamut has no cover API; the path is a randomized hash)
- **Cookie auto-rotation** — merges `Set-Cookie` (incl. PHP `deleted; Max-Age=0` deletion semantics) and fires a callback so you can persist the fresh jar to disk
- **JWT expiry** — decodes `BAHARUNE` payload (no signature verification — Bahamut signs with their key) to warn before requests start failing
- **Dead-session detection** — Bahamut answers auth failures with `{"error":{"status":"NO_LOGIN"}}` **and HTTP 200**; this surfaces them as [`BahamutApiError`] (`.is_auth_error()`), so a dead session isn't mistaken for "0 entries"

## Usage

```rust
use anigamer::{AniGamer, ClientOptions};
use std::sync::Arc;

# async fn run() -> anigamer::Result<()> {
let client = AniGamer::new(
    ClientOptions::new("BAHAID=…; BAHARUNE=…; …")
        // persist rotated cookies so the next process starts fresh
        .on_cookies_rotated(Arc::new(|jar| {
            let json = serde_json::to_string_pretty(jar).unwrap();
            let _ = std::fs::write(".bahamut-cookie.json", json);
        })),
);

let (ok, missing) = client.validate();
if !ok { eprintln!("missing cookies: {missing:?}"); }

if let Some(s) = client.jwt_status() {
    println!("BAHARUNE expires in {}d", s.seconds_until_expiry / 86_400);
}

for entry in client.history_all(None).await? {
    println!("{} ep{:?}", entry.title, entry.episode);
}
# Ok(()) }
```

## Notes

- `CookieJar` is an ordered map (`IndexMap`) so `parse → serialize` round-trips.
- Cookies are managed manually (not reqwest's cookie store) to support the rotation callback + disk persistence.
- Async runtime-agnostic except `history_all`'s inter-page delay uses `tokio::time` (feature `time`).

## License

MIT
