import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "preact/hooks";
import { clientReply, debrief, duckReply, grade, nextHint, route } from "../ai/brain";
import { connect } from "../ai/llm";
import { breached, clock, hintCost, MAX_MISSES, missCost, newGame, revealed, tick } from "../game";
import { replay } from "../replay";
import type { Case, Entry, Game, Settings } from "../types";
import { Avatar, Impact, Sheet, Tag } from "./bits";
import { Debrief } from "./Debrief";
import { Md } from "./md";
import { Terminal } from "./Terminal";

type Mode = "ask" | "duck" | "solve";

interface Props {
  c: Case;
  /** Display name of the case's domain. */
  domain: string;
  saved?: Game;
  settings: Settings;
  onSave: (g: Game) => void;
  onHome: () => void;
  onReplay: () => void;
  onSettings: () => void;
}

const PLACE: Record<Mode, string> = {
  ask: "Ask, or say what to check",
  duck: "What should the duck explain?",
  solve: "What's the cause? How do you fix it?",
};

export function Play({ c, domain, saved, settings, onSave, onHome, onReplay, onSettings }: Props) {
  const [g] = useState<Game>(() => (saved ? structuredClone(saved) : newGame(c, settings.calm)));
  const game = useRef(g).current;
  const [, redraw] = useState(0);
  const [mode, setMode] = useState<Mode>("ask");
  const [text, setText] = useState("");
  const [busy, setBusy] = useState<string>();
  const [failed, setFailed] = useState<{ message: string; retry: () => void }>();
  const [details, setDetails] = useState(false);
  const [handing, setHanding] = useState(false);
  const llm = useMemo(() => connect(settings), [settings]);

  // Entries already there on arrival don't play their animation again.
  const old = useRef(game.log.length).current;
  const played = useRef(new Set<number>()).current;
  const over = game.status !== "open";

  const changed = () => {
    onSave(structuredClone(game));
    redraw((n) => n + 1);
  };
  const push = (...entries: Entry[]) => {
    game.log.push(...entries);
    changed();
  };

  /** Runs one AI step, then the one it returns. If it fails, the player can retry from that step. */
  const step = async (who: string, work: () => Promise<unknown>): Promise<void> => {
    setBusy(who);
    setFailed(undefined);
    try {
      const next = await work();
      setBusy(undefined);
      if (typeof next === "function") next();
    } catch (e) {
      setBusy(undefined);
      setFailed({ message: (e as Error).message, retry: () => step(who, work) });
    }
  };

  const client = c.ticket.from.split(",")[0];
  const duck = () => step("Duck", async () => push({ k: "duck", text: await duckReply(llm, c, game) }));
  const answer = () => step(client, async () => push({ k: "say", who: c.ticket.from, text: await clientReply(llm, c, game) }));

  const investigate = (message: string) =>
    step("Kit", async () => {
      const r = await route(llm, c, game, message);
      if (r.unavailable.length) push({ k: "nofile", items: r.unavailable });
      if (r.evidence.length) push(...r.evidence.map((id) => ({ k: "shell" as const, id })));
      return r.reply === "duck" ? duck : r.reply === "client" || r.evidence.length ? answer : undefined;
    });

  const end = (status: Game["status"]) => {
    game.status = status;
    game.endedAt = Date.now();
    setMode("ask");
    debrief(llm, c, game).then((r) => {
      game.review = r;
      changed();
    }).catch(() => {
      // The personal note is a bonus: the debrief stands without it.
    });
  };

  const showDebrief = () => {
    delete game.replay;
    game.debriefAt = game.log.length;
    game.log.forEach((_, i) => played.add(i));
    stick.current = false;
    changed();
    requestAnimationFrame(() => document.getElementById("debrief")?.scrollIntoView({ block: "start" }));
  };

  const finish = (status: Game["status"]) => {
    end(status);
    showDebrief();
  };

  const typing = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(typing.current), []);

  const nextStep = () => {
    const { who, steps } = game.replay!;
    stick.current = true;
    setBusy(who);
    typing.current = setTimeout(() => {
      setBusy(undefined);
      push(...steps.shift()!);
    }, 700 + Math.random() * 900);
  };

  const handOver = () => {
    setHanding(false);
    setFailed(undefined);
    end("gave_up");
    game.replay = replay(c, game);
    changed();
    nextStep();
  };

  const solve = (message: string) =>
    step("Grading", async () => {
      const v = await grade(llm, c, game);
      if (v.kind === "question") {
        const mine = game.log.findLast((e) => e.k === "you");
        if (mine?.k === "you") delete mine.mode;
        return () => investigate(message);
      }
      game.cause = v.cause;
      game.fix = v.fix;
      const solved = v.cause === "correct" && v.fix === "good";
      if (v.flawed) game.misses++;
      push({ k: "grade", text: v.coach, cause: v.cause, fix: v.fix, cost: v.flawed ? missCost() : 0 });
      if (solved) finish("solved");
      else if (game.misses >= MAX_MISSES) finish("failed");
    });

  const handle = (e: Extract<Entry, { k: "you" }>) => (over ? duck() : e.mode === "duck" ? duck() : e.mode === "solve" ? solve(e.text) : investigate(e.text));

  const say = (message: string, as: Mode = mode) => {
    const e: Entry = { k: "you", text: message, ...(over || as === "ask" ? {} : { mode: as }) };
    stick.current = true;
    push(e);
    if (as === "duck") setMode("ask");
    handle(e as Extract<Entry, { k: "you" }>);
  };

  const send = (e?: Event) => {
    e?.preventDefault();
    const message = text.trim();
    if (!message || busy) return;
    setText("");
    say(message);
  };

  const hint = () =>
    step("Duck", async () => {
      const h = await nextHint(llm, c, game);
      if ("index" in h) {
        game.hintsSeen = h.index + 1;
        game.hintsPaid++;
        push({ k: "hint", text: c.hints[h.index], cost: hintCost() });
      } else push({ k: "hint", text: h.nudge, cost: 0 });
    });

  // A reload in the middle of a turn leaves a message without an answer.
  useEffect(() => {
    const last = game.log.at(-1);
    if (last?.k === "you") setFailed({ message: "You left before this was answered.", retry: () => handle(last) });
  }, []);

  // The clock stops while the AI thinks and while nobody is looking.
  useEffect(() => {
    if (busy || over) return;
    let n = 0;
    const t = setInterval(() => {
      if (document.hidden) return;
      const news = tick(game, c, 1);
      if (news.length) push(...news);
      else if (++n % 5 === 0) changed();
      else redraw((x) => x + 1);
    }, 1000);
    return () => clearInterval(t);
  }, [busy, over]);

  // Follow the thread unless the player has scrolled up to read.
  const thread = useRef<HTMLDivElement>(null);
  const inner = useRef<HTMLDivElement>(null);
  const stick = useRef(!over);
  useLayoutEffect(() => {
    const el = thread.current!;
    let was = 0;
    const follow = () => stick.current && (el.scrollTop = el.scrollHeight);
    // Growing content also widens the gap, so only moving up counts as leaving.
    const seen = () => {
      if (el.scrollHeight - el.scrollTop - el.clientHeight < 80) stick.current = true;
      else if (el.scrollTop < was) stick.current = false;
      was = el.scrollTop;
    };
    const o = new ResizeObserver(follow);
    o.observe(inner.current!);
    o.observe(el);
    el.addEventListener("scroll", seen, { passive: true });
    return () => {
      o.disconnect();
      el.removeEventListener("scroll", seen);
    };
  }, []);

  const left = c.impact.sla_minutes * 60 - game.elapsed;
  // Later messages are the chat with the duck.
  const at = over && !game.replay ? (game.debriefAt ?? game.log.length) : -1;

  const items = [];
  let waiting = false;
  for (let i = 0; i <= game.log.length; i++) {
    if (i === at) items.push(<Debrief key="debrief" c={c} g={game} onHome={onHome} onReplay={() => { onSave(newGame(c, settings.calm)); onReplay(); }} />);
    const e = game.log[i];
    if (!e) break;
    const live = i >= old && !played.has(i);
    items.push(<Line key={i} e={e} c={c} live={live} onDone={() => { played.add(i); redraw((n) => n + 1); }} busy={!!busy} onExplain={over && !game.replay ? undefined : (t) => say(`How do I read "${t}"?`, "duck")} />);
    if (e.k === "shell" && live && c.evidence.some((x) => x.id === e.id)) {
      waiting = true;
      break;
    }
  }

  const facts = <Details c={c} domain={domain} g={game} />;

  return (
    <div class="play">
      <header class="bar">
        <button class="icon" aria-label="All incidents" onClick={onHome}>←</button>
        <button class="where" onClick={() => setDetails(true)}>
          <b>{c.title}</b>
          <small>{game.log.length > 1 ? `${client}, Kit, ${game.replay ? `${game.replay.who}, ` : ""}you` : client} · tap for details</small>
        </button>
        {!game.calm && <div class={`timer ${over ? "" : left <= 0 ? "late" : left < 300 ? "soon" : ""}`} role="timer" aria-label="Time left">{clock(left)}<small>{left <= 0 ? "breached" : "SLA"}</small></div>}
        <button class="icon" aria-label="Settings" onClick={onSettings}>⚙</button>
      </header>
      <Impact c={c} g={game} />
      <div class="columns">
        <main ref={thread} class="thread">
          <div ref={inner} class="inner">
            {items}
            {!waiting && busy && <p class="typing"><i /><i /><i />{busy === "Kit" ? "Kit is on it" : busy === "Grading" ? "Checking your answer" : `${busy} is typing`}</p>}
            {failed && <div class="failed" role="alert"><p>{failed.message}</p><div class="row"><button class="primary" onClick={failed.retry}>Try again</button><button onClick={onSettings}>Settings</button></div></div>}
          </div>
        </main>
        <aside>{facts}</aside>
      </div>
      <form class="composer" onSubmit={send}>
        {mode === "solve" && !over && (
          <div class="mode solve">
            <span>Your answer</span>
            <Tag kind={game.cause}>cause: {game.cause === "missing" ? "?" : game.cause}</Tag>
            <Tag kind={game.fix}>fix: {game.fix === "missing" ? "?" : game.fix}</Tag>
            <button type="button" class="link" onClick={() => setMode("ask")}>Keep digging</button>
          </div>
        )}
        {mode === "duck" && !over && (
          <div class="mode"><span>🦆 Explains any term, tool or output. Free.</span><button type="button" class="link" onClick={() => setMode("ask")}>Cancel</button></div>
        )}
        <div class="field">
          <textarea
            rows={1} value={text} placeholder={over ? "Ask the duck about this one" : PLACE[mode]} aria-label="Message" enterkeyhint="send"
            onInput={(e) => setText(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey && !e.isComposing) send(e);
            }}
          />
          <button class="send" aria-label="Send" disabled={!text.trim() || !!busy}>↑</button>
        </div>
        {!over && mode === "ask" && (
          <div class="tools">
            <button type="button" onClick={() => setMode("duck")}>🦆 Explain</button>
            <button type="button" disabled={!!busy} onClick={hint}>💡 Hint</button>
            <button type="button" disabled={!!busy} onClick={() => setHanding(true)}>Give up</button>
            <button type="button" class="go" onClick={() => setMode("solve")}>Solve</button>
          </div>
        )}
        {game.replay && (
          <div class="tools">
            {game.replay.steps.length > 0 && <button type="button" disabled={!!busy} onClick={showDebrief}>Skip to the answer</button>}
            <button type="button" class="go" disabled={!!busy || waiting} onClick={game.replay.steps.length ? nextStep : showDebrief}>{game.replay.steps.length ? "Next step" : "See the debrief"}</button>
          </div>
        )}
      </form>
      {details && <Sheet title="Incident" onClose={() => setDetails(false)}>{facts}</Sheet>}
      {handing && (
        <Sheet title="Hand over the incident?" onClose={() => setHanding(false)}>
          <p>A senior engineer joins and debugs it in front of you, one step at a time. You get no points for this one.</p>
          <div class="row"><button class="primary" onClick={handOver}>Hand it over</button><button onClick={() => setHanding(false)}>Keep digging</button></div>
        </Sheet>
      )}
    </div>
  );
}

function Line({ e, c, live, busy, onDone, onExplain }: { e: Entry; c: Case; live: boolean; busy: boolean; onDone: () => void; onExplain?: (title: string) => void }) {
  if (e.k === "sys") return <p class="sys">{e.text}</p>;
  if (e.k === "shell") {
    const ev = c.evidence.find((x) => x.id === e.id);
    return ev ? <Message who={e.by ?? "Kit"} role={e.by ? "senior engineer" : "running the commands"}><Terminal ev={ev} live={live} busy={busy} onDone={onDone} onExplain={onExplain && (() => onExplain(ev.title))} /></Message> : null;
  }
  if (e.k === "senior") return <Message who={e.who} role="senior engineer"><p>{e.text}</p></Message>;
  if (e.k === "nofile") return <Message who="Kit" role="running the commands"><p>I can't get that one from here: {e.items.join("; ")}.</p></Message>;
  if (e.k === "you") return <Message who="You" mine role={e.mode === "solve" ? "answer" : e.mode === "duck" ? "to the duck" : undefined}><p>{e.text}</p></Message>;
  if (e.k === "duck") return <Message who="Duck" role="explains"><Md text={e.text} /></Message>;
  if (e.k === "hint") return <Message who="Duck" role={e.cost ? `hint, −${e.cost}` : "free nudge: the written hints wouldn't add anything"}><p>{e.text}</p></Message>;
  if (e.k === "grade")
    return (
      <div class="grade">
        <p class="row"><Tag kind={e.cause}>cause: {e.cause}</Tag><Tag kind={e.fix}>fix: {e.fix}</Tag>{e.cost > 0 && <span class="cost">−{e.cost}</span>}</p>
        <p>{e.text}</p>
      </div>
    );
  const [name, ...rest] = e.who.split(",");
  return <Message who={name} role={rest.join(",").trim() || undefined}><Md text={e.text} /></Message>;
}

function Message({ who, role, mine, children }: { who: string; role?: string; mine?: boolean; children: preact.ComponentChildren }) {
  return (
    <div class={`msg ${mine ? "mine" : ""}`}>
      <Avatar who={who} />
      <div class="body">
        <p class="name"><b>{who}</b>{role && <small>{role}</small>}</p>
        {children}
      </div>
    </div>
  );
}

function Details({ c, domain, g }: { c: Case; domain: string; g: Game }) {
  const seen = c.evidence.filter((e) => revealed(g).has(e.id));
  return (
    <div class="details">
      <p class="row"><Tag kind={c.difficulty}>{c.difficulty}</Tag><Tag>{domain}</Tag>{breached(g, c) && <Tag kind="wrong">SLA breached</Tag>}</p>
      <h3>Impact</h3>
      <p>{c.impact.summary}</p>
      <h3>Environment</h3>
      <p>{c.client.environment}</p>
      <h3>Seen so far</h3>
      {seen.length ? <ul>{seen.map((e) => <li>{e.title}</li>)}</ul> : <p>Nothing yet. Ask Kit to check something.</p>}
      <h3>Scoring</h3>
      <p>You start at 100. A hint costs {hintCost()}, an answer that doesn't hold {missCost()}, a key clue you never saw 5, and a breached SLA at least 10. You have {MAX_MISSES} attempts.</p>
    </div>
  );
}
