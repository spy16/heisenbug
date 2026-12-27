import { useState } from "preact/hooks";
import { listModels, PROVIDERS, type Model } from "../ai/llm";
import { ready } from "../store";
import type { Provider, Settings } from "../types";
import { Sheet } from "./bits";

export function SettingsSheet({ settings, onSave, onClose }: { settings: Settings; onSave: (s: Settings) => void; onClose: () => void }) {
  const [s, setS] = useState(settings);
  const [models, setModels] = useState<Model[]>([]);
  const [state, setState] = useState<{ busy?: boolean; error?: string }>({});
  const p = PROVIDERS[s.provider];
  const set = (part: Partial<Settings>) => {
    const next = { ...s, ...part };
    setS(next);
    // Until a new provider is checked, the one in use stays as it is.
    onSave(ready(next) ? next : { ...settings, ...part });
  };
  const choose = (provider: Provider) => {
    setModels([]);
    setState({});
    setS(provider === settings.provider ? settings : { ...s, provider, key: "", model: "", effort: false });
  };

  const check = async (e: Event) => {
    e.preventDefault();
    setState({ busy: true });
    try {
      const found = await listModels(s);
      if (!found.length) throw new Error(`${p.name} has no chat models for this key.`);
      const model = found.find((m) => m.id === s.model) ?? found.find((m) => p.prefer.test(m.id)) ?? found[0];
      setModels(found);
      setState({});
      set({ model: model.id, effort: model.effort });
    } catch (err) {
      setState({ error: (err as Error).message });
    }
  };

  return (
    <Sheet title="Your AI" onClose={onClose}>
      <p>The AI plays the people in the incident and grades your answer. Bring your own key from any of these.</p>
      <form onSubmit={check}>
        <div class="seg" role="radiogroup" aria-label="AI provider">
          {(Object.keys(PROVIDERS) as Provider[]).map((id) => (
            <button type="button" role="radio" aria-checked={id === s.provider} onClick={() => choose(id)}>{PROVIDERS[id].name}</button>
          ))}
        </div>
        {s.provider === "local" ? (
          <label>
            Address
            <input value={s.baseUrl} onInput={(e) => setS({ ...s, baseUrl: e.currentTarget.value })} spellcheck={false} autocapitalize="off" />
            <small>Ollama, LM Studio or anything else with an OpenAI-style API on this computer. Ollama has to allow this page: <code>OLLAMA_ORIGINS={location.origin}</code></small>
          </label>
        ) : (
          <label>
            API key
            <input type="password" value={s.key} placeholder={p.hint} onInput={(e) => setS({ ...s, key: e.currentTarget.value.trim(), model: "" })} autocomplete="off" spellcheck={false} />
            <small><a href={p.keys} target="_blank" rel="noreferrer">Create a key at {p.name}</a>, ideally one with a spending limit.</small>
          </label>
        )}
        <button class="primary" disabled={state.busy || (s.provider !== "local" && !s.key)}>{state.busy ? "Checking…" : s.model ? "Check again" : "Check and use"}</button>
        {state.error && <p class="error" role="alert">{state.error}</p>}
      </form>

      {s.model && (
        <label>
          Model
          {models.length ? (
            <select value={s.model} onChange={(e) => {
              const m = models.find((x) => x.id === e.currentTarget.value)!;
              set({ model: m.id, effort: m.effort });
            }}>
              {models.map((m) => <option value={m.id}>{m.id}</option>)}
            </select>
          ) : <output>{s.model}</output>}
          <small>Stronger models play and grade better. Cheaper ones are fine for easy cases.</small>
        </label>
      )}

      {s.provider !== "local" && (
        <section class="promise">
          <h3>We never get your key</h3>
          <ul>
            <li>There is no server behind this game. The page is a few static files, and once it has loaded it doesn't need this site again.</li>
            <li>Your key stays in this browser and goes only to <strong>{p.host}</strong>, with your messages and the case.</li>
            <li>The page tells your browser which addresses it may contact: the AI providers, your own computer and GitHub for the cases. Your browser blocks everything else, including us.</li>
          </ul>
        </section>
      )}

      <label class="check">
        <input type="checkbox" checked={s.remember} onChange={(e) => set({ remember: e.currentTarget.checked })} />
        <span>Remember the key on this device<small>Off: it's forgotten when you close the tab.</small></span>
      </label>
      <label class="check">
        <input type="checkbox" checked={s.calm} onChange={(e) => set({ calm: e.currentTarget.checked })} />
        <span>Calm mode<small>No clock and nobody interrupting. Applies to the next incident you open.</small></span>
      </label>
      {s.key && <button class="danger" onClick={() => { setModels([]); set({ key: "", model: "" }); }}>Forget this key</button>}
    </Sheet>
  );
}
