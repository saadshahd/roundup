import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { AppSettings } from "./AppSettings";
import { createFakeApp } from "../testing/fakeApp";
import { ToastHost } from "../testing/toastHost";

afterEach(cleanup);

it("sh12_the_relay_field_saves_the_typed_url", async () => {
  const app = createFakeApp();
  const saved: unknown[] = [];

  app.handlers["share.relay"] = () => ({ relay: "" });
  app.handlers["share.setRelay"] = params => {
    saved.push(params);

    return null;
  };

  render(() => <ToastHost><AppSettings app={app} project={() => "/p"} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  fireEvent.click(await screen.findByRole("tab", { name: "Sharing" }));

  const field = await screen.findByRole("textbox", { name: "Relay URL" });

  fireEvent.input(field, { target: { value: "https://relay.test" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(saved).toEqual([{ relay: "https://relay.test" }]));
});

it("u11215g_the_relay_placeholder_is_the_example_url", async () => {
  const app = createFakeApp();

  app.handlers["share.relay"] = () => ({ relay: "" });
  render(() => <ToastHost><AppSettings app={app} project={() => "/p"} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  fireEvent.click(await screen.findByRole("tab", { name: "Sharing" }));

  expect((await screen.findByRole<HTMLInputElement>("textbox", { name: "Relay URL" })).placeholder).toBe("https://relay.example.com");
});
