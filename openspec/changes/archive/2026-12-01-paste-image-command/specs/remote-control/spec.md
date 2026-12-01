## ADDED Requirements

### Requirement: Paste image subcommand
`gband paste-image --window <n> --mime <type>` SHALL read standard input to its end and send the bytes in one image paste request, as the wire-protocol capability's "Requests" defines, to the server "Server selection" resolves, for the session "Session option" resolves. The server SHALL paste the written file's absolute path into window `n` as a paste, with no Enter after it. The subcommand SHALL need no terminal and no attached client, SHALL start no server, and SHALL print nothing on success.

#### Scenario: Paste a PNG with no client attached
- **WHEN** window 2 of `work` runs Claude Code, no client is attached to `work`, and a program runs `gband paste-image -s work --window 2 --mime image/png` with a PNG image on standard input
- **THEN** the process exits with status 0 and prints nothing
- **AND** a `.png` file under `gband-images` holds the image's bytes
- **AND** Claude Code in window 2 receives the file's absolute path as a bracketed paste, and no Enter follows it

#### Scenario: JPEG name
- **WHEN** a program runs `gband paste-image --window 1 --mime image/jpeg` with a JPEG image on standard input
- **THEN** the written file's name ends in `.jpg`

#### Scenario: Other type
- **WHEN** a program runs `gband paste-image --window 1 --mime image/gif` with bytes on standard input
- **THEN** the written file's name ends in `.bin`

#### Scenario: Not a client
- **WHEN** `gband paste-image` runs for `work` while `gband events -s work` streams
- **THEN** the stream holds no `ClientAttached` line for it

#### Scenario: Missing option
- **WHEN** the user runs `gband paste-image --mime image/png`
- **THEN** standard error names `--window` as required
- **AND** the process exits with status 2 without reading standard input or connecting

### Requirement: Paste image size
`gband paste-image` SHALL refuse standard input that holds no bytes, or more than 30 MiB, without connecting: it SHALL print one line to standard error naming the problem and the limit, and exit with status 1. An image of up to 30 MiB SHALL be pasted.

#### Scenario: Image of 20 MiB
- **WHEN** a program runs `gband paste-image --window 1 --mime image/png` with 20 MiB of bytes on standard input
- **THEN** the process exits with status 0
- **AND** the written file holds the 20 MiB

#### Scenario: Image over the limit
- **WHEN** a program runs `gband paste-image --window 1 --mime image/png` with 31 MiB of bytes on standard input
- **THEN** standard error holds one line naming 30 MiB
- **AND** the process exits with status 1 and no file is written

#### Scenario: Empty input
- **WHEN** a program runs `gband paste-image --window 1 --mime image/png < /dev/null`
- **THEN** standard error holds one line saying standard input holds no image
- **AND** the process exits with status 1

### Requirement: Paste image exit status
`gband paste-image` SHALL exit with status 0 once the server answers that it pasted the path. When no server listens, the session or window is absent, the window runs no program, or the server cannot write the file, it SHALL print one line to standard error naming the socket path, the session, the window or the write's reason, and exit with status 1. An invalid invocation SHALL exit with status 2 without connecting.

#### Scenario: No server
- **WHEN** no server listens on `/run/user/1000/gband/default.sock` and a program runs `gband paste-image --window 1 --mime image/png` with `XDG_RUNTIME_DIR=/run/user/1000` and `GBAND` unset
- **THEN** standard error holds one line naming `/run/user/1000/gband/default.sock`
- **AND** the process exits with status 1

#### Scenario: No such session
- **WHEN** the server hosts only `default` and a program runs `gband paste-image -s absent --window 1 --mime image/png`
- **THEN** standard error holds one line naming `absent`
- **AND** the process exits with status 1
- **AND** the server still hosts only `default`

#### Scenario: No such window
- **WHEN** `work` holds windows 1 and 2 and a program runs `gband paste-image -s work --window 9 --mime image/png`
- **THEN** standard error holds one line naming window 9
- **AND** the process exits with status 1

#### Scenario: Drawn window
- **WHEN** window 6 of `work` is the drawn window of a plugin window and a program runs `gband paste-image -s work --window 6 --mime image/png`
- **THEN** standard error holds one line naming window 6
- **AND** the process exits with status 1

#### Scenario: Directory that cannot be written
- **WHEN** `clipboard_image_dir` names a directory the server cannot write, and a program runs `gband paste-image --window 1 --mime image/png`
- **THEN** standard error holds one line holding the reason the write failed
- **AND** the process exits with status 1
