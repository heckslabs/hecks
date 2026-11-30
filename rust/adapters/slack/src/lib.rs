//! Posts to Slack through its Web API from inside a Wasm component, as a bot the workspace
//! installed. The host lends it the bot token (`secrets`) and the request (`http-out`).
//!
//! Actions: `post_message` `{channel, text}` answers `{channel, ts}`; `who_am_i` `{}` answers
//! `{team, user}`, which checks the token without posting anything.

wit_bindgen::generate!({
    path: "../../host/wit",
    world: "act-adapter",
});

use hecks::adapters::{http_out, secrets};
use serde_json::{json, Value};

/// The secret the bot token is read from.
const TOKEN: &str = "SLACK_BOT_TOKEN";
/// Slack's Web API.
const API: &str = "https://slack.com/api";
/// How long one request may take before the host gives up on it.
const TIMEOUT_MS: u32 = 15_000;

struct Slack;

impl Guest for Slack {
    fn act(action: String, input: String) -> Result<String, String> {
        let input: Value = serde_json::from_str(&input).map_err(|e| format!("input: {e}"))?;
        let token = token()?;
        let answer = match action.as_str() {
            "post_message" => post_message(&token, &input)?,
            "who_am_i" => who_am_i(&token)?,
            other => return Err(format!("slack has no action {other:?}")),
        };
        Ok(answer.to_string())
    }
}

export!(Slack);

fn post_message(token: &str, input: &Value) -> Result<Value, String> {
    let channel = text(input, "channel")?;
    let message = text(input, "text")?;
    let body = json!({ "channel": channel, "text": message });
    let answer = call(token, "chat.postMessage", Some(&body))?;
    Ok(json!({ "channel": answer["channel"], "ts": answer["ts"] }))
}

fn who_am_i(token: &str) -> Result<Value, String> {
    let answer = call(token, "auth.test", None)?;
    Ok(json!({ "team": answer["team"], "user": answer["user"] }))
}

/// A required string field of the input, or the reason naming it.
fn text<'a>(input: &'a Value, key: &str) -> Result<&'a str, String> {
    input[key]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("needs {key:?}"))
}

/// The bot token the host's grant lends, or why there is none.
fn token() -> Result<String, String> {
    match secrets::get(TOKEN) {
        Ok(Some(key)) if !key.is_empty() => Ok(key),
        Ok(_) => Err(format!("{TOKEN} is not set")),
        Err(secrets::Refusal::Undeclared(name)) => Err(format!("secret {name} is not granted")),
        Err(secrets::Refusal::Failed(why)) => Err(why),
    }
}

/// Calls one Web API method. Slack answers 200 with `ok: false` and an `error` code when it
/// refuses, so the answer is read for `ok`, not only the status.
fn call(token: &str, method: &str, body: Option<&Value>) -> Result<Value, String> {
    let request = http_out::Call {
        method: "POST".to_string(),
        url: format!("{API}/{method}"),
        headers: vec![
            ("authorization".to_string(), format!("Bearer {token}")),
            (
                "content-type".to_string(),
                "application/json; charset=utf-8".to_string(),
            ),
        ],
        body: body.map(|b| b.to_string().into_bytes()).unwrap_or_default(),
        timeout_ms: TIMEOUT_MS,
    };
    let reply = http_out::request(&request).map_err(unreachable)?;
    let answer: Value = serde_json::from_slice(&reply.body).unwrap_or(Value::Null);
    if answer["ok"] == json!(true) {
        return Ok(answer);
    }
    let code = answer["error"]
        .as_str()
        .map_or_else(|| format!("status {}", reply.status), String::from);
    Err(format!("slack refused {method}: {code}"))
}

fn unreachable(refusal: http_out::Refusal) -> String {
    match refusal {
        http_out::Refusal::Undeclared(host) => format!("slack unreachable: {host} is not granted"),
        http_out::Refusal::Failed(why) => format!("slack unreachable: {why}"),
    }
}
