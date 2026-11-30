## MODIFIED Requirements

### Requirement: Handshake
The first frame a client sends SHALL be a hello. The hello's payload SHALL begin with the client's protocol version, encoded the same way in every protocol version, followed by the client's terminal size. The first frame the server sends SHALL answer it. The server SHALL decode the leading version on its own, and compare it with its own version before it decodes anything that follows it. When the versions differ, the answer SHALL reject the client and carry the server's protocol version, whatever bytes follow the version, and the server SHALL then close the connection. When the versions are equal and the rest of the hello decodes, the answer SHALL accept the client and carry the server's protocol version. The leading version and the answer SHALL keep the same encoding in every later protocol version, so that two versions can always detect each other. The fields after the leading version MAY change in a later protocol version. The current protocol version SHALL be 21.

#### Scenario: Matching versions
- **WHEN** a version 2 client sends its hello to a version 2 server
- **THEN** the server accepts it
- **AND** sends server info as its next frame, then the layout, then a snapshot of each window

#### Scenario: Mismatched versions
- **WHEN** a version 1 client sends its hello to a version 2 server
- **THEN** the server rejects it with version 2 and closes the connection
- **AND** the server records the rejected version in its log and keeps running

#### Scenario: Later hello with other fields
- **WHEN** a client sends a hello frame holding version 3 followed by bytes that do not decode as a version 2 terminal size
- **THEN** the server rejects it with version 2 and closes the connection

#### Scenario: First frame is not a hello
- **WHEN** a client's first frame begins with version 2 but the rest does not decode as a hello
- **THEN** the server closes the connection without accepting it

#### Scenario: Empty first frame
- **WHEN** a client's first frame has an empty payload
- **THEN** the server closes the connection without answering

#### Scenario: Version 3 client meets a version 4 server
- **WHEN** a client speaking protocol version 3 sends its hello to a server speaking version 4
- **THEN** the server rejects it with version 4 and closes the connection

#### Scenario: Version 4 client meets a version 5 server
- **WHEN** a client speaking protocol version 4 sends its hello to a server speaking version 5
- **THEN** the server rejects it with version 5 and closes the connection

#### Scenario: Version 5 client meets a version 6 server
- **WHEN** a client speaking protocol version 5 sends its hello to a server speaking version 6
- **THEN** the server rejects it with version 6 and closes the connection

#### Scenario: Version 6 client meets a version 7 server
- **WHEN** a client speaking protocol version 6 sends its hello to a server speaking version 7
- **THEN** the server rejects it with version 7 and closes the connection

#### Scenario: Version 7 client meets a version 8 server
- **WHEN** a client speaking protocol version 7 sends its hello to a server speaking version 8
- **THEN** the server rejects it with version 8 and closes the connection

#### Scenario: Version 8 client meets a version 9 server
- **WHEN** a client speaking protocol version 8 sends its hello to a server speaking version 9
- **THEN** the server rejects it with version 9 and closes the connection

#### Scenario: Version 9 client meets a version 10 server
- **WHEN** a client speaking protocol version 9 sends its hello to a server speaking version 10
- **THEN** the server rejects it with version 10 and closes the connection

#### Scenario: Version 10 client meets a version 11 server
- **WHEN** a client speaking protocol version 10 sends its hello to a server speaking version 11
- **THEN** the server rejects it with version 11 and closes the connection

#### Scenario: Version 11 client meets a version 12 server
- **WHEN** a client speaking protocol version 11 sends its hello to a server speaking version 12
- **THEN** the server rejects it with version 12 and closes the connection

#### Scenario: Version 12 client meets a version 13 server
- **WHEN** a client speaking protocol version 12 sends its hello to a server speaking version 13
- **THEN** the server rejects it with version 13 and closes the connection

#### Scenario: Version 13 client meets a version 14 server
- **WHEN** a client speaking protocol version 13 sends its hello to a server speaking version 14
- **THEN** the server rejects it with version 14 and closes the connection

#### Scenario: Version 14 client meets a version 15 server
- **WHEN** a client speaking protocol version 14 sends its hello to a server speaking version 15
- **THEN** the server rejects it with version 15 and closes the connection

#### Scenario: Version 15 client meets a version 16 server
- **WHEN** a client speaking protocol version 15 sends its hello to a server speaking version 16
- **THEN** the server rejects it with version 16 and closes the connection

#### Scenario: Version 16 client meets a version 17 server
- **WHEN** a client speaking protocol version 16 sends its hello to a server speaking version 17
- **THEN** the server rejects it with version 17 and closes the connection

#### Scenario: Version 17 client meets a version 18 server
- **WHEN** a client speaking protocol version 17 sends its hello to a server speaking version 18
- **THEN** the server rejects it with version 18 and closes the connection

#### Scenario: Version 18 client meets a version 19 server
- **WHEN** a client speaking protocol version 18 sends its hello to a server speaking version 19
- **THEN** the server rejects it with version 19 and closes the connection

#### Scenario: Version 19 client meets a version 20 server
- **WHEN** a client speaking protocol version 19 sends its hello to a server speaking version 20
- **THEN** the server rejects it with version 20 and closes the connection

#### Scenario: Version 20 client meets a version 21 server
- **WHEN** a client speaking protocol version 20 sends its hello to a server speaking version 21
- **THEN** the server rejects it with version 21 and closes the connection

### Requirement: Client messages
After an attach request, a client SHALL send only these messages:

| message | content |
|---|---|
| key | a window identifier, and a key code with its Shift, Alt and Ctrl modifiers as the input-encoding capability defines them |
| paste | a window identifier and the pasted text |
| paste image | a window identifier, an image MIME type, and the bytes of a clipboard image, as the clipboard-image-paste capability defines |
| resize | the client terminal's columns and rows, and its cell width and height in pixels, or nothing when they are unknown, as the window-sixel capability's "Cell size in pixels" defines |
| shown | the identifiers of every window the client shows, as the layout-view capability defines; it replaces the set the client reported before |
| focus | the identifier of the window the client focuses, or nothing when it focuses none, as the client-attach capability's "Report the focused window" defines; it replaces the window the client reported before |
| action | one session action, as the session-server capability defines it, with the window or band it names |
| content | a window identifier, and terminal output for the drawn window's screen, as the session-server capability defines |
| command | a call number chosen by the client, a server command's full name, and its arguments as a plain data value |
| mouse | a window identifier, a mouse event kind, press, release, motion or wheel, its button or wheel direction, its content cell, and its Shift, Alt and Ctrl modifiers, as the input-encoding capability defines them |
| rename | a window identifier, and the window's new manual name, or nothing to clear it |
| detach | nothing |
| reload | nothing; it asks the server for a forced reload, as the configuration capability's "Forced reload" defines |
| control answer | a call number from a control message, and the answer to its operation, as "Control operations" in "Requests" defines |

Window and band identifiers SHALL name windows and bands of the client's session. The server SHALL ignore a window identifier in a shown message or a focus message that names no window of the client's session. The open window action SHALL name a band, optionally the window whose column the new column follows, optionally the new column's width, whether the window floats, whether the client asks to focus the new window, and what the window holds: either a program, which is optionally named as a command line or as an argument list, or plugin content with a request number. A program SHALL also name, optionally, a working directory as an absolute path, and a list of environment variables, each a name and a value. Every other action SHALL name a window. Consume or expel and move column SHALL also name their direction, left or right. Move window SHALL also name its direction, down or up. Toggle floating SHALL also name optionally the tiled window to tile after, and SHALL name either no layer, the floating layer or the tiled layer, as the session-server capability's "Session actions" defines. Set position SHALL also name a column and a row. Set width SHALL also name a width. Set height SHALL also name either a number of rows or a weight. Grow and shrink of a width and of a height SHALL also name a step. Move to place SHALL also name a reference window and a place: a new column left of the reference window's column, a new column right of it, above the reference window, or below it. A rename SHALL name a window that runs a program. A width, a weight and a step SHALL each be a fraction in lowest terms. A client SHALL NOT reuse a call number while its call is unanswered. A client SHALL answer each control message with exactly one control answer that carries its call number. A client that detaches SHALL send detach, then close the connection.

#### Scenario: Detach message
- **WHEN** a client sends detach
- **THEN** the server stops sending to it and closes the connection
- **AND** every window's program keeps running

#### Scenario: Resize round trip
- **WHEN** a client sends resize with 120 columns, 40 rows and the cell size 9 by 19 pixels, and resize with 80 columns, 24 rows and an unknown cell size
- **THEN** the server decodes the same columns, rows and cell sizes

#### Scenario: Paste image round trip
- **WHEN** a client sends paste image naming window 2, the MIME type `image/png` and the bytes `\x89PNG\r\n`
- **THEN** the server decodes paste image naming window 2, the MIME type `image/png` and the same bytes

#### Scenario: Action round trip
- **WHEN** a client sends consume or expel naming window 3 and the direction left
- **THEN** the server decodes the same action, window and direction

#### Scenario: Shown round trip
- **WHEN** a client sends shown naming windows 1 and 4
- **THEN** the server decodes a shown message naming windows 1 and 4

#### Scenario: Focus round trip
- **WHEN** a client sends focus naming window 4, and focus naming no window
- **THEN** the server decodes focus naming window 4, and focus naming no window

#### Scenario: Grow height round trip
- **WHEN** a client sends grow height naming window 2 and the step 1/10
- **THEN** the server decodes the same action, window and step

#### Scenario: Open window with a program round trip
- **WHEN** a client sends open window naming band 1, window 2 and the argument list `htop`, `-d`, `10`
- **THEN** the server decodes the same band, window and argument list

#### Scenario: Open window without a program round trip
- **WHEN** a client sends open window naming band 1 and no window or program
- **THEN** the server decodes open window naming band 1 with no window and no program

#### Scenario: Open drawn window round trip
- **WHEN** a client sends open window naming band 1, window 2, the width 1/4, no focus, and plugin content with request number 7
- **THEN** the server decodes the same band, window, width, focus flag, content kind and request number

#### Scenario: Set height round trip
- **WHEN** a client sends set height naming window 2 and the weight 3/2
- **THEN** the server decodes set height naming window 2 and the weight 3/2

#### Scenario: Content round trip
- **WHEN** a client sends content naming window 4 and the output `\x1b[1;1Hhello`
- **THEN** the server decodes content naming window 4 and the same bytes

#### Scenario: Command round trip
- **WHEN** a client sends command number 7 naming `agents.next_waiting` with the arguments `{ state = "agent" }`
- **THEN** the server decodes the same number, name and arguments

#### Scenario: Toggle floating round trip
- **WHEN** a client sends toggle floating naming window 3 and window 1 as the window to tile after
- **THEN** the server decodes toggle floating naming window 3 and window 1

#### Scenario: Toggle floating with a layer round trip
- **WHEN** a client sends toggle floating naming window 3, no window to tile after and the floating layer, and toggle floating naming window 4, window 1 as the window to tile after and the tiled layer
- **THEN** the server decodes the same windows and layers
- **AND** toggle floating naming window 3 and no layer decodes with no layer

#### Scenario: Move round trip
- **WHEN** a client sends move column naming window 2 and the direction right, and move window naming window 2 and the direction up
- **THEN** the server decodes the same actions, window and directions

#### Scenario: Set position round trip
- **WHEN** a client sends set position naming window 4, column 12 and row 3
- **THEN** the server decodes set position naming window 4, column 12 and row 3

#### Scenario: Open floating window round trip
- **WHEN** a client sends open window naming band 1, no window, the width 1/3, floating, and no program
- **THEN** the server decodes the same band, width and floating flag

#### Scenario: Mouse round trip
- **WHEN** a client sends mouse naming window 2, a press of the left button at content column 4 and row 2, with Ctrl
- **THEN** the server decodes the same window, kind, button, cell and modifiers

#### Scenario: Rename round trip
- **WHEN** a client sends rename naming window 2 and `logs`, and rename naming window 3 and nothing
- **THEN** the server decodes rename naming window 2 and `logs`, and rename naming window 3 and nothing

#### Scenario: Move to place round trip
- **WHEN** a client sends move to place naming window 3, the reference window 5 and the place right of its column
- **THEN** the server decodes the same windows and place

#### Scenario: Reload message answered
- **WHEN** an attached client sends a reload message
- **THEN** the server loads its configuration again and then sends that client a reloaded message

#### Scenario: Control message answered
- **WHEN** the server sends an attached client a control message with call number 4 and the operation errors
- **THEN** the client sends one control answer with call number 4

#### Scenario: Open window round trip
- **WHEN** an action message holding open window, naming band 1, the argument list `claude`, the working directory `/src/wt-a` and the variable `CARD=a1`, is framed and decoded
- **THEN** the decoded message equals the original, working directory and variable included

### Requirement: Requests
After the server's info, the first message a client sends SHALL be one request:

| request | content | server's answer |
|---|---|---|
| attach | a session name, the client's working directory, whether its terminal supports kitty graphics, whether its terminal supports sixel, and its terminal's cell width and height in pixels, or nothing when they are unknown | the layout, then a snapshot of each window, of the session it attaches the client to |
| list sessions | nothing | one sessions message, then it closes the connection |
| kill session | a session name | killed once the session has ended, or no such session, then it closes the connection |
| control | a session name, a target, and one control operation | control results once every addressed process has answered or timed out, or no such session, then it closes the connection |
| bare attach | a session name, and a window identifier or nothing | bare naming the window, then a snapshot of that window; or no such session or no such window, then it closes the connection |
| events | a session name | a watching message, then one streamed message per session event of that session, as "Event stream messages" defines, or no such session, then it closes the connection |

A sessions message SHALL hold, for each session, its name, the number of windows in its layout and the number of clients attached to it. The server SHALL close the connection, and record the reason in its log, when the first message after info is not a request, or when a request names an invalid session name. A control request's target SHALL be one of: the server; every client attached to the session; the server and every client attached to the session; one client attached to the session, named by its client number; or the client of the session that the remote-control capability's "Chosen client" defines. The server SHALL give each client that attaches a client number: a positive integer that no other client of that server has had while it runs. The control operations SHALL be:

| operation | content | answer |
|---|---|---|
| reload | nothing | the process's load number after the load, and the load's error, or nothing when it succeeded |
| errors | nothing | the process's load number, and its error list, as the remote-control capability's "Errors subcommand" defines |
| eval | a chunk of Lua source, and a list of plain data arguments | the chunk's return values as plain data values, or an error message |
| command | a command's full name, and its arguments as a plain data value | the command's result as a plain data value, or an error message |

The server SHALL answer a control request with one control results message that holds one entry for each addressed process: the server first when the target includes the server, then the clients in ascending client number. Each entry SHALL name the process, the server or a client by its client number, and hold its answer, or no answer when the process did not answer in time. A target with no client, the chosen client included, SHALL give an empty list of entries. The server SHALL answer no such session when it hosts no session of the request's name, except for an eval operation whose target is the server alone, which it SHALL run and answer. The server SHALL pass an eval operation's session name to the chunk it runs, as the remote-control capability's "Eval subcommand" defines. The server SHALL forward an operation for a client to that client as a control message, and SHALL NOT forward it to a client of another session. After a list, kill, control or events request, the client SHALL send nothing more. After an attach request, the client SHALL send only the messages "Client messages" defines. A bare attach request SHALL neither create a session nor change its screen area. After bare, the server SHALL send the bare client only snapshots and updates of its window, and exited when that window leaves the layout or the session ends, then close the connection. After a bare attach request, the client SHALL send only key, paste, mouse, resize and detach messages, as "Client messages" defines them, and the server SHALL ignore a key, paste or mouse message that names another window.

#### Scenario: Attach request
- **WHEN** a client sends an attach request naming `work`
- **THEN** the server's next messages are the layout of `work` and a snapshot of each of its windows

#### Scenario: List request
- **WHEN** a client sends a list request to a server hosting `default` and `work`
- **THEN** the server sends one sessions message naming `default` and `work`, and closes the connection

#### Scenario: Key before a request
- **WHEN** a client's first message after info is a key
- **THEN** the server closes the connection

#### Scenario: Request round trip
- **WHEN** an attach request naming `work`, the working directory `/tmp`, graphics support, sixel support and the cell size 10 by 20 pixels is framed and decoded
- **THEN** the decoded request equals the original, graphics support, sixel support and cell size included

#### Scenario: Control request answered by every client
- **WHEN** two clients are attached to `work` and a third connection sends a control request for `work` with the target every client and the operation errors
- **THEN** the server sends each attached client a control message, and then the third connection one control results message with two entries in ascending client number, and closes the connection

#### Scenario: Control request for an absent session
- **WHEN** a connection sends a control request naming `absent`, with the target every client and the operation errors, to a server that hosts only `default`
- **THEN** the server sends no such session and closes the connection

#### Scenario: Control round trip
- **WHEN** a control request naming `work`, the target client 2 and the operation eval with the source `return 1` and no argument is framed and decoded
- **THEN** the decoded request equals the original

#### Scenario: Bare attach request
- **WHEN** a client sends a bare attach request naming `work` and window 2, and `work` holds windows 1 and 2
- **THEN** the server's next messages are bare naming window 2 and a snapshot of window 2
- **AND** the server sends no layout and no snapshot of window 1

#### Scenario: Bare attach for an absent session
- **WHEN** a connection sends a bare attach request naming `absent` to a server that hosts only `default`
- **THEN** the server sends no such session and closes the connection
- **AND** the server still hosts only `default`

#### Scenario: Bare attach round trip
- **WHEN** a bare attach request naming `work` and window 4, and one naming `work` and no window, are framed and decoded
- **THEN** each decoded request equals the original

#### Scenario: Events request
- **WHEN** a connection sends an events request naming `work`
- **THEN** the server sends a watching message for `work`, then a streamed message for each later event of `work`
- **AND** `work` gains no attached client

#### Scenario: Events request for an absent session
- **WHEN** a connection sends an events request naming `absent` to a server that hosts only `default`
- **THEN** the server sends no such session and closes the connection

#### Scenario: Server eval for an absent session
- **WHEN** a connection sends a control request naming `absent`, the target the server and the operation eval with the source `return gband.side`, to a server that hosts only `default`
- **THEN** the server sends one control results message whose one entry is the server's, holding `"server"`, and closes the connection
