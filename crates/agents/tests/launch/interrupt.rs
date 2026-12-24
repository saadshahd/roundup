use super::*;

#[test]
fn qc6_the_interrupt_hook_is_registered_only_for_a_claude_code_that_knows_it() {
    use std::os::unix::fs::PermissionsExt;
    let s = setup();
    let hooks = |version: &str| {
        let bin = s.root.path().join("claude-versioned");
        std::fs::write(&bin, format!("#!/bin/sh\necho '{version} (Claude Code)'\n")).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let launcher = Launcher::new(
            bin.to_str().unwrap(),
            s.claude_json.clone(),
            s.rup.clone(),
            None,
        );
        let argv = launcher
            .prepare_on(&agents::claude_code::Request {
                folders: folders(&s.dir),
                id: "7",
                attempt: "1",
                cwd: &s.cwd,
                resume: None,
                role: Role::Agent,
                facts: &agents::claude_code::LaunchFacts::default(),
            })
            .unwrap();
        read(Path::new(&argv[2]))["hooks"].clone()
    };
    assert!(hooks("2.1.335").get("Interrupt").is_some());
    assert!(hooks("2.1.296").get("Interrupt").is_none());
}
