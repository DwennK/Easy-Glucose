use crate::i18n::Text;
#[cfg(windows)]
pub mod clock;
#[cfg(windows)]
pub mod dashboard;
pub mod tray;

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|_| Text::ExePath.english())?;
    let path = exe.to_str().ok_or(Text::InvalidPath.english())?;
    let mut builder = auto_launch::AutoLaunchBuilder::new();
    builder.set_app_name("Easy Glucose").set_app_path(path);
    #[cfg(target_os = "macos")]
    builder.set_macos_launch_mode(auto_launch::MacOSLaunchMode::LaunchAgent);
    let launcher = builder.build().map_err(|_| Text::AutoConfig.english())?;
    if enabled {
        launcher.enable()
    } else {
        launcher.disable()
    }
    .map_err(|_| Text::AutoDenied.english().into())
}

#[cfg(windows)]
pub(super) fn own_window(title: &str) -> Option<windows_sys::Win32::Foundation::HWND> {
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    unsafe {
        let mut hwnd = null_mut();
        loop {
            hwnd = FindWindowExW(null_mut(), hwnd, std::ptr::null(), title.as_ptr());
            if hwnd.is_null() {
                return None;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == std::process::id() {
                return Some(hwnd);
            }
        }
    }
}

pub(crate) mod widget;

#[cfg(all(target_os = "macos", feature = "widgetkit"))]
pub(crate) mod widgetkit;
