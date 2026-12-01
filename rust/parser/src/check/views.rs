//! The questions the checks ask of the IR, answered as the Ruby IR objects answer them: a
//! lifecycle's transitions as declared, a policy's event and trigger, an ask resolved to its port.

use super::model::Book;
use super::naming::{self, demodulise, qualifier, snake, unqualified};
use crate::ir;

/// A lifecycle transition as declared: one command, its target, and the states it fires from
/// (`None` for an unconstrained transition).
#[derive(Debug, Clone)]
pub struct Transition {
    pub command: String,
    pub to_state: String,
    pub from: Option<Vec<String>>,
}

impl Transition {
    pub const fn constrained(&self) -> bool {
        self.from.is_some()
    }

    pub fn leaves(&self, state: &str) -> bool {
        self.from
            .as_ref()
            .is_some_and(|from| from.iter().any(|held| held == state))
    }
}

/// The lifecycle's transitions, the rows one declaration expanded per `from:` state folded back.
pub fn transitions(lifecycle: &ir::Lifecycle) -> Vec<Transition> {
    let mut folded: Vec<Transition> = Vec::new();
    for row in &lifecycle.transitions {
        if let (Some(last), Some(from)) = (folded.last_mut(), row.from_state.as_ref()) {
            let same_transition = last.command == row.command && last.to_state == row.to_state;
            if same_transition {
                if let Some(held) = last.from.as_mut() {
                    if !held.contains(from) {
                        held.push(from.clone());
                        continue;
                    }
                }
            }
        }
        folded.push(Transition {
            command: row.command.clone(),
            to_state: row.to_state.clone(),
            from: row.from_state.clone().map(|state| vec![state]),
        });
    }
    folded
}

/// `Lifecycle#marked`: the states a mark names, empty without one.
pub fn marked(lifecycle: &ir::Lifecycle, name: &str) -> Vec<String> {
    lifecycle
        .marks
        .iter()
        .find(|(mark, _)| mark == name)
        .map(|(_, states)| states.clone())
        .unwrap_or_default()
}

pub fn has_mark(lifecycle: &ir::Lifecycle, name: &str) -> bool {
    lifecycle.marks.iter().any(|(mark, _)| mark == name)
}

/// Every state the lifecycle names: the default, each target, each `from:`, once each.
pub fn full_states(lifecycle: &ir::Lifecycle) -> Vec<String> {
    let all = transitions(lifecycle);
    let mut states = vec![lifecycle.default.clone()];
    states.extend(all.iter().map(|t| t.to_state.clone()));
    states.extend(all.iter().flat_map(|t| t.from.clone().unwrap_or_default()));
    unique(states)
}

/// The least fixpoint from the default state, in the order states are first reached.
pub fn reachable_states(lifecycle: &ir::Lifecycle) -> Vec<String> {
    let all = transitions(lifecycle);
    let mut reached = vec![lifecycle.default.clone()];
    loop {
        let mut grew = false;
        for transition in &all {
            let fires = !transition.constrained()
                || transition
                    .from
                    .as_ref()
                    .is_some_and(|from| from.iter().any(|state| reached.contains(state)));
            if fires && !reached.contains(&transition.to_state) {
                reached.push(transition.to_state.clone());
                grew = true;
            }
        }
        if !grew {
            return reached;
        }
    }
}

pub fn unique(items: Vec<String>) -> Vec<String> {
    let mut seen = Vec::new();
    for item in items {
        if !seen.contains(&item) {
            seen.push(item);
        }
    }
    seen
}

/// `a - b` as Ruby's `Array#-`, keeping `a`'s order.
pub fn minus(items: &[String], removed: &[String]) -> Vec<String> {
    items
        .iter()
        .filter(|item| !removed.contains(item))
        .cloned()
        .collect()
}

pub fn event_name(policy: &ir::Policy) -> String {
    unqualified(policy.on_event.as_deref().unwrap_or(""))
}

pub fn event_qualifier(policy: &ir::Policy) -> Option<String> {
    qualifier(policy.on_event.as_deref().unwrap_or(""))
}

pub fn asks(policy: &ir::Policy) -> bool {
    policy.ask.as_deref().is_some_and(|ask| !ask.is_empty())
}

pub fn guarded(policy: &ir::Policy) -> bool {
    policy
        .where_clause
        .as_deref()
        .is_some_and(|text| !text.is_empty())
}

pub fn fans_out(policy: &ir::Policy) -> bool {
    policy
        .for_each_query
        .as_deref()
        .is_some_and(|text| !text.is_empty())
}

pub const fn creates(command: &ir::Command) -> bool {
    command.references.is_none()
}

pub fn identity_heads(identified_by: &[String]) -> Vec<String> {
    unique(
        identified_by
            .iter()
            .map(|path| path.split('.').next().unwrap_or("").to_string())
            .collect(),
    )
}

pub fn is_reference(attribute: &ir::Attribute) -> bool {
    attribute.reference_target().is_some()
}

/// `Acknowledgements.held?`.
pub fn acknowledged(aggregate: &ir::Aggregate, kind: &str, subject: Option<&str>) -> bool {
    aggregate.acknowledgements.iter().any(|held| {
        held.finding == kind
            && subject.is_none_or(|wanted| held.subject.as_deref().unwrap_or("") == wanted)
    })
}

/// One `ask`'s resolution (`AskResolution.call`): the verb, or why there is none.
pub enum Resolution {
    Resolved(String),
    Unresolved(String),
}

/// The aggregate whose event the policy reacts to.
pub fn event_aggregate<'a>(book: &'a Book, policy: &ir::Policy) -> Option<&'a ir::Aggregate> {
    if let Some(held) = event_qualifier(policy) {
        return book.aggregate(&demodulise(&held));
    }
    let event = event_name(policy);
    book.ir
        .aggregates
        .iter()
        .find(|aggregate| aggregate.commands.iter().any(|c| c.emits.contains(&event)))
}

pub fn resolve_ask(book: &Book, policy: &ir::Policy) -> Resolution {
    let ask = policy.ask.clone().unwrap_or_default();
    let on_event = naming::inspect(policy.on_event.as_deref().unwrap_or(""));
    let symbol = naming::inspect_symbol(&ask);
    let Some(aggregate) = event_aggregate(book, policy) else {
        return Resolution::Unresolved(format!(
            "{}'s ask {symbol} reacts to {on_event}, whose aggregate this bluebook does not declare",
            policy.name
        ));
    };
    let found: Vec<(&ir::DomainPort, &ir::PortOperation)> = aggregate
        .ports
        .iter()
        .flat_map(|port| {
            port.operations
                .iter()
                .filter(|op| op.outbound && snake(&op.name) == ask)
                .map(move |op| (port, op))
        })
        .collect();
    let chosen: Vec<(&ir::DomainPort, &ir::PortOperation)> = found
        .iter()
        .filter(|(port, op)| {
            book.picks.iter().any(|(owner, name, picked)| {
                demodulise(owner) == aggregate.name && *name == op.name && *picked == port.name
            })
        })
        .copied()
        .collect();
    let picked = if found.len() > 1 && !chosen.is_empty() {
        chosen
    } else {
        found
    };
    match picked.as_slice() {
        [] => Resolution::Unresolved(format!(
            "{}'s ask {symbol} matches no `asks` declared on {} — declare `asks \"{}\"` on one of its ports in the hecksagon",
            policy.name,
            aggregate.name,
            naming::pascal(&ask)
        )),
        [(port, op)] => Resolution::Resolved(format!("{}::{}.{}", aggregate.name, port.name, op.name)),
        many => {
            let ports: Vec<String> = many.iter().map(|(port, _)| naming::inspect(&port.name)).collect();
            Resolution::Unresolved(format!(
                "{}'s ask {symbol} is asked on {} of {} — pick one in the hecksagon with `{}.ask_via \"{}\", port: \"...\"`",
                policy.name,
                ports.join(" and "),
                aggregate.name,
                aggregate.name,
                naming::pascal(&ask)
            ))
        }
    }
}

/// The command a policy dispatches, as the Ruby policy holds it once its ask is bound: the
/// trigger it names, or the port operation its ask resolves to.
pub fn trigger(book: &Book, policy: &ir::Policy) -> Option<String> {
    if asks(policy) {
        match resolve_ask(book, policy) {
            Resolution::Resolved(verb) => Some(verb),
            Resolution::Unresolved(_) => None,
        }
    } else {
        policy.trigger_command.clone()
    }
}

/// Every event the domain's commands and port operations emit, answer or refuse, once each.
pub fn emitted_events(book: &Book) -> Vec<String> {
    let mut events = Vec::new();
    for aggregate in &book.ir.aggregates {
        for command in &aggregate.commands {
            events.extend(command.emits.iter().cloned());
        }
        for entity in &aggregate.entities {
            for command in &entity.commands {
                events.extend(command.emits.iter().cloned());
            }
        }
        events.extend(port_events(&aggregate.ports));
    }
    events.extend(port_events(&book.root_ports));
    unique(events)
}

pub fn port_events(ports: &[ir::DomainPort]) -> Vec<String> {
    ports
        .iter()
        .flat_map(|port| port.operations.iter())
        .flat_map(|op| {
            op.emits
                .iter()
                .cloned()
                .chain(op.answers.clone())
                .chain(op.refuses.clone())
        })
        .collect()
}

/// Every command's own verb: `Domain::Aggregate.Command`, `Domain::Aggregate.Entity.Command`.
pub fn verbs_of(book: &Book) -> Vec<String> {
    let mut verbs = Vec::new();
    for aggregate in &book.ir.aggregates {
        let prefix = format!("{}::{}", book.name(), aggregate.name);
        verbs.extend(
            aggregate
                .commands
                .iter()
                .map(|c| format!("{prefix}.{}", c.name)),
        );
        for entity in &aggregate.entities {
            verbs.extend(
                entity
                    .commands
                    .iter()
                    .map(|c| format!("{prefix}.{}.{}", entity.name, c.name)),
            );
        }
    }
    verbs
}

/// Every aggregate-owned port operation's verb.
pub fn port_verbs_of(book: &Book) -> Vec<String> {
    book.ir
        .aggregates
        .iter()
        .flat_map(|aggregate| {
            aggregate.ports.iter().flat_map(move |port| {
                port.operations
                    .iter()
                    .map(move |op| format!("{}::{}.{}.{}", "", aggregate.name, port.name, op.name))
            })
        })
        .map(|verb| format!("{}{verb}", book.name()))
        .collect()
}

pub fn triggerable_verbs(book: &Book) -> Vec<naming::Verb> {
    verbs_of(book)
        .into_iter()
        .chain(port_verbs_of(book))
        .filter_map(|verb| naming::split_verb(&verb))
        .collect()
}

/// `Naming.split_verb("#{bluebook.name}::#{verb}")`.
pub fn qualified(book: &Book, verb: Option<&str>) -> Option<naming::Verb> {
    naming::split_verb(&format!("{}::{}", book.name(), verb.unwrap_or("")))
}
