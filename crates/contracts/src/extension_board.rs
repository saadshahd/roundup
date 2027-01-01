use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::extension::{Icon, PanelAction, Shade, Tone};

pub const MAX_COLUMNS: u32 = 12;
pub const MAX_COLUMN_CARDS: u32 = 200;
pub const MAX_SLOTS: u32 = 6;
pub const MAX_MENU_ITEMS: u32 = 30;
pub const MAX_MENU_DEPTH: u32 = 3;
pub const MAX_SHEET_FIELDS: u32 = 12;
pub const MAX_CONTROLS: u32 = 6;
pub const MAX_SEGMENTS: u32 = 6;
pub const MAX_TALLIES: u32 = 6;
pub const MAX_PEEK_FACTS: u32 = 12;
pub const MAX_KEY_HINTS: u32 = 16;
pub const MAX_PATH_STEPS: u32 = 24;
pub const MAX_PATH_NOTE: u32 = 600;
pub const MAX_FACTS: u32 = 12;
pub const MAX_URL: u32 = 2000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
#[schemars(
    description = "EP31: one item of a context menu: an action, a separator or a submenu of items."
)]
pub enum MenuItem {
    #[schemars(
        description = "A press of `action`; `id` is the element a click names and is unique in the panel."
    )]
    Action {
        #[schemars(length(max = 200))]
        id: String,
        #[schemars(length(max = 200))]
        label: String,
        action: Box<PanelAction>,
        #[schemars(description = "EP45: what stands before the label.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        mark: Option<ItemMark>,
        #[schemars(description = "EP45: a quiet word at the item's end.")]
        #[schemars(length(max = 200))]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        note: Option<String>,
        #[schemars(
            description = "EP43: `Enter` or one capital letter that runs the item on the selected card or row."
        )]
        #[schemars(length(max = 5))]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        key: Option<String>,
    },
    Separator,
    Submenu {
        #[schemars(length(max = 200))]
        label: String,
        #[schemars(description = "EP45: what stands before the label.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        mark: Option<ItemMark>,
        #[schemars(length(max = 30))]
        items: Vec<MenuItem>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "EP30: one titled column of a `columns` element: an optional status glyph and the ids of its `card` elements."
)]
pub struct Column {
    #[schemars(length(max = 200))]
    pub id: String,
    #[schemars(length(max = 200))]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub glyph: Option<Shade>,
    #[schemars(
        description = "EP41: the stage of work the column holds, drawn in place of `glyph`."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub stage: Option<Stage>,
    #[schemars(length(max = 200))]
    pub cards: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "EP30: one slot of a card's fixed row: plain `text`, or the id of a `chip` element."
)]
pub struct Slot {
    #[schemars(length(max = 200))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub chip: Option<String>,
    #[schemars(description = "EP41: how the text reads; without one it is plain.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub look: Option<Look>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "EP32: what a sheet's send does: its `label` and the action a click on the sheet runs."
)]
pub struct SheetSend {
    #[schemars(length(max = 200))]
    pub label: String,
    pub action: PanelAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(
    description = "EP41: how far a piece of work is: a ring, a half disc, a three-quarter disc or a ticked disc."
)]
pub enum Stage {
    Todo,
    Started,
    Review,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
#[schemars(
    description = "EP41: how a slot's text reads. Every look has one width, so an empty slot keeps its place."
)]
pub enum Look {
    #[schemars(description = "A key or number, in the mono face.")]
    Id,
    #[schemars(description = "A short value on a tile.")]
    Pill,
    #[schemars(
        description = "A person: the initials of the text on a disc, `own` for the user; with no text, no one."
    )]
    Person {
        #[serde(default)]
        own: bool,
    },
    #[schemars(description = "A stage glyph named by the text.")]
    Stage { stage: Stage },
    #[schemars(description = "A dot in the tone's colour named by the text.")]
    Dot { tone: Tone },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
#[schemars(description = "EP45: what stands before a menu item's label.")]
pub enum ItemMark {
    Icon { icon: Icon },
    Stage { stage: Stage },
    Dot { tone: Tone },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "EP41: a count and what it counts.")]
pub struct Tally {
    pub count: u32,
    #[schemars(length(max = 200))]
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "EP40: one segment of a switch; `id` is the element a click names and is unique in the panel."
)]
pub struct Segment {
    #[schemars(length(max = 200))]
    pub id: String,
    #[schemars(length(max = 200))]
    pub label: String,
    #[schemars(description = "EP43: the capital letter that turns the segment on.")]
    #[schemars(length(max = 1))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub key: Option<String>,
    pub action: PanelAction,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "EP42: a row's tick box and the action a press of it sends.")]
pub struct Tick {
    pub on: bool,
    pub action: PanelAction,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "EP44: what Space shows of an item, under the item's own title.")]
pub struct Peek {
    #[schemars(length(max = 200))]
    pub id: String,
    #[schemars(length(max = 12))]
    pub facts: Vec<PeekFact>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "EP44: one named value of a peek.")]
pub struct PeekFact {
    #[schemars(length(max = 200))]
    pub label: String,
    #[schemars(length(max = 200))]
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "EP43: keys and what they do.")]
pub struct KeyHint {
    #[schemars(length(max = 6))]
    pub keys: Vec<String>,
    #[schemars(length(max = 200))]
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "EP25: one state of a `statechart`: its label, how many times the run entered it, and what pressing it does."
)]
pub struct ChartState {
    #[schemars(length(max = 200))]
    pub id: String,
    #[schemars(length(max = 200))]
    pub label: String,
    pub visits: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub open: Option<OpenAction>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "EP25: one arrow of a `statechart`, and whether the run took it.")]
pub struct ChartArrow {
    #[schemars(length(max = 200))]
    pub from: String,
    #[schemars(length(max = 200))]
    pub to: String,
    pub taken: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "EP25: how a `statechart`'s current state reads.")]
pub enum ChartTone {
    Accent,
    Amber,
    Red,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "HU105: the Agent an open action shows.")]
pub struct OpenAction {
    #[schemars(length(max = 200))]
    pub agent: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "HU7: the Todo and the choice an answer action answers with.")]
pub struct AnswerAction {
    pub todo: u32,
    #[schemars(length(max = 200))]
    pub choice: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "EP20: the item an ask action opens the Ask bar on.")]
pub struct AskAction {
    #[schemars(length(max = 200))]
    pub item: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(
    description = "HU154: how a step of a `path`, or a `wait-row`, stands: done, now, now and waiting on the user, failed, next or optional; HU216 adds skipped, added and at fault."
)]
pub enum PathMark {
    Done,
    Now,
    NowYours,
    Failed,
    Next,
    Optional,
    Skipped,
    Added,
    AtFault,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(
    description = "HU216: whether the elements under a step show always or while it is open."
)]
pub enum StepShow {
    Always,
    #[default]
    Open,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(
    description = "HU216: where a step's button stands at its right: after its text or after its note."
)]
pub enum ButtonAfter {
    #[default]
    Text,
    Note,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "#13147: how a button is drawn as a row: a `note` under its label, a `side` word at its right, and whether it is the `selected` one."
)]
pub struct ButtonRow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    #[schemars(length(max = 200))]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    #[schemars(length(max = 200))]
    pub side: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    #[specta(optional)]
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "HU216: a button at the right of a step, with the action a press runs.")]
pub struct StepButton {
    #[schemars(length(max = 200))]
    pub label: String,
    pub action: PanelAction,
    #[serde(default, skip_serializing_if = "is_default")]
    #[specta(optional)]
    pub after: ButtonAfter,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU216: a file a step names: its `text` and an absolute `path` inside the Todo's Worktree or its git folder, opened as the App opens files."
)]
pub struct PathFile {
    #[schemars(length(max = 200))]
    pub text: String,
    #[schemars(length(max = 2000))]
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
#[schemars(
    description = "HU154: what stands at the right of a step: a time the App formats, `now`, `you` or an Agent's name."
)]
pub enum PathAt {
    Time {
        #[specta(type = specta_typescript::Number)]
        at: i64,
    },
    Now,
    You,
    Agent {
        #[schemars(length(max = 200))]
        name: String,
    },
    #[schemars(description = "#13147: a word at the right, such as who does the step.")]
    Label {
        #[schemars(length(max = 200))]
        text: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU154: an Issue or a PR a step names: its `text` and an `https` or `http` address the App opens in the browser."
)]
pub struct PathLink {
    #[schemars(length(max = 200))]
    pub text: String,
    #[schemars(length(max = 2000))]
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU154: one step of a `path`: a mark, a name, a link, what stands at the right, a note and an action a click runs."
)]
pub struct PathStep {
    pub mark: PathMark,
    #[schemars(description = "HU209: the mark whose shape the step keeps while at fault.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub keeps: Option<PathMark>,
    #[schemars(length(max = 200))]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub link: Option<PathLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub at: Option<PathAt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    #[schemars(length(max = 600))]
    pub note: Option<String>,
    #[schemars(description = "HU202: one Issue or PR the note names, opened in the browser.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub note_link: Option<PathLink>,
    #[schemars(description = "What a click on the step does; a step with none is not pressed.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub action: Option<PanelAction>,
    #[schemars(
        description = "HU216: the step's id; the App keeps which step is open by it. A step with children needs one."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    #[schemars(length(max = 200))]
    pub id: Option<String>,
    #[schemars(description = "HU216: the elements under the step.")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[specta(optional)]
    pub children: Vec<String>,
    #[schemars(description = "HU216: whether the children show always or while the step is open.")]
    #[serde(default, skip_serializing_if = "is_default")]
    #[specta(optional)]
    pub show: StepShow,
    #[schemars(
        description = "HU216: hum's say on whether the step is open; the last of it and a press holds."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub open: Option<bool>,
    #[schemars(description = "HU216: a button at the step's right.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub button: Option<StepButton>,
    #[schemars(description = "HU216: a file in the Todo's Worktree or its git folder.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub file: Option<PathFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU154: one row of `facts`: a label, a value, the time since the fact began (the App formats it) and a tone."
)]
pub struct FactLine {
    #[schemars(length(max = 200))]
    pub label: String,
    #[schemars(description = "HU202: one Issue or PR the label names, opened in the browser.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub link: Option<PathLink>,
    #[schemars(length(max = 200))]
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub age: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub tone: Option<Shade>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "HU202: one option of a `select`; `id` is what a click sends.")]
pub struct SelectOption {
    #[schemars(length(max = 200))]
    pub id: String,
    #[schemars(length(max = 200))]
    pub label: String,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}
