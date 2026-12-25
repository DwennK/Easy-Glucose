use super::*;
use gpui::PathBuilder;

impl Ui {
    pub(super) fn habit_chart(&self, a: &Analysis, pattern: &Pattern, c: &Config) -> Div {
        let p = self.p;
        let k = pattern.key;
        let (start, end) = (k.start.saturating_sub(3600), (k.end + 3600).min(86400));
        let slots = ((end - start) / 300) as usize;
        // One vote per date at each five-minute mark. Leave holes where the
        // sensor provided no supporting interval and hide sparse medians.
        let mut values = vec![Vec::new(); slots];
        let mut lines = Vec::new();
        let (low, high, u) = (f64::from(c.low), f64::from(c.high), c.unit);
        let (mut floor, mut ceiling) = (low, high);
        for d in &pattern.current.days {
            let samples = a.history.samples(d.date, start, end);
            let mut line = vec![];
            for (slot, group) in values.iter_mut().enumerate() {
                let t = start + slot as u32 * 300;
                let v = samples
                    .get(samples.partition_point(|x| x.to <= t))
                    .filter(|x| x.from <= t)
                    .map(|x| f64::from(x.value));
                if let Some(v) = v {
                    group.push(v);
                    floor = floor.min(v);
                    ceiling = ceiling.max(v);
                }
                line.push(v);
            }
            lines.push((d.date, line));
        }
        let middle: Vec<_> = values
            .into_iter()
            .map(|v| if v.len() >= 3 { median(v) } else { None })
            .collect();
        let show_median = middle.iter().any(Option::is_some);
        floor -= 10.;
        ceiling += 10.;
        let plot = canvas(
            |_, _, _| (),
            move |bounds, _, w, cx| {
                let width = f32::from(bounds.size.width) - 44.;
                let height = f32::from(bounds.size.height);
                if width < 40. || height < 20. {
                    return;
                }
                let at = |x, y| bounds.origin + point(px(x), px(y));
                let x = |i: usize| i as f32 * width / slots as f32;
                let y = |v: f64| ((ceiling - v) / (ceiling - floor)) as f32 * height;
                let text = |w: &mut Window, cx: &mut gpui::App, s: String, xx, yy, color: Rgba| {
                    let run = TextRun {
                        len: s.len(),
                        font: w.text_style().font(),
                        color: color.into(),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let line = w.text_system().shape_line(s.into(), px(11.), &[run], None);
                    let _ = line.paint(at(xx, yy), px(16.), TextAlign::Left, None, w, cx);
                };
                w.paint_quad(fill(
                    Bounds::new(
                        at(x(((k.start - start) / 300) as usize), 0.),
                        size(px(x(((k.end - k.start) / 300) as usize)), px(height)),
                    ),
                    p.tint.alpha(0.07),
                ));
                for (v, color) in [(low, p.red), (high, p.amber)] {
                    w.paint_quad(fill(
                        Bounds::new(at(0., y(v)), size(px(width), px(1.))),
                        color.alpha(0.65),
                    ));
                    text(w, cx, u.format(v), width + 4., y(v) - 8., color);
                }
                let mouse = w.mouse_position() - bounds.origin;
                let slot = (f32::from(mouse.x) * slots as f32 / width).round() as usize;
                let nearest = if w.is_window_hovered()
                    && bounds.contains(&w.mouse_position())
                    && slot < slots
                {
                    lines
                        .iter()
                        .enumerate()
                        .filter_map(|(i, (_, line))| Some((i, line[slot]?)))
                        .min_by_key(|(_, v)| ((y(*v) - f32::from(mouse.y)).abs() * 100.) as u32)
                } else {
                    None
                };
                let mut stroke = |line: &[Option<f64>], weight, color: Rgba| {
                    let mut pen = PathBuilder::stroke(px(weight));
                    let mut drawing = false;
                    for (i, v) in line.iter().enumerate() {
                        if let Some(v) = v {
                            let point = at(x(i), y(*v));
                            if drawing {
                                pen.line_to(point);
                            } else {
                                pen.move_to(point);
                            }
                        }
                        drawing = v.is_some();
                    }
                    if let Ok(path) = pen.build() {
                        w.paint_path(path, color);
                    }
                };
                for (_, line) in &lines {
                    stroke(line, 1., p.secondary.alpha(0.24));
                }
                stroke(&middle, 2.5, p.tint);
                if let Some((i, v)) = nearest {
                    stroke(&lines[i].1, 1.8, p.ink);
                    let xx = x(slot);
                    let tx = if xx > width / 2. {
                        (xx - 165.).max(0.)
                    } else {
                        xx + 6.
                    };
                    w.paint_quad(
                        fill(
                            Bounds::new(at(xx - 3., y(v) - 3.), size(px(6.), px(6.))),
                            p.ink,
                        )
                        .corner_radii(px(3.)),
                    );
                    w.paint_quad(
                        fill(Bounds::new(at(tx, 0.), size(px(160.), px(21.))), p.ink)
                            .corner_radii(px(5.)),
                    );
                    text(
                        w,
                        cx,
                        format!(
                            "{}  {}   ·   {} {}",
                            lines[i].0.format("%d.%m"),
                            clock(start + slot as u32 * 300),
                            u.format(v),
                            u.label()
                        ),
                        tx + 5.,
                        2.,
                        p.panel,
                    );
                }
            },
        )
        .size_full();
        col()
            .gap_1()
            .child(
                row()
                    .flex_wrap()
                    .justify_between()
                    .child(
                        self.hint(if show_median {
                            format!("{} · {}", Text::Median.get(), u.label())
                        } else {
                            u.label().to_owned()
                        })
                        .text_color(p.tint),
                    )
                    .child(self.hint(Text::HoverHelp.get())),
            )
            .child(
                div()
                    .id("habit-chart")
                    .w_full()
                    .h(px(138.))
                    .on_mouse_move(|_, w, _| w.refresh())
                    .on_hover(|_, w, _| w.refresh())
                    .child(plot),
            )
            .child(
                row()
                    .pr(px(44.))
                    .justify_between()
                    .children((0..=4).map(|i| self.hint(clock(start + (end - start) * i / 4)))),
            )
    }
}
