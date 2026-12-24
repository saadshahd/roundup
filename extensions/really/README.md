# really

A `decide` Extension on [`@saadshahd/really`](https://www.npmjs.com/package/@saadshahd/really). It answers two decision points:

| Point | Question | Decision | Scenarios |
| --- | --- | --- | --- |
| `stopJudge` | Does the last message ask the user something? (A7180b) | `stop-asks@1`, gated at 0.8 and 0.2 | ED11–ED14 |
| `permissionAdvice` | Would the user allow this tool call? (PVA1) | `warden-wait@2` from really's lab; yes is one less the highest risk | ED15 |

Each answer gives up after 5 s. The stop judge sends the model the closing paragraph of the agent's last message; the advisor sends the tool and its input, never the folder.

## Settings

| Setting | Default | What it does |
| --- | --- | --- |
| Stop judge | on | The provider's answer decides an unclear stop; Claude Haiku reads one it is unsure of |
| Permission advice | off | Each child permission prompt gets a verdict in `decide.log`; a risk at or under 0.2 allows the prompt within 3 s, and every other prompt waits for the user |
| Decision model | `typesafe/jev-latest` | A `typesafe/`, `openrouter/` or `openai/` model |
| Decision-model key | empty | Saved in the Keychain and read when a question is asked; empty, really reads `TYPESAFE_API_KEY`, `OPENROUTER_API_KEY` or `OPENAI_API_KEY` by the model's vendor |
| Gateway address | empty | An OpenAI-compatible gateway's URL; set, it needs no key |
| Gateway headers | none | Header names and values sent on every call; each value stays in the Keychain |
| Command that prints a token | empty | Runs in your login shell once you press Allow for "Run a command you set"; its output is the token |
| Token life in minutes | 5 | The command runs again after this, and once when the gateway answers 401 |
| Header for the token | `Authorization` | Sends `Bearer <token>`; any other header gets the raw token |

Each toggle on costs one model call per question it asks; an unsure stop adds a Claude Haiku call, and a second if the first fails. really keeps each answer, with its input, latency and cost, in `~/.really/roundup/recordings`, and answers a repeat from there for free.

## Value

`pnpm --filter really value <absolute path to decide.log>...` prints, per point, how often the provider agrees with what happened beside the base rate, how often it left the question unread, and for permission advice its wrong approvals and Brier score beside the base rate's. On macOS each Project's `decide.log` sits in `~/Library/Application Support/dev.roundup.app/projects/<project>/`. Each live call also adds one row to `~/.really/roundup/calls.jsonl`, with its point, decision, model, latency, cost and, for permission advice, the input hash on its `decide.log` line; no input text. `really value` reads that file beside `decide.log` for cost and latency per call. With the stop judge on, `decide.log` gets a line only for an unsure stop, with its score and what Claude Haiku answered, so the stop judge's row counts those stops and shows them all as unread.

## Try it

1. Build it: `pnpm --filter really build`.
2. Copy `rup-extension.json` and `dist/` to `~/.roundup/extensions/really/`.
3. Save the model's key in Settings. roundup opened from Finder takes only `PATH` from your login shell, so a key you export there does not reach it.
4. Approve its `decide` use and turn it on.
5. Let an Agent stop with a question. The really page in Settings then shows the last answer's time, point, verdict and latency, or the last error and its cause.
