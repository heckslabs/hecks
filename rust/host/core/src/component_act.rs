// Calls an action adapter compiled to a component (world `act-adapter` in `rust/host/wit`): one
// named action with a JSON input in, a JSON answer or a reason out. The component reaches its
// provider only through the imports the caller's `Imports` grants; this file holds the binding
// and the limits of one action.

use crate::component_imports::Imports;
use crate::component_runner::run_with;
use crate::wasm_runner::Limits;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

mod wit {
    wasmtime::component::bindgen!({
        path: "../wit",
        world: "act-adapter",
        with: {
            "hecks:adapters/clock": crate::component_imports::wit::hecks::adapters::clock,
            "hecks:adapters/secrets": crate::component_imports::wit::hecks::adapters::secrets,
            "hecks:adapters/http-out": crate::component_imports::wit::hecks::adapters::http_out,
        },
    });
}

/// What one action may spend: a few requests at their timeout and the waits between them, with
/// room for a provider's list answer.
pub const ACT_LIMITS: Limits = Limits {
    deadline: Duration::from_secs(90),
    memory_bytes: 64 * 1024 * 1024,
    output_bytes: 1024 * 1024,
};

/// Runs `action` with `input` (a JSON object as text) in the component at `path`, with `imports`
/// answering what it asks of the host. The outer `Err` is the run's own failure (no such
/// component, a trap, a passed cap); the inner one is the provider's or the adapter's refusal.
pub fn act(
    path: &Path,
    imports: Arc<dyn Imports>,
    action: &str,
    input: &str,
) -> anyhow::Result<Result<String, String>> {
    run_with(ACT_LIMITS, path, imports, |store, instance| {
        let adapter = wit::ActAdapter::new(&mut *store, instance)?;
        Ok(adapter.call_act(&mut *store, action, input)?)
    })
}
