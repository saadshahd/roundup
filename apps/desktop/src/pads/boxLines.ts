export type Box = { link: string; line: string | null };

const CLICK = /^[ \t]*click[ \t]+([^\s"]+)[ \t]+href[ \t]+"([^"]*)"(?:[ \t]+"([^"]*)")?(?:[ \t]+_(?:self|blank|parent|top))?[ \t]*$/;

export const boxesOf = (text: string): Map<string, Box> => {
  const boxes = new Map<string, Box>();

  for (const row of text.split("\n")) {
    const match = CLICK.exec(row.replace(/\r$/, ""));

    if (match) boxes.set(match[1] ?? "", { link: match[2] ?? "", line: match[3] || null });
  }

  return boxes;
};

/** The source the renderers draw: Mermaid would wrap a box in an anchor of its own for each statement, and the Pad shows the link itself (DB2). */
export const drawnSource = (text: string) =>
  text.includes("click") ? text.split("\n").filter((row) => !CLICK.test(row.replace(/\r$/, ""))).join("\n") : text;

export type LinkOpener = (link: string) => (() => Promise<string | null>) | null;

let opener: LinkOpener = () => null;

export const setLinkOpener = (next: LinkOpener) => {
  opener = next;
};

export const boxPlace = (host: HTMLElement, boxes: ReadonlyMap<string, Box>) => {
  if (boxes.size === 0) return null;

  const place = document.createElement("div");

  place.className = "box-place";
  place.hidden = true;
  place.setAttribute("aria-live", "polite");
  // listener-owner: the place is a plain element the block removes with its host, so no owner scope exists.
  place.addEventListener("click", (event) => event.stopPropagation());
  host.append(place);

  return {
    show: (id: string | null) => {
      const box = id === null ? undefined : boxes.get(id);

      place.replaceChildren();
      place.hidden = box === undefined;

      if (!box) return false;

      if (box.line) {
        const line = document.createElement("p");

        line.className = "box-line";
        line.textContent = box.line;
        place.append(line);
      }

      const open = opener(box.link);
      const address = document.createElement(open ? "button" : "span");

      address.className = "box-link";
      address.textContent = box.link;

      if (open && address instanceof HTMLButtonElement) {
        address.type = "button";
        address.dataset.button = "quiet";
        // listener-owner: the address is a child of the place, replaced with it
        address.addEventListener("click", () => {
          void open().then((failure) => {
            place.querySelector(".visual-error")?.remove();

            if (failure === null) return;
            const note = document.createElement("p");

            note.className = "visual-error";
            note.textContent = failure;
            place.append(note);
          });
        });
      }

      place.append(address);
      place.scrollIntoView?.({ block: "nearest" });

      return true;
    },
    release: () => place.remove(),
  };
};

type BoxElement = { id: string; text?: string; containerId?: string | null; isDeleted?: boolean; x?: number; y?: number; width?: number; height?: number };

type BoxView = { scrollX: number; scrollY: number; zoom: { value: number } };

/** DB2: a click on a box with a line or link shows them under the drawing; any other click on the drawing clears them (DB3). Excalidraw's view mode reports no hit, so the click's scene point is tested against the boxes.
 * Keyboard path: each box with a line or link has a focusable button over it, in scene order; Enter or Space picks it. `mark` places the buttons and the selection ground for the canvas view. */
export const boxTargets = ({ host, surface, elements, boxes, view, editing }: {
  host: HTMLElement;
  surface: HTMLElement;
  elements: readonly BoxElement[];
  boxes: ReadonlyMap<string, Box>;
  view: () => BoxView;
  editing: () => boolean;
}) => {
  const targets = new Map<BoxElement, HTMLElement>();
  // A sibling of the surface: Excalidraw's React root clears its container on first render, so nothing appended there survives.
  const layer = Object.assign(document.createElement("div"), { className: "box-layer" });
  const place = boxPlace(host, boxes);
  let picked: BoxElement | undefined;

  const frame = (element: BoxElement, target: HTMLElement) => {
    const { zoom, scrollX, scrollY } = view();

    target.style.left = `${((element.x ?? 0) + scrollX) * zoom.value}px`;
    target.style.top = `${((element.y ?? 0) + scrollY) * zoom.value}px`;
    target.style.width = `${(element.width ?? 0) * zoom.value}px`;
    target.style.height = `${(element.height ?? 0) * zoom.value}px`;
  };

  const mark = () => {
    const overlay = layer.querySelector<HTMLElement>(":scope > .box-selected");

    targets.forEach((target, element) => frame(element, target));

    if (!picked) return overlay?.remove();
    const shown = overlay ?? layer.appendChild(Object.assign(document.createElement("div"), { className: "box-selected" }));

    shown.dataset.box = picked.id;
    frame(picked, shown);
  };

  if (!place) return { mark };

  surface.after(layer);

  for (const element of elements) {
    if (!boxes.has(element.id) || element.isDeleted) continue;
    const target = document.createElement("button");

    target.type = "button";
    target.className = "box-target";
    target.setAttribute("aria-label", elements.find((other) => other.containerId === element.id && other.text)?.text ?? element.id);
    // listener-owner: the target is a child of the layer, removed with the block.
    target.addEventListener("click", (event) => {
      event.stopPropagation();
      picked = element;
      place.show(element.id);
      mark();
    });
    targets.set(element, target);
    layer.append(target);
  }

  // listener-owner: the surface is torn down with the block, which has no Solid owner.
  surface.addEventListener("click", (event) => {
    if (editing()) return;

    const { zoom, scrollX, scrollY } = view();
    const corner = (surface.querySelector(".excalidraw") ?? surface).getBoundingClientRect();
    const x = (event.clientX - corner.left) / zoom.value - scrollX;
    const y = (event.clientY - corner.top) / zoom.value - scrollY;
    const area = (element: BoxElement) => (element.width ?? 0) * (element.height ?? 0);
    const hits = elements.filter((element) => boxes.has(element.id) && !element.isDeleted && x >= (element.x ?? 0) && x <= (element.x ?? 0) + (element.width ?? 0) && y >= (element.y ?? 0) && y <= (element.y ?? 0) + (element.height ?? 0));

    picked = hits.sort((a, b) => area(a) - area(b))[0];
    place.show(picked?.id ?? null);
    mark();
  });

  return { mark };
};
