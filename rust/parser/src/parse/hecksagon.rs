//! The `Hecksagon` construct: a `.hecksagon` file's `port` blocks and `attaches` words.
//! Adapter binds (`persisted_by`, `projected_by`, `subscribe`, `driven_by`) are shape-matched and
//! dropped.

use super::domain_port;
use super::policy;
use crate::diag::{Diagnostic, ParseResult};
use crate::ir;
use crate::lex::{self, LineShape, Opener, SourceLine};

pub fn not_implemented(file: &str, line: usize, word: &str) -> Diagnostic {
    Diagnostic::not_yet_implemented(file, line, format!("Hecksagon.{word}"))
}

/// What a hecksagon's `attaches` words name: each bluebook the gem carries, each vendored package,
/// and the role an attachment's `acts_as:` gives the attached bluebook's policies that declare none
/// (ADR 0216), keyed by the name `attaches` gave.
#[derive(Debug, Default)]
pub struct Attached {
    /// `attaches "Name"`: a bluebook the gem carries.
    pub gem: Vec<String>,
    /// `attaches "name", from: :vendor`: a vendored package.
    pub vendored: Vec<String>,
    /// `attaches "name", acts_as: "Role"`: the attachment's name and its role.
    pub acts_as: Vec<(String, String)>,
    /// Every `attaches` name in file order, gem and vendored alike, with whether it is vendored.
    pub attachments: Vec<(String, bool)>,
    /// `subscribe "Context.Event"`: each subscribed event, in file order.
    pub subscriptions: Vec<String>,
    /// `translates "Name"`: each translating policy's name, in file order.
    pub translates: Vec<String>,
    /// Each adapter bind (`persisted_by "Heki"`, `Domain::Aggregate.persisted_by("Heki")`), as
    /// the aggregate it names (none for a domain default), its verb, and its first argument's text.
    pub binds: Vec<Bind>,
    /// `port "Name" do ... end` at the hecksagon's root: a port of the bluebook as a whole.
    pub root_ports: Vec<ir::DomainPort>,
    /// `Other::Aggregate.port "Name"` in another domain's block: the domain, the aggregate and
    /// the port, which attach to that domain's bluebook.
    pub foreign_ports: Vec<(String, String, ir::DomainPort)>,
}

/// One adapter bind a hecksagon declares: `aggregate` is `None` for a domain-wide bind.
#[derive(Debug, Clone, Default)]
pub struct Bind {
    pub aggregate: Option<String>,
    pub verb: String,
    pub adapter: String,
    /// The bind's `port:` argument, which `ask_via` names.
    pub port: Option<String>,
}

/// The first argument of a dropped bind, as text: a quoted string's content, else its spelling.
fn first_argument_text(args: &str) -> String {
    let trimmed = args.trim().trim_start_matches('(').trim_end_matches(')');
    crate::ruby_value::split_items(trimmed)
        .into_iter()
        .next()
        .map(|item| match crate::ruby_value::read(&item) {
            crate::ruby_value::Value::Str(text) | crate::ruby_value::Value::Symbol(text) => text,
            other => crate::ruby_value::to_s(&other),
        })
        .unwrap_or_default()
}

/// A dropped bind's `port:` argument, when it names one.
fn port_argument(args: &str) -> Option<String> {
    let trimmed = args.trim().trim_start_matches('(').trim_end_matches(')');
    crate::ruby_value::split_items(trimmed)
        .into_iter()
        .find_map(|item| {
            let (name, value) = item.split_once(':')?;
            if name.trim() != "port" {
                return None;
            }
            match crate::ruby_value::read(value.trim()) {
                crate::ruby_value::Value::Str(text) | crate::ruby_value::Value::Symbol(text) => {
                    Some(text)
                }
                _ => None,
            }
        })
}

/// Applies a `.hecksagon` body onto an already-built `ir::Bluebook`, attaching
/// aggregate-scoped ports to the aggregates the sibling `.bluebook` registered.
///
/// `attached` collects each `attaches "Name"`, each `attaches "name", from: :vendor` and each
/// attachment's `acts_as:` role, in file order, for `hecks-parse resolve`; `ir.json` itself carries
/// none of them.
///
/// `require_matching_aggregate` is `false` for resolve, which never sees a `.bluebook`, so an
/// aggregate-scoped `port` skips the attach step instead of failing the lookup.
pub fn apply(
    file: &str,
    lines: &[SourceLine],
    pos: &mut usize,
    bluebook: &mut ir::Bluebook,
    attached: &mut Attached,
    require_matching_aggregate: bool,
) -> ParseResult<()> {
    loop {
        let line = *lines.get(*pos).ok_or_else(|| {
            let last = lines.last().map_or(0, |l| l.number);
            Diagnostic::new(
                file,
                last,
                "unexpected end of file — still inside Hecksagon",
            )
        })?;

        if line.text == "end" {
            *pos += 1;
            return Ok(());
        }

        if let Some((receiver, rest)) = lex::strip_aggregate_receiver(line.text) {
            *pos += 1;
            apply_aggregate_qualified(
                file,
                lines,
                pos,
                line.number,
                receiver,
                rest,
                bluebook,
                attached,
                require_matching_aggregate,
            )?;
            continue;
        }

        // Bare root adapter-bind (`persisted_by "Heki"`): any word outside Hecksagon's closed
        // words is shape-matched and dropped, bypassing the closed-vocabulary `word_gate`.
        if let LineShape::Call(call) = lex::classify(file, &line)? {
            if !matches!(
                call.word.as_str(),
                "port" | "subscribe" | "attaches" | "translates" | "bounded" | "driven_by" | "end"
            ) {
                if matches!(call.word.as_str(), "capabilities" | "concerns" | "annotate") {
                    return Err(Diagnostic::new(
                        file,
                        line.number,
                        format!(
                            "`{}` is not a hecksagon word and nothing reads it; delete the line",
                            call.word
                        ),
                    ));
                }
                let instead = match call.word.as_str() {
                    "uses_framework" => Some("attaches \"Name\""),
                    "uses_embryonaut_bluebook" => Some("attaches \"name\", from: :vendor"),
                    _ => None,
                };
                if let Some(instead) = instead {
                    return Err(Diagnostic::new(
                        file,
                        line.number,
                        format!("`{}` was removed in 3.4.0; use `{instead}`", call.word),
                    ));
                }
                attached.binds.push(Bind {
                    aggregate: None,
                    verb: call.word.clone(),
                    adapter: first_argument_text(&call.args),
                    port: port_argument(&call.args),
                });
                *pos += 1;
                if matches!(call.opener, Opener::DoBlock { .. }) {
                    skip_dropped_body(file, lines, pos)?;
                }
                continue;
            }
        }

        match super::next_line(file, lines, pos, "Hecksagon")? {
            None => return Ok(()),
            Some(gated) => match gated.row.word {
                // A bare root port belongs to the bluebook, not an aggregate; validated, then
                // discarded (`IR::Bluebook#to_h` has no `ports:` key).
                "port" => {
                    let name =
                        super::positional_text(file, gated.line.number, "port", &gated.args, 1)?;
                    let built = domain_port::parse_body(file, lines, pos, &name, None)?;
                    attached.root_ports.push(built);
                }
                // A cross-domain reaction wired here instead of the `.bluebook`; builds the same
                // `ir::Policy`, pushed after every policy the sibling file contributed.
                "translates" => {
                    let name = super::positional_text(
                        file,
                        gated.line.number,
                        "translates",
                        &gated.args,
                        1,
                    )?;
                    let built = policy::parse_body(file, lines, pos, &name)?;
                    bluebook.policies.push(built);
                    attached.translates.push(name);
                }
                "subscribe" => {
                    let event = super::positional_text(
                        file,
                        gated.line.number,
                        "subscribe",
                        &gated.args,
                        1,
                    )?;
                    attached.subscriptions.push(event);
                }
                // One word for a bluebook the gem carries and for a vendored package; a binding
                // fact collected for `resolve`, absent from `ir.json`. Only `from: :vendor`
                // is admitted as a source, and anything else is refused.
                "attaches" => {
                    let name = super::positional_text(
                        file,
                        gated.line.number,
                        "attaches",
                        &gated.args,
                        1,
                    )?;
                    if let Some(role) = super::named_text(&gated.args, "acts_as") {
                        attached.acts_as.push((name.clone(), role));
                    }
                    match super::named_symbol(&gated.args, "from").as_deref() {
                        None => {
                            attached.attachments.push((name.clone(), false));
                            attached.gem.push(name);
                        }
                        Some("vendor") => {
                            attached.attachments.push((name.clone(), true));
                            attached.vendored.push(name);
                        }
                        Some(other) => {
                            return Err(Diagnostic::new(
                                file,
                                gated.line.number,
                                format!("'attaches' from: takes only :vendor, got :{other}"),
                            ))
                        }
                    }
                }
                // Consumer-owned bounded-context mark; a wiring fact, dropped like `subscribe`.
                "bounded" => {}
                // A driving adapter the domain admits; Ruby's boot enforces it, `ir.json` carries none.
                "driven_by" => {}
                _ => {
                    return Err(super::not_built_yet(
                        "Hecksagon",
                        gated.row,
                        file,
                        gated.line.number,
                        &gated.call.word,
                    ))
                }
            },
        }
    }
}

/// `<Domain>::<Aggregate>.<verb>`: `port` attaches a port to the named aggregate; any other
/// verb is a generic adapter-bind, shape-matched and dropped.
#[allow(clippy::too_many_arguments)] // established signature
fn apply_aggregate_qualified(
    file: &str,
    lines: &[SourceLine],
    pos: &mut usize,
    line_number: usize,
    receiver: &str,
    rest: &str,
    bluebook: &mut ir::Bluebook,
    attached: &mut Attached,
    require_matching_aggregate: bool,
) -> ParseResult<()> {
    let synthetic = SourceLine {
        number: line_number,
        text: rest,
    };
    let shape = lex::classify(file, &synthetic)?;
    let call = match shape {
        LineShape::Call(call) => call,
        LineShape::End => {
            return Err(Diagnostic::new(
                file,
                line_number,
                "unexpected 'end' right after an aggregate-qualified receiver",
            ))
        }
    };

    if call.word != "port" {
        attached.binds.push(Bind {
            aggregate: Some(receiver.rsplit("::").next().unwrap_or(receiver).to_string()),
            verb: call.word.clone(),
            adapter: first_argument_text(&call.args),
            port: port_argument(&call.args),
        });
        if matches!(call.opener, Opener::DoBlock { .. }) {
            skip_dropped_body(file, lines, pos)?;
        }
        return Ok(());
    }

    let candidates = super::word_gate(file, "port", "Hecksagon", line_number)?;
    let row = super::body_gate(file, &candidates, &call.opener, line_number, "port")?;
    let args = super::argument_gate(file, row.word, "Hecksagon", &call.args, line_number)?;
    let port_name = super::positional_text(file, line_number, "port", &args, 1)?;

    let aggregate_name = receiver.rsplit("::").next().unwrap_or(receiver);
    let built = domain_port::parse_body(file, lines, pos, &port_name, Some(aggregate_name))?;

    // `Deploy::Tenant.port` inside the Hecks block names Deploy's aggregate, not Hecks's.
    let segments: Vec<&str> = receiver.split("::").collect();
    if let [.., domain, _] = segments.as_slice() {
        if !bluebook.name.is_empty() && *domain != bluebook.name {
            attached
                .foreign_ports
                .push(((*domain).to_string(), aggregate_name.to_string(), built));
            return Ok(());
        }
    }

    let found = bluebook
        .aggregates
        .iter_mut()
        .find(|a| a.name == aggregate_name);
    match found {
        Some(aggregate) => aggregate.ports.push(built),
        None if require_matching_aggregate => {
            return Err(Diagnostic::new(
                file,
                line_number,
                format!("{receiver} declares no such aggregate — a port needs one to belong to"),
            ));
        }
        // Resolve's accumulator has no aggregates; the body was gated, so there is nothing to
        // attach.
        None => {}
    }
    Ok(())
}

/// Skips a dropped adapter-bind's `do ... end` body, depth-tracked through the shape gate so
/// a malformed line inside still refuses.
fn skip_dropped_body(file: &str, lines: &[SourceLine], pos: &mut usize) -> ParseResult<()> {
    let mut depth = 1;
    while depth > 0 {
        let line = *lines.get(*pos).ok_or_else(|| {
            let last = lines.last().map_or(0, |l| l.number);
            Diagnostic::new(
                file,
                last,
                "unexpected end of file while skipping a dropped adapter-bind body",
            )
        })?;
        *pos += 1;

        if line.text == "end" {
            depth -= 1;
            continue;
        }

        if let LineShape::Call(call) = lex::classify(file, &line)? {
            if matches!(call.opener, Opener::DoBlock { .. }) {
                depth += 1;
            }
        }
    }
    Ok(())
}
