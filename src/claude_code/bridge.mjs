// Keep subscription authentication and the native protocol inside the official Claude Code CLI.
import {readFileSync,renameSync,statSync,writeFileSync} from "node:fs";
import {spawn} from "node:child_process";
import {dirname,join} from "node:path";
import {fileURLToPath} from "node:url";
import {CLAUDE_CODE_MODELS,discoverClaudeModels,modelFromDiscovery,normalizeContext,streamClaudeCode} from "./pi-claude-code.mjs";

const self = fileURLToPath(import.meta.url);
const fatal = msg => { process.stderr.write("Claude Code adapter: "+msg+"\n"); process.exit(2); };

// `claude` needs seconds to list its models, so the list is kept beside this file.
const store = join(dirname(self),"models.json");
const DAY = 24*60*60*1000;
const readRows = () => { try { const rows = JSON.parse(readFileSync(store,"utf8")); return Array.isArray(rows) && rows.length ? rows : undefined; } catch { return undefined; } };
const discover = async () => {
  const rows = await discoverClaudeModels(process.env);
  const temp = store+"."+process.pid;
  writeFileSync(temp,JSON.stringify(rows),{mode:0o600});
  renameSync(temp,store);
  return rows;
};
// The package guesses 200000/64000 for models it does not know; platform.claude.com/docs models overview lists these two at 1M/128K with thinking always on.
const known = {"claude-opus-5-6":"Claude Opus 5.6","claude-sonnet-5-6":"Claude Sonnet 5.6"};
const catalog = rows => {
  const models = rows ? rows.map(modelFromDiscovery) : CLAUDE_CODE_MODELS;
  return [...new Map(models.map(m => [m.id,m])).values()].map(m =>
    known[m.id] && m.contextWindow === 200000 && m.maxTokens === 64000
      ? {...m, name:known[m.id], contextWindow:1000000, maxTokens:128000, thinkingLevelMap:{...m.thinkingLevelMap, off:null}} : m);
};
// ASCII only: rpi decodes each pipe chunk alone, so a split UTF-8 character would change the text.
const ascii = s => s.replace(/[\u0080-\uffff]/g, c => "\\u"+c.charCodeAt(0).toString(16).padStart(4,"0"));
const emit = data => process.stdout.write(ascii(JSON.stringify(data))+"\n");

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
// `lean`: rpi builds the partial message itself. A copy of it in each event costs the square of the answer.
function rpiAdapter(lean) {
  const mine = [];
  const message = (m, content, stopReason, errorMessage) => ({content, api:String(m?.api ?? "claude-code-stream-json"), provider:String(m?.provider ?? "claude-code"),
    model:String(m?.model ?? ""), usage:usageOf(m?.usage), stopReason, ...(errorMessage ? {errorMessage} : {}), timestamp:uint(m?.timestamp) || Date.now()});
  const snap = m => lean ? undefined : message(m, structuredClone(mine), "stop");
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
    if (lib?.type === "thinking" && lib.redacted) {
      mine[idx] = block(lib);
      // Keep the index: rpi adds a block only at the end of its own list.
      return lean && phase !== "delta" ? [{type:ev.type,contentIndex:idx,...(phase === "end" ? {content:""} : {})}] : [];
    }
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
    if (lean && kind === "toolcall" && phase === "start") Object.assign(out, {id:mine[idx].id,name:mine[idx].name});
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

if (process.argv[2] === "refresh") {
  await discover();
} else if (process.argv[2] === "catalog") {
  let rows = readRows();
  if (!rows) {
    // Not logged in or no answer: the built-in list still lets a turn say why.
    rows = await discover().catch(e => /not installed/.test(e?.message) ? fatal(e.message) : undefined);
  } else if (Date.now()-statSync(store).mtimeMs > DAY) {
    spawn(process.execPath,[self,"refresh"],{detached:true,stdio:"ignore"}).unref();
  }
  emit(catalog(rows).map(({id,name,reasoning,input,cost,contextWindow,maxTokens,thinkingLevelMap}) => ({
    id,name,reasoning,input,cost,contextWindow,maxTokens,
    ...(thinkingLevelMap ? {thinkingLevelMap:{minimal:null,xhigh:null,max:null,...thinkingLevelMap}} : {})
  })));
} else if (process.argv[2] === "turn" || process.argv[2] === "turn-lean") {
  const controller = new AbortController();
  // abort kills the claude process group; exit anyway if it hangs.
  const stop = () => { controller.abort(); setTimeout(()=>process.exit(143),3000).unref(); };
  process.once("SIGTERM",stop);
  process.once("SIGINT",stop);
  const chunks=[];
  for await (const chunk of process.stdin) chunks.push(chunk);
  const {id,context,reasoning} = JSON.parse(Buffer.concat(chunks).toString("utf8"));
  const model = catalog(readRows()).find(m=>m.id===id);
  if (!model) fatal("Claude Code model is absent from the current account catalog");
  const stream = streamClaudeCode(model,normalizeContext(fromRpi(context)),{
    reasoning:reasoning==="off"?undefined:reasoning,
    // Without this, the CLI stops at 32000 tokens and a long reasoning ends as a stream error.
    maxTokens:model.maxTokens,
    signal:controller.signal, cacheRetention:"none", env:process.env
  });
  const adapt = rpiAdapter(process.argv[2] === "turn-lean");
  for await (const event of stream) for (const out of adapt(event)) emit(out);
} else {
  throw Error("Unsupported operation");
}
