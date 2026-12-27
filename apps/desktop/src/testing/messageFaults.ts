export const messageFaults = (kind: string): string[] => {
  const pill = document.querySelector(".app-toast[data-front]") ?? document.querySelector(".app-toast");
  const queue = document.querySelector(".next-slot");
  const close = pill?.querySelector("[aria-label=Close], [data-dismiss-failure]");
  const body = pill?.querySelector(".undo-toast-line, [data-slot=toast-description], .message-body p.ink, .app-toast-action");

  if (!pill || !queue || !close || !body) return ["missing part"];

  const box = pill.getBoundingClientRect();
  const beside = queue.getBoundingClientRect();
  const faults: string[] = [];
  const parts = [...pill.querySelectorAll("button, .app-toast-part, .app-toast-part *")].filter(el => el.checkVisibility());

  if (Math.abs(box.top - beside.top) > 1) faults.push(`top ${box.top} vs ${beside.top}`);

  if (Math.abs(box.height - beside.height) > 1) faults.push(`height ${box.height} vs ${beside.height}`);

  for (const el of parts) {
    const r = el.getBoundingClientRect();
    const style = getComputedStyle(el);
    const outside = r.left < box.left - 1 || r.right > box.right + 1 || r.top < box.top - 1 || r.bottom > box.bottom + 1;
    const clipped = style.textOverflow !== "ellipsis" && style.overflow !== "visible" && el.scrollWidth > el.clientWidth + 1;

    if (outside || clipped) faults.push(`cut ${el.className || el.tagName}`);
  }

  if (box.right - close.getBoundingClientRect().right > 8) faults.push("empty end");

  const named = (label: string) => parts.some(el => el.tagName === "BUTTON" && el.textContent?.trim() === label);

  if (kind.startsWith("cleared") || kind === "deleted") {
    if (!named("Undo")) faults.push("no Undo button");
  }

  if (kind === "retry" && !named("Retry")) faults.push("no Retry button");

  if ((kind === "error" || kind === "retry") && body.getBoundingClientRect().width < 150) faults.push("words under 150px");

  const families = new Set(parts.flatMap(el => (el.textContent?.trim() ? [getComputedStyle(el).fontFamily] : [])));

  if (families.size !== 1) faults.push(`fonts ${[...families].join(" | ")}`);

  return faults;
};
