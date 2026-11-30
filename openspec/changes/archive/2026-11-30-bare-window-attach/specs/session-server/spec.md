## MODIFIED Requirements

### Requirement: Screen area follows the latest client
Each session SHALL have its own screen area. A session's screen area SHALL be the reported size of the client that most recently attached to that session or reported a resize from it, bare clients as the bare-attach capability defines them left out, as the client-attach capability defines the reported size: the client's terminal less the columns its bars take. Before any client has, it SHALL be the area the session started at, as "Session on start" and "Attach creates a missing session" define. A client detaching SHALL NOT change the screen area. A client SHALL NOT change the screen area of a session it is not attached to. Each window's terminal size SHALL be the terminal size the layout capability's tile geometry gives that window for its session's screen area, except a window a bare client shows, as "Window resizes" defines. The server SHALL bring each window's PTY to its terminal size as "Window resizes" defines.

#### Scenario: Newer client sets the area
- **WHEN** a client reporting the size 120×40 is attached and a second client reporting the size 100×30 attaches, and the session holds one shown window in a column of width 1/2
- **THEN** that window's PTY becomes 48 columns by 28 rows

#### Scenario: Resize from either client
- **WHEN** two clients are attached and the earlier one reports a resize to 90×25, and the session holds one shown window in a column of width 1/2
- **THEN** that window's PTY becomes 43 columns by 23 rows

#### Scenario: Sidebar narrows the area
- **WHEN** a client with an 80×24 terminal and the default 1-column sidebar is the only client attached, and the session holds one shown window in a column of width 1/2
- **THEN** the session's screen area is 79×24 and that window's PTY becomes 37 columns by 22 rows

#### Scenario: Other session keeps its area
- **WHEN** a client reporting the size 120×40 is attached to `default` and a client reporting the size 100×30 attaches to `work`
- **THEN** the screen area of `default` stays 120×40

#### Scenario: Opening a window keeps other sizes
- **WHEN** the screen area is 80×24, one window runs in a column of width 1/2, and a client opens a new window
- **THEN** the first window's PTY stays 38 columns by 22 rows
- **AND** its program receives no SIGWINCH

#### Scenario: Width change resizes the window
- **WHEN** the screen area is 90×30 and a client cycles the width of a shown window's column from 1/2 to 2/3
- **THEN** that window's PTY becomes 58 columns by 28 rows

#### Scenario: Bare client keeps the area
- **WHEN** a client reporting the size 80×24 is attached and a bare client with a 120×40 terminal attaches and then resizes to 100×30
- **THEN** the session's screen area stays 80×24

### Requirement: Window resizes
The server SHALL send every change of the screen area or the layout to the attached clients at once, as "State updates" defines, without waiting for the PTYs.

A window SHALL be shown when at least one client attached to its session reports it among its shown windows, as the wire-protocol capability defines, or a bare client shows it, as the bare-attach capability defines. A client that detaches or disconnects SHALL show no window. A window SHALL be unshown until a client reports it.

A window a bare client shows SHALL take the terminal size of the bare client showing it that most recently attached or reported a resize. Any other window's terminal size SHALL be its tile's, as the layout capability gives it, when the window is tiled, and its box's, as the floating-windows capability gives it, when the window floats. A client that draws a window whose PTY size differs from its tile or box SHALL draw the window's grid from the tile's or box's top-left content cell, clipped to it.

The server SHALL resize PTYs only when the session has settled: 100 ms have passed since the last change of the screen area, the layout, the set of shown windows or a bare client's terminal size. It SHALL then resize every shown window, and every tab of a tabbed column one of whose tabs is shown, as the tabbed-columns capability defines tabs, whose PTY size differs from its terminal size, once, to that terminal size. Any other window SHALL keep its PTY size, whatever the screen area and the layout give it. A new window's PTY SHALL start at its terminal size.

#### Scenario: Burst of terminal resizes
- **WHEN** a client attached to an 80×24 session showing one window in a column of width 1/2 reports resizes to 90×25, 95×28 and 100×30, each less than 100 ms after the last
- **THEN** the window's program receives exactly one SIGWINCH
- **AND** its PTY becomes 48 columns by 28 rows

#### Scenario: Held resize key
- **WHEN** a client showing one window in a column of width 1/2 asks to grow that column's width four times, each less than 100 ms after the last
- **THEN** every attached client receives a layout after each action
- **AND** the window's program receives exactly one SIGWINCH, after the last action

#### Scenario: Offscreen window keeps its size
- **WHEN** a client with an 80×24 terminal views a band holding columns A, B and C, all of width 1/2, shows A and B, and resizes its terminal to 100×30
- **THEN** the PTYs of A and B become 48 columns by 28 rows
- **AND** C's PTY stays 38 columns by 22 rows, and C's program receives no SIGWINCH

#### Scenario: Offscreen window resized when shown
- **WHEN** C's PTY has kept 38 columns by 22 rows while offscreen in a 100×30 area, and the client focuses C so that it shows C
- **THEN** C's PTY becomes 48 columns by 28 rows

#### Scenario: Shown by another client
- **WHEN** two clients are attached, the first shows only window A, the second shows only window C, and the screen area changes
- **THEN** both A and C are resized

#### Scenario: Window leaves a stack while detached
- **WHEN** no client is attached, a column holds P1 and P2, and P2's program exits
- **THEN** P1's PTY keeps its size
- **AND** when a client attaches and shows P1, P1's PTY becomes the size of its tile, which now spans the column's height

#### Scenario: Hidden tabs sized with the shown tab
- **WHEN** a client with an 80×24 terminal views a band holding one tabbed column of width 1/2 with P1 and P2, shows only P2, and resizes its terminal to 100×30
- **THEN** the PTYs of P1 and P2 both become 48 columns by 28 rows

#### Scenario: Tabs sized when tabs turn on
- **WHEN** the screen area is 80×24, a client shows a column of width 1/2 holding P1 and P2 with automatic heights of weight 1, and tabbed display is toggled naming P2 so that the client shows only P2
- **THEN** the PTYs of P1 and P2 both become 38 columns by 22 rows

#### Scenario: Floating window takes its box size
- **WHEN** the screen area is 80×24, a shown floating window has width 1/3 and `rows` 12, and its height is grown
- **THEN** once the session settles, its PTY becomes 24 columns by 12 rows

#### Scenario: Bare client sizes its window
- **WHEN** a client with an 80×24 terminal and no bar shows window 1 in a column of width 1/2, and a bare client with a 120×40 terminal shows window 1
- **THEN** once the session settles, window 1's PTY is 120 columns by 40 rows
- **AND** the first client draws window 1's top-left 38 columns by 22 rows in its tile

#### Scenario: Latest bare client wins
- **WHEN** two bare clients show window 1, the first with a 120×40 terminal, and the second attaches with a 100×30 terminal
- **THEN** once the session settles, window 1's PTY is 100 columns by 30 rows

#### Scenario: Offscreen window shown by a bare client
- **WHEN** a client views a band whose window C is offscreen, and a bare client with a 90×25 terminal shows C
- **THEN** once the session settles, C's PTY is 90 columns by 25 rows
