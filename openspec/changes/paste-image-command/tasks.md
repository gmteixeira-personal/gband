## 1. Reconcile the specs

- [ ] 1.1 Compare each MODIFIED requirement in this change's delta specs with the same requirement in `openspec/specs/` on `<base>`, carry over any wording another change landed since this proposal, take the next free protocol version if another change raised it, and verify with `openspec validate paste-image-command --strict`

## 2. Wire protocol

- [ ] 2.1 Raise `MAX_FRAME_LEN` to 32 MiB in `crates/protocol/src/frame.rs`, and move the oversized-frame cases in `crates/protocol/tests/framing.rs` and `crates/protocol/tests/io.rs` to 33 MiB. Verify `cargo test -p gband-protocol` passes
- [ ] 2.2 Add `ClientMessage::ImagePaste { session, window, mime, data }` and `ServerMessage::Pasted(Result<(), String>)` to `crates/protocol/src/message.rs`, and raise `PROTOCOL_VERSION` to 22. Add "Image paste round trip", "Pasted round trip" and "Version 21 client meets a version 22 server" to `crates/protocol/tests/messages.rs`, and verify they pass

## 3. Server

- [ ] 3.1 Handle `ImagePaste` as a first message in `crates/server/src/connection.rs`: answer `NoSuchSession` for an absent session without creating it, `NoSuchWindow` for an absent or drawn window, else write with `write_clipboard_image`, forward `Input::Paste` with the path, and answer `Pasted`. Skip `hub.typed`, `Command::Seen` and `taps.notice`. Add `ImagePaste` to the requests refused after an attach
- [ ] 3.2 Add cases to `crates/server/tests/clipboard_images.rs` for "Image paste request", "Image paste for an absent window", a drawn window, an absent session, "Frame over the old limit" with 20 MiB, and a directory that cannot be written. Verify they pass

## 4. Subcommand

- [ ] 4.1 Add `paste_image` to `crates/client/src/requests.rs`: send `ImagePaste`, return on `Pasted(Ok)`, and fail naming the session, the window or the reason on the other answers
- [ ] 4.2 Add `Command::PasteImage` with required `--window` from 1 up and `--mime` non-empty to `src/main.rs`. Read standard input whole, refuse empty or over 30 MiB before connecting, and add it to the logging, session, `follows_the_window` and `reads_stdin` lists. Leave it out of `refuses_remote`
- [ ] 4.3 Add cases to a new `tests/paste_image.rs` for "Paste a PNG with no client attached", "JPEG name", "Other type", "Not a client", "Image of 20 MiB", "Image over the limit", "Empty input", "No server", "No such session", "No such window" and "Paste image in a window's session". Add "Missing option" and the help listing to `tests/subcommands.rs`, "Remote paste image" to `tests/remote.rs`, and `paste-image` to `tests/completions.rs`. Verify they pass

## 5. Documentation

- [ ] 5.1 Describe `gband paste-image` in "Control from a shell or an agent" in `README.md`: its options, standard input, the 30 MiB limit, the path pasted with no Enter, and its exit status. Change "Four subcommands" there to the right count
- [ ] 5.2 Run `cargo test --workspace` and `cargo clippy --workspace --all-targets`, and verify both pass
