## Why

An external program, such as a web board of Claude Code cards, needs to open a gband window running `claude --session-id <uuid>` in a chosen git worktree, and learn that window's number. Today `gband.spawn` exists only in the client, so `gband eval --on-server` cannot open a program window, and `gband eval` without `--on-server` needs an attached client. A window always starts in its session's working directory with the server's environment, and a control request for an absent session fails with no such session.

## What Changes

- The server's `gband` table gains `gband.spawn`. It takes `session`, `cmd`, `band`, `after`, `cwd` and `env`. It opens the window before it returns and returns the new window's number, so `gband eval --on-server 'return gband.spawn{...}'` prints it.
- Server `gband.spawn` creates the session when the server hosts none of that name. The spawned program is the new session's first window, and `cwd` is the new session's working directory.
- In a chunk that `gband eval --on-server` runs, `session` defaults to the session the command line resolves. Elsewhere in the server, `session` is required.
- Without `band`, server `gband.spawn` opens in the session's first band. Without `after`, the new column becomes the band's last column. It tells no client to focus.
- `gband eval --on-server` runs its chunk when the server hosts no session of the resolved name, where it now fails with status 1. `gband eval` without `--on-server`, and `gband cmd`, keep that failure.
- Client and server `gband.spawn` take `cwd`, an absolute directory path, and `env`, a table of variable names to string values. The window's program starts in `cwd`, with `env` added over the server's environment. gband's own variables (`TERM`, `COLORTERM`, `GBAND`, `GBAND_SESSION`, `GBAND_WINDOW`) still win.
- The open window action on the wire carries the working directory and the environment. **BREAKING**: the protocol version rises from 20 to 21, so a client and a server of different builds refuse each other, as every earlier bump did.
- `spawn` leaves the side guard's list of client-only fields.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `configuration`: "Spawn a program" adds `cwd` and `env` to client `gband.spawn`.
- `server-runtime`: new requirement "Server spawn" for `gband.spawn` in the server, its return value, its defaults and the session it creates.
- `session-server`: "Window program" starts a window in the working directory and with the environment its open window action names, and lets a spawned session's first window run the spawned program.
- `remote-control`: "Control subcommands" and "Eval subcommand" let `gband eval --on-server` run for an absent session, and name the session a chunk's `gband.spawn` defaults to.
- `wire-protocol`: "Handshake" raises the version to 21. "Client messages" adds the working directory and environment to open window. "Requests" answers an eval control request whose target is the server for an absent session, and carries the session to the chunk.
- `plugins`: "Side guard" removes `spawn` from the client-only fields.

## Impact

- `crates/core/src/layout.rs`: the program content of `WindowContent` gains a working directory and environment entries.
- `crates/protocol/src/message.rs`: `PROTOCOL_VERSION` 21.
- `crates/lua/src/api.rs`, `crates/lua/src/server.rs`, `crates/lua/src/sides.rs`, `crates/lua/src/runtime.rs`: the `cwd` and `env` fields, the server `gband.spawn`, the side lists, and the eval's default session.
- `crates/lua/src/runtime/meta/gband.lua`: the `gband.spawn` type for both sides.
- `crates/server/src/scripting.rs`, `crates/server/src/hub.rs`, `crates/server/src/registry.rs`, `crates/server/src/session.rs`, `crates/server/src/window.rs`, `crates/server/src/connection.rs`, `crates/server/src/lib.rs`: the synchronous open, the session creation, the working directory and environment of the PTY, and the absent-session eval.
- `README.md`, `docs/plugins.md`.
- `crates/lua/src/actions.rs`, `crates/lua/src/control.rs`, `crates/client/src/lib.rs`: the new program content of open window.
- Tests in `crates/lua/tests/config.rs`, `crates/lua/tests/server.rs`, `crates/lua/tests/plugins.rs`, `crates/client/tests/actions.rs`, `crates/server/tests/scripting.rs`, `crates/server/tests/programs.rs`, `crates/server/tests/control.rs`, `crates/protocol/tests/messages.rs` and `tests/control.rs`.
- Other changes that raise the protocol version must take the next free number when they integrate.

## Coordination

### Author
- gmteixeira

### Depends On
- none

### Expected Files
- openspec/changes/spawn-from-eval/
- README.md
- docs/plugins.md
- crates/core/src/layout.rs
- crates/protocol/src/message.rs
- crates/protocol/tests/messages.rs
- crates/lua/src/api.rs
- crates/lua/src/actions.rs
- crates/lua/src/control.rs
- crates/lua/src/server.rs
- crates/lua/src/sides.rs
- crates/lua/src/runtime.rs
- crates/lua/src/runtime/meta/gband.lua
- crates/lua/tests/config.rs
- crates/lua/tests/control.rs
- crates/lua/tests/events.rs
- crates/lua/tests/plugin_windows.rs
- crates/lua/tests/server.rs
- crates/lua/tests/settings.rs
- crates/lua/tests/plugins.rs
- crates/client/src/lib.rs
- crates/client/tests/actions.rs
- crates/server/src/channel.rs
- crates/server/src/connection.rs
- crates/server/src/hub.rs
- crates/server/src/lib.rs
- crates/server/src/registry.rs
- crates/server/src/scripting.rs
- crates/server/src/session.rs
- crates/server/src/window.rs
- crates/server/tests/control.rs
- crates/server/tests/programs.rs
- crates/server/tests/scripting.rs
- crates/server/tests/sync.rs
- crates/server/tests/windows.rs
- tests/control.rs
