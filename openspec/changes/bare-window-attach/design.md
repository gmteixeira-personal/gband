## Context

See proposal.md for why. The current pieces:

- `src/main.rs` parses `attach` as a unit variant. `attach()` checks nesting and the terminal, then `run_client()` loads the client Lua configuration and runs `gband_client::run`. `attach_remote()` builds an `SshTransport` whose remote command comes from `Host::relay_command` in `src/remote.rs`.
- `crates/client/src/lib.rs` `session()` connects, enters the terminal, probes graphics and sixel, sends `ClientMessage::Attach`, then `attach()` loops over server messages, input chunks, resizes, timers and reloads. Every key passes through `Controls::press` and the keymap before it reaches a window.
- `crates/server/src/connection.rs` `handle()` reads the first request. `attach()` asks the registry for the session, creating it, sets the screen area from the hello size, registers the client with the hub, and runs `sync()`, which sends the layout and a snapshot or update of every window.
- `crates/server/src/session.rs` keeps one `area` per session, set by the latest `Command::Area`. `settle()` resizes every shown window's PTY to the tile or box size `tiles()` and `boxes()` give for that area, 100 ms after the last change. `shown` and `focused` are kept per client number.
- Window numbers are `WindowId(u32)`, the same number `GBAND_WINDOW` carries and `gband.view()` reports.
- `crates/client/src/render.rs` `paint()` draws a grid from its tile's top-left content cell and clips it, so a full client already copes with a grid larger or smaller than the tile during a settle.

## Goals / Non-Goals

**Goals:**
- A bare client that needs no Lua, no keymap and no view.
- A window PTY that matches the bare terminal, so Claude Code draws for the browser terminal's width.
- No change to how full clients pick the screen area.

**Non-Goals:**
- Kitty graphics, sixel, clipboard forwarding and clipboard image paste in a bare client. Its attach request offers neither graphics protocol, so the server forwards none.
- A detach key. The bare client ends when its terminal closes, its window closes, or it gets a signal.
- Scrollback, selection or copy inside the bare client.
- Switching the bare window after attach.
- `gband --bare` without the `attach` subcommand. The options belong to `attach` only.

## Decisions

### A separate bare attach request

`ClientMessage::BareAttach { session, window: Option<WindowId> }` is a new request beside `Attach`. The server answers with `ServerMessage::Bare(WindowId)`, `NoSuchSession` or `NoSuchWindow { window, drawn }`.

A flag on `Attach` was the alternative. Rejected because `Attach` creates sessions, sets the screen area, registers with the hub and syncs every window, and each of those would need a branch. A separate request keeps the full path untouched.

The protocol version moves from 18 to 19, because both message sets change, as every earlier message change bumped it.

### Server side of a bare client

`connection.rs` gets `bare()` beside `attach()`:

1. Look the session up without creating it: a new `Request::Find { name, reply }` in `registry.rs`, answering `Option<Arc<SessionHandle>>`.
2. Resolve the window: the given one, or `hub.chosen(session)`'s focused window from the session's `focused` map, or the first band's first column's top window. A window absent from the layout, or a plugin window, answers `NoSuchWindow`.
3. Send `Command::Bare { client, window, size }` to the session. The session records `bare: BTreeMap<u64, (WindowId, Size, u64)>`, where the `u64` is a sequence number bumped on each bare attach or resize, so the latest wins. It also inserts `focused[client] = window` and `shown[client] = {window}`. The existing focus and shown code then handles agent-state's "Done until seen" and the settle.
4. Run a reduced loop: `sync_one()` sends snapshots and updates of that window only, and sends `Exited` once the window leaves the layout or the session ends. Window names, states, events, requirements, server errors and the clipboard are not sent.
5. `dispatch` for a bare client accepts `Key`, `Paste`, `Mouse`, `Resize` and `Detach`. Keys and mouse events for another window are dropped. `Resize` sends `Command::Bare` with the new size and never `Command::Area`. `hub.typed` is not called, and the bare client never registers with the hub, so it is never chosen, never gets a control message and is not counted by `list-sessions`.
6. On leave, `Command::Leave { client }` already clears `focused` and `shown`. It also removes the `bare` entry and unsettles.

`terminal_size()` and `settle()` in `session.rs` consult `bare` first: a window with bare entries takes the size of the entry with the highest sequence number. `settle()` iterates bare windows even when no full client shows them.

Alternative: let the bare client drive the session's screen area. Rejected because the full client's tiles would then be measured for the browser terminal, and every other window would resize.

Alternative: draw the window at its tile size and leave the rest of the terminal blank. Rejected because a narrow tile wastes the browser card and Claude Code wraps its output at the tile width.

### Client side: `crates/client/src/bare.rs`

`run_bare(config, transport, window)` connects with the whole terminal size as the hello, sends `BareAttach`, and reads the answer before touching the terminal. A refusal is returned as an error with one line, which `finish()` in `main.rs` prints. On `Bare(window)` it checks nesting, as the client-attach delta's "Refuse to nest" defines, by comparing `GBAND`, `GBAND_SESSION` and `GBAND_WINDOW` with the socket path, the session and the window.

It then enters the terminal with the same `TerminalGuard`, keyboard protocol requests and bracketed paste as a full client, so keys arrive in the same encodings. It keeps one `Grid` from the snapshots and updates, and draws it into a ratatui buffer at the origin through `synchronized()`, which already wraps a frame in mode 2026. Input chunks go through the existing `Decoder`. Each `TerminalInput::Key`, `Paste` and `Mouse` becomes a message naming the window, with mouse cells unchanged. `TerminalInput::Focus` is dropped. A `SIGWINCH` sends `Resize`.

`Exited` returns `Outcome::Exited`, and a closed connection returns `Outcome::LostServer`. `run_client()`'s printing of the outcome line is reused.

The bare client does not call `configuration()`, so it reads no `init.lua`, starts no watcher and needs no test channel.

Alternative: reuse `Display` and `Controls` with an empty keymap and no bars. Rejected because the view, camera, ribbon and borders would still draw the tile with a border, and focus and shown reporting would need to be switched off piece by piece.

### Options and the relay

`Command::Attach` becomes `Attach(AttachArgs)` with `#[arg(long)] bare: bool` and `#[arg(long, requires = "bare", value_parser = value_parser!(u32).range(1..))] window: Option<u32>`. With `--bare`, `attach()` skips the server start by building `UnixTransport { start_server: false, .. }`, and skips the up-front nesting check.

`Relay` gets `#[arg(long)] no_start: bool`, which sets `start_server: false`. `Host::relay_command` gets a `bare: bool` and, when set, appends `--no-start`. `attach_remote()` passes the whole terminal size for a bare client.

## Risks / Trade-offs

- [A full client draws a bare-sized grid clipped in its tile while both show the window] → This already happens during every settle. The session-server delta states it as required behaviour.
- [Two bare clients of one window with different sizes fight] → The latest to attach or resize wins, as the screen area does for full clients. The browser board is expected to open one bare client per card.
- [The protocol bump breaks a running server for upgraded clients] → The existing handshake rejects mismatched versions with a message naming `gband kill-server`, and debug builds replace the server.
- [The events stream and spawn-from-eval changes may also bump the protocol version and edit `message.rs` and the wire-protocol spec] → Whichever merges second takes the next number and reconciles the Handshake requirement. Task 1.1 covers it.
- [A drawn window refused for bare] → A drawn window's content comes from the client that owns it, and its keys run that client's Lua. A bare client cannot stand in for either.

## Migration Plan

Release with the protocol bump. Users stop old servers with `gband kill-server` after upgrading, as for every earlier bump.
