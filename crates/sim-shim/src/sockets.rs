//! Sockets and pipes: sends as effects, and the time limits `SO_RCVTIMEO` and `SO_SNDTIMEO`.
//!
//! The kernel keeps a socket's limit across `dup`, `fork` and `exec`, so the limit stays there, [`FAR`] later than the
//! program asked: too late to end a wait in real time, and easy to read back.

use crate::effect::{Part, effect};
use crate::path::Path;
use crate::{finish, page, wait};
use sim_page::{Class, Clock, Wait, sys};
use std::sync::atomic::Ordering::Relaxed;

const FAR: i64 = 1_000_000;

fn is_limit(level: i32, option: i32) -> bool {
    level == libc::SOL_SOCKET && (option == libc::SO_RCVTIMEO || option == libc::SO_SNDTIMEO)
}

unsafe fn limit(fd: i32, option: i32) -> Option<u64> {
    if page().socket_limits.load(Relaxed) == 0 {
        return None;
    }
    let mut time = libc::timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    let mut len = size_of::<libc::timeval>() as libc::socklen_t;
    let result = unsafe {
        sys!(
            SYS_getsockopt,
            fd,
            libc::SOL_SOCKET,
            option,
            &raw mut time,
            &raw mut len
        )
    };
    (result == 0 && time.tv_sec >= FAR)
        .then(|| (time.tv_sec - FAR) as u64 * 1_000_000_000 + time.tv_usec as u64 * 1000)
}

/// Runs a call that can block on `fd` within the socket's own time limit.
unsafe fn within(fd: i32, option: i32, call: impl FnMut() -> isize) -> isize {
    let mut call = call;
    match unsafe { limit(fd, option) } {
        None => call(),
        Some(nanos) => {
            let deadline = page().now(Clock::Mono) + nanos;
            wait::until(Wait::Socket, Clock::Mono, deadline, call)
                .unwrap_or(-(libc::EAGAIN as isize))
        }
    }
}

unsafe fn receiving(fd: i32, call: impl FnMut() -> isize) -> isize {
    unsafe { within(fd, libc::SO_RCVTIMEO, call) }
}

/// The name of a socket's far or own end; without one, just what it is.
unsafe fn name(fd: i32) -> Path {
    let mut path = Path::new();
    path.push(b"socket");
    for number in [libc::SYS_getpeername, libc::SYS_getsockname] {
        let mut address = unsafe { std::mem::zeroed::<libc::sockaddr_un>() };
        let mut len = size_of::<libc::sockaddr_un>() as libc::socklen_t;
        let args = [
            fd as usize,
            &raw mut address as usize,
            &raw mut len as usize,
            0,
            0,
            0,
        ];
        let result = unsafe { sim_page::raw::call(number, args) };
        if result == 0 && i32::from(address.sun_family) == libc::AF_UNIX && address.sun_path[0] != 0
        {
            path.push(b":");
            for byte in address.sun_path.iter().take_while(|byte| **byte != 0) {
                path.push(&[*byte as u8]);
            }
            break;
        }
    }
    path
}

/// `call` sends `size` bytes, or the number it is given.
pub unsafe fn send_to(fd: i32, size: usize, mut call: impl FnMut(usize) -> isize) -> isize {
    unsafe {
        let name = name(fd);
        effect(Class::Send, &name, size, |part| {
            let size = if part == Part::Half { size / 2 } else { size };
            within(fd, libc::SO_SNDTIMEO, || call(size))
        })
    }
}

export! {
    fn setsockopt(fd: i32, level: i32, option: i32, value: *const libc::c_void, len: libc::socklen_t) -> i32 {
        if is_limit(level, option) && len as usize >= size_of::<libc::timeval>() {
            let mut time = *value.cast::<libc::timeval>();
            if time.tv_sec != 0 || time.tv_usec != 0 {
                time.tv_sec = time.tv_sec.min(i64::from(i32::MAX)) + FAR;
                page().socket_limits.store(1, Relaxed);
            }
            return finish(sys!(SYS_setsockopt, fd, level, option, &raw const time, size_of_val(&time))) as i32;
        }
        finish(sys!(SYS_setsockopt, fd, level, option, value, len)) as i32
    }

    fn getsockopt(fd: i32, level: i32, option: i32, value: *mut libc::c_void, len: *mut libc::socklen_t) -> i32 {
        let result = sys!(SYS_getsockopt, fd, level, option, value, len);
        if result == 0 && is_limit(level, option) && *len as usize >= size_of::<libc::timeval>() {
            let time = value.cast::<libc::timeval>();
            if (*time).tv_sec >= FAR {
                (*time).tv_sec -= FAR;
            }
        }
        finish(result) as i32
    }

    fn read(fd: i32, buffer: *mut libc::c_void, len: usize) -> isize {
        finish(receiving(fd, || sys!(SYS_read, fd, buffer, len)))
    }

    fn __read_chk(fd: i32, buffer: *mut libc::c_void, len: usize, _size: usize) -> isize {
        read(fd, buffer, len)
    }

    fn readv(fd: i32, parts: *const libc::iovec, count: i32) -> isize {
        finish(receiving(fd, || sys!(SYS_readv, fd, parts, count)))
    }

    fn recv(fd: i32, buffer: *mut libc::c_void, len: usize, flags: i32) -> isize {
        finish(receiving(fd, || sys!(SYS_recvfrom, fd, buffer, len, flags, 0, 0)))
    }

    fn recvfrom(
        fd: i32, buffer: *mut libc::c_void, len: usize, flags: i32, address: *mut libc::sockaddr,
        address_len: *mut libc::socklen_t,
    ) -> isize {
        finish(receiving(fd, || sys!(SYS_recvfrom, fd, buffer, len, flags, address, address_len)))
    }

    fn recvmsg(fd: i32, message: *mut libc::msghdr, flags: i32) -> isize {
        finish(receiving(fd, || sys!(SYS_recvmsg, fd, message, flags)))
    }

    fn accept(fd: i32, address: *mut libc::sockaddr, len: *mut libc::socklen_t) -> i32 {
        accept4(fd, address, len, 0)
    }

    fn accept4(fd: i32, address: *mut libc::sockaddr, len: *mut libc::socklen_t, flags: i32) -> i32 {
        finish(receiving(fd, || sys!(SYS_accept4, fd, address, len, flags))) as i32
    }

    fn send(fd: i32, buffer: *const libc::c_void, len: usize, flags: i32) -> isize {
        finish(send_to(fd, len, |size| sys!(SYS_sendto, fd, buffer, size, flags, 0, 0)))
    }

    fn sendto(
        fd: i32, buffer: *const libc::c_void, len: usize, flags: i32, address: *const libc::sockaddr,
        address_len: libc::socklen_t,
    ) -> isize {
        finish(send_to(fd, len, |size| sys!(SYS_sendto, fd, buffer, size, flags, address, address_len)))
    }

    fn sendmsg(fd: i32, message: *const libc::msghdr, flags: i32) -> isize {
        finish(send_to(fd, 1, |_| sys!(SYS_sendmsg, fd, message, flags)))
    }
}
