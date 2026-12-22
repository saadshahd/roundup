use rpc::code;

use crate::steer::{BOUND, idle, paste, read, signal, steer, typed, until_typed};

#[tokio::test]
async fn n11547a_a_late_receipt_after_the_guarded_enter_accepts_the_steer() {
    let (f, id) = idle(BOUND).await;
    let call = steer(&f, &id, "hello");
    let held = paste("hello");
    assert_eq!(until_typed(&f, held.len() + 1).await, format!("{held}\r"));
    signal(&f, &id, "UserPromptSubmit").await;
    call.await.unwrap().unwrap();
    tokio::time::sleep(BOUND).await;
    let typed = read(&typed(&f));
    assert_eq!(typed, format!("{held}\r"));
    assert_eq!(typed.matches("hello").count(), 1);
    assert_eq!(typed.matches('\r').count(), 2);
}

#[tokio::test]
async fn n11547b_a_steer_without_a_receipt_fails_once_with_no_third_write() {
    let (f, id) = idle(BOUND).await;
    let call = steer(&f, &id, "hello");
    let err = call.await.unwrap().unwrap_err();
    assert_eq!(err.code, code::NOT_ACCEPTED);
    tokio::time::sleep(BOUND).await;
    assert_eq!(read(&typed(&f)), format!("{}\r", paste("hello")));
}

#[tokio::test]
async fn n11547b_no_enter_after_the_kind_leaves_idle() {
    let (f, id) = idle(BOUND).await;
    let call = steer(&f, &id, "hello");
    until_typed(&f, paste("hello").len()).await;
    signal(&f, &id, "PreToolUse").await;
    call.await.unwrap().unwrap_err();
    assert_eq!(read(&typed(&f)), paste("hello"));
}
