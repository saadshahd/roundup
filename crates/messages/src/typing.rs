use std::sync::Mutex;

use super::lock;

pub(crate) struct Typing<'a> {
    pub(crate) set: &'a Mutex<crate::runtime::IdSet>,
    pub(crate) ids: Vec<u32>,
}

impl Drop for Typing<'_> {
    fn drop(&mut self) {
        let mut set = lock(self.set);
        for id in &self.ids {
            set.remove(id);
        }
    }
}
