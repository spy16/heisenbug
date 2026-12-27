import "@fontsource/iosevka/latin-400.css";
import "@fontsource/iosevka/latin-700.css";
import "./style.css";
import { render } from "preact";
import { useEffect, useState } from "preact/hooks";
import { loadCases } from "./cases";
import { score } from "./game";
import { loadSaved, loadSettings, ready, save, saveSettings } from "./store";
import type { Game, Library } from "./types";
import { Home } from "./ui/Home";
import { Play } from "./ui/Play";
import { SettingsSheet } from "./ui/Settings";

const here = () => location.hash.match(/^#\/([a-z0-9-]+)$/)?.[1];

function App() {
  const [library, setLibrary] = useState<Library>();
  const [error, setError] = useState<string>();
  const [settings, setSettings] = useState(loadSettings);
  const [saved, setSaved] = useState(loadSaved);
  const [id, setId] = useState(here);
  const [sheet, setSheet] = useState(false);
  const [round, setRound] = useState(0);

  const load = () => {
    setError(undefined);
    loadCases(setLibrary).catch((e) => setError((e as Error).message));
  };
  useEffect(() => {
    load();
    const go = () => setId(here());
    addEventListener("hashchange", go);
    return () => removeEventListener("hashchange", go);
  }, []);

  const keep = (g: Game) =>
    setSaved((old) => {
      const next = { games: { ...old.games, [g.caseId]: g }, best: { ...old.best } };
      const c = library?.cases.find((x) => x.id === g.caseId);
      if (c && g.status !== "open") {
        const s = score(g, c);
        if (!(next.best[g.caseId]?.xp >= s.xp)) next.best[g.caseId] = { xp: s.xp, total: s.total, solved: g.status === "solved" };
      }
      save(next);
      return next;
    });

  if (!library)
    return (
      <div class="loading">
        <div class="brand">heisenbug</div>
        {error ? <><p>Couldn't load the incidents from GitHub ({error}).</p><button class="primary" onClick={load}>Try again</button></> : <p>Loading incidents…</p>}
      </div>
    );

  const c = library.cases.find((x) => x.id === id);
  const canPlay = ready(settings);
  return (
    <>
      {c && canPlay ? (
        <Play key={`${c.id}-${round}`} c={c} domain={library.categories.find((x) => x.id === c.category)!.name} saved={saved.games[c.id]} settings={settings} onSave={keep} onHome={() => (location.hash = "")} onReplay={() => setRound((n) => n + 1)} onSettings={() => setSheet(true)} />
      ) : (
        <Home library={library} saved={saved} hasKey={canPlay} onSettings={() => setSheet(true)}
          onPlay={(next) => {
            location.hash = `#/${next}`;
            if (!canPlay) setSheet(true);
          }} />
      )}
      {sheet && <SettingsSheet settings={settings} onSave={(s) => { saveSettings(s); setSettings(s); }} onClose={() => setSheet(false)} />}
    </>
  );
}

// Phones shrink the visible area for the keyboard without telling the layout.
const fit = () => {
  const v = visualViewport;
  document.documentElement.style.setProperty("--vh", `${v?.height ?? innerHeight}px`);
  document.documentElement.style.setProperty("--top", `${v?.offsetTop ?? 0}px`);
};
fit();
visualViewport?.addEventListener("resize", fit);
visualViewport?.addEventListener("scroll", fit);

// Fetch both weights now, so a running game never needs this site again.
for (const weight of [400, 700]) document.fonts.load(`${weight} 1em Iosevka`);

render(<App />, document.getElementById("app")!);
