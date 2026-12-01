## Context

See proposal.md for why. An attached client pastes a clipboard image by sending `ClientMessage::PasteImage { window, mime, data }`. The server handles it in `crates/server/src/connection.rs`: `write_clipboard_image` in `crates/server/src/window.rs` prunes and writes the file under `gband-images`, and `forward` sends `Input::Paste` with the path. That message is valid only after an attach request. One-shot requests such as `Events`, `KillSession` and `Control` are the first message of their own connection, and `crates/client/src/requests.rs` sends each and reads its answer. `MAX_FRAME_LEN` in `crates/protocol/src/frame.rs` is 16 MiB. The SSH relay in `src/channel.rs` uses the same constant.

## Goals / Non-Goals

**Goals:**
- A program on the server's host pastes an image of up to 30 MiB into a window with no client attached.

**Non-Goals:**
- Reading the host clipboard. The `paste_image` action keeps that job.
- Pressing Enter or typing a prompt after the path. yCRM's operator types the prompt in the browser terminal.
- Checking that the bytes are an image of the stated type. The server writes what it gets, as the `paste_image` action does.

## Decisions

### A new one-shot request

`ClientMessage::ImagePaste { session, window, mime, data }` is a first message, handled in the request dispatch beside `Events`. The server looks the session up without creating it, refuses a window that is absent or drawn with `NoSuchWindow { window, drawn }`, writes with `write_clipboard_image`, forwards `Input::Paste`, and answers `ServerMessage::Pasted(Result<(), String>)`.

Alternative: a control operation run by the server. Rejected: control operations travel to clients as `ServerMessage::Control`, and a 20 MiB operation would ride that path for no reason. A server-only operation would also need a refusal for every client target.

Alternative: the command writes the file itself and sends a paste of the path. Rejected: `clipboard_image_dir` is server configuration the command cannot read, and with `-r` the file must be written on the remote host.

### Frame limit 32 MiB, image limit 30 MiB

`MAX_FRAME_LEN` rises to 32 MiB, as the operator chose. The command refuses standard input over 30 MiB before connecting. The 2 MiB margin covers the session name, the MIME type and postcard's length prefixes, so a refused image never reaches a frame error. yCRM caps pasted images at 20 MiB.

Alternative: split the image over several frames. Rejected: it needs a reassembly state machine for one caller, and 32 MiB frames cost nothing until a peer sends one.

### No client bookkeeping

The request is not a client. It skips `hub.typed`, `Command::Seen` and `taps.notice`, as server `gband.window.send_text` does in change `server-window-input`. So it emits no `WindowInput` and leaves a `done` agent window `done`.

### Subcommand wiring

`Command::PasteImage { window, mime }` in `src/main.rs` joins `follows_the_window`, so it uses `GBAND_SESSION`. It joins `reads_stdin`, so `-r` gives ssh the local standard input. `--window` takes a value from 1 up and `--mime` a non-empty string, both required. Standard input is read whole before connecting, so the size checks run first.

## Risks / Trade-offs

- [A 32 MiB frame limit doubles the memory a hostile local peer can make the server buffer per connection] → The socket is owned by the user, so a peer is already that user. The limit stays a constant.
- [The protocol bump makes an old client of 0.9.0 refuse a new server] → Every release does this. `gband` refuses with both versions named.
- [A pasted file outlives the paste by up to 1 hour, then the next write prunes it] → Same as the `paste_image` action. Claude Code reads the image when the operator submits the prompt, within that hour.

## Migration Plan

Release both binaries together. A running 0.9.0 server must be replaced before a 0.10 client attaches, as every protocol bump requires.
