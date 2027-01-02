use crate::effect::{Part, effect};
use crate::path::{self, Path, absolute, of_fd};
use crate::wait::timespec;
use crate::{finish, journal, machine, page, sockets, unmodelled};
use libc::{AT_FDCWD, c_char};
use sim_page::{Class, Clock, journal as record, sys};

fn stamp(fd: i32) {
    let times = [timespec(page().now(Clock::Wall)); 2];
    unsafe { sys!(SYS_utimensat, fd, 0, times.as_ptr(), 0) };
}

fn stamp_path(path: &Path) {
    let times = [timespec(page().now(Clock::Wall)); 2];
    let flags = libc::AT_SYMLINK_NOFOLLOW;
    unsafe {
        sys!(
            SYS_utimensat,
            AT_FDCWD,
            path.pointer(),
            times.as_ptr(),
            flags
        )
    };
}

fn stamp_folder(path: &Path) {
    let mut folder = Path::new();
    folder.push(&path.bytes()[..path.bytes().len() - path.name().len()]);
    stamp_path(&folder);
}

pub unsafe fn open_at(directory: i32, name: *const c_char, flags: i32, mode: u32) -> isize {
    let open = || unsafe { sys!(SYS_openat, directory, name, flags, mode) };
    let changes =
        flags & (libc::O_CREAT | libc::O_TRUNC) != 0 && flags & libc::O_TMPFILE != libc::O_TMPFILE;
    if !changes {
        let text = if name.is_null() {
            &[][..]
        } else {
            unsafe { std::ffi::CStr::from_ptr(name) }.to_bytes()
        };
        return machine::open(text).unwrap_or_else(open);
    }
    let path = unsafe { absolute(directory, name) };
    let before = path::stat(&path);
    let empties = flags & libc::O_TRUNC != 0
        && before
            .is_some_and(|stat| stat.st_mode & libc::S_IFMT == libc::S_IFREG && stat.st_size > 0);
    let class = match before {
        None if flags & libc::O_CREAT != 0 => Class::Create,
        Some(_) if empties => Class::Truncate,
        _ => return open(),
    };
    effect(class, &path, 0, |_| {
        if empties && journal::on() {
            let old = unsafe {
                sys!(
                    SYS_openat,
                    AT_FDCWD,
                    path.pointer(),
                    libc::O_RDONLY | libc::O_CLOEXEC,
                    0
                )
            };
            if old >= 0 {
                journal::truncate(old as i32, 0);
                unsafe { sys!(SYS_close, old) };
            }
        }
        let fd = open();
        if fd >= 0 {
            stamp(fd as i32);
            if class == Class::Create {
                stamp_folder(&path);
                journal::appeared(record::CREATE, &path);
            }
        }
        fd
    })
}

#[derive(PartialEq, Eq)]
enum Kind {
    File,
    Channel,
    Terminal,
    Other,
}

fn kind(fd: i32) -> Kind {
    match path::stat_fd(fd).map(|stat| stat.st_mode & libc::S_IFMT) {
        Some(libc::S_IFREG) => Kind::File,
        Some(libc::S_IFIFO | libc::S_IFSOCK) => Kind::Channel,
        Some(libc::S_IFCHR) => Kind::Terminal,
        _ => Kind::Other,
    }
}

fn hand_over(master: i32) {
    let flags = libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC;
    let peer = unsafe { sys!(SYS_ioctl, master, libc::TIOCGPTPEER, flags) } as i32;
    if peer < 0 {
        return;
    }
    let mut asked = libc::pollfd {
        fd: peer,
        events: libc::POLLIN,
        revents: 0,
    };
    let now = timespec(0);
    unsafe {
        sys!(SYS_ppoll, &raw mut asked, 1, &raw const now, 0, 0);
        sys!(SYS_close, peer);
    }
}

unsafe fn write_to(
    fd: i32,
    offset: Option<u64>,
    size: usize,
    mut call: impl FnMut(usize) -> isize,
) -> isize {
    match kind(fd) {
        Kind::Other => call(size),
        Kind::Terminal => {
            let wrote = call(size);
            hand_over(fd);
            wrote
        }
        Kind::Channel => unsafe { sockets::send_to(fd, size, call) },
        Kind::File => effect(Class::Write, &of_fd(fd), size, |part| {
            let size = if part == Part::Half { size / 2 } else { size };
            journal::write(fd, offset, size as u64);
            let result = call(size);
            stamp(fd);
            result
        }),
    }
}

unsafe fn cut(
    parts: *const libc::iovec,
    count: i32,
    total: usize,
    size: usize,
) -> ([libc::iovec; 1], bool) {
    let whole = size == total || count == 0;
    let first = if count == 0 {
        libc::iovec {
            iov_base: std::ptr::null_mut(),
            iov_len: 0,
        }
    } else {
        unsafe { *parts }
    };
    (
        [libc::iovec {
            iov_base: first.iov_base,
            iov_len: first.iov_len.min(size),
        }],
        whole,
    )
}

unsafe fn total(parts: *const libc::iovec, count: i32) -> usize {
    (0..count.max(0) as usize)
        .map(|index| unsafe { (*parts.add(index)).iov_len })
        .sum()
}

unsafe fn sync_one(fd: i32, call: impl Fn() -> isize) -> isize {
    effect(Class::Sync, &of_fd(fd), 0, |_| {
        let result = call();
        if result == 0 {
            journal::synced(fd);
        }
        result
    })
}

pub unsafe fn rename_at(
    from_at: i32,
    from: *const c_char,
    to_at: i32,
    to: *const c_char,
    flags: u32,
) -> isize {
    let (old, new) = unsafe { (absolute(from_at, from), absolute(to_at, to)) };
    if flags & libc::RENAME_EXCHANGE != 0 && journal::on() {
        unmodelled("renameat2 with RENAME_EXCHANGE");
    }
    effect(Class::Rename, &new, 0, |_| {
        let grave = journal::bury(&new);
        let result = unsafe { sys!(SYS_renameat2, from_at, from, to_at, to, flags) };
        if result == 0 {
            stamp_folder(&old);
            stamp_folder(&new);
            journal::renamed(&old, &new, grave);
        }
        result
    })
}

pub unsafe fn unlink_at(directory: i32, name: *const c_char, flags: i32) -> isize {
    let path = unsafe { absolute(directory, name) };
    effect(Class::Unlink, &path, 0, |_| {
        let grave = if flags & libc::AT_REMOVEDIR == 0 {
            journal::bury(&path)
        } else {
            0
        };
        let result = unsafe { sys!(SYS_unlinkat, directory, name, flags) };
        if result == 0 {
            stamp_folder(&path);
            journal::went(&path, grave);
        }
        result
    })
}

unsafe fn mkdir_at(directory: i32, name: *const c_char, mode: libc::mode_t) -> isize {
    let path = unsafe { absolute(directory, name) };
    effect(Class::Mkdir, &path, 0, |_| {
        let result = unsafe { sys!(SYS_mkdirat, directory, name, mode) };
        if result == 0 {
            stamp_path(&path);
            stamp_folder(&path);
            journal::appeared(record::MKDIR, &path);
        }
        result
    })
}

fn new_link(path: &Path, call: impl Fn() -> isize) -> isize {
    effect(Class::Link, path, 0, |_| {
        let result = call();
        if result == 0 {
            stamp_folder(path);
            journal::appeared(record::CREATE, path);
        }
        result
    })
}

unsafe fn resize(fd: i32, size: i64) -> isize {
    effect(Class::Truncate, &of_fd(fd), 0, |_| {
        journal::truncate(fd, size as u64);
        let result = unsafe { sys!(SYS_ftruncate, fd, size) };
        stamp(fd);
        result
    })
}

unsafe fn allocate(fd: i32, mode: i32, offset: i64, len: i64) -> isize {
    if mode & !libc::FALLOC_FL_KEEP_SIZE != 0 && journal::on() {
        unmodelled("fallocate that changes bytes");
    }
    effect(Class::Truncate, &of_fd(fd), 0, |_| {
        journal::write(fd, Some(offset as u64), len as u64);
        let result = unsafe { sys!(SYS_fallocate, fd, mode, offset, len) };
        stamp(fd);
        result
    })
}

pub unsafe fn copy_range(
    from: i32,
    from_at: *mut i64,
    to: i32,
    to_at: *mut i64,
    len: usize,
    flags: u32,
) -> isize {
    let offset = (!to_at.is_null()).then(|| unsafe { *to_at } as u64);
    let left = path::stat_fd(from).map_or(0, |stat| stat.st_size as usize);
    unsafe {
        write_to(to, offset, len.min(left), |size| {
            sys!(SYS_copy_file_range, from, from_at, to, to_at, size, flags)
        })
    }
}

unsafe fn times(given: *const libc::timespec) -> [libc::timespec; 2] {
    let now = timespec(page().now(Clock::Wall));
    let mut times = if given.is_null() {
        [now, now]
    } else {
        unsafe { *given.cast::<[libc::timespec; 2]>() }
    };
    for time in &mut times {
        if time.tv_nsec == libc::UTIME_NOW {
            *time = now;
        }
    }
    times
}

unsafe fn set_times(
    directory: i32,
    name: *const c_char,
    times: &[libc::timespec; 2],
    flags: i32,
) -> isize {
    unsafe { sys!(SYS_utimensat, directory, name, times.as_ptr(), flags) }
}

unsafe fn from_micros(given: *const libc::timeval) -> [libc::timespec; 2] {
    if given.is_null() {
        return unsafe { times(std::ptr::null()) };
    }
    unsafe { *given.cast::<[libc::timeval; 2]>() }.map(|time| libc::timespec {
        tv_sec: time.tv_sec,
        tv_nsec: time.tv_usec * 1000,
    })
}

fn meta(path: &Path, call: impl Fn() -> isize) -> isize {
    effect(Class::Meta, path, 0, |_| call())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn open(name: *const c_char, flags: i32, mut rest: ...) -> i32 {
    unsafe { open64(name, flags, rest.next_arg::<u32>()) }
}

export! {
    fn open64(name: *const c_char, flags: i32, mode: libc::mode_t) -> i32 {
        finish(open_at(AT_FDCWD, name, flags, mode)) as i32
    }
    fn __open_2(name: *const c_char, flags: i32) -> i32 { open64(name, flags, 0) }
    fn __open64_2(name: *const c_char, flags: i32) -> i32 { open64(name, flags, 0) }
    fn openat(directory: i32, name: *const c_char, flags: i32, mode: libc::mode_t) -> i32 {
        finish(open_at(directory, name, flags, mode)) as i32
    }
    fn openat64(directory: i32, name: *const c_char, flags: i32, mode: libc::mode_t) -> i32 {
        openat(directory, name, flags, mode)
    }
    fn __openat_2(directory: i32, name: *const c_char, flags: i32) -> i32 { openat(directory, name, flags, 0) }
    fn __openat64_2(directory: i32, name: *const c_char, flags: i32) -> i32 { openat(directory, name, flags, 0) }
    fn creat(name: *const c_char, mode: libc::mode_t) -> i32 {
        open64(name, libc::O_CREAT | libc::O_WRONLY | libc::O_TRUNC, mode)
    }
    fn creat64(name: *const c_char, mode: libc::mode_t) -> i32 { creat(name, mode) }

    fn write(fd: i32, buffer: *const libc::c_void, len: usize) -> isize {
        finish(write_to(fd, None, len, |size| sys!(SYS_write, fd, buffer, size)))
    }
    fn pwrite(fd: i32, buffer: *const libc::c_void, len: usize, at: i64) -> isize {
        finish(write_to(fd, Some(at as u64), len, |size| sys!(SYS_pwrite64, fd, buffer, size, at)))
    }
    fn pwrite64(fd: i32, buffer: *const libc::c_void, len: usize, at: i64) -> isize { pwrite(fd, buffer, len, at) }
    fn writev(fd: i32, parts: *const libc::iovec, count: i32) -> isize {
        let len = total(parts, count);
        finish(write_to(fd, None, len, |size| match cut(parts, count, len, size) {
            (_, true) => sys!(SYS_writev, fd, parts, count),
            (first, false) => sys!(SYS_writev, fd, first.as_ptr(), 1),
        }))
    }
    fn pwritev(fd: i32, parts: *const libc::iovec, count: i32, at: i64) -> isize {
        let len = total(parts, count);
        finish(write_to(fd, Some(at as u64), len, |size| match cut(parts, count, len, size) {
            (_, true) => sys!(SYS_pwritev, fd, parts, count, at, 0),
            (first, false) => sys!(SYS_pwritev, fd, first.as_ptr(), 1, at, 0),
        }))
    }
    fn pwritev64(fd: i32, parts: *const libc::iovec, count: i32, at: i64) -> isize { pwritev(fd, parts, count, at) }
    fn copy_file_range(from: i32, from_at: *mut i64, to: i32, to_at: *mut i64, len: usize, flags: u32) -> isize {
        finish(copy_range(from, from_at, to, to_at, len, flags))
    }
    fn sendfile(to: i32, from: i32, from_at: *mut i64, len: usize) -> isize {
        let left = path::stat_fd(from).map_or(0, |stat| stat.st_size as usize);
        finish(write_to(to, None, len.min(left), |size| sys!(SYS_sendfile, to, from, from_at, size)))
    }
    fn sendfile64(to: i32, from: i32, from_at: *mut i64, len: usize) -> isize { sendfile(to, from, from_at, len) }

    fn fsync(fd: i32) -> i32 { finish(sync_one(fd, || sys!(SYS_fsync, fd))) as i32 }
    fn fdatasync(fd: i32) -> i32 { finish(sync_one(fd, || sys!(SYS_fdatasync, fd))) as i32 }
    fn sync() { journal::synced_all() }
    fn syncfs(fd: i32) -> i32 {
        journal::synced_all();
        finish(sys!(SYS_syncfs, fd)) as i32
    }
    fn sync_file_range(fd: i32, at: i64, len: i64, flags: u32) -> i32 {
        finish(sys!(SYS_sync_file_range, fd, at, len, flags)) as i32
    }

    fn rename(from: *const c_char, to: *const c_char) -> i32 { finish(rename_at(AT_FDCWD, from, AT_FDCWD, to, 0)) as i32 }
    fn renameat(from_at: i32, from: *const c_char, to_at: i32, to: *const c_char) -> i32 {
        finish(rename_at(from_at, from, to_at, to, 0)) as i32
    }
    fn renameat2(from_at: i32, from: *const c_char, to_at: i32, to: *const c_char, flags: u32) -> i32 {
        finish(rename_at(from_at, from, to_at, to, flags)) as i32
    }
    fn unlink(name: *const c_char) -> i32 { finish(unlink_at(AT_FDCWD, name, 0)) as i32 }
    fn unlinkat(directory: i32, name: *const c_char, flags: i32) -> i32 {
        finish(unlink_at(directory, name, flags)) as i32
    }
    fn rmdir(name: *const c_char) -> i32 { finish(unlink_at(AT_FDCWD, name, libc::AT_REMOVEDIR)) as i32 }
    fn remove(name: *const c_char) -> i32 {
        let directory = path::stat(&absolute(AT_FDCWD, name)).is_some_and(|stat| stat.st_mode & libc::S_IFMT == libc::S_IFDIR);
        if directory { rmdir(name) } else { unlink(name) }
    }

    fn ftruncate(fd: i32, size: i64) -> i32 { finish(resize(fd, size)) as i32 }
    fn ftruncate64(fd: i32, size: i64) -> i32 { ftruncate(fd, size) }
    fn truncate(name: *const c_char, size: i64) -> i32 {
        let fd = sys!(SYS_openat, AT_FDCWD, name, libc::O_WRONLY | libc::O_CLOEXEC, 0);
        if fd < 0 {
            return finish(fd) as i32;
        }
        let result = resize(fd as i32, size);
        sys!(SYS_close, fd);
        finish(result) as i32
    }
    fn truncate64(name: *const c_char, size: i64) -> i32 { truncate(name, size) }
    fn fallocate(fd: i32, mode: i32, at: i64, len: i64) -> i32 { finish(allocate(fd, mode, at, len)) as i32 }
    fn fallocate64(fd: i32, mode: i32, at: i64, len: i64) -> i32 { fallocate(fd, mode, at, len) }
    fn posix_fallocate(fd: i32, at: i64, len: i64) -> i32 { -allocate(fd, 0, at, len) as i32 }
    fn posix_fallocate64(fd: i32, at: i64, len: i64) -> i32 { posix_fallocate(fd, at, len) }

    fn mkdir(name: *const c_char, mode: libc::mode_t) -> i32 { finish(mkdir_at(AT_FDCWD, name, mode)) as i32 }
    fn mkdirat(directory: i32, name: *const c_char, mode: libc::mode_t) -> i32 {
        finish(mkdir_at(directory, name, mode)) as i32
    }
    fn link(from: *const c_char, to: *const c_char) -> i32 { linkat(AT_FDCWD, from, AT_FDCWD, to, 0) }
    fn linkat(from_at: i32, from: *const c_char, to_at: i32, to: *const c_char, flags: i32) -> i32 {
        finish(new_link(&absolute(to_at, to), || sys!(SYS_linkat, from_at, from, to_at, to, flags))) as i32
    }
    fn symlink(target: *const c_char, name: *const c_char) -> i32 { symlinkat(target, AT_FDCWD, name) }
    fn symlinkat(target: *const c_char, directory: i32, name: *const c_char) -> i32 {
        finish(new_link(&absolute(directory, name), || sys!(SYS_symlinkat, target, directory, name))) as i32
    }

    fn chmod(name: *const c_char, mode: libc::mode_t) -> i32 {
        finish(meta(&absolute(AT_FDCWD, name), || sys!(SYS_fchmodat, AT_FDCWD, name, mode))) as i32
    }
    fn fchmod(fd: i32, mode: libc::mode_t) -> i32 {
        finish(meta(&of_fd(fd), || sys!(SYS_fchmod, fd, mode))) as i32
    }

    fn utimensat(directory: i32, name: *const c_char, given: *const libc::timespec, flags: i32) -> i32 {
        finish(set_times(directory, name, &times(given), flags)) as i32
    }
    fn futimens(fd: i32, given: *const libc::timespec) -> i32 {
        finish(set_times(fd, std::ptr::null(), &times(given), 0)) as i32
    }
    fn utimes(name: *const c_char, given: *const libc::timeval) -> i32 {
        finish(set_times(AT_FDCWD, name, &from_micros(given), 0)) as i32
    }
    fn lutimes(name: *const c_char, given: *const libc::timeval) -> i32 {
        finish(set_times(AT_FDCWD, name, &from_micros(given), libc::AT_SYMLINK_NOFOLLOW)) as i32
    }
    fn futimes(fd: i32, given: *const libc::timeval) -> i32 {
        finish(set_times(fd, std::ptr::null(), &from_micros(given), 0)) as i32
    }
    fn utime(name: *const c_char, given: *const libc::utimbuf) -> i32 {
        let times = if given.is_null() {
            times(std::ptr::null())
        } else {
            [(*given).actime, (*given).modtime].map(|seconds| libc::timespec { tv_sec: seconds, tv_nsec: 0 })
        };
        finish(set_times(AT_FDCWD, name, &times, 0)) as i32
    }

    fn mmap(at: *mut libc::c_void, len: usize, access: i32, flags: i32, fd: i32, offset: i64) -> *mut libc::c_void {
        let result = sys!(SYS_mmap, at, len, access, flags, fd, offset);
        if fd >= 0 && flags & libc::MAP_SHARED != 0 && access & libc::PROT_WRITE != 0 && journal::on() {
            let path = of_fd(fd);
            if path.inside(path::root(page()).bytes()) && !path.bytes().ends_with(b"-shm") {
                unmodelled("writes through a shared mapping of a file");
            }
        }
        finish(result) as *mut libc::c_void
    }
    fn mmap64(at: *mut libc::c_void, len: usize, access: i32, flags: i32, fd: i32, offset: i64) -> *mut libc::c_void {
        mmap(at, len, access, flags, fd, offset)
    }
}
