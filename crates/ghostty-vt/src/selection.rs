use ghostty_vt_sys as ffi;

#[derive(Clone, Copy)]
pub struct Selection {
    pub(crate) raw: ffi::GhosttySelection,
}

impl Selection {
    pub fn rectangle(&self) -> bool {
        self.raw.rectangle
    }
}
