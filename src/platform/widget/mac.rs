use super::{Desktop, HoverWatch, Screen};
use crate::app::Wake;
use emath::{Rect, pos2, vec2};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
};
use objc2_app_kit::NSUserInterfaceItemIdentification;
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSApplication, NSAutoresizingMaskOptions as Resize, NSColor, NSEvent, NSScreen, NSTrackingArea,
    NSTrackingAreaOptions as Options, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindowOrderingMode,
};
use objc2_foundation::{NSNumber, NSObject, NSString};

// Called only on the AppKit thread. Skip per-screen names, device IDs and layout.
pub fn pointer_inside(bounds: Rect) -> Option<bool> {
    if NSEvent::pressedMouseButtons() & 1 != 0 {
        return None;
    }
    let top = NSScreen::screens(MainThreadMarker::new()?)
        .firstObject()?
        .frame()
        .size
        .height;
    let mouse = NSEvent::mouseLocation();
    Some(bounds.contains(pos2(mouse.x as f32, (top - mouse.y) as f32)))
}

pub fn desktop() -> Option<Desktop> {
    let mtm = MainThreadMarker::new()?;
    let screens = NSScreen::screens(mtm);
    let top = screens.firstObject()?.frame().size.height;
    let mouse = NSEvent::mouseLocation();
    let key = NSString::from_str("NSScreenNumber");
    Some(Desktop {
        screens: screens
            .iter()
            .map(|screen| {
                let frame = screen.visibleFrame();
                let name = screen.localizedName().to_string();
                let id = screen
                    .deviceDescription()
                    .objectForKey(&key)
                    .and_then(|n| n.downcast::<NSNumber>().ok())
                    .map_or_else(|| name.clone(), |n| format!("mac-{}", n.unsignedIntValue()));
                Screen {
                    id,
                    name,
                    scale: 1.0,
                    work: Rect::from_min_size(
                        pos2(
                            frame.origin.x as f32,
                            (top - frame.origin.y - frame.size.height) as f32,
                        ),
                        vec2(frame.size.width as f32, frame.size.height as f32),
                    ),
                }
            })
            .collect(),
        pointer: Some(pos2(mouse.x as f32, (top - mouse.y) as f32)),
        pressed: NSEvent::pressedMouseButtons() & 1 != 0,
    })
}

pub fn apply(title: &str, rect: Rect, blur: bool, dark: bool) -> Option<()> {
    let mtm = MainThreadMarker::new()?;
    let window = NSApplication::sharedApplication(mtm)
        .windows()
        .iter()
        .find(|window| window.title().to_string() == title)?;
    let top = NSScreen::screens(mtm).firstObject()?.frame().size.height;
    if title == NOTCH_TITLE
        && window
            .styleMask()
            .contains(objc2_app_kit::NSWindowStyleMask::Titled)
    {
        // Even with titlebar: None GPUI creates a titled full-size content panel.
        // AppKit constrains titled windows below the menu bar, hiding the cutout.
        window.setStyleMask(objc2_app_kit::NSWindowStyleMask::NonactivatingPanel);
        window.setTitle(&NSString::from_str(NOTCH_TITLE));
        window.setLevel(objc2_app_kit::NSStatusWindowLevel);
        window.setHasShadow(false);
    }
    let mut frame = window.frame();
    frame.origin.x = rect.left().round() as f64;
    frame.origin.y = top - rect.bottom().round() as f64;
    frame.size.width = rect.width().round() as f64;
    frame.size.height = rect.height().round() as f64;
    if frame != window.frame() {
        window.setFrame_display(frame, false);
    }
    if title == NOTCH_TITLE {
        return Some(());
    }
    let preview = title == super::PREVIEW_TITLE;
    if window.hasShadow() != preview {
        window.setHasShadow(preview);
    }
    let view = window.contentView()?;
    // Window and content view are both retained here on the AppKit thread.
    let parent = unsafe { view.superview() }?;
    // Keep AppKit's material behind the Metal surface, never above the text or hit targets.
    let tag = NSString::from_str("EasyGlucose.WidgetBackdrop");
    let existing = parent
        .subviews()
        .iter()
        .filter(|v| v.identifier().as_deref() == Some(&tag))
        .find_map(|v| v.downcast::<NSVisualEffectView>().ok());
    if !preview && !blur {
        if let Some(effect) = existing {
            effect.removeFromSuperview();
        }
    } else {
        let effect = existing.unwrap_or_else(|| {
            let effect = NSVisualEffectView::initWithFrame(mtm.alloc(), view.frame());
            effect.setIdentifier(Some(&tag));
            effect.setMaterial(NSVisualEffectMaterial::Popover);
            effect.setState(NSVisualEffectState::Active);
            effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
            effect.setAutoresizingMask(Resize::ViewWidthSizable | Resize::ViewHeightSizable);
            effect.setWantsLayer(true);
            if preview {
                // Clip both the GPUI tint and the AppKit material to the same curve.
                for layer in effect.layer().into_iter().chain(view.layer()) {
                    layer.setCornerCurve(unsafe { objc2_quartz_core::kCACornerCurveContinuous });
                    layer.setCornerRadius(19.0);
                    layer.setMasksToBounds(true);
                }
                if let Some(content) = view.layer() {
                    content.setBorderWidth(1.0 / window.backingScaleFactor().max(1.0));
                }
            } else if let Some(layer) = effect.layer() {
                layer.setCornerRadius(16.0);
                layer.setMasksToBounds(true);
            }
            parent.addSubview_positioned_relativeTo(
                &effect,
                NSWindowOrderingMode::Below,
                Some(&view),
            );
            if preview {
                window.invalidateShadow();
            }
            effect
        });
        // Both constants are immutable AppKit appearance names.
        let name = unsafe {
            if dark {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            }
        };
        if effect.appearance().is_none_or(|a| &*a.name() != name) {
            effect.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
            if preview && let Some(layer) = view.layer() {
                let (gray, alpha) = if dark { (1., 0.24) } else { (0., 0.20) };
                let rim = NSColor::colorWithSRGBRed_green_blue_alpha(gray, gray, gray, alpha);
                layer.setBorderColor(Some(&rim.CGColor()));
            }
        }
    }
    Some(())
}

fn with_window<T>(title: &str, f: impl FnOnce(&objc2_app_kit::NSWindow) -> T) -> Option<T> {
    let mtm = MainThreadMarker::new()?;
    let window = NSApplication::sharedApplication(mtm)
        .windows()
        .iter()
        .find(|w| w.title().to_string() == title)?;
    Some(f(&window))
}
pub fn minimized(title: &str) -> bool {
    with_window(title, |w| w.isMiniaturized()).unwrap_or(false)
}
pub fn show_main(title: &str, show: bool) {
    with_window(title, |w| {
        if show {
            if w.isMiniaturized() {
                w.deminiaturize(None)
            }
            w.makeKeyAndOrderFront(None)
        } else {
            w.orderOut(None)
        }
    });
}
pub fn floating(title: &str, top: bool, passthrough: bool) {
    with_window(title, |w| {
        if w.ignoresMouseEvents() != passthrough {
            w.setIgnoresMouseEvents(passthrough)
        }
        let level = if top { 3 } else { 0 };
        if w.level() != level {
            w.setLevel(level)
        }
    });
}

pub fn on_battery() -> bool {
    use std::ffi::c_void;
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPSCopyPowerSourcesInfo() -> *const c_void;
        fn IOPSGetProvidingPowerSourceType(info: *const c_void) -> *const NSString;
        fn CFRelease(value: *const c_void);
    }
    // The borrowed CFString is toll-free bridged to NSString and lives as long as info.
    unsafe {
        let info = IOPSCopyPowerSourcesInfo();
        if info.is_null() {
            return false;
        }
        let battery = IOPSGetProvidingPowerSourceType(info)
            .as_ref()
            .is_some_and(|s| s == &*NSString::from_str("Battery Power"));
        CFRelease(info);
        battery
    }
}

// Track just the view boundary, including when AppKit passes clicks through.
// The OS maintains the tracking rect as GPUI resizes or moves the window.
define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Wake]
    struct EasyGlucoseHover;

    impl EasyGlucoseHover {
        #[unsafe(method(mouseEntered:))]
        fn entered(&self, _: &NSEvent) { self.ivars().layout(); }
        #[unsafe(method(mouseExited:))]
        fn exited(&self, _: &NSEvent) { self.ivars().layout(); }
    }
);

pub(crate) struct HoverMonitor {
    view: Retained<NSView>,
    area: Retained<NSTrackingArea>,
    _owner: Retained<EasyGlucoseHover>,
}
impl HoverMonitor {
    pub fn track(slot: &mut Option<Self>, watch: Option<HoverWatch>, wake: &Wake) -> bool {
        if watch.is_none() {
            *slot = None;
            return true;
        }
        if slot.is_some() {
            return true;
        }
        *slot = Self::attach(super::WIDGET_TITLE, wake);
        slot.is_some()
    }
    pub fn attach(title: &str, wake: &Wake) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let view = with_window(title, |w| w.contentView()).flatten()?;
        let this = EasyGlucoseHover::alloc(mtm).set_ivars(wake.clone());
        // NSObject's init, called once on the AppKit thread.
        let owner: Retained<EasyGlucoseHover> = unsafe { msg_send![super(this), init] };
        let options =
            Options::MouseEnteredAndExited | Options::ActiveAlways | Options::InVisibleRect;
        // The owner implements both tracking callbacks and outlives the tracking area.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                view.bounds(),
                options,
                Some(&owner),
                None,
            )
        };
        view.addTrackingArea(&area);
        Some(Self {
            view,
            area,
            _owner: owner,
        })
    }
}
impl Drop for HoverMonitor {
    fn drop(&mut self) {
        self.view.removeTrackingArea(&self.area);
    }
}

// Coordinates in GPUI screen points, relative to the top of the primary display.
// An external display (or mirrored mode) may have no reserved camera area.
pub const NOTCH_TITLE: &str = "Easy Glucose · Notch";

/// AppKit reports screen points from the bottom left. The borderless notch
/// uses the whole window as its content, with GPUI's origin at the top left.
/// Re-read the point at paint time as the panel can resize under a still mouse.
pub(crate) fn notch_pointer() -> Option<emath::Pos2> {
    let mtm = MainThreadMarker::new()?;
    let mouse = NSEvent::mouseLocation();
    let hit =
        objc2_app_kit::NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(mouse, 0, mtm);
    // Resolve only the hit window, without walking every app window or
    // converting their titles to Rust strings on each pointer movement.
    let window = NSApplication::sharedApplication(mtm).windowWithWindowNumber(hit)?;
    if window.title() != NSString::from_str(NOTCH_TITLE) {
        return None;
    }
    let local = window.convertPointFromScreen(mouse);
    Some(pos2(
        local.x as f32,
        (window.frame().size.height - local.y) as f32,
    ))
}

pub fn camera_cutout() -> Option<Rect> {
    let screens = NSScreen::screens(MainThreadMarker::new()?);
    let top = screens.firstObject()?.frame().size.height;
    screens.iter().find_map(|screen| {
        let depth = screen.safeAreaInsets().top;
        if depth <= 0.0 {
            return None;
        }
        let left = screen.auxiliaryTopLeftArea();
        let right = screen.auxiliaryTopRightArea();
        let x = left.origin.x + left.size.width;
        let y = top - screen.frame().origin.y - screen.frame().size.height;
        (right.origin.x > x && left.size.width > 0.0 && right.size.width > 0.0).then(|| {
            Rect::from_min_max(
                pos2(x as f32, y as f32),
                pos2(right.origin.x as f32, (y + depth) as f32),
            )
        })
    })
}

pub fn reduce_motion() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

// Wake the scheduler even when the laptop display was previously disconnected
// and there is no notch window to receive a visibility or resize event.
define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Wake]
    struct EasyGlucoseScreens;

    impl EasyGlucoseScreens {
        #[unsafe(method(screensChanged:))]
        fn changed(&self, _: &objc2_foundation::NSNotification) { self.ivars().wake(); }
    }
);

pub(crate) struct ScreenMonitor(Retained<EasyGlucoseScreens>);
impl ScreenMonitor {
    pub fn attach(wake: &Wake) -> Option<Self> {
        let this = EasyGlucoseScreens::alloc(MainThreadMarker::new()?).set_ivars(wake.clone());
        // AppKit sends screen changes on the main thread. Keep the observer alive
        // until it has been unregistered, with the selector defined above.
        unsafe {
            let owner: Retained<EasyGlucoseScreens> = msg_send![super(this), init];
            objc2_foundation::NSNotificationCenter::defaultCenter()
                .addObserver_selector_name_object(
                    &owner,
                    objc2::sel!(screensChanged:),
                    Some(objc2_app_kit::NSApplicationDidChangeScreenParametersNotification),
                    None,
                );
            Some(Self(owner))
        }
    }
}
impl Drop for ScreenMonitor {
    fn drop(&mut self) {
        // The observer is still retained here.
        unsafe { objc2_foundation::NSNotificationCenter::defaultCenter().removeObserver(&self.0) }
    }
}

pub fn notch_menu(menu: &tray_icon::menu::Menu) {
    use tray_icon::menu::ContextMenu;
    with_window(NOTCH_TITLE, |window| {
        if let Some(view) = window.contentView() {
            // Both the window and its installed view are retained for the
            // synchronous AppKit menu, on the main thread.
            unsafe {
                menu.show_context_menu_for_nsview(Retained::as_ptr(&view).cast(), None);
            }
        }
    });
}
