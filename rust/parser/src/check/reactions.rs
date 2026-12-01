//! The reaction graph of one bluebook (`ReactionChains`, `ReactionWalk`, `ReactionCycles`,
//! `ReactionDepthChecks`): chains longer than the dispatcher's reaction limit, and loops.

use std::collections::HashMap;

use super::finding::Finding;
use super::model::Book;
use super::naming::{bare, demodulise, split_verb, Verb};
use super::views;

/// The dispatcher's reaction depth limit (`Dispatcher::MAX_REACTION_DEPTH`).
const LIMIT: usize = 5;
/// Policies one search visits before it answers the best chain so far.
const WORK_LIMIT: usize = 10_000;

struct Graph {
    /// Each verb that emits, in declaration order, with the `(aggregate, event)` pairs it announces.
    emitted: Vec<(Verb, Vec<(String, String)>)>,
    /// The same-domain policies, by index into the bluebook's policies.
    policies: Vec<usize>,
    names: HashMap<usize, String>,
    dispatch: HashMap<usize, Option<Verb>>,
    successors: HashMap<usize, Vec<usize>>,
}

impl Graph {
    fn new(book: &Book) -> Self {
        let mut emitted: Vec<(Verb, Vec<(String, String)>)> = Vec::new();
        for aggregate in &book.ir.aggregates {
            let prefix = format!("{}::{}", book.name(), aggregate.name);
            let mut rows: Vec<(String, Vec<String>)> = Vec::new();
            rows.extend(
                aggregate
                    .commands
                    .iter()
                    .map(|c| (format!("{prefix}.{}", c.name), c.emits.clone())),
            );
            for entity in &aggregate.entities {
                rows.extend(entity.commands.iter().map(|c| {
                    (
                        format!("{prefix}.{}.{}", entity.name, c.name),
                        c.emits.clone(),
                    )
                }));
            }
            for port in &aggregate.ports {
                for op in &port.operations {
                    let mut events = op.emits.clone();
                    events.extend(op.answers.clone());
                    events.extend(op.refuses.clone());
                    rows.push((format!("{prefix}.{}.{}", port.name, op.name), events));
                }
            }
            for (verb, events) in rows {
                let Some(verb) = split_verb(&verb) else {
                    continue;
                };
                let pairs = events
                    .iter()
                    .map(|e| (aggregate.name.clone(), bare(e)))
                    .collect();
                match emitted.iter_mut().find(|(held, _)| *held == verb) {
                    Some((_, held)) => *held = pairs,
                    None => emitted.push((verb, pairs)),
                }
            }
        }
        let policies: Vec<usize> = book
            .ir
            .policies
            .iter()
            .enumerate()
            .filter(|(_, p)| p.target_domain.is_none())
            .map(|(i, _)| i)
            .collect();
        let names = policies
            .iter()
            .map(|&i| (i, book.ir.policies[i].name.clone()))
            .collect();
        let dispatch: HashMap<usize, Option<Verb>> = policies
            .iter()
            .map(|&i| {
                let policy = &book.ir.policies[i];
                let verb = views::trigger(book, policy).and_then(|t| {
                    if views::asks(policy) || policy.trigger_command.is_some() {
                        split_verb(&format!("{}::{t}", book.name()))
                    } else {
                        None
                    }
                });
                (i, verb)
            })
            .collect();
        let mut graph = Self {
            emitted,
            policies,
            names,
            dispatch,
            successors: HashMap::new(),
        };
        let successors = graph
            .policies
            .iter()
            .map(|&i| {
                let next = graph.dispatch[&i]
                    .as_ref()
                    .map(|verb| graph.reacting_to(book, verb))
                    .unwrap_or_default();
                (i, next)
            })
            .collect();
        graph.successors = successors;
        graph
    }

    fn reacting_to(&self, book: &Book, verb: &Verb) -> Vec<usize> {
        let events = self
            .emitted
            .iter()
            .find(|(held, _)| held == verb)
            .map(|(_, events)| events.clone())
            .unwrap_or_default();
        self.policies
            .iter()
            .copied()
            .filter(|&i| {
                let policy = &book.ir.policies[i];
                let name = views::event_name(policy);
                events.iter().any(|(aggregate, event)| {
                    name == *event
                        && views::event_qualifier(policy)
                            .is_none_or(|q| demodulise(&q) == *aggregate)
                })
            })
            .collect()
    }

    /// Tarjan's strongly connected components that hold a cycle, each in declaration order.
    fn cycles(&self) -> Vec<Vec<usize>> {
        struct State {
            index: HashMap<usize, usize>,
            low: HashMap<usize, usize>,
            stack: Vec<usize>,
            found: Vec<Vec<usize>>,
        }
        fn connect(graph: &Graph, node: usize, state: &mut State) {
            let at = state.index.len();
            state.index.insert(node, at);
            state.low.insert(node, at);
            state.stack.push(node);
            for &next in &graph.successors[&node] {
                if state.index.contains_key(&next) {
                    if state.stack.contains(&next) {
                        let low = state.low[&node].min(state.index[&next]);
                        state.low.insert(node, low);
                    }
                } else {
                    connect(graph, next, state);
                    let low = state.low[&node].min(state.low[&next]);
                    state.low.insert(node, low);
                }
            }
            if state.low[&node] == state.index[&node] {
                let mut group = Vec::new();
                while let Some(top) = state.stack.pop() {
                    group.push(top);
                    if top == node {
                        break;
                    }
                }
                state.found.push(group);
            }
        }
        let mut state = State {
            index: HashMap::new(),
            low: HashMap::new(),
            stack: Vec::new(),
            found: Vec::new(),
        };
        for &policy in &self.policies {
            if !state.index.contains_key(&policy) {
                connect(self, policy, &mut state);
            }
        }
        state
            .found
            .into_iter()
            .filter(|group| group.len() > 1 || self.successors[&group[0]].contains(&group[0]))
            .map(|mut group| {
                group.sort_by_key(|p| self.policies.iter().position(|q| q == p));
                group
            })
            .collect()
    }
}

/// One step of a chain: the policy that fires and the verb it dispatches.
type Step = usize;

struct Walk<'a> {
    graph: &'a Graph,
    looping: Vec<usize>,
    settled: HashMap<usize, Vec<Step>>,
    reaches: HashMap<usize, bool>,
    work: usize,
    capped: bool,
}

impl Walk<'_> {
    fn longest(&mut self, starts: &[usize]) -> Vec<Step> {
        self.work = 0;
        self.capped = false;
        let chains: Vec<Vec<Step>> = starts.iter().map(|&p| self.search(p, &[])).collect();
        first_longest(chains)
    }

    fn search(&mut self, policy: usize, path: &[usize]) -> Vec<Step> {
        if !self.reaches_loop(policy) {
            return self.settle(policy);
        }
        self.work += 1;
        if self.work > WORK_LIMIT {
            self.capped = true;
            return Vec::new();
        }
        let open: Vec<usize> = self.graph.successors[&policy]
            .iter()
            .copied()
            .filter(|next| !path.contains(next) && *next != policy)
            .collect();
        let mut onward = path.to_vec();
        onward.push(policy);
        let chains: Vec<Vec<Step>> = open
            .iter()
            .map(|&next| self.search(next, &onward))
            .collect();
        let mut chain = vec![policy];
        chain.extend(first_longest(chains));
        chain
    }

    fn settle(&mut self, policy: usize) -> Vec<Step> {
        if let Some(held) = self.settled.get(&policy) {
            return held.clone();
        }
        let next = self.graph.successors[&policy].clone();
        let chains: Vec<Vec<Step>> = next.iter().map(|&p| self.settle(p)).collect();
        let mut chain = vec![policy];
        chain.extend(first_longest(chains));
        self.settled.insert(policy, chain.clone());
        chain
    }

    fn reaches_loop(&mut self, policy: usize) -> bool {
        if let Some(&held) = self.reaches.get(&policy) {
            return held;
        }
        let answer = self.looping.contains(&policy)
            || self.graph.successors[&policy]
                .clone()
                .into_iter()
                .any(|next| self.reaches_loop(next));
        self.reaches.insert(policy, answer);
        answer
    }
}

/// Ruby's `max_by(&:size)`: the first of the longest.
fn first_longest(chains: Vec<Vec<Step>>) -> Vec<Step> {
    let mut best: Vec<Step> = Vec::new();
    let mut seen = false;
    for chain in chains {
        if !seen || chain.len() > best.len() {
            best = chain;
            seen = true;
        }
    }
    best
}

fn verb_text(verb: &Verb) -> String {
    format!("{}::{}.{}", verb.0, verb.1, verb.2)
}

pub fn depth_findings(book: &Book) -> Vec<Finding> {
    let graph = Graph::new(book);
    let cycles = graph.cycles();
    let targets: Vec<Verb> = graph.dispatch.values().flatten().cloned().collect();
    let mut walk = Walk {
        graph: &graph,
        looping: cycles.iter().flatten().copied().collect(),
        settled: HashMap::new(),
        reaches: HashMap::new(),
        work: 0,
        capped: false,
    };
    let mut found = Vec::new();
    for (verb, _) in &graph.emitted {
        if targets.contains(verb) {
            continue;
        }
        let starts = graph.reacting_to(book, verb);
        let chain = walk.longest(&starts);
        if chain.len() > LIMIT {
            let path: Vec<String> = chain
                .iter()
                .map(|p| {
                    let dispatched = graph.dispatch[p]
                        .as_ref()
                        .map_or_else(|| "::.".to_string(), verb_text);
                    format!("{} -> {dispatched}", graph.names[p])
                })
                .collect();
            found.push(Finding::warning(
                "deep_reaction_chain",
                verb_text(verb),
                format!(
                    "starts a chain of {} reactions, past the reaction depth limit of {LIMIT}: the {}th and any after it are refused: {} -> {}",
                    chain.len(),
                    LIMIT + 1,
                    verb_text(verb),
                    path.join(" -> ")
                ),
            ));
        }
        if walk.capped {
            found.push(Finding::warning(
                "reaction_chain_search_capped",
                verb_text(verb),
                format!(
                    "the search for the longest chain stopped after {WORK_LIMIT} steps; the chain of {} reactions is a lower bound",
                    chain.len()
                ),
            ));
        }
    }
    for group in cycles {
        let names: Vec<String> = group.iter().map(|p| graph.names[p].clone()).collect();
        found.push(Finding::warning(
            "unbounded_reaction_loop",
            names.join(", "),
            format!(
                "policies {} reach one another, so a command that starts them reacts until the reaction depth limit of {LIMIT}, and the {}th reaction is refused without anyone being told",
                names.join(", "),
                LIMIT + 1
            ),
        ));
    }
    found
}
