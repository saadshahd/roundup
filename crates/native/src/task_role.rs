use std::io;

use mach2::kern_return::KERN_SUCCESS;
use mach2::mach_types::task_t;
use mach2::task::task_policy_set;
use mach2::traps::mach_task_self;

const CATEGORY_POLICY: u32 = 1;
const DEFAULT_APPLICATION: i32 = 7;

pub fn allow_raised_threads() -> io::Result<()> {
    let mut role = DEFAULT_APPLICATION;
    // SAFETY: the task is this process, and the category policy is one integer that outlives the call.
    let code = unsafe {
        let task: task_t = mach_task_self();
        task_policy_set(task, CATEGORY_POLICY, &raw mut role, 1)
    };
    if code == KERN_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::other(format!("task_policy_set answered {code}")))
    }
}

#[cfg(all(test, feature = "app"))]
pub(crate) mod tests {
    use super::*;
    use mach2::task::task_policy_get;

    fn role() -> i32 {
        let (mut role, mut count, mut default) = (0, 1, 0);
        // SAFETY: the task is this process, and all three outputs outlive the call.
        let code = unsafe {
            task_policy_get(
                mach_task_self(),
                CATEGORY_POLICY,
                &raw mut role,
                &raw mut count,
                &raw mut default,
            )
        };
        assert_eq!(code, KERN_SUCCESS);
        role
    }

    pub fn es8859d_the_process_takes_a_role_that_lets_threads_rise() {
        assert_ne!(role(), DEFAULT_APPLICATION);
        assert!(allow_raised_threads().is_ok());
        assert_eq!(role(), DEFAULT_APPLICATION);
    }
}
