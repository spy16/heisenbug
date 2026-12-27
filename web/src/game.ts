import type { Case, Difficulty, Entry, Game, Metric } from "./types";

export const MAX_MISSES = 3;
const HINT_COST = 10;
const MISS_COST = 15;
const CLUE_COST = 5;

export const WEIGHT: Record<Difficulty, number> = { easy: 1, medium: 2, hard: 3, expert: 5 };

export function newGame(c: Case, calm: boolean): Game {
  return {
    caseId: c.id, status: "open", startedAt: Date.now(), elapsed: 0, calm,
    log: [{ k: "say", who: c.ticket.from, text: c.ticket.body }, { k: "sys", text: "Kit joined and is sharing a terminal" }],
    hintsSeen: 0, hintsPaid: 0, misses: 0, cause: "missing", fix: "missing", beats: 0,
  };
}

/** Evidence the player got to see by asking. */
export const revealed = (g: Game) => new Set(g.log.flatMap((e) => (e.k === "shell" && !e.by ? [e.id] : [])));

export const answers = (g: Game) => g.log.flatMap((e) => (e.k === "you" && e.mode === "solve" ? [e.text] : []));

export const breached = (g: Game, c: Case) => !g.calm && g.elapsed >= c.impact.sla_minutes * 60;

/** Moves the clock on and returns whoever interrupts at this moment. */
export function tick(g: Game, c: Case, seconds: number): Entry[] {
  if (g.status !== "open" || g.calm) return [];
  const was = breached(g, c);
  g.elapsed += seconds;
  const out: Entry[] = [];
  while (g.beats < c.impact.beats.length && g.elapsed >= c.impact.beats[g.beats].minute * 60) {
    const { from, text } = c.impact.beats[g.beats++];
    out.push({ k: "say", who: from, text });
  }
  if (!was && breached(g, c)) out.push({ k: "sys", text: "SLA breached. Every further minute costs a point" });
  return out;
}

export interface Score {
  lines: { label: string; points: number }[];
  total: number;
  xp: number;
}

export function score(g: Game, c: Case): Score {
  const seen = revealed(g);
  const missed = c.evidence.filter((e) => e.role === "key" && !seen.has(e.id)).length;
  const late = breached(g, c) ? Math.min(30, 10 + Math.floor((g.elapsed - c.impact.sla_minutes * 60) / 60)) : 0;
  const wrong = g.status === "solved" ? g.misses : 0;
  const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
  const lines = [
    { label: plural(g.hintsPaid, "hint"), points: -g.hintsPaid * HINT_COST },
    { label: `${plural(wrong, "answer")} that didn't hold`, points: -wrong * MISS_COST },
    { label: `${plural(missed, "key clue")} never seen`, points: -missed * CLUE_COST },
    { label: "SLA breached", points: -late },
  ].filter((l) => l.points);
  const total = g.status === "solved" ? Math.max(10, 100 + lines.reduce((sum, l) => sum + l.points, 0)) : 0;
  return { lines: g.status === "solved" ? lines : [], total, xp: total * (WEIGHT[c.difficulty] ?? 1) };
}

export function hintCost(): number {
  return HINT_COST;
}

export function missCost(): number {
  return MISS_COST;
}

export function metricAt(m: Metric, seconds: number): string {
  let value = m.start + (m.per_minute * seconds) / 60;
  if (m.limit !== undefined) value = m.per_minute >= 0 ? Math.min(value, m.limit) : Math.max(value, m.limit);
  const n = Math.round(value);
  return `${n < 0 ? "-" : ""}${m.prefix ?? ""}${Math.abs(n).toLocaleString("en-US")}${m.suffix ?? ""}`;
}

export function clock(seconds: number): string {
  const s = Math.floor(Math.abs(seconds));
  return `${seconds < 0 ? "-" : ""}${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}
