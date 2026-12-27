import { useMemo, useState } from "preact/hooks";
import { DIFFICULTIES } from "../cases";
import { WEIGHT } from "../game";
import type { Saved } from "../store";
import type { Case, Difficulty, Library } from "../types";
import { Tag } from "./bits";

interface Props {
  library: Library;
  saved: Saved;
  hasKey: boolean;
  onPlay: (id: string) => void;
  onSettings: () => void;
}

export function Home({ library: { cases, categories }, saved, hasKey, onPlay, onSettings }: Props) {
  const [category, setCategory] = useState<string>();
  const [difficulty, setDifficulty] = useState<Difficulty>();
  const [topic, setTopic] = useState("");
  const topics = useMemo(() => {
    const n = new Map<string, number>();
    for (const t of cases.flatMap((c) => c.tags)) n.set(t, (n.get(t) ?? 0) + 1);
    return [...n].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  }, [cases]);

  const shown = cases.filter((c) => (!category || c.category === category) && (!difficulty || c.difficulty === difficulty) && (!topic || c.tags.includes(topic)));
  const going = shown.filter((c) => saved.games[c.id]?.status === "open");
  const fresh = shown.filter((c) => !saved.games[c.id]);
  const done = shown.filter((c) => saved.games[c.id] && saved.games[c.id].status !== "open");
  const best = Object.values(saved.best);
  const xp = best.reduce((sum, b) => sum + b.xp, 0);
  const solved = best.filter((b) => b.solved).length;

  const pageMe = () => {
    const pool = fresh.length ? fresh : shown.filter((c) => !saved.best[c.id]?.solved);
    const from = pool.length ? pool : shown;
    onPlay(from[Math.floor(Math.random() * from.length)].id);
  };

  const row = (c: Case) => {
    const g = saved.games[c.id], b = saved.best[c.id];
    return (
      <li>
        <button class="case" onClick={() => onPlay(c.id)}>
          <span class="case-title">{c.title}</span>
          <span class="case-meta">
            <Tag kind={c.difficulty}>{c.difficulty}</Tag>
            <span>{categories.find((x) => x.id === c.category)?.name}</span>
            <span class="result">
              {g?.status === "open" ? "In progress" : b?.solved ? `Solved, ${b.total}` : g ? "Not solved" : `up to ${100 * WEIGHT[c.difficulty]} XP`}
            </span>
          </span>
        </button>
      </li>
    );
  };
  const group = (title: string, items: Case[]) => items.length > 0 && <section><h2>{title}</h2><ul class="cases">{items.map(row)}</ul></section>;
  const chip = <T extends string>(value: T, label: string, current: T | undefined, set: (v?: T) => void) => (
    <button class="chip" aria-pressed={current === value} onClick={() => set(current === value ? undefined : value)}>{label}</button>
  );

  return (
    <div class="home">
      <header>
        <div class="brand">heisenbug</div>
        <button class="chip" onClick={onSettings}>{hasKey ? "Settings" : "Add your AI key"}</button>
      </header>
      <div class="pitch">
        <h1>Production is down.<br />You're on call.</h1>
        <p>Question the people, have a teammate run the commands, find the root cause and fix it. The clock is running.</p>
        <button class="primary big" disabled={!shown.length} onClick={pageMe}>Page me</button>
        {best.length > 0 && <p class="xp"><b>{xp.toLocaleString("en-US")} XP</b> from {solved} solved {solved === 1 ? "incident" : "incidents"}</p>}
      </div>
      <div class="filters">
        <div>{categories.map((v) => chip(v.id, v.name, category, setCategory))}</div>
        <div>
          {DIFFICULTIES.map((v) => chip(v, v[0].toUpperCase() + v.slice(1), difficulty, setDifficulty))}
          <select class="chip" aria-label="Topic" value={topic} onChange={(e) => setTopic(e.currentTarget.value)}>
            <option value="">Any topic</option>
            {topics.map(([t, n]) => <option value={t}>{t} ({n})</option>)}
          </select>
        </div>
      </div>
      {group("In progress", going)}
      {group("New", fresh)}
      {group("Played", done)}
      {!shown.length && <p class="empty">No incident matches all of these. Drop a filter.</p>}
      <footer>
        No API key? <a href="https://github.com/spy16/heisenbug#play-in-your-own-ai-assistant" target="_blank" rel="noreferrer">Play inside your own AI assistant</a>.
        The code and cases are <a href="https://github.com/spy16/heisenbug" target="_blank" rel="noreferrer">on GitHub</a>, answers included.
      </footer>
    </div>
  );
}
