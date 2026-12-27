import { useEffect, useMemo, useState } from "preact/hooks";
import type { Evidence } from "../types";

const calmMotion = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Kit's shared terminal: types the command, then prints the output. Tap to skip. */
export function Terminal({ ev, live, busy, onDone, onExplain }: { ev: Evidence; live: boolean; busy: boolean; onDone: () => void; onExplain?: () => void }) {
  const lines = useMemo(() => ev.output.replace(/\s+$/, "").replace(/^\n/, "").split("\n"), [ev]);
  const pause = 9; // steps between pressing enter and the first line
  const perStep = Math.max(1, Math.ceil(ev.command.length / 60));
  const typing = Math.ceil(ev.command.length / perStep);
  const end = typing + pause + lines.length;
  const [step, setStep] = useState(live && !calmMotion() ? 0 : end);
  const done = step >= end;

  useEffect(() => {
    if (done) {
      if (live) onDone();
      return;
    }
    const t = setTimeout(() => setStep((s) => s + 1), step < typing ? 18 + Math.random() * 34 : step < typing + pause ? 50 : 35);
    return () => clearTimeout(t);
  }, [step, done]);

  const typed = ev.command.slice(0, step * perStep);
  const shown = Math.max(0, step - typing - pause);
  return (
    <figure class="term">
      <figcaption><span class={done ? "dot" : "dot on"} />{ev.title}</figcaption>
      <div class="screen" onClick={() => !done && setStep(end)}>
        <div class="cmd"><span class="ps">$ </span>{typed}{step <= typing && <span class="caret" />}</div>
        {shown > 0 && <pre tabIndex={0}>{lines.slice(0, shown).join("\n")}</pre>}
      </div>
      {done && onExplain && <button class="link" disabled={busy} onClick={onExplain}>🦆 How do I read this?</button>}
    </figure>
  );
}
