use crate::daemon;
#[allow(unused_imports)]
use serde_json::{Value, json};

pub const REPORTER: &str = include_str!("reporter.py");

pub struct Evidence {
    pub project: daemon::Project,
    pub client: rpc::Client,
    pub report: Value,
    pub request: Value,
    pub bad: Value,
    pub effects: Value,
    pub logs: tempfile::TempDir,
    pub home: Value,
}

impl Evidence {
    pub async fn start() -> Self {
        Self::with("").await
    }

    pub async fn with(mode: &str) -> Self {
        let logs = tempfile::tempdir().unwrap();
        let child = json!([
            "python3",
            "-c",
            REPORTER,
            env!("CARGO_BIN_EXE_rup"),
            logs.path().join("report"),
            mode
        ])
        .to_string();
        let launches = logs.path().join("launches");
        let prompts = logs.path().join("prompts");
        let project = daemon::start(&[
            ("FAKE_CLAUDE_NO_TRANSCRIPT", "1"),
            ("FAKE_CLAUDE_CHILD_PROCESS", &child),
            ("FAKE_CLAUDE_LAUNCH_LOG", launches.to_str().unwrap()),
            ("FAKE_CLAUDE_PROMPT_LOG", prompts.to_str().unwrap()),
        ]);
        let mut client = project.subscribed().await;
        let home = client
            .request("rail.createWorkstream", json!({"name":"Original"}))
            .await
            .unwrap()["id"]
            .clone();
        let node = client.request("agent.spawn",json!({"cwd":project.dir.path(),"parent":home,"name":"Login","order":{"kind":"work","ask":"Fix login","done":"Login passes","limits":["No deployment"]}})).await.unwrap();
        daemon::next(&mut client, |event| match event {
            contracts::EventData::MessageDelivered(m) if m.body == "evidence-ready" => Some(()),
            _ => None,
        })
        .await;
        while client
            .request("message.list", json!({}))
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["status"] == "pending")
        {
            daemon::next(&mut client, |event| match event {
                contracts::EventData::MessageDelivered(_)
                | contracts::EventData::MessageDropped(_) => Some(()),
                _ => None,
            })
            .await;
        }
        let data: Value =
            serde_json::from_slice(&std::fs::read(logs.path().join("report")).unwrap()).unwrap();
        assert_eq!(data["report"]["attempt"], node["attempt"]);
        Self {
            project,
            client,
            report: data["report"].clone(),
            request: data["request"].clone(),
            bad: data["bad"].clone(),
            effects: data["effects"].clone(),
            logs,
            home,
        }
    }

    pub fn query(&self) -> Value {
        json!({"project":self.project.dir.path(),"id":self.report["request"]["id"]})
    }
    pub async fn progress(&self) -> Value {
        daemon::poll_until("arrival observations", async || {
            let progress = self
                .client
                .request("message.progress", {
                    let mut query = self.query();
                    query["order"] = true.into();
                    query
                })
                .await
                .unwrap();
            progress["results"]
                .as_array()
                .unwrap()
                .iter()
                .all(|r| !r["observations"].as_array().unwrap().is_empty())
                .then_some(progress)
        })
        .await
    }
}

impl Evidence {
    pub fn instruction(&self, progress: &Value) -> Value {
        progress["instructions"]["revisions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["revision"] == self.report["instruction_revision"])
            .unwrap()
            .clone()
    }
    pub async fn reconcile(&self) -> Value {
        self.client
            .request("message.reconcileWork", self.query())
            .await
            .unwrap()
    }
    pub async fn resume(&self, request: &str) -> Result<Value, rpc::RpcError> {
        let mut q = self.query();
        q["request"] = json!(request);
        self.client.request("message.resumeWork", q).await
    }
    pub async fn messages(&self) -> Vec<Value> {
        self.client
            .request("message.list", json!({}))
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .clone()
    }
    pub fn log(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.logs.path().join(name)).unwrap_or_default()
    }
    pub fn fake_env(&self) -> Vec<(&'static str, String)> {
        ["launches", "prompts"]
            .map(|n| {
                (
                    if n == "launches" {
                        "FAKE_CLAUDE_LAUNCH_LOG"
                    } else {
                        "FAKE_CLAUDE_PROMPT_LOG"
                    },
                    self.logs.path().join(n).to_str().unwrap().to_string(),
                )
            })
            .into_iter()
            .chain([("FAKE_CLAUDE_NO_TRANSCRIPT", "1".to_string())])
            .collect()
    }
    pub fn reopen(&mut self) {
        let env = self.fake_env();
        let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
        self.project.restart(&env);
    }
}

pub fn successor<'a>(messages: &'a [Value], decision: &Value) -> &'a Value {
    messages
        .iter()
        .find(|m| m["id"] == decision["decision"]["message"])
        .expect("the decision's Message exists")
}
