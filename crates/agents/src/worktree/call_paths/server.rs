use std::path::{Path, PathBuf};

use contracts::agent::{CallPathCause, ServerLookup};

pub(super) struct Row {
    pub language: &'static str,
    pub extensions: &'static [&'static str],
    pub program: &'static str,
    pub args: &'static [&'static str],
    pub first_major: u32,
    pub name: &'static str,
    pub local: Option<&'static str>,
    pub language_id: &'static str,
    pub not_installed: &'static str,
    pub limit: std::time::Duration,
}

/// Measured on TypeScript 7.0.2: `tsc --lsp -stdio` exists from 7.
const ROWS: [Row; 2] = [
    Row {
        language: "typescript",
        extensions: &["ts", "tsx", "mts", "cts"],
        program: "tsc",
        args: &["--lsp", "-stdio"],
        first_major: 7,
        name: "tsc",
        local: Some("node_modules/.bin"),
        language_id: "typescript",
        not_installed: "tsc is not installed in the project or on PATH",
        limit: super::LIMIT,
    },
    Row {
        language: "rust",
        extensions: &["rs"],
        program: "rust-analyzer",
        args: &[],
        first_major: 0,
        name: "rust-analyzer",
        local: None,
        language_id: "rust",
        not_installed: "rust-analyzer is not installed; `rustup component add rust-analyzer` installs it",
        limit: super::RUST_LIMIT,
    },
];

const NAMED: [(&str, &str); 3] = [("py", "python"), ("go", "go"), ("js", "javascript")];

impl Row {
    /// Rust gets its own target directory and offline, locked cargo, so it takes no lock the
    /// Agent's cargo needs, writes nothing in the Agent's `target/` and fetches nothing.
    pub(super) fn launch(
        &self,
        target: &Path,
        lean: bool,
    ) -> (Vec<(String, String)>, serde_json::Value) {
        if self.language != "rust" {
            return (vec![], serde_json::Value::Null);
        }
        let off = serde_json::json!({"enable": false});
        let (build_scripts, proc_macro, priming) = if lean {
            (off.clone(), off.clone(), off)
        } else {
            let on = serde_json::json!({"enable": true});
            (on.clone(), on.clone(), on)
        };
        let options = serde_json::json!({
            "cargo": {
                "extraArgs": ["--offline", "--locked"],
                "targetDir": target,
                "buildScripts": build_scripts,
            },
            "procMacro": proc_macro,
            "cachePriming": priming,
            "checkOnSave": false,
        });
        let env = [
            ("CARGO_TARGET_DIR", target.display().to_string()),
            ("CARGO_NET_OFFLINE", "true".into()),
        ];
        (env.map(|(k, v)| (k.to_owned(), v)).to_vec(), options)
    }
}

pub(super) fn language_of(path: &str) -> Option<&'static str> {
    let ext = Path::new(path).extension()?.to_str()?;
    ROWS.iter()
        .find(|row| row.extensions.contains(&ext))
        .map(|row| row.language)
        .or_else(|| NAMED.iter().find(|(e, _)| *e == ext).map(|(_, l)| *l))
}

pub(super) fn row(language: &str) -> Option<&'static Row> {
    ROWS.iter().find(|row| row.language == language)
}

pub(super) struct Server {
    pub program: PathBuf,
    pub row: &'static Row,
    pub version: String,
}

fn cause(kind: &str, detail: String) -> CallPathCause {
    CallPathCause {
        kind: kind.into(),
        detail,
    }
}

/// The version is read in `root` so a project's toolchain file picks the toolchain.
pub(super) fn find(
    language: &str,
    root: &Path,
    path: &std::ffi::OsStr,
) -> Result<Server, CallPathCause> {
    let Some(row) = row(language) else {
        return Err(cause(
            "notInstalled",
            format!("no language server is known for {language}"),
        ));
    };
    let found = row
        .local
        .map(|dir| root.join(dir).join(row.program))
        .into_iter()
        .chain(std::env::split_paths(path).map(|dir| dir.join(row.program)))
        .find(|candidate| candidate.is_file());
    let Some(program) = found else {
        return Err(cause("notInstalled", row.not_installed.into()));
    };
    // A rustup proxy exists when its component does not: the failed read says so.
    let out = rpc::busy::command(&program)
        .arg("--version")
        .current_dir(root)
        .output()
        .map_err(|err| cause("notInstalled", format!("{}: {err}", program.display())))?;
    if !out.status.success() {
        return Err(cause("notInstalled", row.not_installed.into()));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let version = text
        .split_whitespace()
        .find(|word| word.starts_with(|c: char| c.is_ascii_digit()))
        .unwrap_or("")
        .to_owned();
    let major: u32 = version
        .split('.')
        .next()
        .and_then(|m| m.parse().ok())
        .unwrap_or(0);
    if major < row.first_major {
        return Err(cause(
            "predates",
            format!(
                "TypeScript {version} predates `tsc --lsp`; {} or later is needed",
                row.first_major
            ),
        ));
    }
    Ok(Server {
        program,
        row,
        version,
    })
}

pub(super) fn lookup(found: &Result<Server, CallPathCause>) -> ServerLookup {
    match found {
        Ok(server) => ServerLookup {
            found: true,
            name: Some(server.row.name.into()),
            version: Some(server.version.clone()),
            cause: None,
        },
        Err(why) => ServerLookup {
            found: false,
            name: None,
            version: None,
            cause: Some(why.clone()),
        },
    }
}
