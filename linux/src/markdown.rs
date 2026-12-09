//! Notes are Markdown, shown formatted as they are typed: the line with the caret shows its marks,
//! the other lines (all of them once focus leaves) hide them. Headings, lists, checklists, quotes,
//! fenced and inline code, rules, bold, italic, strikethrough, links. Ctrl B and Ctrl I wrap the
//! selection.

use std::cell::Cell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib, pango};
use gtk4 as gtk;

/// A styled run of one line: first character, one past the last, and the tag's name.
type Span = (usize, usize, &'static str);

/// The spans of one line. `in_fence` carries a ``` block from line to line.
// shortcut: marks don't nest (bold inside italic stays plain); a real parser if notes need it.
fn line_spans(line: &[char], in_fence: &mut bool) -> Vec<Span> {
    let n = line.len();
    let indent = line.iter().take_while(|c| **c == ' ').count();
    let rest = &line[indent..];
    let starts = |text: &str| rest.len() >= text.len() && rest.iter().zip(text.chars()).all(|(a, b)| *a == b);
    if starts("```") {
        *in_fence = !*in_fence;
        return vec![(0, n, "code"), (0, n, "dim")];
    }
    if *in_fence {
        return vec![(0, n, "code")];
    }
    let mut spans = Vec::new();
    let mut from = 0;
    let hashes = line.iter().take_while(|c| **c == '#').count();
    if (1..=6).contains(&hashes) && line.get(hashes) == Some(&' ') {
        spans.push((0, hashes + 1, "hide"));
        spans.push((hashes + 1, n, ["h1", "h2", "h3"][hashes.min(3) - 1]));
        from = hashes + 1;
    } else if starts("> ") {
        spans.push((indent, indent + 2, "hide"));
        spans.push((indent + 2, n, "quote"));
        from = indent + 2;
    } else if rest.len() >= 3 && rest.iter().all(|c| *c == '-') {
        return vec![(0, n, "dim")];
    } else if starts("- ") || starts("* ") || starts("+ ") {
        spans.push((indent, indent + 1, "dim"));
        from = indent + 2;
        let done = starts("- [x] ") || starts("- [X] ");
        if done || starts("- [ ] ") {
            spans.push((indent + 2, indent + 5, "code"));
            from = indent + 6;
        }
        if done {
            spans.push((from, n, "strike"));
            spans.push((from, n, "dim"));
        }
    }
    inline(line, from, &mut spans);
    spans
}

/// How many characters of a list line come before its text (indent, bullet or number, checkbox), so
/// wrapped lines can hang under the text. `None` for other lines.
fn list_prefix(line: &[char]) -> Option<usize> {
    let indent = line.iter().take_while(|c| **c == ' ').count();
    let rest = &line[indent..];
    let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
    let marker = match rest {
        ['-' | '*' | '+', ' ', ..] => 2,
        _ if digits > 0 && rest.get(digits) == Some(&'.') && rest.get(digits + 1) == Some(&' ') => digits + 2,
        _ => return None,
    };
    let boxed = matches!(rest.get(marker..marker + 4), Some(['[', ' ' | 'x' | 'X', ']', ' ']));
    Some(indent + marker + if boxed { 4 } else { 0 })
}

/// A tag that hangs wrapped lines `width` pixels in, made once per width (a negative indent
/// alone hangs in GTK; a left margin would push the first line in too).
fn hanging_tag(buffer: &gtk::TextBuffer, width: i32) -> String {
    let name = format!("hang-{width}");
    if buffer.tag_table().lookup(&name).is_none() {
        buffer.tag_table().add(&gtk::TextTag::builder().name(&name).indent(-width).build());
    }
    name
}

/// A run between two marks `width` wide; returns where to read on.
fn wrap(spans: &mut Vec<Span>, open: usize, close: usize, width: usize, tag: &'static str) -> usize {
    spans.push((open, open + width, "hide"));
    spans.push((open + width, close, tag));
    spans.push((close, close + width, "hide"));
    close + width
}

/// Code, bold, strikethrough, italic, and links inside a line.
fn inline(line: &[char], from: usize, spans: &mut Vec<Span>) {
    let n = line.len();
    let find = |start: usize, mark: &[char]| {
        (start..n.saturating_sub(mark.len() - 1)).find(|at| line[*at..*at + mark.len()] == *mark)
    };
    let mut i = from;
    while i < n {
        let c = line[i];
        let doubled = line.get(i + 1) == Some(&c);
        let word_before = i > 0 && line[i - 1].is_alphanumeric();
        let next = match c {
            '`' => find(i + 1, &['`']).map(|j| wrap(spans, i, j, 1, "code")),
            '*' | '~' if doubled => find(i + 2, &[c, c])
                .filter(|j| *j > i + 2)
                .map(|j| wrap(spans, i, j, 2, if c == '*' { "bold" } else { "strike" })),
            // An underscore inside a word (snake_case) is not emphasis.
            '*' | '_' if line.get(i + 1).is_some_and(|c| *c != ' ') && !(c == '_' && word_before) => {
                find(i + 1, &[c]).filter(|j| *j > i + 1).map(|j| wrap(spans, i, j, 1, "italic"))
            }
            '[' => find(i + 1, &[']', '(']).and_then(|j| {
                find(j + 2, &[')']).map(|k| {
                    spans.push((i, i + 1, "hide"));
                    spans.push((i + 1, j, "link"));
                    spans.push((j, k + 1, "hide"));
                    k + 1
                })
            }),
            _ => None,
        };
        i = next.unwrap_or(i + 1);
    }
}

fn restyle(view: &gtk::TextView, focused: bool) {
    let buffer = view.buffer();
    let (start, end) = buffer.bounds();
    buffer.remove_all_tags(&start, &end);
    let caret = focused.then(|| buffer.iter_at_mark(&buffer.get_insert()).line());
    let mut in_fence = false;
    for (number, line) in buffer.text(&start, &end, true).split('\n').enumerate() {
        let chars: Vec<char> = line.chars().collect();
        if !in_fence
            && let Some(prefix) = list_prefix(&chars)
            && let (Some(from), Some(to)) = (
                buffer.iter_at_line_offset(number as i32, 0),
                buffer.iter_at_line_offset(number as i32, chars.len() as i32),
            )
        {
            // The checkbox is drawn in the code font, so measure the prefix as it shows.
            let text: String = chars[..prefix].iter().collect();
            let layout = view.create_pango_layout(None);
            match text.find('[') {
                Some(at) => layout.set_markup(&format!("{}<tt>{}</tt>", &text[..at], &text[at..])),
                None => layout.set_text(&text),
            }
            buffer.apply_tag_by_name(&hanging_tag(&buffer, layout.pixel_size().0), &from, &to);
        }
        for (from, to, tag) in line_spans(&chars, &mut in_fence) {
            if from >= to || (tag == "hide" && caret == Some(number as i32)) {
                continue;
            }
            let ends = (
                buffer.iter_at_line_offset(number as i32, from as i32),
                buffer.iter_at_line_offset(number as i32, to as i32),
            );
            if let (Some(from), Some(to)) = ends {
                buffer.apply_tag_by_name(tag, &from, &to);
            }
        }
    }
}

/// Puts `mark` on both sides of the selection, or takes it off when it is already there.
fn toggle_mark(buffer: &gtk::TextBuffer, mark: &str) {
    let Some((start, end)) = buffer.selection_bounds() else { return };
    let text = buffer.text(&start, &end, true).to_string();
    let inner = text.strip_prefix(mark).and_then(|t| t.strip_suffix(mark));
    let replaced = inner.map(str::to_string).unwrap_or_else(|| format!("{mark}{text}{mark}"));
    let (mut start, mut end) = (start, end);
    buffer.begin_user_action();
    buffer.delete(&mut start, &mut end);
    buffer.insert(&mut start, &replaced);
    buffer.end_user_action();
}

/// Makes a text view a Markdown editor.
pub fn attach(view: &gtk::TextView) {
    let buffer = view.buffer();
    let gray = gdk::RGBA::new(0.5, 0.5, 0.5, 1.0);
    let tags = [
        gtk::TextTag::builder().name("h1").scale(1.45).weight(700),
        gtk::TextTag::builder().name("h2").scale(1.25).weight(700),
        gtk::TextTag::builder().name("h3").scale(1.1).weight(700),
        gtk::TextTag::builder().name("bold").weight(700),
        gtk::TextTag::builder().name("italic").style(pango::Style::Italic),
        gtk::TextTag::builder().name("strike").strikethrough(true),
        gtk::TextTag::builder().name("code").family("monospace").background_rgba(&gdk::RGBA::new(0.5, 0.5, 0.5, 0.18)),
        gtk::TextTag::builder().name("quote").style(pango::Style::Italic).left_margin(14).foreground_rgba(&gray),
        gtk::TextTag::builder().name("link").underline(pango::Underline::Single),
        gtk::TextTag::builder().name("dim").foreground_rgba(&gray),
        gtk::TextTag::builder().name("hide").invisible(true),
    ];
    for tag in tags {
        buffer.tag_table().add(&tag.build());
    }

    let target = view.clone();
    buffer.connect_changed(move |_| restyle(&target, target.has_focus()));
    // Moving the caret matters only when it changes line: that line shows its marks.
    let (target, line) = (view.clone(), Rc::new(Cell::new(-1)));
    buffer.connect_cursor_position_notify(move |buffer| {
        let now = buffer.iter_at_mark(&buffer.get_insert()).line();
        if line.replace(now) != now {
            restyle(&target, target.has_focus());
        }
    });
    let focus = gtk::EventControllerFocus::new();
    let target = view.clone();
    focus.connect_enter(move |_| restyle(&target, true));
    let target = view.clone();
    focus.connect_leave(move |_| restyle(&target, false));
    view.add_controller(focus);

    let keys = gtk::EventControllerKey::new();
    let target = buffer.clone();
    keys.connect_key_pressed(move |_, key, _, mods| {
        let mark = match key.to_lower() {
            gdk::Key::b => "**",
            gdk::Key::i => "*",
            _ => return glib::Propagation::Proceed,
        };
        if !mods.contains(gdk::ModifierType::CONTROL_MASK) {
            return glib::Propagation::Proceed;
        }
        toggle_mark(&target, mark);
        glib::Propagation::Stop
    });
    view.add_controller(keys);
    restyle(view, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(line: &str) -> Vec<Span> {
        line_spans(&line.chars().collect::<Vec<_>>(), &mut false)
    }

    #[test]
    fn headings_hide_their_marks() {
        assert_eq!(spans("## Plan"), vec![(0, 3, "hide"), (3, 7, "h2")]);
        assert!(spans("#hashtag").is_empty());
    }

    #[test]
    fn inline_marks() {
        assert_eq!(spans("a **b** c"), vec![(2, 4, "hide"), (4, 5, "bold"), (5, 7, "hide")]);
        assert_eq!(spans("`x`"), vec![(0, 1, "hide"), (1, 2, "code"), (2, 3, "hide")]);
        assert_eq!(spans("[a](u)"), vec![(0, 1, "hide"), (1, 2, "link"), (2, 6, "hide")]);
        assert!(spans("snake_case_name and 2 * 3 * 4").is_empty());
        assert!(spans("an open ** mark").is_empty());
    }

    #[test]
    fn list_lines_know_where_their_text_starts() {
        let prefix = |line: &str| list_prefix(&line.chars().collect::<Vec<_>>());
        assert_eq!(prefix("- item"), Some(2));
        assert_eq!(prefix("  - [x] done"), Some(8));
        assert_eq!(prefix("12. step"), Some(4));
        assert_eq!(prefix("-not a list"), None);
        assert_eq!(prefix("plain"), None);
    }

    #[test]
    fn checklists_and_fences() {
        assert_eq!(spans("- [x] done"), vec![(0, 1, "dim"), (2, 5, "code"), (6, 10, "strike"), (6, 10, "dim")]);
        let mut fence = false;
        let lines = ["```rust", "let a = *b*;", "```", "*c*"];
        let tags: Vec<Vec<&str>> = lines
            .iter()
            .map(|l| line_spans(&l.chars().collect::<Vec<_>>(), &mut fence).iter().map(|s| s.2).collect())
            .collect();
        assert_eq!(tags, vec![vec!["code", "dim"], vec!["code"], vec!["code", "dim"], vec!["hide", "italic", "hide"]]);
    }
}
