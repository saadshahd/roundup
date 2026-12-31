use super::*;
use std::path::{Component, Path};

pub(super) fn check(dirs: &[String], engine: Option<&str>, home: &Path) -> Result<(), RpcError> {
    let uid = rustix::process::getuid().as_raw();
    check_in(dirs, engine, home, Path::new("/tmp"), uid)
}

fn scratch(tmp: &Path, uid: u32) -> (PathBuf, bool) {
    use std::os::unix::fs::MetadataExt;
    let root = tmp.join(format!("claude-{uid}"));
    let own = std::fs::symlink_metadata(&root)
        .is_ok_and(|meta| meta.is_dir() && !meta.is_symlink() && meta.uid() == uid);
    (root.canonicalize().unwrap_or(root), own)
}

fn check_in(
    dirs: &[String],
    engine: Option<&str>,
    home: &Path,
    tmp: &Path,
    uid: u32,
) -> Result<(), RpcError> {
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
    let mut bounds: Vec<PathBuf> = [std::env::temp_dir(), home.to_owned()]
        .into_iter()
        .map(|bound| bound.canonicalize().unwrap_or(bound))
        .collect();
    let (scratch, own) = scratch(tmp, uid);
    let named: Vec<_> = bounds
        .iter()
        .chain([&scratch])
        .map(|b| b.display().to_string())
        .collect();
    if own {
        bounds.push(scratch);
    }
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
            let roots = match named.as_slice() {
                [temp, worktree, scratch] => format!("{temp}, {worktree} and {scratch}"),
                other => other.join(", "),
            };
            return Err(refuse(&format!("is outside {roots}")));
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
        let scratch = std::path::PathBuf::from(format!("/tmp/claude-{}", uid()));
        let scratch = scratch.canonicalize().unwrap_or(scratch);
        assert!(
            message.contains(&scratch.display().to_string()),
            "{message}"
        );
    }

    fn uid() -> u32 {
        rustix::process::getuid().as_raw()
    }

    fn base() -> tempfile::TempDir {
        tempfile::tempdir_in("/var/tmp").unwrap()
    }

    fn run(dirs: &[&Path], tmp: &Path, uid: u32, home: &Path) -> Result<(), RpcError> {
        let dirs: Vec<String> = dirs
            .iter()
            .map(|d| d.to_str().unwrap().to_owned())
            .collect();
        check_in(&dirs, Some("agy"), home, tmp, uid)
    }

    #[test]
    fn sd8_a_path_under_the_users_scratch_folder_is_accepted_as_tmp_or_private_tmp() {
        let tmp = base();
        let home = tempfile::tempdir().unwrap();
        let root = tmp.path().join(format!("claude-{}", uid()));
        std::fs::create_dir_all(root.join("session/scratch")).unwrap();
        assert!(
            run(
                &[&root.join("session/scratch")],
                tmp.path(),
                uid(),
                home.path()
            )
            .is_ok()
        );
        assert!(run(&[&root.join("not-yet")], tmp.path(), uid(), home.path()).is_ok());
        let linked = base();
        let alias = linked.path().join("private-tmp");
        std::os::unix::fs::symlink(tmp.path(), &alias).unwrap();
        let spelled = alias.join(format!("claude-{}/session", uid()));
        assert!(run(&[&spelled], &alias, uid(), home.path()).is_ok());
    }

    #[test]
    fn sd8_the_rest_of_tmp_and_another_uids_scratch_folder_are_refused() {
        let tmp = base();
        let home = tempfile::tempdir().unwrap();
        let mine = tmp.path().join(format!("claude-{}", uid()));
        let other = tmp.path().join(format!("claude-{}", uid() + 1));
        let plain = tmp.path().join("elsewhere");
        for dir in [&mine, &other, &plain] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let refuse = |dir: &Path| {
            let err = run(&[dir], tmp.path(), uid(), home.path()).unwrap_err();
            assert!(
                err.message.contains(dir.to_str().unwrap()),
                "{}",
                err.message
            );
        };
        refuse(&plain);
        refuse(&other.join("session"));
        refuse(&tmp.path().join(format!("claude-{}x", uid())));
    }

    #[test]
    fn sd8_a_symlink_out_of_the_scratch_folder_and_dotdot_are_refused() {
        let tmp = base();
        let home = tempfile::tempdir().unwrap();
        let outside = base();
        let root = tmp.path().join(format!("claude-{}", uid()));
        std::fs::create_dir_all(&root).unwrap();
        let link = root.join("out");
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        assert!(run(&[&link.join("x")], tmp.path(), uid(), home.path()).is_err());
        let dotdot = root.join("../elsewhere");
        let err = run(&[&dotdot], tmp.path(), uid(), home.path()).unwrap_err();
        assert!(err.message.contains("`..`"), "{}", err.message);
    }

    #[test]
    fn sd8_a_scratch_root_that_is_a_symlink_or_owned_by_another_user_is_refused() {
        let tmp = base();
        let home = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real");
        std::fs::create_dir_all(real.join("session")).unwrap();
        let root = tmp.path().join(format!("claude-{}", uid()));
        std::os::unix::fs::symlink(&real, &root).unwrap();
        assert!(run(&[&root.join("session")], tmp.path(), uid(), home.path()).is_err());
        std::fs::remove_file(&root).unwrap();
        std::fs::create_dir_all(root.join("session")).unwrap();
        assert!(run(&[&root.join("session")], tmp.path(), uid(), home.path()).is_ok());
        let foreign = uid() + 1;
        let theirs = tmp.path().join(format!("claude-{foreign}"));
        std::fs::create_dir_all(theirs.join("session")).unwrap();
        assert!(run(&[&theirs.join("session")], tmp.path(), foreign, home.path()).is_err());
    }

    #[test]
    fn sd2_an_engine_without_add_dir_refuses_extra_dirs() {
        let dirs = [std::env::temp_dir().to_string_lossy().into_owned()];
        let home = tempfile::tempdir().unwrap();
        let err = check(&dirs, Some(crate::codex::engine().0), home.path()).unwrap_err();
        assert!(err.message.contains(crate::codex::engine().0));
    }
}
