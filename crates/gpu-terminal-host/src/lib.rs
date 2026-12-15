//! The host half of the native GPU terminal (`Pad "Flight: Native GPU Terminal (libghostty-vt)"`).
//!
//! The engine owns VT state (`libghostty-vt`, Part P1); this crate owns everything around it that
//! roundup's web Terminal did in TypeScript, so the native path matches its behaviour:
//!
//! | module | parity source |
//! | --- | --- |
//! | [`contract`] | the Pad's frozen Wave 1 IPC structs and the [`contract::TerminalBackend`] seam |
//! | [`turns`] | `apps/desktop/src/terminal/turns.ts` (U514, OSC 133) |
//! | [`play_lines`] | `apps/desktop/src/terminal/playLines.ts` (U7889a) |
//! | [`links`] | `links.ts`, `linkProvider.ts`, `boxLink.ts` (U365, U365b–d) |
//! | [`pictures`] | `pictures.ts`, `pictureDiacritics.ts` (U5984, OSC 7503) |
//! | [`diacritics`] | `pictureDiacritics.ts` (Kitty's rowcolumn diacritics) |
//! | [`mac_keys`] | `emulator.ts` editing keys (U2242, U399) |
//! | [`crop_fit`] | `cropFit.ts` |
//! | [`scroll_anchor`] | `emulator.ts` scroll place and range (U9272a–e) |
//! | [`daemon_replies`] | `daemonReplies.ts` (U6146) |
//!
//! Every module is pure Rust driven by an engine's screen reads ([`contract::Screen`]) or by plain
//! data, so `ghostty-vt` plugs in behind one trait without coupling the protocol to it.
//!
//! Reuse (AGENTS.md rule 9): `url` and `percent-encoding` parse the OSC 7 `file://` form the way
//! `new URL` does; the public-suffix gate of U365b is a [`links::SuffixSource`] the desktop wiring
//! supplies, since the bundled list is a webview chunk in the TypeScript path and no maintained
//! Rust crate bundles it without a build-time download; the token scans of [`links`] and
//! [`play_lines`] are hand-rolled instead of `regex` because they run on char indices and the
//! TypeScript semantics (lazy suffix capture, escaped-space runs) are clearer without backtracking.

pub mod contract;
pub mod crop_fit;
pub mod daemon_replies;
pub mod diacritics;
pub mod links;
pub mod mac_keys;
pub mod pictures;
pub mod play_lines;
pub mod scroll_anchor;
pub mod turns;

