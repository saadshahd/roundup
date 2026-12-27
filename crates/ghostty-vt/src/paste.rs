use std::mem::size_of;
use std::ptr;

use ghostty_vt_sys as ffi;

use crate::effects::ClipboardLocation;
use crate::terminal::Terminal;
use crate::types::{Error, result};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PasteSource {
    Clipboard,
    Text,
}

#[derive(Clone, Debug)]
pub struct Paste {
    pub location: ClipboardLocation,
    pub source: PasteSource,
    pub mimes: Vec<String>,
    pub data: Vec<u8>,
    pub allow_unsafe: bool,
}

impl Paste {
    pub fn text(text: impl Into<Vec<u8>>) -> Self {
        Self {
            location: ClipboardLocation::Standard,
            source: PasteSource::Clipboard,
            mimes: vec!["text/plain".to_owned()],
            data: text.into(),
            allow_unsafe: false,
        }
    }

    pub(crate) fn run(&self, terminal: &mut Terminal) -> Result<bool, Error> {
        let location = match self.location {
            ClipboardLocation::Standard => ffi::GHOSTTY_CLIPBOARD_LOCATION_STANDARD,
            ClipboardLocation::Selection => ffi::GHOSTTY_CLIPBOARD_LOCATION_SELECTION,
            ClipboardLocation::Primary => ffi::GHOSTTY_CLIPBOARD_LOCATION_PRIMARY,
            ClipboardLocation::Unnamed => ffi::GHOSTTY_CLIPBOARD_LOCATION_UNNAMED,
        };
        let source = match self.source {
            PasteSource::Clipboard => ffi::GHOSTTY_PASTE_SOURCE_CLIPBOARD,
            PasteSource::Text => ffi::GHOSTTY_PASTE_SOURCE_TEXT,
        };
        let mimes: Vec<ffi::GhosttyString> = self
            .mimes
            .iter()
            .map(|m| ffi::GhosttyString {
                ptr: m.as_bytes().as_ptr(),
                len: m.len(),
            })
            .collect();

        let raw = ffi::GhosttyPaste {
            size: size_of::<ffi::GhosttyPaste>(),
            location,
            source,
            mimes: mimes.as_ptr(),
            mimes_len: mimes.len(),
            reader: ffi::GhosttyMimeReader {
                read: read_mime,
                userdata: self as *const Paste as *mut std::ffi::c_void,
            },
            allow_unsafe: self.allow_unsafe,
        };
        let mut pasted = false;
        // SAFETY: `paste` and the mimes array it borrows are valid for the
        // call; the reader's userdata points into `self`.
        result(unsafe { ffi::ghostty_terminal_paste(terminal.handle, &raw, &mut pasted) })?;
        Ok(pasted)
    }
}

unsafe extern "C" fn read_mime(
    userdata: *mut std::ffi::c_void,
    _mime: ffi::GhosttyString,
    writer: ffi::GhosttyWriter,
) -> bool {
    let paste = unsafe { &*(userdata as *const Paste) };
    if paste.data.is_empty() {
        return true;
    }
    // SAFETY: the writer's callback and userdata are valid for the call.
    unsafe { (writer.write)(writer.userdata, paste.data.as_ptr(), paste.data.len()) }
}

pub fn is_safe(data: &[u8]) -> bool {
    // SAFETY: the data is borrowed for the call.
    ffi::ghostty_paste_is_safe(data.as_ptr().cast(), data.len())
}

pub fn encode(data: Vec<u8>, bracketed: bool) -> Result<Vec<u8>, Error> {
    let mut data = data;
    let mut needed: usize = 0;
    // SAFETY: `data` is an owned, mutable buffer for the call.
    let mut code = unsafe {
        ffi::ghostty_paste_encode(
            data.as_mut_ptr().cast(),
            data.len(),
            bracketed,
            ptr::null_mut(),
            0,
            &mut needed,
        )
    };
    if code == ffi::GHOSTTY_OUT_OF_SPACE {
        let mut buf = vec![0_u8; needed];
        let mut written: usize = 0;
        // SAFETY: `data` and `buf` are owned, mutable buffers.
        code = unsafe {
            ffi::ghostty_paste_encode(
                data.as_mut_ptr().cast(),
                data.len(),
                bracketed,
                buf.as_mut_ptr(),
                buf.len(),
                &mut written,
            )
        };
        result(code)?;
        buf.truncate(written);
        return Ok(buf);
    }
    result(code)?;
    Ok(Vec::new())
}
