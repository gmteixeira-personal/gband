## MODIFIED Requirements

### Requirement: Session event bus
The server SHALL publish every layout event, every window exit with its exit status, every client attaching and detaching, and every change of a window's state, as session events. A window state change SHALL name the window, the key, the new value or none when the key was removed, and the value before. The server SHALL publish them on one bus, in the order the session applied the changes, and a window state change in the order the server applied it among the changes of that session's window states. Every subscriber SHALL receive the events in that order. A subscriber that falls behind SHALL be told how many events it missed, and SHALL NOT slow the session or other subscribers. The server SHALL record every session event in its log at debug level.

#### Scenario: Window opened through the bus
- **WHEN** a subscriber is on the bus and a client opens a window
- **THEN** the subscriber receives window opened for the new window before any later event

#### Scenario: Exit then close
- **WHEN** a window's program exits
- **THEN** the subscriber receives the window exit with its status, then window closed

#### Scenario: Attach and detach
- **WHEN** a client attaches and then detaches
- **THEN** the subscriber receives client attached, then client detached, naming the same client

#### Scenario: Agent state change through the bus
- **WHEN** a subscriber is on the bus, and window 2 runs Claude Code and its state changes from `working` to `blocked`
- **THEN** the subscriber receives one window state change naming window 2, the key `agent_state`, the value `{ agent = "claude", state = "blocked" }` and the previous value `{ agent = "claude", state = "working" }`

#### Scenario: State set from Lua through the bus
- **WHEN** a subscriber is on the bus and a server `WindowOutput` handler sets window 1's `note` to `"x"`, then sets it to nil
- **THEN** the subscriber receives a window state change naming window 1, `note`, `"x"` and no previous value, then one naming window 1, `note`, no value and the previous value `"x"`

#### Scenario: Equal value publishes nothing
- **WHEN** window 1's `note` is `"x"` and a server handler sets it to `"x"` again
- **THEN** the subscriber receives no window state change
