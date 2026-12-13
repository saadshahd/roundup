import { makeEventListener } from "@solid-primitives/event-listener";

export function inputSource(doc: Document): void {
  const mark = (source: "pointer" | "key") => () => {
    if (doc.documentElement.dataset.input !== source) doc.documentElement.dataset.input = source;
  };

  makeEventListener(doc, "pointerdown", mark("pointer"), true);
  makeEventListener(doc, "keydown", mark("key"), true);
}
