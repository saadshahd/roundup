// The Extension host's side of the process boundary: loads the owner's module, runs
// `register(on, hello, $)` and answers the host's runs, speaking JSON lines over stdio.
const { pathToFileURL } = require("node:url");

const readline = require("node:readline");

const isText = (value) => Object(value) instanceof String;

const send = (message) => process.stdout.write(JSON.stringify(message) + "\n");

// stdout belongs to the protocol; a module's own output goes to stderr.
console.log = console.info = console.debug = (...parts) => console.error(...parts);

const entries = [];

const calls = new Map();

let nextCall = 1;

function call(path, params) {
  return new Promise((resolve, reject) => {
    const id = nextCall++;
    calls.set(id, { resolve, reject });
    send({ t: "call", id, path, params });
  });
}

const namespace = (ns) =>
  new Proxy({}, { get: (_, name) => (isText(name) ? (params) => call(`${ns}.${name}`, params) : undefined) });

const $ = new Proxy({}, { get: (_, ns) => (isText(ns) ? namespace(ns) : undefined) });

const clickHooks = [];

// EP19: the ask ids this process already acted on, so an `ask` seen twice acts once.
const askHooks = [];

const decideHooks = [];

// HU4: the hooks of `on("todo", hook)`, run for each `todo` frame.
const todoHooks = [];

// HU4b: the hooks of `on("agent", hook)`, run for each `agent` frame.
const agentHooks = [];

const seenAsks = new Set();

// EP8: one `show` waits for its answer at a time; `shows` holds the ones not yet answered.
const shows = new Map();

let nextAsk = 1;

let showQueue = Promise.resolve();

// EP9: the newest render roundup answered, and the click ids this process already acted on.
let newest = null;

const seenClicks = new Set();

function show(panel) {
  const ask = nextAsk++;
  const answered = new Promise((resolve, reject) => shows.set(ask, { resolve, reject }));

  showQueue = showQueue.then(() => {
    send({ t: "show", ask, panel });

    return answered.catch(() => {});
  });

  return answered;
}

function health(note) {
  send({ t: "health", note: String(note).slice(0, 80) });
}

// A click acts only when its render is the newest, no newer `show` is unanswered and its id is unseen.
async function click(message) {
  if (message.render !== newest || shows.size > 0 || seenClicks.has(message.id)) return;

  seenClicks.add(message.id);

  for (const hook of clickHooks) {
    try { await hook($, message); } catch (error) { console.error(cause(error)); }
  }
}

async function ask(message) {
  if (seenAsks.has(message.id)) return;

  seenAsks.add(message.id);

  for (const hook of askHooks) {
    try { await hook($, message); } catch (error) { console.error(cause(error)); }
  }
}

async function decide(message) {
  const hook = decideHooks[0];

  if (!hook) return send({ t: "decided", id: message.id, answers: [], failure: "no decide hook" });

  try {
    const answers = await hook($, message);

    send({ t: "decided", id: message.id, answers: Array.isArray(answers) ? answers : [] });
  } catch (error) {
    send({ t: "decided", id: message.id, answers: [], failure: cause(error) });
  }
}

async function todo(message) {
  for (const hook of todoHooks) {
    try { await hook($, message); } catch (error) { console.error(cause(error)); }
  }
}

async function agent(message) {
  for (const hook of agentHooks) {
    try { await hook($, message); } catch (error) { console.error(cause(error)); }
  }
}

function on(event, matcher, hook) {
  if (event === "agent") {
    if (!(matcher instanceof Function)) throw new Error('on("agent") needs a hook function');
    agentHooks.push(matcher);

    return { catch: () => ({}) };
  }

  if (event === "todo") {
    if (!(matcher instanceof Function)) throw new Error('on("todo") needs a hook function');
    todoHooks.push(matcher);

    return { catch: () => ({}) };
  }

  if (event === "decide") {
    if (!(matcher instanceof Function)) throw new Error('on("decide") needs a hook function');
    decideHooks.push(matcher);

    return { catch: () => ({}) };
  }

  if (event === "ask") {
    if (!(matcher instanceof Function)) throw new Error('on("ask") needs a hook function');
    askHooks.push(matcher);

    return { catch: () => ({}) };
  }

  if (event === "click") {
    if (!(matcher instanceof Function)) throw new Error('on("click") needs a hook function');
    clickHooks.push(matcher);

    return { catch: () => ({}) };
  }

  // The interface only grows: an event this host does not know is ignored, never a load failure.
  if (event !== "action") {
    const ignored = { catch: () => ignored };

    return ignored;
  }

  if (matcher instanceof Function) [matcher, hook] = [undefined, matcher];

  if (!(hook instanceof Function)) throw new Error(`on("${event}") needs a hook function`);
  const entry = { event, spec: matcher, hook, catcher: null };

  if (!matcher || !isText(matcher.name)) throw new Error('on("action") needs { name, label }');
  entries.push(entry);

  const handle = {
    catch(fn) {
      entry.catcher = fn;

      return handle;
    },
  };

  return handle;
}

Object.assign(on, { show, health });

const cause = (error) => String((error && error.message) || error);

async function run(id, name, args) {
  const chain = entries.filter((entry) => entry.spec.name === name);
  const failures = [];

  const step = async (index, e) => {
    if (index >= chain.length) return undefined;
    const entry = chain[index];

    try {
      return await entry.hook($, e, (changed) => step(index + 1, changed === undefined ? e : changed));
    } catch (error) {
      let failure = error;

      if (entry.catcher) {
        try { return await entry.catcher(error); } catch (again) { failure = again; }
      }

      failures.push(cause(failure));

      return step(index + 1, e);
    }
  };

  const answer = await step(0, { name, args });
  const answered = answer instanceof Object && ("done" in answer || "deny" in answer);
  send({ t: "result", id, answer: answered ? answer : null, failure: failures[0] ?? null });
}

let toldHello;

// The host's first line; `register` gets it as its second argument.
const hello = new Promise((resolve) => { toldHello = resolve; });

const input = readline.createInterface({ input: process.stdin });

input.on("close", () => toldHello(null));

input.on("line", (line) => {
  let message;

  try { message = JSON.parse(line); } catch { return; }

  if (message.t === "hello") {
    toldHello(message);
  } else if (message.t === "run") {
    run(message.id, message.name, message.args).catch((error) =>
      send({ t: "result", id: message.id, answer: null, failure: cause(error) }));
  } else if (message.t === "shown") {
    const waiting = shows.get(message.ask);
    shows.delete(message.ask);

    if (!waiting) return;

    if (message.refused) waiting.reject(Object.assign(new Error(message.refused.cause), { code: message.refused.code }));
    else {
      newest = message.render;
      waiting.resolve({ render: message.render });
    }
  } else if (message.t === "click") {
    click(message).catch((error) => console.error(cause(error)));
  } else if (message.t === "ask") {
    ask(message).catch((error) => console.error(cause(error)));
  } else if (message.t === "decide") {
    decide(message).catch((error) => console.error(cause(error)));
  } else if (message.t === "todo") {
    todo(message).catch((error) => console.error(cause(error)));
  } else if (message.t === "agent") {
    agent(message).catch((error) => console.error(cause(error)));
  } else if (message.t === "callResult") {
    const pending = calls.get(message.id);
    calls.delete(message.id);

    if (!pending) return;

    if (message.error) pending.reject(Object.assign(new Error(message.error.message), { code: message.error.code }));
    else pending.resolve(message.result);
  }
});

(async () => {
  try {
    const module = await import(pathToFileURL(process.argv[process.argv.length - 1]).href);

    if (!(module.register instanceof Function)) throw new Error("the module exports no register function");
    await module.register(on, await hello, $);
    send({ t: "registered", actions: entries.map((entry) => entry.spec) });
  } catch (error) {
    send({ t: "failed", cause: cause(error) });
    process.exit(1);
  }
})();
