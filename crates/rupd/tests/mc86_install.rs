use std::os::unix::fs::PermissionsExt;

fn fake_ssh(
    mode: &str,
) -> std::io::Result<(tempfile::TempDir, std::path::PathBuf, std::path::PathBuf)> {
    let dir = tempfile::tempdir()?;
    let log = dir.path().join("log");
    let ssh = dir.path().join("ssh");
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> {log}\ncase \"{mode}\" in\n\
         denied) echo 'debug one' >&2; echo 'Permission denied (publickey).' >&2; exit 255;;\n\
         nopath) case \"$*\" in *'herdr-core --version') exit 127;; esac;;\n\
         *) case \"$*\" in *'herdr-core --version') echo 'herdr-core 0.1.23';; esac;;\n\
         esac\n",
        log = log.display()
    );
    std::fs::write(&ssh, script)?;
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755))?;

    Ok((dir, ssh, log))
}

#[tokio::test]
async fn mc86_install_runs_both_steps_then_checks_the_version_over_ssh() {
    let (_dir, ssh, log) = fake_ssh("ok").unwrap();

    let version = herdr::install_core(&ssh, "boxd.sh").await.unwrap();

    assert_eq!(version, "herdr-core 0.1.23");
    let calls = std::fs::read_to_string(&log).unwrap();
    let calls: Vec<&str> = calls.lines().collect();
    assert_eq!(calls.len(), 3);
    assert!(
        calls[0].ends_with("-- boxd.sh curl -fsSL https://releases.herdr.dev/core/install.sh | sh")
    );
    assert!(calls[1].contains("/usr/local/bin/herdr-core"));
    assert!(calls[2].ends_with("-- boxd.sh herdr-core --version"));
}

#[tokio::test]
async fn mc86_install_uses_no_path_but_the_users_ssh() {
    let (_dir, ssh, log) = fake_ssh("ok").unwrap();

    herdr::install_core(&ssh, "boxd.sh").await.unwrap();

    for call in std::fs::read_to_string(&log).unwrap().lines() {
        assert!(
            call.starts_with("-T -o BatchMode=yes -- boxd.sh "),
            "{call}"
        );
        assert!(!call.contains(" -i ") && !call.contains("-o Proxy") && !call.contains("-L "));
    }
}

#[tokio::test]
async fn mc87_a_failing_ssh_shows_its_last_line_as_the_cause() {
    let (_dir, ssh, _) = fake_ssh("denied").unwrap();

    let err = herdr::install_core(&ssh, "boxd.sh").await.unwrap_err();

    assert_eq!(err.kind(), "install_failed");
    assert_eq!(err.to_string(), "Permission denied (publickey).");
}

#[tokio::test]
async fn mc87_a_step_two_failure_reads_installed_but_not_found() {
    let (_dir, ssh, _) = fake_ssh("nopath").unwrap();

    let err = herdr::install_core(&ssh, "boxd.sh").await.unwrap_err();

    assert_eq!(err.kind(), "not_on_path");
}
