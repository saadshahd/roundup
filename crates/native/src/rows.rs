use objc2::{AllocAnyThread, MainThreadMarker, rc::Retained, runtime::NSObjectProtocol, sel};
use objc2_app_kit::{
    NSApplication, NSColor, NSImage, NSImageSymbolConfiguration, NSMenu, NSMenuItem,
    NSMenuItemBadge,
};
use objc2_foundation::{NSArray, NSString};

use crate::look::{Look, Tone};

fn dark(mtm: MainThreadMarker) -> bool {
    NSApplication::sharedApplication(mtm)
        .effectiveAppearance()
        .name()
        .to_string()
        .contains("Dark")
}

fn disc(symbol: &str, tone: Tone, dark: bool) -> Option<Retained<NSImage>> {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(symbol),
        None,
    )?;
    let (red, green, blue) = tone.srgb(dark);
    let fill = NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, 1.0);
    let white = NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 1.0);
    let palette = NSArray::from_slice(&[&*white, &*fill]);
    image.imageWithSymbolConfiguration(&NSImageSymbolConfiguration::configurationWithPaletteColors(
        &palette,
    ))
}

pub fn apply(menu: &NSMenu, looks: &[Look], mtm: MainThreadMarker) {
    let dark = dark(mtm);
    for (index, look) in looks.iter().enumerate() {
        let Ok(position) = isize::try_from(index) else {
            return;
        };
        if position >= menu.numberOfItems() {
            return;
        }
        let Some(item) = menu.itemAtIndex(position) else {
            return;
        };
        match look {
            Look::Plain => {}
            Look::Head => {
                if item.isSectionHeader() {
                    continue;
                }
                let head = NSMenuItem::sectionHeaderWithTitle(&item.title(), mtm);
                menu.removeItemAtIndex(position);
                menu.insertItem_atIndex(&head, position);
            }
            Look::Agent {
                subtitle,
                badge,
                symbol,
                tone,
            } => {
                if item.respondsToSelector(sel!(setSubtitle:)) {
                    item.setSubtitle(Some(&NSString::from_str(subtitle)));
                }
                if item.respondsToSelector(sel!(setBadge:)) {
                    let badge = badge.as_deref().map(|text| {
                        NSMenuItemBadge::initWithString(
                            NSMenuItemBadge::alloc(),
                            &NSString::from_str(text),
                        )
                    });
                    item.setBadge(badge.as_deref());
                }
                item.setImage(disc(symbol, *tone, dark).as_deref());
            }
        }
    }
}

pub type TrayRow = (String, String, bool);

pub fn set_tray_menu<R: tauri::Runtime>(
    tray: &tauri::tray::TrayIcon<R>,
    rows: Vec<TrayRow>,
    looks: Vec<Look>,
) -> Result<(), crate::Error> {
    use muda::{ContextMenu, Menu, MenuItem};
    tray.with_inner_tray_icon(move |inner| {
        let menu = Menu::new();
        for (id, title, enabled) in rows {
            menu.append(&MenuItem::with_id(id, title, enabled, None))?;
        }
        if let Some(mtm) = MainThreadMarker::new() {
            // SAFETY: Muda's accessor is a live NSMenu while `menu` is alive, on this thread.
            if let Some(native) = unsafe { Retained::retain(menu.ns_menu().cast::<NSMenu>()) } {
                apply(&native, &looks, mtm);
            }
        }
        inner.set_menu(Some(Box::new(menu)));
        Ok(())
    })?
}

pub fn watch_menu_tracking(changed: impl Fn(bool) + 'static) -> bool {
    use block2::RcBlock;
    use objc2_foundation::{NSNotification, NSNotificationCenter};
    use std::{ptr::NonNull, rc::Rc};

    if MainThreadMarker::new().is_none() {
        return false;
    }
    let changed = Rc::new(changed);
    let center = NSNotificationCenter::defaultCenter();
    for (name, open) in [
        ("NSMenuDidBeginTrackingNotification", true),
        ("NSMenuDidEndTrackingNotification", false),
    ] {
        let changed = Rc::clone(&changed);
        let block = RcBlock::new(move |_notification: NonNull<NSNotification>| changed(open));
        // SAFETY: AppKit posts menu tracking on the main thread; the block owns its captures.
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(&NSString::from_str(name)),
                None,
                None,
                &block,
            )
        };
        std::mem::forget(token);
    }
    true
}

pub fn style_tray<R: tauri::Runtime>(
    tray: &tauri::tray::TrayIcon<R>,
    looks: Vec<Look>,
) -> tauri::Result<()> {
    tray.with_inner_tray_icon(move |inner| {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        if let Some(menu) = inner.ns_status_item().and_then(|item| item.menu(mtm)) {
            apply(&menu, &looks, mtm);
        }
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::look::Tone;

    pub(crate) fn u5959a_looks_past_the_last_item_are_ignored() {
        let main = MainThreadMarker::new().expect("main-thread harness");
        let menu = NSMenu::new(main);
        let item = NSMenuItem::new(main);
        item.setTitle(&NSString::from_str("Logo Design"));
        menu.addItem(&item);
        let agent = || Look::Agent {
            subtitle: "Ready".into(),
            badge: None,
            symbol: "checkmark.circle.fill",
            tone: Tone::Accent,
        };
        apply(&menu, &[agent(), agent(), Look::Head], main);
        assert_eq!(menu.numberOfItems(), 1);
    }
}
