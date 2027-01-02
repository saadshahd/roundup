#![cfg(all(target_os = "linux", target_arch = "x86_64", not(test)))]

macro_rules! export {
    ($(fn $name:ident($($arg:ident: $type:ty),* $(,)?) $(-> $ret:ty)? $body:block)+) => {
        $(
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $name($($arg: $type),*) $(-> $ret)? {
                #[allow(unused_unsafe)]
                unsafe { $body }
            }
        )+
    };
}

mod cond;
mod direct;
mod effect;
mod files;
mod journal;
mod machine;
mod path;
mod process;
mod random;
mod sockets;
mod time;
mod wait;

use sim_page::{Page, sys};
use std::ptr::null_mut;
use std::sync::atomic::{
    AtomicBool, AtomicPtr, AtomicU64,
    Ordering::{Relaxed, SeqCst},
};

static PAGE: AtomicPtr<Page> = AtomicPtr::new(null_mut());
static TARGET: AtomicBool = AtomicBool::new(false);
static ROOT_DEVICE: AtomicU64 = AtomicU64::new(0);

fn die(why: &str) -> ! {
    unsafe {
        for part in ["sim-shim: ", why, "\n"] {
            sys!(SYS_write, 2, part.as_ptr(), part.len());
        }
        sys!(SYS_exit_group, 97);
    }
    unreachable!()
}

fn page() -> &'static Page {
    let page = PAGE.load(Relaxed);
    if page.is_null() {
        attach()
    } else {
        unsafe { &*page }
    }
}

fn is_target() -> bool {
    TARGET.load(Relaxed)
}

#[cold]
fn attach() -> &'static Page {
    let page = unsafe {
        let path = libc::getenv(c"SIM_SHM".as_ptr());
        if path.is_null() {
            die("loaded without SIM_SHM, the path of the world's page");
        }
        Page::map(std::ffi::CStr::from_ptr(path)).unwrap_or_else(|why| die(why))
    };
    if page.magic.load(SeqCst) != sim_page::MAGIC {
        die("SIM_SHM is not a page of this version of the simulator");
    }
    PAGE.store(std::ptr::from_ref(page).cast_mut(), Relaxed);

    let mut name = [0; sim_page::NAME];
    TARGET.store(
        sim_page::get(&page.target, &mut name) == path::program().name(),
        Relaxed,
    );
    ROOT_DEVICE.store(path::root_device(page), Relaxed);
    stay_in_memory();
    random::enter();
    wait::accept_signals();
    direct::catch();
    widen();
    unsafe { libc::pthread_atfork(None, None, Some(forked)) };
    page
}

fn stay_in_memory() {
    let pages = libc::MCL_CURRENT | libc::MCL_FUTURE | libc::MCL_ONFAULT;
    if unsafe { sys!(SYS_mlockall, pages) } != 0 {
        die("the kernel does not lock the memory of a program");
    }
}

fn widen() {
    unsafe {
        let mut limit = std::mem::zeroed::<libc::rlimit>();
        libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut limit);
        let last = limit.rlim_cur.min(4096) - 1;
        let root = sys!(SYS_openat, libc::AT_FDCWD, c"/".as_ptr(), libc::O_PATH);
        let copy = sys!(SYS_fcntl, root, libc::F_DUPFD, last);
        sys!(SYS_close, copy);
        sys!(SYS_close, root);
    }
}

extern "C" fn forked() {
    TARGET.store(false, Relaxed);
    random::enter();
    process::forget_timer();
    direct::dispatch();
}

extern "C" fn start() {
    let page = page();
    let program = path::program();
    let mut name = [0; sim_page::NAME];
    for slow in &page.slow {
        let delay = slow.delay.load(Relaxed);
        if delay != 0 && sim_page::get(&slow.name, &mut name) == program.name() {
            wait::sleep_for(sim_page::Wait::Slow, delay);
        }
    }
}

#[used]
#[unsafe(link_section = ".init_array")]
static START: extern "C" fn() = start;

fn finish(result: isize) -> isize {
    if (-4095..0).contains(&result) {
        unsafe { *libc::__errno_location() = -result as i32 };
        -1
    } else {
        result
    }
}

fn unmodelled(what: &str) {
    let page = page();
    if page.unmodelled.swap(1, SeqCst) == 0 {
        let mut text = path::Path::new();
        text.push(path::program().name());
        text.push(b": ");
        text.push(what.as_bytes());
        sim_page::put(&page.unmodelled_text, text.bytes());
    }
}
