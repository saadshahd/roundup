import { cleanup, fireEvent, render, screen } from "@solidjs/testing-library";
import { createSignal } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { copy } from "./copy";
import { ShelfToggle } from "./ShelfToggle";

afterEach(cleanup);

const mount = (open: boolean, needs?: number) => {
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
});
