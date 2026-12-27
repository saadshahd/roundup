import { Terminal } from "./vendor/xterm.mjs";
import { FitAddon } from "./vendor/addon-fit.mjs";
import { createOutput, createState, paintViews } from "./state.js";
import { createInput, keyRow } from "./input.js";
import { createDraft } from "./draft.js";
import { createApi, SIGNED_OUT } from "./api.js";

const app = document.getElementById("app");

const model = createState();

const draft = createDraft();

let events;

let reconnected = false;

let term;

let shown;

const output = createOutput(bytes => term?.write(bytes));

let sheet = false;

let undo = null;

const fault = el("div", { className: "banner fault", role: "alert", hidden: true });

document.body.append(fault);

const api = createApi({
  fetch: (...args) => fetch(...args),
  model,
  show(message) {
    const close = el("button", { type: "button" }, "Dismiss");
    close.onclick = () => (fault.hidden = true);
    fault.replaceChildren(el("span", {}, message), close);
    fault.hidden = false;
  },
  hide() {
    fault.hidden = true;
  },
  signedOut() {
    events?.close();
    leaveTerminal();
    fault.hidden = true;
    render();
  },
  sent(path, body) {
    model.sent(path, body);
    const done = document.getElementById("done");

    if (done) done.textContent = model.markLabel();
  },
});

const { call, fail } = api;

const input = createInput(api.send, () => model.state.connected);

function el(tag, props = {}, ...children) {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);

  return node;
}

function minutes(ms) {
  const m = Math.max(0, Math.round(ms / 60000));

  return m < 1 ? "just now" : m < 60 ? `${m} min` : m % 60 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${m / 60} h`;
}

async function refresh() {
  model.listing(await call("/api/list"));
  render();
  drawTitle();
}

async function resume() {
  const id = model.state.open;

  if (!term || !id) return;
  term.reset();
  output.begin();

  try {
    output.attach((await call("/api/open", { id, ...shown })).terminal);
  } catch (error) {
    fail(error);
    await back();
  }
}

function drawLink() {
  document.getElementById("link")?.replaceChildren(...(model.state.connected ? [] : ["Reconnecting…"]));
}

function connect() {
  events = new EventSource("/api/events");
  events.onopen = () => {
    model.connection(true);
    drawLink();
    refresh().catch(fail);

    if (reconnected) resume();
    reconnected = true;
  };

  events.onerror = () => {
    model.connection(false);
    render();
    drawLink();
    call("/api/list").catch(error => error.status === 401 && fail(error));
  };

  events.addEventListener("list", () => refresh().catch(fail));
  events.addEventListener("output", event => {
    const { id, data } = JSON.parse(event.data);

    output.feed(id, Uint8Array.from(atob(data), c => c.charCodeAt(0)));
  });
  events.addEventListener("moved", () => resume());
  events.addEventListener("ended", event => {
    leaveTerminal();
    model.ended(JSON.parse(event.data).message);
    render();
  });
}

function leaveTerminal() {
  term?.dispose();
  term = undefined;
  output.leave();
}

async function back() {
  await call("/api/close", {}).catch(fail);
  leaveTerminal();
  model.close();
  await refresh().catch(fail);
}

function mount(container) {
  const fit = new FitAddon();
  term = new Terminal({ fontSize: 13, scrollback: 0, disableStdin: false });
  term.loadAddon(fit);
  paintViews(term);
  term.open(container);
  container.addEventListener("pointerup", event => {
    if (event.pointerType === "touch") term.focus();
  });

  term.onData(data => input.text(data));
  shown = fit.proposeDimensions() ?? { cols: 40, rows: 20 };
  term.resize(shown.cols, shown.rows);

  return shown;
}

async function openAgent(id) {
  model.open(id);
  render();
  const size = mount(document.getElementById("term"));
  output.begin();

  try {
    output.attach((await call("/api/open", { id, ...size })).terminal);
  } catch (error) {
    fail(error);
    await back();
  }
}

async function markDone(id) {
  await call("/api/done", { id });
  undo = id;
  await refresh();
  setTimeout(() => {
    if (undo === id) {
      undo = null;
      render();
    }
  }, 6000);
}

function swipeable(row, id) {
  let start = null;
  row.addEventListener("pointerdown", event => (start = event.clientX));
  row.addEventListener("pointermove", event => {
    if (start === null) return;
    row.classList.remove("snap");
    row.style.transform = `translateX(${Math.min(0, event.clientX - start)}px)`;
  });

  const end = event => {
    if (start === null) return;
    const dx = event.clientX - start;
    start = null;
    row.classList.add("snap");
    row.style.transform = "";

    if (dx < -80) markDone(id).catch(fail);
  };

  row.addEventListener("pointerup", end);
  row.addEventListener("pointercancel", () => {
    start = null;
    row.classList.add("snap");
    row.style.transform = "";
  });
}

function listView() {
  const nodes = [];

  if (!model.state.connected) nodes.push(el("div", { className: "banner", role: "status" }, "Reconnecting…"));

  if (model.empty()) {
    const last = model.state.listing.last_answer;
    nodes.push(
      el(
        "div",
        { className: "empty" },
        el("h1", {}, "Nothing needs you"),
        ...model.working().map(w => el("p", {}, `${w.project}: ${w.count} working`)),
        last ? el("p", {}, `Last answer: ${last.name}`) : "",
      ),
    );
  }

  for (const group of model.groups()) {
    nodes.push(el("h2", {}, group.project));

    for (const row of group.rows) {
      const button = el("button", { className: "row", type: "button" }, el("span", { className: "name" }, row.name), el("span", { className: "wait" }, minutes(row.waited_ms)), el("span", { className: "status" }, row.label));
      button.onclick = () => openAgent(row.id).catch(fail);
      swipeable(button, row.id);
      nodes.push(button);
    }
  }

  if (undo) {
    const undoButton = el("button", { type: "button" }, "Undo");
    undoButton.onclick = () =>
      call("/api/undo", { id: undo })
        .then(() => {
          undo = null;

          return refresh();
        })
        .catch(fail);

    nodes.push(el("div", { className: "banner", role: "status" }, el("span", {}, "Marked done"), undoButton));
  }

  const start = el("button", { type: "button" }, "Start");
  start.onclick = () => {
    sheet = true;
    render();
  };

  nodes.push(el("div", { className: "dock" }, start));

  return nodes;
}

function sheetView() {
  const select = el("select", { "aria-label": "Project" }, ...model.state.listing.projects.map(g => el("option", { value: g.project }, g.project)));

  if (!draft.project() && select.options.length) draft.pick(select.options[0].value);
  select.value = draft.project();
  select.onchange = () => draft.pick(select.value);
  const area = el("textarea", { placeholder: "What should the Agent do?", value: draft.prompt(), spellcheck: false, autocapitalize: "off" });
  area.setAttribute("autocorrect", "off");
  area.oninput = () => draft.set(area.value);
  const send = el("button", { type: "button", className: "send" }, "Send");
  send.onclick = async () => {
    if (!draft.project() || !draft.prompt().trim()) return;
    sheet = false;
    model.open("");
    render();
    const size = mount(document.getElementById("term"));
    output.begin();

    try {
      await draft.send(async (project, prompt) => {
        const started = await call("/api/start", { project, prompt, ...size });
        output.attach(started.terminal);
        model.started(started.id, started.name);
        drawTitle();
      });
    } catch (error) {
      fail(error);
      sheet = true;
      leaveTerminal();
      model.close();
      render();
    }
  };

  const cancel = el("button", { type: "button", className: "cancel" }, "Cancel");
  cancel.onclick = () => {
    sheet = false;
    render();
  };

  return [el("div", { className: "sheet" }, select, area, send, cancel)];
}

function terminalView() {
  const bar = el("div", { className: "bar" });
  const backButton = el("button", { type: "button" }, "Back");
  backButton.onclick = () => back().catch(fail);
  const done = el("button", { type: "button", className: "action", id: "done" }, model.markLabel());
  done.onclick = async () => {
    if (model.state.answered) {
      const next = model.next();
      await back();

      if (next) openAgent(next);
    } else {
      await markDone(model.state.open).catch(fail);
      await back();
    }
  };

  const title = el("div", { className: "title", id: "title" });
  backButton.className = "action";
  bar.append(backButton, title, done);
  const nodes = [bar, el("div", { className: "banner", role: "status", id: "link" }), el("div", { className: "term", id: "term" }), keyRow(document, input)];

  return nodes;
}

function drawTitle() {
  const slot = document.getElementById("title");
  const info = model.find(model.state.open);

  slot?.replaceChildren(el("div", {}, info?.name ?? model.state.name), el("div", { className: "sub" }, info ? `${info.project} · ${info.label} · ${minutes(info.waited_ms)}` : ""));
}

function render() {
  if (model.state.view === "signedout") {
    app.replaceChildren(el("div", { className: "empty" }, el("h1", {}, "Signed out"), el("p", {}, SIGNED_OUT)));

    return;
  }

  if (model.state.view === "terminal" && term) return;

  if (model.state.view === "ended") {
    const ok = el("button", { type: "button" }, "OK");
    ok.onclick = () => {
      model.close();
      render();
    };

    app.replaceChildren(el("div", { className: "empty" }, el("h1", {}, model.state.ended), ok));

    return;
  }

  app.replaceChildren(...(model.state.view === "terminal" ? terminalView() : sheet ? sheetView() : listView()));
  drawTitle();
  drawLink();
}

connect();
