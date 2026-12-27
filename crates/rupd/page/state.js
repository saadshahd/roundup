export function createState() {
  const state = { listing: { projects: [], last_answer: null }, connected: true, view: "list", ended: "", answered: false, open: "", name: "" };

  return {
    state,
    listing(next) {
      state.listing = next;
    },
    connection(up) {
      state.connected = up;
    },
    open(id) {
      state.view = "terminal";
      state.open = id;
      state.name = "";
      state.answered = false;
    },
    started(id, name) {
      state.open = id;
      state.name = name;
    },
    sent(path, body) {
      if (path === "/api/write" || body.name === "Enter") state.answered = true;
    },
    close() {
      if (state.view === "signedout") return;
      state.view = "list";
      state.open = "";
    },
    signedOut() {
      state.view = "signedout";
    },
    ended(message) {
      state.view = "ended";
      state.ended = message;
    },
    groups() {
      return state.listing.projects
        .filter(group => group.waiting.length)
        .map(group => ({ project: group.project, rows: [...group.waiting].sort((a, b) => b.waited_ms - a.waited_ms) }));
    },
    empty() {
      return state.listing.projects.every(group => !group.waiting.length);
    },
    working() {
      return state.listing.projects.filter(group => group.working).map(group => ({ project: group.project, count: group.working }));
    },
    find(id) {
      for (const group of state.listing.projects) {
        const row = group.waiting.find(item => item.id === id);

        if (row) return { ...row, project: group.project };
      }

      return null;
    },
    markLabel() {
      return state.answered ? "Next" : "Mark done";
    },
    next() {
      const rows = this.groups().flatMap(group => group.rows).filter(row => row.id !== state.open);

      return rows[0]?.id ?? "";
    },
  };
}

export function createOutput(write) {
  let current = "";
  let pending = null;

  return {
    begin() {
      current = "";
      pending = [];
    },
    attach(id) {
      current = id;
      const early = pending ?? [];
      pending = null;

      for (const chunk of early) if (chunk.id === id) write(chunk.bytes);
    },
    leave() {
      current = "";
      pending = null;
    },
    feed(id, bytes) {
      if (current && id === current) write(bytes);
      else if (pending) pending.push({ id, bytes });
    },
  };
}
