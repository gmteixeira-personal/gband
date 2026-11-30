## MODIFIED Requirements

### Requirement: Handshake
The first frame a client sends SHALL be a hello. The hello's payload SHALL begin with the client's protocol version, encoded the same way in every protocol version, followed by the client's terminal size. The first frame the server sends SHALL answer it. The server SHALL decode the leading version on its own, and compare it with its own version before it decodes anything that follows it. When the versions differ, the answer SHALL reject the client and carry the server's protocol version, whatever bytes follow the version, and the server SHALL then close the connection. When the versions are equal and the rest of the hello decodes, the answer SHALL accept the client and carry the server's protocol version. The leading version and the answer SHALL keep the same encoding in every later protocol version, so that two versions can always detect each other. The fields after the leading version MAY change in a later protocol version. The current protocol version SHALL be 20.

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

The server SHALL answer a control request with one control results message that holds one entry for each addressed process: the server first when the target includes the server, then the clients in ascending client number. Each entry SHALL name the process, the server or a client by its client number, and hold its answer, or no answer when the process did not answer in time. A target with no client, the chosen client included, SHALL give an empty list of entries. The server SHALL forward an operation for a client to that client as a control message, and SHALL NOT forward it to a client of another session. After a list, kill, control or events request, the client SHALL send nothing more. After an attach request, the client SHALL send only the messages "Client messages" defines. A bare attach request SHALL neither create a session nor change its screen area. After bare, the server SHALL send the bare client only snapshots and updates of its window, and exited when that window leaves the layout or the session ends, then close the connection. After a bare attach request, the client SHALL send only key, paste, mouse, resize and detach messages, as "Client messages" defines them, and the server SHALL ignore a key, paste or mouse message that names another window.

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
- **WHEN** a connection sends a control request naming `absent` to a server that hosts only `default`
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

## ADDED Requirements

### Requirement: Event stream messages
A watching message SHALL hold the session's name and, for each window of its layout in the order the remote-control capability's "Snapshot order" defines, the window, its band, whether it floats, and its state. A streamed message SHALL hold one session event, as the session-events capability defines, or a count of events the stream missed, or the session's end. After the session's end, the server SHALL close the connection.

#### Scenario: Stream round trip
- **WHEN** a streamed message holding a window state change of window 2, the key `agent_state`, a table value and no previous value is framed and decoded
- **THEN** the decoded message equals the original

#### Scenario: End closes the stream
- **WHEN** a connection streams the session `work` and `work` ends
- **THEN** the last message the server sends is a streamed message holding the session's end
- **AND** the server then closes the connection

#### Scenario: Missed events counted
- **WHEN** a connection streams a session and stops reading while the session publishes more events than the bus holds
- **THEN** once it reads again, it receives one streamed message holding the count of events it missed, before the next event

