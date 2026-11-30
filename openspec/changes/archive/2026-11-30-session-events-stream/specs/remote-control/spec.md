## ADDED Requirements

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
