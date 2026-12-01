//! The Ruby form of a saga, for `render_ruby`: `saga "Name" do … end` with its matching key, its
//! start and end events and one `transition` a step, each dispatch carrying its undo.

// reason: a few lines of text built a line at a time.
#![allow(clippy::format_push_string)]

use crate::ir;
use crate::render_ruby::{ruby_symbol, string};

/// `saga "Name" do … end`, or the name of what in it the Ruby form here cannot spell.
pub fn saga_text(out: &mut String, saga: &ir::Saga) -> Result<(), String> {
    let refused = |what: &str| {
        format!(
            "the Ruby renderer has no spelling for {what} in saga {}",
            saga.name
        )
    };
    if !saga.resumes.is_empty() {
        return Err(refused("resumes"));
    }
    if saga.states != crate::parse::saga::derived_states(&saga.handlers) {
        return Err(refused("states that are not the ones its steps name"));
    }
    out.push_str(&format!("\n  saga {} do\n", string(&saga.name)));
    out.push_str(&format!(
        "    correlates_by {}\n",
        ruby_symbol(&saga.correlates_by)
    ));
    if let Some(event) = &saga.starts_on {
        out.push_str(&format!("    starts_on {}\n", string(event)));
    }
    for event in &saga.endings {
        out.push_str(&format!("    ends_on {}\n", string(event)));
    }
    for handler in &saga.handlers {
        let event = if handler.event_type == "refused" {
            ":refused".to_string()
        } else {
            string(&handler.event_type)
        };
        out.push_str(&format!(
            "\n    transition {event} => {}, from: {} do\n",
            string(&handler.to_state),
            string(&handler.from_state)
        ));
        for dispatch in &handler.dispatches {
            dispatch_text(out, dispatch, &refused)?;
        }
        out.push_str("    end\n");
    }
    out.push_str("  end\n");
    Ok(())
}

/// One `dispatch Owner::Command, with: { … }`, with a `compensates` block when it has an undo.
fn dispatch_text(
    out: &mut String,
    dispatch: &ir::DispatchSpec,
    refused: &dyn Fn(&str) -> String,
) -> Result<(), String> {
    let head = format!("      dispatch {}", call(dispatch, refused)?);
    match &dispatch.compensates {
        None => out.push_str(&format!("{head}\n")),
        Some(undo) => {
            if undo.compensates.is_some() {
                return Err(refused("an undo that is itself undone"));
            }
            out.push_str(&format!("{head} do\n"));
            out.push_str(&format!("        compensates {}\n", call(undo, refused)?));
            out.push_str("      end\n");
        }
    }
    Ok(())
}

/// `Owner::Command, with: { key: value }`: the values are kept as the IR spells them.
fn call(dispatch: &ir::DispatchSpec, refused: &dyn Fn(&str) -> String) -> Result<String, String> {
    if !dispatch.command_name.contains('.') {
        return Err(refused("a command with no aggregate"));
    }
    let command = dispatch.command_name.replace('.', "::");
    if dispatch.with_spec.is_empty() {
        return Ok(command);
    }
    let pairs: Vec<String> = dispatch
        .with_spec
        .iter()
        .map(|(key, value)| format!("{key}: {value}"))
        .collect();
    Ok(format!("{command}, with: {{ {} }}", pairs.join(", ")))
}
