//! Native desktop coordinates are points on macOS and physical pixels on Windows.
use eframe::egui::{Pos2, Rect};
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[derive(Clone, Debug)]
pub struct Screen {
    pub id: String,
    pub name: String,
    pub work: Rect,
    pub scale: f32,
}

pub struct Desktop {
    pub screens: Vec<Screen>,
    pub pointer: Option<Pos2>,
    pub pressed: bool,
}
