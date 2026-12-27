import { score, WEIGHT } from "../game";
import { revealed } from "../game";
import type { Case, Game } from "../types";
import { Tag } from "./bits";

const VERDICT = { solved: "Incident resolved", failed: "Out of attempts", gave_up: "Incident handed over", open: "" };
const ROLE = { key: "key clue", supporting: "helpful", red_herring: "red herring" };

export function Debrief({ c, g, onReplay, onHome }: { c: Case; g: Game; onReplay: () => void; onHome: () => void }) {
  const s = score(g, c);
  const seen = revealed(g);
  const evidence = [...c.evidence].sort((a, b) => Number(seen.has(b.id)) - Number(seen.has(a.id)) || Number(b.role === "key") - Number(a.role === "key"));
  return (
    <article class={`debrief ${g.status}`} id="debrief">
      <header>
        <h2>{VERDICT[g.status]}</h2>
        <div class="total">{s.total}<small>/100</small></div>
      </header>
      {g.status === "solved" ? (
        <p class="xpline">{s.lines.map((l) => <span>{l.label} {l.points}</span>)}<b>{s.xp} XP</b><span>{c.difficulty} counts ×{WEIGHT[c.difficulty]}</span></p>
      ) : <p>No points this time. Here's what was going on.</p>}

      <h3>Root cause</h3>
      <p>{c.truth.root_cause}</p>
      <h3>How it unfolded</h3>
      <ol>{c.truth.chain.map((x) => <li>{x}</li>)}</ol>

      {g.review ? (
        <div class="review">
          {g.review.did_well && <p><b>You did well:</b> {g.review.did_well}</p>}
          {g.review.practise && <p><b>To practise:</b> {g.review.practise}</p>}
        </div>
      ) : null}

      <h3>Fixes that hold</h3>
      <ul>{c.truth.fixes.map((x) => <li>{x}</li>)}</ul>
      <h3>Tempting, but no</h3>
      <ul>{c.truth.bad_fixes.map((x) => <li><b>{x.fix}:</b> {x.why}</li>)}</ul>

      <h3>The evidence</h3>
      <div class="evidence">
        {evidence.map((e) => (
          <details>
            <summary><span class={seen.has(e.id) ? "seen" : "unseen"}>{seen.has(e.id) ? "✓" : "✗"}</span><span>{e.title}</span><Tag kind={e.role}>{ROLE[e.role]}</Tag></summary>
            <p>{e.note}</p>
            <pre>{`$ ${e.command}\n${e.output.replace(/^\n|\s+$/g, "")}`}</pre>
          </details>
        ))}
      </div>

      <blockquote>{c.truth.lesson}</blockquote>
      <p class="after">Still curious? Keep asking below: the duck knows the answer now.</p>
      <div class="row"><button class="primary" onClick={onHome}>Next incident</button><button onClick={onReplay}>Play it again</button></div>
    </article>
  );
}
