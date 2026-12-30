//! The sidebar: one project at a time, its tabs, pins, modules, and labels, and the projects along
//! the bottom.

use gtk::prelude::*;
use gtk4 as gtk;
use openboard_core::PinKind;

use crate::l10n::tr;
use crate::ui::{self, Glyph};
use crate::{A, Filter, View, dialogs};

fn row(icon: &impl IsA<gtk::Widget>, text: &str, trailing: &str, selected: bool, f: impl Fn() + 'static) -> gtk::Box {
    let row = ui::tab_stop(gtk::Orientation::Horizontal, 10);
    row.add_css_class("ob-row");
    if selected {
        row.add_css_class("ob-sel");
    }
    row.append(icon);
    let label = ui::lbl(text, "");
    label.set_hexpand(true);
    row.append(&label);
    if !trailing.is_empty() {
        row.append(&ui::lbl(trailing, "dim small"));
    }
    ui::on_click(&row, f);
    row
}

pub fn build(app: &A) {
    let bar = &app.sidebar;
    ui::clear(bar);
    let s = app.st.borrow();

    // Window buttons and the app name; dragging here moves the window.
    let top = ui::vbox(6);
    let controls = ui::hbox(0);
    controls.set_height_request(26);
    let lights = gtk::WindowControls::new(gtk::PackType::Start);
    lights.add_css_class("ob-lights");
    lights.set_valign(gtk::Align::Center);
    controls.append(&lights);
    top.append(&controls);
    let brand = ui::hbox(8);
    brand.set_margin_start(8);
    brand.set_margin_bottom(8);
    // The app icon chosen in Settings, as the Mac app shows its own.
    match crate::assets::icon_texture(&s.icon) {
        Some(texture) => {
            let logo = gtk::Image::from_paintable(Some(&texture));
            logo.set_pixel_size(20);
            logo.add_css_class("ob-logo");
            brand.append(&logo);
        }
        None => brand.append(&ui::icon("kanban")),
    }
    brand.append(&ui::lbl("OpenBoard", "brand"));
    top.append(&brand);
    let handle = gtk::WindowHandle::new();
    handle.set_child(Some(&top));
    bar.append(&handle);

    let a = app.clone();
    bar.append(&row(&ui::icon("compose"), tr!("New work item" as "sidebar"), "Ctrl N", false, move || {
        dialogs::new_task(&a, None)
    }));
    let a = app.clone();
    bar.append(&row(&ui::icon("search"), tr!("Search"), "Ctrl K", false, move || dialogs::palette(&a)));

    let list = ui::vbox(1);
    list.set_margin_top(10);
    let tabs = [
        (View::Home, "home", tr!("Home")),
        (View::Overview, "grid", tr!("Overview")),
        (View::Items, "layers", tr!("Work items")),
        (View::Modules, "cube", tr!("Modules")),
        (View::Labels, "tag", tr!("Labels")),
    ];
    // A module or label row below is the selected one when the filter is just that row.
    let shortcut = s.modules.iter().any(|m| s.filter == Filter::module(&m.id))
        || s.labels.iter().any(|l| s.filter == Filter::label(&l.id));
    for (view, icon, title) in tabs {
        if view != View::Home && s.pid.is_empty() {
            continue;
        }
        let a = app.clone();
        let tab = row(&ui::icon(icon), title, "", s.view == view && !shortcut, move || a.go(view));
        if view == View::Home {
            tab.set_margin_bottom(10);
        }
        list.append(&tab);
    }

    if !s.pins.is_empty() {
        list.append(&ui::lbl(tr!("Pinned"), "section"));
    }
    for (at, pin) in s.pins.iter().enumerate() {
        let pin_row = match pin.kind {
            PinKind::Task => {
                let Some(task) = s.tasks.iter().find(|t| t.id == pin.item_id) else { continue };
                let key = s.projects.iter().find(|p| p.id == s.pid).map(|p| p.key.clone()).unwrap_or_default();
                let (a, id) = (app.clone(), task.id.clone());
                let selected = s.selected.as_ref() == Some(&task.id);
                row(
                    &ui::glyph(Glyph::Kind(task.kind), 16),
                    &task.title,
                    &format!("{key}-{}", task.number),
                    selected,
                    move || {
                        a.st.borrow_mut().view = View::Items;
                        a.select(Some(id.clone()));
                    },
                )
            }
            PinKind::Module => {
                let Some(module) = s.modules.iter().find(|m| m.id == pin.item_id) else { continue };
                let (a, id) = (app.clone(), module.id.clone());
                row(&ui::icon("cube"), &module.name, "", false, move || a.show_items(Filter::module(&id)))
            }
            // Cycles were removed from the app; the core still stores them.
            PinKind::Cycle => continue,
        };
        let (a, pin, last, target) = (app.clone(), pin.clone(), s.pins.len() - 1, pin_row.clone());
        ui::on_right_click(&pin_row, move |x, y| {
            let mut items = Vec::new();
            for (title, to) in [(tr!("Move up"), at.wrapping_sub(1)), (tr!("Move down"), at + 1)] {
                if to <= last {
                    let (a, id) = (a.clone(), pin.id.clone());
                    items.push(ui::item(title, move || {
                        a.act(a.store.move_pin(id.clone(), to as u32));
                    }));
                }
            }
            let (a, pin) = (a.clone(), pin.clone());
            items.push(ui::item(tr!("Unpin"), move || a.toggle_pin(pin.kind, &pin.item_id, true)));
            ui::context_menu(&target, x, y, items);
        });
        list.append(&pin_row);
    }

    if !s.modules.is_empty() {
        list.append(&ui::lbl(tr!("Modules"), "section"));
    }
    for module in &s.modules {
        let (a, id) = (app.clone(), module.id.clone());
        let selected = s.filter == Filter::module(&module.id);
        let module_row = row(&ui::icon("cube"), &module.name, "", selected, move || a.show_items(Filter::module(&id)));
        let (a, id, target) = (app.clone(), module.id.clone(), module_row.clone());
        let pinned = s.pins.iter().any(|p| p.kind == PinKind::Module && p.item_id == module.id);
        ui::on_right_click(&module_row, move |x, y| {
            let (a, id) = (a.clone(), id.clone());
            let pin = ui::item(if pinned { tr!("Unpin") } else { tr!("Pin") }, move || {
                a.toggle_pin(PinKind::Module, &id, pinned)
            });
            ui::context_menu(&target, x, y, vec![pin]);
        });
        list.append(&module_row);
    }

    if !s.labels.is_empty() {
        list.append(&ui::lbl(tr!("Labels"), "section"));
    }
    for label in &s.labels {
        let (a, id) = (app.clone(), label.id.clone());
        let selected = s.filter == Filter::label(&label.id);
        list.append(&row(
            &ui::glyph(Glyph::Dot(ui::Rgb::token(&label.color)), 12),
            &label.name,
            "",
            selected,
            move || a.show_items(Filter::label(&id)),
        ));
    }

    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vadjustment(&app.adjustment("sidebar"))
        .vexpand(true)
        .child(&list)
        .build();
    bar.append(&scroller);

    // Settings, the projects, New Project.
    let bottom = ui::hbox(4);
    let a = app.clone();
    bottom.append(&ui::button(&ui::icon("gear"), "bare", tr!("Settings (Ctrl ,)"), move || dialogs::settings(&a)));
    bottom.append(&ui::spacer());
    for (index, project) in s.projects.iter().enumerate() {
        let (a, pid) = (app.clone(), project.id.clone());
        // Dots, as in Arc; the current project shows its icon, if it has one.
        let tile: gtk::Widget = if project.id == s.pid && !project.icon.is_empty() {
            ui::project_tile(project, 18)
        } else {
            ui::glyph(Glyph::Bullet, 18).upcast()
        };
        if project.id != s.pid {
            tile.set_opacity(0.45);
        }
        let tip = if index < 9 { format!("{} (Alt {})", project.name, index + 1) } else { project.name.clone() };
        let b = ui::button(&tile, "bare", &tip, move || a.open_project(&pid));
        let (a, p, target) = (app.clone(), project.clone(), b.clone());
        ui::on_right_click(&b, move |x, y| ui::context_menu(&target, x, y, dialogs::project_items(&a, &p)));
        bottom.append(&b);
    }
    bottom.append(&ui::spacer());
    let a = app.clone();
    bottom.append(&ui::button(&ui::icon("plus"), "bare", tr!("New project (Ctrl Shift N)"), move || {
        dialogs::edit_project(&a, None)
    }));
    bar.append(&bottom);
}
