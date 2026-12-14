//! AY11: roundup's MCP tools are pre-approved and the permission mode is passed.

use super::tests::{Setup, read};
use super::*;
use crate::Role;
use crate::agy::launch::{Request, launch_with};
use crate::claude_code::Permission;
use contracts::agent::PermissionMode;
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

#[test]
fn ay11_mcp_on_registers_the_pre_tool_use_hook_and_off_registers_none() {
    let setup = Setup::new();
    launch_with(setup.var(), &setup.request()).unwrap();
    let hooks = read(&setup.dir().join(".agents/hooks.json"));
    let hook = &hooks["roundup"]["PreToolUse"][0];
    assert_eq!(hook["matcher"], "^(call_mcp_tool|mcp_roundup_roundup_.*)$");
    assert_eq!(
        hook["command"],
        format!("{} agy-approve", setup.rup.display())
    );
    launch_with(
        setup.var(),
        &Request {
            role: Role::Door,
            ..setup.request()
        },
    )
    .unwrap();
    let hooks = read(&setup.dir().join(".agents/hooks.json"));
    assert!(
        hooks["roundup"]["PreToolUse"][0]["command"]
            .as_str()
            .unwrap()
            .ends_with("agy-approve --door")
    );
    launch_with(
        setup.var(),
        &Request {
            mcp: false,
            ..setup.request()
        },
    )
    .unwrap();
    let hooks = read(&setup.dir().join(".agents/hooks.json"));
    assert!(hooks["roundup"]["PreToolUse"][0].get("command").is_none());
}

#[test]
fn ay11_the_hook_auto_approves_roundup_tools_and_allows_the_rest() {
    let approve = json!({"decision": "auto_approve"});
    let allow = json!({"decision": "allow"});
    assert_eq!(
        decision(false, &tool("roundup_roundup", "terminal_screen")),
        approve
    );
    assert_eq!(
        decision(false, &tool("roundup_roundup", "terminal_write")),
        approve
    );
    assert_eq!(decision(false, &tool("github", "terminal_screen")), allow);
    let eager = json!({"toolCall": {"name": "mcp_roundup_roundup_todo_add", "args": {}}});
    assert_eq!(decision(false, &eager), approve);
    let other = json!({"toolCall": {"name": "mcp_github_search", "args": {}}});
    assert_eq!(decision(false, &other), allow);
    assert_eq!(decision(false, &json!({})), allow);
}

#[test]
fn ay11_a_door_never_auto_approves_terminal_write() {
    let allow = json!({"decision": "allow"});
    assert_eq!(
        decision(true, &tool("roundup_roundup", "terminal_write")),
        allow
    );
    let eager = json!({"toolCall": {"name": "mcp_roundup_roundup_terminal_write"}});
    assert_eq!(decision(true, &eager), allow);
    assert_eq!(
        decision(true, &tool("roundup_roundup", "terminal_screen")),
        json!({"decision": "auto_approve"})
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
