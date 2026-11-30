## Why

An external web board shows one card per Claude Code window and must update a card when that window's agent state changes. Today a program outside gband can only poll: `gband eval` reads the state once per call, and the session event bus has no subscriber outside the server. A stream of session events, one JSON line each, lets the board react within the second the agent-state capability already guarantees, with no polling.

## What Changes

- New subcommand `gband events`. It takes `-S`, `-p`, `-s` and `-r` as `gband cmd` does, needs no terminal and starts no server. Without `-s`, run in a gband window, it follows that window's session through `GBAND_SESSION`, as `cmd` does.
- It prints one JSON object per line to standard output and flushes each line. The first line is a `Snapshot` naming every window of the session, its band and its window state. Each later line is one session event, in the order the session applied it, until the server closes the connection.
- The streamed events are the eleven layout events of the session-events capability plus column tabs changed, `WindowExited`, `ClientAttached`, `ClientDetached`, `WindowStateChanged` and `SessionEnded`. A stream that falls behind gets one `EventsMissed` line with the count, as the bus requirement already promises a lagging subscriber.
- `WindowStateChanged` carries `window`, `key`, `value` and `previous`, as the Lua event of that name does. Every `agent_state` change therefore reaches the stream.
- The server publishes every window state change on the session event bus, in the order the hub applied it. Today state changes go to attached clients only.
- New wire request `events` naming a session. The server answers no such session, or a snapshot followed by one message per event, and closes the connection after the session ends. **BREAKING** for mixed versions: the protocol version rises from 19 to 20, so an older client and a newer server reject each other at the handshake.
- `gband events` exits with status 0 when the server closes the stream or standard output closes, and with status 1 when no server listens or the session does not exist.
- The help, the usage `gband -h` prints, and the completion scripts list `events`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `session-events`: "Session event bus" adds window state changes, with their previous value, to the events the server publishes.
- `remote-control`: a new requirement "Events subcommand" defines `gband events`, its JSON lines, its snapshot, its exit status and its behaviour on lag.
- `wire-protocol`: "Handshake" raises the version to 20. "Requests" adds the events request and its answer. A new requirement "Event stream messages" defines the snapshot and event messages.
- `command-line`: "Subcommands run the session", "Help and version", "Server selection", "Session option" and "Remote host option" list `events` with the subcommands that address a server and a session and follow the window's session.
- `shell-completions`: "Print a completion script" offers twelve subcommands, `events` included.
- `logging`: "Log to a file per role" and "Events name their server" list `events` with the subcommands that log to the `client` file series and carry their socket path.

## Impact

- `crates/protocol/src/message.rs`: the `Events` request, the `Watching` snapshot and `Streamed` event messages, `PROTOCOL_VERSION` 20.
- `crates/server/src/event.rs`, `hub.rs`, `session.rs`, `connection.rs`, `scripting.rs`: state changes on the bus, a consistent subscribe-and-snapshot step, the stream loop.
- `crates/client/src/requests.rs`: an `events` function that yields messages until the connection closes.
- `src/main.rs`, `src/control.rs`: the subcommand and its JSON line writer.
- Tests in `tests/events.rs`, `tests/remote.rs`, `tests/subcommands.rs`, `tests/completions.rs` and `crates/server/tests/events.rs`.
- `README.md`: the Usage list and "Control from a shell or an agent".
- No new dependency. `serde_json` is already a workspace dependency.

## Coordination

### Author
- gmteixeira

### Depends On
- none

### Expected Files
- openspec/changes/session-events-stream/
- README.md
- crates/protocol/src/message.rs
- crates/protocol/src/lib.rs
- crates/protocol/tests/messages.rs
- crates/server/src/event.rs
- crates/server/src/hub.rs
- crates/server/src/session.rs
- crates/server/src/connection.rs
- crates/server/src/scripting.rs
- crates/server/src/registry.rs
- crates/server/tests/events.rs
- crates/server/tests/sync.rs
- crates/client/src/requests.rs
- crates/client/src/lib.rs
- crates/test-support/src/lib.rs
- src/control.rs
- src/main.rs
- tests/events.rs
- tests/subcommands.rs
- tests/control.rs
- tests/remote.rs
- tests/completions.rs
