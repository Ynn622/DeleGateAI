//! macOS 27 hides the pictures beside menu rows unless each row asks for its own. The menu
//! library does not ask yet, so it is done as soon as a row is added to a menu.
use block2::RcBlock;
use objc2::{msg_send, sel};
use objc2_app_kit::{NSMenu, NSMenuDidAddItemNotification};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSObjectProtocol};
use std::ptr::NonNull;

/// `NSMenuItemImageVisibilityVisible`
const VISIBLE: isize = 1;

/// To be called once, on the main thread, before the menu is made.
pub fn show() {
    let added = RcBlock::new(|note: NonNull<NSNotification>| {
        let sender = unsafe { note.as_ref() }.object();
        let Some(menu) = sender.and_then(|o| o.downcast::<NSMenu>().ok()) else {
            return;
        };
        for row in menu.itemArray() {
            // Older systems show pictures anyway and do not know the setting.
            if row.image().is_some() && row.respondsToSelector(sel!(setPreferredImageVisibility:)) {
                let _: () = unsafe { msg_send![&row, setPreferredImageVisibility: VISIBLE] };
            }
        }
    });
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSMenuDidAddItemNotification),
            None,
            None,
            &added,
        )
    };
    // Stays for as long as the app runs.
    std::mem::forget(observer);
}
