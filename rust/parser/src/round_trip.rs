//! The round trip between a bluebook's two forms: a bluebook written out as sentences (or as the
//! Ruby form) and read back must declare the same IR. Each leg either holds, or names the
//! construct that did not come back and the phrase row it points at.

// reason: the report is a few lines of text built a line at a time.
#![allow(clippy::format_push_string)]

use crate::emit::{self, JsonValue};
use crate::ir;
use crate::parse;
use crate::render_ruby;
use crate::sentence;

/// The most differences one leg reports; the rest are counted.
const SHOWN: usize = 12;

/// How one leg of the trip went.
pub enum Leg {
    /// Written out and read back to the same IR.
    Same,
    /// The writer has no wording for a construct; the reason names it.
    Unsaid(String),
    /// The written text did not read back; the parser's diagnostic.
    Unread(String),
    /// It read back to a different IR: each difference as `(path, before, after)`.
    Differs(Vec<(String, String, String)>),
}

impl Leg {
    /// Whether the leg held.
    pub const fn holds(&self) -> bool {
        matches!(self, Self::Same)
    }
}

/// The sentences leg: `bluebook` written as sentences and read back.
pub fn sentences_leg(bluebook: &ir::Bluebook) -> Leg {
    match sentence::format::sentences(bluebook) {
        Err(why) => Leg::Unsaid(why),
        Ok(text) => read_back(bluebook, "<sentences>", &text),
    }
}

/// The Ruby leg: `bluebook` written in the Ruby form and read back.
pub fn ruby_leg(bluebook: &ir::Bluebook) -> Leg {
    match render_ruby::ruby_form(bluebook) {
        Err(why) => Leg::Unsaid(why),
        Ok(text) => read_back(bluebook, "<ruby>.bluebook", &text),
    }
}

/// Parses `text` as the bluebook and compares its IR with `original`'s.
fn read_back(original: &ir::Bluebook, label: &str, text: &str) -> Leg {
    let files = vec![(label.to_string(), text.to_string())];
    match parse::declaration::parse_bluebook(&original.name, &files) {
        Err(diagnostic) => Leg::Unread(diagnostic.to_string()),
        Ok(back) => {
            let mut found = Vec::new();
            differences(
                "",
                &emit::bluebook_json(original),
                &emit::bluebook_json(&back),
                &mut found,
            );
            if found.is_empty() {
                Leg::Same
            } else {
                Leg::Differs(found)
            }
        }
    }
}

/// Collects every place `before` and `after` disagree, as dotted paths; an array element is named
/// by its `name` field when it has one.
fn differences(
    path: &str,
    before: &JsonValue,
    after: &JsonValue,
    found: &mut Vec<(String, String, String)>,
) {
    match (before, after) {
        (JsonValue::Object(left), JsonValue::Object(right)) => {
            for (key, value) in left {
                let other = right.iter().find(|(k, _)| k == key).map(|(_, v)| v);
                let here = join(path, key);
                match other {
                    Some(other) => differences(&here, value, other, found),
                    None => found.push((here, short(value), "(absent)".to_string())),
                }
            }
            for (key, value) in right {
                if !left.iter().any(|(k, _)| k == key) {
                    found.push((join(path, key), "(absent)".to_string(), short(value)));
                }
            }
        }
        (JsonValue::Array(left), JsonValue::Array(right)) => {
            for index in 0..left.len().max(right.len()) {
                let here = format!(
                    "{path}[{}]",
                    element_label(left.get(index).or_else(|| right.get(index)), index)
                );
                match (left.get(index), right.get(index)) {
                    (Some(l), Some(r)) => differences(&here, l, r, found),
                    (Some(l), None) => found.push((here, short(l), "(absent)".to_string())),
                    (None, Some(r)) => found.push((here, "(absent)".to_string(), short(r))),
                    (None, None) => {}
                }
            }
        }
        _ if before != after => found.push((path.to_string(), short(before), short(after))),
        _ => {}
    }
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

/// An array element's label: its `name`, else its index.
fn element_label(element: Option<&JsonValue>, index: usize) -> String {
    if let Some(JsonValue::Object(fields)) = element {
        if let Some((_, JsonValue::String(name))) = fields.iter().find(|(k, _)| k == "name") {
            return name.clone();
        }
    }
    index.to_string()
}

/// A value on one line, cut to a readable length.
fn short(value: &JsonValue) -> String {
    let text = emit::write(value)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if text.chars().count() > 70 {
        format!("{}…", text.chars().take(70).collect::<String>())
    } else {
        text
    }
}

/// The block of the sentence form that a collection of the IR is written in.
const CONTEXTS: &[(&str, &str)] = &[
    ("aggregates", "Aggregate"),
    ("entities", "Aggregate"),
    ("attributes", "Has"),
    ("value_objects", "ValueObject"),
    ("lifecycle", "Lifecycle"),
    ("commands", "Command"),
    ("queries", "Query"),
    ("policies", "Policy"),
    ("read_models", "Report"),
    ("sagas", "Process"),
    ("handlers", "Handler"),
];

/// What a differing path points at in the sentence table: the field that differs, the block it
/// is written in, and the live phrase rows of that block whose id names the field, or that none
/// does (the row the sentence form is missing).
pub fn phrase_hint(path: &str) -> String {
    let parts: Vec<&str> = path
        .split('.')
        .map(|part| part.split('[').next().unwrap_or(part))
        .collect();
    let field = parts.last().copied().unwrap_or_default();
    let context = parts
        .iter()
        .rev()
        .find_map(|part| {
            CONTEXTS
                .iter()
                .find(|(key, _)| key == part)
                .map(|(_, block)| *block)
        })
        .unwrap_or("Domain");
    let stem = field.trim_end_matches('s');
    let rows: Vec<&str> = crate::phrases::PHRASES
        .iter()
        .filter(|row| {
            row.live() && row.context == context && !stem.is_empty() && row.id.contains(stem)
        })
        .map(|row| row.id)
        .collect();
    if rows.is_empty() {
        format!("no {context} phrase row says {field}")
    } else {
        format!("{context} phrase rows: {}", rows.join(", "))
    }
}

/// The report of both legs for `name`, as the lines a reader sees.
pub fn report(name: &str, legs: &[(&str, &Leg)]) -> String {
    let mut out = format!("Round trip of {name}\n");
    for (label, leg) in legs {
        match leg {
            Leg::Same => out.push_str(&format!("  {label}: the same IR comes back\n")),
            Leg::Unsaid(why) => out.push_str(&format!("  {label}: not written — {why}\n")),
            Leg::Unread(why) => {
                out.push_str(&format!("  {label}: written but not read back — {why}\n"));
            }
            Leg::Differs(found) => {
                out.push_str(&format!(
                    "  {label}: {} differences in the IR read back\n",
                    found.len()
                ));
                for (path, before, after) in found.iter().take(SHOWN) {
                    let hint = phrase_hint(path);
                    out.push_str(&format!("    {path}: {before} -> {after}  ({hint})\n"));
                }
                if found.len() > SHOWN {
                    out.push_str(&format!("    … and {} more\n", found.len() - SHOWN));
                }
            }
        }
    }
    out
}
