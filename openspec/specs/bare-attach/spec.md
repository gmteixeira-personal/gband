# bare-attach Specification

## Purpose
Defines `gband attach --bare`: a client that draws one window of a session over the whole terminal and passes it every key, so an external program, such as a browser terminal, can show one window's screen and nothing else.

## Requirements

### Requirement: Bare options
`gband attach` SHALL accept `--bare` and `--window <n>`. `--bare` SHALL make the client a bare client, as this capability defines. `--window <n>` SHALL name the window the bare client shows by its number. `--window` without `--bare`, or a value that is not a positive integer, SHALL be an invalid invocation, as the command-line capability defines one.

#### Scenario: Window without bare
- **WHEN** the user runs `gband attach --window 2`
- **THEN** standard error holds the usage
- **AND** the process exits with status 2

#### Scenario: Window zero
- **WHEN** the user runs `gband attach --bare --window 0`
- **THEN** the process exits with status 2

### Requirement: Bare client resolves its window
A bare client SHALL send a bare attach request naming its session and the window `--window` names, or no window. Without `--window`, the server SHALL pick the window the session's chosen client last reported focusing, as remote-control's "Chosen client" and client-attach's "Report the focused window" define. With no attached client, or a chosen client that focuses none, it SHALL pick the top window of the first band's first column.

#### Scenario: Named window
- **WHEN** session `work` holds windows 1, 2 and 3 and the user runs `gband attach --bare -s work --window 2`
- **THEN** the client shows window 2

#### Scenario: Focused window of the chosen client
- **WHEN** one client is attached and focuses window 3, and the user runs `gband attach --bare`
- **THEN** the bare client shows window 3

#### Scenario: No client attached
- **WHEN** no client is attached to a session whose first band's first column holds windows 4 and 5, and the user runs `gband attach --bare`
- **THEN** the bare client shows window 4

### Requirement: Bare client refusals
A bare client SHALL start no server and create no session. When no server listens on the socket path, the session does not exist, the window is not in the session's layout, or the window runs no program, the client SHALL print one line to standard error naming the socket path, the session or the window, and exit with status 1 without changing the terminal.

#### Scenario: No server
- **WHEN** no server listens on the default socket path and the user runs `gband attach --bare`
- **THEN** standard error names the socket path
- **AND** the process exits with status 1 and no server is started

#### Scenario: No session
- **WHEN** the server hosts only `default` and the user runs `gband attach --bare -s work`
- **THEN** standard error names session `work`
- **AND** the process exits with status 1 and the server still hosts only `default`

#### Scenario: No window
- **WHEN** session `default` holds windows 1 and 2 and the user runs `gband attach --bare --window 9`
- **THEN** standard error names window 9 and session `default`
- **AND** the process exits with status 1

#### Scenario: Drawn window
- **WHEN** window 6 is the drawn window of a plugin window and the user runs `gband attach --bare --window 6`
- **THEN** standard error says that window 6 runs no program
- **AND** the process exits with status 1

### Requirement: Bare drawing
A bare client SHALL draw its window's grid from the terminal's top-left cell, with no bar, ribbon, border, title, banner or other window. Cells outside the grid SHALL be blank. It SHALL show the cursor where the window's grid shows it. It SHALL load no Lua configuration, so no colorscheme, palette, highlight or plugin applies to the cells. It SHALL write each frame as client-attach's "Whole frames" defines.

#### Scenario: Whole terminal
- **WHEN** a bare client with a 100×30 terminal shows a window running `printf 'top'; tput cup 29 0; printf 'end'`
- **THEN** row 0 of the terminal starts with `top` and row 29 starts with `end`
- **AND** no cell holds a border character

#### Scenario: No sidebar
- **WHEN** the default configuration is in use and a bare client shows window 1
- **THEN** column 0 shows window 1's first column and no sidebar

### Requirement: Bare input
A bare client SHALL send every key the terminal sends to its window as a key, every paste as a paste, and every mouse event as a mouse event at the same cell of the window. The prefix key and keys bound in any configuration SHALL go to the window too. It SHALL send no shown or focus message and no session action. Focus reports from the terminal SHALL be dropped.

#### Scenario: Prefix key reaches the window
- **WHEN** a bare client shows a window running `cat -v` and the user presses Ctrl+Space then `d`
- **THEN** the window prints `^@d`
- **AND** the bare client keeps running

#### Scenario: Ctrl+C reaches the program
- **WHEN** a bare client shows a window running `sleep 100` and the user presses Ctrl+C
- **THEN** `sleep` ends and the shell prompt returns in the window

#### Scenario: Mouse at the same cell
- **WHEN** a bare client shows a window whose program asked for SGR mouse reporting, and the user clicks the left button at column 10, row 4 of the terminal
- **THEN** the program receives a left press at column 11, row 5, 1-based

### Requirement: Bare terminal size
A bare client SHALL send its whole terminal's size in its hello and send a resize each time the terminal changes size. The server SHALL give the shown window that size, as session-server's "Window resizes" defines. A bare client SHALL NOT change the session's screen area.

#### Scenario: Window takes the terminal size
- **WHEN** a full client's 80×24 terminal shows window 1 in a column of width 1/2, a bare client with a 120×40 terminal shows window 1, and the user runs `tput cols; tput lines` in it
- **THEN** the window prints `120` and `40`
- **AND** the session's screen area stays the full client's reported size

#### Scenario: Bare resize
- **WHEN** a bare client shows window 1 and its terminal changes to 100×30
- **THEN** once the session settles, window 1's PTY is 100 columns by 30 rows

#### Scenario: Tile size after the bare client leaves
- **WHEN** a full client with an 80×24 terminal and no bar shows window 1 in a column of width 1/2, and the only bare client of window 1 exits
- **THEN** once the session settles, window 1's PTY is 38 columns by 22 rows

### Requirement: Bare client ends with its window
When its window leaves the session's layout, or the session ends, the server SHALL send the bare client exited, and the bare client SHALL leave the terminal as client-attach's "Leaving the client" defines, print `[exited]` and exit with status 0. Closing the bare client SHALL leave the window and its program running.

#### Scenario: Program exits
- **WHEN** a bare client shows window 2 of a session holding windows 1 and 2, and the program in window 2 exits
- **THEN** the bare client prints `[exited]` and exits with status 0
- **AND** window 1 keeps running

#### Scenario: Terminal closes
- **WHEN** a bare client shows window 2 and its terminal is closed
- **THEN** window 2's program keeps running

### Requirement: Bare client over ssh
`gband attach --bare` given `-r <destination>` SHALL connect through the SSH transport, as client-attach's "Attach to a remote host" defines, with the remote relay run with `--no-start`. `--window` and `-s` SHALL apply on the remote server. The refusals of "Bare client refusals" SHALL hold, with the remote socket path.

#### Scenario: Remote bare window
- **WHEN** session `default` on `u@h` holds windows 1 and 2 and the user runs `gband -r u@h attach --bare --window 2`
- **THEN** the client shows window 2 of that session

#### Scenario: Remote bare without a server
- **WHEN** no server runs on `u@h` and the user runs `gband -r u@h attach --bare`
- **THEN** the process exits with status 1
- **AND** no server is started on `u@h`

### Requirement: Bare clients are not session clients
Wherever another capability speaks of the clients attached to a session, it SHALL mean the clients that sent an attach request. A bare client SHALL NOT count in list-sessions, be a chosen client, receive a control message, events, window state or names, or emit a client attached or detached event. It SHALL count as focusing its window for agent-state's "Done until seen", and its keys, pastes and mouse events SHALL count as input sent to the window.

#### Scenario: Not counted
- **WHEN** one client and one bare client are attached to `default` and the user runs `gband list-sessions`
- **THEN** the line for `default` names 1 client

#### Scenario: Not chosen
- **WHEN** only a bare client is attached to `default` and the user runs `gband eval 'return 1'`
- **THEN** standard error says that session `default` has no client
- **AND** the process exits with status 1

#### Scenario: Bare client clears done
- **WHEN** window 2's agent state is `done` and a bare client attaches showing window 2
- **THEN** window 2's state becomes `idle`

#### Scenario: Agent finishes in a bare window
- **WHEN** a bare client shows window 2 and Claude Code in window 2 finishes its turn and shows its prompt
- **THEN** window 2's state is `idle`
