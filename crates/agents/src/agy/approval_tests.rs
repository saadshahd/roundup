use super::tests::{Setup, read};
use super::*;
use crate::Role;
use crate::agy::launch::{Request, launch_with};
use crate::claude_code::Permission;
use contracts::agent::{Order, PermissionMode};
use serde_json::{Value, json};

fn settings_of(argv: &[String]) -> Value {
    let at = argv.iter().position(|arg| arg == "--settings").unwrap();
    serde_json::from_str(&argv[at + 1]).unwrap()
}

fn tool(server: &str, name: &str) -> Value {
    json!({"toolCall": {"name": "call_mcp_tool", "args": {"ServerName": server, "ToolName": name, "Arguments": {}}}})
}

#[test]
fn ay11_settings_carry_no_permissions_key() {
    let setup = Setup::new();
    for permission in [
        Permission::Bypass,
        Permission::Inherit,
        Permission::Selected(PermissionMode::Default),
        Permission::Selected(PermissionMode::Plan),
    ] {
        let request = Request {
            permission,
            ..setup.request()
        };
        let (argv, _) = launch_with(setup.var(), &request).unwrap();
        assert!(settings_of(&argv).get("permissions").is_none());
    }
}

const PAYLOADS: &str = include_str!("recorded/tool_hooks.json");

fn recorded(at: usize) -> Value {
    serde_json::from_str::<Vec<Value>>(PAYLOADS)
        .unwrap()
        .remove(at)
}

fn rules(pr: bool, issue: bool) -> Rules {
    Rules {
        mcp: true,
        authority: Authority { pr, issue },
        ..Rules::default()
    }
}

#[test]
fn ay16_the_pre_tool_use_hook_registers_on_every_tool_with_mcp_off() {
    let setup = Setup::new();
    for (role, mcp, tail) in [
        (Role::Agent, true, "agy-approve"),
        (Role::Door, true, "agy-approve --door"),
        (Role::Agent, false, "agy-approve --no-mcp"),
    ] {
        let request = Request {
            role,
            mcp,
            reports: true,
            ..setup.request()
        };
        launch_with(setup.var(), &request).unwrap();
        let hooks = read(&setup.dir().join(".agents/hooks.json"));
        let hook = &hooks["roundup"]["PreToolUse"][0];
        assert_eq!(hook["matcher"], "*");
        assert!(hook["command"].as_str().unwrap().ends_with(tail));
    }
}

#[test]
fn ay16_routine_reads_edits_and_local_checks_auto_approve() {
    for at in [4, 5, 8, 9, 18] {
        assert_eq!(
            decision(&rules(false, false), &recorded(at)),
            Settlement::Approve,
            "{at}"
        );
    }
    assert_eq!(
        decision(&rules(false, false), &recorded(6)),
        Settlement::Allow
    );
}

#[test]
fn ay16_an_order_authorized_outward_call_auto_approves() {
    assert_eq!(
        decision(&rules(false, true), &recorded(10)),
        Settlement::Approve
    );
    assert!(matches!(
        decision(&rules(true, false), &recorded(10)),
        Settlement::AskDoor(_)
    ));
    assert_eq!(
        decision(&rules(true, false), &recorded(11)),
        Settlement::Approve
    );
    let order = Order::Work {
        title: None,
        ask: "Fix it and hand a PR with auto-merge armed".into(),
        done: None,
        limits: vec!["File no Issue".into()],
    };
    assert_eq!(
        Authority::of_order(&order),
        Authority {
            pr: true,
            issue: false
        }
    );
}

#[test]
fn ay16_an_outward_call_outside_the_order_asks_the_door_and_never_the_user() {
    for at in [11, 16] {
        let settled = decision(&rules(false, false), &recorded(at));
        assert!(matches!(settled, Settlement::AskDoor(_)), "{at}");
    }
    let refused = deny("not in your Order");
    assert_eq!(
        refused,
        json!({"decision": "deny", "reason": "not in your Order"})
    );
}

#[test]
fn ay16_a_hard_user_only_action_answers_allow_whatever_the_order() {
    for at in [7, 12, 13, 14, 15, 17] {
        let settled = decision(&rules(true, true), &recorded(at));
        assert_eq!(settled, Settlement::Allow, "{at}");
        assert_eq!(settled.answer(), json!({"decision": "allow"}));
    }
}

#[test]
fn ay16_an_unparsable_payload_answers_allow() {
    assert_eq!(decision(&rules(true, true), &json!({})), Settlement::Allow);
    assert_eq!(
        decision(&rules(true, true), &tool("github", "x")),
        Settlement::Allow
    );
}

#[test]
fn ay16_mcp_off_never_approves_a_roundup_tool() {
    let off = Rules::default();
    assert_eq!(
        decision(&off, &tool("roundup_roundup", "terminal_screen")),
        Settlement::Allow
    );
    assert_eq!(
        decision(
            &rules(false, false),
            &tool("roundup_roundup", "terminal_screen")
        ),
        Settlement::Approve
    );
}

#[test]
fn ay11_a_door_never_auto_approves_terminal_write() {
    let door = Rules {
        door: true,
        ..rules(false, false)
    };
    assert_eq!(
        decision(&door, &tool("roundup_roundup", "terminal_write")),
        Settlement::Allow
    );
    let eager = json!({"toolCall": {"name": "mcp_roundup_roundup_terminal_write"}});
    assert_eq!(decision(&door, &eager), Settlement::Allow);
    assert_eq!(
        decision(&door, &tool("roundup_roundup", "terminal_screen")),
        Settlement::Approve
    );
}

#[test]
fn ay11_each_permission_makes_its_exact_argv_and_settings() {
    let setup = Setup::new();
    let cases = [
        (
            Permission::Bypass,
            vec!["--dangerously-skip-permissions"],
            false,
        ),
        (
            Permission::Selected(PermissionMode::Auto),
            vec!["--mode", "auto"],
            false,
        ),
        (
            Permission::Selected(PermissionMode::AcceptEdits),
            vec!["--mode", "accept-edits"],
            false,
        ),
        (
            Permission::Selected(PermissionMode::Plan),
            vec!["--mode", "plan"],
            false,
        ),
        (Permission::Selected(PermissionMode::Default), vec![], true),
        (Permission::Inherit, vec![], false),
    ];
    for (permission, flags, agent_mode) in cases {
        let request = Request {
            permission,
            ..setup.request()
        };
        let (argv, _) = launch_with(setup.var(), &request).unwrap();
        let settings = settings_of(&argv);
        let mut expected = json!({"trustedWorkspaces": settings["trustedWorkspaces"]});
        if agent_mode {
            expected["agentMode"] = json!("");
        }
        assert_eq!(settings, expected, "{permission:?}");
        assert_eq!(argv[5..], flags, "{permission:?}");
    }
}

#[test]
fn hu217_agy_preapproves_the_tool() {
    assert_eq!(
        decision(
            &rules(false, false),
            &tool("roundup_roundup", "extension_run")
        ),
        Settlement::Approve
    );
}
