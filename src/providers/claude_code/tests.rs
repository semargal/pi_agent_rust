use std::path::Path;

use asupersync::runtime::RuntimeBuilder;

use super::*;
use crate::model::{Message, UserContent, UserMessage};
use crate::provider::{InputType, ModelCost};

const DONE: &str = r#"const usage={input:1,output:1,cacheRead:0,cacheWrite:0,totalTokens:2,cost:{input:0,output:0,cacheRead:0,cacheWrite:0,total:0}};
const done=(content,reason="stop")=>console.log(JSON.stringify({type:"done",reason,message:{content,api:"a",provider:"claude-code",model:"m",usage,stopReason:reason,timestamp:1}}));
"#;

/// A provider whose bridge is this script, or `None` without `node`.
fn provider(dir: &Path, script: &str) -> Option<ClaudeCodeProvider> {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("Skipping: node not available");
        return None;
    }
    let bridge = dir.join("bridge.mjs");
    std::fs::write(
        &bridge,
        format!("import fs from \"node:fs\";\n{DONE}{script}"),
    )
    .expect("bridge");
    let model = Model {
        id: "m".to_string(),
        name: "M".to_string(),
        api: "a".to_string(),
        provider: "claude-code".to_string(),
        base_url: BASE_URL.to_string(),
        reasoning: true,
        input: vec![InputType::Text],
        cost: ModelCost::default(),
        context_window: 1_000_000,
        max_tokens: 128_000,
        headers: std::collections::HashMap::new(),
    };
    Some(ClaudeCodeProvider::new(model, bridge))
}

fn context(text: &str) -> Context<'static> {
    Context {
        messages: vec![Message::User(UserMessage {
            content: UserContent::Text(text.to_string()),
            timestamp: 1,
        })]
        .into(),
        ..Context::default()
    }
}

fn run<T>(future: impl Future<Output = T>) -> T {
    RuntimeBuilder::current_thread()
        .build()
        .expect("runtime")
        .block_on(future)
}

fn events(provider: &ClaudeCodeProvider, text: &str) -> Vec<Result<StreamEvent>> {
    run(async {
        provider
            .stream(&context(text), &StreamOptions::default())
            .await
            .expect("stream")
            .collect()
            .await
    })
}

#[test]
fn a_long_conversation_and_a_long_answer_pass() {
    let dir = tempfile::tempdir().expect("tempdir");
    let Some(provider) = provider(
        dir.path(),
        r#"const request=JSON.parse(fs.readFileSync(0,"utf8"));
const n=request.context.messages[0].content.length;
console.log('{"type":"start"}\n{"type":"text_start","contentIndex":0}');
for(let i=0;i<20000;i++) console.log('{"type":"text_delta","contentIndex":0,"delta":"0123456789"}');
done([{type:"text",text:String(n)}]);"#,
    ) else {
        return;
    };
    let start = Instant::now();
    let events = events(&provider, &"❯".repeat(3_000_000));
    assert_eq!(events.len(), 20_003);
    let Some(Ok(StreamEvent::Done { message, .. })) = events.last() else {
        panic!("last event: {:?}", events.last());
    };
    let ContentBlock::Text(text) = &message.content[0] else {
        panic!("text expected");
    };
    assert_eq!(text.text, "3000000");
    assert!(start.elapsed() < Duration::from_secs(30));
}

#[test]
fn a_character_split_between_two_writes_stays_whole() {
    let dir = tempfile::tempdir().expect("tempdir");
    let Some(provider) = provider(
        dir.path(),
        r#"const line=Buffer.from('{"type":"text_delta","contentIndex":0,"delta":"❯"}\n');
const cut=line.indexOf(0xe2)+1;
fs.writeSync(1,line.subarray(0,cut));
setTimeout(()=>{fs.writeSync(1,line.subarray(cut));done([]);},100);"#,
    ) else {
        return;
    };
    let events = events(&provider, "hi");
    assert!(
        matches!(&events[0], Ok(StreamEvent::TextDelta { delta, .. }) if delta == "❯"),
        "{events:?}"
    );
}

#[test]
fn complete_tool_calls_are_run_also_after_stop() {
    let dir = tempfile::tempdir().expect("tempdir");
    let Some(provider) = provider(
        dir.path(),
        r#"const call={type:"toolCall",id:"t1",name:"read",arguments:{path:"a"}};
console.log('{"type":"toolcall_start","contentIndex":0,"id":"t1","name":"read"}');
console.log(JSON.stringify({type:"toolcall_end",contentIndex:0,toolCall:call}));
done([call]);"#,
    ) else {
        return;
    };
    let events = events(&provider, "hi");
    assert!(
        matches!(&events[0], Ok(StreamEvent::ToolCallStart { id, name, .. }) if id == "t1" && name == "read"),
        "{events:?}"
    );
    assert!(
        matches!(
            events.last(),
            Some(Ok(StreamEvent::Done {
                reason: StopReason::ToolUse,
                ..
            }))
        ),
        "{events:?}"
    );
}

#[test]
fn a_bridge_that_ends_early_says_why() {
    let dir = tempfile::tempdir().expect("tempdir");
    let Some(provider) = provider(
        dir.path(),
        r#"console.error("claude is not logged in");process.exit(2);"#,
    ) else {
        return;
    };
    let events = events(&provider, "hi");
    assert_eq!(events.len(), 1);
    let error = events[0].as_ref().expect_err("error").to_string();
    assert!(error.contains("claude is not logged in"), "{error}");
}

#[test]
fn a_broken_line_ends_the_turn_and_stays_private() {
    let dir = tempfile::tempdir().expect("tempdir");
    let Some(provider) = provider(
        dir.path(),
        r#"console.log("secret text");setTimeout(()=>{},60000);"#,
    ) else {
        return;
    };
    let events = events(&provider, "hi");
    assert_eq!(events.len(), 1);
    let error = events[0].as_ref().expect_err("error").to_string();
    assert!(error.contains("invalid event"), "{error}");
    assert!(!error.contains("secret"), "{error}");
}

#[test]
fn a_dropped_turn_stops_the_bridge() {
    let dir = tempfile::tempdir().expect("tempdir");
    let Some(provider) = provider(
        dir.path(),
        r#"const dir=new URL(".",import.meta.url);
process.once("SIGTERM",()=>{fs.writeFileSync(new URL("stopped",dir),"");process.exit(143);});
console.log('{"type":"start"}');setInterval(()=>{},1000);"#,
    ) else {
        return;
    };
    run(async {
        let mut stream = provider
            .stream(&context("hi"), &StreamOptions::default())
            .await
            .expect("stream");
        assert!(matches!(
            stream.next().await,
            Some(Ok(StreamEvent::Start { .. }))
        ));
    });
    let end = Instant::now() + Duration::from_secs(10);
    while !dir.path().join("stopped").exists() {
        assert!(Instant::now() < end, "the bridge still runs");
        std::thread::sleep(POLL);
    }
}
