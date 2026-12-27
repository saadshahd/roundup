//! System calls without libc: libc's own entry points are the ones that the shim replaces.

pub const CWD: usize = libc::AT_FDCWD as isize as usize;

/// Returns what the kernel returns: a negative errno on failure.
///
/// # Safety
/// The same as the system call's.
#[inline(always)]
pub unsafe fn call(number: libc::c_long, args: [usize; 6]) -> isize {
    let result: isize;
    unsafe {
        std::arch::asm!(
            "syscall",
            inlateout("rax") number as isize => result,
            in("rdi") args[0],
            in("rsi") args[1],
            in("rdx") args[2],
            in("r10") args[3],
            in("r8") args[4],
            in("r9") args[5],
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
    result
}

/// [`call`] with the arguments given one by one; missing ones are zero.
#[macro_export]
macro_rules! sys {
    ($number:ident $(, $arg:expr)* $(,)?) => {{
        #[allow(unused_mut, unused_assignments)]
        let args = {
            let mut args = [0usize; 6];
            let mut next = 0;
            $( args[next] = $arg as usize; next += 1; )*
            let _ = next;
            args
        };
        $crate::raw::call(libc::$number, args)
    }};
}
