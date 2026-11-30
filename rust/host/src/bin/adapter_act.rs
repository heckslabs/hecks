//! Runs one action of an action adapter (world `act-adapter`) from the command line, with the
//! grant its `.adapter` file declares: the caller names the module, the secret names and the
//! hosts, and the host answers only those. Keys come from the process's environment, as a
//! deploy's do; this binary never prints one.

use rust_host::grants::Grants;
use rust_host_core::component_act;
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

// Usage: `adapter_act < {"module": "slack.wasm", "secrets": ["SLACK_BOT_TOKEN"],
//   "hosts": ["slack.com"], "action": "post_message", "input": {..}}`.
// Prints `{"ok": true, "answer": <json>}` or `{"ok": false, "error": ".."}`.
fn main() -> anyhow::Result<()> {
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text)?;
    let request: Value = serde_json::from_str(&text)?;
    println!("{}", answer(&request));
    Ok(())
}

fn answer(request: &Value) -> Value {
    let field = |key: &str| request[key].as_str().unwrap_or_default();
    let grant = Grants::new(strings(&request["secrets"]), strings(&request["hosts"]));
    let input = request.get("input").cloned().unwrap_or_else(|| json!({}));
    let ran = component_act::act(
        Path::new(field("module")),
        Arc::new(grant),
        field("action"),
        &input.to_string(),
    );
    match ran {
        Ok(Ok(out)) => {
            json!({ "ok": true, "answer": serde_json::from_str::<Value>(&out).unwrap_or(Value::String(out)) })
        }
        Ok(Err(reason)) => json!({ "ok": false, "error": reason }),
        Err(err) => json!({ "ok": false, "error": format!("the component failed: {err}") }),
    }
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(String::from))
        .collect()
}
