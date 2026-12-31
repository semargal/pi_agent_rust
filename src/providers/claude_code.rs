//! Turns of the bundled Claude Code provider.
//!
//! rpi starts the bridge (`node bridge.mjs`) itself. Through the extension
//! engine, the whole conversation and each partial answer would use its small
//! memory. The extension only registers the models.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::PathBuf;
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures::channel::mpsc;
use futures::stream::Stream;
use futures::{SinkExt as _, StreamExt as _};
use serde::Deserialize;
use serde_json::Value;

use super::ExtensionStreamSimpleProvider;
use crate::error::{Error, Result};
use crate::model::{AssistantMessage, ContentBlock, StopReason, StreamEvent, ToolCall};
use crate::provider::{Context, Model, Provider, StreamOptions};
use crate::tools::{
    ProcessCleanupMode, ProcessGuard, isolate_command_process_group,
    spawn_command_with_job_discipline, terminate_process_group_tree,
};

/// The base URL that only the bundled extension registers.
pub(super) const BASE_URL: &str = "process://claude-code/bundled";

const MAX_LINE_BYTES: u64 = 64 * 1024 * 1024;
const ERROR_TAIL_BYTES: usize = 600;
/// The bridge needs this time to stop `claude`, which has its own group.
const STOP_GRACE: Duration = Duration::from_secs(4);
const POLL: Duration = Duration::from_millis(20);

pub(super) struct ClaudeCodeProvider {
    model: Model,
    bridge: PathBuf,
}

impl ClaudeCodeProvider {
    pub(super) const fn new(model: Model, bridge: PathBuf) -> Self {
        Self { model, bridge }
    }

    fn error(&self, message: &str) -> Error {
        Error::provider(&self.model.provider, message)
    }
}

/// One line of the bridge. It holds no partial message.
#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum Line {
    Start,
    TextStart {
        content_index: usize,
    },
    TextDelta {
        content_index: usize,
        delta: String,
    },
    TextEnd {
        content_index: usize,
        content: String,
    },
    ThinkingStart {
        content_index: usize,
    },
    ThinkingDelta {
        content_index: usize,
        delta: String,
    },
    ThinkingEnd {
        content_index: usize,
        content: String,
    },
    #[serde(rename = "toolcall_start")]
    ToolCallStart {
        content_index: usize,
        id: String,
        name: String,
    },
    #[serde(rename = "toolcall_delta")]
    ToolCallDelta {
        content_index: usize,
        delta: String,
    },
    #[serde(rename = "toolcall_end")]
    ToolCallEnd {
        content_index: usize,
        tool_call: ToolCall,
    },
    Done {
        reason: StopReason,
        message: AssistantMessage,
    },
    Error {
        reason: StopReason,
        error: AssistantMessage,
    },
}

impl Line {
    const fn is_last(&self) -> bool {
        matches!(self, Self::Done { .. } | Self::Error { .. })
    }

    fn into_event(self, model: &Model) -> StreamEvent {
        match self {
            Self::Start => {
                let mut partial = ExtensionStreamSimpleProvider::make_partial(
                    &model.id,
                    &model.provider,
                    &model.api,
                    "",
                );
                partial.content.clear();
                StreamEvent::Start { partial }
            }
            Self::TextStart { content_index } => StreamEvent::TextStart { content_index },
            Self::TextDelta {
                content_index,
                delta,
            } => StreamEvent::TextDelta {
                content_index,
                delta,
            },
            Self::TextEnd {
                content_index,
                content,
            } => StreamEvent::TextEnd {
                content_index,
                content,
            },
            Self::ThinkingStart { content_index } => StreamEvent::ThinkingStart { content_index },
            Self::ThinkingDelta {
                content_index,
                delta,
            } => StreamEvent::ThinkingDelta {
                content_index,
                delta,
            },
            Self::ThinkingEnd {
                content_index,
                content,
            } => StreamEvent::ThinkingEnd {
                content_index,
                content,
            },
            Self::ToolCallStart {
                content_index,
                id,
                name,
            } => StreamEvent::ToolCallStart {
                content_index,
                id,
                name,
            },
            Self::ToolCallDelta {
                content_index,
                delta,
            } => StreamEvent::ToolCallDelta {
                content_index,
                delta,
            },
            Self::ToolCallEnd {
                content_index,
                tool_call,
            } => StreamEvent::ToolCallEnd {
                content_index,
                tool_call,
            },
            Self::Done {
                mut reason,
                mut message,
            } => {
                // Some answers finish complete tool calls with `stop`.
                if reason == StopReason::Stop
                    && message
                        .content
                        .iter()
                        .any(|block| matches!(block, ContentBlock::ToolCall(_)))
                {
                    reason = StopReason::ToolUse;
                    message.stop_reason = reason;
                }
                StreamEvent::Done { reason, message }
            }
            Self::Error { reason, error } => StreamEvent::Error { reason, error },
        }
    }
}

/// Stops the bridge when the turn is over or dropped.
struct Bridge {
    child: Option<ProcessGuard>,
    pid: u32,
}

impl Drop for Bridge {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        if matches!(child.try_wait_child(), Ok(Some(_))) {
            return;
        }
        let pid = self.pid;
        // If no thread starts, the guard kills the process at once.
        let _ = std::thread::Builder::new()
            .name("pi-claude-stop".to_string())
            .spawn(move || {
                terminate_process_group_tree(Some(pid));
                let end = Instant::now() + STOP_GRACE;
                while Instant::now() < end && matches!(child.try_wait_child(), Ok(None)) {
                    std::thread::sleep(POLL);
                }
            });
    }
}

#[async_trait]
impl Provider for ClaudeCodeProvider {
    #[allow(clippy::misnamed_getters)]
    fn name(&self) -> &str {
        &self.model.provider
    }

    fn api(&self) -> &str {
        &self.model.api
    }

    fn model_id(&self) -> &str {
        &self.model.id
    }

    async fn stream(
        &self,
        context: &Context<'_>,
        options: &StreamOptions,
    ) -> Result<Pin<Box<dyn Stream<Item = Result<StreamEvent>> + Send>>> {
        let options = ExtensionStreamSimpleProvider::build_js_options(options);
        let request = serde_json::to_vec(&serde_json::json!({
            "id": &self.model.id,
            "context": ExtensionStreamSimpleProvider::build_js_context(context),
            "reasoning": options.get("reasoning").and_then(Value::as_str).unwrap_or("off"),
        }))
        .map_err(|err| self.error(&err.to_string()))?;

        let mut command = Command::new("node");
        command
            .arg(&self.bridge)
            .arg("turn-lean")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        isolate_command_process_group(&mut command);
        let child = spawn_command_with_job_discipline(&mut command)
            .map_err(|err| self.error(&format!("`node` did not start: {err}")))?;
        let pid = child.id();
        let mut child = ProcessGuard::new(child, ProcessCleanupMode::ProcessGroupTree);
        let (Some(mut stdin), Some(stdout), Some(mut stderr)) =
            (child.take_stdin(), child.take_stdout(), child.take_stderr())
        else {
            return Err(self.error("the bridge has no pipes"));
        };
        let bridge = Bridge {
            child: Some(child),
            pid,
        };

        let thread = |name: &str| std::thread::Builder::new().name(name.to_string());
        // The bridge says on stderr or in an event why it did not read all.
        thread("pi-claude-input")
            .spawn(move || {
                let _ = stdin.write_all(&request);
            })
            .map_err(|err| self.error(&err.to_string()))?;
        let tail = Arc::new(Mutex::new(Vec::new()));
        let errors = Arc::clone(&tail);
        let error_reader = thread("pi-claude-errors")
            .spawn(move || {
                let mut chunk = [0; 4096];
                while let Ok(count @ 1..) = stderr.read(&mut chunk) {
                    let mut tail = errors.lock().unwrap_or_else(PoisonError::into_inner);
                    tail.extend_from_slice(&chunk[..count]);
                    let extra = tail.len().saturating_sub(ERROR_TAIL_BYTES);
                    tail.drain(..extra);
                }
            })
            .map_err(|err| self.error(&err.to_string()))?;

        let model = self.model.clone();
        let (mut sender, receiver) = mpsc::channel(256);
        thread("pi-claude-output")
            .spawn(move || {
                let mut output = BufReader::new(stdout);
                let mut line = Vec::new();
                let fail = |message: &str| Err(Error::provider(&model.provider, message));
                let last = loop {
                    line.clear();
                    let read = (&mut output)
                        .take(MAX_LINE_BYTES)
                        .read_until(b'\n', &mut line);
                    if read.is_err() || line.last() != Some(&b'\n') {
                        let _ = error_reader.join();
                        let tail = tail.lock().unwrap_or_else(PoisonError::into_inner).clone();
                        let tail = String::from_utf8_lossy(&tail);
                        break fail(match tail.trim() {
                            "" => "the Claude Code bridge ended without an answer",
                            reason => reason,
                        });
                    }
                    let Ok(line) = serde_json::from_slice::<Line>(&line) else {
                        // The line can hold private text: do not show it.
                        break fail("invalid event from the Claude Code bridge");
                    };
                    let is_last = line.is_last();
                    let event = Ok(line.into_event(&model));
                    if is_last {
                        break event;
                    }
                    if futures::executor::block_on(sender.send(event)).is_err() {
                        return;
                    }
                };
                let _ = futures::executor::block_on(sender.send(last));
            })
            .map_err(|err| self.error(&err.to_string()))?;

        Ok(Box::pin(receiver.map(move |event| {
            // The bridge lives as long as this stream.
            let _ = &bridge;
            event
        })))
    }
}

#[cfg(all(test, unix))]
mod tests;
