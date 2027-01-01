#![allow(clippy::disallowed_methods)]
use super::*;
use std::collections::HashSet;

#[derive(serde::Deserialize)]
struct Settings {
    #[serde(default)]
    count: usize,
    #[serde(default)]
    prepare: Vec<String>,
    #[serde(default)]
    refresh: Vec<Refresh>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            count: 1,
            prepare: Vec::new(),
            refresh: Vec::new(),
        }
    }
}

#[derive(serde::Deserialize)]
struct Refresh {
    run: String,
    when: String,
}

impl Refresh {
    fn names(&self, changed: Option<&[String]>) -> bool {
        match (self.when.strip_suffix("-changed"), changed) {
            (Some(file), Some(changed)) => changed.iter().any(|name| name == file),
            (Some(_), None) => true,
            (None, _) => false,
        }
    }
}

#[async_trait]
pub trait RunsSetup: Send + Sync {
    async fn run(&self, dir: &Path, command: &str) -> i32;
}

struct Shell;

#[async_trait]
impl RunsSetup for Shell {
    async fn run(&self, dir: &Path, command: &str) -> i32 {
        let Ok(mut child) = rpc::busy::async_command("/bin/sh")
            .arg("-c")
            .arg(command)
            .current_dir(dir)
            .stdin(std::process::Stdio::null())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
        else {
            return -1;
        };
        let _group = child
            .id()
            .and_then(|pid| i32::try_from(pid).ok())
            .and_then(rustix::process::Pid::from_raw)
            .map(crate::prepared::Group);
        child
            .wait()
            .await
            .ok()
            .and_then(|status| status.code())
            .unwrap_or(-1)
    }
}

pub(crate) struct Spares {
    runner: Arc<dyn RunsSetup>,
    gate: tokio::sync::Mutex<()>,
    busy: Mutex<HashSet<PathBuf>>,
    failure: Mutex<Option<String>>,
    watch: Mutex<Option<crate::file_stream::Handle>>,
}

impl Default for Spares {
    fn default() -> Self {
        Self {
            runner: Arc::new(Shell),
            gate: Default::default(),
            busy: Default::default(),
            failure: Default::default(),
            watch: Default::default(),
        }
    }
}

impl Spares {
    pub(crate) fn with_runner(runner: Arc<dyn RunsSetup>) -> Self {
        Self {
            runner,
            ..Self::default()
        }
    }

    fn busy(&self) -> std::sync::MutexGuard<'_, HashSet<PathBuf>> {
        self.busy.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn fail(&self, line: String) {
        log::warn!("agents: {line}");
        *self.failure.lock().unwrap_or_else(|e| e.into_inner()) = Some(line);
    }
}

fn is_spare(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with("spare-"))
}

fn marker(path: &Path) -> PathBuf {
    path.with_extension("ready")
}

impl Shared {
    async fn on_owner<T: Send + 'static>(
        &self,
        work: impl FnOnce(&crate::core::State<'_>) -> T + Send + 'static,
    ) -> Option<T> {
        let owner = self.me.upgrade()?;
        Some(owner.on_state(crate::core::here!(), work).await)
    }

    async fn spare_settings(&self) -> Settings {
        match std::fs::read(self.rail_view.data_dir.join("spare.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
            Err(_) if !self.worktrees_on().await => Settings {
                count: 0,
                ..Settings::default()
            },
            Err(_) => Settings::default(),
        }
    }

    async fn worktrees_on(&self) -> bool {
        self.on_owner(|state| {
            state
                .rail()
                .get_worktrees()
                .is_ok_and(|worktrees| worktrees.on)
        })
        .await
        .unwrap_or(false)
    }

    fn spare_folder(&self) -> PathBuf {
        self.git
            .worktree_parent(&self.project_dir)
            .unwrap_or_else(|| self.rail_view.data_dir.join("spares"))
    }

    fn spare_folders(&self) -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = std::fs::read_dir(self.spare_folder())
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && is_spare(path))
            .collect();
        found.sort();
        found
    }

    async fn owned_spares(&self) -> HashSet<PathBuf> {
        let folders = self.spare_folders();
        self.on_owner(move |state| {
            let rail = state.rail();
            folders
                .into_iter()
                .filter(|path| {
                    rail.worktree_owner_of(&path.to_string_lossy())
                        .is_ok_and(|owner| owner.is_some())
                })
                .collect()
        })
        .await
        .unwrap_or_default()
    }

    async fn idle_spares(&self) -> Vec<PathBuf> {
        let owned = self.owned_spares().await;
        let mut found = self.spare_folders();
        found.retain(|path| !owned.contains(path));
        found
    }

    pub(crate) async fn claim_spare(&self) -> Option<PathBuf> {
        if self.spare_settings().await.count == 0 || !self.git.keeps_spares() {
            return None;
        }
        let idle = self.idle_spares().await;
        let mut busy = self.spares.busy();
        let spare = idle
            .into_iter()
            .find(|path| marker(path).is_file() && !busy.contains(path))?;
        busy.insert(spare.clone());
        Some(spare)
    }

    pub(crate) fn release_spare(&self, spare: &Path) {
        self.spares.busy().remove(spare);
    }

    pub(crate) fn consume_spare(&self, spare: &Path) {
        let _ = std::fs::remove_file(marker(spare));
        self.release_spare(spare);
    }

    pub(crate) async fn refresh_remote(&self) {
        let (git, project) = (self.git.clone(), self.project_dir.clone());
        if let Ok(Err(line)) = crate::lane::unlaned()
            .joined(move || git.refresh(&project))
            .await
        {
            log::warn!("agents: refresh: refs left as they were, the fetch failed: {line}");
        }
    }

    pub(crate) fn refresh_remote_later(&self) {
        if let Some(shared) = self.me.upgrade() {
            tokio::spawn(async move { shared.refresh_remote().await });
        }
    }

    async fn read_git<T: Send + 'static>(
        &self,
        read: impl FnOnce(&crate::worktree::Git, &Path) -> T + Send + 'static,
    ) -> Option<T> {
        let (git, project) = (self.git.bounded(), self.project_dir.clone());
        crate::lane::unlaned()
            .joined(move || read(&git, &project))
            .await
            .ok()
    }

    pub(crate) fn keep_spares_later(&self) {
        if let Some(shared) = self.me.upgrade() {
            tokio::spawn(async move { shared.keep_spares().await });
        }
    }

    #[async_recursion::async_recursion]
    pub(crate) async fn keep_spares(&self) {
        let kept = self
            .read_git(|git, project| git.keeps_spares() && git.head(project).is_ok())
            .await;
        if kept != Some(true) {
            return;
        }
        let _one = self.spares.gate.lock().await;
        if self.spare_folder() != crate::worktree::old_spares_path(&self.project_dir) {
            let owned = self.owned_spares().await;
            self.read_git(move |git, project| git.retire_old_spares(project, &owned))
                .await;
        }
        let settings = self.spare_settings().await;
        self.refresh_spares(&settings).await;
        self.fill_spares(&settings).await;
    }

    async fn refresh_spares(&self, settings: &Settings) {
        let Some(Ok(head)) = self.read_git(|git, project| git.head(project)).await else {
            return;
        };
        for spare in self.idle_spares().await {
            let ready = marker(&spare);
            let Ok(made_at) = std::fs::read_to_string(&ready) else {
                continue;
            };
            let made_at = made_at.trim().to_owned();
            if made_at == head || !self.spares.busy().insert(spare.clone()) {
                continue;
            }
            let kept = self.refresh_one(settings, &spare, &made_at, &head).await;
            if !kept {
                self.drop_spare(&spare).await;
            }
            self.release_spare(&spare);
        }
    }

    async fn refresh_one(&self, settings: &Settings, spare: &Path, from: &str, head: &str) -> bool {
        let (target, from, at) = (spare.to_owned(), from.to_owned(), head.to_owned());
        let synced = self
            .read_git(move |git, project| {
                let changed = git.spare_changes(project, &from, &at);
                git.sync_spare(&target, &at).is_ok().then_some(changed)
            })
            .await;
        let Some(Some(changed)) = synced else {
            return false;
        };
        for entry in settings
            .refresh
            .iter()
            .filter(|e| e.names(changed.as_deref()))
        {
            let code = self.spares.runner.run(spare, &entry.run).await;
            if code != 0 {
                self.spares
                    .fail(format!("spare refresh `{}` exited {code}", entry.run));
                return false;
            }
        }
        std::fs::write(marker(spare), head).is_ok()
    }

    async fn drop_spare(&self, spare: &Path) {
        let _ = std::fs::remove_file(marker(spare));
        let target = spare.to_owned();
        match self
            .read_git(move |git, project| git.remove_spare(project, &target))
            .await
        {
            Some(Ok(())) => {}
            Some(Err(err)) => log::warn!("agents: spare not removed: {}", err.message),
            None => log::warn!("agents: spare not removed: the git task failed"),
        }
    }

    async fn fill_spares(&self, settings: &Settings) {
        if settings.count == 0 {
            return;
        }
        for spare in self.idle_spares().await {
            if marker(&spare).is_file() || self.spares.busy().contains(&spare) {
                continue;
            }
            let target = spare.clone();
            if self.read_git(move |git, _| git.is_detached(&target)).await == Some(true) {
                self.drop_spare(&spare).await;
            }
        }
        let mut idle = self
            .idle_spares()
            .await
            .into_iter()
            .filter(|path| marker(path).is_file())
            .count();
        let Some(owner) = self.me.upgrade() else {
            return;
        };
        let recorded: HashSet<std::path::PathBuf> = owner
            .on_state(crate::core::here!(), |state| {
                state
                    .rail()
                    .tree()
                    .into_iter()
                    .flatten()
                    .filter_map(|node| node.worktree())
                    .map(|folder| std::path::PathBuf::from(folder.path))
                    .collect()
            })
            .await;
        let mut n = 0;
        while idle < settings.count {
            n += 1;
            let path = self.spare_folder().join(format!("spare-{n}"));
            if path.exists() || recorded.contains(&path) {
                continue;
            }
            if !self.prepare_one(settings, &path).await {
                return;
            }
            idle += 1;
        }
    }

    async fn prepare_one(&self, settings: &Settings, path: &Path) -> bool {
        self.spares.busy().insert(path.to_owned());
        let made = self.prepare_spare(settings, path).await;
        self.release_spare(path);
        match made {
            Ok(commit) => {
                *self
                    .spares
                    .failure
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = None;
                std::fs::write(marker(path), commit).is_ok()
            }
            Err(line) => {
                self.spares.fail(line);
                false
            }
        }
    }

    async fn prepare_spare(&self, settings: &Settings, path: &Path) -> Result<String, String> {
        let at = path.to_owned();
        let commit = self
            .read_git(move |git, project| git.add_spare(project, &at))
            .await
            .ok_or("the git task failed")?
            .map_err(|err| format!("spare worktree: {}", err.message))?;
        for command in &settings.prepare {
            let code = self.spares.runner.run(path, command).await;
            if code != 0 {
                self.drop_spare(path).await;
                return Err(format!("spare prepare `{command}` exited {code}"));
            }
        }
        Ok(commit)
    }

    async fn watch_head(&self) {
        let Some(Ok(logs)) = self
            .read_git(|git, project| git.git_path(project, "logs"))
            .await
        else {
            return;
        };
        let logs = self.project_dir.join(logs);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let handle = crate::file_stream::shared().register(
            &logs,
            crate::file_stream::Scope::Folder,
            crate::file_stream::after_arming(move |_| {
                let _ = tx.send(());
            }),
        );
        *self.spares.watch.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
        let shared = self.me.clone();
        tokio::spawn(async move {
            while rx.recv().await.is_some() {
                while rx.try_recv().is_ok() {}
                let Some(shared) = shared.upgrade() else {
                    return;
                };
                shared.keep_spares().await;
            }
        });
    }
}

impl Agents {
    pub async fn keep_spares(&self) {
        self.shared.watch_head().await;
        self.shared.keep_spares().await;
    }

    pub fn refresh_on_open(&self) {
        self.shared.refresh_remote_later();
    }

    pub fn pushed(&self) {
        self.shared.refresh_remote_later();
    }

    pub fn spare_failure(&self) -> Option<String> {
        self.shared
            .spares
            .failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    #[must_use]
    pub fn with_spare_runner(self, runner: impl RunsSetup + 'static) -> Self {
        self.configure(|shared| shared.spares = Spares::with_runner(Arc::new(runner)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn ise8838e_a_removed_agents_launch_command_leaves_no_process() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        let command = "sleep 300 & echo $! > pid; wait";
        let mut run = Box::pin(Shell.run(dir.path(), command));
        let pid = loop {
            tokio::select! {
                _ = &mut run => panic!("the command ended by itself"),
                _ = tokio::time::sleep(Duration::from_millis(20)) => {
                    if let Ok(text) = std::fs::read_to_string(&pid_file) && !text.trim().is_empty() {
                        break text.trim().to_owned();
                    }
                }
            }
        };
        drop(run);
        let gone = || {
            std::fs::read_to_string(format!("/proc/{pid}/stat")).map_or(true, |stat| {
                stat.rsplit(')')
                    .next()
                    .is_some_and(|rest| rest.trim_start().starts_with('Z'))
            })
        };
        let mut tick = tokio::time::interval(Duration::from_millis(20));
        for _ in 0..200 {
            tick.tick().await;
            if gone() {
                return;
            }
        }
        panic!("the launch command's child {pid} outlived its run");
    }
}
