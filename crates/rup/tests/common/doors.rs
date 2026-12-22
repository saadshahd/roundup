use crate::daemon::{self, rail_tree};

use serde_json::Value;

pub async fn child_of(client: &rpc::Client, parent: &str) -> String {
    rail_tree(client)
        .await
        .into_iter()
        .find(|node| node.base.parent.as_deref() == Some(parent))
        .unwrap()
        .base
        .id
}

pub fn user_texts(entry: &Value) -> Vec<String> {
    entry["body"]["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|message| message["role"] == "user")
        .map(|message| match message["content"].as_array() {
            Some(blocks) => blocks
                .iter()
                .filter_map(|block| block["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            None => message["content"].as_str().unwrap_or_default().to_owned(),
        })
        .collect()
}

pub fn conversation_entries(project: &daemon::Project) -> Vec<Value> {
    let mut entries = Vec::new();
    let projects = project.dir.path().join("claude-config/projects");
    if !projects.try_exists().expect("read transcript directory") {
        return entries;
    }
    for folder in std::fs::read_dir(projects).unwrap().flatten() {
        if !folder.path().is_dir() {
            continue;
        }
        for file in std::fs::read_dir(folder.path()).unwrap().flatten() {
            if file.path().extension().is_some_and(|ext| ext == "jsonl") {
                for line in std::fs::read_to_string(file.path()).unwrap().lines() {
                    if let Ok(entry) = serde_json::from_str::<Value>(line) {
                        entries.push(entry);
                    }
                }
            }
        }
    }
    entries
}
