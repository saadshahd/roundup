use std::path::PathBuf;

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

fn cmd(cwd: &str, command: &str) -> Value {
    json!({"cwd": cwd, "toolCall": {"name": "run_command", "args": {"CommandLine": command}}})
}

fn rules_with_dirs(pr: bool, issue: bool, dirs: &[&str]) -> Rules {
    Rules {
        dirs: dirs.iter().map(PathBuf::from).collect(),
        ..rules(pr, issue)
    }
}

#[test]
fn ay16_git_global_flags_approve_within_roots_and_keep_hard_checks() {
    let cwd = "/tmp/roundup-agy/repo";
    let wt = "/tmp/roundup-agy/wt";
    let r = rules_with_dirs(false, false, &[wt]);
    let r_pr = rules_with_dirs(true, false, &[wt]);

    for command in [
        "git -C /tmp/roundup-agy/repo status",
        "git -C /tmp/roundup-agy/wt branch --show-current",
        "git -C /tmp/roundup-agy/wt remote -v",
        "git -C /tmp/roundup-agy/wt worktree list",
        "git -C /tmp/roundup-agy/wt config --get user.name",
        "git -C/tmp/roundup-agy/wt log -n 5 --oneline",
        "git --no-pager -C /tmp/roundup-agy/repo -c color.ui=never diff",
        "git -c core.quotepath=false -C /tmp/roundup-agy/wt status",
        "git --no-optional-locks -C /tmp/roundup-agy/repo -C sub status",
    ] {
        assert_eq!(
            decision(&r, &cmd(cwd, command)),
            Settlement::Approve,
            "{command}"
        );
    }
    assert_eq!(
        decision(
            &r_pr,
            &cmd(cwd, "git -C /tmp/roundup-agy/wt push -u origin HEAD")
        ),
        Settlement::Approve
    );
    assert!(matches!(
        decision(
            &r,
            &cmd(cwd, "git -C /tmp/roundup-agy/wt push -u origin HEAD")
        ),
        Settlement::AskDoor(_)
    ));

    for outward in [
        "git -C /etc status",
        "git -C /tmp/roundup-agy/repo/../outside status",
        "git -C status",
        "git -C /tmp/roundup-agy/repo -c core.pager=sh log",
        "git -C /tmp/roundup-agy/repo -c core.fsmonitor=sh status",
        "git -C /tmp/roundup-agy/repo -c alias.status=!sh status",
        "git -C /tmp/outside push -u origin HEAD",
    ] {
        assert!(
            matches!(decision(&r_pr, &cmd(cwd, outward)), Settlement::AskDoor(_)),
            "{outward}"
        );
    }

    for hard in [
        "git -C /tmp/roundup-agy/repo push --force origin feat",
        "git -C /tmp/roundup-agy/repo push origin HEAD:main",
        "git -C /etc push --force origin feat",
        "git -C /etc push origin HEAD:main",
        "git -C /tmp/roundup-agy/wt branch -D main",
        "git -C /tmp/roundup-agy/wt -c core.sshCommand=sh fetch",
        "git -C /tmp/roundup-agy/wt -c core.pager=sh push --force origin feat",
    ] {
        assert_eq!(
            decision(&r_pr, &cmd(cwd, hard)),
            Settlement::Allow,
            "{hard}"
        );
    }
}

#[test]
fn ay16_cd_tracks_effective_cwd_within_allowed_roots() {
    let cwd = "/tmp/roundup-agy/repo";
    let wt = "/tmp/roundup-agy/wt";
    let r = rules_with_dirs(true, true, &[wt]);

    for command in [
        "cd /tmp/roundup-agy/wt && git status",
        "cd /tmp/roundup-agy/wt && cargo test -p agents",
        "cd crates/agents && cd /tmp/roundup-agy/repo && ls",
        "cd /tmp/roundup-agy/wt; git -C sub status",
        "cd /tmp/roundup-agy/repo/sub && git status",
    ] {
        assert_eq!(
            decision(&r, &cmd(cwd, command)),
            Settlement::Approve,
            "{command}"
        );
    }

    for outward in [
        "cd /etc && ls",
        "cd .. && ls",
        "cd && ls",
        "cd - && ls",
        "cd ~/repos && ls",
        "cd /tmp/roundup-agy/repo && cd /tmp/elsewhere && git status",
        "cd /tmp/roundup-agy/repo/a /tmp/roundup-agy/repo/b && ls",
    ] {
        assert!(
            matches!(decision(&r, &cmd(cwd, outward)), Settlement::AskDoor(_)),
            "{outward}"
        );
    }

    for hard in [
        "cd /tmp/elsewhere && rm -rf foo",
        "cd /tmp/roundup-agy/wt && rm -rf /tmp/elsewhere",
        "cd /tmp/roundup-agy/wt && git push --force origin feat",
        "cd /tmp/roundup-agy/wt && gh pr merge 1 --admin",
    ] {
        assert_eq!(decision(&r, &cmd(cwd, hard)), Settlement::Allow, "{hard}");
    }
}

#[test]
fn ay16_safe_redirects_approve_and_file_redirects_ask_the_door() {
    let cwd = "/tmp/roundup-agy/repo";
    let r = rules(true, true);

    for command in [
        "ls -la 2>/dev/null",
        "cat file.txt 2>&1",
        "cargo test -p agents 2>&1 | head -n 50",
        "git log -n 5 >/dev/null 2>&1",
        "echo ok > /dev/null",
        "echo ok &>/dev/null",
        "echo ok 1>/dev/null 2>&1",
        "rg \"foo => bar\" src/",
        "echo \"a > b\"",
    ] {
        assert_eq!(
            decision(&r, &cmd(cwd, command)),
            Settlement::Approve,
            "{command}"
        );
    }

    for outward in [
        "echo x > shell.txt",
        "echo x 2>/dev/null > shell.txt",
        "echo x 2>/dev/null >> /tmp/out",
        "echo x 2>/dev/null2",
        "echo x 2>&1>file",
        "echo x >&3",
        "echo foo2>&1",
        "git log -n 5 > /etc/hosts",
        "echo \"$(id)\"",
        "echo \"`id`\"",
    ] {
        assert!(
            matches!(decision(&r, &cmd(cwd, outward)), Settlement::AskDoor(_)),
            "{outward}"
        );
    }

    assert_eq!(
        decision(
            &r,
            &cmd(cwd, "git push --force origin feat > /dev/null 2>&1")
        ),
        Settlement::Allow
    );
    assert_eq!(
        decision(&r, &cmd(cwd, "git push --force origin feat > /etc/hosts")),
        Settlement::Allow
    );
}

#[test]
fn ay16_just_safe_flags_and_paths_approve_without_weakening_guards() {
    let cwd = "/tmp/roundup-agy/repo";
    let wt = "/tmp/roundup-agy/wt";
    let r = rules_with_dirs(false, false, &[wt]);

    for command in [
        "just --list",
        "just -l",
        "just --show ready",
        "just -f /tmp/roundup-agy/wt/justfile --list",
        "just --justfile /tmp/roundup-agy/wt/justfile --show ready",
        "just --justfile=/tmp/roundup-agy/wt/justfile lint-rust origin/main",
        "just -d /tmp/roundup-agy/wt ready",
        "just --working-directory /tmp/roundup-agy/wt test-rust -p agents",
        "just --summary 2>&1",
        "just --dry-run ready",
    ] {
        assert_eq!(
            decision(&r, &cmd(cwd, command)),
            Settlement::Approve,
            "{command}"
        );
    }

    for outward in [
        "just -f /etc/justfile ready",
        "just --justfile=/tmp/elsewhere/justfile --list",
        "just -d /tmp/elsewhere ready",
        "just --working-directory ../outside ready",
        "just --shell sh ready",
        "just -c \"id\"",
        "just --set foo bar ready",
        "just lint-rust /etc/hosts",
        "just --show ready$X",
    ] {
        assert!(
            matches!(decision(&r, &cmd(cwd, outward)), Settlement::AskDoor(_)),
            "{outward}"
        );
    }
}

#[test]
fn ay16_safe_dev_tools_approve_and_unsafe_variants_ask_the_door() {
    let cwd = "/tmp/roundup-agy/repo";
    let wt = "/tmp/roundup-agy/wt";
    let r = rules_with_dirs(false, false, &[wt]);

    for command in [
        "cut -d: -f1 file.txt",
        "tr a-z A-Z",
        "jq '.name' package.json",
        "realpath src/lib.rs",
        "readlink bin/tool",
        "uniq -c file.txt",
        "sed -n '1,20p' file.txt",
        "mkdir -p src/new",
        "touch /tmp/roundup-agy/wt/a.txt",
        "cp -r src/a src/b",
        "mv a.txt /tmp/roundup-agy/wt/b.txt",
        "python3 /tmp/roundup-agy/wt/packages/lint/scan.py rust",
        "python3 loop/affected.py rust origin/main",
        "python3 tools/path-case/guard.py",
        "python3 tools/file-size/guard.py origin/main",
        "pnpm test",
        "pnpm --filter desktop typecheck",
        "pnpm --filter desktop exec vitest run src/a.test.ts",
        "pnpm run lint",
        "npm test",
        "npm run typecheck",
        "npx --no-install vitest run",
    ] {
        assert_eq!(
            decision(&r, &cmd(cwd, command)),
            Settlement::Approve,
            "{command}"
        );
    }

    for outward in [
        "uniq in.txt out.txt",
        "sed -i 's/a/b/g' file.txt",
        "sed -n '1e id' file.txt",
        "sed -n '1w /etc/hosts' file.txt",
        "awk '{print $1}' file.txt",
        "tee shell.txt",
        "mkdir -p /etc/new",
        "touch ../outside",
        "cp a.txt /etc/hosts",
        "cp /etc/hosts a.txt",
        "cp -t /etc/hosts a.txt",
        "mv a.txt /tmp/elsewhere/b.txt",
        "python3 /tmp/elsewhere/packages/lint/scan.py",
        "python3 tools/migrations/guard.py --renumber origin/main",
        "pnpm install",
        "pnpm publish",
        "pnpm dlx evil",
        "pnpm exec node -e 1",
        "pnpm run deploy",
        "npm publish",
        "npx vitest run",
    ] {
        assert!(
            matches!(decision(&r, &cmd(cwd, outward)), Settlement::AskDoor(_)),
            "{outward}"
        );
    }
}

#[test]
fn ay28_a_cd_outside_the_roots_keeps_a_later_relative_rm_hard_after_or_and_pipe() {
    let cwd = "/tmp/roundup-agy/repo";
    let r = rules_with_dirs(true, true, &[]);

    for hard in [
        "cd /etc || rm -rf x",
        "cd /etc | rm -rf x",
        "cd /etc && rm -rf x",
        "cd /etc; rm -rf x",
    ] {
        assert_eq!(decision(&r, &cmd(cwd, hard)), Settlement::Allow, "{hard}");
    }

    for inside in [
        "cd /tmp/roundup-agy/repo/sub || rm -rf x",
        "cd /tmp/roundup-agy/repo/sub | rm -rf x",
    ] {
        assert!(
            matches!(decision(&r, &cmd(cwd, inside)), Settlement::AskDoor(_)),
            "{inside}"
        );
    }
}
