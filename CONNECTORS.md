# Writing an OpenBoard connector

A connector links OpenBoard to something else: an issue tracker, a calendar, a backup folder, another
computer. It is a folder with a `connector.json` and a program, in any language. OpenBoard runs the
program; the program reads and changes the board through the `openboard` command, under the same
rules and History as everything else.

`samples/connector/inbox/` is a complete one in 60 lines of Python: each line of a text file becomes a
work item. Try it:

```bash
openboard connector add samples/connector/inbox --yes
openboard connector set inbox file ~/inbox.txt
openboard connector set inbox project WEB
openboard connector enable inbox
openboard connector run inbox
```

`samples/connector/s3/` is a full one, made to be used: it syncs boards between devices through any
S3-compatible bucket (Cloudflare R2, Backblaze B2, MinIO, AWS S3), encrypted on the device. It shows
secrets, Validate, the change feed with a saved place, and `apply`.

The [README](README.md#connectors) lists these and the ones the community made.

Contract version: **1**.

## The folder

```
inbox/
  connector.json
  bin/inbox
```

### `connector.json`

```json
{
  "id": "inbox",
  "name": "Inbox File",
  "version": "0.1.0",
  "author": "…",
  "homepage": "https://…",
  "run": { "macos": "bin/inbox", "linux": "bin/inbox", "windows": "bin/inbox.exe" },
  "mode": "schedule",
  "every": "1m",
  "permissions": ["read", "write-tasks"],
  "check": true,
  "settings": [
    { "key": "file", "label": "Inbox file", "type": "file", "required": true },
    { "key": "project", "label": "Project", "type": "project", "required": true },
    { "key": "lane", "label": "New items go to", "type": "text", "default": "todo" }
  ],
  "project_settings": [],
  "actions": [],
  "contract": 1
}
```

| Key | Required | What |
|---|---|---|
| `id` | yes | `a-z`, `0-9`, `-`; 2 to 32 characters, starting with a letter or digit. Its folder's name and its actor in History. |
| `name`, `version` | yes | `version` is semver (`1.2.0`). |
| `author`, `homepage` | no | Shown when it's added. |
| `run` | yes | The program per platform (`macos`, `linux`, `windows`): a path inside the folder. |
| `mode` | yes | When it runs; below. |
| `every` | with `schedule` | How often at most: a duration (`30s`, `5m`, `1h`, `1d`; at least `1m`) or a cron line in local time (`0 9 * * 1-5`, `@daily`). People can pick a slower pace or their own cron line, never one that runs more often. |
| `permissions` | yes | What it may do; below. |
| `check` | no | `true` if it answers `check` (Validate). |
| `on_remove` | no | `true` if it answers `remove`, to tidy up outside OpenBoard before it's removed or reset. |
| `settings`, `project_settings` | no | Fields people fill in; below. |
| `actions` | no | Buttons: `{"id": "import", "label": "Import File…", "input": "file"}`; `input` is `file`, `folder`, or left out. `"hidden": true` gives it no button: it answers a question (below) or `--action`. |
| `contract` | yes | `1`. A newer contract than OpenBoard knows is refused. |

### Modes

- `schedule`: every `every`, while the app is open (or `openboard connector serve` runs). A
  duration runs at once the first time, then that long after each run started. A cron line runs at
  its times: five fields, minute (0-59), hour (0-23), day (1-31), month (1-12 or `jan`-`dec`), and
  weekday (0-7, Sunday is 0 and 7, or `sun`-`sat`), each `*`, a number, a range `a-b`, a step `*/n`
  or `a-b/n`, or a list `1,15`; when day and weekday are both set, either one runs. `@hourly`,
  `@daily`, `@weekly`, `@monthly`, and `@yearly` stand for the usual lines. A time missed while
  nothing ran comes once, at the next start.
- `always`: kept running; started again after it ends, with a pause that doubles up to five
  minutes (from one second again after it ran for a minute). For connectors that listen.
- `on-change`: a few seconds after someone else changed the board. Its own writes don't wake it.
- `manual`: only from Run Now or its actions. For importers.

One run of a connector at a time.

### Permissions

People see these before adding a connector, and the `openboard` command refuses anything else
while it runs.

| Permission | Allows |
|---|---|
| `read` | `projects`, `tasks`, `show`, `search`, `history`, `connections`, `changes`, `export`, `time` |
| `write-tasks` | `add`, `edit`, `move`, `done`, `claim`, `release`, `archive`, `restore`, `link`, `unlink`, `restore-change`, `time-log`, `time-start`, `time-stop` |
| `links` | `connect`, `connect-state`, `disconnect` |
| `create` | adding and editing projects, lanes, labels, modules |
| `delete` | `delete`, `time-delete` |
| `apply` | `apply`, `import`, `discard-changes` |
| `network` | nothing; shown so people know it goes online |

A connector may always use `connector-state` for its own id, and `changes --connector` with its own
id. It may never run `mcp`, `connector …`, or `repository`. Each call in an `openboard batch` is
checked the same way.

Permissions keep a connector to what it said it does. They are not a sandbox: the program runs as
the person who added it.

### Settings

Each field: `key`, `label`, `type`, and optionally `help`, `link`, `placeholder`, `default`,
`required`, `pattern` (a regular expression for text), `min` and `max` (numbers), `options`
(for `choice`), `options_from`.

Types: `text`, `secret`, `url`, `number`, `toggle`, `choice`, `list` (lines), `folder`, `file`,
`duration`, `project`, `lane`, `label`, `module` (names, as the command takes them), `mapping`
(an object from outside values to OpenBoard ones, like `{"Open": "To Do"}`).

- `settings` are the connector's own (a token, a server); `project_settings` are per project (which
  repository). Each project turns a connector on or off. A connector can't be turned on, and
  doesn't run, until its required fields have values.
- `options_from: "repos"` fills a menu by running the program with `options repos`.
- Secrets go to the system's password store (Keychain, Credential Manager, Secret Service; a file
  only its owner can read where there is none). They are never in the store, exports, or logs, and
  values that show up in the log are masked.
- Settings stay on the computer they were made on: they aren't exported or synced.

## Running

The program gets one argument:

| Call | When | Answer on stdout |
|---|---|---|
| `run` | by its mode, or Run Now | status lines |
| `check` | Validate | `{"ok": true, "message": "Signed in as …"}` |
| `options <name>` | to fill a `options_from` menu | `{"options": [{"value": "…", "label": "…"}]}` |
| `action <id> [path]` | an action's button, with the chosen file or folder | status lines |
| `remove` | before it's removed or reset, with `on_remove` and its required settings | status lines |

`check` and `options` get a minute, `remove` 30 seconds. `remove` is for tidying up outside
OpenBoard (S3 Sync takes this device out of the bucket's list); if it fails, the connector is
removed anyway and the error is shown.

### What it gets

Environment:

- `OPENBOARD`: the `openboard` command to call. Use this path, not one on `PATH`.
- `OPENBOARD_STORE`: the store it runs on (the command already uses it).
- `OPENBOARD_CONNECTOR` and `OPENBOARD_ACTOR`: its id. Its edits show in History under it.

Stdin, one JSON object, then closed:

```json
{
  "contract": 1,
  "settings": { "token": "…" },
  "projects": [
    { "id": "9a0b…", "key": "WEB", "settings": { "file": "/Users/me/inbox.txt", "lane": "todo" } }
  ]
}
```

Settings come with their defaults filled in and secrets included. Only projects that turned the
connector on are listed.

### What it says

Stdout lines that are JSON objects:

- `{"status": "Synced 12 issues"}`: shown on its row; the last one stays.
- `{"progress": 0.4}`: from 0 to 1.
- `{"error": "Token expired", "setting": "token"}`: shown on its row; `setting` (optional) marks
  that field.
- `{"question": {"title": "…", "message": "…", "choices": [{"action": "send", "label": "Send",
  "destructive": true}]}}`: asks the person to choose. The app shows it over the window (with
  Decide Later) and on its row; `openboard connector run` prints it. Each choice is one of its
  actions (1 to 3), run when it's picked (`--action send` on the command line); `destructive` shows
  it in red. It stays until a later run or action ends without asking.

Every other line, and all of stderr, goes to its log (`openboard connector log ID`), kept to about
256 KB. Exit code 0 is success. Anything else, or an `error` line, marks it as needing attention.

## Reading and changing the board

Everything goes through `$OPENBOARD`: the commands in `openboard help`. A few are for connectors:

- `openboard discard-changes --after SEQ`: takes back this device's own changes after `SEQ` that
  were never sent, as if they hadn't been made: fields get their old values, new items go, and what
  they deleted is built again from the feed. Each stays in History as `discarded`. Refused once
  another device's changes came in after them. S3 Sync uses it when someone picks Discard.
- `openboard batch`: many calls in one transaction, as JSON lines on stdin
  (`{"tool": "create_task", "args": {"project": "WEB", "title": "…"}}`); `"$1.id"` is call 1's
  answer's id. The first failure saves nothing.
- `openboard changes --connector ID`: every change since its saved place, leaving out its own.
  Save the place with `openboard connector-state ID --position SEQ` (in the same batch as the
  writes it led to, so they land together).
- `openboard connector-state ID --set KEY=VALUE`: small JSON values it keeps on this computer.
- `openboard connect WEB-12 ID "owner/repo#24" --url …`: ties an item to an outside one;
  `connections --connector ID --outside-id …` finds it again; `connect-state` keeps what both
  sides last agreed on, to tell which side changed.

## Adding and updating

```bash
openboard connector add FOLDER          # shows what it asks for
openboard connector add FOLDER --yes    # copies it into the connectors folder
```

Connectors live beside the store: `~/Library/Application Support/OpenBoard/Connectors/` on a Mac,
`~/.local/share/OpenBoard/connectors/` on Linux, `%APPDATA%\OpenBoard\Connectors\` on Windows. Adding
a folder whose id is already there updates it: settings and secrets stay, and new permissions are
asked for. On a Mac the quarantine flag is cleared after you confirm; sign and notarize what you
ship. Links inside the folder, and a program outside it, are refused.

`openboard connector serve` runs connectors by their mode on a computer without the app; only one
of the two runs them at a time.

`openboard connector reset ID --yes` (Reset… in Settings) puts a connector back as just added:
its settings, secrets, schedule, last run, and `connector-state` go, and it's off.
`openboard connector remove ID --yes` deletes it and all of that. Both run `remove` first when the
manifest asks for it.
