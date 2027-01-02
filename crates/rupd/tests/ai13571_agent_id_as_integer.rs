use crate::child_run;
use serde_json::{Value, json};

fn stop(id: Value) -> Value {
    json!({"id": id})
}

fn check(id: Value) -> Value {
    json!({"agent": id, "verdicts": [{"fact": 1, "kind": "held"}]})
}

async fn answer(run: &child_run::Run, method: &str, params: Value) -> String {
    match run.user.request(method, params).await {
        Ok(value) => format!("ok {value}"),
        Err(e) => format!("err {e}"),
    }
}

#[tokio::test]
async fn ai13571_an_agent_id_given_as_an_integer_is_the_same_agent() {
    let run = child_run::Run::start().await;
    let id: u64 = run.child.parse().unwrap();

    let number = answer(&run, "agent.checkReport", check(json!(id))).await;
    let digits = answer(&run, "agent.checkReport", check(json!(id.to_string()))).await;
    assert_eq!(number, digits);
    assert!(!number.contains("invalid params"), "{number}");

    assert!(
        answer(&run, "agent.stop", stop(json!(id)))
            .await
            .starts_with("ok"),
    );
    let number = answer(&run, "agent.stop", stop(json!(id))).await;
    let digits = answer(&run, "agent.stop", stop(json!(id.to_string()))).await;
    assert_eq!(number, digits);
    assert!(!number.contains("invalid params"), "{number}");

    let missing = id + 1000;
    for (method, build) in [
        ("agent.stop", stop as fn(Value) -> Value),
        ("agent.checkReport", check),
    ] {
        let a = answer(&run, method, build(json!(missing))).await;
        let b = answer(&run, method, build(json!(missing.to_string()))).await;
        assert_eq!(a, b, "{method}");
        assert!(!a.contains("invalid params"), "{method}: {a}");
    }
}

#[tokio::test]
async fn ai13571_an_agent_id_that_is_no_number_is_refused() {
    let run = child_run::Run::start().await;
    for bad in [
        json!("abc"),
        json!("-1"),
        json!("5.5"),
        json!(""),
        json!(" 38"),
        json!(1.5),
        json!(true),
        Value::Null,
    ] {
        for (method, build) in [
            ("agent.stop", stop as fn(Value) -> Value),
            ("agent.checkReport", check),
        ] {
            let refused = answer(&run, method, build(bad.clone())).await;
            assert!(refused.starts_with("err"), "{method} {bad}: {refused}");
            if !bad.is_string() {
                assert!(
                    refused.contains("invalid params"),
                    "{method} {bad}: {refused}"
                );
            }
        }
    }
    let id: u64 = run.child.parse().unwrap();
    assert!(
        answer(&run, "agent.stop", stop(json!(id)))
            .await
            .starts_with("ok"),
        "nothing was stopped by the refused calls"
    );
}
