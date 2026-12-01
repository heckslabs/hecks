//! The checks that need every context at once (`Examination#contexts_pass?`): the relationships
//! between contexts read off their wiring (`Projections::ContextRelationships`), cycles between
//! them, classifications, and each declared context map held to the wiring.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::finding::Finding;
use super::model::{sorted_pair, ContextMap, Relationship, System};
use super::naming::{last_segment, qualifier};
use super::views;

/// One edge, from the context that depends to the one it depends on.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub kind: String,
    pub via: Option<String>,
}

const ATTACH: &str = "shared_kernel";

pub fn edges(system: &System, owners: &BTreeMap<String, Vec<String>>) -> Vec<Edge> {
    let mut found: Vec<Edge> = Vec::new();
    for wiring in &system.wirings {
        for attachment in &wiring.attachments {
            if *attachment != wiring.domain {
                found.push(edge(&wiring.domain, attachment, ATTACH, None));
            }
        }
        let policies = system.book(&wiring.domain).map(|b| &b.ir.policies);
        for name in &wiring.translates {
            let policy = policies.and_then(|list| list.iter().find(|p| p.name == *name));
            let Some(policy) = policy else { continue };
            let on_event = policy.on_event.clone().unwrap_or_default();
            let Some(aggregate) = qualifier(&on_event) else {
                continue;
            };
            let declaring: Vec<_> = system
                .books
                .iter()
                .filter(|b| b.aggregate(&aggregate).is_some())
                .collect();
            let local = declaring
                .iter()
                .find(|b| {
                    views::emitted_events(b)
                        .iter()
                        .any(|e| last_segment(e) == last_segment(&on_event))
                })
                .or_else(|| declaring.first());
            let sole = owners
                .get(&aggregate)
                .filter(|list| list.len() == 1)
                .map(|list| list[0].clone());
            let source = local
                .map(|b| b.name().to_string())
                .or(sole)
                .unwrap_or(aggregate);
            if source != wiring.domain {
                found.push(edge(&wiring.domain, &source, "acl", Some(name)));
            }
        }
        for subscribed in &wiring.subscriptions {
            if let Some(context) = qualifier(subscribed) {
                found.push(edge(
                    &wiring.domain,
                    &context,
                    "subscription",
                    Some(subscribed),
                ));
            }
        }
    }
    for book in &system.books {
        for policy in &book.ir.policies {
            if let Some(target) = &policy.target_domain {
                found.push(edge(
                    book.name(),
                    target,
                    "customer_supplier",
                    Some(&policy.name),
                ));
            }
        }
    }
    let mut unique: Vec<Edge> = Vec::new();
    for e in &found {
        if !unique.contains(e) {
            unique.push(e.clone());
        }
    }
    let mut kept: Vec<Edge> = unique
        .into_iter()
        .filter(|e| {
            !(e.kind == "subscription"
                && found
                    .iter()
                    .any(|o| o.from == e.from && o.to == e.to && o.kind != "subscription"))
        })
        .collect();
    kept.sort_by(|a, b| {
        (&a.from, &a.to, &a.kind, a.via.as_deref().unwrap_or("")).cmp(&(
            &b.from,
            &b.to,
            &b.kind,
            b.via.as_deref().unwrap_or(""),
        ))
    });
    kept
}

fn edge(from: &str, to: &str, kind: &str, via: Option<&str>) -> Edge {
    Edge {
        from: from.to_string(),
        to: to.to_string(),
        kind: kind.to_string(),
        via: via.map(str::to_string),
    }
}

/// Every finding about how the scan's contexts relate, in the order Ruby reports them.
pub fn findings(systems: &[System], owners: &BTreeMap<String, Vec<String>>) -> Vec<Finding> {
    let per_system: Vec<Vec<Edge>> = systems.iter().map(|s| edges(s, owners)).collect();
    let mut all: Vec<Edge> = Vec::new();
    for e in per_system.iter().flatten() {
        if !all.contains(e) {
            all.push(e.clone());
        }
    }
    let maps: Vec<&ContextMap> = systems.iter().flat_map(|s| s.maps.iter()).collect();
    let mut found = cycle_findings(&all, &maps);
    for (system, edges) in systems.iter().zip(&per_system) {
        found.extend(generic_on_core(edges, &classifications(system)));
    }
    for (system, edges) in systems.iter().zip(&per_system) {
        for map in &system.maps {
            found.extend(map_findings(map, edges));
            found.extend(core_conforms(map, &classifications(system)));
        }
    }
    found
}

fn classifications(system: &System) -> BTreeMap<String, String> {
    system
        .books
        .iter()
        .filter_map(|b| {
            b.ir.classification
                .clone()
                .map(|c| (b.name().to_string(), c))
        })
        .collect()
}

// ---- cycles ------------------------------------------------------------------------------------

const REFUSED_FROM: &str = "8.0.0";

fn cycle_findings(edges: &[Edge], maps: &[&ContextMap]) -> Vec<Finding> {
    let mut graph: Vec<(String, Vec<String>)> = Vec::new();
    for e in edges.iter().filter(|e| e.from != e.to) {
        match graph.iter_mut().find(|(node, _)| *node == e.from) {
            Some((_, to)) => {
                if !to.contains(&e.to) {
                    to.push(e.to.clone());
                }
            }
            None => graph.push((e.from.clone(), vec![e.to.clone()])),
        }
    }
    let next = |node: &str| -> Vec<String> {
        graph
            .iter()
            .find(|(held, _)| held == node)
            .map(|(_, to)| to.clone())
            .unwrap_or_default()
    };
    let reach: Vec<(String, Vec<String>)> = graph
        .iter()
        .map(|(node, _)| {
            let mut seen: Vec<String> = Vec::new();
            let mut queue = next(node);
            while !queue.is_empty() {
                let item = queue.remove(0);
                if seen.contains(&item) {
                    continue;
                }
                queue.extend(next(&item));
                seen.push(item);
            }
            (node.clone(), seen)
        })
        .collect();
    let reaches = |a: &str, b: &str| {
        reach
            .iter()
            .any(|(n, r)| n == a && r.iter().any(|x| x == b))
    };
    let mut groups: Vec<Vec<String>> = Vec::new();
    for (node, reached) in &reach {
        let mut group = vec![node.clone()];
        for other in reached {
            if reaches(other, node) && !group.contains(other) {
                group.push(other.clone());
            }
        }
        group.sort();
        if group.len() > 1 && !groups.contains(&group) {
            groups.push(group);
        }
    }
    let mut accepted: Vec<[String; 2]> = Vec::new();
    for map in maps {
        for relationship in map
            .relationships
            .iter()
            .filter(|r| r.acknowledges("context_cycle"))
        {
            let pair = relationship.pair();
            if !accepted.contains(&pair) {
                accepted.push(pair);
            }
        }
    }
    let inside = |pair: &[String; 2], group: &[String]| pair.iter().all(|c| group.contains(c));
    let mut found: Vec<Finding> = groups
        .iter()
        .map(|group| {
            let mut notes = String::new();
            for pair in accepted.iter().filter(|pair| inside(pair, group)) {
                let _ = write!(
                    notes,
                    "; the context map accepts the cycle between {} (accepted_findings: {{ context_cycle: ... }}), which excuses no cycle from {REFUSED_FROM}",
                    pair.join(" and ")
                );
            }
            Finding::error(
                "context_cycle",
                group.join(" <-> "),
                format!(
                    "these contexts depend on each other: {} — a context is upstream of another or downstream of it, never both; move the reactions to one side's hecksagon, or make them one context{notes}",
                    group.join(", ")
                ),
            )
        })
        .collect();
    for pair in accepted
        .iter()
        .filter(|pair| !groups.iter().any(|g| inside(pair, g)))
    {
        found.push(Finding::warning(
            "context_cycle_settled",
            pair.join(" <-> "),
            format!(
                "the context map accepts a cycle between {}, and the wiring has none — remove `context_cycle` from the relationship's accepted_findings, which excuses nothing from {REFUSED_FROM}",
                pair.join(" and ")
            ),
        ));
    }
    found
}

// ---- classifications ---------------------------------------------------------------------------

fn generic_on_core(edges: &[Edge], classes: &BTreeMap<String, String>) -> Vec<Finding> {
    let mut seen: Vec<(String, String)> = Vec::new();
    let mut found = Vec::new();
    for e in edges {
        let generic = classes.get(&e.from).is_some_and(|c| c == "generic");
        let core = classes.get(&e.to).is_some_and(|c| c == "core");
        if !generic || !core || seen.contains(&(e.from.clone(), e.to.clone())) {
            continue;
        }
        seen.push((e.from.clone(), e.to.clone()));
        let via = e
            .via
            .as_ref()
            .map(|v| format!(" via {v}"))
            .unwrap_or_default();
        found.push(Finding::error(
            "generic_depends_on_core",
            format!("{} -> {}", e.from, e.to),
            format!(
                "{} is generic but depends on {}, which is core ({}{via}); a generic subdomain must be replaceable, so invert the dependency or reclassify one of them",
                e.from, e.to, e.kind
            ),
        ));
    }
    found
}

fn core_conforms(map: &ContextMap, classes: &BTreeMap<String, String>) -> Vec<Finding> {
    map.relationships
        .iter()
        .filter(|r| {
            r.kind == "conformist"
                && !r.implied
                && classes.get(&r.downstream).is_some_and(|c| c == "core")
                && !r.acknowledges("core_conforms")
        })
        .map(|r| {
            Finding::warning(
                "core_conforms",
                format!("{} <- {}", r.downstream, r.upstream),
                format!(
                    "{} is core but conforms to {}; the core model should translate what it receives (an anti_corruption_layer)",
                    r.downstream, r.upstream
                ),
            )
        })
        .collect()
}

// ---- context maps ------------------------------------------------------------------------------

fn implements(kind: &str) -> &'static [&'static str] {
    match kind {
        "customer_supplier" => &["customer_supplier"],
        "acl" => &["anti_corruption_layer"],
        "shared_kernel" => &["conformist", "shared_kernel", "open_host"],
        "subscription" => &["conformist", "customer_supplier", "open_host"],
        _ => &[],
    }
}

fn mutual(kind: &str) -> bool {
    matches!(kind, "shared_kernel" | "partnership")
}

fn implying(map: &ContextMap, edges: &[Edge]) -> ContextMap {
    let mut implied: Vec<Relationship> = Vec::new();
    for e in edges.iter().filter(|e| e.kind == ATTACH) {
        if map.separate(&e.from, &e.to) || !map.relationships_between(&e.from, &e.to).is_empty() {
            continue;
        }
        let relationship = Relationship {
            upstream: e.to.clone(),
            downstream: e.from.clone(),
            kind: "conformist".to_string(),
            implied: true,
            ..Relationship::default()
        };
        let duplicate = implied.iter().any(|r| {
            r.upstream == relationship.upstream && r.downstream == relationship.downstream
        });
        if !duplicate {
            implied.push(relationship);
        }
    }
    let mut held = map.clone();
    held.relationships.extend(implied);
    held
}

fn subject(e: &Edge) -> String {
    format!("{} -> {}", e.from, e.to)
}

fn event_tail(name: &str) -> String {
    name.split(['.', ':'])
        .rfind(|p| !p.is_empty())
        .unwrap_or("")
        .to_string()
}

fn map_findings(map: &ContextMap, edges: &[Edge]) -> Vec<Finding> {
    let held = implying(map, edges);
    let mut found = Vec::new();
    for e in edges {
        found.extend(coupling_findings(&held, e));
    }
    for r in &map.relationships {
        let used = edges.iter().any(|e| {
            if mutual(&r.kind) {
                sorted_pair(&e.from, &e.to) == r.pair()
            } else {
                e.from == r.downstream && e.to == r.upstream
            }
        });
        if !used && !r.acknowledges("unused_relationship") {
            found.push(Finding::warning(
                "unused_relationship",
                format!("{} <- {}", r.downstream, r.upstream),
                format!(
                    "the map declares {} here, but no wiring couples these contexts",
                    r.kind
                ),
            ));
        }
    }
    for r in &map.relationships {
        if r.kind != "conformist" || !r.published.is_empty() {
            continue;
        }
        let between: Vec<&Edge> = edges
            .iter()
            .filter(|e| sorted_pair(&e.from, &e.to) == r.pair())
            .collect();
        let restates = !between.is_empty()
            && between
                .iter()
                .all(|e| e.kind == ATTACH && e.from == r.downstream);
        if restates && !r.acknowledges("redundant_relationship") {
            found.push(Finding::warning(
                "redundant_relationship",
                format!("{} <- {}", r.downstream, r.upstream),
                format!(
                    "the attach already makes {} a conformist of {}; drop this line",
                    r.downstream, r.upstream
                ),
            ));
        }
    }
    found
}

fn coupling_findings(map: &ContextMap, e: &Edge) -> Vec<Finding> {
    if map.separate(&e.from, &e.to) {
        return vec![Finding::error(
            "separate_ways_violated",
            subject(e),
            format!(
                "the map declares these contexts separate ways, but {} couples them",
                e.kind
            ),
        )];
    }
    let declared = map.relationships_between(&e.from, &e.to);
    let undeclared = |why: String| {
        Finding::error(
            "undeclared_coupling",
            subject(e),
            format!(
                "{} couples these contexts ({}), and {why}",
                e.kind,
                e.via.as_deref().unwrap_or("attach")
            ),
        )
    };
    if declared.is_empty() {
        return vec![undeclared("no relationship is declared".to_string())];
    }
    let aligned: Vec<&Relationship> = declared
        .iter()
        .copied()
        .filter(|r| mutual(&r.kind) || (r.upstream == e.to && r.downstream == e.from))
        .collect();
    if aligned.is_empty() {
        let first = declared[0];
        return vec![undeclared(format!(
            "the map declares {} as upstream of {}, the other way round",
            first.upstream, first.downstream
        ))];
    }
    let allowed = |kind: &str| aligned.iter().any(|r| r.acknowledges(kind));
    if e.kind == "acl" && aligned.iter().any(|r| r.kind == "conformist") {
        if allowed("conformist_translates") {
            return Vec::new();
        }
        return vec![Finding::warning(
            "conformist_translates",
            subject(e),
            format!(
                "the map declares {} a conformist of {}, yet it translates ({}) — declare anti_corruption_layer if so",
                e.from,
                e.to,
                e.via.as_deref().unwrap_or("")
            ),
        )];
    }
    let Some(matched) = aligned
        .iter()
        .find(|r| implements(&e.kind).contains(&r.kind.as_str()))
    else {
        if allowed("relationship_kind_mismatch") {
            return Vec::new();
        }
        let kinds: Vec<&str> = aligned.iter().map(|r| r.kind.as_str()).collect();
        return vec![Finding::error(
            "relationship_kind_mismatch",
            subject(e),
            format!(
                "the wiring is a {}, but the map declares {}",
                e.kind,
                kinds.join(", ")
            ),
        )];
    };
    if e.kind != "subscription" || matched.published.is_empty() {
        return Vec::new();
    }
    let via = e.via.as_deref().unwrap_or("");
    let published = matched
        .published
        .iter()
        .any(|name| event_tail(name) == event_tail(via));
    if published || matched.acknowledges("unpublished_dependency") {
        return Vec::new();
    }
    vec![Finding::error(
        "unpublished_dependency",
        subject(e),
        format!(
            "{} reacts to {via}, which {} does not publish to it (published: {})",
            e.from,
            matched.upstream,
            matched.published.join(", ")
        ),
    )]
}
