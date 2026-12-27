# Fira Code 6.2

Unmodified upstream WOFF2, OFL-1.1.

- Release: https://github.com/tonsky/FiraCode/releases/tag/6.2 (2021-12-06).
- Archive: https://github.com/tonsky/FiraCode/releases/download/6.2/Fira_Code_v6.2.zip
- Licence source: https://github.com/tonsky/FiraCode/blob/6.2/LICENSE

Regular (400), light (300) and bold (700) are bundled. The Terminal weight Token selects Regular
for normal text through xterm’s public fontWeight option; Light serves a saved weight of 300. Upstream supplies no italic faces;
the browser synthesizes italic and bold italic from these same local faces.
No remote or installed font is needed for any of the four styles. The emulator
loads normal and italic at the default weight and bold, and at a saved weight before its first authoritative fit.
The native Terminal (`crates/gpu-renderer/src/font.rs`) builds the same three files into the App and draws them the same way.
The retired JetBrains Mono notice remains in the adjacent `jetbrains-mono/`.

SHA-256:

```text
a6ce59520b90e15d7062ffef214f94c8add5a4085c0bbb1683602ef227a4d1fe FiraCode-Regular.woff2
e3aa3db06cfb19dfc0b0f1f38355add3e8d1ef45d3af39ce95d9ca7d96114e6c FiraCode-Light.woff2
d778c19803c672d294663e9283c7b752cc125ab266f0ddb8e53b039da92caf67 FiraCode-Bold.woff2
1d41e10031ab125302780a05ec4c91d218e47db0c7e37cf315cce5e608cdc25c OFL.txt
```
