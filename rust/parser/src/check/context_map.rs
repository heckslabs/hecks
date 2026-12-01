//! Reads a `.contextmap` file: its `Hecks.context_map` blocks, each relationship and each pair of
//! contexts declared separate ways. The words are few and fixed (`context`, `relate`,
//! `separate_ways`), so they are read line by line.

use super::model::{sorted_pair, ContextMap, Relationship};

/// The relationship kinds a map may declare (`ContextMap::KINDS`).
const KINDS: [&str; 6] = [
    "customer_supplier",
    "conformist",
    "anti_corruption_layer",
    "shared_kernel",
    "open_host",
    "partnership",
];

pub fn parse(path: &str, text: &str) -> Result<Vec<ContextMap>, String> {
    let mut maps = Vec::new();
    let mut current: Option<ContextMap> = None;
    for (index, raw) in text.lines().enumerate() {
        let line = strip_comment(raw).trim().to_string();
        if line.is_empty() {
            continue;
        }
        let refuse = |why: &str| format!("{path}:{}: {why}", index + 1);
        if line.starts_with("Hecks.context_map") {
            current = Some(ContextMap::default());
        } else if line == "end" {
            maps.extend(current.take());
        } else if let Some(map) = current.as_mut() {
            if line.starts_with("context ") {
            } else if let Some(rest) = line.strip_prefix("separate_ways") {
                let names = strings(rest);
                if names.len() != 2 {
                    return Err(refuse("separate_ways takes two contexts"));
                }
                map.separate_ways.push(sorted_pair(&names[0], &names[1]));
            } else if let Some(rest) = line.strip_prefix("relate") {
                map.relationships
                    .push(relationship(rest).map_err(|why| refuse(&why))?);
            } else {
                return Err(refuse(&format!("unknown context map word in {line:?}")));
            }
        }
    }
    Ok(maps)
}

/// `relate "Up" => "Down", as: :kind, published: [...], accepted_findings: { kind: "why" }`.
fn relationship(rest: &str) -> Result<Relationship, String> {
    let (pair, options) = rest
        .split_once("=>")
        .ok_or("relate takes one \"Upstream\" => \"Downstream\" pair")?;
    let upstream = strings(pair)
        .into_iter()
        .next()
        .ok_or("relate names no upstream")?;
    let downstream = strings(options)
        .into_iter()
        .next()
        .ok_or("relate names no downstream")?;
    let kind = symbol_after(options, "as:").ok_or("relate needs as:")?;
    if !KINDS.contains(&kind.as_str()) {
        return Err(format!("unknown relationship kind :{kind}"));
    }
    let published = list_after(options, "published:");
    let acknowledged = options
        .split_once("accepted_findings:")
        .map(|(_, tail)| {
            let body = tail.split_once('}').map_or(tail, |(inside, _)| inside);
            body.split(',')
                .filter_map(|entry| {
                    entry
                        .split_once(':')
                        .map(|(key, _)| key.trim().trim_start_matches('{').trim().to_string())
                })
                .filter(|key| !key.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(Relationship {
        upstream,
        downstream,
        kind,
        published,
        acknowledged,
        implied: false,
    })
}

fn symbol_after(text: &str, key: &str) -> Option<String> {
    let (_, tail) = text.split_once(key)?;
    let tail = tail.trim_start().strip_prefix(':')?;
    Some(
        tail.chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect(),
    )
}

/// A `%w[a b]` or `["a", "b"]` list after `key`.
fn list_after(text: &str, key: &str) -> Vec<String> {
    let Some((_, tail)) = text.split_once(key) else {
        return Vec::new();
    };
    let tail = tail.trim_start();
    if let Some(words) = tail.strip_prefix("%w[") {
        let body = words.split_once(']').map_or(words, |(inside, _)| inside);
        return body.split_whitespace().map(str::to_string).collect();
    }
    let body = tail.split_once(']').map_or(tail, |(inside, _)| inside);
    strings(body)
}

/// Every double-quoted string in the text, in order.
fn strings(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('"') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('"') else { break };
        found.push(after[..end].to_string());
        rest = &after[end + 1..];
    }
    found
}

fn strip_comment(line: &str) -> &str {
    let mut quoted = false;
    for (index, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '#' if !quoted => return &line[..index],
            _ => {}
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_relationships_and_separate_ways() {
        let text = "Hecks.context_map \"B\" do\n  context \"A\"\n  relate \"A\" => \"B\", as: :customer_supplier, published: %w[X Y], accepted_findings: { unused_relationship: \"why\" }\n  separate_ways \"B\", \"A\"\nend\n";
        let maps = parse("m", text).unwrap_or_default();
        let relationship = &maps[0].relationships[0];
        assert_eq!(relationship.upstream, "A");
        assert_eq!(
            relationship.published,
            vec!["X".to_string(), "Y".to_string()]
        );
        assert!(relationship.acknowledges("unused_relationship"));
        assert!(maps[0].separate("A", "B"));
    }
}
