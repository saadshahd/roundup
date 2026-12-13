use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub(crate) const PROJECT: &str = "roundup.project";
pub(crate) const AGENT: &str = "roundup.agent";
const ATTEMPT: &str = "roundup.attempt";
const SOCKET: &str = "roundup.socket";

/// The labels of an Agent's program: its Project, Agent and Attempt, and the Daemon socket it
/// inherits as `RUPD_SOCKET`, so a later Daemon reads that socket from the program itself.
pub fn labels(project: &str, agent: &str, attempt: &str, socket: Option<&Path>) -> Value {
    let mut labels = json!({PROJECT: project, AGENT: agent, ATTEMPT: attempt});
    if let Some(socket) = socket {
        labels[SOCKET] = json!(socket.to_string_lossy());
    }
    labels
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub address: String,
    pub agent: String,
    pub attempt: Option<String>,
    /// The socket the program inherited, when its labels name one.
    pub socket: Option<PathBuf>,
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

async fn list(conn: &herdr::Conn, project: &str) -> Result<Vec<Listed>, herdr::Error> {
    let reply = conn
        .call(
            "terminal.list",
            json!({"all": true, "labels": {PROJECT: project}}),
        )
        .await?;
    Ok(parse(project, &reply))
}

pub async fn reconcile(
    conn: &herdr::Conn,
    project: &str,
    agents: &[String],
) -> Result<(Vec<Listed>, Vec<Step>), herdr::Error> {
    let listed = list(conn, project).await?;
    let steps = plan(&listed, agents);
    Ok((listed, steps))
}

pub async fn for_agent(
    conn: &herdr::Conn,
    project: &str,
    agent: &str,
) -> Result<Option<Listed>, herdr::Error> {
    let mut mine = list(conn, project).await?;
    mine.retain(|t| t.agent == agent && !t.finished);
    let mut attach = None;
    for step in plan(&mine, &[agent.to_owned()]) {
        match step {
            Step::Attach(address) => attach = mine.iter().find(|t| t.address == address).cloned(),
            Step::End(_) => apply(conn, &step).await?,
            Step::Start(_) | Step::Remove(_) => {}
        }
    }
    Ok(attach)
}

pub async fn apply(conn: &herdr::Conn, step: &Step) -> Result<(), herdr::Error> {
    match step {
        Step::End(address) => {
            let _ = conn
                .call("terminal.kill", json!({"terminal": address}))
                .await;
            conn.call("terminal.rm", json!({"terminal": address}))
                .await?;
        }
        Step::Remove(address) => {
            conn.call("terminal.rm", json!({"terminal": address}))
                .await?;
        }
        Step::Attach(_) | Step::Start(_) => {}
    }
    Ok(())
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
            {"address":"t1","state":"live","labels":labels("p","a","1",None)},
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
    fn m9949_a_listed_program_names_the_socket_it_inherited() {
        let socket = Path::new("/tmp/1-roundup-7.sock");
        let reply = json!({"terminals":[
            {"address":"t1","state":"live","labels":labels("p","a","1",Some(socket))},
            {"address":"t2","state":"live","labels":labels("p","b","1",None)},
        ]});
        let listed = parse("p", &reply);
        assert_eq!(listed[0].socket.as_deref(), Some(socket));
        assert_eq!(listed[1].socket, None);
    }
}
