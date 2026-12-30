//! Small widget builders, the drawn icons, colors, dates, and the stylesheet.

use std::f64::consts::PI;

use gtk::prelude::*;
use gtk::{cairo, gdk, gio, glib, pango};
use gtk4 as gtk;
use openboard_core::{Priority, Project, TaskKind, TaskStatus, ThemeMode};

use crate::icons;
use crate::l10n::{Lang, lang, tr};

thread_local! {
    /// Whether the app is drawn dark: color tokens are lighter then, like the Mac's system colors.
    static DARK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn set_dark(dark: bool) {
    DARK.set(dark);
}

#[derive(Clone, Copy, PartialEq)]
pub struct Rgb(pub f64, pub f64, pub f64);

/// Color tokens stored with projects and labels, as in the Mac app.
pub const TOKENS: [&str; 10] = ["indigo", "blue", "teal", "green", "yellow", "orange", "red", "pink", "purple", "gray"];

impl Rgb {
    pub fn hex(text: &str) -> Option<Rgb> {
        let digits = text.strip_prefix('#').unwrap_or(text);
        if digits.len() != 6 {
            return None;
        }
        let v = u32::from_str_radix(digits, 16).ok()?;
        Some(Rgb(((v >> 16) & 255) as f64 / 255.0, ((v >> 8) & 255) as f64 / 255.0, (v & 255) as f64 / 255.0))
    }

    pub fn gray(v: f64) -> Rgb {
        Rgb(v, v, v)
    }

    pub fn mix(self, o: Rgb, t: f64) -> Rgb {
        Rgb(self.0 + (o.0 - self.0) * t, self.1 + (o.1 - self.1) * t, self.2 + (o.2 - self.2) * t)
    }

    pub fn css(self) -> String {
        let b = |c: f64| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02X}{:02X}{:02X}", b(self.0), b(self.1), b(self.2))
    }

    /// The macOS system color of a token, light or dark with the app. Unknown tokens fall back to gray.
    pub fn token(token: &str) -> Rgb {
        let (light, dark) = match token {
            "indigo" => ("5856D6", "5E5CE6"),
            "blue" => ("007AFF", "0A84FF"),
            "teal" => ("59ADC4", "6AC4DC"),
            "green" => ("28CD41", "32D74B"),
            "yellow" => ("FFCC00", "FFD60A"),
            "orange" => ("FF9500", "FF9F0A"),
            "red" => ("FF3B30", "FF453A"),
            "pink" => ("FF2D55", "FF375F"),
            "purple" => ("AF52DE", "BF5AF2"),
            _ => ("8E8E93", "98989D"),
        };
        Rgb::hex(if DARK.get() { dark } else { light }).unwrap_or(Rgb::gray(0.55))
    }

    pub fn rgba(self) -> gdk::RGBA {
        gdk::RGBA::new(self.0 as f32, self.1 as f32, self.2 as f32, 1.0)
    }
}

/// A color as hue, saturation, and brightness, each 0 to 1: what the theme editor's handles move.
#[derive(Clone, Copy, PartialEq)]
pub struct Hsb(pub f64, pub f64, pub f64);

impl Hsb {
    pub fn of(c: Rgb) -> Hsb {
        let (max, min) = (c.0.max(c.1).max(c.2), c.0.min(c.1).min(c.2));
        let d = max - min;
        let hue = if d == 0.0 {
            0.0
        } else if max == c.0 {
            ((c.1 - c.2) / d).rem_euclid(6.0)
        } else if max == c.1 {
            (c.2 - c.0) / d + 2.0
        } else {
            (c.0 - c.1) / d + 4.0
        };
        Hsb(hue / 6.0, if max == 0.0 { 0.0 } else { d / max }, max)
    }

    pub fn rgb(self) -> Rgb {
        let h = self.0.rem_euclid(1.0) * 6.0;
        let f = |n: f64| {
            let k = (n + h).rem_euclid(6.0);
            self.2 - self.2 * self.1 * k.min(4.0 - k).clamp(0.0, 1.0)
        };
        Rgb(f(5.0), f(3.0), f(1.0))
    }
}

/// The theme colors of a project, or its color token when none are set.
pub fn theme_colors(project: &Project) -> Vec<Rgb> {
    let colors: Vec<Rgb> = project.theme_colors.iter().filter_map(|c| Rgb::hex(c)).collect();
    if colors.is_empty() { vec![Rgb::token(&project.color)] } else { colors }
}

/// Named colors for this project and appearance, then the fixed rules. Every color is mixed here to
/// an opaque one, so the window paints two gradients and flat fills: nothing to blend per frame.
/// The numbers are the Mac app's (`ThemeBackground`): the sidebar takes the gradient at
/// 0.25 + 0.55 x intensity, the page a wash of it at 0.22 x intensity.
pub fn stylesheet(project: Option<&Project>, dark: bool, accent: Rgb) -> String {
    let (colors, mode, intensity) = match project {
        Some(p) => (theme_colors(p), p.theme_mode, p.theme_intensity.clamp(0, 100) as f64 / 100.0),
        None => (vec![Rgb::gray(0.5)], ThemeMode::Auto, 0.0),
    };
    let stops = match colors.as_slice() {
        [a] => [*a, *a, *a],
        [a, b] => [*a, a.mix(*b, 0.5), *b],
        [a, b, c, ..] => [*a, *b, *c],
        [] => [Rgb::gray(0.5); 3],
    };
    let side_dark = match mode {
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
        ThemeMode::Auto => dark,
    };
    let base = Rgb::gray(if side_dark { 0.13 } else { 0.965 });
    let strength = (0.25 + 0.55 * intensity) * if side_dark { 0.8 } else { 1.0 };
    let win = stops.map(|s| base.mix(s, strength).css());
    // The page: the window background color with the same gradient washed over it.
    let page_base = Rgb::gray(if dark { 0.196 } else { 0.925 });
    let wash = intensity * if dark { 0.55 } else { 0.7 } * 0.22;
    let pages = stops.map(|s| page_base.mix(s, wash));
    let page = pages[1];
    let lane = page.mix(Rgb::gray(0.0), if dark { 0.12 } else { 0.035 });
    let card = if dark { Rgb::gray(0.12) } else { Rgb::gray(1.0) };
    let fg = |is_dark: bool| if is_dark { "#F5F5F7" } else { "#1D1D1F" };
    // Grain is a small noise tile over the gradients, there only for projects that turn it up; the
    // page takes it at half strength.
    let percent = project.map(|p| p.theme_grain.clamp(0, 100)).unwrap_or(0);
    let grain = |selector: &str, colors: &str, uri: Option<String>| {
        uri.map(|uri| {
            format!(
                "{selector} {{ background-image: url(\"{uri}\"), linear-gradient(135deg, {colors}); \
                 background-repeat: repeat, no-repeat; background-size: 64px 64px, cover; }}\n"
            )
        })
        .unwrap_or_default()
    };
    format!(
        "@define-color win_a {};\n@define-color win_b {};\n@define-color win_c {};\n@define-color sb_fg {};\n\
         @define-color page_a {};\n@define-color page_c {};\n\
         @define-color page_bg {};\n@define-color page_fg {};\n@define-color lane_bg {};\n@define-color card_bg {};\n\
         @define-color border {};\n@define-color accent {};\n{}{}{}",
        win[0],
        win[1],
        win[2],
        fg(side_dark),
        pages[0].css(),
        pages[2].css(),
        page.css(),
        fg(dark),
        lane.css(),
        card.css(),
        if dark { "rgba(255,255,255,0.10)" } else { "rgba(0,0,0,0.10)" },
        accent.css(),
        include_str!("style.css"),
        grain("window.ob-ob", "@win_a, @win_b, @win_c", grain_tile(side_dark, percent * 10)),
        grain(".ob-page", "@page_a, @page_bg, @page_c", if wash > 0.0 { grain_tile(dark, percent * 5) } else { None }),
    )
}

/// The noise tile for a grain strength (in thousandths), written once to the cache folder; its URI.
/// Seeded like the Mac app's, so the pattern is the same. White specks on dark, black on light.
fn grain_tile(dark: bool, permille: i64) -> Option<String> {
    if permille == 0 {
        return None;
    }
    let path =
        glib::user_cache_dir().join(format!("OpenBoard/grain-{}-{permille}.png", if dark { "dark" } else { "light" }));
    if !path.exists() {
        const SIDE: usize = 128;
        let strength = permille as f64 / 1000.0 * if dark { 0.08 } else { 0.14 };
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut pixels = Vec::with_capacity(SIDE * SIDE * 4);
        for _ in 0..SIDE * SIDE {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let noise = (state >> 56) as f64 / 255.0;
            let (shade, amount) = if dark { (255, noise) } else { (0, 1.0 - noise) };
            pixels.extend([shade, shade, shade, (amount * strength * 255.0) as u8]);
        }
        std::fs::create_dir_all(path.parent()?).ok()?;
        let bytes = glib::Bytes::from_owned(pixels);
        gdk::MemoryTexture::new(SIDE as i32, SIDE as i32, gdk::MemoryFormat::R8g8b8a8, &bytes, SIDE * 4)
            .save_to_png(&path)
            .ok()?;
    }
    Some(gio::File::for_path(path).uri().to_string())
}

// ---- dates ----

pub fn today() -> String {
    day_from_today(0)
}

pub fn day_from_today(days: i32) -> String {
    glib::DateTime::now_local()
        .and_then(|now| now.add_days(days))
        .and_then(|day| day.format("%Y-%m-%d"))
        .map(|text| text.to_string())
        .unwrap_or_default()
}

/// The last day of this week, by the person's region: Sunday where weeks start on Monday, Saturday
/// where they start on Sunday.
pub fn end_of_this_week() -> String {
    glib::DateTime::now_local().ok().map(|now| end_of_week(&now, first_weekday())).unwrap_or_default()
}

/// The last day of the week that holds `date`, `YYYY-MM-DD`. `first_day` is the day weeks start on,
/// numbered as glib numbers days: 1 is Monday, 7 is Sunday.
pub fn end_of_week(date: &glib::DateTime, first_day: i32) -> String {
    date.add_days((first_day - date.day_of_week() + 6).rem_euclid(7))
        .and_then(|day| day.format("%Y-%m-%d"))
        .map(|text| text.to_string())
        .unwrap_or_default()
}

/// The day weeks start on in the region (`LC_TIME`), 1 Monday to 7 Sunday, read the way GTK's own
/// calendar reads it. Monday where the C library can't say (glibc has it, musl doesn't).
fn first_weekday() -> i32 {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // `_NL_TIME_WEEK_1STDAY` and `_NL_TIME_FIRST_WEEKDAY` from glibc's <langinfo.h>.
        const WEEK_1STDAY: i32 = 0x20066;
        const FIRST_WEEKDAY: i32 = 0x20068;
        unsafe extern "C" {
            fn nl_langinfo(item: i32) -> *const std::ffi::c_char;
        }
        // SAFETY: both items exist in glibc. The first answer is a number in the pointer's place,
        // read as the first four bytes, like glibc's union; the second is a string of at least one byte.
        let (origin, first) = unsafe {
            let origin = (nl_langinfo(WEEK_1STDAY) as usize).to_ne_bytes();
            (u32::from_ne_bytes([origin[0], origin[1], origin[2], origin[3]]), *nl_langinfo(FIRST_WEEKDAY) as i32)
        };
        week_start(origin, first)
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    1
}

/// glibc counts `first` from `origin`, a date that is a Sunday (19971130) or a Monday (19971201):
/// with a Sunday origin, 1 is Sunday and 2 is Monday.
fn week_start(origin: u32, first: i32) -> i32 {
    let shift = match origin {
        19971130 => 6,
        19971201 => 0,
        _ => return 1,
    };
    if !(1..=7).contains(&first) {
        return 1;
    }
    (first - 1 + shift) % 7 + 1
}

pub fn parse_day(day: &str) -> Option<glib::DateTime> {
    let mut parts = day.split('-').map(|part| part.parse::<i32>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    glib::DateTime::from_local(y, m, d, 0, 0, 0.0).ok()
}

/// Names of our own: the system's may be missing or follow another language (LC_TIME). Weekdays
/// start from Monday, day 1 in GLib.
const ENGLISH_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const ENGLISH_WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const PORTUGUESE_MONTHS: [&str; 12] = [
    "janeiro",
    "fevereiro",
    "março",
    "abril",
    "maio",
    "junho",
    "julho",
    "agosto",
    "setembro",
    "outubro",
    "novembro",
    "dezembro",
];
const PORTUGUESE_WEEKDAYS: [&str; 7] =
    ["segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado", "domingo"];
const UKRAINIAN_MONTHS: [(&str, &str); 12] = [
    ("січня", "січ."),
    ("лютого", "лют."),
    ("березня", "бер."),
    ("квітня", "квіт."),
    ("травня", "трав."),
    ("червня", "черв."),
    ("липня", "лип."),
    ("серпня", "серп."),
    ("вересня", "вер."),
    ("жовтня", "жовт."),
    ("листопада", "лист."),
    ("грудня", "груд."),
];
const UKRAINIAN_WEEKDAYS: [&str; 7] = ["понеділок", "вівторок", "середа", "четвер", "п’ятниця", "субота", "неділя"];
const ARABIC_MONTHS: [&str; 12] =
    ["يناير", "فبراير", "مارس", "أبريل", "مايو", "يونيو", "يوليو", "أغسطس", "سبتمبر", "أكتوبر", "نوفمبر", "ديسمبر"];
const ARABIC_WEEKDAYS: [&str; 7] = ["الاثنين", "الثلاثاء", "الأربعاء", "الخميس", "الجمعة", "السبت", "الأحد"];
const SPANISH_MONTHS: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];
const SPANISH_WEEKDAYS: [&str; 7] = ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"];
const CHINESE_WEEKDAYS: [&str; 7] = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"];
const GERMAN_MONTHS: [(&str, &str); 12] = [
    ("Januar", "Jan."),
    ("Februar", "Feb."),
    ("März", "März"),
    ("April", "Apr."),
    ("Mai", "Mai"),
    ("Juni", "Juni"),
    ("Juli", "Juli"),
    ("August", "Aug."),
    ("September", "Sept."),
    ("Oktober", "Okt."),
    ("November", "Nov."),
    ("Dezember", "Dez."),
];
const GERMAN_WEEKDAYS: [&str; 7] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];
const FRENCH_MONTHS: [(&str, &str); 12] = [
    ("janvier", "janv."),
    ("février", "févr."),
    ("mars", "mars"),
    ("avril", "avr."),
    ("mai", "mai"),
    ("juin", "juin"),
    ("juillet", "juil."),
    ("août", "août"),
    ("septembre", "sept."),
    ("octobre", "oct."),
    ("novembre", "nov."),
    ("décembre", "déc."),
];
const FRENCH_WEEKDAYS: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
const JAPANESE_WEEKDAYS: [&str; 7] = ["月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日", "日曜日"];
const KOREAN_WEEKDAYS: [&str; 7] = ["월요일", "화요일", "수요일", "목요일", "금요일", "토요일", "일요일"];
const VIETNAMESE_WEEKDAYS: [&str; 7] = ["Thứ Hai", "Thứ Ba", "Thứ Tư", "Thứ Năm", "Thứ Sáu", "Thứ Bảy", "Chủ Nhật"];

/// The first of a month is "1er".
fn french_day(day: &glib::DateTime) -> String {
    format!("{}{}", day.day_of_month(), if day.day_of_month() == 1 { "er" } else { "" })
}

/// "Nov 27", "27 de nov.", "27 лист.", or "27 thg 11".
fn short_day(day: &glib::DateTime) -> String {
    match lang() {
        Lang::English => format!("{} {}", &ENGLISH_MONTHS[day.month() as usize - 1][..3], day.day_of_month()),
        Lang::Arabic => format!("{} {}", day.day_of_month(), ARABIC_MONTHS[day.month() as usize - 1]),
        Lang::Chinese => format!("{}月{}日", day.month(), day.day_of_month()),
        Lang::French => format!("{} {}", french_day(day), FRENCH_MONTHS[day.month() as usize - 1].1),
        Lang::German => format!("{}. {}", day.day_of_month(), GERMAN_MONTHS[day.month() as usize - 1].1),
        Lang::Japanese => format!("{}月{}日", day.month(), day.day_of_month()),
        Lang::Korean => format!("{}월 {}일", day.month(), day.day_of_month()),
        Lang::Portuguese => {
            format!("{} de {}.", day.day_of_month(), &PORTUGUESE_MONTHS[day.month() as usize - 1][..3])
        }
        Lang::Spanish => format!("{} {}", day.day_of_month(), &SPANISH_MONTHS[day.month() as usize - 1][..3]),
        Lang::Ukrainian => format!("{} {}", day.day_of_month(), UKRAINIAN_MONTHS[day.month() as usize - 1].1),
        Lang::Vietnamese => format!("{} thg {}", day.day_of_month(), day.month()),
    }
}

/// "Friday, November 27, 2026", "sexta-feira, 27 de novembro de 2026", "п’ятниця, 27 листопада
/// 2026 р.", or "Thứ Sáu, ngày 27 tháng 11 năm 2026".
pub fn long_day(day: &glib::DateTime) -> String {
    let weekday = day.day_of_week() as usize - 1;
    match lang() {
        Lang::English => {
            let month = ENGLISH_MONTHS[day.month() as usize - 1];
            format!("{}, {month} {}, {}", ENGLISH_WEEKDAYS[weekday], day.day_of_month(), day.year())
        }
        Lang::Arabic => {
            let month = ARABIC_MONTHS[day.month() as usize - 1];
            format!("{}، {} {month} {}", ARABIC_WEEKDAYS[weekday], day.day_of_month(), day.year())
        }
        Lang::Chinese => format!("{}年{} {}", day.year(), short_day(day), CHINESE_WEEKDAYS[weekday]),
        Lang::French => {
            let month = FRENCH_MONTHS[day.month() as usize - 1].0;
            format!("{} {} {month} {}", FRENCH_WEEKDAYS[weekday], french_day(day), day.year())
        }
        Lang::German => {
            let month = GERMAN_MONTHS[day.month() as usize - 1].0;
            format!("{}, {}. {month} {}", GERMAN_WEEKDAYS[weekday], day.day_of_month(), day.year())
        }
        Lang::Japanese => format!("{}年{} {}", day.year(), short_day(day), JAPANESE_WEEKDAYS[weekday]),
        Lang::Korean => format!("{}년 {} {}", day.year(), short_day(day), KOREAN_WEEKDAYS[weekday]),
        Lang::Portuguese => {
            let month = PORTUGUESE_MONTHS[day.month() as usize - 1];
            format!("{}, {} de {month} de {}", PORTUGUESE_WEEKDAYS[weekday], day.day_of_month(), day.year())
        }
        Lang::Spanish => {
            let month = SPANISH_MONTHS[day.month() as usize - 1];
            format!("{}, {} de {month} de {}", SPANISH_WEEKDAYS[weekday], day.day_of_month(), day.year())
        }
        Lang::Ukrainian => {
            let month = UKRAINIAN_MONTHS[day.month() as usize - 1].0;
            format!("{}, {} {month} {} р.", UKRAINIAN_WEEKDAYS[weekday], day.day_of_month(), day.year())
        }
        Lang::Vietnamese => {
            let weekday = VIETNAMESE_WEEKDAYS[weekday];
            format!("{weekday}, ngày {} tháng {} năm {}", day.day_of_month(), day.month(), day.year())
        }
    }
}

/// "Today", "Tomorrow", or "Nov 27".
pub fn due_text(day: &str) -> String {
    if day == today() {
        return tr!("Today").into();
    }
    if day == day_from_today(1) {
        return tr!("Tomorrow").into();
    }
    parse_day(day).map(|day| short_day(&day)).unwrap_or_else(|| day.to_string())
}

/// "Nov 27, 2026 at 14:05", "27 de nov. de 2026 às 14:05", "27 лист. 2026 р. о 14:05", or
/// "27 thg 11 năm 2026 lúc 14:05".
pub fn stamp(millis: i64) -> String {
    let Ok(at) = glib::DateTime::from_unix_local(millis / 1000) else { return String::new() };
    match lang() {
        Lang::English => format!("{}, {} at {:02}:{:02}", short_day(&at), at.year(), at.hour(), at.minute()),
        Lang::Arabic => format!("{} {}، {:02}:{:02}", short_day(&at), at.year(), at.hour(), at.minute()),
        Lang::Chinese => format!("{}年{} {:02}:{:02}", at.year(), short_day(&at), at.hour(), at.minute()),
        Lang::French => format!("{} {} à {:02}:{:02}", short_day(&at), at.year(), at.hour(), at.minute()),
        Lang::German => format!("{} {} um {:02}:{:02}", short_day(&at), at.year(), at.hour(), at.minute()),
        Lang::Japanese => format!("{}年{} {:02}:{:02}", at.year(), short_day(&at), at.hour(), at.minute()),
        Lang::Korean => format!("{}년 {} {:02}:{:02}", at.year(), short_day(&at), at.hour(), at.minute()),
        Lang::Portuguese => {
            format!("{} de {} às {:02}:{:02}", short_day(&at), at.year(), at.hour(), at.minute())
        }
        Lang::Spanish => format!("{} {}, {:02}:{:02}", short_day(&at), at.year(), at.hour(), at.minute()),
        Lang::Ukrainian => format!("{} {} р. о {:02}:{:02}", short_day(&at), at.year(), at.hour(), at.minute()),
        Lang::Vietnamese => format!("{} năm {} lúc {:02}:{:02}", short_day(&at), at.year(), at.hour(), at.minute()),
    }
}

// ---- widgets ----

pub fn hbox(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, spacing)
}

pub fn vbox(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}

mod tab_stop {
    use gtk::subclass::prelude::*;
    use gtk::{glib, prelude::*};
    use gtk4 as gtk;

    #[derive(Default)]
    pub struct TabStop;

    #[glib::object_subclass]
    impl ObjectSubclass for TabStop {
        const NAME: &'static str = "ObTabStop";
        type Type = super::TabStop;
        type ParentType = gtk::Box;
    }

    impl ObjectImpl for TabStop {}
    impl BoxImpl for TabStop {}
    impl WidgetImpl for TabStop {
        // A plain box hands Tab to its children and never takes it; this one stops on itself first.
        fn focus(&self, direction: gtk::DirectionType) -> bool {
            let widget = self.obj();
            if !widget.is_focusable() || widget.is_focus() || widget.focus_child().is_some() {
                return self.parent_focus(direction);
            }
            widget.grab_focus()
        }
    }
}

glib::wrapper! {
    /// A box that Tab stops on, for the rows and cards `on_click` makes act like buttons.
    pub struct TabStop(ObjectSubclass<tab_stop::TabStop>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

/// A box for `on_click`: Tab reaches it.
pub fn tab_stop(orientation: gtk::Orientation, spacing: i32) -> gtk::Box {
    let stop: TabStop =
        glib::Object::builder().property("orientation", orientation).property("spacing", spacing).build();
    stop.upcast()
}

pub fn lbl(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_ellipsize(pango::EllipsizeMode::End);
    for c in class.split_whitespace() {
        label.add_css_class(&format!("ob-{c}"));
    }
    label
}

/// A label that wraps instead of cutting off.
pub fn wrapped(text: &str, class: &str, chars: i32) -> gtk::Label {
    let label = lbl(text, class);
    label.set_ellipsize(pango::EllipsizeMode::None);
    label.set_wrap(true);
    label.set_wrap_mode(pango::WrapMode::WordChar);
    label.set_max_width_chars(chars);
    label
}

pub fn spacer() -> gtk::Box {
    let s = hbox(0);
    s.set_hexpand(true);
    s
}

pub fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

/// Makes a row or card act on a click, and on Return or Space when Tab has brought focus to it.
pub fn on_click(widget: &impl IsA<gtk::Widget>, f: impl Fn() + 'static) {
    let f = std::rc::Rc::new(f);
    let click = gtk::GestureClick::new();
    click.set_button(1);
    let run = f.clone();
    click.connect_released(move |_, _, _, _| run());
    widget.add_controller(click);
    widget.set_focusable(true);
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(move |_, key, _, _| {
        if matches!(key, gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::space) {
            f();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    widget.add_controller(keys);
}

pub fn on_right_click(widget: &impl IsA<gtk::Widget>, f: impl Fn(f64, f64) + 'static) {
    let click = gtk::GestureClick::new();
    click.set_button(3);
    click.connect_pressed(move |_, _, x, y| f(x, y));
    widget.add_controller(click);
}

pub fn button(child: &impl IsA<gtk::Widget>, class: &str, tip: &str, f: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::new();
    b.set_child(Some(child));
    for c in class.split_whitespace() {
        b.add_css_class(&format!("ob-{c}"));
    }
    if !tip.is_empty() {
        b.set_tooltip_text(Some(tip));
    }
    b.set_valign(gtk::Align::Center);
    b.connect_clicked(move |_| f());
    b
}

pub fn text_button(text: &str, class: &str, f: impl Fn() + 'static) -> gtk::Button {
    button(&gtk::Label::new(Some(text)), class, "", f)
}

pub type Item = (String, Box<dyn Fn()>);

pub fn item(text: &str, f: impl Fn() + 'static) -> Item {
    (text.to_string(), Box::new(f))
}

/// A popover of plain rows; a click closes it, then runs the row.
pub fn menu(items: Vec<Item>) -> gtk::Popover {
    let pop = gtk::Popover::new();
    let list = vbox(0);
    for (text, f) in items {
        let weak = pop.downgrade();
        let b = button(&lbl(&text, ""), "bare menu-item", "", move || {
            if let Some(pop) = weak.upgrade() {
                pop.popdown();
            }
            f();
        });
        list.append(&b);
    }
    pop.set_child(Some(&list));
    pop
}

pub fn menu_button(child: &impl IsA<gtk::Widget>, tip: &str, items: Vec<Item>) -> gtk::MenuButton {
    let b = gtk::MenuButton::new();
    b.set_child(Some(child));
    b.add_css_class("ob-bare");
    b.set_tooltip_text(Some(tip));
    b.set_valign(gtk::Align::Center);
    b.set_popover(Some(&menu(items)));
    b
}

/// A menu at the pointer, for right-clicks. It is built when asked for and dropped when it closes.
pub fn context_menu(parent: &impl IsA<gtk::Widget>, x: f64, y: f64, items: Vec<Item>) {
    let pop = menu(items);
    pop.set_parent(parent);
    pop.set_has_arrow(false);
    pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    pop.connect_closed(|pop| {
        let pop = pop.clone();
        glib::idle_add_local_once(move || pop.unparent());
    });
    pop.popup();
}

/// A small bordered pill, the building block of card properties. Returns it with a width estimate
/// for `flow`.
pub fn chip(icon: Option<gtk::DrawingArea>, text: &str, class: &str) -> (gtk::Box, i32) {
    let c = hbox(4);
    c.add_css_class("ob-chip");
    if !class.is_empty() {
        c.add_css_class(&format!("ob-{class}"));
    }
    let mut width = 14 + (text.chars().count() as f64 * 6.6) as i32;
    if let Some(icon) = icon {
        c.append(&icon);
        width += 16;
    }
    if !text.is_empty() {
        c.append(&gtk::Label::new(Some(text)));
    }
    (c, width)
}

/// Lays chips out in rows no wider than `max`.
// shortcut: widths are estimates from the character count, not measured; switch to a real flow
// layout if chips ever clip.
pub fn flow(chips: Vec<(gtk::Box, i32)>, max: i32) -> gtk::Box {
    let rows = vbox(5);
    let mut row = hbox(5);
    let mut used = 0;
    for (chip, width) in chips {
        if used > 0 && used + width > max {
            rows.append(&row);
            row = hbox(5);
            used = 0;
        }
        row.append(&chip);
        used += width + 5;
    }
    if used > 0 {
        rows.append(&row);
    }
    rows
}

/// The path of the icon drawn for an SF Symbol name. Names from older Mac versions come without
/// `.fill`, and a name we have no drawing for shows the folder.
pub fn symbol(name: &str) -> &'static str {
    let find = |name: &str| icons::SYMBOLS.iter().find(|(sf, _)| *sf == name).map(|(_, path)| *path);
    find(name)
        .or_else(|| find(&format!("{name}.fill")))
        .or_else(|| name.strip_suffix(".fill").and_then(find))
        .or_else(|| find("folder.fill"))
        .unwrap_or_default()
}

pub fn is_emoji(icon: &str) -> bool {
    icon.chars().next().is_some_and(|c| !c.is_ascii())
}

/// A project's icon on its own, never on a color tile: its emoji or its symbol; a folder without one.
pub fn project_tile(project: &Project, size: i32) -> gtk::Widget {
    project_icon(&project.icon, size)
}

pub fn project_icon(icon: &str, size: i32) -> gtk::Widget {
    if !is_emoji(icon) {
        return glyph(Glyph::Symbol(symbol(icon)), size).upcast();
    }
    let emoji = gtk::Label::new(None);
    emoji.set_markup(&format!("<span size=\"{}\">{}</span>", size * 1024 * 60 / 100, glib::markup_escape_text(icon)));
    emoji.set_size_request(size, size);
    emoji.set_valign(gtk::Align::Center);
    emoji.upcast()
}

// ---- drawn icons ----

#[derive(Clone, Copy)]
pub enum Glyph {
    Icon(&'static str),
    Status(TaskStatus),
    Prio(Priority),
    Kind(TaskKind),
    Dot(Rgb),
    /// A project icon: SVG path data from `icons`.
    Symbol(&'static str),
    /// A project without an icon in the bottom bar.
    Bullet,
}

/// The width in characters of the widest of `texts`, as labels count it: a Chinese character is two wide.
pub fn widest(texts: &[&str]) -> i32 {
    let width = |text: &&str| {
        text.chars()
            .map(|letter| if letter >= '\u{1100}' && !('\u{2000}'..'\u{2E80}').contains(&letter) { 2 } else { 1 })
            .sum()
    };
    texts.iter().map(width).max().unwrap_or(0)
}

pub fn icon(name: &'static str) -> gtk::DrawingArea {
    glyph(Glyph::Icon(name), 16)
}

pub fn glyph(g: Glyph, size: i32) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    area.set_valign(gtk::Align::Center);
    area.set_draw_func(move |area, cr, w, _| {
        let fg = area.color();
        cr.scale(w as f64 / 16.0, w as f64 / 16.0);
        cr.set_line_width(1.3);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_join(cairo::LineJoin::Round);
        cr.set_source_rgba(fg.red() as f64, fg.green() as f64, fg.blue() as f64, fg.alpha() as f64);
        // Arrows along the reading direction turn around with it.
        if matches!(g, Glyph::Icon("chevron" | "back" | "external" | "list"))
            && area.direction() == gtk::TextDirection::Rtl
        {
            cr.translate(16.0, 0.0);
            cr.scale(-1.0, 1.0);
        }
        draw(&g, cr, fg.red() > 0.5);
    });
    area
}

pub fn kind_title(kind: TaskKind) -> &'static str {
    match kind {
        TaskKind::Task => tr!("Task"),
        TaskKind::Feature => tr!("Feature"),
        TaskKind::Improvement => tr!("Improvement"),
        TaskKind::Bug => tr!("Bug"),
    }
}

pub fn prio_title(priority: Priority) -> &'static str {
    match priority {
        Priority::Urgent => tr!("Urgent"),
        Priority::High => tr!("High"),
        Priority::Medium => tr!("Medium"),
        Priority::Low => tr!("Low"),
        Priority::NoPriority => tr!("No priority"),
    }
}

/// The name shown for a color token; a token we don't know shows as it is stored.
pub fn color_title(token: &str) -> &str {
    match token {
        "indigo" => tr!("Indigo"),
        "blue" => tr!("Blue"),
        "teal" => tr!("Teal"),
        "green" => tr!("Green"),
        "yellow" => tr!("Yellow"),
        "orange" => tr!("Orange"),
        "red" => tr!("Red"),
        "pink" => tr!("Pink"),
        "purple" => tr!("Purple"),
        "gray" => tr!("Gray"),
        "graphite" => tr!("Graphite"),
        other => other,
    }
}

pub const KINDS: [TaskKind; 4] = [TaskKind::Task, TaskKind::Feature, TaskKind::Improvement, TaskKind::Bug];
pub const PRIOS: [Priority; 5] =
    [Priority::Urgent, Priority::High, Priority::Medium, Priority::Low, Priority::NoPriority];

fn src(cr: &cairo::Context, c: Rgb, a: f64) {
    cr.set_source_rgba(c.0, c.1, c.2, a);
}

fn poly(cr: &cairo::Context, points: &[(f64, f64)]) {
    for (i, (x, y)) in points.iter().enumerate() {
        if i == 0 { cr.move_to(*x, *y) } else { cr.line_to(*x, *y) }
    }
}

pub fn rrect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, PI * 1.5);
    cr.close_path();
}

pub fn circle(cr: &cairo::Context, x: f64, y: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x, y, r, 0.0, PI * 2.0);
}

/// One SVG arc from the current point, as a Cairo arc on a turned and stretched circle.
#[allow(clippy::too_many_arguments)]
fn svg_arc(
    cr: &cairo::Context,
    from: (f64, f64),
    rx: f64,
    ry: f64,
    turn: f64,
    large: bool,
    sweep: bool,
    to: (f64, f64),
) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || from == to {
        return cr.line_to(to.0, to.1);
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    let (dx, dy) = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
    let (x, y) = (cos * dx + sin * dy, -sin * dx + cos * dy);
    let wide = (x * x / (rx * rx) + y * y / (ry * ry)).sqrt();
    if wide > 1.0 {
        rx *= wide;
        ry *= wide;
    }
    let below = rx * rx * y * y + ry * ry * x * x;
    let mut k = ((rx * rx * ry * ry - below) / below).max(0.0).sqrt();
    if large == sweep {
        k = -k;
    }
    let (cx, cy) = (k * rx * y / ry, -k * ry * x / rx);
    let (start, end) = (((y - cy) / ry).atan2((x - cx) / rx), ((-y - cy) / ry).atan2((-x - cx) / rx));
    let _ = cr.save();
    cr.translate(cos * cx - sin * cy + (from.0 + to.0) / 2.0, sin * cx + cos * cy + (from.1 + to.1) / 2.0);
    cr.rotate(turn.to_radians());
    cr.scale(rx, ry);
    if sweep {
        cr.arc(0.0, 0.0, 1.0, start, end)
    } else {
        cr.arc_negative(0.0, 0.0, 1.0, start, end)
    }
    let _ = cr.restore();
}

/// Adds SVG path data to the Cairo path: the commands the icons in `icons` use (M L H V C S Q A Z,
/// absolute and relative). Anything else ends the path there.
pub fn svg_path(cr: &cairo::Context, data: &str) {
    let bytes = data.as_bytes();
    let mut at = 0;
    let skip = |at: &mut usize| {
        while bytes.get(*at).is_some_and(|b| matches!(b, b' ' | b',' | b'\n')) {
            *at += 1;
        }
    };
    let number = |at: &mut usize| {
        skip(at);
        let start = *at;
        if matches!(bytes.get(*at), Some(b'-' | b'+')) {
            *at += 1;
        }
        let mut dot = false;
        while let Some(b) = bytes.get(*at) {
            match b {
                b'0'..=b'9' => {}
                b'.' if !dot => dot = true,
                _ => break,
            }
            *at += 1;
        }
        data[start..*at].parse::<f64>().unwrap_or(0.0)
    };
    // An arc's two flags are single digits and may be written without a separator.
    let flag = |at: &mut usize| {
        skip(at);
        *at += 1;
        bytes.get(*at - 1) == Some(&b'1')
    };
    let (mut cur, mut start, mut control) = ((0.0, 0.0), (0.0, 0.0), None::<(f64, f64)>);
    while at < bytes.len() {
        skip(&mut at);
        let Some(&command) = bytes.get(at) else { break };
        at += 1;
        let relative = command.is_ascii_lowercase();
        let mut first = true;
        loop {
            skip(&mut at);
            let more = bytes.get(at).is_some_and(|b| b.is_ascii_digit() || matches!(b, b'-' | b'.' | b'+'));
            if !more && !(first && command.eq_ignore_ascii_case(&b'z')) {
                break;
            }
            let origin = if relative { cur } else { (0.0, 0.0) };
            let point = |at: &mut usize| (origin.0 + number(at), origin.1 + number(at));
            let mut next_control = None;
            match command.to_ascii_uppercase() {
                b'M' if first => {
                    cur = point(&mut at);
                    start = cur;
                    cr.move_to(cur.0, cur.1);
                }
                b'M' | b'L' => {
                    cur = point(&mut at);
                    cr.line_to(cur.0, cur.1);
                }
                b'H' => {
                    cur.0 = origin.0 + number(&mut at);
                    cr.line_to(cur.0, cur.1);
                }
                b'V' => {
                    cur.1 = origin.1 + number(&mut at);
                    cr.line_to(cur.0, cur.1);
                }
                b'C' | b'S' => {
                    // S starts from the last curve's second control point, mirrored.
                    let c1 = if command.eq_ignore_ascii_case(&b'c') {
                        point(&mut at)
                    } else {
                        control.map(|c: (f64, f64)| (2.0 * cur.0 - c.0, 2.0 * cur.1 - c.1)).unwrap_or(cur)
                    };
                    let (c2, to) = (point(&mut at), point(&mut at));
                    cr.curve_to(c1.0, c1.1, c2.0, c2.1, to.0, to.1);
                    next_control = Some(c2);
                    cur = to;
                }
                b'Q' => {
                    let (c, to) = (point(&mut at), point(&mut at));
                    let third = |a: f64, b: f64| a + (b - a) * 2.0 / 3.0;
                    cr.curve_to(third(cur.0, c.0), third(cur.1, c.1), third(to.0, c.0), third(to.1, c.1), to.0, to.1);
                    cur = to;
                }
                b'A' => {
                    let (rx, ry, turn) = (number(&mut at), number(&mut at), number(&mut at));
                    let (large, sweep) = (flag(&mut at), flag(&mut at));
                    let to = point(&mut at);
                    svg_arc(cr, cur, rx, ry, turn, large, sweep, to);
                    cur = to;
                }
                b'Z' => {
                    cr.close_path();
                    cur = start;
                }
                _ => return,
            }
            control = next_control;
            first = false;
            if command.eq_ignore_ascii_case(&b'z') {
                break;
            }
        }
    }
}

/// `on_dark`: the text is light, so type colors are lifted to stay readable.
fn draw(g: &Glyph, cr: &cairo::Context, on_dark: bool) {
    match *g {
        Glyph::Icon(name) => {
            draw_icon(name, cr);
            let _ = cr.stroke();
        }
        Glyph::Dot(color) => {
            src(cr, color, 1.0);
            circle(cr, 8.0, 8.0, 5.0);
            let _ = cr.fill();
        }
        Glyph::Symbol(path) => {
            // A little smaller than its box, as SF Symbols sit in theirs.
            cr.translate(1.5, 1.5);
            cr.scale(13.0 / 256.0, 13.0 / 256.0);
            svg_path(cr, path);
            let _ = cr.fill();
        }
        Glyph::Bullet => {
            circle(cr, 8.0, 8.0, 3.0);
            let _ = cr.fill();
        }
        Glyph::Status(status) => match status {
            TaskStatus::Backlog => {
                cr.set_dash(&[2.0, 2.2], 0.0);
                circle(cr, 8.0, 8.0, 5.8);
                let _ = cr.stroke();
            }
            TaskStatus::Todo => {
                circle(cr, 8.0, 8.0, 5.8);
                let _ = cr.stroke();
            }
            TaskStatus::Doing => {
                src(cr, Rgb::token("orange"), 1.0);
                circle(cr, 8.0, 8.0, 5.8);
                let _ = cr.stroke();
                cr.move_to(8.0, 8.0);
                cr.arc(8.0, 8.0, 4.0, -PI / 2.0, PI / 2.0);
                let _ = cr.fill();
            }
            TaskStatus::Done => {
                src(cr, Rgb::token("green"), 1.0);
                circle(cr, 8.0, 8.0, 6.4);
                let _ = cr.fill();
                src(cr, Rgb::gray(1.0), 1.0);
                poly(cr, &[(5.2, 8.2), (7.2, 10.2), (10.8, 6.0)]);
                let _ = cr.stroke();
            }
        },
        Glyph::Prio(priority) => {
            let (color, filled) = match priority {
                Priority::Urgent => {
                    src(cr, Rgb::token("red"), 1.0);
                    rrect(cr, 2.0, 2.0, 12.0, 12.0, 2.5);
                    let _ = cr.fill();
                    src(cr, Rgb::gray(1.0), 1.0);
                    cr.set_line_width(1.8);
                    poly(cr, &[(8.0, 4.8), (8.0, 8.8)]);
                    let _ = cr.stroke();
                    circle(cr, 8.0, 11.2, 0.9);
                    let _ = cr.fill();
                    return;
                }
                Priority::High => (Rgb::token("orange"), 4),
                Priority::Medium => (Rgb::token("yellow"), 3),
                Priority::Low => (Rgb::token("blue"), 2),
                Priority::NoPriority => {
                    poly(cr, &[(4.0, 8.0), (12.0, 8.0)]);
                    let _ = cr.stroke();
                    return;
                }
            };
            for bar in 0..4 {
                let height = 4.0 + bar as f64 * 2.5;
                src(cr, color, if bar < filled { 1.0 } else { 0.3 });
                rrect(cr, 1.5 + bar as f64 * 3.5, 13.5 - height, 2.5, height, 0.8);
                let _ = cr.fill();
            }
        }
        Glyph::Kind(kind) => {
            let color = Rgb::token(match kind {
                TaskKind::Task => "blue",
                TaskKind::Feature => "indigo",
                TaskKind::Improvement => "green",
                TaskKind::Bug => "red",
            });
            let color = if on_dark { color.mix(Rgb::gray(1.0), 0.35) } else { color };
            src(cr, color, if on_dark { 0.24 } else { 0.16 });
            rrect(cr, 0.0, 0.0, 16.0, 16.0, 4.0);
            let _ = cr.fill();
            src(cr, color, 1.0);
            cr.set_line_width(1.2);
            match kind {
                TaskKind::Task => {
                    rrect(cr, 4.0, 4.0, 8.0, 8.0, 1.5);
                    poly(cr, &[(6.0, 8.2), (7.5, 9.7), (10.0, 6.4)]);
                }
                TaskKind::Feature => {
                    poly(
                        cr,
                        &[
                            (8.0, 3.5),
                            (9.2, 6.8),
                            (12.5, 8.0),
                            (9.2, 9.2),
                            (8.0, 12.5),
                            (6.8, 9.2),
                            (3.5, 8.0),
                            (6.8, 6.8),
                        ],
                    );
                    cr.close_path();
                    let _ = cr.fill_preserve();
                }
                TaskKind::Improvement => {
                    rrect(cr, 4.0, 4.0, 8.0, 8.0, 1.5);
                    poly(cr, &[(6.5, 9.5), (9.5, 6.5)]);
                    poly(cr, &[(7.3, 6.5), (9.5, 6.5), (9.5, 8.7)]);
                }
                TaskKind::Bug => {
                    rrect(cr, 6.0, 5.5, 4.0, 6.5, 2.0);
                    for y in [6.8, 8.8, 10.8] {
                        poly(cr, &[(3.8, y), (6.0, y)]);
                        poly(cr, &[(10.0, y), (12.2, y)]);
                    }
                    poly(cr, &[(6.8, 5.3), (6.0, 3.8)]);
                    poly(cr, &[(9.2, 5.3), (10.0, 3.8)]);
                }
            }
            let _ = cr.stroke();
        }
    }
}

/// Line icons on a 16 by 16 grid, drawn in the text color. No icon theme or image files needed.
fn draw_icon(name: &str, cr: &cairo::Context) {
    match name {
        "home" => {
            poly(cr, &[(2.5, 8.0), (8.0, 3.0), (13.5, 8.0)]);
            poly(cr, &[(4.0, 7.2), (4.0, 13.0), (12.0, 13.0), (12.0, 7.2)]);
        }
        "grid" => {
            for (x, y) in [(2.5, 2.5), (9.0, 2.5), (2.5, 9.0), (9.0, 9.0)] {
                rrect(cr, x, y, 4.5, 4.5, 1.0);
            }
        }
        "layers" => {
            poly(cr, &[(8.0, 2.0), (14.0, 5.2), (8.0, 8.4), (2.0, 5.2)]);
            cr.close_path();
            poly(cr, &[(2.0, 8.2), (8.0, 11.4), (14.0, 8.2)]);
            poly(cr, &[(2.0, 11.2), (8.0, 14.4), (14.0, 11.2)]);
        }
        "cube" => {
            poly(cr, &[(8.0, 1.8), (13.5, 4.8), (13.5, 11.2), (8.0, 14.2), (2.5, 11.2), (2.5, 4.8)]);
            cr.close_path();
            poly(cr, &[(2.5, 4.8), (8.0, 8.0), (13.5, 4.8)]);
            poly(cr, &[(8.0, 8.0), (8.0, 14.2)]);
        }
        "tag" => {
            poly(cr, &[(2.5, 2.5), (8.0, 2.5), (13.5, 8.0), (8.0, 13.5), (2.5, 8.0)]);
            cr.close_path();
            circle(cr, 5.6, 5.6, 0.8);
        }
        "search" => {
            circle(cr, 7.0, 7.0, 4.2);
            poly(cr, &[(10.2, 10.2), (13.5, 13.5)]);
        }
        "compose" => {
            poly(cr, &[(7.5, 3.0), (3.0, 3.0), (3.0, 13.0), (13.0, 13.0), (13.0, 8.5)]);
            poly(cr, &[(7.0, 9.0), (13.0, 3.0)]);
        }
        "plus" => {
            poly(cr, &[(8.0, 3.0), (8.0, 13.0)]);
            poly(cr, &[(3.0, 8.0), (13.0, 8.0)]);
        }
        "dots" => {
            for x in [3.5, 8.0, 12.5] {
                circle(cr, x, 8.0, 0.6);
            }
        }
        "gear" => {
            circle(cr, 8.0, 8.0, 2.2);
            circle(cr, 8.0, 8.0, 4.6);
            for i in 0..8 {
                let a = i as f64 * PI / 4.0;
                poly(cr, &[(8.0 + a.cos() * 4.6, 8.0 + a.sin() * 4.6), (8.0 + a.cos() * 6.2, 8.0 + a.sin() * 6.2)]);
            }
        }
        "calendar" => {
            rrect(cr, 2.5, 3.5, 11.0, 10.0, 1.5);
            poly(cr, &[(2.5, 6.5), (13.5, 6.5)]);
            poly(cr, &[(5.5, 2.0), (5.5, 4.5)]);
            poly(cr, &[(10.5, 2.0), (10.5, 4.5)]);
        }
        "close" => {
            poly(cr, &[(4.0, 4.0), (12.0, 12.0)]);
            poly(cr, &[(12.0, 4.0), (4.0, 12.0)]);
        }
        "chevron" => poly(cr, &[(6.0, 4.0), (10.0, 8.0), (6.0, 12.0)]),
        "back" => poly(cr, &[(10.0, 4.0), (6.0, 8.0), (10.0, 12.0)]),
        "minus" => poly(cr, &[(3.0, 8.0), (13.0, 8.0)]),
        "kanban" => {
            rrect(cr, 2.5, 3.0, 11.0, 10.0, 1.5);
            poly(cr, &[(6.2, 3.0), (6.2, 13.0)]);
            poly(cr, &[(9.8, 3.0), (9.8, 13.0)]);
        }
        "list" => {
            for y in [4.5, 8.0, 11.5] {
                circle(cr, 3.0, y, 0.4);
                poly(cr, &[(6.0, y), (13.5, y)]);
            }
        }
        "archive" => {
            rrect(cr, 2.0, 3.0, 12.0, 3.0, 0.8);
            poly(cr, &[(3.0, 6.0), (3.0, 13.0), (13.0, 13.0), (13.0, 6.0)]);
            poly(cr, &[(6.5, 9.0), (9.5, 9.0)]);
        }
        "paperclip" => {
            cr.new_sub_path();
            cr.move_to(9.8, 4.5);
            cr.line_to(9.8, 10.5);
            cr.arc(8.0, 10.5, 1.8, 0.0, PI);
            cr.line_to(6.2, 4.2);
            cr.arc(8.8, 4.2, 2.6, PI, PI * 2.0);
            cr.line_to(11.4, 10.8);
            cr.arc(8.0, 10.8, 3.4, 0.0, PI);
            cr.line_to(4.6, 6.5);
        }
        "file" => {
            poly(cr, &[(4.0, 2.0), (9.5, 2.0), (12.5, 5.0), (12.5, 14.0), (4.0, 14.0)]);
            cr.close_path();
            poly(cr, &[(9.5, 2.0), (9.5, 5.0), (12.5, 5.0)]);
        }
        "folder" => {
            poly(cr, &[(2.0, 4.0), (6.2, 4.0), (7.6, 5.8), (14.0, 5.8), (14.0, 13.0), (2.0, 13.0)]);
            cr.close_path();
        }
        "external" => {
            poly(cr, &[(7.5, 3.5), (3.0, 3.5), (3.0, 13.0), (12.5, 13.0), (12.5, 8.5)]);
            poly(cr, &[(8.0, 8.0), (13.5, 2.5)]);
            poly(cr, &[(9.5, 2.5), (13.5, 2.5), (13.5, 6.5)]);
        }
        "trash" => {
            poly(cr, &[(3.0, 4.5), (13.0, 4.5)]);
            poly(cr, &[(6.0, 4.5), (6.0, 2.8), (10.0, 2.8), (10.0, 4.5)]);
            poly(cr, &[(4.4, 4.5), (5.0, 13.5), (11.0, 13.5), (11.6, 4.5)]);
            poly(cr, &[(6.8, 7.0), (6.8, 11.2)]);
            poly(cr, &[(9.2, 7.0), (9.2, 11.2)]);
        }
        "clock" => {
            circle(cr, 8.0, 8.0, 5.8);
            poly(cr, &[(8.0, 4.8), (8.0, 8.0), (10.2, 9.4)]);
        }
        "alert" => {
            circle(cr, 8.0, 8.0, 5.8);
            poly(cr, &[(8.0, 5.0), (8.0, 8.6)]);
            circle(cr, 8.0, 10.8, 0.3);
        }
        "filter" => {
            poly(cr, &[(3.0, 5.0), (13.0, 5.0)]);
            poly(cr, &[(5.0, 8.0), (11.0, 8.0)]);
            poly(cr, &[(7.0, 11.0), (9.0, 11.0)]);
        }
        "sliders" => {
            for (y, knob) in [(4.5, 6.0), (8.0, 10.5), (11.5, 5.0)] {
                poly(cr, &[(2.5, y), (knob - 1.4, y)]);
                circle(cr, knob, y, 1.4);
                poly(cr, &[(knob + 1.4, y), (13.5, y)]);
            }
        }
        // An agent holds the work item.
        "spark" => {
            poly(
                cr,
                &[(8.0, 2.0), (9.3, 6.7), (14.0, 8.0), (9.3, 9.3), (8.0, 14.0), (6.7, 9.3), (2.0, 8.0), (6.7, 6.7)],
            );
            cr.close_path();
        }
        "half" => {
            circle(cr, 8.0, 8.0, 5.8);
            let _ = cr.stroke();
            cr.move_to(8.0, 8.0);
            cr.arc(8.0, 8.0, 5.8, -PI / 2.0, PI / 2.0);
            let _ = cr.fill();
        }
        _ => circle(cr, 8.0, 8.0, 2.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l10n::tests::shown_in;

    #[test]
    fn colors_parse_mix_and_print() {
        assert!(Rgb::hex("#12345").is_none());
        assert!(Rgb::hex("zzzzzz").is_none());
        assert_eq!(Rgb::hex("#FF8000").map(Rgb::css).as_deref(), Some("#FF8000"));
        assert_eq!(Rgb::gray(0.0).mix(Rgb::gray(1.0), 0.5).css(), "#808080");
        assert_eq!(Rgb::token("no such token").css(), "#8E8E93");
    }

    #[test]
    fn stylesheet_defines_every_color_the_rules_use() {
        let css = stylesheet(None, true, Rgb::token("blue"));
        for line in include_str!("style.css").lines() {
            for name in line.split('@').skip(1) {
                let name: String = name.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                assert!(css.contains(&format!("@define-color {name} ")), "{name} is used but never defined");
            }
        }
    }

    #[test]
    fn hue_saturation_brightness_round_trips() {
        for hex in ["#E5484D", "#12A594", "#3E63DD", "#FFFFFF", "#000000", "#747474"] {
            let color = Rgb::hex(hex).unwrap();
            assert_eq!(Hsb::of(color).rgb().css(), hex);
        }
        assert_eq!(Hsb(0.0, 1.0, 1.0).rgb().css(), "#FF0000");
        assert_eq!(Hsb(1.0 / 3.0, 1.0, 1.0).rgb().css(), "#00FF00");
    }

    /// Every icon's path reads to its end and stays on the 256 grid: a misread number or arc flag
    /// throws points far outside it.
    #[test]
    fn every_icon_path_draws_inside_its_grid() {
        let surface = cairo::ImageSurface::create(cairo::Format::A8, 16, 16).unwrap();
        let cr = cairo::Context::new(&surface).unwrap();
        assert!(icons::PICKER <= icons::SYMBOLS.len());
        for (name, path) in icons::SYMBOLS {
            cr.new_path();
            svg_path(&cr, path);
            let (x1, y1, x2, y2) = cr.fill_extents().unwrap();
            assert!(x1 >= -1.0 && y1 >= -1.0 && x2 <= 257.0 && y2 <= 257.0, "{name}: {x1} {y1} {x2} {y2}");
            assert!(x2 - x1 > 100.0 && y2 - y1 > 60.0, "{name} is too small: {x1} {y1} {x2} {y2}");
        }
        assert_eq!(symbol("star"), symbol("star.fill"));
        assert_eq!(symbol("no.such.symbol"), symbol("folder.fill"));
    }

    #[test]
    fn days_parse_or_fall_back_to_the_text() {
        assert!(parse_day("2026-11-27").is_some());
        assert!(parse_day("2026-13-40").is_none());
        assert!(parse_day("soon").is_none());
        assert_eq!(due_text("soon"), "soon");
        assert_eq!(due_text(&today()), "Today");
    }

    #[test]
    fn week_ends_the_day_before_the_regions_first_day() {
        let day = |d| glib::DateTime::from_local(2026, 12, d, 12, 0, 0.0).unwrap();
        // Saturday 19, Sunday 20, Monday 21 December 2026, in a week that starts on Monday.
        assert_eq!(end_of_week(&day(19), 1), "2026-12-20");
        assert_eq!(end_of_week(&day(20), 1), "2026-12-20");
        assert_eq!(end_of_week(&day(21), 1), "2026-12-27");
        // Weeks that start on Sunday or on Saturday.
        assert_eq!(end_of_week(&day(19), 7), "2026-12-19");
        assert_eq!(end_of_week(&day(20), 7), "2026-12-26");
        assert_eq!(end_of_week(&day(19), 6), "2026-12-25");
        // Into the next year.
        assert_eq!(end_of_week(&day(30), 1), "2027-01-03");
    }

    #[test]
    fn week_start_follows_glibc_counting() {
        // en_US, de_DE and ar_EG all count from the Sunday 19971130.
        assert_eq!(week_start(19971130, 1), 7);
        assert_eq!(week_start(19971130, 2), 1);
        assert_eq!(week_start(19971130, 7), 6);
        assert_eq!(week_start(19971201, 1), 1);
        assert_eq!(week_start(0, 1), 1);
        assert_eq!(week_start(19971130, 0), 1);
        assert!((1..=7).contains(&first_weekday()));
    }

    #[test]
    fn english_dates_stay_english_on_any_system() {
        let at = glib::DateTime::from_local(2026, 12, 28, 14, 5, 0.0).unwrap();
        assert_eq!(due_text("2020-05-01"), "May 1");
        assert_eq!(long_day(&at), "Monday, December 28, 2026");
        assert_eq!(stamp(at.to_unix() * 1000), "Dec 28, 2026 at 14:05");
    }

    #[test]
    fn ukrainian_dates_use_their_own_words_and_order() {
        let at = glib::DateTime::from_local(2026, 12, 28, 14, 5, 0.0).unwrap();
        shown_in(Lang::Ukrainian, || {
            assert_eq!(due_text("2020-05-01"), "1 трав.");
            assert_eq!(long_day(&at), "понеділок, 28 грудня 2026 р.");
            assert_eq!(stamp(at.to_unix() * 1000), "28 груд. 2026 р. о 14:05");
        });
    }

    #[test]
    fn arabic_dates_use_their_own_words_and_order() {
        let at = glib::DateTime::from_local(2026, 12, 28, 14, 5, 0.0).unwrap();
        shown_in(Lang::Arabic, || {
            assert_eq!(due_text("2020-05-01"), "1 مايو");
            assert_eq!(long_day(&at), "الاثنين، 28 ديسمبر 2026");
            assert_eq!(stamp(at.to_unix() * 1000), "28 ديسمبر 2026، 14:05");
        });
    }

    #[test]
    fn spanish_dates_use_their_own_words_and_order() {
        let at = glib::DateTime::from_local(2026, 12, 28, 14, 5, 0.0).unwrap();
        shown_in(Lang::Spanish, || {
            assert_eq!(due_text("2020-05-01"), "1 may");
            assert_eq!(long_day(&at), "lunes, 28 de diciembre de 2026");
            assert_eq!(stamp(at.to_unix() * 1000), "28 dic 2026, 14:05");
        });
    }

    #[test]
    fn chinese_dates_use_their_own_words_and_order() {
        let at = glib::DateTime::from_local(2026, 12, 28, 14, 5, 0.0).unwrap();
        shown_in(Lang::Chinese, || {
            assert_eq!(due_text("2020-05-01"), "5月1日");
            assert_eq!(long_day(&at), "2026年12月28日 星期一");
            assert_eq!(stamp(at.to_unix() * 1000), "2026年12月28日 14:05");
        });
    }

    #[test]
    fn german_dates_use_their_own_words_and_order() {
        let at = glib::DateTime::from_local(2026, 12, 28, 14, 5, 0.0).unwrap();
        shown_in(Lang::German, || {
            assert_eq!(due_text("2020-05-01"), "1. Mai");
            assert_eq!(long_day(&at), "Montag, 28. Dezember 2026");
            assert_eq!(stamp(at.to_unix() * 1000), "28. Dez. 2026 um 14:05");
        });
    }

    #[test]
    fn french_dates_use_their_own_words_and_order() {
        let at = glib::DateTime::from_local(2026, 12, 28, 14, 5, 0.0).unwrap();
        shown_in(Lang::French, || {
            assert_eq!(due_text("2020-05-01"), "1er mai");
            assert_eq!(long_day(&at), "lundi 28 décembre 2026");
            assert_eq!(stamp(at.to_unix() * 1000), "28 déc. 2026 à 14:05");
        });
    }

    #[test]
    fn japanese_dates_use_their_own_words_and_order() {
        let at = glib::DateTime::from_local(2026, 12, 28, 14, 5, 0.0).unwrap();
        shown_in(Lang::Japanese, || {
            assert_eq!(due_text("2020-05-01"), "5月1日");
            assert_eq!(long_day(&at), "2026年12月28日 月曜日");
            assert_eq!(stamp(at.to_unix() * 1000), "2026年12月28日 14:05");
        });
    }

    #[test]
    fn korean_dates_use_their_own_words_and_order() {
        let at = glib::DateTime::from_local(2026, 12, 28, 14, 5, 0.0).unwrap();
        shown_in(Lang::Korean, || {
            assert_eq!(due_text("2020-05-01"), "5월 1일");
            assert_eq!(long_day(&at), "2026년 12월 28일 월요일");
            assert_eq!(stamp(at.to_unix() * 1000), "2026년 12월 28일 14:05");
        });
    }

    #[test]
    fn portuguese_dates_use_their_own_words_and_order() {
        let at = glib::DateTime::from_local(2026, 12, 28, 14, 5, 0.0).unwrap();
        shown_in(Lang::Portuguese, || {
            assert_eq!(due_text("2020-12-28"), "28 de dez.");
            assert_eq!(due_text("2020-03-01"), "1 de mar.");
            assert_eq!(due_text(&today()), "Hoje");
            assert_eq!(due_text(&day_from_today(1)), "Amanhã");
            assert_eq!(due_text("soon"), "soon");
            assert_eq!(stamp(at.to_unix() * 1000), "28 de dez. de 2026 às 14:05");
            assert_eq!(long_day(&at), "segunda-feira, 28 de dezembro de 2026");
        });
    }

    #[test]
    fn vietnamese_dates_use_their_own_words_and_order() {
        let at = glib::DateTime::from_local(2026, 12, 28, 14, 5, 0.0).unwrap();
        shown_in(Lang::Vietnamese, || {
            assert_eq!(due_text("2020-12-28"), "28 thg 12");
            assert_eq!(due_text("2020-03-01"), "1 thg 3");
            assert_eq!(due_text(&today()), "Hôm nay");
            assert_eq!(due_text(&day_from_today(1)), "Ngày mai");
            assert_eq!(due_text("soon"), "soon");
            assert_eq!(stamp(at.to_unix() * 1000), "28 thg 12 năm 2026 lúc 14:05");
            assert_eq!(long_day(&at), "Thứ Hai, ngày 28 tháng 12 năm 2026");
        });
    }
}
