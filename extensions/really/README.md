# really

A `decide` Extension on [`@saadshahd/really`](https://www.npmjs.com/package/@saadshahd/really). It answers two decision points:

| Point | Question | Decision | Scenarios |
| --- | --- | --- | --- |
| `stopJudge` | Does the last message ask the user something? (A7180b) | `stop-asks@1`, gated at 0.8 and 0.2 | ED11–ED14 |
| `permissionAdvice` | Would the user allow this tool call? (PVA1) | `warden-wait@2` from really's lab; yes is one less the highest risk | ED15 |

Each answer gives up after 5 s. The stop judge sends the model only the question sentences of a stop; the advisor sends the tool and its input, never the folder.

## Settings

| Setting | Default | What it does |
| --- | --- | --- |
| Stop judge | off | The provider's answer decides an unclear stop |
| Stop judge in shadow | off | The built-in judge decides; `decide.log` gets both verdicts |
| Permission advice in shadow | off | Each child permission prompt gets a verdict in `decide.log` beside the user's answer; it never answers a prompt |
| Decision model | `typesafe/jev-latest` | A `typesafe/`, `openrouter/` or `openai/` model |
| Variable with the model's key | `TYPESAFE_API_KEY` | The environment variable roundup starts in that holds the key |
| Gateway address | empty | An OpenAI-compatible gateway's URL; set, it needs no key |
| Gateway headers | none | Header names and values sent on every call; each value stays in the Keychain |
| Command that prints a token | empty | Runs in your login shell once you press Allow for "Run a command you set"; its output is the token |
| Token life in minutes | 5 | The command runs again after this, and once when the gateway answers 401 |
| Header for the token | `Authorization` | Sends `Bearer <token>`; any other header gets the raw token |
| Folder for really's recordings | empty | Off until set. A folder, such as `~/.really/roundup`, keeps each answer with its input, latency and cost, and replays a repeat for free |

Each toggle on costs one model call per question it asks; a repeat of a recorded input costs none.

## Value

`pnpm --filter really value <absolute path to decide.log>...` prints, per point, how often the provider agrees with what happened beside the base rate, how often it left the question unread, and for permission advice its wrong approvals and Brier score beside the base rate's. On macOS each Project's `decide.log` sits in `~/Library/Application Support/dev.roundup.app/projects/<project>/`. Each live call also adds one row to `~/.really/roundup/calls.jsonl`, with its point, decision, model, latency, cost and, for permission advice, the input hash on its `decide.log` line; no input text. `really value` reads that file beside `decide.log` for cost and latency per call.

## Try it in shadow

1. Build it: `pnpm --filter really build`.
2. Copy `rup-extension.json` and `dist/` to `~/.roundup/extensions/really/`.
3. Export the model's key in the environment roundup starts in, under the name the `keyVariable` setting holds.
4. Approve its `decide` use, then turn on **Stop judge in shadow**, **Permission advice in shadow** or both.
