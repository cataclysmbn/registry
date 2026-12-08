//! YAML output matching `@std/yaml` `stringify(value, { quoteStyle: '"' })` (block style, 2-space
//! indent, 80-column folding) so rewritten manifests keep the formatting the TypeScript tools produced.

use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

const INDENT: usize = 2;
const LINE_WIDTH: usize = 80;

pub fn stringify(value: &Value) -> String {
    format!("{}\n", node(value, 0, true))
}

fn node(value: &Value, level: usize, compact: bool) -> String {
    let separator = format!("\n{}", " ".repeat(INDENT * level));
    let prefix = if compact { "" } else { separator.as_str() };
    match value {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => scalar(s, level, false),
        Value::Array(items) if items.is_empty() => "[]".into(),
        Value::Object(map) if map.is_empty() => "{}".into(),
        Value::Array(items) => {
            let items: Vec<_> = items
                .iter()
                .map(|item| match node(item, level + 1, true) {
                    s if s.starts_with('\n') => format!("-{s}"),
                    s => format!("- {s}"),
                })
                .collect();
            prefix.to_string() + &items.join(&separator)
        }
        Value::Object(map) => {
            let pairs: Vec<_> = map
                .iter()
                .map(|(key, value)| {
                    let key = scalar(key, level + 1, true);
                    let explicit = key.encode_utf16().count() > 1024;
                    let value = node(value, level + 1, explicit);
                    let colon = if value.starts_with('\n') { ":" } else { ": " };
                    match explicit {
                        true => format!("? {key}{separator}{colon}{value}"),
                        false => format!("{key}{colon}{value}"),
                    }
                })
                .collect();
            prefix.to_string() + &pairs.join(&separator)
        }
    }
}

#[derive(PartialEq)]
enum Style {
    Plain,
    Literal,
    Folded,
    Double,
}

/// YAML 1.2 printable characters, checked per UTF-16 code unit as `@std/yaml` does, so characters
/// outside the BMP (surrogates) count as unprintable.
fn printable(c: char) -> bool {
    matches!(c, '\u{20}'..='\u{7e}' | '\u{a1}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}')
        && !matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}')
}

fn plain_safe(c: char) -> bool {
    printable(c) && !matches!(c, ',' | '[' | ']' | '{' | '}' | ':' | '#')
}

fn plain_safe_first(c: char) -> bool {
    plain_safe(c) && !"\t -?&*!|>'\"%@`".contains(c)
}

/// Whether a plain scalar would load as something other than a string (null, bool, int, float,
/// timestamp or merge key in the `@std/yaml` default schema).
fn implicit(s: &str) -> bool {
    static FLOAT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:[-+]?(?:0|[1-9][0-9_]*)(?:\.[0-9_]*)?(?:[eE][-+]?[0-9]+)?|\.[0-9_]+(?:[eE][-+]?[0-9]+)?|[-+]?\.(?:inf|Inf|INF)|\.(?:nan|NaN|NAN))$").unwrap()
    });
    static TIMESTAMP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}$|^[0-9]{4}-[0-9][0-9]?-[0-9][0-9]?(?:[Tt]|[ \t]+)[0-9][0-9]?:[0-9]{2}:[0-9]{2}(?:\.[0-9]*)?(?:[ \t]*(?:Z|[-+][0-9][0-9]?(?::[0-9]{2})?))?$").unwrap()
    });
    let int = || {
        let digits = s.strip_prefix(['-', '+']).unwrap_or(s);
        let (radix, body) = match digits.strip_prefix('0') {
            Some("") => return true,
            Some(rest) => match rest.strip_prefix('b').or_else(|| rest.strip_prefix('x')) {
                Some(body) => (if rest.starts_with('b') { 2 } else { 16 }, body),
                None => (8, rest),
            },
            // `@std/yaml` only accepts base 60 for other decimals, which then never matches.
            None => return false,
        };
        body.chars().any(|c| c != '_')
            && !body.ends_with('_')
            && body.chars().all(|c| c == '_' || c.is_digit(radix))
    };
    matches!(s, "~" | "null" | "Null" | "NULL" | "<<")
        || matches!(s, "true" | "True" | "TRUE" | "false" | "False" | "FALSE")
        || int()
        || (FLOAT.is_match(s) && !s.ends_with('_'))
        || TIMESTAMP.is_match(s)
}

fn choose_style(chars: &[char], single_line: bool, width: usize) -> Style {
    let mut plain = plain_safe_first(chars[0]) && !matches!(chars[chars.len() - 1], ' ' | '\t');
    let (mut line_break, mut foldable, mut previous_break) = (false, false, -1isize);
    let long_line = |end: usize, previous: isize| {
        end as isize - previous - 1 > width as isize
            && chars.get((previous + 1) as usize) != Some(&' ')
    };
    for (i, &c) in chars.iter().enumerate() {
        if c == '\n' && !single_line {
            line_break = true;
            foldable = foldable || long_line(i, previous_break);
            previous_break = i as isize;
        } else if !printable(c) {
            return Style::Double;
        }
        plain = plain && plain_safe(c);
    }
    foldable = !single_line && (foldable || long_line(chars.len(), previous_break));
    if !line_break && !foldable {
        let s: String = chars.iter().collect();
        return if plain && !implicit(&s) { Style::Plain } else { Style::Double };
    }
    if foldable { Style::Folded } else { Style::Literal }
}

/// Breaks a line greedily at single spaces. Keeps lines that start with a space unfolded.
fn fold_line(line: &[char], width: usize) -> String {
    if line.first().is_none_or(|&c| c == ' ') {
        return line.iter().collect();
    }
    let (mut start, mut current, mut lines) = (0, 0, Vec::<&[char]>::new());
    let breaks =
        (0..line.len().saturating_sub(1)).filter(|&i| line[i] == ' ' && line[i + 1] != ' ');
    for next in breaks {
        if next - start > width {
            let end = if current > start { current } else { next };
            lines.push(&line[start..end]);
            start = end + 1;
        }
        current = next;
    }
    if line.len() - start > width && current > start {
        lines.extend([&line[start..current], &line[current + 1..]]);
    } else {
        lines.push(&line[start..]);
    }
    lines.iter().map(|l| l.iter().collect::<String>()).collect::<Vec<_>>().join("\n")
}

fn fold(chars: &[char], width: usize) -> String {
    let first_break = chars.iter().position(|&c| c == '\n').unwrap_or(chars.len());
    let mut result = fold_line(&chars[..first_break], width);
    let mut previous_more_indented = matches!(chars.first(), Some('\n' | ' '));
    let mut rest = &chars[first_break..];
    while !rest.is_empty() {
        let newlines = rest.iter().take_while(|&&c| c == '\n').count();
        let len = rest[newlines..].iter().position(|&c| c == '\n').unwrap_or(rest.len() - newlines);
        let line = &rest[newlines..newlines + len];
        let more_indented = line.first() == Some(&' ');
        result += &"\n".repeat(newlines);
        if !previous_more_indented && !more_indented && !line.is_empty() {
            result.push('\n');
        }
        result += &fold_line(line, width);
        previous_more_indented = more_indented;
        rest = &rest[newlines + len..];
    }
    result
}

fn block_header(s: &str) -> String {
    let indicator = if s.trim_start_matches('\n').starts_with(' ') { "2" } else { "" };
    let chomp = match (s.ends_with('\n'), s.ends_with("\n\n") || s == "\n") {
        (true, true) => "+",
        (true, false) => "",
        _ => "-",
    };
    format!("{indicator}{chomp}\n")
}

fn block(s: &str, indent: usize) -> String {
    let lines: Vec<_> = s
        .split('\n')
        .map(|line| if line.is_empty() { String::new() } else { " ".repeat(indent) + line })
        .collect();
    let indented = lines.join("\n");
    indented.strip_suffix('\n').map(str::to_string).unwrap_or(indented)
}

fn escape(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\0' => "\\0".into(),
            '\u{7}' => "\\a".into(),
            '\u{8}' => "\\b".into(),
            '\t' => "\\t".into(),
            '\n' => "\\n".into(),
            '\u{b}' => "\\v".into(),
            '\u{c}' => "\\f".into(),
            '\r' => "\\r".into(),
            '\u{1b}' => "\\e".into(),
            '"' => "\\\"".into(),
            '\\' => "\\\\".into(),
            '\u{85}' => "\\N".into(),
            '\u{a0}' => "\\_".into(),
            '\u{2028}' => "\\L".into(),
            '\u{2029}' => "\\P".into(),
            c if printable(c) => c.to_string(),
            c if (c as u32) <= 0xff => format!("\\x{:02X}", c as u32),
            c if (c as u32) <= 0xffff => format!("\\u{:04X}", c as u32),
            c => format!("\\U{:08X}", c as u32),
        })
        .collect()
}

fn scalar(s: &str, level: usize, is_key: bool) -> String {
    const DEPRECATED_BOOLEANS: [&str; 16] = [
        "y", "Y", "yes", "Yes", "YES", "on", "On", "ON", "n", "N", "no", "No", "NO", "off", "Off",
        "OFF",
    ];
    if s.is_empty() {
        return "''".into();
    }
    if DEPRECATED_BOOLEANS.contains(&s) {
        return format!("'{s}'");
    }
    let indent = INDENT * level.max(1);
    let width = LINE_WIDTH.saturating_sub(indent).max(40);
    let chars: Vec<char> = s.chars().collect();
    match choose_style(&chars, is_key, width) {
        Style::Plain => s.into(),
        Style::Literal => format!("|{}{}", block_header(s), block(s, indent)),
        Style::Folded => format!(">{}{}", block_header(s), block(&fold(&chars, width), indent)),
        Style::Double => format!("\"{}\"", escape(s)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scalars() {
        let cases = [
            ("plain text", "plain text"),
            ("1.0", "\"1.0\""),
            ("1.0.0", "1.0.0"),
            ("true", "\"true\""),
            ("yes", "'yes'"),
            ("", "''"),
            ("0x1F", "\"0x1F\""),
            ("089", "089"),
            ("2025-01-01", "\"2025-01-01\""),
            ("2025-01-01T00:00:00.000Z", "\"2025-01-01T00:00:00.000Z\""),
            ("https://example.com", "\"https://example.com\""),
            (">=0.9.1", "\">=0.9.1\""),
            ("trailing ", "\"trailing \""),
            ("tab\there", "\"tab\\there\""),
            ("emoji 🎮", "\"emoji \\U0001F3AE\""),
            ("한국어", "한국어"),
        ];
        for (input, expected) in cases {
            assert_eq!(scalar(input, 1, false), expected, "{input:?}");
        }
    }

    #[test]
    fn block_scalars() {
        assert_eq!(scalar("a\nb\n", 1, false), "|\n  a\n  b");
        assert_eq!(scalar("a\nb", 1, false), "|-\n  a\n  b");
        assert_eq!(scalar(" a\nb", 1, false), "|2-\n   a\n  b");
        let long = "word ".repeat(20) + "end";
        assert_eq!(
            scalar(&long, 1, false),
            format!(">-\n  {}word\n  {}end", "word ".repeat(14), "word ".repeat(5))
        );
        assert_eq!(scalar(&"x".repeat(90), 1, false), format!(">-\n  {}", "x".repeat(90)));
        assert_eq!(scalar("para one\n\npara two", 1, false), "|-\n  para one\n\n  para two");
    }

    #[test]
    fn documents() {
        let value = json!({
            "author": ["A", "B"],
            "empty": [],
            "source": {"type": "github_archive", "commit_sha": "abc"},
            "releases": [{"version": "1.0.0", "source": {"url": "x"}}],
            "uses_lua": false,
            "lua_api_version": 2,
            "dependencies": {"bn": ">=0.9.1"},
        });
        let expected = "author:\n  - A\n  - B\nempty: []\nsource:\n  type: github_archive\n  commit_sha: abc\n\
            releases:\n  - version: 1.0.0\n    source:\n      url: x\nuses_lua: false\nlua_api_version: 2\n\
            dependencies:\n  bn: \">=0.9.1\"\n";
        assert_eq!(stringify(&value), expected);
    }
}
