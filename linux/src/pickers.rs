//! The two popovers taken from the Mac app: the project icon picker (`IconPicker.swift`) and the
//! theme editor (`ThemeEditor.swift`). Both apply every change at once and stay open over it.

use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{cairo, gdk, gio, glib};
use gtk4 as gtk;
use openboard_core::{Project, ThemeMode};

use crate::icons;
use crate::l10n::{self, tr};
use crate::ui::{self, Glyph, Hsb, Rgb};

/// A popover beside `anchor`. Its parent is the window's content, not the anchor: the page under it
/// is rebuilt after each change, and the popover has to outlive that.
fn popover(anchor: &impl IsA<gtk::Widget>, side: gtk::PositionType, child: &impl IsA<gtk::Widget>) -> gtk::Popover {
    let pop = gtk::Popover::new();
    pop.set_child(Some(child));
    // GTK mirrors the layout, but not the side a popover opens on.
    pop.set_position(match side {
        gtk::PositionType::Right if l10n::is_right_to_left() => gtk::PositionType::Left,
        side => side,
    });
    let content = anchor.root().and_downcast::<gtk::Window>().and_then(|window| window.child());
    if let Some(content) = content
        && let Some(bounds) = anchor.compute_bounds(&content)
    {
        pop.set_parent(&content);
        let (x, y, w, h) = (bounds.x() as i32, bounds.y() as i32, bounds.width() as i32, bounds.height() as i32);
        pop.set_pointing_to(Some(&gdk::Rectangle::new(x, y, w.max(1), h.max(1))));
    }
    pop.connect_closed(|pop| {
        let pop = pop.clone();
        glib::idle_add_local_once(move || pop.unparent());
    });
    pop
}

// ---- icon picker ----

/// Shows other items in a grid.
type Show = Rc<dyn Fn(&[&str])>;

struct Emoji {
    text: String,
    /// The name and keywords, lowercased, for search.
    words: String,
    /// The place of its category in `categories`.
    category: usize,
}

/// The category bar, in the Mac app's order: name, icon, and the groups of GTK's emoji data in it.
fn categories() -> [(&'static str, &'static str, &'static [u32]); 8] {
    [
        (tr!("Smileys & People"), "face.smiling", &[0, 1]),
        (tr!("Animals & Nature"), "sun.max.fill", &[3]),
        (tr!("Food & Drink"), "cup.and.saucer.fill", &[4]),
        (tr!("Activity"), "medal", &[6]),
        (tr!("Travel & Places"), "car.fill", &[5]),
        (tr!("Objects"), "gift.fill", &[7]),
        (tr!("Symbols"), "heart.fill", &[8]),
        (tr!("Flags"), "flag.fill", &[9]),
    ]
}

/// Every emoji, category after category, from the data GTK carries for its own emoji chooser: no
/// table of ours to keep up with Unicode. Empty if a later GTK changes the data's shape.
fn emoji_catalog() -> Vec<Emoji> {
    let Ok(bytes) = gio::resources_lookup_data("/org/gtk/libgtk/emoji/en.data", gio::ResourceLookupFlags::NONE) else {
        return Vec::new();
    };
    let Ok(shape) = glib::VariantType::new("a(aussasu)") else { return Vec::new() };
    let data = glib::Variant::from_bytes_with_type(&bytes, &shape);
    if !data.is_normal_form() {
        return Vec::new();
    }
    let categories = categories();
    let mut all: Vec<Emoji> = data
        .iter()
        .filter_map(|entry| {
            let codes: Vec<u32> = entry.child_value(0).get()?;
            let name: String = entry.child_value(1).get()?;
            let keywords: Vec<String> = entry.child_value(3).get()?;
            let group: u32 = entry.child_value(4).get()?;
            let category = categories.iter().position(|(_, _, groups)| groups.contains(&group))?;
            // A zero marks where a skin tone would go; without it the emoji is the plain one.
            let text: String =
                codes.iter().filter(|code| **code != 0).filter_map(|code| char::from_u32(*code)).collect();
            Some(Emoji { text, words: format!("{name} {}", keywords.join(" ")).to_lowercase(), category })
        })
        .collect();
    all.sort_by_key(|emoji| emoji.category);
    all
}

/// A grid of picks, eight a row; only the rows in view have widgets. Returns it with a function
/// that shows other items. A click on a cell runs `pick`.
fn grid(cell: fn(&str) -> gtk::Widget, current: Rc<RefCell<String>>, pick: Rc<dyn Fn(&str)>) -> (gtk::GridView, Show) {
    let selection = gtk::SingleSelection::new(None::<gtk::StringList>);
    selection.set_autoselect(false);
    selection.set_can_unselect(true);
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let text = item.item().and_downcast::<gtk::StringObject>().map(|s| s.string()).unwrap_or_default();
        item.set_child(Some(&cell(&text)));
    });
    let view = gtk::GridView::new(Some(selection.clone()), Some(factory));
    view.set_min_columns(8);
    view.set_max_columns(8);
    view.add_css_class("ob-grid");

    // Showing other items moves the selection too; only a click is a pick.
    let quiet = Rc::new(Cell::new(false));
    let silenced = quiet.clone();
    selection.connect_selected_item_notify(move |selection| {
        if silenced.get() {
            return;
        }
        if let Some(picked) = selection.selected_item().and_downcast::<gtk::StringObject>() {
            pick(&picked.string());
        }
    });
    let show: Show = Rc::new(move |items: &[&str]| {
        quiet.set(true);
        selection.set_model(Some(&gtk::StringList::new(items)));
        let at = items.iter().position(|item| *item == current.borrow().as_str());
        selection.set_selected(at.map(|at| at as u32).unwrap_or(gtk::INVALID_LIST_POSITION));
        quiet.set(false);
    });
    (view, show)
}

fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(child).build()
}

/// A project's icon, picked like a space icon in Arc: Emoji or Icon, and a trash button that clears
/// it. `pick` gets an emoji, an SF Symbol name, or nothing.
pub fn icon_picker(anchor: &impl IsA<gtk::Widget>, side: gtk::PositionType, icon: &str, pick: impl Fn(&str) + 'static) {
    let current = Rc::new(RefCell::new(icon.to_string()));
    let (held, pick) = (current.clone(), Rc::new(pick));
    let pick: Rc<dyn Fn(&str)> = Rc::new(move |icon: &str| {
        if *held.borrow() != icon {
            held.replace(icon.to_string());
            pick(icon);
        }
    });

    let body = ui::vbox(10);
    body.set_size_request(280, 330);
    body.set_margin_top(6);
    body.set_margin_bottom(6);
    body.set_margin_start(6);
    body.set_margin_end(6);

    let emoji = emoji_catalog();
    let (emoji_view, show_emoji) = grid(
        |text| {
            let label = gtk::Label::new(Some(text));
            label.add_css_class("ob-emoji");
            label.upcast()
        },
        current.clone(),
        pick.clone(),
    );
    let all: Rc<Vec<Emoji>> = Rc::new(emoji);
    let texts: Vec<&str> = all.iter().map(|e| e.text.as_str()).collect();
    show_emoji(&texts);
    let (symbol_view, show_symbols) =
        grid(|name| ui::glyph(Glyph::Symbol(ui::symbol(name)), 20).upcast(), current.clone(), pick.clone());
    let names: Vec<&str> = icons::SYMBOLS[..icons::PICKER].iter().map(|(name, _)| *name).collect();
    show_symbols(&names);

    // Emoji: search, the grid, and the categories, which jump to their first emoji.
    let emoji_tab = ui::vbox(8);
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some(tr!("Search")));
    search.add_css_class("ob-search");
    emoji_tab.append(&search);
    let emoji_scroll = scrolled(&emoji_view);
    emoji_tab.append(&emoji_scroll);
    emoji_tab.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let (catalog, show) = (all.clone(), show_emoji.clone());
    search.connect_search_changed(move |search| {
        let query = search.text().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let found: Vec<&str> =
            catalog.iter().filter(|e| words.iter().all(|w| e.words.contains(w))).map(|e| e.text.as_str()).collect();
        show(&found);
    });
    let jumps = ui::hbox(0);
    jumps.set_homogeneous(true);
    for (index, (name, symbol, _)) in categories().iter().enumerate() {
        let (catalog, search, scroll) = (all.clone(), search.clone(), emoji_scroll.clone());
        let jump = ui::button(&ui::glyph(Glyph::Symbol(ui::symbol(symbol)), 16), "bare dim", name, move || {
            search.set_text("");
            let first = catalog.iter().position(|e| e.category == index).unwrap_or(0);
            let (row, rows) = ((first / 8) as f64, catalog.len().div_ceil(8).max(1) as f64);
            // After the grid has every emoji again and has measured itself.
            let scroll = scroll.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || {
                let adjustment = scroll.vadjustment();
                adjustment.set_value(adjustment.upper() * row / rows);
            });
        });
        jumps.append(&jump);
    }
    emoji_tab.append(&jumps);

    let stack = gtk::Stack::new();
    stack.add_named(&emoji_tab, Some("emoji"));
    stack.add_named(&scrolled(&symbol_view), Some("icon"));
    stack.set_vexpand(true);

    // Emoji and Icon on a capsule, the chosen one on the accent; the trash beside them.
    let head = ui::hbox(8);
    head.set_halign(gtk::Align::Center);
    let tabs = ui::hbox(0);
    tabs.add_css_class("ob-tabs");
    tabs.set_homogeneous(true);
    tabs.set_size_request(150, -1);
    let buttons: Vec<gtk::Button> = ["Emoji", tr!("Icon")].iter().map(|title| gtk::Button::with_label(title)).collect();
    let choose = {
        let (stack, buttons) = (stack.clone(), buttons.clone());
        Rc::new(move |tab: usize| {
            stack.set_visible_child_name(["emoji", "icon"][tab]);
            for (index, button) in buttons.iter().enumerate() {
                if index == tab { button.add_css_class("ob-on") } else { button.remove_css_class("ob-on") }
            }
        })
    };
    for (index, button) in buttons.iter().enumerate() {
        let choose = choose.clone();
        button.connect_clicked(move |_| choose(index));
        tabs.append(button);
    }
    head.append(&tabs);
    let (clear, emoji_shown, symbols_shown, catalog) = (pick.clone(), show_emoji, show_symbols, all.clone());
    head.append(&ui::button(
        &ui::glyph(Glyph::Symbol(ui::symbol("trash")), 14),
        "bare round",
        tr!("Remove the icon"),
        move || {
            clear("");
            // Shown again so neither grid keeps a highlight.
            emoji_shown(&catalog.iter().map(|e| e.text.as_str()).collect::<Vec<_>>());
            symbols_shown(&icons::SYMBOLS[..icons::PICKER].iter().map(|(name, _)| *name).collect::<Vec<_>>());
        },
    ));
    body.append(&head);
    body.append(&stack);
    choose(if ui::is_emoji(icon) { 0 } else { 1 });
    popover(anchor, side, &body).popup();
}

// ---- theme editor ----

/// The preset colors, nine at a time: vivid, pastel, and neutral.
const PRESETS: [&[&str]; 3] = [
    &["#E5484D", "#F76B15", "#FFC53D", "#46A758", "#12A594", "#0090FF", "#3E63DD", "#8E4EC6", "#D6409F"],
    &["#F4C2C2", "#F8D5B5", "#F6E7A8", "#C8E6C0", "#B8E3DC", "#BBD8F2", "#C9C8F2", "#DCC6EE", "#F1C4DD"],
    &["#FFFFFF", "#E4E4E4", "#C4C4C4", "#9C9C9C", "#747474", "#4E4E4E", "#2C2C2C", "#000000"],
];
fn page_names() -> [&'static str; 3] {
    [tr!("Vivid"), tr!("Pastel"), tr!("Neutral")]
}

struct Draft {
    project: Project,
    /// The theme colors as the field's handles; the first is the big one.
    handles: Vec<Hsb>,
    selected: usize,
    page: usize,
}

/// The field's center and the radius at which a color is fully saturated.
fn field_frame(w: f64, h: f64) -> (f64, f64, f64) {
    (w / 2.0, h / 2.0, w.min(h) / 2.0 - 18.0)
}

/// The angle around the center picks the hue, the distance from it the saturation.
fn hue_and_saturation(x: f64, y: f64, (cx, cy, radius): (f64, f64, f64)) -> (f64, f64) {
    let (dx, dy) = (x - cx, cy - y);
    (dy.atan2(dx).rem_euclid(2.0 * PI) / (2.0 * PI), (dx.hypot(dy) / radius).min(1.0))
}

fn handle_point(handle: Hsb, (cx, cy, radius): (f64, f64, f64)) -> (f64, f64) {
    let (angle, distance) = (handle.0 * 2.0 * PI, handle.1 * radius);
    (cx + angle.cos() * distance, cy - angle.sin() * distance)
}

/// Moves handle `index` to a point of the field. The big handle turns the whole set, so the colors
/// stay in harmony; the small ones move alone.
fn move_handle(handles: &mut [Hsb], index: usize, hue: f64, saturation: f64) {
    if index > 0 {
        if let Some(handle) = handles.get_mut(index) {
            (handle.0, handle.1) = (hue, saturation);
        }
        return;
    }
    let Some(&first) = handles.first() else { return };
    let (turn, reach) = (hue - first.0, saturation - first.1);
    for (at, handle) in handles.iter_mut().enumerate() {
        *handle = if at == 0 {
            Hsb(hue, saturation, handle.2)
        } else {
            Hsb((handle.0 + turn).rem_euclid(1.0), (handle.1 + reach).clamp(0.0, 1.0), handle.2)
        };
    }
}

/// Moves the first handle to `swatch` and turns the others with it, keeping their spacing. A neutral
/// swatch makes every handle that gray.
fn recolor(handles: &mut [Hsb], swatch: Hsb) {
    let Some(&first) = handles.first() else { return };
    for handle in handles.iter_mut() {
        *handle = if swatch.1 < 0.05 {
            Hsb(handle.0, 0.0, swatch.2)
        } else {
            Hsb(
                (swatch.0 + handle.0 - first.0).rem_euclid(1.0),
                (swatch.1 + handle.1 - first.1).clamp(0.15, 1.0),
                swatch.2,
            )
        };
    }
    handles[0] = swatch;
}

/// A drawing area that reports where a press or drag is, in its own coordinates.
fn dragged(area: &gtk::DrawingArea, f: impl Fn(f64, f64, bool) + 'static) {
    let drag = gtk::GestureDrag::new();
    let f = Rc::new(f);
    let begin = f.clone();
    drag.connect_drag_begin(move |_, x, y| begin(x, y, true));
    drag.connect_drag_update(move |drag, dx, dy| {
        if let Some((x, y)) = drag.start_point() {
            f(x + dx, y + dy, false);
        }
    });
    area.add_controller(drag);
}

fn source(cr: &cairo::Context, color: gdk::RGBA, alpha: f64) {
    cr.set_source_rgba(color.red() as f64, color.green() as f64, color.blue() as f64, alpha);
}

/// A white knob with a soft shadow under it.
fn knob(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64) {
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.22);
    ui::rrect(cr, x - 1.0, y, w + 2.0, h + 2.0, w / 2.0 + 1.0);
    let _ = cr.fill();
    cr.set_source_rgb(1.0, 1.0, 1.0);
    ui::rrect(cr, x, y, w, h, w / 2.0);
    let _ = cr.fill();
}

/// A preset color as a 24 px disc, ringed when it is the current one; `None` is the dashed ring
/// that turns the tint off.
fn swatch(color: Option<Rgb>, current: bool) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_width(30);
    area.set_content_height(30);
    area.set_draw_func(move |area, cr, _, _| {
        let fg = area.color();
        ui::circle(cr, 15.0, 15.0, 11.5);
        match color {
            Some(color) => {
                cr.set_source_rgb(color.0, color.1, color.2);
                let _ = cr.fill_preserve();
                source(cr, fg, 0.15);
                cr.set_line_width(1.0);
            }
            None => {
                source(cr, fg, 0.6);
                cr.set_line_width(1.5);
                cr.set_dash(&[3.0, 2.0], 0.0);
            }
        }
        let _ = cr.stroke();
        if current {
            cr.set_dash(&[], 0.0);
            source(cr, fg, 0.8);
            cr.set_line_width(2.0);
            ui::circle(cr, 15.0, 15.0, 14.0);
            let _ = cr.stroke();
        }
    });
    area
}

/// The Arc-style theme editor beside `anchor`: Auto, Light, or Dark sidebar; a field where up to
/// three color handles are dragged; preset colors; how solid the theme is (the wave); grain (the
/// dial). `changed` runs on every change, for a live preview, and `closed` once: with the result, or
/// with nothing when nothing was changed.
pub fn theme_editor(
    anchor: &impl IsA<gtk::Widget>,
    side: gtk::PositionType,
    project: Project,
    changed: impl Fn(&Project) + 'static,
    closed: impl Fn(Option<&Project>) + 'static,
) {
    let handles = ui::theme_colors(&project).into_iter().take(3).map(Hsb::of).collect();
    let draft = Rc::new(RefCell::new(Draft { project, handles, selected: 0, page: 0 }));
    // What runs after every change. It is set once the widgets it redraws exist, and they call it.
    let update: Rc<RefCell<Rc<dyn Fn()>>> = Rc::new(RefCell::new(Rc::new(|| {})));
    let run: Rc<dyn Fn()> = {
        let update = update.clone();
        Rc::new(move || {
            let update = update.borrow().clone();
            update();
        })
    };

    let body = ui::vbox(14);
    body.set_size_request(312, -1);
    body.set_margin_top(6);
    body.set_margin_bottom(6);
    body.set_margin_start(6);
    body.set_margin_end(6);

    let panel = ui::vbox(0);
    panel.add_css_class("ob-field");
    let modes = ui::hbox(14);
    modes.set_halign(gtk::Align::Center);
    modes.set_margin_top(12);
    let choices = [
        (ThemeMode::Auto, "sparkles", tr!("Follow the system")),
        (ThemeMode::Light, "sun.max.fill", tr!("Light sidebar")),
        (ThemeMode::Dark, "moon.stars", tr!("Dark sidebar")),
    ];
    let mode_buttons: Vec<(ThemeMode, gtk::Button)> = choices
        .into_iter()
        .map(|(mode, symbol, tip)| {
            let (d, run) = (draft.clone(), run.clone());
            let button = ui::button(&ui::glyph(Glyph::Symbol(ui::symbol(symbol)), 18), "bare mode", tip, move || {
                d.borrow_mut().project.theme_mode = mode;
                run();
            });
            modes.append(&button);
            (mode, button)
        })
        .collect();
    panel.append(&modes);

    // The dotted field: each dot shows the color under it, faintly.
    let field = gtk::DrawingArea::new();
    field.set_content_height(230);
    field.set_hexpand(true);
    let d = draft.clone();
    field.set_draw_func(move |_, cr, w, h| {
        let (d, frame) = (d.borrow(), field_frame(w as f64, h as f64));
        let mut y = 5.5;
        while y < h as f64 {
            let mut x = 5.5;
            while x < w as f64 {
                let (hue, saturation) = hue_and_saturation(x, y, frame);
                let color = Hsb(hue, saturation, 0.9).rgb();
                cr.set_source_rgba(color.0, color.1, color.2, 0.55);
                ui::circle(cr, x, y, 1.0);
                let _ = cr.fill();
                x += 11.0;
            }
            y += 11.0;
        }
        for (index, handle) in d.handles.iter().enumerate() {
            let ((x, y), color) = (handle_point(*handle, frame), handle.rgb());
            let radius = if index == 0 { 21.0 } else { 15.0 };
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.25);
            ui::circle(cr, x, y + 1.0, radius + if index == d.selected { 2.0 } else { 1.0 });
            let _ = cr.fill();
            cr.set_source_rgb(1.0, 1.0, 1.0);
            ui::circle(cr, x, y, radius);
            let _ = cr.fill();
            cr.set_source_rgb(color.0, color.1, color.2);
            ui::circle(cr, x, y, radius - if index == d.selected { 5.0 } else { 3.0 });
            let _ = cr.fill();
        }
    });
    let (d, run_drag, area, dragging) = (draft.clone(), run.clone(), field.clone(), Cell::new(0));
    dragged(&field, move |x, y, began| {
        let frame = field_frame(area.width() as f64, area.height() as f64);
        {
            let mut d = d.borrow_mut();
            if began {
                // The handle under the pointer, or the selected one from anywhere else.
                let near = |handle: &Hsb| {
                    let (hx, hy) = handle_point(*handle, frame);
                    (hx - x).hypot(hy - y)
                };
                let nearest = (0..d.handles.len()).filter(|i| near(&d.handles[*i]) < 28.0);
                let nearest = nearest.min_by(|a, b| near(&d.handles[*a]).total_cmp(&near(&d.handles[*b])));
                d.selected = nearest.unwrap_or(d.selected);
                dragging.set(d.selected);
            }
            let (hue, saturation) = hue_and_saturation(x, y, frame);
            move_handle(&mut d.handles, dragging.get(), hue, saturation);
        }
        run_drag();
    });
    panel.append(&field);

    let counts = ui::hbox(36);
    counts.set_halign(gtk::Align::Center);
    counts.set_margin_bottom(10);
    let (d, run_less) = (draft.clone(), run.clone());
    let less = ui::button(&ui::icon("minus"), "bare", tr!("Remove the selected color"), move || {
        {
            let mut d = d.borrow_mut();
            if d.handles.len() > 1 {
                let at = d.selected.min(d.handles.len() - 1);
                d.handles.remove(at);
                d.selected = d.selected.min(d.handles.len() - 1);
            }
        }
        run_less();
    });
    let (d, run_more) = (draft.clone(), run.clone());
    let more = ui::button(&ui::icon("plus"), "bare", tr!("Add a color (up to three)"), move || {
        {
            let mut d = d.borrow_mut();
            if let Some(&last) = d.handles.last()
                && d.handles.len() < 3
            {
                d.handles.push(Hsb((last.0 + 0.18).rem_euclid(1.0), last.1.max(0.35), last.2));
                d.selected = d.handles.len() - 1;
            }
        }
        run_more();
    });
    counts.append(&less);
    counts.append(&more);
    panel.append(&counts);
    body.append(&panel);

    let swatches = ui::hbox(2);
    swatches.set_halign(gtk::Align::Center);
    let dots = ui::hbox(5);
    dots.set_halign(gtk::Align::Center);
    let presets = ui::vbox(6);
    presets.append(&swatches);
    presets.append(&dots);
    body.append(&presets);

    // The wave: how solid the theme is. Flat at none; the stronger, the taller.
    let wave = gtk::DrawingArea::new();
    wave.set_content_height(56);
    wave.set_hexpand(true);
    wave.set_tooltip_text(Some(tr!("How strong the theme is: faint on the left, solid on the right")));
    let d = draft.clone();
    wave.set_draw_func(move |area, cr, w, h| {
        let (fg, w, mid) = (area.color(), w as f64, h as f64 / 2.0);
        let value = d.borrow().project.theme_intensity.clamp(0, 100) as f64 / 100.0;
        let x = (w - 22.0) * value + 11.0;
        source(cr, fg, 0.1);
        ui::rrect(cr, 0.0, mid - 15.0, w, 30.0, 15.0);
        let _ = cr.fill();
        cr.set_line_width(3.5);
        cr.set_line_cap(cairo::LineCap::Round);
        for (alpha, until) in [(0.3, w), (0.65, x)] {
            let _ = cr.save();
            cr.rectangle(0.0, 0.0, until, h as f64);
            cr.clip();
            let mut at = 12.0;
            cr.move_to(at, mid);
            while at <= w - 12.0 {
                cr.line_to(at, mid + ((at - 12.0) / 26.0 * 2.0 * PI).sin() * 11.0 * value);
                at += 1.0;
            }
            source(cr, fg, alpha);
            let _ = cr.stroke();
            let _ = cr.restore();
        }
        knob(cr, x - 11.0, mid - 25.0, 22.0, 50.0);
    });
    let (d, run_wave, area) = (draft.clone(), run.clone(), wave.clone());
    dragged(&wave, move |x, _, _| {
        let travel = (area.width() as f64 - 22.0).max(1.0);
        d.borrow_mut().project.theme_intensity = (((x - 11.0) / travel).clamp(0.0, 1.0) * 100.0).round() as i64;
        run_wave();
    });

    // The dial: grain. Dots up to the indicator light up.
    let dial = gtk::DrawingArea::new();
    dial.set_content_width(76);
    dial.set_content_height(76);
    dial.set_valign(gtk::Align::Center);
    dial.set_tooltip_text(Some(tr!("Grain")));
    let d = draft.clone();
    dial.set_draw_func(move |area, cr, _, _| {
        let fg = area.color();
        let angle = (d.borrow().project.theme_grain.clamp(0, 100) as f64 / 50.0 - 1.0) * 150.0;
        for dot in 0..24 {
            let at = dot as f64 / 24.0 * 360.0 - 180.0;
            source(cr, fg, if at >= -150.0 && at <= angle { 0.7 } else { 0.25 });
            ui::circle(cr, 38.0 + at.to_radians().sin() * 35.0, 38.0 - at.to_radians().cos() * 35.0, 2.0);
            let _ = cr.fill();
        }
        source(cr, fg, 0.5);
        cr.set_line_width(1.0);
        ui::circle(cr, 38.0, 38.0, 21.0);
        let _ = cr.stroke();
        cr.translate(38.0, 38.0);
        cr.rotate(angle.to_radians());
        knob(cr, -3.5, -38.0, 7.0, 16.0);
    });
    let (d, run_dial) = (draft.clone(), run.clone());
    dragged(&dial, move |x, y, _| {
        let degrees = (x - 38.0).atan2(38.0 - y).to_degrees().clamp(-150.0, 150.0);
        d.borrow_mut().project.theme_grain = ((degrees / 150.0 + 1.0) * 50.0).round() as i64;
        run_dial();
    });
    let sliders = ui::hbox(18);
    sliders.append(&wave);
    sliders.append(&dial);
    body.append(&sliders);

    let changed = Rc::new(changed);
    let (d, run_swatch) = (draft.clone(), run.clone());
    update.replace(Rc::new(move || {
        let project = {
            let mut d = d.borrow_mut();
            d.project.theme_colors = d.handles.iter().map(|handle| handle.rgb().css()).collect();
            d.project.clone()
        };
        for (mode, button) in &mode_buttons {
            if *mode == project.theme_mode { button.add_css_class("ob-on") } else { button.remove_css_class("ob-on") }
        }
        less.set_sensitive(project.theme_colors.len() > 1);
        more.set_sensitive(project.theme_colors.len() < 3);
        for area in [&field, &wave, &dial] {
            area.queue_draw();
        }

        // The presets of this page between two arrows; the neutral page starts with No color.
        let (page, off) = (d.borrow().page, project.theme_intensity == 0);
        ui::clear(&swatches);
        ui::clear(&dots);
        let turn = |icon: &'static str, tip: &str, to: Option<usize>| {
            let (d, run) = (d.clone(), run_swatch.clone());
            let button = ui::button(&ui::icon(icon), "bare", tip, move || {
                if let Some(to) = to {
                    d.borrow_mut().page = to;
                    run();
                }
            });
            button.set_sensitive(to.is_some());
            button
        };
        swatches.append(&turn("back", tr!("Previous colors"), page.checked_sub(1)));
        if page == PRESETS.len() - 1 {
            let (d, run) = (d.clone(), run_swatch.clone());
            swatches.append(&ui::button(&swatch(None, off), "bare", tr!("No color"), move || {
                d.borrow_mut().project.theme_intensity = 0;
                run();
            }));
        }
        let first = project.theme_colors.first().cloned().unwrap_or_default();
        for hex in PRESETS[page] {
            let Some(color) = Rgb::hex(hex) else { continue };
            let (d, run) = (d.clone(), run_swatch.clone());
            swatches.append(&ui::button(&swatch(Some(color), !off && first == *hex), "bare", hex, move || {
                {
                    let mut d = d.borrow_mut();
                    if d.project.theme_intensity == 0 {
                        d.project.theme_intensity = 50;
                    }
                    recolor(&mut d.handles, Hsb::of(color));
                }
                run();
            }));
        }
        swatches.append(&turn("chevron", tr!("More colors"), Some(page + 1).filter(|to| *to < PRESETS.len())));
        for (index, name) in page_names().iter().enumerate() {
            let dot = ui::hbox(0);
            dot.add_css_class("ob-page-dot");
            if index == page {
                dot.add_css_class("ob-on");
            }
            dot.set_tooltip_text(Some(name));
            dots.append(&dot);
        }
        changed(&project);
    }));
    run();
    // As it opened: the colors are written as the handles have them, which is not yet a change.
    let opened = draft.borrow().project.clone();

    let pop = popover(anchor, side, &body);
    pop.connect_closed(move |_| {
        // The update holds the widgets and they hold it: let go, or the editor stays in memory.
        update.replace(Rc::new(|| {}));
        let project = draft.borrow().project.clone();
        closed(Some(&project).filter(|project| **project != opened));
    });
    pop.popup();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hexes(handles: &[Hsb]) -> Vec<String> {
        handles.iter().map(|handle| handle.rgb().css()).collect()
    }

    #[test]
    fn a_point_of_the_field_and_its_color_agree() {
        let frame = field_frame(312.0, 230.0);
        for handle in [Hsb(0.0, 1.0, 0.9), Hsb(0.3, 0.5, 0.9), Hsb(0.75, 0.2, 0.9)] {
            let (x, y) = handle_point(handle, frame);
            let (hue, saturation) = hue_and_saturation(x, y, frame);
            assert!((hue - handle.0).abs() < 1e-9 && (saturation - handle.1).abs() < 1e-9);
        }
        // Past the edge the color is fully saturated, not more.
        assert_eq!(hue_and_saturation(10_000.0, 115.0, frame).1, 1.0);
    }

    #[test]
    fn the_big_handle_turns_the_set_and_a_small_one_moves_alone() {
        let mut handles = vec![Hsb(0.1, 0.5, 0.9), Hsb(0.3, 0.6, 0.8)];
        move_handle(&mut handles, 0, 0.9, 0.7);
        assert!((handles[1].0 - 0.1).abs() < 1e-9 && (handles[1].1 - 0.8).abs() < 1e-9 && handles[1].2 == 0.8);
        move_handle(&mut handles, 1, 0.5, 0.2);
        assert!(handles[0] == Hsb(0.9, 0.7, 0.9) && handles[1] == Hsb(0.5, 0.2, 0.8));
    }

    #[test]
    fn a_swatch_recolors_every_handle_and_keeps_their_spacing() {
        let blue = Hsb::of(Rgb::hex("#0090FF").unwrap());
        let mut handles = vec![Hsb(0.0, 0.8, 0.9), Hsb(0.25, 0.8, 0.9)];
        recolor(&mut handles, blue);
        assert_eq!(hexes(&handles)[0], "#0090FF");
        assert!((handles[1].0 - (blue.0 + 0.25)).abs() < 1e-9);
        // A gray swatch makes every handle that gray.
        recolor(&mut handles, Hsb::of(Rgb::hex("#747474").unwrap()));
        assert_eq!(hexes(&handles), ["#747474", "#747474"]);
    }
}
