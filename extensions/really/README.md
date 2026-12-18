# really

A `decide` Extension that answers the stop judge's question (A7180b) on a decision model through [`@saadshahd/really`](https://www.npmjs.com/package/@saadshahd/really). Scenarios: ED11–ED14 (`scenarios/extension-really.md`).

It sends the model only the question sentences of a stop, gates the answer at 0.8 and 0.2, and gives up after 5 s.

## Try it in shadow

1. Build it: `pnpm --filter really build`.
2. Copy `rup-extension.json` and `dist/` to `~/.roundup/extensions/really/`.
3. Export the model's key in the environment roundup starts in, under the name the `keyVariable` setting holds (`TYPESAFE_API_KEY` by default).
4. Approve its `decide` use, then turn on **Stop judge in shadow**.

In shadow the built-in judge still decides; each unclear stop adds one line to `decide.log` in roundup's state folder with both outcome words. Each line costs one model call.
