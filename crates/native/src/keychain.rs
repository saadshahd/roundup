use std::ffi::c_void;

const UNLOCK_STATE: u32 = 1;

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecKeychainGetStatus(keychain: *const c_void, status: *mut u32) -> i32;
}

pub fn keychain_locked() -> bool {
    let mut status = 0u32;
    let code = unsafe { SecKeychainGetStatus(std::ptr::null(), &mut status) };
    code == 0 && status & UNLOCK_STATE == 0
}
