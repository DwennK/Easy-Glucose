use super::*;
use crate::display::{Active, MenuFormat, Primary};

impl Ui {
    pub(super) fn primary_display(&self, c: &Config) -> Div {
        let available = crate::platform::widget::camera_cutout().is_some();
        let active = c.primary_display.resolve(available);
        let mut modes = self.segments();
        for (mode, label) in [
            (Primary::Automatic, Text::Automatic),
            (Primary::MenuBar, Text::MenuBar),
            (Primary::Notch, Text::Notch),
            (Primary::Icon, Text::IconOnly),
        ] {
            modes = modes.child(
                self.segment(label.get(), c.primary_display == mode, move |a| {
                    a.config.primary_display = mode
                })
                .flex_grow(1.),
            );
        }
        let mut group = self.group(Text::PrimaryDisplay).child(modes);
        if c.primary_display == Primary::Automatic {
            group = group.child(self.hint(Text::AutoHint.get()));
        }
        if c.primary_display == Primary::Notch && !available {
            group = group.child(self.hint(Text::NotchFallback.get()));
        }
        // Fixed example so all formats remain comparable, even offline.
        let sample = |f: MenuFormat| f.format(c.unit, c.unit.format(104.), "↗", Some(7.), false);
        if active == Active::Icon {
            group = group.child(self.line(Text::Preview, Symbol::Tray.draw(self.p.text, 19.)));
        }
        if active == Active::Notch || c.primary_display == Primary::Notch {
            let opts = c.notch;
            let zone = if c.low > 104 {
                rgb(0xff8493)
            } else if c.high < 104 {
                rgb(0xffc060)
            } else {
                rgb(0x5bdfb5)
            };
            let color = if opts.color { zone } else { rgb(0xf5f5f7) };
            let wing = || row().w(px(60.)).justify_center().gap_1();
            let preview = row()
                .gap_0()
                .rounded_b(px(11.))
                .h(px(30.))
                .bg(rgb(0))
                .text_color(rgb(0xffffff))
                .font_weight(FontWeight::SEMIBOLD)
                .child(wing().text_color(color).child(sample(MenuFormat::Value)))
                .child(div().w(px(80.)))
                .child(
                    wing()
                        .text_color(zone)
                        .when(opts.delta, |s| s.child(c.unit.delta(7.)))
                        .when(opts.trend, |s| s.child("↗")),
                );
            group = group.child(
                row()
                    .justify_between()
                    .items_start()
                    .border_t_1()
                    .border_color(self.p.divider)
                    .child(
                        self.hint(format!("{} · {}", Text::Notch.get(), Text::Demo.get()))
                            .pt_2(),
                    )
                    .child(preview),
            );
            if available {
                group = group.child(self.hint(Text::NotchHint.get()));
            }
            macro_rules! option {
                ($key:ident, $label:ident) => {
                    group = group.child(self.switch(Text::$label, opts.$key, |a| {
                        a.config.notch.$key = !a.config.notch.$key
                    }));
                };
            }
            option!(trend, TrendArrow);
            option!(delta, WidgetDelta);
            option!(color, ColorValue);
            option!(hover, ExpandHover);
            option!(alerts, ExpandAlert);
        }
        if active == Active::MenuBar || c.primary_display == Primary::Automatic {
            let mut formats = self.segments();
            for format in [
                MenuFormat::Value,
                MenuFormat::Trend,
                MenuFormat::Unit,
                MenuFormat::Delta,
            ] {
                formats = formats.child(
                    self.segment(sample(format), c.menu_format == format, move |a| {
                        a.config.menu_format = format;
                    })
                    .flex_grow(1.),
                );
            }
            group = group
                .child(
                    self.line(
                        Text::MenuBar,
                        row()
                            .child(self.hint(Text::Demo.get()))
                            .child(Symbol::Tray.draw(self.p.text, 18.))
                            .child(sample(c.menu_format)),
                    ),
                )
                .child(formats);
        }
        group
    }
}
