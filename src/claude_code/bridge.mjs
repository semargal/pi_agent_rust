// Keep subscription authentication and the native protocol inside the official Claude Code CLI.
import {existsSync,readFileSync} from "node:fs";
import {homedir} from "node:os";
import {dirname,join} from "node:path";
import {pathToFileURL} from "node:url";
import {registerHooks} from "node:module";

// PI_CLAUDE_PI_DIR lets tests point at a missing or fake Pi install.
const dir = process.env.PI_CLAUDE_PI_DIR || join(homedir(), ".pi/agent");
const fatal = msg => { process.stderr.write("Claude Code adapter: "+msg+"\n"); process.exit(2); };
const need = (path, what, hint) => { if (!existsSync(path)) fatal(what+" not found at "+path+". "+hint); return path; };
const pkg = "git/github.com/earendil-works/pi-claude-code/src/stream.ts";
need(dir, "Pi agent folder", "Install Pi and the pi-claude-code package, or set PI_CLAUDE_PI_DIR.");
const store = need(join(dir,"models-store.json"), "Pi model cache", "Run Pi once and refresh Claude Code discovery.");
let cache;
try { cache = JSON.parse(readFileSync(store, "utf8")); } catch (e) { fatal("Pi model cache is not valid JSON ("+e.message+")."); }
const models = cache["claude-code"]?.models?.filter(m =>
  m.provider === "claude-code" && /^[-.a-z0-9]+$/i.test(m.id) && m.contextWindow > 0 && m.maxTokens > 0
) ?? [];
// The package guesses 200000/64000 for models it does not know; platform.claude.com/docs models overview lists these two at 1M/128K with thinking always on.
const known = {"claude-opus-5-6":"Claude Opus 5.6","claude-sonnet-5-6":"Claude Sonnet 5.6"};
for (const [i,m] of models.entries()) {
  if (known[m.id] && m.contextWindow === 200000 && m.maxTokens === 64000) {
    models[i] = {...m, name:known[m.id], contextWindow:1000000, maxTokens:128000, thinkingLevelMap:{...m.thinkingLevelMap, off:null}};
  }
}
if (!models.length) fatal("No cached Claude Code models. Refresh Claude Code discovery in Pi.");
const emit = data => process.stdout.write(JSON.stringify(data)+"\n");

// rpi checks every event strictly (src/providers/extension_stream.rs, extension_stream/blocks.rs, model.rs).
// The package streams one shared, mutating message with stopReason "pending", so rebuild a valid snapshot per event.
const KNOWN = new Set(["stop","length","toolUse","error","aborted","pauseTurn","refusal"]);
const OK_WITH_TOOLS = new Set(["stop","toolUse","pauseTurn"]);
const uint = n => Number.isFinite(n) && n > 0 ? Math.min(Math.round(n), Number.MAX_SAFE_INTEGER) : 0;
const fin = n => Number.isFinite(n) ? n : 0;
const plain = v => v && typeof v === "object" && !Array.isArray(v);
const usageOf = (u = {}) => ({input:uint(u.input),output:uint(u.output),cacheRead:uint(u.cacheRead),cacheWrite:uint(u.cacheWrite),totalTokens:uint(u.totalTokens),
  cost:{input:fin(u.cost?.input),output:fin(u.cost?.output),cacheRead:fin(u.cost?.cacheRead),cacheWrite:fin(u.cost?.cacheWrite),total:fin(u.cost?.total)}});
function block(b) {
  if (b?.type === "text") return {type:"text",text:String(b.text ?? "")};
  if (b?.type === "thinking") {
    // rpi's ThinkingContent has no redacted flag; its redacted_thinking variant carries the opaque data.
    if (b.redacted) return {type:"redacted_thinking",data:String(b.thinkingSignature ?? "")};
    return {type:"thinking",thinking:String(b.thinking ?? ""),...(b.thinkingSignature ? {thinkingSignature:String(b.thinkingSignature)} : {})};
  }
  if (b?.type === "toolCall") return {type:"toolCall",id:String(b.id ?? ""),name:String(b.name ?? ""),arguments:plain(b.arguments) ? b.arguments : {}};
}
function rpiAdapter() {
  const mine = [];
  const message = (m, content, stopReason, errorMessage) => ({content, api:String(m?.api ?? "claude-code-stream-json"), provider:String(m?.provider ?? "claude-code"),
    model:String(m?.model ?? ""), usage:usageOf(m?.usage), stopReason, ...(errorMessage ? {errorMessage} : {}), timestamp:uint(m?.timestamp) || Date.now()});
  const snap = m => message(m, structuredClone(mine), "stop");
  const failed = (m, reason, text) => [{type:"error",reason,error:message(m, structuredClone(mine).filter(b => b.type !== "toolCall"), reason, text || "Claude Code request failed.")}];
  return ev => {
    const m = ev.partial ?? ev.message ?? ev.error;
    if (ev.type === "start") return [{type:"start",partial:snap(m)}];
    if (ev.type === "done") {
      const content = (m.content ?? []).map(block).filter(Boolean);
      const calls = content.filter(b => b.type === "toolCall");
      const ids = new Set(calls.map(c => c.id));
      const bad = !KNOWN.has(ev.reason) || ev.reason === "error" || ev.reason === "aborted" || m.errorMessage ? `Claude Code ended with ${ev.reason}${m.errorMessage ? ": " + m.errorMessage : ""}.`
        : calls.length && !OK_WITH_TOOLS.has(ev.reason) ? `Claude Code stopped (${ev.reason}) in the middle of a tool call; the call was not run.`
        : ev.reason === "toolUse" && !calls.length ? "Claude Code reported a tool call but sent none."
        : calls.some(c => !c.id.trim() || !c.name.trim()) || ids.size !== calls.length ? "Claude Code sent a tool call without a unique id or name." : "";
      if (bad) return failed(m, ev.reason === "aborted" ? "aborted" : "error", m.errorMessage || bad);
      return [{type:"done",reason:ev.reason,message:message(m, content, ev.reason)}];
    }
    if (ev.type === "error") return failed(m, ev.reason === "aborted" ? "aborted" : "error", m.errorMessage);
    const [kind, phase] = String(ev.type).split("_");
    const idx = ev.contentIndex;
    if (!["text","thinking","toolcall"].includes(kind) || !["start","delta","end"].includes(phase) || !Number.isInteger(idx)) return [];
    for (let j = 0; j < idx; j++) mine[j] ??= block(m.content?.[j]) ?? {type:"text",text:""};
    const lib = m.content?.[idx];
    if (lib?.type === "thinking" && lib.redacted) { mine[idx] = block(lib); return []; }
    if (phase === "start") mine[idx] = kind === "text" ? {type:"text",text:""} : kind === "thinking" ? {type:"thinking",thinking:""} : {...block({...lib,arguments:{}})};
    else if (!mine[idx]) return [];
    else if (phase === "delta") { if (kind === "text") mine[idx].text += ev.delta; else if (kind === "thinking") mine[idx].thinking += ev.delta; }
    else if (kind === "text") mine[idx] = {type:"text",text:ev.content};
    else if (kind === "thinking") mine[idx] = {...block({...lib,thinking:ev.content})};
    else mine[idx] = block(ev.toolCall);
    const out = {type:ev.type,contentIndex:idx,partial:snap(m)};
    if (phase === "delta") out.delta = ev.delta;
    if (kind === "text" && phase === "end") out.content = mine[idx].text;
    if (kind === "thinking" && phase === "end") out.content = mine[idx].thinking;
    if (kind === "toolcall" && phase === "end") out.toolCall = structuredClone(mine[idx]);
    return [out];
  };
}
// The way back: rpi's own history has Rust shapes the package does not know.
function fromRpi(context) {
  const fix = b => b?.type === "redacted_thinking" ? {type:"thinking",thinking:"[Reasoning redacted]",thinkingSignature:b.data,redacted:true} : b;
  return {...context, messages:(context.messages ?? []).map(msg => {
    if (msg.role === "custom") return {role:"user",content:String(msg.content ?? ""),timestamp:msg.timestamp ?? 0};
    return Array.isArray(msg.content) ? {...msg,content:msg.content.map(fix)} : msg;
  })};
}

if (process.argv[2] === "catalog") {
  emit(models.map(({id,name,reasoning,input,cost,contextWindow,maxTokens,thinkingLevelMap}) => ({
    id,name,reasoning,input,cost,contextWindow,maxTokens,
    ...(thinkingLevelMap ? {thinkingLevelMap:{minimal:null,xhigh:null,max:null,...thinkingLevelMap}} : {})
  })));
} else if (process.argv[2] === "turn") {
  const version = readFileSync(need(join(dir,"install/current-version"),"Pi install version file","Install Pi."),"utf8").trim();
  if (!/^[\w.-]+$/.test(version)) throw Error("Invalid Pi installation version");
  const resolver = pathToFileURL(join(dir,"install/releases",version,"index.mjs")).href;
  registerHooks({resolve(id,ctx,next){
    if (id==="@earendil-works/pi-ai" || id.startsWith("@earendil-works/pi-ai/")) {
      return next(id,{...ctx,parentURL:resolver});
    }
    return next(id,ctx);
  }});
  const {normalizeContext} = await import("@earendil-works/pi-ai");
  need(join(dir,pkg),"pi-claude-code package","Install it in Pi: pi install git:github.com/earendil-works/pi-claude-code.");
  const source = join(dir,dirname(pkg));
  const {streamClaudeCode} = await import(pathToFileURL(join(source,"stream.ts")));
  const controller = new AbortController();
  // abort kills the claude process group; exit anyway if it hangs.
  const stop = () => { controller.abort(); setTimeout(()=>process.exit(143),3000).unref(); };
  process.once("SIGTERM",stop);
  process.once("SIGINT",stop);
  const chunks=[];
  for await (const chunk of process.stdin) chunks.push(chunk);
  const {id,context,reasoning} = JSON.parse(Buffer.concat(chunks).toString("utf8"));
  const model = models.find(m=>m.id===id);
  if (!model) fatal("Claude Code model is absent from the current account catalog");
  const stream = streamClaudeCode(model,normalizeContext(fromRpi(context)),{
    reasoning:reasoning==="off"?undefined:reasoning,
    signal:controller.signal, cacheRetention:"none", env:process.env
  });
  const adapt = rpiAdapter();
  for await (const event of stream) for (const out of adapt(event)) emit(out);
} else {
  throw Error("Unsupported operation");
}
