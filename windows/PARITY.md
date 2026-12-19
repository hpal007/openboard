# OpenBoard for Windows: feature parity checklist

Audit of the macOS app (`mac/Sources/OpenBoard`, 11k lines of SwiftUI/AppKit), the Rust core (`core/`), the
`openboard` command and MCP server, and the build and release tooling. Every row is a behavior the
Windows app (`windows/`) must have. The right column names where it lives on Windows and how it is
checked: **R** a Rust test (`cargo test`), **C** a core test (`windows/tests/OpenBoard.Core.Tests`, runs
the C# bridge against the real Rust library), **U** the WinApp CLI UI test (`windows/tests/ui/run.ps1`
drives the built app with `winapp ui`).

macOS-only mechanisms are replaced by the Windows way of doing the same job; those rows say so.

## 1. Core, data, command line, MCP (shared, unchanged)

| # | Feature (macOS) | Windows | Check |
|---|---|---|---|
| 1.1 | Rust core: projects, lanes, labels, modules, cycles, tasks, pins, history, archive, search, export/import | Same crate, built as `openboard_core.dll` | R |
| 1.2 | SQLite store with migrations; same file format | Same `db.rs`, SQLite bundled on Windows | R, C |
| 1.3 | Export format v9, imports of every older version | Same `transfer.rs`; Import/Export menus | R, C |
| 1.4 | `openboard` command (projects, tasks, show, search, add, edit, move, done, claim, release, archive, restore, delete, help) | `bin/openboard.exe` | R, CI smoke |
| 1.5 | `openboard mcp` stdio MCP server | Same binary | R, CI smoke |
| 1.6 | Default store `~/Library/Application Support/OpenBoard/OpenBoard.sqlite` | `%APPDATA%\OpenBoard\OpenBoard.sqlite` (CLI and app agree) | R |
| 1.7 | `--store` / `OPENBOARD_STORE` | Same | R |
| 1.8 | App reloads within ~1 s after another connection writes (`data_version`) | Same 1 s poll, skipped while dragging/renaming/drafting | C, U |
| 1.9 | Swift↔Rust bridge (UniFFI) | C ABI JSON bridge (`core/src/ffi.rs`): panic-safe, null-safe, owned strings freed by Rust; C# `ProjectStore` wrapper | R, C |
| 1.10 | The command reachable from a shell (`~/.local/bin/openboard` link) | Settings › General › "Add openboard to PATH" (user PATH) | U (button present) |

## 2. Window and chrome

| # | Feature | Windows | Check |
|---|---|---|---|
| 2.1 | One main window, 1280×800 default, frame saved by name, no Resume | One window, size/position saved in settings, restored on start | U |
| 2.2 | No title bar; sidebar + page on one themed background | `ExtendsContentIntoTitleBar`, custom drag region, Mica backdrop | U |
| 2.3 | Sidebar material + project theme behind window | Mica + project gradient/grain layer | visual |
| 2.4 | Page as rounded card inset by page frame; width 2–16, corners 0–20, on/off (⌥⌘F), full-screen keep/hide | Same settings; F11 full screen | U |
| 2.5 | Sidebar resizable 210–320 by its edge | Same (drag handle) | U |
| 2.6 | Hide sidebar (⌘S); hidden sidebar peeks from left edge (setting) | Ctrl+S; peek overlay on pointer at left edge | U |
| 2.7 | Light/Dark/System appearance; accent color choice (system + 9) | `RequestedTheme`; accent brushes overridden | U |
| 2.8 | Dock icon: 10 styles × light/dark, changes at once | Taskbar/window icon rendered at run time from the same drawings; default `.ico` baked into the exe | U |
| 2.9 | "Can't Open Your Data" screen when the store fails | Same | C |
| 2.10 | Error alert "Something Went Wrong" for any store failure | ContentDialog | U |
| 2.11 | One thing open at a time (search, sheets, popovers, prompts) | `Presentation` in `AppModel.Opened()` | C (model), U |

## 3. Sidebar (Arc-style spaces)

| # | Feature | Windows | Check |
|---|---|---|---|
| 3.1 | Search button (⌘K) at top, sidebar toggle | Same | U |
| 3.2 | One project page at a time: tabs Overview, Board, Modules, Labels | Same | U |
| 3.3 | Pinned section (tasks, modules), drag to reorder, unpin menu | Same, ListView reorder | U |
| 3.4 | Modules and Labels sections (setting to hide), click filters the board | Same | U |
| 3.5 | Folding section titles, remembered for every project | Same | U |
| 3.6 | Two-finger swipe slides pages with theme blend; give way at 45 %; flick; rubber band; overscroll to "+" page | Horizontal wheel events over the sidebar slide, blend, and snap. Shift + scroll switches one project per gesture | U (Shift + wheel) |
| 3.7 | Click icon / ⌥⌘←→ / ⌃1–9 slide with set-length curve | Ctrl+Alt+←/→, Alt+1–9 | U |
| 3.8 | Bottom bar: project list button, dots (4 visible, scroll, current shows icon, hover shows icon), New Project | Same | U |
| 3.9 | Drag dots to reorder projects | Same (drag and drop) | U |
| 3.10 | Project menu (right-click page/title/dot): Change Icon, Rename, Edit Theme, Project Settings, New Module, Export Project, Archived Work Items, Manage Projects, Archive, Delete | Same `ProjectMenu.Items` everywhere | U |
| 3.11 | Rename project in place | Same | U |
| 3.12 | Empty state "No Projects" with New Project | Same | U |
| 3.13 | Per-project light/dark sidebar (theme mode) | Sidebar `RequestedTheme` per project | visual |

## 4. New Project page

| # | Feature | Windows | Check |
|---|---|---|---|
| 4.1 | Sidebar page after last project (⇧⌘N, +, overscroll) | Ctrl+Shift+N | U |
| 4.2 | Icon picker, name, key (suggested from name, typed overrides, A–Z0–9 ≤5), preview "Tasks show as KEY-1" | Same | U |
| 4.3 | Choose a Theme… (live preview) | Same | U |
| 4.4 | Create (Return) / Cancel (Escape); nothing saved until Create | Same | U |

## 5. Theme editor

| # | Feature | Windows | Check |
|---|---|---|---|
| 5.1 | Mode: Auto / Light / Dark | Same | U |
| 5.2 | Color field (hue wheel × saturation), up to 3 handles, first drags the rest | Arc-style dot-matrix color field with up to three draggable handles | U |
| 5.3 | + / − colors | Same | U |
| 5.4 | Swatch pages Vivid / Pastel / Neutral, "No color" | Same | U |
| 5.5 | Intensity wave slider, grain dial | Same | U |
| 5.6 | Live preview, saves on close | Same | U |

## 6. Icon picker

| # | Feature | Windows | Check |
|---|---|---|---|
| 6.1 | Emoji tab with search and categories | Same; catalog from Unicode emoji data | C, U |
| 6.2 | Icon tab (filled symbols) | Same names stored; drawn with Segoe Fluent Icons via a name map | C |
| 6.3 | Trash clears icon (folder on pages, dot in bar) | Same | U |

## 7. Project page header and tabs

| # | Feature | Windows | Check |
|---|---|---|---|
| 7.1 | Breadcrumb: icon (click: icon picker), name (double-click rename), tab | Same | U |
| 7.2 | Overview: header, stats (Open/In progress/Overdue/Done), progress bar by status, Due soon, Recently completed, Labels and Modules progress | Same | U |
| 7.3 | Board: Layout (Kanban/List), split Filters (type, priority, labels, module, per-filter clear), Display (card fields, backlog column, density, done window), Add work item | Same | U |
| 7.4 | Module scope chip with clear | Same | U |
| 7.5 | Modules tab: cards with progress, menu Edit/Delete/Pin, New Module, empty state | Same | U |
| 7.6 | Labels tab: cards with progress, View on Board, empty state | Same | U |

## 8. Board (Kanban)

| # | Feature | Windows | Check |
|---|---|---|---|
| 8.1 | Lanes (Backlog first if shown), width 240–300 fit to window, horizontal scroll | Same | U |
| 8.2 | Lane header: status icon, name, count, +, ⋯ menu (Rename, Counts As, Move Left/Right, Delete) | Same | U |
| 8.3 | Add lane (+ column) | Same | U |
| 8.4 | Cards: type+ID, title (3 lines), priority, labels (>2 collapse), module, due (overdue red); density; solid/glass style; selected ring; hover | Same; "glass" = Acrylic | U |
| 8.5 | Click title of selected card renames in place | Same | U |
| 8.6 | Inline new task field top/bottom per setting, Return keeps adding, Escape closes | Same; Shift-click on lane header/footer add or lane menu "New task with details…" opens the full work item sheet for that lane | C, U |
| 8.7 | Drag cards between/within lanes, placeholder, lifted overlay, landing glide 0.17 s, edge auto-scroll, no gap | Pointer-driven drag with a lifted card, reflow, and a landing glide | U (`winapp ui drag`) |
| 8.8 | Done lanes hide older finished tasks (7/30 days/all) with "N older hidden" | Same | C (filter), U |
| 8.9 | Card context menu: Rename, Pin, Status, Priority, Type, Labels, Copy ID, Release from Agent (when one holds it), Archive, Delete | Same | U |
| 8.10 | Delete key deletes selected (asks if setting), Escape deselects, click empty deselects | Same | U |
| 8.11 | Empty lane hint ("Drop tasks here" / "No matching tasks") | Same | U |
| 8.12 | Agent claims: a chip with the agent's name on cards an agent holds (caution color when blocked), an Agent row with Release in the task panel, Task › Release from Agent (⌥⌘L) | Same chip and row (board and list), palette command, seeded claim; Ctrl+Alt+L | C |

## 9. List layout

| # | Feature | Windows | Check |
|---|---|---|---|
| 9.1 | Sections per lane with status, count, + | Same | U |
| 9.2 | Rows: type, ID, title (double-click rename), module, 2 labels, due, priority; selection; context menu; Delete | Same | U |

## 10. Task panel (inspector)

| # | Feature | Windows | Check |
|---|---|---|---|
| 10.1 | Opens beside the page when a task is selected on Board; Details / History tabs; expand (⌘O); close (Escape) | Same | U |
| 10.2 | Breadcrumb with Copy ID | Same | U |
| 10.3 | Title: saves after 2 s pause, Return, leaving, ✓ button | Same | U |
| 10.4 | Status, Type, Priority, Labels (+ menu, Manage Labels…), Due date (calendar, Today, No Due Date), Module | Same | U |
| 10.5 | Notes: Markdown live preview editor; saves like title | Same (see 13) | U |
| 10.6 | Created / Updated / Completed timestamps | Same | U |
| 10.7 | History: change rows with icon, time, old → new (strikethrough), empty state | Same | U |

## 11. Work item sheet

| # | Feature | Windows | Check |
|---|---|---|---|
| 11.1 | New work item (⌘N): project breadcrumb, title, notes, Status, Type, Priority, Labels, Due (Today/Tomorrow/week/two weeks/none), Module | ContentDialog-style sheet, same fields | U |
| 11.2 | Create more toggle; Return in title creates; ⌘↩ creates; Cancel/Escape | Ctrl+Enter | U |
| 11.3 | Edit existing (⌘O / expand): heading is the ID, Save | Same | U |
| 11.4 | Module filter pre-fills module | Same | C |

## 12. Home

| # | Feature | Windows | Check |
|---|---|---|---|
| 12.1 | Greeting by hour + date | Same | U |
| 12.2 | Overdue, Due this week, In progress (across projects, with project) | Same | U |
| 12.3 | Project progress tiles | Same | U |
| 12.4 | Empty state | Same | U |

## 13. Markdown notes editor

| # | Feature | Windows | Check |
|---|---|---|---|
| 13.1 | Live preview: caret line raw, other lines formatted; all formatted when unfocused | RichEditBox with hidden-text formatting recomputed on caret move | C (styler), U |
| 13.2 | Headings 1–6, bullets, numbered, checklists (click toggles), quotes, rules, fenced code, inline code, bold, italic, strikethrough, links (click opens) | Same, styler shared in OpenBoard.Core | C |
| 13.3 | Ctrl+B / Ctrl+I wrap selection | Same | U |
| 13.4 | Code block panel with language label, copy button, syntax colors for ~25 languages | Same highlighter ported | C |
| 13.5 | Editor grows with text | Same | U |

## 14. Search and command bar (⌘K)

| # | Feature | Windows | Check |
|---|---|---|---|
| 14.1 | Overlay, dimmed backdrop, search across projects/work items/modules | Same | U |
| 14.2 | Commands (app, project, selected task: rename, done, pin, archive, delete, move to lane, priority) with prefix matching; actions first when the first word starts a command | Same list and rules | C, U |
| 14.3 | Up/Down/Return/Escape, hover highlights | Same | U |

## 15. Projects list, Manage Projects, Archive, Project Settings, Modules

| # | Feature | Windows | Check |
|---|---|---|---|
| 15.1 | All Projects (⌘P): filter, open counts, keys, keyboard, Manage…/New Project | Ctrl+P flyout | U |
| 15.2 | Manage Projects (⌥⌘P): reorder by drag, archive, restore, delete (confirm) | Ctrl+Alt+P | U |
| 15.3 | Archived Work Items: restore, delete for good (confirm), relative time | Same | U |
| 15.4 | Project Settings (⌥⌘,): name, key (validated), description, icon, Edit Theme…, labels add/rename/recolor/delete | Ctrl+Alt+, | U |
| 15.5 | Module editor (new/edit) | Same | U |
| 15.6 | Delete project / lane / task confirmations; rename lane prompt | ContentDialog | U |

## 16. Settings window (⌘,)

| # | Tab | Settings | Check |
|---|---|---|---|
| 16.1 | General | Open at launch (Home/last project), new task position, ask before deleting | U |
| 16.2 | Appearance | Theme, accent, density, page frame (on, width, corners, full screen) | U |
| 16.3 | Sidebar | Peek on left edge, project theme tint (window/sidebar/off), swipe, show modules and labels | U |
| 16.4 | Board | Card style, card fields, backlog column, done window | U |
| 16.5 | Data | Data file path + Show in Explorer, daily automatic backups (14 kept), last backup, Show Backups, Back Up Now, Import, Export (Add `openboard` to PATH is under General) | C (backups), U |
| 16.6 | Icon | Look light/dark, 10 styles | U |
| 16.7 | Settings persisted; test runs use cleared settings and `APP_SET` | `%APPDATA%\OpenBoard\settings.json` | C |
| 16.8 | Search settings (in Settings window and from ⌘K / Ctrl+K), jump and highlight | `SettingsCatalog` + sidebar search box + `Reveal` | C, U |

## 17. Menus and keyboard shortcuts

Every action has a menu item (title-bar `MenuBar`: File, View, Project, Task) and a shortcut. Mapping:
⌘→Ctrl, ⇧→Shift, ⌥⌘ and ⌃⌘→Ctrl+Alt, ⌃digit→Alt+digit, ⌘,→Ctrl+, .

| macOS | Windows | Action |
|---|---|---|
| ⌘N / ⇧⌘N | Ctrl+N / Ctrl+Shift+N | New work item / project |
| ⌃⌘I, ⌃⌘R, ⇧⌘T, ⌥⌘, | Ctrl+Alt+I, Ctrl+Alt+R, Ctrl+Shift+T, Ctrl+Alt+, | Icon, rename, theme, project settings |
| ⌃⌘M, ⌥⌘E, ⌥⌘P, ⌃⌘A | Ctrl+Alt+M, Ctrl+Alt+E, Ctrl+Alt+P, Ctrl+Alt+A | New module, export project, manage, archive project |
| ⇧⌘I / ⇧⌘E | Ctrl+Shift+I / Ctrl+Shift+E | Import / Export |
| ⌘K, ⌘0, ⌘1–4 | Ctrl+K / Ctrl+Shift+P, Ctrl+0, Ctrl+1–4 | Search, Home, tabs |
| ⌥⌘← / ⌥⌘→, ⌘P, ⌃1–9 | Ctrl+Alt+← / → (or Ctrl+Tab / Ctrl+Shift+Tab), Ctrl+P, Alt+1–9 | Projects |
| ⌥⌘F, ⌘S | Ctrl+Alt+F, Ctrl+S | Page frame, sidebar |
| ⌘O, ⇧⌘R, ⌘], ⌘[, ⌘↩ | Ctrl+O, Ctrl+Shift+R, Ctrl+], Ctrl+[, Ctrl+Enter | Task open, rename, next/previous lane, done |
| ⌘, | Ctrl+, | Settings |
| — | Ctrl+/ | Keyboard shortcuts cheat sheet |

Destructive items have no text-editing shortcut (Delete only acts on the board/list, not in fields).

## 18. Test hooks and tooling

| # | macOS | Windows | Check |
|---|---|---|---|
| 18.1 | `APP_STORE` (only in /tmp for tests), `APP_SEED=1`, `APP_SET` | Same variables; test stores must be under `%TEMP%` | U |
| 18.2 | Seed data (3 projects) | Ported | C, U |
| 18.3 | `mac/tools/snap.sh` snapshot checks (MODAL, SHORTCUT, SEARCH, NEWPROJECT, PROJECTMENU, PROJECTLIST, PINS, COMMAND, RENAME, HISTORY, CREATE, MARKDOWN, EDIT, DROP, AGENT, ARCHIVE) | `windows/tests/ui/run.ps1` with WinApp CLI (`winapp ui`) + screenshots light/dark | U |
| 18.4 | Release: DMG on tag | GitHub Actions `release.yml`: self-contained zips (x64, arm64) with app + `openboard.exe`, attached to the release after the DMG job | CI |

## Not ported, on purpose

- macOS-only mechanics with no Windows counterpart: the AppKit right-click fallback menu
  (`SidebarMenuFallback`, a SwiftUI bug workaround), the traffic-light repositioning, `ApplePersistenceIgnoreState`,
  the `.icns` gray-box rules, and the memory stress runner (`mac/tools/stress.sh`, measures AppKit/SwiftUI leaks).
- The website (`site/`) is unchanged; it is not part of the app.

## Native bridge pointer ownership

Pass UTF-8, NUL-terminated strings to the C ABI. Optional arguments may be null. If supplied, the error pointer passed to `ob_store_open` must point to writable storage for one pointer. Use an open handle for calls, close it once with `ob_store_close`, and release each returned string once with `ob_string_free`.
