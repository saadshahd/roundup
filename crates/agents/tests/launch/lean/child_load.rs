use super::*;

#[test]
fn cc7_no_agent_argv_holds_tools_or_strict_mcp_config() {
    for (row, role, pair) in lean_children() {
        let s = setup();
        let argv = s.prepare_lean("7", role, &pair, None).unwrap();
        assert!(!has(&argv, "--strict-mcp-config"), "{row:?}");
        assert_eq!(
            Setup::after(&argv, "--tools").is_some(),
            row == Role::Scout,
            "{row:?}"
        );
    }
}

#[test]
fn cc7_a_scout_keeps_its_read_only_tools() {
    let s = setup();
    let pair = lean_children()
        .into_iter()
        .find(|(row, ..)| *row == Role::Scout)
        .unwrap();
    let argv = s.prepare_lean("7", pair.1, &pair.2, None).unwrap();
    assert_eq!(
        Setup::after(&argv, "--tools"),
        Some(agents::claude_code::SCOUT_TOOLS)
    );
}

#[test]
fn cc7_roundup_adds_its_mcp_server_beside_the_users() {
    for (row, role, pair) in lean_children() {
        let s = setup();
        let argv = s.prepare_lean("7", role, &pair, None).unwrap();
        assert!(has(&argv, "--mcp-config"), "{row:?}");
        assert!(!has(&argv, "--strict-mcp-config"), "{row:?}");
    }
}

#[tokio::test]
async fn cc3_a_user_started_agent_keeps_lc6() {
    let s = setup();
    let argv = s
        .prepare_lean("7", Role::Agent, &LaunchFacts::default(), None)
        .unwrap();
    assert!(!has(&argv, "--strict-mcp-config") && !has(&argv, "--tools"));
    let command = s
        .launcher()
        .command_on(&agents::claude_code::Request {
            folders: folders(&s.dir),
            id: "8",
            attempt: "1",
            cwd: &s.cwd,
            resume: None,
            role: Role::Agent,
            facts: &LaunchFacts::default(),
        })
        .unwrap();
    assert!(ttl(&command).is_none());
}

fn ttl(command: &std::process::Command) -> Option<String> {
    command
        .get_envs()
        .find(|(key, _)| *key == "CLAUDE_CODE_SUBAGENT_PROMPT_CACHE_TTL")
        .and_then(|(_, value)| Some(value?.to_string_lossy().into_owned()))
}

#[test]
fn cc3_the_child_cache_ttl_is_set_only_on_a_child() {
    for (row, role, pair) in lean_children() {
        let s = setup();
        let command = s
            .launcher()
            .command_on(&agents::claude_code::Request {
                folders: folders(&s.dir),
                id: "7",
                attempt: "1",
                cwd: &s.cwd,
                resume: None,
                role,
                facts: &pair,
            })
            .unwrap();
        let expected = (row != Role::Door).then(|| "5m".to_owned());
        assert_eq!(ttl(&command), expected, "{row:?}");
        let argv: Vec<_> = command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let settings = read(Path::new(Setup::after(&argv, "--settings").unwrap()));
        assert!(
            settings["env"]
                .get("CLAUDE_CODE_SUBAGENT_PROMPT_CACHE_TTL")
                .is_none()
        );
    }
}
