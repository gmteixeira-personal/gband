## 1. Reconcile the specs

- [x] 1.1 Compare the MODIFIED "Side guard" requirement in this change's plugins delta with the same requirement in `openspec/specs/` on `<base>`, carry over any wording another change landed since this proposal, and verify with `openspec validate server-window-input --strict`

## 2. Shared key parsing

- [x] 2.1 Move `key_names` and `text_keys` from `crates/lua/src/control.rs` to `crates/lua/src/keys.rs` as crate-visible functions, and call them from the client's `send_keys` and `send_text`. Verify the existing `send_keys` and `send_text` cases in `crates/lua/tests/control.rs` still pass

## 3. Server `gband.window`

- [x] 3.1 Add `fn send_keys(&self, session: &str, window: WindowId, keys: Vec<Key>) -> Result<(), String>` to the `Host` trait in `crates/lua/src/server.rs`, and implement it on the `Fake` host in `crates/lua/tests/server.rs` by recording the calls
- [x] 3.2 Register a server `gband.window` table in `crates/lua/src/server.rs` holding `send_keys` and `send_text`. Each reads the session from `EvalSession` and raises an error naming the function when it is absent, parses every key before calling the host, and raises the host's error at the line of the call
- [x] 3.3 Remove `window` from `CLIENT_ONLY` in `crates/lua/src/sides.rs`, and give the server's `gband.window` a metatable that raises "`gband.window.<field>` is a client API; this is the server" for each other field the client's `gband.window` holds
- [x] 3.4 Mark `send_keys` and `send_text` as client and server in `crates/lua/src/runtime/meta/gband.lua`, and verify `crates/lua/tests/type_definitions.rs` passes
- [x] 3.5 Add cases to `crates/lua/tests/server.rs` for "Called from a server command", "Called at load", "Invalid key name" with no host call, and a successful eval call recorded by the `Fake` host. Add "Window input functions in the server", "Other window functions in the server" and "Window table in a test file" to `crates/lua/tests/plugins.rs`. Verify `cargo test -p gband-lua` passes

## 4. Server delivery

- [x] 4.1 Implement `Host::send_keys` for `HubHost` in `crates/server/src/hub.rs`: name the session when the hub hosts none of that name, name the window and the session when its state's `windows` lacks the window, and send one `Input::Key` per key to the window's input sender. Skip `hub.typed`, `Command::Seen` and `taps.notice`
- [x] 4.2 Add cases to `crates/server/tests/scripting.rs` for "Two calls in order", "Type into a spawned window", "Absent window", "No input event" and "Done window stays done". Verify they pass
- [x] 4.3 Add cases to `tests/control.rs` for "Type a command with no client attached", "Send a named key", "Send a list of keys" and "Absent session". Verify they pass

## 5. Documentation

- [x] 5.1 Document the server's `gband.window.send_keys` and `gband.window.send_text` in the server API section of `docs/plugins.md`: eval chunks only, the eval's session, sent at the call, no `WindowInput`. Move `window` out of the client-only column of its side table, and add a `gband eval --on-server -s work 'gband.window.send_text(1, "/ready\n")'` example
- [x] 5.2 Run `cargo test --workspace` and `cargo clippy --workspace --all-targets`, and verify both pass
