const panel = (count, echoed) => ({
  root: "page",
  elements: {
    page: { kind: "stack", children: ["title", "count", "echoed", "name", "again"] },
    title: { kind: "heading", text: "Echo" },
    count: { kind: "text", text: `Pressed ${count} times` },
    echoed: { kind: "text", text: echoed },
    name: { kind: "input", label: "Name", name: "name" },
    again: { kind: "button", label: "Again", action: { name: "echo.again", args: { count } } },
  },
});

export function register(on) {
  const show = (count, echoed) => on.show(panel(count, echoed)).catch(() => {});

  on("click", async (_$, click) => {
    const count = Number(click.args.count) + 1;

    await show(count, `${click.action} ${JSON.stringify(click.inputs)}`);
  });
  show(0, "Nothing pressed yet");
}
