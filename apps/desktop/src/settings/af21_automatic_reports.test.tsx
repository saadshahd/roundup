import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { AppSettings } from "./AppSettings";
import { createFakeApp } from "../testing/fakeApp";
import { ToastHost } from "../testing/toastHost";

afterEach(() => { cleanup(); localStorage.clear(); });

const mount = async (saved: { automaticReports: boolean }) => {
  const app = createFakeApp();
  app.handlers["daemon.getNaming"] = () => ({ automaticRenaming: true, namingGuide: "guide" });
  app.handlers["daemon.getReporting"] = () => ({ ...saved });
  app.handlers["daemon.setReporting"] = params => { Object.assign(saved, params);

 return null; };

  render(() => <ToastHost><AppSettings app={app} project={() => null} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));

  return app;
};

it("af21_the_reports_switch_shows_the_daemons_off_default_and_saves_a_turn_on", async () => {
  const saved = { automaticReports: false };
  const app = await mount(saved);
  const toggle = await screen.findByRole("switch", { name: "Automatic reports", description: /.+/ });
  expect(toggle.getAttribute("aria-checked")).toBe("false");
  fireEvent.click(toggle);
  await waitFor(() => expect(saved.automaticReports).toBe(true));
  await waitFor(() => expect(toggle.getAttribute("aria-checked")).toBe("true"));
  expect(app.calls.filter(call => call.method === "daemon.setReporting").map(call => call.params)).toEqual([{ automaticReports: true }]);
});
