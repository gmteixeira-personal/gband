## MODIFIED Requirements

### Requirement: Window program
On creating a session, the server SHALL open that session's first window. Every window other than a drawn window SHALL run, in its own new PTY, the program its open window action names, or the user's shell when the action names none and for the first window. The first window of a session that the server-runtime capability's "Spawn creates a missing session" creates SHALL instead run the program, in the working directory and with the variables, that the spawn names. The user's shell SHALL be `$SHELL` when it is set, otherwise the user's login shell. A program named as a command line SHALL run as the user's shell with the arguments `-c` and that command line. A program named as an argument list SHALL run as that list. The program SHALL start in the working directory its open window action names, or in its session's working directory when the action names none. Its environment SHALL be the server's without `GBAND_TEST_SOCKET` or `GBAND_PANE`, with the variables its open window action names set over it, and then with `TERM=xterm-256color`, `COLORTERM=truecolor`, `GBAND` set to the socket path, `GBAND_SESSION` set to the session's name and `GBAND_WINDOW` set to the window's identifier in decimal. The PTY's initial size SHALL be the terminal size the layout gives the window for its session's current screen area.

When the working directory an open window action names is not a directory on the server's machine, the program SHALL NOT start, and the server SHALL handle the action as it handles a program that cannot start.

#### Scenario: Environment of the window
- **WHEN** a client attaches and the user runs `echo $TERM $COLORTERM $GBAND` in the window
- **THEN** the window prints `xterm-256color truecolor` followed by the socket path

#### Scenario: Session named in the window
- **WHEN** a client attaches with `-s work` and the user runs `echo $GBAND_SESSION` in the window
- **THEN** the window prints `work`

#### Scenario: Windows are told apart
- **WHEN** a session holds two windows and the user runs `echo $GBAND_WINDOW` in each
- **THEN** the two windows print different identifiers

#### Scenario: Size before any client
- **WHEN** the server starts and no client has attached
- **THEN** the first window's PTY is 24 columns by 22 rows

#### Scenario: Command line program
- **WHEN** a client asks to open a window naming the command line `echo $GBAND_WINDOW; sleep 5`
- **THEN** the new window prints its identifier, as the user's shell expands it

#### Scenario: Argument list program
- **WHEN** a client asks to open a window naming the argument list `awk`, `BEGIN { printf "%s-%s", ARGV[1], ARGV[2]; getline line < "-" }`, `a`, `b`
- **THEN** the new window prints `a-b` without a shell expanding it, and stays open while its program waits for input

#### Scenario: Program that cannot start
- **WHEN** a client asks to open a window naming the argument list `/nonexistent`
- **THEN** the server records the reason in its log and the layout is unchanged

#### Scenario: Test channel kept out of windows
- **WHEN** a server runs with `GBAND_TEST_SOCKET` set and the user runs `echo "[$GBAND_TEST_SOCKET]"` in a window
- **THEN** the window prints `[]`

#### Scenario: Working directory of the action
- **WHEN** the session's working directory is `/home/u`, and a client asks to open a window naming the command line `pwd; sleep 5` and the working directory `/tmp`
- **THEN** the new window prints `/tmp`

#### Scenario: Variables of the action
- **WHEN** a client asks to open a window naming the command line `echo $CARD $GBAND_SESSION; sleep 5` and the variables `CARD=a1` and `GBAND_SESSION=other`, in the session `work`
- **THEN** the new window prints `a1 work`

#### Scenario: Working directory that does not exist
- **WHEN** a client asks to open a window naming the working directory `/no/such/dir`
- **THEN** the server records the reason in its log and the layout is unchanged
