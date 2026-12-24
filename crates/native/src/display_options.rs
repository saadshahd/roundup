use block2::RcBlock;
use objc2::{
    MainThreadMarker, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, ProtocolObject},
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSObjectProtocol, NSString};
use std::{cell::RefCell, ptr::NonNull};

type Token = Retained<ProtocolObject<dyn NSObjectProtocol>>;
struct Observer(Retained<NSNotificationCenter>, Token);
impl Drop for Observer {
    fn drop(&mut self) {
        // SAFETY: removal uses the center and token that created this registration.
        unsafe {
            self.0.removeObserver((*self.1).as_ref());
        }
    }
}
thread_local! { static OBSERVERS: RefCell<Vec<Observer>> = const { RefCell::new(Vec::new()) }; }

pub fn watch_transparency(changed: impl Fn(bool) + 'static) {
    watch(
        // SAFETY: `watch` hands over the shared NSWorkspace on the main thread.
        |workspace| unsafe { msg_send![workspace, accessibilityDisplayShouldReduceTransparency] },
        changed,
    );
}

pub fn watch_reduce_motion(changed: impl Fn(bool) + 'static) {
    watch(
        // SAFETY: `watch` hands over the shared NSWorkspace on the main thread.
        |workspace| unsafe { msg_send![workspace, accessibilityDisplayShouldReduceMotion] },
        changed,
    );
}

fn watch(option: fn(&AnyObject) -> bool, changed: impl Fn(bool) + 'static) {
    let Some(_main) = MainThreadMarker::new() else {
        changed(true);
        return;
    };
    let Some(class) = AnyClass::get(c"NSWorkspace") else {
        changed(true);
        return;
    };
    // SAFETY: NSWorkspace's shared instance and notification center are retained AppKit objects.
    let workspace: Retained<AnyObject> = unsafe { msg_send![class, sharedWorkspace] };
    let center: Retained<NSNotificationCenter> =
        unsafe { msg_send![&*workspace, notificationCenter] };
    let read = move || option(&workspace);
    changed(read());
    let block = RcBlock::new(move |_notification: NonNull<NSNotification>| changed(read()));
    // SAFETY: AppKit delivers workspace accessibility changes on the main thread; the block owns its captures.
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(&NSString::from_str(
                "NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification",
            )),
            None,
            None,
            &block,
        )
    };
    OBSERVERS.with(|observers| observers.borrow_mut().push(Observer(center, token)));
}
