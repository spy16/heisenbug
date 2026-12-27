export type Difficulty = "easy" | "medium" | "hard" | "expert";

export interface Metric {
  label: string;
  prefix?: string;
  suffix?: string;
  start: number;
  per_minute: number;
  limit?: number;
}

export interface Evidence {
  id: string;
  title: string;
  command: string;
  asks: string[];
  role: "key" | "supporting" | "red_herring";
  note: string;
  output: string;
}

export interface Library {
  cases: Case[];
  /** Domains with their display names, most cases first. */
  categories: { id: string; name: string }[];
}

/** A case file, as built by the heisenbug-cases repo. */
export interface Case {
  id: string;
  title: string;
  /** Any slug: the library decides which domains exist. */
  category: string;
  difficulty: Difficulty;
  tags: string[];
  hints: string[];
  ticket: { from: string; body: string };
  impact: { summary: string; sla_minutes: number; metrics: Metric[]; beats: { minute: number; from: string; text: string }[] };
  client: { persona: string; environment: string; knows: string[] };
  evidence: Evidence[];
  truth: {
    root_cause: string;
    chain: string[];
    fixes: string[];
    bad_fixes: { fix: string; why: string }[];
    lesson: string;
    spoilers: string[];
  };
}

export type CauseGrade = "correct" | "partial" | "wrong" | "missing";
export type FixGrade = "good" | "partial" | "harmful" | "wrong" | "missing";

export type Entry =
  | { k: "you"; text: string; mode?: "solve" | "duck" }
  | { k: "say"; who: string; text: string }
  /** `by` is the senior engineer, once the incident is handed over. Otherwise Kit ran it. */
  | { k: "shell"; id: string; by?: string }
  | { k: "senior"; who: string; text: string }
  | { k: "nofile"; items: string[] }
  | { k: "duck"; text: string }
  | { k: "hint"; text: string; cost: number }
  | { k: "grade"; text: string; cause: CauseGrade; fix: FixGrade; cost: number }
  | { k: "sys"; text: string };

export interface Review {
  did_well: string;
  practise: string;
}

export interface Game {
  caseId: string;
  status: "open" | "solved" | "failed" | "gave_up";
  startedAt: number;
  endedAt?: number;
  /** Seconds on the clock. It stops while the AI thinks and while the tab is hidden. */
  elapsed: number;
  calm: boolean;
  log: Entry[];
  /** Hints from the case file already shown or skipped. */
  hintsSeen: number;
  hintsPaid: number;
  /** Answers that were wrong or would not hold. */
  misses: number;
  cause: CauseGrade;
  fix: FixGrade;
  beats: number;
  review?: Review;
  /** After giving up: what the senior engineer has yet to show. */
  replay?: { who: string; steps: Entry[][] };
  /** Where in the log the debrief sits. */
  debriefAt?: number;
}

export type Provider = "anthropic" | "openai" | "google" | "openrouter" | "local";

export interface Settings {
  provider: Provider;
  key: string;
  model: string;
  /** Only for `local`. */
  baseUrl: string;
  /** False keeps the key only until the tab closes. */
  remember: boolean;
  calm: boolean;
  /** The model accepts an effort setting (Claude only). */
  effort: boolean;
}
