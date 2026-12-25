// Small, resolution-independent toolbar symbols. Use the same geometry on both platforms.
use super::*;
use gpui::{LineCap, LineJoin, PathBuilder, PathStyle};

#[derive(Clone, Copy)]
pub(super) enum Symbol {
    Pulse,
    Statistics,
    Settings,
    Widget,
    Close,
    Open,
    Refresh,
    Display,
    Sound,
    Source,
    Alerts,
    #[cfg(target_os = "macos")]
    Stale,
    #[cfg(target_os = "macos")]
    Tray,
    Download,
}

impl Symbol {
    pub fn draw(self, color: Rgba, side: f32) -> impl IntoElement + use<> {
        canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                let mut pen = PathBuilder::stroke(px(side / 10.5));
                if let PathStyle::Stroke(style) = &mut pen.style {
                    style.line_cap = LineCap::Round;
                    style.line_join = LineJoin::Round;
                }
                let at =
                    |x: f32, y: f32| bounds.origin + point(px(x * side / 20.), px(y * side / 20.));
                let mut line = |coords: &[(f32, f32)]| {
                    pen.move_to(at(coords[0].0, coords[0].1));
                    for &(x, y) in &coords[1..] {
                        pen.line_to(at(x, y))
                    }
                };
                match self {
                    Self::Pulse => line(&[
                        (1., 10.),
                        (5., 10.),
                        (8., 2.),
                        (12., 18.),
                        (15., 10.),
                        (19., 10.),
                    ]),
                    Self::Statistics => {
                        for (x, y) in [(3., 12.), (8., 7.), (13., 10.), (18., 3.)] {
                            line(&[(x, y), (x, 17.)]);
                        }
                    }
                    Self::Settings => {
                        for (y, x) in [(4., 7.), (10., 13.), (16., 7.)] {
                            line(&[(2., y), (x - 2., y)]);
                            line(&[(x + 2., y), (18., y)]);
                            line(&[
                                (x - 2., y),
                                (x - 1.4, y - 1.5),
                                (x, y - 2.),
                                (x + 1.4, y - 1.5),
                                (x + 2., y),
                                (x + 1.4, y + 1.5),
                                (x, y + 2.),
                                (x - 1.4, y + 1.5),
                                (x - 2., y),
                            ]);
                        }
                    }
                    Self::Close => {
                        line(&[(5., 5.), (15., 15.)]);
                        line(&[(5., 15.), (15., 5.)]);
                    }
                    Self::Open => {
                        line(&[(4., 16.), (16., 4.)]);
                        line(&[(6., 4.), (16., 4.), (16., 14.)]);
                    }
                    Self::Refresh => {
                        line(&[(12., 7.), (17., 7.), (17., 2.)]);
                        pen.move_to(at(17., 7.));
                        pen.cubic_bezier_to(at(3., 10.), at(14., 0.), at(3., 1.));
                        pen.cubic_bezier_to(at(17., 13.), at(3., 19.), at(14., 20.));
                    }
                    Self::Widget | Self::Display => {
                        line(&[
                            (4., 3.),
                            (16., 3.),
                            (18., 5.),
                            (18., 14.),
                            (16., 16.),
                            (4., 16.),
                            (2., 14.),
                            (2., 5.),
                            (4., 3.),
                        ]);
                        if matches!(self, Self::Widget) {
                            line(&[(10., 10.), (15., 10.), (15., 13.), (10., 13.), (10., 10.)]);
                        } else {
                            line(&[(7., 19.), (13., 19.)]);
                        }
                    }
                    Self::Download => {
                        line(&[(10., 2.), (10., 13.)]);
                        line(&[(5., 8.), (10., 13.), (15., 8.)]);
                        line(&[(3., 13.), (3., 17.), (17., 17.), (17., 13.)]);
                    }
                    #[cfg(target_os = "macos")]
                    Self::Tray => {
                        line(&[
                            (10., 2.),
                            (17.5, 6.),
                            (17.5, 14.),
                            (10., 18.),
                            (2.5, 14.),
                            (2.5, 6.),
                            (10., 2.),
                        ]);
                        line(&[(2.5, 6.), (10., 10.), (17.5, 6.)]);
                        line(&[(10., 10.), (10., 18.)]);
                    }
                    Self::Source => {
                        pen.move_to(at(10., 1.5));
                        pen.cubic_bezier_to(at(16., 12.), at(12., 5.), at(16., 8.));
                        pen.cubic_bezier_to(at(4., 12.), at(16., 20.), at(4., 20.));
                        pen.cubic_bezier_to(at(10., 1.5), at(4., 8.), at(8., 5.));
                        pen.close();
                    }
                    Self::Sound => {
                        line(&[
                            (3., 8.),
                            (6., 8.),
                            (10., 4.),
                            (10., 16.),
                            (6., 12.),
                            (3., 12.),
                            (3., 8.),
                        ]);
                        for (x, y) in [(13., 7.), (16., 4.)] {
                            pen.move_to(at(x, y));
                            pen.curve_to(at(x, 20. - y), at(x + 4., 10.));
                        }
                    }
                    #[cfg(target_os = "macos")]
                    Self::Stale => {
                        line(&[(10., 5.), (10., 10.), (13., 12.)]);
                        pen.move_to(at(10., 1.5));
                        pen.cubic_bezier_to(at(18.5, 10.), at(14.7, 1.5), at(18.5, 5.3));
                        pen.cubic_bezier_to(at(10., 18.5), at(18.5, 14.7), at(14.7, 18.5));
                        pen.cubic_bezier_to(at(1.5, 10.), at(5.3, 18.5), at(1.5, 14.7));
                        pen.cubic_bezier_to(at(10., 1.5), at(1.5, 5.3), at(5.3, 1.5));
                        pen.close();
                    }
                    Self::Alerts => {
                        line(&[(8., 17.), (9., 18.), (11., 18.), (12., 17.)]);
                        pen.move_to(at(3., 14.));
                        pen.line_to(at(5., 10.));
                        pen.line_to(at(5., 8.));
                        pen.cubic_bezier_to(at(15., 8.), at(5., 0.), at(15., 0.));
                        pen.line_to(at(15., 10.));
                        pen.line_to(at(17., 14.));
                        pen.close();
                    }
                }
                if let Ok(path) = pen.build() {
                    w.paint_path(path, color);
                }
            },
        )
        .size(px(side))
        .flex_none()
    }
}
