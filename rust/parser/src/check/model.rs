//! What one model check reads, held as the Ruby registry holds it after a boot: each system's
//! bluebooks (its own, then each it attaches), each domain's merged wiring, and its context maps.

use crate::ir;
use crate::parse::hecksagon::Bind;

/// One domain's wiring, every `Hecks.hecksagon` block naming it merged in load order.
#[derive(Debug, Clone, Default)]
pub struct Wiring {
    pub domain: String,
    /// The bluebook each `attaches` brings in, as the registry names it.
    pub attachments: Vec<String>,
    pub subscriptions: Vec<String>,
    pub translates: Vec<String>,
    pub binds: Vec<Bind>,
}

impl Wiring {
    /// `Hecksagon#attaches?`.
    pub fn attaches(&self, name: &str) -> bool {
        self.attachments.iter().any(|held| held == name)
    }

    /// Whether any subscription is to an event of `context`.
    pub fn subscribes_to(&self, context: &str) -> bool {
        self.subscriptions
            .iter()
            .any(|event| super::naming::qualifier(event).as_deref() == Some(context))
    }
}

/// One bluebook as the registry holds it: its IR, the ports declared at its hecksagon's root,
/// and each `ask_via` pick, as `(aggregate, ask, port)`.
#[derive(Debug, Clone)]
pub struct Book {
    pub ir: ir::Bluebook,
    pub root_ports: Vec<ir::DomainPort>,
    pub picks: Vec<(String, String, String)>,
}

impl Book {
    pub fn name(&self) -> &str {
        &self.ir.name
    }

    pub fn aggregate(&self, name: &str) -> Option<&ir::Aggregate> {
        self.ir
            .aggregates
            .iter()
            .find(|aggregate| aggregate.name == name)
    }

    /// `Declaration#provides?`.
    pub fn provides(&self, capability: &str) -> bool {
        self.ir
            .provides
            .iter()
            .any(|row| row.capability == capability)
    }
}

/// A declared relationship of a context map.
#[derive(Debug, Clone, Default)]
pub struct Relationship {
    pub upstream: String,
    pub downstream: String,
    pub kind: String,
    pub published: Vec<String>,
    pub acknowledged: Vec<String>,
    pub implied: bool,
}

impl Relationship {
    pub fn pair(&self) -> [String; 2] {
        sorted_pair(&self.upstream, &self.downstream)
    }

    pub fn acknowledges(&self, finding: &str) -> bool {
        self.acknowledged.iter().any(|held| held == finding)
    }
}

pub fn sorted_pair(left: &str, right: &str) -> [String; 2] {
    let mut pair = [left.to_string(), right.to_string()];
    pair.sort();
    pair
}

/// A `Hecks.context_map` block.
#[derive(Debug, Clone, Default)]
pub struct ContextMap {
    pub relationships: Vec<Relationship>,
    pub separate_ways: Vec<[String; 2]>,
}

impl ContextMap {
    pub fn relationships_between(&self, left: &str, right: &str) -> Vec<&Relationship> {
        let pair = sorted_pair(left, right);
        self.relationships
            .iter()
            .filter(|relationship| relationship.pair() == pair)
            .collect()
    }

    pub fn separate(&self, left: &str, right: &str) -> bool {
        self.separate_ways.contains(&sorted_pair(left, right))
    }
}

/// Everything one booted folder holds.
#[derive(Debug, Clone, Default)]
pub struct System {
    /// The name the report heads it with: the folder's own name.
    pub name: String,
    pub books: Vec<Book>,
    pub wirings: Vec<Wiring>,
    pub maps: Vec<ContextMap>,
}

impl System {
    pub fn book(&self, name: &str) -> Option<&Book> {
        self.books.iter().find(|book| book.name() == name)
    }

    pub fn wiring(&self, name: &str) -> Option<&Wiring> {
        self.wirings.iter().find(|wiring| wiring.domain == name)
    }
}
