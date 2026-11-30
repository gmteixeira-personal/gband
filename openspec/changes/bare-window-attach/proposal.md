## Why

An external web board shows one card per Claude Code window, and a browser terminal on a card should show that one window's screen and nothing else. `gband attach` draws the whole session: the sidebar, the ribbon, borders, other columns, and it keeps keys such as Ctrl+Space for its own bindings. The board needs a client that draws one window over the whole terminal and passes it every key.

## What Changes

- `gband attach --bare` starts a bare client. It draws one window over the whole terminal, with no bar, ribbon, border, title or banner, and loads no Lua configuration.
- `gband attach --bare --window <n>` shows window `n`. Without `--window`, the server picks the window the session's chosen client focuses, as remote-control's "Chosen client" defines, or the top window of the first band's first column when no client is attached. `--window` without `--bare` is a usage error.
- Every key, paste and mouse event the terminal sends goes to that window. The prefix key and every bound key go to the window too.
- The window's PTY takes the bare client's terminal size while the bare client shows it. The latest bare client to attach or resize sets that size. Other clients keep drawing the window in its tile, clipped or padded. When the last bare client of a window leaves, the window returns to its tile size at the next settle.
- A bare client never changes the session's screen area.
- The bare client prints `[exited]` and exits with status 0 when its window closes or the session ends.
- A bare client starts no server and creates no session. A missing server, session or window, and a window that runs no program, each give one line on standard error and exit status 1 before the terminal changes.
- `-r` works with `--bare`. The SSH transport runs `gband relay --no-start`, so the remote relay starts no server for a bare client.
- "Refuse to nest" applies to a bare client only when it would show the window it runs in.
- A bare client is not an attached client for list-sessions counts, the chosen client, control targets, session events or Lua events. It counts as focusing its window for agent-state's "Done until seen".
- Wire protocol 19 adds a bare attach request and two server messages, bare and no such window. **BREAKING**: a version 18 client and a version 19 server reject each other.

## Capabilities

### New Capabilities

- `bare-attach`: the bare client: its options, how it resolves and draws its window, where its input goes, how its terminal size reaches the window, how it ends, and how the server treats it.

### Modified Capabilities

- `client-attach`: "Start a server when none is running" exempts a bare client. "Refuse to nest" lets a bare client run inside a window of the same server unless it would show that window. "Leaving the client" adds the bare window's close.
- `session-server`: "Screen area follows the latest client" leaves the area to non-bare clients. "Window resizes" sizes a bare-shown window to its bare client's terminal and counts it as shown.
- `wire-protocol`: "Handshake" moves to version 19. "Requests" adds the bare attach request. "Server messages" adds bare and no such window, and widens no such session and exited.
- `transport`: "SSH transport" sends the whole terminal size and `--no-start` for a bare client. "Relay subcommand" accepts `--no-start`.

## Impact

- `src/main.rs`: the `--bare` and `--window` options of `attach`, and `--no-start` of the hidden `relay`, which clears the relay transport's server start.
- `src/remote.rs`: the relay command carries `--no-start` for a bare client.
- `crates/client/src/bare.rs`: new bare client loop. `crates/client/src/lib.rs` exports it.
- `crates/protocol/src/message.rs`: the request, the two messages and version 19.
- `crates/server/src/connection.rs`: the bare attach path and its filtered sync. `crates/server/src/session.rs`: bare sizes, bare focus and shown windows. `crates/server/src/registry.rs`: a session lookup that creates nothing.
- Tests in `tests/bare.rs`, `tests/remote.rs`, `crates/protocol/src/message.rs` and `crates/server/src/session.rs`.
- `README.md`: a usage entry for `--bare`.

## Coordination

### Author
- gmteixeira

### Depends On
- none

### Expected Files
- openspec/changes/bare-window-attach/
- README.md
- src/main.rs
- src/remote.rs
- crates/client/src/bare.rs
- crates/client/src/lib.rs
- crates/protocol/src/message.rs
- crates/protocol/tests/messages.rs
- crates/server/src/registry.rs
- crates/server/src/session.rs
- crates/server/src/connection.rs
- crates/server/tests/sessions.rs
- crates/server/tests/resize.rs
- crates/server/tests/sync.rs
- crates/server/tests/control.rs
- crates/server/tests/agent.rs
- crates/test-support/src/lib.rs
- tests/bare.rs
- tests/remote.rs
- tests/subcommands.rs
