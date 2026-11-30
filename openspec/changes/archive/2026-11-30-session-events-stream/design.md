## Context

See proposal.md for why. The pieces already in place:

- `crates/server/src/event.rs` holds one `tokio::sync::broadcast` channel per server, capacity 1024. Each session publishes `SessionEvent` values tagged with its name through a `Bus`. Subscribers today: the debug log, the Lua forwarder and `agent_states` in `crates/server/src/scripting.rs`.
- Only the session task publishes a session's layout events and window exits (`session.rs`, `self.config.events.layout(..)`). Client attach and detach come from `connection.rs`.
- Window state lives in `Hub::states` (`crates/server/src/hub.rs`). `Hub::set_state` sends `ServerMessage::WindowState` to the session's attached clients and nothing else. `agent_state` reaches the hub by a detour: the session publishes `SessionEvent::AgentState` on the bus, and `agent_states` calls `Hub::set_state`.
- `WindowStateChanged` exists only as a client Lua event, built in `crates/client/src/lib.rs` from `ServerMessage::WindowState`.
- `gband cmd` and the other control subcommands connect through `gband_client::control` in `crates/client/src/requests.rs`: hello, info, one request, one answer, close. `-r` forwards the whole command line through `ssh -T` in `src/remote.rs`, with ssh's standard output passed through.

## Goals / Non-Goals

**Goals:**
- One ordered stream per session that holds layout events and window state changes together.
- A snapshot that lines up with the stream: no change both in the snapshot and in a later line, and none in neither.
- A slow reader never slows the session, as "Session event bus" already requires.

**Non-Goals:**
- No filtering option. A reader drops the lines it does not want, with `jq` or its own code.
- No text output. The output is JSON lines only, so there is no `--json`.
- No window names, titles or screen content in the stream. `gband eval --on-server` reads those on demand.
- No resume after a lag. `EventsMissed` tells the reader to restart `gband events` for a fresh snapshot.

## Decisions

### The hub publishes window state changes on the session's bus

`Hub::set_state` looks up the session's `SessionHandle` in `Inner::sessions` and calls `handle.events.send(SessionEvent::WindowState { window, key, value, previous })` while it holds the hub lock, after it updates `states` and sends the client message. It returns early, publishing nothing, when the new value equals the current one.

`SessionEvent::AgentState` stays as the internal hand-off to `agent_states`. The stream skips it and reports the `WindowState` the hub publishes after it, so an `agent_state` change appears once.

The Lua forwarder in `scripting.rs` ignores `WindowState`, as it ignores `AgentState`: server Lua already sees its own writes.

Alternative: register the stream as a hub watcher next to clients, fed by `send_to`. Rejected because the stream would then merge two sources, bus and hub, with no common order.

### A `Watch` command to the session task gives the snapshot and the subscription in one step

The connection sends `Command::Watch { hub: Arc<Hub>, reply }` to the session task. The session task calls `hub.watch(&name)`, which under the hub lock subscribes a receiver to the bus and copies the session's window states. It then reads its own layout and replies with the receiver and the snapshot rows in layout order.

While the session task runs this command it publishes no layout event, so the layout matches the subscription point. While the hub lock is held no state change is published, so the copied states match it too. This gives the "No change lost or repeated" scenario without sequence numbers.

The lock order is hub lock, then the broadcast channel's internal lock, in both `set_state` and `watch`, so the two cannot deadlock.

Alternative: subscribe in the connection, then read `SessionHandle::state` and the hub. Rejected because a layout event published between the two reads appears twice or not at all.

Alternative: number every bus event and let the reader drop duplicates. Rejected as a wire and spec change the single-owner session task makes unnecessary.

### Wire messages

`crates/protocol/src/message.rs` gains:

- `ClientMessage::Events { session }`.
- `ServerMessage::Watching { session, windows: Vec<WatchedWindow> }`, where `WatchedWindow { window, band, floating, state: Vec<(String, Value)> }`.
- `ServerMessage::Streamed(StreamEvent)`, where `StreamEvent` is `Layout(LayoutEvent)`, `WindowExited { window, code, signal }`, `ClientAttached { client }`, `ClientDetached { client }`, `WindowState { window, key, value, previous }`, `Missed(u64)` or `Ended`.

`LayoutEvent` is already `Serialize` in `gband_core`, so the stream reuses it, `ColumnTabsChanged` included. `PROTOCOL_VERSION` becomes 20.

### The stream loop in the connection

`connection.rs` handles `ClientMessage::Events` after the hello, as it handles `Control`. It answers `NoSuchSession` when the hub has no such session or the `Watch` reply channel closes. Otherwise it sends `Watching`, then loops on `tokio::select!` over the receiver and the client's reader:

- an event of another session: skipped;
- `Created` and `AgentState`: skipped;
- `Ended`: send `Streamed(Ended)` and return, closing the connection;
- `RecvError::Lagged(n)`: send `Streamed(Missed(n))`;
- `RecvError::Closed`, or the reader returning end of stream: return.

The connection never registers with the hub as a client, so `clients_of`, `chosen` and the session's client count do not see it.

### The client and the binary

`gband_client::events(config, transport, on_message)` connects, sends the request, maps `NoSuchSession` to the same error text `control` uses, and calls `on_message` for `Watching` and each `Streamed` until the connection closes or `on_message` asks to stop.

`src/control.rs` gains `snapshot_line` and `event_line`, which build `serde_json::Value` objects with the field names the remote-control delta gives. `Proportion` and `Weight` become `f64` as `gband.layout()` gives them. Window state values go through the existing plain data to JSON conversion of "JSON values".

`src/main.rs` adds `Command::Events` with no arguments. It takes role `Client`, follows the window's session, and does not refuse `-r`. `remote::forwarded` then streams it through ssh with `/dev/null` as standard input, with no new code.

Each line is written to a locked standard output and flushed. A write that fails with `BrokenPipe` ends the command with status 0 and no message.

## Risks / Trade-offs

- [Two parallel changes bump the protocol version] `bare-window-attach` and `spawn-from-eval` may also raise it from 18. → The change integrated second raises it one more and adds its own handshake scenario. Its `/ready` merge of `dev` shows the conflict in `message.rs` and in the wire-protocol delta.
- [Hub lock held during `subscribe` and the state copy] The copy is one `HashMap` scan per `gband events` start. → Acceptable. A board starts one stream, not one per change.
- [A slow reader loses events] → `EventsMissed` says so. The reader restarts the stream to get a fresh snapshot. The capacity stays 1024, shared with the other subscribers.
- [The stream outlives a reload] Reloading the server configuration does not touch the bus or the hub states, so the stream continues. → No action.
- [Remote stream left running] When the local `gband events -r` is killed, ssh closes the channel and the remote `gband events` gets a broken pipe at its next line. → The broken-pipe exit path covers it.

## Migration Plan

Clients and servers of version 19 reject version 20 at the handshake, as every earlier bump did. `gband kill-server` and a new server after upgrading the binary.
