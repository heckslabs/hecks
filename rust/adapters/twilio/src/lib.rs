//! Sends text messages through Twilio's REST API from inside a Wasm component. The host lends it
//! the account SID and auth token (`secrets`) and the request (`http-out`). Twilio's test
//! credentials work here unchanged: they answer as Twilio would and send nothing.
//!
//! Actions: `send_sms` `{to, from, body}` answers `{sid, status}`; `check_account` `{}` answers
//! `{name, status}`, which checks the credentials without sending anything.

wit_bindgen::generate!({
    path: "../../host/wit",
    world: "act-adapter",
});

mod encode;

use hecks::adapters::{http_out, secrets};
use serde_json::{json, Value};

/// The secret the account SID is read from.
const SID: &str = "TWILIO_ACCOUNT_SID";
/// The secret the auth token is read from.
const TOKEN: &str = "TWILIO_AUTH_TOKEN";
/// Twilio's REST API for accounts.
const API: &str = "https://api.twilio.com/2010-04-01/Accounts";
/// How long one request may take before the host gives up on it.
const TIMEOUT_MS: u32 = 15_000;

struct Twilio;

impl Guest for Twilio {
    fn act(action: String, input: String) -> Result<String, String> {
        let input: Value = serde_json::from_str(&input).map_err(|e| format!("input: {e}"))?;
        let account = Account {
            sid: secret(SID)?,
            token: secret(TOKEN)?,
        };
        let answer = match action.as_str() {
            "send_sms" => send_sms(&account, &input)?,
            "check_account" => check_account(&account)?,
            other => return Err(format!("twilio has no action {other:?}")),
        };
        Ok(answer.to_string())
    }
}

export!(Twilio);

/// The credentials one call is made with.
struct Account {
    sid: String,
    token: String,
}

fn send_sms(account: &Account, input: &Value) -> Result<Value, String> {
    let form = encode::form(&[
        ("To", text(input, "to")?),
        ("From", text(input, "from")?),
        ("Body", text(input, "body")?),
    ]);
    let answer = call(account, "POST", "/Messages.json", form.into_bytes())?;
    Ok(json!({ "sid": answer["sid"], "status": answer["status"] }))
}

fn check_account(account: &Account) -> Result<Value, String> {
    let answer = call(account, "GET", ".json", Vec::new())?;
    Ok(json!({ "name": answer["friendly_name"], "status": answer["status"] }))
}

/// A required string field of the input, or the reason naming it.
fn text<'a>(input: &'a Value, key: &str) -> Result<&'a str, String> {
    input[key]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("needs {key:?}"))
}

/// A secret the host's grant lends, or why there is none.
fn secret(name: &str) -> Result<String, String> {
    match secrets::get(name) {
        Ok(Some(value)) if !value.is_empty() => Ok(value),
        Ok(_) => Err(format!("{name} is not set")),
        Err(secrets::Refusal::Undeclared(asked)) => Err(format!("secret {asked} is not granted")),
        Err(secrets::Refusal::Failed(why)) => Err(why),
    }
}

/// Calls the account's resource at `path`. Twilio answers an error with a JSON `message`.
fn call(account: &Account, method: &str, path: &str, body: Vec<u8>) -> Result<Value, String> {
    let basic = encode::base64(format!("{}:{}", account.sid, account.token).as_bytes());
    let request = http_out::Call {
        method: method.to_string(),
        url: format!("{API}/{}{path}", account.sid),
        headers: vec![
            ("authorization".to_string(), format!("Basic {basic}")),
            (
                "content-type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            ),
        ],
        body,
        timeout_ms: TIMEOUT_MS,
    };
    let reply = http_out::request(&request).map_err(unreachable)?;
    let answer: Value = serde_json::from_slice(&reply.body).unwrap_or(Value::Null);
    if (200..300).contains(&reply.status) {
        return Ok(answer);
    }
    let reason = answer["message"]
        .as_str()
        .map_or_else(|| format!("status {}", reply.status), String::from);
    Err(format!("twilio refused: {reason}"))
}

fn unreachable(refusal: http_out::Refusal) -> String {
    match refusal {
        http_out::Refusal::Undeclared(host) => format!("twilio unreachable: {host} is not granted"),
        http_out::Refusal::Failed(why) => format!("twilio unreachable: {why}"),
    }
}
