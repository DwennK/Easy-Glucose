use super::*;
use pdf_writer::{
    Content, Finish, Name, Pdf, Rect, Ref, Str,
    types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap},
};
use std::collections::BTreeMap;

const FONT: &[u8] = epaint_default_fonts::UBUNTU_LIGHT;
const INK: [f32; 3] = [0.09, 0.16, 0.24];
const BLUE: [f32; 3] = [0.0, 0.34, 0.72];
const PALE: [f32; 3] = [0.94, 0.96, 0.98];
struct Page {
    face: ttf_parser::Face<'static>,
    chars: BTreeMap<u16, char>,
    content: Content,
}
impl Page {
    fn block(&mut self, x: f32, y: f32, w: f32, h: f32, [r, g, b]: [f32; 3]) {
        self.content
            .set_fill_rgb(r, g, b)
            .rect(x, 842. - y - h, w, h)
            .fill_nonzero();
    }
    fn text(&mut self, x: f32, y: f32, size: f32, max: f32, text: &str) {
        let mut width = 0.;
        let mut bytes = Vec::new();
        for c in text.chars() {
            let id = self.face.glyph_index(c).unwrap_or_default();
            self.chars.insert(id.0, c);
            width += f32::from(self.face.glyph_hor_advance(id).unwrap_or_default());
            bytes.extend(id.0.to_be_bytes());
        }
        let size = size.min(max * f32::from(self.face.units_per_em()) / width);
        let [r, g, b] = if size >= 14. { BLUE } else { INK };
        self.content
            .set_fill_rgb(r, g, b)
            .begin_text()
            .set_font(Name(b"F"), size)
            .next_line(x, 842. - y)
            .show(Str(&bytes))
            .end_text();
    }

    fn header(&mut self, r: &Report, unit: Unit, demo: bool, page: i32) {
        self.block(0., 0., 595., 5., BLUE);
        self.text(
            38.,
            43.,
            21.,
            330.,
            &format!("Easy Glucose   /   {}", Text::Statistics.get()),
        );
        self.text(
            385.,
            42.,
            11.,
            170.,
            if demo {
                Text::DemoReadings.get()
            } else {
                unit.label()
            },
        );
        self.text(38., 67., 11., 235., &r.windows[0].label());
        self.text(
            285.,
            67.,
            11.,
            270.,
            &format!(
                "{}   {} – {} {}",
                Text::Within.get(),
                unit.format(r.low.into()),
                unit.format(r.high.into()),
                unit.label()
            ),
        );
        self.block(38., 770., 519., 1., PALE);
        self.text(38., 790., 9., 519., Text::StatsMethod.get());
        self.text(38., 809., 9., 455., Text::SecondaryUse.get());
        self.text(
            504.,
            809.,
            10.,
            56.,
            &format!("{page} / {}", 1 + r.days.len().div_ceil(30)),
        );
    }
    fn table(&mut self, y: f32, title: &str, unit: Unit) {
        self.block(38., y - 14., 519., 20., PALE);
        self.cells(
            y,
            [
                title,
                unit.label(),
                "CV",
                Text::Low.get(),
                Text::Within.get(),
                Text::High.get(),
                Text::Coverage.get(),
            ],
        );
    }
    fn cells(&mut self, y: f32, values: [&str; 7]) {
        for (x, value) in [44., 156., 221., 281., 346., 421., 481.]
            .into_iter()
            .zip(values)
        {
            self.text(
                x,
                y,
                10.,
                if x == 44. {
                    106.
                } else if x == 481. || x == 346. {
                    70.
                } else {
                    55.
                },
                value,
            );
        }
    }
    fn row(&mut self, y: f32, title: &str, s: &Summary, unit: Unit) {
        self.cells(
            y,
            [
                title,
                &glucose(s.mean(), unit),
                &percent(s.cv()),
                &percent(s.share(0)),
                &percent(s.share(1)),
                &percent(s.share(2)),
                &percent(s.coverage()),
            ],
        );
    }

    // Identity-H embeds the bundled Unicode font, with selectable text.
    fn embed(&self, pdf: &mut Pdf) {
        let info = SystemInfo {
            registry: Str(b"Adobe"),
            ordering: Str(b"Identity"),
            supplement: 0,
        };
        let name = Name(b"Ubuntu-Light");
        let scale = 1000. / f32::from(self.face.units_per_em());
        let metric = |n: i16| f32::from(n) * scale;
        let bounds = self.face.global_bounding_box();
        pdf.type0_font(Ref::new(3))
            .base_font(name)
            .encoding_predefined(Name(b"Identity-H"))
            .descendant_font(Ref::new(4))
            .to_unicode(Ref::new(5));
        let mut cid = pdf.cid_font(Ref::new(4));
        cid.subtype(CidFontType::Type2)
            .base_font(name)
            .system_info(info)
            .font_descriptor(Ref::new(6))
            .cid_to_gid_map_predefined(Name(b"Identity"));
        let mut cmap = UnicodeCmap::new(Name(b"EasyGlucose"), info);
        let mut widths = cid.widths();
        for (&id, &c) in &self.chars {
            cmap.pair(id, c);
            widths.same(
                id,
                id,
                scale
                    * f32::from(
                        self.face
                            .glyph_hor_advance(ttf_parser::GlyphId(id))
                            .unwrap_or_default(),
                    ),
            );
        }
        widths.finish();
        cid.finish();
        pdf.cmap(Ref::new(5), &cmap.finish())
            .name(Name(b"EasyGlucose"))
            .system_info(info);
        pdf.font_descriptor(Ref::new(6))
            .name(name)
            .flags(FontFlags::NON_SYMBOLIC)
            .bbox(Rect::new(
                metric(bounds.x_min),
                metric(bounds.y_min),
                metric(bounds.x_max),
                metric(bounds.y_max),
            ))
            .ascent(metric(self.face.ascender()))
            .descent(metric(self.face.descender()))
            .italic_angle(0.)
            .cap_height(metric(
                self.face.capital_height().unwrap_or(self.face.ascender()),
            ))
            .stem_v(80.)
            .font_file2(Ref::new(7));
        pdf.stream(Ref::new(7), FONT)
            .pair(Name(b"Length1"), FONT.len() as i32);
    }
    fn finish_page(&mut self, pdf: &mut Pdf, id: i32) {
        let mut page = pdf.page(Ref::new(id));
        page.media_box(Rect::new(0., 0., 595., 842.))
            .parent(Ref::new(2))
            .contents(Ref::new(id + 1));
        page.resources().fonts().pair(Name(b"F"), Ref::new(3));
        page.finish();
        pdf.stream(
            Ref::new(id + 1),
            &std::mem::replace(&mut self.content, Content::new()).finish(),
        );
    }
}

pub(super) fn render(r: &Report, unit: Unit, demo: bool) -> Vec<u8> {
    let mut pdf = Pdf::new();
    pdf.catalog(Ref::new(1)).pages(Ref::new(2));
    let pages = 1 + r.days.len().div_ceil(30) as i32;
    pdf.pages(Ref::new(2))
        .kids((0..pages).map(|i| Ref::new(8 + 2 * i)))
        .count(pages);
    let mut p = Page {
        face: ttf_parser::Face::parse(FONT, 0).expect("bundled Ubuntu font"),
        chars: Default::default(),
        content: Content::new(),
    };
    p.header(r, unit, demo, 1);
    let s = &r.current;
    for (i, (label, value)) in [
        (Text::Within, percent(s.share(1))),
        (Text::Mean, glucose(s.mean(), unit)),
        (Text::Variation, percent(s.cv())),
        (Text::Coverage, percent(s.coverage())),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 38. + i as f32 * 132.;
        p.text(x, 110., 11., 124., label.get());
        p.text(x, 137., 22., 124., &value);
    }
    p.block(38., 157., 519., 10., PALE);
    let mut x = 38.;
    for (i, color) in [[0.88, 0.25, 0.31], [0.12, 0.64, 0.45], [0.96, 0.69, 0.18]]
        .into_iter()
        .enumerate()
    {
        let w = 519. * s.share(i).unwrap_or_default() as f32 / 100.;
        p.block(x, 157., w, 10., color);
        x += w;
        let label = [Text::Low, Text::Within, Text::High][i];
        let time = if s.covered() > 0 {
            duration(s.zones[i])
        } else {
            "—".into()
        };
        p.text(
            38. + i as f32 * 173.,
            187.,
            11.,
            168.,
            &format!("{}   {time}", label.get()),
        );
    }
    p.text(
        38.,
        213.,
        11.,
        519.,
        &format!(
            "{}   {} / {}      ·      {}   {}",
            Text::Coverage.get(),
            duration(s.covered()),
            duration(s.elapsed),
            Text::Count.get(),
            s.count
        ),
    );
    p.text(38., 253., 15., 500., Text::Previous.get());
    p.text(38., 273., 11., 500., &r.windows[1].label());
    p.table(301., "", unit);
    p.row(324., Text::Selection.get(), s, unit);
    p.row(345., Text::Previous.get(), &r.previous, unit);
    p.row(
        366.,
        &format!("{} 00–06", Text::Night.get()),
        &r.night,
        unit,
    );
    p.text(38., 408., 15., 500., Text::Profile.get());
    for (i, s) in r.hours.iter().enumerate() {
        let x = 38. + (i % 2) as f32 * 265.;
        let y = 445. + (i / 2) as f32 * 26.;
        if i < 2 {
            for (dx, label) in [
                (0., Text::Hour.get()),
                (49., unit.label()),
                (105., Text::Within.get()),
                (178., Text::Coverage.get()),
            ] {
                p.text(x + dx, 426., 9., 70., label);
            }
        }
        if i % 4 < 2 {
            p.block(x, y - 13., 254., 19., PALE);
        }
        p.text(x + 4., y, 10., 44., &format!("{i:02}:00"));
        p.text(x + 49., y, 10., 54., &glucose(s.mean(), unit));
        p.text(x + 105., y, 10., 68., &percent(s.share(1)));
        p.text(x + 178., y, 10., 68., &percent(s.coverage()));
    }
    p.finish_page(&mut pdf, 8);
    for (page, days) in r.days.chunks(30).enumerate() {
        p.header(r, unit, demo, 2 + page as i32);
        p.text(38., 106., 15., 500., Text::Calendar.get());
        p.table(137., Text::Days.get(), unit);
        for (i, (date, s)) in days.iter().enumerate() {
            let y = 159. + 20. * i as f32;
            if i % 2 == 1 {
                p.block(38., y - 13., 519., 19., PALE);
            }
            if let Some(v) = s.share(1) {
                p.block(
                    335.,
                    y - 12.,
                    80.,
                    17.,
                    [0.92 - v as f32 * 0.004, 0.95, 0.94 - v as f32 * 0.002],
                );
            }
            p.row(y, &date.format("%d.%m.%Y").to_string(), s, unit);
        }
        p.finish_page(&mut pdf, 10 + 2 * page as i32);
    }
    p.embed(&mut pdf);
    pdf.finish()
}
