use super::{Desktop, Screen};
use emath::{Rect, pos2};
use std::{
    cell::RefCell,
    mem::size_of,
    ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{LPARAM, POINT, RECT},
    Graphics::{Dwm::*, Gdi::*},
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON},
        WindowsAndMessaging::*,
    },
};

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
    // EnumDisplayMonitors invokes this synchronously with the Vec passed by desktop().
    unsafe {
        let screens = &mut *(data as *mut Vec<Screen>);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(monitor, &mut info.monitorInfo) != 0 {
            let r = info.monitorInfo.rcWork;
            let mut x = 96;
            let mut y = 96;
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            let name = String::from_utf16_lossy(&info.szDevice)
                .trim_end_matches('\0')
                .to_string();
            let mut device = DISPLAY_DEVICEW {
                cb: size_of::<DISPLAY_DEVICEW>() as u32,
                ..Default::default()
            };
            let id = if EnumDisplayDevicesW(
                info.szDevice.as_ptr(),
                0,
                &mut device,
                EDD_GET_DEVICE_INTERFACE_NAME,
            ) != 0
                && device.DeviceID[0] != 0
            {
                String::from_utf16_lossy(&device.DeviceID)
                    .trim_end_matches('\0')
                    .to_string()
            } else {
                name.clone()
            };
            let screen = Screen {
                name: name.trim_start_matches(r"\\.\").to_string(),
                id,
                scale: x.max(1) as f32 / 96.0,
                work: Rect::from_min_max(
                    pos2(r.left as f32, r.top as f32),
                    pos2(r.right as f32, r.bottom as f32),
                ),
            };
            if info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0 {
                screens.insert(0, screen);
            } else {
                screens.push(screen);
            }
        }
    }
    1
}

pub fn pointer_inside(bounds: Rect) -> Option<bool> {
    let mut point = POINT::default();
    // These APIs return the current physical cursor coordinates and button state.
    unsafe {
        if GetAsyncKeyState(VK_LBUTTON as i32) < 0 || GetCursorPos(&mut point) == 0 {
            return None;
        }
    }
    Some(bounds.contains(pos2(point.x as f32, point.y as f32)))
}

pub fn desktop() -> Option<Desktop> {
    // Querying display device paths on every mouse move blocks the UI thread.
    thread_local! {
        static CACHE:RefCell<Option<(Instant,Vec<Screen>)>>=const {RefCell::new(None)};
    }
    let screens = CACHE.with_borrow_mut(|cache| {
        if let Some((then, screens)) = cache
            && then.elapsed() < Duration::from_secs(1)
        {
            return screens.clone();
        }
        let mut screens: Vec<Screen> = Vec::new();
        unsafe {
            EnumDisplayMonitors(
                ptr::null_mut(),
                ptr::null(),
                Some(collect),
                (&mut screens as *mut Vec<Screen>) as LPARAM,
            );
        }
        *cache = Some((Instant::now(), screens.clone()));
        screens
    });
    let mut point = POINT::default();
    unsafe {
        (!screens.is_empty()).then(|| Desktop {
            screens,
            pointer: (GetCursorPos(&mut point) != 0).then(|| pos2(point.x as f32, point.y as f32)),
            pressed: GetAsyncKeyState(VK_LBUTTON as i32) < 0,
        })
    }
}

pub fn apply(title: &str, rect: Rect, blur: bool, dark: bool) -> Option<()> {
    let hwnd = super::super::own_window(title)?;
    unsafe {
        let mut current = RECT::default();
        let x = rect.left().round() as i32;
        let y = rect.top().round() as i32;
        let w = rect.width().round() as i32;
        let h = rect.height().round() as i32;
        if GetWindowRect(hwnd, &mut current) != 0
            && (current.left, current.top, current.right, current.bottom) != (x, y, x + w, y + h)
        {
            SetWindowPos(
                hwnd,
                ptr::null_mut(),
                x,
                y,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        // Older compositors keep the per-pixel alpha surface when acrylic is unavailable.
        let key = windows_sys::core::w!("EasyGlucose.Backdrop");
        let value = if blur {
            DWMSBT_TRANSIENTWINDOW
        } else {
            DWMSBT_NONE
        };
        let tag = value as usize | (usize::from(dark) << 4);
        if GetPropW(hwnd, key) as usize != tag {
            for (attr, mode) in [
                (DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(dark)),
                (DWMWA_SYSTEMBACKDROP_TYPE, value),
                (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND),
            ] {
                DwmSetWindowAttribute(
                    hwnd,
                    attr as u32,
                    ptr::from_ref(&mode).cast(),
                    size_of::<i32>() as u32,
                );
            }
            SetPropW(hwnd, key, tag as _);
        }
    }
    Some(())
}

pub fn physical(r: Rect) -> Rect {
    let scale = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForSystem() }.max(96) as f32 / 96.;
    Rect::from_min_max(r.min * scale, r.max * scale)
}
pub fn minimized(title: &str) -> bool {
    super::super::own_window(title).is_some_and(|h| unsafe { IsIconic(h) != 0 })
}
pub fn floating(title: &str, top: bool, passthrough: bool) {
    let Some(hwnd) = super::super::own_window(title) else {
        return;
    };
    unsafe {
        let old = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let mut style = (old | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize);
        if passthrough {
            style |= (WS_EX_TRANSPARENT | WS_EX_LAYERED) as isize;
        } else {
            style &= !(WS_EX_TRANSPARENT as isize);
        }
        if old != style {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
        }
        if (old & WS_EX_TOPMOST as isize != 0) != top {
            SetWindowPos(
                hwnd,
                if top { HWND_TOPMOST } else { HWND_NOTOPMOST },
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
            );
        }
    }
}

pub fn on_battery() -> bool {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) != 0 && status.ACLineStatus == 0 }
}

use super::HoverWatch;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Input::{RAWINPUTDEVICE, RIDEV_INPUTSINK, RIDEV_REMOVE, RegisterRawInputDevices},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
    },
};

struct Listener {
    target: std::cell::Cell<HoverWatch>,
    wake: crate::app::Wake,
}
unsafe extern "system" fn on_pointer(
    hwnd: HWND,
    message: u32,
    wp: usize,
    lp: isize,
    _: usize,
    data: usize,
) -> isize {
    if message == WM_INPUT {
        // Owned by HoverMonitor on this window's thread. No raw input is read or stored.
        let listener = unsafe { &*(data as *const Listener) };
        let mut watch = listener.target.get();
        if watch.crossed(pointer_inside(watch.bounds)) {
            watch.inside = !watch.inside;
            listener.target.set(watch);
            listener.wake.layout();
        }
    }
    unsafe { DefSubclassProc(hwnd, message, wp, lp) }
}

pub(crate) struct HoverMonitor {
    hwnd: HWND,
    listener: Box<Listener>,
}
impl HoverMonitor {
    fn register(hwnd: HWND) -> bool {
        let mouse = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: 2,
            dwFlags: if hwnd.is_null() {
                RIDEV_REMOVE
            } else {
                RIDEV_INPUTSINK
            },
            hwndTarget: hwnd,
        };
        unsafe { RegisterRawInputDevices(&mouse, 1, size_of::<RAWINPUTDEVICE>() as u32) != 0 }
    }
    pub fn track(
        slot: &mut Option<Self>,
        watch: Option<HoverWatch>,
        wake: &crate::app::Wake,
    ) -> bool {
        let Some(watch) = watch else {
            *slot = None;
            return true;
        };
        if let Some(active) = slot {
            active.listener.target.set(watch);
            return true;
        }
        // Use the persistent dashboard so toggling always-on-top can recreate the widget.
        let Some(hwnd) = super::super::own_window(super::DASHBOARD_TITLE) else {
            return false;
        };
        let listener = Box::new(Listener {
            target: watch.into(),
            wake: wake.clone(),
        });
        let data = std::ptr::from_ref(&*listener) as usize;
        unsafe {
            if SetWindowSubclass(hwnd, Some(on_pointer), data, data) == 0 {
                return false;
            }
            if !Self::register(hwnd) {
                RemoveWindowSubclass(hwnd, Some(on_pointer), data);
                return false;
            }
        }
        *slot = Some(Self { hwnd, listener });
        true
    }
}
impl Drop for HoverMonitor {
    fn drop(&mut self) {
        Self::register(ptr::null_mut());
        unsafe {
            RemoveWindowSubclass(
                self.hwnd,
                Some(on_pointer),
                std::ptr::from_ref(&*self.listener) as usize,
            );
        }
    }
}
