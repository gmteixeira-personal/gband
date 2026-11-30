## Context

`gband.spawn` lives in `crates/lua/src/api.rs:235`. It is listed in `CLIENT_ONLY` in `crates/lua/src/sides.rs:15`, so the server's side guard refuses it. It queues `Dispatch::Spawn` or `Dispatch::Session(OpenWindow)`, and the client sends the action after the callback returns. It returns nothing, because the server allocates window ids.

`gband eval --on-server` reaches `server_part` in `crates/server/src/connection.rs:239`. It sends `Input::Eval` to the `gband-lua` thread (`crates/server/src/scripting.rs:500`), which runs `Runtime::eval` and then `apply`s the outcome. `apply` sends each `Dispatch::Targeted` to its session as `Command::Action` with `reply: None`. The server's `gband.action.open_window` already opens program windows this way, deferred and without a result.

`control` in `connection.rs:206` answers `NoSuchSession` before it looks at the target. The eval chunk never learns the request's session.

Window ids come from `Layout::allocate_window` inside the session task's `place` (`crates/server/src/session.rs:550`). `Session::open` already returns `Result<Option<WindowId>>`: `Err` when the PTY spawn fails, `None` for a stale target. Sessions are created only by the registry task (`crates/server/src/registry.rs:110`), from `Request::Attach` or at server start, and always run `self.program`, the user's shell, as the first window.

`window::spawn` (`crates/server/src/window.rs:400`) builds the PTY command with the session's cwd and sets `TERM`, `COLORTERM`, `GBAND`, `GBAND_SESSION`, `GBAND_WINDOW` over the server's environment.

## Goals / Non-Goals

**Goals:**
- `gband eval --on-server -s <s> 'return gband.spawn{...}'` opens a window and prints its number, with or without attached clients, creating `<s>` when absent.
- `cwd` and `env` on `gband.spawn` in both sides.

**Non-Goals:**
- No window number from the client's `gband.spawn`. The client queues the action, and the server answers no window id for a program window.
- No `gband spawn` subcommand. `gband eval` already carries arguments, JSON output and `-r`.
- No server start from `gband eval`. A missing server still exits with status 1.
- No `floating` or `width` field on `gband.spawn`. The server's `gband.action.open_window` keeps covering floating.
- No change to `gband cmd` or to client-side eval for an absent session.

## Decisions

### Server `gband.spawn` opens synchronously through the host

`gband_lua::server::Host` gains `fn spawn(&self, request: SpawnRequest) -> Result<WindowId, String>`. The server's `gband.spawn` validates the table, then calls the host from inside the callback. `HubHost` sends the registry a new `Request::Spawn { name, launch, band, after, reply }` and waits with `oneshot::Receiver::blocking_recv`. The Lua thread is a plain `std::thread`, so a blocking wait there is legal and stalls no tokio worker.

The registry handles `Request::Spawn` in one place:
- Session absent: refuse `band` or `after`, then `create` with the launch as the first window's program, `cwd` as the session's working directory, and `INITIAL_AREA`. Reply with the first window's id.
- Session present: send the session `Command::Spawn { band, after, launch, reply }`. The session task resolves defaults (first band, after the last column's top window), calls `open`, and replies with `Ok(id)`, `Err(reason)` for a failed start or a missing directory, or an error naming `band` or `after` for a stale target.

No session or registry task ever waits on the Lua thread, so the blocking wait cannot deadlock. Events the open publishes reach the Lua thread later through the bus, as they do now.

Alternative: return a promise or a placeholder id and fill it after the callback. Rejected because the chunk's return value is fixed when it returns, so `gband eval` could not print the number.

Alternative: reserve ids in the hub before the session allocates them. Rejected because `Layout::allocate_window` owns the counter per session, and two allocators would collide.

### Spawn runs ahead of queued actions

A spawn opens its window when called. Actions queued earlier in the same callback still run after it returns. The server-runtime delta states this order. Flushing the queue before each spawn would need the host to apply a partial outcome mid-callback, and the queued actions' errors would then surface at the spawn's line.

### The eval's session reaches the chunk through the runtime

`Input::Eval` gains `session: Option<SessionName>`. `server_part` passes the request's session. `Runtime::eval` gets an optional default session and stores it in the Lua registry for the duration of the chunk. The server's `gband.spawn` reads it when the table holds no `session`. Handlers, commands and the test channel's chunks get no default, so `session` is required there. A server command could default to `ctx.session`, but its caller already has `ctx.session` to pass explicitly.

`control` skips the `NoSuchSession` answer when the target is `Target::Server` and the operation is `Operation::Eval`. The client side in `src/main.rs` already treats the answer generically.

### `cwd` and `env` travel inside the program content

`WindowContent::Program(Option<Program>)` becomes `WindowContent::Program(Launch)`, with `Launch { program: Option<Program>, cwd: Option<PathBuf>, env: Vec<(String, String)> }`. The client's `Dispatch::Spawn` carries a `Launch` too. `Session::open` takes `&Launch`, checks `cwd.is_dir()` before placing the window, and `SpawnRequest` gains `env`. `window::spawn` sets the `env` entries first, then gband's five variables, so gband's own values win.

`env` is a `Vec` in the table's sorted key order, so equal tables encode equally and round-trip tests are stable.

`cwd` must be absolute. A relative path would resolve against the server's or the session's directory, which the caller cannot see from another machine with `-r`.

### Protocol version 19

The open window action's encoding changes, so `PROTOCOL_VERSION` rises to 19. The `ControlRequest`, `Operation` and answer encodings do not change: the eval's session already travels in the control request.

## Risks / Trade-offs

- [Another change in flight also raises the protocol version] → Whichever integrates second takes the next number. Task 1.1 reconciles the version in the wire-protocol delta and `crates/protocol/src/message.rs`.
- [A slow PTY spawn blocks the server's Lua thread for that long] → Handlers queue behind it as they do behind any slow handler. "Handlers never slow a session" still holds: no session waits on Lua.
- [Spawning from a `SessionCreated` or `WindowOpened` handler loops] → The existing event depth limit does not cover it, because the events arrive later through the bus. The plugin author owns that loop, as with `gband.action.open_window` today.
- [`env` lets a caller set `PATH` or `LD_PRELOAD` in the window] → The caller already runs as the same user and can run any program, so no new privilege exists.
- [A created session's 80 by 24 area wraps the program's first output] → The area follows the first client that attaches, as for any session.

## Migration Plan

Clients and servers of 0.8.x refuse a build with this change, as every protocol bump does. `gband kill-server` and a restart are needed, as the client's "Server from a different build" message already says.
