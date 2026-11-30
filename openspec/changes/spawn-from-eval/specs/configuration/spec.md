## MODIFIED Requirements

### Requirement: Spawn a program
`gband.spawn` SHALL take a table whose optional `cmd` field is a string or a list of strings, and whose optional `band` and `after` fields name a band and a window as the `open_window` target does in the lua-control capability. Called inside a binding function, it SHALL dispatch open window naming the program to run: a string as a command line the user's shell runs, a list as the program and its arguments, and no `cmd` as the user's shell. With neither `band` nor `after`, open window SHALL be resolved as the actions capability defines. With either, it SHALL name the band and the window to open after as that target does. A `cmd` of any other type, an empty list, a `band` or `after` that the target would refuse, or any other field SHALL be an error.

The table MAY also hold `cwd`, a string holding an absolute path, and `env`, a table whose keys are variable names and whose values are strings. Open window SHALL then name that working directory and those variables, and the window's program SHALL start as the session-server capability's "Window program" defines for them. A `cwd` that is not a string, is empty or is a relative path SHALL be an error. An `env` that is not a table, a key that is not a non-empty string or holds `=` or a NUL byte, or a value that is not a string or holds a NUL byte SHALL be an error. In the client, `gband.spawn` SHALL return nothing.

#### Scenario: Spawn a command line
- **WHEN** `init.lua` binds `alt+n` to `function() gband.spawn({ cmd = "fish" }) end` and the user presses Alt+N
- **THEN** a new window opens right of the focused window's column, running `fish`, and is focused

#### Scenario: Spawn an argument list
- **WHEN** a binding function calls `gband.spawn({ cmd = { "htop", "-d", "10" } })`
- **THEN** a new window runs `htop` with the arguments `-d` and `10`

#### Scenario: Spawn after a named window
- **WHEN** band 1 holds columns with windows 1 and 2, window 2 is focused, and a binding function calls `gband.spawn({ cmd = "fish", after = 1 })`
- **THEN** band 1 holds window 1's column, a new column running `fish`, and window 2's column, in that order

#### Scenario: Unknown field
- **WHEN** a binding function calls `gband.spawn({ cmd = "fish", width = 1/2 })`
- **THEN** the call raises an error naming `width`

#### Scenario: Spawn in a directory with variables
- **WHEN** a binding function calls `gband.spawn({ cmd = "pwd; echo $CARD; sleep 5", cwd = "/tmp", env = { CARD = "a1" } })`
- **THEN** a new window prints `/tmp` and then `a1`

#### Scenario: Relative directory
- **WHEN** a binding function calls `gband.spawn({ cmd = "fish", cwd = "src" })`
- **THEN** the call raises an error naming `cwd`, and no window opens

#### Scenario: Variable value that is not a string
- **WHEN** a binding function calls `gband.spawn({ cmd = "fish", env = { CARD = 1 } })`
- **THEN** the call raises an error naming `env` and `CARD`, and no window opens
