//! How aggregates relate (`ReferenceChecks`, `OrphanChecks`, `OneOfChecks`): a key copied by
//! value, a reference that outlives the record it names, and a branch on a tagged reference that
//! leaves a variant unhandled.

use super::finding::Finding;
use super::model::Book;
use super::naming::inspect as inspect_state;
use super::views::{self, minus, reachable_states, transitions};
use crate::emit::JsonValue;
use crate::ir;

const PRIMITIVE_TYPES: [&str; 11] = [
    "String", "Integer", "Float", "Boolean", "Date", "DateTime", "Time", "Symbol", "JSON", "Hash",
    "Array",
];

pub fn findings(book: &Book) -> Vec<Finding> {
    let mut found = key_by_value(book);
    found.extend(orphans(book));
    found.extend(one_of_branches(book));
    found
}

fn valued(attribute: &ir::Attribute) -> bool {
    !views::is_reference(attribute)
        && !attribute.list
        && !PRIMITIVE_TYPES.contains(&attribute.type_name.as_str())
}

fn key_by_value(book: &Book) -> Vec<Finding> {
    let mut owners: Vec<(String, Vec<String>)> = Vec::new();
    for aggregate in &book.ir.aggregates {
        let heads = views::identity_heads(&aggregate.identified_by);
        if heads.len() != 1 {
            continue;
        }
        let Some(attribute) = aggregate.attributes.iter().find(|a| a.name == heads[0]) else {
            continue;
        };
        if !valued(attribute) {
            continue;
        }
        match owners
            .iter_mut()
            .find(|(type_name, _)| *type_name == attribute.type_name)
        {
            Some((_, names)) => names.push(aggregate.name.clone()),
            None => owners.push((attribute.type_name.clone(), vec![aggregate.name.clone()])),
        }
    }
    let mut found = Vec::new();
    for aggregate in &book.ir.aggregates {
        let heads = views::identity_heads(&aggregate.identified_by);
        for attribute in &aggregate.attributes {
            if !valued(attribute) || heads == [attribute.name.clone()] {
                continue;
            }
            let target = owners
                .iter()
                .find(|(type_name, _)| *type_name == attribute.type_name)
                .and_then(|(_, names)| names.iter().find(|name| **name != aggregate.name));
            let Some(target) = target else { continue };
            if views::acknowledged(aggregate, "key_by_value", Some(&attribute.name)) {
                continue;
            }
            found.push(Finding::warning(
                "key_by_value",
                format!("{}.{}", aggregate.name, attribute.name),
                format!(
                    "{} matches {target}'s identity by value, so nothing enforces the link; use reference_to {target}",
                    attribute.type_name
                ),
            ));
        }
    }
    found
}

/// One way an aggregate's life ends.
struct Ending {
    state: String,
    command: String,
    events: Vec<String>,
}

fn life_endings(aggregate: &ir::Aggregate) -> Vec<Ending> {
    let Some(lifecycle) = &aggregate.lifecycle else {
        return Vec::new();
    };
    let all = transitions(lifecycle);
    if !all.iter().all(views::Transition::constrained) {
        return Vec::new();
    }
    let left: Vec<String> = all
        .iter()
        .flat_map(|t| t.from.clone().unwrap_or_default())
        .collect();
    let ending = minus(
        &minus(
            &reachable_states(lifecycle),
            std::slice::from_ref(&lifecycle.default),
        ),
        &left,
    );
    all.iter()
        .filter(|t| ending.contains(&t.to_state))
        .map(|t| Ending {
            state: t.to_state.clone(),
            command: t.command.clone(),
            events: aggregate
                .commands
                .iter()
                .find(|c| c.name == t.command)
                .map(|c| c.emits.clone())
                .unwrap_or_default(),
        })
        .collect()
}

/// Splits on the first `::` or `.`.
fn split_owner(text: &str) -> (String, Option<String>) {
    let at = [
        text.find("::").map(|i| (i, 2)),
        text.find('.').map(|i| (i, 1)),
    ]
    .into_iter()
    .flatten()
    .min_by_key(|(i, _)| *i);
    match at {
        Some((i, width)) => (text[..i].to_string(), Some(text[i + width..].to_string())),
        None => (text.to_string(), None),
    }
}

fn orphans(book: &Book) -> Vec<Finding> {
    let endings: Vec<(String, Vec<Ending>)> = book
        .ir
        .aggregates
        .iter()
        .map(|aggregate| (aggregate.name.clone(), life_endings(aggregate)))
        .collect();
    let mut found = Vec::new();
    for (holder, (_, own)) in book.ir.aggregates.iter().zip(&endings) {
        if own.is_empty() {
            continue;
        }
        let references: Vec<&ir::Attribute> = holder
            .attributes
            .iter()
            .chain(holder.entities.iter().flat_map(|e| e.attributes.iter()))
            .filter(|a| views::is_reference(a))
            .collect();
        for (target, target_endings) in &endings {
            let attributes: Vec<String> = references
                .iter()
                .filter(|a| a.reference_target() == Some(target.as_str()))
                .map(|a| a.name.clone())
                .collect();
            if attributes.is_empty()
                || views::acknowledged(holder, "orphaned_reference", Some(target))
            {
                continue;
            }
            for ending in target_endings {
                let handled = book.ir.policies.iter().any(|policy| {
                    let (owner, event) = split_owner(policy.on_event.as_deref().unwrap_or(""));
                    let heard = match event {
                        Some(event) => (owner == *target).then_some(event),
                        None => Some(owner),
                    };
                    if !heard.is_some_and(|event| ending.events.contains(&event)) {
                        return false;
                    }
                    [policy.for_each_query.clone(), views::trigger(book, policy)]
                        .into_iter()
                        .flatten()
                        .any(|named| split_owner(&named).0 == holder.name)
                });
                if handled {
                    continue;
                }
                let remedy = if ending.events.is_empty() {
                    format!(
                        "{} emits no event, so no policy can act on {}'s rows",
                        ending.command, holder.name
                    )
                } else {
                    format!(
                        "no policy on {} acts on {}'s rows; add one that fans out over them (for_each \"{}.<query>\") and ends each",
                        ending.events.join(" or "),
                        holder.name,
                        holder.name
                    )
                };
                found.push(Finding::warning(
                    "orphaned_reference",
                    format!("{} -> {target}", holder.name),
                    format!(
                        "{} holds reference_to {target} ({}) and {target} ends at {} by {}, but {remedy}",
                        holder.name,
                        attributes.join(", "),
                        inspect_state(&ending.state),
                        ending.command
                    ),
                ));
            }
        }
    }
    found
}

fn one_of_branches(book: &Book) -> Vec<Finding> {
    let mut found = Vec::new();
    for aggregate in &book.ir.aggregates {
        for attribute in aggregate
            .attributes
            .iter()
            .filter(|a| a.relationship.as_deref() == Some("one_of"))
        {
            let tested = branched_types(book, aggregate, &attribute.name);
            if tested.is_empty() {
                continue;
            }
            let variants = variants(aggregate, attribute);
            let missing = minus(&variants, &tested);
            let stray = minus(&tested, &variants);
            if missing.is_empty() && stray.is_empty() {
                continue;
            }
            let mut parts = Vec::new();
            if !missing.is_empty() {
                parts.push(format!("no branch handles {}", missing.join(", ")));
            }
            if !stray.is_empty() {
                parts.push(format!(
                    "a branch names {}, which the union does not hold",
                    stray.join(", ")
                ));
            }
            found.push(Finding::error(
                "one_of_branch_unhandled",
                format!("{}.{}", aggregate.name, attribute.name),
                format!(
                    "branches on {}.type, but {} — handle every variant of the union",
                    attribute.name,
                    parts.join("; ")
                ),
            ));
        }
    }
    found
}

fn variants(aggregate: &ir::Aggregate, attribute: &ir::Attribute) -> Vec<String> {
    let value_object = |name: &str| aggregate.value_objects.iter().find(|v| v.name == name);
    let admits = value_object(&attribute.type_name)
        .and_then(|tagged| tagged.attributes.iter().find(|a| a.name == "type"))
        .and_then(|a| a.admits.clone());
    let Some(set) = admits.and_then(|admits| value_object(&super::naming::demodulise(&admits)))
    else {
        return Vec::new();
    };
    set.members
        .iter()
        .map(|member| {
            member
                .iter()
                .find(|(field, _)| field == "value")
                .map(|(_, value)| crate::ruby_value::to_s(value))
                .unwrap_or_default()
        })
        .collect()
}

fn branched_types(book: &Book, aggregate: &ir::Aggregate, name: &str) -> Vec<String> {
    let mut types = Vec::new();
    for command in &aggregate.commands {
        for rule in command.givens.iter().chain(&command.ensures) {
            if rule.canonical.is_empty() {
                continue;
            }
            compared_types(
                &crate::expr::ast_json::emit_predicate(&rule.canonical),
                name,
                &mut types,
            );
        }
    }
    for model in book.ir.read_models.iter().filter(|m| {
        m.aggregate_heads
            .iter()
            .any(|h| h.aggregate == aggregate.name)
    }) {
        for clause in &model.wheres {
            if clause.field == format!("{name}.type") {
                types.push(clause.value.trim_matches('"').to_string());
            }
        }
    }
    views::unique(types)
}

fn field<'a>(node: &'a JsonValue, key: &str) -> Option<&'a JsonValue> {
    match node {
        JsonValue::Object(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
        _ => None,
    }
}

fn text(node: Option<&JsonValue>) -> Option<&str> {
    match node {
        Some(JsonValue::String(s)) => Some(s),
        _ => None,
    }
}

fn compared_types(node: &JsonValue, name: &str, out: &mut Vec<String>) {
    match node {
        JsonValue::Array(items) => items
            .iter()
            .for_each(|item| compared_types(item, name, out)),
        JsonValue::Object(pairs) => {
            if text(field(node, "op")) == Some("compare") {
                let sides = [field(node, "left"), field(node, "right")];
                let lookup = sides.iter().flatten().any(|side| {
                    text(field(side, "op")) == Some("lookup")
                        && matches!(field(side, "path"), Some(JsonValue::Array(path))
                            if path.len() == 2 && text(path.first()) == Some(name) && text(path.get(1)) == Some("type"))
                });
                let literal = sides
                    .iter()
                    .flatten()
                    .find(|side| text(field(side, "op")) == Some("str"));
                if let (true, Some(literal)) = (lookup, literal) {
                    out.push(text(field(literal, "value")).unwrap_or("").to_string());
                }
            }
            for (_, child) in pairs {
                compared_types(child, name, out);
            }
        }
        _ => {}
    }
}
