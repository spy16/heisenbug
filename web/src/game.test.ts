import { expect, test, vi } from "vitest";
import { grade, leaks, nextHint, parseJson, route, transcript } from "./ai/brain";
import { readLibrary } from "./cases";
import { clock, metricAt, newGame, score, tick } from "./game";
import { replay } from "./replay";
import type { Case, Game } from "./types";

const ev = (id: string, role: "key" | "supporting" | "red_herring") => ({ id, title: `Title ${id}`, command: `run ${id}`, asks: [id], role, note: "n", output: `\noutput of ${id}\n` });
const c: Case = {
  id: "x", title: "Something is slow", category: "security", difficulty: "hard", tags: ["a", "b"],
  hints: ["first", "second", "third"],
  ticket: { from: "Ana, payments", body: "Help" },
  impact: { summary: "Bad", sla_minutes: 10, metrics: [], beats: [{ minute: 2, from: "Boss", text: "Well?" }] },
  client: { persona: "p", environment: "e", knows: ["k"] },
  evidence: [ev("one", "key"), ev("two", "key"), ev("three", "red_herring")],
  truth: { root_cause: "rc", chain: ["a", "b"], fixes: ["f"], bad_fixes: [{ fix: "b", why: "w" }], lesson: "l", spoilers: ["broken cable"] },
};
const played = (part: Partial<Game> = {}): Game => ({ ...newGame(c, false), ...part });

test("a clean solve scores 100 and hard cases count three times", () => {
  const g = played({ status: "solved" });
  g.log.push({ k: "shell", id: "one" }, { k: "shell", id: "two" });
  expect(score(g, c)).toEqual({ lines: [], total: 100, xp: 300 });
});

test("hints, misses, unseen clues and a late finish all cost", () => {
  const g = played({ status: "solved", hintsPaid: 1, misses: 1, elapsed: 13 * 60 });
  g.log.push({ k: "shell", id: "one" });
  expect(score(g, c).total).toBe(100 - 10 - 15 - 5 - 13);
  expect(score({ ...g, status: "gave_up" }, c).total).toBe(0);
  expect(score({ ...g, hintsPaid: 9 }, c).total).toBe(10);
});

test("the clock brings interruptions once and says when the SLA is gone", () => {
  const g = played();
  expect(tick(g, c, 119)).toEqual([]);
  expect(tick(g, c, 1)).toEqual([{ k: "say", who: "Boss", text: "Well?" }]);
  expect(tick(g, c, 479)).toEqual([]);
  expect(tick(g, c, 1)).toHaveLength(1);
  expect(tick(g, c, 60)).toEqual([]);
  expect(tick(played({ calm: true }), c, 9999)).toEqual([]);
});

test("numbers read well", () => {
  expect(metricAt({ label: "", prefix: "$", start: 21400, per_minute: 1250 }, 60)).toBe("$22,650");
  expect(metricAt({ label: "", suffix: "%", start: 31, per_minute: 10, limit: 36 }, 600)).toBe("36%");
  expect(clock(605)).toBe("10:05");
  expect(clock(-5)).toBe("-0:05");
});

test("JSON is found inside chatter", () => {
  expect(parseJson("Thinking {hm} first.\n```json\n{\"a\": {\"b\": 1}}\n```")).toEqual({ a: { b: 1 } });
  expect(() => parseJson("no")).toThrow();
});

test("routing drops invented ids and never leaves the player without an answer", async () => {
  const llm = async () => '{"evidence": ["one", "made-up", "one"], "unavailable": [], "reply": "none"}';
  expect(await route(llm, c, played(), "check one")).toEqual({ evidence: ["one"], unavailable: [], reply: "none" });
  expect((await route(async () => '{"reply": "none"}', c, played(), "hi")).reply).toBe("client");
});

test("a reply that isn't JSON gets one retry", async () => {
  const llm = vi.fn().mockResolvedValueOnce("Sure!").mockResolvedValueOnce('{"evidence": ["two"]}');
  expect((await route(llm, c, played(), "two")).evidence).toEqual(["two"]);
  await expect(route(async () => "Sure!", c, played(), "two")).rejects.toThrow("stronger model");
});

test("coaching never names what the player hasn't found", async () => {
  const g = played();
  g.log.push({ k: "you", mode: "solve", text: "the network is bad" });
  const llm = async () => '{"kind": "answer", "root_cause": "partial", "fix": "missing", "flawed": false, "coach": "Close: it is a broken cable."}';
  expect((await grade(llm, c, g)).coach).not.toContain("cable");
  g.log.push({ k: "you", text: "is it a Broken Cable?" });
  expect(leaks(c, g, "yes, a broken cable")).toBe(false);
});

test("a solved answer is never charged", async () => {
  const g = played();
  g.log.push({ k: "you", mode: "solve", text: "all of it" });
  const v = await grade(async () => '{"kind": "answer", "root_cause": "correct", "fix": "good", "flawed": true, "coach": "Done."}', c, g);
  expect(v.flawed).toBe(false);
});

test("used hints aren't offered again", async () => {
  expect(await nextHint(async () => '{"hint": 1, "nudge": "look closer"}', c, played({ hintsSeen: 1 }))).toEqual({ nudge: "look closer" });
  expect(await nextHint(async () => '{"hint": 3}', c, played({ hintsSeen: 1 }))).toEqual({ index: 2 });
});

test("the AI sees output from the case file only", () => {
  const g = played();
  g.log.push({ k: "shell", id: "one" }, { k: "shell", id: "gone-from-library" });
  expect(transcript(c, g.log).filter((t) => t.startsWith("KIT ran"))).toHaveLength(1);
});

test("any domain in the library works, with or without a display name", () => {
  const lib = readLibrary({ version: 1, categories: { data: "Databases" }, cases: [c, { ...c, id: "y", category: "data" }, { ...c, id: "z", category: "supply-chain" }] });
  expect(lib.categories.map((x) => x.name)).toEqual(["Databases", "Security", "Supply chain"]);
  expect(() => readLibrary({ version: 2, cases: [c] })).toThrow();
});

test("a senior goes through every key clue in order and doesn't rerun what the player has seen", () => {
  const g = played({ status: "gave_up" });
  g.log.push({ k: "shell", id: "two" });
  const { who, steps } = replay(c, g);
  const log = steps.flat();
  expect(steps).toHaveLength(3);
  expect(log[0]).toEqual({ k: "sys", text: `${who} joined the incident` });
  expect(log.filter((e) => e.k === "shell")).toEqual([{ k: "shell", id: "one", by: who }]);
  expect(steps[1]).toHaveLength(1);
  expect(JSON.stringify(steps[1])).toContain("Title two");
  expect(JSON.stringify(steps[2])).toContain(" rc");
  g.log.push(...log);
  expect(score({ ...g, status: "solved" }, c).lines).toEqual([{ label: "1 key clue never seen", points: -5 }]);
});

test("the senior never says the same thing twice or shares a name with the client", () => {
  const long = { ...c, ticket: { from: "John, payments", body: "Help" }, evidence: Array.from({ length: 7 }, (_, i) => ev(`e${i}`, "key")) };
  for (let i = 0; i < 50; i++) {
    const { who, steps } = replay(long, newGame(long, false));
    const said = steps.flat().flatMap((e) => (e.k === "senior" && !e.text.endsWith(" n") ? [e.text] : []));
    expect(new Set(said).size).toBe(said.length);
    expect(who).not.toBe("John");
  }
});
