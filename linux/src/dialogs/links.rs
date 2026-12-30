//! Manage dependencies separately from the agent's own session state.
use super::modal;
use crate::l10n::tr;
use crate::{A, ui};
use gtk::prelude::*;
use gtk4 as gtk;
use openboard_core::{LinkKind, ProjectStore};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn names() -> [&'static str; 4] {
    [tr!("Blocks"), tr!("Blocked by"), tr!("Relates to"), tr!("Evidence")]
}

fn add(store: &ProjectStore, id: &str, choice: u32, input: &str) -> Result<()> {
    let text = input.trim();
    if choice == 3 {
        store.create_item_link(id.into(), LinkKind::Evidence, None, Some(text.into()))?;
        return Ok(());
    }
    let (key, number) = text.rsplit_once('-').ok_or(tr!("Enter a task ID such as WEB-12."))?;
    let number = number.parse::<i64>().map_err(|_| tr!("Enter a task ID such as WEB-12."))?;
    let project = store
        .projects(false)?
        .into_iter()
        .find(|p| p.key.eq_ignore_ascii_case(key))
        .ok_or(tr!("Project not found."))?;
    let other =
        store.tasks(project.id)?.into_iter().find(|t| t.number == number).ok_or(tr!("Work item not found."))?.id;
    let (from, kind, to) = match choice {
        0 => (id.into(), LinkKind::Blocks, other),
        1 => (other, LinkKind::Blocks, id.into()),
        2 => (id.into(), LinkKind::Relates, other),
        _ => return Err(tr!("Select a relation.").into()),
    };
    store.create_item_link(from, kind, Some(to), None)?;
    Ok(())
}

pub(crate) fn show(app: &A) {
    let selected = app.st.borrow().selected.clone();
    let Some(id) = selected else {
        app.error(tr!("Select a work item first."));
        return;
    };
    if let Err(err) = dialog(app, &id) {
        app.error(&err.to_string());
    }
}

fn dialog(app: &A, id: &str) -> Result<()> {
    let task = app.store.task(id.into())?.ok_or(tr!("Work item not found."))?;
    let projects = app.store.projects(true)?;
    let project = projects.iter().find(|p| p.id == task.project_id).ok_or(tr!("Project not found."))?;
    let links = app.store.item_links(Some(id.into()))?;
    let (window, body) = modal(app, tr!("Work item links"), 560);
    body.append(&ui::wrapped(&format!("{}-{}  {}", project.key, task.number, task.title), "strong", 58));
    let choices = gtk::DropDown::from_strings(&names());
    let input = gtk::Entry::new();
    input.set_hexpand(true);
    input.set_placeholder_text(Some(tr!("Task ID, e.g. WEB-12")));
    let entry = input.clone();
    choices.connect_selected_notify(move |c| {
        let evidence = c.selected() == 3;
        entry.set_placeholder_text(Some(if evidence { tr!("URL or file path") } else { tr!("Task ID, e.g. WEB-12") }));
    });
    let error = ui::wrapped("", "dim", 58);
    error.set_visible(false);
    let row = ui::hbox(6);
    row.append(&choices);
    row.append(&input);
    let button = gtk::Button::with_label(tr!("Add link"));
    button.add_css_class("ob-pill");
    button.add_css_class("ob-primary");
    row.append(&button);
    body.append(&row);
    body.append(&error);
    let (a, weak, key, msg) = (app.clone(), window.downgrade(), id.to_owned(), error.clone());
    input.set_activates_default(true);
    window.set_default_widget(Some(&button));
    button.connect_clicked(move |_| match add(&a.store, &key, choices.selected(), &input.text()) {
        Ok(()) => {
            if let Some(w) = weak.upgrade() {
                w.close()
            }
            a.refresh();
            show(&a);
        }
        Err(e) => {
            msg.set_text(&e.to_string());
            msg.set_visible(true);
        }
    });
    let list = ui::vbox(8);
    if links.is_empty() {
        list.append(&ui::lbl(tr!("No links yet."), "dim"));
    }
    for link in links {
        let row = ui::hbox(6);
        let outgoing = link.source_item == id;
        let relation = match link.kind {
            LinkKind::Blocks if outgoing => names()[0],
            LinkKind::Blocks => names()[1],
            LinkKind::Relates => names()[2],
            LinkKind::Evidence => names()[3],
        };
        let label = ui::lbl(relation, "dim");
        label.set_width_chars(ui::widest(&names()));
        row.append(&label);
        if let Some(reference) = link.target_ref {
            let text = ui::wrapped(&reference, "", 30);
            text.set_selectable(true);
            text.set_hexpand(true);
            row.append(&text);
            let clipboard = app.win.clipboard();
            row.append(&ui::text_button(tr!("Copy"), "pill", move || clipboard.set_text(&reference)));
        } else if let Some(other) = link.target_item {
            let target = if outgoing { other } else { link.source_item };
            let item = app.store.task(target.clone())?.ok_or(tr!("Linked task no longer exists."))?;
            let p = projects.iter().find(|p| p.id == item.project_id).ok_or(tr!("Project not found."))?;
            let archived = p.archived || item.archived_at.is_some();
            let text = ui::wrapped(&format!("{}-{}  {}", p.key, item.number, item.title), "", 33);
            let (a, weak) = (app.clone(), window.downgrade());
            let open = ui::button(
                &text,
                "pill",
                if archived { tr!("Archived" as "item") } else { tr!("Open work item") },
                move || {
                    if let Some(w) = weak.upgrade() {
                        w.close()
                    }
                    a.open_task(&item);
                },
            );
            open.set_sensitive(!archived);
            open.set_hexpand(true);
            row.append(&open);
        }
        let (a, weak, msg) = (app.clone(), window.downgrade(), error.clone());
        row.append(&ui::text_button(tr!("Unlink"), "pill", move || match a.store.delete_item_link(link.id.clone()) {
            Ok(()) => {
                if let Some(w) = weak.upgrade() {
                    w.close()
                }
                a.refresh();
                show(&a);
            }
            Err(e) => {
                msg.set_text(&e.to_string());
                msg.set_visible(true);
            }
        }));
        list.append(&row);
    }
    body.append(
        &gtk::ScrolledWindow::builder()
            .child(&list)
            .propagate_natural_height(true)
            .max_content_height(320)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build(),
    );
    window.present();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incoming_and_outgoing_use_the_same_dependency() {
        let store = ProjectStore::open(":memory:".into()).unwrap();
        let p = store.create_project("Example".into()).unwrap();
        let lane = store.lanes(p.id).unwrap()[0].id.clone();
        let a = store.create_task(lane.clone(), "First".into(), false).unwrap();
        let b = store.create_task(lane, "Second".into(), false).unwrap();
        let key = |n| format!("{}-{n}", p.key.to_lowercase());
        add(&store, &a.id, 1, &key(b.number)).unwrap();
        assert_eq!(store.blocked_task_ids(None).unwrap(), vec![a.id.clone()]);
        assert!(add(&store, &b.id, 0, &key(a.number)).is_err());
        assert!(add(&store, &a.id, 0, &key(b.number)).is_err());
        assert!(add(&store, &a.id, 2, "bad-id").is_err());
        add(&store, &a.id, 2, &key(b.number)).unwrap();
        add(&store, &a.id, 3, " /tmp/Örnek ").unwrap();
        assert_eq!(store.item_links(Some(a.id)).unwrap().len(), 3);
    }
}
