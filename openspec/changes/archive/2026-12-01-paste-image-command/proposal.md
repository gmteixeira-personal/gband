## Why

yCRM's web board shows a Claude Code window in a browser terminal over `gband attach --bare`. An image pasted there reaches the board, and the board must hand it to Claude Code in that window. Today only an attached client's `paste_image` action pastes an image, and it reads the host clipboard. No subcommand takes image bytes from a program, and a 20 MiB image does not fit the 16 MiB frame limit.

## What Changes

- New subcommand `gband paste-image --window <n> --mime <type>`. It reads image bytes from standard input and sends them to the server in one new request.
- The server writes the bytes under `gband-images` as a clipboard image paste does, with `.png`, `.jpg` or `.bin` by MIME type, and pastes the file's absolute path into window `n` as a paste. It presses no Enter.
- It needs no client attached and starts no server. It takes `-S`, `-p`, `-s` and `-r` as `gband events` does, and follows `GBAND_SESSION` in a gband window. With `-r`, ssh gets its standard input.
- It prints nothing and exits 0 on success. It prints one line to standard error and exits 1 when no server listens, the session or window is absent, the window runs no program, standard input is empty or over 30 MiB, or the server cannot write the file.
- **BREAKING**: the frame limit rises from 16 MiB to 32 MiB, and the protocol version rises from 21 to 22. A client and a server of different builds refuse each other, as every earlier bump did.
- The new request is image paste, holding a session, a window, a MIME type and the bytes. The new server message pasted answers it with nothing or the reason the write failed.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `remote-control`: new requirements "Paste image subcommand", "Paste image size" and "Paste image exit status".
- `command-line`: "Subcommands run the session", "Help and version", "Session option" and "Remote host option" add `paste-image`, its session, and standard input over ssh.
- `wire-protocol`: "Framing" raises the limit to 32 MiB. "Handshake" raises the version to 22. "Requests" adds image paste. "Server messages" adds pasted and names image paste in no such session and no such window.

## Impact

- `src/main.rs`: the `paste-image` subcommand, its arguments, its session and its standard input over ssh.
- `crates/client/src/requests.rs`: the image paste request and its answer.
- `crates/protocol/src/message.rs`: `ClientMessage::ImagePaste`, `ServerMessage::Pasted`, `PROTOCOL_VERSION` 22.
- `crates/protocol/src/frame.rs`: `MAX_FRAME_LEN` 32 MiB.
- `crates/server/src/connection.rs`: the image paste request, written with `write_clipboard_image` and pasted as a client's paste image is.
- `README.md`: the subcommand in "Control from a shell or an agent".
- Tests in `crates/protocol/tests/messages.rs`, `crates/protocol/tests/io.rs`, `crates/protocol/tests/framing.rs`, `crates/server/tests/clipboard_images.rs`, `tests/paste_image.rs`, `tests/subcommands.rs`, `tests/remote.rs` and `tests/completions.rs`.
- Other changes that raise the protocol version must take the next free number when they integrate.

## Coordination

### Author
- gmteixeira

### Depends On
- none

### Expected Files
- openspec/changes/paste-image-command/
- README.md
- src/main.rs
- crates/client/src/lib.rs
- crates/client/src/requests.rs
- crates/protocol/src/frame.rs
- crates/protocol/src/message.rs
- crates/protocol/tests/framing.rs
- crates/protocol/tests/io.rs
- crates/protocol/tests/messages.rs
- crates/server/src/connection.rs
- crates/server/src/session.rs
- crates/server/tests/clipboard_images.rs
- crates/server/tests/sync.rs
- crates/test-support/src/lib.rs
- tests/completions.rs
- tests/paste_image.rs
- tests/remote.rs
- tests/subcommands.rs
