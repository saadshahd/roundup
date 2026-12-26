//! What a Claude Code run can really do, and whether it then waits for the person.
//! Written from the scenarios (TS1, TS5, TS7, DCL3, A7180, U8030, QC6) and from what
//! Claude Code 2.1.357 sent in recorded runs. It never reads the adapter.

use contracts::Kind;
use serde_json::{Value, json};

pub const SPIN: &str = "◐ task";
pub const STAR: &str = "✳ task";

/// What Claude Code shows beside its screen: a title, or a report where the Terminal takes one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drawn {
    Rests,
    Works,
    Asks,
}
const QUESTION: &str = "The notes are ready. Should I ship them?";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    Main,
    Helper(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Doing {
    Nothing,
    Thinking,
    /// The tool call was announced; a dialog for it may still open.
    Tool,
    /// The person allowed the tool, so it runs.
    Allowed,
    Asking,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dialog {
    StarFirst,
    RequestFirst,
    Behind,
    Question,
}

/// When the resting title lands, next to the Stop hook and the process table read after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Star {
    BeforeStop,
    BeforeRead,
    AfterRead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Act {
    Prompt,
    Message,
    PromptMidTurn,
    ToolStarts(Who),
    ToolEnds(Who),
    ToolFails(Who),
    Asks(Who, Dialog),
    Allows(Who, Dialog),
    Answers,
    Denies(Who),
    HelperStarts { hook_first: bool },
    HelpersStart,
    HelperEnds { at: usize, rests: bool },
    ShellStarts,
    ShellEnds,
    Notified,
    Stops { asking: bool, star: Star },
    Escapes,
    RoundupStops,
    ApiFails,
    Compacts,
    Clears,
    Quits,
    Crashes,
    Closed,
    DaemonReopens,
    Settles,
}

pub enum Sent {
    Hook(Value),
    Title(&'static str),
    Report(Kind),
    Processes { shells: bool },
    Delivered,
    Interrupted,
    Exit(Option<i32>),
    Stopped,
    Reopened,
}

/// A subagent's dialog refused with another behind it leaves no sign until the last one is
/// answered. Without this limit the refusals pile up and the orders never end.
const REFUSED_BEFORE_ANOTHER: usize = 2;

#[derive(Clone, Copy)]
pub struct Limits {
    pub helpers: usize,
    pub shell: bool,
    pub reopens: bool,
    pub interrupt_hook: bool,
    /// Claude Code reports over OSC 7501 and draws no title.
    pub reports: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct World {
    alive: bool,
    turn: bool,
    main: Doing,
    helpers: Vec<Doing>,
    dialogs: Vec<(Who, Dialog)>,
    shell: bool,
    owed: bool,
    closing: bool,
    drawn: Drawn,
    reports: bool,
    denied: bool,
    refused_before_another: usize,
    /// The turn was cut short; the scenarios do not say how background work then shows.
    cut_short: bool,
    /// What roundup itself did while a dialog was open that is open still.
    upset: Option<Act>,
    reopened: bool,
}

impl World {
    pub fn new(limits: Limits) -> Self {
        Self {
            alive: true,
            turn: false,
            main: Doing::Nothing,
            helpers: vec![Doing::Nothing; limits.helpers],
            dialogs: Vec::new(),
            shell: false,
            owed: false,
            closing: false,
            drawn: Drawn::Rests,
            reports: limits.reports,
            denied: false,
            refused_before_another: 0,
            cut_short: false,
            upset: None,
            reopened: !limits.reopens,
        }
    }

    pub fn awaits_person(&self) -> bool {
        self.dialog_open() || self.alive && self.closing
    }

    pub fn dialog_open(&self) -> bool {
        self.alive && !self.dialogs.is_empty()
    }

    pub fn upset(&self) -> Option<Act> {
        self.upset
    }

    pub fn works(&self) -> bool {
        self.alive
            && (self.main != Doing::Nothing
                || self.helpers.iter().any(|h| *h != Doing::Nothing)
                || self.shell
                || self.owed)
    }

    pub fn alive(&self) -> bool {
        self.alive
    }

    pub fn runs_unlike(&self, shown: Option<Kind>) -> bool {
        self.alive && !self.cut_short && self.works() != (shown == Some(Kind::Working))
    }

    pub fn sign(&self) -> Sent {
        match (self.reports, self.drawn) {
            (false, Drawn::Works) => Sent::Title(SPIN),
            (false, _) => Sent::Title(STAR),
            (true, Drawn::Works) => Sent::Report(Kind::Working),
            (true, Drawn::Asks) => Sent::Report(Kind::NeedsYou),
            (true, Drawn::Rests) => Sent::Report(Kind::Idle),
        }
    }

    pub fn spins(&self) -> bool {
        !self.reports && self.drawn == Drawn::Works
    }

    pub fn shells(&self) -> bool {
        let runs = |doing: &Doing| matches!(doing, Doing::Tool | Doing::Allowed);
        self.shell || runs(&self.main) || self.helpers.iter().any(runs)
    }

    pub fn acts(&self, limits: Limits) -> Vec<Act> {
        if !self.alive {
            return Vec::new();
        }
        let mut acts = vec![Act::Crashes, Act::Closed];
        let clear = self.dialogs.is_empty();
        if self.main != Doing::Nothing || !self.owed {
            acts.push(Act::Settles);
        }
        if !self.reopened {
            acts.push(Act::DaemonReopens);
        }
        if self.owed && matches!(self.main, Doing::Nothing | Doing::Thinking) {
            acts.push(Act::Notified);
        }
        if self.shell {
            acts.push(Act::ShellEnds);
        }
        match self.main {
            Doing::Nothing if clear => {
                acts.extend([Act::Prompt, Act::Message]);
                if !self.works() {
                    acts.extend([Act::Clears, Act::Quits]);
                }
            }
            Doing::Thinking => {
                acts.extend([Act::ApiFails, Act::Compacts]);
                for star in [Star::BeforeStop, Star::BeforeRead, Star::AfterRead] {
                    acts.extend([false, true].map(|asking| Act::Stops { asking, star }));
                }
                if self.helpers.contains(&Doing::Nothing) {
                    acts.extend([true, false].map(|hook_first| Act::HelperStarts { hook_first }));
                }
                if limits.shell && !self.shell {
                    acts.push(Act::ShellStarts);
                }
                if self.helpers.len() > 1 && self.helpers.iter().all(|h| *h == Doing::Nothing) {
                    acts.push(Act::HelpersStart);
                }
                acts.push(Act::ToolStarts(Who::Main));
                if clear {
                    acts.push(Act::Asks(Who::Main, Dialog::Question));
                }
            }
            Doing::Tool | Doing::Allowed => {
                if self.main == Doing::Tool {
                    self.may_ask(Who::Main, &mut acts);
                }
                acts.extend([Act::ToolEnds(Who::Main), Act::ToolFails(Who::Main)]);
                if clear {
                    acts.push(Act::PromptMidTurn);
                }
            }
            _ => {}
        }
        if clear && self.main != Doing::Nothing {
            acts.push(Act::Escapes);
        }
        let refusable = self.refused_before_another < REFUSED_BEFORE_ANOTHER;
        if refusable && (self.main != Doing::Nothing || !clear) {
            acts.push(Act::RoundupStops);
        }
        for (at, helper) in self.helpers.iter().enumerate() {
            match helper {
                Doing::Thinking => {
                    acts.push(Act::ToolStarts(Who::Helper(at)));
                    acts.extend([false, true].map(|rests| Act::HelperEnds { at, rests }));
                }
                Doing::Tool => {
                    self.may_ask(Who::Helper(at), &mut acts);
                    acts.push(Act::ToolEnds(Who::Helper(at)));
                }
                Doing::Allowed => acts.push(Act::ToolEnds(Who::Helper(at))),
                _ => {}
            }
        }
        if let Some((who, dialog)) = self.dialogs.first() {
            acts.push(match dialog {
                Dialog::Question => Act::Answers,
                _ => Act::Allows(*who, *dialog),
            });
            if refusable {
                acts.push(Act::Denies(*who));
            }
        }
        acts
    }

    fn may_ask(&self, who: Who, acts: &mut Vec<Act>) {
        if self.dialogs.is_empty() {
            acts.extend([Dialog::StarFirst, Dialog::RequestFirst].map(|d| Act::Asks(who, d)));
        } else {
            acts.push(Act::Asks(who, Dialog::Behind));
        }
    }

    pub fn act(&mut self, act: Act, limits: Limits) -> Vec<Sent> {
        let sent = self.plays(act, limits);
        if !self.dialog_open() {
            self.refused_before_another = 0;
        }
        let own = matches!(act, Act::RoundupStops | Act::DaemonReopens).then_some(act);
        self.upset = own.or(self.upset).filter(|_| self.dialog_open());
        sent
    }

    fn plays(&mut self, act: Act, limits: Limits) -> Vec<Sent> {
        let mut sent = Vec::new();
        match act {
            Act::Settles => {}
            Act::Message => {
                sent.push(Sent::Delivered);
                self.new_turn(&mut sent);
            }
            Act::Prompt => self.new_turn(&mut sent),
            Act::Notified => {
                self.owed = false;
                if self.main == Doing::Nothing {
                    self.new_turn(&mut sent);
                } else {
                    sent.push(self.main_hook("UserPromptSubmit"));
                }
            }
            Act::PromptMidTurn => sent.push(self.main_hook("UserPromptSubmit")),
            Act::ToolStarts(who) => {
                sent.push(self.tool_hook("PreToolUse", who, "Bash"));
                *self.doing(who) = Doing::Tool;
            }
            Act::ToolEnds(who) | Act::ToolFails(who) => {
                let event = match act {
                    Act::ToolFails(_) => "PostToolUseFailure",
                    _ => "PostToolUse",
                };
                sent.push(self.tool_hook(event, who, "Bash"));
                *self.doing(who) = Doing::Thinking;
            }
            Act::Asks(who, dialog) => self.asks(who, dialog, &mut sent),
            Act::Allows(who, _) => {
                self.dialogs.remove(0);
                *self.doing(who) = Doing::Allowed;
                self.retitle(&mut sent);
            }
            Act::Answers => {
                self.dialogs.remove(0);
                self.main = Doing::Thinking;
                self.retitle(&mut sent);
                sent.push(self.tool_hook("PostToolUse", Who::Main, "AskUserQuestion"));
            }
            Act::Denies(who) => self.denies(who, limits, &mut sent),
            Act::HelperStarts { hook_first } => self.helper_starts(hook_first, &mut sent),
            Act::HelpersStart => {
                let agent = |event| self.tool_hook(event, Who::Main, "Agent");
                sent.extend([agent("PreToolUse"), agent("PreToolUse")]);
                sent.push(helper_hook("SubagentStart", 0));
                sent.extend([agent("PostToolUse"), agent("PostToolUse")]);
                sent.push(helper_hook("SubagentStart", 1));
                self.helpers.fill(Doing::Thinking);
            }
            Act::HelperEnds { at, rests } => {
                sent.push(helper_hook("SubagentStop", at));
                self.helpers[at] = Doing::Nothing;
                self.owed = true;
                if rests {
                    self.retitle(&mut sent);
                }
            }
            Act::ShellStarts => {
                sent.push(self.tool_hook("PreToolUse", Who::Main, "Bash"));
                sent.push(self.tool_hook("PostToolUse", Who::Main, "Bash"));
                self.shell = true;
            }
            Act::ShellEnds => {
                self.shell = false;
                self.owed = true;
            }
            Act::Stops { asking, star } => {
                let text = if asking { QUESTION } else { "Done." };
                let mut hook = self.payload("Stop");
                hook["last_assistant_message"] = json!(text);
                self.ends_turn(asking, &mut sent);
                let shells = self.shells();
                let at = match star {
                    Star::BeforeStop => sent.len(),
                    Star::BeforeRead | Star::AfterRead => 0,
                };
                sent.insert(at, Sent::Hook(hook));
                let at = match star {
                    Star::AfterRead => 1,
                    Star::BeforeStop | Star::BeforeRead => sent.len(),
                };
                sent.insert(at, Sent::Processes { shells });
            }
            Act::ApiFails => {
                let mut hook = self.payload("StopFailure");
                hook["error"] = json!("server_error");
                sent.push(Sent::Hook(hook));
                self.cut_short = true;
                self.ends_turn(false, &mut sent);
            }
            Act::Escapes => self.escapes(limits, &mut sent),
            Act::RoundupStops => {
                sent.push(Sent::Interrupted);
                match self.dialogs.first() {
                    Some((who, _)) => self.denies(*who, limits, &mut sent),
                    None => self.escapes(limits, &mut sent),
                }
                let shells = self.shells();
                sent.push(Sent::Processes { shells });
            }
            Act::Compacts => {
                sent.push(session_hook("SessionStart", "source", "compact"));
                sent.push(self.main_hook("PostCompact"));
            }
            Act::Clears => {
                self.closing = false;
                let titled = !self.reports;
                sent.extend(titled.then_some(Sent::Title(SPIN)));
                sent.push(session_hook("SessionEnd", "reason", "clear"));
                sent.extend(titled.then_some(Sent::Title(STAR)));
                sent.push(session_hook("SessionStart", "source", "clear"));
            }
            Act::Quits => {
                self.alive = false;
                sent.push(session_hook("SessionEnd", "reason", "prompt_input_exit"));
                sent.push(Sent::Exit(Some(0)));
            }
            Act::Crashes => {
                self.alive = false;
                sent.push(Sent::Exit(None));
            }
            Act::Closed => {
                self.alive = false;
                sent.push(Sent::Stopped);
            }
            Act::DaemonReopens => {
                self.reopened = true;
                sent.push(Sent::Reopened);
                sent.push(self.sign());
            }
        }
        sent
    }

    fn new_turn(&mut self, sent: &mut Vec<Sent>) {
        self.turn = !self.turn;
        self.main = Doing::Thinking;
        self.closing = false;
        self.cut_short = false;
        self.retitle(sent);
        sent.push(self.main_hook("UserPromptSubmit"));
    }

    fn ends_turn(&mut self, closing: bool, sent: &mut Vec<Sent>) {
        self.main = Doing::Nothing;
        self.closing = closing;
        self.retitle(sent);
    }

    fn asks(&mut self, who: Who, dialog: Dialog, sent: &mut Vec<Sent>) {
        let tool = match dialog {
            Dialog::Question => "AskUserQuestion",
            _ => "Bash",
        };
        if dialog == Dialog::Question {
            sent.push(self.tool_hook("PreToolUse", who, tool));
        }
        let mut request = self.tool_payload("PermissionRequest", who, tool);
        request["tool_use_id"] = Value::Null;
        self.dialogs.push((who, dialog));
        *self.doing(who) = Doing::Asking;
        if dialog == Dialog::RequestFirst {
            sent.push(Sent::Hook(request));
            self.retitle(sent);
        } else {
            self.retitle(sent);
            sent.push(Sent::Hook(request));
        }
    }

    fn denies(&mut self, who: Who, limits: Limits, sent: &mut Vec<Sent>) {
        self.dialogs.remove(0);
        self.denied = !self.denied;
        if who == Who::Main {
            self.cut_short = true;
            self.ends_turn(false, sent);
            if limits.interrupt_hook {
                sent.push(self.main_hook("Interrupt"));
            }
        } else {
            *self.doing(who) = Doing::Thinking;
            self.refused_before_another += 1;
            self.retitle(sent);
        }
    }

    fn escapes(&mut self, limits: Limits, sent: &mut Vec<Sent>) {
        self.cut_short = true;
        self.ends_turn(false, sent);
        if limits.interrupt_hook {
            sent.push(self.main_hook("Interrupt"));
        }
    }

    fn helper_starts(&mut self, hook_first: bool, sent: &mut Vec<Sent>) {
        let at = self.helpers.iter().position(|h| *h == Doing::Nothing);
        let at = at.unwrap_or_default();
        self.helpers[at] = Doing::Thinking;
        sent.push(self.tool_hook("PreToolUse", Who::Main, "Agent"));
        let mut pair = [
            helper_hook("SubagentStart", at),
            self.tool_hook("PostToolUse", Who::Main, "Agent"),
        ];
        if !hook_first {
            pair.reverse();
        }
        sent.extend(pair);
    }

    fn doing(&mut self, who: Who) -> &mut Doing {
        match who {
            Who::Main => &mut self.main,
            Who::Helper(at) => &mut self.helpers[at],
        }
    }

    fn retitle(&mut self, sent: &mut Vec<Sent>) {
        let busy = self.main != Doing::Nothing
            || self.helpers.iter().any(|h| *h != Doing::Nothing)
            || self.reports && self.shell;
        let drawn = match (self.dialogs.is_empty(), busy) {
            (false, _) => Drawn::Asks,
            (true, true) => Drawn::Works,
            (true, false) => Drawn::Rests,
        };
        let was = std::mem::replace(&mut self.drawn, drawn);
        let spun = |drawn| drawn == Drawn::Works;
        if was != drawn && (self.reports || spun(was) != spun(drawn)) {
            sent.push(self.sign());
        }
    }

    fn payload(&self, event: &str) -> Value {
        json!({"hook_event_name": event, "prompt_id": format!("turn-{}", u8::from(self.turn))})
    }

    fn main_hook(&self, event: &str) -> Sent {
        Sent::Hook(self.payload(event))
    }

    fn tool_payload(&self, event: &str, who: Who, tool: &str) -> Value {
        let mut payload = self.payload(event);
        payload["tool_name"] = json!(tool);
        payload["tool_use_id"] = json!(format!("{who:?}-{}", u8::from(self.denied)));
        if let Who::Helper(at) = who {
            payload["agent_id"] = json!(format!("helper-{at}"));
        }
        payload
    }

    fn tool_hook(&self, event: &str, who: Who, tool: &str) -> Sent {
        Sent::Hook(self.tool_payload(event, who, tool))
    }
}

fn helper_hook(event: &str, at: usize) -> Sent {
    Sent::Hook(json!({"hook_event_name": event, "agent_id": format!("helper-{at}")}))
}

fn session_hook(event: &str, field: &str, value: &str) -> Sent {
    Sent::Hook(json!({"hook_event_name": event, field: value}))
}
