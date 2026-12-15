//! Search terminal contents, including scrollback.

use std::marker::PhantomData;
use std::ptr;

use ghostty_vt_sys as ffi;

use crate::types::{Error, error, result};
use crate::{Selection, Terminal};

/// Progress state of a search.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// `tick` can make progress without terminal access.
    Running,
    /// Blocked until the next `feed`.
    FeedRequired,
    /// Caught up with the terminal as of the last feed.
    Complete,
}

/// A search bound to a terminal, covering the active area and scrollback.
///
/// The search borrows the terminal, which it never frees.
pub struct Search<'t> {
    raw: ffi::GhosttySearch,
    _t: PhantomData<&'t mut Terminal>,
}

// SAFETY: the C search owns its own state; moving is safe.
unsafe impl Send for Search<'_> {}

impl<'t> Search<'t> {
    pub fn new(terminal: &'t mut Terminal) -> Result<Self, Error> {
        let mut raw: ffi::GhosttySearch = ptr::null_mut();
        // SAFETY: `out_search` is a valid search slot and the terminal a
        // live handle.
        result(unsafe { ffi::ghostty_search_new(ptr::null(), &mut raw, terminal.handle) })?;
        Ok(Self {
            raw,
            _t: PhantomData,
        })
    }

    /// Set the needle. `None` or empty clears it and returns the search to
    /// idle. Matching is byte-exact except ASCII letters, which compare
    /// case-insensitively.
    pub fn set_needle(&mut self, needle: Option<&[u8]>) -> Result<(), Error> {
        let raw = needle.map(|n| ffi::GhosttyString {
            ptr: n.as_ptr(),
            len: n.len(),
        });
        let value = match &raw {
            Some(s) => (s as *const ffi::GhosttyString).cast(),
            None => ptr::null(),
        };
        // SAFETY: the option copies the string bytes; NULL clears the needle.
        result(unsafe { ffi::ghostty_search_set(self.raw, ffi::GHOSTTY_SEARCH_OPT_NEEDLE, value) })
    }

    /// Feed and tick until the search is caught up with the terminal.
    pub fn run(&mut self) -> Result<(), Error> {
        // SAFETY: the search handle is live.
        result(unsafe { ffi::ghostty_search_run(self.raw) })
    }

    pub fn status(&self) -> Result<Status, Error> {
        let mut v: ffi::GhosttySearchStatus = 0;
        // SAFETY: `out` points to the enum output type.
        result(unsafe {
            ffi::ghostty_search_get(
                self.raw,
                ffi::GHOSTTY_SEARCH_DATA_STATUS,
                (&mut v as *mut i32).cast(),
            )
        })?;
        Ok(match v {
            ffi::GHOSTTY_SEARCH_STATUS_FEED_REQUIRED => Status::FeedRequired,
            ffi::GHOSTTY_SEARCH_STATUS_RUNNING => Status::Running,
            _ => Status::Complete,
        })
    }

    /// Total matches found so far on the active screen.
    pub fn total_matches(&self) -> Result<usize, Error> {
        let mut v: usize = 0;
        // SAFETY: `out` points to a size_t, the documented output type.
        result(unsafe {
            ffi::ghostty_search_get(
                self.raw,
                ffi::GHOSTTY_SEARCH_DATA_TOTAL_MATCHES,
                (&mut v as *mut usize).cast(),
            )
        })?;
        Ok(v)
    }

    /// Index of the selected match, 0 being the newest.
    pub fn selected_index(&self) -> Result<Option<usize>, Error> {
        let mut v: usize = 0;
        // SAFETY: `out` points to a size_t, the documented output type.
        match unsafe {
            ffi::ghostty_search_get(
                self.raw,
                ffi::GHOSTTY_SEARCH_DATA_SELECTED_INDEX,
                (&mut v as *mut usize).cast(),
            )
        } {
            ffi::GHOSTTY_SUCCESS => Ok(Some(v)),
            ffi::GHOSTTY_NO_VALUE => Ok(None),
            code => Err(error(code)),
        }
    }

    /// The selected match snapshot.
    pub fn selected_match(&self) -> Result<Option<Selection>, Error> {
        let mut raw = ffi::GhosttySelection {
            start: ffi::GhosttyGridRef {
                node: ptr::null_mut(),
                x: 0,
                y: 0,
            },
            end: ffi::GhosttyGridRef {
                node: ptr::null_mut(),
                x: 0,
                y: 0,
            },
            rectangle: false,
        };
        // SAFETY: `out` points to a GhosttySelection, the documented type.
        match unsafe {
            ffi::ghostty_search_get(
                self.raw,
                ffi::GHOSTTY_SEARCH_DATA_SELECTED_MATCH,
                (&mut raw as *mut ffi::GhosttySelection).cast(),
            )
        } {
            ffi::GHOSTTY_SUCCESS => Ok(Some(Selection { raw })),
            ffi::GHOSTTY_NO_VALUE => Ok(None),
            code => Err(error(code)),
        }
    }

    /// Select the next match, toward older content. `None` when there are
    /// no matches.
    pub fn select_next(&mut self) -> Result<Option<Selection>, Error> {
        self.select(ffi::ghostty_search_select_next)
    }

    /// Select the previous match, toward newer content. `None` when there
    /// are no matches.
    pub fn select_prev(&mut self) -> Result<Option<Selection>, Error> {
        self.select(ffi::ghostty_search_select_prev)
    }

    fn select(
        &mut self,
        f: unsafe extern "C" fn(ffi::GhosttySearch) -> ffi::GhosttyResult,
    ) -> Result<Option<Selection>, Error> {
        // SAFETY: the search handle is live and `f` a bound C entry point.
        match unsafe { f(self.raw) } {
            ffi::GHOSTTY_SUCCESS => self.selected_match(),
            ffi::GHOSTTY_NO_VALUE => Ok(None),
            code => Err(error(code)),
        }
    }
}

impl Drop for Search<'_> {
    fn drop(&mut self) {
        // SAFETY: the handle is live exactly once here.
        unsafe { ffi::ghostty_search_free(self.raw) };
    }
}
