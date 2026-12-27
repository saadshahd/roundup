import { cleanup, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { mountNavigation } from "../testing/navigationFixture";
import { event, NOW } from "../testing/nodes";

afterEach(() => { cleanup(); localStorage.clear(); sessionStorage.clear(); });

it("u468_attention_keeps_focus_until_activated", async () => {
  const { daemon, connected, emulators } = await mountNavigation();

  connected().rail.select("a1");

  const host = await waitFor(() => {
    const shown = emulators.made.get("t-a1")?.host?.firstElementChild;

    if (!(shown instanceof HTMLElement)) throw new Error("no terminal");

    return shown;
  });

  host.focus();

  daemon.emit(event({ name: "agent.status", data: { id: "a2", attempt: "1", status_revision: "9999", status: { kind: "needs-you", label: "needs you", since: NOW, finished: "0" } } }));
  await waitFor(() => expect(connected().rail.nodes.find(node => node.id === "a2")).toMatchObject({ status: { kind: "needs-you" } }));

  expect(connected().rail.selected()).toBe("a1");
  expect(document.activeElement).toBe(host);
  document.querySelector<HTMLElement>('.rail-row[data-id="a2"]')?.click();
  await waitFor(() => expect(connected().rail.selected()).toBe("a2"));
});
