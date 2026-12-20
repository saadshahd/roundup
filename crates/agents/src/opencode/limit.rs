use serde_json::Value;

const BALANCE_RETRY_MS: i64 = 60 * 60 * 1000;
const GO_LIMIT: &str = "provider.go-limit";
const EMPTY_BALANCE: &str = "Your balance is empty";

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Spent {
    GoModels(i64),
    ThisModel(i64),
}

fn error_of(payload: &Value) -> Option<&Value> {
    [
        "/error",
        "/properties/error",
        "/output/error",
        "/data/error",
    ]
    .iter()
    .find_map(|path| payload.pointer(path))
    .filter(|error| error.is_object())
}

pub(crate) fn spent(payload: &Value, now_ms: i64) -> Option<Spent> {
    let error = error_of(payload)?;
    let kind = error
        .get("type")
        .or_else(|| error.pointer("/data/type"))
        .and_then(Value::as_str);
    if kind == Some(GO_LIMIT) {
        let retry = error
            .get("retryAfterMs")
            .or_else(|| error.pointer("/data/retryAfterMs"))
            .and_then(Value::as_i64)?;
        return Some(Spent::GoModels(now_ms.saturating_add(retry.max(0))));
    }
    error
        .to_string()
        .contains(EMPTY_BALANCE)
        .then(|| Spent::ThisModel(now_ms.saturating_add(BALANCE_RETRY_MS)))
}

pub(crate) fn marked(spent: &Spent, this_model: &str, listed: &[String]) -> (i64, Vec<String>) {
    let (until, models) = match spent {
        Spent::GoModels(until) => (
            *until,
            listed
                .iter()
                .filter(|id| id.starts_with(super::GO_PREFIX))
                .cloned()
                .collect(),
        ),
        Spent::ThisModel(until) => (*until, vec![this_model.to_owned()]),
    };
    let models = models
        .into_iter()
        .filter(|model| !super::is_free(model))
        .collect();
    (until, models)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn listed() -> Vec<String> {
        [
            "opencode-go/glm-5.3-flash",
            "opencode/big-pickle-free",
            "opencode-go/kimi",
        ]
        .map(String::from)
        .to_vec()
    }

    #[test]
    fn ar7_a_go_limit_failure_marks_the_go_models_until_retry_after() {
        let payload = json!({"type":"session.error","error":{"type":"provider.go-limit","retryAfterMs":5000}});
        let spent = spent(&payload, 1_000).unwrap();
        assert_eq!(spent, Spent::GoModels(6_000));
        let (until, models) = marked(&spent, "opencode-go/kimi", &listed());
        assert_eq!(until, 6_000);
        assert_eq!(models, ["opencode-go/glm-5.3-flash", "opencode-go/kimi"]);
    }

    #[test]
    fn ar7_an_empty_balance_failure_marks_that_model_exhausted() {
        let payload =
            json!({"error":{"name":"APIError","data":{"message":"Your balance is empty"}}});
        let spent = spent(&payload, 0).unwrap();
        let (_, models) = marked(&spent, "opencode/paid", &listed());
        assert_eq!(models, ["opencode/paid"]);
    }

    #[test]
    fn ar7_a_free_model_is_never_marked_by_a_go_limit() {
        let (_, models) = marked(&Spent::GoModels(1), "opencode/big-pickle-free", &listed());
        assert!(!models.iter().any(|model| model.ends_with("-free")));
        let (_, own) = marked(&Spent::ThisModel(1), "opencode/big-pickle-free", &listed());
        assert!(own.is_empty());
        assert_eq!(spent(&json!({"error":{"type":"other"}}), 0), None);
    }
}
