use crate::Role;
use crate::claude_code::Permission;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;

pub enum Engine {
    Codex,
    OpenCode,
    Agy,
}

pub struct Start<'a> {
    pub bin: &'a Path,
    pub data: &'a Path,
    pub cwd: &'a Path,
    pub rup: &'a Path,
    pub shell: &'a str,
}

pub fn launch(
    engine: &Engine,
    start: &Start<'_>,
) -> Result<(Vec<String>, BTreeMap<String, String>), String> {
    let Start {
        bin,
        data,
        cwd,
        rup,
        shell,
    } = *start;
    let variable = match engine {
        Engine::Codex => crate::codex::launch::BIN.variable,
        Engine::OpenCode => crate::opencode::launch::BIN.variable,
        Engine::Agy => crate::agy::launch::BIN.variable,
    };
    let var = |name: &str| -> Option<OsString> {
        if name == variable {
            Some(bin.into())
        } else if name == "SHELL" {
            Some(shell.into())
        } else if name == "PATH" {
            Some("/usr/bin:/bin".into())
        } else {
            None
        }
    };
    let (id, attempt) = ("7", "1");
    let launched = match engine {
        Engine::Codex => crate::codex::launch::launch_with(
            var,
            &crate::codex::launch::Request {
                data,
                id,
                attempt,
                cwd,
                prompt: None,
                model: None,
                effort: None,
                mcp: false,
                reports: false,
                role: Role::Agent,
                rup,
                resume: None,
                machine: None,
            },
        ),
        Engine::OpenCode => crate::opencode::launch::launch_with(
            var,
            &crate::opencode::launch::Request {
                data,
                id,
                attempt,
                cwd,
                prompt: None,
                model: None,
                mcp: false,
                reports: false,
                role: Role::Agent,
                rup,
                resume: None,
                permission: Permission::default(),
                machine: None,
            },
        ),
        Engine::Agy => crate::agy::launch::launch_with(
            var,
            &crate::agy::launch::Request {
                data,
                id,
                attempt,
                cwd,
                prompt: None,
                model: None,
                chosen: false,
                effort: None,
                mcp: false,
                reports: false,
                rup,
                resume: None,
                machine: None,
                permission: Permission::default(),
                role: Role::Agent,
                extra_dirs: &[],
            },
        ),
    };
    launched.map_err(|err| err.to_string())
}
