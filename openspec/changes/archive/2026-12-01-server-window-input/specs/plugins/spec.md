## MODIFIED Requirements

### Requirement: Side guard
Each process's `gband` table SHALL hold only the API of its side. Reading a field of `gband`, or of `gband.action`, that only another side provides SHALL raise an error naming the field and the side that provides it, at the line of the read. The fields only the client provides SHALL be `bind`, `unbind`, `keymap`, `keystyle`, `settings`, `ui`, `hl`, `colorscheme`, `palette`, `layout`, `view`, `band`, `win`, `bar`, `errors`, `clear_errors`, `rpc`, `notify`, `bell`, `clipboard`, `open`, `core`, and the view and client actions in `gband.action`. The fields only the server provides SHALL be `sessions` and `session`. `spawn` SHALL exist on the client and the server, as the configuration capability's "Spawn a program" and the server-runtime capability's "Server spawn" define. `window` SHALL exist on the client and the server. The server's `gband.window` SHALL hold only `send_keys` and `send_text`, as the server-runtime capability's "Server input to a window" defines, and reading any other field of it that the client's `gband.window` provides SHALL raise an error naming `gband.window.<field>` and the client, at the line of the read. Every other field the plugins, configuration, lua-events and lua-commands capabilities define SHALL exist on the client and the server, with each side's own behaviour where the server-runtime capability defines one. The test side's `gband` SHALL hold only `side`, `api_version` and `core`, whose fields are the test-side primitives the plugin-testing capability's API documentation gives: `register` and `wrap`. Reading any other field that the client or the server provides there SHALL raise an error naming the field and the sides that provide it.

#### Scenario: Client API in the server
- **WHEN** line 3 of a plugin's `server.lua` reads `gband.keymap`
- **THEN** a plugin error at that line names `gband.keymap` and the client

#### Scenario: Key style API in the server
- **WHEN** line 2 of `user/server.lua` calls `gband.keystyle.use()`
- **THEN** loading fails with an error at that line naming `gband.keystyle` and the client

#### Scenario: Settings API in the server
- **WHEN** line 2 of `user/server.lua` calls `gband.settings.theme()`
- **THEN** loading fails with an error at that line naming `gband.settings` and the client

#### Scenario: Palette in the server
- **WHEN** line 3 of a plugin's `server.lua` calls `gband.palette.get()`
- **THEN** a plugin error at that line names `gband.palette` and the client

#### Scenario: Server API in the client
- **WHEN** line 2 of `user/init.lua` calls `gband.sessions()`
- **THEN** loading fails with an error at that line naming `gband.sessions` and the server

#### Scenario: View action in the server
- **WHEN** a server handler calls `gband.action.focus_column_left()`
- **THEN** a plugin error names `focus_column_left` and the client

#### Scenario: Client API in a test file
- **WHEN** line 4 of a test file reads `gband.opt`
- **THEN** the file fails with an error at line 4 naming `gband.opt`, the client and the server

#### Scenario: Bars in the server
- **WHEN** line 2 of a plugin's `server.lua` reads `gband.bar`
- **THEN** a plugin error at that line names `gband.bar` and the client

#### Scenario: Clearing errors in the server
- **WHEN** line 4 of a plugin's `server.lua` calls `gband.clear_errors()`
- **THEN** a plugin error at that line names `gband.clear_errors` and the client

#### Scenario: Configuration directory in a test file
- **WHEN** line 2 of a test file reads `gband.config_dir`
- **THEN** the file fails with an error at line 2 naming `gband.config_dir`, the client and the server

#### Scenario: Core primitives in the server
- **WHEN** line 2 of `user/server.lua` calls `gband.core.owner()`
- **THEN** loading fails with an error at that line naming `gband.core` and the client

#### Scenario: Test primitives
- **WHEN** a test file reads `gband.core.register`
- **THEN** it is a function, and reading `gband.core.owner` there raises an error naming the client

#### Scenario: Spawn in the server
- **WHEN** line 2 of a plugin's `server.lua` reads `gband.spawn`
- **THEN** it is a function, and no plugin error is reported

#### Scenario: Window input functions in the server
- **WHEN** line 2 of `user/server.lua` reads `gband.window.send_text` and `gband.window.send_keys`
- **THEN** both are functions and loading succeeds

#### Scenario: Other window functions in the server
- **WHEN** line 3 of a plugin's `server.lua` reads `gband.window.focus`
- **THEN** a plugin error at that line names `gband.window.focus` and the client

#### Scenario: Window table in a test file
- **WHEN** line 2 of a test file reads `gband.window`
- **THEN** the file fails with an error at line 2 naming `gband.window`, the client and the server
