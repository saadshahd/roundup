//! Raw C ABI declarations for libghostty-vt.
//!
//! Hand-written against `include/ghostty/vt/*.h` (headers version 1.1.1).
//! Struct layouts are copied field-for-field from the headers. Every C enum is
//! bound as an `i32` type alias plus its constants so that a value this header
//! version does not know can never be UB at the binding layer; the safe
//! wrapper (`ghostty-vt`) maps them onto real Rust enums with fallbacks.
//!
//! The surface is the subset of the headers the safe wrapper covers; each
//! module corresponds to one header (or a group of small ones). `sgr.h`,
//! `osc.h` (parser), `snapshot.h`, `wasm.h`, `build_info.h`, `unicode.h` and
//! the color-parsing functions of `color.h` are out of scope.

#![allow(non_camel_case_types)]
#![allow(non_snake_case)]
#![allow(non_upper_case_globals)]
#![allow(dead_code)]

mod formatter;
mod key;
mod kitty;
mod mouse;
mod paste;
mod point;
mod render;
mod screen;
mod search;
mod selection;
mod style;
mod terminal;
mod types;
pub use formatter::*;
pub use key::*;
pub use kitty::*;
pub use mouse::*;
pub use paste::*;
pub use point::*;
pub use render::*;
pub use screen::*;
pub use search::*;
pub use selection::*;
pub use style::*;
pub use terminal::*;
pub use types::*;
