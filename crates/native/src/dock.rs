use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
};

use muda::{ContextMenu, Menu, MenuItem};
use objc2::{
    MainThreadMarker, ffi,
    rc::Retained,
    runtime::{AnyObject, Sel},
    sel,
};
use objc2_app_kit::{NSApplication, NSMenu};

use crate::Error;

thread_local! {
    static CURRENT: RefCell<Weak<RefCell<Section>>> = const { RefCell::new(Weak::new()) };
}

pub struct Row {
    pub title: String,
    pub action: Option<String>,
}

impl Row {
    pub fn plain(title: impl Into<String>, action: Option<String>) -> Self {
        Self {
            title: title.into(),
            action,
        }
    }
}

type Rows = Vec<Row>;

struct Section {
    refresh: Box<dyn Fn() -> Rows>,
    failure: Box<dyn Fn(Error)>,
    menu: Menu,
    actions: HashMap<String, String>,
}

impl Section {
    fn refresh(&mut self) -> Result<(), Error> {
        let menu = Menu::new();
        let mut actions = HashMap::new();
        for row in (self.refresh)() {
            let item = MenuItem::new(row.title.replace('&', "&&"), row.action.is_some(), None);
            if let Some(action) = row.action {
                actions.insert(item.id().as_ref().to_owned(), action);
            }
            menu.append(&item)?;
        }
        self.menu = menu;
        self.actions = actions;
        Ok(())
    }
}

pub struct DockMenu {
    section: Rc<RefCell<Section>>,
}

impl DockMenu {
    pub fn install(
        refresh: impl Fn() -> Rows + 'static,
        failure: impl Fn(Error) + 'static,
    ) -> Result<Self, Error> {
        let main = MainThreadMarker::new().ok_or(Error::DockOffMainThread)?;
        if CURRENT.with_borrow(|current| current.upgrade().is_some()) {
            return Err(Error::DockInstalled);
        }
        let app = NSApplication::sharedApplication(main);
        let delegate = app.delegate().ok_or(Error::DockNoDelegate)?;
        let object: &AnyObject = delegate.as_ref();
        let class = object.class();
        let selector = sel!(applicationDockMenu:);
        let callback: unsafe extern "C-unwind" fn(&AnyObject, Sel, &NSApplication) -> *mut NSMenu =
            dock_menu;
        // SAFETY: Objective-C's IMP erases the function signature. The @ selector takes
        // self, _cmd and NSApplication*, returning NSMenu*. @ encodes object pointers.
        let implementation = unsafe {
            std::mem::transmute::<
                unsafe extern "C-unwind" fn(&AnyObject, Sel, &NSApplication) -> *mut NSMenu,
                objc2::runtime::Imp,
            >(callback)
        };
        if let Some(method) = class.instance_method(selector) {
            if !std::ptr::fn_addr_eq(method.implementation(), implementation) {
                return Err(Error::DockCallbackConflict);
            }
        } else {
            // SAFETY: only add an absent selector, on the main thread. Existing methods,
            // the delegate instance, ivars and runtime state stay intact.
            let registered = unsafe {
                ffi::class_addMethod(
                    std::ptr::from_ref(class).cast_mut(),
                    selector,
                    implementation,
                    c"@@:@".as_ptr(),
                )
            };
            if !registered.as_bool() {
                return Err(Error::DockCallbackRefused);
            }
        }
        if !class
            .instance_method(selector)
            .is_some_and(|method| std::ptr::fn_addr_eq(method.implementation(), implementation))
        {
            return Err(Error::DockCallbackMissing);
        }
        let mut section = Section {
            refresh: Box::new(refresh),
            failure: Box::new(failure),
            menu: Menu::new(),
            actions: HashMap::new(),
        };
        section.refresh()?;
        let section = Rc::new(RefCell::new(section));
        CURRENT.with_borrow_mut(|current| *current = Rc::downgrade(&section));
        Ok(Self { section })
    }

    pub fn chosen(&self, native_id: &str) -> Option<String> {
        self.section.borrow().actions.get(native_id).cloned()
    }
}

unsafe extern "C-unwind" fn dock_menu(
    _delegate: &AnyObject,
    _selector: Sel,
    _application: &NSApplication,
) -> *mut NSMenu {
    let Some(section) = CURRENT.with_borrow(Weak::upgrade) else {
        return std::ptr::null_mut();
    };
    let mut section = section.borrow_mut();
    if let Err(error) = section.refresh() {
        section.actions.clear();
        (section.failure)(error);
        return std::ptr::null_mut();
    }
    // SAFETY: Muda's public accessor is a live NSMenu while Section owns its Menu.
    let Some(menu) = (unsafe { Retained::retain(section.menu.ns_menu().cast::<NSMenu>()) }) else {
        return std::ptr::null_mut();
    };
    drop(section);
    Retained::autorelease_return(menu)
}

#[cfg(test)]
pub(crate) mod tests;
