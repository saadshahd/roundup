use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use std::collections::BTreeMap;

pub use crate::extension_board::*;
pub use crate::extension_frame::*;
pub use crate::extension_pr::*;
pub use crate::extension_settings::*;
pub use crate::extension_stall::*;

pub const MAX_NOTE: u32 = 80;

pub const MAX_LABEL: u32 = 200;

pub const MAX_INPUT: u32 = 4000;

pub const COMPONENTS: [&str; 35] = [
    "stack",
    "heading",
    "text",
    "row",
    "chip",
    "button",
    "input",
    "wait-row",
    "step-track",
    "decision-head",
    "fact-row",
    "value-chip",
    "choice-row",
    "error-excerpt",
    "action-bar",
    "history-fold",
    "sentence",
    "statechart",
    "columns",
    "card",
    "sheet",
    "header",
    "segments",
    "list",
    "list-row",
    "key-hints",
    "path",
    "split",
    "facts",
    "fold",
    "details",
    "select",
    "toggle",
    "text-area",
    "progress",
];

pub const MAX_TEXT_AREA: u32 = 8000;

pub const MAX_EXCERPT: u32 = 4000;

pub const MAX_STEPS: u32 = 12;
pub const MAX_OUTCOMES: u32 = 40;

pub const MAX_CHART_STATES: u32 = 40;
pub const MAX_CHART_ARROWS: u32 = 160;

pub const MAX_RECENT: u32 = 3;

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    Type,
    JsonSchema,
)]
#[schemars(
    description = "What an Extension declares it uses (`uses`) and roundup states it offers (`hello`)."
)]
pub enum Capability {
    #[serde(rename = "panel")]
    Panel,
    #[serde(rename = "service")]
    Service,
    #[serde(rename = "agents.place")]
    AgentsPlace,
    #[serde(rename = "agents.settings")]
    AgentsSettings,
    #[schemars(description = "EP19, EP21: an Ask the owner sent to the Extension's Mode.")]
    #[serde(rename = "asks")]
    Asks,
    #[schemars(
        description = "HU3: a Todo's owner may be the Extension's own stdio Actor, which holds it on a lease."
    )]
    #[serde(rename = "todos.own")]
    TodosOwn,
    #[schemars(
        description = "HU26: `github.prCreate`, `github.branchRules` and `github.prAutoMerge`, through the owner's `gh`."
    )]
    #[serde(rename = "github")]
    Github,
    #[schemars(
        description = "HU13: `$.ci.start` and `$.ci.stop`, which start, answer and cancel a Todo's CI run through the owner's `gh`."
    )]
    #[serde(rename = "ci")]
    Ci,
    #[schemars(
        description = "ED1: the Extension answers the Daemon's typed questions with `decided`; it sets no Kind, Weight, order or alert."
    )]
    #[serde(rename = "decide")]
    Decide,
    #[schemars(
        description = "HU200: `history.read`, which lists the Project's past asks from Claude Code; no message text leaves the Daemon."
    )]
    #[serde(rename = "history")]
    History,
    #[schemars(
        description = "XM15: the Extension runs the `command` setting the user wrote; until granted, `$.settings` hands it no command."
    )]
    #[serde(rename = "run")]
    Run,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "EP5: what one Extension folder asked (`uses`), what the Daemon granted it and what waits for the owner."
)]
pub struct ExtensionCapabilities {
    pub dir: String,
    pub name: String,
    pub asked: Vec<Capability>,
    pub granted: Vec<Capability>,
    pub waiting: Vec<Capability>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "`extension.approve`'s params: what the owner's prompt showed, which must still be what the\nfolder's manifest says."
)]
pub struct ApproveParams {
    pub dir: String,
    pub name: String,
    pub uses: Vec<Capability>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU61: one entry of a manifest's `commands`: `rup <extension> <name>` runs the action\n`<extension>.<name>` with these arguments."
)]
pub struct CommandDecl {
    pub name: String,
    pub summary: String,
    #[serde(default)]
    pub args: Vec<crate::action::ActionArg>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "EP9: what the App sends when the owner presses a button: the render it drew, the element and\nthe values of the panel's inputs. The action and its arguments are never the App's to send."
)]
pub struct PanelClick {
    pub render: String,
    pub element: String,
    #[serde(default)]
    #[specta(type = BTreeMap<String, specta_typescript::Unknown>)]
    pub inputs: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "EP8: what the App reads to draw one Extension's panel.")]
pub struct PanelRead {
    pub dir: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "EP8: the panel an Extension shows now, if any, and its latest `health` note."
)]
pub struct CurrentPanel {
    pub dir: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub render: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub panel: Option<Panel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub health: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "How a chip reads.")]
pub enum Tone {
    Neutral,
    Waiting,
    Fault,
    #[schemars(description = "EP24: landed, drawn green.")]
    Pass,
    #[schemars(description = "EP24: waiting for no one, drawn grey.")]
    Quiet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(
    description = "EPC8068b: the closed, add-only list of icons a panel names; roundup draws each one."
)]
pub enum Icon {
    ScanEye,
    ListChecks,
    FileDiff,
    MessageSquareText,
    Scale,
    SquareTerminal,
    File,
    TriangleAlert,
    Gauge,
    History,
    MessageCircleQuestion,
    Split,
    Search,
    FlaskConical,
    CircleCheck,
    CircleX,
    Contrast,
    RotateCcw,
    MessageSquareDiff,
    SquarePen,
    SquareStop,
    GitPullRequest,
    Wrench,
    #[schemars(description = "EP24")]
    LoaderCircle,
    #[schemars(description = "EP24")]
    Clock,
    #[schemars(description = "EP24")]
    Hourglass,
    #[schemars(description = "EP34")]
    CircleStop,
    #[schemars(description = "EP34")]
    X,
    #[schemars(description = "EP34")]
    Diff,
    #[schemars(description = "EP34")]
    MessageCircle,
    #[schemars(description = "EP34")]
    ScrollText,
    #[schemars(description = "EP34")]
    #[serde(rename = "undo-2")]
    Undo2,
    #[schemars(description = "EP45")]
    Play,
    #[schemars(description = "EP45")]
    ArrowRight,
    #[schemars(description = "EP45")]
    ArrowUpToLine,
    #[schemars(description = "EP45")]
    ArrowUpRight,
    #[schemars(description = "EP45")]
    RefreshCw,
    #[schemars(description = "EP45")]
    Sparkles,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "EPC8068a: how a fact or a run ended.")]
pub enum Glyph {
    Pass,
    Fail,
    Partial,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "EPC8068a: how a value or a step reads.")]
pub enum Shade {
    Text,
    Amber,
    Red,
    Accent,
    Green,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "EPC8068a: the run that settled a `choice-row`.")]
pub enum Settling {
    Find,
    Spike,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What a button does when the user presses it: the Extension's action `name` with `args`."
)]
pub struct PanelAction {
    #[schemars(length(max = 200))]
    pub name: String,
    #[serde(default)]
    #[specta(type = BTreeMap<String, specta_typescript::Unknown>)]
    pub args: Value,
    #[schemars(
        description = "EP20: the press opens the Ask bar on the item and sends nothing; `name` is then `ask`."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub ask: Option<AskAction>,
    #[schemars(
        description = "HU7: the press answers the open question of `todo` with `choice` through the App's `todo.answer` and sends nothing; `name` is then `answer`."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub answer: Option<AnswerAction>,
    #[schemars(
        description = "HU105: the press opens the Agent's view through the App and sends nothing; `name` is then `open`."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub open: Option<OpenAction>,
    #[schemars(
        description = "EP32: the id of a `sheet` element the press opens; nothing is sent until the sheet's send."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub sheet: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "EP24: one part of a `sentence`: its `text`, in `tone` when it has one, and, with `link`, a press that\nchooses the `wait-row` that id names."
)]
pub struct SentencePart {
    #[schemars(length(max = 200))]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub tone: Option<Shade>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub link: Option<String>,
    #[schemars(description = "EP29: the part is drawn in the mono face.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub mono: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
#[schemars(
    description = "One element of a `Panel`: plain text only, no markup, link or image. Children name other\nelements by id."
)]
pub enum Element {
    Stack {
        #[serde(default)]
        children: Vec<String>,
    },
    #[schemars(
        description = "HU216: two sides at once, a left and a right; a narrow panel shows one with a way back, as a list and its detail."
    )]
    Split {
        #[serde(default)]
        left: Vec<String>,
        #[serde(default)]
        right: Vec<String>,
    },
    Heading {
        #[schemars(length(max = 200))]
        text: String,
        #[schemars(
            description = "EP24: the line's ink; with one, the heading is drawn as the panel's first line."
        )]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        tone: Option<Shade>,
    },
    Text {
        #[schemars(length(max = 200))]
        text: String,
        #[schemars(description = "HU202: drawn in the quiet ink.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        quiet: Option<bool>,
        #[schemars(description = "HU202: drawn in the colour of an error.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        error: Option<bool>,
        #[schemars(description = "HU202: one Issue or PR the text names, opened in the browser.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        link: Option<PathLink>,
    },
    Row {
        #[schemars(length(max = 200))]
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        #[schemars(length(max = 200))]
        since: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        chip: Option<String>,
        #[serde(default)]
        children: Vec<String>,
    },
    Chip {
        #[schemars(length(max = 200))]
        text: String,
        tone: Tone,
    },
    Button {
        #[schemars(length(max = 200))]
        label: String,
        action: PanelAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        icon: Option<Icon>,
        #[schemars(
            description = "EP43: the one capital letter that presses the button while the panel has the keys."
        )]
        #[schemars(length(max = 1))]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        key: Option<String>,
        #[schemars(description = "HU202: the button is off and sends nothing.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        off: Option<bool>,
        #[schemars(description = "HU202: the button wears the main look.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        main: Option<bool>,
        #[schemars(
            description = "HU217: the button is drawn as a left-aligned row, with a line under its label and a word at its right."
        )]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        row: Option<ButtonRow>,
    },
    Input {
        #[schemars(length(max = 200))]
        label: String,
        #[schemars(length(max = 200))]
        name: String,
        #[schemars(description = "EP32: what the Extension fills the field with.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        #[schemars(length(max = 200))]
        value: Option<String>,
        #[schemars(description = "EP32: the field holds code, drawn in the mono face.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        mono: Option<bool>,
        #[schemars(
            description = "HU209: with an action, losing focus sends one click with the text in `inputs` under `name`; without one the text waits for the next button."
        )]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        action: Option<PanelAction>,
    },
    #[schemars(
        description = "EP30: titled columns side by side, each a stack of cards; the App counts the cards."
    )]
    Columns {
        #[schemars(length(max = 12))]
        columns: Vec<Column>,
        #[schemars(
            description = "EP33: the action a card dropped on another column sends, with the card and column ids."
        )]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        drop: Option<PanelAction>,
        #[schemars(
            description = "EP41: what the columns leave out, as counts in a narrow column beside them."
        )]
        #[schemars(length(max = 6))]
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[specta(optional)]
        aside: Vec<Tally>,
    },
    #[schemars(
        description = "EP30: a card of a column: a title of at most two lines and a fixed row of slots."
    )]
    Card {
        #[schemars(length(max = 200))]
        title: String,
        #[schemars(length(max = 6))]
        slots: Vec<Slot>,
        #[schemars(description = "EP31: the context menu of the card.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        menu: Option<Vec<MenuItem>>,
        #[schemars(description = "EP44: what Space shows of the item.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        peek: Option<Peek>,
    },
    #[schemars(
        description = "EP32: a confirm sheet: a title, the `input` elements it edits and the send action."
    )]
    Sheet {
        #[schemars(length(max = 200))]
        title: String,
        #[schemars(length(max = 12))]
        fields: Vec<String>,
        send: SheetSend,
    },
    #[schemars(
        description = "EP40: one line that never wraps: a mark, a title, a note, then controls after the note and at the line's end. As the first child of the root it stays in place while the panel scrolls."
    )]
    Header {
        #[schemars(description = "One or two letters on a tile, naming the source.")]
        #[schemars(length(max = 2))]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        mark: Option<String>,
        #[schemars(length(max = 200))]
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        count: Option<u32>,
        #[schemars(length(max = 200))]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        note: Option<String>,
        #[schemars(description = "The ids of `segments` and `button` elements after the note.")]
        #[schemars(length(max = 6))]
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[specta(optional)]
        start: Vec<String>,
        #[schemars(description = "The ids of `segments` and `button` elements at the line's end.")]
        #[schemars(length(max = 6))]
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[specta(optional)]
        end: Vec<String>,
    },
    #[schemars(description = "EP40: a switch of which one segment is on.")]
    Segments {
        #[schemars(length(max = 200))]
        label: String,
        #[schemars(description = "The id of the segment that is on; empty when none is (HU202).")]
        #[schemars(length(max = 200))]
        value: String,
        #[schemars(description = "HU202: the whole is off and sends nothing.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        off: Option<bool>,
        #[schemars(description = "EP43: the capital letter that turns the next segment on.")]
        #[schemars(length(max = 1))]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        key: Option<String>,
        #[schemars(length(max = 6))]
        segments: Vec<Segment>,
    },
    #[schemars(description = "EP42: `list-row` elements one under the other.")]
    List {
        #[schemars(length(max = 200))]
        label: String,
        children: Vec<String>,
    },
    #[schemars(
        description = "EP42: one line of a `list`: a tick box, an id, a title and slots, each in a column of its own."
    )]
    ListRow {
        #[schemars(length(max = 200))]
        title: String,
        #[schemars(description = "The row's id, drawn before the title.")]
        #[schemars(length(max = 200))]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        id: Option<String>,
        #[schemars(length(max = 6))]
        slots: Vec<Slot>,
        #[schemars(
            description = "Whether the row is ticked, and what ticking it sends; X ticks it too."
        )]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        tick: Option<Tick>,
        #[schemars(description = "EP31: the context menu of the row.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        menu: Option<Vec<MenuItem>>,
        #[schemars(description = "EP44: what Space shows of the item.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        peek: Option<Peek>,
    },
    #[schemars(
        description = "HU154: the steps of a run in order, each with a mark, a name, a link, what stands at the right, a note and an action."
    )]
    Path {
        #[schemars(length(max = 24))]
        steps: Vec<PathStep>,
        #[schemars(
            description = "HU217: draw the steps as hollow circles and ticks joined by a line, with the time or who at the right edge."
        )]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        joined: Option<bool>,
    },
    #[schemars(description = "HU154: rows of a label and a value, each with an age and a tone.")]
    Facts {
        #[schemars(length(max = 12))]
        rows: Vec<FactLine>,
    },
    #[schemars(
        description = "HU154: a heading with a count and the `wait-row` elements under it, which the user opens and closes."
    )]
    Fold {
        #[schemars(length(max = 200))]
        heading: String,
        count: u32,
        #[serde(default)]
        children: Vec<String>,
    },
    #[schemars(
        description = "HU229: a closed disclosure whose summary previews what is inside, and the elements under it."
    )]
    Details {
        #[schemars(length(max = 200))]
        summary: String,
        #[serde(default)]
        children: Vec<String>,
    },
    #[schemars(description = "EP43: one quiet line at the panel's foot naming the keys that work.")]
    KeyHints {
        #[schemars(length(max = 16))]
        hints: Vec<KeyHint>,
    },
    #[schemars(
        description = "EPC8068a: one wait of the list; its children are the open wait's detail."
    )]
    WaitRow {
        #[schemars(description = "HU202: left out, the row draws no icon.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        icon: Option<Icon>,
        #[schemars(length(max = 200))]
        title: String,
        #[schemars(description = "HU202: a second line under the title.")]
        #[schemars(length(max = 200))]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        second: Option<String>,
        #[schemars(description = "HU202: a count at the row's end.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        count: Option<u32>,
        #[serde(default)]
        children: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        selected: Option<bool>,
        #[schemars(description = "EP24: the id of a `chip` drawn at the row's end.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        chip: Option<String>,
        #[schemars(description = "EP24: how the row's icon reads.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        tone: Option<Tone>,
        #[schemars(
            description = "EP28: the id of a `step-track` element; the row draws no icon and shows its ticks."
        )]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        track: Option<String>,
        #[schemars(description = "EP31: the context menu of the row.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        menu: Option<Vec<MenuItem>>,
        #[schemars(description = "HU154: how the row stands; drawn in place of the icon.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        mark: Option<PathMark>,
        #[schemars(description = "HU154: one sentence under the title.")]
        #[schemars(length(max = 200))]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        sentence: Option<String>,
        #[schemars(description = "HU154: who holds the row's item.")]
        #[schemars(length(max = 200))]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        holder: Option<String>,
        #[schemars(
            description = "HU154: the time the row's item has stood so since; the App formats it."
        )]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = specta_typescript::Number)]
        age: Option<i64>,
    },
    #[schemars(
        description = "EP24: a line of parts, each plain text or a link that chooses a `wait-row`."
    )]
    Sentence {
        #[schemars(length(max = 200))]
        parts: Vec<SentencePart>,
    },
    #[schemars(description = "EPC8068a: the steps of a run, where it stands and which passed.")]
    StepTrack {
        #[schemars(length(max = 12))]
        steps: Vec<String>,
        at: u32,
        #[serde(default)]
        passed: Vec<u32>,
        #[schemars(
            description = "HU105: what pressing each step does, by step; a step with none is not pressed."
        )]
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[specta(optional)]
        actions: Vec<Option<PanelAction>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        tone: Option<Shade>,
        #[schemars(length(max = 200))]
        label: String,
        #[schemars(description = "EP27: the indexes of steps that were skipped.")]
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[specta(optional)]
        skipped: Vec<u32>,
    },
    #[schemars(
        description = "EP25: a state machine drawn whole, the path a run took lit, and the one state it is in; the App lays it out."
    )]
    Statechart {
        #[schemars(length(max = 40))]
        states: Vec<ChartState>,
        #[schemars(length(max = 160))]
        arrows: Vec<ChartArrow>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        current: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        tone: Option<ChartTone>,
    },
    #[schemars(
        description = "EPC8068a: the one question of a wait and, optionally, why it is asked."
    )]
    DecisionHead {
        #[schemars(length(max = 200))]
        question: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        #[schemars(length(max = 200))]
        reason: Option<String>,
    },
    #[schemars(description = "EPC8068a: one fact of a wait.")]
    FactRow {
        icon: Icon,
        #[schemars(length(max = 200))]
        label: String,
        glyph: Glyph,
        #[schemars(length(max = 200))]
        value: String,
        #[serde(default)]
        mono: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        #[schemars(length(max = 200))]
        note: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        tone: Option<Shade>,
    },
    #[schemars(description = "EPC8068a: a short value with a tone.")]
    ValueChip {
        #[schemars(length(max = 200))]
        text: String,
        tone: Shade,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[specta(optional)]
        copy: bool,
    },
    #[schemars(
        description = "EPC8068a: one choice, picked or settled by a run, and the option it beat."
    )]
    ChoiceRow {
        #[schemars(length(max = 200))]
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        #[schemars(length(max = 200))]
        pick: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        run: Option<Settling>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        #[schemars(length(max = 200))]
        beat: Option<String>,
    },
    #[schemars(
        description = "EPC8068a: an error's first line, how many lines are hidden and the full text."
    )]
    ErrorExcerpt {
        #[schemars(length(max = 200))]
        first: String,
        hidden: u32,
        #[schemars(length(max = 4000))]
        full: String,
    },
    #[schemars(
        description = "EPC8068a: the buttons of a wait; `default` names the filled one among the children, or is empty when none is filled (EP34)."
    )]
    ActionBar {
        default: String,
        children: Vec<String>,
    },
    #[schemars(description = "EPC8068a: the runs behind one fold.")]
    HistoryFold {
        #[schemars(length(max = 200))]
        summary: String,
        #[schemars(length(max = 40))]
        outcomes: Vec<Glyph>,
        #[schemars(length(max = 3))]
        recent: Vec<String>,
        earlier: u32,
    },
    #[schemars(
        description = "HU202: a choice from a list; a change sends one click with the option's id in `inputs` under `name`."
    )]
    Select {
        #[schemars(length(max = 200))]
        label: String,
        #[schemars(length(max = 200))]
        name: String,
        #[schemars(length(max = 100))]
        options: Vec<SelectOption>,
        #[schemars(description = "The id of the option chosen.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        value: Option<String>,
        action: PanelAction,
    },
    #[schemars(
        description = "HU202: a check box with its words; a change sends one click with `true` or `false` in `inputs` under `name`."
    )]
    Toggle {
        #[schemars(length(max = 200))]
        label: String,
        #[schemars(length(max = 200))]
        name: String,
        on: bool,
        action: PanelAction,
    },
    #[schemars(
        description = "HU202: a long text of at most 8,000 characters; losing focus sends one click with the text in `inputs` under `name`."
    )]
    TextArea {
        #[schemars(length(max = 200))]
        label: String,
        #[schemars(length(max = 200))]
        name: String,
        #[schemars(length(max = 8000))]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        value: Option<String>,
        action: PanelAction,
    },
    #[schemars(description = "HU202: a bar of `done` out of `total`, named for a screen reader.")]
    Progress {
        done: u32,
        total: u32,
        #[schemars(length(max = 200))]
        label: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A panel is data: a `root` element id and the `elements` by id, drawn by roundup's own components."
)]
pub struct Panel {
    pub root: String,
    pub elements: BTreeMap<String, Element>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "Why roundup did not draw a panel.")]
pub struct Refused {
    pub code: String,
    pub cause: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "An error the host answers a `call` with.")]
pub struct CallError {
    #[specta(type = specta_typescript::Number)]
    pub code: i64,
    pub message: String,
}
