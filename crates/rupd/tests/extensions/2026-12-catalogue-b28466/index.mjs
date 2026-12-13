const panel = (echoed) => ({
  root: "page",
  elements: {
    page: { kind: "stack", children: ["wait"] },
    wait: {
      kind: "wait-row",
      icon: "git-pull-request",
      title: "Review #12",
      selected: true,
      children: ["head", "track", "fact", "value", "choice", "error", "bar", "fold"],
    },
    head: { kind: "decision-head", question: "Approve this change?", reason: "The owner reviews it." },
    track: { kind: "step-track", steps: ["Build", "Review", "Merge"], at: 1, passed: [0], label: "Step 2 of 3" },
    fact: { kind: "fact-row", icon: "list-checks", label: "Pressed", glyph: "pass", value: echoed, mono: true },
    value: { kind: "value-chip", text: "2h 10m", tone: "amber" },
    choice: { kind: "choice-row", title: "Which parser", pick: "the new one", beat: "the old one" },
    error: { kind: "error-excerpt", first: "boom", hidden: 1, full: "boom\nat a" },
    bar: { kind: "action-bar", default: "go", children: ["go", "retry"] },
    go: { kind: "button", label: "Approve", icon: "circle-check", action: { name: "catalogue.go", args: { pr: 12 } } },
    retry: { kind: "button", label: "Retry", icon: "rotate-ccw", action: { name: "catalogue.retry", args: {} } },
    fold: { kind: "history-fold", summary: "7 runs", outcomes: ["pass", "fail"], recent: ["run 7"], earlier: 6 },
  },
});

export function register(on) {
  const show = (echoed) => on.show(panel(echoed)).catch(() => {});

  on("click", async (_$, click) => {
    await show(`${click.action} ${JSON.stringify(click.args)}`);
  });
  show("nothing");
}
