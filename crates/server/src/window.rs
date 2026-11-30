use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc as std_mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result};
use gband_core::geometry::{CellSize, Size};
use gband_core::input::{Key, Modes, MouseEvent, encode_key, encode_mouse, encode_paste};
use gband_core::layout::WindowId;
use gband_emulator::{Emulator, Grid, query_reply};
use gband_protocol::SessionName;
use gband_protocol::test::SOCKET_VARIABLE;
use portable_pty::{
    ChildKiller, CommandBuilder, ExitStatus, MasterPty, PtySize, native_pty_system,
};
use tokio::sync::{mpsc, watch};
use tracing::Span;

use crate::agent::{self, AgentChange, Tracker};
use crate::process;
use crate::scripting::Taps;
use crate::session::Graphics;

const DRAIN_TIMEOUT: Duration = Duration::from_millis(500);

pub type Checkpoint = <Grid as Emulator>::Checkpoint;

pub enum Input {
    Key(Key),
    Paste(String),
    Mouse(MouseEvent),
    WriteBack(Vec<u8>),
}

pub struct Window {
    terminal: Mutex<Terminal>,
    generation: AtomicU64,
    changed: Arc<watch::Sender<u64>>,
    clipboards: Arc<AtomicU64>,
    graphics: Arc<Graphics>,
    write_back: mpsc::WeakUnboundedSender<Input>,
    agent_dirty: AtomicBool,
}

struct Terminal {
    grid: Grid,
    master: Option<Box<dyn MasterPty + Send>>,
    names: Option<Names>,
    tracker: Option<Tracker>,
    agent_published: bool,
    agent_changed: bool,
    clipboard: Option<(u64, String)>,
    cell: Option<CellSize>,
}

struct Names {
    program: String,
    group: Option<i32>,
    command: String,
    automatic: String,
    manual: Option<String>,
    generation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowNames {
    pub generation: u64,
    pub automatic: String,
    pub manual: Option<String>,
}

impl Terminal {
    fn update_name(&mut self, reread: bool) -> bool {
        let Some(names) = &mut self.names else {
            return false;
        };
        let title_changed = self.grid.take_title_changed();
        let group = self
            .master
            .as_ref()
            .and_then(|master| master.process_group_leader());
        let group_changed = group != names.group;
        if !(reread || title_changed || group_changed) {
            return false;
        }
        if reread || group_changed {
            names.group = group;
            names.command = process::foreground_command(group, &names.program);
            let agent = match process::foreground_args(group) {
                Some(args) => agent::identify(&args),
                None => agent::identify(std::slice::from_ref(&names.command)),
            };
            if self.tracker.as_ref().map(Tracker::agent) != agent {
                self.tracker = agent.map(Tracker::new);
                self.agent_changed = true;
            }
        }
        let automatic = self
            .grid
            .title()
            .map_or_else(|| names.command.clone(), str::to_owned);
        if automatic == names.automatic {
            return false;
        }
        names.automatic = automatic;
        names.generation += 1;
        true
    }
}

pub struct Seen {
    size: Size,
    checkpoint: Checkpoint,
}

pub enum Contents {
    Snapshot(Size, Vec<u8>),
    Update(Vec<u8>),
}

#[derive(Clone)]
pub struct WindowEntry {
    pub window: Arc<Window>,
    pub input: mpsc::UnboundedSender<Input>,
}

pub struct Spawned {
    pub entry: WindowEntry,
    pub killer: Box<dyn ChildKiller + Send + Sync>,
    pub pid: Option<u32>,
    pub exit: watch::Receiver<Option<ExitStatus>>,
}

pub struct WindowExit {
    pub window: WindowId,
    pub status: ExitStatus,
}

pub struct SpawnRequest<'a> {
    pub id: WindowId,
    pub program: &'a [OsString],
    pub cwd: &'a Path,
    pub env: &'a [(String, String)],
    pub socket: &'a Path,
    pub session: &'a SessionName,
    pub size: Size,
    pub taps: &'a Arc<Taps>,
}

impl Window {
    pub fn blank(
        size: Size,
        changed: &Arc<watch::Sender<u64>>,
        clipboards: &Arc<AtomicU64>,
        graphics: &Arc<Graphics>,
    ) -> WindowEntry {
        let (input, mut discarded) = mpsc::unbounded_channel();
        tokio::spawn(async move { while discarded.recv().await.is_some() {} });
        let window = Arc::new(Window {
            terminal: Mutex::new(Terminal {
                grid: Grid::new(size),
                master: None,
                names: None,
                tracker: None,
                agent_published: false,
                agent_changed: false,
                clipboard: None,
                cell: None,
            }),
            generation: AtomicU64::new(0),
            changed: Arc::clone(changed),
            clipboards: Arc::clone(clipboards),
            graphics: Arc::clone(graphics),
            write_back: input.downgrade(),
            agent_dirty: AtomicBool::new(false),
        });
        WindowEntry { window, input }
    }

    pub fn replace(&self, output: &[u8]) {
        {
            let mut terminal = self.terminal.lock().unwrap();
            let mut grid = Grid::new(terminal.grid.size());
            grid.process(output);
            grid.take_write_back();
            terminal.grid = grid;
            self.generation.fetch_add(1, Ordering::AcqRel);
        }
        self.notify();
    }

    pub fn catch_up(&self, seen: Option<&Seen>) -> (u64, Seen, Contents) {
        let terminal = self.terminal.lock().unwrap();
        let grid = &terminal.grid;
        let size = grid.size();
        let contents = match seen {
            Some(seen) if seen.size == size => Contents::Update(grid.diff(&seen.checkpoint)),
            _ => Contents::Snapshot(size, grid.snapshot()),
        };
        let seen = Seen {
            size,
            checkpoint: grid.checkpoint(),
        };
        (self.generation.load(Ordering::Acquire), seen, contents)
    }

    pub fn clipboard_stamp(&self) -> u64 {
        let terminal = self.terminal.lock().unwrap();
        terminal.clipboard.as_ref().map_or(0, |(stamp, _)| *stamp)
    }

    pub fn clipboard(&self) -> Option<(u64, String)> {
        self.terminal.lock().unwrap().clipboard.clone()
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub fn modes(&self) -> Modes {
        self.terminal.lock().unwrap().grid.modes()
    }

    pub fn names(&self) -> Option<WindowNames> {
        let terminal = self.terminal.lock().unwrap();
        let names = terminal.names.as_ref()?;
        Some(WindowNames {
            generation: names.generation,
            automatic: names.automatic.clone(),
            manual: names.manual.clone(),
        })
    }

    pub fn refresh_name(&self) {
        let changed = {
            let mut terminal = self.terminal.lock().unwrap();
            let changed = terminal.update_name(true);
            self.mark_agent(&mut terminal);
            changed
        };
        if changed {
            self.notify();
        }
    }

    pub fn check_agent(&self, now: Instant, focused: bool) -> Option<AgentChange> {
        if !self.agent_dirty.swap(false, Ordering::AcqRel) {
            return None;
        }
        let mut terminal = self.terminal.lock().unwrap();
        let terminal = &mut *terminal;
        let Some(tracker) = &mut terminal.tracker else {
            return std::mem::take(&mut terminal.agent_published).then_some(AgentChange::Removed);
        };
        let lines = terminal.grid.bottom_lines(agent::SCREEN_LINES);
        let title = terminal.grid.title().unwrap_or_default();
        let screen = agent::screen_state(tracker.agent(), title, &lines);
        let change = tracker.observe(screen, now, focused);
        if tracker.holding() {
            self.agent_dirty.store(true, Ordering::Release);
        }
        let agent = tracker.agent();
        change.map(|state| {
            terminal.agent_published = true;
            AgentChange::Set(agent, state)
        })
    }

    pub fn agent_seen(&self) -> Option<AgentChange> {
        let mut terminal = self.terminal.lock().unwrap();
        let tracker = terminal.tracker.as_mut()?;
        let agent = tracker.agent();
        tracker.seen().map(|state| AgentChange::Set(agent, state))
    }

    fn mark_agent(&self, terminal: &mut Terminal) {
        if terminal.tracker.is_some() || std::mem::take(&mut terminal.agent_changed) {
            self.agent_dirty.store(true, Ordering::Release);
        }
    }

    pub fn rename(&self, manual: Option<String>) {
        {
            let mut terminal = self.terminal.lock().unwrap();
            let Some(names) = &mut terminal.names else {
                return;
            };
            if names.manual == manual {
                return;
            }
            names.manual = manual;
            names.generation += 1;
        }
        self.notify();
    }

    pub fn foreground_group(&self) -> Option<i32> {
        self.terminal
            .lock()
            .unwrap()
            .master
            .as_ref()?
            .process_group_leader()
    }

    pub fn resize(&self, size: Size) {
        let Size { cols, rows } = size;
        if cols == 0 || rows == 0 {
            return;
        }
        let cell = self.graphics.cell_size();
        {
            let mut terminal = self.terminal.lock().unwrap();
            let resized = terminal.grid.size() != size;
            if !resized && terminal.cell == cell {
                return;
            }
            if let Some(master) = &terminal.master
                && let Err(error) = master.resize(pty_size(size, cell))
            {
                tracing::warn!("cannot resize the PTY to {cols}x{rows}: {error:#}");
                return;
            }
            terminal.cell = cell;
            if !resized {
                return;
            }
            terminal.grid.resize(size);
            self.generation.fetch_add(1, Ordering::AcqRel);
        }
        tracing::debug!("PTY resized to {cols}x{rows}");
        self.notify();
    }

    fn process(&self, id: WindowId, bytes: &[u8]) {
        {
            let mut terminal = self.terminal.lock().unwrap();
            terminal
                .grid
                .answer_graphics_queries(self.graphics.supported());
            terminal
                .grid
                .set_sixel_supported(self.graphics.sixel_supported());
            terminal.grid.set_cell_size(self.graphics.cell_size());
            terminal.grid.process(bytes);
            let forwarded: Vec<Vec<u8>> = terminal
                .grid
                .take_graphics()
                .into_iter()
                .filter(|sequence| query_reply(sequence).is_none())
                .collect();
            if !forwarded.is_empty() {
                self.graphics.forward(id, forwarded);
            }
            let sixel = terminal.grid.take_sixel();
            if !sixel.is_empty() {
                self.graphics.forward_sixel(id, sixel);
            }
            if let Some(text) = terminal.grid.take_clipboard() {
                let stamp = self.clipboards.fetch_add(1, Ordering::AcqRel) + 1;
                terminal.clipboard = Some((stamp, text));
            }
            terminal.update_name(false);
            self.mark_agent(&mut terminal);
            self.generation.fetch_add(1, Ordering::AcqRel);
            let write_back = terminal.grid.take_write_back();
            if !write_back.is_empty()
                && let Some(sender) = self.write_back.upgrade()
            {
                let _ = sender.send(Input::WriteBack(write_back));
            }
        }
        self.notify();
    }

    fn notify(&self) {
        self.changed.send_modify(|generation| *generation += 1);
    }
}

pub fn spawn(
    request: SpawnRequest<'_>,
    changed: &Arc<watch::Sender<u64>>,
    clipboards: &Arc<AtomicU64>,
    graphics: &Arc<Graphics>,
    exits: mpsc::UnboundedSender<WindowExit>,
) -> Result<Spawned> {
    let SpawnRequest {
        id,
        program,
        cwd,
        env,
        socket,
        session,
        size,
        taps,
    } = request;
    let cell = graphics.cell_size();
    let pair = native_pty_system()
        .openpty(pty_size(size, cell))
        .context("cannot open a PTY")?;

    let mut command = CommandBuilder::from_argv(program.to_vec());
    for (name, value) in env {
        command.env(name, value);
    }
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    command.env("GBAND", socket);
    command.env("GBAND_SESSION", session.as_str());
    command.env("GBAND_WINDOW", id.to_string());
    command.env_remove(SOCKET_VARIABLE);
    command.env_remove(gband_lua::removed::VARIABLE);
    command.cwd(cwd);
    let mut child = pair
        .slave
        .spawn_command(command)
        .with_context(|| format!("cannot start {}", display_argv(program)))?;
    drop(pair.slave);
    let pid = child.process_id();
    let killer = child.clone_killer();
    tracing::info!(window = %id, pid, "started {}", display_argv(program));

    let reader = pair
        .master
        .try_clone_reader()
        .context("cannot read the PTY")?;
    let writer = pair.master.take_writer().context("cannot write the PTY")?;
    let (input, receiver) = mpsc::unbounded_channel();
    let program_name = program
        .first()
        .map(|program| program.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut terminal = Terminal {
        grid: Grid::new(size),
        master: Some(pair.master),
        names: Some(Names {
            program: program_name,
            command: String::new(),
            group: None,
            automatic: String::new(),
            manual: None,
            generation: 0,
        }),
        tracker: None,
        agent_published: false,
        agent_changed: false,
        clipboard: None,
        cell,
    };
    terminal.update_name(true);
    let agent_dirty = AtomicBool::new(std::mem::take(&mut terminal.agent_changed));
    let window = Arc::new(Window {
        terminal: Mutex::new(terminal),
        generation: AtomicU64::new(0),
        changed: Arc::clone(changed),
        clipboards: Arc::clone(clipboards),
        graphics: Arc::clone(graphics),
        write_back: input.downgrade(),
        agent_dirty,
    });

    let (drained_tx, drained) = std_mpsc::channel::<()>();
    let output_window = Arc::clone(&window);
    let tap = Tap {
        taps: Arc::clone(taps),
        session: session.clone(),
        window: id,
    };
    thread::spawn(move || {
        read_output(reader, &output_window, &tap);
        drop(drained_tx);
    });

    let (exit_tx, exit) = watch::channel(None);
    let span = Span::current();
    thread::spawn(move || {
        let _span = span.enter();
        let status = child.wait().unwrap_or_else(|error| {
            tracing::warn!("cannot wait for the program: {error:#}");
            ExitStatus::with_exit_code(1)
        });
        exit_tx.send_replace(Some(status.clone()));
        let _ = drained.recv_timeout(DRAIN_TIMEOUT);
        let _ = exits.send(WindowExit { window: id, status });
    });

    spawn_input(Arc::clone(&window), receiver, writer);
    Ok(Spawned {
        entry: WindowEntry { window, input },
        killer,
        pid,
        exit,
    })
}

struct Tap {
    taps: Arc<Taps>,
    session: SessionName,
    window: WindowId,
}

fn read_output(mut reader: Box<dyn Read + Send>, window: &Window, tap: &Tap) {
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                tap.taps.output(&tap.session, tap.window, &buffer[..n]);
                window.process(tap.window, &buffer[..n]);
            }
        }
    }
}

fn spawn_input(
    window: Arc<Window>,
    mut receiver: mpsc::UnboundedReceiver<Input>,
    mut writer: Box<dyn Write + Send>,
) {
    let span = Span::current();
    thread::spawn(move || {
        let _span = span.enter();
        while let Some(input) = receiver.blocking_recv() {
            let bytes = match input {
                Input::Key(key) => encode_key(key, window.modes()),
                Input::Paste(text) => encode_paste(&text, window.modes()),
                Input::Mouse(event) => encode_mouse(event, window.modes()),
                Input::WriteBack(bytes) => bytes,
            };
            if bytes.is_empty() {
                continue;
            }
            if let Err(error) = writer.write_all(&bytes).and_then(|()| writer.flush()) {
                tracing::warn!("cannot write to the PTY: {error:#}");
                break;
            }
        }
    });
}

fn pty_size(size: Size, cell: Option<CellSize>) -> PtySize {
    let cell = cell.unwrap_or(CellSize::new(0, 0));
    PtySize {
        rows: size.rows,
        cols: size.cols,
        pixel_width: size.cols.saturating_mul(cell.width),
        pixel_height: size.rows.saturating_mul(cell.height),
    }
}

fn display_argv(program: &[OsString]) -> String {
    program
        .iter()
        .map(|arg| arg.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ")
}

pub const CLIPBOARD_IMAGE_SUBDIR: &str = "gband-images";
pub const CLIPBOARD_IMAGE_MAX_AGE: Duration = Duration::from_secs(3600);

#[allow(clippy::disallowed_methods)]
pub fn clipboard_image_base(configured: Option<&Path>) -> PathBuf {
    // Not a gband_scratch directory: a forwarded image must outlive the paste until the window
    // program reads its path, so it defaults to the OS temp directory rather than a removable one.
    match configured {
        Some(dir) => dir.to_path_buf(),
        None => std::env::temp_dir(),
    }
}

pub fn write_clipboard_image(base: &Path, mime: &str, data: &[u8]) -> std::io::Result<PathBuf> {
    let dir = base.join(CLIPBOARD_IMAGE_SUBDIR);
    std::fs::create_dir_all(&dir)?;
    prune_clipboard_images(&dir, SystemTime::now(), CLIPBOARD_IMAGE_MAX_AGE);
    let path = dir.join(clipboard_image_name(mime));
    std::fs::write(&path, data)?;
    Ok(path)
}

pub fn prune_clipboard_images(dir: &Path, now: SystemTime, max_age: Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let aged = metadata
            .modified()
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > max_age);
        if aged {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn clipboard_image_name(mime: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let extension = match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        _ => "bin",
    };
    format!("{}-{nanos}-{count}.{extension}", std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank(size: Size) -> WindowEntry {
        Window::blank(
            size,
            &Arc::new(watch::Sender::new(0)),
            &Arc::default(),
            &Arc::default(),
        )
    }

    fn feed(grid: &mut Grid, contents: Contents) {
        match contents {
            Contents::Snapshot(size, bytes) => {
                *grid = Grid::new(size);
                grid.process(&bytes);
            }
            Contents::Update(bytes) => grid.process(&bytes),
        }
    }

    #[test]
    fn pty_pixels_follow_the_cell_size() {
        let size = pty_size(Size::new(80, 24), Some(CellSize::new(10, 20)));
        assert_eq!((size.pixel_width, size.pixel_height), (800, 480));
        let size = pty_size(Size::new(80, 24), None);
        assert_eq!((size.pixel_width, size.pixel_height), (0, 0));
    }

    #[tokio::test]
    async fn replaced_screen_reaches_a_client_as_an_update() {
        let entry = blank(Size::new(20, 5));
        let mut client = Grid::new(Size::new(20, 5));
        entry.window.replace(b"one");
        let (_, seen, contents) = entry.window.catch_up(None);
        feed(&mut client, contents);
        entry.window.replace(b"\x1b[2;1Htwo");
        let (_, _, contents) = entry.window.catch_up(Some(&seen));
        assert!(matches!(contents, Contents::Update(_)));
        feed(&mut client, contents);
        let rows: Vec<String> = client.contents().lines().map(str::to_owned).collect();
        assert_eq!(rows, ["", "two"]);
    }

    #[tokio::test]
    async fn resize_keeps_the_cells_that_fit() {
        let entry = blank(Size::new(20, 5));
        entry.window.replace(b"hello\r\nworld");
        let before = entry.window.generation();
        entry.window.resize(Size::new(3, 1));
        assert!(entry.window.generation() > before);
        let (_, _, contents) = entry.window.catch_up(None);
        let mut client = Grid::new(Size::new(1, 1));
        feed(&mut client, contents);
        assert_eq!(client.size(), Size::new(3, 1));
        assert_eq!(client.contents(), "hel");
    }

    #[tokio::test]
    async fn input_to_a_blank_window_is_discarded() {
        let entry = blank(Size::new(20, 5));
        assert!(entry.input.send(Input::Paste("x".into())).is_ok());
        assert!(entry.window.foreground_group().is_none());
    }
}
