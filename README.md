# heisenbug

Practise debugging production incidents in your terminal.

You get a ticket from a stressed client. Ask questions, run commands in plain
words, rule out the wrong leads, then submit a root cause and a fix. Meanwhile
the SLA clock runs, the damage grows and people keep interrupting you.

An AI plays the client and grades your answer. It never makes up the incident:
every case has a fixed cause and pre-written evidence.

## Play

You need a recent stable Rust toolchain.

```sh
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

## Write a case

Add `cases/<category>/<id>.toml`, using an existing case as the template
(spoilers!), and run `heisenbug validate`. The validator checks that a case is
complete and that nothing the player sees early contains one of its `spoilers`.

- `evidence.role` is `key`, `supporting` or `red_herring`. Missing a key item costs points.
- `evidence.asks` lists plain-language ways to ask for it.
- `client.knows` is everything the client can say. The AI playing the client never sees the truth.
- Tags are visible before play, so tag the topic and not the cause.

The AI's instructions are in `prompts/`. Changes to cases and prompts apply on
the next start, without recompiling.

## Files

Settings are in `heisenbug/config.toml` in your config folder, and history is in
`heisenbug/history.db` in your data folder (`~/.config` and `~/.local/share` on
Linux). Override them with `HEISENBUG_CONFIG`, `HEISENBUG_DB` and `HEISENBUG_HOME`
(the folder that holds `cases/` and `prompts/`).
