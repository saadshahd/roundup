import type { captureFocus } from "../keys/focus";

export type Permission = ReturnType<typeof captureFocus>;

export type Advance = (permission?: Permission) => Promise<void>;

export type Choosing =
  | { kind: "owner"; id: number; anchor: HTMLElement; focus: Permission; advance?: Advance | undefined }
  | { kind: "home"; id: number; anchor: HTMLElement; focus: Permission; advance?: Advance | undefined }
  | { kind: "name"; id: number; focus: Permission }
  | { kind: "comment"; id: number; focus: Permission; advance?: Advance | undefined };
