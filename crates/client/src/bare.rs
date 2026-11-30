use std::io::stdout;

use anyhow::{Context, Result, bail};
use gband_core::geometry::Size;
use gband_core::layout::WindowId;
use gband_core::terminal_input::{Decoder, TerminalInput};
use gband_emulator::{Emulator, Grid};
use gband_protocol::{ClientMessage, ServerMessage, SessionName};
use ratatui::DefaultTerminal;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::widgets::{Clear, Widget};
use tokio::signal::unix::{SignalKind, signal};
use tui_term::widget::{Cursor, PseudoTerminal};

use crate::connect::{Connection, connect, terminal_size};
use crate::{
    ClientConfig, ESCAPE_TIME, Outcome, Report, TerminalGuard, Transport,
    request_keyboard_protocols, runtime, spawn_input, synchronized,
};

pub struct Bare {
    pub window: Option<WindowId>,
    pub inside: Option<Inside>,
}

pub struct Inside {
    pub session: SessionName,
    pub window: WindowId,
}

pub fn run_bare(config: ClientConfig, transport: impl Transport, bare: Bare) -> Result<Report> {
    runtime()?.block_on(async {
        let report = session(&config, &transport, bare).await;
        transport.finish().await;
        report
    })
}

async fn session(config: &ClientConfig, transport: &impl Transport, bare: Bare) -> Result<Report> {
    let session = &config.session;
    let mut connection = connect(config, transport, terminal_size()).await?;
    connection
        .send(&ClientMessage::BareAttach {
            session: session.clone(),
            window: bare.window,
        })
        .await?;
    let window = match connection.receive().await? {
        ServerMessage::Bare(window) => window,
        ServerMessage::NoSuchSession => bail!("no session named {session} on {transport}"),
        ServerMessage::NoSuchWindow {
            window,
            drawn: false,
        } => bail!("no window {window} in session {session} on {transport}"),
        ServerMessage::NoSuchWindow {
            window,
            drawn: true,
        } => bail!("window {window} of session {session} runs no program"),
        _ => bail!("the server sent an unexpected answer to a bare attach request"),
    };
    if bare
        .inside
        .is_some_and(|inside| inside.session == *session && inside.window == window)
    {
        let _ = connection.send(&ClientMessage::Detach).await;
        bail!(
            "already inside window {window} of session {session}; a bare client here would show \
             the window it runs in"
        );
    }
    tracing::info!(pid = connection.pid, %session, %window, "bare client attached");
    let stale_server = connection.stale_server;
    let outcome = {
        let _restore = TerminalGuard::enter()?;
        let mut terminal = ratatui::init();
        request_keyboard_protocols(&mut stdout()).context("cannot request keyboard protocols")?;
        show(&mut terminal, &mut connection, window).await?
    };
    tracing::info!("bare client finished: {outcome:?}");
    Ok(Report {
        outcome,
        stale_server,
    })
}

async fn show(
    terminal: &mut DefaultTerminal,
    connection: &mut Connection,
    window: WindowId,
) -> Result<Outcome> {
    let mut chunks = spawn_input();
    let mut decoder = Decoder::new();
    let mut held: Option<tokio::time::Instant> = None;
    let mut grid: Option<Grid> = None;
    let mut window_changes =
        signal(SignalKind::window_change()).context("cannot watch for terminal resizes")?;
    let mut dirty = true;
    loop {
        while let Some(message) = connection.reader.try_recv::<ServerMessage>()? {
            match message {
                ServerMessage::Snapshot {
                    window: shown,
                    cols,
                    rows,
                    contents,
                } if shown == window => {
                    let mut fresh = Grid::new(Size::new(cols, rows));
                    fresh.process(&contents);
                    grid = Some(fresh);
                    dirty = true;
                }
                ServerMessage::Update {
                    window: shown,
                    contents,
                } if shown == window => {
                    if let Some(grid) = &mut grid {
                        grid.process(&contents);
                        dirty = true;
                    }
                }
                ServerMessage::Exited => return Ok(Outcome::Exited),
                other => tracing::debug!("ignoring {other:?} in a bare client"),
            }
        }
        if dirty {
            synchronized(terminal, |frame| {
                let area = frame.area();
                if let Some(cursor) = paint(frame.buffer_mut(), area, grid.as_ref()) {
                    frame.set_cursor_position(cursor);
                }
            })
            .context("cannot draw to the terminal")?;
            dirty = false;
        }
        let inputs = tokio::select! {
            filled = connection.reader.fill() => match filled {
                Ok(true) => continue,
                Ok(false) | Err(gband_protocol::IoError::Io(_)) => return Ok(Outcome::LostServer),
                Err(error) => return Err(error.into()),
            },
            chunk = chunks.recv() => {
                let Some(chunk) = chunk else {
                    let _ = connection.send(&ClientMessage::Detach).await;
                    return Ok(Outcome::Detached);
                };
                let inputs = decoder.push(&chunk);
                held = decoder.holds().then(|| tokio::time::Instant::now() + ESCAPE_TIME);
                inputs
            }
            () = tokio::time::sleep_until(held.unwrap_or_else(tokio::time::Instant::now)),
                if held.is_some() => {
                held = None;
                decoder.flush()
            }
            _ = window_changes.recv() => {
                let (cols, rows) = crossterm::terminal::size()
                    .context("cannot read the terminal size")?;
                terminal.autoresize()?;
                dirty = true;
                connection
                    .send(&ClientMessage::Resize { cols, rows, cell: None })
                    .await?;
                continue;
            }
        };
        for input in inputs {
            if let Some(message) = message(window, input) {
                connection.send(&message).await?;
            }
        }
    }
}

fn message(window: WindowId, input: TerminalInput) -> Option<ClientMessage> {
    match input {
        TerminalInput::Key(key) => Some(ClientMessage::Key { window, key }),
        TerminalInput::Paste(text) => Some(ClientMessage::Paste { window, text }),
        TerminalInput::Mouse(event) => Some(ClientMessage::Mouse { window, event }),
        TerminalInput::Focus(_) => None,
    }
}

fn paint(buffer: &mut Buffer, area: Rect, grid: Option<&Grid>) -> Option<Position> {
    Clear.render(area, buffer);
    let grid = grid?;
    PseudoTerminal::new(grid.screen())
        .cursor(Cursor::default().visibility(false))
        .render(area, buffer);
    let (row, col) = grid.cursor()?;
    (col < area.width && row < area.height).then(|| Position::new(area.x + col, area.y + row))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_smaller_than_the_terminal_leaves_blank_cells() {
        let mut grid = Grid::new(Size::new(3, 2));
        grid.process(b"abc\r\nde");
        let area = Rect::new(0, 0, 6, 4);
        let mut buffer = Buffer::filled(area, ratatui::buffer::Cell::new("x"));
        let cursor = paint(&mut buffer, area, Some(&grid));
        let rows: Vec<String> = (0..area.height)
            .map(|row| {
                (0..area.width)
                    .map(|col| buffer[(col, row)].symbol().to_owned())
                    .collect()
            })
            .collect();
        assert_eq!(rows, ["abc   ", "de    ", "      ", "      "]);
        assert_eq!(cursor, Some(Position::new(2, 1)));
    }

    #[test]
    fn focus_report_sends_nothing() {
        assert_eq!(
            message(WindowId(2), TerminalInput::Focus(true)),
            None
        );
    }
}
