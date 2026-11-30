# client-attach Specification

## Purpose

Defines `gband attach`: the client that connects the user's terminal to a session server, presents the window full screen from its own copy of the server's screen, sends the user's input back, and leaves the session running when it goes.

## Requirements

### Requirement: Connect to the session
`gband attach` SHALL connect to the socket path the command-line capability's server selection resolves from its own environment and options. Before it sends anything, the client SHALL read the user id of the process listening on the socket from the operating system. When that user id differs from the client's own, the client SHALL print one line to standard error naming the socket path and the listening user id, and exit with status 1 without changing the terminal. After the handshake, it SHALL ask to attach to the session `-s` names, sending its own working directory with the request. The server attaches it to that session, creating the session when it does not exist, as the session-server capability defines.

#### Scenario: Server already running
- **WHEN** a server is running and the user runs `gband attach` with the same environment and options
- **THEN** the client attaches to that server's session named `default`

#### Scenario: Attach to a named session
- **WHEN** a server hosts `default` and `work` and the user runs `gband attach -s work`
- **THEN** the client shows the windows of `work`

#### Scenario: Named server
- **WHEN** servers named `a` and `b` are running and the user runs `gband -S b attach`
- **THEN** the client attaches to the session named `default` of the server named `b`

#### Scenario: Socket owned by another user
- **WHEN** a process of another user listens on `/tmp/s.sock` and the user runs `gband attach -p /tmp/s.sock`
- **THEN** standard error names `/tmp/s.sock` and that user's id
- **AND** the process exits with status 1
- **AND** nothing is sent on the socket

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

### Requirement: Require a terminal
`gband attach` SHALL refuse to run when its standard input or standard output is not a terminal. It SHALL print one line to standard error saying so, and exit with status 1 without connecting or starting a server.

#### Scenario: Output redirected
- **WHEN** the user runs `gband attach > out.txt`
- **THEN** standard error says that `gband attach` needs a terminal
- **AND** the process exits with status 1
- **AND** no server is started

### Requirement: Version handshake
The client SHALL complete the wire protocol's handshake, and receive the server's info, before it changes the terminal. When the server speaks a different protocol version, a debug build of the client SHALL replace the server as the "Server from a different build" requirement defines, when that requirement allows it. Otherwise the client SHALL print one line to standard error naming both versions and the `gband kill-server` command that stops the running server, carrying the `-r` option and the selection option the client was given, and exit with status 1. The terminal SHALL be left as it was. In this capability, a debug build is one compiled with debug assertions, as cargo's default `dev` profile does, and a release build is any other.

#### Scenario: Incompatible server, debug build
- **WHEN** a server speaking protocol version 2 is running from the client's executable path and a debug-build client speaking version 1 attaches
- **THEN** the version 2 server and its shell are stopped
- **AND** the client attaches to a new version 1 server

#### Scenario: Incompatible server, release build
- **WHEN** a server speaking protocol version 2 is running and a release-build client speaking version 1 attaches
- **THEN** standard error names versions 1 and 2 and `gband kill-server`
- **AND** the client exits with status 1
- **AND** the terminal is not left in raw mode or the alternate screen

#### Scenario: Incompatible named server
- **WHEN** a server named `feature` speaks another protocol version and a release-build client runs `gband -S feature attach`
- **THEN** standard error names `gband -S feature kill-server`

#### Scenario: Incompatible remote server
- **WHEN** the server on `u@h` speaks another protocol version and the user runs `gband -r u@h -S feature`
- **THEN** standard error names `gband -r u@h -S feature kill-server`
- **AND** the remote server keeps running

### Requirement: Server from a different build
The client SHALL compare the executable identity in the server's info with the identity of its own executable, as the wire protocol defines it. When they differ, it SHALL record a warning in the client log naming the server's process id. A client attached through the SSH transport SHALL skip the comparison, record nothing, replace no server and print no note, because the server's identity names a file on another machine.

A debug build SHALL replace the server only when the server's process runs from the same executable path as the client, which is the case after a rebuild of that executable. It SHALL read that path from the operating system, using the process id in the server's pid record. A server from any other path, or whose path cannot be read, SHALL be treated as a release build treats it. This keeps a client built in one worktree from stopping a server built in another.

To replace the server, the client SHALL, before it changes the terminal, send detach and close the connection, stop the server as `gband kill-server` does for the same socket path, start a new server from its own executable as the "Start a server when none is running" requirement defines, and attach to that one. A client SHALL replace a server at most once per invocation. When the server it reaches after replacing still differs, the client SHALL continue as a release build does. When the old server does not stop within 5 seconds, the client SHALL print one line to standard error naming its process id, and exit with status 1.

A release build, and a debug build that does not replace, SHALL attach to the server unchanged and, after printing the line that "Leaving the client" defines, print to standard error: `gband: the server runs a different gband build; stop it with <command> and attach again`, where `<command>` is `gband kill-server` carrying the selection option the client was given.

#### Scenario: Debug build after a rebuild
- **WHEN** a server started from a debug build is running, the user runs `cargo build`, which replaces the executable, and runs `gband attach` from the new build
- **THEN** the old server and its shell are stopped
- **AND** the client attaches to a new server whose info carries the client's own executable identity

#### Scenario: Debug build, same executable
- **WHEN** a debug-build client attaches to a server started from the same unchanged executable
- **THEN** the client attaches to that server and its shell keeps running

#### Scenario: Debug build from another worktree
- **WHEN** a server started from `/w/a/target/debug/gband` is running and a debug-build client from `/w/b/target/debug/gband` attaches to it
- **THEN** the client attaches to that server and its shell keeps running
- **AND** after the user detaches, standard error holds the different-build note

#### Scenario: Release build after an upgrade
- **WHEN** a server started from a release build is running and the user replaces the executable and runs `gband attach`
- **THEN** the client attaches to the running server and its shell
- **AND** after the user detaches, standard error holds `gband: the server runs a different gband build; stop it with gband kill-server and attach again` after `[detached]`

#### Scenario: Note names the selected server
- **WHEN** a release-build client run as `gband -S feature attach` reaches a server from a different build and the user detaches
- **THEN** standard error holds `gband: the server runs a different gband build; stop it with gband -S feature kill-server and attach again`

#### Scenario: Server does not stop
- **WHEN** a debug-build client must replace a server that is still running 5 seconds after being told to stop
- **THEN** the client prints one line to standard error naming that server's process id
- **AND** it exits with status 1 without changing the terminal

#### Scenario: Remote server
- **WHEN** a client attaches with `-r u@h` to a server whose executable identity differs from the client's, and the user detaches
- **THEN** the server and its shell keep running
- **AND** standard error holds no different-build note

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

### Requirement: Key bindings
The client SHALL take its key tables, its modes and its prefix key from the configuration, as the configuration capability defines them. The client SHALL keep one active key table, which SHALL be `root` outside a key sequence and outside a mode. While `root` is active, a key bound in `root` SHALL run its binding, and the prefix key SHALL make `prefix` the active table. The client SHALL send neither to the server. Any other key while `root` is active SHALL go to the focused plugin window when there is one, as the plugin-windows capability defines, and SHALL otherwise be sent to the focused window, or, while multi mode is on, to every window of the viewed band, as the multi-mode capability defines.

While a table that is not a mode is active, the next key SHALL end the sequence: a key bound in that table SHALL run its binding, and any other key SHALL be discarded together with the keys that began the sequence. When the sequence ends, the active table SHALL become the table its binding entered with `gband.keymap.enter`, or `root` when it entered none.

While a mode is active, a key bound in it SHALL run its binding, and any other key SHALL be discarded. Neither SHALL be sent to the server, to the focused window or to a plugin window. The mode SHALL stay active after each key, until a binding enters another table with `gband.keymap.enter`, which then becomes active. Entering `root` ends the mode, and the keys that follow go to the focused plugin window or window again. This is interactive mode.

A binding run while `root` is active MAY also enter a table, which then becomes active. Entering a table other than `root` that has no binding SHALL be an error raised by `gband.keymap.enter`. When `prefix` holds no binding, the prefix key SHALL be handled like any other key. A reload SHALL make `root` the active table.

`gband.keymap.current_table()` SHALL return the name of the active table, and `root` while the configuration loads. Each change of the active table SHALL emit `KeyTableChanged`, as the lua-events capability defines, naming the new and the previous table. A key after which the same mode stays active SHALL emit none.

With no configuration file, the bindings SHALL be those the default configuration makes. They SHALL follow the key style that the key-style capability's `gband.keystyle.use()` selects: the saved key style, or the modal key style when none is saved.

With the modal key style, the bindings SHALL be: Ctrl+Space as the prefix, no binding in `root`, `prefix` declared a mode with the label `navigation`, and these bindings in `prefix`, in this order. A binding SHALL keep navigation mode active unless its row says it returns to interactive mode. A binding whose row gives a description is a Lua function with that description, and every other binding is bound to the action its row names:

| key in navigation mode | Lua binding | action | kind | description of a function |
|---|---|---|---|---|
| `h` | `prefix h` | focus the column to the left | view | |
| `l` | `prefix l` | focus the column to the right | view | |
| `j` | `prefix j` | focus the window below | view | |
| `k` | `prefix k` | focus the window above | view | |
| `u` | `prefix u` | view the band below | view | |
| `i` | `prefix i` | view the band above | view | |
| `a` | `prefix a` | enter agents mode, as the jump-modes capability defines | — | `agents mode` |
| `b` | `prefix b` | enter bands mode, as the jump-modes capability defines | — | `bands mode` |
| `c` | `prefix c` | center the focused column, or the focused floating window | view | |
| `n` | `prefix n` | open a window right of the focused window's column, then return to interactive mode when the `I on new` setting is on, as the settings capability defines | session | `open a window` |
| `q` | `prefix q` | close the focused floating plugin window when one is focused, otherwise the focused window | session | |
| `[` | `prefix [` | consume or expel the focused window to the left | session | |
| `]` | `prefix ]` | consume or expel the focused window to the right | session | |
| `r` | `prefix r` | cycle the width of the focused window's column | session | |
| `f` | `prefix f` | toggle full width of the focused window's column | session | |
| `w` | `prefix w` | toggle tabbed display of the focused window's column, as the tabbed-columns capability defines | session | |
| `-` | `prefix -` | shrink the width of the focused window's column | session | |
| `=` | `prefix =` | grow the width of the focused window's column | session | |
| `_` | `prefix _` | shrink the height of the focused window | session | |
| `+` | `prefix +` | grow the height of the focused window | session | |
| `R` | `prefix R` | reset the height of the focused window | session | |
| `v` | `prefix v` | float or tile the focused window | session | |
| `V` | `prefix V` | switch focus between floating and tiled windows | view | |
| Ctrl+H | `prefix ctrl+h` | move the focused window's column, or its floating box, to the left | session | |
| Ctrl+L | `prefix ctrl+l` | move the focused window's column, or its floating box, to the right | session | |
| Ctrl+J | `prefix ctrl+j` | move the focused window, or its floating box, down | session | |
| Ctrl+K | `prefix ctrl+k` | move the focused window, or its floating box, up | session | |
| Ctrl+Left | `prefix ctrl+left` | move the focused window's column, or its floating box, to the left | session | |
| Ctrl+Right | `prefix ctrl+right` | move the focused window's column, or its floating box, to the right | session | |
| Ctrl+Down | `prefix ctrl+down` | move the focused window, or its floating box, down | session | |
| Ctrl+Up | `prefix ctrl+up` | move the focused window, or its floating box, up | session | |
| `?` | `prefix ?` | open the key list, as the key-list capability defines, which returns to interactive mode | client | |
| `:` | `prefix :` | open the Lua prompt, as the lua-prompt capability defines, which returns to interactive mode | client | |
| `N` | `prefix N` | rename the focused window, as the window-names capability's "Rename prompt" defines, which returns to interactive mode | client | |
| `s` | `prefix s` | open the settings window, as the settings capability defines, which returns to interactive mode | client | `settings` |
| `!` | `prefix !` | reload the configuration, as the configuration capability's "Forced reload" defines, which returns to interactive mode | client | |
| `m` | `prefix m` | toggle multi mode, as the multi-mode capability defines, then return to interactive mode | client | `multi mode` |
| `e` | `prefix e` | open the error list when `gband.action` holds `errors.open`, as the error-list capability defines, which returns to interactive mode; do nothing otherwise | client | `list the errors` |
| `E` | `prefix E` | clear the errors when `gband.action` holds `errors.clear`, as the error-list capability defines; do nothing otherwise | client | `clear the errors` |
| `p` | `prefix p` | paste an image from the clipboard | client | |
| `D` | `prefix D` | detach | client | |
| Escape | `prefix escape` | return to interactive mode | — | `interactive mode` |
| Enter | `prefix enter` | return to interactive mode | — | `interactive mode` |
| Left | `prefix left` | focus the column to the left | view | |
| Right | `prefix right` | focus the column to the right | view | |
| Down | `prefix down` | focus the window below | view | |
| Up | `prefix up` | focus the window above | view | |
| Ctrl+Space | `prefix prefix` | send the prefix key to the focused window, or to every window of the viewed band while multi mode is on, then return to interactive mode | client | `send the prefix key` |
| any other key | — | discard the key; navigation mode stays active | — | |

With the direct key style, the bindings SHALL be: Ctrl+Space as the prefix, no binding in `root`, `navigation` declared a mode with the label `navigation`, and in `prefix` every row of the table above except Escape and Enter, in the same order, with Space in their place bound to a Lua function with the description `navigation mode` that makes `navigation` active. `n` SHALL be bound to open window, `m` to toggle multi mode and Ctrl+Space to send the prefix key, each to the action itself, with that action's description. Every other row SHALL be bound as with the modal key style. Each key after the prefix key SHALL end the key sequence, as in any table that is not a mode, so `root` is active again after it. Any other key, Escape and Enter included, SHALL be discarded together with the prefix key. In `navigation`, the direct key style SHALL make every row of the table above, in the same order, bound as with the modal key style, so the prefix key then Space enters navigation mode and every key in it behaves as in the modal key style's navigation mode.

With the modal and the direct key styles, the client SHALL also hold the `agents` and `bands` modes, as the jump-modes capability's "Jump mode tables" defines. `a` and `b` in `prefix`, and with the direct key style also in `navigation`, SHALL enter them, so `agents` or `bands` is active after the key, and navigation mode is not.

With the floating key style, the bindings SHALL be: Ctrl+Space as the prefix, no key binding in `root`, no mode, and in `prefix` the bindings that the floating-key-style capability's "Floating bindings" gives, in its order. The floating preset's handler of `KeyTableChanged` SHALL make `root` active again as soon as the prefix key makes `prefix` active, and SHALL open the window list, as that capability's "Leader" defines. The keys that follow SHALL therefore reach the window list, and a key bound in `prefix` SHALL run from the window list as its "Window list" defines.

A binding to an action SHALL dispatch it. A binding to a Lua function SHALL run the function, as the configuration capability defines. A view action SHALL change this client's view as the layout-view capability defines, and SHALL send nothing to the server, except `center_column` on the floating layer, which sends the placing the layout-view capability defines. A session action SHALL be sent to the server as an action naming the focused window, resolved as the actions capability defines, except close window while a floating plugin window is focused, which closes that floating plugin window in the client. Open window SHALL name the viewed band and the tiled window this client focused most recently there, or no window when there is none. Any other session action, and sending the prefix key while multi mode is off, SHALL do nothing when no window is focused, except close window while a floating plugin window is focused. A character key SHALL match a binding by its character, Ctrl and Alt, so a `D` matches whether or not the terminal reports Shift with it.

Where a scenario of this requirement names no key style, the modal key style is saved.

#### Scenario: Detach
- **WHEN** the user presses Ctrl+Space then Shift+D
- **THEN** the client detaches

#### Scenario: Lowercase d does not detach
- **WHEN** the user presses Ctrl+Space then `d`
- **THEN** the client stays attached, nothing is sent to the window, and navigation mode stays active

#### Scenario: Literal Ctrl+Space
- **WHEN** the user runs `cat -v`, presses Ctrl+Space twice, then presses Enter
- **THEN** the focused window receives `\x00` once
- **AND** `cat -v` prints `^@` on a line of its own

#### Scenario: Literal Ctrl+A
- **WHEN** no `user/init.lua` exists and the user presses Ctrl+A at a bash prompt with text typed
- **THEN** the focused window receives `\x01`
- **AND** bash moves the cursor to the start of the line

#### Scenario: Unbound key after the prefix
- **WHEN** the user presses Ctrl+Space, `x`, then `l` with the first of two columns focused
- **THEN** nothing is sent to either window
- **AND** the second column is focused

#### Scenario: Repeated focus moves
- **WHEN** the viewed band holds four columns with the first focused, and the user presses Ctrl+Space, `l`, `l`, `l`
- **THEN** the fourth column is focused and no window receives a key
- **AND** the sidebar shows `N` on row 0

#### Scenario: Repeated resize
- **WHEN** the client's 80×24 terminal sets the screen area, the only window sits in a column of width 1/2, and the user presses Ctrl+Space, `=`, `=`, then Escape, waits, and runs `tput cols`
- **THEN** the column's width is 7/10 and the tile is 56 columns wide
- **AND** the window prints `54`, so the keys after Escape reached it

#### Scenario: Arrow keys move focus
- **WHEN** the second of two columns is focused and the user presses Ctrl+Space then Left
- **THEN** the first column is focused and no window receives a key

#### Scenario: Focus back to the left
- **WHEN** the user presses Ctrl+Space, `h`, Escape, then types `echo left` and Enter, after opening a second window
- **THEN** `left` appears in the first tile only
- **AND** the focused window receives no Escape

#### Scenario: Enter returns to interactive mode
- **WHEN** the user presses Ctrl+Space then Enter with one window open
- **THEN** no window opens and the focused window receives nothing
- **AND** `root` is the active table

#### Scenario: Open a window
- **WHEN** `user/interactive_on_new.lua` holds `return true`, no `user/init.lua` exists, one window is focused, and the user presses Ctrl+Space then `n`
- **THEN** a second tile with a shell prompt appears right of the first
- **AND** the new window is focused and `root` is active, so `echo $GBAND_WINDOW` runs in it

#### Scenario: Open a window and stay in navigation mode
- **WHEN** neither `user/interactive_on_new.lua` nor `user/init.lua` exists, one window is focused, and the user presses Ctrl+Space, `n`, then `h`
- **THEN** a second tile with a shell prompt appears right of the first and is focused after `n`
- **AND** row 0 of the sidebar shows `N` after `n`, and `h` focuses the first window without reaching either window

#### Scenario: Close the focused window
- **WHEN** two windows are open with the second focused and the user presses Ctrl+Space then `q`
- **THEN** the second tile disappears and the first window is focused
- **AND** navigation mode stays active

#### Scenario: Another band
- **WHEN** the user presses Ctrl+Space, `u`, `n`, then `i`
- **THEN** the client shows the first band with its original window focused
- **AND** the second band holds the new window

#### Scenario: Grow the column
- **WHEN** the client's 80×24 terminal sets the screen area, the only window sits in a column of width 1/2, and the user presses Ctrl+Space, `=`, then Escape, waits, and runs `tput cols`
- **THEN** the tile is 48 columns wide
- **AND** the window prints `46`

#### Scenario: Grow the window's height
- **WHEN** the client's 80×24 terminal sets the screen area, a column holds two windows with automatic heights with the top one focused, and the user presses Ctrl+Space then `+`
- **THEN** the top tile is 14 rows high and the bottom tile is 10 rows high

#### Scenario: Center the column
- **WHEN** the client's terminal is 80 columns wide, the client has no bar, the only window sits in a column 40 cells wide at strip position 0, and the user presses Ctrl+Space then `c`
- **THEN** the tile is drawn from the terminal's column 20
- **AND** the 20 columns left of it are drawn empty

#### Scenario: Direct binding acts without the prefix
- **WHEN** `user/init.lua` binds `alt+h` to `gband.action.focus_column_left`, the second of two windows is focused, and the user presses Alt+H
- **THEN** the first window is focused
- **AND** neither window receives the key

#### Scenario: Unbound Alt key reaches the window
- **WHEN** `user/init.lua` binds `alt+h` and the user presses Alt+X
- **THEN** the focused window receives `\x1bx`

#### Scenario: Another prefix key
- **WHEN** `user/init.lua` is a copy of `defaults/init.lua` that then sets `prefix` to `"ctrl+b"`, and the user presses Ctrl+B, `q`, then Escape with two windows open
- **THEN** the focused window closes
- **AND** pressing Ctrl+Space then sends `\x00` to the focused window

#### Scenario: No prefix binding left
- **WHEN** `user/init.lua` makes no prefix binding and the user presses Ctrl+Space then `h`
- **THEN** the focused window receives `\x00` and then `h`

#### Scenario: Prefix table that is not a mode
- **WHEN** `user/init.lua` binds `prefix h` to `gband.action.focus_column_left` and declares no mode, and the user presses Ctrl+Space, `h`, then `h` with the second of two columns focused
- **THEN** the first column is focused
- **AND** the second `h` reaches the focused window

#### Scenario: Direct key style
- **WHEN** the direct key style is saved, no `user/init.lua` exists, the first of three columns is focused, and the user presses Ctrl+Space, `l`, then `l`
- **THEN** the second column is focused
- **AND** the focused window receives the second `l`

#### Scenario: Open a window with the direct key style
- **WHEN** the direct key style is saved, no `user/init.lua` exists, one window is focused, and the user presses Ctrl+Space then `n`
- **THEN** a second tile with a shell prompt appears right of the first
- **AND** the new window is focused and `root` is active

#### Scenario: Direct key style ignores the setting
- **WHEN** the direct key style is saved, `user/interactive_on_new.lua` holds `return false`, no `user/init.lua` exists, one window is focused, and the user presses Ctrl+Space then `n`
- **THEN** the new window is focused and `root` is active

#### Scenario: Enter after the prefix with the direct key style
- **WHEN** the direct key style is saved, no `user/init.lua` exists, one window is open, and the user presses Ctrl+Space then Enter
- **THEN** no window opens and the focused window receives nothing
- **AND** `root` is the active table

#### Scenario: Navigation mode with the direct key style
- **WHEN** the direct key style is saved, no `user/init.lua` exists, the first of three columns is focused, and the user presses Ctrl+Space, Space, `l`, then `l`
- **THEN** the third column is focused, no window receives a key, and navigation mode stays active

#### Scenario: Open a window from direct navigation mode
- **WHEN** the direct key style is saved, no `user/init.lua` exists, no `user/interactive_on_new.lua` exists, one window is focused, and the user presses Ctrl+Space, Space, then `n`
- **THEN** a second window opens right of the first and is focused
- **AND** navigation mode stays active

#### Scenario: Multi mode from direct navigation mode
- **WHEN** the direct key style is saved, no `user/init.lua` exists, the viewed band holds two shell windows, and the user presses Ctrl+Space, Space, `m`, then types `echo hi` and Enter
- **THEN** `root` is active and both windows print `hi`

#### Scenario: Named key table
- **WHEN** `user/init.lua` binds `h` and `l` in the table `move`, and binds `prefix m` to a function that calls `gband.keymap.enter("move")`, and the user presses Ctrl+Space, `m`, then `l`, with the first of two columns focused
- **THEN** the second column is focused
- **AND** a further `l` reaches the focused window

#### Scenario: Unbound key in a named table
- **WHEN** the user enters the table `move` and presses `x`
- **THEN** nothing is sent to the window and `root` is active again

#### Scenario: A user mode
- **WHEN** `user/init.lua` declares `resize` a mode, binds `=` in it to `gband.action.grow_column_width` and `escape` to a function that calls `gband.keymap.enter("root")`, binds `alt+r` in `root` to a function that calls `gband.keymap.enter("resize")`, and the user presses Alt+R, `=`, `=`, Escape, then `x`
- **THEN** the focused column grew twice
- **AND** only `x` reaches the focused window

#### Scenario: Key table change events
- **WHEN** a `KeyTableChanged` handler records each payload and the user presses Ctrl+Space, `h`, `l`, then Escape
- **THEN** the handler records `prefix` with previous `root`, then `root` with previous `prefix`, and nothing else

#### Scenario: Current table
- **WHEN** a binding in `prefix` calls `gband.keymap.current_table()`
- **THEN** it returns `prefix`

#### Scenario: Unbound key goes to the focused plugin window
- **WHEN** a floating plugin window with `keys = { j = fn }` is focused and the user presses `j`
- **THEN** `fn` runs and the focused window receives nothing

#### Scenario: Navigation mode before the plugin window
- **WHEN** the default configuration is in use, a floating plugin window with `keys = { x = fn }` is focused, and the user presses Ctrl+Space then `x`
- **THEN** `fn` does not run, nothing reaches the focused window, and navigation mode stays active

#### Scenario: Root binding before the plugin window
- **WHEN** `user/init.lua` binds `alt+h` in `root` to `gband.action.focus_column_left`, a floating plugin window binding `alt+h` in its `keys` is focused, and the user presses Alt+H
- **THEN** the root binding runs and the floating plugin window's function does not

#### Scenario: Prefix q closes the focused floating plugin window
- **WHEN** two windows are open, a floating plugin window is focused, and the user presses Ctrl+Space then `q`
- **THEN** the floating plugin window closes and both tiles stay

#### Scenario: Prefix q closes a floating plugin window on the empty band
- **WHEN** the viewed band holds no window, a floating plugin window is focused, and the user presses Ctrl+Space then `q`
- **THEN** the floating plugin window closes

#### Scenario: Open the key list
- **WHEN** no `user/init.lua` exists and the user presses Ctrl+Space then `?`
- **THEN** a floating plugin window titled `navigation keys` lists the prefix bindings and has focus
- **AND** `root` is active, so a following Down moves the list's cursor line

#### Scenario: Open the Lua prompt
- **WHEN** no `user/init.lua` exists and the user presses Ctrl+Space then `:`
- **THEN** a floating plugin window titled `lua` shows `:` and has focus
- **AND** `root` is active, so a following `j` is typed into the prompt and does not focus the window below

#### Scenario: Rename the focused window
- **WHEN** no `user/init.lua` exists and the user presses Ctrl+Space then Shift+N
- **THEN** a floating plugin window titled `rename` has focus
- **AND** `root` is active, so a following `j` is typed into the prompt and does not focus the window below

#### Scenario: Rename with the direct key style
- **WHEN** the direct key style is saved, no `user/init.lua` exists, and the user presses Ctrl+Space then Shift+N
- **THEN** a floating plugin window titled `rename` has focus and `root` is active

#### Scenario: Open the settings window
- **WHEN** no `user/init.lua` exists and the user presses Ctrl+Space then `s`
- **THEN** a floating plugin window titled `settings` has focus
- **AND** `root` is active, so a following `j` moves the window's cursor line and does not focus the window below

#### Scenario: Settings with the direct key style
- **WHEN** the direct key style is saved, no `user/init.lua` exists, and the user presses Ctrl+Space then `s`
- **THEN** the settings window is open and focused

#### Scenario: Reload the configuration
- **WHEN** no `user/init.lua` exists, a plugin's `client.lua` is rewritten from drawing `old` to drawing `new`, and the user presses Ctrl+Space then `!`
- **THEN** the client draws `new`
- **AND** `root` is active

#### Scenario: Reload with the direct key style
- **WHEN** the direct key style is saved, no `user/init.lua` exists, a plugin's `client.lua` is rewritten from drawing `old` to drawing `new`, and the user presses Ctrl+Space then `!`
- **THEN** the client draws `new`

#### Scenario: Multi mode from navigation mode
- **WHEN** no `user/init.lua` exists, the viewed band holds two shell windows, and the user presses Ctrl+Space then `m`, and types `echo hi` and Enter
- **THEN** `root` is active and both windows print `hi`
- **AND** after Ctrl+Space, `m`, `echo solo` and Enter, only the focused window prints `solo`

#### Scenario: Multi mode with the direct key style
- **WHEN** the direct key style is saved, no `user/init.lua` exists, the viewed band holds two shell windows, and the user presses Ctrl+Space then `m`, and types `echo hi` and Enter
- **THEN** both windows print `hi`
- **AND** `gband.keymap.list("prefix")` holds `m` bound to the action `toggle_multi`

#### Scenario: Paste image binding
- **WHEN** the default configuration is in use and `gband.keymap.list("prefix")` is read
- **THEN** it holds `p` bound to the action `paste_image`

#### Scenario: Paste image binding with the direct key style
- **WHEN** the direct key style is saved, no `user/init.lua` exists, and `gband.keymap.list("prefix")` is read
- **THEN** it holds `p` bound to the action `paste_image`

#### Scenario: Tabs from navigation mode
- **WHEN** no `user/init.lua` exists, the client's 80×24 terminal sets the screen area, the client has no bar, a column of width 1/2 holds two windows with automatic heights with the top one focused, and the user presses Ctrl+Space then `w`
- **THEN** the column is tabbed, the top window's tile is 40×24 and the bottom window is not drawn
- **AND** navigation mode stays active, and after `w` again both tiles are 12 rows high

#### Scenario: Tabs with the direct key style
- **WHEN** the direct key style is saved, no `user/init.lua` exists, and the user presses Ctrl+Space then `w`
- **THEN** the focused window's column is tabbed and `root` is active
- **AND** `gband.keymap.list("prefix")` holds `w` bound to the action `toggle_column_tabbed`

#### Scenario: Reset height keeps its key
- **WHEN** no `user/init.lua` exists, the focused window has a fixed height, and the user presses Ctrl+Space then Shift+R
- **THEN** the focused window's height is automatic again and no configuration loads

#### Scenario: Colon reaches the focused window
- **WHEN** no `user/init.lua` exists, `root` is active, and the user types `:`
- **THEN** the focused window receives `:` and no prompt opens

#### Scenario: Float the focused window
- **WHEN** the client's 80×24 terminal sets the screen area, the client has no bar, the only window sits in a column of width 1/2, and the user presses Ctrl+Space then `v`
- **THEN** the window is drawn in a box spanning columns 20 to 59 and rows 2 to 21, and stays focused

#### Scenario: Switch to the tiled layer and back
- **WHEN** two windows are open, the second floats and is focused, and the user presses Ctrl+Space, `V`, Escape, then types `echo tiled` and Enter
- **THEN** `tiled` appears in the first window only
- **AND** pressing Ctrl+Space then `V` again focuses the floating window

#### Scenario: Move a column with Ctrl+H and Ctrl+Right
- **WHEN** the viewed band holds columns A and B with B focused, and the user presses Ctrl+Space then Ctrl+H
- **THEN** the band holds B and A, in that order, and B stays focused, and neither window receives a key
- **AND** pressing Ctrl+Right next, still in navigation mode, restores A and B

#### Scenario: Move a window with Ctrl+J
- **WHEN** a column holds P1 above P2 with P1 focused, and the user presses Ctrl+Space then Ctrl+J
- **THEN** the column holds P2 above P1, and P1 stays focused

#### Scenario: Move a floating window
- **WHEN** the client's 80×24 terminal sets the screen area, the client has no bar, a floating window is focused with its box starting at column 20, and the user presses Ctrl+Space then Ctrl+L
- **THEN** the box is drawn from column 28

#### Scenario: Floating key style
- **WHEN** the floating key style is saved, no `user/init.lua` exists, and the user presses Ctrl+Space
- **THEN** `gband.keymap.label("prefix")` returns `prefix`, the window list is open and focused, and `root` is active
- **AND** a following Escape closes the window list, and `echo hi` and Enter then print `hi` in the focused window

#### Scenario: Prefix binding from the window list
- **WHEN** the floating key style is saved, no `user/init.lua` exists, and the user presses Ctrl+Space then Shift+D
- **THEN** the client detaches

#### Scenario: Reload from the window list
- **WHEN** the floating key style is saved, no `user/init.lua` exists, a plugin's `client.lua` is rewritten from drawing `old` to drawing `new`, and the user presses Ctrl+Space then `!`
- **THEN** the window list is closed and the client draws `new`

#### Scenario: Agents mode from navigation mode
- **WHEN** the modal key style is in use and the user presses Ctrl+Space then `a`
- **THEN** `agents` is the active table and row 0 of the sidebar shows `A`

#### Scenario: Bands mode with the direct style
- **WHEN** the direct key style is in use and the user presses Ctrl+Space then `b`
- **THEN** `bands` is the active table, so a following `2` views the second band

#### Scenario: List the errors from navigation mode
- **WHEN** the default configuration is in use with the modal key style, the client reports one error, and the user presses Ctrl+Space then `e`
- **THEN** a focused floating plugin window titled `errors  c clear` lists the error
- **AND** `root` is active, so the next key reaches the error list

#### Scenario: Clear the errors from navigation mode
- **WHEN** the default configuration is in use with the modal key style, the sidebar shows its error marker, and the user presses Ctrl+Space then `E`
- **THEN** `gband.errors()` returns an empty list and the sidebar's error marker row is blank
- **AND** navigation mode stays active

#### Scenario: Error keys with the direct style
- **WHEN** the default configuration is in use with the direct key style, the client reports one error, and the user presses Ctrl+Space then `E`, then Ctrl+Space then `e`
- **THEN** the error list opens holding no text, so it shows `no errors`

#### Scenario: Error keys without the error list plugin
- **WHEN** `user/init.lua` calls only `gband.keystyle.use("modal")`, and the user presses Ctrl+Space, `e`, then `E`
- **THEN** no plugin window opens, nothing reaches the focused window, and navigation mode stays active

### Requirement: Report shown windows
The client SHALL send the server a shown message naming its shown windows, as the layout-view capability defines them, once it has received the first layout after attaching. It SHALL send a new shown message whenever its shown windows change, whether a layout, a focus message, a view action or a change of its terminal's size changed them. It SHALL NOT send a shown message that names the same windows as the last one it sent.

#### Scenario: Shown after attach
- **WHEN** a client with an 80×24 terminal attaches to a session whose first band holds three columns of width 1/2
- **THEN** the client's first shown message names the windows of the first two columns

#### Scenario: Shown follows the camera
- **WHEN** that client then focuses the third column
- **THEN** it sends a shown message naming the windows of the second and third columns

#### Scenario: No repeated report
- **WHEN** the client focuses the window below within a column whose windows are all shown
- **THEN** it sends no shown message

### Requirement: Default mouse bindings
With no configuration file, every key style SHALL make mouse bindings, in addition to the key bindings that "Key bindings" defines for each style. "No binding in `root`" and "no key binding in `root`" there SHALL apply to keys only. Every mouse event that no binding takes in interactive mode SHALL take the mouse capability's defaults.

Every key style SHALL bind these mouse names in `root`, in this order, each to the action its row names:

| mouse name | Lua binding | action | kind |
|---|---|---|---|
| `mod+leftmouse` | `mod+leftmouse` | move the window with the mouse, or slide the band or switch bands from empty ribbon | client |
| `mod+rightmouse` | `mod+rightmouse` | resize the window with the mouse | client |
| `mod+middlemouse` | `mod+middlemouse` | slide the band or switch bands with the mouse | client |
| `mod+wheeldown` | `mod+wheeldown` | view the band below | view |
| `mod+wheelup` | `mod+wheelup` | view the band above | view |

`mod` stands for the modifiers that the `mouse_mod` option names, Alt by default, as the configuration capability defines.

The floating key style SHALL then bind `leftmouse` and `rightmouse` in `root`, as the floating-key-style capability's "Floating bindings" defines. It SHALL bind no mouse name in `prefix`, because its `prefix` table is active only until its leader handler runs.

The modal and direct key styles SHALL also bind these mouse names in `prefix`, after its key bindings, in this order, each to the action its row names:

| mouse name after the prefix | Lua binding | action | kind |
|---|---|---|---|
| `leftmouse` | `prefix leftmouse` | move the window with the mouse, or slide the band or switch bands from empty ribbon | client |
| `rightmouse` | `prefix rightmouse` | resize the window with the mouse | client |
| `middlemouse` | `prefix middlemouse` | slide the band or switch bands with the mouse | client |
| `mod+leftmouse` | `prefix mod+leftmouse` | move the window with the mouse, or slide the band or switch bands from empty ribbon | client |
| `mod+rightmouse` | `prefix mod+rightmouse` | resize the window with the mouse | client |
| `mod+middlemouse` | `prefix mod+middlemouse` | slide the band or switch bands with the mouse | client |
| `mod+wheeldown` | `prefix mod+wheeldown` | view the band below | view |
| `mod+wheelup` | `prefix mod+wheelup` | view the band above | view |
| any other press | — | discard the press | — |

With the modal key style, each of these keeps navigation mode active, and a discarded press leaves it active. With the direct key style, each ends the key sequence, as any key after the prefix key does, and so does a discarded press. An unbound wheel step goes to its target in every style and leaves the active table unchanged, as the mouse capability defines.

#### Scenario: Drag a floating window in navigation mode
- **WHEN** the default configuration is in use, navigation mode is active, and the user drags a floating window 6 cells right with the left button
- **THEN** the floating window's box moves 6 cells right and navigation mode stays active

#### Scenario: Wheel in navigation mode reaches the program
- **WHEN** the default configuration is in use, two bands hold windows, the first is viewed, navigation mode is active, and the user turns the wheel down over `htop` with mouse reporting
- **THEN** `htop` receives the wheel step, the first band is still viewed, and navigation mode stays active

#### Scenario: Left drag on a tile in interactive mode selects
- **WHEN** the default configuration is in use, interactive mode is active, and the user drags across a shell window with the left button
- **THEN** no window moves and the dragged text is selected

#### Scenario: Middle drag up switches bands in navigation mode
- **WHEN** the default configuration is in use, two bands hold windows, the first is viewed, navigation mode is active, and the user drags with the middle button from the bottom row to the top row and releases
- **THEN** the second band is viewed and navigation mode stays active

#### Scenario: Alt drag moves a window in interactive mode
- **WHEN** the default configuration is in use with any key style, interactive mode is active, and the user drags a floating window 6 cells right with the left button and Alt held
- **THEN** the floating window's box moves 6 cells right and interactive mode stays active

#### Scenario: Alt drag in navigation mode
- **WHEN** the default configuration is in use with the modal key style, navigation mode is active, and the user drags a floating window 6 cells right with the left button and Alt held
- **THEN** the floating window's box moves 6 cells right and navigation mode stays active

#### Scenario: Alt wheel switches bands
- **WHEN** the default configuration is in use with any key style, interactive mode is active, two bands hold windows, the first is viewed, and the user turns the wheel down with Alt held over `htop` with mouse reporting
- **THEN** the second band is viewed and `htop` receives nothing

#### Scenario: Drag after the prefix with the direct key style
- **WHEN** the direct key style is saved, no `user/init.lua` exists, and the user presses Ctrl+Space and then drags a floating window 6 cells right with the left button
- **THEN** the floating window's box moves 6 cells right
- **AND** `root` is active after the press, so the keys that follow reach the focused window

#### Scenario: Other press after the prefix with the direct key style
- **WHEN** the direct key style is saved, no `user/init.lua` exists, and the user presses Ctrl+Space, clicks with the left button and Ctrl held on an unfocused window, then types `x`
- **THEN** focus does not change, and the focused window receives `x`

#### Scenario: Plain left drag on a title bar with the floating key style
- **WHEN** the floating key style is saved, no `user/init.lua` exists, and the user drags a floating window by its top border 6 cells right with the left button and no modifier
- **THEN** the floating window's box moves 6 cells right and `root` stays active

#### Scenario: No mouse binding after the prefix with the floating key style
- **WHEN** the floating key style is saved, no `user/init.lua` exists, and `gband.keymap.list("prefix")` is read
- **THEN** it holds no mouse name

### Requirement: Input to the server
The client SHALL send each key press and repeat that the key bindings do not consume to the server as a key naming the focused window, each paste as a paste naming the focused window, or, while multi mode is on, each such key and paste once to every window of the viewed band, as the multi-mode capability defines, and each change of its reported size, as "Ribbon area beside the bars" defines it, as a resize carrying the reported size. While a plugin window is focused, the plugin-windows capability SHALL take the keys and the pastes instead, whether or not a window is focused. Otherwise, with multi mode off, keys and pastes SHALL be dropped while no window is focused. Keys the input-encoding capability cannot represent SHALL be dropped. On attach, the client SHALL send its reported size as the terminal size its hello carries, as the wire-protocol capability defines the hello. Its bars SHALL already be placed for that report, as the configuration loaded before the handshake adds them.

#### Scenario: Typing runs a command
- **WHEN** the user types `echo hi` and Enter
- **THEN** the focused window prints `hi`

#### Scenario: Typing reaches only the focused window
- **WHEN** two windows are open with the second focused and the user types `echo hi` and Enter
- **THEN** the second window prints `hi`
- **AND** the first window's screen is unchanged

#### Scenario: Resize reaches the program
- **WHEN** the client has no bar, the only window sits in a column of width 1/2, the user resizes the terminal to 70 columns and runs `tput cols`
- **THEN** the window prints `33`

#### Scenario: Resize beside the sidebar
- **WHEN** the sidebar is a left bar 1 column wide, the only window sits in a column of width 1/2, the user resizes the terminal to 71 columns and runs `tput cols`
- **THEN** the client reports the size 70×24 and the window prints `33`

#### Scenario: First report beside the sidebar
- **WHEN** the default configuration is in use and the user runs `gband attach -s fresh` in an 80×24 terminal, creating the session
- **THEN** the client's hello carries the size 79×24
- **AND** the session's first window starts with a PTY of 24 columns by 22 rows

#### Scenario: Height beside the sidebar
- **WHEN** the client's terminal is 80×24, the sidebar is a left bar 1 column wide, and the only window runs `tput lines`
- **THEN** the window prints `22`

#### Scenario: Typing into a focused floating plugin window
- **WHEN** a floating plugin window is focused and the user types `ls`
- **THEN** nothing is sent to the server

#### Scenario: Paste into a focused floating plugin window
- **WHEN** a floating plugin window without `on_input` is focused and the user pastes `hello`
- **THEN** the paste is discarded and nothing is sent to the server

#### Scenario: Paste into a plugin window that takes text
- **WHEN** a floating plugin window whose `on_input` records its arguments is focused and the user pastes `hello`
- **THEN** `on_input` runs with `hello` and nothing is sent to the server

#### Scenario: Paste on a band with no window
- **WHEN** the viewed band holds no window, a floating plugin window whose `on_input` records its arguments is focused, and the user pastes `hi`
- **THEN** `on_input` runs with `hi`

### Requirement: Ribbon area beside the bars
The client's ribbon area SHALL be the cells of its terminal that its bars leave, as the bars capability places them: the terminal's full height, from the first column the left bars leave to the last column the right bars leave. The client's reported size SHALL be the ribbon area's size, so the session's screen area, while this client sets it, is the space its bars leave. Wherever the layout-view and animations capabilities speak of the client's terminal, its size, its top row or its first column, they SHALL mean the ribbon area, its size, its top row and its first column. The client's view SHALL use the ribbon area as its viewport, so the camera, the shown windows and the drawn bands follow the ribbon area, not the terminal. Tiles SHALL keep the sizes the layout gives them for the session's screen area, so a tile measured for another client's screen area MAY be wider or narrower than this client's ribbon area.

The reported size SHALL change when the terminal changes size and when the bars change the ribbon area's size. Every change of the reported size SHALL be reported to the server, as "Input to the server" defines, and the client's drawn state SHALL snap, as the animations capability defines for a terminal resize. A change of the ribbon area that keeps its size SHALL be handled as the bars capability defines, and SHALL NOT be reported.

#### Scenario: Default sidebar
- **WHEN** the client's terminal is 80×24 and the default configuration is in use
- **THEN** the client reports the size 79×24
- **AND** column 0 shows the sidebar and the ribbon area spans columns 1 to 79

#### Scenario: Sidebar off
- **WHEN** the client's terminal is 80×24 and the client has no bar
- **THEN** the client reports the size 80×24 and the ribbon area is the whole terminal

#### Scenario: Full width beside the sidebar
- **WHEN** the client's terminal is 80×24, the default configuration is in use, the client sets the screen area, and the user toggles full width on the only window's column
- **THEN** the tile is 79 columns wide, drawn on screen columns 1 to 79, with its right border on column 79
- **AND** `tput cols` in the window prints `77`

#### Scenario: Turning the sidebar off
- **WHEN** the client's terminal is 80×24, the client sets the screen area, the sidebar is a left bar 1 column wide, the only window sits in a column of width 1/2, and the user removes the setup of `gband.sidebar` from `user/init.lua`
- **THEN** after the reload the client reports the size 80×24 once, the ribbon area is the whole terminal, and the window's tile is 40×24
- **AND** `tput cols` in the window prints `38`

#### Scenario: Moving the sidebar
- **WHEN** the sidebar is a left bar 1 column wide and the user sets it up with `gband.plugin("gband.sidebar", { side = "right" })` in `user/init.lua`
- **THEN** after the reload the client reports no resize
- **AND** on an 80×24 terminal the ribbon is drawn from column 0 to column 78, and the sidebar on column 79

#### Scenario: Ribbon right of a left bar
- **WHEN** the client's terminal is 80×24, the client sets the screen area, its only bar is a left bar of size 20, and the viewed band holds one column of width 1/2
- **THEN** the client reports 60×24
- **AND** the tile is 30 columns wide and is drawn on screen columns 20 to 49

#### Scenario: Another client's wider area
- **WHEN** this client has an 80×24 terminal and a left bar of size 20, a second client with an 80×24 terminal and no bar attaches after it, and the viewed band holds one column with full width on
- **THEN** this client draws the 80-column tile from screen column 20, cut after column 79

### Requirement: Ribbon presentation
After the handshake, the client SHALL take the terminal full screen in raw mode with bracketed paste enabled. It SHALL keep its own grid of every window, as the wire-protocol capability defines, and its own view, as the layout-view capability defines. It SHALL draw only the viewed band, except during a band switch, when it SHALL draw the bands the animations capability places on screen. It SHALL draw the ribbon in the ribbon area and each shown bar where the bars capability places it. It SHALL draw the viewed band's floating windows over the tiles, in its stacking order, with the window it peeks on top, as the floating-windows capability defines, and SHALL NOT draw a floating window it has minimized, unless it peeks that window. It SHALL draw the floating plugin windows it opened over the floating windows, as the plugin-windows capability defines. While the configuration capability shows a configuration error and the sidebar's error marker, as the sidebar capability defines, is not drawn, the client SHALL draw that error over the ribbon area's bottom row, after the tiles, the floating windows and the floating plugin windows.

Each window SHALL be drawn in its tile, as the layout capability's tile geometry gives it for the screen area in the latest layout. A tile SHALL be drawn at its strip position less the viewed band's camera position, counted from the ribbon area's left column, from the ribbon area's top row. While an animation runs, the tile's position and size, the camera and the band's top row SHALL be the drawn values the animations capability defines. At rest they equal the values above. Each tile SHALL show a one-cell border around the window's grid, which is drawn from its top-left corner. The border SHALL be drawn with the client's tile border options, as the borders capability defines. The focused window's border SHALL be drawn in a style distinct from the other borders.

Each floating window that the client has not minimized, and the floating window it peeks, as the floating-windows capability defines, SHALL be drawn in its box, as the floating-windows capability places it for the screen area in the latest layout, from the ribbon area's top-left cell, whatever the camera. Its box SHALL show a one-cell border drawn with the client's floating border options, as the borders capability defines, in the style of a tile's border and in the focused style when it is the focused window, and its grid SHALL be drawn, cut and blanked inside the border as a tile's is. A box that crosses the ribbon area's edge SHALL be cut there, as a tile is.

A window's grid MAY differ in size from its tile's interior while the server has not yet resized the window. The border SHALL still follow the tile, at its drawn size while an animation runs. A grid larger than the interior SHALL be cut at the interior's right and bottom edges, and interior cells the grid does not cover SHALL be blank.

A tile that crosses the ribbon area's left, right, top or bottom edge SHALL be cut at that edge, and the part of the tile inside the ribbon area SHALL be drawn unchanged, except where a floating window, a floating plugin window or a configuration error covers it. No tile SHALL be resized to fit the ribbon area. A tile wholly outside the ribbon area SHALL NOT be drawn, no tile SHALL be drawn over a bar, and cells of the ribbon area that no tile, floating window, floating plugin window or configuration error covers SHALL be blank.

The terminal's cursor SHALL sit where the focused window's cursor is. It SHALL be hidden when the focused window hides its cursor, when that cell lies outside the ribbon area or outside the interior of the focused window's tile or box, when a floating window drawn over the focused window covers that cell, when no window is focused, while a floating plugin window is focused, or while the animations capability hides it during motion.

#### Scenario: Two columns side by side
- **WHEN** the client's 80×24 terminal sets the screen area, the client has no bar, and the viewed band holds two columns of width 1/2 with the second focused
- **THEN** the first tile fills screen columns 0 to 39 and the second fills 40 to 79, each with a border
- **AND** only the second tile's border has the focused style
- **AND** the cursor sits in the second tile

#### Scenario: Column clipped at the left edge
- **WHEN** the client's 80×24 terminal sets the screen area, the client has no bar, the viewed band holds two columns of width 2/3, and the client focuses the second
- **THEN** the second tile fills screen columns 27 to 79
- **AND** screen columns 0 to 26 show the rightmost 27 columns of the first tile, without its left border

#### Scenario: Tile larger than the terminal
- **WHEN** the screen area is 120×40 because of another client, this client's terminal is 100×30, the client has no bar, and the viewed band holds one column of width 1/2
- **THEN** this client draws the top 30 rows of the 60-column tile
- **AND** the tile's bottom border is not drawn

#### Scenario: Tile taller than the ribbon area
- **WHEN** the screen area is 120×40 because of another client, this client's terminal is 100×30, the sidebar is a left bar 1 column wide, and the viewed band holds one column of width 1/2
- **THEN** this client draws the top 30 rows of the 60-column tile on screen columns 1 to 60
- **AND** column 0 shows the sidebar

#### Scenario: Ribbon beside the sidebar
- **WHEN** the client's terminal is 80×24, the client sets the screen area, the sidebar is a left bar 1 column wide, and the viewed band holds two columns of width 1/2 with the first focused
- **THEN** the screen area is 79×24, the first tile spans screen columns 1 to 39 and the second spans 40 to 78, both whole, and column 0 shows the sidebar

#### Scenario: Empty band
- **WHEN** the client views an empty band
- **THEN** the ribbon area is blank and the cursor is hidden

#### Scenario: Grid smaller than its tile
- **WHEN** a window's tile is 50×30 and its grid is still 38×22
- **THEN** the border is drawn around the 50×30 tile
- **AND** the grid fills the top-left 38×22 cells of the interior, and the rest of the interior is blank

#### Scenario: Grid larger than its tile
- **WHEN** a window's tile is 40×24 and its grid is still 48×28
- **THEN** the interior shows the grid's top-left 38×22 cells
- **AND** the border is drawn unbroken around the 40×24 tile

#### Scenario: Mid-scroll frame
- **WHEN** the client has no bar, the camera is drawn at 20 while it scrolls toward 40, and the viewed band holds three columns of 40 cells
- **THEN** the second tile fills screen columns 20 to 59
- **AND** the cursor is hidden

#### Scenario: Configuration error over the ribbon
- **WHEN** the client's 40×6 terminal sets the screen area, the client has no bar, the viewed band holds one column of width 1/2, and the client shows a configuration error
- **THEN** the bottom row shows the error, cut at the terminal's width
- **AND** the rows above it show the tile unchanged

#### Scenario: Floating plugin window over two tiles
- **WHEN** the client's 80×24 terminal sets the screen area, the client has no bar, the viewed band holds two columns of width 1/2, and a floating plugin window with a border spans columns 20 to 59 and rows 6 to 16
- **THEN** those cells show the floating plugin window, and the tiles show around it
- **AND** the cursor is hidden while the floating plugin window is focused

#### Scenario: Error banner over a floating plugin window
- **WHEN** the client has no bar, a floating plugin window covers the ribbon area's bottom row, and the client shows a configuration error
- **THEN** the bottom row shows the error

#### Scenario: Floating window over two tiles
- **WHEN** the client's 80×24 terminal sets the screen area, the client has no bar, the viewed band holds two columns of width 1/2 and a floating window whose box spans columns 20 to 59 and rows 6 to 17
- **THEN** those cells show the floating window with its border, and the tiles show around it

#### Scenario: Floating window ignores the camera
- **WHEN** the client has no bar, the floating window's box starts at column 20, and the camera scrolls from 0 to 40
- **THEN** the box is still drawn from screen column 20

#### Scenario: Floating plugin window over a floating window
- **WHEN** a floating plugin window the client opened and a floating window cover the same cell
- **THEN** that cell shows the floating plugin window

#### Scenario: Cursor under a floating window
- **WHEN** a tiled window is focused and its cursor sits in a cell that a floating window covers
- **THEN** the cursor is hidden

#### Scenario: Minimized floating window over two tiles
- **WHEN** the viewed band holds two columns of width 1/2 and a floating window whose box covers both, and the client has minimized that window
- **THEN** the client draws the two tiles and no part of the box

#### Scenario: Peeked minimized floating window over two tiles
- **WHEN** the client's 80×24 terminal sets the screen area, the client has no bar, the viewed band holds two columns of width 1/2 and a floating window whose box spans columns 20 to 59 and rows 6 to 17, and the client has minimized that window and peeks it
- **THEN** those cells show the floating window with its border in the focused style, and the tiles show around it

### Requirement: Attach to a remote host
`gband attach` given `-r <destination>`, as the command-line capability's "Remote host option" defines, SHALL connect through the SSH transport the transport capability defines, and SHALL otherwise behave as this capability defines for a local attach, with these differences:

- It SHALL NOT apply "Refuse to nest", because the local `GBAND` variable names a server on this machine.
- It SHALL NOT start a server itself. The remote relay starts one when none is running, as the transport capability's "Relay subcommand" defines.
- It SHALL send an empty working directory with its attach request, so that a session the server creates takes the server's working directory, as the session-server capability's "Attach creates a missing session" defines.
- Its key bindings, modes, plugins, settings and client configuration SHALL be loaded from the local configuration, as for a local attach.

"Require a terminal" SHALL be checked before ssh starts, so `gband -r u@h > out.txt` starts no ssh.

#### Scenario: Remote attach from a gband window
- **WHEN** the user runs `gband -r u@h` in a window of the local default server
- **THEN** the client attaches to the session named `default` on `u@h`

#### Scenario: Remote session starts in the login directory
- **WHEN** no server runs on `u@h`, whose login directory is `/home/u`, and the user runs `gband -r u@h` in `/home/local/repo`
- **THEN** `pwd` in the window prints `/home/u`

#### Scenario: New remote session on a running server
- **WHEN** a server started in `/home/u` runs on `u@h` and the user runs `gband -r u@h -s work` in `/home/local/repo`
- **THEN** `pwd` in the window of `work` prints `/home/u`

#### Scenario: Local bindings over ssh
- **WHEN** the local `user/init.lua` binds `alt+h` to `gband.action.focus_column_left` and the user runs `gband -r u@h`, opens a second window and presses Alt+H
- **THEN** the first window is focused
- **AND** neither window receives the key

#### Scenario: Remote attach without a terminal
- **WHEN** the user runs `gband -r u@h > out.txt`
- **THEN** standard error says that `gband attach` needs a terminal
- **AND** the process exits with status 1
- **AND** ssh is not run

### Requirement: Report the focused window
The client SHALL send the server a focus message naming the window it focuses, or naming no window when it focuses none, once it has received the first layout after attaching. It SHALL send a new focus message whenever its focused window changes, whether a layout, a focus message from the server, a view action or a peek changed it. It SHALL NOT send a focus message that names the same window as the last one it sent. The server SHALL keep the window each client last reported, and SHALL forget it when the client detaches.

#### Scenario: Focus after attach
- **WHEN** a client attaches to a session whose first band holds windows 1 and 2, and it focuses window 1
- **THEN** its first focus message names window 1

#### Scenario: Focus follows a move
- **WHEN** that client then focuses the column of window 2
- **THEN** it sends a focus message naming window 2

#### Scenario: No repeated report
- **WHEN** a layout arrives that leaves the client's focused window unchanged
- **THEN** it sends no focus message

#### Scenario: Empty band
- **WHEN** the client views the empty last band
- **THEN** it sends a focus message naming no window

### Requirement: Whole frames
Every time the client draws the terminal, it SHALL write the frame as one synchronized update: `\e[?2026h` first, `\e[?2026l` last, and every byte of the frame between them. The first bytes after `\e[?2026h` SHALL hide the cursor with `\e[?25l`, before any cell is written or the cursor is moved. The cursor SHALL then stay hidden until the frame's last cell is written, and SHALL be shown, when the ribbon presentation shows it, only from the frame's final cursor position.

When writing a frame fails after `\e[?2026h` was written, the client SHALL still try to write `\e[?2026l` before it reports the failure.

A terminal that does not support mode 2026 ignores both markers and still receives the frame and the cursor hidden while cells are written.

#### Scenario: Frame between the markers
- **WHEN** the client draws a frame in which a window's output changed three cells and the focused window's cursor is shown
- **THEN** the bytes written for that frame start with `\e[?2026h\e[?25l` and end with `\e[?2026l`
- **AND** no `\e[?2026l` appears before the frame's last byte

#### Scenario: Cursor hidden while cells are written
- **WHEN** the client draws a frame that changes cells on rows 2 and 10 and places the cursor on row 5
- **THEN** no `\e[?25h` appears among the frame's bytes before the last changed cell's bytes
- **AND** the terminal's cursor ends shown on row 5

#### Scenario: Cursor stays hidden
- **WHEN** the client draws a frame while a floating plugin window is focused
- **THEN** the frame's bytes hold `\e[?25l` and no `\e[?25h`

#### Scenario: Failed frame still ends
- **WHEN** writing a frame fails after the begin marker and some cells were written
- **THEN** the client writes `\e[?2026l` before it returns the error
