const EDITING_KEYS = new Map(
  Object.entries({
    Backspace: { cmd: "\x15", alt: "\x1b\x7f" },
    ArrowLeft: { cmd: "\x01", alt: "\x1bb" },
    ArrowRight: { cmd: "\x05", alt: "\x1bf" },
  }),
);

export const editingKeyBytes = (event: KeyboardEvent): string | null => {
  if (event.isComposing || event.ctrlKey) return null;

  if (event.key === "Enter" && event.shiftKey && !event.altKey && !event.metaKey) return "\x1b\r";

  if (event.shiftKey || event.metaKey === event.altKey) return null;

  const bytes = EDITING_KEYS.get(event.key);

  return bytes ? (event.metaKey ? bytes.cmd : bytes.alt) : null;
};

const CURSOR_KEYS = new Map(Object.entries({
  ArrowUp: "A", ArrowDown: "B", ArrowRight: "C", ArrowLeft: "D", End: "F", Home: "H",
}));

const TILDE_KEYS = new Map(Object.entries({
  Insert: "2", Delete: "3", PageUp: "5", PageDown: "6", F5: "15", F6: "17", F7: "18", F8: "19", F9: "20", F10: "21", F11: "23", F12: "24",
}));

const LEADING_FUNCTION_KEYS = new Map(Object.entries({ F1: "P", F2: "Q", F3: "R", F4: "S" }));

const PLAIN_KEYS = new Map(Object.entries({ Enter: "\r", Escape: "\x1b" }));

const CTRL_EXTRA_KEYS = new Map(Object.entries({
  " ": "\x00",
  "2": "\x00",
  "3": "\x1b",
  "4": "\x1c",
  "5": "\x1d",
  "6": "\x1e",
  "7": "\x1f",
  "8": "\x7f",
  "/": "\x1f",
  "?": "\x7f",
}));

const ctrlKeyByte = (key: string): string | null => {
  if (key.length !== 1) return null;

  const code = key.toUpperCase().charCodeAt(0);

  if (code >= 0x40 && code <= 0x5f) return String.fromCharCode(code - 0x40);

  return CTRL_EXTRA_KEYS.get(key) ?? null;
};

const namedKeyBytes = (event: KeyboardEvent, applicationCursor: boolean): string | null => {
  const held = 1 + (event.shiftKey ? 1 : 0) + (event.altKey ? 2 : 0) + (event.ctrlKey ? 4 : 0);
  const cursor = CURSOR_KEYS.get(event.key);

  if (cursor) return held > 1 ? `\x1b[1;${held}${cursor}` : `\x1b${applicationCursor ? "O" : "["}${cursor}`;

  const leading = LEADING_FUNCTION_KEYS.get(event.key);

  if (leading) return held > 1 ? `\x1b[1;${held}${leading}` : `\x1bO${leading}`;

  const tilde = TILDE_KEYS.get(event.key);

  if (!tilde) return null;

  if (event.key === "Insert") return event.shiftKey || event.ctrlKey ? null : `\x1b[${tilde}~`;

  const plain = held === 1 || (event.key.startsWith("Page") && !event.ctrlKey);

  return plain ? `\x1b[${tilde}~` : `\x1b[${tilde};${held}~`;
};

export const pageKeyBytes = (event: KeyboardEvent, applicationCursor: boolean): string | null => {
  if (event.isComposing || event.key === "Dead") return null;

  const editing = editingKeyBytes(event);

  if (editing !== null || event.metaKey) return editing;

  const named = namedKeyBytes(event, applicationCursor);

  if (named !== null) return named;

  const plain = event.key === "Backspace" ? (event.ctrlKey ? "\b" : "\x7f") : PLAIN_KEYS.get(event.key);

  if (plain !== undefined) return event.altKey ? `\x1b${plain}` : plain;

  if (event.ctrlKey) return event.altKey ? null : ctrlKeyByte(event.key);

  if (event.key === "Tab" && !event.altKey) return event.shiftKey ? "\x1b[Z" : "\t";

  return null;
};
