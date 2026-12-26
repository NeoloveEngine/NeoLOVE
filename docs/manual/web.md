<!-- page: web | WebAssembly Runtime -->
# WebAssembly Runtime

Build with `neolove build --webasm`, then serve `dist/webasm` over HTTP(S).

## Browser differences

- The game runs through Emscripten and a browser animation loop.
- `window` and `mouse` are read-only proxy tables. Public `x/y` fields remain
  cross-platform; the web proxy additionally understands window
  `width/height` and mouse delta aliases as implementation conveniences.
- HTTP uses `fetch` and browser CORS/security policy.
- `commands.run` and `runDetached` return unsupported result records.
- Native file/folder pickers return `nil`.
- The browser's virtual filesystem backs bundled resources and writes.
- Audio decoding/playback uses browser facilities and may require a user
  gesture. AAC/M4A and AIFF work when the browser can decode them.
- Server hosting/connect helpers are unavailable in this build.
- 2D fragment shaders use WebGL when available and software otherwise. WebGL uses edge multisampling for 2D shader geometry, and ordinary 2D geometry, images and text composite in draw order. Custom 3D fragment shaders require WebGL.
- Keyboard and mouse names match the Input reference.

Use relative URLs/assets and avoid assuming host filesystem paths. Files written
with `fs` last until the page is closed, unless the host page sets up persistent
storage. Use [saves](saves.md) for data that must last: it is kept in
`localStorage`.
