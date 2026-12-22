use std::ffi::c_void;

pub type GhosttySearchStatus = i32;
pub const GHOSTTY_SEARCH_STATUS_RUNNING: GhosttySearchStatus = 0;
pub const GHOSTTY_SEARCH_STATUS_FEED_REQUIRED: GhosttySearchStatus = 1;

pub type GhosttySearchData = i32;
pub const GHOSTTY_SEARCH_DATA_STATUS: GhosttySearchData = 1;
pub const GHOSTTY_SEARCH_DATA_TOTAL_MATCHES: GhosttySearchData = 3;
pub const GHOSTTY_SEARCH_DATA_SELECTED_INDEX: GhosttySearchData = 4;
pub const GHOSTTY_SEARCH_DATA_SELECTED_MATCH: GhosttySearchData = 5;

pub type GhosttySearchOption = i32;
pub const GHOSTTY_SEARCH_OPT_NEEDLE: GhosttySearchOption = 1;

use crate::types::*;

unsafe extern "C" {
    pub fn ghostty_search_new(
        allocator: *const GhosttyAllocator,
        out_search: *mut GhosttySearch,
        terminal: GhosttyTerminal,
    ) -> GhosttyResult;
    pub fn ghostty_search_free(search: GhosttySearch);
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
