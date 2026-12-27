//! Path names, built without allocating.

use sim_page::{Page, raw::CWD, sys};
use std::ffi::{CStr, c_char};

const ROOM: usize = 1024;

pub struct Path {
    bytes: [u8; ROOM],
    len: usize,
}

impl Path {
    pub const fn new() -> Self {
        Self {
            bytes: [0; ROOM],
            len: 0,
        }
    }

    pub fn push(&mut self, text: &[u8]) {
        let end = text.len().min(ROOM - 1 - self.len);
        self.bytes[self.len..self.len + end].copy_from_slice(&text[..end]);
        self.len += end;
        self.bytes[self.len] = 0;
    }

    pub fn push_number(&mut self, mut number: u64) {
        let mut digits = [0; 20];
        let mut at = digits.len();
        loop {
            at -= 1;
            digits[at] = b'0' + (number % 10) as u8;
            number /= 10;
            if number == 0 {
                break;
            }
        }
        self.push(&digits[at..]);
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    pub fn pointer(&self) -> *const u8 {
        self.bytes.as_ptr()
    }

    /// The last component.
    pub fn name(&self) -> &[u8] {
        self.bytes()
            .rsplit(|byte| *byte == b'/')
            .next()
            .unwrap_or_default()
    }

    fn push_link(&mut self, link: &CStr) {
        let room = ROOM - 1 - self.len;
        let read = unsafe {
            sys!(
                SYS_readlinkat,
                CWD,
                link.as_ptr(),
                self.bytes.as_mut_ptr().add(self.len),
                room
            )
        };
        self.len += read.max(0) as usize;
        self.bytes[self.len] = 0;
    }

    pub fn inside(&self, root: &[u8]) -> bool {
        self.bytes()
            .strip_prefix(root)
            .is_some_and(|rest| rest.first() == Some(&b'/'))
    }
}

pub fn program() -> Path {
    let mut path = Path::new();
    path.push_link(c"/proc/self/exe");
    path
}

fn fd_link(fd: i32) -> Path {
    let mut link = Path::new();
    link.push(b"/proc/self/fd/");
    link.push_number(fd as u64);
    link
}

pub fn of_fd(fd: i32) -> Path {
    let link = fd_link(fd);
    let mut path = Path::new();
    path.push_link(unsafe { CStr::from_ptr(link.pointer().cast()) });
    path
}

/// Opens the file behind `fd` again, to read it whatever `fd` allows.
pub fn reopen(fd: i32) -> isize {
    let link = fd_link(fd);
    unsafe {
        sys!(
            SYS_openat,
            CWD,
            link.pointer(),
            libc::O_RDONLY | libc::O_CLOEXEC,
            0
        )
    }
}

/// The absolute path that a call names with a directory and a path.
///
/// # Safety
/// `path` is null or a C string.
pub unsafe fn absolute(directory: i32, path: *const c_char) -> Path {
    let mut full = Path::new();
    let text = if path.is_null() {
        &[][..]
    } else {
        unsafe { CStr::from_ptr(path) }.to_bytes()
    };
    if text.first() != Some(&b'/') {
        if directory == libc::AT_FDCWD {
            full.push_link(c"/proc/self/cwd");
        } else {
            full = of_fd(directory);
        }
        if !text.is_empty() {
            full.push(b"/");
        }
    }
    full.push(text);
    full
}

pub fn root(page: &Page) -> Path {
    let mut buffer = [0; 128];
    let mut path = Path::new();
    path.push(sim_page::get(&page.root, &mut buffer));
    path
}

pub fn root_device(page: &Page) -> u64 {
    let root = root(page);
    stat(&root).map_or(0, |stat| stat.st_dev)
}

pub fn stat(path: &Path) -> Option<libc::stat> {
    let mut stat = unsafe { std::mem::zeroed::<libc::stat>() };
    let flags = libc::AT_SYMLINK_NOFOLLOW;
    let result = unsafe { sys!(SYS_newfstatat, CWD, path.pointer(), &raw mut stat, flags) };
    (result == 0).then_some(stat)
}

pub fn stat_fd(fd: i32) -> Option<libc::stat> {
    let mut stat = unsafe { std::mem::zeroed::<libc::stat>() };
    (unsafe { sys!(SYS_fstat, fd, &raw mut stat) } == 0).then_some(stat)
}
