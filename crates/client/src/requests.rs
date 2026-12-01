use std::ops::ControlFlow;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use gband_core::layout::WindowId;
use gband_protocol::{
    ClientMessage, Entry, IoError, Operation, ServerMessage, SessionSummary, Target,
};

use crate::connect::terminal_size;
use crate::{ClientConfig, Transport, connect, runtime};

const KILL_TIMEOUT: Duration = Duration::from_secs(5);

pub fn list_sessions(
    config: &ClientConfig,
    transport: &impl Transport,
) -> Result<Vec<SessionSummary>> {
    runtime()?.block_on(async {
        let mut connection = connect(config, transport, terminal_size()).await?;
        connection.send(&ClientMessage::ListSessions).await?;
        match connection.receive().await? {
            ServerMessage::Sessions(sessions) => Ok(sessions),
            _ => bail!("the server sent an unexpected answer to a list request"),
        }
    })
}

pub fn control(
    config: &ClientConfig,
    transport: &impl Transport,
    target: Target,
    operation: Operation,
) -> Result<Vec<Entry>> {
    let session = &config.session;
    runtime()?.block_on(async {
        let mut connection = connect(config, transport, terminal_size()).await?;
        connection
            .send(&ClientMessage::Control {
                session: session.clone(),
                target,
                operation,
            })
            .await?;
        match connection.receive().await? {
            ServerMessage::ControlResults(entries) => Ok(entries),
            ServerMessage::NoSuchSession => bail!("no session named {session} on {transport}"),
            _ => bail!("the server sent an unexpected answer to a control request"),
        }
    })
}

pub fn kill_session(config: &ClientConfig, transport: &impl Transport) -> Result<()> {
    let session = &config.session;
    runtime()?.block_on(async {
        let mut connection = connect(config, transport, terminal_size()).await?;
        connection
            .send(&ClientMessage::KillSession {
                session: session.clone(),
            })
            .await?;
        let Ok(answer) = tokio::time::timeout(KILL_TIMEOUT, connection.receive()).await else {
            bail!(
                "session {session} did not end within {} seconds",
                KILL_TIMEOUT.as_secs()
            );
        };
        match answer? {
            ServerMessage::Killed => Ok(()),
            ServerMessage::NoSuchSession => {
                bail!("no session named {session} on {transport}")
            }
            _ => bail!("the server sent an unexpected answer to a kill request"),
        }
    })
}

pub fn events(
    config: &ClientConfig,
    transport: &impl Transport,
    mut on_message: impl FnMut(ServerMessage) -> Result<ControlFlow<()>>,
) -> Result<()> {
    let session = &config.session;
    runtime()?.block_on(async {
        let mut connection = connect(config, transport, terminal_size()).await?;
        connection
            .send(&ClientMessage::Events {
                session: session.clone(),
            })
            .await?;
        match connection.receive().await? {
            watching @ ServerMessage::Watching { .. } => {
                if on_message(watching)?.is_break() {
                    return Ok(());
                }
            }
            ServerMessage::NoSuchSession => bail!("no session named {session} on {transport}"),
            _ => bail!("the server sent an unexpected answer to an events request"),
        }
        loop {
            let message = match connection.reader.recv::<ServerMessage>().await {
                Ok(Some(message)) => message,
                Ok(None) | Err(IoError::Io(_)) => return Ok(()),
                Err(error) => return Err(error).context("cannot read from the server"),
            };
            if !matches!(message, ServerMessage::Streamed(_)) {
                bail!("the server sent an unexpected message in an event stream");
            }
            if on_message(message)?.is_break() {
                return Ok(());
            }
        }
    })
}

pub fn paste_image(
    config: &ClientConfig,
    transport: &impl Transport,
    window: WindowId,
    mime: String,
    data: Vec<u8>,
) -> Result<()> {
    let session = &config.session;
    runtime()?.block_on(async {
        let mut connection = connect(config, transport, terminal_size()).await?;
        connection
            .send(&ClientMessage::ImagePaste {
                session: session.clone(),
                window,
                mime,
                data,
            })
            .await?;
        match connection.receive().await? {
            ServerMessage::Pasted(Ok(())) => Ok(()),
            ServerMessage::Pasted(Err(reason)) => {
                bail!("cannot write the image on {transport}: {reason}")
            }
            ServerMessage::NoSuchSession => bail!("no session named {session} on {transport}"),
            ServerMessage::NoSuchWindow {
                window,
                drawn: false,
            } => bail!("no window {window} in session {session} on {transport}"),
            ServerMessage::NoSuchWindow {
                window,
                drawn: true,
            } => bail!("window {window} of session {session} runs no program"),
            _ => bail!("the server sent an unexpected answer to an image paste request"),
        }
    })
}
