import { createMemo, createSignal } from "solid-js";
import { Icon } from "../ink/Icon";
import { focusTarget, provideFocusTarget, queueFocus } from "../keys/focus";
import { copy } from "./copy";

export const createPadQuery = (changed: () => void) => {
  const [text, setText] = createSignal("");
  const needle = createMemo(() => text().trim().toLowerCase());

  return {
    text, needle,
    searching: () => needle() !== "",
    set: (next: string) => { setText(next); changed(); },
    matches: (...fields: readonly string[]) => fields.some(field => field.toLowerCase().includes(needle())),
  };
};

type PadQuery = ReturnType<typeof createPadQuery>;

const stopsOf = (section: Element) => [...section.querySelectorAll<HTMLElement>("[data-pad-stop]")].filter(stop => !stop.closest("[hidden], [inert]"));

export const walkPadStops = (event: KeyboardEvent) => {
  if (event.key !== "ArrowDown" && event.key !== "ArrowUp" || event.shiftKey || event.metaKey || event.ctrlKey || event.altKey || event.isComposing) return;

  if (!(event.currentTarget instanceof Element)) return;
  const stops = stopsOf(event.currentTarget);
  const at = stops.findIndex(stop => stop === event.target);

  if (at < 0) return;
  event.preventDefault();
  event.stopPropagation();
  const next = stops[at + (event.key === "ArrowDown" ? 1 : -1)];

  next?.focus({ preventScroll: true });
  (next?.closest(".shelf-row") ?? next)?.scrollIntoView({ block: "nearest" });
};

export const PadSearch = (props: { query: PadQuery; live: number; archived: number }) => {
  let box: HTMLDivElement | undefined;
  let field: HTMLInputElement | undefined;

  provideFocusTarget("shelf.search", () => field);

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.isComposing) return;

    if (event.key === "Enter" && props.query.searching()) {
      event.preventDefault();
      field?.closest(".pads-tab")?.querySelector<HTMLElement>(".pads-results .pad-name")?.click();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();

      if (props.query.text() !== "") props.query.set("");
      else focusTarget("shelf.tabs")?.querySelector<HTMLElement>('[aria-selected="true"]')?.focus({ preventScroll: true });
    }
  };

  return (
    <div class="pads-search" ref={box}>
      <Icon name="search" />
      <input type="text" class="field-inline" data-pad-stop role="searchbox" aria-label={copy.findPad} placeholder={copy.searchPads(props.live, props.archived)} spellcheck={false} autocomplete="off" autocorrect="off" autocapitalize="off"
        value={props.query.text()}
        ref={element => {
          field = element;
          queueFocus(() => { if (element.isConnected && document.activeElement?.closest(".shelf-tab")) element.focus({ preventScroll: true }); });
        }}
        onInput={event => {
          props.query.set(event.currentTarget.value);
          requestAnimationFrame(() => {
            const results = box?.nextElementSibling;
            const area = box?.closest(".shelf-area");

            if (box && results instanceof HTMLElement && area) area.scrollTop = Math.min(area.scrollTop, results.offsetTop - box.offsetHeight);
          });
        }}
        onKeyDown={onKeyDown} />
    </div>
  );
};
