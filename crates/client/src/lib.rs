pub mod animation;
mod bare;
pub mod bindings;
mod channel;
pub mod clipboard;
pub mod color;
mod connect;
pub mod mouse;
pub mod plugin_windows;
mod relay;
pub mod render;
mod requests;
mod ssh;
mod transport;

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{Read, Write, stdin, stdout};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use crossterm::cursor::{Hide, Show};
use crossterm::event::{
    DisableBracketedPaste, EnableBracketedPaste, KeyboardEnhancementFlags,
    PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::style::Print;
use crossterm::terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate};
use crossterm::{execute, queue};
use gband_core::action::{Action, ClientAction, SessionCommand};
use gband_core::geometry::{CellSize, Size, WindowBox, placed};
use gband_core::input::Key;
use gband_core::layout::{
    BandId, FloatingWindow, Launch, Layout, LayoutOptions, Proportion, SessionAction, WindowId,
};
use gband_core::names::shown_names;
use gband_core::terminal_input::{Decoder, TerminalInput};
use gband_core::view::{BandEnds, CenterFocusedColumn, Layer, Scene, View, ViewAction};
use gband_emulator::{Emulator, Grid};
use gband_lua::{
    BandState, Bar, Binding, Border, BorderChars, ClientStyles, Config, ConfigError,
    DecorationInfo, DecorationSpan, Dispatch, Event, Options, Outcome as Ran, Palette,
    PluginManifest, PluginWindowRequest, Requirement as Needed, Runtime, Side, Slot, Version,
    ViewState, WindowInput, WindowName, WindowNames, WindowStates, clipboard_sequence,
};
use gband_protocol::{
    Answer, ClientMessage, ExecutableId, Operation, Requirement, ServerMessage, SessionName, Value,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::Rect;
use ratatui::{DefaultTerminal, Frame, Terminal};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;

use crate::animation::{
    ANIMATIONS_VARIABLE, Animations, Drawn, FRAME, HeldBands, Hold, Presentation, Targets,
    parse_animations,
};
pub use crate::bare::{Bare, Inside, run_bare};
use crate::bindings::{Command, Keymap, Leader, ROOT};
pub use crate::channel::TestChannel;
use crate::channel::{Channel, Served};
use crate::color::ColorSupport;
use crate::connect::terminal_size;
pub use crate::connect::{Connection, connect};
use crate::mouse::{
    Axis, DropPlace, Edges, Geometry, Gesture, Held, Hit, Motion, Pointer, Pressing, Resized,
    Sends, drop_columns, drop_place,
};
use crate::plugin_windows::{OpenRequest, Opened, PluginWindows};
pub use crate::relay::{relay, run_relay};
use crate::render::{
    Lifted, Overlay, Region, RegionKind, Ribbon, Shown, Top, draw_frame, regions, tops,
};
pub use crate::requests::{control, events, kill_session, list_sessions, paste_image};
pub use crate::ssh::{RemoteCommand, SshTransport};
pub use crate::transport::{Link, Transport, UnixTransport};

pub struct ClientConfig {
    pub session: SessionName,
    pub identity: ExecutableId,
    pub replace_mismatched: bool,
    pub kill_command: String,
}

pub type Loader = Arc<dyn Fn() -> Result<Config, ConfigError> + Send + Sync>;

pub struct Configuration {
    pub config: Config,
    pub error: Option<ConfigError>,
    pub loader: Loader,
    pub reloads: mpsc::UnboundedReceiver<Result<Config, ConfigError>>,
    pub channel: Option<TestChannel>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Detached,
    Exited,
    LostServer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub outcome: Outcome,
    pub stale_server: bool,
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("cannot start the async runtime")
}

pub fn run(
    config: ClientConfig,
    transport: impl Transport,
    configuration: Configuration,
) -> Result<Report> {
    let cwd = if transport.remote() {
        PathBuf::new()
    } else {
        std::env::current_dir().context("cannot read the current directory")?
    };
    let animations = parse_animations(std::env::var(ANIMATIONS_VARIABLE).ok().as_deref());
    let mut display = Display::new(terminal_size(), animations);
    display.allow_titles(parse_window_titles(
        std::env::var(WINDOW_TITLES_VARIABLE).ok().as_deref(),
    ));
    display.set_colors(ColorSupport::detect());
    let mut controls = Controls::new(configuration.config, &mut display);
    controls.set_loader(configuration.loader);
    let placed = controls.place_bars(&mut display);
    if let Some(error) = configuration.error {
        display.report_error(error.to_string());
    }
    let prepared = Prepared {
        reloads: configuration.reloads,
        channel: configuration.channel,
        placed,
    };
    runtime()?.block_on(async {
        let report = session(&config, &transport, cwd, display, controls, prepared).await;
        transport.finish().await;
        report
    })
}

async fn session(
    config: &ClientConfig,
    transport: &impl Transport,
    cwd: PathBuf,
    display: Display,
    controls: Controls,
    prepared: Prepared,
) -> Result<Report> {
    let mut connection = connect(config, transport, display.reported_size()).await?;
    let stale_server = connection.stale_server;
    let outcome = {
        let _restore = TerminalGuard::enter()?;
        let mut terminal = ratatui::init();
        let mut input = Input::spawn();
        let probe = input.probe_terminal().await?;
        let graphics = probe.graphics && display.window_graphics;
        let sixel = probe.sixel && display.window_sixel;
        let cell = measured_cell().or(probe.cell);
        input.cell = cell;
        connection
            .send(&ClientMessage::Attach {
                session: config.session.clone(),
                cwd,
                graphics,
                sixel,
                cell,
            })
            .await?;
        tracing::info!(pid = connection.pid, session = %config.session, graphics, sixel, ?cell, "attached");
        request_keyboard_protocols(&mut stdout()).context("cannot request keyboard protocols")?;
        attach(
            &mut terminal,
            &mut connection,
            display,
            controls,
            prepared,
            input,
            &config.session,
        )
        .await?
    };
    tracing::info!("client finished: {outcome:?}");
    Ok(Report {
        outcome,
        stale_server,
    })
}

struct TerminalGuard;

const MOUSE_ON: &str = "\x1b[?1000h\x1b[?1002h\x1b[?1003h\x1b[?1006h";
const MOUSE_OFF: &str = "\x1b[?1006l\x1b[?1003l\x1b[?1002l\x1b[?1000l";

pub fn request_keyboard_protocols<W: Write>(writer: &mut W) -> std::io::Result<()> {
    queue!(
        writer,
        Print("\x1b[>4;1m"),
        PushKeyboardEnhancementFlags(
            KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS
        )
    )?;
    writer.flush()
}

pub fn release_keyboard_protocols<W: Write>(writer: &mut W) -> std::io::Result<()> {
    queue!(writer, PopKeyboardEnhancementFlags, Print("\x1b[>4m"))?;
    writer.flush()
}

impl TerminalGuard {
    fn enter() -> Result<Self> {
        execute!(stdout(), EnableBracketedPaste).context("cannot enable bracketed paste")?;
        execute!(stdout(), Print(MOUSE_ON)).context("cannot enable mouse reporting")?;
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = execute!(stdout(), EndSynchronizedUpdate);
        let _ = execute!(stdout(), Print(MOUSE_OFF));
        let _ = execute!(stdout(), DisableBracketedPaste);
        let _ = release_keyboard_protocols(&mut stdout());
        ratatui::restore();
        let _ = execute!(stdout(), Show);
    }
}

pub const WINDOW_TITLES_VARIABLE: &str = "GBAND_WINDOW_TITLES";

pub fn parse_window_titles(value: Option<&str>) -> bool {
    match value {
        None | Some("on") => true,
        Some("off") => false,
        Some(other) => {
            tracing::warn!("{WINDOW_TITLES_VARIABLE} value {other:?} is not on or off, using on");
            true
        }
    }
}

#[derive(Default)]
struct Decorations {
    spans: HashMap<WindowId, Vec<DecorationSpan>>,
    calls: HashMap<WindowId, (DecorationInfo, u64)>,
}

pub struct Display {
    layout: Arc<Layout>,
    area: Size,
    terminal: Size,
    ribbon: Rect,
    reported: Size,
    bars: Vec<Bar>,
    placed: Vec<Option<Rect>>,
    error_item: bool,
    grids: HashMap<WindowId, Grid>,
    view: Option<View>,
    shown: Option<Vec<WindowId>>,
    reported_focus: Option<Option<WindowId>>,
    presentation: Presentation,
    prefix: Option<Key>,
    policy: CenterFocusedColumn,
    band_ends: BandEnds,
    banner: Option<String>,
    errors: Vec<String>,
    from_server: Vec<bool>,
    colors: ColorSupport,
    plugin_windows: PluginWindows,
    states: Arc<WindowStates>,
    names: HashMap<WindowId, (String, Option<String>)>,
    shown_names: Arc<WindowNames>,
    titles_allowed: bool,
    window_titles: bool,
    window_clipboard: bool,
    window_graphics: bool,
    window_sixel: bool,
    sixel: Vec<(WindowId, u16, u16, Vec<u8>)>,
    cell: Option<CellSize>,
    ready: bool,
    tile_border: Border,
    floating_border: Border,
    focused_tile_chars: BorderChars,
    focused_floating_chars: BorderChars,
    styles: ClientStyles,
    palette: Palette,
    settings_line: Option<u32>,
    settings_waits: bool,
    pointer: Pointer,
    regions: Vec<Region>,
    framed: bool,
    drawn: Option<Drawn>,
    decorations: Decorations,
    multi: bool,
}

impl Display {
    pub fn new(terminal: Size, animations: Animations) -> Self {
        Self {
            layout: Arc::new(Layout::new()),
            area: terminal,
            terminal,
            ribbon: Rect::new(0, 0, terminal.cols, terminal.rows),
            reported: terminal,
            bars: Vec::new(),
            placed: Vec::new(),
            error_item: false,
            grids: HashMap::new(),
            view: None,
            shown: None,
            reported_focus: None,
            presentation: Presentation::new(animations),
            prefix: None,
            policy: CenterFocusedColumn::default(),
            band_ends: BandEnds::default(),
            banner: None,
            errors: Vec::new(),
            from_server: Vec::new(),
            colors: ColorSupport::default(),
            plugin_windows: PluginWindows::new(),
            states: Arc::new(WindowStates::new()),
            names: HashMap::new(),
            shown_names: Arc::new(WindowNames::new()),
            titles_allowed: true,
            window_titles: true,
            window_clipboard: true,
            window_graphics: true,
            window_sixel: true,
            sixel: Vec::new(),
            cell: None,
            ready: false,
            tile_border: Border::default(),
            floating_border: Border::default(),
            focused_tile_chars: BorderChars::default(),
            focused_floating_chars: BorderChars::default(),
            styles: ClientStyles::default(),
            palette: Palette::default(),
            settings_line: None,
            settings_waits: false,
            pointer: Pointer::default(),
            regions: Vec::new(),
            framed: false,
            drawn: None,
            decorations: Decorations::default(),
            multi: false,
        }
    }

    pub fn copy_buffer(&self) -> &str {
        &self.pointer.copy_buffer
    }

    pub fn selection(&self) -> Option<crate::render::Selected> {
        self.pointer
            .selection
            .filter(|selection| selection.anchor != selection.head)
            .map(|selection| selection.selected())
    }

    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    pub fn hit(&mut self, col: u16, row: u16, now: Instant) -> Hit {
        if !self.framed {
            self.regions = self.current_regions(now);
        }
        let band = self.view.as_ref().map_or(BandId(0), View::band);
        mouse::hit(
            &self.regions,
            self.ribbon,
            band,
            |window| self.plugin_windows.plugin_window_of(window),
            col,
            row,
        )
    }

    fn region_of(&self, window: WindowId) -> Option<Region> {
        self.regions
            .iter()
            .rev()
            .find(|region| {
                region.window == Some(window) && !matches!(region.kind, RegionKind::PluginFloat(_))
            })
            .copied()
    }

    fn pend(&mut self, change: impl FnOnce(&mut Geometry)) {
        if let Some(sends) = &mut self.pointer.sends {
            change(&mut sends.pending);
        }
    }

    fn floating_box(&self, window: WindowId) -> Option<WindowBox> {
        let floating = self.layout.floating(window)?;
        Some(
            self.pointer
                .floating
                .filter(|moved| moved.window == window)
                .unwrap_or_else(|| placed(floating, self.area)),
        )
    }

    fn window_motion(
        &self,
        kind: ClientAction,
        window: WindowId,
        region: Region,
        edges: Edges,
        travel: i64,
    ) -> Option<Motion> {
        match (kind, region.kind) {
            (ClientAction::DragWindow, RegionKind::Floating) => Some(Motion::MoveFloating {
                window,
                origin: self.floating_box(window)?,
            }),
            (
                ClientAction::DragWindow,
                RegionKind::Tile { .. } | RegionKind::TabSegment { .. } | RegionKind::Lifted,
            ) => Some(Motion::Lift {
                window,
                region,
                drawn: self
                    .drawn
                    .as_ref()
                    .and_then(|drawn| drawn.tiles.get(&window).copied()),
                columns: drop_columns(&self.regions, self.view.as_ref()?.band()),
                lifted: false,
            }),
            (ClientAction::DragResize(_), RegionKind::Floating) => Some(Motion::Resize {
                target: Resized::Floating {
                    window,
                    origin: self.floating_box(window)?,
                },
                edges,
            }),
            (
                ClientAction::DragResize(_),
                RegionKind::Tile { .. } | RegionKind::TabSegment { .. } | RegionKind::Lifted,
            ) => Some(Motion::Resize {
                target: Resized::Tile {
                    window,
                    width: region.width,
                    height: region.height,
                    travel,
                },
                edges,
            }),
            _ => None,
        }
    }

    fn initial_sends(&self, gesture: &Gesture) -> Option<Sends> {
        let (window, sent) = match &gesture.motion {
            Motion::MoveFloating { window, origin } => (
                *window,
                Geometry {
                    position: Some((origin.x, origin.y)),
                    ..Geometry::default()
                },
            ),
            Motion::Resize {
                target: Resized::Floating { window, origin },
                ..
            } => (
                *window,
                Geometry {
                    position: Some((origin.x, origin.y)),
                    width: Some(origin.width),
                    height: Some(origin.height),
                },
            ),
            Motion::Resize {
                target:
                    Resized::Tile {
                        window,
                        width,
                        height,
                        ..
                    },
                ..
            } => (
                *window,
                Geometry {
                    position: None,
                    width: Some(*width),
                    height: Some(*height),
                },
            ),
            _ => return None,
        };
        Some(Sends {
            window,
            pending: Geometry::default(),
            sent,
        })
    }

    fn drop_action(&self, window: WindowId, place: DropPlace) -> Option<SessionAction> {
        let view = self.view.as_ref()?;
        let band = self.layout.band(view.band())?;
        let column = band.columns.get(place.column)?;
        let reference = match place.window {
            Some(reference) => reference,
            None => {
                let others: Vec<WindowId> = column
                    .windows
                    .iter()
                    .copied()
                    .filter(|&other| other != window)
                    .collect();
                view.recent_in(&others)?
            }
        };
        let action = SessionAction::MoveToPlace {
            window,
            reference,
            place: place.place,
        };
        let mut moved = (*self.layout).clone();
        let changed = !moved
            .apply(action.clone(), self.area, &LayoutOptions::default())
            .is_empty();
        changed.then_some(action)
    }

    fn overlay(&self) -> Overlay {
        let lifted = match self.pointer.gesture() {
            Some(
                gesture @ Gesture {
                    motion:
                        Motion::Lift {
                            window,
                            region,
                            columns,
                            lifted: true,
                            ..
                        },
                    ..
                },
            ) => {
                let cell = self.pointer.last_cell.unwrap_or(gesture.press);
                let (dx, dy) = gesture.moved(cell);
                let outline = drop_place(
                    columns,
                    *window,
                    self.ribbon,
                    i64::from(cell.0),
                    i64::from(cell.1),
                )
                .map(|place| place.outline);
                Some(Lifted {
                    window: *window,
                    x: region.x + dx,
                    y: region.y + dy,
                    width: region.width,
                    height: region.height,
                    outline,
                })
            }
            _ => None,
        };
        Overlay {
            selection: self.selection(),
            lifted,
            floating: self.pointer.floating,
        }
    }

    fn held_top(&self, band: BandId, dy: i64) -> Option<(i64, i64)> {
        let index = self.layout.band_index(band)? as i64;
        let height = i64::from(self.ribbon.height);
        let last = self.layout.bands().len() as i64 - 1;
        Some((
            index * height,
            (index * height - dy).clamp(0, last * height),
        ))
    }

    fn hold_bands(&mut self, band: BandId, dy: i64) {
        let (Some(view), Some((viewed, top))) = (&self.view, self.held_top(band, dy)) else {
            return;
        };
        let toward = match top.cmp(&viewed) {
            Ordering::Greater => Some(ViewAction::BandDown),
            Ordering::Less => Some(ViewAction::BandUp),
            Ordering::Equal => None,
        };
        let peek = toward.map(|action| {
            let mut neighbour = view.clone();
            neighbour.apply(action, self.scene());
            (
                neighbour.band(),
                neighbour.travel(),
                neighbour.strip(self.scene()),
            )
        });
        self.presentation.hold(Hold {
            vertical: Some(HeldBands { top, peek }),
            ..Hold::default()
        });
    }

    fn release_bands(&mut self, band: BandId, dy: i64, now: Instant) {
        let Some((viewed, top)) = self.held_top(band, dy) else {
            return;
        };
        let height = i64::from(self.ribbon.height).max(1);
        let middle = (top + height / 2) / height * height;
        let action = match middle.cmp(&viewed) {
            Ordering::Greater => ViewAction::BandDown,
            Ordering::Less => ViewAction::BandUp,
            Ordering::Equal => return self.presentation.release_bands(now),
        };
        self.presentation.hold(Hold::default());
        self.view_action(action);
    }

    fn end_gesture_for_layout(&mut self) {
        if let Some(gesture) = self.pointer.gesture().cloned()
            && let Motion::Slide {
                axis: Some(Axis::Vertical { band }),
                ..
            } = gesture.motion
        {
            if self.layout.band_index(band).is_some() {
                let (_, dy) = gesture.moved(self.pointer.last_cell.unwrap_or(gesture.press));
                self.hold_bands(band, dy);
            } else {
                self.pointer.held = Held::Free;
                self.presentation.hold(Hold::default());
            }
        }
        if let Some(window) = self.pointer.gesture().and_then(Gesture::window)
            && self.hidden(window)
        {
            self.pointer.held = Held::Free;
            self.pointer.sends = None;
            self.pointer.floating = None;
            self.presentation.hold(Hold::default());
            if let Some(view) = &mut self.view {
                view.unpin();
            }
        }
        if self.pointer.gesture().is_none() && self.pointer.sends.is_none() {
            self.pointer.floating = None;
        }
        if let Some(selection) = self.pointer.selection
            && self.hidden(selection.window)
        {
            self.pointer.selection = None;
        }
    }

    fn hidden(&self, window: WindowId) -> bool {
        !self.layout.contains(window) || self.view.as_ref().is_some_and(|view| view.hidden(window))
    }

    pub fn is_ready(&self) -> bool {
        self.ready
    }

    pub fn window_state(&self, window: WindowId) -> Option<&BTreeMap<String, Value>> {
        self.states.get(&window)
    }

    fn set_state(&mut self, window: WindowId, key: String, value: Option<Value>) -> Option<Value> {
        let states = Arc::make_mut(&mut self.states);
        let state = states.entry(window).or_default();
        let previous = match value {
            Some(value) => state.insert(key, value),
            None => state.remove(&key),
        };
        if state.is_empty() {
            states.remove(&window);
        }
        previous
    }

    pub fn window_name(&self, window: WindowId) -> Option<&WindowName> {
        self.shown_names.get(&window)
    }

    pub fn allow_titles(&mut self, allowed: bool) {
        self.titles_allowed = allowed;
    }

    fn name_windows(&mut self) {
        let current: HashMap<WindowId, String> = self
            .names
            .iter()
            .map(|(&window, (automatic, manual))| {
                (window, manual.clone().unwrap_or_else(|| automatic.clone()))
            })
            .collect();
        let mut shown = WindowNames::new();
        for band in self.layout.bands() {
            for (window, name) in shown_names(band, &current) {
                let manual = self.names[&window].1.clone();
                shown.insert(
                    window,
                    WindowName {
                        shown: name,
                        manual,
                    },
                );
            }
        }
        if *self.shown_names != shown {
            self.shown_names = Arc::new(shown);
        }
    }

    pub fn plugin_windows(&self) -> &PluginWindows {
        &self.plugin_windows
    }

    pub fn focused_plugin_window(&self) -> Option<u32> {
        self.plugin_windows.focused_float().or_else(|| {
            self.focused()
                .and_then(|window| self.plugin_windows.plugin_window_of(window))
        })
    }

    pub fn grid_size(&self, window: WindowId) -> Option<Size> {
        self.grids.get(&window).map(Grid::size)
    }

    pub fn configure(&mut self, options: &Options) {
        self.prefix = Some(options.prefix);
        self.policy = options.center_focused_column;
        self.tile_border = options.tile_border.clone();
        self.floating_border = options.floating_border.clone();
        self.focused_tile_chars = options.focused_tile_border_chars.clone();
        self.focused_floating_chars = options.focused_floating_border_chars.clone();
        self.window_titles = options.window_titles;
        self.window_clipboard = options.window_clipboard;
        self.window_graphics = options.window_graphics;
        self.window_sixel = options.window_sixel;
        self.presentation.set_animations(options.animations);
        self.presentation
            .set_speed(options.animation_speed, Instant::now());
        let ends = std::mem::replace(&mut self.band_ends, options.band_ends);
        if let Some(view) = &mut self.view {
            view.set_center_focused_column(self.policy);
            view.set_band_ends(self.band_ends);
        }
        if ends != self.band_ends {
            self.with_view(View::sync);
        }
    }

    pub fn set_colors(&mut self, colors: ColorSupport) {
        self.colors = colors;
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    pub fn client_styles(&self) -> &ClientStyles {
        &self.styles
    }

    fn take_look(&mut self, runtime: &Runtime) {
        if let Some(palette) = runtime.take_palette() {
            self.palette = palette;
        }
        if let Some(styles) = runtime.take_client_styles() {
            self.styles = styles;
        }
        if let Some(line) = runtime.take_settings_reopen() {
            self.settings_line = Some(line);
        }
    }

    pub fn colors(&self) -> ColorSupport {
        self.colors
    }

    pub fn reported_size(&self) -> Size {
        self.ribbon_size()
    }

    pub fn set_cell_size(&mut self, cell: Option<CellSize>) {
        self.cell = cell;
    }

    pub fn take_sixel_writes(&mut self) -> Vec<u8> {
        let mut bytes = Vec::new();
        for (window, row, col, data) in std::mem::take(&mut self.sixel) {
            let Some(region) = self.regions.iter().rev().find(|region| {
                region.window == Some(window)
                    && matches!(
                        region.kind,
                        RegionKind::Tile { .. } | RegionKind::Lifted | RegionKind::Floating
                    )
            }) else {
                continue;
            };
            let (x, y) = region.content_origin();
            let (cols, rows) = region.content_size();
            if col == 0 || row == 0 || col > cols || row > rows {
                continue;
            }
            let (x, y) = (x + i64::from(col) - 1, y + i64::from(row) - 1);
            let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y)) else {
                continue;
            };
            if !region.contains(x, y) {
                continue;
            }
            bytes.extend_from_slice(format!("\x1b7\x1b[{};{}H", y + 1, x + 1).as_bytes());
            bytes.extend_from_slice(&data);
            bytes.extend_from_slice(b"\x1b8");
        }
        bytes
    }

    fn report(&mut self) -> Option<Size> {
        let size = self.ribbon_size();
        (std::mem::replace(&mut self.reported, size) != size).then_some(size)
    }

    pub fn ribbon_area(&self) -> Rect {
        self.ribbon
    }

    fn ribbon_size(&self) -> Size {
        Size::new(self.ribbon.width, self.ribbon.height)
    }

    pub fn bars(&self) -> impl Iterator<Item = (&Bar, Rect)> {
        self.bars
            .iter()
            .zip(&self.placed)
            .filter_map(|(bar, placed)| placed.map(|placed| (bar, placed)))
    }

    pub fn set_error_item(&mut self, shown: bool) {
        self.error_item = shown;
    }

    fn place_bars(&mut self) -> bool {
        let slots: Vec<Slot> = self.bars.iter().map(|bar| bar.slot).collect();
        let (placed, ribbon) = gband_lua::bars::place(&slots, self.terminal.cols);
        let rows = self.terminal.rows;
        self.placed = placed
            .into_iter()
            .map(|columns| columns.map(|columns| Rect::new(columns.col, 0, columns.width, rows)))
            .collect();
        let ribbon = Rect::new(ribbon.col, 0, ribbon.width, rows);
        std::mem::replace(&mut self.ribbon, ribbon) != ribbon
    }

    pub fn set_size(&mut self, terminal: Size) -> Option<Size> {
        let resized = std::mem::replace(&mut self.terminal, terminal) != terminal;
        let moved = self.place_bars();
        if resized || moved {
            self.presentation.snap();
            self.with_view(View::sync);
        }
        self.report()
    }

    pub fn set_bars(&mut self, bars: Vec<Bar>) -> Option<Size> {
        self.bars = bars;
        if self.place_bars() {
            self.presentation.snap();
            self.with_view(View::sync);
        }
        self.report()
    }

    fn tiled_beside(&self, window: WindowId) -> Option<WindowId> {
        let band = self.layout.bands().iter().find(|band| band.holds(window))?;
        self.view.as_ref()?.tiled_in(band)
    }

    pub fn view_state(&self, table: &str) -> ViewState {
        let bands = self.layout.bands();
        let viewed = match &self.view {
            Some(view) => Some(view.band()),
            None => bands.first().map(|band| band.id),
        };
        let index = viewed.and_then(|id| bands.iter().position(|band| band.id == id));
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        ViewState {
            table: table.to_owned(),
            band: BandState {
                number: viewed.map_or(0, |id| id.0),
                index: index.map_or(0, |index| count(index + 1)),
                count: count(bands.len()),
            },
            window: self.focused().map(|window| window.0),
            width: self.terminal.cols,
            height: self.terminal.rows,
            error: self.banner.clone(),
            errors: self.errors.clone(),
            layout: Arc::clone(&self.layout),
            area: self.area,
            ribbon: self.ribbon_size(),
            states: Arc::clone(&self.states),
            names: Arc::clone(&self.shown_names),
            minimized: self
                .view
                .as_ref()
                .map(|view| view.minimized().clone())
                .unwrap_or_default(),
            last_focus: self
                .view
                .as_ref()
                .map(|view| {
                    view.last_focus()
                        .iter()
                        .map(|(&window, &tick)| (window, tick))
                        .collect()
                })
                .unwrap_or_default(),
            peek: self
                .view
                .as_ref()
                .is_some_and(|view| view.peeked().is_some()),
            multi: self.multi,
        }
    }

    pub fn banner(&self) -> Option<&str> {
        self.banner.as_deref()
    }

    pub fn errors(&self) -> &[String] {
        &self.errors
    }

    pub fn own_errors(&self) -> Vec<String> {
        self.errors
            .iter()
            .zip(&self.from_server)
            .filter(|(_, from_server)| !**from_server)
            .map(|(error, _)| error.clone())
            .collect()
    }

    pub fn report_error(&mut self, error: String) {
        self.push_error(error, false);
    }

    pub fn report_server_error(&mut self, error: String) {
        self.push_error(error, true);
    }

    fn push_error(&mut self, error: String, from_server: bool) {
        self.errors.push(error.clone());
        self.from_server.push(from_server);
        self.banner = Some(error);
    }

    pub fn clear_errors(&mut self) {
        self.errors.clear();
        self.from_server.clear();
        self.banner = None;
    }

    pub fn report_shown(&mut self) -> Option<ClientMessage> {
        let shown = self.view.as_ref()?.shown(self.scene());
        if self.shown.as_ref() == Some(&shown) {
            return None;
        }
        self.shown = Some(shown.clone());
        Some(ClientMessage::Shown(shown))
    }

    pub fn report_focused(&mut self) -> Option<ClientMessage> {
        let focused = self.view.as_ref()?.focused();
        if self.reported_focus == Some(focused) {
            return None;
        }
        self.reported_focus = Some(focused);
        Some(ClientMessage::Focused(focused))
    }

    pub fn focused(&self) -> Option<WindowId> {
        self.view.as_ref().and_then(View::focused)
    }

    pub fn camera(&self) -> Option<i64> {
        self.view.as_ref().map(View::camera)
    }

    pub fn observe(&self) -> Option<Observed> {
        let view = self.view.as_ref()?;
        Some(Observed {
            focused: view.focused(),
            band: view.band(),
            windows: self
                .layout
                .bands()
                .iter()
                .flat_map(|band| band.windows().map(move |window| (window, band.id)))
                .collect(),
            size: self.terminal,
            area: self.area,
            shape: self
                .layout
                .bands()
                .iter()
                .map(|band| {
                    let columns = band
                        .columns
                        .iter()
                        .map(|column| {
                            (
                                column.windows.clone(),
                                column.width,
                                column.full_width,
                                column.tabbed,
                                column.tab_rows,
                            )
                        })
                        .collect();
                    (band.id, columns, band.floating.clone())
                })
                .collect(),
        })
    }

    pub fn apply(&mut self, message: ServerMessage) -> Option<Outcome> {
        match message {
            ServerMessage::Layout { cols, rows, layout } => {
                self.grids.retain(|&window, _| layout.contains(window));
                let previous = Arc::clone(&self.layout);
                if self
                    .states
                    .keys()
                    .any(|&window| previous.contains(window) && !layout.contains(window))
                {
                    Arc::make_mut(&mut self.states)
                        .retain(|&window, _| layout.contains(window) || !previous.contains(window));
                }
                self.names.retain(|&window, _| layout.contains(window));
                self.layout = Arc::new(layout);
                self.name_windows();
                let area = Size::new(cols, rows);
                if area != self.area {
                    self.presentation.snap();
                }
                self.area = area;
                self.end_gesture_for_layout();
                self.sync();
            }
            ServerMessage::Snapshot {
                window,
                cols,
                rows,
                contents,
            } => {
                let mut grid = Grid::new(Size::new(cols, rows));
                grid.process(&contents);
                self.grids.insert(window, grid);
            }
            ServerMessage::Update { window, contents } => match self.grids.get_mut(&window) {
                Some(grid) => grid.process(&contents),
                None => {
                    tracing::warn!(window = %window, "ignoring an update for an unknown window")
                }
            },
            ServerMessage::Focus(window) => {
                self.with_view(|view, scene| view.focus_window(window, scene))
            }
            ServerMessage::WindowName {
                window,
                automatic,
                manual,
            } => {
                if self.layout.contains(window) {
                    self.names.insert(window, (automatic, manual));
                    self.name_windows();
                } else {
                    tracing::debug!(window = %window, "ignoring a name for a window not in the layout");
                }
            }
            ServerMessage::Opened { .. }
            | ServerMessage::Event { .. }
            | ServerMessage::WindowState { .. }
            | ServerMessage::Clipboard { .. }
            | ServerMessage::Graphics { .. }
            | ServerMessage::Sixel { .. }
            | ServerMessage::Result { .. }
            | ServerMessage::Requirements(_)
            | ServerMessage::ServerError(_) => {
                tracing::warn!("ignoring a bridge message outside the controls")
            }
            ServerMessage::Exited => return Some(Outcome::Exited),
            ServerMessage::Reloaded | ServerMessage::Control { .. } => {
                tracing::warn!("ignoring a control message outside the controls")
            }
            ServerMessage::ControlResults(_) => {
                tracing::warn!("ignoring an answer to a request this client did not send");
            }
            ServerMessage::Info { .. } => tracing::warn!("ignoring a repeated server info"),
            ServerMessage::Sessions(_)
            | ServerMessage::Killed
            | ServerMessage::NoSuchSession
            | ServerMessage::Bare(_)
            | ServerMessage::NoSuchWindow { .. }
            | ServerMessage::Watching { .. }
            | ServerMessage::Streamed(_)
            | ServerMessage::Pasted(_) => {
                tracing::warn!("ignoring an answer to a request this client did not send");
            }
        }
        None
    }

    fn sync(&mut self) {
        if self.view.is_none() {
            let mut view = View::with_policy(self.scene(), self.policy);
            view.set_band_ends(self.band_ends);
            view.sync(self.scene());
            self.view = Some(view);
            self.presentation.snap();
        } else {
            self.with_view(View::sync);
        }
    }

    fn view_action(&mut self, action: ViewAction) {
        self.with_view(|view, scene| view.apply(action, scene));
    }

    pub fn present(&mut self, now: Instant) -> Option<Drawn> {
        let view = self.view.as_ref()?;
        let targets = Targets::new(&self.layout, self.area, view, self.ribbon_size());
        self.presentation.update(now, &targets);
        Some(self.presentation.drawn(now))
    }

    fn ribbon<'a>(&'a self, view: &'a View, drawn: &'a Drawn) -> Ribbon<'a> {
        Ribbon {
            layout: &self.layout,
            area: self.area,
            view,
            grids: &self.grids,
            drawn,
            region: self.ribbon,
            tile_border: &self.tile_border,
            floating_border: &self.floating_border,
            focused_tile_chars: &self.focused_tile_chars,
            focused_floating_chars: &self.focused_floating_chars,
            styles: self.styles,
            palette: self.palette,
            floats: self.plugin_windows.floats(),
            float_focused: self.plugin_windows.focused_float().is_some(),
            colors: self.colors,
            banner: self.banner.as_deref().filter(|_| !self.error_item),
            bars: self.bars().map(|(bar, area)| Shown { bar, area }).collect(),
            overlay: self.overlay(),
            titles: (self.titles_allowed && self.window_titles).then_some(&*self.shown_names),
            decorations: Some(&self.decorations.spans),
        }
    }

    pub fn tops(&mut self, now: Instant) -> Vec<Top> {
        let drawn = self.present(now);
        let (Some(view), Some(drawn)) = (&self.view, &drawn) else {
            return Vec::new();
        };
        let area = Rect::new(0, 0, self.terminal.cols, self.terminal.rows);
        tops(&self.ribbon(view, drawn), area)
    }

    fn current_regions(&mut self, now: Instant) -> Vec<Region> {
        let drawn = self.present(now);
        let (Some(view), Some(drawn)) = (&self.view, &drawn) else {
            return Vec::new();
        };
        let area = Rect::new(0, 0, self.terminal.cols, self.terminal.rows);
        regions(&self.ribbon(view, drawn), area)
    }

    pub fn draw(&mut self, frame: &mut Frame<'_>, now: Instant) {
        let drawn = self.present(now);
        let (Some(view), Some(shown)) = (&self.view, &drawn) else {
            return;
        };
        let ribbon = self.ribbon(view, shown);
        draw_frame(frame, &ribbon);
        let drawn_regions = regions(&ribbon, frame.area());
        self.regions = drawn_regions;
        self.framed = true;
        self.drawn = drawn;
        if let Some(selection) = self.pointer.selection
            && self.region_of(selection.window).is_none()
        {
            self.pointer.selection = None;
        }
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        self.presentation.is_animating(now)
    }

    fn scene(&self) -> Scene<'_> {
        Scene {
            layout: &self.layout,
            area: self.area,
            viewport: self.ribbon_size(),
        }
    }

    fn with_view(&mut self, change: impl FnOnce(&mut View, Scene<'_>)) {
        let scene = Scene {
            layout: &self.layout,
            area: self.area,
            viewport: self.ribbon_size(),
        };
        if let Some(view) = &mut self.view {
            change(view, scene);
        }
    }

    fn input_targets(&self) -> Vec<WindowId> {
        if !self.multi {
            return self.focused().into_iter().collect();
        }
        let viewed = match &self.view {
            Some(view) => Some(view.band()),
            None => self.layout.bands().first().map(|band| band.id),
        };
        viewed
            .and_then(|id| self.layout.band(id))
            .map(|band| band.windows().collect())
            .unwrap_or_default()
    }

    fn send_to_targets(&self, message: impl Fn(WindowId) -> ClientMessage) -> Vec<Step> {
        self.input_targets()
            .into_iter()
            .map(|window| Step::Send(message(window)))
            .collect()
    }
}

#[derive(Debug, PartialEq)]
pub enum Step {
    Send(ClientMessage),
    Write(Vec<u8>),
    Detach,
    Reload,
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observed {
    focused: Option<WindowId>,
    band: BandId,
    windows: BTreeMap<WindowId, BandId>,
    size: Size,
    area: Size,
    shape: Vec<(BandId, Vec<ColumnShape>, Vec<FloatingWindow>)>,
}

type ColumnShape = (Vec<WindowId>, Proportion, bool, bool, Option<u16>);

fn changes(before: Option<Observed>, after: Option<&Observed>) -> Vec<Event> {
    let (Some(before), Some(after)) = (before, after) else {
        return Vec::new();
    };
    let mut events = Vec::new();
    for (&window, &band) in &before.windows {
        if !after.windows.contains_key(&window) {
            events.push(Event::WindowClosed { window, band });
        }
    }
    for (&window, &band) in &after.windows {
        if !before.windows.contains_key(&window) {
            events.push(Event::WindowOpened { window, band });
        }
    }
    if after.shape != before.shape || after.area != before.area {
        events.push(Event::LayoutChanged);
    }
    if after.band != before.band {
        events.push(Event::BandChanged {
            band: after.band,
            previous: before.band,
        });
    }
    if after.focused != before.focused {
        events.push(Event::FocusChanged {
            window: after.focused,
            previous: before.focused,
        });
    }
    if after.size != before.size {
        events.push(Event::TerminalResized {
            cols: after.size.cols,
            rows: after.size.rows,
        });
    }
    events
}

const EVENT_DEPTH: usize = 10;

#[derive(Debug, Default, PartialEq)]
pub struct Received {
    pub steps: Vec<Step>,
    pub outcome: Option<Outcome>,
}

pub struct Controls {
    keymap: Keymap,
    runtime: Runtime,
    leader: Leader,
    refresh_pending: bool,
    plugins: Vec<PluginManifest>,
    pending: Vec<Event>,
    awaiting: Option<String>,
    pressing: Option<Pressing>,
    loader: Loader,
    load: u64,
}

fn unmet(plugins: &[PluginManifest], required: &Requirement) -> Option<ConfigError> {
    let Requirement {
        plugin,
        requirement,
    } = required;
    let needed: Needed = match requirement.parse() {
        Ok(needed) => needed,
        Err(reason) => {
            return Some(ConfigError::new(format!(
                "the server requires the plugin `{plugin}` {requirement} in the client, which is not a requirement: {reason}"
            )));
        }
    };
    let held = plugins
        .iter()
        .find(|manifest| manifest.name == *plugin)
        .and_then(|manifest| manifest.version.clone());
    match held {
        None => Some(ConfigError::new(format!(
            "the server requires the plugin `{plugin}` {requirement} in the client, which does not have it"
        ))),
        Some(version) => {
            let met = version
                .parse::<Version>()
                .is_ok_and(|parsed| needed.is_met_by(parsed));
            (!met).then(|| {
                ConfigError::new(format!(
                    "the server requires the plugin `{plugin}` {requirement} in the client, which has version {version}"
                ))
            })
        }
    }
}

impl Controls {
    pub fn new(config: Config, display: &mut Display) -> Self {
        config
            .runtime
            .set_plugin_window_counter(display.plugin_windows.counter());
        display.configure(&config.options);
        display.take_look(&config.runtime);
        if config.errors.is_empty() {
            display.clear_errors();
        }
        for error in &config.errors {
            display.report_error(error.to_string());
        }
        Self {
            keymap: Keymap::new(&config.options, config.keymap, config.modes),
            runtime: config.runtime,
            leader: Leader::default(),
            refresh_pending: false,
            plugins: config.plugins,
            pending: Vec::new(),
            awaiting: None,
            pressing: None,
            loader: Arc::new(|| Ok(gband_lua::defaults(Side::Client))),
            load: 1,
        }
    }

    pub fn set_loader(&mut self, loader: Loader) {
        self.loader = loader;
    }

    pub fn load_number(&self) -> u64 {
        self.load
    }

    pub fn load(&mut self, display: &mut Display) -> (Option<String>, Vec<Step>) {
        let loaded = (self.loader)();
        let error = loaded.as_ref().err().map(ToString::to_string);
        (error, self.reload(display, loaded))
    }

    pub fn decorate(&mut self, display: &mut Display, now: Instant) -> Vec<Step> {
        let runs = self.runtime.lua_runs();
        let mut kept = std::mem::take(&mut display.decorations);
        let mut failure = None;
        for top in display.tops(now) {
            let info = DecorationInfo {
                window: top.window,
                floating: top.floating,
                focused: top.focused,
                width: top.width,
            };
            let spans = match kept.calls.get(&top.window) {
                Some(&call) if call == (info, runs) => kept.spans.remove(&top.window),
                _ => None,
            };
            let spans = match spans {
                Some(spans) => spans,
                None => match self.runtime.decorations(&info) {
                    Ok(spans) => spans,
                    Err(error) => {
                        failure.get_or_insert(error);
                        Vec::new()
                    }
                },
            };
            display.decorations.spans.insert(top.window, spans);
            display.decorations.calls.insert(top.window, (info, runs));
        }
        let Some(error) = failure else {
            return Vec::new();
        };
        display.decorations = Decorations::default();
        self.report(display, error.to_string());
        self.react(display, Vec::new(), |_, _, _| {})
    }

    pub fn place_bars(&mut self, display: &mut Display) -> Vec<Step> {
        let mut steps = Vec::new();
        self.push_state(display, &mut steps);
        if let Some(bars) = self.runtime.take_bars()
            && display.set_bars(bars).is_some()
        {
            self.push_state(display, &mut steps);
            if let Some(bars) = self.runtime.take_bars() {
                display.set_bars(bars);
            }
        }
        steps
    }

    pub fn attach_when_ready(&mut self, session: &str) {
        self.awaiting = Some(session.to_owned());
    }

    pub fn is_attached(&self) -> bool {
        self.awaiting.is_none()
    }

    fn report(&mut self, display: &mut Display, error: String) {
        tracing::warn!("configuration error: {error}");
        display.report_error(error);
    }

    fn bridge(&mut self, display: &mut Display, message: ServerMessage, steps: &mut Vec<Step>) {
        match message {
            ServerMessage::WindowState { window, key, value } => {
                let previous = display.set_state(window, key.clone(), value.clone());
                if display.ready && previous != value {
                    self.pending.push(Event::WindowStateChanged {
                        window,
                        key,
                        value,
                        previous,
                    });
                }
            }
            ServerMessage::Event {
                name,
                data,
                queued,
                time,
            } => self.pending.push(Event::ServerEvent {
                name,
                data,
                queued,
                time,
            }),
            ServerMessage::Clipboard { window, text } => {
                self.pending.push(Event::WindowClipboard { window, text });
            }
            ServerMessage::Result { call, result } => {
                let outcome = self.runtime.answer(call, result);
                self.apply(display, outcome, steps);
            }
            ServerMessage::Requirements(required) => {
                display.ready = true;
                let errors: Vec<ConfigError> = required
                    .iter()
                    .filter_map(|required| unmet(&self.plugins, required))
                    .collect();
                for error in errors {
                    self.report(display, error.to_string());
                }
                if let Some(session) = self.awaiting.take() {
                    self.refresh_pending = true;
                    self.pending.push(Event::Attached { session });
                }
            }
            ServerMessage::ServerError(error) => {
                let error = format!("server: {error}");
                tracing::warn!("configuration error: {error}");
                display.report_server_error(error);
            }
            _ => {}
        }
    }

    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    pub fn active_table(&self) -> &str {
        self.leader.active()
    }

    pub fn attached(&mut self, display: &mut Display, session: &str) -> Vec<Step> {
        self.refresh_pending = true;
        self.react(
            display,
            vec![Event::Attached {
                session: session.to_owned(),
            }],
            |_, _, _| {},
        )
    }

    pub fn refresh(&mut self, display: &mut Display) -> Vec<Step> {
        self.react(display, Vec::new(), |controls, display, steps| {
            controls.refresh_now(display, steps);
        })
    }

    pub fn next_timer(&self) -> Option<Instant> {
        self.runtime.next_timer()
    }

    pub fn fire_timers(&mut self, display: &mut Display, now: Instant) -> Vec<Step> {
        self.react(display, Vec::new(), |controls, display, steps| {
            controls.push_state(display, steps);
            let outcome = controls.runtime.fire_timers(now);
            controls.apply(display, outcome, steps);
        })
    }

    pub fn receive(
        &mut self,
        display: &mut Display,
        messages: impl IntoIterator<Item = ServerMessage>,
    ) -> Received {
        let mut outcome = None;
        let mut calls = Vec::new();
        let mut reloaded = false;
        let mut copies = Vec::new();
        let mut images = Vec::new();
        let messages: Vec<ServerMessage> = messages
            .into_iter()
            .filter_map(|message| match message {
                ServerMessage::Control { call, operation } => {
                    calls.push((call, operation));
                    None
                }
                ServerMessage::Reloaded => {
                    reloaded = true;
                    None
                }
                message => Some(message),
            })
            .collect();
        let mut steps = self.react(display, Vec::new(), |controls, display, steps| {
            for message in messages {
                if let ServerMessage::Opened { request, window } = message {
                    controls.opened(display, request, window, steps);
                    continue;
                }
                if let ServerMessage::Graphics { data, .. } = message {
                    images.push(data);
                    continue;
                }
                if let ServerMessage::Sixel {
                    window,
                    col,
                    row,
                    data,
                } = message
                {
                    if display.window_sixel {
                        display.sixel.push((window, row, col, data));
                    }
                    continue;
                }
                if let ServerMessage::Clipboard { text, .. } = &message {
                    copies.push(text.clone());
                }
                if matches!(
                    message,
                    ServerMessage::WindowState { .. }
                        | ServerMessage::Event { .. }
                        | ServerMessage::Clipboard { .. }
                        | ServerMessage::Result { .. }
                        | ServerMessage::Requirements(_)
                        | ServerMessage::ServerError(_)
                ) {
                    controls.bridge(display, message, steps);
                    continue;
                }
                outcome = display.apply(message);
                if outcome.is_some() {
                    return;
                }
            }
            controls.track_windows(display, steps);
        });
        if outcome.is_some() {
            return Received {
                steps: Vec::new(),
                outcome,
            };
        }
        if display.window_graphics {
            steps.extend(images.into_iter().map(Step::Write));
        }
        if display.window_clipboard {
            steps.extend(
                copies
                    .iter()
                    .filter_map(|text| clipboard_sequence(text.as_bytes()))
                    .map(Step::Write),
            );
        }
        if reloaded {
            steps.extend(self.server_reloaded(display));
        }
        for (call, operation) in calls {
            let (answer, more) = self.control(display, operation);
            steps.extend(more);
            steps.push(Step::Send(ClientMessage::ControlAnswer { call, answer }));
        }
        Received {
            steps,
            outcome: None,
        }
    }

    fn control(&mut self, display: &mut Display, operation: Operation) -> (Answer, Vec<Step>) {
        match operation {
            Operation::Reload => {
                let (error, steps) = self.load(display);
                (
                    Answer::Loaded {
                        load: self.load,
                        error,
                    },
                    steps,
                )
            }
            Operation::Errors => (
                Answer::Errors {
                    load: self.load,
                    errors: display.own_errors(),
                },
                Vec::new(),
            ),
            Operation::Eval { source, args } => {
                let (result, steps) = self.eval(display, &source, &args);
                (Answer::Values(result), steps)
            }
            Operation::Command { name, args } => {
                let mut answer = Err(format!("the command `{name}` did not run"));
                let steps = self.react(display, Vec::new(), |controls, display, steps| {
                    let (result, outcome) = controls.runtime.client_command(&name, &args);
                    answer = result;
                    controls.apply(display, outcome, steps);
                });
                (Answer::Values(answer.map(|value| vec![value])), steps)
            }
        }
    }

    pub fn forced_reload(&mut self, display: &mut Display) -> Vec<Step> {
        display.settings_waits = display.settings_line.is_some();
        let (_, mut steps) = self.load(display);
        steps.push(Step::Send(ClientMessage::Reload));
        steps
    }

    fn server_reloaded(&mut self, display: &mut Display) -> Vec<Step> {
        if !std::mem::take(&mut display.settings_waits) {
            return Vec::new();
        }
        let Some(line) = display.settings_line.take() else {
            return Vec::new();
        };
        self.react(display, Vec::new(), |controls, display, steps| {
            let outcome = controls.runtime.open_settings(line);
            controls.apply(display, outcome, steps);
        })
    }

    pub fn resize(&mut self, display: &mut Display, terminal: Size) -> Vec<Step> {
        self.react(display, Vec::new(), |_, display, steps| {
            if let Some(size) = display.set_size(terminal) {
                steps.push(resize_step(display, size));
            }
        })
    }

    pub fn press(&mut self, display: &mut Display, key: Key) -> Vec<Step> {
        self.react(display, Vec::new(), |controls, display, steps| {
            let released = controls.runtime.release_plugin_windows();
            controls.apply(display, released, steps);
            match controls.leader.handle(&controls.keymap, key) {
                Command::Send(key) => match display.focused_plugin_window() {
                    Some(plugin_window) => {
                        let outcome = controls.runtime.plugin_window_key(plugin_window, key);
                        controls.apply(display, outcome, steps);
                    }
                    None => steps.extend(dispatch(
                        display,
                        Action::Client(ClientAction::SendKey(key)),
                    )),
                },
                Command::Run(Binding::Action(action)) => {
                    controls.run_action(display, action, steps)
                }
                Command::Run(Binding::Callback(callback)) => {
                    let outcome = controls.runtime.call(callback);
                    controls.apply(display, outcome, steps);
                }
                Command::Discard => {}
            }
        })
    }

    pub fn eval(
        &mut self,
        display: &mut Display,
        source: &str,
        args: &[Value],
    ) -> (Result<Vec<Value>, String>, Vec<Step>) {
        let mut answer = Err("the chunk did not run".to_owned());
        let steps = self.react(display, Vec::new(), |controls, display, steps| {
            let (result, outcome) = controls.runtime.eval(source, args, None);
            answer = result;
            controls.apply(display, outcome, steps);
        });
        (answer, steps)
    }

    pub fn paste(&mut self, display: &mut Display, text: String) -> Vec<Step> {
        if let Some(plugin_window) = display.focused_plugin_window() {
            return self.react(display, Vec::new(), |controls, display, steps| {
                let released = controls.runtime.release_plugin_windows();
                controls.apply(display, released, steps);
                let outcome = controls.runtime.plugin_window_paste(plugin_window, &text);
                controls.apply(display, outcome, steps);
            });
        }
        display.pointer.selection = None;
        display.send_to_targets(|window| ClientMessage::Paste {
            window,
            text: text.clone(),
        })
    }

    fn opened(
        &mut self,
        display: &mut Display,
        request: u32,
        window: Option<WindowId>,
        steps: &mut Vec<Step>,
    ) {
        match display.plugin_windows.opened(request, window) {
            Opened::Close(window) => {
                if let Some(window) = window {
                    steps.push(Step::Send(ClientMessage::Action(
                        SessionAction::CloseWindow(window),
                    )));
                }
            }
            Opened::PluginWindow(plugin_window) => {
                let outcome = self.runtime.plugin_window_opened(plugin_window, window);
                self.apply(display, outcome, steps);
            }
        }
    }

    fn track_windows(&mut self, display: &mut Display, steps: &mut Vec<Step>) {
        for (window, plugin_window) in display.plugin_windows.windows() {
            if !display.layout.contains(window) {
                display.plugin_windows.forget(window);
                let outcome = self.runtime.window_closed(plugin_window);
                self.apply(display, outcome, steps);
                continue;
            }
            let Some(size) = display.grid_size(window) else {
                continue;
            };
            if display.plugin_windows.resized(window, size) {
                let outcome = self.runtime.window_resized(plugin_window, size);
                self.apply(display, outcome, steps);
            }
        }
    }

    pub fn reload(
        &mut self,
        display: &mut Display,
        result: Result<Config, ConfigError>,
    ) -> Vec<Step> {
        display.decorations = Decorations::default();
        self.load += 1;
        match result {
            Ok(config) => {
                tracing::info!("configuration reloaded");
                for error in &config.errors {
                    tracing::warn!("configuration error: {error}");
                }
                let previous = self.leader.active().to_owned();
                display.multi = false;
                let closed: Vec<Step> = display
                    .plugin_windows
                    .close_all()
                    .into_iter()
                    .map(Step::Send)
                    .collect();
                let awaiting = self.awaiting.take();
                let pending = std::mem::take(&mut self.pending);
                let loader = Arc::clone(&self.loader);
                let load = self.load;
                *self = Self::new(config, display);
                self.awaiting = awaiting;
                self.pending = pending;
                self.loader = loader;
                self.load = load;
                let mut events = vec![Event::ConfigReloaded];
                if previous != ROOT {
                    events.push(Event::KeyTableChanged {
                        table: ROOT.to_owned(),
                        previous,
                    });
                }
                self.refresh_pending = true;
                let reopen = if display.settings_waits {
                    None
                } else {
                    display.settings_line.take()
                };
                let mut steps = closed;
                steps.extend(self.react(display, events, |_, display, _| {
                    display.with_view(View::end_peek);
                }));
                if let Some(line) = reopen {
                    steps.extend(self.react(display, Vec::new(), |controls, display, steps| {
                        let outcome = controls.runtime.open_settings(line);
                        controls.apply(display, outcome, steps);
                    }));
                }
                steps
            }
            Err(error) => {
                tracing::warn!("configuration error: {error}");
                if !display.settings_waits {
                    display.settings_line = None;
                }
                display.report_error(error.to_string());
                self.react(display, Vec::new(), |controls, _, _| {
                    controls.leader.reset()
                })
            }
        }
    }

    fn react(
        &mut self,
        display: &mut Display,
        mut events: Vec<Event>,
        change: impl FnOnce(&mut Self, &mut Display, &mut Vec<Step>),
    ) -> Vec<Step> {
        let mut steps = Vec::new();
        let mut before = display.observe();
        let mut table = self.leader.active().to_owned();
        self.push_state(display, &mut steps);
        change(self, display, &mut steps);
        if steps.iter().any(|step| {
            matches!(
                step,
                Step::Send(ClientMessage::Key { .. } | ClientMessage::Paste { .. })
            )
        }) {
            display.pointer.selection = None;
        }
        for depth in 0.. {
            self.table_changed(&mut table, &mut events);
            let after = display.observe();
            events.extend(changes(before, after.as_ref()));
            events.append(&mut self.pending);
            before = after;
            if events.is_empty() {
                break;
            }
            if depth == EVENT_DEPTH {
                tracing::warn!(
                    "dropping {} events caused by event handlers {EVENT_DEPTH} times in a row",
                    events.len()
                );
                break;
            }
            for event in std::mem::take(&mut events) {
                self.push_state(display, &mut steps);
                let outcome = self.runtime.emit(&event);
                self.apply(display, outcome, &mut steps);
            }
        }
        if self.refresh_pending && display.view.is_some() {
            self.refresh_pending = false;
            self.refresh_now(display, &mut steps);
        }
        self.push_state(display, &mut steps);
        if let Some(bars) = self.runtime.take_bars()
            && let Some(mut size) = display.set_bars(bars)
        {
            self.push_state(display, &mut steps);
            if let Some(bars) = self.runtime.take_bars()
                && let Some(again) = display.set_bars(bars)
            {
                size = again;
            }
            steps.push(resize_step(display, size));
        }
        display.set_error_item(self.runtime.error_marker_shown());
        display.take_look(&self.runtime);
        let frames = self.runtime.take_frames();
        steps.extend(
            display
                .plugin_windows
                .present(frames)
                .into_iter()
                .map(Step::Send),
        );
        steps
    }

    fn refresh_now(&mut self, display: &mut Display, steps: &mut Vec<Step>) {
        self.push_state(display, steps);
        let outcome = self.runtime.refresh_plugins();
        self.apply(display, outcome, steps);
    }

    fn push_state(&mut self, display: &mut Display, steps: &mut Vec<Step>) {
        let outcome = self
            .runtime
            .set_state(display.view_state(self.leader.active()));
        self.apply(display, outcome, steps);
    }

    fn table_changed(&mut self, table: &mut String, events: &mut Vec<Event>) {
        let active = self.leader.active();
        if active != table {
            self.runtime.set_active_table(active);
            events.push(Event::KeyTableChanged {
                table: active.to_owned(),
                previous: std::mem::replace(table, active.to_owned()),
            });
        }
    }

    fn run_action(&mut self, display: &mut Display, action: Action, steps: &mut Vec<Step>) {
        if let Action::Client(
            kind
            @ (ClientAction::DragWindow | ClientAction::DragResize(_) | ClientAction::DragBand),
        ) = action
        {
            if let Some(pressing) = self.pressing.take() {
                self.start_gesture(display, pressing, kind, steps);
            }
            return;
        }
        if matches!(action, Action::Session(SessionCommand::CloseWindow)) {
            let (closed, outcome) = self.runtime.close_focused_plugin_window();
            self.apply(display, outcome, steps);
            if closed {
                return;
            }
        }
        steps.extend(dispatch(display, action));
    }

    fn apply(&mut self, display: &mut Display, outcome: Ran, steps: &mut Vec<Step>) {
        for entry in outcome.dispatched {
            match entry {
                Dispatch::Action(action) => self.run_action(display, action, steps),
                Dispatch::Spawn(launch) => steps.push(spawn(display, launch)),
                Dispatch::Enter(table) => self.leader.enter(table),
                Dispatch::Session(SessionAction::ToggleFloating {
                    window,
                    after: None,
                    floating,
                }) => {
                    let after = match floating {
                        Some(true) => None,
                        None | Some(false) => display.tiled_beside(window),
                    };
                    let action = SessionAction::ToggleFloating {
                        window,
                        after,
                        floating,
                    };
                    steps.push(Step::Send(ClientMessage::Action(action)));
                }
                Dispatch::Session(action) => {
                    steps.push(Step::Send(ClientMessage::Action(action)));
                }
                Dispatch::Input { window, input } => steps.push(Step::Send(match input {
                    WindowInput::Key(key) => ClientMessage::Key { window, key },
                    WindowInput::Paste(text) => ClientMessage::Paste { window, text },
                })),
                Dispatch::PluginWindow(request) => steps.push(plugin_window_step(display, request)),
                Dispatch::Write(bytes) => steps.push(Step::Write(bytes)),
                Dispatch::Call { call, name, args } => {
                    steps.push(Step::Send(ClientMessage::Command { call, name, args }));
                }
                Dispatch::Targeted { .. } => {
                    tracing::debug!("ignoring a server action dispatched in the client")
                }
                Dispatch::ClearErrors => display.clear_errors(),
                Dispatch::Rename { window, name } => {
                    steps.push(Step::Send(ClientMessage::Rename { window, name }));
                }
            }
        }
        for error in &outcome.errors {
            tracing::warn!("configuration error: {error}");
        }
        for error in &outcome.errors {
            display.report_error(error.to_string());
        }
    }
}

fn resize_step(display: &Display, size: Size) -> Step {
    Step::Send(ClientMessage::Resize {
        cols: size.cols,
        rows: size.rows,
        cell: display.cell,
    })
}

fn plugin_window_step(display: &mut Display, request: PluginWindowRequest) -> Step {
    match request {
        PluginWindowRequest::Open {
            plugin_window,
            target,
            width,
            focus,
        } => {
            let target = target.or_else(|| {
                match display.view.as_ref()?.resolve(SessionCommand::OpenWindow)? {
                    SessionAction::OpenWindow { band, after, .. } => Some((band, after)),
                    _ => None,
                }
            });
            let Some((band, after)) = target else {
                return Step::Nothing;
            };
            Step::Send(display.plugin_windows.open(OpenRequest {
                plugin_window,
                band,
                after,
                width,
                focus,
            }))
        }
        PluginWindowRequest::Close { plugin_window } => display
            .plugin_windows
            .close(plugin_window)
            .map_or(Step::Nothing, Step::Send),
    }
}

fn spawn(display: &mut Display, launch: Launch) -> Step {
    let open = display
        .view
        .as_ref()
        .and_then(|view| view.resolve(SessionCommand::OpenWindow));
    match open {
        Some(SessionAction::OpenWindow { band, after, .. }) => Step::Send(ClientMessage::Action(
            SessionAction::open(band, after, launch),
        )),
        _ => Step::Nothing,
    }
}

pub fn dispatch(display: &mut Display, action: Action) -> Vec<Step> {
    let key = |key| move |window| ClientMessage::Key { window, key };
    let message = match action {
        Action::View(ViewAction::CenterColumn)
            if display
                .view
                .as_ref()
                .is_some_and(|view| view.layer() == Layer::Floating) =>
        {
            display
                .view
                .as_ref()
                .and_then(|view| view.centred_box(display.scene()))
                .map(ClientMessage::Action)
        }
        Action::View(action) => {
            display.view_action(action);
            display.end_gesture_for_layout();
            None
        }
        Action::Session(command) => display
            .view
            .as_ref()
            .and_then(|view| view.resolve(command))
            .map(ClientMessage::Action),
        Action::Client(ClientAction::Detach) => return vec![Step::Detach],
        Action::Client(ClientAction::Reload) => return vec![Step::Reload],
        Action::Client(ClientAction::ToggleMulti) => {
            display.multi = !display.multi;
            None
        }
        Action::Client(ClientAction::PasteImage) => {
            return paste_image_from(display, clipboard::read);
        }
        Action::Client(ClientAction::SendPrefix) => {
            return display
                .prefix
                .map(|prefix| display.send_to_targets(key(prefix)))
                .unwrap_or_default();
        }
        Action::Client(ClientAction::SendKey(pressed)) => {
            return display.send_to_targets(key(pressed));
        }
        Action::Client(
            ClientAction::DragWindow | ClientAction::DragResize(_) | ClientAction::DragBand,
        ) => None,
    };
    vec![message.map_or(Step::Nothing, Step::Send)]
}

pub fn paste_image_from(
    display: &mut Display,
    read: impl FnOnce() -> Result<clipboard::Image, clipboard::ClipboardError>,
) -> Vec<Step> {
    let Some(window) = display.focused() else {
        return vec![Step::Nothing];
    };
    match read() {
        Ok(image) => vec![Step::Send(ClientMessage::PasteImage {
            window,
            mime: image.mime,
            data: image.data,
        })],
        Err(error) => {
            display.report_error(error.message());
            vec![Step::Nothing]
        }
    }
}

pub(crate) async fn perform(
    connection: &mut Connection,
    controls: &mut Controls,
    display: &mut Display,
    steps: Vec<Step>,
) -> Result<Option<Outcome>> {
    let mut steps = VecDeque::from(steps);
    while let Some(step) = steps.pop_front() {
        match step {
            Step::Send(message) => connection.send(&message).await?,
            Step::Write(bytes) => {
                let mut out = stdout();
                if let Err(error) = out.write_all(&bytes).and_then(|()| out.flush()) {
                    tracing::warn!("cannot write to the terminal: {error}");
                }
            }
            Step::Detach => {
                let _ = connection.send(&ClientMessage::Detach).await;
                return Ok(Some(Outcome::Detached));
            }
            Step::Reload => {
                for step in controls.forced_reload(display).into_iter().rev() {
                    steps.push_front(step);
                }
            }
            Step::Nothing => {}
        }
    }
    Ok(None)
}

struct Prepared {
    reloads: mpsc::UnboundedReceiver<Result<Config, ConfigError>>,
    channel: Option<TestChannel>,
    placed: Vec<Step>,
}

async fn attach(
    terminal: &mut DefaultTerminal,
    connection: &mut Connection,
    mut display: Display,
    mut controls: Controls,
    prepared: Prepared,
    input: Input,
    session: &SessionName,
) -> Result<Outcome> {
    let Input {
        mut chunks,
        read: mut unread,
        pending,
        cell: startup_cell,
    } = input;
    display.set_cell_size(startup_cell);
    let mut decoder = Decoder::new();
    let mut inputs: VecDeque<TerminalInput> = decoder.push(&pending).into_iter().collect();
    let mut held = decoder
        .holds()
        .then(|| tokio::time::Instant::now() + ESCAPE_TIME);
    let mut window_changes =
        signal(SignalKind::window_change()).context("cannot watch for terminal resizes")?;
    let mut reloads = prepared.reloads;
    let mut channel = prepared.channel.map(Channel::new).transpose()?;
    if let Some(channel) = &mut channel {
        channel
            .read(std::mem::take(&mut unread), decoder.holds())
            .await?;
    }
    controls.attach_when_ready(session.as_str());
    if let Some(outcome) = perform(connection, &mut controls, &mut display, prepared.placed).await?
    {
        return Ok(outcome);
    }
    loop {
        let mut messages = Vec::new();
        while let Some(message) = connection.reader.try_recv::<ServerMessage>()? {
            messages.push(message);
        }
        if !messages.is_empty() {
            let received = controls.receive(&mut display, messages);
            if let Some(outcome) = received.outcome {
                draw(terminal, &mut display, Instant::now())?;
                return Ok(outcome);
            }
            if let Some(outcome) =
                perform(connection, &mut controls, &mut display, received.steps).await?
            {
                return Ok(outcome);
            }
        }
        for message in [display.report_shown(), display.report_focused()]
            .into_iter()
            .flatten()
        {
            let _ = connection.send(&message).await;
        }
        let now = Instant::now();
        let steps = controls.decorate(&mut display, now);
        if let Some(outcome) = perform(connection, &mut controls, &mut display, steps).await? {
            return Ok(outcome);
        }
        draw(terminal, &mut display, now)?;
        if let Some(channel) = &mut channel
            && !display.is_animating(now)
            && controls.next_flush(&display).is_none()
        {
            channel.drawn(connection.sent).await?;
        }
        if let Some(input) = inputs.pop_front() {
            if let Some(outcome) = deliver(connection, &mut controls, &mut display, input).await? {
                return Ok(outcome);
            }
            if inputs.is_empty()
                && let Some(channel) = &mut channel
            {
                channel
                    .read(std::mem::take(&mut unread), decoder.holds())
                    .await?;
            }
            continue;
        }
        let frame = display
            .is_animating(now)
            .then(|| tokio::time::Instant::from_std(now + FRAME));
        let timer = controls.next_timer().map(tokio::time::Instant::from_std);
        let flush = controls
            .next_flush(&display)
            .map(tokio::time::Instant::from_std);
        tokio::select! {
            () = tokio::time::sleep_until(flush.unwrap_or_else(tokio::time::Instant::now)),
                if flush.is_some() => {
                let steps = controls.flush(&mut display, Instant::now());
                if let Some(outcome) = perform(connection, &mut controls, &mut display, steps).await? {
                    return Ok(outcome);
                }
            }
            () = tokio::time::sleep_until(frame.unwrap_or_else(tokio::time::Instant::now)),
                if frame.is_some() => {}
            () = tokio::time::sleep_until(timer.unwrap_or_else(tokio::time::Instant::now)),
                if timer.is_some() => {
                let steps = controls.fire_timers(&mut display, Instant::now());
                if let Some(outcome) = perform(connection, &mut controls, &mut display, steps).await? {
                    return Ok(outcome);
                }
            }
            Some(result) = reloads.recv() => {
                let steps = controls.reload(&mut display, result);
                if let Some(outcome) = perform(connection, &mut controls, &mut display, steps).await? {
                    return Ok(outcome);
                }
            }
            filled = connection.reader.fill() => match filled {
                Ok(true) => {}
                Ok(false) | Err(gband_protocol::IoError::Io(_)) => return Ok(Outcome::LostServer),
                Err(error) => return Err(error.into()),
            },
            filled = async { channel.as_mut().expect("guarded by is_some").fill().await },
                if channel.is_some() => {
                let Some(open) = channel.as_mut().filter(|_| filled) else {
                    let _ = connection.send(&ClientMessage::Detach).await;
                    return Ok(Outcome::Detached);
                };
                let served = open.serve(&mut controls, &mut display, connection).await?;
                if let Served::Finished(outcome) = served {
                    return Ok(outcome);
                }
            }
            () = tokio::time::sleep_until(held.unwrap_or_else(tokio::time::Instant::now)),
                if held.is_some() => {
                held = None;
                inputs.extend(decoder.flush());
                if inputs.is_empty()
                    && let Some(channel) = &mut channel
                {
                    channel.read(0, decoder.holds()).await?;
                }
            }
            chunk = chunks.recv(), if controls.is_attached() => {
                let Some(chunk) = chunk else { return Ok(Outcome::LostServer) };
                inputs.extend(decoder.push(&chunk));
                unread += chunk.len() as u64;
                held = decoder
                    .holds()
                    .then(|| tokio::time::Instant::now() + ESCAPE_TIME);
                if inputs.is_empty()
                    && let Some(channel) = &mut channel
                {
                    channel.read(std::mem::take(&mut unread), decoder.holds()).await?;
                }
            }
            _ = window_changes.recv(), if controls.is_attached() => {
                let (cols, rows) = crossterm::terminal::size()
                    .context("cannot read the terminal size")?;
                terminal.autoresize()?;
                display.set_cell_size(measured_cell().or(startup_cell));
                let steps = controls.resize(&mut display, Size::new(cols, rows));
                if let Some(outcome) = perform(connection, &mut controls, &mut display, steps).await? {
                    return Ok(outcome);
                }
            }
        }
    }
}

const ESCAPE_TIME: Duration = Duration::from_millis(25);

async fn deliver(
    connection: &mut Connection,
    controls: &mut Controls,
    display: &mut Display,
    input: TerminalInput,
) -> Result<Option<Outcome>> {
    let steps = match input {
        TerminalInput::Key(key) => controls.press(display, key),
        TerminalInput::Mouse(event) => controls.mouse(display, event, Instant::now()),
        TerminalInput::Paste(text) => controls.paste(display, text),
        TerminalInput::Focus(_) => return Ok(None),
    };
    perform(connection, controls, display, steps).await
}

pub const GRAPHICS_QUERY: &str = "\x1b_Gi=1,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\";
const CELL_SIZE_QUERY: &str = "\x1b[16t";
const PRIMARY_ATTRIBUTES: &str = "\x1b[c";
const PROBE_TIMEOUT: Duration = Duration::from_secs(1);

fn find(bytes: &[u8], needle: &[u8]) -> Option<usize> {
    bytes
        .windows(needle.len())
        .position(|window| window == needle)
}

fn graphics_reply_end(bytes: &[u8]) -> Option<usize> {
    let start = find(bytes, b"\x1b_G")?;
    find(&bytes[start..], b"\x1b\\").map(|end| start + end + 2)
}

fn cell_size_reply(bytes: &[u8]) -> Option<CellSize> {
    let mut from = 0;
    while let Some(found) = find(&bytes[from..], b"\x1b[6;") {
        let params = from + found + 4;
        let length = bytes[params..]
            .iter()
            .take_while(|&&byte| byte.is_ascii_digit() || byte == b';')
            .count();
        from = params;
        if bytes.get(params + length) != Some(&b't') {
            continue;
        }
        let text = std::str::from_utf8(&bytes[params..params + length]).ok()?;
        if let Some((height, width)) = text.split_once(';')
            && let (Ok(height), Ok(width)) = (height.parse(), width.parse())
            && height > 0
            && width > 0
        {
            return Some(CellSize::new(width, height));
        }
    }
    None
}

pub fn cell_from_window(cols: u16, rows: u16, width: u16, height: u16) -> Option<CellSize> {
    (cols > 0 && rows > 0 && width / cols > 0 && height / rows > 0)
        .then(|| CellSize::new(width / cols, height / rows))
}

fn measured_cell() -> Option<CellSize> {
    let size = crossterm::terminal::window_size().ok()?;
    cell_from_window(size.columns, size.rows, size.width, size.height)
}

fn attributes_reply(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(found) = find(&bytes[from..], b"\x1b[?") {
        let start = from + found;
        let params = start + 3;
        let length = bytes[params..]
            .iter()
            .take_while(|&&byte| byte.is_ascii_digit() || byte == b';')
            .count();
        if bytes.get(params + length) == Some(&b'c') {
            return Some((start, params + length + 1));
        }
        from = params;
    }
    None
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    pub graphics: bool,
    pub sixel: bool,
    pub cell: Option<CellSize>,
    pub end: usize,
}

pub fn graphics_probe(replies: &[u8]) -> Option<Probe> {
    let (start, end) = attributes_reply(replies)?;
    let params = &replies[start + 3..end - 1];
    Some(Probe {
        graphics: graphics_reply_end(&replies[..start]).is_some(),
        sixel: params
            .split(|&byte| byte == b';')
            .any(|param| param == b"4"),
        cell: cell_size_reply(&replies[..start]),
        end,
    })
}

struct Input {
    chunks: mpsc::UnboundedReceiver<Vec<u8>>,
    read: u64,
    pending: Vec<u8>,
    cell: Option<CellSize>,
}

impl Input {
    fn spawn() -> Self {
        Self {
            chunks: spawn_input(),
            read: 0,
            pending: Vec::new(),
            cell: None,
        }
    }

    async fn probe_terminal(&mut self) -> Result<Probe> {
        let mut out = stdout();
        write!(out, "{GRAPHICS_QUERY}{CELL_SIZE_QUERY}{PRIMARY_ATTRIBUTES}")
            .and_then(|()| out.flush())
            .context("cannot query the terminal for graphics support")?;
        let deadline = tokio::time::Instant::now() + PROBE_TIMEOUT;
        let mut replies = Vec::new();
        let probe = loop {
            if let Some(probed) = graphics_probe(&replies) {
                break probed;
            }
            match tokio::time::timeout_at(deadline, self.chunks.recv()).await {
                Ok(Some(chunk)) => replies.extend(chunk),
                Ok(None) | Err(_) => {
                    let end = graphics_reply_end(&replies);
                    break Probe {
                        graphics: end.is_some(),
                        end: end.unwrap_or(0),
                        ..Probe::default()
                    };
                }
            }
        };
        self.read = replies.len() as u64;
        self.pending = replies.split_off(probe.end);
        Ok(probe)
    }
}

fn spawn_input() -> mpsc::UnboundedReceiver<Vec<u8>> {
    let (sender, receiver) = mpsc::unbounded_channel();
    thread::spawn(move || {
        let mut buffer = [0u8; 8192];
        let mut input = stdin();
        loop {
            match input.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => {
                    if sender.send(buffer[..read].to_vec()).is_err() {
                        break;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    });
    receiver
}

fn draw(terminal: &mut DefaultTerminal, display: &mut Display, now: Instant) -> Result<()> {
    synchronized(terminal, |frame| display.draw(frame, now))?;
    let sixel = display.take_sixel_writes();
    if !sixel.is_empty() {
        let out = terminal.backend_mut();
        if let Err(error) = out.write_all(&sixel).and_then(|()| out.flush()) {
            tracing::warn!("cannot write a sixel image to the terminal: {error}");
        }
    }
    Ok(())
}

pub fn synchronized<W: Write>(
    terminal: &mut Terminal<CrosstermBackend<W>>,
    render: impl FnOnce(&mut Frame<'_>),
) -> std::io::Result<()> {
    let drawn = queue!(terminal.backend_mut(), BeginSynchronizedUpdate, Hide)
        .and_then(|()| terminal.draw(render).map(drop));
    let ended = queue!(terminal.backend_mut(), EndSynchronizedUpdate)
        .and_then(|()| terminal.backend_mut().flush());
    drawn.and(ended)
}
