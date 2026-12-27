use super::*;
use crate::{
    alerts::{Intensity, Kind},
    core::Unit,
    dexcom::Region,
    services::Command,
    sources::{Provider, nightscout::Auth},
    storage::{Theme, WidgetSize},
};
use input::TextInput;
pub(super) type Editor = Rc<RefCell<Option<(usize, Entity<TextInput>)>>>;
fn parse_number(s: &str) -> Option<f64> {
    s.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.)
}

#[derive(Clone)]
pub(super) struct Fields {
    pub login: Entity<TextInput>,
    pub password: Entity<TextInput>,
    archive: Entity<TextInput>,
    repeat: Entity<TextInput>,
}
impl Fields {
    pub fn new(cx: &mut gpui::App) -> Self {
        Self {
            login: cx.new(|cx| TextInput::new(cx, false)),
            password: cx.new(|cx| TextInput::new(cx, true)),
            archive: cx.new(|cx| TextInput::new(cx, true)),
            repeat: cx.new(|cx| TextInput::new(cx, true)),
        }
    }
    pub(super) fn clear_archive(&self, w: &mut Window, cx: &mut gpui::App) {
        for field in [&self.archive, &self.repeat] {
            if !field.read(cx).value().is_empty() {
                field.update(cx, |f, cx| f.reset(w, cx));
            }
        }
    }
    fn clear(&self, w: &mut Window, cx: &mut gpui::App) {
        for field in [&self.login, &self.password, &self.archive, &self.repeat] {
            field.update(cx, |f, cx| f.reset(w, cx));
        }
    }
    pub fn submit(&self, a: &mut Model, w: &mut Window, cx: &mut gpui::App) {
        if matches!(
            a.snapshot.state,
            State::Connecting | State::Syncing | State::SelectingPatient
        ) {
            return;
        }
        let login = self.login.read(cx).value().trim();
        let secret = self.password.read(cx).value();
        let night = a.config.provider == Provider::Nightscout;
        let required = if login.is_empty() {
            Some(&self.login)
        } else if secret.is_empty() && (!night || a.nightscout_auth == Auth::ApiSecret) {
            Some(&self.password)
        } else {
            None
        };
        if let Some(field) = required {
            w.focus(&field.read(cx).focus_handle(cx), cx);
            return;
        }
        if night {
            a.source_url = login.into()
        } else {
            a.username = login.into()
        }
        use zeroize::Zeroize;
        a.password.zeroize();
        a.password = secret.into();
        a.connect();
        if a.invalid_site_address {
            a.password.zeroize();
        } else {
            self.password.update(cx, |f, cx| f.reset(w, cx));
        }
    }
}
impl Ui {
    pub(super) fn settings(
        &self,
        m: &Model,
        fields: &Fields,
        w: &mut Window,
        cx: &mut Context<Root>,
    ) -> Div {
        let compact = w.viewport_size().width < px(660.);
        if m.page == Page::Onboarding {
            return col()
                .gap_3()
                .child(
                    self.card()
                        .child(heading(Text::Welcome.get()).text_size(px(23.)))
                        .child(self.hint(Text::WelcomeHint.get()))
                        .child(self.language(m)),
                )
                .child(self.sources(m, fields, compact, cx))
                .child(
                    row()
                        .child(self.button(Text::TryDemo.get(), true, Model::demo))
                        .child(self.button(Text::Later.get(), false, |a| {
                            a.config.onboarding_done = true;
                            a.page = Page::Dashboard
                        })),
                )
                .child(self.hint(Text::SecondaryUse.get()));
        }
        match m.settings_tab {
            0 => self.display(m),
            1 => self.sources(m, fields, compact, cx),
            3 => self.alerts(m, compact),
            _ => self.advanced(m, fields, cx),
        }
    }
    fn sources(&self, m: &Model, fields: &Fields, compact: bool, cx: &mut Context<Root>) -> Div {
        let s = &m.snapshot;
        let provider = m.config.provider;
        let mut providers = self.segments();
        for source in Provider::ALL {
            let fields = fields.clone();
            providers = providers.child(
                self.segment_control(source.label(), provider == source, move |a, w, cx| {
                    if a.config.provider != source {
                        fields.clear(w, cx);
                        a.select_source(source);
                    }
                })
                .when(compact, |s| s.w_full())
                .flex_grow(1.),
            );
        }
        let mut form = self
            .group(Text::Sources)
            .child(providers)
            .child(self.hint(format!("{} · {}", s.provider.label(), s.state.label())));
        if let Some(name) = &s.patient_name {
            form = form.child(format!("{} · {name}", Text::Following.get()))
        }
        if let Some(error) = &s.error {
            form = form.child(
                div()
                    .text_color(self.p.red)
                    .child(crate::i18n::notice(error).to_owned()),
            )
        }
        if let Some(next) = s.next_sync {
            form = form.child(self.hint(format!(
                "{} · {}",
                Text::NextSync.get(),
                next.with_timezone(&chrono::Local).format("%H:%M")
            )))
        }
        if s.state == State::SelectingPatient {
            form = form.child(heading(Text::Who.get()));
            for (i, p) in s.patients.iter().enumerate() {
                let id = p.id.clone();
                let name = if p.name.is_empty() {
                    format!("{} {}", Text::Person.get(), i + 1)
                } else {
                    p.name.clone()
                };
                form = form.child(self.button(name, false, move |a| a.select_patient(id.clone())));
            }
            return form.child(self.button(Text::CancelConnection.get(), false, Model::restore));
        }
        let connected = matches!(s.state, State::Connected | State::Empty)
            || (s.state == State::Syncing && s.last_sync.is_some());
        if connected {
            form = form.child(self.button(Text::ChangeAccount.get(), m.account_open, |a| {
                a.account_open = !a.account_open
            }))
        }
        if !connected || m.account_open {
            let (hint, user, secret) = match provider {
                Provider::Dexcom => (Text::DexcomHelp, Text::DexcomLogin, Text::Password),
                Provider::LibreLinkUp => (Text::LibreHelp, Text::LibreEmail, Text::Password),
                Provider::Nightscout => (
                    Text::NightscoutHelp,
                    Text::SiteAddress,
                    if m.nightscout_auth == Auth::Token {
                        Text::OptionalToken
                    } else {
                        Text::SiteSecret
                    },
                ),
            };
            form = form.child(self.hint(hint.get()));
            if provider == Provider::Dexcom {
                let mut options = self.segments();
                for region in [Region::International, Region::Us, Region::Japan] {
                    options = options.child(self.segment(
                        region.label(),
                        m.config.region == region,
                        move |a| a.config.region = region,
                    ))
                }
                form = form.child(self.line(Text::Region, options))
            }
            if provider == Provider::Nightscout {
                let mut options = self.segments();
                for (auth, t) in [
                    (Auth::Token, Text::ReadToken),
                    (Auth::ApiSecret, Text::ApiSecret),
                ] {
                    let inputs = fields.clone();
                    options = options.child(self.segment_control(
                        t.get(),
                        m.nightscout_auth == auth,
                        move |a, w, cx| {
                            if a.nightscout_auth != auth {
                                inputs.password.update(cx, |f, cx| f.reset(w, cx));
                                a.nightscout_auth = auth;
                            }
                        },
                    ))
                }
                form = form.child(self.line(Text::Access, options));
                if m.invalid_site_address {
                    form = form.child(div().text_color(self.p.red).child(Text::InvalidUrl.get()))
                }
            }
            for (label, field) in [(user, &fields.login), (secret, &fields.password)] {
                field.update(cx, |f, _| f.label(label.get()));
                form = form.child(
                    col()
                        .gap_1()
                        .child(self.hint(label.get()))
                        .child(field.clone()),
                );
            }
            let inputs = fields.clone();
            let mut buttons = row().flex_wrap().justify_end();
            if !matches!(s.state, State::Connecting | State::Syncing) {
                buttons = buttons.child(
                    self.control(
                        if m.invalid_site_address {
                            Text::Retry
                        } else {
                            Text::Connect
                        }
                        .get(),
                        true,
                        move |a, w, cx| inputs.submit(a, w, cx),
                    ),
                );
            }
            if !m.invalid_site_address
                && matches!(
                    s.state,
                    State::Offline | State::ActionRequired | State::InvalidCredentials
                )
                && m.last_refresh.elapsed().as_secs() >= 30
            {
                buttons = buttons.child(self.button(Text::Retry.get(), false, |a| {
                    a.last_refresh = Instant::now();
                    a.send(Command::Retry)
                }));
            }
            form = form
                .child(self.hint(Text::KeyringHelp.get()))
                .child(buttons);
        }
        if !matches!(s.state, State::Disconnected | State::Simulation) {
            let inputs = fields.clone();
            form = form.child(
                self.control(Text::Disconnect.get(), false, move |a, w, cx| {
                    inputs.clear(w, cx);
                    a.disconnect()
                }),
            )
        }
        form
    }
    fn language(&self, m: &Model) -> Div {
        let current = crate::i18n::LANGUAGES
            .iter()
            .find(|(code, _)| Some(*code) == m.config.language.as_deref())
            .map_or(Text::SystemLanguage.get(), |(_, name)| *name);
        let header = self.line(
            Text::Language,
            self.button(format!("{current}  ⌄"), m.languages_open, |a| {
                a.languages_open = !a.languages_open
            }),
        );
        if !m.languages_open {
            return header;
        }
        let mut options = self.segments().child(self.segment(
            Text::SystemLanguage.get(),
            m.config.language.is_none(),
            |a| {
                a.config.language = None;
                a.languages_open = false;
                a.apply_language()
            },
        ));
        for &(code, name) in crate::i18n::LANGUAGES {
            options = options.child(
                self.segment(name, m.config.language.as_deref() == Some(code), move |a| {
                    a.config.language = Some(code.into());
                    a.languages_open = false;
                    a.apply_language()
                })
                .px_2(),
            );
        }
        col().child(header).child(options)
    }
    fn display(&self, m: &Model) -> Div {
        let c = &m.config;
        let mut themes = self.segments();
        for (v, t) in [
            (Theme::Light, Text::Light),
            (Theme::Dark, Text::Dark),
            (Theme::System, Text::Automatic),
        ] {
            themes = themes.child(self.segment(t.get(), v == c.theme, move |a| a.config.theme = v))
        }
        let mut units = self.segments();
        for u in [Unit::Mmol, Unit::Mgdl] {
            units = units.child(self.segment(u.label(), c.unit == u, move |a| a.config.unit = u))
        }
        let appearance = self
            .group(Text::AppearanceUnits)
            .child(self.line(Text::Appearance, themes))
            .child(self.switch(Text::BatterySaver, c.battery_saver, |a| {
                a.config.battery_saver = !a.config.battery_saver
            }))
            .child(self.line(Text::Units, units))
            .child(self.language(m));
        #[cfg(target_os = "macos")]
        let extras = self
            .group(Text::Extras)
            .child(self.switch(Text::ShowDashboard, !c.start_minimized, |a| {
                a.config.start_minimized = !a.config.start_minimized
            }))
            .child(self.switch(Text::ShowWidget, c.widget_open, |a| {
                a.config.widget_open = !a.config.widget_open
            }));
        #[cfg(all(target_os = "macos", feature = "widgetkit"))]
        let extras = extras.when(crate::platform::widgetkit::available(), |s| {
            s.child(self.switch(Text::ShareWidgetKit, c.share_widgetkit, |a| {
                a.config.share_widgetkit = !a.config.share_widgetkit;
            }))
        });
        let widget = self.group(Text::Widget);
        #[cfg(windows)]
        let widget = widget.child(self.switch(Text::ShowWidget, c.widget_open, |a| {
            a.config.widget_open = !a.config.widget_open
        }));
        let mut widget = widget.child(self.hint(Text::WidgetHint.get()));
        #[cfg(windows)]
        {
            widget = widget.child(self.switch(Text::ClockWidget, c.clock_widget, |a| {
                a.config.clock_widget = !a.config.clock_widget
            }));
        }
        if let Some(desktop) = crate::platform::widget::desktop()
            && desktop.screens.len() > 1
        {
            let mut screens = self.segments();
            let id = &widget::layout::selected(c, &desktop).id;
            for screen in &desktop.screens {
                let screen = screen.clone();
                screens = screens.child(self.segment(
                    screen.name.clone(),
                    *id == screen.id,
                    move |a| widget::layout::select(&mut a.config, &screen),
                ))
            }
            widget = widget.child(self.line(Text::Screen, screens))
        }
        let mut sizes = self.segments();
        for v in [
            WidgetSize::Compact,
            WidgetSize::Normal,
            WidgetSize::Extended,
        ] {
            sizes = sizes.child(self.segment(v.label(), c.widget_size == v, move |a| {
                let c = &mut a.config;
                c.widget_size = v;
                if let Some(d) = crate::platform::widget::desktop()
                    && let Some(p) = c
                        .widget
                        .placements
                        .get_mut(&widget::layout::selected(c, &d).id)
                {
                    p.size = v
                }
            }))
        }
        let options = &c.widget;
        widget = widget
            .child(self.line(Text::Size, sizes))
            .child(self.switch(Text::Minimal, options.minimal, |a| {
                a.config.widget.minimal = !a.config.widget.minimal
            }))
            .child(self.step(
                Text::BackgroundOpacity,
                options.opacity.into(),
                1.,
                "%",
                |a, n| a.config.widget.opacity = n.round().clamp(0., 100.) as u8,
            ))
            .child(self.switch(Text::Blur, options.blur, |a| {
                let w = &mut a.config.widget;
                w.blur = !w.blur;
                if w.blur && w.opacity == 100 {
                    w.opacity = 55
                }
            }))
            .child(self.switch(Text::ExpandHover, options.hover, |a| {
                a.config.widget.hover = !a.config.widget.hover
            }))
            .child(self.switch(Text::ClickThrough, options.passthrough, |a| {
                a.config.widget.passthrough = !a.config.widget.passthrough
            }))
            .child(self.switch(Text::SnapEdges, options.snap, |a| {
                a.config.widget.snap = !a.config.widget.snap
            }))
            .child(self.switch(Text::OnTop, c.always_on_top, |a| {
                a.config.always_on_top = !a.config.always_on_top
            }));
        if c.widget_open {
            widget =
                widget.child(self.button(Text::ResetWidget.get(), false, |a| a.reset_widget = true))
        }
        let out = col().gap_3();
        #[cfg(target_os = "macos")]
        let out = out.child(self.primary_display(c)).child(extras);
        let mut out = out.child(appearance).child(widget);
        if !options.minimal {
            let f = options.fields;
            let mut group = self.group(Text::WidgetFields);
            macro_rules! field {
                ($name:ident,$label:ident) => {
                    group = group.child(self.switch(Text::$label, f.$name, |a| {
                        let f = &mut a.config.widget.fields;
                        f.$name = !f.$name
                    }));
                };
            }
            field!(header, WidgetHeader);
            field!(trend, TrendArrow);
            field!(unit, Units);
            field!(time, ReadingTime);
            field!(age, ReadingAge);
            field!(delta, WidgetDelta);
            field!(graph, WidgetChart);
            out = out.child(group)
        }
        out
    }
    fn step(
        &self,
        label: Text,
        value: f64,
        increment: f64,
        suffix: &str,
        set: impl Fn(&mut Model, f64) + Copy + 'static,
    ) -> Div {
        let id = label as usize;
        let decimals = usize::from(increment < 1.);
        let number = crate::i18n::decimal(format!("{value:.decimals$}"));
        let display = format!("{number} {suffix}");
        let active = self
            .edit
            .borrow()
            .as_ref()
            .filter(|(k, _)| *k == id)
            .map(|(_, input)| input.clone());
        let content = if let Some(input) = active {
            let editor = self.edit.clone();
            let model = self.model.clone();
            let field = input.clone();
            let focus = self.focus.clone();
            row()
                .child(
                    div()
                        .w(px(94.))
                        .child(input.clone())
                        .on_key_down(move |e, w, cx| {
                            if e.keystroke.key == "enter" {
                                cx.stop_propagation();
                                if let Some(n) = parse_number(field.read(cx).value()) {
                                    let mut a = model.borrow_mut();
                                    set(&mut a, n);
                                    a.config.normalize();
                                    a.mark_config();
                                    editor.borrow_mut().take();
                                    w.focus(&focus, cx);
                                }
                            }
                        }),
                )
                .child(
                    self.control("✓", true, move |a, _, cx| {
                        if let Some(n) = parse_number(input.read(cx).value()) {
                            set(a, n)
                        }
                    })
                    .aria_label(label.get()),
                )
                .child(
                    self.button("×", false, |_| {})
                        .aria_label(Text::Cancel.get()),
                )
        } else {
            let editor = self.edit.clone();
            self.segments()
                .child(
                    self.segment("−", false, move |a| set(a, value - increment))
                        .aria_label(format!("{} −", label.get())),
                )
                .child(
                    self.segment_control(display.clone(), true, move |_, w, cx| {
                        let input = cx.new(|cx| {
                            let mut f = TextInput::new(cx, false);
                            f.edit(label.get(), number.clone());
                            f
                        });
                        w.focus(&input.read(cx).focus_handle(cx), cx);
                        *editor.borrow_mut() = Some((id, input));
                    })
                    .aria_label(format!("{display} · {}", Text::EnterValue.get()))
                    .min_w(px(78.)),
                )
                .child(
                    self.segment("+", false, move |a| set(a, value + increment))
                        .aria_label(format!("{} +", label.get())),
                )
        };
        self.line(label, content)
    }
    fn bound(
        &self,
        c: &Config,
        label: Text,
        field: fn(&mut Config) -> &mut u16,
        min: u16,
        max: u16,
    ) -> Div {
        let unit = c.unit;
        let value = *field(&mut c.clone());
        self.step(
            label,
            unit.guide_value(value),
            unit.guide_step(),
            unit.label(),
            move |c, n| {
                let rounded = unit.round_guide(n);
                if rounded != unit.guide_value(value) {
                    *field(&mut c.config) = unit.guide_mgdl(rounded).clamp(min, max);
                }
            },
        )
    }
    fn transfers(&self, m: &Model, fields: &Fields, cx: &mut Context<Root>) -> Div {
        let mut out = col().gap_1();
        if m.history_busy {
            return out.child(self.hint("…"));
        }
        for (label, field) in [
            (Text::BackupHint, &fields.archive),
            (Text::RepeatPassword, &fields.repeat),
        ] {
            field.update(cx, |f, _| f.label(label.get()));
            out = out.child(self.hint(label.get())).child(field.clone());
        }
        let mut buttons = row().flex_wrap();
        for (restore, label) in [(false, Text::Backup), (true, Text::RestoreBackup)] {
            if !restore && m.snapshot.readings.is_empty() {
                continue;
            }
            let fields = fields.clone();
            buttons = buttons.child(self.control(label.get(), false, move |a, w, cx| {
                if a.history_busy {
                    return;
                }
                let password = zeroize::Zeroizing::new(fields.archive.read(cx).value().to_owned());
                if password.chars().count() < 12 {
                    a.report(Text::BackupHint);
                    w.focus(&fields.archive.read(cx).focus_handle(cx), cx);
                    return;
                }
                if !restore && fields.repeat.read(cx).value() != password.as_str() {
                    a.report(Text::RepeatPassword);
                    w.focus(&fields.repeat.read(cx).focus_handle(cx), cx);
                    return;
                }
                let dialog = rfd::FileDialog::new().add_filter("Easy Glucose", &["egbackup"]);
                let path = if restore {
                    dialog.pick_file()
                } else {
                    dialog
                        .set_file_name(format!(
                            "Easy-Glucose-{}.egbackup",
                            chrono::Local::now().format("%Y%m%d-%H%M%S")
                        ))
                        .save_file()
                };
                if let Some(path) = path {
                    fields.clear_archive(w, cx);
                    a.history_busy = true;
                    a.send(Command::Save(a.config.clone()));
                    a.send(Command::History(crate::storage::backup::Transfer {
                        generation: a.generation,
                        restore,
                        path,
                        password,
                    }));
                }
            }));
        }
        out.child(buttons)
    }
    fn advanced(&self, m: &Model, fields: &Fields, cx: &mut Context<Root>) -> Div {
        let c = &m.config;
        let u = c.unit;
        let start =
            self.group(Text::Startup)
                .child(self.switch(Text::LoginStart, c.autostart, |a| {
                    a.config.autostart = !a.config.autostart
                }));
        #[cfg(windows)]
        let start = start
            .child(self.switch(Text::StartHidden, c.start_minimized, |a| {
                a.config.start_minimized = !a.config.start_minimized
            }))
            .child(self.hint(Text::TrayHint.get()));
        let start = start
            .child(self.switch(Text::KeepRunning, c.close_to_tray, |a| {
                a.config.close_to_tray = !a.config.close_to_tray
            }))
            .child(self.hint(Text::BackgroundHint.get()))
            .child(self.switch(Text::HideMinimized, c.minimize_to_tray, |a| {
                a.config.minimize_to_tray = !a.config.minimize_to_tray
            }));
        let guides = self
            .group(Text::ChartGuides)
            .child(self.hint(Text::GuidesHint.get()))
            .child(
                self.bound(
                    c,
                    Text::LowGuide,
                    |c| &mut c.low,
                    40,
                    u.guide_mgdl(u.guide_value(c.high) - u.guide_step())
                        .clamp(c.low, 200),
                ),
            )
            .child(
                self.bound(
                    c,
                    Text::HighGuide,
                    |c| &mut c.high,
                    u.guide_mgdl(u.guide_value(c.low) + u.guide_step())
                        .min(c.high),
                    400,
                ),
            );
        let demo = m.snapshot.state == State::Simulation;
        let mut options = self.segments();
        let choose = |a: &mut Model, days: u16| {
            let old = a.config.history_days;
            if days != 0 && (old == 0 || old > days) {
                a.pending_retention = Some(days);
            } else {
                a.pending_retention = None;
                a.config.history_days = days;
            }
        };
        for days in [7, 14, 30, 90, 183, 365, 731, 0] {
            let label = if days == 0 {
                Text::Unlimited.get().to_owned()
            } else {
                format!("{days} {}", Text::Days.get().to_lowercase())
            };
            options = options
                .child(self.segment(label, c.history_days == days, move |a| choose(a, days)));
        }
        let mut history = self
            .group(Text::LocalHistory)
            .child(if c.history_days == 0 {
                self.line(Text::Retention, self.hint(Text::Unlimited.get()))
            } else {
                self.step(
                    Text::Retention,
                    m.pending_retention.unwrap_or(c.history_days).into(),
                    1.,
                    Text::Days.get(),
                    move |a, n| choose(a, n.round().clamp(1., u16::MAX.into()) as u16),
                )
            })
            .child(options)
            .child(self.hint(format!(
                "{} · {}. {}",
                Text::Count.get(),
                m.snapshot.readings.len(),
                if demo {Text::DemoReadings} else {Text::Encrypted}.get()
            )));
        if let Some(days) = m.pending_retention {
            history = history.child(
                row()
                    .flex_wrap()
                    .child(self.button(Text::Cancel.get(), false, |a| a.pending_retention = None))
                    .child(
                        self.button(
                            format!(
                                "{} > {days} {}",
                                Text::DeleteReadings.get(),
                                Text::Days.get().to_lowercase()
                            ),
                            false,
                            move |a| {
                                a.config.history_days = days;
                                a.pending_retention = None;
                            },
                        )
                        .text_color(self.p.red),
                    ),
            );
        }
        if !demo && m.snapshot.habit_scope.is_some() && !m.snapshot.state.needs_account() {
            history = history.child(self.transfers(m, fields, cx));
        }
        if m.confirm_clear {
            history = history
                .child(if demo {
                    Text::DeleteDemoQuestion.get().to_owned()
                } else {
                    Text::DeleteQuestion
                        .get()
                        .replace("{source}", c.provider.label())
                })
                .child(
                    row()
                        .child(self.button(Text::Cancel.get(), false, |a| a.confirm_clear = false))
                        .child(
                            self.button(Text::DeleteReadings.get(), false, |a| {
                                if let Some(scope) = &a.snapshot.habit_scope {
                                    a.config.followed_habits.remove(scope);
                                }
                                a.send(Command::Clear);
                                a.confirm_clear = false
                            })
                            .text_color(self.p.red),
                        ),
                )
                .when(!demo, |s| s.child(self.hint(Text::ReloadHint.get())));
        } else {
            history = history.child(
                self.button(Text::DeleteHistory.get(), false, |a| a.confirm_clear = true)
                    .text_color(self.p.red),
            )
        }
        let mut out = col()
            .gap_3()
            .child(start)
            .child(guides)
            .child(history)
            .child(
                self.group(Text::Demo)
                    .child(self.hint(Text::DemoHint.get()))
                    .child(self.button(
                        if demo { Text::ExitDemo } else { Text::TryDemo }.get(),
                        false,
                        move |a| if demo { a.restore() } else { a.demo() },
                    )),
            );
        if m.updates.managed() {
            out = out.child(self.updates(m))
        }
        let key = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl+"
        };
        out.child(
            self.group(Text::About)
                .child(format!(
                    "Easy Glucose  {} · GPUI · MIT",
                    env!("CARGO_PKG_VERSION")
                ))
                .child(self.hint(format!(
                    "{} {}",
                    Text::SecondaryUse.get(),
                    Text::Protocols.get()
                )))
                .child(self.hint(Text::Schedule.get()))
                .child(self.hint(format!(
                    "{} · {key}, {} · {key}R {} · {key}W {}",
                    Text::Shortcuts.get(),
                    Text::Settings.get(),
                    Text::Refresh.get(),
                    Text::Widget.get()
                ))),
        )
    }
    fn alerts(&self, m: &Model, compact: bool) -> Div {
        let k = m.alert_kind;
        let i = k as usize;
        let c = &m.config;
        let s = &c.alerts;
        let rule = &s.rules[i];
        let mut kinds = self.segments();
        let mut tones = self.segments();
        for t in Kind::ALL {
            kinds = kinds.child(
                self.segment(t.title().get(), k == t, move |a| a.alert_kind = t)
                    .when(compact, |s| s.w(relative(0.326)).px(px(4.)))
                    .flex_grow(1.),
            );
            tones = tones.child(
                self.segment(
                    t.sound_label(),
                    rule.tone == t && !rule.use_import,
                    move |a| {
                        let r = &mut a.config.alerts.rules[i];
                        r.tone = t;
                        r.use_import = false
                    },
                )
                .w(relative(0.326))
                .min_w(px(125.))
                .flex_grow(1.),
            );
        }
        if let Some(file) = &rule.imported {
            tones = tones.child(
                self.segment(file.label(), rule.use_import, move |a| {
                    a.config.alerts.rules[i].use_import = true
                })
                .flex_grow(1.),
            )
        }
        let mut options = self.group(Text::Alerts).child(kinds).child(self.switch(
            Text::EnableAlert,
            rule.enabled,
            move |a| {
                let r = &mut a.config.alerts.rules[i];
                r.enabled = !r.enabled
            },
        ));
        let t = Text::AlertThreshold;
        options = match k {
            Kind::UrgentLow => {
                options.child(self.bound(c, t, |c| &mut c.alerts.urgent, 40, 100.min(s.low - 1)))
            }
            Kind::Low => options.child(self.bound(
                c,
                t,
                |c| &mut c.alerts.low,
                s.urgent + 1,
                200.min(s.high - 1),
            )),
            Kind::High => options.child(self.bound(c, t, |c| &mut c.alerts.high, s.low + 1, 400)),
            Kind::SignalLoss => options.child(self.step(
                Text::Delay,
                s.minutes.into(),
                1.,
                Text::Minute.get(),
                |a, n| a.config.alerts.minutes = n.round().clamp(5., 120.) as u16,
            )),
            _ => options,
        };
        let mut levels = self.segments();
        for level in [Intensity::Soft, Intensity::Medium, Intensity::Intense] {
            levels = levels.child(self.segment(
                level.title().get(),
                rule.intensity == level,
                move |a| a.config.alerts.rules[i].intensity = level,
            ))
        }
        col()
            .gap_3()
            .child(options)
            .child(
                self.group(Text::Sound)
                    .child(tones)
                    .child(self.line(Text::Intensity, levels))
                    .child(
                        row()
                            .flex_wrap()
                            .child(self.button(Text::Listen.get(), true, move |a| {
                                a.send(Command::Preview(a.config.alerts.rules[i].clone()))
                            }))
                            .child(self.button(Text::ImportWav.get(), false, move |a| {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("WAV", &["wav"])
                                    .pick_file()
                                {
                                    match crate::alert_audio::import(&path, &a.data_dir) {
                                        Ok(file) => {
                                            let r = &mut a.config.alerts.rules[i];
                                            r.imported = Some(file);
                                            r.use_import = true
                                        }
                                        Err(e) => a.report(e),
                                    }
                                }
                            })),
                    ),
            )
            .child(self.hint(Text::SecondaryUse.get()))
    }
}

#[cfg(test)]
mod tests {
    use super::parse_number;
    #[test]
    fn numeric_fields_accept_both_separators_but_not_invalid_values() {
        assert_eq!(parse_number(" 3,2 "), Some(3.2));
        assert_eq!(parse_number("3.2"), Some(3.2));
        for invalid in ["", "-1", "NaN", "inf", "3,2.1", "3 mmol/L"] {
            assert_eq!(parse_number(invalid), None);
        }
    }
}
