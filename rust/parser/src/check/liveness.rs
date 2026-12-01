//! Where a record can wait (`LivenessChecks`, `Liveness::Passage`, `TimeoutRowChecks`): a state
//! nothing carries a record out of and no timeout row times, and the rows and rests that are wrong.

use std::collections::BTreeMap;

use super::finding::Finding;
use super::model::Book;
use super::naming::{demodulise, inspect, inspect_list, split_verb, unqualified};
use super::views::{self, full_states, marked, minus, transitions, Resolution, Transition};
use crate::ir;

/// The value object whose members are the timeout rows (`TimeoutRows::SHAPE`).
const SHAPE: &str = "StallKind";

type Row = BTreeMap<String, String>;

fn timeout_rows(book: &Book) -> Vec<Row> {
    book.ir
        .aggregates
        .iter()
        .flat_map(|a| a.value_objects.iter())
        .filter(|v| v.name == SHAPE)
        .flat_map(|v| v.members.iter())
        .map(|member| {
            member
                .iter()
                .map(|(field, value)| (field.clone(), crate::ruby_value::to_s(value)))
                .collect()
        })
        .collect()
}

fn get<'a>(row: &'a Row, key: &str) -> &'a str {
    row.get(key).map_or("", String::as_str)
}

pub fn findings(book: &Book, held: bool) -> Vec<Finding> {
    let prefix = format!("{}::", book.name());
    let mut rows: Vec<(String, Vec<Row>)> = Vec::new();
    for row in timeout_rows(book) {
        if get(&row, "state").is_empty() || !get(&row, "aggregate").starts_with(&prefix) {
            continue;
        }
        let name = get(&row, "aggregate")[prefix.len()..].to_string();
        match rows.iter_mut().find(|(held, _)| *held == name) {
            Some((_, list)) => list.push(row),
            None => rows.push((name, vec![row])),
        }
    }
    let known: Vec<&ir::Aggregate> = book
        .ir
        .aggregates
        .iter()
        .filter(|a| a.lifecycle.is_some())
        .collect();
    let mut found = Vec::new();
    for (name, list) in &rows {
        if !known.iter().any(|a| a.name == *name) {
            found.extend(list.iter().map(unknown_state));
        }
    }
    for aggregate in known {
        let timed = rows
            .iter()
            .find(|(name, _)| *name == aggregate.name)
            .map(|(_, list)| list.clone())
            .unwrap_or_default();
        found.extend(aggregate_liveness(book, aggregate, &timed, held));
    }
    found
}

fn aggregate_liveness(
    book: &Book,
    aggregate: &ir::Aggregate,
    timed: &[Row],
    held: bool,
) -> Vec<Finding> {
    let Some(lifecycle) = &aggregate.lifecycle else {
        return Vec::new();
    };
    let passage = Passage::new(book, aggregate, lifecycle);
    let subject = &aggregate.name;
    let ended: Vec<String> = marked(lifecycle, "terminal")
        .into_iter()
        .chain(marked(lifecycle, "reusable"))
        .collect();
    let resting = marked(lifecycle, "rests");
    let timed_states: Vec<String> = timed
        .iter()
        .map(|row| get(row, "state").to_string())
        .collect();
    let mut found = Vec::new();
    for state in &resting {
        let contradiction = if ended.contains(state) {
            Some("its occupant has ended (:terminal or :reusable)")
        } else if timed_states.contains(state) {
            Some("a timeout row times it as a wait")
        } else if passage.passed_through(state) {
            Some("the reactions to entering it carry every record out")
        } else {
            None
        };
        if let Some(contradiction) = contradiction {
            found.push(Finding::error(
                "rests_contradicted",
                subject,
                format!("{} is marked :rests but {contradiction}", inspect(state)),
            ));
        }
    }
    let full = full_states(lifecycle);
    let open = minus(&minus(&minus(&full, &ended), &resting), &timed_states);
    for state in open.iter().filter(|state| !passage.passed_through(state)) {
        let message = format!(
            "{} can hold a record forever: no ask carries it out and no timeout row names it — time it, or `mark :rests, {}` if nothing waits there",
            inspect(state),
            inspect(state)
        );
        found.push(if held {
            Finding::error("wait_without_timeout", subject, message)
        } else {
            Finding::warning("wait_without_timeout", subject, message)
        });
    }
    for row in timed {
        found.extend(row_findings(&passage, &full, row));
    }
    found
}

fn row_finding(kind: &'static str, row: &Row, message: String) -> Finding {
    let subject = row
        .get("kind")
        .map_or_else(|| get(row, "aggregate").to_string(), Clone::clone);
    Finding::error(kind, subject, message)
}

fn unknown_state(row: &Row) -> Finding {
    row_finding(
        "timeout_unknown_state",
        row,
        format!(
            "times {}, which is no lifecycle state of {}",
            inspect(get(row, "state")),
            get(row, "aggregate")
        ),
    )
}

fn row_findings(passage: &Passage<'_>, states: &[String], row: &Row) -> Vec<Finding> {
    let state = get(row, "state").to_string();
    if !states.contains(&state) {
        return vec![unknown_state(row)];
    }
    let mut found = Vec::new();
    let entering = passage.entering_events(&state);
    if !entering.iter().any(|e| e == get(row, "opens")) {
        found.push(row_finding(
            "timeout_opens_elsewhere",
            row,
            format!(
                "opens on {}, but {} is entered by {}: the clock would start somewhere else",
                inspect(get(row, "opens")),
                inspect(&state),
                inspect_list(&entering)
            ),
        ));
    }
    let closing: Vec<String> = [get(row, "closes"), get(row, "ends")]
        .iter()
        .flat_map(|list| list.split(',').map(|e| e.trim().to_string()))
        .filter(|e| !e.is_empty())
        .collect();
    let missed = minus(&passage.leaving_events(&state), &closing);
    if !missed.is_empty() {
        found.push(row_finding(
            "timeout_open_exit",
            row,
            format!(
                "{} is also left by {}, which the row's closes do not name: a record that left would still be filed as stalled",
                inspect(&state),
                inspect_list(&missed)
            ),
        ));
    }
    found
}

/// One aggregate's lifecycle, read for how a record gets into and out of each state.
struct Passage<'a> {
    book: &'a Book,
    aggregate: &'a ir::Aggregate,
    default: String,
    moves: Vec<Transition>,
}

impl<'a> Passage<'a> {
    fn new(book: &'a Book, aggregate: &'a ir::Aggregate, lifecycle: &ir::Lifecycle) -> Self {
        Self {
            book,
            aggregate,
            default: lifecycle.default.clone(),
            moves: transitions(lifecycle),
        }
    }

    fn events_of(&self, names: &[String]) -> Vec<String> {
        let mut events = Vec::new();
        for name in names {
            if let Some(command) = self.aggregate.commands.iter().find(|c| c.name == *name) {
                events.extend(command.emits.iter().map(|e| unqualified(e)));
            }
        }
        views::unique(events)
    }

    fn entering_events(&self, state: &str) -> Vec<String> {
        let mut names: Vec<String> = self
            .moves
            .iter()
            .filter(|t| t.to_state == state)
            .map(|t| t.command.clone())
            .collect();
        if state == self.default {
            let moved: Vec<String> = self.moves.iter().map(|t| t.command.clone()).collect();
            names.extend(
                self.aggregate
                    .commands
                    .iter()
                    .filter(|c| views::creates(c) && !moved.contains(&c.name))
                    .map(|c| c.name.clone()),
            );
        }
        self.events_of(&names)
    }

    fn leaving(&self, state: &str) -> Vec<String> {
        self.moves
            .iter()
            .filter(|t| t.leaves(state) && t.to_state != state)
            .map(|t| t.command.clone())
            .collect()
    }

    fn leaving_events(&self, state: &str) -> Vec<String> {
        self.events_of(&self.leaving(state))
    }

    fn passed_through(&self, state: &str) -> bool {
        let events = self.entering_events(state);
        !events.is_empty()
            && events
                .iter()
                .all(|event| self.carried_out(event, state, &[]))
    }

    fn carried_out(&self, event: &str, state: &str, seen: &[String]) -> bool {
        let name = unqualified(event);
        if name.is_empty() || seen.contains(&name) {
            return false;
        }
        let mut onward = seen.to_vec();
        onward.push(name.clone());
        self.book
            .ir
            .policies
            .iter()
            .filter(|policy| {
                views::event_name(policy) == name
                    && views::event_qualifier(policy).is_none_or(|q| {
                        q.is_empty() || q.split("::").last() == Some(self.aggregate.name.as_str())
                    })
                    && !views::guarded(policy)
                    && !views::fans_out(policy)
                    && policy.target_domain.is_none()
            })
            .any(|policy| self.carries(policy, state, &onward))
    }

    fn carries(&self, policy: &ir::Policy, state: &str, seen: &[String]) -> bool {
        if !views::asks(policy) {
            return self
                .own_tail(policy.trigger_command.as_deref())
                .is_some_and(|tail| self.leaving(state).contains(&tail));
        }
        let Resolution::Resolved(verb) = views::resolve_ask(self.book, policy) else {
            return false;
        };
        let Some(tail) = self.own_tail(Some(&verb)) else {
            return false;
        };
        let (port, operation) = tail.split_once('.').unwrap_or((tail.as_str(), ""));
        let Some(op) = self
            .aggregate
            .ports
            .iter()
            .find(|p| p.name == port)
            .and_then(|p| p.operations.iter().find(|o| o.name == operation))
        else {
            return false;
        };
        [op.answers.as_deref(), op.refuses.as_deref()]
            .into_iter()
            .all(|outcome| self.carried_out(outcome.unwrap_or(""), state, seen))
    }

    fn own_tail(&self, verb: Option<&str>) -> Option<String> {
        let (_, aggregate, tail) =
            split_verb(&format!("{}::{}", self.book.name(), verb.unwrap_or("")))?;
        (demodulise(&aggregate) == self.aggregate.name && aggregate == self.aggregate.name)
            .then_some(tail)
    }
}
