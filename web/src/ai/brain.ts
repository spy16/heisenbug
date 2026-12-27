import type { Case, CauseGrade, Entry, FixGrade, Game, Review } from "../types";
import { answers, revealed } from "../game";
import type { Llm } from "./llm";
import client from "./prompts/client.md?raw";
import duck from "./prompts/duck.md?raw";
import hint from "./prompts/hint.md?raw";
import judge from "./prompts/judge.md?raw";
import mentor from "./prompts/mentor.md?raw";
import review from "./prompts/review.md?raw";
import router from "./prompts/router.md?raw";

export interface Route {
  evidence: string[];
  unavailable: string[];
  reply: "client" | "duck" | "none";
}

export interface Verdict {
  kind: "answer" | "question";
  cause: CauseGrade;
  fix: FixGrade;
  flawed: boolean;
  coach: string;
}

const tag = (name: string, body: string) => `<${name}>\n${body}\n</${name}>`;
const list = (items: string[]) => items.map((i) => `- ${i}`).join("\n");

/** What everybody in the thread knows. */
const open = (c: Case) =>
  tag("incident", `Title: ${c.title}\nReported by: ${c.ticket.from}\nReport: ${c.ticket.body}\nEnvironment: ${c.client.environment}\nImpact: ${c.impact.summary}`);

const truth = (c: Case) =>
  tag("truth", [
    `Root cause: ${c.truth.root_cause}`,
    `How it unfolded:\n${list(c.truth.chain)}`,
    `Good fixes:\n${list(c.truth.fixes)}`,
    `Bad fixes:\n${list(c.truth.bad_fixes.map((b) => `${b.fix}: ${b.why}`))}`,
  ].join("\n"));

/** One item per message, so a provider can reuse everything before the newest. */
export function transcript(c: Case, log: Entry[]): string[] {
  return log.flatMap((e): string[] => {
    switch (e.k) {
      case "you": return [`PLAYER${e.mode === "solve" ? " (answer)" : e.mode === "duck" ? " (to the duck)" : ""}: ${e.text}`];
      case "say":
      case "senior": return [`${e.who.toUpperCase()}: ${e.text}`];
      case "duck": return [`DUCK: ${e.text}`];
      case "hint": return [`HINT: ${e.text}`];
      case "grade": return [`GRADER: ${e.text}`];
      case "nofile": return [`KIT: Nothing available for: ${e.items.join("; ")}`];
      case "shell": {
        const ev = c.evidence.find((x) => x.id === e.id);
        return ev ? [`${(e.by ?? "Kit").toUpperCase()} ran "${ev.title}":\n$ ${ev.command}\n${ev.output.trimEnd()}`] : [];
      }
      default: return [];
    }
  });
}

export function parseJson<T>(text: string): T {
  // Some models think aloud first, so try from each opening brace.
  for (let from = text.indexOf("{"); from >= 0; from = text.indexOf("{", from + 1)) {
    for (let to = text.lastIndexOf("}"); to > from; to = text.lastIndexOf("}", to - 1)) {
      try {
        return JSON.parse(text.slice(from, to + 1)) as T;
      } catch {
        // Not a whole object yet.
      }
    }
  }
  throw new Error("no JSON object found");
}

async function askJson<T>(llm: Llm, ask: Parameters<Llm>[0]): Promise<T> {
  const first = await llm(ask);
  try {
    return parseJson<T>(first);
  } catch {
    const again = await llm({ ...ask, ask: `${ask.ask}\n\nYour last reply was not a JSON object. Reply with only the JSON object described above.` });
    try {
      return parseJson<T>(again);
    } catch {
      throw new Error("This model didn't follow the game's rules. Try again, or pick a stronger model in Settings.");
    }
  }
}

const pick = <T extends string>(value: unknown, allowed: readonly T[], otherwise: T): T => (allowed.includes(value as T) ? (value as T) : otherwise);
const strings = (v: unknown) => (Array.isArray(v) ? v.filter((s): s is string => typeof s === "string" && !!s.trim()).map((s) => s.trim()) : []);

export async function route(llm: Llm, c: Case, g: Game, message: string): Promise<Route> {
  const seen = revealed(g);
  const catalogue = c.evidence.map((e) => `- ${e.id}: ${e.title}\n  command: ${e.command.replaceAll("\n", " ")}\n  asked as: ${e.asks.join("; ")}`).join("\n");
  const raw = await askJson<Partial<Record<keyof Route, unknown>>>(llm, {
    system: `${router}\n${open(c)}\n${tag("catalogue", catalogue)}`,
    log: transcript(c, g.log),
    ask: `Already shown: ${[...seen].join(", ") || "nothing"}\n\n${tag("newest_message", message)}`,
    effort: "low",
  });
  // Models sometimes invent ids. Only real evidence gets through.
  const evidence = [...new Set(strings(raw.evidence))].filter((id) => c.evidence.some((e) => e.id === id)).slice(0, 3);
  const unavailable = strings(raw.unavailable).slice(0, 3);
  const reply = pick(raw.reply, ["client", "duck", "none"] as const, "client");
  return { evidence, unavailable, reply: !evidence.length && !unavailable.length && reply === "none" ? "client" : reply };
}

export function clientReply(llm: Llm, c: Case, g: Game): Promise<string> {
  const last = g.log.at(-1);
  return llm({
    system: `${client}\n${open(c)}\n${tag("you", `You are ${c.ticket.from}: ${c.client.persona}.`)}\n${tag("facts_you_know", list(c.client.knows))}`,
    log: transcript(c, g.log),
    ask: last?.k === "shell"
      ? `Reply as ${c.ticket.from}. If the player's last message also asked you something, answer that. Otherwise react to what Kit just showed.`
      : `Reply to the player as ${c.ticket.from}.`,
    effort: "low",
  }).then(tidy);
}

export function duckReply(llm: Llm, c: Case, g: Game): Promise<string> {
  const over = g.status !== "open";
  return llm({
    system: over ? `${mentor}\n${open(c)}\n${truth(c)}` : `${duck}\n${open(c)}`,
    log: transcript(c, g.log),
    ask: "Answer the player's last message as the duck.",
    effort: over ? "medium" : "low",
  }).then(tidy);
}

export async function grade(llm: Llm, c: Case, g: Game): Promise<Verdict> {
  const given = answers(g);
  const raw = await askJson<Record<string, unknown>>(llm, {
    system: `${judge}\n${open(c)}\n${truth(c)}`,
    log: transcript(c, g.log),
    ask: `${tag("answer_so_far", given.slice(0, -1).join("\n\n") || "(nothing yet)")}\n\n${tag("newest_message", given.at(-1) ?? "")}`,
    effort: "medium",
  });
  const cause = pick(raw.root_cause, ["correct", "partial", "wrong", "missing"] as const, "missing");
  const fix = pick(raw.fix, ["good", "partial", "harmful", "wrong", "missing"] as const, "missing");
  const coach = typeof raw.coach === "string" ? tidy(raw.coach) : "";
  const solved = cause === "correct" && fix === "good";
  return {
    kind: pick(raw.kind, ["answer", "question"] as const, "answer"),
    cause, fix,
    flawed: raw.flawed === true && !solved,
    coach: !coach || (!solved && leaks(c, g, coach)) ? plainCoach(cause, fix) : coach,
  };
}

/** True if the text names something that would give the case away and that the player hasn't met yet. */
export function leaks(c: Case, g: Game, text: string): boolean {
  const known = transcript(c, g.log).join("\n").toLowerCase();
  const said = text.toLowerCase();
  return c.truth.spoilers.some((s) => said.includes(s.toLowerCase()) && !known.includes(s.toLowerCase()));
}

export function plainCoach(cause: CauseGrade, fix: FixGrade): string {
  const about = {
    correct: "Your root cause is right.",
    partial: "You're on the right track with the cause, but a link is still missing: what exactly makes it fail?",
    wrong: "The cause doesn't fit all the evidence yet. Which symptom does it leave unexplained?",
    missing: "What is the root cause?",
  }[cause];
  const next = {
    good: "The fix would hold.",
    partial: "The fix eases the symptom, but the same failure can happen again.",
    harmful: "That fix could make things worse. What could go wrong with it?",
    wrong: "That fix wouldn't stop the failure.",
    missing: "What's your fix?",
  }[fix];
  return `${about} ${next}`;
}

/** The first hint that still helps, or a free nudge if the player is past them all. */
export async function nextHint(llm: Llm, c: Case, g: Game): Promise<{ index: number } | { nudge: string }> {
  const left = c.hints.map((h, i) => `${i + 1}. ${h}`).slice(g.hintsSeen);
  const raw = await askJson<{ hint?: unknown; nudge?: unknown }>(llm, {
    system: `${hint}\n${open(c)}\n${truth(c)}`,
    log: transcript(c, g.log),
    ask: tag("remaining_hints", left.join("\n") || "(none left)"),
    effort: "low",
  });
  const n = Number(raw.hint);
  if (Number.isInteger(n) && n > g.hintsSeen && n <= c.hints.length) return { index: n - 1 };
  const nudge = typeof raw.nudge === "string" ? tidy(raw.nudge) : "";
  return { nudge: nudge || "Go back over what's on screen. Which two things should look the same, but don't?" };
}

export async function debrief(llm: Llm, c: Case, g: Game): Promise<Review> {
  const keys = c.evidence.filter((e) => e.role === "key").map((e) => `${e.title} (${revealed(g).has(e.id) ? "seen" : "never seen"}): ${e.note}`);
  const raw = await askJson<Partial<Review>>(llm, {
    system: `${review}\n${open(c)}\n${truth(c)}`,
    log: transcript(c, g.log),
    ask: `Result: ${g.status.replace("_", " ")}. Paid hints: ${g.hintsPaid}. Answers that didn't hold: ${g.misses}.\n\n${tag("key_clues", list(keys))}`,
    effort: "low",
  });
  return { did_well: String(raw.did_well ?? ""), practise: String(raw.practise ?? "") };
}

/** Models sometimes add their own name tag or wrap everything in quotes. */
function tidy(text: string): string {
  return text.trim().replace(/^\**[A-Z][\w .,'-]{0,40}:\**\s+(?=\S)/, (m) => (m === m.toUpperCase() ? "" : m)).replace(/^"([^"]*)"$/s, "$1").trim();
}
