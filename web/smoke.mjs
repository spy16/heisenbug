// Plays one case in a phone-sized browser against the built site, with canned AI replies.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { extname } from "node:path";
import { chromium } from "playwright";

const site = "https://heisenbug.test/";
const type = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".woff2": "font/woff2" };
const csp = readFileSync("dist/_headers", "utf8").match(/Content-Security-Policy: (.*)/)[1];
const cors = { "access-control-allow-origin": "*", "access-control-allow-headers": "*" };
const evidence = (id, role) => ({ id, title: `Output of ${id}`, command: `show ${id}`, asks: [id], role, note: "note", output: `${id}\n`.repeat(25) });
const library = {
  version: 1,
  cases: [{
    id: "smoke", title: "Smoke in the server room", category: "security", difficulty: "hard", tags: ["fire"], hints: ["a", "b", "c"],
    ticket: { from: "Ana, facilities", body: "It smells odd in here." },
    impact: { summary: "Smoke", sla_minutes: 10, metrics: [{ label: "Alarms", start: 1, per_minute: 1 }], beats: [] },
    client: { persona: "calm", environment: "a room", knows: ["it smells"] },
    evidence: [evidence("rack", "key"), evidence("fuse", "key")],
    truth: { root_cause: "THE CAUSE", chain: ["a", "b"], fixes: ["Point it at /etc/letsencrypt/live/api.example.com/a/long/path/with/no/spaces/fullchain.pem"], bad_fixes: [{ fix: "b", why: "w" }], lesson: "Look first.", spoilers: ["xyzzy"] },
  }],
};
const reply = (system, ask) =>
  system.includes("<catalogue>") ? JSON.stringify({ evidence: ask.includes("check") ? ["rack", "fuse"] : [], unavailable: [], reply: "client" })
  : system.includes('"root_cause"') ? JSON.stringify({ kind: "answer", root_cause: "correct", fix: "good", flawed: false, coach: "Right." })
  : system.includes('"did_well"') ? JSON.stringify({ did_well: "WELL DONE", practise: "More." })
  : "A reply that is long enough to wrap a few times on a phone. ".repeat(8);

const browser = await chromium.launch();
const context = await browser.newContext({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });
const calls = { site: 0 };
await context.route("**/*", async (route) => {
  const url = new URL(route.request().url());
  if (url.href.startsWith(site)) {
    calls.site++;
    const path = url.pathname === "/" ? "/index.html" : url.pathname;
    return route.fulfill({ body: readFileSync(`dist${path}`), headers: { "content-type": type[extname(path)] ?? "application/octet-stream", "content-security-policy": csp } });
  }
  if (url.host === "raw.githubusercontent.com") return route.fulfill({ json: library, headers: cors });
  if (route.request().method() === "OPTIONS") return route.fulfill({ status: 204, headers: cors });
  const [system, user] = route.request().postDataJSON().messages;
  return route.fulfill({ json: { choices: [{ message: { content: reply(system.content, user.content.slice(-200)) } }] }, headers: cors });
});
await context.addInitScript(() => localStorage.setItem("hb:settings", JSON.stringify({ provider: "openai", model: "x" })));
await context.addInitScript(() => localStorage.setItem("hb:key", '"sk-test"'));

const page = await context.newPage();
const problems = [];
page.on("console", (m) => m.type() === "error" && problems.push(m.text()));
page.on("pageerror", (e) => problems.push(e.message));

await page.goto(site);
await page.getByRole("button", { name: "Security", exact: true }).waitFor();
await page.getByText("Smoke in the server room").click();
await page.waitForTimeout(500);
const loaded = calls.site;

const say = async (text, settled) => {
  await page.getByLabel("Message").fill(text);
  await page.getByLabel("Send").click();
  await page.locator(settled).waitFor();
  await page.waitForTimeout(150);
};
const gap = () => page.locator(".thread").evaluate((e) => e.scrollHeight - e.scrollTop - e.clientHeight);

await say("hello?", ".msg >> nth=2");
await say("check both", ".msg >> nth=6");
assert.ok((await gap()) < 5, "the thread follows new messages");
await page.locator(".thread").evaluate((e) => (e.scrollTop = 0));
await page.waitForTimeout(100);
assert.ok((await gap()) > 100, "scrolling up is left alone");
await page.getByRole("button", { name: "Solve" }).click();
await say("I know it all", ".review");
const debrief = await page.locator(".debrief").innerText();
for (const text of ["100/100", "300 XP", "THE CAUSE", "WELL DONE", "Look first."]) assert.ok(debrief.replace(/\s*\/\s*/, "/").includes(text), `debrief shows ${text}`);
const wide = await page.locator(".debrief").evaluate((d) => [...d.querySelectorAll("li, p")].filter((e) => e.getBoundingClientRect().right > d.getBoundingClientRect().right).length);
assert.equal(wide, 0, "long words wrap inside the debrief");

// Giving up hands the incident to a senior engineer, who needs no AI.
await page.getByRole("button", { name: "Play it again" }).click();
await page.getByRole("button", { name: "Give up" }).click();
await page.getByRole("button", { name: "Hand it over" }).click();
await page.getByText("joined the incident").waitFor();
await page.getByRole("button", { name: "Next step" }).click();
await page.getByRole("button", { name: "Next step" }).click();
await page.getByText("resolved the incident").waitFor();
assert.equal(await page.locator(".term").count(), 2, "the senior runs every key check");
assert.ok((await gap()) < 5, "the thread follows the senior");
assert.equal(calls.site, loaded, "nothing is fetched from the site once it has loaded");
await page.reload();
await page.getByRole("button", { name: "See the debrief" }).click();
await page.getByText("Incident handed over").waitFor();
assert.deepEqual(problems, []);
await browser.close();
console.log("smoke test passed");
