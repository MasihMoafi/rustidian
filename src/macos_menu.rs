//! macOS native menu bar: the File actions (Open file…, Open folder…) live in
//! the system menu bar with the same shortcuts and availability gate as the
//! custom title bar drawn on the other platforms.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuItem};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};

use rustidian::native_picker::Kind;

static ENABLED: AtomicBool = AtomicBool::new(false);
static PENDING: Mutex<Vec<Kind>> = Mutex::new(Vec::new());
static WAKER: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

thread_local! {
    /// The two File menu items, in `Kind` order. AppKit objects stay on the
    /// main thread, where the menu is installed and updated.
    static ITEMS: RefCell<Vec<Retained<NSMenuItem>>> = const { RefCell::new(Vec::new()) };
    static DEFAULT_SHORTCUT: RefCell<[bool; 2]> = const { RefCell::new([true, true]) };
}

fn kind_index(kind: Kind) -> usize {
    match kind {
        Kind::File => 0,
        Kind::Folder => 1,
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "RustidianFileMenuTarget"]
    struct FileMenuTarget;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for FileMenuTarget {}

    impl FileMenuTarget {
        // SAFETY: the selector matches the menu item's action.
        #[unsafe(method(openFile:))]
        fn open_file(&self, _item: &NSMenuItem) {
            request(Kind::File, "menu_open_file");
        }

        // SAFETY: the selector matches the menu item's action.
        #[unsafe(method(openFolder:))]
        fn open_folder(&self, _item: &NSMenuItem) {
            request(Kind::Folder, "menu_open_folder");
        }

        // SAFETY: AppKit asks this before enabling an auto-enabled item.
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, _item: &NSMenuItem) -> bool {
            ENABLED.load(Ordering::Relaxed)
        }
    }
);

impl FileMenuTarget {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        // SAFETY: `NSObject`'s `init` takes and returns the allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

fn request(kind: Kind, mark: &str) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    crate::phase_log::mark(mark);
    if let Ok(mut pending) = PENDING.lock() {
        pending.push(kind);
    }
    if let Some(waker) = WAKER.get() {
        waker();
    }
}

/// Add the File menu to the application's menu bar. Call once on the main
/// thread after the application has created its menu bar.
pub fn install() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(main) = NSApplication::sharedApplication(mtm).mainMenu() else {
        return;
    };
    let target = FileMenuTarget::new();
    // SAFETY: the target is a valid Objective-C object of our own class.
    let any: &AnyObject = unsafe { &*(&*target as *const FileMenuTarget as *const AnyObject) };
    let title = NSString::from_str("File");
    let file = NSMenu::initWithTitle(NSMenu::alloc(mtm), &title);
    let mut items = Vec::new();
    for (title, action, mask) in [
        (
            rustidian::commands::OPEN_FILE,
            sel!(openFile:),
            NSEventModifierFlags::Command | NSEventModifierFlags::Shift,
        ),
        (
            rustidian::commands::OPEN_FOLDER,
            sel!(openFolder:),
            NSEventModifierFlags::Command | NSEventModifierFlags::Option,
        ),
    ] {
        let item = NSMenuItem::new(mtm);
        item.setTitle(&NSString::from_str(title));
        item.setKeyEquivalent(&NSString::from_str("o"));
        item.setKeyEquivalentModifierMask(mask);
        // SAFETY: `target` implements both actions.
        unsafe {
            item.setTarget(Some(any));
            item.setAction(Some(action));
        }
        file.addItem(&item);
        items.push(item);
    }
    ITEMS.with(|stored| *stored.borrow_mut() = items);
    let parent = NSMenuItem::new(mtm);
    parent.setTitle(&title);
    parent.setSubmenu(Some(&file));
    main.addItem(&parent);
    // `NSMenuItem.target` is weak; keep the target for the process lifetime.
    std::mem::forget(target);
}

/// Record every installed main-menu item, its action selector and its target
/// class in the phase log, so the packaged launch test proves the native File
/// actions are present after `install()`.
pub fn probe_installed() {
    if !crate::phase_log::enabled() {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(main) = NSApplication::sharedApplication(mtm).mainMenu() else {
        return;
    };
    for menu_index in 0..main.numberOfItems() {
        let Some(parent) = main.itemAtIndex(menu_index) else {
            continue;
        };
        let Some(submenu) = parent.submenu() else {
            continue;
        };
        let menu_title = parent.title();
        for item_index in 0..submenu.numberOfItems() {
            let Some(item) = submenu.itemAtIndex(item_index) else {
                continue;
            };
            let action = item
                .action()
                .map(|action| action.name().to_string_lossy().into_owned())
                .unwrap_or_default();
            let target = item
                .target()
                .map(|target| target.class().name().to_string_lossy().into_owned())
                .unwrap_or_default();
            crate::phase_log::mark(&format!(
                "native_menu {menu_title}/{} action={action} target={target}",
                item.title()
            ));
        }
    }
}

/// Update whether the File actions are available; AppKit reads it through
/// `validateMenuItem:` before enabling the items.
pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
}

/// Keep or clear the menu item's default shortcut chord. A shortcut the user
/// remapped is handled by the app's own key handler, so the item must not
/// keep the default chord.
pub fn set_default_shortcut(kind: Kind, visible: bool) {
    let index = kind_index(kind);
    let changed = DEFAULT_SHORTCUT.with(|state| {
        let mut state = state.borrow_mut();
        if state[index] == visible {
            return false;
        }
        state[index] = visible;
        true
    });
    if !changed {
        return;
    }
    ITEMS.with(|items| {
        if let Some(item) = items.borrow().get(index) {
            item.setKeyEquivalent(&NSString::from_str(if visible { "o" } else { "" }));
        }
    });
}

/// Ask the window to repaint when a menu action arrives.
pub fn set_waker(waker: impl Fn() + Send + Sync + 'static) {
    let _ = WAKER.set(Box::new(waker));
}

/// Take the menu actions that arrived since the last pass.
pub fn take_pending() -> Vec<Kind> {
    PENDING
        .lock()
        .map(|mut pending| std::mem::take(&mut *pending))
        .unwrap_or_default()
}
