# heisenbug cases

Production incidents to debug, played at [heisenbug.spy16.in](https://heisenbug.spy16.in).

**Every file here gives the answer away.** Play first, read later.

The game loads `cases.json` from `main`, so a merged case is playable within minutes.

## Add or improve a case

1. Write `<category>/<id>.toml`, using any existing case as the template. A new category is just a new folder, such as `security/`, and tags are free-form: both appear in the game by themselves. `categories.json` holds a nicer display name if one is needed.
2. Run `npm install` once, then `npm run build`. It validates every case and rewrites `cases.json`.
3. Commit both files and open a pull request.

Top-level keys such as `hints` must come before the first `[table]`: that is how TOML works.

## What makes a good case

**It is real.** The failure happens in practice, and the root cause fully explains every symptom, number and timestamp. Output looks exactly like the real tool's, columns included.

**It adds up.** Dates, rates, sizes, process ids and host names agree across the ticket, metrics, `knows` and all evidence. Somebody will check the arithmetic, because that is how they solve it.

**Sensible questions get an answer.** The most common complaint from players is asking for something reasonable and being told there is nothing on file. Think of the first ten things a good engineer would check, and have evidence for them: 10 to 14 items. Always cover

- the logs of the thing that fails, and the exact error the client sees
- whether it is restarting, and its CPU, memory and disk
- the settings of whatever turns out to matter, not only its symptoms
- what changed recently

Each of these is `key`, `supporting` or `red_herring`. A red herring rules something out: it is honest output that looks normal, or looks suspicious and isn't.

**Nobody gives it away.** The client reports symptoms and facts, never the diagnosis. "What changed?" should pay off, but in their words and without the link being made. List phrases that would reveal the cause in `truth.spoilers`; the check fails if one of them appears anywhere a player can see early.

**It teaches one thing.** `lesson` is the sentence you'd want to remember in a year.

| Field | Notes |
| --- | --- |
| `difficulty` | `easy`: one or two checks lead there. `medium`: a short chain. `hard`: the obvious explanation is wrong. `expert`: needs deep knowledge of one system |
| `tags` | Shown before play. Tag the topic, never the cause |
| `hints` | Three, from a nudge to nearly the answer |
| `impact` | `per_minute` may be negative. `beats` are people interrupting: a manager, a customer, someone proposing a bad idea |
| `client.knows` | Everything the client can say when asked. The AI that plays them never sees the truth |
| `evidence.asks` | Plain words somebody might type or dictate |
| `evidence.note` | What it meant, in sentences somebody could say aloud. Shown in the debrief. If the player gives up, a senior engineer goes through the `key` evidence in file order and says these notes, so put it in the order you would check it |
| `truth.bad_fixes` | Tempting and wrong or harmful, with the reason |

Use made-up companies and people, documentation IP ranges (`192.0.2.0/24`, `198.51.100.0/24`, `203.0.113.0/24`) for public addresses, and nothing from a real employer.
