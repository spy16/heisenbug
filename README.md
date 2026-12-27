# heisenbug

Practise debugging production incidents. You get a ticket from a stressed
client. Ask questions, have commands run in plain words, rule out the wrong
leads, then name the root cause and a fix. Meanwhile the SLA clock runs, the
damage grows and people keep interrupting you.

An AI plays the people and grades your answer. It never makes up the incident:
every case has a fixed cause and pre-written evidence.

| | |
|---|---|
| **Web** ([`web/`](web)) | [heisenbug.spy16.in](https://heisenbug.spy16.in), on phone or desktop, with your own AI key |
| **Terminal** (this folder) | a Rust app |
| **Cases** (`cases/`) | shared by both, in [heisenbug-cases](https://github.com/spy16/heisenbug-cases) |

## Web

Static files and no server: the browser talks to the AI provider directly, so the
player's key never reaches us. `web/public/_headers` makes the browser enforce it,
by listing the only addresses the page may contact. The case library is read from
GitHub, so a new case needs no deploy.

```sh
cd web && npm install
npm run dev
npm test            # rules and prompts plumbing
npm run smoke       # plays a case in a real browser (npx playwright install chromium)
npm run deploy      # both of the above, then Cloudflare
```

The AI's instructions are in `web/src/ai/prompts/`.

## Terminal

You need a recent stable Rust toolchain.

```sh
git submodule update --init  # fetches the cases
cargo install --path .     # keep this folder: cases and prompts are read from it
heisenbug
```

Press `m` to choose a model, written as `vendor/model`:

| Model | Needs |
|---|---|
| `anthropic/claude-opus-5-6` | `ANTHROPIC_API_KEY` |
| `openai/<model>` | `OPENAI_API_KEY` |
| `gemini/<model>`, `openrouter/<model>`, `groq/<model>`, ... | that vendor's usual key variable |
| `ollama/<model>` | a running Ollama, no key |
| `llamacpp/<model>` plus an endpoint | any OpenAI-compatible server |

Models are reached through [rig](https://github.com/0xPlaygrounds/rig). Keys are
read from the environment and never saved. `heisenbug doctor` checks the
connection. Small local models may struggle to follow the rules; you can set a
stronger judge model separately.

With a hosted model, your messages and the case text are sent to that provider.

## Pick what to practise

```sh
heisenbug --tag scylladb --tag kafka     # cases with any of these tags
heisenbug --category network --difficulty hard
heisenbug --calm                         # no clock, no interruptions
heisenbug play disk-full-numbers-disagree
heisenbug tags
```

Inside the app, use `t` for tags, `c` category, `d` difficulty, `/` search,
`u` unsolved only and `r` for a random case.

## Scoring

You start at 100 and lose 10 per hint, 15 per extra attempt, 5 per key clue you
never looked at, and 10 for breaching the SLA plus 1 per minute after that (30 at
most). Harder cases multiply the score into more XP. The clock stops while the
model is thinking. You can leave at any time and resume later.

Stuck on the web version? Give up, and a senior engineer joins and debugs the case
in front of you, step by step. That replay is built from the case file, not by AI.

## Write a case

See [heisenbug-cases](https://github.com/spy16/heisenbug-cases) (spoilers!). To
bring new cases into the terminal game, run `git submodule update --remote cases`
and then `heisenbug validate`.

The terminal game's AI instructions are in `prompts/`. Changes to cases and
prompts apply on the next start, without recompiling.

## Files

Settings are in `heisenbug/config.toml` in your config folder, and history is in
`heisenbug/history.db` in your data folder (`~/.config` and `~/.local/share` on
Linux). Override them with `HEISENBUG_CONFIG`, `HEISENBUG_DB` and `HEISENBUG_HOME`
(the folder that holds `cases/` and `prompts/`).
