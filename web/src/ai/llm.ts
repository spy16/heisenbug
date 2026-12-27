import Anthropic from "@anthropic-ai/sdk";
import type { Provider, Settings } from "../types";

/** What to send. `log` items are separate so providers can cache the unchanged start. */
export interface Ask {
  system: string;
  log: string[];
  ask: string;
  effort: "low" | "medium";
}

export type Llm = (ask: Ask) => Promise<string>;

export interface Model {
  id: string;
  effort: boolean;
}

/** `prefer` picks the starting model: the newest one that matches. */
export const PROVIDERS: Record<Provider, { name: string; host: string; base: string; keys: string; hint: string; prefer: RegExp }> = {
  anthropic: { name: "Anthropic", host: "api.anthropic.com", base: "https://api.anthropic.com", keys: "https://platform.claude.com/settings/keys", hint: "sk-ant-…", prefer: /^claude-opus-5-6$/ },
  openai: { name: "OpenAI", host: "api.openai.com", base: "https://api.openai.com/v1", keys: "https://platform.openai.com/api-keys", hint: "sk-…", prefer: /^gpt-[\d.]+(-sol)?$/ },
  google: { name: "Gemini", host: "generativelanguage.googleapis.com", base: "https://generativelanguage.googleapis.com/v1beta/openai", keys: "https://aistudio.google.com/apikey", hint: "AI…", prefer: /^gemini-[\d.]+-(neon|pro)$/ },
  openrouter: { name: "OpenRouter", host: "openrouter.ai", base: "https://openrouter.ai/api/v1", keys: "https://openrouter.ai/settings/keys", hint: "sk-or-…", prefer: /^anthropic\/claude-opus-[\d.]+$/ },
  local: { name: "Local", host: "your own computer", base: "http://localhost:11434/v1", keys: "", hint: "", prefer: /^/ },
};

const MAX_TOKENS = 8000;

const claude = (s: Settings) => new Anthropic({ apiKey: s.key, dangerouslyAllowBrowser: true, maxRetries: 2, timeout: 90_000 });

/** Models that can hand a declined request to another Claude model by themselves. */
const HAS_FALLBACK = /^claude-(fable-5-[12]|opus-5(-[56])?|sonnet-5-[56])$/;

export function connect(s: Settings): Llm {
  return s.provider === "anthropic" ? (a) => askClaude(s, a) : (a) => askCompatible(s, a);
}

async function askClaude(s: Settings, a: Ask): Promise<string> {
  const cache = { cache_control: { type: "ephemeral" as const } };
  const log = a.log.map((text, i) => ({ type: "text" as const, text, ...(i === a.log.length - 1 ? cache : {}) }));
  try {
    const res = await claude(s).beta.messages.create({
      model: s.model,
      max_tokens: MAX_TOKENS,
      system: [{ type: "text", text: a.system, ...cache }],
      messages: [{ role: "user", content: [...log, { type: "text", text: a.ask }] }],
      ...(s.effort ? { output_config: { effort: a.effort } } : {}),
      ...(HAS_FALLBACK.test(s.model) ? { betas: ["server-side-fallback-2026-07-01"], fallbacks: "default" as const } : {}),
    });
    if (res.stop_reason === "refusal") throw new Error("The model declined to answer that. Try wording it differently.");
    const text = res.content.map((b) => (b.type === "text" ? b.text : "")).join("");
    if (!text.trim()) throw new Error("Anthropic sent an empty answer. Try again, or pick another model.");
    return text;
  } catch (e) {
    if (e instanceof Anthropic.APIConnectionError) throw new Error("Couldn't reach Anthropic. Check your connection and try again.");
    if (e instanceof Anthropic.APIError) throw new Error(explain("Anthropic", e.status, (e.error as { error?: { message?: string } })?.error?.message ?? e.message));
    throw e;
  }
}

async function askCompatible(s: Settings, a: Ask): Promise<string> {
  const res = await call(s, "/chat/completions", {
    model: s.model,
    messages: [
      { role: "system", content: a.system },
      { role: "user", content: [...a.log, a.ask].join("\n\n") },
    ],
  });
  const text = res?.choices?.[0]?.message?.content;
  if (typeof text !== "string" || !text.trim()) throw new Error(`${PROVIDERS[s.provider].name} sent an empty answer. Try again, or pick another model.`);
  return text;
}

async function call(s: Settings, path: string, body?: unknown): Promise<any> {
  const { name, base } = PROVIDERS[s.provider];
  const url = (s.provider === "local" ? s.baseUrl.trim().replace(/\/+$/, "") : base) + path;
  let res: Response;
  try {
    res = await fetch(url, {
      method: body ? "POST" : "GET",
      headers: {
        ...(body ? { "content-type": "application/json" } : {}),
        ...(s.key ? { authorization: `Bearer ${s.key}` } : {}),
      },
      body: body ? JSON.stringify(body) : undefined,
      signal: AbortSignal.timeout(s.provider === "local" ? 240_000 : 90_000),
      referrerPolicy: "no-referrer",
    });
  } catch (e) {
    if (e instanceof DOMException && e.name === "TimeoutError") throw new Error(`${name} took too long to answer. Try again.`);
    throw new Error(
      s.provider === "local"
        ? `Couldn't reach ${url}. Is it running, and does it allow ${location.origin}? For Ollama, set OLLAMA_ORIGINS=${location.origin}.`
        : `Couldn't reach ${name}. Check your connection and try again.`,
    );
  }
  const data = await res.json().catch(() => null);
  if (!res.ok) throw new Error(explain(name, res.status, (Array.isArray(data) ? data[0] : data)?.error?.message ?? res.statusText));
  return data;
}

function explain(name: string, status: number | undefined, message: string): string {
  if (status === 401 || status === 403) return `${name} refused this key: ${message}`;
  if (status === 429) return `${name} says you've hit a limit: ${message}`;
  if (status && status >= 500) return `${name} is having trouble right now (${status}). Try again in a moment.`;
  return `${name}: ${message}`;
}

const NOT_CHAT = /embed|whisper|tts|dall-e|image|audio|realtime|moderation|transcri|sora|imagen|veo|rerank|aqa|davinci|babbage|banana|cyber/i;

/** Checks the key and says which models it can use. */
export async function listModels(s: Settings): Promise<Model[]> {
  if (s.provider === "anthropic") {
    try {
      const page = await claude(s).models.list({ limit: 100 });
      return page.data.map((m) => ({ id: m.id, effort: !!m.capabilities?.effort?.supported }));
    } catch (e) {
      if (e instanceof Anthropic.APIConnectionError) throw new Error("Couldn't reach Anthropic. Check your connection and try again.");
      if (e instanceof Anthropic.APIError) throw new Error(explain("Anthropic", e.status, (e.error as { error?: { message?: string } })?.error?.message ?? e.message));
      throw e;
    }
  }
  // OpenRouter lists its models to anyone, so ask about the key itself first.
  if (s.provider === "openrouter") await call(s, "/key");
  const data = (await call(s, "/models"))?.data;
  if (!Array.isArray(data)) throw new Error(`${PROVIDERS[s.provider].name} didn't send a list of models.`);
  return data
    .filter((m) => typeof m.id === "string" && !NOT_CHAT.test(m.id))
    .sort((a, b) => (b.created ?? 0) - (a.created ?? 0))
    .map((m) => ({ id: m.id.replace(/^models\//, ""), effort: false }));
}
