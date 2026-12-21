//! Native desktop coordinates are points on macOS and physical pixels on Windows.
use emath::{Pos2, Rect};

pub const PREVIEW_TITLE: &str = "Easy Glucose · Preview";
pub const WIDGET_TITLE: &str = "Easy Glucose · Widget";
pub const DASHBOARD_TITLE: &str = "Easy Glucose";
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

#[derive(Clone, Copy)]
pub(crate) struct HoverWatch {
    pub bounds: Rect,
    pub inside: bool,
}
impl HoverWatch {
    pub fn crossed(self, inside: Option<bool>) -> bool {
        inside.is_some_and(|now| now != self.inside)
    }
}
