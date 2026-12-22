import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ForkColour } from "@contracts/data/ForkColour";
import { App } from "../App";
import { createFakeApp } from "../testing/fakeApp";
import { agent, door } from "../testing/nodes";
import { alerts } from "../toasts/toastFixture";
import { forkCopy } from "./copy";
import { ForkSheet } from "./ForkSheet";

const inputOf = (element: HTMLElement): HTMLInputElement => {
  if (!(element instanceof HTMLInputElement)) throw new Error("expected an input");

  return element;
};

const makeButton = (): HTMLButtonElement => {
  const button = screen.getByRole("button", { name: forkCopy.make });

  if (!(button instanceof HTMLButtonElement)) throw new Error("expected a button");

  return button;
};

const FULL_DISK = new Error("no space left");

const FIRST = { name: "payments-api", path: "/Users/me/repos/payments-api" };

const SECOND = { name: "docs", path: "/Users/me/repos/docs" };

const tree = [
  door("d1", "working", "Door", { name: "Door", order: 0 }),
  agent("a1", "working", "one", { name: "Agent one", parent: "d1", order: 0 }),
  agent("a2", "working", "two", { name: "Agent two", parent: "d1", order: 1 }),
  agent("a3", "working", "three", { name: "Agent three", order: 1 }),
];

const sources = () => [{ path: FIRST.path, name: FIRST.name, nodes: tree }, { path: SECOND.path, name: SECOND.name, nodes: [] }];

afterEach(() => { cleanup(); vi.restoreAllMocks(); window.localStorage.clear(); });

const sheet = async (override: (app: ReturnType<typeof createFakeApp>) => void = () => {}) => {
  const app = createFakeApp();

  override(app);
  render(() => <ForkSheet app={app} open sources={sources} onClose={() => {}} />);
  await screen.findByRole("dialog");

  return app;
};

const box = (name: string) => screen.getByRole("checkbox", { name });

describe("fs5979a the application menu offers the sheet", () => {
  it("fs5979a_the_menu_event_opens_one_sheet", async () => {
    const app = createFakeApp();

    app.opened.project = FIRST;
    app.handlers["rail.tree"] = () => tree;
    render(() => <App app={app} reducedMotion={() => false} clock={() => 0} />);
    await within(await screen.findByLabelText("Projects", { selector: '[role="tablist"]' })).findByRole("tab", { name: FIRST.name });
    window.dispatchEvent(new Event("open-fork-sheet"));
    await screen.findByRole("dialog", { name: "Fork for development" });
    window.dispatchEvent(new Event("open-fork-sheet"));
    await Promise.resolve();

    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    await waitFor(() => expect(screen.getAllByRole("checkbox")).toHaveLength(5));
  });
});

describe("fs5979b the sheet is the Rail tree with every row ticked", () => {
  it("fs5979b_every_row_is_ticked_in_the_rails_nesting", async () => {
    await sheet();

    const names = screen.getAllByRole("checkbox").map(each => each.getAttribute("aria-label"));

    expect(names).toEqual([FIRST.name, "Door", "Agent one", "Agent two", "Agent three", SECOND.name]);
    screen.getAllByRole("checkbox").forEach(each => expect(each.getAttribute("aria-checked")).toBe("true"));
  });

  it("fs5979b_unticking_clears_the_rows_under_it_and_a_part_ticked_parent_is_mixed", async () => {
    await sheet();
    fireEvent.click(box("Agent one"));

    expect(box("Door").getAttribute("aria-checked")).toBe("mixed");
    expect(box(FIRST.name).getAttribute("aria-checked")).toBe("mixed");
    fireEvent.click(box("Door"));
    fireEvent.click(box("Door"));
    expect(["Door", "Agent one", "Agent two"].map(name => box(name).getAttribute("aria-checked"))).toEqual(["false", "false", "false"]);
    fireEvent.click(box(FIRST.name));
    fireEvent.click(box(FIRST.name));
    expect(box("Agent three").getAttribute("aria-checked")).toBe("false");
    fireEvent.click(box("Agent two"));
    expect(["Agent two", "Door", FIRST.name].map(name => box(name).getAttribute("aria-checked"))).toEqual(["true", "mixed", "mixed"]);
  });

  it("fs5979b_arrows_move_between_rows_and_space_ticks_the_focused_one", async () => {
    await sheet();
    const user = userEvent.setup();
    const control = (name: string) => screen.getByText(name).closest<HTMLElement>("[role=treeitem]")!;

    control(FIRST.name).focus();
    await user.keyboard("{ArrowDown}");
    expect(document.activeElement).not.toBe(control(FIRST.name));
    control(SECOND.name).focus();
    await user.keyboard(" ");
    expect(box(SECOND.name).getAttribute("aria-checked")).toBe("false");
  });

  it("fs5979b_opening_again_shows_every_row_ticked", async () => {
    const app = createFakeApp();
    const view = render(() => <ForkSheet app={app} open sources={sources} onClose={() => {}} />);

    await screen.findByRole("dialog");
    fireEvent.click(box(SECOND.name));
    view.unmount();
    render(() => <ForkSheet app={app} open sources={sources} onClose={() => {}} />);
    await screen.findByRole("dialog");

    expect(box(SECOND.name).getAttribute("aria-checked")).toBe("true");
  });
});

describe("fs5979c the name and the colour", () => {
  it("fs5979c_the_name_is_the_branch_selected_and_teal_is_chosen_first", async () => {
    await sheet(app => { app.forkBranch = async () => "build/login"; });
    const field = inputOf(await screen.findByLabelText("Name"));

    await waitFor(() => expect(field.value).toBe("build/login"));
    expect(document.activeElement).toBe(field);
    expect([field.selectionStart, field.selectionEnd]).toEqual([0, "build/login".length]);
    expect(screen.getAllByRole("radio")).toHaveLength(5);
    await waitFor(() => expect(screen.getByRole("radio", { name: "teal" }).getAttribute("aria-checked")).toBe("true"));
    screen.getByRole("radio", { name: "teal" }).focus();
    await userEvent.setup().keyboard("{ArrowRight}");
    await waitFor(() => expect(screen.getByRole("radio", { name: "pink" }).getAttribute("aria-checked")).toBe("true"));
  });

  it.each(["", "x".repeat(41), "a\u0007b"])("fs5979c_an_invalid_name_makes_no_fork", async (bad) => {
    const forkMake = vi.fn(async () => {});
    await sheet(app => { app.forkMake = forkMake; });
    const field = await screen.findByLabelText("Name");

    await waitFor(() => expect(inputOf(field).value).toBe("fork"));
    fireEvent.input(field, { target: { value: bad } });
    fireEvent.submit(field.closest("form")!);
    await Promise.resolve();

    expect(forkMake).not.toHaveBeenCalled();
  });
});

describe("fs5979d Enter makes the Fork", () => {
  it("fs5979d_sends_the_picks_once_and_closes_after_the_call", async () => {
    let finish: () => void = () => {};

    const forkMake = vi.fn(() => new Promise<void>(resolve => { finish = resolve; }));
    const onClose = vi.fn();
    const app = createFakeApp();

    app.forkMake = forkMake;
    render(() => <ForkSheet app={app} open sources={sources} onClose={onClose} />);
    const field = await screen.findByLabelText("Name");

    await waitFor(() => expect(inputOf(field).value).toBe("fork"));
    fireEvent.click(box("Agent one"));
    fireEvent.click(box(SECOND.name));
    fireEvent.submit(field.closest("form")!);
    fireEvent.submit(field.closest("form")!);

    expect(forkMake).toHaveBeenCalledTimes(1);
    expect(forkMake).toHaveBeenCalledWith({ name: "fork", colour: "teal", projects: [{ key: FIRST.path, agents: ["d1", "a2", "a3"] }] });
    expect(makeButton().getAttribute("aria-disabled")).toBe("true");
    expect(onClose).not.toHaveBeenCalled();
    finish();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
  });

  it("fs5979d_agents_are_all_none_or_the_ticked_ids", async () => {
    const forkMake = vi.fn(async () => {});
    await sheet(app => { app.forkMake = forkMake; });
    const field = await screen.findByLabelText("Name");

    await waitFor(() => expect(inputOf(field).value).toBe("fork"));
    fireEvent.submit(field.closest("form")!);
    await waitFor(() => expect(forkMake).toHaveBeenCalledTimes(1));
    expect(forkMake.mock.calls[0]).toEqual([{ name: "fork", colour: "teal", projects: [{ key: FIRST.path, agents: "all" }, { key: SECOND.path, agents: "all" }] }]);
  });
});

describe("fs5979e a failed Fork stays on the sheet", () => {
  it("fs5979e_a_rejection_keeps_the_choices_and_a_retry_closes", async () => {
    const forkMake = vi.fn().mockRejectedValueOnce(FULL_DISK).mockResolvedValueOnce(undefined);
    const onClose = vi.fn();
    const app = createFakeApp();

    app.forkMake = forkMake;
    render(() => <ForkSheet app={app} open sources={sources} onClose={onClose} />);
    const field = await screen.findByLabelText("Name");

    await waitFor(() => expect(inputOf(field).value).toBe("fork"));
    fireEvent.click(box("Agent one"));
    fireEvent.input(field, { target: { value: "mine" } });
    fireEvent.submit(field.closest("form")!);

    await waitFor(() => expect(alerts().map(line => line.textContent)).toEqual([FULL_DISK.message]));
    expect(onClose).not.toHaveBeenCalled();
    expect(box("Agent one").getAttribute("aria-checked")).toBe("false");
    expect(inputOf(field).value).toBe("mine");
    expect(makeButton().getAttribute("aria-disabled")).not.toBe("true");
    fireEvent.submit(field.closest("form")!);
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(forkMake).toHaveBeenCalledTimes(2);
  });
});

const listed = (name: string, colour: ForkColour, path = `/h/forks/${name}`) => ({ name, colour, path, collides: null });

describe("ai7152d the Fork sheet offers only free colours", () => {
  it("ai7152d_the_first_free_colour_is_chosen_and_taken_ones_are_not_offered", async () => {
    await sheet(app => { app.forkList = async () => [listed("a", "teal")]; });
    await waitFor(() => expect(screen.getAllByRole("radio")).toHaveLength(4));
    await waitFor(() => expect(screen.getByRole("radio", { name: "red" }).getAttribute("aria-checked")).toBe("true"));
  });

  it("ai7152d_a_colliding_name_shows_the_holder_and_makes_no_fork", async () => {
    const forkMake = vi.fn(async () => {});
    await sheet(app => { app.forkMake = forkMake; app.forkList = async () => [listed("main", "red")]; });
    const field = await screen.findByLabelText("Name");

    await waitFor(() => expect(inputOf(field).value).toBe("fork"));
    await userEvent.setup().clear(field);
    await userEvent.setup().type(field, "MAIN {Enter}");
    await screen.findByText(/held by Fork at \/h\/forks\/main/);
    expect(forkMake).not.toHaveBeenCalled();
  });

  it("ai7152d_every_colour_taken_says_so_and_makes_no_fork", async () => {
    const forkMake = vi.fn(async () => {});
    const rest: ForkColour[] = ["red", "amber", "green", "teal", "pink"];
    await sheet(app => { app.forkMake = forkMake; app.forkList = async () => rest.map(colour => listed(colour, colour)); });
    await screen.findByText(forkCopy.colourTaken);
    expect(screen.queryAllByRole("radio")).toHaveLength(0);
    await userEvent.setup().type(await screen.findByLabelText("Name"), "{Enter}");
    expect(forkMake).not.toHaveBeenCalled();
  });

  it("ai7152d_a_fork_make_refusal_keeps_the_sheet_open", async () => {
    const onClose = vi.fn();
    const refusal = new Error('name "mine" is held by the Fork at /h/forks/mine; colour teal is held by Dev');
    const app = createFakeApp();

    app.forkMake = vi.fn(async () => { throw refusal; });
    render(() => <ForkSheet app={app} open sources={sources} onClose={onClose} />);
    const field = await screen.findByLabelText("Name");

    await waitFor(() => expect(inputOf(field).value).toBe("fork"));
    fireEvent.input(field, { target: { value: "mine" } });
    fireEvent.submit(field.closest("form")!);

    await waitFor(() => expect(alerts().map(line => line.textContent)).toEqual([refusal.message]));
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  it("ai7152e_the_list_marks_a_colliding_fork", async () => {
    await sheet(app => { app.forkList = async () => [{ ...listed("old", "teal"), collides: "Roundup Dev" }, listed("fine", "red")]; });
    await screen.findByText("Roundup Dev holds the same name or colour.");
    expect(screen.getAllByText(/holds the same name or colour/)).toHaveLength(1);
  });
  it("ai7152e_each_row_renames_and_recolours_through_the_seam", async () => {
    const forkRename = vi.fn(async () => {});
    const forkRecolour = vi.fn(async () => {});
    const forkList = vi.fn(async () => [listed("old", "teal")]);
    await sheet(app => { app.forkRename = forkRename; app.forkRecolour = forkRecolour; app.forkList = forkList; });
    const user = userEvent.setup();
    const first = within(await screen.findByRole("listitem"));
    await user.click(first.getByRole("button", { name: forkCopy.rename }));
    const field = first.getByLabelText(forkCopy.renameField("old"));
    await user.clear(field);
    await user.type(field, "fresh{Enter}");
    await waitFor(() => expect(forkRename).toHaveBeenCalledWith("/h/forks/old", "fresh"));
    await waitFor(() => expect(forkList).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(screen.queryByLabelText(forkCopy.renameField("old"))).toBeNull());
    const row = within(await screen.findByRole("listitem"));
    await user.click(row.getByRole("button", { name: forkCopy.recolour }));
    await user.click(row.getByRole("radio", { name: "red" }));
    await waitFor(() => expect(forkRecolour).toHaveBeenCalledWith("/h/forks/old", "red"));
    expect(forkRename).toHaveBeenCalledTimes(1);
    expect(forkRecolour).toHaveBeenCalledTimes(1);
  });

  it("ai7152e_a_refused_recolour_reads_in_the_row_and_keeps_the_choices", async () => {
    const refusal = "colour red is held by Dev";
    const forkRecolour = vi.fn(async () => { throw new Error(refusal); });
    await sheet(app => { app.forkRecolour = forkRecolour; app.forkList = async () => [listed("old", "teal")]; });
    const user = userEvent.setup();
    const row = within(await screen.findByRole("listitem"));
    await user.click(row.getByRole("button", { name: forkCopy.recolour }));
    await user.click(row.getByRole("radio", { name: "red" }));
    await row.findByRole("alert");
    expect(forkRecolour).toHaveBeenCalledTimes(1);
    expect(row.getAllByRole("radio")).toHaveLength(5);
  });

  it("ai7152e_a_refused_rename_reads_as_the_fields_error_and_keeps_the_editor", async () => {
    const refusal = 'name "dev" is held by Dev';
    await sheet(app => { app.forkRename = async () => { throw new Error(refusal); };

 app.forkList = async () => [listed("old", "teal")]; });
    const user = userEvent.setup();
    const row = within(await screen.findByRole("listitem"));
    await user.click(row.getByRole("button", { name: forkCopy.rename }));
    const field = row.getByLabelText(forkCopy.renameField("old"));
    await user.clear(field);
    await user.type(field, "dev{Enter}");
    const message = await row.findByText(refusal);
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect(field.getAttribute("aria-describedby")).toContain(message.id);
    expect(row.getByRole("button", { name: forkCopy.rename }).getAttribute("aria-expanded")).toBe("true");
  });
});
