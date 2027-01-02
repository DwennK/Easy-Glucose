mod chart;
#[cfg(windows)]
mod clock;
pub mod dashboard;
mod input;
#[cfg(target_os = "macos")]
pub(crate) mod notch;
pub mod popover;
#[cfg(target_os = "macos")]
mod primary;
mod settings;
pub(crate) mod statistics;
mod symbols;
use symbols::Symbol;
mod theme;
pub(crate) mod widget;
mod windows;
use crate::{
    app::{App as Model, Page},
    i18n::Text,
    services::State,
    storage::Config,
};
use gpui::{
    Bounds, Context, Div, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, QuitMode, Rgba, Role, Stateful, TextAlign, TextRun, Toggled, Window,
    WindowAppearance, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, canvas, div, fill, point, prelude::*, px, relative, rgb, size,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};
use theme::*;
use windows::Surface;
pub use windows::run;

type Shared = Rc<RefCell<Model>>;
struct Root {
    model: Shared,
    surface: Surface,
    focus: FocusHandle,
    fields: Option<settings::Fields>,
    edit: settings::Editor,
}
struct Ui {
    focus: FocusHandle,
    model: Shared,
    p: Palette,
    counter: Cell<usize>,
    edit: settings::Editor,
}
impl Render for Root {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut m = self.model.borrow_mut();
        if let Some(start) = m.diagnostics_start.take() {
            eprintln!(
                "diagnostic: first GPUI render after {:.2} ms",
                start.elapsed().as_secs_f64() * 1000.
            );
        }
        #[cfg(target_os = "macos")]
        let theme = if self.surface == Surface::Notch {
            crate::storage::Theme::Dark
        } else {
            m.config.theme
        };
        #[cfg(windows)]
        let theme = m.config.theme;
        let ui = Ui {
            focus: self.focus.clone(),
            model: self.model.clone(),
            p: Palette::new(theme, w.appearance()),
            counter: Cell::new(0),
            edit: self.edit.clone(),
        };
        if let Some(fields) = &self.fields
            && (m.page != Page::Settings
                || m.settings_tab != 2
                || m.snapshot.habit_scope.is_none()
                || m.snapshot.state == State::Simulation)
        {
            fields.clear_archive(w, cx);
        }
        let body = match self.surface {
            Surface::Main => ui
                .main(
                    &mut m,
                    self.fields.get_or_insert_with(|| settings::Fields::new(cx)),
                    w,
                    cx,
                )
                .into_any_element(),
            #[cfg(target_os = "macos")]
            Surface::Notch => ui.notch(&m, w).into_any_element(),
            Surface::Preview => ui.preview(&m).into_any_element(),
            Surface::Widget => ui.widget(&m).into_any_element(),
            #[cfg(windows)]
            Surface::Clock => ui.clock(&m).into_any_element(),
        };
        div()
            .size_full()
            .track_focus(&self.focus)
            .text_size(px(13.))
            .line_height(relative(1.35))
            .text_color(ui.p.text)
            .on_key_down(cx.listener(Self::key))
            .child(body)
    }
}
impl Root {
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.key == "escape" && self.edit.borrow_mut().take().is_some() {
            w.focus(&self.focus, cx);
            cx.notify();
            return;
        }
        if k.key == "tab"
            && let Some(fields) = &self.fields
        {
            let login = fields.login.read(cx).focus_handle(cx);
            let password = fields.password.read(cx).focus_handle(cx);
            if !k.modifiers.shift && login.is_focused(w) {
                w.focus(&password, cx);
                return;
            }
            if k.modifiers.shift && password.is_focused(w) {
                w.focus(&login, cx);
                return;
            }
            if k.modifiers.shift {
                w.focus_prev(cx)
            } else {
                w.focus_next(cx)
            }
            return;
        }
        let mut a = self.model.borrow_mut();
        if k.modifiers.secondary(cx) {
            match k.key.as_str() {
                "," => {
                    a.show_dashboard();
                    a.page = Page::Settings
                }
                "r" => a.refresh(),
                "w" => {
                    a.config.widget_open = !a.config.widget_open;
                    a.mark_config()
                }
                "q" => a.quit = true,
                _ => return,
            }
        } else if k.key == "escape" {
            match self.surface {
                #[cfg(target_os = "macos")]
                Surface::Notch => a.notch.dismiss(),
                Surface::Preview => a.popover.close(Instant::now()),
                Surface::Widget => {
                    a.config.widget_open = false;
                    a.mark_config()
                }
                Surface::Main if a.languages_open => a.languages_open = false,
                Surface::Main if a.account_open => a.account_open = false,
                Surface::Main if a.page != Page::Onboarding => a.page = Page::Dashboard,
                _ => return,
            }
        } else if k.key == "enter"
            && let Some(fields) = &self.fields
            && fields.password.read(cx).focus_handle(cx).is_focused(w)
            && (a.page == Page::Onboarding || (a.page == Page::Settings && a.settings_tab == 1))
        {
            fields.submit(&mut a, w, cx)
        } else {
            return;
        }
        if k.key == "escape" {
            w.focus(&self.focus, cx);
        }
        a.ctx.wake();
    }
}
impl Ui {
    fn main(
        &self,
        m: &mut Model,
        fields: &settings::Fields,
        w: &mut Window,
        cx: &mut Context<Root>,
    ) -> Div {
        let p = self.p;
        let width = f32::from(w.viewport_size().width);
        let nav = row()
            .px_4()
            .py(px(11.))
            .flex_none()
            .flex_wrap()
            .justify_between()
            .min_h(px(57.));
        #[cfg(target_os = "macos")]
        let mut nav = nav
            .when(!w.is_fullscreen(), |s| s.pl(px(94.)))
            .on_mouse_down(MouseButton::Left, |e, w, _| {
                if e.click_count == 2 {
                    w.titlebar_double_click()
                } else if !w.is_fullscreen() {
                    w.start_window_move()
                }
            });
        #[cfg(windows)]
        let mut nav = nav;
        if m.page == Page::Onboarding {
            nav = nav
                .px_4()
                .justify_center()
                .child(Symbol::Source.draw(p.tint, 19.))
                .child(heading("Easy Glucose"))
        } else {
            #[cfg(target_os = "macos")]
            if width >= 700. {
                nav = nav.child(heading("Easy Glucose").text_size(px(13.)).flex_none());
            }
            let mut pages = self.segments().rounded_full().p(px(3.));
            for (page, title, icon) in [
                (Page::Dashboard, Text::Dashboard, Symbol::Pulse),
                (Page::Statistics, Text::Statistics, Symbol::Statistics),
                (Page::Settings, Text::Settings, Symbol::Settings),
            ] {
                pages = pages.child(self.tab(icon, title, m.page == page, move |a| {
                    a.page = page;
                    a.languages_open = false;
                    a.confirm_clear = false;
                    a.pending_retention = None;
                }));
            }
            nav = nav.child(pages).child(self.tool(
                Symbol::Widget,
                Text::Widget,
                width >= 620.,
                m.config.widget_open,
                |a| a.config.widget_open = !a.config.widget_open,
            ));
        }
        let mut content = col().gap_3().p_4().w_full().max_w(px(900.)).flex_none();
        if let Some((generation, kinds)) = &m.active_alerts
            && *generation == m.generation
        {
            let labels = kinds
                .iter()
                .map(|k| k.title().get())
                .collect::<Vec<_>>()
                .join(" · ");
            content = content.child(
                row()
                    .justify_between()
                    .child(self.badge(labels, p.red))
                    .child(self.button(Text::Close.get(), false, |a| a.active_alerts = None)),
            );
        }
        if let Some(message) = &m.notice {
            content = content.child(
                row()
                    .justify_between()
                    .child(
                        div()
                            .flex_1()
                            .text_color(p.amber)
                            .child(crate::i18n::notice(message).to_string()),
                    )
                    .child(self.button(Text::Close.get(), false, |a| a.notice = None)),
            );
        }
        if m.page == Page::Dashboard && m.updates.has_update() {
            content = content.child(self.updates(m))
        }
        let mut toolbar = col()
            .gap_0()
            .flex_none()
            .border_b_1()
            .border_color(p.divider)
            .child(nav);
        if m.page == Page::Settings {
            let mut tabs = self.segments();
            for (i, t) in [
                (0, Text::Display),
                (1, Text::SourcesTab),
                (3, Text::Alerts),
                (2, Text::Advanced),
            ] {
                tabs = tabs.child(self.segment(t.get(), m.settings_tab == i, move |a| {
                    a.settings_tab = i;
                    a.languages_open = false;
                    a.confirm_clear = false;
                    a.pending_retention = None;
                }));
            }
            toolbar = toolbar.child(row().w_full().justify_center().px_3().pb_3().child(tabs))
        }
        let id = m.page as usize * 10 + m.settings_tab;
        content = content.child(match m.page {
            Page::Dashboard => self.dashboard(m),
            Page::Statistics => self.stats(m),
            Page::Settings | Page::Onboarding => self.settings(m, fields, w, cx),
        });
        col().gap_0().size_full().bg(p.bg).child(toolbar).child(
            col()
                .id(("page", id))
                .items_center()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(content),
        )
    }
    fn updates(&self, m: &Model) -> Div {
        let mut controls = self
            .group(Text::Updates)
            .child(self.hint(m.updates.message()));
        if m.updates.available() {
            controls = controls.child(self.button(Text::InstallUpdate.get(), true, |a| {
                a.updates.install(&a.ctx)
            }))
        } else if !m.updates.busy() {
            controls =
                controls.child(self.button(Text::CheckUpdate.get(), false, |a| a.check_updates()))
        }
        controls
    }
}
