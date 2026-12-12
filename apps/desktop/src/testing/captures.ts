import { join, resolve } from "node:path";

const root = () => resolve(process.cwd(), "../..", "artifacts/ux");

/** L105: the directory a capture test writes `<id>`'s PNGs and checks to, or null when this run does not name `<id>`. Creates nothing. */
export function captureDir(id: string): string | null {
  const named = (process.env.ROUNDUP_CAPTURES ?? "")
    .split(",")
    .map((part) => part.trim());

  const target = named.includes(id)
    ? id
    : (named.find((name) =>
        Object.values(observerTable).some(
          (observer) =>
            "aliases" in observer &&
            Object.entries(observer.aliases).some(
              ([selection, source]) => selection === name && source === id,
            ),
        ),
      ) ?? null);

  if (target === null) return null;

  if (id.startsWith("J"))
    return /^J[0-9]+[a-z]?$/.test(id) ? join(root(), "journey", id) : null;

  return join(root(), target);
}

// Named observers, including ids passed through capture helpers. Vitest owns discovery
// and scheduling; this table only names the existing observer files.
const observerTable = {
  "src/rail/u5690_rendered.test.ts": [
    "U5690a",
    "U5690b",
    "U5690c",
    "U5690d",
    "U5690e",
  ],
  "src/app/u5765_rendered.test.ts": ["U5765"],
  "src/rail/u5742_browser.test.ts": ["U5742a", "U5742b", "U5742c", "U5742d"],
  "src/rail/u5531_capture.test.ts": ["U5531b", "U5531c", "U5940a"],
  "src/rail/u6119_rail_rendered.test.ts": ["U6119b"],
  "src/rail/u6228_rendered.test.ts": ["U6228a"],
  "src/rail/u5690c_capture.test.ts": ["U5690c"],
  "src/app/u5502_rendered.test.ts": ["U5502", "U5503"],
  "src/pads/u5561a_browser.test.ts": ["U5561a"],
  "src/pads/u5561b_menu_browser.test.ts": {
    ids: ["U5561b", "U5631"],
    aliases: { U5631: "U5561b" },
  },
  "src/pads/u5561b_save_browser.test.ts": {
    ids: ["U5561b", "U5704a", "U5631"],
    aliases: { U5631: "U5561b" },
  },
  "src/pads/u5575a_browser.test.ts": ["U5575a", "U5704a"],
  "src/pads/u5561c_real_browser.test.ts": ["U5561c"],
  "src/rail/u5217_browser.test.ts": ["U5217"],
  "src/rail/u5555_browser.test.ts": ["U5555", "U4313b"],
  "src/rail/u5629_browser.test.ts": ["U5629"],
  "src/keys/u5557_browser.test.ts": ["U5557a", "U5557c"],
  "src/rail/u5501_capture.test.ts": ["U5501", "U5721"],
  "src/app/u3560_browser.test.ts": ["U3560e"],
  "src/app/u3787f_browser.test.ts": ["U3787f"],
  "src/app/u3791c_rendered.test.ts": ["U3791c"],
  "src/app/u6249_rendered.test.ts": ["U6249a"],
  "src/links/lh24_rendered.test.ts": ["LH24"],
  "src/pads/pk10_browser.test.ts": ["PK10"],
  "src/app/z3742h_browser.test.ts": ["Z3742h"],
  "src/ask/dv5_rendered.test.ts": ["DV5", "DV6"],
  "src/ask/u505_ask_rows.test.tsx": ["U504", "U505"],
  "src/ask/u3787c_browser.test.ts": ["U3787c"],
  "src/ask/u8048d_browser.test.ts": ["U8048d"],
  "src/bubbles/u2224_rendered.test.ts": ["U2224"],
  "src/bubbles/u2236_browser.test.ts": ["U2892", "U4459"],
  "src/bubbles/u3756ac_door_terminal.test.ts": ["U3756a", "U3756c"],
  "src/bubbles/u3756d_initial_focus.test.ts": ["U3756d"],
  "src/bubbles/u3756b_completions.test.ts": ["U3756b"],
  "src/bubbles/u4274_navigation.test.tsx": ["U4453c"],
  "src/bubbles/u4390_browser.test.ts": ["U4390"],
  "src/bubbles/u4424_browser.test.ts": ["U4424a", "U4424b"],
  "src/bubbles/u469_bar.test.ts": ["U469"],
  "src/changes/u2539b_rendered.test.ts": ["U2539b"],
  "src/changes/u2540_rendered.test.ts": [
    "U2540",
    "U2773e",
    "U5646a",
    "U5646b",
    "U5646c",
    "U5646d",
  ],
  "src/changes/u7675_rendered.test.ts": ["U7675g"],
  "src/changes/u7676_rendered.test.ts": ["U7676e"],
  "src/changes/u7677_rendered.test.ts": ["U7677f"],
  "src/changes/u7678_rendered.test.ts": ["U7678e"],
  "src/changes/u7854_rendered.test.ts": ["U7854f"],
  "src/changes/u7679_rendered.test.ts": ["U7679f"],
  "src/changes/u7683_rendered.test.ts": ["U7683h", "U8032d"],
  "src/changes/u8009_rendered.test.ts": ["U8009d"],
  "src/changes/u8027_rendered.test.ts": ["U8027d"],
  "src/changes/u8012_rendered.test.ts": ["U8012c"],
  "src/changes/u8031_rendered.test.ts": ["U8031d"],
  "src/changes/u7685_rendered.test.ts": ["U7685h"],
  "src/changes/u7688_rendered.test.ts": ["U7688h"],
  "src/changes/u7704_rendered.test.ts": ["U7704h"],
  "src/changes/u7703_rendered.test.ts": ["U7703f"],
  "src/changes/u7709_rendered.test.ts": ["U7709f"],
  "src/changes/u7698_rendered.test.ts": ["U7698f"],
  "src/changes/u7700_rendered.test.ts": ["U7700g"],
  "src/changes/u7702_rendered.test.ts": ["U7702g"],
  "src/changes/u7689_rendered.test.ts": ["U7689g"],
  "src/changes/cvf1e_rendered.test.ts": ["CVF1e"],
  "src/changes/u7690_rendered.test.ts": ["U7690d"],
  "src/changes/u7695_rendered.test.ts": ["U7695d", "U8032d"],
  "src/changes/u7691_rendered.test.ts": ["U7691e"],
  "src/changes/u7693_rendered.test.ts": ["U7693d"],
  "src/drawer/u3010b_rendered.test.ts": ["U3010b"],
  "src/drawer/u4458_browser.test.ts": ["U4458", "U4911a"],
  "src/header/u449_rendered.test.ts": ["U449", "U451"],
  "src/header/u475_browser.test.ts": ["U7978a"],
  "src/header/u497_rendered.test.ts": ["U497"],
  "src/importer/u2875d_import_panel.test.tsx": [
    "U3049a",
    "U3049b",
    "U3299a",
    "U3299c",
    "U3299d",
    "U5558a",
    "U5558c",
    "U5558d",
    "U5558e",
  ],
  "src/importer/u3787c_browser.test.ts": ["U3787c"],
  "src/inbox/u3770_browser.test.ts": ["P3557c", "U3770a", "U3770b", "U3770e"],
  "src/inbox/u3787c_browser.test.ts": ["U3787c"],
  "src/ink/u4464_capture.test.ts": ["U4464", "U5163", "U401", "U5740a"],
  "src/ink/u86_capture.test.ts": ["U86"],
  "src/keys/u3714_browser.test.ts": [
    "U3713",
    "U3714",
    "U3715",
    "U3716",
    "T4905",
  ],
  "src/keys/u4685_browser.test.ts": ["U4685a", "U4685b"],
  "src/keys/u4692_attention.test.tsx": ["U4692", "U4692a"],
  "src/keys/u4690_browser.test.ts": [
    "U4690",
    "U4690a",
    "U4690b",
    "U4690c",
    "U4690d",
    "U4690e",
  ],
  "src/pads/u5808b_colour_palette_capture.test.ts": ["U5808a", "U5808b"],
  "src/pads/u5562c_browser.test.ts": ["U5562b", "U5562c", "U5562d"],
  "src/pads/u5562d_real_browser.test.ts": {
    ids: ["U5562a", "U5562b", "U5562c", "U5562d", "U5703a"],
    aliases: { U5703a: "U5562a" },
  },
  "src/pads/u4698b_browser.test.ts": [
    "U4698b",
    "U5560a",
    "U5574a",
    "U5574b",
    "U5705",
    "U5631",
  ],
  "src/pads/p2544a_browser.test.ts": ["U5559a", "U5559b"],
  "src/pads/u3732_real_daemon_agent_owner.test.tsx": ["U3736"],
  "src/rail/menu/u3787a_browser.test.ts": [
    "U3787a",
    "U150",
    "U459",
    "U460",
    "U486",
    "U3512a",
  ],
  "src/rail/menu/u4461_rendered.test.ts": ["U4461", "U4601"],
  "src/rail/u3787c_browser.test.ts": ["U3787c"],
  "src/rail/u426_rendered.test.ts": ["U350", "U427", "U428"],
  "src/rail/u4547a_browser.test.ts": ["U4547a"],
  "src/rail/u4547bc_browser.test.ts": ["U4547b", "U4547c"],
  "src/rail/u4547d_browser.test.ts": ["U4547d"],
  "src/rail/u4547e_browser.test.ts": ["U4547e"],
  "src/rail/u4644_capture.test.ts": ["U4644"],
  "src/rail/u4896_capture.test.ts": {
    ids: ["U4896", "U4898", "U447"],
    aliases: { U447: "U4898" },
  },
  "src/rail/u522_browser.test.ts": ["U522"],
  "src/rail/u520_tree_walk.test.ts": [
    "U5483a",
    "U5483b",
    "U5483c",
    "U5645a",
    "U5645b",
    "U5645c",
  ],
  "src/settings/u3799_app_settings.test.tsx": ["U3813", "U3814", "U3815"],
  "src/settings/u3799_rendered.test.ts": ["U3799", "U3805", "U4277c"],
  "src/settings/u4687_capture.test.ts": ["U4687a"],
  "src/settings/u4688_rendered.test.ts": ["U4688a", "U4688b"],
  "src/settings/u4277_rendered.test.ts": [
    "U4277a",
    "U4277b",
    "U4277c",
    "U5560b",
  ],
  "src/shelf/u371_reserved_modes.test.ts": ["U2892"],
  "src/shelf/u6224_peek.test.ts": ["U6224"],
  "src/shelf/u3787c_browser.test.ts": ["U3787c"],
  "src/shelf/u3789_browser.test.ts": {
    ids: ["U3800a", "U4908", "U4708", "U4709a", "U4709b", "U4709c"],
    aliases: {},
  },
  "src/shelf/u4463_browser.test.ts": ["U4463"],
  "src/state/u3787f_storage_browser.test.ts": ["U3787f"],
  "src/state/n5467b_storage_browser.test.ts": ["N5467b"],
  "src/switcher/u2572_browser.test.ts": {
    ids: ["P3557c", "U2572d", "U4681", "UA13"],
    aliases: { UA13: "U2572d" },
  },
  "src/switcher/u7707e_capture.test.ts": ["U7707e"],
  "src/switcher/u3787c_browser.test.ts": ["U3787c", "U4682"],
  "src/terminal/s3806c_scale.test.ts": ["U4590"],
  "src/terminal/u5552_rendered.test.ts": ["U5552d", "U5552e"],
  "src/terminal/u3517_browser.test.ts": [
    "U3517b",
    "U3517c",
    "U3517f",
    "U4456a",
    "U4456b",
    "U4456c",
    "U4456d",
    "U4590",
    "U4592",
    "U4649",
    "U4679",
  ],
  "src/terminal/u3517_type.test.ts": ["U4590"],
  "src/terminal/u3530_browser.test.ts": ["U3530a"],
  "src/terminal/u365_browser.test.ts": ["U365", "U505"],
  "src/terminal/u3707_browser.test.ts": ["U3707"],
  "src/terminal/u4315_header.test.tsx": ["U4355"],
  "src/terminal/u4453a_terminal_only.test.tsx": ["U4453a", "U4453b"],
  "src/terminal/u4590_preparation.test.tsx": ["U4590"],
  "src/terminal/u467_browser.test.ts": ["U467", "U468"],
  "src/terminal/u3529abc_browser.test.ts": [
    "U3529",
    "U3529a",
    "U3529b",
    "U3529c",
    "U3529d",
    "U5515a",
    "U5515b",
    "U5515c",
    "U5515d",
    "U5515e",
    "U5549a",
    "U5549b",
    "U5549c",
    "U5549d",
  ],
  "src/terminal/u5515abcd_browser.test.ts": [
    "U5515a",
    "U5515b",
    "U5515c",
    "U5515d",
  ],
  "src/terminal/u5549ab_browser.test.ts": ["U5549a", "U5549b"],
  "src/terminal/u5549c_browser.test.ts": ["U5549c"],
  "src/terminal/u59_real_daemon.test.ts": ["U4590"],
  "src/testing/u2875d_rendered.test.ts": ["U2875d"],
  "src/testing/u3787d_capture.test.ts": ["U3787d", "U5463c"],
  "src/settings/u7208_capture.test.ts": ["U7208a"],
  "src/testing/u463_real_daemon.test.ts": [
    "U5552a",
    "A4899a",
    "U2875d",
    "U3037d",
    "U4590",
    "U463",
  ],
  "src/toasts/p3557c_capture.test.ts": ["P3557c", "U411"],
  "src/todos/u5119_browser.test.ts": ["U5119"],
  "src/todos/u4698e_browser.test.ts": ["U4698e"],
  "src/todos/u7312c_browser.test.ts": ["U7312c"],
  "src/todos/u4698d_browser.test.ts": ["U4698d"],
  "src/todos/u4698d_body_browser.test.ts": ["U4698d"],
  "src/todos/u4698d_refusal_browser.test.ts": ["U4698d"],
  "src/todos/u5127_browser.test.ts": ["U5127a", "U5127b"],
  "src/todos/u4710_rendered.test.ts": ["U4710a", "U4710b", "U4710c"],
  "src/todos/u3010c_rendered.test.ts": ["U3010c"],
  "src/todos/u3720_real_daemon_owner.test.tsx": [
    "U3308",
    "U3311",
    "T4902",
    "U4698e",
  ],
  "src/todos/u3741_rendered.test.ts": ["U3741"],
  "src/todos/u3760_rendered.test.ts": ["P3557c", "U3760"],
  "src/todos/u3774_rendered.test.ts": ["U3774"],
  "src/todos/u3776_rendered.test.ts": ["U3776"],
  "src/todos/u461_rendered.test.ts": [
    "U3728",
    "U461",
    "U461a",
    "U461b",
    "U462",
  ],
  "src/todos/u490a_browser.test.ts": ["U3010c", "U490a"],
  "src/header/u6993_name_gap.test.ts": ["U6993"],
  "src/ui/u3010c_copy_rendered.test.ts": ["U3010c"],
  "src/ui/u3295_capture.test.ts": ["U3295a", "U3295b"],
  "src/ui/u3310_browser.test.ts": ["U3310"],
  "src/ui/u3512_rendered.test.ts": ["U3512d"],
  "src/ui/u474_browser.test.ts": ["U477"],
  "src/ui/u5247_browser.test.ts": ["U5247b"],
  "src/ui/u484_browser.test.ts": ["U3800a", "U3800b", "U3800c"],
} satisfies Record<
  string,
  | readonly string[]
  | { ids: readonly string[]; aliases: Readonly<Record<string, string>> }
>;

export const observers = Object.fromEntries(
  Object.entries(observerTable).map(([file, observer]) => [
    file,
    "ids" in observer ? observer.ids : observer,
  ]),
);

/** U4590: fail closed before App setup when any requested capture has no observer. */
export function captureTests(selection: string | undefined) {
  if (selection === undefined) return undefined;

  const files = new Set<string>();

  const ids = selection.split(",").map((part) => part.trim());

  // Shared observers gate on a lead id or write each member's directory. Activate
  // the complete group so an individually requested member cannot silently skip.
  const groups = [
    ["U365", "U505"],
    ["U4708", "U4908"],
    ["U3295a", "U3295b"],
    ["U3299a", "U3299c", "U3299d", "U5558a", "U5558c", "U5558d", "U5558e"],
    ["U4277a", "U4277b", "U4277c"],
    ["U3813", "U3814", "U3815"],
    ["U4453a", "U4453b"],
    ["U3529", "U3529a", "U3529b", "U3529c", "U3529d"],
    ["U5515a", "U5515b", "U5515c", "U5515d", "U5515e"],
    ["U5549a", "U5549b", "U5549c", "U5549d"],
    ["U3049a", "U3049b"],
  ];

  for (const group of groups) {
    if (group.some((id) => ids.includes(id)))
      ids.push(...group.filter((id) => !ids.includes(id)));
  }

  for (const id of ids) {
    const found = Object.entries(observers).filter(([, ids]) =>
      ids.includes(id),
    );

    if (found.length === 0)
      throw new Error(`Unsupported capture id: ${id || "(empty)"}`);

    for (const [file] of found) files.add(file);
  }

  return { ids: [...new Set(ids)], files: [...files] };
}
