import { cleanup } from "@solidjs/testing-library";
import { afterEach, describe, expect, it } from "vitest";
import { openLists, padRow, todoRow } from "./testing/rowPatchRig";

afterEach(cleanup);

const seeded = (seed: number) => () => {
  seed = (seed * 1664525 + 1013904223) % 4294967296;

  return seed / 4294967296;
};

const initial = () => ({
  pads: Array.from({ length: 20 }, (_, at) => padRow(`pad-${at}`)),
  todos: Array.from({ length: 20 }, (_, at) => todoRow(at + 1)),
});

describe("re8934f the patched lists equal a fresh list", () => {
  it("re8934f_after_1000_pushes_the_lists_equal_a_fresh_list", async () => {
    const { pads, todos } = initial();
    const rig = await openLists(pads, todos);
    const random = seeded(8934);

    const pick = <T,>(items: readonly T[]): T => {
      const item = items[Math.floor(random() * items.length)];

      if (item === undefined) throw new Error("nothing to pick");

      return item;
    };

    const before = { pads: rig.count("pad.list"), todos: rig.count("todo.list") };
    let nextTodo = 21;

    for (let step = 0; step < 1000; step++) {
      const burst = random() < 0.2 ? 2 : 1;
      const kind = pick(["pad.changed", "pad.deleted", "todo.created", "todo.updated", "todo.deleted"]);

      if (kind === "pad.changed" && rig.padStore.pads.length > 0) {
        const { name } = pick(rig.padStore.pads);

        rig.padStore.pads = rig.padStore.pads.map(pad => pad.name === name ? { ...pad, revision: pad.revision + 1, updated_at: step } : pad);

        for (let at = 0; at < burst; at++) rig.push({ name: "pad.changed", data: { name } });
      } else if (kind === "pad.deleted" && rig.padStore.pads.length > 5) {
        const { name } = pick(rig.padStore.pads);

        rig.padStore.pads = rig.padStore.pads.filter(pad => pad.name !== name);
        rig.push({ name: "pad.deleted", data: { name } });
      } else if (kind === "todo.created") {
        const made = todoRow(nextTodo++, { title: `made ${step}` });

        rig.todoStore.todos = [...rig.todoStore.todos, made];

        for (let at = 0; at < burst; at++) rig.push({ name: "todo.created", data: made });
      } else if (kind === "todo.updated" && rig.todoStore.todos.length > 0) {
        const { id } = pick(rig.todoStore.todos);

        rig.todoStore.todos = rig.todoStore.todos.map(todo => todo.id === id ? { ...todo, title: `title ${step}`, done: random() < 0.5 } : todo);

        for (let at = 0; at < burst; at++) rig.push({ name: "todo.updated", data: { ...pick(rig.todoStore.todos.filter(todo => todo.id === id)) } });
      } else if (kind === "todo.deleted" && rig.todoStore.todos.length > 5) {
        const { id } = pick(rig.todoStore.todos);

        rig.todoStore.todos = rig.todoStore.todos.filter(todo => todo.id !== id);
        rig.push({ name: "todo.deleted", data: { id } });
      }

      await rig.pads.settled();
      await expect.poll(() => rig.todos.all().length).toBe(rig.todoStore.todos.length);
    }

    const rows = <T extends { body?: string; text?: string }>(items: readonly T[]) => items.map(({ body: _body, text: _text, ...row }) => row);

    await expect.poll(() => rig.todos.all()).toEqual(rows(rig.todoStore.todos));
    expect(rig.pads.pads()).toEqual(rows(rig.padStore.pads));
    expect(rig.count("pad.list")).toBe(before.pads);
    expect(rig.count("todo.list")).toBe(before.todos);
  });

  it("re8934f_a_lag_resyncs_each_list_once", async () => {
    const { pads, todos } = initial();
    const rig = await openLists(pads, todos);
    const before = { pads: rig.count("pad.list"), todos: rig.count("todo.list") };

    rig.padStore.pads = rig.padStore.pads.slice(2).map(pad => ({ ...pad, revision: 9 }));
    rig.todoStore.todos = [...rig.todoStore.todos.slice(3), todoRow(99)];

    await Promise.all([rig.pads.reload(), rig.todos.reload()]);

    expect(rig.count("pad.list") - before.pads).toBe(1);
    expect(rig.count("todo.list") - before.todos).toBe(1);
    expect(rig.pads.pads().map(pad => pad.name)).toEqual(rig.padStore.pads.map(pad => pad.name));
    expect(rig.todos.all().map(todo => todo.id)).toEqual(rig.todoStore.todos.map(todo => todo.id));
  });
});
