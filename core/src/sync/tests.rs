use super::command::*;
use super::service::*;
use super::*;
use crate::model::Priority;
use crate::store::ProjectStore;

type Device = (String, Arc<ProjectStore>);

fn temp_path() -> String {
    let dir = std::env::temp_dir().join(format!("openboard-sync-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("OpenBoard.sqlite").to_string_lossy().into_owned()
}

fn temp_store() -> Device {
    let path = temp_path();
    let store = ProjectStore::open(path.clone()).unwrap();
    (path, store)
}

fn pair() -> (Device, Device, SyncKey) {
    let key = SyncKey::generate().unwrap();
    let a = temp_store();
    let b = temp_store();
    Engine::open(&a.0).unwrap().turn_on(&key).unwrap();
    Engine::open(&b.0).unwrap().turn_on(&key).unwrap();
    (a, b, key)
}

/// The same exchange the network does, without the network, until neither side has more to send.
fn exchange(a: &str, b: &str) {
    let a = Engine::open(a).unwrap();
    let b = Engine::open(b).unwrap();
    let key = a.key().unwrap().unwrap();
    loop {
        let (da, db_) = (a.device().unwrap(), b.device().unwrap());
        let (b_asks, a_asks) = (b.watermark(&da).unwrap(), a.watermark(&db_).unwrap());
        // A device that finds it was restored ends the exchange (see `notice_restore`).
        let (Ok(to_b), Ok(to_a)) = (a.export(&key, b_asks, &db_), b.export(&key, a_asks, &da)) else { return };
        let more_b = b.take_in(&key, &da, to_b).unwrap().more;
        let more_a = a.take_in(&key, &db_, to_a).unwrap().more;
        if !more_a && !more_b {
            return;
        }
    }
}

/// Everything that should be the same on both devices.
fn dump(path: &str) -> String {
    let conn = Connection::open(path).unwrap();
    let mut out = String::new();
    for (table, order) in [
        ("project", "id"),
        ("lane", "id"),
        ("label", "id"),
        ("cycle", "id"),
        ("module", "id"),
        ("task", "id"),
        ("task_label", "task_id, label_id"),
        ("pin", "id"),
        ("item_link", "id"),
        ("outside_link", "id"),
    ] {
        let mut statement = conn.prepare(&format!("SELECT * FROM {table} ORDER BY {order}")).unwrap();
        let names: Vec<String> = statement.column_names().map(|name| name.to_string()).collect();
        let rows = statement
            .query_map([], |row| {
                let mut text = String::new();
                for (index, name) in names.iter().enumerate() {
                    // Each device counts on from the numbers it has seen.
                    // Orders are compared as orders, below; the numbers behind them can differ.
                    // A card finished or archived on two devices at once can have two times for it, moments apart.
                    if name == "completed_at" || name == "archived_at" {
                        let set = !matches!(row.get::<_, rusqlite::types::Value>(index)?, rusqlite::types::Value::Null);
                        text.push_str(&format!("{name}={set} "));
                    } else if name != "next_number" && name != "sort_order" {
                        text.push_str(&format!("{name}={:?} ", row.get::<_, rusqlite::types::Value>(index)?));
                    }
                }
                Ok(text)
            })
            .unwrap();
        for row in rows {
            out.push_str(&format!("{table} {}\n", row.unwrap()));
        }
    }
    for sql in [
        "SELECT 'projects', id FROM project ORDER BY sort_order, created_at",
        "SELECT 'lanes ' || project_id, id FROM lane ORDER BY project_id, sort_order",
        "SELECT 'pins ' || project_id, id FROM pin ORDER BY project_id, sort_order, id",
        "SELECT 'tasks ' || lane_id, id FROM task WHERE archived_at IS NULL ORDER BY lane_id, sort_order",
    ] {
        let mut lists: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        let mut statement = conn.prepare(sql).unwrap();
        let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))).unwrap();
        for (list, id) in rows.map(|row| row.unwrap()) {
            lists.entry(list).or_default().push(id);
        }
        for (list, ids) in lists {
            out.push_str(&format!("order of {list}: {ids:?}\n"));
        }
    }
    out
}

/// Fails with only the rows that differ.
#[track_caller]
fn assert_same(a: &str, b: &str) {
    let (a, b) = (dump(a), dump(b));
    let only = |one: &str, other: &str| -> Vec<String> {
        one.lines().filter(|line| !other.lines().any(|o| o == *line)).map(str::to_string).collect()
    };
    let (here, there) = (only(&a, &b), only(&b, &a));
    assert!(here.is_empty() && there.is_empty(), "{here:#?}\n{there:#?}");
}

fn history_outcomes(path: &str) -> i64 {
    let conn = Connection::open(path).unwrap();
    let sql = "SELECT (SELECT count(*) FROM task_change WHERE outcome != '') + (SELECT count(*) FROM entity_change)";
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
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
    assert_same(&pa, &pb);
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
    assert_same(&pa, &pb);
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
    assert_same(&pa, &pb);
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
    assert_same(&pa, &pb);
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
    assert_same(&pa, &pb);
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
    assert_same(&pa, &pb);
    let next = b.create_task(lane, "Next".into(), false).unwrap();
    assert_eq!(next.number, 3);
}

#[test]
fn projects_made_apart_get_different_keys() {
    let ((pa, a), (pb, b), _) = pair();
    a.create_project("Website".into()).unwrap();
    std::thread::sleep(Duration::from_millis(2));
    b.create_project("Website".into()).unwrap();
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    let mut keys: Vec<String> = a.projects(false).unwrap().into_iter().map(|p| p.key).collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), 2);
    assert_same(&pa, &pb);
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
    assert_same(&pa, &pc);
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
    assert!(matches!(outcome, Ok(Outcome::Synced(..))));
    server.join().unwrap();
    assert_eq!(b.projects(false).unwrap()[0].id, project.id);
    assert_same(&pa, &pb);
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
    assert!(error.contains("Update it on this device"), "{error}");
    assert!(b.projects(false).unwrap().is_empty());
}

#[test]
fn a_hello_from_before_versions_reads_as_version_one() {
    let hello: Hello = serde_json::from_str(r#"{"device":"d","name":"Old Mac"}"#).unwrap();
    assert_eq!(hello.protocol, 1);
    assert!(hello.mismatch().unwrap().contains("Update it on Old Mac"));
}

fn task_on(store: &ProjectStore, project: &str, id: &str) -> Option<crate::model::TaskItem> {
    store.tasks(project.to_string()).unwrap().into_iter().find(|t| t.id == id)
}

#[test]
fn the_sample_data_syncs_whole() {
    let ((pa, a), (pb, _), _) = pair();
    a.import_json(include_str!("../../../samples/sample-data.json").into(), crate::transfer::ImportMode::Replace)
        .unwrap();
    exchange(&pa, &pb);
    assert_same(&pa, &pb);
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
    assert!(matches!(sync_as_client(&engine, &key, "B", address, &HashSet::new()), Ok(Outcome::Synced(..))));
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
    assert!(matches!(outcome, Ok(Outcome::Synced(..))), "{:?}", outcome.err());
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
    let batch = ea.export(&key, 0, &eb.device().unwrap()).unwrap();
    eb.turn_off().unwrap();
    assert!(eb.take_in(&key, &ea.device().unwrap(), batch).is_err());
    assert!(eb.export(&key, 0, &ea.device().unwrap()).is_err());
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
    assert_same(&pa, &pb);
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
        numbers.dedup();
        assert_eq!(numbers.len(), 3, "order {order:?}");
        assert_same(&devices[0].0, &devices[1].0);
        assert_same(&devices[0].0, &devices[2].0);
    }
}

#[test]
fn a_delete_elsewhere_keeps_the_item_here_in_the_archive() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let lane = a.lanes(project.id.clone()).unwrap()[0].id.clone();
    let task = a.create_task(lane, "Doomed".into(), false).unwrap();
    exchange(&pa, &pb);
    a.delete_task(task.id.clone()).unwrap();
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    assert!(task_on(&a, &project.id, &task.id).is_none());
    assert!(task_on(&b, &project.id, &task.id).is_none(), "off the board");
    assert_eq!(b.archived_tasks(project.id).unwrap().len(), 1, "and kept in the archive");
}

#[test]
fn two_devices_with_the_same_data_from_before_sync_add_no_history() {
    let ((pa, a), (pb, _), key) = pair();
    a.import_json(include_str!("../../../samples/sample-data.json").into(), crate::transfer::ImportMode::Replace)
        .unwrap();
    exchange(&pa, &pb);
    let history = (history_outcomes(&pa), history_outcomes(&pb));
    // As if both had the data before there was a change feed.
    for path in [&pa, &pb] {
        Connection::open(path).unwrap().execute_batch("DELETE FROM change_feed; DELETE FROM field_clock;").unwrap();
        let engine = Engine::open(path).unwrap();
        engine.turn_off().unwrap();
        engine.turn_on(&key).unwrap();
    }
    exchange(&pa, &pb);
    assert_eq!((history_outcomes(&pa), history_outcomes(&pb)), history);
    assert_same(&pa, &pb);
}

#[test]
fn a_task_made_before_sync_was_on_comes_with_its_older_project() {
    let (pa, a) = temp_store();
    let project = a.create_project("Old".into()).unwrap();
    Connection::open(&pa).unwrap().execute_batch("DELETE FROM change_feed; DELETE FROM field_clock;").unwrap();
    // The feed has this task and an edit of the project, but not the project itself.
    let lane = a.lanes(project.id.clone()).unwrap()[1].id.clone();
    let task = a.create_task(lane, "New".into(), false).unwrap();
    a.rename_project(project.id.clone(), "Renamed".into()).unwrap();
    let (pb, b) = temp_store();
    let key = SyncKey::generate().unwrap();
    for path in [&pa, &pb] {
        Engine::open(path).unwrap().turn_on(&key).unwrap();
    }
    exchange(&pa, &pb);
    assert!(task_on(&b, &project.id, &task.id).is_some());
    assert_same(&pa, &pb);
}

#[test]
fn what_was_deleted_here_doesnt_come_back_from_older_data() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    let label = a.create_label(project.id.clone(), "Bug".into(), "red".into()).unwrap();
    exchange(&pa, &pb);
    a.delete_label(label.id.clone()).unwrap();
    // B tells A about everything again, as a device with data from before the feed would.
    Connection::open(&pb).unwrap().execute("DELETE FROM field_clock WHERE entity_id = ?1", [&label.id]).unwrap();
    Engine::open(&pb).unwrap().refresh().unwrap();
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    assert!(a.labels(project.id.clone()).unwrap().is_empty());
    assert!(b.labels(project.id).unwrap().is_empty());
}

#[test]
fn a_long_feed_goes_over_in_several_exchanges() {
    let ((pa, a), (pb, b), key) = pair();
    let project = a.create_project("Long".into()).unwrap();
    let lane = a.lanes(project.id.clone()).unwrap()[1].id.clone();
    for i in 0..(BATCH_LINES / 2 + 10) {
        a.create_task(lane.clone(), format!("Task {i}"), false).unwrap();
    }
    let first = Engine::open(&pa).unwrap().export(&key, 0, "peer").unwrap();
    assert!(first.more && first.lines.len() <= BATCH_LINES as usize);
    exchange(&pa, &pb);
    assert_eq!(b.tasks(project.id).unwrap().len() as u32, BATCH_LINES / 2 + 10);
    assert_same(&pa, &pb);
}

#[test]
fn changes_dated_far_ahead_wait_until_the_clock_is_right() {
    let ((pa, a), (pb, b), _) = pair();
    let project = a.create_project("Website".into()).unwrap();
    exchange(&pa, &pb);
    // A's date was a year ahead for a while.
    let ahead = Clock { wall: db::now_millis() + 365 * MAX_AHEAD_MS, counter: 0, device: "0".repeat(16) };
    Connection::open(&pa).unwrap().execute("UPDATE device SET clock = ?1", [ahead.to_string()]).unwrap();
    a.rename_project(project.id.clone(), "One".into()).unwrap();
    a.rename_project(project.id.clone(), "Two".into()).unwrap();
    exchange(&pa, &pb);
    assert_eq!(b.projects(false).unwrap()[0].name, "Website", "B waits");
    Engine::open(&pa).unwrap().rewind_if_ahead().unwrap();
    exchange(&pa, &pb);
    assert_eq!(b.projects(false).unwrap()[0].name, "Two", "what was made ahead goes over now");
    b.rename_project(project.id.clone(), "From B".into()).unwrap();
    exchange(&pa, &pb);
    assert_eq!(a.projects(false).unwrap()[0].name, "From B", "and a later edit wins over it");
    assert_same(&pa, &pb);
}

#[test]
fn a_change_this_app_cant_read_holds_what_follows() {
    let ((pa, a), (pb, b), key) = pair();
    a.create_project("Website".into()).unwrap();
    let (ea, eb) = (Engine::open(&pa).unwrap(), Engine::open(&pb).unwrap());
    let from = ea.device().unwrap();
    let mut batch = ea.export(&key, 0, &eb.device().unwrap()).unwrap();
    batch.lines[2]["entity"] = json!("hologram");
    let reached = batch.lines[1]["seq"].as_i64().unwrap();
    let taken = eb.take_in(&key, &from, batch).unwrap();
    assert!(taken.problem.is_some());
    assert_eq!(eb.watermark(&from).unwrap(), reached);
    exchange(&pa, &pb);
    assert_eq!(b.projects(false).unwrap().len(), 1);
    assert_same(&pa, &pb);
}

/// A store as our build of 12 December 2026 left it: its sync migrations in the middle, so schema 15
/// there is schema 12 here.
fn earlier_store(key: &SyncKey, edit: impl FnOnce(&Connection)) -> String {
    let path = temp_path();
    let conn = Connection::open(&path).unwrap();
    for migrate in &db::MIGRATIONS[..12] {
        migrate(&conn).unwrap();
    }
    conn.execute_batch(&format!(
        "PRAGMA user_version = 15;
         CREATE TABLE sync_meta (key TEXT PRIMARY KEY, value);
         CREATE TABLE sync_device (id INTEGER PRIMARY KEY, uuid TEXT NOT NULL UNIQUE);
         CREATE TABLE sync_clock (hlc INTEGER NOT NULL, seq INTEGER NOT NULL, device INTEGER NOT NULL);
         CREATE TABLE sync_cell (tbl TEXT NOT NULL, row_id TEXT NOT NULL, col TEXT NOT NULL, value, hlc INTEGER NOT NULL,
                                 device INTEGER NOT NULL, seq INTEGER NOT NULL, PRIMARY KEY (tbl, row_id, col)) WITHOUT ROWID;
         INSERT INTO sync_meta VALUES ('key', '{}'), ('device', 'an-old-uuid'), ('peer:another', 7), ('other_devices', 'server');
         INSERT INTO project (id, name, sort_order, created_at, key) VALUES ('p', 'Website', 1, 1000, 'WEB');
         INSERT INTO lane (id, project_id, name, status, sort_order) VALUES ('l0', 'p', 'Backlog', 'backlog', 0), ('l1', 'p', 'To Do', 'todo', 1);
         INSERT INTO task (id, project_id, lane_id, title, status, priority, sort_order, created_at, number)
             VALUES ('t1', 'p', 'l1', 'First', 'todo', 'none', 0, 1000, 1), ('t2', 'p', 'l1', 'Second', 'todo', 'none', 1, 1000, 2);
         INSERT INTO sync_cell VALUES ('project', 'p', 'name', 'Website', 5000000, 1, 1), ('task', 't1', 'title', 'First', 5000000, 1, 2),
             ('task', 't2', 'title', 'Second', 5000000, 1, 3), ('lane', 'l0', 'name', 'Backlog', 5000000, 1, 4), ('lane', 'l1', 'name', 'To Do', 5000000, 1, 5);
         CREATE TRIGGER sync_task_update AFTER UPDATE ON task BEGIN UPDATE sync_clock SET seq = seq + 1; END;",
        key.display()
    ))
    .unwrap();
    edit(&conn);
    path
}

#[test]
fn stores_from_our_earlier_builds_upgrade_and_settle_what_they_hadnt_synced() {
    let key = SyncKey::generate().unwrap();
    // A renamed a task, and B deleted the other, since they last met.
    let pa = earlier_store(&key, |conn| {
        conn.execute_batch(
            "UPDATE task SET title = 'Renamed on A' WHERE id = 't1';
             UPDATE sync_cell SET value = 'Renamed on A', hlc = 9000000 WHERE row_id = 't1';",
        )
        .unwrap();
    });
    let pb = earlier_store(&key, |conn| {
        conn.execute_batch(
            "DELETE FROM task WHERE id = 't2'; DELETE FROM sync_cell WHERE row_id = 't2';
             INSERT INTO sync_cell VALUES ('task', 't2', '_del', 1, 9000000, 1, 9);",
        )
        .unwrap();
    });
    let (a, b) = (ProjectStore::open(pa.clone()).unwrap(), ProjectStore::open(pb.clone()).unwrap());
    for path in [&pa, &pb] {
        let copy = Connection::open(path.replace(".sqlite", ".before-update.sqlite")).unwrap();
        assert!(table_exists(&copy, "sync_cell").unwrap(), "the file as it was is kept beside it");
        let engine = Engine::open(path).unwrap();
        assert_eq!(engine.key().unwrap().unwrap(), key, "the key stays");
        assert_eq!(engine.other_devices().unwrap(), vec!["server"]);
        engine.refresh().unwrap();
        assert!(
            !table_exists(&engine.conn, "sync_cell").unwrap() && !table_exists(&engine.conn, "sync_earlier").unwrap()
        );
        let version: i64 = engine.conn.query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap();
        assert_eq!(version as usize, db::MIGRATIONS.len());
    }
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    for store in [&a, &b] {
        assert_eq!(task_on(store, "p", "t1").unwrap().title, "Renamed on A");
        assert!(task_on(store, "p", "t2").is_none(), "the delete carries over and isn't undone");
    }
    let next = a.create_task("l1".into(), "After".into(), false).unwrap();
    exchange(&pa, &pb);
    assert!(task_on(&b, "p", &next.id).is_some());
}

#[test]
fn a_record_from_an_unknown_build_is_left_alone() {
    let path =
        earlier_store(&SyncKey::generate().unwrap(), |conn| conn.execute_batch("PRAGMA user_version = 16").unwrap());
    assert!(ProjectStore::open(path.clone()).is_err());
    assert!(table_exists(&Connection::open(&path).unwrap(), "sync_cell").unwrap(), "nothing was changed");
}

/// Everyday edits made apart on three devices, in random order with random meetings: once they all
/// meet, they agree. Deletes are left out, since a deleted item stays in the other devices' archive.
#[test]
fn edits_made_apart_end_up_the_same_everywhere() {
    for seed in 1..=12u64 {
        let mut random = seed;
        let mut pick = move |count: usize| {
            random = random.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((random >> 33) as usize) % count.max(1)
        };
        let key = SyncKey::generate().unwrap();
        let devices: Vec<Device> = (0..3).map(|_| temp_store()).collect();
        for (path, _) in &devices {
            Engine::open(path).unwrap().turn_on(&key).unwrap();
        }
        devices[0].1.create_project("Website".into()).unwrap();
        exchange(&devices[0].0, &devices[1].0);
        exchange(&devices[0].0, &devices[2].0);
        for step in 0..60 {
            let store = &devices[pick(3)].1;
            let projects = store.projects(false).unwrap();
            let project = projects[pick(projects.len())].clone();
            let lanes = store.lanes(project.id.clone()).unwrap();
            let tasks = store.tasks(project.id.clone()).unwrap();
            let task = (!tasks.is_empty()).then(|| tasks[pick(tasks.len())].clone());
            let lane = lanes[pick(lanes.len())].id.clone();
            match (pick(10), task) {
                (0, _) => {
                    // No two in the same millisecond: their order is by when they were made.
                    std::thread::sleep(Duration::from_millis(2));
                    store.create_project("Website".into()).unwrap();
                }
                (1, _) => drop(store.create_label(project.id, format!("Label {step}"), "red".into()).unwrap()),
                (2, _) => drop(store.rename_project(project.id, format!("Project {step}")).unwrap()),
                (3, Some(task)) => drop(store.move_task(task.id, lane, pick(4) as u32).unwrap()),
                (4, Some(mut task)) => {
                    task.title = format!("Title {step}");
                    store.update_task(task).unwrap();
                }
                (5, Some(task)) => {
                    let labels = store.labels(project.id).unwrap();
                    let ids = labels.into_iter().filter(|_| pick(2) == 0).map(|label| label.id).collect();
                    store.set_task_labels(task.id, ids).unwrap();
                }
                (6, Some(task)) => drop(store.archive_task(task.id).unwrap()),
                (7, _) => {
                    let (a, b) = (pick(3), pick(3));
                    if a != b {
                        exchange(&devices[a].0, &devices[b].0);
                    }
                }
                _ => drop(store.create_task(lane, format!("Task {step}"), pick(2) == 0).unwrap()),
            }
        }
        for _ in 0..4 {
            exchange(&devices[0].0, &devices[1].0);
            exchange(&devices[1].0, &devices[2].0);
            exchange(&devices[0].0, &devices[2].0);
        }
        assert_same(&devices[0].0, &devices[1].0);
        assert_same(&devices[0].0, &devices[2].0);
        let meet = || {
            exchange(&devices[0].0, &devices[1].0);
            exchange(&devices[1].0, &devices[2].0);
            exchange(&devices[0].0, &devices[2].0);
        };
        let watch = Connection::open(&devices[0].0).unwrap();
        let version = || watch.query_row("PRAGMA data_version", [], |row| row.get::<_, i64>(0)).unwrap();
        let quiet = (0..5).any(|_| {
            let before = version();
            meet();
            version() == before
        });
        assert!(quiet, "seed {seed}: something goes back and forth");
    }
}

/// Two copies of a real store from an earlier build: `SYNC_A=… SYNC_B=… cargo test --lib
/// two_real_stores -- --ignored --nocapture`. It writes to both, so never give it the store in use.
#[test]
#[ignore]
fn two_real_stores() {
    let (pa, pb) = (std::env::var("SYNC_A").unwrap(), std::env::var("SYNC_B").unwrap());
    for path in [&pa, &pb] {
        Engine::open(path).unwrap().refresh().unwrap();
    }
    let history = (history_outcomes(&pa), history_outcomes(&pb));
    let started = Instant::now();
    exchange(&pa, &pb);
    exchange(&pa, &pb);
    eprintln!("synced in {:?}, new History entries: {}", started.elapsed(), history_outcomes(&pa) - history.0);
    assert_same(&pa, &pb);
    assert_eq!((history_outcomes(&pa), history_outcomes(&pb)), history);
}
