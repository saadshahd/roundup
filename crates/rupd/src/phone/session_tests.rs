use super::*;

#[tokio::test]
async fn ph2_an_unsigned_request_gets_a_typed_body_never_an_empty_text_plain_401() {
    let dir = tempfile::tempdir().unwrap();
    let (phone, addr) = on(dir.path()).await;
    for path in ["/", "/join", "/anything"] {
        let reply = https(&phone, addr, &format!("GET {path} HTTP/1.1\r\n"))
            .await
            .unwrap();
        assert_eq!(reply.status, 401, "{path}");
        assert!(
            reply
                .head
                .to_lowercase()
                .contains("content-type: text/html"),
            "{path}: {}",
            reply.head
        );
        assert!(
            String::from_utf8_lossy(&reply.body).contains("Add a phone"),
            "{path}"
        );
    }
    let api = https(&phone, addr, "GET /api/list HTTP/1.1\r\n")
        .await
        .unwrap();
    assert_eq!(api.status, 401);
    assert!(
        api.head
            .to_lowercase()
            .contains("content-type: application/json")
    );
    assert!(String::from_utf8_lossy(&api.body).contains("Add a phone"));
    let cookie = signed_in(&phone, addr).await;
    let lost = https(
        &phone,
        addr,
        &format!("GET /nowhere HTTP/1.1\r\nCookie: {cookie}\r\n"),
    )
    .await
    .unwrap();
    assert_eq!(lost.status, 303, "a signed-in browser is sent to the page");
}

#[tokio::test]
async fn ph2_a_session_survives_the_serving_daemon_stopping_and_another_taking_the_port() {
    let dir = tempfile::tempdir().unwrap();
    let (first, addr) = on(dir.path()).await;
    let cookie = signed_in(&first, addr).await;
    drop(first);
    let (second, addr) = on(dir.path()).await;
    let ok = https(
        &second,
        addr,
        &format!("GET / HTTP/1.1\r\nCookie: {cookie}\r\n"),
    )
    .await
    .unwrap();
    assert_eq!(ok.status, 200, "the phone stays signed in");
    assert_eq!(second.access().phones().len(), 1);
    second.access().sign_out(second.access().phones()[0].id);
    drop(second);
    let (third, addr) = on(dir.path()).await;
    let gone = https(
        &third,
        addr,
        &format!("GET / HTTP/1.1\r\nCookie: {cookie}\r\n"),
    )
    .await
    .unwrap();
    assert_eq!(gone.status, 401, "a signed-out phone stays out");
}
