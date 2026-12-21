use super::*;
use crate::storage::Theme;
#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub dark: bool,
    pub bg: Rgba,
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
            bg: color(0xf2f5f9, 0x10151e),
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
        .text_size(px(16.))
        .child(s.into())
}
impl Ui {
    pub fn hint(&self, s: impl Into<String>) -> Div {
        div()
            .text_size(px(12.))
            .text_color(self.p.muted)
            .child(s.into())
    }
    pub fn card(&self) -> Div {
        col()
            .flex_none()
            .p_4()
            .rounded_xl()
            .border_1()
            .border_color(self.p.line)
            .bg(self.p.panel)
    }
    pub fn group(&self, title: Text) -> Div {
        self.card().child(heading(title.get()))
    }
    pub fn line(&self, label: Text, control: impl IntoElement) -> Div {
        row()
            .min_h(px(36.))
            .flex_wrap()
            .justify_between()
            .child(label.get())
            .child(control)
    }
    pub fn button(
        &self,
        label: impl Into<String>,
        selected: bool,
        f: impl Fn(&mut Model) + 'static,
    ) -> Stateful<Div> {
        self.control(label, selected, move |m, _, _| f(m))
    }
    pub fn control(
        &self,
        label: impl Into<String>,
        selected: bool,
        f: impl Fn(&mut Model, &mut Window, &mut gpui::App) + 'static,
    ) -> Stateful<Div> {
        let label = label.into();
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
        div()
            .id(("control", id))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .bg(if selected { p.accent } else { p.soft })
            .text_color(if selected { p.panel } else { p.ink })
            .font_weight(FontWeight::MEDIUM)
            .text_size(px(13.))
            .border_1()
            .border_color(gpui::transparent_black())
            .px_3()
            .py_1()
            .min_h(px(29.))
            .cursor_pointer()
            .focusable()
            .tab_stop(true)
            .role(Role::Button)
            .aria_label(label.clone())
            .focus_visible(move |s| s.border_color(p.ink))
            .hover(move |s| {
                s.bg(if selected {
                    p.accent.alpha(0.9)
                } else {
                    p.line
                })
            })
            .active(|s| s.opacity(0.75))
            .on_click(move |_, w, cx| click(w, cx))
            .on_key_down(move |e, w, cx| {
                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    action(w, cx)
                }
            })
            .child(label)
    }
    pub fn switch(&self, label: Text, value: bool, f: impl Fn(&mut Model) + 'static) -> Div {
        let toggle = self
            .button("", value, f)
            .aria_label(label.get())
            .role(Role::Switch)
            .aria_toggled(if value { Toggled::True } else { Toggled::False })
            .w(px(42.))
            .min_h(px(24.))
            .rounded_full()
            .p(px(3.))
            .when(value, |s| s.justify_end())
            .when(!value, |s| s.justify_start().bg(self.p.muted))
            .child(div().size(px(16.)).rounded_full().bg(rgb(0xffffff)));
        self.line(label, toggle)
    }
    pub fn badge(&self, s: impl Into<String>, color: Rgba) -> Div {
        div()
            .rounded_full()
            .bg(color.alpha(0.12))
            .text_color(color)
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(11.))
            .px_2()
            .py_1()
            .child(s.into())
    }
}
