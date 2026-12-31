//! A turn of the program through the bundled Claude Code provider, with a fake
//! `claude`.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt as _;
use std::process::{Command, Stdio};

const FAKE_CLAUDE: &str = r#"#!/bin/sh
if [ "$1" = auth ]; then echo '{"loggedIn":true,"subscriptionType":"max"}'; exit; fi
head -n 1 > "$FAKE_CLAUDE_INPUT"
exit 1
"#;

/// The conversation is bigger than the 4 MB that rpi queues for a child process.
#[test]
fn a_long_conversation_reaches_claude() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("Skipping: node not available");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let path = |name: &str| dir.path().join(name);
    std::fs::write(path("claude"), FAKE_CLAUDE).expect("claude");
    std::fs::set_permissions(path("claude"), std::fs::Permissions::from_mode(0o755)).expect("mode");
    std::fs::write(
        path("settings.json"),
        r#"{"claude_code_provider":true,"hide_thinking_block":true}"#,
    )
    .expect("settings");

    let time = "2026-12-31T00:00:00.000Z";
    let session = [
        serde_json::json!({"type":"session","version":3,"id":"long","timestamp":time,"cwd":dir.path()}),
        serde_json::json!({"type":"message","id":"a1","parentId":null,"timestamp":time,
            "message":{"role":"user","content":"first question","timestamp":1}}),
        serde_json::json!({"type":"message","id":"a2","parentId":"a1","timestamp":time,
            "message":{"role":"assistant","content":[
                {"type":"thinking","thinking":"ok","thinkingSignature":"s".repeat(6_000_000)},
                {"type":"text","text":"answer ❯"}],
                "api":"claude-code-stream-json","provider":"claude-code","model":"claude-opus-5-5",
                "usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0,"totalTokens":2,
                    "cost":{"input":0.0,"output":0.0,"cacheRead":0.0,"cacheWrite":0.0,"total":0.0}},
                "stopReason":"stop","timestamp":2}}),
    ]
    .map(|line| line.to_string())
    .join("\n");
    std::fs::create_dir(path("saved")).expect("saved");
    std::fs::write(path("saved/long.jsonl"), session + "\n").expect("session");

    let output = Command::new(env!("CARGO_BIN_EXE_pi"))
        .current_dir(dir.path())
        .env("HOME", dir.path())
        .env("PI_CODING_AGENT_DIR", dir.path())
        .env("PI_CLAUDE_CODE_COMMAND", path("claude"))
        .env("FAKE_CLAUDE_INPUT", path("input"))
        .arg("--session")
        .arg(path("saved/long.jsonl"))
        .args([
            "--model",
            "claude-code/claude-opus-5-5",
            "-p",
            "next question",
        ])
        .stdin(Stdio::null())
        .output()
        .expect("run pi");
    // The bridge starts `claude` only after it has read the whole request.
    let input = std::fs::read_to_string(path("input")).unwrap_or_default();
    assert!(
        input.contains("first question"),
        "claude got {input:?}; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}
