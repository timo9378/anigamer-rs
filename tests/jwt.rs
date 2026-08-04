//! 移植自 anigamer TS `tests/jwt.test.ts`。
use anigamer::{check_jwt_expiry_default, decode_jwt_payload, now_ms_pub};
use base64::Engine;
use serde_json::json;

fn make_jwt(payload: serde_json::Value) -> String {
    let b64 = |v: &[u8]| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(v);
    let header = b64(br#"{"alg":"HS256","typ":"JWT"}"#);
    let body = b64(serde_json::to_string(&payload).unwrap().as_bytes());
    format!("{header}.{body}.fake-signature")
}

#[test]
fn decode_valid() {
    let jwt = make_jwt(json!({"sub":"42","exp":1781125200}));
    assert_eq!(
        decode_jwt_payload(&jwt),
        Some(json!({"sub":"42","exp":1781125200}))
    );
}

#[test]
fn decode_garbage() {
    assert!(decode_jwt_payload("not-a-jwt").is_none());
    assert!(decode_jwt_payload("only.two").is_none());
    assert!(decode_jwt_payload("a.b.c.d").is_none());
    assert!(decode_jwt_payload("a.!@#.c").is_none());
}

#[test]
fn expired() {
    let jwt = make_jwt(json!({"exp": now_ms_pub()/1000 - 100}));
    let s = check_jwt_expiry_default(&jwt).unwrap();
    assert!(s.is_expired);
    assert!(!s.is_expiring_soon);
}

#[test]
fn expiring_soon() {
    let jwt = make_jwt(json!({"exp": now_ms_pub()/1000 + 3600}));
    let s = check_jwt_expiry_default(&jwt).unwrap();
    assert!(!s.is_expired);
    assert!(s.is_expiring_soon);
}

#[test]
fn healthy() {
    let jwt = make_jwt(json!({"exp": now_ms_pub()/1000 + 86_400 * 14}));
    let s = check_jwt_expiry_default(&jwt).unwrap();
    assert!(!s.is_expired && !s.is_expiring_soon);
}

#[test]
fn no_exp() {
    let jwt = make_jwt(json!({"sub":"no-exp"}));
    assert!(check_jwt_expiry_default(&jwt).is_none());
}
