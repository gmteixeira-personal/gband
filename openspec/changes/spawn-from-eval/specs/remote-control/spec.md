## MODIFIED Requirements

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
