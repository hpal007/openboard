//! Everything that opens over the window: prompts, the work item and project forms, Settings,
//! the Ctrl K bar, export, and import.

mod connector_settings;
pub(crate) mod links;

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use gtk4 as gtk;
use openboard_core::{ImportMode, NewProject, Project, TaskItem, TaskStatus, ThemeMode};

use crate::l10n::{self, LANGUAGES, plural, tr};
use crate::ui::{self, Glyph, Item, Rgb};
use crate::{A, View, pickers};

/// The accent colors of Settings, as in the Mac app.
const ACCENTS: [&str; 10] =
    ["system", "indigo", "blue", "purple", "pink", "red", "orange", "green", "teal", "graphite"];

/// What a row of the Ctrl K bar does.
type Run = Rc<dyn Fn()>;
/// A command of the Ctrl K bar: title, shortcut, action.
type Command = (&'static str, &'static str, fn(&A));

/// A modal window on the page colors; Escape closes it.
fn modal(app: &A, title: &str, width: i32) -> (gtk::Window, gtk::Box) {
    let window = gtk::Window::builder()
        .transient_for(&app.win)
        .modal(true)
        .title(title)
        .default_width(width)
        .resizable(false)
        .build();
    window.add_css_class("ob-dialog-ob");
    let body = ui::vbox(10);
    body.set_margin_top(16);
    body.set_margin_bottom(16);
    body.set_margin_start(16);
    body.set_margin_end(16);
    window.set_child(Some(&body));
    let keys = gtk::EventControllerKey::new();
    let weak = window.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape
            && let Some(window) = weak.upgrade()
        {
            window.close();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    window.add_controller(keys);
    (window, body)
}

fn field(title: &str, value: &impl IsA<gtk::Widget>) -> gtk::Box {
    let row = ui::hbox(10);
    let label = ui::lbl(title, "dim");
    // As wide as the longest title, so the values line up.
    label.set_width_chars(ui::widest(&[
        tr!("Accent"),
        tr!("App icon"),
        tr!("Appearance"),
        tr!("Data"),
        tr!("Due date"),
        tr!("Key"),
        tr!("Language"),
        tr!("Look"),
        tr!("Module"),
        tr!("Name"),
        tr!("Open"),
        tr!("Priority"),
        tr!("Status"),
        tr!("Type"),
    ]));
    row.append(&label);
    value.set_hexpand(true);
    row.append(value);
    row
}

/// Cancel and the main button, right-aligned.
fn buttons(window: &gtk::Window, action: &str, f: impl Fn() + 'static) -> gtk::Box {
    let row = ui::hbox(8);
    row.set_margin_top(6);
    row.append(&ui::spacer());
    let weak = window.downgrade();
    row.append(&ui::text_button(tr!("Cancel"), "pill", move || {
        if let Some(window) = weak.upgrade() {
            window.close();
        }
    }));
    row.append(&ui::text_button(action, "pill primary", f));
    row
}

pub fn confirm(app: &A, message: &str, detail: &str, action: &str, f: impl Fn() + 'static) {
    let dialog = gtk::AlertDialog::builder()
        .message(message)
        .detail(detail)
        .buttons([tr!("Cancel"), action])
        .cancel_button(0)
        .default_button(0)
        .modal(true)
        .build();
    dialog.choose(Some(&app.win), gio::Cancellable::NONE, move |choice| {
        if choice == Ok(1) {
            f();
        }
    });
}

/// Asks for one line of text; empty answers are dropped.
pub fn prompt(app: &A, title: &str, initial: &str, f: impl Fn(String) + 'static) {
    let (window, body) = modal(app, title, 360);
    let entry = gtk::Entry::new();
    entry.set_text(initial);
    body.append(&entry);
    let (weak, field) = (window.downgrade(), entry.clone());
    let submit = Rc::new(move || {
        let text = field.text().trim().to_string();
        if let Some(window) = weak.upgrade() {
            window.close();
        }
        if !text.is_empty() {
            f(text);
        }
    });
    let on_enter = submit.clone();
    entry.connect_activate(move |_| on_enter());
    body.append(&buttons(&window, "OK", move || submit()));
    window.present();
}

/// The New work item form. `lane` picks the lane; without one it is the first To Do lane.
pub fn new_task(app: &A, lane: Option<String>) {
    let (lanes, modules) = {
        let s = app.st.borrow();
        (s.lanes.clone(), s.modules.clone())
    };
    if lanes.is_empty() {
        app.error(tr!("Create a project first."));
        return;
    }
    let (window, body) = modal(app, tr!("New work item"), 520);
    let title = gtk::Entry::new();
    title.set_placeholder_text(Some(tr!("Title")));
    body.append(&title);
    let notes = gtk::TextView::new();
    let copy_code = crate::markdown::attach(&notes);
    copy_code.set_halign(gtk::Align::End);
    body.append(&copy_code);
    notes.set_wrap_mode(gtk::WrapMode::WordChar);
    notes.add_css_class("ob-notes");
    notes.set_size_request(-1, 110);
    body.append(&notes);

    let lane_at = lane
        .and_then(|id| lanes.iter().position(|l| l.id == id))
        .or_else(|| lanes.iter().position(|l| l.status == TaskStatus::Todo))
        .unwrap_or(0);
    let lane_names: Vec<&str> = lanes.iter().map(|l| l.name.as_str()).collect();
    let lane_menu = gtk::DropDown::from_strings(&lane_names);
    lane_menu.set_selected(lane_at as u32);
    body.append(&field(tr!("Status"), &lane_menu));
    let kinds: Vec<&str> = ui::KINDS.iter().map(|k| ui::kind_title(*k)).collect();
    let kind_menu = gtk::DropDown::from_strings(&kinds);
    body.append(&field(tr!("Type"), &kind_menu));
    let prios: Vec<&str> = ui::PRIOS.iter().map(|p| ui::prio_title(*p)).collect();
    let prio_menu = gtk::DropDown::from_strings(&prios);
    prio_menu.set_selected(ui::PRIOS.len() as u32 - 1);
    body.append(&field(tr!("Priority"), &prio_menu));
    let mut module_names = vec![tr!("None")];
    module_names.extend(modules.iter().map(|m| m.name.as_str()));
    let module_menu = gtk::DropDown::from_strings(&module_names);
    body.append(&field(tr!("Module"), &module_menu));
    let due = gtk::Entry::new();
    due.set_placeholder_text(Some(tr!("YYYY-MM-DD")));
    body.append(&field(tr!("Due date"), &due));

    let (a, weak, title_field) = (app.clone(), window.downgrade(), title.clone());
    let create = Rc::new(move || {
        let lane = &lanes[(lane_menu.selected() as usize).min(lanes.len() - 1)];
        let Some(created) = a.act(a.store.create_task(lane.id.clone(), title_field.text().to_string(), false)) else {
            return;
        };
        let buffer = notes.buffer();
        let due = due.text().trim().to_string();
        let edited = TaskItem {
            notes: buffer.text(&buffer.start_iter(), &buffer.end_iter(), true).to_string(),
            kind: ui::KINDS[(kind_menu.selected() as usize).min(3)],
            priority: ui::PRIOS[(prio_menu.selected() as usize).min(4)],
            module_id: (module_menu.selected() as usize)
                .checked_sub(1)
                .and_then(|i| modules.get(i))
                .map(|m| m.id.clone()),
            due_date: (!due.is_empty()).then_some(due),
            ..created.clone()
        };
        // The item exists either way; a refused detail (a bad date) is shown and can be fixed in the panel.
        if edited != created {
            a.act(a.store.update_task(edited));
        }
        a.open_task(&created);
        if let Some(window) = weak.upgrade() {
            window.close();
        }
    });
    let on_enter = create.clone();
    title.connect_activate(move |_| on_enter());
    body.append(&buttons(&window, tr!("Create"), move || create()));
    window.present();
}

/// The icon picker for a stored project: every pick saves at once.
pub fn change_icon(app: &A, anchor: &impl IsA<gtk::Widget>, side: gtk::PositionType, project: &Project) {
    let (a, pid) = (app.clone(), project.id.clone());
    pickers::icon_picker(anchor, side, &project.icon, move |icon| {
        // The project as it is now: its name or theme may have changed while the picker was open.
        let stored = a.st.borrow().projects.iter().find(|p| p.id == pid).cloned();
        if let Some(stored) = stored {
            a.act(a.store.update_project(Project { icon: icon.to_string(), ..stored }));
        }
    });
}

/// The theme editor beside the sidebar: the window shows every change, and closing it saves.
pub fn edit_theme(app: &A, project: &Project) {
    let (a, b, pid) = (app.clone(), app.clone(), project.id.clone());
    let anchor = if app.sidebar.is_visible() { &app.sidebar } else { &app.page };
    pickers::theme_editor(
        anchor,
        gtk::PositionType::Right,
        project.clone(),
        move |draft| {
            a.preview.replace(Some(draft.clone()));
            a.restyle();
        },
        move |draft| {
            b.preview.take();
            let stored = b.st.borrow().projects.iter().find(|p| p.id == pid).cloned();
            match (draft, stored) {
                (Some(draft), Some(stored)) => {
                    b.act(b.store.update_project(Project {
                        theme_colors: draft.theme_colors.clone(),
                        theme_mode: draft.theme_mode,
                        theme_intensity: draft.theme_intensity,
                        theme_grain: draft.theme_grain,
                        ..stored
                    }));
                }
                _ => b.restyle(),
            }
        },
    );
}

/// The project form: name, key, icon, and theme. `None` makes a new project, which starts as the
/// Mac app's does: a folder icon, the next color in the rotation, and the theme at half strength.
pub fn edit_project(app: &A, project: Option<Project>) {
    let is_new = project.is_none();
    let (window, body) = modal(app, if is_new { tr!("New project") } else { tr!("Project settings") }, 440);
    let draft = Rc::new(RefCell::new(project.unwrap_or_else(|| Project {
        id: String::new(),
        name: String::new(),
        notes: String::new(),
        archived: false,
        sort_order: 0,
        created_at: 0,
        key: String::new(),
        icon: "folder".into(),
        color: ui::TOKENS[app.st.borrow().projects.len() % ui::TOKENS.len()].into(),
        theme_colors: Vec::new(),
        theme_mode: ThemeMode::Auto,
        theme_intensity: 50,
        theme_grain: 0,
    })));
    let name = gtk::Entry::new();
    name.set_text(&draft.borrow().name);
    let key = gtk::Entry::new();
    key.set_text(&draft.borrow().key);
    key.set_placeholder_text(Some(tr!("From the name, like WEB")));
    key.set_max_length(5);
    body.append(&field(tr!("Name"), &name));
    body.append(&field(tr!("Key"), &key));

    // Icon and theme open the same pickers as the page; here they change the draft until Save.
    let looks = ui::hbox(8);
    let icon = gtk::Button::new();
    icon.set_child(Some(&ui::project_icon(&draft.borrow().icon, 24)));
    icon.add_css_class("ob-pill");
    icon.set_tooltip_text(Some(tr!("Change Icon…")));
    let d = draft.clone();
    icon.connect_clicked(move |button| {
        let (d, shown) = (d.clone(), button.clone());
        let current = d.borrow().icon.clone();
        pickers::icon_picker(button, gtk::PositionType::Bottom, &current, move |picked| {
            d.borrow_mut().icon = picked.to_string();
            shown.set_child(Some(&ui::project_icon(picked, 24)));
        });
    });
    looks.append(&icon);
    let theme = gtk::Button::with_label(tr!("Edit Theme…"));
    theme.add_css_class("ob-pill");
    let (a, d) = (app.clone(), draft.clone());
    theme.connect_clicked(move |button| {
        let (a, d) = (a.clone(), d.clone());
        let current = d.borrow().clone();
        pickers::theme_editor(
            button,
            gtk::PositionType::Right,
            current,
            move |edited| {
                {
                    let mut d = d.borrow_mut();
                    d.theme_colors = edited.theme_colors.clone();
                    (d.theme_mode, d.theme_intensity, d.theme_grain) =
                        (edited.theme_mode, edited.theme_intensity, edited.theme_grain);
                }
                a.preview.replace(Some(d.borrow().clone()));
                a.restyle();
            },
            |_| {},
        );
    });
    looks.append(&theme);
    looks.append(&ui::spacer());
    body.append(&field(tr!("Look"), &looks));

    // The window shows the draft's theme while the form is open, saved or not.
    let a = app.clone();
    window.connect_close_request(move |_| {
        a.preview.take();
        a.restyle();
        glib::Propagation::Proceed
    });

    let (a, weak, name_field) = (app.clone(), window.downgrade(), name.clone());
    let save = Rc::new(move || {
        let draft =
            Project { name: name_field.text().to_string(), key: key.text().to_string(), ..draft.borrow().clone() };
        let saved = if is_new {
            a.store.create_project_from(NewProject {
                name: draft.name,
                key: draft.key,
                icon: draft.icon,
                color: draft.color,
                theme_colors: draft.theme_colors,
                theme_mode: draft.theme_mode,
                theme_intensity: draft.theme_intensity,
                theme_grain: draft.theme_grain,
            })
        } else {
            a.store.update_project(draft)
        };
        if let Some(saved) = a.act(saved) {
            a.open_project(&saved.id);
            if let Some(window) = weak.upgrade() {
                window.close();
            }
        }
    });
    let on_enter = save.clone();
    name.connect_activate(move |_| on_enter());
    body.append(&buttons(&window, if is_new { tr!("Create") } else { tr!("Save") }, move || save()));
    window.present();
}

/// The one project menu, for the page header and a right-click on a project in the bottom bar.
pub fn project_items(app: &A, project: &Project) -> Vec<Item> {
    let mut items = Vec::new();
    let (a, p) = (app.clone(), project.clone());
    items.push(ui::item(tr!("Change Icon…"), move || {
        let anchor = if a.sidebar.is_visible() { &a.sidebar } else { &a.page };
        change_icon(&a, anchor, gtk::PositionType::Right, &p);
    }));
    let (a, p) = (app.clone(), project.clone());
    items.push(ui::item(tr!("Edit Theme…"), move || edit_theme(&a, &p)));
    let (a, p) = (app.clone(), project.clone());
    items.push(ui::item(tr!("Project Settings…"), move || edit_project(&a, Some(p.clone()))));
    let (at, count) = {
        let s = app.st.borrow();
        (s.projects.iter().position(|p| p.id == project.id).unwrap_or(0), s.projects.len())
    };
    for (title, to) in l10n::left_and_right(at) {
        if to < count {
            let (a, pid) = (app.clone(), project.id.clone());
            items.push(ui::item(title, move || {
                a.act(a.store.move_project(pid.clone(), to as u32));
            }));
        }
    }
    let (a, pid) = (app.clone(), project.id.clone());
    items.push(ui::item(tr!("Archived work items"), move || {
        a.open_project(&pid);
        a.go(View::Archived);
    }));
    let (a, p) = (app.clone(), project.clone());
    items.push(ui::item(tr!("Export project…"), move || export(&a, Some(p.clone()))));
    let (a, pid) = (app.clone(), project.id.clone());
    items.push(ui::item(tr!("Archive project"), move || {
        a.act(a.store.set_project_archived(pid.clone(), true));
    }));
    let (a, p) = (app.clone(), project.clone());
    items.push(ui::item(tr!("Delete project…"), move || {
        let (b, pid) = (a.clone(), p.id.clone());
        confirm(
            &a,
            &tr!("Delete “{0}”?", p.name),
            tr!("The project and all of its work items are deleted. This can't be undone."),
            tr!("Delete"),
            move || {
                b.act(b.store.delete_project(pid.clone()));
            },
        );
    }));
    items
}

fn connectors(app: &A, parent: &gtk::Window) {
    use openboard_core::connector::app::ConnectorHub;

    let (window, body) = modal(app, tr!("Connectors"), 460);
    window.set_transient_for(Some(parent));
    let hub = ConnectorHub::new(app.store.clone(), app.store_path.clone());
    let rows = ui::vbox(12);
    match hub.list() {
        Err(error) => rows.append(&ui::wrapped(&error.to_string(), "dim", 48)),
        Ok(list) if list.is_empty() => rows.append(&ui::wrapped(
            tr!("No connectors installed. Add one with openboard connector add FOLDER."),
            "dim",
            48,
        )),
        Ok(list) => {
            for item in list {
                let row = ui::hbox(8);
                let details = ui::vbox(3);
                details.set_hexpand(true);
                let state = if item.enabled { tr!("Enabled") } else { tr!("Disabled") };
                details.append(&ui::lbl(&format!("{} · {state}", item.name), "strong"));
                let message =
                    if item.missing.is_empty() { item.attention } else { tr!("Needs {0}", item.missing.join(", ")) };
                let status = ui::wrapped(&message, "dim small", 32);
                status.set_visible(!message.is_empty());
                details.append(&status);
                row.append(&details);
                let run = gtk::Button::with_label(tr!("Run now"));
                run.set_sensitive(item.enabled && item.missing.is_empty() && item.mode != "always");
                run.set_valign(gtk::Align::Center);
                let store = app.store_path.clone();
                run.connect_clicked(move |button| {
                    status.set_visible(true);
                    let Ok(exe) = std::env::current_exe() else {
                        status.set_text(tr!("Cannot locate OpenBoard."));
                        return;
                    };
                    // Use the same CLI and store as the desktop app, without starting a scheduler.
                    let process = gio::Subprocess::newv(
                        &[
                            exe.as_os_str(),
                            "--store".as_ref(),
                            store.as_ref(),
                            "connector".as_ref(),
                            "run".as_ref(),
                            item.id.as_ref(),
                        ],
                        gio::SubprocessFlags::STDOUT_SILENCE | gio::SubprocessFlags::STDERR_SILENCE,
                    );
                    let process = match process {
                        Ok(process) => process,
                        Err(error) => {
                            status.set_text(&error.to_string());
                            return;
                        }
                    };
                    status.set_text(tr!("Running…"));
                    button.set_sensitive(false);
                    let (status, button) = (status.clone(), button.clone());
                    glib::spawn_future_local(async move {
                        let ok = process.wait_check_future().await.is_ok();
                        status.set_text(if ok {
                            tr!("Completed")
                        } else {
                            tr!("Run failed. Check the connector log.")
                        });
                        button.set_sensitive(true);
                    });
                });
                row.append(&run);
                rows.append(&row);
            }
        }
    }
    body.append(
        &gtk::ScrolledWindow::builder()
            .child(&rows)
            .propagate_natural_height(true)
            .max_content_height(360)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build(),
    );
    window.present();
}

pub fn settings(app: &A) {
    let (window, body) = modal(app, tr!("Settings"), 440);
    let (appearance, accent) = {
        let s = app.st.borrow();
        (s.appearance, s.accent.clone())
    };
    let look = gtk::DropDown::from_strings(&[tr!("System"), tr!("Light"), tr!("Dark")]);
    look.set_selected(appearance.min(2) as u32);
    let a = app.clone();
    look.connect_selected_notify(move |look| {
        a.st.borrow_mut().appearance = look.selected() as u8;
        a.save_settings();
        a.refresh();
    });
    body.append(&field(tr!("Appearance"), &look));

    let names: Vec<&str> = std::iter::once(tr!("System")).chain(LANGUAGES.iter().map(|(_, _, name)| *name)).collect();
    let chosen = LANGUAGES.iter().position(|(_, code, _)| *code == app.st.borrow().language);
    let language = gtk::DropDown::from_strings(&names);
    language.set_selected(chosen.map_or(0, |at| at as u32 + 1));
    let (a, shown) = (app.clone(), window.downgrade());
    language.connect_selected_notify(move |language| {
        let code = (language.selected() as usize).checked_sub(1).map_or("", |at| LANGUAGES[at].1);
        l10n::choose(code);
        l10n::mirror();
        a.st.borrow_mut().language = code.into();
        a.save_settings();
        // The panel keeps its widgets while it shows the same item, so it is told to start over.
        a.panel_key.replace(None);
        a.refresh();
        // This window opens again in the new language, once the list has closed.
        let (a, shown) = (a.clone(), shown.clone());
        glib::idle_add_local_once(move || {
            if let Some(window) = shown.upgrade() {
                window.close();
                settings(&a);
            }
        });
    });
    body.append(&field(tr!("Language"), &language));

    // The Mac app's accent choices as dots; the first follows the desktop's accent color.
    let accents = ui::hbox(2);
    let dots: Rc<RefCell<Vec<(&str, gtk::Button)>>> = Rc::default();
    for choice in ACCENTS {
        let color = if choice == "system" { app.system_accent() } else { Rgb::token(choice) };
        let tip = if choice == "system" { tr!("Use the desktop's accent color") } else { ui::color_title(choice) };
        let (a, all) = (app.clone(), dots.clone());
        let dot = ui::button(&ui::glyph(Glyph::Dot(color), 22), "bare accent", tip, move || {
            a.st.borrow_mut().accent = choice.into();
            a.save_settings();
            a.refresh();
            for (name, dot) in all.borrow().iter() {
                if *name == choice { dot.add_css_class("ob-on") } else { dot.remove_css_class("ob-on") }
            }
        });
        if choice == accent {
            dot.add_css_class("ob-on");
        }
        accents.append(&dot);
        dots.borrow_mut().push((choice, dot));
    }
    body.append(&field(tr!("Accent"), &accents));

    // The app icons the binary carries: choosing one writes it where launchers look.
    let names: Vec<&str> = crate::assets::ICONS.iter().map(|(name, _)| *name).collect();
    let current = app.st.borrow().icon.clone();
    let wanted = if current.is_empty() { crate::assets::DEFAULT_ICON } else { &current };
    let choice = gtk::DropDown::from_strings(&names);
    choice.set_selected(names.iter().position(|name| *name == wanted).unwrap_or(0) as u32);
    choice.set_tooltip_text(Some(tr!("Launchers may show the new icon only after you log in again.")));
    let a = app.clone();
    choice.connect_selected_notify(move |choice| {
        let Some(name) = names.get(choice.selected() as usize) else { return };
        match crate::assets::set_icon(name) {
            Ok(()) => {
                a.st.borrow_mut().icon = name.to_string();
                a.save_settings();
                a.refresh();
            }
            Err(error) => a.error(&tr!("Couldn't write {0}: {1}", crate::assets::icon_path().display(), error)),
        }
    });
    body.append(&field(tr!("App icon"), &choice));

    let data = ui::hbox(8);
    let a = app.clone();
    data.append(&ui::text_button(tr!("Export everything…"), "pill", move || export(&a, None)));
    let a = app.clone();
    data.append(&ui::text_button(tr!("Import…"), "pill", move || import(&a)));
    body.append(&field(tr!("Data"), &data));
    let (a, parent) = (app.clone(), window.downgrade());
    body.append(&field(
        tr!("Connectors"),
        &ui::text_button(tr!("Manage…"), "pill", move || {
            if let Some(parent) = parent.upgrade() {
                connectors(&a, &parent);
            }
        }),
    ));
    let folders = ui::hbox(8);
    for (label, folder) in [(tr!("Data folder"), app.data_folder().to_owned()), (tr!("Backups folder"), app.backups())]
    {
        let parent = window.downgrade();
        folders.append(&ui::text_button(label, "pill", move || {
            let Some(parent) = parent.upgrade() else { return };
            if !folder.is_dir() {
                gtk::AlertDialog::builder()
                    .message(tr!("Folder unavailable"))
                    .detail(folder.display().to_string())
                    .build()
                    .show(Some(&parent));
                return;
            }
            let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(&folder)));
            glib::spawn_future_local(async move {
                if let Err(error) = launcher.launch_future(Some(&parent)).await {
                    gtk::AlertDialog::builder()
                        .message(tr!("Couldn’t open folder"))
                        .detail(error.to_string())
                        .build()
                        .show(Some(&parent));
                }
            });
        }));
    }
    body.append(&field(tr!("Open"), &folders));
    let path = ui::wrapped(&app.store_path, "dim small", 48);
    path.set_selectable(true);
    body.append(&path);
    body.append(&ui::lbl(tr!("A JSON backup is written to Backups beside it once a day."), "dim small"));
    let files = gtk::CheckButton::with_label(tr!("Include attachments in backups"));
    files.set_active(app.st.borrow().back_up_files);
    files.set_tooltip_text(Some(tr!(
        "Also copies your attached files to the Backups folder, so importing a backup brings back files you deleted. \
         The copy of a deleted file is kept until the last backup that includes it is removed."
    )));
    let a = app.clone();
    files.connect_toggled(move |files| {
        a.st.borrow_mut().back_up_files = files.is_active();
        a.save_settings();
    });
    body.append(&files);

    let archived: Vec<Project> =
        app.store.projects(true).unwrap_or_default().into_iter().filter(|p| p.archived).collect();
    if !archived.is_empty() {
        body.append(&ui::lbl(tr!("Archived projects"), "strong"));
    }
    for project in archived {
        let row = ui::hbox(8);
        let name = ui::lbl(&project.name, "");
        name.set_hexpand(true);
        row.append(&name);
        let (a, target) = (app.clone(), row.clone());
        row.append(&ui::text_button(tr!("Restore"), "pill", move || {
            if a.act(a.store.set_project_archived(project.id.clone(), false)).is_some() {
                target.set_visible(false);
            }
        }));
        body.append(&row);
    }
    window.present();
}

pub fn export(app: &A, project: Option<Project>) {
    let name = project.as_ref().map(|p| format!("OpenBoard {}.json", p.key)).unwrap_or("OpenBoard.json".into());
    let dialog = gtk::FileDialog::builder().title(tr!("Export")).initial_name(name).build();
    let a = app.clone();
    dialog.save(Some(&app.win), gio::Cancellable::NONE, move |file| {
        let Some(path) = file.ok().and_then(|f| f.path()) else { return };
        let json = match &project {
            Some(p) => a.store.export_project_json(p.id.clone()),
            None => a.store.export_json(),
        };
        match json {
            Ok(json) => {
                if let Err(error) = std::fs::write(&path, json) {
                    a.error(&tr!("Couldn't write {0}: {1}", path.display(), error));
                }
            }
            Err(error) => a.error(&error.to_string()),
        }
    });
}

pub fn import(app: &A) {
    let dialog = gtk::FileDialog::builder().title(tr!("Import")).build();
    let a = app.clone();
    dialog.open(Some(&app.win), gio::Cancellable::NONE, move |file| {
        let Some(path) = file.ok().and_then(|f| f.path()) else { return };
        let json = match std::fs::read_to_string(&path) {
            Ok(json) => json,
            Err(error) => return a.error(&tr!("Couldn't read {0}: {1}", path.display(), error)),
        };
        let ask = gtk::AlertDialog::builder()
            .message(tr!("Import this file?"))
            .detail(tr!(
                "Merge adds its items and overwrites items with the same id. Replace deletes everything here first."
            ))
            .buttons([tr!("Cancel"), tr!("Merge"), tr!("Replace everything")])
            .cancel_button(0)
            .default_button(1)
            .modal(true)
            .build();
        let b = a.clone();
        ask.choose(Some(&a.win), gio::Cancellable::NONE, move |choice| {
            let mode = match choice {
                Ok(1) => ImportMode::Merge,
                Ok(2) => ImportMode::Replace,
                _ => return,
            };
            // Replace can't be undone from the app: keep what was here first, or don't replace.
            if mode == ImportMode::Replace && !b.write_backup("before import") {
                return b.error(tr!("Couldn't write a backup first, so nothing was replaced."));
            }
            if let Some(summary) = b.act(b.store.import_json(json.clone(), mode)) {
                let mut done = tr!(
                    "Imported {0} and {1}.",
                    plural!(summary.projects, "{0} project", "{0} projects"),
                    plural!(summary.tasks, "{0} work item", "{0} work items")
                );
                match b.store.restore_attachments(path.to_string_lossy().into_owned()) {
                    Ok(files) if files.missing > 0 => {
                        done += &format!(" {}", tr!("Attached files that couldn't be found: {0}.", files.missing));
                    }
                    Ok(_) => {}
                    Err(error) => {
                        done += &format!(" {}", tr!("Some attached files couldn't be brought back: {0}", error))
                    }
                }
                b.refresh();
                b.error(&done);
            }
        });
    });
}

/// The commands whose title, as shown, contains `query`.
fn commands(query: &str) -> Vec<Command> {
    let all: [Command; 11] = [
        (tr!("Work item links"), "Ctrl L", links::show),
        (tr!("New work item"), "Ctrl N", |a| new_task(a, None)),
        (tr!("New project"), "Ctrl Shift N", |a| edit_project(a, None)),
        (tr!("Go to Home"), "Ctrl 0", |a| a.go(View::Home)),
        (tr!("Show as Kanban"), "", |a| a.set_list(false)),
        (tr!("Show as List"), "", |a| a.set_list(true)),
        (tr!("Hide or show the sidebar"), "Ctrl S", |a| a.toggle_sidebar()),
        (tr!("Settings"), "Ctrl ,", settings),
        (tr!("Configure connectors…"), "", connector_settings::show),
        (tr!("Export everything…"), "Ctrl Shift E", |a| export(a, None)),
        (tr!("Import…"), "Ctrl Shift I", import),
    ];
    let wanted = query.to_lowercase();
    all.into_iter().filter(|(title, _, _)| title.to_lowercase().contains(&wanted)).collect()
}

/// The Ctrl K bar: searches every project, and runs commands.
pub fn palette(app: &A) {
    let window = gtk::Window::builder().transient_for(&app.win).modal(true).decorated(false).default_width(560).build();
    window.add_css_class("ob-dialog-ob");
    let body = ui::vbox(6);
    body.set_margin_top(10);
    body.set_margin_bottom(10);
    body.set_margin_start(10);
    body.set_margin_end(10);
    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some(tr!("Search work items, projects, and commands")));
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::Browse);
    body.append(&entry);
    body.append(&list);
    window.set_child(Some(&body));

    let actions: Rc<RefCell<Vec<Run>>> = Rc::default();
    let fill = {
        let (a, list, actions) = (app.clone(), list.clone(), actions.clone());
        move |query: &str| {
            list.remove_all();
            let mut rows: Vec<(gtk::Widget, String, String, Run)> = Vec::new();
            let query = query.trim();
            if !query.is_empty() {
                let found = a.store.search(query.to_string(), 12).unwrap_or_default();
                let projects = a.st.borrow().projects.clone();
                for project in found.projects {
                    let (b, pid) = (a.clone(), project.id.clone());
                    rows.push((
                        ui::project_tile(&project, 16).upcast(),
                        project.name.clone(),
                        tr!("Project").into(),
                        Rc::new(move || b.open_project(&pid)),
                    ));
                }
                for task in found.tasks {
                    let key = projects.iter().find(|p| p.id == task.project_id).map(|p| p.key.as_str()).unwrap_or("");
                    let b = a.clone();
                    rows.push((
                        ui::glyph(Glyph::Kind(task.kind), 16).upcast(),
                        task.title.clone(),
                        format!("{key}-{}", task.number),
                        Rc::new(move || b.open_task(&task)),
                    ));
                }
                for module in found.modules {
                    let b = a.clone();
                    rows.push((
                        ui::icon("cube").upcast(),
                        module.name.clone(),
                        tr!("Module").into(),
                        Rc::new(move || {
                            b.open_project(&module.project_id);
                            b.show_items(crate::Filter::module(&module.id));
                        }),
                    ));
                }
            }
            for (title, shortcut, run) in commands(query) {
                let b = a.clone();
                rows.push((ui::icon("chevron").upcast(), title.into(), shortcut.into(), Rc::new(move || run(&b))));
            }
            let mut runs = Vec::new();
            for (icon, title, trailing, run) in rows {
                let row = ui::hbox(10);
                row.set_margin_top(5);
                row.set_margin_bottom(5);
                row.set_margin_start(6);
                row.set_margin_end(6);
                row.append(&icon);
                let label = ui::lbl(&title, "");
                label.set_hexpand(true);
                row.append(&label);
                row.append(&ui::lbl(&trailing, "dim small"));
                list.append(&row);
                runs.push(run);
            }
            actions.replace(runs);
            list.select_row(list.row_at_index(0).as_ref());
        }
    };
    fill("");
    let refill = fill.clone();
    entry.connect_changed(move |entry| refill(&entry.text()));

    let run = {
        let (weak, list, actions) = (window.downgrade(), list.clone(), actions.clone());
        Rc::new(move || {
            let index = list.selected_row().map(|row| row.index()).unwrap_or(0) as usize;
            let action = actions.borrow().get(index).cloned();
            if let Some(window) = weak.upgrade() {
                window.close();
            }
            if let Some(action) = action {
                action();
            }
        })
    };
    let on_enter = run.clone();
    entry.connect_activate(move |_| on_enter());
    let on_click = run.clone();
    list.connect_row_activated(move |_, _| on_click());

    // Up and Down move the selection while the caret stays in the field.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let (weak, rows) = (window.downgrade(), list.clone());
    keys.connect_key_pressed(move |_, key, _, _| {
        let step = match key {
            gdk::Key::Escape => {
                if let Some(window) = weak.upgrade() {
                    window.close();
                }
                return glib::Propagation::Stop;
            }
            gdk::Key::Down => 1,
            gdk::Key::Up => -1,
            _ => return glib::Propagation::Proceed,
        };
        let at = rows.selected_row().map(|row| row.index()).unwrap_or(0);
        if let Some(row) = rows.row_at_index(at + step) {
            rows.select_row(Some(&row));
        }
        glib::Propagation::Stop
    });
    window.add_controller(keys);
    window.present();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::l10n::{Lang, tests::shown_in};

    #[test]
    fn commands_match_the_shown_title() {
        let titles = |query: &str| commands(query).into_iter().map(|(title, _, _)| title).collect::<Vec<_>>();
        assert_eq!(titles("go to"), ["Go to Home"]);
        assert_eq!(titles("").len(), 11);
        shown_in(Lang::Portuguese, || {
            assert_eq!(titles("INÍCIO"), ["Ir para o Início"]);
            assert!(titles("go to").is_empty());
        });
        shown_in(Lang::Vietnamese, || assert_eq!(titles("TRANG CHỦ"), ["Về Trang chủ"]));
    }
}
