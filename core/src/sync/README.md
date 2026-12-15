# Sync between your own devices

This fork's own addition; upstream OpenBoard doesn't have it. It is kept apart so upstream changes
merge easily: upstream's engine owns the data, this folder only carries change lines between devices.

- `feed.rs` (upstream) logs every edit; `apply.rs` (upstream) takes another device's edits in. The
  newest edit of each field wins, the older one stays in History, and a delete elsewhere archives.
- `mod.rs` the store side: the key, the place read up to in each other device's feed
  (`peer:<device>` in `sync_meta`), export, and taking in a batch. A line this app can't read yet, or
  dated more than 24 h ahead, waits, and so does everything after it.
- `seed.rs` puts what was made before the feed existed into it when sync is turned on.
- `settle.rs` what change lines alone don't settle: two projects with one key (the older keeps it),
  and the order of a list both devices added to. Each is written as an edit of this device's own.
- `earlier.rs` takes over a store from this fork's builds before the feed (schema 9 to 15, with a
  `sync_cell` table). It first copies the file to `OpenBoard.before-update.sqlite` beside it: older
  builds can't open the store afterwards.
- `wire.rs` the encrypted exchange (ChaCha20-Poly1305, TCP 47321). `service.rs` finding devices
  (Bonjour, Tailscale), the listener, and rounds. `command.rs` `openboard sync …`.

Both sides must have the same `PROTOCOL` and the same number of migrations, or they say to update.
Bump `PROTOCOL` when a message changes.

The app side is `mac/Sources/OpenBoard/Sync.swift` (Settings › Sync) plus a few lines elsewhere.

## Taking in upstream changes

Merge `origin/main`, then `cd core && cargo test`. Upstream files with lines of ours:

- `core/src/lib.rs`, `cli.rs`, `db.rs` (one call in `prepare`), `core/Cargo.toml`, the two `Cargo.lock`s
- `mac/`: `Info.plist.in`, `AppCommands.swift`, `OpenBoardApp.swift`, `SettingsCatalog.swift`,
  `SettingsView.swift`, `Testing/SnapshotRunner.swift`
- one entry each in `README.md` and `AGENTS.md`

Never add to `db::MIGRATIONS`: the store's version number has to stay upstream's. Look at `seed.rs`
when upstream adds a synced kind of row, and at `NOT_IN_CREATE` when it adds a field.

Known limits: the feed is never pruned, so it grows with use. Windows and Linux sync with the
command only (`openboard sync join`, `openboard sync serve`).
