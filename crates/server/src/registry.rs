use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use anyhow::Result;
use gband_core::geometry::Size;
use gband_core::layout::{BandId, Launch, LayoutOptions, WindowId};
use gband_protocol::{SessionName, SessionSummary};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tracing::Instrument;

use crate::event::{Bus, Published, SessionEvent};
use crate::hub::Hub;
use crate::scripting::Taps;
use crate::session::{self, Command, Graphics, Session, SessionConfig, State};

pub struct SessionHandle {
    id: u64,
    pub name: SessionName,
    pub commands: mpsc::UnboundedSender<Command>,
    pub state: watch::Receiver<Arc<State>>,
    pub changed: watch::Receiver<u64>,
    pub clipboards: Arc<AtomicU64>,
    pub graphics: Arc<Graphics>,
    pub ended: watch::Receiver<bool>,
    pub clients: AtomicU32,
    pub events: Bus,
}

impl SessionHandle {
    pub fn command(&self, command: Command) {
        if self.commands.send(command).is_err() {
            tracing::debug!("command dropped because the session has ended");
        }
    }

    fn is_ending(&self) -> bool {
        *self.ended.borrow() || self.state.borrow().layout.is_empty()
    }

    #[cfg(test)]
    pub fn idle(events: Bus) -> Self {
        let state = State {
            layout: gband_core::layout::Layout::new(),
            area: session::INITIAL_AREA,
            windows: std::collections::HashMap::new(),
        };
        Self {
            id: 0,
            name: events.session().clone(),
            commands: mpsc::unbounded_channel().0,
            state: watch::channel(Arc::new(state)).1,
            changed: watch::channel(0).1,
            clipboards: Arc::default(),
            graphics: Arc::default(),
            ended: watch::channel(false).1,
            clients: AtomicU32::new(0),
            events,
        }
    }
}

pub enum Request {
    Attach {
        name: SessionName,
        cwd: PathBuf,
        area: Size,
        reply: oneshot::Sender<Result<Arc<SessionHandle>>>,
    },
    List {
        reply: oneshot::Sender<Vec<SessionSummary>>,
    },
    Kill {
        name: SessionName,
        reply: oneshot::Sender<Option<Arc<SessionHandle>>>,
    },
    Find {
        name: SessionName,
        reply: oneshot::Sender<Option<Arc<SessionHandle>>>,
    },
    Ended {
        name: SessionName,
        id: u64,
    },
    Spawn {
        name: SessionName,
        band: Option<BandId>,
        after: Option<WindowId>,
        launch: Launch,
        reply: oneshot::Sender<Result<WindowId, String>>,
    },
}

pub struct Registry {
    sessions: BTreeMap<SessionName, Arc<SessionHandle>>,
    program: Vec<OsString>,
    socket: PathBuf,
    cwd: PathBuf,
    requests: mpsc::UnboundedSender<Request>,
    events: broadcast::Sender<Published>,
    options: watch::Receiver<LayoutOptions>,
    hub: Arc<Hub>,
    taps: Arc<Taps>,
    next_id: u64,
}

pub struct Shared {
    pub events: broadcast::Sender<Published>,
    pub options: watch::Receiver<LayoutOptions>,
    pub hub: Arc<Hub>,
    pub taps: Arc<Taps>,
}

impl Registry {
    pub fn new(
        program: Vec<OsString>,
        socket: PathBuf,
        cwd: PathBuf,
        requests: mpsc::UnboundedSender<Request>,
        shared: Shared,
    ) -> Self {
        Self {
            sessions: BTreeMap::new(),
            program,
            socket,
            cwd,
            requests,
            events: shared.events,
            options: shared.options,
            hub: shared.hub,
            taps: shared.taps,
            next_id: 1,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    pub fn create(
        &mut self,
        name: SessionName,
        cwd: PathBuf,
        area: Size,
        first: &Launch,
    ) -> Result<Arc<SessionHandle>> {
        let id = self.next_id;
        self.next_id += 1;
        let span = tracing::info_span!("session", name = %name);
        let (exits_tx, exits) = mpsc::unbounded_channel();
        let bus = Bus::new(self.events.clone(), name.clone());
        bus.send(SessionEvent::Created);
        let session = span.in_scope(|| {
            Session::start(
                SessionConfig {
                    name: name.clone(),
                    program: self.program.clone(),
                    cwd,
                    socket: self.socket.clone(),
                    area,
                    events: bus.clone(),
                    options: self.options.clone(),
                    taps: Arc::clone(&self.taps),
                },
                first,
                exits_tx,
            )
        });
        let session = match session {
            Ok(session) => session,
            Err(error) => {
                bus.send(SessionEvent::Ended);
                return Err(error);
            }
        };
        let (commands_tx, commands) = mpsc::unbounded_channel();
        let (ended_tx, ended) = watch::channel(false);
        let handle = Arc::new(SessionHandle {
            id,
            name: name.clone(),
            commands: commands_tx,
            state: session.state(),
            changed: session.changed(),
            clipboards: session.clipboards(),
            graphics: session.graphics(),
            ended,
            clients: AtomicU32::new(0),
            events: session.events(),
        });
        let requests = self.requests.clone();
        let ended_name = name.clone();
        tokio::spawn(
            async move {
                session::drive(session, commands, exits).await;
                let _ = requests.send(Request::Ended {
                    name: ended_name,
                    id,
                });
                ended_tx.send_replace(true);
            }
            .instrument(span),
        );
        tracing::info!(session = %name, "session created");
        self.hub.add_session(Arc::clone(&handle));
        self.sessions.insert(name, Arc::clone(&handle));
        Ok(handle)
    }

    pub fn handle(&mut self, request: Request) {
        match request {
            Request::Attach {
                name,
                cwd,
                area,
                reply,
            } => {
                let handle = match self.live(&name) {
                    Some(handle) => Ok(Arc::clone(handle)),
                    None => {
                        let cwd = if cwd.is_dir() { cwd } else { self.cwd.clone() };
                        self.create(name, cwd, area, &Launch::default())
                    }
                };
                let _ = reply.send(handle);
            }
            Request::List { reply } => {
                let sessions = self
                    .sessions
                    .values()
                    .filter(|handle| !handle.is_ending())
                    .map(|handle| SessionSummary {
                        name: handle.name.clone(),
                        windows: handle.state.borrow().layout.windows().count() as u32,
                        clients: handle.clients.load(Ordering::Acquire),
                    })
                    .collect();
                let _ = reply.send(sessions);
            }
            Request::Kill { name, reply } => {
                let handle = self.live(&name).map(Arc::clone);
                if let Some(handle) = &handle {
                    tracing::info!(session = %name, "killing the session");
                    handle.command(Command::CloseAll);
                }
                let _ = reply.send(handle);
            }
            Request::Find { name, reply } => {
                let _ = reply.send(self.live(&name).map(Arc::clone));
            }
            Request::Spawn {
                name,
                band,
                after,
                launch,
                reply,
            } => match self.live(&name) {
                Some(handle) => handle.command(Command::Spawn {
                    band,
                    after,
                    launch,
                    reply,
                }),
                None => {
                    let _ = reply.send(self.spawn_session(name, band, after, &launch));
                }
            },
            Request::Ended { name, id } => {
                if let Some(handle) = self.sessions.get(&name).filter(|handle| handle.id == id) {
                    handle.events.send(SessionEvent::Ended);
                    self.hub.remove_session(&name, handle);
                    self.sessions.remove(&name);
                    tracing::info!(session = %name, "session removed");
                }
            }
        }
    }

    pub fn terminate(&self) {
        for handle in self.sessions.values() {
            handle.command(Command::CloseAll);
        }
    }

    fn spawn_session(
        &mut self,
        name: SessionName,
        band: Option<BandId>,
        after: Option<WindowId>,
        launch: &Launch,
    ) -> Result<WindowId, String> {
        if band.is_some() {
            return Err(format!("`band`: {name} does not exist yet"));
        }
        if after.is_some() {
            return Err(format!("`after`: {name} does not exist yet"));
        }
        let cwd = launch.cwd.clone().unwrap_or_else(|| self.cwd.clone());
        let handle = self
            .create(name, cwd, session::INITIAL_AREA, launch)
            .map_err(|error| format!("{error:#}"))?;
        let first = handle.state.borrow().layout.windows().next();
        first.ok_or_else(|| format!("{} opened no window", handle.name))
    }

    fn live(&self, name: &SessionName) -> Option<&Arc<SessionHandle>> {
        self.sessions.get(name).filter(|handle| !handle.is_ending())
    }
}
