//! Shared plot area for history, hourly means and daily patterns.
use super::*;
use crate::core::Unit;
use gpui::{Pixels, Point, ShapedLine};

#[derive(Clone, Copy)]
pub(super) struct Scale {
    low: f64,
    high: f64,
    floor: f64,
    ceiling: f64,
}

impl Scale {
    pub fn new(c: &Config, values: impl Iterator<Item = f64>) -> Self {
        let (low, high) = (f64::from(c.low), f64::from(c.high));
        let (min, max) = values.fold((low, high), |(min, max), v| (min.min(v), max.max(v)));
        Self {
            low,
            high,
            floor: min - 20.,
            ceiling: max + 20.,
        }
    }

    pub fn y(self, value: f64) -> f32 {
        ((self.ceiling - value) / (self.ceiling - self.floor)) as f32
    }

    pub fn color(self, value: f64, p: Palette) -> Rgba {
        if value < self.low {
            p.red
        } else if value > self.high {
            p.amber
        } else {
            p.green
        }
    }
}

pub(super) struct Plot {
    pub origin: Point<Pixels>,
    pub width: f32,
    pub height: f32,
    p: Palette,
    mini: bool,
}

fn label(w: &Window, text: String, color: Rgba) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: w.text_style().font(),
        color: color.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    w.text_system()
        .shape_line(text.into(), px(11.), &[run], None)
}

impl Plot {
    pub fn new(bounds: Bounds<Pixels>, p: Palette, mini: bool) -> Option<Self> {
        let width = f32::from(bounds.size.width) - if mini { 12. } else { 53. };
        let height = f32::from(bounds.size.height) - if mini { 12. } else { 34. };
        (width >= 10. && height >= 10.).then(|| Self {
            origin: bounds.origin + point(px(6.), px(6.)),
            width,
            height,
            p,
            mini,
        })
    }

    pub fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        self.origin + point(px(x), px(y))
    }

    fn rect(&self, x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(self.at(x, y), size(px(width), px(height)))
    }

    pub fn axes(
        &self,
        w: &mut Window,
        cx: &mut gpui::App,
        scale: Scale,
        unit: Unit,
        ticks: &[(f32, String)],
    ) {
        let p = self.p;
        let y = |v| scale.y(v) * self.height;
        w.paint_quad(fill(
            self.rect(0., y(scale.high), self.width, y(scale.low) - y(scale.high)),
            p.green.alpha(0.065),
        ));
        if !self.mini {
            for (position, text) in ticks {
                let x = position * self.width;
                w.paint_quad(fill(self.rect(x, 0., 1., self.height), p.line));
                let line = label(w, text.clone(), p.muted);
                let left = (x - f32::from(line.width) / 2.).max(0.);
                let _ = line.paint(
                    self.at(left, self.height + 6.),
                    px(16.),
                    TextAlign::Left,
                    None,
                    w,
                    cx,
                );
            }
        }
        for (value, color) in [(scale.low, p.red), (scale.high, p.amber)] {
            w.paint_quad(fill(
                self.rect(0., y(value), self.width, 1.),
                color.alpha(0.65),
            ));
            if !self.mini {
                let line = label(w, unit.format(value), color);
                let _ = line.paint(
                    self.at(self.width + 5., y(value) - 8.),
                    px(16.),
                    TextAlign::Left,
                    None,
                    w,
                    cx,
                );
            }
        }
    }

    pub fn dot(
        &self,
        w: &mut Window,
        x: f32,
        y: f32,
        color: Rgba,
        highlighted: bool,
        reduce_effects: bool,
    ) {
        let radius = match (highlighted, self.mini) {
            (true, true) => 3.,
            (true, false) => 4.5,
            (false, true) => 1.55,
            (false, false) => 2.6,
        };
        let circle = |r: f32, color| {
            fill(self.rect(x - r, y - r, 2. * r, 2. * r), color).corner_radii(px(r))
        };
        if highlighted && !reduce_effects {
            w.paint_quad(circle(radius * 2., color.alpha(0.18)));
        }
        w.paint_quad(circle(radius, color));
    }

    pub fn tooltip(&self, w: &mut Window, cx: &mut gpui::App, x: f32, text: &str) {
        let p = self.p;
        let lines: Vec<_> = text
            .lines()
            .map(|s| label(w, s.to_owned(), p.panel))
            .collect();
        let width = lines.iter().map(|l| f32::from(l.width)).fold(0., f32::max) + 12.;
        let left = if x + width + 8. > self.width {
            (x - width - 8.).max(0.)
        } else {
            x + 8.
        };
        w.paint_quad(fill(self.rect(x, 0., 1., self.height), p.accent));
        w.paint_quad(
            fill(
                self.rect(left, 0., width, lines.len() as f32 * 16. + 8.),
                p.ink,
            )
            .corner_radii(px(6.)),
        );
        for (i, line) in lines.into_iter().enumerate() {
            let _ = line.paint(
                self.at(left + 6., 4. + i as f32 * 16.),
                px(16.),
                TextAlign::Left,
                None,
                w,
                cx,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Theme;

    #[test]
    fn chart_keeps_guides_visible_and_colors_fractional_means_before_rounding() {
        let config = Config {
            low: 70,
            high: 180,
            ..Config::default()
        };
        let empty = Scale::new(&config, std::iter::empty());
        assert!(0. < empty.y(180.) && empty.y(180.) < empty.y(70.) && empty.y(70.) < 1.);
        let scale = Scale::new(&config, [35., 255.5].into_iter());
        assert!(0. < scale.y(255.5) && scale.y(255.5) < scale.y(180.));
        assert!(scale.y(70.) < scale.y(35.) && scale.y(35.) < 1.);
        for theme in [Theme::Light, Theme::Dark] {
            let p = Palette::new(theme, WindowAppearance::Light);
            assert_eq!(scale.color(69.99, p), p.red);
            assert_eq!(scale.color(70., p), p.green);
            assert_eq!(scale.color(180., p), p.green);
            assert_eq!(scale.color(180.01, p), p.amber);
        }
    }
}
