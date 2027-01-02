use serde::Deserialize;

pub(crate) fn deserialize<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<String, D::Error> {
    let sent = serde_json::Value::deserialize(deserializer)?;
    match sent {
        serde_json::Value::Number(n) if n.is_u64() => Ok(n.to_string()),
        serde_json::Value::String(s) => Ok(s),
        other => Err(serde::de::Error::custom(format!(
            "an Agent id must be a number or a string: 85, not {other}"
        ))),
    }
}

pub(crate) fn schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "description": "The Agent's id: an integer, or a string.",
        "anyOf": [
            {"type": "integer", "minimum": 0},
            {"type": "string"}
        ]
    })
}
