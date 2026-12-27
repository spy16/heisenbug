import type { ComponentChildren } from "preact";
import { useEffect, useRef } from "preact/hooks";
import { metricAt } from "../game";
import type { Case, Game } from "../types";

export function Avatar({ who }: { who: string }) {
  if (who === "Duck") return <span class="avatar duck" aria-hidden="true">🦆</span>;
  const name = who.split(",")[0];
  const initials = name.split(/\s+/).slice(0, 2).map((w) => w[0]).join("").toUpperCase();
  const hue = [...name].reduce((h, ch) => (h * 31 + ch.charCodeAt(0)) % 360, 7);
  return <span class="avatar" style={{ "--hue": who === "You" ? 262 : who === "Kit" ? 172 : hue }} aria-hidden="true">{initials}</span>;
}

export function Tag({ kind, children }: { kind?: string; children: ComponentChildren }) {
  return <span class={`tag ${kind ?? ""}`}>{children}</span>;
}

/** A panel over the page: from the bottom on a phone, centred on a wide screen. */
export function Sheet({ title, onClose, children }: { title: string; onClose: () => void; children: ComponentChildren }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    ref.current?.showModal();
  }, []);
  return (
    <dialog ref={ref} class="sheet" onClose={onClose} onClick={(e) => e.target === e.currentTarget && e.currentTarget.close()}>
      <div class="sheet-body">
        <header>
          <h2>{title}</h2>
          <button class="icon" aria-label="Close" onClick={() => ref.current?.close()}>✕</button>
        </header>
        {children}
      </div>
    </dialog>
  );
}

export function Impact({ c, g }: { c: Case; g: Game }) {
  return (
    <dl class="impact">
      {c.impact.metrics.map((m) => (
        <div>
          <dt>{m.label}</dt>
          <dd class={g.status === "open" && !g.calm ? "live" : ""}>{metricAt(m, g.elapsed)}</dd>
        </div>
      ))}
    </dl>
  );
}
