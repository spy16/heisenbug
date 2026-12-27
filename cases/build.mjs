// Validates every case and writes cases.json, which the web game loads, and index.md,
// a list without spoilers for people and for the skill.
//   node build.mjs           validate and write
//   node build.mjs --check   validate, and fail if a written file is out of date
//   node build.mjs <file>…   validate only these files, write nothing
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { parse } from "smol-toml";

const DIFFICULTIES = ["easy", "medium", "hard", "expert"];
const ROLES = ["key", "supporting", "red_herring"];

const S = "string", N = "number";
const SHAPE = {
  id: S, title: S, category: S, difficulty: DIFFICULTIES, tags: [S], hints: [S],
  ticket: { from: S, body: S },
  impact: {
    summary: S, sla_minutes: N,
    metrics: [{ label: S, "prefix?": S, "suffix?": S, start: N, per_minute: N, "limit?": N }],
    beats: [{ minute: N, from: S, text: S }],
  },
  client: { persona: S, environment: S, knows: [S] },
  evidence: [{ id: S, title: S, command: S, asks: [S], role: ROLES, note: S, output: S }],
  truth: { root_cause: S, chain: [S], fixes: [S], bad_fixes: [{ fix: S, why: S }], lesson: S, spoilers: [S] },
};

function shape(value, want, at, out) {
  if (typeof want === "string") {
    if (typeof value !== want) out.push(`${at}: expected a ${want}`);
    else if (want === S && !value.trim()) out.push(`${at}: is empty`);
  } else if (Array.isArray(want) && want.length > 1) {
    if (!want.includes(value)) out.push(`${at}: must be one of ${want.join(", ")}`);
  } else if (Array.isArray(want)) {
    if (!Array.isArray(value)) out.push(`${at}: expected a list`);
    else value.forEach((v, i) => shape(v, want[0], `${at}[${i}]`, out));
  } else if (typeof value !== "object" || value === null || Array.isArray(value)) {
    out.push(`${at}: expected a table`);
  } else {
    const known = new Set();
    for (const [name, inner] of Object.entries(want)) {
      const key = name.replace("?", "");
      known.add(key);
      if (key in value) shape(value[key], inner, at ? `${at}.${key}` : key, out);
      else if (key === name) out.push(`${at ? `${at}.` : ""}${key}: is missing`);
    }
    for (const key of Object.keys(value)) if (!known.has(key)) out.push(`${at ? `${at}.` : ""}${key}: unknown field`);
  }
}

function problems(c) {
  const out = [];
  shape(c, SHAPE, "", out);
  if (out.length) return out;
  const need = (ok, message) => ok || out.push(message);
  const slug = (s) => /^[a-z0-9-]+$/.test(s);
  const count = (role) => c.evidence.filter((e) => e.role === role).length;

  need(slug(c.id), "id is not a slug");
  need(c.tags.length >= 2 && c.tags.every(slug), "needs at least 2 tags, all slugs");
  need(c.evidence.every((e) => slug(e.id) && e.asks.length), "evidence needs slug ids and asks");
  need(new Set(c.evidence.map((e) => e.id)).size === c.evidence.length, "duplicate evidence id");
  need(c.evidence.length >= 6, "needs at least 6 evidence");
  need(count("key") >= 2 && count("red_herring") >= 1, "needs 2 key evidence and a red herring");
  need(c.hints.length >= 3 && c.client.knows.length >= 3, "needs 3 hints and 3 things the client knows");
  need(c.truth.chain.length >= 2 && c.truth.fixes.length && c.truth.bad_fixes.length, "needs a chain, a fix and a bad fix");
  need(c.truth.spoilers.length, "needs spoiler phrases");
  need(c.impact.sla_minutes >= 5 && c.impact.metrics.length >= 2 && c.impact.beats.length >= 2, "needs an SLA of 5+ minutes, 2 metrics and 2 beats");
  need(c.impact.beats.every((b, i, all) => !i || all[i - 1].minute <= b.minute), "beats are out of order");

  // Everything the player or the AI client can see before the debrief.
  const open = [
    ["title", c.title], ["ticket", c.ticket.body], ["impact", c.impact.summary],
    ["persona", c.client.persona], ["environment", c.client.environment],
    ...c.tags.map((t) => ["tags", t]), ...c.client.knows.map((k) => ["client.knows", k]),
    ...c.impact.metrics.map((m) => ["metrics", m.label]), ...c.impact.beats.map((b) => ["beats", b.text]),
    ...c.evidence.map((e) => ["evidence title", e.title]),
  ];
  for (const s of c.truth.spoilers)
    for (const [place, text] of open)
      need(!text.toLowerCase().includes(s.toLowerCase()), `${place} gives away "${s}"`);
  return out;
}

const root = import.meta.dirname;
const args = process.argv.slice(2);
const named = args.filter((a) => !a.startsWith("--"));
// Every folder with cases in it is a category: adding one needs no other change.
const folders = readdirSync(root, { withFileTypes: true }).filter((d) => d.isDirectory() && /^[a-z0-9-]+$/.test(d.name) && d.name !== "node_modules").map((d) => d.name).sort();
const files = named.length ? named : folders.flatMap((dir) => readdirSync(join(root, dir)).filter((f) => f.endsWith(".toml")).sort().map((f) => join(root, dir, f)));
// Display names, only where capitalising the folder name isn't enough.
const names = JSON.parse(readFileSync(join(root, "categories.json"), "utf8"));

const cases = [], ids = new Set();
let broken = 0;
for (const file of files) {
  let found;
  try {
    const c = parse(readFileSync(file, "utf8"));
    found = problems(c);
    if (`${c.id}.toml` !== basename(file)) found.push("file name must match id");
    if (basename(dirname(resolve(file))) !== c.category) found.push("folder must match category");
    if (ids.has(c.id)) found.push("duplicate id");
    ids.add(c.id);
    cases.push(c);
  } catch (e) {
    found = [e.message];
  }
  if (found.length) broken++;
  for (const p of found) console.error(`${file}: ${p}`);
}
if (broken) {
  console.error(`${broken} of ${files.length} cases need fixing`);
  process.exit(1);
}
console.log(`${files.length} cases, all valid`);

if (!named.length) {
  const rows = [...cases]
    .sort((a, b) => DIFFICULTIES.indexOf(a.difficulty) - DIFFICULTIES.indexOf(b.difficulty) || a.id.localeCompare(b.id))
    .map((c) => `| ${c.category}/${c.id}.toml | ${c.title} | ${c.difficulty} | ${c.tags.join(", ")} |`);
  const written = {
    "cases.json": `${JSON.stringify({ version: 1, categories: names, cases })}\n`,
    "index.md": `# ${cases.length} cases\n\nThis list has no spoilers. The files it names give the answers away.\n\n| File | Title | Difficulty | Tags |\n| --- | --- | --- | --- |\n${rows.join("\n")}\n`,
  };
  for (const [name, text] of Object.entries(written)) {
    const target = join(root, name);
    if (!args.includes("--check")) writeFileSync(target, text);
    else if (!existsSync(target) || readFileSync(target, "utf8") !== text) {
      console.error(`${name} is out of date: run \`npm run build\``);
      process.exitCode = 1;
    }
  }
}
