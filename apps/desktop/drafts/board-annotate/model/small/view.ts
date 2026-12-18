const count = (v: any) => (Array.isArray(v.notes) ? v.notes.length : 0);
const twice = (v: any) => Object.values(v.sent ?? {}).some((n: any) => Number(n) > 1);

export const title = "Notes on the Board, from writing to the Agent";

export const state = (v: any): string => {
  if (twice(v)) return "A note reached the Agent twice";
  if (v.lostText) return "A typed note was thrown away";
  const flying = Array.isArray(v.inflight) && v.inflight.length > 0;
  if (!v.open) return v.editor !== "closed" ? "Board shut, note being written kept" : flying ? "Board shut, notes on their way" : count(v) > 0 ? "Board shut, notes kept" : "Board shut";
  if (v.editor !== "closed") return "Writing a note";
  if (flying) return "Sending";
  if ((v.status === "failed" || v.status === "unknown") && count(v) > 0) return "Send failed, notes kept";
  if (count(v) > 0) return "Notes ready to send";
  if (v.status === "sent") return "Sent";
  return "Board open, no notes";
};

const words: Record<string, string> = {
  OpenNew: "you select a shape and press N",
  OpenEdit: "you click a note's pin",
  Type: "",
  Save: "you press Enter",
  Cancel: "you press Esc in the note",
  CloseByHandle: "you drag the handle up",
  OpenBoard: "you press ⌘S",
  Remove: "you remove a note",
  DeleteShape: "you delete a note's shape",
  Send: "you press send",
  Deliver: "the Agent gets the notes",
  Fail: "the send fails or no reply comes",
};

export const step = (action: string, from: any, to: any): string | null => (words[action] === "" ? null : words[action] ?? action);
