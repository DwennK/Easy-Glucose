use super::*;
use gpui::PathBuilder;

impl Ui {
    pub(super) fn habit_chart(
        &self,
        a: &Analysis,
        pattern: &Pattern,
        c: &Config,
        reduce_effects: bool,
    ) -> Div {
        let p = self.p;
        let k = pattern.key;
        let (start, end) = (k.start.saturating_sub(3600), (k.end + 3600).min(86400));
        let slots = ((end - start) / 300) as usize;
        // One vote per date at each five-minute mark. Leave holes where the
        // sensor provided no supporting interval and hide sparse medians.
        let mut values = vec![Vec::new(); slots];
        let mut lines = Vec::new();
        let u = c.unit;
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
        let scale = Scale::new(
            c,
            lines
                .iter()
                .flat_map(|(_, line)| line.iter().flatten().copied()),
        );
        let ticks: Vec<_> = (0..=4)
            .map(|i| (i as f32 / 4., clock(start + (end - start) * i / 4)))
            .collect();
        let plot = canvas(
            |_, _, _| (),
            move |bounds, _, w, cx| {
                let Some(plot) = Plot::new(bounds, p, false) else {
                    return;
                };
                plot.axes(w, cx, scale, u, &ticks);
                let width = plot.width;
                let x = |i: usize| i as f32 * width / slots as f32;
                let y = |v: f64| scale.y(v) * plot.height;
                let at = |x, y| plot.at(x, y);
                // Mark the pattern interval without obscuring the glucose band.
                w.paint_quad(fill(
                    Bounds::new(
                        at(x(((k.start - start) / 300) as usize), plot.height - 2.),
                        size(px(x(((k.end - k.start) / 300) as usize)), px(2.)),
                    ),
                    p.tint.alpha(0.5),
                ));
                let mouse = w.mouse_position() - plot.origin;
                let slot = (f32::from(mouse.x) * slots as f32 / width).round() as usize;
                let nearest = if w.is_window_hovered()
                    && bounds.contains(&w.mouse_position())
                    && f32::from(mouse.x) >= 0.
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
                if let Some((i, _)) = nearest {
                    stroke(&lines[i].1, 1.8, p.ink);
                }
                for (i, v) in middle.iter().enumerate() {
                    if let Some(v) = v {
                        plot.dot(w, x(i), y(*v), scale.color(*v, p), false, reduce_effects);
                    }
                }
                if let Some((i, v)) = nearest {
                    let text = format!(
                        "{} {}  ·  {}  {}",
                        u.format(v),
                        u.label(),
                        lines[i].0.format("%d.%m"),
                        clock(start + slot as u32 * 300)
                    );
                    plot.dot(w, x(slot), y(v), scale.color(v, p), true, reduce_effects);
                    plot.tooltip(w, cx, x(slot), &text);
                }
            },
        )
        .size_full();
        col()
            .gap_3()
            .child(
                row()
                    .flex_wrap()
                    .justify_between()
                    .child(self.hint(if show_median {
                        format!("{} · {}", Text::Median.get(), u.label())
                    } else {
                        u.label().to_owned()
                    }))
                    .child(self.hint(Text::HoverHelp.get())),
            )
            .child(
                div()
                    .id("habit-chart")
                    .w_full()
                    .h(px(208.))
                    .flex_none()
                    .on_mouse_move(|_, w, _| w.refresh())
                    .on_hover(|_, w, _| w.refresh())
                    .child(plot),
            )
    }
}
