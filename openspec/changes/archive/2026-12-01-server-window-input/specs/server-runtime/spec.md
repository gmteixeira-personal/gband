## ADDED Requirements

### Requirement: Server input to a window
The server's `gband.window.send_keys(window, keys)` and `gband.window.send_text(window, text)` SHALL take the arguments their client forms take, as the lua-control capability's "Input to a named window" defines, and send the keys to the window numbered `window` of the session the remote-control capability's "Eval subcommand" passes to the chunk. The server SHALL encode them as it encodes keys a client sends. Each SHALL return nothing.

#### Scenario: Type a command with no client attached
- **WHEN** window 1 of `work` runs a shell, no client is attached to `work`, and a program runs `gband eval --on-server -s work 'gband.window.send_text(1, "echo hi\n")'`
- **THEN** the process exits with status 0 and prints nothing
- **AND** window 1 prints `hi`

#### Scenario: Send a named key
- **WHEN** window 1 of `work` runs `sleep 100`, and a program runs `gband eval --on-server -s work 'gband.window.send_keys(1, "ctrl+c")'`
- **THEN** `sleep` stops and window 1 shows a prompt

#### Scenario: Send a list of keys
- **WHEN** a program runs `gband eval --on-server -s work 'gband.window.send_keys(1, { "escape", "enter" })'`
- **THEN** window 1's program receives Escape and then Enter

### Requirement: Server input only in an eval
The server's `gband.window.send_keys` and `gband.window.send_text` SHALL be callable only in a chunk that `gband eval --on-server` runs. A call anywhere else in the server, a server command or handler included, SHALL raise an error naming the function, at the line of the call.

#### Scenario: Called from a server command
- **WHEN** line 4 of `user/server.lua` registers a server command whose function calls `gband.window.send_text(1, "x")`, and a client runs that command
- **THEN** the command fails with an error naming `gband.window.send_text`
- **AND** no window receives a key

#### Scenario: Called at load
- **WHEN** line 2 of `user/server.lua` calls `gband.window.send_keys(1, "enter")` at the top level
- **THEN** loading fails with an error at `user/server.lua` line 2

### Requirement: Server input order
The server's `gband.window.send_keys` and `gband.window.send_text` SHALL send their keys when they are called, before they return, in the order of the calls. Session actions the same chunk dispatched before them SHALL still be applied after the chunk returns, as "Server session actions" defines. A window that the same chunk opened with `gband.spawn` SHALL receive keys sent after the spawn.

#### Scenario: Type into a spawned window
- **WHEN** a program runs `gband eval --on-server -s work 'local w = gband.spawn({ cmd = "cat" }); gband.window.send_text(w, "ok\n"); return w'` and `work` holds window 1
- **THEN** standard output holds the line `2`
- **AND** window 2 shows `ok`

#### Scenario: Two calls in order
- **WHEN** a chunk calls `gband.window.send_text(1, "a")` and then `gband.window.send_keys(1, "enter")`
- **THEN** window 1's program receives `a` and then Enter

### Requirement: Server input errors
A window number the session does not hold SHALL raise an error naming the window and the session. A session the server does not host SHALL raise an error naming the session. An invalid key name, a text holding a control character other than line feed, carriage return and tab, or an argument of the wrong type SHALL raise the error the client form raises. On any error, no key SHALL reach any window.

#### Scenario: Absent window
- **WHEN** `work` holds windows 1 and 2, and a program runs `gband eval --on-server -s work 'gband.window.send_text(5, "x")'`
- **THEN** standard error holds one line naming window 5 and `work`
- **AND** the process exits with status 1

#### Scenario: Absent session
- **WHEN** the server hosts only `default`, and a program runs `gband eval --on-server -s cards 'gband.window.send_keys(1, "enter")'`
- **THEN** standard error holds one line naming `cards`
- **AND** the process exits with status 1
- **AND** the server still hosts only `default`

#### Scenario: Invalid key name
- **WHEN** a program runs `gband eval --on-server -s work 'gband.window.send_keys(1, { "enter", "nokey" })'`
- **THEN** the process exits with status 1 with an error naming `nokey`
- **AND** window 1 receives no key

### Requirement: Server input is no client's input
Keys the server's `gband.window.send_keys` and `gband.window.send_text` send SHALL NOT run a `WindowInput` handler, and SHALL NOT change a window's agent state from `done` to `idle`, as a client's key does in the agent-state capability's "Done until seen".

#### Scenario: No input event
- **WHEN** a server handler for `WindowInput` is registered, and a program runs `gband eval --on-server -s work 'gband.window.send_text(1, "x")'`
- **THEN** the handler does not run

#### Scenario: Done window stays done
- **WHEN** window 1 of `work` is in the agent state `done`, no client is attached, and a program runs `gband eval --on-server -s work 'gband.window.send_text(1, "x")'`
- **THEN** window 1 stays `done` until its screen state changes
