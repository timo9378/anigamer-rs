//! 移植自 anigamer TS `tests/cookies.test.ts`（行為對齊）。
use anigamer::cookies::{merge_set_cookies, validate_bahamut_cookies};
use anigamer::{parse_cookie_string, serialize_cookies, CookieJar};

fn jar(pairs: &[(&str, &str)]) -> CookieJar {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}
// 固定 now：expires 判斷用（2021-01-01 之後，讓 1970 算過去、2026 算未來）
const NOW: i64 = 1_700_000_000_000;

#[test]
fn parse_typical() {
    assert_eq!(
        parse_cookie_string(Some("BAHAID=42; BAHANICK=foo; BAHALV=15")),
        jar(&[("BAHAID", "42"), ("BAHANICK", "foo"), ("BAHALV", "15")])
    );
}

#[test]
fn parse_values_with_equals() {
    let j = parse_cookie_string(Some("BAHARUNE=eyJ.foo=.bar==; BAHAID=1"));
    assert_eq!(
        j.get("BAHARUNE").map(String::as_str),
        Some("eyJ.foo=.bar==")
    );
    assert_eq!(j.get("BAHAID").map(String::as_str), Some("1"));
}

#[test]
fn parse_empty_inputs() {
    assert!(parse_cookie_string(None).is_empty());
    assert!(parse_cookie_string(Some("")).is_empty());
}

#[test]
fn parse_skips_malformed() {
    assert_eq!(
        parse_cookie_string(Some("BAHAID=1; ; foo; BAHALV=5")),
        jar(&[("BAHAID", "1"), ("BAHALV", "5")])
    );
}

#[test]
fn serialize_round_trip() {
    let original = "BAHAID=42; BAHANICK=foo";
    assert_eq!(
        serialize_cookies(&parse_cookie_string(Some(original))),
        original
    );
}

#[test]
fn merge_extracts_drops_attrs() {
    let mut j = jar(&[("BAHAID", "old")]);
    let changed = merge_set_cookies(
        &mut j,
        &[
            "BAHAID=new; Path=/; Domain=.gamer.com.tw; HttpOnly".into(),
            "BAHALV=10; Expires=Wed, 21 Oct 2026 07:28:00 GMT".into(),
        ],
        NOW,
    );
    assert!(changed);
    assert_eq!(j, jar(&[("BAHAID", "new"), ("BAHALV", "10")]));
}

#[test]
fn merge_no_change() {
    let mut j = jar(&[("BAHAID", "42")]);
    assert!(!merge_set_cookies(
        &mut j,
        &["BAHAID=42; Path=/".into()],
        NOW
    ));
}

#[test]
fn merge_noop_empty() {
    let mut j = jar(&[("BAHAID", "1")]);
    assert!(!merge_set_cookies(&mut j, &[], NOW));
    assert_eq!(j, jar(&[("BAHAID", "1")]));
}

#[test]
fn delete_max_age_zero() {
    let mut j = jar(&[("BAHARUNE", "jwt-value")]);
    let changed = merge_set_cookies(
        &mut j,
        &["BAHARUNE=anything; Max-Age=0; Path=/".into()],
        NOW,
    );
    assert!(changed);
    assert!(!j.contains_key("BAHARUNE"));
}

#[test]
fn delete_max_age_negative() {
    let mut j = jar(&[("BAHAID", "42")]);
    merge_set_cookies(&mut j, &["BAHAID=x; Max-Age=-1".into()], NOW);
    assert!(!j.contains_key("BAHAID"));
}

#[test]
fn delete_expires_past() {
    let mut j = jar(&[("BAHAID", "42")]);
    let changed = merge_set_cookies(
        &mut j,
        &["BAHAID=anything; expires=Thu, 01 Jan 1970 00:00:01 GMT; Path=/".into()],
        NOW,
    );
    assert!(changed);
    assert!(!j.contains_key("BAHAID"));
}

#[test]
fn delete_php_sentinel_batch() {
    let mut j = jar(&[
        ("BAHAID", "timo9378"),
        ("BAHAHASHID", "c320c9af"),
        ("BAHARUNE", "eyJ0eXAi"),
    ]);
    let changed = merge_set_cookies(
        &mut j,
        &[
            "BAHAID=deleted; expires=Thu, 01-Jan-1970 00:00:01 GMT; Max-Age=0; path=/".into(),
            "BAHAHASHID=deleted; expires=Thu, 01-Jan-1970 00:00:01 GMT; Max-Age=0; path=/".into(),
            "BAHARUNE=deleted; expires=Thu, 01-Jan-1970 00:00:01 GMT; Max-Age=0; path=/".into(),
        ],
        NOW,
    );
    assert!(changed);
    assert!(
        !j.contains_key("BAHAID") && !j.contains_key("BAHAHASHID") && !j.contains_key("BAHARUNE")
    );
}

#[test]
fn deleted_literal_without_expiry_kept() {
    let mut j = CookieJar::new();
    merge_set_cookies(&mut j, &["SOMETHING=deleted; Path=/".into()], NOW);
    assert_eq!(j.get("SOMETHING").map(String::as_str), Some("deleted"));
}

#[test]
fn expires_future_kept() {
    let mut j = jar(&[("BAHAID", "old")]);
    merge_set_cookies(
        &mut j,
        &["BAHAID=new; expires=Wed, 21 Oct 2099 07:28:00 GMT; Path=/".into()],
        NOW,
    );
    assert_eq!(j.get("BAHAID").map(String::as_str), Some("new"));
}

#[test]
fn delete_absent_no_change() {
    let mut j = jar(&[("BAHAID", "1")]);
    let changed = merge_set_cookies(&mut j, &["NONEXISTENT=deleted; Max-Age=0".into()], NOW);
    assert!(!changed);
    assert_eq!(j.get("BAHAID").map(String::as_str), Some("1"));
}

#[test]
fn mixed_update_delete() {
    let mut j = jar(&[("BAHAID", "old"), ("BAHARUNE", "stale-jwt")]);
    let changed = merge_set_cookies(
        &mut j,
        &[
            "BAHAID=new; Path=/".into(),
            "BAHARUNE=deleted; expires=Thu, 01 Jan 1970 00:00:01 GMT; Max-Age=0; path=/".into(),
            "BAHALV=42; Path=/".into(),
        ],
        NOW,
    );
    assert!(changed);
    assert_eq!(j.get("BAHAID").map(String::as_str), Some("new"));
    assert!(!j.contains_key("BAHARUNE"));
    assert_eq!(j.get("BAHALV").map(String::as_str), Some("42"));
}

#[test]
fn validate_missing() {
    let (ok, missing) = validate_bahamut_cookies(&jar(&[("BAHAID", "1"), ("BAHARUNE", "jwt")]));
    assert!(!ok);
    assert!(missing.contains(&"BAHAHASHID".to_string()));
    assert!(!missing.contains(&"BAHAID".to_string()));
}

#[test]
fn validate_all_present() {
    let (ok, missing) = validate_bahamut_cookies(&jar(&[
        ("BAHAID", "1"),
        ("BAHAHASHID", "h"),
        ("BAHANICK", "n"),
        ("BAHALV", "5"),
        ("BAHAFLT", "f"),
        ("BAHAENUR", "e"),
        ("BAHARUNE", "r"),
    ]));
    assert!(ok);
    assert!(missing.is_empty());
}
