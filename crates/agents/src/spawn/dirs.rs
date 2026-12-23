use super::*;
use std::path::{Component, Path};

pub(super) fn check(dirs: &[String], engine: Option<&str>, home: &Path) -> Result<(), RpcError> {
    if dirs.is_empty() {
        return Ok(());
    }
    if !matches!(
        models::adapter(engine)?,
        models::Adapter::Agy | models::Adapter::ClaudeCode
    ) {
        return Err(RpcError::new(
            code::INVALID_PARAMS,
            format!(
                "engine {} takes no extra folders",
                engine.unwrap_or("the current one")
            ),
        ));
    }
    let bounds: Vec<PathBuf> = [std::env::temp_dir(), home.to_owned()]
        .into_iter()
        .map(|bound| bound.canonicalize().unwrap_or(bound))
        .collect();
    for dir in dirs {
        let path = Path::new(dir);
        let refuse =
            |why: &str| RpcError::new(code::INVALID_PARAMS, format!("extra folder {dir:?} {why}"));
        if !path.is_absolute() {
            return Err(refuse("is not an absolute path"));
        }
        if path.components().any(|part| part == Component::ParentDir) {
            return Err(refuse("has a `..` component"));
        }
        let resolved = crate::file_stream::real(path);
        if !bounds.iter().any(|bound| resolved.starts_with(bound)) {
            let named: Vec<_> = bounds.iter().map(|b| b.display().to_string()).collect();
            return Err(refuse(&format!("is outside {}", named.join(" and "))));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(dirs: &[&str], home: &Path) -> String {
        let dirs: Vec<String> = dirs.iter().map(|dir| (*dir).to_owned()).collect();
        check(&dirs, Some("agy"), home).unwrap_err().message
    }

    #[test]
    fn sd1_a_path_outside_the_bounds_or_with_dotdot_is_invalid_naming_it() {
        let home = tempfile::tempdir().unwrap();
        let temp = std::env::temp_dir().join("selective-assets");
        let temp = temp.to_str().unwrap();
        let inside = home.path().join("notes");
        let ok = [temp, inside.to_str().unwrap()].map(str::to_owned);
        assert!(check(&ok, Some("agy"), home.path()).is_ok());
        assert!(refused(&["/etc"], home.path()).contains("\"/etc\""));
        assert!(refused(&["relative"], home.path()).contains("absolute"));
        let dotdot = format!("{temp}/../../etc");
        assert!(refused(&[&dotdot], home.path()).contains("`..`"));
    }

    #[test]
    fn sd7_a_refusal_names_the_accepted_temporary_and_worktree_paths() {
        let home = tempfile::tempdir().unwrap();
        let message = refused(&["/opt/zstack.XXXXXX"], home.path());
        let temp = std::env::temp_dir().canonicalize().unwrap();
        let worktree = home.path().canonicalize().unwrap();
        assert!(message.contains("\"/opt/zstack.XXXXXX\""), "{message}");
        assert!(message.contains(&temp.display().to_string()), "{message}");
        assert!(
            message.contains(&worktree.display().to_string()),
            "{message}"
        );
        assert!(!message.contains("the temporary folder"), "{message}");
    }

    #[test]
    fn sd2_an_engine_without_add_dir_refuses_extra_dirs() {
        let dirs = [std::env::temp_dir().to_string_lossy().into_owned()];
        let home = tempfile::tempdir().unwrap();
        let err = check(&dirs, Some(crate::codex::engine().0), home.path()).unwrap_err();
        assert!(err.message.contains(crate::codex::engine().0));
    }
}
