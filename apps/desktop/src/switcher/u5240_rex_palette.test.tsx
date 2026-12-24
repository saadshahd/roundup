import { makeEventListener } from "@solid-primitives/event-listener";
import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, onTestFinished } from "vitest";
import type { Pad } from "@contracts/pad/Pad";
import type { Todo } from "@contracts/todo/Todo";
import { CHORDS, type ChordName, SWITCHER_KEYS } from "../keys/chords";
import { registerOpener } from "../shelf/openItem";
import { saveAppSettings, appSettings } from "../settings/preferences";
import { agent, info, USER, workstream } from "../testing/nodes";
import { field, mountSwitcher, openSwitcher, switcherKey } from "./switcherFixture";

afterEach(async () => { cleanup(); await saveAppSettings({ shortcuts: {}, quickAdd: "alt+meta+KeyT" }); localStorage.clear(); sessionStorage.clear(); });

// SAFETY: every name passed is one of the table's own rows.
const chord = (name: ChordName) => CHORDS[name];

const todo = (id: number, title: string, home: string | null = null): Todo => ({ id, title, body: "", done: false, revision: 1, blockers: [], blocked: false, created_at: 0, updated_at: 0, creator: USER, home, owner: null, refs: [], priority: null, pr: null });

const pad = (name: string, home: string | null = null): Pad => ({ incarnation: `i-${name}`, name, text: "", updated_at: 0, revision: 1, home, creator: { kind: "user" as const, id: "you", parent: null }, visibility: "shown" as const });

const options = (): HTMLElement[] => [...document.querySelectorAll<HTMLElement>('.switcher [role="option"]')];

const footer = (): string[] => [...document.querySelectorAll(".switcher-footer kbd")].map(chip => chip.textContent!);

const search = async (text: string) => {
  fireEvent.input(field()!, { target: { value: text } });
  await waitFor(() => expect(field()!.value).toBe(text));
};

const direct = (target: EventTarget = document.body, init: KeyboardEventInit = {}) =>
  switcherKey("P", { metaKey: true, shiftKey: true, ...init }, target);

const waitOpen = async () => {
  await waitFor(() => expect(field()).not.toBeNull());
  await waitFor(() => expect(document.activeElement).toBe(field()));
};

const terminalField = () => {
  const textarea = document.body.appendChild(document.createElement("textarea"));
  const reached: string[] = [];

  textarea.className = "xterm-helper-textarea";
  onTestFinished(makeEventListener(textarea, "keydown", event => reached.push(event.code)));
  textarea.focus();

  return { textarea, reached };
};

it("u5240a_the_direct_chord_opens_the_switcher_from_a_terminal", async () => {
  await mountSwitcher();
  const { textarea, reached } = terminalField();

  const press = direct(textarea);

  expect(press.defaultPrevented).toBe(true);
  await waitOpen();
  expect(reached).toEqual([]);

  direct(field()!, { repeat: true });
  expect(field()).not.toBeNull();
  direct(field()!);
  await waitFor(() => expect(field()).toBeNull());
  textarea.remove();
});

it("u5240a_leader_k_still_opens_it_and_no_modal_opens_a_second", async () => {
  await mountSwitcher();
  direct(document.body, { altKey: true });
  expect(field()).toBeNull();
  openSwitcher();
  await waitOpen();
  expect(document.querySelectorAll(".switcher")).toHaveLength(1);
  switcherKey("Escape", {}, field()!);
  await waitFor(() => expect(field()).toBeNull());
  direct();
  await waitOpen();
  expect(document.querySelectorAll(".switcher")).toHaveLength(1);
});

const seed = () => mountSwitcher(null, [
  workstream("ws", { name: "new-onboarding" }),
  agent("a1", "idle", "idle", { parent: "ws", name: "renew-token" }),
], [info("7", { owner: "ws", title: "new-shell" })], () => null, { todos: [todo(1, "renew the token", "ws")], pads: [pad("new notes", "ws")] });

it("u5240b_a_name_that_starts_with_the_query_comes_before_a_name_that_holds_it", async () => {
  await seed();
  direct();
  await waitOpen();
  await search(" new ");
  const kinds = options().map(row => /^(terminal|todo|pad|action):/.exec(row.dataset.value!)?.[1] ?? "node");

  expect(kinds.filter((kind, at) => kind !== kinds[at - 1])).toEqual(["node", "terminal", "pad", "action", "node", "todo"]);
});

it("u5240b_enter_on_a_todo_or_pad_opens_it_as_a_click_does", async () => {
  const { connected } = await seed();

  for (const [query, kind] of [["renew the", "todo"], ["new notes", "pad"]] as const) {
    direct();
    await waitOpen();
    await search(query);
    await waitFor(() => expect(options().some(row => row.dataset.value?.startsWith(`${kind}:`))).toBe(true));
    const row = options().find(option => option.dataset.value?.startsWith(`${kind}:`))!;

    fireEvent.pointerDown(row, { button: 0, pointerType: "mouse" });
    fireEvent.pointerUp(row, { button: 0, pointerType: "mouse" });
    fireEvent.click(row);
    await waitFor(() => expect(field()).toBeNull());

    if (kind === "pad") expect(connected.padCentre.current()?.name).toBe("new notes");
    else expect(connected.drawer.surface()).toEqual({ kind, project: "/p" });
    connected.drawer.close();
    connected.padCentre.close();
  }
});

it("u5240b_enter_on_a_todo_or_pad_hands_the_open_to_its_mounted_rail_row", async () => {
  const { connected } = await seed();
  const asked: unknown[] = [];

  const unregister = [
    registerOpener("todo", key => {
      asked.push(["todo", key]);

      return true;
    }),
    registerOpener("pad", key => {
      asked.push(["pad", key]);

      return key === "new notes";
    }),
  ];

  for (const [query, kind] of [["renew the", "todo"], ["new notes", "pad"]] as const) {
    direct();
    await waitOpen();
    await search(query);
    await waitFor(() => expect(options().some(row => row.dataset.value?.startsWith(`${kind}:`))).toBe(true));
    const row = options().find(option => option.dataset.value?.startsWith(`${kind}:`))!;

    expect(row.querySelector(".glyph, svg")).not.toBeNull();
    expect(row.querySelector(".switcher-kind")?.textContent).toBe(kind === "todo" ? "Todo" : "Pad");
    fireEvent.click(row);
    await waitFor(() => expect(field()).toBeNull());
  }

  unregister.forEach(off => off());
  expect(asked).toEqual([["todo", expect.any(Number)], ["pad", "new notes"]]);
  expect(connected.drawer.surface()).toBeNull();
});

const command = () => chord("agent.new");

const toCommand = async () => {
  await saveAppSettings({ quickAdd: "meta+shift+KeyY" });
  const mounted = await mountSwitcher("ops");

  mounted.app.handlers["agent.spawn"] = () => agent("created", "idle", "idle", { terminal_id: "created-terminal" });
  direct();
  await waitOpen();
  await search(command().what);
  await waitFor(() => expect(options().some(row => row.dataset.value?.startsWith("action:"))).toBe(true));

  return mounted;
};

it("u5240c_only_an_action_offers_to_set_its_key", async () => {
  await mountSwitcher();
  direct();
  await waitOpen();
  expect(footer()).toEqual([]);
  switcherKey("Enter", { metaKey: true }, field()!);
  expect(field()).not.toBeNull();
  await search(command().what);
  await waitFor(() => expect(footer().join("")).toBe(SWITCHER_KEYS.record.replaceAll(" ", "")));
  await search("zzz-nothing");
  await waitFor(() => expect(footer()).toEqual([]));
});

const row = () => options().find(option => option.dataset.value?.startsWith("action:"))!;

const end = () => row().querySelector(".switcher-owner")?.textContent;

it("u5240d_cmd_enter_records_a_key_and_the_row_shows_it", async () => {
  await toCommand();
  switcherKey("Enter", { metaKey: true }, field()!);
  expect(end()).toBeDefined();
  expect(footer()).toEqual([]);
  switcherKey("T", { metaKey: true, altKey: true }, field()!);
  await waitFor(() => expect(appSettings().shortcuts).toEqual({ "agent.new": "alt+meta+KeyT" }));
  await waitFor(() => expect(end()).toBeUndefined());
  expect(row().querySelector("kbd")?.childElementCount).toBe(3);
  expect(field()).not.toBeNull();
  expect(chord("agent.new").presses).toEqual(["alt+meta+KeyT"]);
});

it("u5240d_a_refused_key_shows_its_cause_in_the_row_and_esc_cancels", async () => {
  const { app } = await toCommand();
  switcherKey("Enter", { metaKey: true }, field()!);
  const asking = end();
  switcherKey("N", { metaKey: true, altKey: true }, field()!);
  const taken = end();
  switcherKey("X", {}, field()!);
  const bare = end();
  expect(new Set([asking, taken, bare]).size).toBe(3);
  expect(field()!.value).toBe(command().what);
  switcherKey("Escape", {}, field()!);
  expect(end()).toBeUndefined();
  expect(field()).not.toBeNull();
  expect(appSettings().shortcuts).toEqual({});
  expect(app.calls.filter(call => call.method === "agent.spawn")).toEqual([]);
});

it("u5240d_plain_enter_still_runs_the_command_once", async () => {
  const { app } = await toCommand();

  switcherKey("Enter", {}, field()!);
  await waitFor(() => expect(field()).toBeNull());
  await waitFor(() => expect(app.calls.filter(call => call.method === "agent.spawn")).toHaveLength(1));
});

it("u5240e_record_mode_leaves_no_listener_behind", async () => {
  const { textarea, reached } = terminalField();

  await toCommand();

  const probe = () => {
    const press = new KeyboardEvent("keydown", { code: "KeyJ", key: "j", metaKey: true, bubbles: true, cancelable: true });

    textarea.dispatchEvent(press);

    return press.defaultPrevented;
  };

  field()!.focus();
  switcherKey("Enter", { metaKey: true }, field()!);
  expect(end()).toBeDefined();
  switcherKey("Escape", {}, field()!);
  switcherKey("Escape", {}, field()!);
  await waitFor(() => expect(field()).toBeNull());
  textarea.focus();
  expect(probe()).toBe(false);
  expect(reached).toEqual(["KeyJ"]);
  textarea.remove();
});
