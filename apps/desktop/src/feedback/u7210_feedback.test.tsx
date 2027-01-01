import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@solidjs/testing-library";
import { createSignal, flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import type { Check } from "@contracts/feedback/Check";
import type { Filed } from "@contracts/feedback/Filed";
import { RpcError, type FeedbackFacts } from "../app/seam";
import {
  connectProject,
  type ConnectedProject,
} from "../state/connectedProject";
import {
  field as filter,
  mountSwitcher,
  openSwitcher,
  switcherKey,
} from "../switcher/switcherFixture";
import { createFakeApp } from "../testing/fakeApp";
import type { Candidate } from "../toasts/queue";
import { copy } from "./copy";
import { versionsText } from "./facts";
import { Feedback } from "./Feedback";
import { requestFeedback } from "../feedbackRequest";
import { DialogFailure } from "../ink/MountedLine";
import { notice, notices } from "../testing/notices";

const ISSUE = "https://github.com/saadshahd/roundup/issues/7300";

const VERSIONS = "roundup 1.2.3 (abc) · herdr-core 0.1.20 · macOS 15.1";

const facts: FeedbackFacts = { version: "1.2.3", commit: "abc", macos: "15.1" };

const DIAGNOSTICS = "- Agents running: 2\n\nRecent daemon log:\n```text\nt INFO a one\n```\n";

const ready: Check = { gh: "ready", diagnostics: DIAGNOSTICS, herdrCore: "0.1.20" };

const stored = (text: string, issue: number | null = null) => ({ id: "d1", text, issue, tool: "rup", calls: [], notes: [] });

const closed = (gh: Check["gh"]): Check => ({ gh, diagnostics: DIAGNOSTICS });

afterEach(() => {
  cleanup();
  localStorage.clear();
});

const mount = async (
  check: Check | Promise<Check> = ready,
  read: () => Promise<FeedbackFacts> = async () => facts,
  claude: string | null = null,
) => {
  const app = createFakeApp();
  const sends: unknown[] = [];
  const toasts: Candidate[] = [];
  let filed: () => Promise<Filed> = async () => ({ number: 7300, url: ISSUE });

  app.handlers["feedback.check"] = () => check;

  app.handlers["feedback.send"] = (params) => {
    sends.push(params);

    return filed();
  };

  app.feedbackFacts = vi.fn(read);
  app.claudeBinary = async () => (claude === null ? null : { path: "/bin/claude", version: claude });
  app.opencodeBinary = async () => null;

  const connected = await connectProject(
    app,
    { name: "p", path: "/p" },
    () => false,
    () => 0,
  );

  const [connection, setConnection] = createSignal<ConnectedProject | undefined>(connected);

  render(() => (
    <Feedback notify={(candidate) => toasts.push(candidate)} app={app} connection={connection} project={() => "/p"} />
  ));
  await connected.rail.settled();

  return {
    app,
    connected,
    setConnection,
    sends,
    toasts,
    answer: (next: () => Promise<Filed>) => {
      filed = next;
    },
  };
};

const chord = (target: EventTarget = document.body) =>
  target.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: "F",
      code: "KeyF",
      metaKey: true,
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    }),
  );

const field = (): HTMLTextAreaElement => {
  const element = document.querySelector<HTMLTextAreaElement>(
    ".feedback-form textarea",
  );

  if (element === null) throw new Error("the dialog has no field");

  return element;
};

const form = () => document.querySelector(".feedback-form");

const versions = () =>
  document.querySelector(".feedback-versions")?.textContent;

const note = () => notices("status")[0]?.textContent;

const refused = () => submit().getAttribute("aria-disabled") === "true";

const submitOrNull = () =>
  document.querySelector<HTMLButtonElement>(
    '.feedback-form button[type="submit"]',
  );

const submit = (): HTMLButtonElement => {
  const button = submitOrNull();

  if (button === null) throw new Error("the dialog has no Send button");

  return button;
};

const open = async () => {
  chord();
  await waitFor(() => expect(document.activeElement).toBe(field()));
};

const type = (value: string) => {
  fireEvent.input(field(), { target: { value } });
  flush();
};

const press = async (text = "the Rail jumps") => {
  type(text);
  await waitFor(() => expect(refused()).toBe(false));
  fireEvent.click(submit());
};

it("u7210a_the_command_list_offers_send_feedback", async () => {
  const { app, connected } = await mountSwitcher();
  const read = vi.fn(async () => facts);

  connected.app.feedbackFacts = read;
  app.handlers["feedback.check"] = () => ready;
  render(() => (
    <Feedback notify={() => {}} app={connected.app} connection={() => connected} project={() => "/p"} />
  ));
  openSwitcher();
  await waitFor(() => expect(filter()).not.toBeNull());

  const search = filter();

  if (search === null) throw new Error("the command list did not open");

  fireEvent.input(search, { target: { value: "feedback" } });
  await screen.findByRole("option", { name: /Send feedback/ });
  switcherKey("Enter", {}, search);
  await waitFor(() => expect(form()).not.toBeNull());
  expect(read).toHaveBeenCalledTimes(1);
});

it("u7210a_the_menu_event_opens_the_dialog", async () => {
  await mount();

  window.dispatchEvent(new Event("open-feedback"));
  await waitFor(() => expect(document.activeElement).toBe(field()));
});

it("u7210a_the_chord_opens_the_dialog_and_a_terminal_does_not_receive_it", async () => {
  await mount();

  const terminal = document.body.appendChild(
    document.createElement("textarea"),
  );

  const reached: string[] = [];

  terminal.className = "xterm-helper-textarea";
  // listener-owner: the test's Terminal stand-in, which cleanup removes with the document body.
  terminal.addEventListener("keydown", (event) => reached.push(event.code));
  terminal.focus();
  expect(chord(terminal)).toBe(false);
  await waitFor(() => expect(form()).not.toBeNull());
  expect(reached).toEqual([]);
});

it("u7210a_a_second_request_opens_nothing_more", async () => {
  let resolve!: (value: FeedbackFacts) => void;

  const { app } = await mount(
    ready,
    () =>
      new Promise((done) => {
        resolve = done;
      }),
  );

  chord();
  window.dispatchEvent(new Event("open-feedback"));
  resolve(facts);
  await waitFor(() => expect(form()).not.toBeNull());
  chord(field());
  window.dispatchEvent(new Event("open-feedback"));
  expect(app.feedbackFacts).toHaveBeenCalledTimes(1);
  expect(document.querySelectorAll(".feedback-form")).toHaveLength(1);
});

it("u7210b_the_dialog_shows_the_field_the_versions_and_two_buttons", async () => {
  await mount();
  await open();
  expect(screen.getByRole("textbox", { name: copy.line })).toBe(field());
  expect(screen.queryByRole("checkbox")).toBeNull();
  await waitFor(() =>
    expect(versions()).toBe(versionsText(facts, ready.herdrCore)),
  );
  expect(
    screen.getAllByRole("button").map((button) => button.textContent),
  ).toEqual([copy.close, copy.send]);
});

it("u7210b_send_waits_for_text", async () => {
  const { sends } = await mount();

  await open();
  await waitFor(() => expect(submit().textContent).toBe(copy.send));
  expect(refused()).toBe(true);
  type("  \n ");
  fireEvent.click(submit());
  expect(refused()).toBe(true);
  expect(sends).toEqual([]);
  type("the Rail jumps");
  expect(refused()).toBe(false);
});

it("u7210b_escape_and_close_dismiss_and_restore_focus", async () => {
  for (const close of [
    () => fireEvent.keyDown(field(), { key: "Escape", code: "Escape" }),
    () => fireEvent.click(screen.getByRole("button", { name: copy.close })),
  ]) {
    await mount();
    const before = document.body.appendChild(document.createElement("button"));

    before.focus();
    chord(before);
    await waitFor(() => expect(document.activeElement).toBe(field()));
    type("discarded");
    close();
    await waitFor(() => expect(form()).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(before));
    chord(before);
    await waitFor(() => expect(field().value).toBe(""));
    cleanup();
    before.remove();
  }
});

it("u7210c_send_closes_the_dialog_and_the_notification_opens_the_issue", async () => {
  const { app, sends, toasts } = await mount();

  await open();
  await press();
  await waitFor(() => expect(form()).toBeNull());
  expect(sends).toEqual([
    { text: "the Rail jumps", versions: VERSIONS, diagnostics: DIAGNOSTICS },
  ]);
  expect(toasts).toHaveLength(1);
  expect(toasts[0]?.name).toContain("#7300");
  await expect(toasts[0]?.open("pointer")).resolves.toBeNull();
  expect(app.openedTargets).toEqual([{ kind: "url", url: ISSUE }]);
});

it("u7210c_a_failed_send_keeps_the_dialog_with_the_error_and_the_text", async () => {
  const { answer, sends, toasts } = await mount();
  const failure = new RpcError(-32002, "gh: HTTP 401: Bad credentials");

  answer(async () => {
    throw failure;
  });
  await open();
  await press();
  await waitFor(() =>
    expect(notice("alert").textContent).toBe(failure.message),
  );
  expect(field().value).toBe("the Rail jumps");
  expect(refused()).toBe(false);
  expect(toasts).toHaveLength(0);
  expect(sends).toHaveLength(1);
});

it("u7210c_the_app_stays_usable_while_it_files", async () => {
  const { answer, toasts } = await mount();
  let finish!: (issue: Filed) => void;

  answer(
    () =>
      new Promise((done) => {
        finish = done;
      }),
  );
  await open();
  await press();
  expect(refused()).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: copy.close }));
  await waitFor(() => expect(form()).toBeNull());
  expect(toasts).toHaveLength(0);
  finish({ number: 7300, url: ISSUE });
  await waitFor(() => expect(toasts).toHaveLength(1));
});

const sentTo = (app: { openedTargets: unknown[] }) =>
  // SAFETY: the seam records only `{ kind: "url", url }` targets in these tests.
  app.openedTargets.map((target) => (target as { url: string }).url);

const BODY = `## What happened\nthe Rail jumps\n\n## Done when\nThe behaviour above no longer happens; a scenario and a test name it.\n\n## Diagnostics\n- roundup 1.2.3 (abc) · macOS 15.1\n${DIAGNOSTICS.trimEnd()}\n`;

it("af6_without_gh_send_opens_the_new_issue_page_with_the_text", async () => {
  const { app, sends } = await mount(closed("missing"));

  await open();
  await waitFor(() => expect(note()).toBe(copy.noGh));
  await press();
  await waitFor(() => expect(app.openedTargets).toHaveLength(1));

  const url = new URL(sentTo(app)[0] ?? "");

  expect(url.origin + url.pathname).toBe(
    "https://github.com/saadshahd/roundup/issues/new",
  );
  expect(url.searchParams.get("title")).toBe("the Rail jumps");
  expect(url.searchParams.get("body")).toBe(BODY);
  expect(sends).toEqual([]);
  await waitFor(() => expect(form()).toBeNull());
});

it("af6_a_long_body_is_cut_with_the_marker", async () => {
  const { app } = await mount(closed("signed-out"));

  await open();
  await waitFor(() => expect(note()).toBe(copy.signedOut));
  await press("é".repeat(5000));
  await waitFor(() => expect(app.openedTargets).toHaveLength(1));

  const url = sentTo(app)[0] ?? "";
  const body = new URL(url).searchParams.get("body") ?? "";

  expect(body.endsWith("[…cut]")).toBe(true);
  expect(encodeURIComponent(body).length).toBeLessThanOrEqual(6000);
});

it("af6_a_draft_with_an_issue_opens_that_issue_page", async () => {
  const { app } = await mount(closed("missing"));

  app.handlers["feedback.draftGet"] = () => stored("boom", 12);
  app.handlers["feedback.draftDiscard"] = () => null;

  requestFeedback({ kind: "draft", draft: "d1", text: "boom" });
  await waitFor(() => expect(field().value).toBe("boom"));
  await waitFor(() => expect(note()).toBe(copy.noGh));
  fireEvent.click(submit());
  await waitFor(() =>
    expect(sentTo(app)).toEqual([
      "https://github.com/saadshahd/roundup/issues/12",
    ]),
  );
});

it("af2_close_and_escape_keep_the_draft", async () => {
  const { app } = await mount();
  const discarded: unknown[] = [];

  app.handlers["feedback.draftGet"] = () => stored("boom", 12);
  app.handlers["feedback.draftDiscard"] = (params) => {
    discarded.push(params);

    return null;
  };

  requestFeedback({ kind: "draft", draft: "d1", text: "boom" });
  await waitFor(() => expect(field().value).toBe("boom"));
  fireEvent.keyDown(field(), { key: "Escape" });
  await waitFor(() => expect(form()).toBeNull());
  expect(discarded).toEqual([]);
});

it("af2_a_failed_send_keeps_the_draft_and_a_sent_one_is_gone", async () => {
  const { app, sends, answer } = await mount();
  const discarded: unknown[] = [];

  app.handlers["feedback.draftGet"] = () => stored("boom", 12);
  app.handlers["feedback.draftDiscard"] = (params) => {
    discarded.push(params);

    return null;
  };

  answer(async () => {
    throw new RpcError(-32002, "gh: HTTP 401: Bad credentials");
  });

  requestFeedback({ kind: "draft", draft: "d1", text: "boom" });
  await waitFor(() => expect(field().value).toBe("boom"));
  await waitFor(() => expect(refused()).toBe(false));
  fireEvent.click(submit());
  await waitFor(() => expect(sends).toHaveLength(1));
  expect(sends[0]).toMatchObject({ text: "boom", issue: 12 });
  await waitFor(() => expect(refused()).toBe(false));
  expect(discarded).toEqual([]);
  answer(async () => ({ number: 12, url: ISSUE }));
  fireEvent.click(submit());
  await waitFor(() => expect(discarded).toEqual([{ draft: "d1" }]));
});

it("af5_report_opens_the_dialog_with_the_error_text", async () => {
  await mount();
  render(() => <DialogFailure message="Could not open the Terminal" dismiss={() => {}} />);
  fireEvent.click(screen.getByRole("button", { name: "Report…" }));
  await waitFor(() => expect(field().value).toBe("Could not open the Terminal"));
});

it("fb12_the_dialog_reads_facts_before_it_mounts_and_asks_for_no_screen", async () => {
  let resolve!: (value: FeedbackFacts) => void;

  const { app } = await mount(
    ready,
    () =>
      new Promise((done) => {
        resolve = done;
      }),
  );

  chord();
  expect(app.feedbackFacts).toHaveBeenCalledTimes(1);
  expect(form()).toBeNull();
  resolve(facts);
  await waitFor(() => expect(form()).not.toBeNull());
  expect(screen.queryByRole("checkbox")).toBeNull();
  expect(document.body.textContent).not.toMatch(/screenshot|Screen Recording/i);
});

it("fb12_the_versions_line_shows_the_release_version_and_the_engines", async () => {
  await mount(ready, async () => facts, "2.1.0");
  await open();
  await waitFor(() =>
    expect(versions()).toBe(versionsText(facts, ready.herdrCore, ["claude 2.1.0"])),
  );
});

it("fb12_a_failed_facts_read_still_opens_the_dialog", async () => {
  await mount(ready, async () => {
    throw new Error("no facts");
  });
  await open();
  expect(versions()).toBe(`roundup · herdr-core 0.1.20 · macOS ${copy.unknown}`);
});

it("fb11_gh_files_the_diagnostics_the_check_answered", async () => {
  const { sends } = await mount();

  await open();
  await press();
  await waitFor(() => expect(sends).toHaveLength(1));
  expect(sends[0]).toMatchObject({ diagnostics: DIAGNOSTICS });
  expect(sends[0]).not.toHaveProperty("shot");
});

it("fb11_a_long_log_is_cut_before_the_outcome_and_the_version", async () => {
  const { app } = await mount({ gh: "missing", diagnostics: `- Agents running: 1\n\n\`\`\`text\n${"line é\n".repeat(2000)}\`\`\`\n` });

  await open();
  await press();
  await waitFor(() => expect(app.openedTargets).toHaveLength(1));

  const body = new URL(sentTo(app)[0] ?? "").searchParams.get("body") ?? "";

  expect(body.endsWith("[…cut]")).toBe(true);
  expect(encodeURIComponent(body).length).toBeLessThanOrEqual(6000);
  expect(body).toContain("## Done when");
  expect(body).toContain("- roundup 1.2.3 (abc)");
});

it("fb13_a_report_request_opens_the_dialog_across_a_daemon_reopen", async () => {
  const { setConnection, connected } = await mount();

  setConnection(undefined);
  flush();
  requestFeedback({ kind: "error", text: "Could not open the Terminal" });
  await waitFor(() => expect(field().value).toBe("Could not open the Terminal"));
  setConnection(connected);
  flush();
  await waitFor(() => expect(field().value).toBe("Could not open the Terminal"));
});

it("fb13_an_open_dialog_keeps_its_text_when_the_connection_is_replaced", async () => {
  const { setConnection, connected } = await mount();

  await open();
  type("the Rail jumps");
  setConnection(undefined);
  flush();
  expect(field().value).toBe("the Rail jumps");
  setConnection(connected);
  flush();
  await waitFor(() => expect(refused()).toBe(false));
  expect(field().value).toBe("the Rail jumps");
});

it("fb13_send_while_the_daemon_is_away_files_in_the_browser_or_shows_a_line", async () => {
  const { app, sends, setConnection } = await mount();

  await open();
  setConnection(undefined);
  flush();
  await waitFor(() => expect(note()).toBe(copy.noDaemon));
  await press();
  await waitFor(() => expect(app.openedTargets).toHaveLength(1));
  expect(new URL(sentTo(app)[0] ?? "").searchParams.get("title")).toBe("the Rail jumps");
  expect(sends).toEqual([]);
  await waitFor(() => expect(form()).toBeNull());
});

it("fb13_send_after_a_reopen_files_once_on_the_new_connection", async () => {
  const { sends, setConnection, connected } = await mount();

  await open();
  setConnection(undefined);
  flush();
  await waitFor(() => expect(note()).toBe(copy.noDaemon));
  setConnection(connected);
  flush();
  await waitFor(() => expect(note()).toBeUndefined());
  await press();
  await waitFor(() => expect(form()).toBeNull());
  expect(sends).toHaveLength(1);
});

it("fb14_a_report_press_without_a_connection_is_kept_and_opens_later", async () => {
  const { setConnection, connected } = await mount();

  setConnection(undefined);
  flush();
  render(() => <DialogFailure message="Could not open the Terminal" dismiss={() => {}} />);
  fireEvent.click(screen.getByRole("button", { name: "Report…" }));
  await waitFor(() => expect(field().value).toBe("Could not open the Terminal"));
  setConnection(connected);
  flush();
  expect(field().value).toBe("Could not open the Terminal");
});
