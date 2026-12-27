//! The model behind each pretend agent program: it reads what the program gives it, and orders, reports and looks things
//! up through roundup's tools. What a program does around that is in the program's own file.

use crate::ledger::{Answer, Kind, OrderId};
use crate::process::Process;
use crate::stage::Bytes;
use crate::town::{Act, Town};
use crate::trace::{Note, plain};
use crate::user::YOU;
use futures::channel::oneshot;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

/// How long a model waits for a tool of an MCP server.
const TOOL: Duration = Duration::from_secs(120);
/// What `rup mcp` writes when the call may have been carried out though no answer came.
const UNKNOWN: [&str; 3] = [
    "may still finish",
    "may have been applied",
    "may have run the call",
];

/// A tool that the model uses.
pub struct Use {
    pub id: u64,
    pub tool: Tool,
    pub input: Value,
}

pub enum Tool {
    Shell,
    /// One of roundup's, by its name there.
    Roundup(String),
}

/// What a program does before and after its model uses a tool; what that adds to the context, the model acts on.
pub trait Hands {
    async fn before(&self, used: &Use) -> Vec<Act>;
    async fn after(&self, used: &Use, response: Value) -> Vec<Act>;
}

/// What a turn leaves behind when it ends.
pub struct Turn {
    /// The last words of the model.
    pub words: String,
    report: Option<OrderId>,
}

impl Turn {
    pub fn new() -> Self {
        Self {
            words: "Done.".to_owned(),
            report: None,
        }
    }
}

pub struct Model {
    pub town: Rc<Town>,
    pub agent: String,
    pub process: Process,
    /// How this agent is to call `message_report`, as its first prompt or its brief said.
    report_form: RefCell<Option<Value>>,
    /// The number of the question that it read last.
    asked: Cell<Option<u64>>,
    mcp: RefCell<Option<Bytes>>,
    calls: RefCell<BTreeMap<u64, oneshot::Sender<Value>>>,
}

impl Model {
    pub fn new(town: Rc<Town>, agent: String, process: Process) -> Self {
        Self {
            town,
            agent,
            process,
            report_form: RefCell::default(),
            asked: Cell::default(),
            mcp: RefCell::default(),
            calls: RefCell::default(),
        }
    }

    /// Whether a thing happens that happens so often, in percent.
    pub fn chance(&self, percent: u64) -> bool {
        self.process.stage.chance(percent)
    }

    /// Runs a hook command and takes the JSON that it prints. Now and then the machine is too busy for it, so that the
    /// program gives up on it.
    pub async fn hook(
        &self,
        command: &str,
        limit: u64,
        env: &Value,
        payload: String,
    ) -> Option<Value> {
        let late = format!("sleep {}; {command}", limit + 1);
        let command = if self.chance(self.town.habits.late_hook) {
            &late
        } else {
            command
        };
        let argv = ["sh", "-c", command];
        let limit = Duration::from_secs(limit);
        let printed = self.process.ask(&argv, env, payload, limit).await?;
        serde_json::from_slice(&printed).ok()
    }

    /// Now and then a program dies in the middle of its work.
    pub async fn may_die(&self) {
        if self.chance(self.town.habits.dies_in_turn) {
            let name = self.town.name(&self.agent);
            self.town
                .tell(Note::new(&name, "crashes in the middle of its work"));
            self.process.leave(1).await;
        }
    }

    fn learn_form(&self, text: &str) {
        const CALL: &str = "call `message_report` with ";
        if let Some(at) = text.find(CALL) {
            let form = serde_json::Deserializer::from_str(&text[at + CALL.len()..])
                .into_iter()
                .next();
            *self.report_form.borrow_mut() = Some(
                form.expect("a form")
                    .expect("the form that the Brief shows is JSON"),
            );
        }
    }

    /// The model has instructions beside its prompts, which carry no order.
    pub fn instruct(&self, text: &str) {
        self.learn_form(text);
    }

    /// The model reads a text: which acts follow from it, and how it is to report.
    pub fn read(&self, way: &'static str, text: &str) -> Vec<Act> {
        self.learn_form(text);
        const REPLY: &str = "answer with replyTo: ";
        if let Some(at) = text.rfind(REPLY) {
            let number = text[at + REPLY.len()..].split(']').next();
            let number = number.and_then(|number| number.parse().ok());
            self.asked
                .set(Some(number.expect("the number of a question")));
        }
        const NOTE: &str = "create or rewrite Pad `";
        let note = text.find(NOTE).map(|at| &text[at + NOTE.len()..]);
        let note = note.and_then(|rest| rest.split('`').next());
        // An update on an agent quotes its last words, which may be the order that it gave or got; only a report counts.
        let quotes = ["from-name=\"rupd\"", "[from rupd"]
            .iter()
            .any(|sign| text.contains(sign));
        let is_quote = |line: &&str| quotes && line.starts_with("  last: ");
        let (quoted, told): (Vec<&str>, Vec<&str>) = text.split_inclusive('\n').partition(is_quote);
        self.town.hear(&self.agent, way, &quoted.concat());
        let mut acts = self.town.reach(&self.agent, way, &told.concat());
        acts.extend(note.map(|name| Act::WriteNote(name.to_owned())));
        let at_rest = ["[settled]", "[stopped]", "[wake]", " is idle ", " is done "];
        if quotes && at_rest.iter().any(|sign| text.contains(sign)) {
            acts.push(Act::ReadReports);
        }
        if quotes && text.contains("[cut]") {
            acts.push(Act::ReadWhole);
        }
        acts
    }

    /// Ends the model's work for this turn; its parent hears of its report from now on.
    pub fn end(&self, turn: &mut Turn) {
        self.town.is_active(&self.agent);
        if let Some(id) = turn.report.take() {
            self.town.ledger.borrow_mut().end_turn_on(id);
        }
    }

    pub async fn act(&self, hands: &impl Hands, turn: &mut Turn, act: Act) -> Vec<Act> {
        let me = self.town.name(&self.agent);
        self.town.is_active(&self.agent);
        let mut more = Vec::new();
        match act {
            Act::Work(from, to) => {
                let used = Use {
                    id: self.process.number(),
                    tool: Tool::Shell,
                    input: json!({"command": "make"}),
                };
                more.extend(hands.before(&used).await);
                self.process.stage.pause(from * 1000..to * 1000).await;
                self.town.is_active(&self.agent);
                more.extend(hands.after(&used, json!({"stdout": "ok"})).await);
            }
            Act::Spawn { name, text, then } => {
                let id = self.town.give(&me, &name, Kind::First, &text, then);
                let title = format!("Work for {name}");
                let order = json!({"kind": "work", "title": title, "ask": title, "done": "It is done.", "limits": []});
                let mut call = json!({"prompt": text, "order": order, "role": "job", "name": name});
                self.town.team.ask(&name, &mut call);
                self.order(hands, &mut more, id, "agent_spawn", call).await;
            }
            Act::HandOver { name, text, then } => {
                let plan = json!({"name": format!("plan for {name}"), "text": "The plan."});
                self.tool(hands, &mut more, "pad_create", plan.clone())
                    .await;
                let id = self.town.give(&me, &name, Kind::First, &text, then);
                self.town.ledger.borrow_mut().orders[id].takes_place = true;
                let order = json!({"kind": "work", "title": name, "ask": text, "done": "It is done.", "limits": []});
                let call = json!({"order": order, "pad": plan["name"]});
                self.order(hands, &mut more, id, "agent_handoff", call)
                    .await;
            }
            Act::WriteNote(pad) => {
                let text = "# Stopped at\nThe middle.\n# Next step\nThe rest.\n# Open questions\n# Decisions\n";
                let note = json!({"name": pad, "text": text});
                let answer = self
                    .tool(hands, &mut more, "pad_create", note.clone())
                    .await;
                if let Answer::Refused(_) = answer {
                    self.tool(hands, &mut more, "pad_write", note).await;
                }
            }
            Act::Tell {
                to,
                kind,
                text,
                then,
            } => {
                let id = self.town.give(&me, &to, kind, &text, then);
                let word = if kind == Kind::Question {
                    "question"
                } else {
                    "note"
                };
                let mut call = json!({"to": address(&to), "kind": word, "body": text});
                if kind == Kind::Urgent {
                    call["urgent"] = true.into();
                }
                self.order(hands, &mut more, id, "message_send", call).await;
            }
            Act::Answer { to, text } => {
                let id = self.town.give(&me, &to, Kind::Answer, &text, Vec::new());
                let asked = self.asked.get().expect("it read a question");
                let call =
                    json!({"to": address(&to), "kind": "note", "body": text, "replyTo": asked});
                self.order(hands, &mut more, id, "message_send", call).await;
            }
            Act::Wake { wait, then } => {
                let id = self.town.give(&me, &me, Kind::Wake, &wait.words(), then);
                let call = json!({"ids": wait.names, "any": wait.any, "within": wait.minutes});
                self.town.ledger.borrow_mut().orders[id].wait = Some(wait);
                self.order(hands, &mut more, id, "agent_wake", call).await;
            }
            Act::Report(text) => {
                if let Some(parent) = self.town.parent(&self.agent) {
                    let id = self
                        .town
                        .give(&me, &parent, Kind::Report, &text, Vec::new());
                    turn.report = Some(id);
                    let form = self.report_form.borrow_mut().take();
                    if let Some(mut form) = form {
                        form["result"] = text.clone().into();
                        form["next"] = "".into();
                        form["target"] = json!({"id": "the page", "revision": "1"});
                        form["check"]["source"] = "the page".into();
                        self.order(hands, &mut more, id, "message_report", form)
                            .await;
                    }
                }
                turn.words = text;
            }
            Act::ReadWhole => {
                let mine = json!({"to": self.agent, "status": "delivered"});
                if let Answer::Accepted(notes) =
                    self.tool(hands, &mut more, "message_list", mine).await
                {
                    for note in notes.as_array().into_iter().flatten() {
                        let whole = note["body"].as_str().unwrap_or_default();
                        let last = whole.lines().filter(|line| line.starts_with("  last: "));
                        let last = last.collect::<String>();
                        self.town.hear(&self.agent, "as a note it looked up", &last);
                    }
                }
            }
            Act::ReadReports => {
                for child in self.town.children(&me) {
                    let child = json!({"id": self.town.id(&child)});
                    if let Answer::Accepted(progress) =
                        self.tool(hands, &mut more, "message_progress", child).await
                    {
                        // The rest of the answer quotes the child's orders, which are not for this agent.
                        for result in progress["results"].as_array().into_iter().flatten() {
                            let told = result["report"]["request"]["result"]
                                .as_str()
                                .unwrap_or_default();
                            self.town
                                .hear(&self.agent, "as a result it looked up", told);
                        }
                    }
                }
            }
        }
        more
    }

    /// Gives an order through roundup's tools, and gives it again only after looking whether the first one is there.
    async fn order(
        &self,
        hands: &impl Hands,
        more: &mut Vec<Act>,
        id: OrderId,
        tool: &str,
        mut arguments: Value,
    ) {
        let me = self.town.name(&self.agent);
        for attempt in 0..3 {
            if attempt > 0 {
                self.process.stage.pause(3000..8000).await;
                if self.is_known(hands, more, tool, &arguments).await != Some(false) {
                    return;
                }
                self.town.ledger.borrow_mut().give_again(id);
                self.town
                    .tell(Note::new(&me, "gives it again, because it did not arrive").order(id));
            }
            let answer = self.tool(hands, more, tool, arguments.clone()).await;
            let heard = match &answer {
                Answer::Accepted(reply) => {
                    if let (Some(id), Some(name)) =
                        (reply["id"].as_str(), arguments["name"].as_str())
                    {
                        self.town.christen(id, name);
                    }
                    "roundup says yes".to_owned()
                }
                Answer::Refused(why) => format!("roundup says no: {}", plain(why)),
                Answer::Unknown(why) => format!("gets no answer: {}", plain(why)),
                Answer::Waiting => unreachable!("a tool gives an answer"),
            };
            self.town.tell(Note::new(&me, heard).order(id));
            let sure = matches!(answer, Answer::Accepted(_));
            let mut final_no = matches!(&answer, Answer::Refused(why) if !why.contains("not sent"));
            // A refusal that names the right number is one that a model corrects.
            if let Answer::Refused(why) = &answer
                && let Some((_, rest)) = why.split_once("expected delivery ")
            {
                let number = rest.split(|letter: char| !letter.is_ascii_digit()).next();
                arguments["delivery"] = number.into();
                final_no = false;
            }
            self.town.answer(id, answer);
            if sure || final_no {
                return;
            }
        }
    }

    /// Whether roundup shows the order; nothing when it cannot be asked.
    async fn is_known(
        &self,
        hands: &impl Hands,
        more: &mut Vec<Act>,
        tool: &str,
        arguments: &Value,
    ) -> Option<bool> {
        let (list, field, wanted) = match tool {
            // A report carries its key, and a wake asked for again is the same one: giving it again is the way to ask.
            "message_report" | "agent_wake" => return Some(false),
            "agent_spawn" => ("rail_tree", "name", &arguments["name"]),
            "agent_handoff" => ("rail_tree", "title", &arguments["order"]["title"]),
            _ => ("message_list", "body", &arguments["body"]),
        };
        match self.tool(hands, more, list, json!({})).await {
            Answer::Accepted(reply) => Some(contains(&reply, field, wanted)),
            _ => None,
        }
    }

    async fn tool(
        &self,
        hands: &impl Hands,
        more: &mut Vec<Act>,
        name: &str,
        arguments: Value,
    ) -> Answer {
        let used = Use {
            id: self.process.number(),
            tool: Tool::Roundup(name.to_owned()),
            input: arguments,
        };
        more.extend(hands.before(&used).await);
        if self.mcp.borrow().is_none() {
            return Answer::Refused("its roundup tools did not start".to_owned());
        }
        let answer = match self
            .request("tools/call", json!({"name": name, "arguments": used.input}))
            .await
        {
            None => Answer::Unknown("the tool did not answer".to_owned()),
            Some(reply) => {
                let text = reply["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                if reply["result"]["isError"] == true || reply.get("error").is_some() {
                    if UNKNOWN.iter().any(|sign| text.contains(sign)) {
                        Answer::Unknown(text)
                    } else {
                        Answer::Refused(text)
                    }
                } else {
                    Answer::Accepted(serde_json::from_str(&text).unwrap_or(Value::String(text)))
                }
            }
        };
        let told = json!({"text": format!("{answer:?}")});
        more.extend(hands.after(&used, told).await);
        answer
    }

    async fn request(&self, method: &str, params: Value) -> Option<Value> {
        let id = self.process.number();
        let (tell, told) = oneshot::channel();
        self.calls.borrow_mut().insert(id, tell);
        let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.mcp
            .borrow()
            .as_ref()?
            .unbounded_send(format!("{line}\n").into_bytes())
            .ok()?;
        self.process.stage.within(TOOL, told).await?.ok()
    }

    /// Keeps roundup's MCP server running and gives its answers to those who wait.
    pub async fn serve_tools(&self, argv: &[&str], env: &Value, client: Value) {
        let Some(child) = self.process.start(argv, env).await else {
            return;
        };
        let mut output = child.output;
        *self.mcp.borrow_mut() = Some(child.input);
        let hears = async {
            while let Some(line) = output.next().await {
                let message: Value =
                    serde_json::from_slice(&line).expect("an MCP server speaks JSON");
                if let Some(tell) = message["id"]
                    .as_u64()
                    .and_then(|id| self.calls.borrow_mut().remove(&id))
                {
                    drop(tell.send(message));
                }
            }
            self.calls.borrow_mut().clear();
            *self.mcp.borrow_mut() = None;
        };
        let greets = async {
            let hello =
                json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": client});
            self.request("initialize", hello).await;
            if let Some(out) = &*self.mcp.borrow() {
                let line = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
                drop(out.unbounded_send(format!("{line}\n").into_bytes()));
            }
            self.request("tools/list", json!({})).await;
        };
        futures::join!(hears, greets);
        futures::future::pending::<()>().await;
    }
}

pub fn contains(value: &Value, field: &str, wanted: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            fields.get(field) == Some(wanted)
                || fields.values().any(|value| contains(value, field, wanted))
        }
        Value::Array(items) => items.iter().any(|value| contains(value, field, wanted)),
        _ => false,
    }
}

/// How the tools call someone.
fn address(name: &str) -> &str {
    if name == YOU { "you" } else { name }
}
