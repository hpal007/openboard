//! OpenBoard for Linux: a GTK 4 window over the same Rust core as the Mac app.
//!
//! The window is rebuilt from the store after each change (`App::refresh`): the store is the only
//! state that matters, and a board is a few hundred widgets. Started with arguments, the same
//! executable is the `openboard` agent command and never opens a display.

mod assets;
mod dialogs;
mod icons;
mod l10n;
mod markdown;
mod pages;
mod panel;
mod pickers;
mod sidebar;
mod ui;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use gtk4 as gtk;
use openboard_core::{
    CoreError, Lane, Module, Pin, PinKind, Priority, Project, ProjectStore, SwimlaneMove, TaskItem, TaskKind,
    TaskLabel, TaskStatus,
};

use crate::l10n::tr;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum View {
    Home,
    Overview,
    #[default]
    Items,
    Modules,
    Labels,
    Archived,
}

/// The Filters menu: a work item passes when it matches every part that is set.
#[derive(Clone, PartialEq, Default)]
pub struct Filter {
    pub kinds: Vec<TaskKind>,
    pub priorities: Vec<Priority>,
    pub labels: Vec<String>,
    pub module: Option<String>,
}

impl Filter {
    pub fn module(id: &str) -> Filter {
        Filter { module: Some(id.to_string()), ..Filter::default() }
    }

    pub fn label(id: &str) -> Filter {
        Filter { labels: vec![id.to_string()], ..Filter::default() }
    }

    pub fn active(&self) -> bool {
        *self != Filter::default()
    }

    pub fn matches(&self, task: &TaskItem) -> bool {
        (self.kinds.is_empty() || self.kinds.contains(&task.kind))
            && (self.priorities.is_empty() || self.priorities.contains(&task.priority))
            && (self.labels.is_empty() || self.labels.iter().any(|id| task.label_ids.contains(id)))
            && self.module.as_ref().is_none_or(|id| task.module_id.as_ref() == Some(id))
    }
}

#[derive(Default)]
pub struct State {
    pub projects: Vec<Project>,
    /// The current project's id; empty when there are no projects.
    pub pid: String,
    pub view: View,
    pub list: bool,
    pub filter: Filter,
    pub lanes: Vec<Lane>,
    pub tasks: Vec<TaskItem>,
    pub blocked: HashSet<String>,
    pub labels: Vec<TaskLabel>,
    pub modules: Vec<Module>,
    pub pins: Vec<Pin>,
    pub selected: Option<String>,
    pub history_tab: bool,
    pub sidebar: bool,
    /// 0 follows the system, 1 light, 2 dark.
    pub appearance: u8,
    pub accent: String,
    /// What cards show: id, priority, due date, labels, module.
    pub show: [bool; 5],
    pub backlog_column: bool,
    pub swimlanes: usize,
    pub collapsed_rows: Vec<(String, SwimlaneMove)>,
    pub dense: bool,
    /// Solid cards instead of the default glass ones, which let the theme show through, as on the Mac.
    pub solid: bool,
    /// Done lanes show items finished in this many days; 0 shows all.
    pub done_days: i64,
    /// Backups keep a copy of the attached files too.
    pub back_up_files: bool,
    /// The app icon chosen in Settings, like `columns-dark`.
    pub icon: String,
    /// The code of the language chosen in Settings; empty follows the system.
    pub language: String,
    /// The window is narrow (half a screen in a tiling layout): less sits side by side.
    pub compact: bool,
    pub version: i64,
}

impl State {
    /// The selected task, destination lane and insertion index for Ctrl+[ and Ctrl+].
    fn keyboard_move_target(&self, step: isize) -> Option<(String, String, u32)> {
        let selected = self.selected.as_ref()?;
        let task = self.tasks.iter().find(|task| &task.id == selected)?;
        let current = self.lanes.iter().position(|lane| lane.id == task.lane_id)?;
        let destination = self.lanes.get(current.checked_add_signed(step)?)?;
        Some((task.id.clone(), destination.id.clone(), 0))
    }

    /// Hidden by Ctrl S, and while a narrow window shows the task panel.
    pub fn sidebar_shown(&self) -> bool {
        self.sidebar && !(self.compact && self.selected.is_some())
    }
}

pub struct App {
    pub store: Arc<ProjectStore>,
    pub store_path: String,
    pub win: gtk::ApplicationWindow,
    pub sidebar: gtk::Box,
    pub page: gtk::Box,
    pub panel: gtk::Box,
    pub st: RefCell<State>,
    /// Scroll positions by name, so a rebuilt board stays where it was.
    pub scroll: RefCell<HashMap<String, gtk::Adjustment>>,
    /// What the task panel last showed; it is rebuilt only when this changes, so typing survives.
    pub panel_key: RefCell<Option<panel::Key>>,
    /// A project as the theme editor has it now, shown in place of the stored one until it closes.
    /// A project that isn't created yet has no id.
    pub preview: RefCell<Option<Project>>,
    css: gtk::CssProvider,
    last_css: RefCell<String>,
    pending: Cell<bool>,
    system: Option<gio::Settings>,
}

pub type A = Rc<App>;

fn settings_path() -> PathBuf {
    glib::user_config_dir().join("OpenBoard/settings")
}

impl App {
    pub fn task(&self, id: &str) -> Option<TaskItem> {
        self.st.borrow().tasks.iter().find(|t| t.id == id).cloned()
    }

    pub fn project(&self) -> Option<Project> {
        let s = self.st.borrow();
        s.projects.iter().find(|p| p.id == s.pid).cloned()
    }

    pub fn dark(&self) -> bool {
        match self.st.borrow().appearance {
            1 => false,
            2 => true,
            _ => self.system.as_ref().is_some_and(|s| s.string("color-scheme") == "prefer-dark"),
        }
    }

    /// The accent color: the chosen one, or the desktop's for `system`.
    pub fn accent(&self) -> ui::Rgb {
        let chosen = self.st.borrow().accent.clone();
        if chosen == "system" { self.system_accent() } else { ui::Rgb::token(&chosen) }
    }

    /// The desktop's accent color (GNOME 47 and later); blue where there is none.
    pub fn system_accent(&self) -> ui::Rgb {
        let desktop = self
            .system
            .as_ref()
            .filter(|s| s.settings_schema().is_some_and(|schema| schema.has_key("accent-color")))
            .map(|s| s.string("accent-color").to_string());
        ui::Rgb::token(desktop.as_deref().unwrap_or("blue"))
    }

    /// Loads the colors again, for the stored project or the one being previewed.
    pub fn restyle(&self) {
        let dark = self.dark();
        ui::set_dark(dark);
        let pid = self.st.borrow().pid.clone();
        let shown = self.preview.borrow().clone().filter(|p| p.id.is_empty() || p.id == pid).or_else(|| self.project());
        let css = ui::stylesheet(shown.as_ref(), dark, self.accent());
        if *self.last_css.borrow() != css {
            self.css.load_from_string(&css);
            if let Some(settings) = gtk::Settings::default() {
                settings.set_gtk_application_prefer_dark_theme(dark);
            }
            self.last_css.replace(css);
        }
    }

    pub fn adjustment(&self, name: &str) -> gtk::Adjustment {
        self.scroll.borrow_mut().entry(name.to_string()).or_default().clone()
    }

    /// Shows an error alert on the next idle, so a field that fails to save as it loses focus
    /// (for example leaving Due date for Notes) doesn't open a modal dialog mid-focus-change.
    pub fn error(&self, message: &str) {
        let message = message.to_string();
        let win = self.win.clone();
        glib::idle_add_local_once(move || {
            gtk::AlertDialog::builder().message(message).modal(true).build().show(Some(&win));
        });
    }

    /// Shows a failed store call, or redraws after one that worked.
    pub fn act<T>(self: &Rc<Self>, result: Result<T, CoreError>) -> Option<T> {
        match result {
            Ok(value) => {
                self.refresh();
                Some(value)
            }
            Err(error) => {
                self.error(&error.to_string());
                None
            }
        }
    }

    /// Redraws on the next idle. Deferred so several changes draw once, and so a field that saves
    /// as it loses focus during a redraw can't start a second one inside the first.
    pub fn refresh(self: &Rc<Self>) {
        if self.pending.replace(true) {
            return;
        }
        let app = self.clone();
        glib::idle_add_local_once(move || app.rebuild());
    }

    fn reload(&self) {
        let mut s = self.st.borrow_mut();
        s.projects = self.store.projects(false).unwrap_or_default();
        if !s.projects.iter().any(|p| p.id == s.pid) {
            s.pid = s.projects.first().map(|p| p.id.clone()).unwrap_or_default();
        }
        let pid = s.pid.clone();
        s.lanes = self.store.lanes(pid.clone()).unwrap_or_default();
        s.tasks = self.store.tasks(pid.clone()).unwrap_or_default();
        // Home also displays tasks from other projects.
        s.blocked = self.store.blocked_task_ids(None).unwrap_or_default().into_iter().collect();
        s.labels = self.store.labels(pid.clone()).unwrap_or_default();
        s.modules = self.store.modules(pid.clone()).unwrap_or_default();
        s.pins = self.store.pins(pid).unwrap_or_default();
        s.version = self.store.data_version().unwrap_or(0);
        if let Some(id) = &s.selected
            && !s.tasks.iter().any(|t| &t.id == id)
        {
            s.selected = None;
        }
    }

    fn rebuild(self: &Rc<Self>) {
        self.pending.set(false);
        self.reload();
        self.restyle();
        self.sidebar.set_visible(self.st.borrow().sidebar_shown());
        if self.st.borrow().solid {
            self.page.remove_css_class("ob-glass");
        } else {
            self.page.add_css_class("ob-glass");
        }
        if self.st.borrow().dense {
            self.page.add_css_class("ob-dense");
        } else {
            self.page.remove_css_class("ob-dense");
        }
        sidebar::build(self);
        pages::build(self);
        panel::build(self);
    }

    pub fn save_settings(&self) {
        let s = self.st.borrow();
        let show: String = s.show.iter().map(|on| if *on { '1' } else { '0' }).collect();
        let swimlanes = s.swimlanes;
        let (width, height) = self.win.default_size();
        let maximized = self.win.is_maximized();
        let text = format!(
            "size={width}x{height}\nmaximized={maximized}\nswimlanes={swimlanes}\nproject={}\nlist={}\nappearance={}\naccent={}\nsidebar={}\nshow={show}\nbacklog={}\ndense={}\nsolid={}\ndone={}\nbackup_files={}\nicon={}\nlanguage={}\n",
            s.pid,
            s.list,
            s.appearance,
            s.accent,
            s.sidebar,
            s.backlog_column,
            s.dense,
            s.solid,
            s.done_days,
            s.back_up_files,
            s.icon,
            s.language
        );
        let path = settings_path();
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(path, text);
    }

    pub fn go(self: &Rc<Self>, view: View) {
        {
            let mut s = self.st.borrow_mut();
            s.view = view;
            s.filter = Filter::default();
        }
        self.refresh();
    }

    pub fn open_project(self: &Rc<Self>, pid: &str) {
        {
            let mut s = self.st.borrow_mut();
            if s.pid != pid {
                s.pid = pid.to_string();
                s.selected = None;
                s.filter = Filter::default();
            }
            if matches!(s.view, View::Archived | View::Home) {
                s.view = View::Items;
            }
        }
        self.save_settings();
        self.refresh();
    }

    pub fn select(self: &Rc<Self>, id: Option<String>) {
        self.st.borrow_mut().selected = id;
        self.refresh();
    }

    /// Shows a work item of any project on its board.
    pub fn open_task(self: &Rc<Self>, task: &TaskItem) {
        {
            let mut s = self.st.borrow_mut();
            s.pid = task.project_id.clone();
            s.view = View::Items;
            s.filter = Filter::default();
            s.selected = Some(task.id.clone());
        }
        self.save_settings();
        self.refresh();
    }

    /// Changes the stored task, read now rather than when a widget was built, so two fields edited
    /// one after the other don't undo each other.
    pub fn edit_task(self: &Rc<Self>, id: &str, change: impl FnOnce(&mut TaskItem)) {
        let Some(mut task) = self.task(id) else { return };
        let before = task.clone();
        change(&mut task);
        if task != before {
            self.act(self.store.update_task(task));
        }
    }

    /// Shows the board with `filter` on.
    pub fn show_items(self: &Rc<Self>, filter: Filter) {
        {
            let mut s = self.st.borrow_mut();
            s.view = View::Items;
            s.filter = filter;
        }
        self.refresh();
    }

    pub fn toggle_pin(self: &Rc<Self>, kind: PinKind, id: &str, pinned: bool) {
        if pinned {
            self.act(self.store.unpin_item(kind, id.to_string()));
        } else {
            self.act(self.store.pin_item(kind, id.to_string()));
        }
    }

    /// The project `step` places along the bottom bar, for a swipe.
    pub fn step_project(self: &Rc<Self>, step: i64) {
        let pid = {
            let s = self.st.borrow();
            let at = s.projects.iter().position(|p| p.id == s.pid).unwrap_or(0) as i64;
            usize::try_from(at + step).ok().and_then(|i| s.projects.get(i)).map(|p| p.id.clone())
        };
        if let Some(pid) = pid {
            self.open_project(&pid);
        }
    }

    pub fn toggle_sidebar(self: &Rc<Self>) {
        {
            let mut s = self.st.borrow_mut();
            s.sidebar = !s.sidebar;
        }
        self.save_settings();
        self.refresh();
    }

    pub fn set_list(self: &Rc<Self>, list: bool) {
        self.st.borrow_mut().list = list;
        self.save_settings();
        self.refresh();
    }

    /// Ctrl+[ and Ctrl+] move the selected work item to the top of the previous or next lane.
    pub fn move_selected(self: &Rc<Self>, step: isize) {
        let Some((task_id, lane_id, index)) = self.st.borrow().keyboard_move_target(step) else { return };
        self.act(self.store.move_task(task_id, lane_id, index));
    }

    pub fn done_selected(self: &Rc<Self>) {
        let selected = self.st.borrow().selected.clone();
        if let Some(id) = selected {
            self.act(self.store.set_task_status(id, TaskStatus::Done));
        }
    }

    fn data_folder(&self) -> &Path {
        Path::new(&self.store_path).parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."))
    }

    fn backups(&self) -> PathBuf {
        self.data_folder().join("Backups")
    }

    /// Writes a JSON export to `Backups/OpenBoard <today> <tag>.json`; false when it couldn't. The
    /// attached files follow on a thread of their own: the first time there may be gigabytes to copy.
    pub fn write_backup(&self, tag: &str) -> bool {
        let folder = self.backups();
        let name = format!("OpenBoard {} {tag}", ui::today());
        let Ok(json) = self.store.export_json() else { return false };
        let written = std::fs::create_dir_all(&folder).is_ok()
            && std::fs::write(folder.join(format!("{}.json", name.trim_end())), json).is_ok();
        if !written {
            eprintln!("openboard: backup to {} failed", folder.display());
            return false;
        }
        let (store, copying) = (self.store.clone(), self.st.borrow().back_up_files);
        std::thread::spawn(move || {
            if let Err(error) = store.back_up_attachments(copying) {
                eprintln!("openboard: some attachments weren't backed up: {error}");
            }
        });
        true
    }

    /// A JSON export next to the data file once a day, the newest 14 kept, as the Mac app does.
    fn back_up_if_due(&self) {
        let folder = self.backups();
        let mut names: Vec<String> = std::fs::read_dir(&folder)
            .map(|entries| entries.flatten().filter_map(|e| e.file_name().into_string().ok()).collect())
            .unwrap_or_default();
        names.retain(|name| name.ends_with(".json"));
        if names.iter().any(|name| name.starts_with(&format!("OpenBoard {}", ui::today()))) || !self.write_backup("") {
            return;
        }
        names.sort();
        for old in names.iter().rev().skip(13) {
            let _ = std::fs::remove_file(folder.join(old));
        }
    }
}

fn window_size(value: &str) -> Option<(i32, i32)> {
    let (width, height) = value.split_once('x')?;
    let size = (width.parse().ok()?, height.parse().ok()?);
    matches!(size, (1..=32768, 1..=32768)).then_some(size)
}

#[test]
fn window_size_rejects_broken_settings() {
    assert_eq!(window_size("1152x720"), Some((1152, 720)));
    for value in ["", "0x800", "800x-1", "40000x500", "800x"] {
        assert_eq!(window_size(value), None);
    }
}

fn load_settings(state: &mut State, win: &gtk::ApplicationWindow) {
    state.sidebar = true;
    state.accent = "blue".into();
    state.show = [true; 5];
    state.backlog_column = true;
    state.done_days = 30;
    state.back_up_files = true;
    let Ok(text) = std::fs::read_to_string(settings_path()) else { return };
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        match key {
            "size" => {
                if let Some((width, height)) = window_size(value) {
                    win.set_default_size(width, height);
                }
            }
            "maximized" if value == "true" => win.maximize(),
            "project" => state.pid = value.into(),
            "list" => state.list = value == "true",
            "appearance" => state.appearance = value.parse().unwrap_or(0),
            "accent" => state.accent = value.into(),
            "sidebar" => state.sidebar = value != "false",
            "show" => value.chars().zip(state.show.iter_mut()).for_each(|(c, on)| *on = c != '0'),
            "swimlanes" => state.swimlanes = value.parse().ok().filter(|n| *n < 4).unwrap_or_default(),
            "backlog" => state.backlog_column = value != "false",
            "dense" => state.dense = value == "true",
            "solid" => state.solid = value == "true",
            "done" => state.done_days = value.parse().unwrap_or(30),
            "backup_files" => state.back_up_files = value != "false",
            "icon" => state.icon = value.into(),
            "language" => state.language = value.into(),
            _ => {}
        }
    }
}

/// The language chosen in Settings, read before any window: a data file that won't open shows one too.
fn saved_language() -> String {
    let text = std::fs::read_to_string(settings_path()).unwrap_or_default();
    text.lines().find_map(|line| line.strip_prefix("language=")).unwrap_or_default().to_string()
}

/// A desktop launch usually has no visible stderr. Keep the original store selected.
fn startup_error(application: &gtk::Application, path: &str, error: &str) {
    let window =
        gtk::ApplicationWindow::builder().application(application).title("OpenBoard").default_width(480).build();
    let body = ui::vbox(14);
    body.set_margin_top(24);
    body.set_margin_bottom(24);
    body.set_margin_start(24);
    body.set_margin_end(24);
    let title = gtk::Label::builder().label(tr!("Can’t open your data")).xalign(0.0).build();
    title.add_css_class("title-2");
    body.append(&title);
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(240)
        .child(
            &gtk::Label::builder()
                .label(format!("{path}\n\n{error}"))
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .selectable(true)
                .build(),
        )
        .build();
    body.append(&scroll);
    let actions = ui::hbox(8);
    actions.set_halign(gtk::Align::End);
    let quit = gtk::Button::with_label(tr!("Quit"));
    let weak = window.downgrade();
    quit.connect_clicked(move |_| {
        if let Some(window) = weak.upgrade() {
            window.close();
        }
    });
    actions.append(&quit);
    let retry = gtk::Button::with_label(tr!("Retry"));
    retry.add_css_class("suggested-action");
    let weak = window.downgrade();
    retry.connect_clicked(move |_| {
        if let Some(window) = weak.upgrade()
            && let Some(app) = window.application()
        {
            build(&app);
            window.close();
        }
    });
    actions.append(&retry);
    body.append(&actions);
    window.set_child(Some(&body));
    retry.grab_focus();
    window.present();
}

fn build(application: &gtk::Application) {
    let store_path = std::env::var("OPENBOARD_STORE")
        .ok()
        .filter(|path| !path.is_empty())
        .unwrap_or_else(openboard_core::cli::default_store);
    let store = match ProjectStore::open(store_path.clone()) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("openboard: {store_path}: {error}");
            startup_error(application, &store_path, &error.to_string());
            return;
        }
    };

    let win = gtk::ApplicationWindow::builder()
        .application(application)
        .title("OpenBoard")
        .default_width(1280)
        .default_height(800)
        .build();
    win.add_css_class("ob-ob");
    // A hidden title bar: the sidebar carries the window buttons and drags the window, as on the Mac.
    let no_title = ui::hbox(0);
    no_title.set_visible(false);
    win.set_titlebar(Some(&no_title));

    let root = ui::hbox(0);
    let sidebar = ui::vbox(0);
    sidebar.add_css_class("ob-sidebar");
    sidebar.set_size_request(240, -1);
    // Rows inside expand; without this the sidebar would share spare width with the page.
    sidebar.set_hexpand(false);
    let page = ui::vbox(0);
    page.set_hexpand(true);
    let panel = ui::vbox(0);
    panel.add_css_class("ob-panel");
    panel.set_hexpand(false);
    root.append(&sidebar);
    root.append(&page);
    root.append(&panel);
    win.set_child(Some(&root));

    let css = gtk::CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        // Above the user's gtk.css: desktop themes installed there restyle every button otherwise.
        gtk::style_context_add_provider_for_display(&display, &css, gtk::STYLE_PROVIDER_PRIORITY_USER + 1);
    }
    let system = gio::SettingsSchemaSource::default()
        .and_then(|source| source.lookup("org.gnome.desktop.interface", true))
        .filter(|schema| schema.has_key("color-scheme"))
        .map(|_| gio::Settings::new("org.gnome.desktop.interface"));

    let mut state = State::default();
    load_settings(&mut state, &win);
    assets::ensure_icon(&state.icon);
    let app = Rc::new(App {
        store,
        store_path,
        win: win.clone(),
        sidebar,
        page,
        panel,
        st: RefCell::new(state),
        scroll: RefCell::default(),
        panel_key: RefCell::default(),
        preview: RefCell::default(),
        css,
        last_css: RefCell::default(),
        pending: Cell::new(false),
        system,
    });

    if let Some(system) = &app.system {
        let a = app.clone();
        system.connect_changed(None, move |_, key| {
            if matches!(key, "color-scheme" | "accent-color") {
                a.refresh();
            }
        });
    }

    // The surface width, not the window's default size: a tiling compositor resizes without it.
    let a = app.clone();
    win.connect_realize(move |win| {
        let Some(surface) = win.surface() else { return };
        let a = a.clone();
        surface.connect_width_notify(move |surface| {
            let compact = surface.width() < 1100;
            if a.st.borrow().compact != compact {
                a.st.borrow_mut().compact = compact;
                a.refresh();
            }
        });
    });

    // A two-finger sideways swipe on the sidebar goes to the next project, once per swipe. A wheel
    // has no start or end, so each notch is one project.
    let swipe = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::HORIZONTAL);
    swipe.set_propagation_phase(gtk::PropagationPhase::Capture);
    let travelled = Rc::new(Cell::new(0.0));
    let reset = travelled.clone();
    swipe.connect_scroll_begin(move |_| reset.set(0.0));
    let a = app.clone();
    swipe.connect_scroll(move |swipe, dx, _| {
        let surface = swipe.unit() == gdk::ScrollUnit::Surface;
        let total: f64 = travelled.get() + dx;
        // NaN marks a swipe that already switched; it stays NaN until the next one begins.
        if surface && total.abs() > 90.0 {
            travelled.set(f64::NAN);
            a.step_project(total.signum() as i64);
        } else if surface {
            travelled.set(total);
        } else if dx != 0.0 {
            a.step_project(dx.signum() as i64);
        }
        glib::Propagation::Proceed
    });
    app.sidebar.add_controller(swipe);

    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let a = app.clone();
    keys.connect_key_pressed(move |_, key, _, mods| {
        let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
        let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);
        let alt = mods.contains(gdk::ModifierType::ALT_MASK);
        let name = key.to_lower().name().map(|n| n.to_string()).unwrap_or_default();
        match (name.as_str(), ctrl, shift, alt) {
            ("k", true, false, false) => dialogs::palette(&a),
            ("l", true, false, false) => dialogs::links::show(&a),
            ("n", true, true, false) => dialogs::edit_project(&a, None),
            ("n", true, false, false) => dialogs::new_task(&a, None),
            ("0", true, false, false) => a.go(View::Home),
            ("s", true, false, false) => a.toggle_sidebar(),
            ("comma", true, false, false) => dialogs::settings(&a),
            ("e", true, true, false) => dialogs::export(&a, None),
            ("i", true, true, false) => dialogs::import(&a),
            ("bracketright", true, false, false) => a.move_selected(1),
            ("bracketleft", true, false, false) => a.move_selected(-1),
            ("Return", true, false, false) => a.done_selected(),
            ("Escape", false, false, false) if a.st.borrow().selected.is_some() => a.select(None),
            (digit, false, false, true) if matches!(digit, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9") => {
                let index = digit.parse::<usize>().unwrap_or(1) - 1;
                let pid = a.st.borrow().projects.get(index).map(|p| p.id.clone());
                if let Some(pid) = pid {
                    a.open_project(&pid);
                }
            }
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    });
    win.add_controller(keys);

    // Agents write through their own connection; `data_version` moves only then. One cheap query a
    // second while the window exists, and a backup check once an hour.
    let a = app.clone();
    let ticks = Cell::new(0u32);
    glib::timeout_add_seconds_local(1, move || {
        if a.store.data_version().unwrap_or(0) != a.st.borrow().version {
            a.refresh();
        }
        if ticks.replace(ticks.get() + 1).is_multiple_of(3600) {
            a.back_up_if_due();
        }
        glib::ControlFlow::Continue
    });

    app.rebuild();
    let weak = Rc::downgrade(&app);
    win.connect_close_request(move |_| {
        if let Some(app) = weak.upgrade() {
            app.save_settings();
        }
        glib::Propagation::Proceed
    });
    win.present();
}

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(openboard_core::cli::run(args));
    }
    // Flat fills and text need no GPU. Measured on an RTX 5060 with a 22-item board: the default
    // GPU renderer rests at 206 MB (46 MB of video memory, 0.5 % CPU), Cairo at 69 MB and 0.1 %.
    // `GSK_RENDERER=gl openboard` brings the GPU back.
    if std::env::var_os("GSK_RENDERER").is_none() {
        // Safe here: the first thing the process does, before GTK or any thread starts.
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    l10n::choose(&saved_language());
    assets::load_font();
    // Every window, dialogs too, carries the app id, so the desktop file and window rules match.
    glib::set_prgname(Some("io.github.igorsyrbu.OpenBoard"));
    let application = gtk::Application::builder().application_id("io.github.igorsyrbu.OpenBoard").build();
    application.connect_startup(|_| l10n::mirror());
    application.connect_activate(|application| match application.active_window() {
        Some(window) => window.present(),
        None => build(application),
    });
    application.run_with_args::<&str>(&[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_moves_target_the_top_of_adjacent_lanes_and_stop_at_the_edges() {
        let store = ProjectStore::open(":memory:".into()).unwrap();
        let project = store.create_project("Keyboard moves".into()).unwrap();
        let lanes = store.lanes(project.id.clone()).unwrap();
        for lane in &lanes {
            store.create_task(lane.id.clone(), "First".into(), false).unwrap();
            store.create_task(lane.id.clone(), "Second".into(), false).unwrap();
        }
        let tasks = store.tasks(project.id).unwrap();
        let mut state = State { lanes, tasks, ..Default::default() };

        for (i, lane) in state.lanes.iter().enumerate() {
            let task = state.tasks.iter().find(|task| task.lane_id == lane.id).unwrap();
            state.selected = Some(task.id.clone());
            let target = |lane: &Lane| (task.id.clone(), lane.id.clone(), 0);
            assert_eq!(state.keyboard_move_target(1), state.lanes.get(i + 1).map(target));
            assert_eq!(state.keyboard_move_target(-1), state.lanes[..i].last().map(target));
        }
    }
}
