//! The checks over one bluebook (`Bluebook::ModelCheck.call`): lifecycles, references, aggregate
//! size, sagas, policies, asks, persistence, liveness and the names a Rust target refuses.

use std::collections::BTreeMap;

use super::finding::Finding;
use super::model::{Book, Wiring};
use super::naming::{self, bare, inspect, inspect_list, split_verb};
use super::views::{self, full_states, marked, minus, reachable_states, transitions, Transition};
use crate::ir;

/// What one corpus scan knows besides the bluebook (`ModelCheck::CONTEXT_DEFAULTS`).
pub struct Scope<'a> {
    pub wiring: Option<&'a Wiring>,
    pub known_domains: &'a [String],
    pub global_emitted: &'a [String],
    pub owners: &'a BTreeMap<String, Vec<String>>,
    pub rust_target: bool,
    pub strict: bool,
    pub authorization_providers: &'a [String],
    pub vocabulary: &'a super::Vocabulary,
}

pub fn findings(book: &Book, scope: &Scope<'_>) -> Vec<Finding> {
    let mut found = Vec::new();
    for aggregate in &book.ir.aggregates {
        if let Some(lifecycle) = &aggregate.lifecycle {
            let names: Vec<String> = aggregate.commands.iter().map(|c| c.name.clone()).collect();
            found.extend(lifecycle_findings(lifecycle, &names, &aggregate.name));
        }
        for entity in &aggregate.entities {
            if let Some(lifecycle) = &entity.lifecycle {
                let names: Vec<String> = entity.commands.iter().map(|c| c.name.clone()).collect();
                let subject = format!("{}::{}", aggregate.name, entity.name);
                found.extend(lifecycle_findings(lifecycle, &names, &subject));
            }
        }
    }
    found.extend(super::references::findings(book));
    found.extend(aggregate_findings(book, scope.vocabulary));
    found.extend(saga_findings(book, scope.global_emitted));
    for policy in &book.ir.policies {
        found.extend(policy_findings(book, policy, scope));
    }
    found.extend(acts_as_findings(book, scope));
    found.extend(persistence_findings(book, scope.wiring));
    found.extend(translates_source_findings(book, scope));
    found.extend(unused_ask_findings(book));
    found.extend(super::reactions::depth_findings(book));
    found.extend(super::liveness::findings(book, false));
    found.extend(rust_reserved_findings(book, scope));
    found.extend(external_query_findings(book, scope.rust_target));
    found
}

// ---- lifecycles ---------------------------------------------------------------------------

fn lifecycle_findings(
    lifecycle: &ir::Lifecycle,
    commands: &[String],
    subject: &str,
) -> Vec<Finding> {
    let all = transitions(lifecycle);
    let reached = reachable_states(lifecycle);
    let full = full_states(lifecycle);
    let mut found = Vec::new();
    for transition in &all {
        if !commands.contains(&transition.command) {
            found.push(Finding::error(
                "unknown_command",
                subject,
                format!(
                    "a transition names {}, which this construct declares no command for",
                    inspect(&transition.command)
                ),
            ));
        }
    }
    for state in minus(&full, &reached) {
        found.push(Finding::error(
            "unreachable_state",
            subject,
            format!(
                "{} is declared (in a transition's from: or target) but no path from {} ever reaches it",
                inspect(&state),
                inspect(&lifecycle.default)
            ),
        ));
    }
    for transition in &all {
        let Some(from) = &transition.from else {
            continue;
        };
        if from.iter().any(|state| reached.contains(state)) {
            continue;
        }
        found.push(Finding::error(
            "dead_transition",
            subject,
            format!(
                "{} from {} can never fire — none of those states is ever reached",
                transition.command,
                inspect_list(from)
            ),
        ));
    }
    found.extend(stuck_state_findings(lifecycle, &all, &reached, subject));
    let terminal = marked(lifecycle, "terminal");
    for state in &terminal {
        if all.iter().any(|t| t.leaves(state)) {
            found.push(Finding::error(
                "terminal_has_exit",
                subject,
                format!(
                    "{} is marked :terminal but a transition leaves it",
                    inspect(state)
                ),
            ));
        }
    }
    found.extend(reusable_findings(lifecycle, &all, &full, subject));
    found
}

fn stuck_state_findings(
    lifecycle: &ir::Lifecycle,
    all: &[Transition],
    reached: &[String],
    subject: &str,
) -> Vec<Finding> {
    if all.iter().any(|t| !t.constrained()) {
        return Vec::new();
    }
    let exempt = if all.is_empty() || all.iter().any(|t| t.leaves(&lifecycle.default)) {
        Vec::new()
    } else {
        vec![lifecycle.default.clone()]
    };
    let candidates = minus(&minus(reached, &exempt), &marked(lifecycle, "terminal"));
    candidates
        .into_iter()
        .filter(|state| !all.iter().any(|t| t.leaves(state)))
        .map(|state| {
            Finding::warning(
                "stuck_state",
                subject,
                format!(
                    "{} is reached but no transition ever leaves it — add a transition out, or `mark :terminal, {}` if it is meant to end",
                    inspect(&state),
                    inspect(&state)
                ),
            )
        })
        .collect()
}

fn reusable_findings(
    lifecycle: &ir::Lifecycle,
    all: &[Transition],
    full: &[String],
    subject: &str,
) -> Vec<Finding> {
    let reusable = marked(lifecycle, "reusable");
    let mut found = Vec::new();
    for state in minus(&reusable, full) {
        found.push(Finding::error(
            "reusable_unknown_state",
            subject,
            format!(
                "{} is marked :reusable but is not a state of the lifecycle",
                inspect(&state)
            ),
        ));
    }
    for state in reusable.iter().filter(|state| full.contains(state)) {
        let live = *state == lifecycle.default
            || all
                .iter()
                .any(|t| t.leaves(state) && !reusable.contains(&t.to_state));
        if live {
            found.push(Finding::error(
                "reusable_live_state",
                subject,
                format!(
                    "{} is marked :reusable but a record is still live in it — mark only states where the occupant has ended",
                    inspect(state)
                ),
            ));
        }
    }
    found
}

// ---- aggregate size, command surface, blank results, creates_or_acts -----------------------

const LARGE_AGGREGATE_LIMIT: usize = 40;

fn aggregate_findings(book: &Book, vocabulary: &super::Vocabulary) -> Vec<Finding> {
    let mut found = Vec::new();
    for aggregate in &book.ir.aggregates {
        let states = aggregate
            .lifecycle
            .as_ref()
            .map_or(0, |l| full_states(l).len());
        let weight = aggregate.commands.len() + aggregate.entities.len() + states;
        if weight > LARGE_AGGREGATE_LIMIT
            && !views::acknowledged(aggregate, "large_aggregate", None)
        {
            found.push(Finding::warning(
                "large_aggregate",
                &aggregate.name,
                format!(
                    "declares {weight} commands, entities and states together, past the limit of {LARGE_AGGREGATE_LIMIT} — it may hold more than one consistency boundary{}",
                    loosest_commands_hint(aggregate)
                ),
            ));
        }
    }
    for aggregate in &book.ir.aggregates {
        if aggregate.commands.is_empty()
            && !views::acknowledged(aggregate, "no_command_surface", None)
        {
            found.push(Finding::error(
                "no_command_surface",
                &aggregate.name,
                "declares no commands, so nothing changes it and no command surface can be drawn — give it a command",
            ));
        }
    }
    found.extend(blank_result_findings(book, vocabulary));
    for aggregate in &book.ir.aggregates {
        for command in &aggregate.commands {
            if command.on_occupied != ir::OnOccupied::Act {
                continue;
            }
            let reason = if !views::creates(command) {
                Some("it declares reference_to, so it never creates".to_string())
            } else if aggregate
                .lifecycle
                .as_ref()
                .is_some_and(|l| views::has_mark(l, "reusable"))
            {
                Some(format!(
                    "{} marks ended states :reusable, which frees an occupied id",
                    aggregate.name
                ))
            } else {
                None
            };
            if let Some(reason) = reason {
                found.push(Finding::error(
                    "misplaced_creates_or_acts",
                    format!("{}.{}", aggregate.name, command.name),
                    format!("creates_or_acts, but {reason}"),
                ));
            }
        }
    }
    found
}

fn fields_set_by(command: &ir::Command) -> Vec<String> {
    views::unique(
        command
            .mutations
            .iter()
            .filter_map(|mutation| match mutation {
                ir::Mutation::Delegate { .. } => None,
                ir::Mutation::Append { target, .. }
                | ir::Mutation::Correction { target, .. }
                | ir::Mutation::Other { target, .. } => Some(target.clone()),
            })
            .collect(),
    )
}

fn loosest_commands_hint(aggregate: &ir::Aggregate) -> String {
    let mut setting: Vec<(&ir::Command, usize)> = aggregate
        .commands
        .iter()
        .map(|command| (command, fields_set_by(command).len()))
        .filter(|(_, count)| *count > 0)
        .collect();
    setting.sort_by_key(|(_, count)| *count);
    let loosest: Vec<String> = setting
        .iter()
        .take(3)
        .map(|(c, _)| c.name.clone())
        .collect();
    if loosest.is_empty() {
        String::new()
    } else {
        format!(
            "; the commands setting the fewest fields are {}",
            loosest.join(", ")
        )
    }
}

fn blank_result_findings(book: &Book, vocabulary: &super::Vocabulary) -> Vec<Finding> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for aggregate in &book.ir.aggregates {
        if views::acknowledged(aggregate, "blank_result_type", None) {
            continue;
        }
        let blankable: Vec<&str> = aggregate
            .value_objects
            .iter()
            .filter(|value| {
                !value.closed_set
                    && value.invariants.is_empty()
                    && value
                        .attributes
                        .iter()
                        .find(|a| a.name == "value")
                        .is_some_and(|field| field.type_name == "String" && field.pattern.is_none())
            })
            .map(|value| value.name.as_str())
            .collect();
        for command in &aggregate.commands {
            for attribute in &command.attributes {
                if vocabulary.required_text.contains(&attribute.name)
                    && blankable.contains(&attribute.type_name.as_str())
                {
                    let pair = (aggregate.name.clone(), attribute.type_name.clone());
                    if !pairs.contains(&pair) {
                        pairs.push(pair);
                    }
                }
            }
        }
    }
    pairs
        .into_iter()
        .map(|(aggregate, type_name)| {
            Finding::warning(
                "blank_result_type",
                format!("{aggregate}.{type_name}"),
                format!(
                    "a command result is typed {type_name}, which accepts a blank — give it `matches: :present` so a result says something"
                ),
            )
        })
        .collect()
}

// ---- sagas -----------------------------------------------------------------------------------

const REFUSED: &str = "refused";

fn saga_findings(book: &Book, elsewhere: &[String]) -> Vec<Finding> {
    let mut emitted = views::emitted_events(book);
    for event in elsewhere {
        let name = bare(event);
        if !emitted.contains(&name) {
            emitted.push(name);
        }
    }
    let verbs: Vec<_> = views::verbs_of(book)
        .iter()
        .filter_map(|v| split_verb(v))
        .collect();
    let mut found = Vec::new();
    for saga in &book.ir.sagas {
        let hears = |event: &str| event == REFUSED || emitted.contains(&bare(event));
        let reached = saga_reached(saga, &hears);
        for event in [&saga.starts_on, &saga.ends_on].into_iter().flatten() {
            if !emitted.contains(&bare(event)) {
                found.push(Finding::error(
                    "deaf_trigger",
                    &saga.name,
                    format!(
                        "starts_on/ends_on names {}, which no command in this domain emits",
                        inspect(event)
                    ),
                ));
            }
        }
        for state in minus(&saga.states, &reached) {
            found.push(Finding::error(
                "unreachable_pm_state",
                &saga.name,
                format!(
                    "{} is declared but no handler chain from {} ever reaches it",
                    inspect(&state),
                    saga.states
                        .first()
                        .map_or_else(|| "nil".to_string(), |s| inspect(s))
                ),
            ));
        }
        let compensation = saga.handlers.iter().find(|h| h.event_type == REFUSED);
        for handler in &saga.handlers {
            if !hears(&handler.event_type) {
                found.push(Finding::error(
                    "deaf_handler",
                    &saga.name,
                    format!(
                        "a handler answers {}, which no command in this domain emits",
                        inspect(&handler.event_type)
                    ),
                ));
            }
            for dispatch in &handler.dispatches {
                let verb = split_verb(&format!("{}::{}", book.name(), dispatch.command_name));
                if !verb.as_ref().is_some_and(|v| verbs.contains(v)) {
                    found.push(Finding::error(
                        "unknown_dispatch",
                        &saga.name,
                        format!(
                            "dispatches {}, which this domain declares no command at — cross-domain dispatch is out of this checker's scope, same as CommandRules#resolve_references",
                            inspect(&dispatch.command_name)
                        ),
                    ));
                }
            }
            if compensation.is_none() {
                for dispatch in &handler.dispatches {
                    if let Some(compensated) = &dispatch.compensates {
                        found.push(Finding::error(
                            "unarmed_compensation",
                            &saga.name,
                            format!(
                                "{} compensates {}, but no handler anywhere in this saga answers a refusal — the compensation is declared and can never fire",
                                dispatch.command_name, compensated.command_name
                            ),
                        ));
                    }
                }
            }
        }
        if let Some(leg) = compensation {
            if !reached.contains(&leg.from_state) {
                found.push(Finding::error(
                    "dead_compensation",
                    &saga.name,
                    format!(
                        "the compensation leaves {}, which no handler chain ever reaches — a refusal here can never fire it",
                        inspect(&leg.from_state)
                    ),
                ));
            }
        }
    }
    found
}

fn saga_reached(saga: &ir::Saga, hears: &dyn Fn(&str) -> bool) -> Vec<String> {
    let Some(first) = saga.states.first() else {
        return Vec::new();
    };
    let mut reached = vec![first.clone()];
    loop {
        let mut grew = false;
        for handler in &saga.handlers {
            if hears(&handler.event_type)
                && reached.contains(&handler.from_state)
                && !reached.contains(&handler.to_state)
            {
                reached.push(handler.to_state.clone());
                grew = true;
            }
        }
        if !grew {
            return reached;
        }
    }
}

// ---- policies, asks, acts_as, persistence, translates ----------------------------------------

fn policy_findings(book: &Book, policy: &ir::Policy, scope: &Scope<'_>) -> Vec<Finding> {
    if let Some(target) = &policy.target_domain {
        return cross_domain_findings(policy, target, scope);
    }
    let mut found = Vec::new();
    let event = views::event_name(policy);
    if !views::emitted_events(book).contains(&event) && !scope.global_emitted.contains(&event) {
        found.push(Finding::error(
            "deaf_policy",
            &policy.name,
            format!(
                "on {}, which no command in this domain emits",
                optional_inspect(policy.on_event.as_deref())
            ),
        ));
    }
    if !views::asks(policy) {
        let qualified = views::qualified(book, policy.trigger_command.as_deref());
        if !qualified.is_some_and(|q| views::triggerable_verbs(book).contains(&q)) {
            found.push(Finding::error(
                "unknown_trigger",
                &policy.name,
                format!(
                    "trigger {} resolves to no command this domain declares",
                    optional_inspect(policy.trigger_command.as_deref())
                ),
            ));
        }
        let trigger = policy.trigger_command.as_deref();
        let names_port = views::qualified(book, trigger).is_some_and(|wanted| {
            views::port_verbs_of(book)
                .iter()
                .any(|held| split_verb(held).as_ref() == Some(&wanted))
        });
        if names_port {
            let trigger = trigger.unwrap_or("");
            found.push(Finding::warning(
                "port_trigger",
                &policy.name,
                format!(
                    "trigger {} names a port operation — write `ask :{}` and let the hecksagon map the port",
                    inspect(trigger),
                    naming::snake(&naming::last_segment(trigger))
                ),
            ));
        }
    } else if let views::Resolution::Unresolved(detail) = views::resolve_ask(book, policy) {
        found.push(Finding::error("unresolved_ask", &policy.name, detail));
    }
    found
}

fn optional_inspect(text: Option<&str>) -> String {
    text.map_or_else(|| "nil".to_string(), inspect)
}

fn cross_domain_findings(policy: &ir::Policy, target: &str, scope: &Scope<'_>) -> Vec<Finding> {
    let known = scope.known_domains.iter().any(|d| d == target);
    if policy.expect_undelivered {
        let mut routes = Vec::new();
        if known {
            routes.push(format!("{target} is a domain this corpus boots"));
        }
        if let Some(wiring) = scope.wiring {
            if wiring.attaches(target) {
                routes.push(format!("this hecksagon attaches {}", inspect(target)));
            }
            if wiring.subscribes_to(target) {
                routes.push(format!("this hecksagon subscribes to {target}"));
            }
        }
        if routes.is_empty() {
            return Vec::new();
        }
        return vec![Finding::error(
            "stale_undelivered_expectation",
            &policy.name,
            format!(
                "across {}, expect_undelivered: true — but {}, so the reaction can be delivered after all; drop expect_undelivered: or remove what reaches {target}",
                inspect(target),
                routes.join(" and ")
            ),
        )];
    }
    let Some(wiring) = scope.wiring else {
        return Vec::new();
    };
    if wiring.attaches(target) {
        return Vec::new();
    }
    let mut found = Vec::new();
    if !wiring.subscribes_to(target) {
        found.push(Finding::error(
            "unacknowledged_relationship",
            &policy.name,
            format!(
                "across {} declares a Customer/Supplier relationship, but nothing in this hecksagon records the expectation — add subscribe \"{target}.SomeEvent\" for what you expect back from it, or attaches {} to attach it in-process instead",
                inspect(target),
                inspect(target)
            ),
        ));
    }
    if !known {
        found.push(Finding::error(
            "unknown_target_domain",
            &policy.name,
            format!(
                "across {} names a domain nowhere in the corpus this check has booted — a typo, or a target intentionally never reached, which the policy itself declares with across {}, expect_undelivered: true",
                inspect(target),
                inspect(target)
            ),
        ));
    }
    found
}

fn acts_as_findings(book: &Book, scope: &Scope<'_>) -> Vec<Finding> {
    let Some(wiring) = scope.wiring else {
        return Vec::new();
    };
    let governed = book.provides("authorization")
        || scope
            .authorization_providers
            .iter()
            .any(|name| wiring.attaches(name));
    if governed {
        return Vec::new();
    }
    let providers: Vec<String> = scope
        .authorization_providers
        .iter()
        .map(|p| inspect(p))
        .collect();
    book.ir
        .policies
        .iter()
        .filter(|policy| policy.acts_as.as_deref().is_some_and(|role| !role.is_empty()))
        .map(|policy| {
            Finding::error(
                "ungoverned_acts_as",
                &policy.name,
                format!(
                    "acts_as {}, but {}'s hecksagon attaches no authorization provider ({}) to grant that role",
                    inspect(policy.acts_as.as_deref().unwrap_or("")),
                    wiring.domain,
                    providers.join(" or ")
                ),
            )
        })
        .collect()
}

fn persistence_findings(book: &Book, wiring: Option<&Wiring>) -> Vec<Finding> {
    let Some(wiring) = wiring else {
        return Vec::new();
    };
    let binds: Vec<_> = wiring
        .binds
        .iter()
        .filter(|b| b.verb == "persisted_by")
        .collect();
    if binds.iter().any(|b| b.aggregate.is_none()) {
        return Vec::new();
    }
    let Some(store) = binds
        .iter()
        .find(|b| !matches!(b.adapter.as_str(), "Memory" | "DecisionFiles"))
    else {
        return Vec::new();
    };
    let named: Vec<&str> = binds
        .iter()
        .filter_map(|b| b.aggregate.as_deref())
        .collect();
    book.ir
        .aggregates
        .iter()
        .filter(|aggregate| !named.contains(&aggregate.name.as_str()))
        .map(|aggregate| {
            let name = book.name();
            Finding::error(
                "memory_in_persisted_domain",
                &aggregate.name,
                format!(
                    "{name}'s hecksagon persists other aggregates but binds this one to nothing, so it stays in Memory; add `{name}::{}.persisted_by({})` to the hecksagon, or `{name}::{}.persisted_by(\"Memory\")` to keep it there",
                    aggregate.name,
                    inspect(&store.adapter),
                    aggregate.name
                ),
            )
        })
        .collect()
}

fn translates_source_findings(book: &Book, scope: &Scope<'_>) -> Vec<Finding> {
    let Some(wiring) = scope.wiring else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for policy in &book.ir.policies {
        if !wiring.translates.contains(&policy.name) {
            continue;
        }
        let on_event = policy.on_event.as_deref().unwrap_or("");
        let sources: Vec<String> = naming::qualifier(on_event)
            .and_then(|q| scope.owners.get(&q).cloned())
            .unwrap_or_default();
        if sources.is_empty() || sources.iter().any(|s| s == book.name()) {
            continue;
        }
        if sources
            .iter()
            .any(|source| wiring.attaches(source) || wiring.subscribes_to(source))
        {
            continue;
        }
        found.push(Finding::error(
            "unacknowledged_source",
            &policy.name,
            format!(
                "translates {}, which {} owns, but nothing in this hecksagon acknowledges it — add attaches {} or subscribe \"{}.SomeEvent\"",
                inspect(on_event),
                sources.join(" or "),
                inspect(&sources[0]),
                sources[0]
            ),
        ));
    }
    found
}

fn unused_ask_findings(book: &Book) -> Vec<Finding> {
    let mut reached: Vec<Option<naming::Verb>> = book
        .ir
        .policies
        .iter()
        .map(|policy| views::qualified(book, views::trigger(book, policy).as_deref()))
        .collect();
    for saga in &book.ir.sagas {
        for handler in &saga.handlers {
            for dispatch in &handler.dispatches {
                reached.push(views::qualified(book, Some(&dispatch.command_name)));
            }
        }
    }
    let mut found = Vec::new();
    for aggregate in &book.ir.aggregates {
        for port in &aggregate.ports {
            for operation in port.operations.iter().filter(|op| op.outbound) {
                let verb = format!("{}.{}.{}", aggregate.name, port.name, operation.name);
                if reached.contains(&views::qualified(book, Some(&verb))) {
                    continue;
                }
                found.push(Finding::warning(
                    "unused_ask",
                    verb,
                    "the hecksagon declares this ask but no policy asks it",
                ));
            }
        }
    }
    found
}

// ---- Rust targets ------------------------------------------------------------------------------

fn rust_reserved_findings(book: &Book, scope: &Scope<'_>) -> Vec<Finding> {
    let error = scope.rust_target || scope.strict;
    let make = |subject: &str, message: String| {
        if error {
            Finding::error("rust_reserved_name", subject, message)
        } else {
            Finding::warning("rust_reserved_name", subject, message)
        }
    };
    let keywords = &scope.vocabulary.rust_reserved;
    let mut found = Vec::new();
    for aggregate in &book.ir.aggregates {
        let module = aggregate.name.to_lowercase();
        if keywords.contains(&module) {
            found.push(make(
                &aggregate.name,
                format!(
                    "the aggregate's Rust module `{module}` is a Rust keyword (RustReservedWord) — `pub mod {module};` has no raw-identifier escape; rename the aggregate"
                ),
            ));
        }
    }
    let module = book.name().to_lowercase();
    let table = if keywords.contains(&module) {
        Some("a Rust keyword (RustReservedWord)")
    } else if scope.vocabulary.cargo_reserved.contains(&module) {
        Some("a reserved Cargo.toml key (CargoReservedName)")
    } else {
        None
    };
    if let Some(table) = table {
        found.push(make(
            book.name(),
            format!("the domain's Rust module and Cargo feature `{module}` is {table} — rename the domain"),
        ));
    }
    found
}

fn external_query_findings(book: &Book, rust_target: bool) -> Vec<Finding> {
    if !rust_target {
        return Vec::new();
    }
    let mut found = Vec::new();
    for aggregate in &book.ir.aggregates {
        for port in &aggregate.ports {
            for answer in &port.answered_queries {
                found.push(Finding::error(
                    "external_query",
                    format!("{}.{answer}", aggregate.name),
                    format!(
                        "the {} port's adapter answers this query, and only the Ruby runtime asks an adapter — the Rust host cannot serve it",
                        port.name
                    ),
                ));
            }
        }
    }
    found
}
