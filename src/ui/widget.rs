pub(super) mod layout;
use super::*;
use crate::platform::widget as native;
use layout::Layout;
pub(crate) use layout::Widget;
pub(super) fn placement(app: &mut Model, next: &mut Duration) -> Option<(emath::Rect, f32)> {
    if !app.config.widget_open {
        app.widget = Widget::default();
        return None;
    }
    let desktop = native::desktop()?;
    let drag_interval = app.drag_interval();
    let state = &mut app.widget;
    let c = &mut app.config;
    let zoom = 1.;
    let reset = std::mem::take(&mut app.reset_widget);
    if reset || c.widget.passthrough || !desktop.pressed {
        state.grab = None;
    }
    let mut screen = layout::selected(c, &desktop);
    let (mut pos, mut changed) = layout::restore(c, screen, reset, &mut state.active);
    let dragging = state.grab.is_some();
    if let (Some(grab), Some(mouse)) = (state.grab, desktop.pointer) {
        if let Some(target) = desktop.screens.iter().find(|s| s.work.contains(mouse))
            && target.id != screen.id
        {
            screen = target;
            layout::select(c, screen);
            state.active.clone_from(&screen.id);
            changed = true;
        }
        pos = mouse - grab * (screen.scale * zoom);
    }

    if dragging {
        *next = (*next).min(drag_interval);
    }

    let stale = app
        .snapshot
        .readings
        .last()
        .is_some_and(|r| r.stale(chrono::Utc::now()));
    let demo = app.snapshot.state == State::Simulation;
    let base = Layout::new(c, false, stale || demo);
    let resting = layout::place(screen, pos, base.size, zoom, c.widget.snap && dragging);
    // Only explicit movement changes the persistent anchor. Expanding, transient
    // status labels and work-area changes must never walk the widget up the screen.
    if reset
        || dragging
        || !c.widget.placements.contains_key(&screen.id)
        || c.widget.placements[&screen.id].size != c.widget_size
    {
        changed |= layout::save(c, screen, resting.min);
    }

    let full = Layout::new(c, true, stale || demo);
    let larger = layout::place(screen, resting.min, full.size, zoom, false);
    if !c.widget.hover || reset {
        state.collapse();
    } else if !dragging && !desktop.pressed {
        let bounds = if state.expanded { larger } else { resting };
        let inside = desktop.pointer.is_some_and(|m| bounds.contains(m));
        if let Some(delay) = state.hover(inside, Instant::now()) {
            *next = (*next).min(delay);
        }
    }
    let rect = if state.expanded { larger } else { resting };
    let scale = screen.scale;
    state.anchor = (resting.min - rect.min) / scale;
    if changed {
        app.mark_placement(next);
    }
    Some((rect, scale))
}
impl Ui {
    pub(super) fn widget(&self, m: &Model) -> impl IntoElement + use<> {
        let c = &m.config;
        let now = chrono::Utc::now();
        let reading = m.snapshot.readings.last();
        let stale = reading.is_some_and(|r| r.stale(now));
        let demo = m.snapshot.state == State::Simulation;
        let layout = Layout::new(c, m.widget.expanded, stale || demo);
        let f = layout.fields;
        let mini = layout.minimal;
        let model = self.model.clone();
        let drag = move |e: &MouseDownEvent, _: &mut Window, _: &mut gpui::App| {
            let mut a = model.borrow_mut();
            a.widget.grab =
                Some(emath::vec2(e.position.x.into(), e.position.y.into()) - a.widget.anchor);
            a.ctx.layout();
        };
        let wake = m.ctx.clone();
        let mut body = col()
            .id("widget")
            .size_full()
            .gap_0()
            .justify_center()
            .rounded(px(16.))
            .bg(self.p.surface.alpha(c.widget.opacity as f32 / 100.))
            .p(px(if mini { 4. } else { 10. }))
            .when(c.widget.hover && !c.widget.passthrough, |body| {
                body.on_hover(move |_, _, _| wake.layout())
            });
        if !mini && f.header {
            let h = c.period_hours;
            body = body.child(
                row()
                    .gap_1()
                    .h(px(28.))
                    .child(
                        self.hint("Easy Glucose")
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(self.p.text)
                            .flex_1()
                            .cursor_grab()
                            .on_mouse_down(MouseButton::Left, drag.clone()),
                    )
                    .child(
                        self.button(format!("{h} {}", Text::Hour.get()), false, |m| {
                            let options = Config::HISTORY_PERIODS;
                            let i = options
                                .iter()
                                .position(|h| *h == m.config.period_hours)
                                .unwrap_or_default();
                            m.config.period_hours = options[(i + 1) % options.len()];
                        })
                        .px_2()
                        .min_h(px(23.)),
                    )
                    .child(self.tool(
                        Symbol::Open,
                        Text::OpenApp,
                        false,
                        false,
                        Model::show_dashboard,
                    ))
                    .child(
                        self.tool(Symbol::Close, Text::HideWidget, false, false, |a| {
                            a.config.widget_open = false
                        }),
                    ),
            );
        }
        let mut details = vec![];
        if demo {
            details.push(Text::Demo.get().to_owned())
        }
        if stale {
            details.push(Text::Stale.get().to_owned())
        }
        if !mini {
            if let Some(r) = reading {
                if f.time {
                    details.push(
                        r.measured_at
                            .with_timezone(&chrono::Local)
                            .format("%H:%M")
                            .to_string(),
                    )
                }
                if f.age {
                    details.push(format!(
                        "{} {}",
                        r.age_seconds(now).max(0) / 60,
                        Text::Minute.get()
                    ))
                }
                if f.delta
                    && let Some((d, t)) = m.snapshot.current_delta(now)
                {
                    details.push(format!("{} / {t} {}", c.unit.delta(d), Text::Minute.get()))
                }
            } else {
                details.push(Text::Waiting.get().into())
            }
        }
        let mut line = col()
            .gap_0()
            .cursor_grab()
            .on_mouse_down(MouseButton::Left, drag)
            .when(mini, |s| s.items_center())
            .child(self.value(m, layout.font, mini || f.trend, !mini && f.unit));
        if !details.is_empty() {
            line = line.child(self.hint(details.join(" · ")).text_size(px(if mini {
                10.
            } else {
                11.
            })))
        }
        body = body.child(line);
        if !mini && f.graph {
            let graph = layout.size.y
                - 20.
                - layout.font * 1.25
                - if f.header { 28. } else { 0. }
                - if f.age || f.time || f.delta || stale || demo {
                    22.
                } else {
                    0.
                };
            body = body.child(self.chart(m, graph, Surface::Widget));
        }
        body
    }
}
