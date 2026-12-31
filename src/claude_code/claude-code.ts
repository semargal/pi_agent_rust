import { spawn } from "node:child_process";
import { createAssistantMessageEventStream, registerApiProvider } from "@earendil-works/pi-ai";

const provider = "claude-code";
const api = "claude-code-stream-json";
const PART = 1024 * 1024;
// rpi writes bridge.mjs and its parts next to this file.
const here = decodeURIComponent(import.meta.url.replace(/^file:\/\//, ""));
const helper = here.slice(0, here.lastIndexOf("/") + 1) + "bridge.mjs";

// rpi itself answers the turns of the agent (src/providers/claude_code.rs). This is for other extensions.
function streamSimple(model, context, options = {}) {
  const stream = createAssistantMessageEventStream();
  let done = false;
  const fail = (reason) => {
    if (done) return;
    done = true;
    const error = {
      role:"assistant", content:[], api,provider,model:model.id,timestamp:Date.now(),
      stopReason:options.signal?.aborted?"aborted":"error", errorMessage:String(reason),
      usage:{input:0,output:0,cacheRead:0,cacheWrite:0,totalTokens:0,cost:{input:0,output:0,cacheRead:0,cacheWrite:0,total:0}}
    };
    stream.push({type:"error",reason:error.stopReason,error});
    stream.end();
  };
  try {
    const child = spawn("node", [helper,"turn"],{
      stdio:["pipe","pipe","pipe"]
    });
    let buffer = "", err = "";
    // No total timeout: agent turns run long. The library ends a silent stream after 180 s; abort ends the rest.
    const abort = () => {
      child.kill("SIGTERM");
      setTimeout(()=>child.kill("SIGKILL"),4000).unref();
      fail("Claude Code request canceled.");
    };
    options.signal?.addEventListener?.("abort",abort,{once:true});
    child.on("error", err => fail(err.message));
    child.stdin.on("error", err => fail(err.message));
    child.stderr.on("data",c=>{err=(err+c).slice(-600);});
    child.stdout.on("data", chunk => {
      buffer += chunk.toString();
      let end;
      while (!done && (end=buffer.indexOf("\n"))>=0) {
        const line=buffer.slice(0,end);
        buffer=buffer.slice(end+1);
        try {
          const event=JSON.parse(line);
          stream.push(event);
          if(event.type==="done" || event.type==="error"){done=true;stream.end();}
        } catch { child.kill("SIGTERM");fail("Invalid event from Claude Code helper."); }
      }
    });
    child.on("close",code=>{
      options.signal?.removeEventListener?.("abort",abort);
      if(!done) fail(err.trim()||"Claude Code helper closed before completion (exit "+code+"). Check the Claude Code installation.");
    });
    if (options.signal?.aborted) abort();
    else {
      // rpi queues at most 4 MB of input, and a long conversation is bigger: send it in parts.
      const request = Buffer.from(JSON.stringify({id:model.id,context,reasoning:options.reasoning}));
      const send = at => {
        if (done) return;
        if (at >= request.length) { child.stdin.end(); return; }
        // On an error, "error" or "close" of the child says why.
        child.stdin.write(request.subarray(at,at+PART), err => { if (!err) send(at+PART); });
      };
      send(0);
    }
  } catch (err) {fail(err.message);}
  return stream;
}

export default async function claudeCode(pi) {
  let models;
  let why = "No models.";
  try {
    // The first run asks `claude` for its models, which takes seconds; later runs read a file.
    const result = await pi.exec("node",[helper,"catalog"],{timeout:25000});
    if (result.code === 0) models = JSON.parse(result.stdout);
    else why = (result.stderr||"").trim().split("\n").pop() || why;
  } catch (e) { why = String(e?.message||e); }
  if (!models?.length) {
    pi.on("session_start",(_,ctx)=>ctx.ui.notify("Claude Code unavailable. "+why,"warning"));
    return;
  }
  pi.registerProvider(provider,{name:"Claude Code (subscription)",api,apiKey:"external-process",baseUrl:"process://claude-code/bundled",models,streamSimple});
  registerApiProvider({api,stream:streamSimple,streamSimple},provider);
}
