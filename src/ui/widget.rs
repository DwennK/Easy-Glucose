pub(super) mod layout;
use crate::{
    app::App,
    i18n::Text,
    platform::widget as native,
    services::State,
    ui::{self, dashboard, theme},
};
use eframe::egui::{self, Color32, RichText, Vec2, vec2};
use layout::Layout;
pub(crate) use layout::Widget;
use std::time::{Duration, Instant};

pub(crate) fn window(app: &mut App, ctx: &egui::Context) {
    if !app.config.widget_open {
        app.widget = Widget::default();
        return;
    }
    let Some(desktop) = native::desktop() else {
        return;
    };
    let state = &mut app.widget;
    let c = &mut app.config;
    let zoom = ctx.zoom_factor();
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
        ctx.request_repaint_after(Duration::from_millis(16));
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
            ctx.request_repaint_after(delay);
        }
    }
    // Click-through windows receive no cursor-enter/leave events.
    if c.widget.hover && (c.widget.passthrough || state.expanded) {
        ctx.request_repaint_after(Duration::from_millis(150));
    }
    let (layout, rect) = if state.expanded {
        (full, larger)
    } else {
        (base, resting)
    };
    let title = format!("Easy Glucose · {}", Text::Widget.get());
    let blur = c.widget.blur && c.widget.opacity < 100;
    let id = egui::ViewportId::from_hash_of("glucose_widget");
    let builder = egui::ViewportBuilder::default()
        .with_taskbar(false)
        .with_active(false)
        .with_resizable(false)
        .with_mouse_passthrough(c.widget.passthrough)
        .with_window_level(if c.always_on_top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        })
        .with_position(rect.min / (screen.scale * zoom))
        .with_inner_size(layout.size);
    if changed {
        app.mark_config();
    }
    ui::show_floating_window(ctx, id, title.clone(), builder, |ctx| {
        native::apply(&title, rect, blur, ctx.style().visuals.dark_mode);
        let anchor_offset = (resting.min - rect.min) / (screen.scale * zoom);
        let was_dragging = app.widget.grab.is_some();
        draw(app, ctx, layout, stale, demo);
        // Keep the resting anchor under the same point when expanded against an edge.
        if !was_dragging && let Some(grab) = &mut app.widget.grab {
            *grab -= anchor_offset;
        }
    });
}

fn draw(app: &mut App, ctx: &egui::Context, layout: Layout, stale: bool, demo: bool) {
    if ui::escape_outside_popup(ctx) || ctx.input(|i| i.viewport().close_requested()) {
        app.config.widget_open = false;
        app.mark_config();
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Comma)) {
        app.show_dashboard();
        app.page = crate::app::Page::Settings;
        app.settings_tab = 0;
    }
    let p = theme::palette(ctx);
    let alpha = (u16::from(app.config.widget.opacity) * 255 / 100) as u8;
    let fill = Color32::from_rgba_unmultiplied(p.surface.r(), p.surface.g(), p.surface.b(), alpha);
    let halo = !app.config.widget.blur && alpha < 150;
    let fields = layout.fields;
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(fill)
                .corner_radius(16)
                .inner_margin(if layout.minimal { 4 } else { 10 }),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            ui.spacing_mut().button_padding = vec2(5., 2.);
            ui.spacing_mut().interact_size.y = 20.;
            if !layout.minimal && fields.header {
                header(app, ui);
            }
            let reading = app.snapshot.readings.last();
            let now = chrono::Utc::now();
            let mut details = Vec::new();
            if demo && (layout.minimal || !fields.header) {
                details.push(Text::Demo.get().to_owned());
            }
            if stale {
                details.push(Text::Stale.get().to_owned());
            }
            if !layout.minimal {
                if let Some(r) = reading {
                    if fields.time {
                        details.push(
                            r.measured_at
                                .with_timezone(&chrono::Local)
                                .format("%H:%M")
                                .to_string(),
                        );
                    }
                    if fields.age {
                        details.push(format!(
                            "{} {}",
                            r.age_seconds(now).max(0) / 60,
                            Text::Minute.get()
                        ));
                    }
                    if fields.delta
                        && let Some((delta, mins)) = app.snapshot.current_delta(now)
                    {
                        details.push(format!(
                            "{} / {mins} {}",
                            app.config.unit.delta(delta),
                            Text::Minute.get()
                        ));
                    }
                } else {
                    details.push(Text::Waiting.get().to_owned());
                }
            }
            let value = reading.map_or_else(|| "—".to_string(), |r| r.display(app.config.unit));
            let arrow = reading
                .filter(|_| !stale && (fields.trend || layout.minimal))
                .map_or("", |r| r.trend.arrow());
            let unit = if !layout.minimal && fields.unit {
                app.config.unit.label()
            } else {
                ""
            };
            let color = theme::ink(ctx, dashboard::reading_color(app));
            let (rect, response) = ui.allocate_exact_size(
                vec2(ui.available_width(), layout.font * 1.25),
                egui::Sense::hover(),
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Label,
                    true,
                    format!("{value} {arrow} {unit} {}", details.join(" ")),
                )
            });
            let mut line = egui::text::LayoutJob::default();
            for (text, size, ink, space) in [
                (value.as_str(), layout.font, p.text, 0.),
                (arrow, layout.font * 0.68, color, 6.),
                (unit, 13., p.muted, 8.),
            ] {
                if !text.is_empty() {
                    line.append(
                        text,
                        space,
                        egui::TextFormat {
                            valign: egui::Align::Center,
                            ..egui::TextFormat::simple(egui::FontId::proportional(size), ink)
                        },
                    );
                }
            }
            paint_line(ui, rect, line, layout.minimal, halo);
            let mut handle = rect;
            if !details.is_empty() {
                let (r, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), if layout.minimal { 14. } else { 18. }),
                    egui::Sense::hover(),
                );
                let mut line = egui::text::LayoutJob::default();
                let ink = if stale || (demo && (layout.minimal || !fields.header)) {
                    theme::ink(ctx, theme::ORANGE)
                } else {
                    p.muted
                };
                line.append(
                    &details.join("  ·  "),
                    0.,
                    egui::TextFormat::simple(egui::FontId::proportional(12.), ink),
                );
                paint_line(ui, r, line, layout.minimal, halo);
                handle = handle.union(r);
            }
            drag(app, ui, handle);
            if !layout.minimal && fields.graph {
                dashboard::chart(
                    ui,
                    "widget_chart",
                    &app.snapshot.readings,
                    &app.config,
                    ui.available_height().max(20.),
                    true,
                );
            }
        });
}

fn paint_line(
    ui: &egui::Ui,
    rect: egui::Rect,
    mut line: egui::text::LayoutJob,
    centered: bool,
    halo: bool,
) {
    let painter = ui.painter();
    let mut galley = painter.layout_job(line.clone());
    if galley.size().x > rect.width() {
        let ratio = (rect.width() / galley.size().x * 0.96).max(0.1);
        for section in &mut line.sections {
            section.format.font_id.size *= ratio;
        }
        galley = painter.layout_job(line);
    }
    let x = if centered {
        rect.center().x - galley.size().x / 2.
    } else {
        rect.left()
    };
    let pos = egui::pos2(x, rect.center().y - galley.size().y / 2.);
    if halo {
        let halo = theme::palette(ui.ctx()).surface.gamma_multiply(0.82);
        for offset in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
            painter.galley_with_override_text_color(pos + offset, galley.clone(), halo);
        }
    }
    painter.galley(pos, galley, Color32::WHITE);
}

fn drag(app: &mut App, ui: &mut egui::Ui, rect: egui::Rect) {
    if app.config.widget.passthrough {
        return;
    }
    let response = ui
        .interact(rect, ui.next_auto_id().with("drag"), egui::Sense::drag())
        .on_hover_cursor(egui::CursorIcon::Grab);
    if response.drag_started_by(egui::PointerButton::Primary) {
        app.widget.grab = ui.input(|i| i.pointer.press_origin().map(|p| p.to_vec2()));
        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
    }
}

fn header(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let p = theme::palette(&ctx);
    let header = ui.horizontal(|ui| {
        ui::logo(ui, 18.0);
        ui.add(egui::Label::new(
            RichText::new(if app.snapshot.state == State::Simulation {
                Text::Demo.get()
            } else {
                "Easy Glucose"
            })
            .size(10.0)
            .strong()
            .color(if app.snapshot.state == State::Simulation {
                theme::ink(&ctx, theme::ORANGE)
            } else {
                p.muted
            }),
        ));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let close = ui::tool_button(
                ui,
                egui::Button::image(ui::tool_icon(
                    ui,
                    egui::include_image!("../../assets/close.svg"),
                )),
                Text::HideWidget.get(),
                true,
            );
            if close.clicked() {
                app.config.widget_open = false;
                app.mark_config();
            }
            let open = ui::tool_button(
                ui,
                egui::Button::image(ui::tool_icon(
                    ui,
                    egui::include_image!("../../assets/expand.svg"),
                )),
                Text::OpenApp.get(),
                true,
            );
            if open.clicked() {
                app.show_dashboard();
            }
            let hours = app.config.period_hours;
            let period = egui::ComboBox::from_id_salt("widget_history_period")
                .width(48.0)
                .selected_text(format!("{hours} {}", Text::Hour.get()))
                .show_ui(ui, |ui| {
                    for h in crate::storage::Config::HISTORY_PERIODS {
                        if ui
                            .selectable_value(
                                &mut app.config.period_hours,
                                h,
                                format!("{h} {}", Text::Hour.get()),
                            )
                            .clicked()
                        {
                            ui.close();
                        }
                    }
                });
            if app.config.period_hours != hours {
                app.mark_config();
            }
            period.response.rect.left()
        })
        .inner
    });
    let mut handle = header.response.rect;
    handle.max.x = header.inner - 2.0;
    drag(app, ui, handle);
}
