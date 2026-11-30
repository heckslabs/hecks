//! Reads and writes HubSpot CRM records through its v3 API from inside a Wasm component, as a
//! private app the account created. The host lends it the app's token (`secrets`) and the request
//! (`http-out`).
//!
//! Actions: `list_contacts` `{limit?}` and `list_deals` `{limit?}` answer `[{id, ..properties}]`;
//! `create_contact` `{email, firstname?, lastname?}` answers `{id}`; `who_am_i` `{}` answers
//! `{portal}`, which checks the token without touching a record.

wit_bindgen::generate!({
    path: "../../host/wit",
    world: "act-adapter",
});

use hecks::adapters::{http_out, secrets};
use serde_json::{json, Map, Value};

/// The secret the private app's token is read from.
const TOKEN: &str = "HUBSPOT_ACCESS_TOKEN";
/// HubSpot's API.
const API: &str = "https://api.hubapi.com";
/// How long one request may take before the host gives up on it.
const TIMEOUT_MS: u32 = 15_000;
/// The most records one list asks for, HubSpot's own page cap.
const MOST: u64 = 100;

struct HubSpot;

impl Guest for HubSpot {
    fn act(action: String, input: String) -> Result<String, String> {
        let input: Value = serde_json::from_str(&input).map_err(|e| format!("input: {e}"))?;
        let token = token()?;
        let answer = match action.as_str() {
            "list_contacts" => list(&token, "contacts", "email,firstname,lastname", &input)?,
            "list_deals" => list(
                &token,
                "deals",
                "dealname,amount,dealstage,closedate",
                &input,
            )?,
            "create_contact" => create_contact(&token, &input)?,
            "who_am_i" => who_am_i(&token)?,
            other => return Err(format!("hubspot has no action {other:?}")),
        };
        Ok(answer.to_string())
    }
}

export!(HubSpot);

/// One page of `object` records with `properties`, each flattened to `{id, ..properties}`.
fn list(token: &str, object: &str, properties: &str, input: &Value) -> Result<Value, String> {
    let limit = input["limit"].as_u64().unwrap_or(20).clamp(1, MOST);
    let path = format!("/crm/v3/objects/{object}?limit={limit}&properties={properties}");
    let answer = call(token, "GET", &path, None)?;
    let rows = answer["results"].as_array().cloned().unwrap_or_default();
    Ok(Value::Array(rows.iter().map(flatten).collect()))
}

fn flatten(record: &Value) -> Value {
    let mut row = Map::new();
    row.insert("id".to_string(), record["id"].clone());
    if let Some(properties) = record["properties"].as_object() {
        for (name, value) in properties {
            if !matches!(
                name.as_str(),
                "hs_object_id" | "createdate" | "lastmodifieddate"
            ) {
                row.insert(name.clone(), value.clone());
            }
        }
    }
    Value::Object(row)
}

fn create_contact(token: &str, input: &Value) -> Result<Value, String> {
    let email = input["email"]
        .as_str()
        .filter(|e| !e.is_empty())
        .ok_or("needs \"email\"")?;
    let mut properties = json!({ "email": email });
    for key in ["firstname", "lastname"] {
        if let Some(value) = input[key].as_str() {
            properties[key] = json!(value);
        }
    }
    let body = json!({ "properties": properties });
    let answer = call(token, "POST", "/crm/v3/objects/contacts", Some(&body))?;
    Ok(json!({ "id": answer["id"] }))
}

fn who_am_i(token: &str) -> Result<Value, String> {
    let answer = call(token, "GET", "/account-info/v3/details", None)?;
    Ok(json!({ "portal": answer["portalId"] }))
}

/// The private app token the host's grant lends, or why there is none.
fn token() -> Result<String, String> {
    match secrets::get(TOKEN) {
        Ok(Some(key)) if !key.is_empty() => Ok(key),
        Ok(_) => Err(format!("{TOKEN} is not set")),
        Err(secrets::Refusal::Undeclared(name)) => Err(format!("secret {name} is not granted")),
        Err(secrets::Refusal::Failed(why)) => Err(why),
    }
}

/// Calls the API at `path`. HubSpot answers an error with a JSON `message`.
fn call(token: &str, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
    let request = http_out::Call {
        method: method.to_string(),
        url: format!("{API}{path}"),
        headers: vec![
            ("authorization".to_string(), format!("Bearer {token}")),
            ("content-type".to_string(), "application/json".to_string()),
        ],
        body: body.map(|b| b.to_string().into_bytes()).unwrap_or_default(),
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
    Err(format!("hubspot refused: {reason}"))
}

fn unreachable(refusal: http_out::Refusal) -> String {
    match refusal {
        http_out::Refusal::Undeclared(host) => {
            format!("hubspot unreachable: {host} is not granted")
        }
        http_out::Refusal::Failed(why) => format!("hubspot unreachable: {why}"),
    }
}
