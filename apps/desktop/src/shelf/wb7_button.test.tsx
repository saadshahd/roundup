import { cleanup, fireEvent, render, screen } from "@solidjs/testing-library";
import { createRoot, createSignal, flush } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { copy } from "./copy";
import { PadsShelfToggle, ShelfToggle } from "./ShelfToggle";
import { createShelfFrame } from "./frame";
import type { ShelfTab } from "./frame";
import { shelfKeys } from "./keys";

afterEach(cleanup);

const mount = (open: boolean, needs = 0) => {
  const [isOpen, setOpen] = createSignal(open);
  const onToggle = vi.fn(() => setOpen(value => !value));

  render(() => <ShelfToggle frame={{ open: isOpen }} onToggle={onToggle} needs={needs} />);

  return onToggle;
};

describe("WB7", () => {
  it("wb7_names_and_dot", () => {
    mount(false, 3);
    const button = screen.getByRole("button", { name: copy.openShelfNeeds(3) });

    expect(button.getAttribute("aria-expanded")).toBe("false");
    expect(button.childElementCount).toBe(2);
  });

  it("wb7_one_pad", () => {
    mount(false, 1);
    expect(screen.getByRole("button", { name: copy.openShelfNeeds(1) })).toBeTruthy();
  });

  it("wb7_no_dot_without_need", () => {
    mount(false, 0);
    expect(screen.getByRole("button", { name: copy.openShelf }).childElementCount).toBe(1);
  });

  it("wb7_open_closes_and_hides_dot", () => {
    const onToggle = mount(false, 2);

    fireEvent.click(screen.getByRole("button", { name: copy.openShelfNeeds(2) }));
    expect(onToggle).toHaveBeenCalledTimes(1);
    const button = screen.getByRole("button", { name: copy.closeShelf });

    expect(button.getAttribute("aria-expanded")).toBe("true");
    expect(button.childElementCount).toBe(1);
  });

  it("wb7_no_project_or_failed_connection_keeps_the_button_without_a_dot", () => {
    const onToggle = mount(false);
    const button = screen.getByRole("button", { name: copy.openShelf });

    expect(button.childElementCount).toBe(1);
    fireEvent.click(button);
    expect(onToggle).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("button", { name: copy.closeShelf }).getAttribute("aria-expanded")).toBe("true");
  });

  it("wb7_the_two_close_controls_are_looked_up_apart", () => {
    const onToggle = vi.fn();

    render(() => <><ShelfToggle frame={{ open: () => true }} onToggle={onToggle} /><div class="shelf"><button type="button" aria-label={copy.closeShelf} /></div></>);
    expect(screen.getAllByRole("button", { name: copy.closeShelf })).toHaveLength(2);
    const bar = screen.getAllByRole("button", { name: copy.closeShelf }).find(button => !button.closest(".shelf"));

    expect(bar?.classList.contains("shelf-toggle")).toBe(true);

    if (bar) fireEvent.click(bar);
    expect(onToggle).toHaveBeenCalledTimes(1);
  });
});

describe("WB7 with a Project", () => {
  const mountProject = (open: boolean, needs: number, tab: ShelfTab) => {
    const [isOpen, setOpen] = createSignal(open);
    const [current, setCurrent] = createSignal<ShelfTab>(tab);
    const onToggle = vi.fn(() => setOpen(value => !value));

    render(() => <PadsShelfToggle frame={{ open: isOpen, setTab: setCurrent }} onToggle={onToggle} needs={needs} />);

    return { current, onToggle };
  };

  it("wb7_opens_on_pads_when_a_pad_needs_the_user", () => {
    const { current, onToggle } = mountProject(false, 2, "todos");

    fireEvent.click(screen.getByRole("button", { name: copy.openShelfNeeds(2) }));
    expect(current()).toBe("pads");
    expect(onToggle).toHaveBeenCalledTimes(1);
  });

  it("wb7_opens_on_the_last_tab_with_no_dot", () => {
    const { current, onToggle } = mountProject(false, 0, "todos");
    const button = screen.getByRole("button", { name: copy.openShelf });

    expect(button.childElementCount).toBe(1);
    fireEvent.click(button);
    expect(current()).toBe("todos");
    expect(onToggle).toHaveBeenCalledTimes(1);
  });

  it("wb7_closing_leaves_the_tab_alone", () => {
    const { current } = mountProject(true, 2, "todos");

    fireEvent.click(screen.getByRole("button", { name: copy.closeShelf }));
    expect(current()).toBe("todos");
  });
});

describe("WB7 focus", () => {
  it("wb7_focus_returns_to_the_button_after_close", async () => {
    const shelf = document.createElement("div");
    const tab = document.createElement("button");

    tab.setAttribute("role", "tab");
    tab.setAttribute("aria-selected", "true");
    shelf.className = "shelf";
    shelf.append(tab);
    document.body.append(shelf);

    const dispose = createRoot((stop) => {
      const frame = createShelfFrame(() => "/wb7", () => true, () => {}, false);
      const keys = shelfKeys({ frame, shelf: () => shelf });

      render(() => <ShelfToggle frame={frame} onToggle={keys.toggle} />);

      return () => { keys.stop(); stop(); };
    });

    const press = async () => {
      const button = screen.getByRole("button", { name: /the Bench/ });

      button.focus();
      fireEvent.click(button);
      flush();
      await Promise.resolve();

      return button;
    };

    const button = await press();

    expect(button.getAttribute("aria-expanded")).toBe("true");
    tab.focus();
    await press();
    expect(screen.getByRole("button", { name: copy.openShelf }).getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: copy.openShelf }));

    dispose();
    shelf.remove();
  });
});
