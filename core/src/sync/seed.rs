//! Data from before the change feed, put into it.
//!
//! The feed starts when a store first gets one, so what was there already is in no change line and
//! another device would never hear of it. Turning sync on adds a `create` line for each such row, as
//! it is now, dated with the newest edit known for it (nothing known counts as the oldest there is),
//! so every real edit made since wins over it.
//!
//! When any row needs that, every row gets a line again: a task made since the feed started comes
//! before its project in the feed otherwise, and a new device would refuse it.

use super::*;

pub(super) fn seed(conn: &Connection) -> Result<(), CoreError> {
    let seeder = Seeder { conn, device: db::device_id(conn)?, run: latest(conn)? + 1, earlier: earlier::clocks(conn)? };
    let rows: [(&str, Vec<Map<String, Value>>); 9] = [
        ("project", db::projects(conn, true)?.iter().map(to_map).collect()),
        ("lane", db::all_lanes(conn)?.iter().map(to_map).collect()),
        ("label", db::all_labels(conn)?.iter().map(to_map).collect()),
        ("cycle", db::cycles(conn, None)?.iter().map(to_map).collect()),
        ("module", db::modules(conn, None)?.iter().map(to_map).collect()),
        ("task", db::all_tasks(conn)?.iter().map(to_map).collect()),
        ("pin", db::pins(conn, None)?.iter().map(to_map).collect()),
        ("link", db::item_links(conn, None)?.iter().map(to_map).collect()),
        ("outside", db::outside_links(conn, None, None)?.iter().map(to_map).collect()),
    ];
    let mut missing = false;
    for (entity, rows) in &rows {
        for row in rows {
            missing = missing || !seeder.known(entity, id_of(row))?;
        }
    }
    if missing {
        for (entity, rows) in rows {
            seeder.rows(entity, rows)?;
        }
    }
    seeder.deleted()?;
    earlier::forget(conn)
}

fn id_of(row: &Map<String, Value>) -> &str {
    row.get("id").and_then(Value::as_str).unwrap_or_default()
}

struct Seeder<'a> {
    conn: &'a Connection,
    device: String,
    /// Part of each line's id, so lines from a later time aren't taken for these.
    run: i64,
    /// The newest edit of each row (ms) and whether it was deleted, from an earlier build's record.
    earlier: earlier::Clocks,
}

impl Seeder<'_> {
    fn rows(&self, entity: &str, rows: Vec<Map<String, Value>>) -> Result<(), CoreError> {
        for mut row in rows {
            let id = id_of(&row).to_string();
            let project_id = match entity {
                "project" => id.clone(),
                "link" => self.project_of(&row, "source_item")?,
                "outside" => self.project_of(&row, "task_id")?,
                _ => row.get("project_id").and_then(Value::as_str).unwrap_or_default().to_string(),
            };
            let labels = row.get("label_ids").cloned().filter(|ids| ids.as_array().is_some_and(|ids| !ids.is_empty()));
            for field in NOT_IN_CREATE {
                row.remove(field);
            }
            let at = row.get("created_at").and_then(Value::as_i64).unwrap_or_else(db::now_millis);
            let (wall, counter) = self.newest(entity, &id)?;
            let line = Line {
                id: format!("{}:seed{}-{entity}-{id}", self.device, self.run),
                clock: self.clock(wall, counter),
                at,
                device: self.device.clone(),
                actor: String::new(),
                entity: entity.into(),
                entity_id: id,
                project_id,
                op: "create".into(),
                field: String::new(),
                old: Value::Null,
                new: Value::Object(row),
            };
            self.add(&line)?;
            if let Some(labels) = labels {
                self.add(&Line {
                    id: format!("{}-labels", line.id),
                    clock: self.clock(wall, counter + 1),
                    op: "set".into(),
                    field: "label_ids".into(),
                    new: labels,
                    ..line
                })?;
            }
        }
        Ok(())
    }

    /// What an earlier build recorded as deleted and the other devices may still have.
    fn deleted(&self) -> Result<(), CoreError> {
        for ((entity, id), (wall, deleted)) in &self.earlier {
            if !deleted || self.known(entity, id)? || !row_here(self.conn, entity, id).is_empty() {
                continue;
            }
            self.add(&Line {
                id: format!("{}:seed{}-{entity}-{id}", self.device, self.run),
                clock: self.clock(*wall, 0),
                at: *wall,
                device: self.device.clone(),
                actor: String::new(),
                entity: entity.clone(),
                entity_id: id.clone(),
                project_id: if entity == "project" { id.clone() } else { String::new() },
                op: "delete".into(),
                field: String::new(),
                old: Value::Null,
                new: Value::Null,
            })?;
        }
        Ok(())
    }

    /// Whether the feed has the row being made or deleted.
    fn known(&self, entity: &str, id: &str) -> Result<bool, CoreError> {
        let sql = "SELECT EXISTS (SELECT 1 FROM field_clock WHERE entity = ?1 AND entity_id = ?2 AND field = '')";
        Ok(self.conn.prepare_cached(sql)?.query_row([entity, id], |row| row.get(0))?)
    }

    /// The newest edit known for the row, as a clock's wall time and counter. Other devices get the
    /// row as it is now, so it has to count as that new there too.
    fn newest(&self, entity: &str, id: &str) -> Result<(i64, u32), CoreError> {
        let fields = Clock::parse(&feed::current_clock(self.conn, entity, id, "")?);
        let earlier = self.earlier.get(&(entity.to_string(), id.to_string())).map_or(0, |(wall, _)| *wall);
        Ok(fields.map(|clock| (clock.wall, clock.counter)).unwrap_or_default().max((earlier, 0)))
    }

    fn clock(&self, wall: i64, counter: u32) -> String {
        Clock { wall, counter, device: self.device.clone() }.to_string()
    }

    fn project_of(&self, row: &Map<String, Value>, task: &str) -> Result<String, CoreError> {
        Ok(db::task(self.conn, row.get(task).and_then(Value::as_str).unwrap_or_default())?.project_id)
    }

    fn add(&self, line: &Line) -> Result<(), CoreError> {
        // The next edit here has to be newer than what this says.
        see_clock(self.conn, line)?;
        feed::insert_line(self.conn, line)
    }
}
