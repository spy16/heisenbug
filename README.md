# heisenbug

Practise debugging production incidents. You get a ticket from a stressed client. Ask questions, have commands run in plain words, rule out the wrong leads, then name the root cause and a fix. Meanwhile the SLA clock runs and the damage grows.

An AI plays the people and grades your answer. It never makes up the incident: every case has a fixed cause and pre-written evidence. There are [30 cases](cases/index.md) so far, on Linux, networking, databases, queues and containers.

## Play in the browser

**[heisenbug.spy16.in](https://heisenbug.spy16.in)**, on a phone or a computer. You need an API key from Anthropic, OpenAI, Gemini or OpenRouter, or a model running on your own machine.

The site is static files with no server. Your key stays in your browser and goes only to the provider you chose. The browser enforces that: [`_headers`](web/public/_headers) lists the only addresses the page may contact.

## Play in your own AI assistant

No site and no API key: a [skill](skills/heisenbug/SKILL.md) turns your assistant into the game master.

**Claude Code**

```
/plugin marketplace add spy16/heisenbug
/plugin install heisenbug@heisenbug
```

**Codex, Cursor, Gemini CLI and others**

```sh
npx skills add spy16/heisenbug
```

**Claude app:** upload a ZIP of the [`skills/heisenbug`](skills/heisenbug) folder as a skill. Code execution must be on and able to reach `raw.githubusercontent.com`, where the cases are.

Then say "give me an incident to debug", or name a topic or difficulty. It downloads one case at a time and keeps your scores in `~/.heisenbug/log.md`.

## Scoring

You start at 100 and lose 10 per hint, 15 per wrong answer, 5 per key clue you never looked at, and 10 or more for breaching the SLA. Harder cases multiply the score into more XP. The third wrong answer ends the case.

Stuck? Give up, and a senior engineer joins and debugs it in front of you, step by step.

## Add a case

Cases are plain text files, and new topics are welcome. See [`cases/`](cases) for the format and what makes a good one. A merged case is playable within minutes.

## Develop

```sh
cd web && npm install
npm run dev
npm test
npm run smoke       # plays a case in a real browser (npx playwright install chromium)
npm run deploy      # both of the above, then Cloudflare
```

The instructions for the AI are in [`web/src/ai/prompts/`](web/src/ai/prompts).
