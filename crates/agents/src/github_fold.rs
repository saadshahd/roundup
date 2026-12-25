use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::github_wait::GithubWait;
use crate::pr_checks::{self, Answer, Evidence, Gap, Pull};

const TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) type Asker = Arc<dyn Fn(&Path, &str, Option<&str>) -> Answer + Send + Sync>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Folded {
    pub(crate) pull: Option<Pull>,
    pub(crate) ci: Option<&'static str>,
    pub(crate) evidence: Option<Evidence>,
    pub(crate) read_at: Option<u64>,
    pub(crate) behind: bool,
    pub(crate) owed: bool,
}

impl Folded {
    pub(crate) fn pending(&self) -> bool {
        self.ci == Some("running") || self.pull.as_ref().is_some_and(Pull::armed)
    }
}

#[derive(Clone, Default)]
struct Branch {
    name: String,
    etags: HashMap<String, (String, Vec<u8>)>,
    folded: Folded,
}

pub(crate) struct GithubFold {
    asker: Asker,
    branches: Mutex<HashMap<String, Branch>>,
    wait: Arc<GithubWait>,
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
            wait: Arc::default(),
        }
    }

    pub(crate) fn with_gh(gh: std::path::PathBuf, timeout: Duration) -> Self {
        Self::new(Arc::new(move |dir, endpoint, etag| {
            pr_checks::ask(&gh, dir, endpoint, etag, Instant::now() + timeout)
        }))
    }

    pub(crate) fn wait(&self) -> Arc<GithubWait> {
        Arc::clone(&self.wait)
    }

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
        if crate::keychain::paused() {
            return kept.folded;
        }
        let read = if !has_remote(dir) {
            Ok(Folded {
                read_at: Some(now),
                ..Folded::default()
            })
        } else if let Some(pass) = self.wait.enter(now) {
            let read = read(&self.asker, dir, branch, &mut kept, now);
            pass.end(read.as_ref().err().copied());
            read
        } else {
            Err(Gap::Waiting)
        };
        kept.folded = match read {
            Ok(folded) => folded,
            Err(Gap::Paused) => return kept.folded,
            Err(gap) if kept.folded.pull.is_some() || gap == Gap::Waiting => Folded {
                behind: kept.folded.pull.is_some(),
                owed: self.wait.refusing(),
                ..kept.folded
            },
            Err(gap) => Folded {
                evidence: Some(Evidence::Incomplete(gap)),
                read_at: Some(now),
                owed: self.wait.refusing(),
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

fn has_remote(dir: &Path) -> bool {
    git2::Repository::open(dir)
        .and_then(|repo| repo.remotes())
        .map_or(true, |remotes| !remotes.is_empty())
}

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
        owed: false,
    })
}
