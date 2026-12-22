const KEYS = ["Esc", "Tab", "Up", "Down", "Left", "Right", "Ctrl-C", "Enter"];

const LABELS = { "Ctrl-C": "^C", Up: "↑", Down: "↓", Left: "←", Right: "→" };

export function createInput(send, connected) {
  return {
    key(name) {
      if (!connected()) return false;
      send("/api/key", { name });

      return true;
    },
    text(text) {
      if (!connected() || !text) return false;
      send("/api/write", { text });

      return true;
    },
  };
}

export function keyRow(document, input) {
  const row = document.createElement("div");
  row.className = "keys";

  for (const name of KEYS) {
    const button = document.createElement("button");
    button.type = "button";
    button.tabIndex = -1;
    button.textContent = LABELS[name] ?? name;
    button.setAttribute("aria-label", name);

    for (const type of ["mousedown", "pointerdown", "touchstart"]) button.addEventListener(type, event => event.preventDefault());
    button.addEventListener("touchend", event => {
      event.preventDefault();
      input.key(name);
    });
    button.addEventListener("click", () => input.key(name));
    row.append(button);
  }

  return row;
}
