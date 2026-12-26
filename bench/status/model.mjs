// The pretend model: serves one session's replies in order and logs when each one started and ended.
// usage: node model.mjs <script.json> <events.jsonl>; prints {"url": ...} once it listens.
import { appendFileSync, readFileSync } from "node:fs";
import { ServerResponse } from "node:http";
import { LLMock } from "@copilotkit/aimock";

const [, , scriptPath, eventsPath] = process.argv;

const script = JSON.parse(readFileSync(scriptPath, "utf8"));

const log = (event) =>
  appendFileSync(eventsPath, `${JSON.stringify({ t: Date.now() / 1000, ...event })}\n`);

const sleep = (seconds) => new Promise((done) => setTimeout(done, seconds * 1000));

const textOf = (content) => [content ?? []].flat().map((part) => part.text ?? part).join("\n");

const systemOf = (request) =>
  request.messages
    .filter((m) => m.role === "system" || m.role === "developer")
    .map((m) => textOf(m.content))
    .join("\n");

// Every user message before the first reply: an app's hooks may put their own text ahead of the prompt.
const openingText = (request) => {
  const replied = request.messages.findIndex((m) => m.role === "assistant");

  return request.messages
    .slice(0, replied < 0 ? undefined : replied)
    .filter((m) => m.role === "user")
    .map((m) => textOf(m.content))
    .join("\n");
};

// A finished reply is the moment the last byte leaves; aimock's journal only keeps the request time.
let ending = null;

const end = ServerResponse.prototype.end;

ServerResponse.prototype.end = function (...args) {
  const owner = this.benchReply;

  if (owner) log({ ev: "reply_end", ...owner });

  return end.apply(this, args);
};

const writeHead = ServerResponse.prototype.writeHead;

ServerResponse.prototype.writeHead = function (...args) {
  if (ending) {
    this.benchReply = ending;
    ending = null;
  }

  return writeHead.apply(this, args);
};

const queues = Object.fromEntries(
  Object.entries(script.conversations).map(([name, replies]) => [name, { replies, next: 0 }]),
);

const conversationOf = (request) => {
  const child = Object.keys(queues).find(
    (name) => name !== "main" && openingText(request).includes(name),
  );

  return child ?? "main";
};

const judge = script.judge;

const mock = new LLMock({ port: 0, host: "127.0.0.1", journalMaxEntries: 50 });

mock.on(
  { predicate: (r) => systemOf(r).startsWith("You read the last message a coding agent wrote") },
  async (request) => {
    const asked = textOf(request.messages.findLast((m) => m.role === "user")?.content);
    const found = judge.questions.find((q) => asked.includes(q.message));
    log({ ev: "judge_asked", asks: found?.question ?? "" });
    await sleep(judge.seconds);

    return {
      toolCalls: [
        { name: "StructuredOutput", arguments: JSON.stringify({ question: found?.question ?? "" }) },
      ],
    };
  },
);

mock.on(
  { predicate: (r) => (r.tools?.length ?? 0) >= script.mainTools },
  async (request) => {
    const name = conversationOf(request);
    const queue = queues[name];
    const index = queue.next++;
    const reply = queue.replies[index];
    const at = { conv: name, index };

    if (!reply) {
      log({ ev: "script_ended", ...at });

      return { content: "The script has no more replies." };
    }

    log({ ev: "reply_start", ...at });
    await sleep(reply.seconds ?? 0.4);
    ending = at;

    if (reply.error) return { error: { message: reply.error.message }, status: reply.error.status };

    if (!reply.tools?.length) return { content: reply.text };

    return {
      content: reply.text || undefined,
      toolCalls: reply.tools,
      ...(script.toolFinish && { finishReason: script.toolFinish }),
    };
  },
  { chunkSize: 200 },
);

mock.on({ predicate: () => true }, (request) => {
  log({ ev: "side_call", system: systemOf(request).slice(0, 80) });

  return { content: "ok" };
});

await mock.start();

console.log(JSON.stringify({ url: mock.url }));
