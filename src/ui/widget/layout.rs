use crate::{
    platform::widget::{Desktop, Screen},
    storage::{Config, Placement, WidgetFields, WidgetSize},
};
use emath::{Pos2, Rect, Vec2, vec2};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct Widget {
    pub active: String,
    pub anchor: Vec2,
    pub grab: Option<Vec2>,
    pub expanded: bool,
    transition: Option<Instant>,
}

impl Widget {
    pub fn collapse(&mut self) {
        self.expanded = false;
        self.transition = None;
    }

    pub fn hover_target(&self) -> bool {
        self.expanded != self.transition.is_some()
    }

    pub fn hover(&mut self, inside: bool, now: Instant) -> Option<Duration> {
        if inside == self.expanded {
            self.transition = None;
            return None;
        }
        let delay = Duration::from_millis(if inside { 180 } else { 220 });
        let elapsed = now.duration_since(*self.transition.get_or_insert(now));
        if elapsed < delay {
            return Some(delay - elapsed);
        }
        self.expanded = inside;
        self.transition = None;
        None
    }
}

#[derive(Clone, Copy)]
pub struct Layout {
    pub minimal: bool,
    pub fields: WidgetFields,
    pub size: Vec2,
    pub font: f32,
}

impl Layout {
    pub fn new(c: &Config, expanded: bool, status: bool) -> Self {
        let minimal = c.widget.minimal && !expanded;
        let fields = if expanded {
            WidgetFields::default()
        } else {
            c.widget.fields
        };
        let (width, font, graph) = match c.widget_size {
            WidgetSize::Compact => (128., 34., 54.),
            WidgetSize::Normal => (158., 44., 112.),
            WidgetSize::Extended => (196., 56., 154.),
        };
        let (size, font) = if minimal {
            (
                vec2(width, font * 1.25 + 8. + if status { 16. } else { 0. }),
                font,
            )
        } else {
            let font = font + 4.;
            let mut height = 20. + font * 1.25;
            if fields.header {
                height += 28.;
            }
            if fields.age || fields.time || fields.delta || status {
                height += 22.;
            }
            if fields.graph {
                height += graph;
            }
            let mut size = vec2(c.widget_size.dimensions()[0], height.ceil());
            if expanded {
                size += vec2(56., 52.);
            }
            (size, font)
        };
        Self {
            minimal,
            fields,
            size: size.ceil(),
            font,
        }
    }
}

fn fit(mut origin: Pos2, size: Vec2, work: Rect, snap: f32) -> Pos2 {
    let end = (work.max - size).max(work.min);
    for a in 0..2 {
        if origin[a] <= work.min[a] + snap {
            origin[a] = work.min[a];
        } else if origin[a] >= end[a] - snap {
            origin[a] = end[a];
        }
    }
    origin
}

pub fn selected<'a>(c: &Config, desktop: &'a Desktop) -> &'a Screen {
    desktop
        .screens
        .iter()
        .find(|s| s.id == c.widget.display)
        .or_else(|| {
            desktop.screens.iter().find(|s| {
                c.widget.display.is_empty()
                    && c.widget_position
                        .is_some_and(|p| s.work.contains(Pos2::from(p) * s.scale))
            })
        })
        .unwrap_or(&desktop.screens[0])
}

pub fn select(c: &mut Config, screen: &Screen) {
    c.widget.display.clone_from(&screen.id);
    if let Some(p) = c.widget.placements.get(&screen.id) {
        c.widget_size = p.size;
    }
}

pub fn save(c: &mut Config, screen: &Screen, pos: Pos2) -> bool {
    let placement = Placement {
        offset: ((pos - screen.work.min) / screen.scale).into(),
        size: c.widget_size,
    };
    if c.widget.placements.get(&screen.id) == Some(&placement) {
        return false;
    }
    c.widget.placements.insert(screen.id.clone(), placement);
    c.widget_position = Some((pos / screen.scale).into());
    true
}

pub fn restore(c: &mut Config, screen: &Screen, reset: bool, active: &mut String) -> (Pos2, bool) {
    let first = c.widget.display.is_empty();
    let mut changed = first;
    if first {
        select(c, screen);
    }
    let previous = c.widget.placements.get(&screen.id);
    if *active != screen.id {
        active.clone_from(&screen.id);
        // A disconnected screen keeps its own placement until it returns.
        if let Some(p) = previous
            && c.widget_size != p.size
        {
            c.widget_size = p.size;
            changed = true;
        }
    }
    let pos = if reset {
        screen.work.min + Vec2::splat(80.) * screen.scale
    } else if let Some(p) = previous {
        screen.work.min + Vec2::from(p.offset) * screen.scale
    } else if first && let Some(p) = c.widget_position {
        Pos2::from(p) * screen.scale
    } else {
        screen.work.min + Vec2::splat(80.) * screen.scale
    };
    (pos, changed)
}

pub fn place(screen: &Screen, pos: Pos2, size: Vec2, zoom: f32, snap: bool) -> Rect {
    let scale = screen.scale * zoom;
    let size = size * scale;
    let origin = fit(pos, size, screen.work, if snap { 14. * scale } else { 0. });
    Rect::from_min_size(origin, size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use emath::pos2;

    fn screen(id: &str, x: f32, scale: f32) -> Screen {
        Screen {
            id: id.into(),
            name: id.into(),
            work: Rect::from_min_size(pos2(x, 30.), vec2(1600., 900.) * scale),
            scale,
        }
    }

    #[test]
    fn legacy_settings_keep_their_position_and_fields() {
        let mut c: Config =
            serde_json::from_str(r#"{"widget_position":[-500,50],"widget_size":"Extended"}"#)
                .unwrap();
        let d = Desktop {
            screens: vec![screen("main", 0., 1.), screen("left", -1600., 1.)],
            pointer: None,
            pressed: false,
        };
        let s = selected(&c, &d);
        let (p, changed) = restore(&mut c, s, false, &mut String::new());
        assert_eq!(s.id, "left");
        assert!(changed);
        assert_eq!(p, pos2(-500., 50.));
        assert_eq!(c.widget.fields, WidgetFields::default());
        assert!(!c.widget.minimal && !c.widget.passthrough && !c.widget.hover);
        assert_eq!(c.widget.opacity, 100);
        assert!(save(&mut c, s, p));
        assert!(!save(&mut c, s, p));
        assert_eq!(c.widget.placements["left"].size, WidgetSize::Extended);
    }

    #[test]
    fn reconnect_restores_local_offset_and_size_across_scale_and_origin_changes() {
        let mut c = Config::default();
        let mut active = String::new();
        let main = screen("main", 0., 1.);
        let external = screen("external", -3200., 2.);
        select(&mut c, &main);
        c.widget_size = WidgetSize::Compact;
        save(&mut c, &main, pos2(10., 55.));
        select(&mut c, &external);
        c.widget_size = WidgetSize::Extended;
        save(&mut c, &external, pos2(-3000., 330.));
        let mut c: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        let mut d = Desktop {
            screens: vec![main],
            pointer: None,
            pressed: false,
        };
        let s = selected(&c, &d);
        assert_eq!(restore(&mut c, s, false, &mut active).0, pos2(10., 55.));
        assert_eq!(c.widget_size, WidgetSize::Compact);
        d.screens.push(screen("external", 1600., 1.5));
        let s = selected(&c, &d);
        assert_eq!(restore(&mut c, s, false, &mut active).0, pos2(1750., 255.));
        assert_eq!(c.widget_size, WidgetSize::Extended);
        assert_eq!(restore(&mut c, s, true, &mut active).0, pos2(1720., 150.));
    }

    #[test]
    fn edge_snap_is_optional_and_expansion_fits_inward() {
        let s = screen("left", -1600., 1.);
        let size = vec2(128., 60.);
        let pos = pos2(-140., 864.);
        let anchored = place(&s, pos, size, 1., true);
        assert_eq!(anchored.max, s.work.max);
        assert_eq!(place(&s, pos, size, 1., false).min, pos);
        assert_eq!(place(&s, pos2(-1594., 38.), size, 1., true).min, s.work.min);
        let big = place(&s, anchored.min, vec2(410., 300.), 1., false);
        assert_eq!(big.max, anchored.max);
        assert!(big.contains_rect(anchored));
        assert_eq!(
            place(&s, pos2(400., -900.), size, 1., false).right_top(),
            s.work.right_top()
        );
    }

    #[test]
    fn hover_has_hysteresis_and_does_not_replace_editor_choices() {
        let mut w = Widget::default();
        let t = Instant::now();
        assert!(w.hover(true, t).is_some());
        w.hover(false, t + Duration::from_millis(100));
        assert!(!w.expanded);
        w.hover(true, t + Duration::from_millis(300));
        w.hover(true, t + Duration::from_millis(500));
        assert!(w.expanded);
        let mut c = Config::default();
        c.widget.minimal = true;
        c.widget.fields.graph = false;
        let small = Layout::new(&c, false, false);
        let large = Layout::new(&c, w.expanded, false);
        assert!(small.minimal && !large.minimal && large.fields.graph);
        assert!(large.size.y > small.size.y);
        assert!(Layout::new(&c, false, true).size.y > small.size.y);
        w.hover(false, t + Duration::from_millis(510));
        assert!(w.expanded);
        w.hover(false, t + Duration::from_millis(800));
        assert!(!w.expanded);
        assert!(!c.widget.fields.graph);
    }
}
