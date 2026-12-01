# remote-control Specification

## Purpose

Defines the `gband` subcommands that let a person or a program, such as a coding agent running in a gband window, reload the configuration of a running server and its clients, read their errors, run Lua in them and run their commands, and learn from the output and the exit status whether it worked.

## Requirements

### Requirement: Control subcommands
The `reload`, `errors`, `eval` and `cmd` subcommands SHALL each send one control request, as the wire-protocol capability's "Requests" defines, to the server the command-line capability's "Server selection" resolves, for the session its "Session option" resolves. They SHALL need no terminal, SHALL start no server, and SHALL run inside a gband window as well as outside one. Each SHALL print its result to standard output, as text by default and as one JSON document followed by a newline with the option `--json`.

When no server listens on the socket path, the subcommand SHALL print one line to standard error naming the path and exit with status 1. When the server hosts no session of the name, it SHALL print one line to standard error naming the session and exit with status 1, except `gband eval --on-server`, which SHALL run its chunk as "Eval subcommand" defines. An invalid invocation, such as an unknown option, a missing argument or `--on-server` given with `--client`, SHALL print one line to standard error and exit with status 2 without connecting.

In text and in JSON, a process SHALL be named `server` for the server and `client <n>` for a client, where `<n>` is its client number as the wire-protocol capability defines. In text, each line break of an error message SHALL be printed as the two characters `\n`, so that every entry holds one line.

#### Scenario: No server
- **WHEN** no server listens on `/run/user/1000/gband/default.sock` and the user runs `gband errors` with `XDG_RUNTIME_DIR=/run/user/1000` and `GBAND` unset
- **THEN** standard error holds one line naming `/run/user/1000/gband/default.sock`
- **AND** the process exits with status 1

#### Scenario: No such session
- **WHEN** the server hosts only `default` and the user runs `gband reload -s absent`
- **THEN** standard error holds one line naming `absent`
- **AND** the process exits with status 1

#### Scenario: No such session for the server's eval
- **WHEN** the server hosts only `default` and the user runs `gband eval --on-server -s absent 'return 1'`
- **THEN** standard output holds the line `1`
- **AND** the process exits with status 0

#### Scenario: From a window
- **WHEN** an agent runs `gband errors` in a window of the session `work` on the server named `feature`
- **THEN** it reports the server named `feature` and the clients of `work`

#### Scenario: Without a terminal
- **WHEN** a program runs `gband errors` with standard input and standard output connected to pipes
- **THEN** it prints its result to the pipe and exits

### Requirement: Load number
The server and each client SHALL number the loads of their configuration. The load when the process starts SHALL be load 1. Every later load, after a file change, by the reload action, by a control request or by a test channel's reload request, SHALL add one, whether it succeeds or fails.

#### Scenario: Load after a file change
- **WHEN** a client started, `user/init.lua` was saved once, and the user runs `gband errors --json`
- **THEN** the entry of that client has the load number 2

#### Scenario: Failed load counted
- **WHEN** a client's load number is 3 and a reload of it fails
- **THEN** its load number is 4

### Requirement: Reload subcommand
`gband reload` SHALL make the server load the server configuration again, and then make every client attached to the session load its client configuration again, each as the configuration capability's "Forced reload" defines for its side, reading the plugins' files as they are then. A client's load SHALL end with `root` active in that client. The subcommand SHALL wait until each process has answered once its load has ended and taken effect, or has timed out as "Answer timeout" defines.

In text, it SHALL print one line per process, the server first and then the clients in ascending client number: the process's name, a tab, its load number, a tab, and `ok` for a load that succeeded or `error`, a tab and the load's error message for a load that failed. A client that did not answer SHALL have the line: its name, a tab, `-`, a tab and `no answer`. The subcommand SHALL exit with status 0 when every process answered and every load succeeded, and with status 1 otherwise.

#### Scenario: Everything loads
- **WHEN** the server's load number is 2, client 1 of the session has load number 5, and the user runs `gband reload`
- **THEN** standard output holds two lines: `server`, `3` and `ok` separated by tabs, then `client 1`, `6` and `ok` separated by tabs
- **AND** the process exits with status 0

#### Scenario: A client fails
- **WHEN** client 2's `user/init.lua` raises `bad` on line 1, and the user runs `gband reload`
- **THEN** the line of `client 2` holds `error` and a message holding `bad`
- **AND** the process exits with status 1
- **AND** client 2 keeps the configuration it last loaded

#### Scenario: Plugin change takes effect
- **WHEN** a plugin's `client.lua` draws `old` in a bar, an agent rewrites it to draw `new`, and runs `gband reload`
- **THEN** every client of the session draws `new` before the subcommand exits

#### Scenario: No client attached
- **WHEN** the session has no attached client and the user runs `gband reload`
- **THEN** standard output holds only the line of the server

#### Scenario: Clients of another session
- **WHEN** one client is attached to `work` and one to `other`, and the user runs `gband reload -s work`
- **THEN** the client of `other` does not load its configuration
- **AND** standard output holds the lines of the server and of the client of `work`

### Requirement: Errors subcommand
`gband errors` SHALL report the error list of the server and of every client attached to the session, without loading any configuration. The server's error list SHALL hold every configuration and plugin error of the server's Lua since its last load without an error, oldest first. A client's error list SHALL hold the errors that `gband.errors()` returns, as the configuration capability defines, leaving out those the client received from the server.

In text, it SHALL print one line per error, the server's errors first and then each client's, in ascending client number: the process's name, a tab, its load number, a tab and the error message. A process with no error SHALL print no line. A client that did not answer SHALL have the line that "Reload subcommand" defines for it. The subcommand SHALL exit with status 0 when every process answered and no error is listed, and with status 1 otherwise.

#### Scenario: No errors
- **WHEN** no process has an error and the user runs `gband errors`
- **THEN** standard output is empty
- **AND** the process exits with status 0

#### Scenario: Error after a save
- **WHEN** an agent saves a `user/init.lua` that raises `bad` on line 2, waits for client 1's load, and runs `gband errors`
- **THEN** standard output holds one line that starts with `client 1`, a tab and the new load number, and holds `user/init.lua:2` and `bad`
- **AND** the process exits with status 1

#### Scenario: Server error listed once
- **WHEN** a plugin's `server.lua` handler raises `boom` and client 1 shows `server: ` followed by that error
- **THEN** `gband errors` prints that error on a line of `server` only

#### Scenario: Errors cleared by a good load
- **WHEN** `user/init.lua` raised an error, is fixed, and the client has loaded it
- **THEN** `gband errors` prints no line for that client

### Requirement: Eval subcommand
`gband eval <source> [<arg>...]` SHALL run the chunk `<source>` in one process, with the strings `<arg>` as `...`, and print its return values. With `-` as `<source>`, it SHALL read the chunk from standard input. The chunk SHALL run in the client that "Chosen client" defines, or in the server with the option `--on-server`. It SHALL run as the test-channel capability's "Evaluate a chunk" defines: in the process's current Lua state, as a callback that belongs to no plugin, with the actions it dispatches taking effect after it returns, and under the instruction limit. Its error SHALL NOT be reported as a configuration or plugin error.

With `--on-server`, the chunk SHALL run whether or not the server hosts the session that the command-line capability's "Session option" resolves, and whether or not a client is attached to it. In that chunk, a call of the server's `gband.spawn` whose table holds no `session` SHALL name that session, so the server-runtime capability's "Spawn creates a missing session" creates it when the server hosts none.

In text, it SHALL print each return value on a line of its own, in order: a string as it is, `nil`, `true` and `false` as Lua writes them, a number as Lua's `tostring` writes it, and a table as JSON, as "JSON values" defines. With `--json`, it SHALL print a JSON array of the return values. It SHALL exit with status 0 when the chunk returned. When the chunk fails to compile, raises an error, hits the instruction limit, returns a value that is not plain data, or its process does not answer, it SHALL print one line to standard error holding the reason and exit with status 1.

#### Scenario: Read the client
- **WHEN** the user runs `gband eval 'return gband.side, select("#", ...)' a b`
- **THEN** standard output holds the lines `client` and `2`
- **AND** the process exits with status 0

#### Scenario: Read the server
- **WHEN** the user runs `gband eval --on-server 'return gband.side'`
- **THEN** standard output holds the line `server`

#### Scenario: Act in the client
- **WHEN** the session holds two columns, the first focused in the chosen client, and the user runs `gband eval 'gband.action.focus_column_right()'`
- **THEN** the chosen client focuses the second column
- **AND** standard output is empty

#### Scenario: Table as JSON
- **WHEN** the user runs `gband eval --json 'return { 1, 2 }, { a = true }'`
- **THEN** standard output holds `[[1,2],{"a":true}]`

#### Scenario: Chunk from standard input
- **WHEN** the user runs `gband eval -` with `return 40 + 2` on standard input
- **THEN** standard output holds the line `42`

#### Scenario: Error answered
- **WHEN** the user runs `gband eval 'error("boom")'`
- **THEN** standard error holds one line holding `boom`
- **AND** the process exits with status 1
- **AND** the client shows no error

#### Scenario: Spawn with no client attached
- **WHEN** the session `work` holds window 1 and no attached client, and a program runs `gband eval --on-server -s work 'return gband.spawn({ cmd = { "claude", "--session-id", ... }, cwd = "/src/wt-a" })' 0b6f`
- **THEN** standard output holds the line `2`
- **AND** the process exits with status 0
- **AND** window 2 of `work` runs `claude --session-id 0b6f` in `/src/wt-a`

#### Scenario: Spawn creates the session
- **WHEN** the server hosts only `default`, and a program runs `gband eval --on-server -s cards 'return gband.spawn({ cmd = { "sleep", "60" } })'`
- **THEN** standard output holds the line `1`
- **AND** `gband list-sessions` lists `default` and `cards`

#### Scenario: Spawn as JSON
- **WHEN** a program runs `gband eval --on-server --json -s work 'return gband.spawn({})'` and `work` holds windows 1 and 2
- **THEN** standard output holds `[3]`

#### Scenario: Spawn that cannot start
- **WHEN** a program runs `gband eval --on-server 'return gband.spawn({ cmd = { "/nonexistent" } })'`
- **THEN** standard error holds one line naming `/nonexistent`
- **AND** the process exits with status 1

### Requirement: Cmd subcommand
`gband cmd <name> [<args>]` SHALL run the command whose full name is `<name>` with the arguments that the JSON text `<args>` gives, converted as "JSON values" defines, or with an empty table when `<args>` is absent. Without `--on-server`, it SHALL run a command registered with `gband.cmd` in the client that "Chosen client" defines, as `gband.cmd.run` does, and its result SHALL be the value the command's function returns. With `--on-server`, it SHALL run the server command of that name, as a command message from the chosen client would, or with no calling client when the session has none, and its result SHALL be the server command's result.

It SHALL print the result as `gband eval` prints one return value, and print nothing for `nil`. It SHALL exit with status 0 when the command returned. When the name is unknown, the command is disabled, its function raises an error, its process does not answer, or `<args>` is not JSON, it SHALL print one line to standard error holding the reason and exit with status 1, or with status 2 for `<args>` that is not JSON. A client command that raises an error SHALL also be reported in the client, as `gband.cmd.run` reports it.

#### Scenario: Run a client command
- **WHEN** `user/init.lua` registers the command `greet` whose function returns `"hi " .. args.who`, and the user runs `gband cmd greet '{"who":"you"}'`
- **THEN** standard output holds the line `hi you`
- **AND** the process exits with status 0

#### Scenario: Run a server command
- **WHEN** the agent-status plugin is installed, a window waits, and the user runs `gband cmd --on-server agent-status.next_waiting`
- **THEN** the chosen client focuses the waiting window

#### Scenario: Unknown command
- **WHEN** the user runs `gband cmd absent`
- **THEN** standard error holds one line naming `absent`
- **AND** the process exits with status 1

#### Scenario: Arguments that are not JSON
- **WHEN** the user runs `gband cmd greet '{who'`
- **THEN** the process exits with status 2 without connecting

### Requirement: Chosen client
`gband eval` and `gband cmd` SHALL accept the option `--client <n>`, which chooses the client of the session whose client number is `<n>`. Without it, the chosen client SHALL be the client of the session that most recently sent the server a key, paste or mouse message, or, when none has, the client that attached to the session last. When `<n>` names no client attached to the session, or the session has no client and `--on-server` is not given, the subcommand SHALL print one line to standard error saying so and exit with status 1.

#### Scenario: Last client typed in
- **WHEN** clients 1 and 2 are attached to the session, the user typed last in client 1, and runs `gband eval 'return 1'` from a window
- **THEN** the chunk runs in client 1

#### Scenario: Client by number
- **WHEN** clients 1 and 2 are attached to the session and the user runs `gband eval --client 2 'return 1'`
- **THEN** the chunk runs in client 2

#### Scenario: No client
- **WHEN** the session has no attached client and the user runs `gband eval 'return 1'`
- **THEN** standard error holds one line saying that the session has no client
- **AND** the process exits with status 1

### Requirement: Answer timeout
The server SHALL wait at most 5 seconds for a client to answer a control message. A client that has not answered by then SHALL count as not answering, and the server SHALL leave its later answer unused. The server SHALL apply no timeout to its own work on a control request.

#### Scenario: Stopped client
- **WHEN** client 2 of the session is stopped with SIGSTOP and the user runs `gband reload`
- **THEN** within 6 seconds standard output holds a line of `client 2`, `-` and `no answer` separated by tabs
- **AND** the process exits with status 1

### Requirement: JSON output
With `--json`, `gband reload` and `gband errors` SHALL print a JSON array that holds one object per process, in the order their text lines would take. Each object SHALL hold `process`, `"server"` or `"client"`; `client`, the client number, for a client only; and `answered`, a boolean. An object whose process answered SHALL also hold `load`, its load number. For `gband reload`, it SHALL also hold `error`, the load's error message, or `null` when the load succeeded. For `gband errors`, it SHALL also hold `errors`, an array of the error messages, oldest first. Every process the request addressed SHALL have an object, with or without errors. Error messages SHALL be kept as they are, line breaks included.

#### Scenario: Reload as JSON
- **WHEN** the server's load succeeds as load 3, client 1 answers with load 6 and no error, and the user runs `gband reload --json`
- **THEN** standard output holds `[{"process":"server","answered":true,"load":3,"error":null},{"process":"client","client":1,"answered":true,"load":6,"error":null}]` with its keys in any order

#### Scenario: Errors as JSON
- **WHEN** no process has an error and the session has client 1, and the user runs `gband errors --json`
- **THEN** standard output holds an array of two objects, each with `errors` set to `[]`

### Requirement: JSON values
A plain data value, as the plugin-bridge capability defines, SHALL be written as JSON as follows: nil as `null`; a boolean as itself; an integer and a finite float as a number; a float that is not finite as `null`; a string as a JSON string, with each byte sequence that is not UTF-8 replaced by U+FFFD; a table whose keys are exactly the integers 1 to n, for n of at least 1, as an array in key order; and any other table, an empty one included, as an object whose keys are its string keys and the decimal text of its integer keys.

A JSON value SHALL be read as a plain data value as follows: `null` as nil, a boolean as itself, a number without a fraction or exponent that fits a 64-bit integer as an integer and any other number as a float, a string as a string, an array as a table with the keys 1 to n, and an object as a table with its keys as strings.

#### Scenario: Array and object
- **WHEN** a chunk returns `{ "a", "b" }` and `{ [1] = "a", x = 2 }` to `gband eval --json`
- **THEN** standard output holds `[["a","b"],{"1":"a","x":2}]`

#### Scenario: Arguments read from JSON
- **WHEN** a command's function returns `type(args.n) .. " " .. type(args.list)` and the user runs `gband cmd <name> '{"n":1,"list":[1,2]}'`
- **THEN** standard output holds the line `number table`

### Requirement: Events subcommand
`gband events` SHALL send one events request, as the wire-protocol capability's "Requests" defines, to the server the command-line capability's "Server selection" resolves, for the session its "Session option" resolves. It SHALL need no terminal, SHALL start no server, and SHALL run inside a gband window as well as outside one. It SHALL take no argument and no option of its own. It SHALL attach no client, so it SHALL NOT count as a client of the session.

#### Scenario: Stream from a pipe
- **WHEN** a program runs `gband events` with standard input and standard output connected to pipes, and the session `default` holds window 1
- **THEN** the first line on the pipe is the snapshot naming window 1
- **AND** the process keeps running

#### Scenario: From a window
- **WHEN** an agent runs `gband events` in a window of the session `work` on the server named `feature`
- **THEN** it streams the events of `work` on the server named `feature`

#### Scenario: Not a client
- **WHEN** `gband events` streams the session `work`, no client is attached, and the user runs `gband list-sessions`
- **THEN** the line of `work` names 0 clients
- **AND** the stream holds no `ClientAttached` line for itself

#### Scenario: Extra argument
- **WHEN** the user runs `gband events extra`
- **THEN** standard error names `extra` as unexpected
- **AND** the process exits with status 2 without connecting

### Requirement: Events lines
`gband events` SHALL print to standard output one JSON object per line, each followed by a newline, and SHALL flush each line before it reads the next message. Each object SHALL hold `event`, the name of what it reports, and the fields its requirement below gives. The lines SHALL follow the order of the session event bus.

#### Scenario: One event per line
- **WHEN** `gband events` streams a session whose band 1 holds window 1, and a client opens a window in the empty band 2
- **THEN** standard output holds the line `{"event":"WindowOpened","window":2,"band":2}`, then `{"event":"BandAdded","band":3,"position":2}`, each its own line, with keys in any order

#### Scenario: Read line by line
- **WHEN** a program reads `gband events` one line at a time, and a window's state changes
- **THEN** the program reads the `WindowStateChanged` line within one second of the change, without the stream closing

### Requirement: Events field values
In `gband events` lines, a window and a band SHALL be written as their numbers, and a column, a row and a position as 0-based integers. A width SHALL be a number, as `gband.layout()` gives it. A value of window state SHALL be written as "JSON values" defines.

#### Scenario: Width as a number
- **WHEN** a column of width 1/2 in band 1 is grown while `gband events` streams
- **THEN** the stream holds a `ColumnWidthChanged` line with `width` 0.6 and `full_width` `false`

### Requirement: Events snapshot
The first line of `gband events` SHALL be a `Snapshot` holding `session`, the session's name, and `windows`: one object per window of the session's layout, each holding `window`, `band`, `floating`, a boolean, and `state`, the window's state as an object, empty when it has no key. The events that follow SHALL be exactly those applied after the snapshot.

#### Scenario: Snapshot of agent windows
- **WHEN** band 1 holds window 1 running bash and window 2 running Claude Code in state `idle`, and the user runs `gband events`
- **THEN** the first line holds `"session":"default"` and `windows` `[{"window":1,"band":1,"floating":false,"state":{}},{"window":2,"band":1,"floating":false,"state":{"agent_state":{"agent":"claude","state":"idle"}}}]`

#### Scenario: No change lost or repeated
- **WHEN** a script opens a window every 10 ms while `gband events` starts
- **THEN** every window of the session appears either in the snapshot or in exactly one later `WindowOpened` line, and never in both

### Requirement: Snapshot order
The windows of the `Snapshot` line SHALL be in layout order: bands in order, and in each band its tiled windows column by column from the left, each column from the top, then its floating windows in the band's floating list order.

#### Scenario: Floating last
- **WHEN** band 1 holds window 3 floating and a column of window 1 above window 2, and band 2 holds window 4
- **THEN** the snapshot's windows are 1, 2, 3 and 4, in that order, with `floating` `true` for window 3 only

### Requirement: Window event lines
`gband events` SHALL report the window events with these fields:

| event | fields |
|---|---|
| `WindowOpened`, `WindowClosed` | `window`, `band` |
| `WindowMoved` | `window`, `band`, `column`, `row` |
| `WindowExited` | `window`, `code`, the exit code or `null`, `signal`, the signal number or `null` |
| `WindowStateChanged` | `window`, `key`, `value`, `previous`; `null` for a missing value |

#### Scenario: Agent state change
- **WHEN** `gband events` streams a session, and window 2 running Claude Code changes from `working` to `blocked`
- **THEN** a line holds `{"event":"WindowStateChanged","window":2,"key":"agent_state","value":{"agent":"claude","state":"blocked"},"previous":{"agent":"claude","state":"working"}}` with keys in any order

#### Scenario: Agent exits
- **WHEN** Claude Code exits in window 2 while `gband events` streams the session
- **THEN** within one second a `WindowStateChanged` line names window 2, the key `agent_state`, the value `null` and the previous state

#### Scenario: Program exits
- **WHEN** window 1's program exits with status 3
- **THEN** the stream holds a `WindowExited` line with `window` 1, `code` 3 and `signal` `null`, then a `WindowClosed` line for window 1

### Requirement: Column and band event lines
`gband events` SHALL report the column and band events with these fields:

| event | fields |
|---|---|
| `ColumnMoved` | `band`, `from`, `to` |
| `ColumnWidthChanged` | `band`, `column`, `width`, `full_width` |
| `WindowHeightsChanged` | `band`, `column`, `heights`: per window, top to bottom, `{"rows":n}` or `{"weight":w}` |
| `ColumnTabsChanged` | `band`, `column`, `tabbed`, `tab_rows`, a fixed tab height or `null` |
| `BandAdded` | `band`, `position` |
| `BandRemoved` | `band` |

#### Scenario: Move a column
- **WHEN** band 1 holds columns A, B and C, and A is moved right
- **THEN** the stream holds `{"event":"ColumnMoved","band":1,"from":0,"to":1}` with keys in any order

#### Scenario: Grow a window's height
- **WHEN** the screen area is 80×24, the second column of band 1 holds P1 above P2, both automatic with weight 1, and P1's height is grown
- **THEN** the stream holds a `WindowHeightsChanged` line with `band` 1, `column` 1 and `heights` `[{"rows":14},{"weight":1}]`

### Requirement: Floating event lines
`gband events` SHALL report the floating events with these fields. `col`, `row`, `width`, `full_width` and `rows` SHALL be the box record's, as the floating-windows capability defines it:

| event | fields |
|---|---|
| `WindowFloated`, `FloatingBoxChanged` | `window`, `band`, `col`, `row`, `width`, `full_width`, `rows` |
| `WindowTiled` | `window`, `band`, `column`, `width`, `full_width` |

#### Scenario: Float a window
- **WHEN** the screen area is 80×24, the default column width is 1/2, and P2, alone in a column of band 1, is floated
- **THEN** the stream holds a `WindowFloated` line with `band` 1, `col` 20, `row` 2, `width` 0.5, `full_width` `false` and `rows` 20

### Requirement: Client and stream event lines
`gband events` SHALL report `ClientAttached` and `ClientDetached` with `client`, the client number. A stream that fell behind the bus SHALL get one `EventsMissed` line with `count`, the number of events it missed, in place of them. When the session ends, the last line SHALL be `SessionEnded`, with no other field, and the server SHALL then close the connection.

#### Scenario: Attach and detach
- **WHEN** `gband events` streams the session `work`, and a client attaches and then detaches
- **THEN** the stream holds `ClientAttached` and then `ClientDetached`, with the same `client`

#### Scenario: Slow reader
- **WHEN** a program starts `gband events`, stops reading its standard output, the session applies 5000 layout changes, and the program reads again
- **THEN** the stream holds one `EventsMissed` line with a `count` above 0
- **AND** the session applied every change without waiting for the program

#### Scenario: Session ends
- **WHEN** `gband events -s work` streams, and the user runs `gband kill-session -s work`
- **THEN** the last line is `{"event":"SessionEnded"}`
- **AND** the process exits with status 0

### Requirement: Events exit status
`gband events` SHALL exit with status 0 when the server closes the connection after the snapshot, and when its standard output is closed, printing nothing to standard error in both cases. When no server listens on the socket path, it SHALL print one line to standard error naming the path and exit with status 1. When the server hosts no session of the name, it SHALL print one line to standard error naming the session and exit with status 1.

#### Scenario: No server
- **WHEN** no server listens on `/run/user/1000/gband/default.sock` and the user runs `gband events` with `XDG_RUNTIME_DIR=/run/user/1000` and `GBAND` unset
- **THEN** standard error holds one line naming `/run/user/1000/gband/default.sock`
- **AND** the process exits with status 1

#### Scenario: No such session
- **WHEN** the server hosts only `default` and the user runs `gband events -s absent`
- **THEN** standard error holds one line naming `absent`
- **AND** the process exits with status 1

#### Scenario: Reader closes the pipe
- **WHEN** the user runs `gband events | head -n 1`
- **THEN** `head` prints the snapshot line
- **AND** `gband events` exits with status 0 at its next line, printing nothing to standard error

#### Scenario: Server stops
- **WHEN** `gband events` streams and the user runs `gband kill-server`
- **THEN** the process exits with status 0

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
