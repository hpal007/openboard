//! Edit one global connector setting at a time. The core owns validation and secret storage.

use gtk::prelude::*;
use gtk::{gio, glib};
use gtk4 as gtk;
use openboard_core::connector::{Connectors, FieldKind, Installed, manifest::Field};

use crate::l10n::tr;
use crate::{A, ui};

pub(super) fn show(app: &A) {
    let connectors = Connectors::for_store(&app.store_path);
    let items = match connectors.list() {
        Ok(items) => items,
        Err(error) => return app.error(&error.to_string()),
    };
    let (window, body) = super::modal(app, tr!("Configure connectors"), 510);
    let rows = ui::vbox(14);
    if items.is_empty() {
        rows.append(&ui::wrapped(
            tr!("No connectors installed. Use openboard connector add FOLDER to install one."),
            "",
            50,
        ));
    }
    for item in items {
        let manifest = &item.manifest;
        rows.append(&ui::lbl(&format!("{} · {}", manifest.name, manifest.id), "strong"));
        if manifest.settings.is_empty() {
            rows.append(&ui::lbl(tr!("No global settings"), "dim"));
        }
        for field in &manifest.settings {
            rows.append(&setting(app, &window, &item, field));
        }
        if !manifest.project_settings.is_empty() {
            rows.append(&ui::lbl(tr!("Use the CLI for per-project settings."), "dim small"));
        }
    }
    body.append(
        &gtk::ScrolledWindow::builder()
            .child(&rows)
            .propagate_natural_height(true)
            .max_content_height(460)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build(),
    );
    window.present();
}

fn validate(text: &str, required: bool, pattern: Option<&str>) -> Result<(), &'static str> {
    if required && text.trim().is_empty() {
        return Err(tr!("A value is required."));
    }
    if let Some(pattern) = pattern
        && !glib::Regex::match_simple(pattern, text, glib::RegexCompileFlags::empty(), glib::RegexMatchFlags::empty())
    {
        return Err(tr!("This value does not match the required format."));
    }
    Ok(())
}

fn setting(app: &A, window: &gtk::Window, item: &Installed, field: &Field) -> gtk::Box {
    let group = ui::vbox(4);
    let title = if field.required { tr!("{0} (required)", field.label) } else { field.label.clone() };
    let label = ui::lbl(&title, "strong small");
    group.append(&label);
    if let Some(help) = &field.help {
        group.append(&ui::wrapped(help, "dim small", 55));
    }
    if field.options_from.is_some() || matches!(field.kind, FieldKind::List | FieldKind::Mapping) {
        group.append(&ui::lbl(tr!("Configure this field with the CLI."), "dim"));
        return group;
    }

    let row = ui::hbox(6);
    let secret = field.kind == FieldKind::Secret;
    let saved = item.saved.settings.get(&field.key);
    let default = field.default.as_ref().map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string()));
    let entry: gtk::Editable = if secret {
        let hint = if item.saved.secrets.contains(&field.key) {
            tr!("Saved · enter a replacement")
        } else {
            tr!("Enter secret")
        };
        gtk::PasswordEntry::builder().placeholder_text(hint).build().upcast()
    } else {
        let input = gtk::Entry::new();
        let hint = match field.kind {
            FieldKind::Choice => Some(field.options.join(" / ")),
            FieldKind::Toggle => Some("on / off".to_string()),
            _ => field.placeholder.clone(),
        };
        input.set_placeholder_text(hint.as_deref());
        if let Some(value) = saved {
            input.set_text(&value.as_str().map(String::from).unwrap_or_else(|| value.to_string()));
        } else if let Some(value) = &default {
            input.set_text(value);
        }
        input.upcast()
    };
    let widget = entry.dynamic_cast_ref::<gtk::Widget>().unwrap();
    label.set_mnemonic_widget(Some(widget));
    widget.set_hexpand(true);
    row.append(widget);
    group.append(&row);
    let status = ui::wrapped("", "small", 55);
    status.set_visible(false);
    group.append(&status);
    let hint = status.clone();
    entry.connect_changed(move |_| hint.set_visible(false));
    let (path, id, key) = (app.store_path.clone(), item.manifest.id.clone(), field.key.clone());
    let (pattern, required, kind) = (field.pattern.clone(), field.required, field.kind);
    let parent = window.downgrade();
    let save = std::rc::Rc::new(move |reset: bool| {
        let Some(parent) = parent.upgrade() else { return };
        let text = entry.text();
        status.set_visible(true);
        if !reset && let Err(reason) = validate(&text, required || secret, pattern.as_deref()) {
            status.set_text(reason);
            return;
        }
        let value = (!reset).then(|| text.to_string().into());
        let (path, id, key) = (path.clone(), id.clone(), key.clone());
        let (status, entry, default) = (status.clone(), entry.clone(), default.clone());
        parent.set_sensitive(false);
        status.set_text(tr!("Saving…"));
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                let connectors = Connectors::for_store(&path);
                // An update while the form is open can change a secret into an ordinary setting.
                if connectors.get(&id)?.manifest.field(&key, false).map(|f| f.kind) != Some(kind) {
                    return Err(openboard_core::CoreError::InvalidInput {
                        message: tr!("Connector settings changed. Reopen this window.").into(),
                    });
                }
                connectors.set(&id, &key, value, None)?;
                Ok(secret && !reset && connectors.secrets_in_file(&id).is_some())
            })
            .await;
            parent.set_sensitive(true);
            match result {
                Ok(Ok(file)) => {
                    if secret {
                        entry.set_text("");
                        if let Some(password) = entry.downcast_ref::<gtk::PasswordEntry>() {
                            password.set_placeholder_text(Some(if reset {
                                tr!("Enter secret")
                            } else {
                                tr!("Saved · enter a replacement")
                            }));
                        }
                    } else if reset {
                        entry.set_text(default.as_deref().unwrap_or(""));
                    }
                    status.set_visible(true);
                    status.set_text(if file {
                        tr!("Saved in the owner-only fallback file.")
                    } else if reset {
                        tr!("Reset" as "status")
                    } else {
                        tr!("Saved")
                    });
                }
                Ok(Err(error)) => status.set_text(&error.to_string()),
                Err(_) => status.set_text(tr!("Could not save the setting.")),
            }
        });
    });
    let apply = save.clone();
    row.append(&ui::text_button(tr!("Save"), "pill", move || apply(false)));
    let parent = window.downgrade();
    row.append(&ui::text_button(tr!("Reset"), "pill", move || {
        let Some(parent) = parent.upgrade() else { return };
        let reset = save.clone();
        gtk::AlertDialog::builder()
            .message(tr!("Remove the saved value for {0}?", title))
            .buttons([tr!("Cancel"), tr!("Reset")])
            .cancel_button(0)
            .default_button(0)
            .modal(true)
            .build()
            .choose(Some(&parent), gio::Cancellable::NONE, move |answer| {
                if answer == Ok(1) {
                    reset(true);
                }
            });
    }));
    group
}

#[test]
fn required_fields_and_patterns_are_checked_before_saving() {
    assert!(validate(" ", true, None).is_err());
    assert!(validate("OB", true, Some("^[A-Z]+$")).is_ok());
    assert!(validate("42", false, Some("^[A-Z]+$")).is_err());
    assert!(validate("", false, None).is_ok());
}
