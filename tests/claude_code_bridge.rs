//! The bridge of the bundled Claude Code provider, run by `node` with a fake
//! `claude` and no Pi install.
#![cfg(unix)]

use std::io::Write as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// Run the bridge from `dir`, as rpi does with its own copy.
fn run_bridge(dir: &Path, operation: &str, claude: &Path, input: &str) -> Option<Output> {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("Skipping: node not available");
        return None;
    }
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/claude_code");
    for name in ["bridge.mjs", "pi-claude-code.mjs", "inert-mcp.mjs"] {
        std::fs::copy(source.join(name), dir.join(name)).expect("copy");
    }
    let mut child = Command::new("node")
        .arg(dir.join("bridge.mjs"))
        .arg(operation)
        .env("HOME", dir)
        .env("PI_CLAUDE_CODE_COMMAND", claude)
        .env_remove("CLAUDE_CODE_MAX_OUTPUT_TOKENS")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start node");
    // The bridge may end before it reads the request.
    let _ = child
        .stdin
        .take()
        .expect("stdin")
        .write_all(input.as_bytes());
    Some(child.wait_with_output().expect("bridge"))
}

fn save_models(dir: &Path) {
    let rows = serde_json::json!([{
        "value": "haiku", "resolvedModel": "claude-haiku-5-5",
        "displayName": "Haiku", "description": "Fast",
    }]);
    std::fs::write(dir.join("models.json"), rows.to_string()).expect("models");
}

#[test]
fn a_turn_gives_claude_the_output_limit_of_the_model() {
    let dir = tempfile::tempdir().expect("tempdir");
    save_models(dir.path());
    let claude = dir.path().join("claude");
    let limit = dir.path().join("limit");
    std::fs::write(
        &claude,
        format!(
            "#!/bin/sh\nif [ \"$1\" = auth ]; then echo '{{\"loggedIn\":true,\"subscriptionType\":\"max\"}}'; exit; fi\nprintf %s \"$CLAUDE_CODE_MAX_OUTPUT_TOKENS\" > '{}'\necho 'broken ❯' >&2\nexit 1\n",
            limit.display()
        ),
    )
    .expect("claude");
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).expect("mode");
    let request = r#"{"id":"claude-haiku-5-5","context":{"messages":[{"role":"user","content":"hi","timestamp":0}]},"reasoning":"off"}"#;
    let Some(output) = run_bridge(dir.path(), "turn", &claude, request) else {
        return;
    };
    assert_eq!(
        std::fs::read_to_string(&limit).expect("claude ran with a limit"),
        "128000"
    );
    // rpi decodes each read alone, so no character may span two bytes.
    assert!(output.stdout.is_ascii());
    let last = String::from_utf8_lossy(&output.stdout);
    let last: serde_json::Value =
        serde_json::from_str(last.trim().lines().last().expect("event")).expect("json");
    assert_eq!(last["type"], "error");
}

#[test]
fn the_saved_model_list_needs_no_claude() {
    let dir = tempfile::tempdir().expect("tempdir");
    save_models(dir.path());
    let Some(output) = run_bridge(dir.path(), "catalog", Path::new("/nonexistent/claude"), "")
    else {
        return;
    };
    let models: serde_json::Value = serde_json::from_slice(&output.stdout).expect("models");
    assert_eq!(models.as_array().map(Vec::len), Some(1));
    assert_eq!(models[0]["id"], "claude-haiku-5-5");
}

#[test]
fn a_missing_claude_is_named() {
    let dir = tempfile::tempdir().expect("tempdir");
    let Some(output) = run_bridge(dir.path(), "catalog", Path::new("/nonexistent/claude"), "")
    else {
        return;
    };
    assert!(!output.status.success());
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(errors.contains("Claude Code is not installed"), "{errors}");
}
