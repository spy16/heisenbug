import type { Game, Settings } from "./types";

const read = <T,>(area: Storage, key: string): T | undefined => {
  try {
    return JSON.parse(area.getItem(key) ?? "null") ?? undefined;
  } catch {
    return undefined;
  }
};

const write = (area: Storage, key: string, value: unknown) => {
  try {
    area.setItem(key, JSON.stringify(value));
  } catch {
    // Storage is full or blocked: the game goes on, it just isn't saved.
  }
};

const DEFAULTS: Settings = {
  provider: "anthropic", key: "", model: "", baseUrl: "http://localhost:11434/v1", remember: true, calm: false, effort: false,
};

export function loadSettings(): Settings {
  const saved = read<Partial<Settings>>(localStorage, "hb:settings");
  return { ...DEFAULTS, ...saved, key: read<string>(sessionStorage, "hb:key") ?? read<string>(localStorage, "hb:key") ?? "" };
}

export function saveSettings({ key, ...rest }: Settings) {
  write(localStorage, "hb:settings", rest);
  const [keep, drop] = rest.remember ? [localStorage, sessionStorage] : [sessionStorage, localStorage];
  drop.removeItem("hb:key");
  if (key) write(keep, "hb:key", key);
  else keep.removeItem("hb:key");
}

export const ready = (s: Settings) => !!s.model && (s.provider === "local" || !!s.key);

/** Finished games stay as the record; replaying a case keeps its best XP. */
export interface Saved {
  games: Record<string, Game>;
  best: Record<string, { xp: number; total: number; solved: boolean }>;
}

export const loadSaved = (): Saved => ({ games: {}, best: {}, ...read<Partial<Saved>>(localStorage, "hb:games") });
export const save = (s: Saved) => write(localStorage, "hb:games", s);
