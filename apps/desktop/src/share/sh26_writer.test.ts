import { expect, it } from "vitest";
import type { Actor } from "@contracts/Actor";
import { writerLine } from "./writer";

const actor = (kind: Actor["kind"], id: string, parent: string | null = null): Actor => ({ kind, id, parent });

it("sh26_every_edit_names_its_writer_by_login", () => {
  expect(writerLine(actor("guest", "alex"))).toBe("@alex");
  expect(writerLine(actor("guest", "alex", "Spec Checker"))).toBe("@alex via Spec Checker");
  expect(writerLine(actor("user", "saadshahd"), { own: true })).toBe("@saadshahd · edited just now");
  expect(writerLine(actor("user", "saadshahd"))).toBe("@saadshahd");
});
