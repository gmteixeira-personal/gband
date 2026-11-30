## 1. Reconcile the specs

- [x] 1.1 Compare each MODIFIED requirement in this change's delta specs with the same requirement in `openspec/specs/` on `<base>`, carry over any wording another change landed since this proposal, take the next free protocol version if another change raised it, and verify with `openspec validate spawn-from-eval --strict`

## 2. Working directory and variables on the wire

- [x] 2.1 Replace `WindowContent::Program(Option<Program>)` with `WindowContent::Program(Launch)` in `crates/core/src/layout.rs`, where `Launch` holds `program`, `cwd: Option<PathBuf>` and `env: Vec<(String, String)>`, and update `SessionAction::open` and every construction in `crates/lua/src/actions.rs`, `crates/lua/src/control.rs`, `crates/lua/src/api.rs` and `crates/client/src/lib.rs`. Verify `cargo build --workspace` passes
- [x] 2.2 Raise `PROTOCOL_VERSION` to 21 in `crates/protocol/src/message.rs`. Add the "Open window round trip" and "Version 20 client meets a version 21 server" cases to `crates/protocol/tests/messages.rs`, and verify `cargo test -p gband-protocol` passes

## 3. Window program

- [x] 3.1 Give `SpawnRequest` in `crates/server/src/window.rs` the launch's `cwd` and `env`. Set the `env` entries before gband's five variables, and use the launch's `cwd` over the session's. Make `Session::open` in `crates/server/src/session.rs` take `&Launch` and return an error before placing when `cwd` is not a directory
- [x] 3.2 Add cases to `crates/server/tests/programs.rs` for "Working directory of the action", "Variables of the action" and "Working directory that does not exist". Verify they pass

## 4. Client `gband.spawn` fields

- [x] 4.1 Read `cwd` and `env` in `spawn` in `crates/lua/src/api.rs`, with the errors the configuration delta lists, and carry them in `Dispatch::Spawn` and the targeted open window. Update the type in `crates/lua/src/runtime/meta/gband.lua`
- [x] 4.2 Extend `spawn_programs` in `crates/lua/tests/config.rs` with the "Relative directory" and "Variable value that is not a string" errors and the dispatched launch of "Spawn in a directory with variables". Add the end-to-end "Spawn in a directory with variables" case to `crates/client/tests/actions.rs`. Verify they pass

## 5. Server `gband.spawn`

- [x] 5.1 Add `fn spawn` to the `Host` trait in `crates/lua/src/server.rs` and register a server `gband.spawn` there that validates `session`, `cmd`, `band`, `after`, `cwd` and `env`, refuses outside a callback, calls the host, and returns the window number or raises its error. Remove `spawn` from `CLIENT_ONLY` in `crates/lua/src/sides.rs`
- [x] 5.2 Add `Command::Spawn` to `crates/server/src/session.rs`: resolve the first band and the last column's top window as defaults, refuse a `band` or `after` the session lacks, open the window without focus, and reply with the id or the reason
- [x] 5.3 Add `Request::Spawn` to `crates/server/src/registry.rs`. For an absent session, refuse `band` and `after`, create the session with the launch as the first window's program and `cwd` as its working directory at `INITIAL_AREA`, and reply with the first window's id. For a present session, forward `Command::Spawn`
- [x] 5.4 Implement `Host::spawn` for `HubHost` in `crates/server/src/hub.rs` with a registry sender and `blocking_recv`, giving the hub that sender where `crates/server/src/lib.rs` builds the registry
- [x] 5.5 Add cases to `crates/lua/tests/server.rs` for "Spawn at load", "Missing session field" and "Spawn in the server", and update the side-guard name lists in `crates/lua/tests/plugins.rs` if they enumerate client-only fields. Verify `cargo test -p gband-lua` passes
- [x] 5.6 Add cases to `crates/server/tests/scripting.rs` for "Spawn from a server command", "Appended to the first band", "After a named window", "Absent band", "Spawn before a queued action", "Program that cannot start", "Directory that does not exist", "New session for an agent", "Window of a new session started in its directory", "Placement for a new session" and "New session whose program cannot start". Verify they pass

## 6. Eval for an absent session

- [x] 6.1 Add `session` to `Input::Eval` in `crates/server/src/scripting.rs` and pass it from `server_part` in `crates/server/src/connection.rs`. Give `Runtime::eval` in `crates/lua/src/runtime.rs` an optional default session that the server's `gband.spawn` reads while the chunk runs
- [x] 6.2 Make `control` in `crates/server/src/connection.rs` run an eval whose target is the server alone when the session is absent. Add the "Server eval for an absent session" case to `crates/server/tests/control.rs` and keep "Control request for an absent session" passing
- [x] 6.3 Add cases to `tests/control.rs` for "No such session for the server's eval", "Spawn with no client attached", "Spawn creates the session", "Spawn as JSON" and "Spawn that cannot start". Verify they pass

## 7. Documentation

- [x] 7.1 Document server `gband.spawn`, its return value, the session it creates and the `cwd` and `env` fields in `docs/plugins.md`, and move `spawn` out of the client-only column of its side table
- [x] 7.2 Add an example to the "Control from a shell or an agent" section of `README.md`: `gband eval --on-server -s cards 'return gband.spawn{cmd = {"claude", "--session-id", ...}, cwd = "/src/wt-a"}' <uuid>` printing the window number
- [x] 7.3 Run `cargo test --workspace` and `cargo clippy --workspace --all-targets`, and verify both pass
