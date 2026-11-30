## 1. Reconcile the specs

- [x] 1.1 Compare each MODIFIED requirement in this change's delta specs with the same requirement in `openspec/specs/` on `<base>`, carry over any wording another change landed since this proposal, including a protocol version already raised past 18, and verify with `openspec validate session-events-stream --strict`

## 2. Wire protocol

- [x] 2.1 Add `ClientMessage::Events`, `ServerMessage::Watching` with `WatchedWindow`, `ServerMessage::Streamed` with `StreamEvent`, and raise `PROTOCOL_VERSION` to 20 in `crates/protocol/src/message.rs`, exporting the new types from `crates/protocol/src/lib.rs`. Verify with round-trip tests in `crates/protocol/tests/messages.rs` for the events request, a `Watching` message and a `Streamed` window state change, and the version 19 rejection case where `crates/protocol/tests/messages.rs` and `crates/server/tests/sync.rs` test the earlier ones

## 3. Window state on the bus

- [x] 3.1 Add `SessionEvent::WindowState { window, key, value, previous }` and `Bus::subscribe` in `crates/server/src/event.rs`. Make `Hub::set_state` in `crates/server/src/hub.rs` skip an equal value and publish the change on the session's bus under the hub lock. Ignore the new variant in the Lua forwarder and `agent_states` in `crates/server/src/scripting.rs`
- [x] 3.2 Verify with tests in `crates/server/tests/events.rs` for "Agent state change through the bus", "State set from Lua through the bus" and "Equal value publishes nothing", and a unit test in `hub.rs` that `set_state` publishes `previous`

## 4. Snapshot and stream in the server

- [x] 4.1 Add `Hub::watch`, which under the hub lock subscribes to a session's bus and copies its window states, and `Command::Watch` in `crates/server/src/session.rs`, which calls it and replies with the receiver and the windows in layout order with band, floating flag and state
- [x] 4.2 Handle `ClientMessage::Events` in `crates/server/src/connection.rs`: answer `NoSuchSession`, or send `Watching`, then stream `Streamed` messages as design.md's loop gives, send `Ended` and close when the session ends, send `Missed(n)` on a lag, and stop when the reader closes. Register no client with the hub
- [x] 4.3 Verify with tests in `crates/server/tests/events.rs`: the events request for an absent session, the watching message before streamed events, no attached client counted, the session's end closing the connection, and a missed count after a reader that stopped reading

## 5. Client and subcommand

- [x] 5.1 Add `gband_client::events` in `crates/client/src/requests.rs`, exported from `crates/client/src/lib.rs`, calling a callback for `Watching` and each `Streamed` until the connection closes
- [x] 5.2 Add `snapshot_line` and `event_line` in `src/control.rs` with the fields of the remote-control delta's line requirements, widths and weights as numbers and state values through `to_json`. Verify with unit tests in `src/control.rs` for every event name, `null` values and the width 0.6
- [x] 5.3 Add `Command::Events` in `src/main.rs`: role `Client`, follows the window's session, accepted with `-r`, help text "Print each event of the session as one JSON line". Write and flush each line, and exit 0 on `BrokenPipe` and when the stream closes

## 6. End-to-end tests

- [x] 6.1 Create `tests/events.rs` with cases for "Stream from a pipe", "From a window", "Not a client", "Extra argument", "One event per line", "Snapshot of agent windows" using the Claude Code stand-in in `crates/server/tests/fixtures/claude/`, "Snapshot order", "No change lost or repeated", "Agent state change", "Agent exits", "Program exits", "Move a column", "Attach and detach", "Slow reader", "Session ends", "No server", "No such session", "Reader closes the pipe" and "Server stops". Verify they pass
- [x] 6.2 Add "Run events" and the help listing to `tests/subcommands.rs`, "Events on a named server" and "Events of the window's session" where `tests/control.rs` tests server and session selection, "Remote events" to `tests/remote.rs`, and `events` with the count of twelve to `tests/completions.rs`. Verify they pass
- [x] 6.3 Run `cargo test --workspace` and `cargo clippy --workspace --all-targets`. Verify both pass

## 7. User documentation

- [x] 7.1 Add `gband events` to the Usage list and to "Control from a shell or an agent" in `README.md`, with a two-line example of a snapshot and a `WindowStateChanged` line, the exit statuses, and the advice to restart the stream after `EventsMissed`
