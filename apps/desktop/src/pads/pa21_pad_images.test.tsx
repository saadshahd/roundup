import { cleanup, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { USER } from "../testing/nodes";
import { openPad, openShelf, openWalk, padOf } from "./padsFixture";

Object.assign(window, {
  __TAURI_INTERNALS__: {
    convertFileSrc: (path: string) => `asset://localhost${path}`,
  },
});

afterEach(cleanup);

const text = [
  "![absolute](/tmp/nq/before.png)",
  "![file](file:///Users/me/shot%20one.png)",
  "![web](https://example.com/a.png)",
  "![data](data:image/png;base64,AAAA)",
].join(" ");

const loaded = (root: ParentNode) =>
  waitFor(() => {
    const images = [
      ...root.querySelectorAll<HTMLImageElement>("img[data-pad-src]"),
    ];

    expect(images).toHaveLength(4);

    return images.map((image) => image.getAttribute("src"));
  });

const expected = [
  "asset://localhost/tmp/nq/before.png",
  "asset://localhost/Users/me/shot one.png",
  "https://example.com/a.png",
  "data:image/png;base64,AAAA",
];

it("pa21_a_pads_local_images_load_through_the_asset_protocol_in_its_walk", async () => {
  await openShelf([padOf("shots", USER, text)]);
  const walk = await openWalk("shots");

  expect(await loaded(walk)).toEqual(expected);
});

it("pa21_the_pad_keeps_each_image_address_as_written", async () => {
  const { app } = await openShelf([padOf("shots", USER, text)]);
  const field = await openPad("shots");

  expect(await loaded(field)).toEqual(expected);
  expect(field.value).toBe(text);
  expect(app.calls.filter((call) => call.method === "pad.write")).toHaveLength(
    0,
  );
});
