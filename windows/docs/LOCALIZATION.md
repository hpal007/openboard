# Windows Localization & RTL Guide

OpenBoard for Windows uses standard `.NET` `.resx` resources (`windows/src/OpenBoard.Core/Resources/`) loaded via `System.Resources.ResourceManager` in `OpenBoard.Core.L10n`. MSBuild compiles satellite resource assemblies (`ar/OpenBoard.Core.resources.dll`, `es/OpenBoard.Core.resources.dll`, etc.) automatically for both `dotnet test` and unpackaged (`WindowsPackageType=None`) self-contained `dotnet publish`.

## Language Selection & Live Switching

- Stored in machine-local `settings.json` under `"language"` (default `"system"` = follow Windows UI culture).
- The picker always offers the system default and English. Each translated option appears when its satellite assembly ships with the app. Recognized options include `العربية` (`ar`, RTL), `Español` (`es`), `简体中文` (`zh-Hans`), `Português (Brasil)` (`pt-BR`, for every Portuguese locale), `Tiếng Việt` (`vi`), `Українська` (`uk`), `한국어` (`ko`), `日本語` (`ja`), `Français` (`fr`), `Deutsch` (`de`).
- A new language is a `Strings.<tag>.resx`, a row in `L10n.Supported`, its locales in `L10n.MatchLanguage`, its count forms in `L10n.SelectPluralCategory`, and its tag in `LocalizationTests`.
- Simplified Chinese follows Windows for `zh-CN`, `zh-SG`, and `zh-Hans` locales. Traditional Chinese locales retain the English fallback. Chinese counts use the Other plural form.
- Dev/test pseudo-locales (`APP_SET="language=qps-ploc"` for +35% LTR expansion and `APP_SET="language=qps-plocm"` for RTL expansion) are supported for layout stress testing without appearing in the user-facing dropdown.
- Switching language updates `FlowDirection`, MenuBar, Sidebar, Board, Inspector, Search Palette, Dialogs, and Settings live without restarting.

## Translation glossary

| English | Arabic (MSA, `ar`) | Spanish (`es`) | Notes |
|---|---|---|---|
| Work item | عنصر عمل | Elemento de trabajo | Singular task/bug/feature/improvement |
| New task | مهمة جديدة | Nueva tarea | Inline lane quick-add button |
| Board | اللوحة | Tablero | Kanban / List workspace |
| Overview | نظرة عامة | Resumen | Project summary tab |
| Home | الرئيسية | Inicio | Global home page |
| Lane | عمود | Columna | Kanban column |
| Backlog | قائمة الانتظار | Pendientes | Default backlog status |
| To Do | للتنفيذ | Por hacer | Default todo status |
| In Progress | قيد التنفيذ | En progreso | Default doing status |
| Done | مكتمل | Hecho | Default done status |
| Module | وحدة | Módulo | Work grouping (epic/feature area) |
| Label | تسمية | Etiqueta | Cross-cutting tag |
| Pinned | مثبّت | Fijados | Sidebar pinned section |
| Priority | الأولوية | Prioridad | Urgent / High / Medium / Low / None |
| Grain | التحبيب | Grano | Backdrop noise texture |
| Tint | الصبغة | Tinte | Backdrop color intensity |

## Contracts & Invariants

1. **Canonical data untouched:** ISO dates (`yyyy-MM-dd`), database values, task IDs (`WEB-12`), file paths, git commit hashes, CLI/MCP arguments, and JSON export keys remain canonical and invariant across all locales.
2. **Bidi LTR isolation:** Wrap technical identifiers (`WEB-12`, file paths, CLI/MCP commands, URLs) with `L10n.Ltr(...)` so they render cleanly left-to-right inside RTL text. Keep code fences and keyboard shortcut badges `FlowDirection.LeftToRight`.
3. **Stable `AutomationId`s:** Never derive `AutomationId`s from localized display strings.
4. **CLDR plurals:** Use `L10n.Plural(prefix, count)` for counted strings; Arabic defines all 6 CLDR cardinal forms (`Zero`, `One`, `Two`, `Few`, `Many`, `Other`), Ukrainian uses `One`, `Few`, and `Many`.
5. **Automated checks:** `LocalizationTests` enforces 100% key parity, non-empty values, and placeholder parity across every shipped `.resx` file.
