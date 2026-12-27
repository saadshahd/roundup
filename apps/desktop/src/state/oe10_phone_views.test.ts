import { afterEach, expect, it } from "vitest";
import { createFakeApp } from "../testing/fakeApp";
import { syncPhoneViews } from "./phoneViews";

afterEach(() => {
  localStorage.clear();
  delete window.__ROUNDUP_ONE_ENGINE__;
});

it("oe10_the_phone_hears_of_one_engine_only_once_it_was_on", async () => {
  const app = createFakeApp();
  const told = () => app.calls.filter(({ method }) => method === "phone.setViews").map(({ params }) => params);

  await syncPhoneViews(app);
  expect(told()).toEqual([]);

  window.__ROUNDUP_ONE_ENGINE__ = true;
  app.handlers["phone.setViews"] = () => null;
  await syncPhoneViews(app);
  expect(told()).toEqual([{ on: true }]);

  window.__ROUNDUP_ONE_ENGINE__ = false;
  app.handlers["phone.setViews"] = () => { throw new Error("the Daemon is away"); };

  await syncPhoneViews(app);
  app.handlers["phone.setViews"] = () => null;
  await syncPhoneViews(app);
  await syncPhoneViews(app);
  expect(told()).toEqual([{ on: true }, { on: false }, { on: false }]);
});
