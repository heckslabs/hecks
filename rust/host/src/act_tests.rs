//! The action adapters (`rust/adapters/{slack,twilio,hubspot}`, world `act-adapter`) run in the
//! real component runner against a fake provider: each test checks the one request an action
//! makes and what the adapter makes of the provider's answer, with no network.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use rust_host_core::component_act;
use rust_host_core::component_imports::{Call, Imports, Refusal, Reply};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// A provider that answers every request with one reply and keeps the requests it was asked.
struct FakeProvider {
    secrets: Vec<(&'static str, &'static str)>,
    status: u16,
    answer: Value,
    asked: Mutex<Vec<Call>>,
}

impl FakeProvider {
    fn new(secrets: Vec<(&'static str, &'static str)>, status: u16, answer: Value) -> Arc<Self> {
        Arc::new(Self {
            secrets,
            status,
            answer,
            asked: Mutex::new(Vec::new()),
        })
    }

    fn only_call(&self) -> Call {
        let asked = self.asked.lock().unwrap();
        assert_eq!(asked.len(), 1, "expected one request, got {asked:#?}");
        asked[0].clone()
    }
}

impl Imports for FakeProvider {
    fn secret(&self, name: &str) -> Result<Option<String>, Refusal> {
        Ok(self
            .secrets
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| (*v).to_string()))
    }

    fn request(&self, call: Call) -> Result<Reply, Refusal> {
        self.asked.lock().unwrap().push(call);
        Ok(Reply {
            status: self.status,
            headers: Vec::new(),
            body: self.answer.to_string().into_bytes(),
        })
    }
}

/// The committed component of the adapter `name`, beside its `.adapter` file.
fn module(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../lib/hecks/adapters/driven/{name}/{name}.wasm"
    ))
}

fn act(
    name: &str,
    provider: &Arc<FakeProvider>,
    action: &str,
    input: &Value,
) -> Result<Value, String> {
    let imports: Arc<dyn Imports> = provider.clone();
    let out = component_act::act(&module(name), imports, action, &input.to_string()).unwrap()?;
    Ok(serde_json::from_str(&out).unwrap())
}

fn header<'a>(call: &'a Call, name: &str) -> &'a str {
    call.headers
        .iter()
        .find(|(k, _)| k == name)
        .map_or("", |(_, v)| v.as_str())
}

#[test]
fn slack_posts_a_message_as_the_bot() {
    let slack = FakeProvider::new(
        vec![("SLACK_BOT_TOKEN", "xoxb-1")],
        200,
        json!({"ok": true, "channel": "C1", "ts": "1.2"}),
    );
    let answer = act(
        "slack",
        &slack,
        "post_message",
        &json!({"channel": "C1", "text": "hi"}),
    );
    let call = slack.only_call();
    let sent: Value = serde_json::from_slice(&call.body).unwrap();
    assert_eq!(
        (
            answer,
            call.url.as_str(),
            header(&call, "authorization"),
            sent
        ),
        (
            Ok(json!({"channel": "C1", "ts": "1.2"})),
            "https://slack.com/api/chat.postMessage",
            "Bearer xoxb-1",
            json!({"channel": "C1", "text": "hi"})
        )
    );
}

#[test]
fn slack_names_the_code_it_refused_with() {
    let slack = FakeProvider::new(
        vec![("SLACK_BOT_TOKEN", "x")],
        200,
        json!({"ok": false, "error": "channel_not_found"}),
    );
    let answer = act(
        "slack",
        &slack,
        "post_message",
        &json!({"channel": "C9", "text": "hi"}),
    );
    assert_eq!(
        answer,
        Err("slack refused chat.postMessage: channel_not_found".to_string())
    );
}

#[test]
fn twilio_sends_a_text_with_basic_auth_and_a_form() {
    let twilio = FakeProvider::new(
        vec![("TWILIO_ACCOUNT_SID", "AC1"), ("TWILIO_AUTH_TOKEN", "t")],
        201,
        json!({"sid": "SM1", "status": "queued"}),
    );
    let answer = act(
        "twilio",
        &twilio,
        "send_sms",
        &json!({"to": "+15005550006", "from": "+15005550006", "body": "Due soon"}),
    );
    let call = twilio.only_call();
    assert_eq!(
        (
            answer,
            call.url.as_str(),
            header(&call, "authorization"),
            String::from_utf8(call.body.clone()).unwrap()
        ),
        (
            Ok(json!({"sid": "SM1", "status": "queued"})),
            "https://api.twilio.com/2010-04-01/Accounts/AC1/Messages.json",
            "Basic QUMxOnQ=",
            "To=%2B15005550006&From=%2B15005550006&Body=Due+soon".to_string()
        )
    );
}

#[test]
fn twilio_passes_on_the_reason_it_refused() {
    let twilio = FakeProvider::new(
        vec![("TWILIO_ACCOUNT_SID", "AC1"), ("TWILIO_AUTH_TOKEN", "t")],
        400,
        json!({"message": "The 'To' number is not valid."}),
    );
    let answer = act(
        "twilio",
        &twilio,
        "send_sms",
        &json!({"to": "1", "from": "2", "body": "x"}),
    );
    assert_eq!(
        answer,
        Err("twilio refused: The 'To' number is not valid.".to_string())
    );
}

#[test]
fn hubspot_lists_contacts_flattened_to_their_properties() {
    let records = json!({"results": [{"id": "7", "properties": {"email": "a@b.co", "firstname": "Ada", "hs_object_id": "7"}}]});
    let hubspot = FakeProvider::new(vec![("HUBSPOT_ACCESS_TOKEN", "pat")], 200, records);
    let answer = act("hubspot", &hubspot, "list_contacts", &json!({"limit": 5}));
    let call = hubspot.only_call();
    assert_eq!(
        (answer, call.url.as_str()),
        (
            Ok(json!([{"id": "7", "email": "a@b.co", "firstname": "Ada"}])),
            "https://api.hubapi.com/crm/v3/objects/contacts?limit=5&properties=email,firstname,lastname"
        )
    );
}

#[test]
fn an_action_without_its_key_is_refused_before_any_request() {
    let hubspot = FakeProvider::new(Vec::new(), 200, json!({}));
    let answer = act("hubspot", &hubspot, "list_deals", &json!({}));
    assert_eq!(
        (answer, hubspot.asked.lock().unwrap().len()),
        (Err("HUBSPOT_ACCESS_TOKEN is not set".to_string()), 0)
    );
}

#[test]
fn a_missing_field_is_refused_by_name() {
    let slack = FakeProvider::new(vec![("SLACK_BOT_TOKEN", "x")], 200, json!({"ok": true}));
    assert_eq!(
        act("slack", &slack, "post_message", &json!({"channel": "C1"})),
        Err("needs \"text\"".to_string())
    );
}
