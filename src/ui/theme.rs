use super::*;
use crate::storage::Theme;
#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub dark: bool,
    pub bg: Rgba,
    pub surface: Rgba,
    pub text: Rgba,
    pub secondary: Rgba,
    pub divider: Rgba,
    pub track: Rgba,
    pub raised: Rgba,
    pub blue: Rgba,
    pub tint: Rgba,
    // Retain the existing chart palette independently of the controls.
    pub panel: Rgba,
    pub ink: Rgba,
    pub muted: Rgba,
    pub line: Rgba,
    pub soft: Rgba,
    pub accent: Rgba,
    pub green: Rgba,
    pub amber: Rgba,
    pub red: Rgba,
}
impl Palette {
    pub fn new(theme: Theme, appearance: WindowAppearance) -> Self {
        let dark = match theme {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => matches!(
                appearance,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        let color = |l, d| rgb(if dark { d } else { l });
        Self {
            dark,
            bg: color(0xf5f5f7, 0x1c1c1e),
            surface: color(0xffffff, 0x2c2c2e),
            text: color(0x1c1c1e, 0xf5f5f7),
            secondary: color(0x646469, 0xbdbdc2),
            divider: color(0x000000, 0xffffff).alpha(if dark { 0.14 } else { 0.10 }),
            track: color(0x767680, 0x93939b).alpha(if dark { 0.23 } else { 0.15 }),
            raised: color(0xffffff, 0x57575c),
            blue: color(0x0069d9, 0x0875df),
            tint: color(0x0064d2, 0x69b4ff),
            panel: color(0xffffff, 0x19212e),
            ink: color(0x102337, 0xf2f6fb),
            muted: color(0x52667c, 0xadbed4),
            line: color(0xdde5ee, 0x303e51),
            soft: color(0xeaf1f8, 0x263549),
            accent: color(0x145ad2, 0x85baff),
            green: color(0x00795f, 0x5bdfb5),
            amber: color(0x995407, 0xffc060),
            red: color(0xbf2941, 0xff8493),
        }
    }
}
pub(super) fn row() -> Div {
    div().flex().items_center().gap_2()
}
pub(super) fn col() -> Div {
    div().flex().flex_col().gap_2()
}
pub(super) fn heading(s: impl Into<String>) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(15.))
        .child(s.into())
}
pub(super) fn shadow(alpha: f32, blur: f32) -> Vec<gpui::BoxShadow> {
    vec![gpui::BoxShadow::new(px(0.), px(1.), rgb(0).alpha(alpha).into()).blur_radius(px(blur))]
}

pub(super) struct Tip(pub(super) String, pub(super) Palette);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded_md()
            .shadow_md()
            .p_2()
            .bg(self.1.ink)
            .text_color(self.1.panel)
            .text_size(px(12.))
            .child(self.0.clone())
    }
}

#[derive(Clone, Copy)]
enum Style {
    Button,
    Primary,
    Segment(bool),
    Plain,
    Toggle(bool),
}

impl Ui {
    pub fn hint(&self, s: impl Into<String>) -> Div {
        div()
            .text_size(px(12.))
            .text_color(self.p.secondary)
            .child(s.into())
    }
    pub fn card(&self) -> Div {
        col()
            .flex_none()
            .p_4()
            .rounded(px(16.))
            .border_1()
            .border_color(self.p.divider)
            .bg(self.p.surface)
            .shadow(shadow(0.035, 3.))
    }
    pub fn group(&self, title: Text) -> Div {
        let (symbol, color) = match title {
            Text::Sources => (Symbol::Source, 0x007aff),
            Text::Alerts => (Symbol::Alerts, 0xf0444b),
            Text::Sound => (Symbol::Sound, 0xee3566),
            Text::Widget | Text::WidgetFields | Text::Extras => (Symbol::Widget, 0x5856d6),
            Text::PrimaryDisplay | Text::Display | Text::AppearanceUnits => {
                (Symbol::Display, 0x007aff)
            }
            Text::ChartGuides => (Symbol::Pulse, 0x00a182),
            Text::Updates | Text::LocalHistory => (Symbol::Download, 0x007aff),
            _ => (Symbol::Settings, 0x77777d),
        };
        self.card().gap(px(7.)).child(
            row()
                .pb_1()
                .child(
                    row()
                        .size(px(23.))
                        .rounded(px(6.))
                        .justify_center()
                        .bg(rgb(color))
                        .child(symbol.draw(rgb(0xffffff), 15.)),
                )
                .child(heading(title.get()).text_size(px(14.))),
        )
    }
    pub fn line(&self, label: Text, control: impl IntoElement) -> Div {
        row()
            .min_h(px(36.))
            .pt(px(6.))
            .border_t_1()
            .border_color(self.p.divider)
            .flex_wrap()
            .justify_between()
            .child(label.get())
            .child(control)
    }
    pub fn segments(&self) -> Div {
        row()
            .flex_wrap()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(10.))
            .bg(self.p.track)
    }
    pub fn segment(
        &self,
        label: impl Into<String>,
        selected: bool,
        f: impl Fn(&mut Model) + 'static,
    ) -> Stateful<Div> {
        self.segment_control(label, selected, move |m, _, _| f(m))
    }
    pub fn segment_control(
        &self,
        label: impl Into<String>,
        selected: bool,
        f: impl Fn(&mut Model, &mut Window, &mut gpui::App) + 'static,
    ) -> Stateful<Div> {
        let label = label.into();
        self.action(&label, Style::Segment(selected), f)
            .child(label)
    }
    pub fn button(
        &self,
        label: impl Into<String>,
        primary: bool,
        f: impl Fn(&mut Model) + 'static,
    ) -> Stateful<Div> {
        self.control(label, primary, move |m, _, _| f(m))
    }
    pub fn control(
        &self,
        label: impl Into<String>,
        primary: bool,
        f: impl Fn(&mut Model, &mut Window, &mut gpui::App) + 'static,
    ) -> Stateful<Div> {
        let label = label.into();
        self.action(
            &label,
            if primary {
                Style::Primary
            } else {
                Style::Button
            },
            f,
        )
        .child(label)
    }
    pub fn tool(
        &self,
        symbol: Symbol,
        label: Text,
        show_label: bool,
        selected: bool,
        f: impl Fn(&mut Model) + 'static,
    ) -> Stateful<Div> {
        let color = if selected { self.p.tint } else { self.p.text };
        let p = self.p;
        self.action(label.get(), Style::Plain, move |m, _, _| f(m))
            .gap(px(6.))
            .text_color(color)
            .when(selected, |s| s.bg(self.p.tint.alpha(0.13)))
            .child(symbol.draw(color, 15.))
            .when(show_label, |s| s.child(label.get()))
            .when(!show_label, |s| {
                s.size(px(25.))
                    .min_h(px(25.))
                    .p_0()
                    .rounded_full()
                    .bg(if selected {
                        p.tint.alpha(0.13)
                    } else {
                        p.track
                    })
                    .tooltip(move |_, cx| cx.new(|_| Tip(label.get().into(), p)).into())
            })
    }
    pub fn tab(
        &self,
        symbol: Symbol,
        label: Text,
        selected: bool,
        f: impl Fn(&mut Model) + 'static,
    ) -> Stateful<Div> {
        let color = if selected { self.p.tint } else { self.p.text };
        self.action(label.get(), Style::Segment(selected), move |m, _, _| f(m))
            .text_color(color)
            .gap(px(6.))
            .min_h(px(29.))
            .rounded_full()
            .px(px(12.))
            .child(symbol.draw(color, 16.))
            .child(label.get())
    }
    fn action(
        &self,
        label: &str,
        style: Style,
        f: impl Fn(&mut Model, &mut Window, &mut gpui::App) + 'static,
    ) -> Stateful<Div> {
        let p = self.p;
        let model = self.model.clone();
        let id = self.counter.get();
        self.counter.set(id + 1);
        let edit = self.edit.clone();
        let focus = self.focus.clone();
        let action = Rc::new(move |w: &mut Window, cx: &mut gpui::App| {
            if edit.borrow_mut().take().is_some() {
                w.focus(&focus, cx);
            }
            let mut m = model.borrow_mut();
            let before = m.config.clone();
            f(&mut m, w, cx);
            if m.config != before {
                m.config.normalize();
                m.mark_config();
            }
            m.ctx.wake();
        });
        let click = action.clone();
        let base = div()
            .id(("control", id))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .px(px(12.))
            .min_h(px(27.))
            .cursor_pointer()
            .focusable()
            .tab_stop(true)
            .role(Role::Button)
            .aria_label(label.to_owned())
            .focus_visible(move |s| {
                s.shadow(vec![
                    gpui::BoxShadow::new(px(0.), px(0.), p.tint.alpha(0.62).into())
                        .spread_radius(px(3.)),
                ])
            })
            .active(|s| s.opacity(0.72))
            // Clicks on toolbar controls must never initiate a native window drag.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, w, cx| click(w, cx))
            .on_key_down(move |e, w, cx| {
                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    action(w, cx)
                }
            });
        match style {
            Style::Primary => base
                .bg(p.blue)
                .text_color(rgb(0xffffff))
                .hover(|s| s.bg(rgb(0x075fca))),
            Style::Button => base
                .bg(if p.dark { rgb(0x464648) } else { rgb(0xf0f0f2) })
                .text_color(p.text)
                .hover(move |s| s.bg(if p.dark { rgb(0x545457) } else { rgb(0xe5e5ea) })),
            Style::Plain => base.px(px(8.)).hover(move |s| s.bg(p.track)),
            Style::Segment(selected) => base
                .min_h(px(23.))
                .px(px(10.))
                .rounded(px(8.))
                .text_size(px(12.5))
                .aria_toggled(if selected {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .when(selected, |s| {
                    s.bg(p.raised)
                        .shadow(shadow(0.17, 3.))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!selected, |s| s.hover(move |s| s.bg(p.text.alpha(0.055)))),
            Style::Toggle(value) => base
                .role(Role::Switch)
                .aria_toggled(if value { Toggled::True } else { Toggled::False })
                .p(px(2.))
                .w(px(36.))
                .h(px(22.))
                .min_h(px(22.))
                .flex_none()
                .when(value, |s| s.justify_end().bg(p.blue))
                .when(!value, |s| {
                    s.justify_start()
                        .bg(if p.dark { rgb(0x66666b) } else { rgb(0xbcbcc1) })
                })
                .hover(|s| s.opacity(0.88))
                .child(
                    div()
                        .w(px(21.))
                        .h(px(18.))
                        .rounded_full()
                        .bg(rgb(0xffffff))
                        .shadow(shadow(0.24, 2.)),
                ),
        }
    }
    pub fn switch(&self, label: Text, value: bool, f: impl Fn(&mut Model) + 'static) -> Div {
        self.line(
            label,
            self.action(label.get(), Style::Toggle(value), move |m, _, _| f(m)),
        )
    }
    pub fn badge(&self, s: impl Into<String>, color: Rgba) -> Div {
        row()
            .gap(px(5.))
            .text_color(color)
            .font_weight(FontWeight::MEDIUM)
            .text_size(px(12.))
            .py(px(2.))
            .child(div().size(px(7.)).flex_none().rounded_full().bg(color))
            .child(s.into())
    }
}
