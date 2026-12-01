## Why

yCRM's web board hosts each change's Claude Code session in a gband window and must type `/ready` followed by Enter into it with no client attached. `gband.window.send_text` and `gband.window.send_keys` exist only in the client, so `gband eval --on-server -s <session> 'return gband.window.send_text(1, "hello\n")'` fails with "`gband.window` is a client API; this is the server".

## What Changes

- The server's `gband` table gains `gband.window`, holding `send_text` and `send_keys` only. Each takes the same arguments as its client form: a window number, then text or a key name or a list of key names.
- Both work only in a chunk that `gband eval --on-server` runs. The window number names a window of the session the command line resolves. Elsewhere in the server, each call raises an error.
- Each call types into the window when it is called, before it returns. Session actions the same chunk dispatched earlier still apply after the chunk returns.
- A window number the session does not hold, or a session the server does not host, raises an error naming the window or the session.
- Input the server types emits no `WindowInput` event and leaves the window's seen state unchanged, because no client typed it.
- Every other field of `gband.window` in the server still raises an error naming the field and the client. The side guard lists `window` as a field both sides provide.
- The wire protocol is unchanged: the eval control request already carries the chunk and the session.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `server-runtime`: new requirement "Server input to a window" for `gband.window.send_text` and `gband.window.send_keys` in the server, their session, their timing and their errors.
- `plugins`: "Side guard" moves `window` from the client-only fields to the fields both sides provide, with only `send_keys` and `send_text` in the server.

## Impact

- `crates/lua/src/control.rs`, `crates/lua/src/keys.rs`: the key name and text parsing moves from the client module to `keys.rs`, which both sides use.
- `crates/lua/src/server.rs`: the server `gband.window` table and a host method that types keys into a window.
- `crates/lua/src/sides.rs`: `window` leaves the client-only list, and the server's `gband.window` raises the side error for the client's other fields.
- `crates/lua/src/runtime/meta/gband.lua`: `send_keys` and `send_text` are marked for both sides.
- `crates/server/src/hub.rs`: the host method sends keys to the window's PTY writer.
- `docs/plugins.md`: the server API section describes the two functions.
- Tests in `crates/lua/tests/server.rs`, `crates/lua/tests/control.rs`, `crates/lua/tests/plugins.rs`, `crates/lua/tests/type_definitions.rs`, `crates/server/tests/scripting.rs` and `tests/control.rs`.

## Coordination

### Author
- gmteixeira

### Depends On
- none

### Expected Files
- openspec/changes/server-window-input/
- docs/plugins.md
- crates/lua/src/control.rs
- crates/lua/src/keys.rs
- crates/lua/src/server.rs
- crates/lua/src/sides.rs
- crates/lua/src/runtime/meta/gband.lua
- crates/lua/tests/control.rs
- crates/lua/tests/plugins.rs
- crates/lua/tests/server.rs
- crates/lua/tests/type_definitions.rs
- crates/server/src/hub.rs
- crates/server/tests/scripting.rs
- tests/control.rs
