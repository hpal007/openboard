//! Small, line-based highlighter. Language names and keyword lists follow mac/Sources/OpenBoard/Markdown.swift.
use super::Span;

pub(super) fn fence(line: &str) -> Option<&str> {
    line.trim_start_matches(' ').strip_prefix("```")
}

pub(super) fn block(text: &str, caret: usize) -> Option<&str> {
    let mut start = None;
    let mut offset = 0;
    for (number, line) in text.split_inclusive('\n').enumerate() {
        if fence(line).is_some() {
            if let Some((opening, from)) = start.take() {
                if (opening..=number).contains(&caret) {
                    return Some(&text[from..offset]);
                }
            } else {
                start = Some((number, offset + line.len()));
            }
        }
        offset += line.len();
    }
    start.filter(|(opening, _)| caret >= *opening).map(|(_, from)| &text[from..])
}

fn language(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name {
        "swift" => (
            "let var func if else guard return struct class enum protocol extension import for in while repeat switch case default break continue true false nil self Self init deinit throw throws rethrows try catch async await static private public internal fileprivate open some any where as is inout mutating final override lazy weak defer do",
            "//",
        ),
        "js" | "javascript" | "ts" | "typescript" | "jsx" | "tsx" => (
            "const let var function return if else for of in while do switch case default break continue new class extends import from export as async await try catch finally throw true false null undefined this typeof instanceof interface type enum implements readonly public private protected static yield delete void",
            "//",
        ),
        "python" | "py" => (
            "def class return if elif else for while in import from as with try except finally raise True False None and or not is lambda yield pass break continue async await global nonlocal assert del self",
            "#",
        ),
        "go" | "golang" => (
            "func package import var const type struct interface map chan go defer return if else for range switch case default break continue fallthrough select nil true false",
            "//",
        ),
        "rust" | "rs" => (
            "fn let mut pub struct enum impl trait use mod match if else for while loop return true false self Self as ref where async await crate super const static move dyn unsafe type in break continue",
            "//",
        ),
        "java" | "kotlin" | "kt" | "scala" | "cs" | "csharp" => (
            "public private protected class interface extends implements static final abstract void int long double float boolean char byte short new return if else for while do switch case default break continue try catch finally throw throws import package true false null this super fun val var object when is in out data sealed override open companion suspend",
            "//",
        ),
        "c" | "cpp" | "c++" | "h" | "objc" => (
            "int long short char float double void unsigned signed const static struct union enum typedef return if else for while do switch case default break continue sizeof include define class public private protected virtual template typename namespace using new delete true false nullptr auto",
            "//",
        ),
        "ruby" | "rb" => (
            "def end class module if elsif else unless do while until for in return require require_relative true false nil self yield begin rescue ensure then case when attr_accessor",
            "#",
        ),
        "sh" | "bash" | "zsh" | "shell" | "console" => (
            "if then else elif fi for do done while until case esac function return export local in echo cd exit source set unset readonly",
            "#",
        ),
        "sql" => (
            "select from where insert into update set delete create table alter drop join left right inner outer full on as and or not null is in order by group having limit offset values primary key foreign references distinct union all case when then else end count sum avg min max",
            "--",
        ),
        "yaml" | "yml" => ("true false null yes no on off", "#"),
        "json" => ("true false null", ""),
        "css" | "scss" => ("", ""),
        "html" | "xml" | "svg" | "vue" => ("", ""),
        _ => return None,
    })
}

// shortcut: strings and comments are local to one line, as in the Mac editor.
pub(super) fn highlight(line: &[char], name: &str, spans: &mut Vec<Span>) {
    let Some((keywords, comment)) = language(name) else { return };
    let mut i = 0;
    while i < line.len() {
        let start = i;
        let c = line[i];
        if !comment.is_empty() && line[i..].iter().copied().take(comment.len()).eq(comment.chars()) {
            spans.push((i, line.len(), "comment"));
            break;
        }
        i += 1;
        if matches!(c, '"' | '\'' | '`') {
            while i < line.len() {
                let ch = line[i];
                i += 1;
                if ch == c {
                    break;
                }
                if ch == '\\' && i < line.len() {
                    i += 1;
                }
            }
            spans.push((start, i, "literal"));
        } else if c.is_ascii_digit() {
            while i < line.len() && (line[i].is_ascii_digit() || line[i] == '.') {
                i += 1;
            }
            spans.push((start, i, "number"));
        } else if c.is_alphabetic() || c == '_' {
            while i < line.len() && (line[i].is_alphanumeric() || line[i] == '_') {
                i += 1;
            }
            let word: String = line[start..i].iter().collect();
            if keywords
                .split_ascii_whitespace()
                .any(|kw| if name == "sql" { word.eq_ignore_ascii_case(kw) } else { word == kw })
                || (matches!(name, "css" | "scss" | "yaml" | "yml") && line.get(i) == Some(&':'))
                || (matches!(name, "html" | "xml" | "svg" | "vue")
                    && (line.get(i) == Some(&'=')
                        || matches!(start.checked_sub(1).and_then(|n| line.get(n)), Some('<' | '/'))))
            {
                spans.push((start, i, "keyword"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_only_the_current_block_verbatim() {
        let notes = "Notlar\n```rs\n  let ağ = 1;\n\n```\ntext\n  ```py\nprint('ç')";
        for row in 1..=4 {
            assert_eq!(block(notes, row), Some("  let ağ = 1;\n\n"));
        }
        assert_eq!(block(notes, 5), None);
        assert_eq!(block(notes, 7), Some("print('ç')"));
        assert_eq!(block("```\n```", 1), Some(""));
    }

    #[test]
    fn syntax_offsets_are_characters_and_strings_protect_comments() {
        let tokens = |text: &str, name| {
            let mut spans = Vec::new();
            highlight(&text.chars().collect::<Vec<_>>(), name, &mut spans);
            spans
        };
        assert_eq!(
            tokens("let ç = \"//\"; // ok", "rs"),
            vec![(0, 3, "keyword"), (8, 12, "literal"), (14, 19, "comment")]
        );
        assert_eq!(tokens("SELECT 23", "sql"), vec![(0, 6, "keyword"), (7, 9, "number")]);
        assert_eq!(tokens("def x(): # hi", "py"), vec![(0, 3, "keyword"), (9, 13, "comment")]);
        assert!(tokens("let x = 1", "unknown").is_empty());
    }
}
