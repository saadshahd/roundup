use super::*;

const SCRIPT: &str = r#"#!/bin/sh
if [ "$#" -gt 1 ]; then
  exec "$@"
fi
if probe=$(nice -n 10 true 2>&1) && [ -z "$probe" ]; then
  exec nice -n 10 "${SHELL:-/bin/sh}" -c "$1"
fi
printf '%s WARN agents::lower agent %s: a command keeps its priority: %s\n' \
  "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "${ROUNDUP_AGENT:-unknown}" "${probe:-nice failed}" \
  >> "${ROUNDUP_PROJECT_DATA:-/dev/null}/rupd.log" 2>/dev/null
exec "${SHELL:-/bin/sh}" -c "$1"
"#;

pub(super) const SHELL_PREFIX: &str = "CLAUDE_CODE_SHELL_PREFIX";

pub(super) fn script(data: &Path) -> std::io::Result<PathBuf> {
    let path = agents_dir(data).join("lower-priority.sh");
    if std::fs::read_to_string(&path).is_ok_and(|have| have == SCRIPT) {
        return Ok(path);
    }
    std::fs::create_dir_all(agents_dir(data))?;
    let staged = path.with_extension(format!("sh.{}", std::process::id()));
    std::fs::write(&staged, SCRIPT)?;
    std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))?;
    std::fs::rename(&staged, &path)?;
    Ok(path)
}
