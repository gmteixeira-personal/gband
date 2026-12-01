use gband_core::event::LayoutEvent;
use gband_core::geometry::CellSize;
use gband_core::input::{Key, MouseEvent};
use gband_core::layout::{BandId, Layout, SessionAction, WindowId};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::session::{SessionName, SessionSummary};
use crate::value::Value;

pub const PROTOCOL_VERSION: u32 = 22;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub version: u32,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HelloReply {
    Accepted { version: u32 },
    Rejected { version: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientMessage {
    Attach {
        session: SessionName,
        cwd: PathBuf,
        graphics: bool,
        sixel: bool,
        cell: Option<CellSize>,
    },
    ListSessions,
    KillSession {
        session: SessionName,
    },
    Key {
        window: WindowId,
        key: Key,
    },
    Paste {
        window: WindowId,
        text: String,
    },
    PasteImage {
        window: WindowId,
        mime: String,
        data: Vec<u8>,
    },
    Resize {
        cols: u16,
        rows: u16,
        cell: Option<CellSize>,
    },
    Action(SessionAction),
    Detach,
    Shown(Vec<WindowId>),
    Content {
        window: WindowId,
        output: Vec<u8>,
    },
    Command {
        call: u64,
        name: String,
        args: Value,
    },
    Mouse {
        window: WindowId,
        event: MouseEvent,
    },
    Rename {
        window: WindowId,
        name: Option<String>,
    },
    Control {
        session: SessionName,
        target: Target,
        operation: Operation,
    },
    Reload,
    ControlAnswer {
        call: u64,
        answer: Answer,
    },
    Focused(Option<WindowId>),
    BareAttach {
        session: SessionName,
        window: Option<WindowId>,
    },
    Events {
        session: SessionName,
    },
    ImagePaste {
        session: SessionName,
        window: WindowId,
        mime: String,
        data: Vec<u8>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerMessage {
    Info {
        pid: u32,
        executable: ExecutableId,
    },
    Layout {
        cols: u16,
        rows: u16,
        layout: Layout,
    },
    Snapshot {
        window: WindowId,
        cols: u16,
        rows: u16,
        contents: Vec<u8>,
    },
    Update {
        window: WindowId,
        contents: Vec<u8>,
    },
    Focus(WindowId),
    Exited,
    Sessions(Vec<SessionSummary>),
    Killed,
    NoSuchSession,
    Opened {
        request: u32,
        window: Option<WindowId>,
    },
    Event {
        name: String,
        data: Value,
        queued: bool,
        time: u64,
    },
    WindowState {
        window: WindowId,
        key: String,
        value: Option<Value>,
    },
    WindowName {
        window: WindowId,
        automatic: String,
        manual: Option<String>,
    },
    Clipboard {
        window: WindowId,
        text: String,
    },
    Graphics {
        window: WindowId,
        data: Vec<u8>,
    },
    Sixel {
        window: WindowId,
        col: u16,
        row: u16,
        data: Vec<u8>,
    },
    Result {
        call: u64,
        result: Result<Value, String>,
    },
    Requirements(Vec<Requirement>),
    ServerError(String),
    Reloaded,
    Control {
        call: u64,
        operation: Operation,
    },
    ControlResults(Vec<Entry>),
    Bare(WindowId),
    NoSuchWindow {
        window: WindowId,
        drawn: bool,
    },
    Watching {
        session: SessionName,
        windows: Vec<WatchedWindow>,
    },
    Streamed(StreamEvent),
    Pasted(Result<(), String>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchedWindow {
    pub window: WindowId,
    pub band: BandId,
    pub floating: bool,
    pub state: Vec<(String, Value)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StreamEvent {
    Layout(LayoutEvent),
    WindowExited {
        window: WindowId,
        code: Option<u32>,
        signal: Option<i32>,
    },
    ClientAttached {
        client: u64,
    },
    ClientDetached {
        client: u64,
    },
    WindowState {
        window: WindowId,
        key: String,
        value: Option<Value>,
        previous: Option<Value>,
    },
    Missed(u64),
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    Server,
    EveryClient,
    All,
    Client(u64),
    Chosen,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Operation {
    Reload,
    Errors,
    Eval { source: String, args: Vec<Value> },
    Command { name: String, args: Value },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Answer {
    Loaded { load: u64, error: Option<String> },
    Errors { load: u64, errors: Vec<String> },
    Values(Result<Vec<Value>, String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Process {
    Server,
    Client(u64),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub process: Process,
    pub answer: Option<Answer>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Requirement {
    pub plugin: String,
    pub requirement: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ExecutableId {
    pub device: u64,
    pub inode: u64,
}
