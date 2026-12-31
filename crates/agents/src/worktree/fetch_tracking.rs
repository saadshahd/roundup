use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::Git;

static FETCHES: AtomicU64 = AtomicU64::new(0);

const LOCK_WAIT_MS: &str = "core.filesRefLockTimeout=5000";

impl Git {
    pub(super) fn fetch_tracking(
        &self,
        project: &Path,
        remote: &str,
        sources: &[&str],
        flags: &[&str],
        limit: Option<Duration>,
    ) -> Result<(), String> {
        let staging = format!(
            "refs/roundup/fetched/{remote}/{}-{}",
            std::process::id(),
            FETCHES.fetch_add(1, Ordering::Relaxed)
        );
        let specs: Vec<String> = sources
            .iter()
            .map(|source| {
                let tail = source.strip_prefix("refs/heads/").unwrap_or(source);
                format!("+{source}:{staging}/{tail}")
            })
            .collect();
        let mut args = vec!["-c", "gc.auto=0", "-c", "maintenance.auto=false", "fetch"];
        args.push("--refmap=");
        args.extend_from_slice(flags);
        args.push(remote);
        args.extend(specs.iter().map(String::as_str));
        let fetched = match limit {
            Some(limit) => self
                .network(project, &args, limit)
                .map(drop)
                .map_err(|err| err.message),
            None => self.run(project, &args).map(drop),
        };
        let moved = fetched.and_then(|()| self.move_staged(project, remote, &staging));
        if moved.is_err() {
            self.drop_staged(project, &staging);
        }
        moved
    }

    fn staged(&self, project: &Path, staging: &str) -> Result<Vec<(String, String)>, String> {
        let listed = self.run(
            project,
            &[
                "for-each-ref",
                "--format=%(objectname) %(refname)",
                &format!("{staging}/"),
            ],
        )?;
        Ok(listed
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(id, name)| (id.to_owned(), name.to_owned()))
            .collect())
    }

    fn move_staged(&self, project: &Path, remote: &str, staging: &str) -> Result<(), String> {
        let staged = self.staged(project, staging)?;
        if staged.is_empty() {
            return Ok(());
        }
        let mut input = String::new();
        for (id, name) in &staged {
            let tail = name.strip_prefix(staging).unwrap_or(name);
            input.push_str(&format!("update refs/remotes/{remote}{tail} {id}\n"));
            input.push_str(&format!("delete {name}\n"));
        }
        let output = self.output(
            project,
            &["-c", LOCK_WAIT_MS, "update-ref", "--stdin"],
            Some(&input),
        )?;
        if output.status.success() {
            return Ok(());
        }
        let cause = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        Err(if cause.is_empty() {
            "git update-ref failed".to_owned()
        } else {
            cause
        })
    }

    fn drop_staged(&self, project: &Path, staging: &str) {
        let Ok(staged) = self.staged(project, staging) else {
            return;
        };
        let input: String = staged
            .iter()
            .map(|(_, name)| format!("delete {name}\n"))
            .collect();
        if !input.is_empty() {
            let _ = self.output(project, &["update-ref", "--stdin"], Some(&input));
        }
    }
}
