use std::path::PathBuf;
use std::process::Command;

use rpc::RpcError;
use serde::Deserialize;

#[derive(Debug, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    Url { url: String },
    Path { path: String, line: Option<u32> },
}

#[derive(Debug, PartialEq)]
pub enum Launch {
    Url(String),
    Path { path: PathBuf, line: Option<u32> },
}

pub fn check(target: Target) -> Result<Launch, RpcError> {
    match target {
        Target::Url { url } => {
            let scheme = url
                .split_once(':')
                .map(|(scheme, _)| scheme.to_ascii_lowercase());
            match scheme.as_deref() {
                Some("http" | "https" | "mailto") => Ok(Launch::Url(url)),
                _ => Err(RpcError::forbidden(format!(
                    "only http and https links open: {url}"
                ))),
            }
        }
        Target::Path { path, line } => {
            let path = parse_path(&path)?;
            let line = line.filter(|_| path.is_file());
            Ok(Launch::Path { path, line })
        }
    }
}

pub fn first_home(homes: &[String]) -> Option<String> {
    homes.iter().find(|home| parse_path(home).is_ok()).cloned()
}

fn expand_home(path: &str, home: Option<std::ffi::OsString>) -> PathBuf {
    match (path.strip_prefix("~/"), path, home) {
        (Some(rest), _, Some(home)) => PathBuf::from(home).join(rest),
        (None, "~", Some(home)) => PathBuf::from(home),
        _ => PathBuf::from(path),
    }
}

fn parse_path(path: &str) -> Result<PathBuf, RpcError> {
    let path = expand_home(path, std::env::var_os("HOME"));
    if !path.is_absolute() {
        return Err(RpcError::conflict(format!(
            "{} is not an absolute path",
            path.display()
        )));
    }
    if !path.exists() {
        return Err(RpcError::not_found(path.display()));
    }
    Ok(path)
}

struct Editor {
    id: &'static str,
    name: &'static str,
    scheme: Option<&'static str>,
}

const EDITORS: [Editor; 7] = [
    Editor {
        id: "com.microsoft.VSCode",
        name: "VS Code",
        scheme: Some("vscode"),
    },
    Editor {
        id: "com.todesktop.230313mzl4w4u92",
        name: "Cursor",
        scheme: Some("cursor"),
    },
    Editor {
        id: "dev.zed.Zed",
        name: "Zed",
        scheme: Some("zed"),
    },
    Editor {
        id: "dev.zed.Zed-Preview",
        name: "Zed Preview",
        scheme: Some("zed"),
    },
    Editor {
        id: "com.apple.dt.Xcode",
        name: "Xcode",
        scheme: None,
    },
    Editor {
        id: "com.sublimetext.4",
        name: "Sublime Text",
        scheme: None,
    },
    Editor {
        id: "com.panic.Nova",
        name: "Nova",
        scheme: None,
    },
];

const AUTOMATIC: usize = 4;

#[derive(Debug, PartialEq, serde::Serialize)]
pub struct EditorChoice {
    pub id: &'static str,
    pub name: &'static str,
}

fn goto_url(scheme: &str, path: &std::path::Path, line: u32) -> String {
    let mut url = format!("{scheme}://file");
    for byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                url.push(*byte as char)
            }
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    format!("{url}:{line}")
}

type Opening = (String, Vec<std::ffi::OsString>);

fn system_command(argument: std::ffi::OsString) -> Opening {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    (opener.into(), vec![argument])
}

fn editor_command(editor: &Editor, path: &std::path::Path, line: Option<u32>) -> Opening {
    let target = match (line, editor.scheme) {
        (Some(line), Some(scheme)) if path.is_file() => goto_url(scheme, path, line).into(),
        _ => path.as_os_str().to_owned(),
    };
    ("open".into(), vec!["-b".into(), editor.id.into(), target])
}

fn resolve(
    chosen: Option<&str>,
    installed: &dyn Fn(&str) -> bool,
) -> Result<Option<&'static Editor>, RpcError> {
    match chosen.map(str::trim).filter(|id| !id.is_empty()) {
        None => Ok(EDITORS[..AUTOMATIC]
            .iter()
            .find(|editor| installed(editor.id))),
        Some(id) => EDITORS
            .iter()
            .find(|editor| editor.id == id && installed(id))
            .map(Some)
            .ok_or_else(|| {
                let name = EDITORS
                    .iter()
                    .find(|editor| editor.id == id)
                    .map_or(id, |editor| editor.name);
                RpcError::new(
                    rpc::code::NOT_FOUND,
                    format!("{name} is not installed; choose another in Settings"),
                )
            }),
    }
}

struct Machine<'a> {
    installed: &'a dyn Fn(&str) -> bool,
    text: &'a dyn Fn(&std::path::Path) -> bool,
}

const TEXT_PROBE: u64 = 8192;

fn is_text(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut head = Vec::new();
    let read =
        std::fs::File::open(path).and_then(|file| file.take(TEXT_PROBE).read_to_end(&mut head));
    read.is_ok()
        && !head.contains(&0)
        && std::str::from_utf8(&head).map_or_else(|error| error.error_len().is_none(), |_| true)
}

fn plan(
    launch: &Launch,
    chosen: Option<&str>,
    in_editor: bool,
    machine: &Machine<'_>,
) -> Result<Opening, RpcError> {
    let (path, line) = match launch {
        Launch::Url(url) => return Ok(system_command(url.as_str().into())),
        Launch::Path { path, line } => (path, line),
    };
    let wanted = if path.is_dir() {
        in_editor
    } else {
        (machine.text)(path)
    };
    if !wanted {
        return Ok(system_command(path.as_os_str().to_owned()));
    }
    match resolve(chosen, machine.installed)? {
        Some(editor) => Ok(editor_command(editor, path, *line)),
        None if in_editor => Err(RpcError::new(
            rpc::code::NOT_FOUND,
            "no code editor found; choose one in Settings",
        )),
        None => Ok(system_command(path.as_os_str().to_owned())),
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::NSString;

    pub fn installed(bundle_id: &str) -> bool {
        NSWorkspace::sharedWorkspace()
            .URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))
            .is_some()
    }
}

#[cfg(not(target_os = "macos"))]
mod mac {
    pub fn installed(_bundle_id: &str) -> bool {
        false
    }
}

pub fn installed_editors() -> Vec<EditorChoice> {
    EDITORS
        .iter()
        .filter(|editor| mac::installed(editor.id))
        .map(|editor| EditorChoice {
            id: editor.id,
            name: editor.name,
        })
        .collect()
}

fn open_with(
    launch: &Launch,
    chosen: Option<&str>,
    in_editor: bool,
    run: impl FnOnce(&str, &[std::ffi::OsString]) -> Result<(), RpcError>,
) -> Result<(), RpcError> {
    let (program, args) = plan(
        launch,
        chosen,
        in_editor,
        &Machine {
            installed: &mac::installed,
            text: &is_text,
        },
    )?;
    run(&program, &args)
}

fn exit_error(program: &str, args: &[std::ffi::OsString], stderr: &str) -> RpcError {
    match args {
        [flag, id, ..] if flag == "-b" => {
            let name = EDITORS
                .iter()
                .find(|editor| id == editor.id)
                .map_or_else(|| id.to_string_lossy().into_owned(), |e| e.name.to_owned());
            RpcError::new(
                rpc::code::NOT_FOUND,
                format!("{name} is not installed; choose another in Settings"),
            )
        }
        _ => RpcError::new(rpc::code::INTERNAL, format!("{program}: {}", stderr.trim())),
    }
}

fn execute(program: &str, args: &[std::ffi::OsString], wait: bool) -> Result<(), RpcError> {
    let spawn_error = |err| RpcError::new(rpc::code::INTERNAL, format!("{program}: {err}"));
    if !wait && args.first().is_none_or(|flag| flag != "-b") {
        return Command::new(program)
            .args(args)
            .spawn()
            .map(drop)
            .map_err(spawn_error);
    }
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(spawn_error)?;
    if output.status.success() {
        Ok(())
    } else {
        Err(exit_error(
            program,
            args,
            &String::from_utf8_lossy(&output.stderr),
        ))
    }
}

pub fn launch(launch: &Launch, chosen: Option<&str>) -> Result<(), RpcError> {
    open_with(launch, chosen, false, |program, args| {
        execute(program, args, false)
    })
}

pub fn open_in_editor(path: &str, line: Option<u32>, chosen: Option<&str>) -> Result<(), RpcError> {
    let path = parse_path(path)?;
    let line = line.filter(|_| path.is_file());

    open_with(
        &Launch::Path { path, line },
        chosen,
        true,
        |program, args| execute(program, args, true),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn u365b_a_home_path_expands() {
        let home = || Some(std::ffi::OsString::from("/Users/me"));

        assert_eq!(
            expand_home("~/notes/a.md", home()),
            PathBuf::from("/Users/me/notes/a.md")
        );
        assert_eq!(expand_home("~", home()), PathBuf::from("/Users/me"));
        assert_eq!(expand_home("~x/a", home()), PathBuf::from("~x/a"));
        assert_eq!(expand_home("/abs/a", home()), PathBuf::from("/abs/a"));
    }

    #[test]
    fn pth1a_the_first_home_that_exists_answers() {
        let here = std::env::current_dir().unwrap().display().to_string();
        let homes = vec![
            "/no/such/home/a.ts".to_string(),
            here.clone(),
            "/".to_string(),
        ];

        assert_eq!(first_home(&homes), Some(here));
        assert_eq!(first_home(&homes[..1]), None);
        assert_eq!(first_home(&["relative/a.ts".to_string()]), None);
    }

    fn url(text: &str) -> Target {
        Target::Url { url: text.into() }
    }

    fn path(text: &str) -> Target {
        Target::Path {
            path: text.into(),
            line: Some(42),
        }
    }

    #[test]
    fn u365_a_web_link_opens_in_the_browser() {
        assert_eq!(
            check(url("https://example.com")).unwrap(),
            Launch::Url("https://example.com".into())
        );
        assert!(check(url("HTTP://example.com")).is_ok());
    }

    #[test]
    fn u365_other_schemes_open_nothing() {
        for refused in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ssh://host",
            "example.com",
        ] {
            assert_eq!(
                check(url(refused)).unwrap_err().code,
                rpc::code::FORBIDDEN,
                "{refused}"
            );
        }
    }

    #[test]
    fn u365_an_absolute_path_keeps_its_line() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.ts");
        std::fs::write(&file, "x").unwrap();

        assert_eq!(
            check(path(file.to_str().unwrap())).unwrap(),
            Launch::Path {
                path: file,
                line: Some(42)
            }
        );
    }

    #[test]
    fn u365_a_folder_opens_in_finder() {
        let dir = tempfile::tempdir().unwrap();

        assert_eq!(
            check(Target::Path {
                path: dir.path().display().to_string(),
                line: None
            })
            .unwrap(),
            Launch::Path {
                path: dir.path().to_path_buf(),
                line: None
            }
        );
    }

    #[test]
    fn u365_a_missing_path_opens_nothing_and_says_so() {
        let err = check(path("/no/such/roundup/a.ts")).unwrap_err();

        assert_eq!(err.code, rpc::code::NOT_FOUND);
        assert_eq!(
            check(path("src/a.ts")).unwrap_err().code,
            rpc::code::CONFLICT
        );
    }

    fn present(ids: &[&'static str]) -> impl Fn(&str) -> bool {
        let ids = ids.to_vec();
        move |id| ids.contains(&id)
    }

    fn planned(
        path: &std::path::Path,
        line: Option<u32>,
        chosen: Option<&str>,
        in_editor: bool,
        ids: &[&'static str],
    ) -> Result<Opening, RpcError> {
        let installed = present(ids);
        plan(
            &Launch::Path {
                path: path.to_path_buf(),
                line,
            },
            chosen,
            in_editor,
            &Machine {
                installed: &installed,
                text: &is_text,
            },
        )
    }

    fn all() -> Vec<&'static str> {
        EDITORS.iter().map(|editor| editor.id).collect()
    }

    #[test]
    fn u6372b_the_chosen_editor_gets_text_files_at_their_line() {
        let dir = tempfile::tempdir().unwrap();
        let swift = dir.path().join("a b.swift");
        let justfile = dir.path().join("justfile");
        let png = dir.path().join("a.png");
        for file in [&swift, &justfile] {
            std::fs::write(file, "x").unwrap();
        }
        std::fs::write(&png, PNG).unwrap();
        let zed = Some("dev.zed.Zed");

        let (program, args) = planned(&swift, Some(12), zed, false, &all()).unwrap();
        assert_eq!(program, "open");
        assert_eq!(
            args,
            [
                "-b".into(),
                "dev.zed.Zed".into(),
                format!("zed://file{}/a%20b.swift:12", dir.path().display()).into()
            ] as [std::ffi::OsString; 3]
        );
        assert_eq!(
            planned(&justfile, Some(3), zed, false, &all()).unwrap().1[..2],
            ["-b", "dev.zed.Zed"]
        );
        for system in [&png, &dir.path().to_path_buf()] {
            let (_, args) = planned(system, None, zed, false, &all()).unwrap();
            assert_eq!(args, [system.as_os_str().to_owned()]);
        }
        let (_, args) =
            planned(&swift, Some(12), Some("com.apple.dt.Xcode"), false, &all()).unwrap();
        assert_eq!(
            args,
            [
                "-b".into(),
                "com.apple.dt.Xcode".into(),
                swift.into_os_string()
            ] as [std::ffi::OsString; 3]
        );
    }

    #[test]
    fn u6372b_open_in_editor_takes_a_folder_and_not_a_picture() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("a.png");
        std::fs::write(&png, PNG).unwrap();

        let (_, folder) =
            planned(dir.path(), Some(5), Some("com.panic.Nova"), true, &all()).unwrap();
        let (_, picture) = planned(&png, None, Some("com.panic.Nova"), true, &all()).unwrap();

        assert_eq!(folder[..2], ["-b", "com.panic.Nova"]);
        assert_eq!(folder[2], dir.path().as_os_str().to_owned());
        assert_eq!(picture, [png.into_os_string()]);
    }

    #[test]
    fn u6372b_automatic_keeps_the_order_of_u2539c() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.ts");
        std::fs::write(&file, "x").unwrap();
        let first =
            |ids: &[&'static str]| planned(&file, None, None, false, ids).unwrap().1[1].clone();

        assert_eq!(
            first(&[
                "dev.zed.Zed",
                "com.microsoft.VSCode",
                "com.todesktop.230313mzl4w4u92"
            ]),
            "com.microsoft.VSCode"
        );
        assert_eq!(
            first(&["dev.zed.Zed", "com.todesktop.230313mzl4w4u92"]),
            "com.todesktop.230313mzl4w4u92"
        );
        assert_eq!(
            first(&["dev.zed.Zed-Preview", "dev.zed.Zed", "com.apple.dt.Xcode"]),
            "dev.zed.Zed"
        );
        assert_eq!(first(&["dev.zed.Zed-Preview"]), "dev.zed.Zed-Preview");
    }

    #[test]
    fn u6372c_a_missing_editor_fails_with_its_message() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.ts");
        std::fs::write(&file, "x").unwrap();

        let chosen = planned(
            &file,
            None,
            Some("dev.zed.Zed"),
            false,
            &["com.microsoft.VSCode"],
        )
        .unwrap_err();
        let automatic = planned(dir.path(), None, None, true, &["com.apple.dt.Xcode"]).unwrap_err();

        assert_eq!(chosen.code, rpc::code::NOT_FOUND);
        assert_eq!(
            chosen.message,
            "Zed is not installed; choose another in Settings"
        );
        assert_eq!(
            automatic.message,
            "no code editor found; choose one in Settings"
        );
        let (_, opened) = planned(&file, None, None, false, &[]).unwrap();
        assert_eq!(opened, [file.into_os_string()]);
    }

    #[test]
    fn u6372d_a_failed_open_maps_to_the_not_installed_message() {
        let editor: Vec<std::ffi::OsString> =
            vec!["-b".into(), "dev.zed.Zed".into(), "/a.rs".into()];
        let error = exit_error("open", &editor, "LSOpenURLsWithRole() failed");

        assert_eq!(error.code, rpc::code::NOT_FOUND);
        assert_eq!(
            error.message,
            "Zed is not installed; choose another in Settings"
        );
        let system = exit_error("open", &["/a.png".into()], "no application");
        assert_eq!(system.message, "open: no application");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn u6372d_macos_answers_installed_and_text() {
        assert!(!mac::installed("com.example.roundup.no-such-app"));
        assert!(mac::installed("com.apple.finder"));
    }

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

    #[test]
    fn u6372e_text_is_read_from_the_first_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        for name in ["a.ts", "a.rs", "a.toml", "justfile"] {
            assert!(is_text(&write(name, b"fn main() {}\n")), "{name}");
        }
        assert!(!is_text(&write("a.png", PNG)));
        assert!(!is_text(&write("b.ts", b"G@\0\x10\0")));
        assert!(!is_text(&dir.path().join("missing.ts")));
        let mut long = "é".repeat(5000).into_bytes();
        assert!(is_text(&write("long.ts", &long)));
        long.extend([0]);
        assert!(
            is_text(&write("late.ts", &long)),
            "bytes past the probe do not decide"
        );
    }

    #[test]
    fn u429_a_relative_path_is_conflict() {
        assert_eq!(
            open_in_editor("src", None, None).unwrap_err().code,
            rpc::code::CONFLICT
        );
    }

    #[test]
    fn u429_a_missing_path_is_not_found() {
        assert_eq!(
            open_in_editor("/no/such/roundup/dir", None, None)
                .unwrap_err()
                .code,
            rpc::code::NOT_FOUND
        );
    }
}
