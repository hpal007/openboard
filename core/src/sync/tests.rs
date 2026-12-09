use super::command::*;
use super::service::*;
use super::*;
use crate::model::Priority;
use crate::store::ProjectStore;

fn temp_store() -> Device {
    let dir = std::env::temp_dir().join(format!("openboard-sync-{}", uuid::Uuid::new_v4()));
    let path = dir.join("OpenBoard.sqlite").to_string_lossy().into_owned();
    let store = ProjectStore::open(path.clone()).unwrap();
    (path, store)
}

type Device = (String, Arc<ProjectStore>);

fn pair() -> (Device, Device, SyncKey) {
    let key = SyncKey::generate().unwrap();
    let a = temp_store();
    let b = temp_store();
    Engine::open(&a.0).unwrap().turn_on(&key).unwrap();
    Engine::open(&b.0).unwrap().turn_on(&key).unwrap();
    (a, b, key)
}

/// The same exchange the network does, without the network.
fn exchange(a: &str, b: &str) {
    let a = Engine::open(a).unwrap();
    let b = Engine::open(b).unwrap();
    let (da, db_) = (a.device().unwrap(), b.device().unwrap());
    let (b_asks, a_asks) = (b.watermark(&da).unwrap(), a.watermark(&db_).unwrap());
    // A device that finds it was restored ends the exchange (see `notice_restore`).
    let (Ok(to_b), Ok(to_a)) = (a.export(b_asks, &db_), b.export(a_asks, &da)) else { return };
    b.take_in(&da, to_b).unwrap();
    a.take_in(&db_, to_a).unwrap();
}

fn dump(path: &str) -> String {
    let conn = Connection::open(path).unwrap();
    let mut out = String::new();
    for (table, keys) in TABLES {
        let order = keys.join(", ");
        let mut statement = conn.prepare(&format!("SELECT * FROM {table} ORDER BY {order}")).unwrap();
        let count = statement.column_count();
        let rows = statement
            .query_map([], |row| (0..count).map(|i| row.get::<_, Value>(i)).collect::<Result<Vec<_>, _>>())
            .unwrap();
        for row in rows {
            out.push_str(&format!("{table} {:?}\n", row.unwrap()));
        }
    }
    out
}

#[test]
fn keys_round_trip_and_forgive_typos() {
    let key = SyncKey::generate().unwrap();
    let shown = key.display();
    assert_eq!(shown.len(), 39, "{shown}");
    assert_eq!(SyncKey::parse(&shown).unwrap(), key);
    assert_eq!(SyncKey::parse(&shown.to_lowercase().replace('-', " ")).unwrap(), key);
    assert!(SyncKey::parse("ABCD").is_err());
}

#[test]
fn a_new_device_gets_everything() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let lanes = a.lanes(project.id.clone()).unwrap();
    let label = a.create_label(project.id.clone(), "Bug".into(), "red".into()).unwrap();
    let task = a.create_task(lanes[0].id.clone(), "Fix header".into(), false).unwrap();
    a.set_task_labels(task.id.clone(), vec![label.id.clone()]).unwrap();
    exchange(&pa, &pb);
    assert_eq!(dump(&pa), dump(&pb));
    let tasks = b.tasks(project.id.clone()).unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].label_ids, vec![label.id]);
}

#[test]
fn data_from_before_sync_comes_along() {
    let (pa, a) = temp_store();
    let project = a.create_project("Old".into()).unwrap();
    let (pb, b) = temp_store();
    let key = SyncKey::generate().unwrap();
    Engine::open(&pa).unwrap().turn_on(&key).unwrap();
    Engine::open(&pb).unwrap().turn_on(&key).unwrap();
    exchange(&pa, &pb);
    assert_eq!(b.projects(false).unwrap()[0].id, project.id);
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn edits_to_different_fields_both_survive() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let lane = a.lanes(project.id.clone()).unwrap()[0].id.clone();
    let task = a.create_task(lane, "Fix header".into(), false).unwrap();
    exchange(&pa, &pb);

    let mut on_a = a.tasks(project.id.clone()).unwrap()[0].clone();
    on_a.title = "Fix the header".into();
    a.update_task(on_a).unwrap();
    let mut on_b = b.tasks(project.id.clone()).unwrap()[0].clone();
    on_b.priority = Priority::High;
    b.update_task(on_b).unwrap();
    exchange(&pa, &pb);

    for store in [&a, &b] {
        let t = store.tasks(project.id.clone()).unwrap().into_iter().find(|t| t.id == task.id).unwrap();
        assert_eq!(t.title, "Fix the header");
        assert_eq!(t.priority, Priority::High);
    }
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn the_newer_edit_of_one_field_wins() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let lane = a.lanes(project.id.clone()).unwrap()[0].id.clone();
    a.create_task(lane, "Original".into(), false).unwrap();
    exchange(&pa, &pb);
    let mut first = a.tasks(project.id.clone()).unwrap()[0].clone();
    first.title = "From A".into();
    a.update_task(first).unwrap();
    std::thread::sleep(Duration::from_millis(5));
    let mut second = b.tasks(project.id.clone()).unwrap()[0].clone();
    second.title = "From B".into();
    b.update_task(second).unwrap();
    exchange(&pa, &pb);
    assert_eq!(a.tasks(project.id.clone()).unwrap()[0].title, "From B");
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn a_deletion_beats_an_edit_made_meanwhile() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let lane = a.lanes(project.id.clone()).unwrap()[0].id.clone();
    let task = a.create_task(lane, "Doomed".into(), false).unwrap();
    exchange(&pa, &pb);
    a.delete_task(task.id.clone()).unwrap();
    let mut edited = b.tasks(project.id.clone()).unwrap()[0].clone();
    edited.title = "Still here?".into();
    b.update_task(edited).unwrap();
    exchange(&pa, &pb);
    assert!(a.tasks(project.id.clone()).unwrap().is_empty());
    assert!(b.tasks(project.id.clone()).unwrap().is_empty());
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn a_task_added_to_a_project_deleted_elsewhere_goes_too() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    exchange(&pa, &pb);
    a.delete_project(project.id.clone()).unwrap();
    let lane = b.lanes(project.id.clone()).unwrap()[0].id.clone();
    b.create_task(lane, "Orphan".into(), false).unwrap();
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    assert!(a.projects(true).unwrap().is_empty());
    assert!(b.projects(true).unwrap().is_empty());
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn labels_taken_off_and_put_back_stay_on() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let lane = a.lanes(project.id.clone()).unwrap()[0].id.clone();
    let label = a.create_label(project.id.clone(), "Bug".into(), "red".into()).unwrap();
    let task = a.create_task(lane, "Fix".into(), false).unwrap();
    a.set_task_labels(task.id.clone(), vec![label.id.clone()]).unwrap();
    exchange(&pa, &pb);
    a.set_task_labels(task.id.clone(), vec![]).unwrap();
    exchange(&pa, &pb);
    assert!(b.tasks(project.id.clone()).unwrap()[0].label_ids.is_empty());
    a.set_task_labels(task.id.clone(), vec![label.id.clone()]).unwrap();
    exchange(&pa, &pb);
    assert_eq!(b.tasks(project.id.clone()).unwrap()[0].label_ids, vec![label.id]);
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn tasks_made_apart_get_different_numbers() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    exchange(&pa, &pb);
    let lane = a.lanes(project.id.clone()).unwrap()[0].id.clone();
    a.create_task(lane.clone(), "On A".into(), false).unwrap();
    b.create_task(lane.clone(), "On B".into(), false).unwrap();
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    let mut numbers: Vec<i64> = a.tasks(project.id.clone()).unwrap().iter().map(|t| t.number).collect();
    numbers.sort();
    assert_eq!(numbers, vec![1, 2]);
    assert_eq!(dump(&pa), dump(&pb));
    let next = b.create_task(lane, "Next".into(), false).unwrap();
    assert_eq!(next.number, 3);
}

#[test]
fn projects_made_apart_get_different_keys() {
    let ((pa, a), (pb, b), _) = pair();
    a.create_project("Website".into()).unwrap();
    b.create_project("Website".into()).unwrap();
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    let mut keys: Vec<String> = a.projects(false).unwrap().into_iter().map(|p| p.key).collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), 2);
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn three_devices_meet_through_the_middle_one() {
    let key = SyncKey::generate().unwrap();
    let (pa, a) = temp_store();
    let (pb, _) = temp_store();
    let (pc, c) = temp_store();
    for path in [&pa, &pb, &pc] {
        Engine::open(path).unwrap().turn_on(&key).unwrap();
    }
    let project = a.create_project("Relay".into()).unwrap();
    exchange(&pa, &pb);
    exchange(&pb, &pc);
    assert_eq!(c.projects(false).unwrap()[0].id, project.id);
    assert_eq!(dump(&pa), dump(&pc));
}

#[test]
fn devices_sync_over_tcp_and_a_wrong_key_gets_nothing() {
    let ((pa, a), (pb, b), key) = pair();
    let project = a.create_project("Over the wire".into()).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server_path = pa.clone();
    let server_key = key.clone();
    let server = std::thread::spawn(move || {
        let engine = Engine::open(&server_path).unwrap();
        for _ in 0..2 {
            let (stream, _) = listener.accept().unwrap();
            let me = Hello::mine(&engine, "A").unwrap();
            let _ = sync_as_server(|| Engine::open(&server_path), &server_key, &me, stream);
        }
    });
    let wrong = SyncKey::generate().unwrap();
    let engine = Engine::open(&pb).unwrap();
    assert!(sync_as_client(&engine, &wrong, "B", address, &HashSet::new()).is_err());
    let outcome = sync_as_client(&engine, &key, "B", address, &HashSet::new());
    assert!(matches!(outcome, Ok(Outcome::Synced(_))));
    server.join().unwrap();
    assert_eq!(b.projects(false).unwrap()[0].id, project.id);
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn a_field_from_a_newer_app_waits_until_this_one_has_it() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    exchange(&pa, &pb);
    // A's app is newer: its project table has a column B's doesn't have yet.
    let newer = Engine::open(&pa).unwrap();
    newer.conn.execute_batch("ALTER TABLE project ADD COLUMN motto TEXT").unwrap();
    newer.refresh().unwrap();
    newer.conn.execute("UPDATE project SET motto = 'Ship it' WHERE id = ?1", [&project.id]).unwrap();
    a.rename_project(project.id.clone(), "Site".into()).unwrap();
    exchange(&pa, &pb);
    assert_eq!(b.projects(false).unwrap()[0].name, "Site", "known fields still arrive");
    // B updates; the field it skipped comes over at the next sync.
    let updated = Engine::open(&pb).unwrap();
    updated.conn.execute_batch("ALTER TABLE project ADD COLUMN motto TEXT").unwrap();
    updated.refresh().unwrap();
    exchange(&pa, &pb);
    let motto: Option<String> =
        updated.conn.query_row("SELECT motto FROM project WHERE id = ?1", [&project.id], |r| r.get(0)).unwrap();
    assert_eq!(motto.as_deref(), Some("Ship it"));
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn devices_on_different_sync_versions_say_so_and_swap_nothing() {
    let ((pa, a), (pb, b), key) = pair();
    a.create_project("Not yet".into()).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut channel = Channel::server(stream, &key).unwrap();
        let _: Hello = channel.read().unwrap();
        let engine = Engine::open(&pa).unwrap();
        let future = Hello { protocol: PROTOCOL + 1, ..Hello::mine(&engine, "Future Mac").unwrap() };
        channel.write(&future).unwrap();
    });
    let engine = Engine::open(&pb).unwrap();
    let outcome = sync_as_client(&engine, &engine.key().unwrap().unwrap(), "B", address, &HashSet::new());
    server.join().unwrap();
    let Err((Some(them), error)) = outcome else { panic!("expected a version error") };
    assert_eq!(them.name, "Future Mac");
    assert!(error.contains("Update OpenBoard on this device"), "{error}");
    assert!(b.projects(false).unwrap().is_empty());
}

#[test]
fn a_hello_from_before_versions_reads_as_version_one() {
    let hello: Hello = serde_json::from_str(r#"{"device":"d","name":"Old Mac"}"#).unwrap();
    assert_eq!(hello.protocol, 1);
    assert!(hello.mismatch().unwrap().contains("Update OpenBoard on Old Mac"));
}

fn foreign_keys_hold(path: &str) {
    let conn = Connection::open(path).unwrap();
    let broken: Vec<String> = conn
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(broken.is_empty(), "rows with a missing parent: {broken:?}");
}

fn task_on(store: &ProjectStore, project: &str, id: &str) -> Option<crate::model::TaskItem> {
    store.tasks(project.to_string()).unwrap().into_iter().find(|t| t.id == id)
}

#[test]
fn a_task_pointed_at_a_module_or_cycle_deleted_elsewhere_stays() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let lane = a.lanes(project.id.clone()).unwrap()[1].id.clone();
    let task = a.create_task(lane, "Keep me".into(), false).unwrap();
    let module = a.create_module(project.id.clone(), "Launch".into(), String::new()).unwrap();
    let cycle = a.create_cycle(project.id.clone(), "Week 1".into(), "2026-01-01".into(), "2026-01-07".into()).unwrap();
    exchange(&pa, &pb);
    a.delete_module(module.id.clone()).unwrap();
    a.delete_cycle(cycle.id.clone()).unwrap();
    let mut edited = task_on(&b, &project.id, &task.id).unwrap();
    edited.module_id = Some(module.id.clone());
    edited.cycle_id = Some(cycle.id.clone());
    b.update_task(edited).unwrap();
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    for store in [&a, &b] {
        let kept = task_on(store, &project.id, &task.id).expect("the task survives");
        assert_eq!((kept.module_id, kept.cycle_id), (None, None));
    }
    foreign_keys_hold(&pa);
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn a_task_moved_into_a_lane_deleted_elsewhere_goes_to_the_backlog() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let lanes = a.lanes(project.id.clone()).unwrap();
    let (backlog, todo, doing) = (lanes[0].id.clone(), lanes[1].id.clone(), lanes[2].id.clone());
    let task = a.create_task(todo.clone(), "Keep me".into(), false).unwrap();
    exchange(&pa, &pb);
    a.delete_lane(doing.clone(), todo.clone()).unwrap();
    b.move_task(task.id.clone(), doing.clone(), 0).unwrap();
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    for store in [&a, &b] {
        let kept = task_on(store, &project.id, &task.id).expect("the task survives");
        assert_eq!(kept.lane_id, backlog);
        assert_eq!(kept.status, crate::model::TaskStatus::Backlog);
    }
    foreign_keys_hold(&pa);
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn deleting_a_lane_keeps_the_labels_pins_and_history_of_its_tasks() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let lanes = a.lanes(project.id.clone()).unwrap();
    let (todo, doing) = (lanes[1].id.clone(), lanes[2].id.clone());
    let label = a.create_label(project.id.clone(), "Bug".into(), "red".into()).unwrap();
    let task = a.create_task(doing.clone(), "Labelled".into(), false).unwrap();
    a.set_task_labels(task.id.clone(), vec![label.id.clone()]).unwrap();
    a.pin_item(crate::model::PinKind::Task, task.id.clone()).unwrap();
    exchange(&pa, &pb);
    b.move_task(task.id.clone(), todo.clone(), 0).unwrap();
    b.move_task(task.id.clone(), doing.clone(), 0).unwrap();
    let history = b.task_history(task.id.clone()).unwrap().len();
    exchange(&pa, &pb);
    a.delete_lane(doing.clone(), todo.clone()).unwrap();
    exchange(&pa, &pb);
    Engine::open(&pb).unwrap().refresh().unwrap();
    exchange(&pa, &pb);
    for store in [&a, &b] {
        let kept = task_on(store, &project.id, &task.id).unwrap();
        assert_eq!(kept.lane_id, todo);
        assert_eq!(kept.label_ids, vec![label.id.clone()]);
        assert_eq!(store.pins(project.id.clone()).unwrap().len(), 1);
    }
    assert_eq!(b.task_history(task.id.clone()).unwrap().len(), history);
    foreign_keys_hold(&pb);
    assert_eq!(dump(&pa), dump(&pb));
}

fn insert_pin(store: &str, id: &str, project: &str, task: &str) {
    let conn = Connection::open(store).unwrap();
    conn.execute(
        "INSERT INTO pin (id, project_id, task_id, sort_order) VALUES (?1, ?2, ?3, 0)",
        params![id, project, task],
    )
    .unwrap();
}

#[test]
fn unpinning_and_pinning_again_stays_pinned() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let lane = a.lanes(project.id.clone()).unwrap()[1].id.clone();
    let task = a.create_task(lane, "Pinned".into(), false).unwrap();
    insert_pin(&pa, "zzzz", &project.id, &task.id);
    exchange(&pa, &pb);
    a.unpin_item(crate::model::PinKind::Task, task.id.clone()).unwrap();
    // The new pin's id sorts before the old one's.
    insert_pin(&pa, "aaaa", &project.id, &task.id);
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    for store in [&a, &b] {
        let pins = store.pins(project.id.clone()).unwrap();
        assert_eq!(pins.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), vec!["aaaa"]);
    }
    assert_eq!(dump(&pa), dump(&pb));
}

fn cell(t: &str, r: &str, c: &str, v: Val, h: i64, d: &str) -> Cell {
    Cell { t: t.into(), r: r.into(), c: c.into(), v, h, d: d.into() }
}

#[test]
fn a_row_that_cant_be_written_is_neither_kept_nor_deleted() {
    let ((pa, a), _, _) = pair();
    let engine = Engine::open(&pa).unwrap();
    let h = now_us();
    // A project with only its id: its other fields are NOT NULL, so it can't be written.
    let partial = vec![
        cell("project", "p1", "id", Val::S("p1".into()), h, "peer"),
        cell("project", "p1", DELETED, Val::I(0), h, "peer"),
    ];
    engine.take_in("peer", Batch { cells: partial.clone(), upto: 5 }).unwrap();
    assert_eq!(engine.watermark("peer").unwrap(), 5, "it can never be written, so it isn't asked for again");
    let version = engine.data_version();
    engine.take_in("peer", Batch { cells: partial, upto: 5 }).unwrap();
    assert_eq!(engine.data_version(), version, "sent again, it commits nothing");
    engine.refresh().unwrap();
    let recorded: i64 =
        engine.conn.query_row("SELECT count(*) FROM sync_cell WHERE row_id = 'p1'", [], |row| row.get(0)).unwrap();
    assert_eq!(recorded, 0, "no fields kept and no deletion made up");
    assert!(a.projects(true).unwrap().is_empty());
}

#[test]
fn status_follows_the_lane_after_moves_made_apart() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let todo = a.lanes(project.id.clone()).unwrap()[1].id.clone();
    let review = a.create_lane(project.id.clone(), "Review".into(), crate::model::TaskStatus::Todo).unwrap();
    let task = a.create_task(todo.clone(), "Moved twice".into(), false).unwrap();
    exchange(&pa, &pb);
    b.set_task_status(task.id.clone(), crate::model::TaskStatus::Done).unwrap();
    std::thread::sleep(Duration::from_millis(5));
    a.move_task(task.id.clone(), review.id.clone(), 0).unwrap();
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    for store in [&a, &b] {
        let t = task_on(store, &project.id, &task.id).unwrap();
        assert_eq!(t.lane_id, review.id);
        assert_eq!((t.status, t.completed_at), (crate::model::TaskStatus::Todo, None));
    }
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn a_field_with_a_clock_far_ahead_is_turned_away() {
    let ((pa, a), _, _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let engine = Engine::open(&pa).unwrap();
    for h in [i64::MAX, now_us() + 3_600_000_000, -1] {
        let poisoned = vec![cell("project", &project.id, "name", Val::S("Poisoned".into()), h, "peer")];
        let taken = engine.take_in("peer", Batch { cells: poisoned, upto: 9 }).unwrap();
        assert!(taken.problem.is_some());
    }
    assert_eq!(engine.watermark("peer").unwrap(), 0, "the peer sends them again later");
    a.rename_project(project.id.clone(), "Still works".into()).unwrap();
    let batch = engine.export(0, "peer").unwrap();
    assert!(batch.cells.iter().all(|c| c.h < now_us() + MAX_AHEAD_US));
    assert_eq!(a.projects(false).unwrap()[0].name, "Still works");
}

#[test]
fn broken_clocks_already_recorded_are_stamped_again_not_dropped() {
    let conn = Connection::open_in_memory().unwrap();
    add_sync_tables(&conn).unwrap();
    conn.execute_batch(&format!(
        "INSERT INTO sync_meta VALUES ('device', 'me');
         INSERT INTO sync_cell VALUES ('project', 'a', 'name', 'Fine', 5, 'd', 1);
         INSERT INTO sync_cell VALUES ('project', 'b', 'name', 'Float', 9.3e18, 'd', 2);
         INSERT INTO sync_cell VALUES ('task', 'c', '{DELETED}', 1, {}, 'd', 100000);",
        now_us() + 3_600_000_000
    ))
    .unwrap();
    let before = now_us() - 1_000_000;
    check_sync_clocks(&conn).unwrap();
    let rows: Vec<(String, Value, i64, String, i64)> = conn
        .prepare("SELECT row_id, value, hlc, device, seq FROM sync_cell ORDER BY row_id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows[0], ("a".into(), Value::Text("Fine".into()), 5, "d".into(), 1));
    for (row, value) in [(&rows[1], Value::Text("Float".into())), (&rows[2], Value::Integer(1))] {
        assert_eq!(row.1, value, "the value stays, a deletion included");
        assert!(row.2 >= before && row.2 <= now_us() + 1_000_000, "stamped now");
        assert_eq!(row.3, "me", "as this device's own write, so it's sent to the device that made it too");
        assert!(row.4 > 100000, "change numbers never go back");
    }
    assert!(conn.execute("INSERT INTO sync_cell VALUES ('project', 'd', 'name', 'x', 1.5, 'd', 4)", []).is_err());
}

#[test]
fn reset_records_the_data_again() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    exchange(&pa, &pb);
    Engine::open(&pb).unwrap().reset().unwrap();
    assert_eq!(Engine::open(&pb).unwrap().watermark(&Engine::open(&pa).unwrap().device().unwrap()).unwrap(), 0);
    a.rename_project(project.id.clone(), "After reset".into()).unwrap();
    exchange(&pa, &pb);
    assert_eq!(b.projects(false).unwrap()[0].name, "After reset");
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn a_watermark_never_moves_back() {
    let ((pa, _), _, _) = pair();
    let engine = Engine::open(&pa).unwrap();
    engine.take_in("peer", Batch { cells: Vec::new(), upto: 10 }).unwrap();
    engine.take_in("peer", Batch { cells: Vec::new(), upto: 4 }).unwrap();
    assert_eq!(engine.watermark("peer").unwrap(), 10);
}

#[test]
fn values_that_dont_fit_their_column_are_turned_away() {
    let ((pa, a), _, _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let lane = a.lanes(project.id.clone()).unwrap()[1].id.clone();
    a.create_task(lane, "Task".into(), false).unwrap();
    let engine = Engine::open(&pa).unwrap();
    let h = now_us();
    let bad = vec![
        // A blob where the name is text: the projects could no longer be read.
        cell("project", &project.id, "name", Val::B(vec![1, 2, 3]), h, "peer"),
        // A key that isn't the row's own would move the row to another id.
        cell("project", &project.id, "id", Val::S("someone-else".into()), h, "peer"),
        // Text where a number goes, and nothing where something must be.
        cell("project", &project.id, "sort_order", Val::S("first".into()), h, "peer"),
        cell("project", &project.id, "key", Val::N, h, "peer"),
        cell("project", &project.id, DELETED, Val::I(7), h, "peer"),
    ];
    let taken = engine.take_in("peer", Batch { cells: bad, upto: 3 }).unwrap();
    assert!(taken.problem.is_some());
    let projects = a.projects(false).unwrap();
    assert_eq!((projects[0].id.as_str(), projects[0].name.as_str()), (project.id.as_str(), "Website"));
    assert_eq!(a.tasks(project.id.clone()).unwrap().len(), 1);
    assert_eq!(engine.watermark("peer").unwrap(), 3, "they can never be written, so they aren't asked for again");
}

#[test]
fn the_sample_data_syncs_whole() {
    let ((pa, a), (pb, _), _) = pair();
    a.import_json(include_str!("../../../samples/sample-data.json").into(), crate::transfer::ImportMode::Replace)
        .unwrap();
    exchange(&pa, &pb);
    assert_eq!(dump(&pa), dump(&pb));
    assert!(Engine::open(&pb).unwrap().watermark(&Engine::open(&pa).unwrap().device().unwrap()).unwrap() > 0);
}

/// A server reading the first hello from a raw connection that sends `bytes`, slowly if asked.
fn first_hello_after(bytes: Vec<u8>, pause: Duration) -> (std::io::Result<Hello>, Duration) {
    let key = SyncKey::generate().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let group = key.group();
    let client = std::thread::spawn(move || {
        let mut stream = TcpStream::connect(address).unwrap();
        let mut preamble = MAGIC.to_vec();
        preamble.extend_from_slice(group.as_bytes());
        preamble.extend_from_slice(&[7u8; 16]);
        stream.write_all(&preamble).unwrap();
        let mut answer = [0u8; 24];
        let _ = stream.read_exact(&mut answer);
        for byte in bytes {
            if stream.write_all(&[byte]).is_err() {
                break;
            }
            std::thread::sleep(pause);
        }
    });
    let (stream, _) = listener.accept().unwrap();
    let started = Instant::now();
    let result = Channel::server_within(stream, &key, Duration::from_millis(600)).and_then(|mut c| c.read::<Hello>());
    let took = started.elapsed();
    drop(client);
    (result, took)
}

#[test]
fn a_stranger_cant_send_much_or_hold_on() {
    // An oversized first message is refused from its length, before any of it is read.
    let (result, took) = first_hello_after((1u32 << 20).to_be_bytes().to_vec(), Duration::ZERO);
    assert!(result.unwrap_err().to_string().contains("too large"));
    assert!(took < Duration::from_millis(500));
    // A message cut short.
    let mut truncated = 100u32.to_be_bytes().to_vec();
    truncated.extend_from_slice(&[0u8; 10]);
    let (result, _) = first_hello_after(truncated, Duration::ZERO);
    assert!(result.is_err());
    // A byte now and then doesn't keep the connection: the handshake has one deadline.
    let (result, took) =
        first_hello_after(vec![0, 0, 0, 50, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10], Duration::from_millis(100));
    assert!(result.is_err());
    assert!(took < Duration::from_millis(1000), "{took:?}");
}

#[test]
fn a_big_batch_goes_in_parts() {
    let ((pa, a), (pb, b), key) = pair();
    let project = a.create_project("Big".into()).unwrap();
    let lane = a.lanes(project.id.clone()).unwrap()[1].id.clone();
    let notes = "x".repeat(300_000);
    for i in 0..40 {
        let mut task = a.create_task(lane.clone(), format!("Task {i}"), false).unwrap();
        task.notes = notes.clone();
        a.update_task(task).unwrap();
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server_key = key.clone();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let me = Hello::mine(&Engine::open(&pa).unwrap(), "A").unwrap();
        sync_as_server(|| Engine::open(&pa), &server_key, &me, stream).map(|_| ()).map_err(|(_, e)| e)
    });
    let engine = Engine::open(&pb).unwrap();
    assert!(matches!(sync_as_client(&engine, &key, "B", address, &HashSet::new()), Ok(Outcome::Synced(_))));
    server.join().unwrap().unwrap();
    assert_eq!(b.tasks(project.id.clone()).unwrap().len(), 40);
}

#[test]
fn a_value_bigger_than_a_message_still_goes_over() {
    let ((pa, a), (pb, b), key) = pair();
    let project = a.create_project("Huge".into()).unwrap();
    let lane = a.lanes(project.id.clone()).unwrap()[1].id.clone();
    let mut task = a.create_task(lane, "A pasted image".into(), false).unwrap();
    task.notes = "A".repeat(MAX_FRAME + (1 << 20));
    a.update_task(task.clone()).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server_key = key.clone();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let me = Hello::mine(&Engine::open(&pa).unwrap(), "A").unwrap();
        sync_as_server(|| Engine::open(&pa), &server_key, &me, stream).map(|_| ()).map_err(|(_, e)| e)
    });
    let engine = Engine::open(&pb).unwrap();
    let outcome = sync_as_client(&engine, &key, "B", address, &HashSet::new());
    assert!(matches!(outcome, Ok(Outcome::Synced(_))), "{:?}", outcome.err());
    server.join().unwrap().unwrap();
    assert_eq!(task_on(&b, &project.id, &task.id).unwrap().notes.len(), task.notes.len());
}

#[test]
fn only_a_few_devices_are_answered_at_once() {
    let shared = Arc::new(Shared {
        path: String::new(),
        name: "A".into(),
        stop: AtomicBool::new(false),
        state: Mutex::new(State::default()),
        signal: Condvar::new(),
    });
    let one: IpAddr = "10.0.0.1".parse().unwrap();
    let first = Session::begin(&shared, one).unwrap();
    let _second = Session::begin(&shared, one).unwrap();
    assert!(Session::begin(&shared, one).is_none(), "two at a time from one address");
    drop(first);
    assert!(Session::begin(&shared, one).is_some());
    let others: Vec<Session> =
        (2..20).filter_map(|i| Session::begin(&shared, format!("10.0.0.{i}").parse().unwrap())).collect();
    assert_eq!(others.len() + 1, MAX_SESSIONS, "the one held above and these");
}

#[test]
fn only_this_persons_tailnet_nodes_are_called() {
    let node = |user: i64, online: bool, extra: serde_json::Value| {
        let mut peer = serde_json::json!({
            "HostName": format!("node-{user}"), "UserID": user, "Online": online,
            "TailscaleIPs": ["100.64.0.9", "fd7a:115c:a1e0::9"],
        });
        for (k, v) in extra.as_object().unwrap() {
            peer[k] = v.clone();
        }
        peer
    };
    let status = serde_json::json!({
        "Self": { "UserID": 1 },
        "Peer": {
            "mine": node(1, true, serde_json::json!({})),
            "asleep": node(1, false, serde_json::json!({})),
            "coworker": node(2, true, serde_json::json!({})),
            "shared-in": node(1, true, serde_json::json!({ "ShareeNode": true })),
            "tagged": node(1, true, serde_json::json!({ "Tags": ["tag:server"] })),
        }
    });
    let peers = own_tailnet_peers(&status);
    assert_eq!(peers, vec![("node-1".to_string(), "100.64.0.9".parse().unwrap())]);
    assert!(own_tailnet_peers(&serde_json::json!({ "Peer": {} })).is_empty());
}

#[test]
fn an_idle_exchange_writes_nothing() {
    let ((pa, a), (pb, _), _) = pair();
    a.create_project("Website".into()).unwrap();
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    let watchers: Vec<Connection> = [&pa, &pb].iter().map(|p| Connection::open(p).unwrap()).collect();
    let versions = |conns: &[Connection]| -> Vec<i64> {
        conns.iter().map(|c| c.query_row("PRAGMA data_version", [], |r| r.get(0)).unwrap()).collect()
    };
    let before = versions(&watchers);
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    assert_eq!(versions(&watchers), before, "nothing was committed");
}

#[test]
fn nothing_listens_or_announces_without_a_key() {
    let (path, _) = temp_store();
    let service = SyncService::start(path, "A".into()).unwrap();
    std::thread::sleep(Duration::from_millis(2500));
    {
        let state = service.shared.state.lock().unwrap();
        assert!(!state.listening && !state.announcing);
    }
    assert!(service.status().key.is_none());
    service.stop();
}

/// `cargo test --release --lib sync_cost -- --ignored --nocapture`: store size, a task's write
/// time, and turning on / refreshing, with 4,000 labelled tasks.
#[test]
#[ignore]
fn sync_cost() {
    let (path, store) = temp_store();
    let project = store.create_project("Big".into()).unwrap();
    let lanes = store.lanes(project.id.clone()).unwrap();
    let label = store.create_label(project.id.clone(), "Bug".into(), "red".into()).unwrap();
    for i in 0..4000 {
        let task = store.create_task(lanes[1 + i % 3].id.clone(), format!("Task {i}"), false).unwrap();
        store.set_task_labels(task.id, vec![label.id.clone()]).unwrap();
    }
    let size = |path: &str| {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
        std::fs::metadata(path).unwrap().len() as f64 / 1e6
    };
    let before = size(&path);
    let started = Instant::now();
    for i in 0..20 {
        store.create_task(lanes[1].id.clone(), format!("Before {i}"), false).unwrap();
    }
    let create_off = started.elapsed() / 20;
    let started = Instant::now();
    Engine::open(&path).unwrap().turn_on(&SyncKey::generate().unwrap()).unwrap();
    let turn_on = started.elapsed();
    let started = Instant::now();
    Engine::open(&path).unwrap().refresh().unwrap();
    let refresh = started.elapsed();
    let started = Instant::now();
    for i in 0..20 {
        store.create_task(lanes[1].id.clone(), format!("More {i}"), false).unwrap();
    }
    let create = started.elapsed() / 20;
    if std::env::var_os("SYNC_COST_KEEP").is_some() {
        eprintln!("store at {path}");
    }
    eprintln!(
        "size {before:.1} MB -> {:.1} MB, turn on {turn_on:?}, refresh {refresh:?}, create_task {create_off:?} -> {create:?}",
        size(&path)
    );
}

#[test]
fn the_compact_record_keeps_what_was_recorded() {
    let conn = Connection::open_in_memory().unwrap();
    add_sync_tables(&conn).unwrap();
    check_sync_clocks(&conn).unwrap();
    conn.execute_batch(
        "INSERT INTO sync_meta VALUES ('device', 'me');
         INSERT INTO sync_cell VALUES ('project', 'a', 'name', 'Kept', 5, 'other', 7);
         INSERT INTO sync_cell VALUES ('project', 'a', '_del', 0, 5, 'other', 7);
         INSERT INTO sync_cell VALUES ('project', 'b', 'name', 'Gone', 6, 'me', 8);
         INSERT INTO sync_cell VALUES ('project', 'b', '_del', 1, 9, 'me', 9);",
    )
    .unwrap();
    compact_sync_cell(&conn).unwrap();
    let cells: Vec<(String, String, i64, String)> = conn
        .prepare(
            "SELECT c.row_id, c.col, c.seq, d.uuid FROM sync_cell c JOIN sync_device d ON d.id = c.device
             ORDER BY c.row_id, c.col",
        )
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let expected = [("a", "_del", 7, "other"), ("a", "name", 7, "other"), ("b", "_del", 9, "me")];
    assert_eq!(
        cells,
        expected.map(|(r, c, s, d)| (r.to_string(), c.to_string(), s, d.to_string())).to_vec(),
        "a deleted row keeps only its mark"
    );
    let clock: (i64, i64, String) = conn
        .query_row("SELECT c.hlc, c.seq, d.uuid FROM sync_clock c JOIN sync_device d ON d.id = c.device", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap();
    assert_eq!(clock, (9, 9, "me".to_string()));
}

#[test]
fn a_deleted_row_keeps_only_its_mark_and_launch_records_nothing_new() {
    let ((pa, a), _, _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let lane = a.lanes(project.id.clone()).unwrap()[1].id.clone();
    let task = a.create_task(lane, "Short-lived".into(), false).unwrap();
    a.delete_task(task.id.clone()).unwrap();
    let engine = Engine::open(&pa).unwrap();
    let cols: Vec<String> = engine
        .conn
        .prepare("SELECT col FROM sync_cell WHERE row_id = ?1")
        .unwrap()
        .query_map([&task.id], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(cols, vec![DELETED]);
    let before = engine.local_seq();
    engine.refresh().unwrap();
    assert_eq!(engine.local_seq(), before, "the triggers already fit: nothing is recorded again");
}

#[test]
fn the_older_item_keeps_its_key_and_number() {
    let ((pa, a), (pb, b), _) = pair();
    let first = a.create_project("Website".into()).unwrap();
    std::thread::sleep(Duration::from_millis(5));
    let second = b.create_project("Website".into()).unwrap();
    let lane = b.lanes(second.id.clone()).unwrap()[1].id.clone();
    let moved = b.create_task(lane, "Renamed".into(), false).unwrap();
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    for store in [&a, &b] {
        let projects = store.projects(false).unwrap();
        let key = |id: &str| projects.iter().find(|p| p.id == id).unwrap().key.clone();
        assert_eq!(key(&first.id), "WEB", "the project made first keeps its key");
        assert_ne!(key(&second.id), "WEB");
    }
    let history = b.task_history(moved.id.clone()).unwrap();
    let change = history.iter().find(|c| c.field == "id").expect("the new id is in the history");
    assert_eq!(change.old_value, "WEB-1");

    let lane = a.lanes(first.id.clone()).unwrap()[1].id.clone();
    exchange(&pa, &pb);
    let older = a.create_task(lane.clone(), "Made first".into(), false).unwrap();
    std::thread::sleep(Duration::from_millis(5));
    let newer = b.create_task(lane, "Made second".into(), false).unwrap();
    assert_eq!(older.number, newer.number);
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    for store in [&a, &b] {
        assert_eq!(task_on(store, &first.id, &older.id).unwrap().number, older.number);
        assert_ne!(task_on(store, &first.id, &newer.id).unwrap().number, older.number);
    }
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn the_key_stays_out_of_status_and_argv() {
    let ((pa, _), _, key) = pair();
    let engine = Engine::open(&pa).unwrap();
    assert!(status_json(&engine, false).unwrap().get("key").is_none());
    assert_eq!(status_json(&engine, true).unwrap()["key"], key.display());
    let typed = format!("{}\n", key.display().to_lowercase());
    assert_eq!(read_key(&mut typed.as_bytes()).unwrap(), key);
    let refused = run_command(&pa, &["join".to_string(), key.display()]);
    assert_eq!(refused, 1, "a key on the command line is refused");
}

#[test]
fn changing_the_key_keeps_the_data_and_starts_a_new_group() {
    let ((pa, a), _, key) = pair();
    a.create_project("Website".into()).unwrap();
    let service = SyncService::start(pa.clone(), "A".into()).unwrap();
    let new = service.change_key().unwrap();
    service.stop();
    let engine = Engine::open(&pa).unwrap();
    let now = engine.key().unwrap().unwrap();
    assert_eq!(now.display(), new);
    assert_ne!(now.group(), key.group());
    assert_eq!(a.projects(false).unwrap().len(), 1);
}

#[test]
fn a_copied_store_is_another_device() {
    let ((pa, _), _, _) = pair();
    let original = Engine::open(&pa).unwrap().device().unwrap();
    let copy = std::env::temp_dir().join(format!("openboard-copy-{}.sqlite", uuid::Uuid::new_v4()));
    Connection::open(&pa).unwrap().execute("VACUUM INTO ?1", [copy.to_string_lossy()]).unwrap();
    let copy = copy.to_string_lossy().into_owned();
    let moved = Engine::open(&copy).unwrap().device().unwrap();
    assert_ne!(moved, original);
    assert_eq!(Engine::open(&copy).unwrap().device().unwrap(), moved, "and keeps its new id");
    assert_eq!(Engine::open(&pa).unwrap().device().unwrap(), original);
}

#[test]
fn an_exchange_after_sync_was_turned_off_takes_nothing_in() {
    let ((pa, a), (pb, b), key) = pair();
    a.create_project("Website".into()).unwrap();
    let (ea, eb) = (Engine::open(&pa).unwrap(), Engine::open(&pb).unwrap());
    let batch = ea.export_under(&key, 0, &eb.device().unwrap()).unwrap();
    eb.turn_off().unwrap();
    assert!(eb.take_in_under(Some(&key), &ea.device().unwrap(), batch).is_err());
    assert!(eb.export_under(&key, 0, &ea.device().unwrap()).is_err());
    assert!(b.projects(false).unwrap().is_empty());
}

#[test]
fn status_tells_devices_apart_and_counts_other_keys_nearby() {
    let (path, _) = temp_store();
    let service = SyncService::start(path, "A".into()).unwrap();
    service.stop();
    {
        let mut state = service.shared.state.lock().unwrap();
        let key = SyncKey::generate().unwrap();
        let (mine, other) = (key.tag("5a17"), SyncKey::generate().unwrap().tag("5a17"));
        state.key = Some(key);
        state.lan.insert("x".into(), LanPeer { salt: "5a17".into(), group: mine, addresses: Vec::new() });
        state.lan.insert("y".into(), LanPeer { salt: "5a17".into(), group: other, addresses: Vec::new() });
    }
    service.shared.record("device-1", "MacBook", "Wi-Fi", None);
    service.shared.record("device-2", "MacBook", "Wi-Fi", None);
    let status = service.status();
    let ids: Vec<&str> = status.peers.iter().map(|p| p.device_id.as_str()).collect();
    assert_eq!(ids, vec!["device-1", "device-2"]);
    assert_eq!(status.other_keys_nearby, 1);
}

#[test]
fn turning_off_and_on_again_catches_up() {
    let ((pa, a), (pb, b), key) = pair();
    let project = a.create_project("Website".into()).unwrap();
    exchange(&pa, &pb);
    Engine::open(&pa).unwrap().turn_off().unwrap();
    a.rename_project(project.id.clone(), "Renamed offline".into()).unwrap();
    Engine::open(&pa).unwrap().turn_on(&key).unwrap();
    exchange(&pa, &pb);
    assert_eq!(b.projects(false).unwrap()[0].name, "Renamed offline");
}

#[test]
fn the_children_of_a_held_parent_wait_with_it() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let lanes = a.lanes(project.id.clone()).unwrap();
    a.create_label(project.id.clone(), "Bug".into(), "red".into()).unwrap();
    a.create_task(lanes[1].id.clone(), "Child".into(), false).unwrap();
    // A's clock ran an hour fast for one rename: B can't write the project yet.
    Connection::open(&pa)
        .unwrap()
        .execute(
            "UPDATE sync_cell SET hlc = ?2 WHERE tbl = 'project' AND row_id = ?1 AND col = 'name'",
            params![project.id, now_us() + 3_600_000_000],
        )
        .unwrap();
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    let deletions: i64 = Engine::open(&pb)
        .unwrap()
        .conn
        .query_row(&format!("SELECT count(*) FROM sync_cell WHERE col = '{DELETED}' AND value = 1"), [], |r| r.get(0))
        .unwrap();
    assert_eq!(deletions, 0, "nothing deleted on B");
    assert_eq!(a.lanes(project.id.clone()).unwrap().len(), lanes.len());
    assert_eq!(a.tasks(project.id.clone()).unwrap().len(), 1);
    assert_eq!(a.labels(project.id.clone()).unwrap().len(), 1);
    assert!(b.projects(true).unwrap().is_empty());
    foreign_keys_hold(&pb);
}

#[test]
fn the_backlog_repair_doesnt_beat_a_newer_move() {
    let ((pa, a), (pb, b), key) = pair();
    let (pc, c) = temp_store();
    Engine::open(&pc).unwrap().turn_on(&key).unwrap();
    let project = a.create_project("Website".into()).unwrap();
    let lanes = a.lanes(project.id.clone()).unwrap();
    let (todo, doing, done) = (lanes[1].id.clone(), lanes[2].id.clone(), lanes[3].id.clone());
    let task = a.create_task(todo.clone(), "Moved".into(), false).unwrap();
    exchange(&pa, &pb);
    exchange(&pa, &pc);
    a.delete_lane(doing.clone(), todo.clone()).unwrap();
    b.move_task(task.id.clone(), doing.clone(), 0).unwrap();
    std::thread::sleep(Duration::from_millis(5));
    c.move_task(task.id.clone(), done.clone(), 0).unwrap();
    std::thread::sleep(Duration::from_millis(5));
    for _ in 0..2 {
        exchange(&pa, &pb);
        exchange(&pa, &pc);
    }
    exchange(&pb, &pc);
    for store in [&a, &b, &c] {
        assert_eq!(task_on(store, &project.id, &task.id).unwrap().lane_id, done);
    }
    assert_eq!(dump(&pa), dump(&pb));
    assert_eq!(dump(&pa), dump(&pc));
}

#[test]
fn rows_after_one_that_waits_are_passed_on() {
    let ((pa, a), (pb, _), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let mut batch = Engine::open(&pa).unwrap().export(0, "x").unwrap();
    for cell in &mut batch.cells {
        cell.d = "new-device".into();
    }
    // A row from the same new device that can't be written, ahead of the others.
    let h = now_us();
    batch.cells.insert(0, cell("project", "0000", "id", Val::S("0000".into()), h, "new-device"));
    let b = Engine::open(&pb).unwrap();
    b.take_in("new-device", batch).unwrap();
    let passed_on = b.export(0, "third").unwrap();
    assert!(passed_on.cells.iter().any(|c| c.r == project.id), "the project goes on to a third device");
}

#[test]
fn a_row_restored_while_sync_was_off_keeps_its_edits() {
    let ((pa, a), (pb, b), key) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let lane = a.lanes(project.id.clone()).unwrap()[1].id.clone();
    let task = a.create_task(lane, "Original".into(), false).unwrap();
    exchange(&pa, &pb);
    let conn = Connection::open(&pa).unwrap();
    conn.execute_batch("CREATE TEMP TABLE saved AS SELECT * FROM task").unwrap();
    a.delete_task(task.id.clone()).unwrap();
    Engine::open(&pa).unwrap().turn_off().unwrap();
    conn.execute_batch("INSERT INTO task SELECT * FROM temp.saved; UPDATE task SET title = 'Restored and edited'")
        .unwrap();
    Engine::open(&pa).unwrap().turn_on(&key).unwrap();
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    for store in [&a, &b] {
        assert_eq!(task_on(store, &project.id, &task.id).unwrap().title, "Restored and edited");
    }
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn a_clock_that_ran_ahead_comes_back() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    exchange(&pa, &pb);
    // A's date was an hour fast for a while.
    Connection::open(&pa).unwrap().execute("UPDATE sync_clock SET hlc = ?1", [now_us() + 3_600_000_000]).unwrap();
    a.rename_project(project.id.clone(), "Fast".into()).unwrap();
    exchange(&pa, &pb);
    assert_eq!(b.projects(false).unwrap()[0].name, "Website", "B waits for it");
    // The date is right again: the next round (or a reset) brings the clock back.
    Engine::open(&pa).unwrap().rewind_if_ahead().unwrap();
    exchange(&pa, &pb);
    assert_eq!(b.projects(false).unwrap()[0].name, "Fast", "what was made ahead goes over now");
    a.rename_project(project.id.clone(), "After".into()).unwrap();
    exchange(&pa, &pb);
    assert_eq!(b.projects(false).unwrap()[0].name, "After");
    Connection::open(&pa).unwrap().execute("UPDATE sync_clock SET hlc = ?1", [now_us() + 3_600_000_000]).unwrap();
    Engine::open(&pa).unwrap().reset().unwrap();
    a.rename_project(project.id.clone(), "After reset".into()).unwrap();
    exchange(&pa, &pb);
    assert_eq!(b.projects(false).unwrap()[0].name, "After reset");
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn values_from_a_newer_app_wait_and_dont_break_loading() {
    let ((pa, a), _, _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let lane = a.lanes(project.id.clone()).unwrap()[1].id.clone();
    let task = a.create_task(lane, "Plain".into(), false).unwrap();
    let engine = Engine::open(&pa).unwrap();
    let h = now_us();
    let newer = vec![
        cell("task", &task.id, "priority", Val::S("critical".into()), h, "peer"),
        cell("project", &project.id, "theme_mode", Val::S("sepia".into()), h, "peer"),
    ];
    let version = engine.data_version();
    let taken = engine.take_in("peer", Batch { cells: newer, upto: 7 }).unwrap();
    assert!(taken.problem.unwrap().contains("Update"));
    assert_eq!(engine.watermark("peer").unwrap(), 0, "sent again once this app knows them");
    assert_eq!(engine.data_version(), version, "nothing written");
    assert_eq!(a.tasks(project.id.clone()).unwrap().len(), 1);
    assert_eq!(a.projects(false).unwrap().len(), 1);
}

#[test]
fn a_store_restored_in_place_is_asked_for_everything_again() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    exchange(&pa, &pb);
    let backup = format!("{pa}.backup");
    Connection::open(&pa).unwrap().execute("VACUUM INTO ?1", [&backup]).unwrap();
    for name in ["One", "Two", "Three"] {
        a.rename_project(project.id.clone(), name.into()).unwrap();
        exchange(&pa, &pb);
    }
    drop(a);
    // Restored over the same file (same path, same inode), as `cp` or `rsync --inplace` would.
    for side in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{pa}{side}"));
    }
    std::fs::write(&pa, std::fs::read(&backup).unwrap()).unwrap();
    let a = ProjectStore::open(pa.clone()).unwrap();
    // The app syncs right after it starts, before much is edited.
    exchange(&pa, &pb);
    let lane = a.lanes(project.id.clone()).unwrap()[1].id.clone();
    let task = a.create_task(lane, "Made after the restore".into(), false).unwrap();
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    assert_eq!(a.projects(false).unwrap()[0].name, "Three", "what the restore lost comes back");
    assert!(task_on(&b, &project.id, &task.id).is_some());
    assert_eq!(dump(&pa), dump(&pb));
}

#[test]
fn a_file_replaced_at_its_path_is_the_same_device() {
    let ((pa, _), _, _) = pair();
    let original = Engine::open(&pa).unwrap().device().unwrap();
    let fresh = format!("{pa}.fresh");
    Connection::open(&pa).unwrap().execute("VACUUM INTO ?1", [&fresh]).unwrap();
    for side in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{pa}{side}"));
    }
    std::fs::rename(&fresh, &pa).unwrap();
    assert_eq!(Engine::open(&pa).unwrap().device().unwrap(), original);
}

#[test]
fn two_machines_with_one_device_id_are_told_so() {
    let ((pa, _), (pb, _), key) = pair();
    let device = Engine::open(&pa).unwrap().device().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server_key = key.clone();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let clone = Hello { host: Some("another-mac".into()), ..Hello::new(device, "Old Mac") };
        sync_as_server(|| Engine::open(&pb), &server_key, &clone, stream).map(|_| ())
    });
    let engine = Engine::open(&pa).unwrap();
    let outcome = sync_as_client(&engine, &key, "A", address, &HashSet::new());
    let Err((_, message)) = outcome else { panic!("expected an error") };
    assert!(message.contains("sync reset"), "{message}");
    let _ = server.join().unwrap();
}

#[test]
fn devices_that_answered_last_time_are_called_first() {
    let address = |port: u16| SocketAddr::from(([192, 168, 1, 2], port));
    let mut candidates =
        vec![(address(1), "Wi-Fi", None::<String>), (address(2), "Wi-Fi", None), (address(3), "Tailscale", None)];
    let now = Instant::now();
    let answered = HashMap::from([(address(3), now), (address(2), now - Duration::from_secs(60))]);
    answered_first(&mut candidates, &answered);
    let order: Vec<u16> = candidates.iter().map(|(a, _, _)| a.port()).collect();
    assert_eq!(order, vec![3, 2, 1], "the newest answer first, then the rest as found");
}

#[test]
fn the_announced_group_changes_with_its_salt() {
    let key = SyncKey::generate().unwrap();
    let other = SyncKey::generate().unwrap();
    let peer = |salt: &str, key: &SyncKey| LanPeer { salt: salt.into(), group: key.tag(salt), addresses: Vec::new() };
    assert!(peer("a1b2", &key).is_in(&key));
    assert!(!peer("a1b2", &other).is_in(&key));
    assert_ne!(key.tag("a1b2"), key.tag("c3d4"), "two announcements can't be linked");
    assert!(peer("", &key).is_in(&key), "an older build's record, with no salt, still matches");
    assert_eq!(key.tag(""), key.group());
}

#[test]
fn three_devices_agree_on_renumbered_items_whatever_order_they_meet_in() {
    for order in [[0, 1, 2], [2, 1, 0], [1, 0, 2]] {
        let key = SyncKey::generate().unwrap();
        let devices: Vec<Device> = (0..3).map(|_| temp_store()).collect();
        for (path, _) in &devices {
            Engine::open(path).unwrap().turn_on(&key).unwrap();
        }
        let project = devices[0].1.create_project("Website".into()).unwrap();
        exchange(&devices[0].0, &devices[1].0);
        exchange(&devices[1].0, &devices[2].0);
        let lane = devices[0].1.lanes(project.id.clone()).unwrap()[1].id.clone();
        for (_, store) in &devices {
            store.create_task(lane.clone(), "Made apart".into(), false).unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        let path = |i: usize| devices[order[i]].0.as_str();
        for _ in 0..3 {
            exchange(path(0), path(1));
            exchange(path(1), path(2));
            exchange(path(0), path(2));
        }
        let mut numbers: Vec<i64> = devices[0].1.tasks(project.id.clone()).unwrap().iter().map(|t| t.number).collect();
        numbers.sort();
        assert_eq!(numbers, vec![1, 2, 3], "order {order:?}");
        assert_eq!(dump(&devices[0].0), dump(&devices[1].0), "order {order:?}");
        assert_eq!(dump(&devices[0].0), dump(&devices[2].0), "order {order:?}");
    }
}
