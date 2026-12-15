//! WF8928g: the GitHub state of each kept Worktree's branch, folded from conditional `gh api` reads.
//! The fold asks only when the Daemon's worker tells it to: once when the Worktree is kept, once
//! after a push or an Agent's `gh` command, and again while a check runs or auto-merge is armed.
//! Each ask sends the last ETag, so a `304` keeps the folded state; a read never asks.
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::pr_checks::{self, Answer, Evidence, Gap, Pull};

/// One `gh api` read can take this long.
const TIMEOUT: Duration = Duration::from_secs(10);

/// Reads one endpoint in a folder with an optional ETag: `pr_checks::ask` outside tests.
pub(crate) type Asker = Arc<dyn Fn(&Path, &str, Option<&str>) -> Answer + Send + Sync>;

/// A branch's GitHub state as last asked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Folded {
    /// The open pull request of the branch.
    pub(crate) pull: Option<Pull>,
    pub(crate) ci: Option<&'static str>,
    pub(crate) evidence: Option<Evidence>,
    /// When GitHub last answered, in seconds since the Unix epoch.
    pub(crate) read_at: Option<u64>,
    /// The last ask got no answer, so the state is older than it.
    pub(crate) behind: bool,
}

impl Folded {
    /// Whether GitHub can change it with no act of roundup's own: a check runs or auto-merge is armed.
    pub(crate) fn pending(&self) -> bool {
        self.ci == Some("running") || self.pull.as_ref().is_some_and(Pull::armed)
    }
}

#[derive(Clone, Default)]
struct Branch {
    /// The branch asked for: a Worktree on another branch starts over.
    name: String,
    /// The ETag and body of each endpoint's last `200`.
    etags: HashMap<String, (String, Vec<u8>)>,
    folded: Folded,
}

pub(crate) struct GithubFold {
    asker: Asker,
    branches: Mutex<HashMap<String, Branch>>,
}

impl Default for GithubFold {
    fn default() -> Self {
        Self::with_gh(std::path::PathBuf::from("gh"), TIMEOUT)
    }
}

impl GithubFold {
    pub(crate) fn new(asker: Asker) -> Self {
        Self {
            asker,
            branches: Mutex::default(),
        }
    }

    /// Asks through the `gh` at `gh`, each read within `timeout`.
    pub(crate) fn with_gh(gh: std::path::PathBuf, timeout: Duration) -> Self {
        Self::new(Arc::new(move |dir, endpoint, etag| {
            pr_checks::ask(&gh, dir, endpoint, etag, Instant::now() + timeout)
        }))
    }

    /// What `id`'s branch folded last; memory only.
    pub(crate) fn folded(&self, id: &str) -> Option<Folded> {
        self.branches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .map(|branch| branch.folded.clone())
    }

    pub(crate) fn forget(&self, id: &str) {
        self.branches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
    }

    /// Asks GitHub for the open pull request of `branch` and its head's checks, from `dir`, at
    /// `now` (seconds since the Unix epoch), and folds the answer; with no remote it asks nothing.
    /// A failed ask keeps a folded pull
    /// request, now older than this ask; with none, the evidence says why. Blocks while `gh` runs.
    pub(crate) fn ask(&self, id: &str, dir: &Path, branch: &str, now: u64) -> Folded {
        let mut kept = self
            .branches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .filter(|kept| kept.name == branch)
            .cloned()
            .unwrap_or_else(|| Branch {
                name: branch.to_owned(),
                ..Branch::default()
            });
        let read = if has_remote(dir) {
            read(&self.asker, dir, branch, &mut kept, now)
        } else {
            Ok(Folded {
                read_at: Some(now),
                ..Folded::default()
            })
        };
        kept.folded = match read {
            Ok(folded) => folded,
            Err(_) if kept.folded.pull.is_some() => Folded {
                behind: true,
                ..kept.folded
            },
            Err(gap) => Folded {
                evidence: Some(Evidence::Incomplete(gap)),
                read_at: Some(now),
                ..Folded::default()
            },
        };
        let folded = kept.folded.clone();
        self.branches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_owned(), kept);
        folded
    }
}

/// A repository with no remote has no pull request to ask about, so no `gh` starts for it.
fn has_remote(dir: &Path) -> bool {
    git2::Repository::open(dir)
        .and_then(|repo| repo.remotes())
        .map_or(true, |remotes| !remotes.is_empty())
}

/// One endpoint's body: a `304` answers with the body its ETag was read with; `None` for a `404`.
pub(crate) fn get(
    asker: &Asker,
    dir: &Path,
    etags: &mut HashMap<String, (String, Vec<u8>)>,
    endpoint: &str,
) -> Result<Option<Vec<u8>>, Gap> {
    let etag = etags.get(endpoint).map(|(etag, _)| etag.clone());
    match asker(dir, endpoint, etag.as_deref()) {
        Answer::Fresh { etag, body } => {
            match etag {
                Some(etag) => etags.insert(endpoint.to_owned(), (etag, body.clone())),
                None => etags.remove(endpoint),
            };
            Ok(Some(body))
        }
        Answer::Same => etags
            .get(endpoint)
            .map(|(_, body)| Some(body.clone()))
            .ok_or(Gap::ReadFailed),
        Answer::Missing => Ok(None),
        Answer::Failed(gap) => Err(gap),
    }
}

fn read(
    asker: &Asker,
    dir: &Path,
    name: &str,
    branch: &mut Branch,
    now: u64,
) -> Result<Folded, Gap> {
    let known = branch.folded.pull.as_ref().map(|pull| pull.number);
    let mut pull = match known {
        Some(number) => get(
            asker,
            dir,
            &mut branch.etags,
            &format!("repos/{{owner}}/{{repo}}/pulls/{number}"),
        )?
        .map(|body| serde_json::from_slice::<Pull>(&body).map_err(|_| Gap::ReadFailed))
        .transpose()?
        .filter(|pull| pull.state == "open"),
        None => None,
    };
    if pull.is_none() {
        let listed = get(
            asker,
            dir,
            &mut branch.etags,
            &format!(
                "repos/{{owner}}/{{repo}}/pulls?head={{owner}}:{}&state=open&per_page=1",
                url::form_urlencoded::byte_serialize(name.as_bytes()).collect::<String>()
            ),
        )?
        .unwrap_or_else(|| b"[]".to_vec());
        let listed: Vec<Pull> = serde_json::from_slice(&listed).map_err(|_| Gap::ReadFailed)?;
        pull = listed.into_iter().next();
    }
    let Some(pull) = pull else {
        return Ok(Folded {
            read_at: Some(now),
            ..Folded::default()
        });
    };
    let sha = &pull.head.sha;
    let mut body = |endpoint: String, missing: &[u8]| {
        get(asker, dir, &mut branch.etags, &endpoint)
            .map(|body| body.unwrap_or_else(|| missing.to_vec()))
    };
    let runs = body(
        format!("repos/{{owner}}/{{repo}}/commits/{sha}/check-runs?per_page=100"),
        br#"{"check_runs":[]}"#,
    )?;
    let statuses = body(
        format!("repos/{{owner}}/{{repo}}/commits/{sha}/status"),
        br#"{"statuses":[]}"#,
    )?;
    let rules = body(
        format!("repos/{{owner}}/{{repo}}/rules/branches/{}", pull.base.name),
        b"[]",
    )?;
    Ok(Folded {
        ci: pr_checks::ci(&pull, &runs, &statuses).ok(),
        evidence: Some(pr_checks::evidence(&pull, &runs, &statuses, &rules, now)),
        pull: Some(pull),
        read_at: Some(now),
        behind: false,
    })
}
