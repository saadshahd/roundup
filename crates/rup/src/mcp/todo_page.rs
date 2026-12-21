use rpc::RpcError;
use serde_json::Value;

pub(crate) const LIST_LIMIT: u32 = 50;

pub(crate) fn request_params(method: &str, params: &Value) -> Result<Value, RpcError> {
    if method == "agent.wake" && !params["ids"].is_array() {
        return Err(RpcError::new(
            rpc::code::INVALID_PARAMS,
            "agent_wake needs `ids`, a list of Agent ids, for example {\"ids\":[\"388\"]}; `to` is not an argument",
        ));
    }
    if method != "todo.list" {
        return Ok(params.clone());
    }
    let mut sent = params.clone();
    if let Some(object) = sent.as_object_mut()
        && let Some(limit) = object.remove("limit")
        && !limit
            .as_u64()
            .is_some_and(|limit| (1..=500).contains(&limit))
    {
        return Err(RpcError::new(
            rpc::code::INVALID_PARAMS,
            "limit is 1 to 500",
        ));
    }
    Ok(sent)
}

pub(super) fn page(params: &Value, rows: Value) -> Value {
    let rows = match rows {
        Value::Array(rows) => rows,
        other => return other,
    };
    let limit = params["limit"]
        .as_u64()
        .map_or(LIST_LIMIT as usize, |l| l as usize);
    let total = rows.len();
    let truncated = total > limit;
    let mut page = serde_json::Map::new();
    page.insert(
        "todos".into(),
        rows.into_iter().take(limit).collect::<Vec<_>>().into(),
    );
    page.insert("total".into(), total.into());
    page.insert("truncated".into(), truncated.into());
    if truncated {
        page.insert(
            "note".into(),
            format!(
                "{total} Todos match and {limit} are shown; narrow with `owner`, `done` or `limit` (up to 500) instead of calling again"
            )
            .into(),
        );
    }
    Value::Object(page)
}
