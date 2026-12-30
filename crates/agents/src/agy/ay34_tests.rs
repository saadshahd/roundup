use super::tests::{Setup, read};
use crate::agy::launch::launch_with;
use serde_json::json;

#[test]
fn ay34_the_roundup_plugin_is_registered_beside_the_users_servers() {
    let setup = Setup::new();
    let (argv, _) = launch_with(setup.var(), &setup.request()).unwrap();
    let dir = setup.dir();
    let config = read(&dir.join(".agents/plugins/roundup/mcp_config.json"));
    assert_eq!(config["mcpServers"]["roundup"]["args"], json!(["mcp", "7"]));
    let entries = read(&dir.join(".agents/plugins.json"))["entries"].clone();
    assert_eq!(entries[0], json!({"path": ".agents/plugins"}));
    assert!(
        argv.windows(2)
            .any(|pair| pair[0] == "--add-dir" && pair[1] == dir.to_string_lossy())
    );
}
