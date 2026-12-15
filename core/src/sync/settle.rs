//! What has to be the same on every device after changes made apart, and the change lines alone don't
//! settle: two projects with one key, and the order of a list both devices added to. Each is an edit
//! of this device's own, so it goes out like any other, and the newest one wins everywhere.

use super::*;

/// The lists whose order came in with a batch, with the newest order for each.
#[derive(Default)]
pub(super) struct Orders(Vec<(Line, Vec<String>)>);

impl Orders {
    pub(super) fn came_in(&mut self, line: &Line) {
        let ids: Vec<String> = serde_json::from_value(line.new.clone()).unwrap_or_default();
        self.0.retain(|(seen, _)| (&seen.entity_id, &seen.field) != (&line.entity_id, &line.field));
        self.0.push((line.clone(), ids));
    }

    /// An order from another device doesn't name what was added here meanwhile. Those items keep a
    /// place after the ones it names, but the other device has them elsewhere, so the whole order as
    /// it is here now goes out. Not twice the same one: a device that can't take an item in would
    /// otherwise be told about it forever.
    pub(super) fn settle(self, conn: &Connection) -> Result<(), CoreError> {
        for (line, named) in self.0 {
            let Some(here) = order_here(conn, &line)? else { continue };
            if here.iter().all(|id| named.contains(id)) || last_sent(conn, &line)? == Some(here.clone()) {
                continue;
            }
            match line.field.as_str() {
                "tasks" => db::set_task_order(conn, &here)?,
                field => {
                    let target =
                        feed::Target { entity: &line.entity, id: &line.entity_id, project_id: &line.project_id };
                    feed::record_order(conn, &target, field, &named, &here, true)?;
                }
            }
        }
        Ok(())
    }
}

/// The last order of this list that this device sent out.
fn last_sent(conn: &Connection, line: &Line) -> Result<Option<Vec<String>>, CoreError> {
    let sql = "SELECT new FROM change_feed WHERE op = 'order' AND entity = ?1 AND entity_id = ?2 AND field = ?3
                  AND device = (SELECT id FROM device) ORDER BY seq DESC LIMIT 1";
    let sent: Option<String> = conn
        .prepare_cached(sql)?
        .query_row([&line.entity, &line.entity_id, &line.field], |row| row.get(0))
        .optional()?;
    Ok(sent.and_then(|text| serde_json::from_str(&text).ok()))
}

/// Two devices can give different projects one key. `apply` gives the one that came in another key,
/// on each device the other project. Here the older project keeps the key on both.
pub(super) fn project_key(conn: &Connection, line: &Line) -> Result<(), CoreError> {
    let wanted = match line.op.as_str() {
        "create" => line.new["key"].as_str(),
        "set" if line.field == "key" => line.new.as_str(),
        _ => None,
    };
    let (Some(wanted), Ok(incoming)) = (wanted, db::project(conn, &line.entity_id)) else { return Ok(()) };
    if incoming.key == wanted {
        return Ok(());
    }
    let Some(other) = db::projects(conn, true)?.into_iter().find(|project| project.key == wanted) else {
        return Ok(());
    };
    let spare = incoming.key.clone();
    let renamed = if (incoming.created_at, &incoming.id) < (other.created_at, &other.id) {
        db::write_project(conn, &Project { key: spare.clone(), ..other.clone() })?;
        db::write_project(conn, &Project { key: wanted.to_string(), ..incoming })?;
        other
    } else {
        Project { key: wanted.to_string(), ..incoming }
    };
    let target = feed::Target { entity: "project", id: &renamed.id, project_id: &renamed.id };
    let after = Project { key: spare, ..renamed.clone() };
    feed::record_row(conn, &target, Some(&renamed), &after, &[])
}
