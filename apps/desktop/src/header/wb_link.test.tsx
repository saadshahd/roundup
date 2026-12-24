import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { OWN_CONTRACT } from "../app/contractMatch";
import { notices } from "../testing/notices";
import { keyOfPath } from "../window/linkRoute";
import "../window/nativeOpen";
import { openTabs, path, projectTabs, tab } from "./stripFixture";

beforeEach(() => {
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(20);
  vi.spyOn(document.documentElement, "clientWidth", "get").mockReturnValue(1024);
  vi.spyOn(document.documentElement, "clientHeight", "get").mockReturnValue(768);
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
  document.documentElement.removeAttribute("style");
  localStorage.clear();
});

const keyed = async () => {
  const { app } = await openTabs({ api: [], web: [] });

  for (const name of ["api", "web"]) app.of(path(name)).handlers["daemon.ping"] = () => ({ pong: true, pid: 1, project: path(name), projectKey: `${name}-0000000000000000`, contract: { fingerprint: OWN_CONTRACT.fingerprint } });

  return app;
};

const link = (key: string) => `roundup://project?project=${key}`;

const receive = (app: Awaited<ReturnType<typeof keyed>>, key: string) => {
  app.nativeOpen({ kind: "link", url: link(key) });
  flush();
};

const selected = (name: string) => tab(name).getAttribute("aria-selected");

const copyOn = async (app: Awaited<ReturnType<typeof keyed>>, name: string) => {
  fireEvent.contextMenu(tab(name), { clientX: 40, clientY: 10 });
  await app.pickMenu("Copy link");
};

const linkRead = (app: Awaited<ReturnType<typeof keyed>>) =>
  ["api", "web"].flatMap(name => app.of(path(name)).calls).concat(app.calls).filter(call => call.method === "link.read");

const settingsTab = (name: string) => screen.queryByRole("tab", { name, selected: true });

describe("wb5 Copy link and the Project link", () => {
  it("wb5_copy_link_copies_the_projects_link_and_checks_that_tab_for_1500ms", async () => {
    const app = await keyed();

    document.documentElement.style.setProperty("--duration-copy", "1500ms");

    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });

    fireEvent.contextMenu(tab("web"), { clientX: 40, clientY: 10 });
    app.menuResolve?.("copy-link");

    for (let turn = 0; turn < 20 && !within(tab("web")).queryByRole("status"); turn++) {
      await new Promise(done => setImmediate(done));
      flush();
    }

    expect(app.clipboardWrites).toEqual([link("web-0000000000000000")]);
    expect(within(tab("api")).queryByRole("status")).toBeNull();

    vi.advanceTimersByTime(1499);
    flush();
    expect(within(tab("web")).queryByRole("status")).not.toBeNull();
    vi.advanceTimersByTime(1);
    flush();
    expect(within(tab("web")).queryByRole("status")).toBeNull();
  });

  it("wb5_a_failed_copy_shows_the_failure_and_no_check", async () => {
    const app = await keyed();

    app.clipboardFailure = new Error("clipboard is busy");
    await copyOn(app, "web");
    await waitFor(() => expect(notices("alert")).toHaveLength(1));
    expect(within(tab("web")).queryByRole("status")).toBeNull();
  });

  it("wb5_the_link_selects_a_running_project_and_closes_either_settings_without_link_read", async () => {
    const app = await keyed();

    app.nativeOpen({ kind: "link", url: "roundup://settings/appearance?project=api-0000000000000000" });
    await waitFor(() => expect(settingsTab("Appearance")).not.toBeNull());
    receive(app, "api-0000000000000000");
    await waitFor(() => expect(settingsTab("Appearance")).toBeNull());

    fireEvent.contextMenu(tab("web"), { clientX: 40, clientY: 10 });
    await app.pickMenu("Project settings");
    await waitFor(() => expect(settingsTab("Worktrees")).not.toBeNull());
    fireEvent.click(tab("api"));
    receive(app, "web-0000000000000000");
    await waitFor(() => expect(selected("web")).toBe("true"));
    await waitFor(() => expect(settingsTab("Worktrees")).toBeNull());
    expect(linkRead(app)).toEqual([]);
  });

  it("wb5_the_link_selects_a_tab_whose_project_has_exited", async () => {
    const app = await keyed();

    fireEvent.click(tab("api"));
    app.exitDaemon({ code: 1 }, path("web"));
    expect(selected("web")).toBe("false");
    receive(app, await keyOfPath(path("web")));
    await waitFor(() => expect(selected("web")).toBe("true"));
    expect(linkRead(app)).toEqual([]);
  });

  it("wb5_a_closed_recent_project_is_offered_and_an_unknown_key_is_refused", async () => {
    const app = await keyed();

    app.recentProjects = async () => [path("gone")];
    receive(app, "other-0000000000000000");
    await screen.findByText(text => text.includes("other-0000000000000000"));
    expect(projectTabs()).toHaveLength(2);

    receive(app, await keyOfPath(path("gone")));
        app.add(path("gone"));
    app.of(path("gone")).handlers["rail.tree"] = () => [];
    app.of(path("gone")).handlers["terminal.list"] = () => [];
    fireEvent.click(await screen.findByRole("button", { name: "Open gone" }));
    await waitFor(() => expect(projectTabs()).toHaveLength(3));
    expect(linkRead(app)).toEqual([]);
  });
});
