use crate::rail;
use rpc::OpenError;
use std::path::Path;

pub(crate) fn brought_agents(dir: &Path, rail: &mut rail::Rail) -> Result<Vec<String>, OpenError> {
    let file = dir
        .parent()
        .and_then(Path::parent)
        .map(|root| root.join("fork.json"));
    let Some(file) = file else {
        return Ok(Vec::new());
    };
    let mut json: serde_json::Value = std::fs::read_to_string(&file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    let mut brought: Vec<String> = json
        .get("brought")
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default();
    let marker = dir.join("brought.done");
    if !marker.exists() {
        for node in rail.tree()? {
            if !brought.contains(&node.base.id) {
                brought.push(node.base.id);
            }
        }
        json.as_object_mut()
            .map(|map| map.insert("brought".into(), serde_json::json!(brought)));
        let written = serde_json::to_string_pretty(&json)
            .map_err(std::io::Error::other)
            .and_then(|text| std::fs::write(&file, text))
            .and_then(|()| std::fs::write(&marker, ""));
        if let Err(error) = written {
            log::warn!("agents: could not record the brought Agents: {error}");
        }
    }
    Ok(brought)
}
