use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct SpawnParams {
    pub cwd: String,
    #[schemars(description = "Argv. `None` runs the user's login shell.")]
    pub command: Option<Vec<String>>,
    pub env: BTreeMap<String, String>,
    #[schemars(
        description = "Names of Daemon variables this program must not inherit, for this spawn alone."
    )]
    #[serde(default)]
    pub unset: Vec<String>,
    pub cols: u16,
    pub rows: u16,
    #[schemars(
        description = "MC13: the Machine whose herdr-core runs the program, an ssh name; absent runs it on this Mac."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub machine: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct TerminalId {
    pub id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "What `agent.run` and `terminal.open` return: the Terminal they started.")]
pub struct Opened {
    pub terminal_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "X12: start the user's login shell, owned by `workstream` or the Project when absent."
)]
pub struct OpenParams {
    #[schemars(
        description = "U4590: initial PTY columns; absent keeps the hostless 80-column default."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = u16)]
    pub cols: Option<u16>,
    #[schemars(description = "U4590: initial PTY rows; absent keeps the hostless 24-row default.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = u16)]
    pub rows: Option<u16>,

    pub workstream: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct WriteParams {
    pub id: String,
    #[schemars(description = "Base64 of the bytes to type.")]
    pub data: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct ResizeParams {
    pub id: String,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "The App's light or dark colour scheme.")]
pub enum Scheme {
    Light,
    Dark,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "The scheme every Terminal's program is told it runs in (X17), with the colours the Daemon\nreports for an OSC 4, 10, 11 or 12 query as `#rrggbb`. `palette` holds the 16 ANSI colours."
)]
pub struct SchemeParams {
    pub scheme: Scheme,
    pub background: String,
    pub foreground: String,
    pub cursor: String,
    pub palette: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct TerminalInfo {
    #[schemars(
        description = "Original program PID, reported only while the owner verifies it is live."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = u32)]
    pub program_pid: Option<u32>,
    pub id: String,
    #[schemars(
        description = "Opaque, non-secret identity of this original Terminal; stable until removal, never reused\nby another Terminal or Project, including after a Daemon restart. Confers no authority."
    )]
    pub incarnation: String,
    pub cwd: String,
    #[schemars(description = "Latest OSC 0/2 window title, if any.")]
    pub title: Option<String>,
    #[schemars(
        description = "The basename of `command[0]`, else of `$SHELL`; a bubble's name until the program sets a title (U164)."
    )]
    pub program: String,
    pub running: bool,
    #[schemars(
        description = "`None` while running or when killed by a signal; `-1` when the Daemon could not read the exit status."
    )]
    pub exit_code: Option<i32>,
    #[schemars(
        description = "The Workstream, Agent or absolute Project folder path whose bubble shows it (X11, X12); `None` for a raw spawn (X1)."
    )]
    pub owner: Option<String>,
    #[schemars(
        description = "PS8.1: the Terminal's program status (PS7); absent when no program reported one."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = crate::Status)]
    pub status: Option<crate::Status>,
    #[schemars(
        description = "OE3: true when it printed since something last read its output (`terminal.printed`)."
    )]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[specta(optional)]
    pub printed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "X14, TF8931a: the params of `terminal.output`. A client that sets `binary` receives the\nTerminal's bytes as binary frames, never as `terminal.output` JSON; `rup` and any other client\nleave it unset and keep the JSON notification."
)]
pub struct OutputSelect {
    pub id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub binary: bool,
    #[schemars(
        description = "OE1: send a Terminal view, the rows on screen as paint bytes, instead of the program's bytes."
    )]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub view: bool,
    #[schemars(
        description = "OE4: the line a Terminal view starts at, counted from the Terminal's start; unset follows the output."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub line: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "OE5: the params of `terminal.scroll`: the place of this connection's Terminal view."
)]
pub struct ViewScroll {
    pub id: String,
    #[schemars(
        description = "The line to show on the top row, counted from the Terminal's start; null follows the output."
    )]
    #[specta(type = Option<specta_typescript::Number>)]
    pub line: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "OE6: a cell of a Terminal, by its line from the Terminal's start.")]
pub struct TextPlace {
    #[specta(type = specta_typescript::Number)]
    pub line: u64,
    pub col: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "OE6: the params of `terminal.text`: the first and last cell to read.")]
pub struct TextParams {
    pub id: String,
    pub from: TextPlace,
    pub to: TextPlace,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "OE6: the text a copy of those cells gives, wrapped rows joined.")]
pub struct TextRead {
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "OE6, U514: the rows of one shell command: its prompt, its text and its output, by the shell's own marks."
)]
pub struct Turn {
    #[schemars(description = "The row its prompt starts on.")]
    #[specta(type = specta_typescript::Number)]
    pub first: u64,
    #[schemars(description = "The last row of its output; null while the command runs.")]
    #[specta(type = Option<specta_typescript::Number>)]
    pub last: Option<u64>,
    pub exit: Option<i32>,
    pub cwd: Option<String>,
    pub command: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "X14: what `terminal.output` returns: the offset of the first byte the stream delivers."
)]
pub struct OutputStarted {
    #[specta(type = specta_typescript::Number)]
    pub offset: u64,
    #[schemars(
        description = "TF8931a: the handle this connection's binary frames carry for the Terminal; set only when\nthe call asked for `binary`."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub handle: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "X14: the `terminal.output` notification of a connection that selected the Terminal `id`."
)]
pub struct OutputEvent {
    pub id: String,
    #[schemars(description = "Base64 of the bytes the program wrote.")]
    pub data: String,
    #[specta(type = specta_typescript::Number)]
    pub offset: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "X14: the `terminal.gap` notification: the subscriber fell behind, bytes `from..to` were not\ndelivered and `terminal.output` bytes resume at `to`. Recover with `terminal.snapshot`."
)]
pub struct OutputGap {
    pub id: String,
    #[specta(type = specta_typescript::Number)]
    pub from: u64,
    #[specta(type = specta_typescript::Number)]
    pub to: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Z3788a: user/App-only raw catch-up for the original Terminal in this Project.\nSubscribe only while selected, buffer live output, then request from the retained emulator's\nbyte offset. INVALID_PARAMS when `after` is beyond the current end; CONFLICT for a replaced\nincarnation. No input, parser, clipboard or Message authority is granted."
)]
pub struct CatchUpParams {
    pub id: String,
    pub incarnation: String,
    #[specta(type = specta_typescript::Number)]
    pub after: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[schemars(
    description = "One authoritative cut under the output owner's lock. At most 1,048,576 raw bytes (base64\nencoded). Contiguous covers exactly `from..after`, including partial UTF-8/escape sequences.\nApply it, then discard buffered live bytes before `after` (trim an overlapping chunk).\nContinue live delivery from `after`; a live gap still requires U103 snapshot recovery.\nRetain U103's 1 MiB pre-reply live queue bound; overflow also uses snapshot recovery.\nGap returns no bytes: the requested start was evicted; `from` is the earliest retained byte.\nRecover with the existing authoritative snapshot, never treat the gap as contiguous replay.\nBoth variants identify the original Terminal; the Project is the RPC connection's Project."
)]
pub enum CatchUp {
    Contiguous {
        id: String,
        incarnation: String,
        #[specta(type = specta_typescript::Number)]
        from: u64,
        #[specta(type = specta_typescript::Number)]
        after: u64,
        data: String,
    },
    Gap {
        id: String,
        incarnation: String,
        #[specta(type = specta_typescript::Number)]
        from: u64,
        #[specta(type = specta_typescript::Number)]
        after: u64,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct Snapshot {
    pub cols: u16,
    pub rows: u16,
    #[specta(type = specta_typescript::Number)]
    pub after: u64,
    pub data: String,
    #[schemars(
        description = "U5984d: the pictures the Terminal's log still references, picture id to the file's absolute path."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pictures: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct TitleEvent {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "PS8: a Terminal's program status changed; `None` when its last record was removed."
)]
pub struct TerminalStatusEvent {
    pub id: String,
    pub status: Option<crate::Status>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct ExitedEvent {
    pub id: String,
    #[schemars(
        description = "`None` when the program was killed by a signal; `-1` when the Daemon could not read the exit status."
    )]
    pub code: Option<i32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "X13, X16: `terminal.read`. New output as plain text: from `after`, or from `reader`'s cursor."
)]
pub struct ReadParams {
    pub id: String,
    #[schemars(
        description = "Read from this offset (a `next`, or the `offset` of a screen); the cursor stays as it was.\nAbsent: read from `reader`'s cursor and move it to `next`."
    )]
    #[specta(type = Option<specta_typescript::Number>)]
    pub after: Option<u64>,
    #[schemars(
        description = "The Agent id whose cursor a read without `after` uses; `rup` fills it. With neither\n`after` nor `reader` the call is `INVALID_PARAMS`."
    )]
    pub reader: Option<String>,
    #[schemars(
        description = "Lowers the 16 384-byte cap of the reply, which also holds at most 200 lines."
    )]
    pub max: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct Read {
    #[schemars(
        description = "Where the text begins: `after`, or the log's start when `after` is older."
    )]
    #[specta(type = specta_typescript::Number)]
    pub from: u64,
    #[schemars(description = "Where to read from next.")]
    #[specta(type = specta_typescript::Number)]
    pub next: u64,
    pub text: String,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "I18: the earliest offset the log still holds, present when `after` was older than it."
    )]
    #[specta(type = Option<specta_typescript::Number>)]
    pub truncated_before: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "X13: `terminal.search`. The lines of the output log that match a regular expression."
)]
pub struct SearchParams {
    pub id: String,
    #[schemars(
        description = "A regular expression (Rust `regex` syntax), matched against each line."
    )]
    pub pattern: String,
    #[schemars(description = "Search from this offset; the log's start when absent.")]
    #[specta(type = Option<specta_typescript::Number>)]
    pub after: Option<u64>,
    #[schemars(description = "Lowers the 16 384-byte cap of the reply.")]
    pub max: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Match {
    #[schemars(description = "The byte offset of the line's start.")]
    #[specta(type = specta_typescript::Number)]
    pub offset: u64,
    #[schemars(description = "The line, cut at 400 characters.")]
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct Search {
    pub matches: Vec<Match>,
    pub truncated: bool,
    #[schemars(
        description = "Where to search from for the rest when `truncated`, else the log's end."
    )]
    #[specta(type = specta_typescript::Number)]
    pub next: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "X13: `terminal.screen`. The screen as it is now, as plain text.")]
pub struct Screen {
    pub cols: u16,
    pub rows: u16,
    #[schemars(
        description = "The log's end when the screen was copied; read from here for what is new."
    )]
    #[specta(type = specta_typescript::Number)]
    pub offset: u64,
    #[schemars(
        description = "One string per row, trailing blanks trimmed and trailing empty rows dropped."
    )]
    pub lines: Vec<String>,
    pub truncated: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "R20: opt-in per-Terminal recording; the same run reads its retained samples and clock."
)]
pub struct MeasureParams {
    pub id: String,
    pub run: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct KeystrokeSample {
    pub token: String,
    pub received: f64,
    pub written: Option<f64>,
    pub read: Option<f64>,
    pub ambiguous: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct Measurement {
    pub at: f64,
    pub samples: Vec<KeystrokeSample>,
}
