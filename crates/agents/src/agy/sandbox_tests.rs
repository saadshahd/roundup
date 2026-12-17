use super::tests::Setup;
use crate::agy::launch::launch_with;

#[test]
fn ay18_the_agy_rules_name_the_rup_cli_when_the_mcp_config_does_not_load() {
    let setup = Setup::new();
    let mut request = setup.request();
    request.mcp = true;
    launch_with(setup.var(), &request).unwrap();
    let rules = std::fs::read_to_string(setup.dir().join(".agents/rules/roundup.md")).unwrap();
    assert!(rules.contains("If no `roundup` tools are listed"));
    assert!(rules.contains("`rup agent context`") && rules.contains("`rup message list`"));
}
