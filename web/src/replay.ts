import { revealed } from "./game";
import type { Case, Entry, Game } from "./types";

const SENIORS = ["John", "Priya", "Marek", "Aisha", "Elena", "Tunde", "Mei", "Diego"];

const LINES = {
  hello: [
    "Hi, I'm in. I've read the thread, let me take it from here.",
    "Hey, thanks for pulling me in. This is a good one.",
    "Hi all. I'll share my screen and say what I'm thinking as I go.",
    "No shame in handing over. Let's walk through it together.",
    "Hi. You've done the talking, so I'll go straight to the terminal.",
  ],
  first: [
    "I'd start here.",
    "Before I guess anything, I want to see this.",
    "Facts first. Let me run this.",
    "This is the first thing I'd look at.",
  ],
  next: [
    "That raises the next question, so let me check.",
    "Good, that narrows it down. Next one.",
    "Now I want to see it from another side.",
    "That's a clue, not proof yet. One more look.",
    "Let me follow that.",
    "Okay. What else would have to be true? Let me check.",
    "This is where I'd go next.",
  ],
  last: [
    "One more, and I think we have it.",
    "Last check, to be sure.",
    "If I'm right, this will show it.",
  ],
  seen: [
    "You already pulled “{title}”, so I don't need to run it again.",
    "“{title}” is further up. That was a good one to ask for.",
    "You had this one already: “{title}”. Here's how I read it.",
    "Scroll up to “{title}”. You were on the right track there.",
  ],
  read: [
    "Here's what I see.",
    "Look closely at this one.",
    "This tells me something.",
    "Take a moment with that output.",
    "Okay, so.",
    "This is worth reading twice.",
  ],
  cause: ["That's all I need.", "Okay, the pieces fit.", "That settles it.", "And there it is."],
  fix: ["So here's what I'd do.", "Now the fix.", "This is how we get out of it."],
};

/**
 * A senior engineer takes over and works through the key evidence in file order.
 * It is all written beforehand: the reasoning comes from the case, the small talk from the lines above.
 */
export function replay(c: Case, g: Game, random = Math.random): NonNullable<Game["replay"]> {
  const draw = (from: string[]) => from.splice(Math.floor(random() * from.length), 1)[0];
  const decks: Partial<typeof LINES> = {};
  const line = (kind: keyof typeof LINES) => {
    if (!decks[kind]?.length) decks[kind] = [...LINES[kind]];
    return draw(decks[kind]!);
  };

  // Nobody should share a name with somebody in the incident.
  const known = JSON.stringify(c);
  const who = draw(SENIORS.filter((name) => !known.includes(name)));
  const say = (...parts: string[]): Entry => ({ k: "senior", who, text: parts.join(" ") });

  const had = revealed(g);
  const keys = c.evidence.filter((e) => e.role === "key");
  const steps = keys.map((e, i): Entry[] =>
    had.has(e.id)
      ? [say(line("seen").replace("{title}", () => e.title), e.note)]
      : [say(line(i === 0 ? "first" : i === keys.length - 1 ? "last" : "next")), { k: "shell", id: e.id, by: who }, say(line("read"), e.note)],
  );
  steps.push([say(line("cause"), c.truth.root_cause), say(line("fix"), c.truth.fixes[0]), { k: "sys", text: `${who} resolved the incident` }]);
  steps[0].unshift({ k: "sys", text: `${who} joined the incident` }, say(line("hello")));
  return { who, steps };
}
