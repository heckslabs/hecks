//! A session opened for a role is started as that role's agent, so the project's guard hook
//! judges its Bash calls, and a role with no role file in the session's checkout is refused
//! rather than run unguarded.

// The helpers below fail the test that calls them, so they expect as a test does.
#![allow(clippy::expect_used)]

mod common;

use common::Served;
use hecks_harness::json::Value;
use std::fs;
use std::path::Path;

fn open_in(served: &mut Served, session: &str, role: &str, cwd: &Path) {
    served.op(&Value::object(vec![
        ("op", Value::text("open")),
        ("session", Value::text(session)),
        ("program", Value::text(common::BIN)),
        ("role", Value::text(role)),
        ("cwd", Value::text(cwd.display().to_string())),
    ]));
}

fn checkout(name: &str, roles: &[&str]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("harness-role-{name}-{}", std::process::id()));
    let agents = dir.join(".claude/agents");
    fs::create_dir_all(&agents).expect("a checkout is made");
    for role in roles {
        fs::write(agents.join(format!("{role}.md")), "You are a role.\n").expect("a role file");
    }
    dir
}

#[test]
fn a_role_with_no_role_file_in_the_checkout_is_refused_by_name() {
    let dir = checkout("missing", &[]);
    let mut served = Served::start();
    assert_eq!(served.next().str_at("tell"), Some("ready"));
    open_in(&mut served, "coder", "coder", &dir);
    let tell = served.next();
    assert_eq!(tell.str_at("tell"), Some("refused"));
    assert!(tell
        .str_at("reason")
        .unwrap_or_default()
        .contains("coder.md"));
    served.quit();
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_role_with_its_role_file_is_opened() {
    let dir = checkout("present", &["coder"]);
    let mut served = Served::start();
    assert_eq!(served.next().str_at("tell"), Some("ready"));
    open_in(&mut served, "coder", "coder", &dir);
    assert_eq!(served.next().str_at("tell"), Some("opened"));
    served.quit();
    let _ = fs::remove_dir_all(dir);
}
