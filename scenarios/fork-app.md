# A Fork's name and colour in the App

Module: `apps/desktop/src-tauri` (`fork_app.rs`, `menu_bar.rs`, `window.rs`, `apps/desktop/src-tauri/icons/`). Terms: Fork, App, Daemon, Project (`GLOSSARY.md`). Principles served: P5 (`PRINCIPLES.md`). Work order: [#5980](https://github.com/saadshahd/roundup/issues/5980). Needs `scenarios/data-fork.md` (FK5977d, `fork.json`, `ForkColour`). Tests render files and images in a temporary folder; no Dock, menu bar, display, `claude` or network. Adds no RPC and no public type. Ids: FA5980a, FA5980c, FA5980d.

## Checks on main

1. `scenarios/data-fork.md`, FK5977d: `<path>/fork.json` holds `name` and `colour`, one of the eight `ForkColour` words.
2. `apps/desktop/src-tauri/icons/artwork.png`: the live Dock icon, 1024 px, plate `#e8572a` (S12, `scenarios/app.md`).
3. `docs/design-system.md`, "Fork colour accents": the Hue column of each `ForkColour`.
4. `apps/desktop/src-tauri/src/menu_bar.rs`: the live menu-bar mark, a template image (U5502).
5. `apps/desktop/src-tauri/src/window.rs`, `set_window_title`: the one window-title writer.

**FA5980a the icon recolours only the plate.** Given `artwork.png` and a `ForkColour`, when the Fork icon is rendered, then every pixel of the plate (the pixels within a fixed tolerance of `#e8572a`, the shading of its edge included) takes a tone of the Fork colour's hue, within 6° of the Hue column of `docs/design-system.md`, with the saturation and lightness of the plate's own tone; every other pixel (the hand, cuff, outline, scars and transparent corners) is byte-equal to `artwork.png`, so the hand stays a cutout over the plate. The output is 1024 px square, and `orange` renders the plate within a visible-colour tolerance of the source. Tests (`fa5980a_`): for each of the eight colours, the plate's mean hue, the count of changed pixels outside the plate mask (zero) and the alpha channel (equal); 

**FA5980c a Fork App shows its colour in the Dock and ⌘-Tab.** Given the Dev or a Source App, when it starts, then it sets `NSApplication`'s icon (`setApplicationIconImage`) to the FA5980a image for its Channel's colour (AI7152a); the native call is the sole FFI owner's (`crates/native`) and receives only that image. Stable sets no icon and keeps the live one. Tests (`fa5980c_`): the image is 1024 px and encodes as PNG; the native call is proven on the Mac (policy observer below).

**FA5980d the menu bar mark and window title.** Given a Fork App, then its menu-bar icon is the live mark drawn in the Fork colour's Token (the light `--accent` of `docs/design-system.md`) and is not a template image, so it keeps its colour in light and dark menu bars; the state dot, rows and commands are U5502's and U5959's, unchanged. Its window title is `roundup — <Fork name>` (an em dash, one space either side), set at start and again after `set_window_title` is called, which never drops the suffix. Given the live App, the mark stays the monochrome template image and the title stays `roundup`. Tests (`fa5980d_`): the mark builder returns a template image for the live folder and a non-template image whose opaque pixels carry the Fork colour for each Fork colour; the title function for a Fork name of 1 and 40 characters, an emoji name and the live folder.

Policy: the Mac observation is the user's, in light and dark: Dev shows the tinted plate with the hand cut out in the Dock and ⌘-Tab, a coloured menu-bar mark and its Fork's name in its title, beside Stable with its plain icon and monochrome mark. Chromium cannot show these, so no test claims them. No webview path changes, so no capture is required.

Policy, Reuse (rule 9): candidates for the image work are `icns` and `image` on crates.io and the macOS `sips`; for the native icon, `objc2-app-kit` already installed in `crates/native`. The implementation PR carries the `Reuse:` section with release evidence.
