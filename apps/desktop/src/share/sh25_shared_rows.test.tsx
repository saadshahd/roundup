import { cleanup, fireEvent, render, screen } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import type { ShareCopy } from "@contracts/share/ShareCopy";
import { LABELS } from "../ink/KindGlyph";
import { copy } from "./copy";
import { SharedRows } from "./SharedRows";

afterEach(cleanup);

const shared: ShareCopy = {
  at: 1_000_000 - 120_000,
  up: true,
  snapshot: {
    workstream: "w1", name: "Audit", owner: "saadshahd",
    agents: [
      { name: "Door", status: "working", login: "saadshahd", mac: "saad's Mac" },
      { name: "Spec Checker", status: "working", login: "alex", mac: "alex's Mac" },
    ],
  },
};

it("sh25_each_shared_agent_row_carries_a_mac_chip", () => {
  const open = vi.fn();
  render(() => <SharedRows shared={shared} login="alex" now={1_000_000} onOpen={open} />);
  expect(screen.getByText(copy.joined(copy.sharedBy("saadshahd"), copy.updated("2m")))).toBeTruthy();
  const rows = screen.getAllByRole("listitem");
  expect(rows.map((row) => row.textContent)).toEqual(["Doorsaad's Mac", "Spec Checkeralex's Mac"]);
  expect(screen.getAllByRole("img", { name: LABELS.working })).toHaveLength(2);
  expect(rows.map((row) => row.querySelector(".share-row-status")?.getAttribute("data-state"))).toEqual(["working", "working"]);
  expect(screen.getByText("saad's Mac").className).toBe("share-chip");
  expect(screen.getByText("alex's Mac").className).toBe("share-chip");
  expect(screen.queryByRole("button", { name: copy.openTerminal("Door") })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: copy.openTerminal("Spec Checker") }));
  expect(open).toHaveBeenCalledExactlyOnceWith("Spec Checker");
  expect(screen.getAllByRole("button")).toHaveLength(1);
});
