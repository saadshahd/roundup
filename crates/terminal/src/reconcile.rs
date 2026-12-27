use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::Error;

pub(crate) const PROJECT: &str = "roundup.project";
pub(crate) const AGENT: &str = "roundup.agent";
const ATTEMPT: &str = "roundup.attempt";
const SOCKET: &str = "roundup.socket";
const INBOX: &str = "roundup.inbox";
const OWNER: &str = "roundup.owner";
const DATA: &str = "roundup.data";

pub fn owner_labels(project: &str, data: &str, owner: &str) -> Value {
    json!({PROJECT: project, DATA: data, OWNER: owner})
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owned {
    pub address: String,
    pub owner: String,
    pub cwd: String,
    pub program: String,
    pub finished: bool,
}

fn program_argv0(terminal: &Value) -> Option<&str> {
    let argv = terminal.get("argv")?.as_array()?;
    let at = |index: usize| argv.get(index).and_then(Value::as_str);
    let scrubbed = at(0) == Some("/bin/sh") && at(1) == Some("-c") && at(3) == Some("sh");
    at(if scrubbed { 5 } else { 0 })
}

pub fn parse_owned(project: &str, data: &str, reply: &Value) -> Vec<Owned> {
    let Some(list) = reply.get("terminals").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|t| {
            let label = |key: &str| t.pointer(&format!("/labels/{key}"))?.as_str();
            if label(PROJECT)? != project || label(DATA)? != data || label(AGENT).is_some() {
                return None;
            }
            Some(Owned {
                address: t.get("address")?.as_str()?.to_owned(),
                owner: label(OWNER)?.to_owned(),
                cwd: t
                    .get("cwd")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                program: crate::spawn::basename(program_argv0(t)),
                finished: t.get("state").and_then(Value::as_str) == Some("finished"),
            })
        })
        .collect()
}

pub async fn list_owned(
    programs: &impl Programs,
    project: &str,
    data: &str,
) -> Result<Vec<Owned>, Error> {
    let listing = programs.list(json!({PROJECT: project, DATA: data})).await?;
    Ok(parse_owned(project, data, &listing.reply))
}

pub fn labels(
    project: &str,
    agent: &str,
    attempt: &str,
    socket: Option<&Path>,
    inbox: Option<&Path>,
) -> Value {
    let mut labels = serde_json::Map::from_iter([
        (PROJECT.to_owned(), json!(project)),
        (AGENT.to_owned(), json!(agent)),
        (ATTEMPT.to_owned(), json!(attempt)),
    ]);
    for (key, path) in [(SOCKET, socket), (INBOX, inbox)] {
        if let Some(path) = path {
            labels.insert(key.to_owned(), json!(path.to_string_lossy()));
        }
    }
    Value::Object(labels)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub address: String,
    pub agent: String,
    pub attempt: Option<String>,
    pub socket: Option<PathBuf>,
    pub inbox: Option<PathBuf>,
    pub cwd: String,
    pub program: String,
    pub finished: bool,
    pub busy: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Attach(String),
    Start(String),
    End(String),
    Remove(String),
}

pub fn parse(project: &str, reply: &Value) -> Vec<Listed> {
    let Some(list) = reply.get("terminals").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|t| {
            let label = |key: &str| t.pointer(&format!("/labels/{key}"))?.as_str();
            if label(PROJECT)? != project {
                return None;
            }
            let argv0 = t.pointer("/argv/0").and_then(Value::as_str);
            Some(Listed {
                address: t.get("address")?.as_str()?.to_owned(),
                agent: label(AGENT)?.to_owned(),
                attempt: label(ATTEMPT).map(str::to_owned),
                socket: label(SOCKET).map(PathBuf::from),
                inbox: label(INBOX).map(PathBuf::from),
                cwd: t
                    .get("cwd")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                program: crate::spawn::basename(argv0),
                finished: t.get("state").and_then(Value::as_str) == Some("finished"),
                busy: t.get("busy").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect()
}

pub fn plan(listed: &[Listed], agents: &[String]) -> Vec<Step> {
    let mut by_agent: BTreeMap<&str, Vec<&Listed>> = BTreeMap::new();
    for t in listed {
        by_agent.entry(&t.agent).or_default().push(t);
    }
    let mut steps = Vec::new();
    for (agent, terminals) in &by_agent {
        let known = agents.iter().any(|a| a == agent);
        let (finished, live): (Vec<&&Listed>, Vec<&&Listed>) =
            terminals.iter().partition(|t| t.finished);
        steps.extend(finished.iter().map(|t| Step::Remove(t.address.clone())));
        if !known {
            steps.extend(live.iter().map(|t| Step::End(t.address.clone())));
            continue;
        }
        let keep = live
            .iter()
            .rposition(|t| t.busy)
            .or(live.len().checked_sub(1));
        for (at, t) in live.iter().enumerate() {
            if Some(at) == keep {
                steps.push(Step::Attach(t.address.clone()));
            } else if !t.busy {
                steps.push(Step::End(t.address.clone()));
            }
        }
    }
    for agent in agents {
        if !by_agent
            .get(agent.as_str())
            .is_some_and(|ts| ts.iter().any(|t| !t.finished))
        {
            steps.push(Step::Start(agent.clone()));
        }
    }
    steps
}

pub async fn reconcile(
    programs: &impl Programs,
    project: &str,
    agents: &[String],
) -> Result<(Vec<Listed>, Vec<Step>), Error> {
    let listing = programs.list(json!({PROJECT: project})).await?;
    let listed = parse(project, &listing.reply);
    let steps = plan(&listed, agents);
    Ok((listed, steps))
}

pub async fn for_agent(
    programs: &impl Programs,
    project: &str,
    agent: &str,
) -> Result<Option<Listed>, Error> {
    let listing = programs
        .list(json!({PROJECT: project, AGENT: agent}))
        .await?;
    let mut mine = parse(project, &listing.reply);
    mine.retain(|t| t.agent == agent && !t.finished);
    let mut attach = None;
    for step in plan(&mine, &[agent.to_owned()]) {
        match step {
            Step::Attach(address) => attach = mine.iter().find(|t| t.address == address).cloned(),
            Step::End(_) => {
                if let Err(err) = apply(programs, &step).await {
                    log::warn!("a second program of {agent} did not end: {err}");
                }
            }
            Step::Start(_) | Step::Remove(_) => {}
        }
    }
    match (attach, listing.silent) {
        (None, Some(silent)) => Err(silent),
        (attach, _) => Ok(attach),
    }
}

pub async fn apply(programs: &impl Programs, step: &Step) -> Result<(), Error> {
    programs.step(step).await
}

pub struct Listing {
    pub reply: Value,
    pub silent: Option<Error>,
}

pub trait Programs {
    fn list(&self, labels: Value) -> impl Future<Output = Result<Listing, Error>> + Send;
    fn step(&self, step: &Step) -> impl Future<Output = Result<(), Error>> + Send;
}

impl Programs for herdr::Conn {
    async fn list(&self, labels: Value) -> Result<Listing, Error> {
        self.call("terminal.list", json!({"all": true, "labels": labels}))
            .await
            .map(|reply| Listing {
                reply,
                silent: None,
            })
            .map_err(|err| Error::core(&err))
    }

    async fn step(&self, step: &Step) -> Result<(), Error> {
        let address = match step {
            Step::End(address) | Step::Remove(address) => json!({"terminal": address}),
            Step::Attach(_) | Step::Start(_) => return Ok(()),
        };
        if matches!(step, Step::End(_)) {
            let _ = self.call("terminal.kill", address.clone()).await;
        }
        self.call("terminal.rm", address)
            .await
            .map(drop)
            .map_err(|err| Error::core(&err))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(address: &str, agent: &str, finished: bool, busy: bool) -> Listed {
        Listed {
            address: address.into(),
            agent: agent.into(),
            attempt: None,
            socket: None,
            inbox: None,
            cwd: String::new(),
            program: "terminal".into(),
            finished,
            busy,
        }
    }
    fn agents() -> Vec<String> {
        vec!["a".into()]
    }

    #[test]
    fn mc52_one_live_program_is_attached() {
        let steps = plan(&[at("t1", "a", false, false)], &agents());
        assert_eq!(steps, [Step::Attach("t1".into())]);
    }

    #[test]
    fn mc52_none_starts_one_labelled_program() {
        assert_eq!(plan(&[], &agents()), [Step::Start("a".into())]);
    }

    #[test]
    fn mc52_two_programs_end_the_idle_extra() {
        let steps = plan(
            &[at("t1", "a", false, false), at("t2", "a", false, false)],
            &agents(),
        );
        assert_eq!(steps, [Step::End("t1".into()), Step::Attach("t2".into())]);
    }

    #[test]
    fn mc52_a_busy_extra_is_shown_until_idle() {
        let steps = plan(
            &[at("t1", "a", false, true), at("t2", "a", false, false)],
            &agents(),
        );
        assert_eq!(steps, [Step::Attach("t1".into()), Step::End("t2".into())]);
        let both = plan(
            &[at("t1", "a", false, true), at("t2", "a", false, true)],
            &agents(),
        );
        assert_eq!(both, [Step::Attach("t2".into())]);
    }

    #[test]
    fn mc52_finished_terminal_is_removed_and_replaced() {
        let steps = plan(&[at("t1", "a", true, false)], &agents());
        assert_eq!(steps, [Step::Remove("t1".into()), Step::Start("a".into())]);
    }

    #[test]
    fn mc52_terminal_of_a_deleted_agent_is_ended() {
        let steps = plan(&[at("t1", "gone", false, false)], &[]);
        assert_eq!(steps, [Step::End("t1".into())]);
    }

    #[test]
    fn mc54_unlabelled_terminals_are_untouched() {
        let reply = json!({"terminals":[
            {"address":"u1","state":"live","labels":{}},
            {"address":"u2","state":"finished"},
            {"address":"o1","state":"live","labels":{PROJECT:"other",AGENT:"a"}},
            {"address":"t1","state":"live","labels":labels("p","a","1",None,None)},
        ]});
        let listed = parse("p", &reply);
        let attempt = Some("1".to_owned());
        assert_eq!(
            listed,
            [Listed {
                attempt,
                ..at("t1", "a", false, false)
            }]
        );
        assert_eq!(plan(&listed, &agents()), [Step::Attach("t1".into())]);
    }

    #[test]
    fn d6a_only_owner_labelled_shells_of_this_project_are_parsed() {
        let reply = json!({"terminals":[
            {"address":"s1","state":"live","argv":["/bin/zsh"],"labels":owner_labels("p","d","w")},
            {"address":"s2","state":"finished","labels":owner_labels("p","d","p")},
            {"address":"s3","state":"live","labels":owner_labels("q","d","w")},
            {"address":"t1","state":"live","labels":labels("p","a","1",None,None)},
        ]});
        let owned = parse_owned("p", "d", &reply);
        assert_eq!(
            owned
                .iter()
                .map(|o| (&*o.address, &*o.owner, o.finished))
                .collect::<Vec<_>>(),
            [("s1", "w", false), ("s2", "p", true)]
        );
        assert_eq!(owned[0].program, "zsh");
        assert!(parse("p", &reply).iter().all(|l| l.agent == "a"));
    }

    #[test]
    fn u12649f_a_restored_terminal_keeps_its_program_name() {
        let reply = json!({"terminals":[
            {"address":"s1","state":"live","argv":["/bin/sh","-c","exec \"$@\"","sh","PATH","/bin/zsh"],"labels":owner_labels("p","d","w")},
            {"address":"s2","state":"live","argv":["/bin/sh"],"labels":owner_labels("p","d","w")},
        ]});
        let owned = parse_owned("p", "d", &reply);
        assert_eq!(owned[0].program, "zsh");
        assert_eq!(owned[1].program, "sh");
    }

    #[test]
    fn fop5978g_only_this_data_folders_shells_are_parsed() {
        let reply = json!({"terminals":[
            {"address":"other","state":"live","labels":owner_labels("p","fork","w")},
            {"address":"ended","state":"finished","labels":owner_labels("p","fork","w")},
            {"address":"unmarked","state":"live","labels":{PROJECT:"p",OWNER:"w"}},
        ]});
        assert_eq!(parse_owned("p", "live", &reply), []);
    }

    #[test]
    fn m9949_a_listed_program_names_the_socket_it_inherited() {
        let socket = Path::new("/tmp/1-roundup-7.sock");
        let reply = json!({"terminals":[
            {"address":"t1","state":"live","labels":labels("p","a","1",Some(socket),None)},
            {"address":"t2","state":"live","labels":labels("p","b","1",None,None)},
        ]});
        let listed = parse("p", &reply);
        assert_eq!(listed[0].socket.as_deref(), Some(socket));
        assert_eq!(listed[1].socket, None);
    }
}
