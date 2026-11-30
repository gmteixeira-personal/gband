## ADDED Requirements

### Requirement: Server spawn
The server's `gband.spawn` SHALL take a table holding `session`, a session name, and the optional fields `cmd`, `band`, `after`, `cwd` and `env`, read as the configuration capability's "Spawn a program" reads them. It SHALL open the window before it returns, and return the new window's number. It SHALL tell no client to focus. It SHALL be callable only in a callback.

#### Scenario: Spawn from a server command
- **WHEN** `work` holds window 1 in band 1, and a server command calls `gband.spawn({ session = "work", cmd = { "sleep", "60" } })` and returns its result
- **THEN** the command's result is 2
- **AND** every client of `work` receives a layout whose band 1 holds window 1's column and then window 2's column
- **AND** no client's focus changes

#### Scenario: Spawn at load
- **WHEN** line 3 of `user/server.lua` calls `gband.spawn({ session = "work" })` at the top level
- **THEN** loading fails with an error at `user/server.lua` line 3

#### Scenario: Missing session field
- **WHEN** a server handler calls `gband.spawn({ cmd = "fish" })`
- **THEN** the call raises an error naming `session`, and no window opens

### Requirement: Server spawn placement
Without `band`, the server's `gband.spawn` SHALL open the window in the session's first band. Without `after`, the new column SHALL become the band's last column. With `band` or `after`, it SHALL place the window as the `open_window` target does in the lua-control capability, and refuse what that target refuses. A `band` or `after` that the session does not hold SHALL be an error at the line of the call.

#### Scenario: Appended to the first band
- **WHEN** band 1 of `work` holds the columns of windows 1 and 2, window 1 is focused in every client, and a server command calls `gband.spawn({ session = "work" })`
- **THEN** band 1 holds the columns of windows 1, 2 and 3, in that order

#### Scenario: After a named window
- **WHEN** band 1 of `work` holds the columns of windows 1 and 2, and a server command calls `gband.spawn({ session = "work", after = 1 })`
- **THEN** band 1 holds the columns of windows 1, 3 and 2, in that order

#### Scenario: Absent band
- **WHEN** `work` holds band 1 and the empty band 2, and a server command calls `gband.spawn({ session = "work", band = 3 })`
- **THEN** the call raises an error naming `band`, and no window opens

### Requirement: Server spawn order
The server's `gband.spawn` SHALL open its window when it is called. Session actions that the same callback dispatched before it SHALL still be applied after the callback returns, as "Server session actions" defines, so the spawned window SHALL enter the layout before them.

#### Scenario: Spawn before a queued action
- **WHEN** band 1 of `work` holds window 1 alone, and a server command calls `gband.action.close_window({ session = "work", window = 1 })` and then `gband.spawn({ session = "work" })`
- **THEN** `gband.spawn` returns 2
- **AND** after the command returns, band 1 holds window 2 alone

### Requirement: Server spawn failure
When the window's program cannot start, or `cwd` names no directory on the server's machine, the server's `gband.spawn` SHALL raise an error holding the reason, and the layout SHALL be unchanged. When the session ends before the window opens, it SHALL raise an error naming the session.

#### Scenario: Program that cannot start
- **WHEN** a server command calls `gband.spawn({ session = "work", cmd = { "/nonexistent" } })`
- **THEN** the call raises an error naming `/nonexistent`
- **AND** the layout of `work` is unchanged

#### Scenario: Directory that does not exist
- **WHEN** a server command calls `gband.spawn({ session = "work", cwd = "/no/such/dir" })`
- **THEN** the call raises an error naming `/no/such/dir`
- **AND** the layout of `work` is unchanged

### Requirement: Spawn creates a missing session
When the server hosts no session that `session` names, the server's `gband.spawn` SHALL create that session and return the number of its first window, which SHALL run the spawned program in `cwd` with `env`. The session's working directory SHALL be `cwd`, or the server's working directory without it. Its screen area SHALL start at 80 columns by 24 rows. `band` and `after` SHALL then be an error.

#### Scenario: New session for an agent
- **WHEN** the server hosts only `default`, and a server command calls `gband.spawn({ session = "cards", cmd = { "sleep", "60" }, cwd = "/tmp" })`
- **THEN** the call returns 1
- **AND** the server hosts `default` and `cards`, and `cards` holds one window, running `sleep 60`
- **AND** `SessionCreated` runs naming `cards`

#### Scenario: Window of a new session started in its directory
- **WHEN** a server command calls `gband.spawn({ session = "cards", cmd = "pwd; sleep 5", cwd = "/tmp" })` for a session the server does not host, and a client then attaches to `cards`
- **THEN** the client shows `/tmp` in window 1

#### Scenario: Placement for a new session
- **WHEN** the server hosts no `cards`, and a server command calls `gband.spawn({ session = "cards", after = 1 })`
- **THEN** the call raises an error naming `after`, and the server hosts no `cards`

#### Scenario: New session whose program cannot start
- **WHEN** the server hosts no `cards`, and a server command calls `gband.spawn({ session = "cards", cmd = { "/nonexistent" } })`
- **THEN** the call raises an error naming `/nonexistent`, and the server hosts no `cards`
