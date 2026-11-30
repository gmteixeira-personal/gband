## MODIFIED Requirements

### Requirement: Start a server when none is running
When nothing accepts connections on the socket path, `gband attach` SHALL start `gband server` from its own executable, addressing the same socket path with `-p` and passing the session name `-s` names and its reported size, as "Ribbon area beside the bars" defines, with `--size`, detached from the client's terminal and session, with the client's working directory and environment, and with standard input, output and error on `/dev/null`. It SHALL then connect to it. If no connection succeeds within 5 seconds, the client SHALL print one line to standard error naming the socket path and the server log, and exit with status 1. A bare client, as the bare-attach capability defines, SHALL start no server.

#### Scenario: First attach starts the session
- **WHEN** no server is running and the user runs `gband attach` in `~/repos/gband`
- **THEN** a shell prompt appears in the client
- **AND** `pwd` in the window prints the path of `~/repos/gband`

#### Scenario: First attach names the session
- **WHEN** no server is running and the user runs `gband attach -s work`
- **THEN** the server it starts hosts exactly one session, named `work`
- **AND** the client is attached to it

#### Scenario: Named server started on demand
- **WHEN** no server named `feature` is running and the user runs `gband -S feature attach`
- **THEN** a server listening on `feature.sock` in the runtime directory starts
- **AND** `echo $GBAND` in its window prints that socket path

#### Scenario: Started server at the reported size
- **WHEN** no server is running, the default configuration is in use and the user runs `gband attach` in an 80×24 terminal
- **THEN** the client starts `gband server` with `--size 79x24`
- **AND** the session's first window starts with a PTY of 24 columns by 22 rows and is not resized after the client attaches

#### Scenario: Started server survives its terminal
- **WHEN** `gband attach` started the server and the terminal emulator window running the client is closed
- **THEN** the server and its shell keep running

#### Scenario: Server cannot start
- **WHEN** the server that `gband attach` starts exits before accepting a connection
- **THEN** the client prints one line to standard error naming the socket path and the server log
- **AND** it exits with status 1 within 5 seconds

#### Scenario: Bare client starts no server
- **WHEN** no server is running and the user runs `gband attach --bare`
- **THEN** no server is started
- **AND** the process exits with status 1

### Requirement: Refuse to nest
`gband attach` SHALL refuse to run when the `GBAND` environment variable is set, is not empty, and holds the socket path the client resolved, because the client would then show the window's own server inside one of its windows. It SHALL print one line to standard error saying so, and exit with status 1 without connecting. Attaching from a window to a server on another socket path SHALL be allowed.

A bare client, as the bare-attach capability defines, SHALL refuse only when it would show the window it runs in: `GBAND` holds the socket path it resolved, `GBAND_SESSION` names its session, and `GBAND_WINDOW` names the window the server picked for it. It SHALL check this after the server names that window and before it changes the terminal, print one line to standard error saying so, send detach and exit with status 1.

#### Scenario: Attach inside a window
- **WHEN** the user runs `gband attach` without an option in a gband window
- **THEN** standard error says that the client is already inside a window of that server
- **AND** the process exits with status 1

#### Scenario: Same server named explicitly
- **WHEN** the user runs `gband -S feature attach` in a window of the server named `feature`
- **THEN** the process exits with status 1 without connecting

#### Scenario: Another server from a window
- **WHEN** the user runs `gband -S feature attach` in a window of the default server
- **THEN** the client attaches to the server named `feature`

#### Scenario: Bare client of another window
- **WHEN** the user runs `gband attach --bare --window 2` in window 1 of the default server's session `default`
- **THEN** the bare client shows window 2

#### Scenario: Bare client of its own window
- **WHEN** the user runs `gband attach --bare --window 1` in window 1 of the default server's session `default`
- **THEN** standard error says that the client would show the window it runs in
- **AND** the process exits with status 1 and the terminal is unchanged

### Requirement: Leaving the client
Whenever the client exits after taking the terminal, it SHALL first end any synchronized update with `\e[?2026l`, then leave the alternate screen, disable raw mode and bracketed paste, and show the cursor. It SHALL then print one line to standard output, followed by the note for a server from a different build when one applies, and exit as follows:

| cause | line printed | exit status |
|---|---|---|
| the user detached | `[detached]` | 0 |
| the session ended | `[exited]` | 0 |
| a bare client's window left the layout, as the bare-attach capability defines | `[exited]` | 0 |
| the connection closed without the server saying why | `[lost server]` | 1 |

#### Scenario: Detach and reattach
- **WHEN** the user runs `sleep 100`, detaches with Ctrl+Space then `D`, and runs `gband attach` again
- **THEN** the first client printed `[detached]` and exited with status 0
- **AND** the new client shows `sleep 100` still running

#### Scenario: Shell exits
- **WHEN** the user runs `exit` in the only window
- **THEN** the client restores the terminal, prints `[exited]` and exits with status 0

#### Scenario: Server killed
- **WHEN** the server is killed with SIGKILL while a client is attached
- **THEN** the client restores the terminal, prints `[lost server]` and exits with status 1

#### Scenario: Exit ends a synchronized update
- **WHEN** the client exits while a frame's `\e[?2026h` has no matching `\e[?2026l`
- **THEN** the client writes `\e[?2026l` before it leaves the alternate screen

#### Scenario: Bare window closes
- **WHEN** a bare client shows window 2, and the shell in window 2 exits while window 1 keeps running
- **THEN** the bare client restores the terminal, prints `[exited]` and exits with status 0
