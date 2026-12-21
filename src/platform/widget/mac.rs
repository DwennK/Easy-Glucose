use super::{Desktop, Screen};
use emath::{Rect, pos2, vec2};
use objc2::MainThreadMarker;
use objc2_app_kit::NSUserInterfaceItemIdentification;
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSApplication, NSAutoresizingMaskOptions as Resize, NSEvent, NSScreen,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindowOrderingMode,
};
use objc2_foundation::{NSNumber, NSString};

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
    let mut frame = window.frame();
    frame.origin.x = rect.left().round() as f64;
    frame.origin.y = top - rect.bottom().round() as f64;
    frame.size.width = rect.width().round() as f64;
    frame.size.height = rect.height().round() as f64;
    if frame != window.frame() {
        window.setFrame_display(frame, false);
    }
    if window.hasShadow() {
        window.setHasShadow(false);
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
    if !blur {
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
            if let Some(layer) = effect.layer() {
                layer.setCornerRadius(16.0);
                layer.setMasksToBounds(true);
            }
            parent.addSubview_positioned_relativeTo(
                &effect,
                NSWindowOrderingMode::Below,
                Some(&view),
            );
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
