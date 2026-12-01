## Context

See proposal.md for why. The client's `gband.window.send_keys` and `send_text` live in `crates/lua/src/control.rs`. They parse key names and text into `Key` values, then queue `Dispatch::Input` entries that the client sends as key messages after the callback returns. The server's `gband` table, built in `crates/lua/src/server.rs`, reaches sessions through the `Host` trait, which `HubHost` in `crates/server/src/hub.rs` implements. Server `gband.spawn` already runs synchronously through it and reads the eval's session from the `EvalSession` app data. The server writes a client's key to a window by sending `Input::Key` to the window's PTY writer, found in the session state's `windows` map (`forward` in `crates/server/src/connection.rs`). `sides.rs` lists `window` as client-only, so the side guard raises for the whole table in the server.

## Goals / Non-Goals

**Goals:**
- `send_keys` and `send_text` in a server eval chunk, typing into a window of the eval's session with no client attached.

**Non-Goals:**
- `gband.window.paste` and the other client `gband.window` functions in the server. `gband paste-image` (change `paste-image-command`) covers yCRM's paste need.
- Server input from server commands and handlers. Those have no session of their own, and yCRM calls the functions only through `gband eval --on-server`.
- A wire protocol change. The eval control request already carries the chunk and the session.

## Decisions

### Shared parsing in `keys.rs`

`key_names` and `text_keys` move from `control.rs` to `keys.rs`, which both sides already load. The two forms then reject the same key names and control characters with the same messages, as "Server input errors" requires.

Alternative: a second copy in `server.rs`. Rejected: the error texts would drift apart.

### Synchronous send through `Host`

`Host` gains `send_keys(&self, session: &str, window: WindowId, keys: Vec<Key>) -> Result<(), String>`. `HubHost` looks the session up, finds the window in its state's `windows`, and sends one `Input::Key` per key to the window's input sender before returning. The Lua function parses every key first, so a parse error sends nothing.

A window whose PTY writer has stopped drops the keys without an error, as the client path does.

Alternative: queue a session action applied after the chunk returns. Rejected: a chunk could not type into a window it just spawned, because server `gband.spawn` opens its window at the call.

### Eval-only gate on `EvalSession`

The functions read the session from `EvalSession`. Its absence means the call is not in an eval chunk, and the call raises an error naming the function. The same check covers load time, server commands and handlers.

Alternative: an optional third `session` argument, as server `gband.spawn` takes `session`. Rejected for now: yCRM needs only the eval, and the client signature stays the same. A later change can add it without breaking this form.

### No client bookkeeping

The host send skips `hub.typed`, `Command::Seen` and `taps.notice`. Those record a client's input, and `WindowInput` carries a client number the server has none for. So a `done` agent window stays `done`, and no `WindowInput` handler runs.

### Side guard for a partial table

`window` leaves `CLIENT_ONLY`. The server's `gband.window` gets a metatable whose `__index` raises "`gband.window.<field>` is a client API; this is the server" for each field the client's `gband.window` holds, read the way `client_core` reads the client's `gband.core`. The test side keeps naming `gband.window` as a client and server API, because `providers()` now sees `window` on both sides.

## Risks / Trade-offs

- [A board types into a window whose program is not reading input yet, right after spawn] → The PTY buffers the keys, so the program reads them when it starts. yCRM types `/ready` long after spawn.
- [Server input bypasses multi mode] → Intended. Multi mode belongs to a client, and the client form already reaches only the named window.

## Migration Plan

No migration. Old configurations keep working, because no client field changes. A server `user/server.lua` that read `gband.window` to detect the side now gets a table. No bundled plugin does that.
