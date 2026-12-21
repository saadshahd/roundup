# UI: Project settings (U3764–U3766; the center view retired by U7887d)

Acceptance for #3280, from the user's request: "we need to have project settings view that users could open from the overview". Module: `apps/desktop/src/` (`rail/`, a shared settings shell). Ids: U3764–U3766. U3813 (`ui-project-menu.md`, #3511) moves the entry point to the native Project menu; its implementing PR changes the App seam. No new Daemon method, nothing under `packages/contracts/`, no new Token. Shares the center-only sizing rule of #3278 (U3761).

**U3764 retired.** The shared shell it named is App Settings' shell, which covers the whole window (U11217a; Owner (2026-12-20, #11217): "I also think settings should open full screen covering all not just the center".) The center view and its `Project Settings…` entry are gone; the Project page of Settings holds the groups (U7887a, `scenarios/ui-project-settings-page.md`).

**U3765 retired.** Owner (2026-12-20), "i think we should remove run at most": the Workstreams group, its cap field and `No limit` are gone, and U3745's tests with them.

**U3766 retired.** A page of Settings returns as U3800 holds.
