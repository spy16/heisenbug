import type { Case, Difficulty, Library } from "./types";

/** The public library. The second address is a mirror of the same file. */
const SOURCES = [
  "https://raw.githubusercontent.com/spy16/heisenbug/main/cases/cases.json",
  "https://cdn.jsdelivr.net/gh/spy16/heisenbug@main/cases/cases.json",
];
const CACHE = "heisenbug-cases";

export const DIFFICULTIES: Difficulty[] = ["easy", "medium", "hard", "expert"];

const level = (c: Case) => DIFFICULTIES.indexOf(c.difficulty);

export function readLibrary(data: unknown): Library {
  const { version, cases, categories = {} } = (data ?? {}) as { version?: number; cases?: Case[]; categories?: Record<string, string> };
  if (version !== 1 || !Array.isArray(cases) || !cases.length) throw new Error("The case library has a format this version can't read. Reload the page.");
  const count = Map.groupBy(cases, (c) => c.category);
  return {
    cases: [...cases].sort((a, b) => level(a) - level(b) || a.title.localeCompare(b.title)),
    categories: [...count]
      .sort((a, b) => b[1].length - a[1].length || a[0].localeCompare(b[0]))
      .map(([id]) => ({ id, name: categories[id] ?? (id[0].toUpperCase() + id.slice(1)).replaceAll("-", " ") })),
  };
}

/** Calls `show` with the saved copy at once if there is one, then with the newest. */
export async function loadCases(show: (library: Library) => void): Promise<void> {
  const cache = await globalThis.caches?.open(CACHE).catch(() => undefined);
  const saved = await cache?.match(SOURCES[0]);
  let shown = false;
  if (saved) {
    try {
      show(readLibrary(await saved.json()));
      shown = true;
    } catch {
      // An old or damaged copy: fetch a new one.
    }
  }
  let error: unknown;
  for (const url of SOURCES) {
    try {
      const res = await fetch(url, { signal: AbortSignal.timeout(15_000), referrerPolicy: "no-referrer" });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const copy = res.clone();
      show(readLibrary(await res.json()));
      await cache?.put(SOURCES[0], copy).catch(() => {});
      return;
    } catch (e) {
      error = e;
    }
  }
  if (!shown) throw error;
}
