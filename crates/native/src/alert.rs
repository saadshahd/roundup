use objc2::{
    MainThreadMarker, msg_send,
    rc::Retained,
    runtime::Bool,
    runtime::{AnyClass, AnyObject},
};
use objc2_foundation::NSString;
use tauri::{AppHandle, Runtime};

pub fn removal_alert<R: Runtime>(
    app: &AppHandle<R>,
    title: String,
    message: String,
    labels: [String; 3],
    answer: impl FnOnce(&'static str) + Send + 'static,
) -> tauri::Result<()> {
    app.run_on_main_thread(move || {
        let (Some(_main), Some(class)) = (MainThreadMarker::new(), AnyClass::get(c"NSAlert"))
        else {
            log::warn!(target: "roundup::shell", "native removal alert unavailable");
            answer("cancel");
            return;
        };
        // SAFETY: NSAlert and its retained buttons live entirely on AppKit's main thread;
        // runModal keeps them alive until the native response is delivered.
        unsafe {
            let alert: Retained<AnyObject> = msg_send![class, new];
            let _: () = msg_send![&*alert, setMessageText: &*NSString::from_str(&title)];
            let _: () = msg_send![&*alert, setInformativeText: &*NSString::from_str(&message)];
            let _: () = msg_send![&*alert, setAlertStyle: 1usize];
            for (index, label) in labels.iter().enumerate() {
                let button: Retained<AnyObject> =
                    msg_send![&*alert, addButtonWithTitle: &*NSString::from_str(label)];
                let key = match index {
                    0 => "\r",
                    2 => "\u{1b}",
                    _ => "",
                };
                let _: () = msg_send![&*button, setKeyEquivalent: &*NSString::from_str(key)];
                let _: () = msg_send![&*button, setKeyEquivalentModifierMask: 0usize];
                if index == 1 {
                    let _: () = msg_send![&*button, setHasDestructiveAction: Bool::YES];
                }
            }
            let response: isize = msg_send![&*alert, runModal];
            answer(match response {
                1000 => "this",
                1001 => "all",
                _ => "cancel",
            });
        }
    })
}

pub fn question_alert<R: Runtime>(
    app: &AppHandle<R>,
    title: String,
    message: String,
    labels: [String; 2],
    suppress: Option<String>,
    answer: impl FnOnce(bool, bool) + Send + 'static,
) -> tauri::Result<()> {
    app.run_on_main_thread(move || {
        let (Some(_main), Some(class)) = (MainThreadMarker::new(), AnyClass::get(c"NSAlert"))
        else {
            log::warn!(target: "roundup::shell", "native question alert unavailable");
            answer(false, false);
            return;
        };
        // SAFETY: as `removal_alert`: the alert lives on AppKit's main thread until runModal returns.
        unsafe {
            let alert: Retained<AnyObject> = msg_send![class, new];
            let _: () = msg_send![&*alert, setMessageText: &*NSString::from_str(&title)];
            let _: () = msg_send![&*alert, setInformativeText: &*NSString::from_str(&message)];
            let _: () = msg_send![&*alert, setAlertStyle: 1usize];
            for (index, label) in labels.iter().enumerate() {
                let button: Retained<AnyObject> =
                    msg_send![&*alert, addButtonWithTitle: &*NSString::from_str(label)];
                let key = if index == 0 { "\r" } else { "\u{1b}" };
                let _: () = msg_send![&*button, setKeyEquivalent: &*NSString::from_str(key)];
                let _: () = msg_send![&*button, setKeyEquivalentModifierMask: 0usize];
            }
            if let Some(label) = &suppress {
                let _: () = msg_send![&*alert, setShowsSuppressionButton: Bool::YES];
                let checkbox: Retained<AnyObject> = msg_send![&*alert, suppressionButton];
                let _: () = msg_send![&*checkbox, setTitle: &*NSString::from_str(label)];
            }
            let response: isize = msg_send![&*alert, runModal];
            let ticked = suppress.is_some() && {
                let checkbox: Retained<AnyObject> = msg_send![&*alert, suppressionButton];
                let state: isize = msg_send![&*checkbox, state];
                state == 1
            };
            answer(response == 1000, ticked);
        }
    })
}
