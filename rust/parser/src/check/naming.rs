//! The parts of `Hecks::Naming` the model check reads, and Ruby's `inspect` spelling of the
//! strings and lists a finding's message quotes.

/// A verb split as `Naming.split_verb` splits it: `[domain, aggregate, command]`.
pub type Verb = (String, String, String);

/// `Naming.split_verb`: `Domain::Aggregate.Command`, a `::` left after the aggregate folding into
/// the dotted command (`Domain::Aggregate::Port.Operation` -> `Port.Operation`).
pub fn split_verb(verb: &str) -> Option<Verb> {
    let (path, command) = verb.split_once('.')?;
    let mut parts = ruby_split(path, "::").into_iter();
    let domain = parts.next()?;
    let aggregate = parts.next()?;
    let rest: Vec<String> = parts.collect();
    let command = if rest.is_empty() {
        command.to_string()
    } else {
        format!("{}.{command}", rest.join("."))
    };
    Some((domain, aggregate, command))
}

/// Ruby's `String#split(sep)`: trailing empty parts are dropped, and an empty string splits into
/// nothing.
pub fn ruby_split(text: &str, separator: &str) -> Vec<String> {
    let mut parts: Vec<String> = text.split(separator).map(str::to_string).collect();
    while parts.last().is_some_and(String::is_empty) {
        parts.pop();
    }
    parts
}

/// `Naming.qualifier`: the text before the first dot, or `None` without one.
pub fn qualifier(dotted: &str) -> Option<String> {
    dotted.split_once('.').map(|(head, _)| head.to_string())
}

/// `Naming.unqualified`: the text after the first dot, or the whole text without one.
pub fn unqualified(dotted: &str) -> String {
    dotted
        .split_once('.')
        .map_or_else(|| dotted.to_string(), |(_, tail)| tail.to_string())
}

/// `Naming.demodulise`: the last `::` segment.
pub fn demodulise(name: &str) -> String {
    ruby_split(name, "::").pop().unwrap_or_default()
}

/// `Naming.last_segment`: the text after the last dot.
pub fn last_segment(dotted: &str) -> String {
    ruby_split(dotted, ".").pop().unwrap_or_default()
}

/// `event.to_s.split("::").last`: an event name without its domain qualifier.
pub fn bare(event: &str) -> String {
    ruby_split(event, "::").pop().unwrap_or_default()
}

/// `Naming.snake`.
pub fn snake(name: &str) -> String {
    crate::hecks_naming::snake(name)
}

/// `Naming.pascal`.
pub fn pascal(name: &str) -> String {
    crate::hecks_naming::pascal(name)
}

/// Ruby's `String#inspect` for the plain text a bluebook names.
pub fn inspect(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\u{1b}' => out.push_str("\\e"),
            '#' if matches!(chars.peek(), Some('{' | '$' | '@')) => out.push_str("\\#"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// Ruby's `Array#inspect` for a list of strings.
pub fn inspect_list(items: &[String]) -> String {
    let inner: Vec<String> = items.iter().map(|item| inspect(item)).collect();
    format!("[{}]", inner.join(", "))
}

/// Ruby's `Symbol#inspect` for a plain identifier.
pub fn inspect_symbol(name: &str) -> String {
    let plain = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if plain {
        format!(":{name}")
    } else {
        format!(":{}", inspect(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_verb_folds_a_port_into_the_command() {
        assert_eq!(
            split_verb("Hecks::Run::Runtime.Check"),
            Some(("Hecks".into(), "Run".into(), "Runtime.Check".into()))
        );
        assert_eq!(split_verb("Hecks::Run"), None);
        assert_eq!(split_verb("Run.Check"), None);
    }

    #[test]
    fn inspect_quotes_like_ruby() {
        assert_eq!(inspect("a\"b"), "\"a\\\"b\"");
        assert_eq!(inspect_list(&["a".into(), "b".into()]), "[\"a\", \"b\"]");
        assert_eq!(inspect_symbol("check"), ":check");
    }
}
