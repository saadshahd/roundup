import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { mountAskBar, input } from "../ask/askFixture";
import { message } from "../testing/centreFixture";
import { ConnectedProjectContext } from "../state/connectedProject";
import PadRichEditor from "../pads/PadRichEditor";
import { ToastHost } from "../testing/toastHost";

Range.prototype.getClientRects ??= () => document.body.getClientRects();

Range.prototype.getBoundingClientRect ??= () => new DOMRect();

afterEach(cleanup);

const body = "`````toy\nagent: docs\nmodel: retry\ntitle: tries\nattempts: 4 | 1..8\nwait: 100 | 50..2000\n`````\n";

// The Todo body's own mount (`todos/EditableText.tsx`): `item="todo"` with its field label.
it("ty3_a_todo_body_draws_a_toy_and_use_these_sends_one_note_naming_the_todo", async () => {
  const mounted = await mountAskBar();
  let changed = 0;

  mounted.app.handlers["message.send"] = (params) => message(1, { to: params.to, body: params.body });

  render(() => <ToastHost><ConnectedProjectContext value={mounted.connected}>
    <PadRichEditor item="todo" label="Body" source={{ name: "Fix the save toast", home: null }} text={body} readonly={false} autofocus={false} onChange={() => { changed++; }} onText={() => {}} onBlur={() => {}} onReady={() => {}} />
  </ConnectedProjectContext></ToastHost>);
  await waitFor(() => expect(document.querySelector(".toy-use")).not.toBeNull());

  fireEvent.click(document.querySelector(".toy-use") ?? document.body);

  await waitFor(() => expect(mounted.app.calls.filter((call) => call.method === "message.send")).toEqual([expect.objectContaining({ params: expect.objectContaining({ to: "docs", body: expect.stringMatching(/^set tries: attempts 4, wait 100.* in “Fix the save toast”$/) }) })]));
  expect(input()).toBeNull();
  expect(changed).toBe(0);
});
