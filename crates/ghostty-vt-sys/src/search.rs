//! Search types and functions.

use std::ffi::c_void;

// --- search.h ---

pub type GhosttySearchStatus = i32;
pub const GHOSTTY_SEARCH_STATUS_RUNNING: GhosttySearchStatus = 0;
pub const GHOSTTY_SEARCH_STATUS_FEED_REQUIRED: GhosttySearchStatus = 1;
pub const GHOSTTY_SEARCH_STATUS_COMPLETE: GhosttySearchStatus = 2;

pub type GhosttySearchScroll = i32;
pub const GHOSTTY_SEARCH_SCROLL_IF_NEEDED: GhosttySearchScroll = 0;
pub const GHOSTTY_SEARCH_SCROLL_NONE: GhosttySearchScroll = 1;

pub type GhosttySearchData = i32;
pub const GHOSTTY_SEARCH_DATA_INVALID: GhosttySearchData = 0;
pub const GHOSTTY_SEARCH_DATA_STATUS: GhosttySearchData = 1;
pub const GHOSTTY_SEARCH_DATA_NEEDLE: GhosttySearchData = 2;
pub const GHOSTTY_SEARCH_DATA_TOTAL_MATCHES: GhosttySearchData = 3;
pub const GHOSTTY_SEARCH_DATA_SELECTED_INDEX: GhosttySearchData = 4;
pub const GHOSTTY_SEARCH_DATA_SELECTED_MATCH: GhosttySearchData = 5;
pub const GHOSTTY_SEARCH_DATA_MATCHES: GhosttySearchData = 6;
pub const GHOSTTY_SEARCH_DATA_VIEWPORT_MATCHES: GhosttySearchData = 7;
pub const GHOSTTY_SEARCH_DATA_SELECT_SCROLL: GhosttySearchData = 8;

pub type GhosttySearchOption = i32;
pub const GHOSTTY_SEARCH_OPT_INVALID: GhosttySearchOption = 0;
pub const GHOSTTY_SEARCH_OPT_NEEDLE: GhosttySearchOption = 1;
pub const GHOSTTY_SEARCH_OPT_SELECT_SCROLL: GhosttySearchOption = 4;

// search.h
use crate::types::*;

unsafe extern "C" {
    pub fn ghostty_search_new(
        allocator: *const GhosttyAllocator,
        out_search: *mut GhosttySearch,
        terminal: GhosttyTerminal,
    ) -> GhosttyResult;
    pub fn ghostty_search_free(search: GhosttySearch);
    pub fn ghostty_search_tick(
        search: GhosttySearch,
        out_status: *mut GhosttySearchStatus,
    ) -> GhosttyResult;
    pub fn ghostty_search_feed(search: GhosttySearch) -> GhosttyResult;
    pub fn ghostty_search_run(search: GhosttySearch) -> GhosttyResult;
    pub fn ghostty_search_select_next(search: GhosttySearch) -> GhosttyResult;
    pub fn ghostty_search_select_prev(search: GhosttySearch) -> GhosttyResult;
    pub fn ghostty_search_set(
        search: GhosttySearch,
        option: GhosttySearchOption,
        value: *const c_void,
    ) -> GhosttyResult;
    pub fn ghostty_search_get(
        search: GhosttySearch,
        data: GhosttySearchData,
        value: *mut c_void,
    ) -> GhosttyResult;
}
