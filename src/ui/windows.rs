use super::*;
use crate::{app::Wake, platform::widget as native, storage::Store};
use emath::Rect;
use native::HoverWatch;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Surface {
    Main,
    Widget,
    Preview,
    #[cfg(target_os = "macos")]
    Notch,
    #[cfg(windows)]
    Clock,
}
impl Surface {
    fn title(self) -> &'static str {
        match self {
            Self::Main => native::DASHBOARD_TITLE,
            Self::Widget => native::WIDGET_TITLE,
            #[cfg(target_os = "macos")]
            Self::Notch => native::NOTCH_TITLE,
            Self::Preview => native::PREVIEW_TITLE,
            #[cfg(windows)]
            Self::Clock => "Easy Glucose · Clock",
        }
    }
    fn close(self, m: &mut Model) {
        match self {
            Self::Main => m.close_dashboard(false),
            #[cfg(target_os = "macos")]
            Self::Notch => {
                m.config.primary_display = crate::display::Primary::MenuBar;
                m.mark_config();
            }
            Self::Preview => m.popover.close(Instant::now()),
            Self::Widget => {
                m.config.widget_open = false;
                m.mark_config()
            }
            #[cfg(windows)]
            Self::Clock => {
                m.config.clock_widget = false;
                m.mark_config()
            }
        }
        m.ctx.wake()
    }
}
// Only the values actually drawn by floating surfaces belong here. In particular,
// moving a window or editing a login must not invalidate a chart.
#[derive(PartialEq)]
struct Paint {
    generation: u64,
    revision: u64,
    dark: bool,
    language: Option<String>,
    unit: crate::core::Unit,
    limits: (u16, u16),
    period: u8,
    widget: Option<WidgetPaint>,
}
#[derive(PartialEq)]
struct WidgetPaint {
    size: crate::storage::WidgetSize,
    fields: crate::storage::WidgetFields,
    minimal: bool,
    expanded: bool,
    opacity: u8,
}
impl Paint {
    fn new(
        surface: Surface,
        c: &Config,
        generation: u64,
        revision: u64,
        expanded: bool,
        dark: bool,
    ) -> Self {
        Self {
            generation,
            revision,
            dark,
            language: c.language.clone(),
            unit: c.unit,
            limits: (c.low, c.high),
            period: c.period_hours,
            widget: (surface == Surface::Widget).then_some(WidgetPaint {
                size: c.widget_size,
                fields: c.widget.fields,
                minimal: c.widget.minimal,
                expanded,
                opacity: c.widget.opacity,
            }),
        }
    }
}

struct OpenWindow {
    surface: Surface,
    top: bool,
    handle: WindowHandle<Root>,
    paint: Option<Paint>,
    placement: Option<(Rect, bool, bool, bool)>,
}

impl HoverWatch {
    fn new(c: &Config, state: &widget::Widget, bounds: Rect) -> Option<Self> {
        (c.widget.hover && (c.widget.passthrough || state.expanded) && state.grab.is_none())
            .then_some(Self {
                bounds,
                inside: state.hover_target(),
            })
    }
}

struct Spec {
    surface: Surface,
    rect: Rect,
    scale: f32,
    top: bool,
}
impl Spec {
    fn floating(surface: Surface, rect: Rect) -> Self {
        Self {
            surface,
            rect,
            scale: 1.,
            top: true,
        }
    }
    fn options(&self, cx: &gpui::App, hidden: bool) -> WindowOptions {
        if self.surface == Surface::Main {
            return WindowOptions {
                #[cfg(target_os = "macos")]
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(native::DASHBOARD_TITLE.into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(17.), px(21.))),
                }),
                #[cfg(target_os = "macos")]
                app_owns_titlebar_drag: true,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(720.), px(670.)),
                    cx,
                ))),
                window_min_size: Some(size(px(510.), px(440.))),
                show: !hidden,
                focus: !hidden,
                ..Default::default()
            };
        }
        let pos = self.rect.min / self.scale;
        let dim = self.rect.size() / self.scale;
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(pos.x), px(pos.y)),
                size(px(dim.x), px(dim.y)),
            ))),
            titlebar: None,
            focus: self.surface == Surface::Preview,
            is_resizable: false,
            is_movable: false,
            is_minimizable: false,
            kind: if self.top {
                WindowKind::PopUp
            } else {
                WindowKind::Normal
            },
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        }
    }
}
#[cfg(any(windows, test))]
fn with_dashboard_window<M, W>(
    model: &RefCell<M>,
    slot: impl Fn(&mut M) -> &mut Option<W>,
    update: impl FnOnce(&mut W),
) {
    // ShowWindow can synchronously re-enter Root::render. End the model
    // borrow in a separate statement before calling into Windows.
    let window = slot(&mut model.borrow_mut()).take();
    if let Some(mut window) = window {
        update(&mut window);
        *slot(&mut model.borrow_mut()) = Some(window);
    }
}

fn root(model: Shared, surface: Surface, w: &mut Window, cx: &mut gpui::App) -> Entity<Root> {
    w.set_window_title(surface.title());
    #[cfg(windows)]
    if surface == Surface::Main {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let mut a = model.borrow_mut();
        if let Ok(handle) = HasWindowHandle::window_handle(w)
            && let RawWindowHandle::Win32(win) = handle.as_raw()
        {
            a.root_window =
                crate::platform::dashboard::DashboardWindow::new(win, &a.data_dir, a.ctx.clone())
                    .ok();
        }
    }
    let state = model.clone();
    w.on_window_should_close(cx, move |_, _| {
        surface.close(&mut state.borrow_mut());
        false
    });
    cx.new(|cx| {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        if surface == Surface::Preview {
            model
                .borrow_mut()
                .popover
                .focus(w.is_window_active(), Instant::now());
            cx.observe_window_activation(w, |r: &mut Root, w, _| {
                let mut m = r.model.borrow_mut();
                m.popover.focus(w.is_window_active(), Instant::now());
                m.ctx.wake();
            })
            .detach();
        }
        cx.observe_window_visibility(w, |r: &mut Root, visibility, w, _| {
            if visibility.is_visible() {
                w.refresh();
            }
            r.model.borrow().ctx.layout();
        })
        .detach();
        cx.observe_window_appearance(w, |r: &mut Root, _, _| r.model.borrow().ctx.wake())
            .detach();
        Root {
            model,
            surface,
            focus,
            fields: None,
            edit: Default::default(),
        }
    })
}
fn requested(m: &mut Model) -> (Duration, Vec<Spec>) {
    let mut delay = m.tick();
    let mut wanted = vec![Spec::floating(Surface::Main, Rect::NOTHING)];
    if let Some((rect, scale)) = widget::placement(m, &mut delay) {
        wanted.push(Spec {
            surface: Surface::Widget,
            rect,
            scale,
            top: m.config.always_on_top,
        });
    }
    #[cfg(windows)]
    if let Some(rect) = clock::placement(m, &mut delay) {
        wanted.push(Spec::floating(Surface::Clock, rect))
    }
    #[cfg(target_os = "macos")]
    if let Some(rect) = notch::placement(m, &mut delay) {
        m.popover.close(Instant::now());
        wanted.push(Spec::floating(Surface::Notch, rect));
    }
    if m.popover.open {
        wanted.push(Spec::floating(
            Surface::Preview,
            Rect::from_min_size(m.popover.position, popover::SIZE),
        ))
    }
    (delay, wanted)
}
pub fn run(
    store: Store,
    config: Config,
    notice: Option<String>,
    demo: bool,
    background: bool,
    start: Option<Instant>,
) {
    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            input::bind(cx);
            let (wake, rx) = Wake::channel();
            let mut app = match Model::new(wake, store, config, notice, demo, background) {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("{}", crate::i18n::notice(&e));
                    cx.quit();
                    return;
                }
            };
            app.diagnostics_start = start;
            let model = Rc::new(RefCell::new(app));
            let state = model.clone();
            cx.on_app_quit(move |_| {
                state.borrow_mut().shutdown();
                async {}
            })
            .detach();
            cx.spawn(async move |cx| {
                let mut windows: Vec<OpenWindow> = Vec::new();
                let mut next_age = Instant::now();
                let mut hidden = false;
                let mut monitor = None;
                #[cfg(target_os = "macos")]
                let mut notch_monitor = None;
                let mut hover_mode = None;
                let wake = model.borrow().ctx.clone();
                #[cfg(target_os = "macos")]
                let _screens = native::ScreenMonitor::attach(&wake);
                loop {
                    let content = model.borrow().ctx.take_content();
                    let (delay, wanted) = requested(&mut model.borrow_mut());
                    let now = Instant::now();
                    let age_due = now >= next_age;
                    if age_due {
                        next_age = now + Duration::from_secs(30);
                    }
                    // A drag or hover must never postpone the next freshness update.
                    let deadline = (now + delay).min(next_age);
                    let mut watch = None;
                    if model.borrow().quit {
                        cx.update(|cx| cx.quit());
                        break;
                    }
                    windows.retain(|win| {
                        if wanted
                            .iter()
                            .any(|s| s.surface == win.surface && s.top == win.top)
                        {
                            return true;
                        }
                        #[cfg(target_os = "macos")]
                        if win.surface == Surface::Notch {
                            notch_monitor = None;
                        }
                        if win.surface == Surface::Widget {
                            monitor = None;
                        }
                        let _ = win.handle.update(cx, |_, w, _| w.remove_window());
                        false
                    });
                    #[cfg(target_os = "macos")]
                    let mut notch_ready = false;
                    for spec in wanted {
                        let surface = spec.surface;
                        if !windows.iter().any(|win| win.surface == surface) {
                            let shared = model.clone();
                            let opened = cx
                                .update(|cx| {
                                    cx.open_window(
                                        spec.options(cx, model.borrow().hidden),
                                        move |w, cx| root(shared, surface, w, cx),
                                    )
                                })
                                .await;
                            match opened {
                                Ok(handle) => windows.push(OpenWindow {
                                    surface,
                                    top: spec.top,
                                    handle,
                                    paint: None,
                                    placement: None,
                                }),
                                Err(e) => {
                                    eprintln!("GPUI {surface:?} {e}");
                                    if surface == Surface::Main {
                                        cx.update(|cx| cx.quit());
                                        return;
                                    }
                                    #[cfg(target_os = "macos")]
                                    if surface == Surface::Notch {
                                        // Keep the preference and retry at the next scheduler wake.
                                        continue;
                                    }
                                    let mut m = model.borrow_mut();
                                    surface.close(&mut m);
                                    m.report(Text::TrayUnavailable);
                                    continue;
                                }
                            }
                        }
                        let Some(win) = windows.iter_mut().find(|win| win.surface == surface)
                        else {
                            continue;
                        };
                        let h = &win.handle;
                        let visible = h
                            .update(cx, |_, w, _| w.visibility().is_visible())
                            .unwrap_or(false);
                        #[cfg(target_os = "macos")]
                        if surface == Surface::Notch {
                            let placement = (spec.rect, false, true, false);
                            let changed = win.placement != Some(placement);
                            if changed
                                && native::apply(surface.title(), spec.rect, false, true).is_some()
                            {
                                win.placement = Some(placement);
                            }
                            notch_ready = win.placement == Some(placement);
                            if notch_monitor.is_none() {
                                notch_monitor =
                                    native::HoverMonitor::attach(native::NOTCH_TITLE, &wake);
                            }
                            let repaint = model.borrow_mut().notch.take_repaint();
                            if changed || repaint || (visible && (content || age_due)) {
                                let _ = h.update(cx, |_, w, _| w.refresh());
                            }
                            continue;
                        }
                        if surface == Surface::Main {
                            let (hide, focus) = {
                                let mut m = model.borrow_mut();
                                if !m.hidden
                                    && !m.focus_requested
                                    && native::minimized(surface.title())
                                {
                                    m.close_dashboard(true);
                                }
                                (m.hidden, std::mem::take(&mut m.focus_requested))
                            };
                            if !hide
                                && (visible || focus || hidden)
                                && (content || age_due || hidden || focus)
                            {
                                let _ = h.update(cx, |_, w, _| w.refresh());
                            }
                            if hide != hidden || focus {
                                #[cfg(windows)]
                                with_dashboard_window(
                                    &model,
                                    |m| &mut m.root_window,
                                    |main| {
                                        main.set_hidden(hide);
                                    },
                                );
                                #[cfg(target_os = "macos")]
                                native::show_main(surface.title(), !hide);
                                hidden = hide;
                                if !hide {
                                    let _ = h.update(cx, |_, w, cx| {
                                        cx.activate(true);
                                        w.activate_window()
                                    });
                                }
                            }
                        } else {
                            let (blur, passthrough, theme) = {
                                let m = model.borrow();
                                let options = &m.config.widget;
                                (
                                    surface == Surface::Widget
                                        && !m.reduce_effects()
                                        && options.blur
                                        && options.opacity < 100,
                                    surface == Surface::Widget && options.passthrough,
                                    m.config.theme,
                                )
                            };
                            let dark =
                                cx.update(|cx| Palette::new(theme, cx.window_appearance()).dark);
                            let paint = {
                                let m = model.borrow();
                                if visible && surface == Surface::Widget {
                                    watch = HoverWatch::new(&m.config, &m.widget, spec.rect);
                                }
                                Paint::new(
                                    surface,
                                    &m.config,
                                    m.generation,
                                    m.data_revision,
                                    m.widget.expanded,
                                    dark,
                                )
                            };
                            if visible && (age_due || win.paint.as_ref() != Some(&paint)) {
                                let _ = h.update(cx, |_, w, _| w.refresh());
                                win.paint = Some(paint);
                            }
                            let rect = spec.rect;
                            #[cfg(windows)]
                            let rect = if surface != Surface::Widget {
                                native::physical(rect)
                            } else {
                                rect
                            };
                            // Always place new or moved windows, even if currently off screen.
                            // Avoid native work on an unchanged, occluded surface.
                            let placement = (rect, blur, dark, passthrough);
                            if visible || win.placement != Some(placement) {
                                if native::apply(surface.title(), rect, blur, dark).is_some() {
                                    win.placement = Some(placement);
                                }
                                native::floating(surface.title(), spec.top, passthrough);
                            }
                        }
                    }
                    #[cfg(target_os = "macos")]
                    {
                        // Hide the status item only after the panel was successfully placed.
                        let menu = {
                            let mut m = model.borrow_mut();
                            let active = m.config.primary_display.resolve(notch_ready);
                            m.sync_tray(active);
                            if std::mem::take(&mut m.notch.menu_requested) && notch_ready {
                                m.tray.as_ref().map(|tray| tray.menu.clone())
                            } else {
                                None
                            }
                        };
                        // Native menu tracking runs a nested event loop. Drop the model borrow first.
                        if let Some(menu) = menu {
                            native::notch_menu(&menu);
                            wake.wake();
                        }
                    }
                    // Only fall back to polling if the native listener could not be installed.
                    let listening = native::HoverMonitor::track(&mut monitor, watch, &wake);
                    let mode = watch.map(|_| {
                        if listening {
                            "native"
                        } else {
                            "timer fallback"
                        }
                    });
                    if start.is_some() && mode != hover_mode {
                        eprintln!("diagnostic: hover {}", mode.unwrap_or("idle"));
                        hover_mode = mode;
                    }
                    if listening {
                        watch = None;
                    }
                    loop {
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        if remaining.is_zero() {
                            break;
                        }
                        let sleep = match watch {
                            Some(_) => remaining.min(Duration::from_millis(150)),
                            None => remaining,
                        };
                        let timer = cx.background_executor().timer(sleep);
                        let notified = futures_lite::future::race(
                            async {
                                let _ = rx.recv().await;
                                true
                            },
                            async {
                                timer.await;
                                false
                            },
                        )
                        .await;
                        if notified || Instant::now() >= deadline {
                            break;
                        }
                        if let Some(probe) = watch
                            && probe.crossed(native::pointer_inside(probe.bounds))
                        {
                            break;
                        }
                    }
                }
            })
            .detach();
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashboard_visibility_allows_synchronous_render() {
        #[derive(Default)]
        struct State {
            root_window: Option<bool>,
            renders: usize,
        }
        let model = Rc::new(RefCell::new(State {
            root_window: Some(false),
            ..State::default()
        }));
        for hide in [true, false] {
            with_dashboard_window(
                &model,
                |m| &mut m.root_window,
                |hidden| {
                    assert_ne!(*hidden, hide);
                    *hidden = hide;
                    // Simulate Root::render during ShowWindow's WM_SHOWWINDOW callback.
                    model.borrow_mut().renders += 1;
                },
            );
            assert_eq!(model.borrow().root_window, Some(hide));
        }
        assert_eq!(model.borrow().renders, 2);
    }

    #[test]
    fn hover_wakes_only_on_boundary_crossing() {
        let mut c = Config::default();
        let mut state = widget::Widget::default();
        let bounds = Rect::EVERYTHING;
        c.widget.passthrough = true;
        assert!(HoverWatch::new(&c, &state, bounds).is_none());
        c.widget.hover = true;
        let probe = HoverWatch::new(&c, &state, bounds).unwrap();
        assert!(!probe.crossed(None));
        assert!(!probe.crossed(Some(false)));
        assert!(probe.crossed(Some(true)));
        let start = Instant::now();
        state.hover(true, start);
        let pending = HoverWatch::new(&c, &state, bounds).unwrap();
        assert!(!pending.crossed(Some(true)));
        assert!(pending.crossed(Some(false)));
        state.hover(true, start + Duration::from_millis(181));
        let expanded = HoverWatch::new(&c, &state, bounds).unwrap();
        assert!(!expanded.crossed(Some(true)));
        assert!(expanded.crossed(Some(false)));
        state.collapse();
        c.widget.passthrough = false;
        assert!(HoverWatch::new(&c, &state, bounds).is_none());
    }

    #[test]
    fn floating_content_ignores_position_but_tracks_shared_and_local_changes() {
        let mut c = Config::default();
        let draw = |surface, c: &Config| Paint::new(surface, c, 1, 1, false, false);
        let widget = draw(Surface::Widget, &c);
        let preview = draw(Surface::Preview, &c);
        c.widget_position = Some([3., 12.]);
        c.widget.passthrough = true;
        assert!(widget == draw(Surface::Widget, &c));
        c.widget.opacity = 75;
        assert!(widget != draw(Surface::Widget, &c));
        assert!(preview == draw(Surface::Preview, &c));
        c.period_hours = 24;
        assert!(preview != draw(Surface::Preview, &c));
        assert!(draw(Surface::Widget, &c) != Paint::new(Surface::Widget, &c, 1, 2, false, false));
        assert!(draw(Surface::Widget, &c) != Paint::new(Surface::Widget, &c, 1, 1, true, false));
    }
}
