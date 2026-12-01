mod common;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::*;
use gband_core::geometry::Size;
use gband_core::input::{Key as Pressed, KeyCode};
use gband_core::layout::{
    BandId, Launch, Layout, LayoutOptions, Program, Proportion, SessionAction, Vertical,
    WindowContent, WindowId,
};
use gband_lua::server::{Caller, Event, Host, SessionView, Spawn};
use gband_lua::{Config, Dispatch, Outcome};
use gband_protocol::{Key, Value};

const AREA: Size = Size::new(80, 24);

fn halves() -> LayoutOptions {
    LayoutOptions {
        default_width: Proportion::ONE_HALF,
        ..LayoutOptions::default()
    }
}

type States = BTreeMap<(String, u32), BTreeMap<String, Value>>;

#[derive(Default)]
struct Fake {
    states: Mutex<States>,
    writes: Mutex<usize>,
    emitted: Mutex<Vec<(String, Value, Option<String>)>>,
    sessions: Mutex<BTreeMap<String, (Layout, Vec<u64>)>>,
    spawned: Mutex<Vec<Spawn>>,
    sent: Mutex<Vec<(String, WindowId, Vec<Pressed>)>>,
}

impl Fake {
    fn with_window(session: &str, window: u32) -> Arc<Self> {
        let fake = Arc::new(Fake::default());
        fake.states
            .lock()
            .unwrap()
            .insert((session.to_owned(), window), BTreeMap::new());
        fake
    }

    fn state(&self, session: &str, window: u32) -> BTreeMap<String, Value> {
        self.states.lock().unwrap()[&(session.to_owned(), window)].clone()
    }

    fn emitted(&self) -> Vec<(String, Value, Option<String>)> {
        self.emitted.lock().unwrap().clone()
    }

    fn spawned(&self) -> Vec<Spawn> {
        self.spawned.lock().unwrap().clone()
    }

    fn sent(&self) -> Vec<(String, WindowId, Vec<Pressed>)> {
        self.sent.lock().unwrap().clone()
    }
}

impl Host for Fake {
    fn sessions(&self) -> Vec<String> {
        self.sessions.lock().unwrap().keys().cloned().collect()
    }

    fn session(&self, name: &str) -> Option<SessionView> {
        let sessions = self.sessions.lock().unwrap();
        let (layout, clients) = sessions.get(name)?;
        Some(SessionView {
            layout: layout.clone(),
            area: AREA,
            clients: clients.clone(),
        })
    }

    fn window_state(&self, session: &str, window: WindowId) -> Option<BTreeMap<String, Value>> {
        self.states
            .lock()
            .unwrap()
            .get(&(session.to_owned(), window.0))
            .cloned()
    }

    fn set_window_state(&self, session: &str, window: WindowId, key: &str, value: Option<Value>) {
        *self.writes.lock().unwrap() += 1;
        let mut states = self.states.lock().unwrap();
        let state = states.get_mut(&(session.to_owned(), window.0)).unwrap();
        match value {
            Some(value) => state.insert(key.to_owned(), value),
            None => state.remove(key),
        };
    }

    fn emit(&self, name: String, data: Value, session: Option<String>) {
        self.emitted.lock().unwrap().push((name, data, session));
    }

    fn spawn(&self, request: Spawn) -> Result<WindowId, String> {
        if request.session == "gone" {
            return Err("session gone ended before the window opened".to_owned());
        }
        let mut spawned = self.spawned.lock().unwrap();
        spawned.push(request);
        Ok(WindowId(spawned.len() as u32 + 1))
    }

    fn send_keys(&self, session: &str, window: WindowId, keys: Vec<Pressed>) -> Result<(), String> {
        self.sent
            .lock()
            .unwrap()
            .push((session.to_owned(), window, keys));
        Ok(())
    }
}

fn server(source: &str, host: Arc<Fake>) -> (Scratch, Config) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let scratch = Scratch::new(&format!("server-{}", NEXT.fetch_add(1, Ordering::Relaxed)));
    scratch.server(source);
    let config = scratch.loaded_server();
    assert!(config.errors.is_empty(), "{:?}", config.errors);
    config.runtime.set_host(host);
    (scratch, config)
}

fn opened(session: &str, window: u32) -> Event {
    Event::WindowOpened {
        session: session.to_owned(),
        window: WindowId(window),
        band: BandId(1),
    }
}

fn text(value: &str) -> Value {
    Value::string(value)
}

#[test]
fn user_event_refused() {
    let scratch = Scratch::new("user-event");
    let path = scratch.server("gband.on('User', function() end)");
    let error = scratch.load_server().err().unwrap();
    assert_error_at(&error, &path, 1, "`User`");
}

#[test]
fn server_event_name_in_the_client() {
    let scratch = Scratch::new("server-event-in-client");
    let path = scratch.write("\n\n\ngband.on('WindowOutput', function() end)");
    let error = scratch.load().err().unwrap();
    assert_error_at(&error, &path, 4, "`WindowOutput`");
    assert!(error.message.contains("server"), "{error}");
}

#[test]
fn client_event_in_the_server() {
    let scratch = Scratch::new("client-event-in-server");
    let path = scratch.server("gband.on('FocusChanged', function() end)");
    let error = scratch.load_server().err().unwrap();
    assert_error_at(&error, &path, 1, "`FocusChanged`");
    assert!(error.message.contains("client"), "{error}");
}

#[test]
fn pattern_is_refused_for_server_events() {
    let scratch = Scratch::new("server-pattern");
    let path = scratch.server("gband.on('WindowOpened', function() end, { pattern = 'x' })");
    let error = scratch.load_server().err().unwrap();
    assert_error_at(&error, &path, 1, "pattern");
}

#[test]
fn payload_of_each_server_event() {
    let names = [
        "SessionCreated",
        "SessionEnded",
        "WindowOpened",
        "WindowClosed",
        "WindowExited",
        "WindowOutput",
        "WindowInput",
        "ClientAttached",
        "ClientDetached",
        "ConfigReloaded",
    ];
    let mut source = "log = {}\n".to_owned();
    for name in names {
        source.push_str(&format!(
            "gband.on('{name}', function(ev)
               local keys = {{}}
               for k, v in pairs(ev) do keys[#keys + 1] = k .. '=' .. tostring(v) end
               table.sort(keys)
               log[#log + 1] = '{name} ' .. table.concat(keys, ' ')
             end)\n"
        ));
    }
    let (_scratch, config) = server(&source, Arc::new(Fake::default()));
    let session = || "work".to_owned();
    let events = [
        Event::SessionCreated { session: session() },
        Event::SessionEnded { session: session() },
        opened("work", 2),
        Event::WindowClosed {
            session: session(),
            window: WindowId(2),
            band: BandId(3),
        },
        Event::WindowExited {
            session: session(),
            window: WindowId(2),
            code: Some(3),
            signal: None,
        },
        Event::WindowExited {
            session: session(),
            window: WindowId(2),
            code: None,
            signal: Some(9),
        },
        Event::WindowOutput {
            session: session(),
            window: WindowId(2),
            data: b"hi\r\n".to_vec(),
        },
        Event::WindowInput {
            session: session(),
            window: WindowId(2),
            client: 7,
        },
        Event::ClientAttached {
            session: session(),
            client: 7,
        },
        Event::ClientDetached {
            session: session(),
            client: 7,
        },
        Event::ConfigReloaded,
    ];
    for event in &events {
        clean(&config.runtime.emit_server(event));
    }
    let log: Vec<String> = global(&config, "log");
    assert_eq!(
        log,
        [
            "SessionCreated session=work",
            "SessionEnded session=work",
            "WindowOpened band=1 session=work window=2",
            "WindowClosed band=3 session=work window=2",
            "WindowExited code=3 session=work window=2",
            "WindowExited session=work signal=9 window=2",
            "WindowOutput data=hi\r\n session=work window=2",
            "WindowInput client=7 session=work window=2",
            "ClientAttached client=7 session=work",
            "ClientDetached client=7 session=work",
            "ConfigReloaded ",
        ]
    );
    assert!(config.runtime.handles("WindowOutput"));
}

#[test]
fn handles_only_registered_events() {
    let (_scratch, config) = server(
        "gband.on('WindowOpened', function() end)",
        Arc::new(Fake::default()),
    );
    assert!(config.runtime.handles("WindowOpened"));
    assert!(!config.runtime.handles("WindowOutput"));
    assert!(!config.runtime.handles("WindowInput"));
}

#[test]
fn emit_reaches_the_host() {
    let host = Arc::new(Fake::default());
    let (_scratch, config) = server(
        "gband.on('WindowOpened', function(ev)
           gband.emit('agent.waiting', { window = ev.window, title = 'build' })
           gband.emit('agent.done', nil, { session = 'work' })
         end)",
        Arc::clone(&host),
    );
    clean(&config.runtime.emit_server(&opened("work", 1)));
    let sorted: Vec<_> = host
        .emitted()
        .into_iter()
        .map(|(name, data, session)| match data {
            Value::Table(mut entries) => {
                entries.sort_by(|a, b| a.0.cmp(&b.0));
                (name, Value::Table(entries), session)
            }
            other => (name, other, session),
        })
        .collect();
    assert_eq!(
        sorted,
        [
            (
                "agent.waiting".to_owned(),
                Value::Table(vec![
                    (Key::string("title"), text("build")),
                    (Key::string("window"), Value::Int(1)),
                ]),
                None
            ),
            ("agent.done".to_owned(), Value::Nil, Some("work".to_owned())),
        ]
    );
}

fn failed_handler(source: &str) -> (Outcome, Arc<Fake>) {
    let host = Fake::with_window("work", 1);
    let (_scratch, config) = server(source, Arc::clone(&host));
    let outcome = config.runtime.emit_server(&opened("work", 1));
    (outcome, host)
}

#[test]
fn function_inside_emitted_data() {
    let (outcome, host) = failed_handler(
        "gband.on('WindowOpened', function()
           local x = 1
           gband.emit('bad', { cb = { run = function() end } })
         end)",
    );
    let [error] = outcome.errors.as_slice() else {
        panic!("{:?}", outcome.errors);
    };
    assert_eq!(error.location.as_ref().map(|(_, line)| *line), Some(3));
    assert!(error.message.contains("`data.cb.run`"), "{error}");
    assert!(host.emitted().is_empty());
}

#[test]
fn emit_validation_errors_at_the_call_line() {
    for (call, mentions) in [
        ("gband.emit('', {})", "event name"),
        ("gband.emit(3, {})", "event name"),
        ("gband.emit('x', {}, { sesion = 'w' })", "`sesion`"),
        ("gband.emit('x', {}, { session = 3 })", "`session`"),
        ("gband.emit('x', {}, 'work')", "options"),
        ("local t = {} t.self = t gband.emit('x', t)", "`data.self`"),
    ] {
        let (outcome, host) = failed_handler(&format!(
            "gband.on('WindowOpened', function()\n{call}\nend)"
        ));
        let [error] = outcome.errors.as_slice() else {
            panic!("{call}: {:?}", outcome.errors);
        };
        assert_eq!(
            error.location.as_ref().map(|(_, line)| *line),
            Some(2),
            "{call}: {error}"
        );
        assert!(error.message.contains(mentions), "{call}: {error}");
        assert!(host.emitted().is_empty());
    }
}

#[test]
fn emit_while_loading_is_an_error() {
    let scratch = Scratch::new("emit-loading");
    let path = scratch.server("\ngband.emit('x', {})");
    let error = scratch.load_server().err().unwrap();
    assert_error_at(&error, &path, 2, "gband.emit");
}

#[test]
fn set_and_clear_window_state() {
    let (outcome, host) = failed_handler(
        "gband.on('WindowOpened', function(ev)
           local state = gband.window_state(ev.session, ev.window)
           state.agent = 'waiting'
           state.count = 2
           state.count = nil
         end)",
    );
    clean(&outcome);
    assert_eq!(
        host.state("work", 1),
        BTreeMap::from([("agent".to_owned(), text("waiting"))])
    );
}

#[test]
fn window_state_reads_return_copies() {
    let host = Fake::with_window("work", 1);
    let (_scratch, config) = server(
        "gband.on('WindowOpened', function(ev)
           local state = gband.window_state(ev.session, ev.window)
           state.list = { 1, 2 }
           local copy = state.list
           copy[1] = 9
           first = state.list[1]
           seen = state.list ~= state.list
           missing = gband.window_state(ev.session, 99) == nil
           keys = {}
           for k in pairs(state) do keys[#keys + 1] = k end
         end)",
        Arc::clone(&host),
    );
    clean(&config.runtime.emit_server(&opened("work", 1)));
    assert_eq!(global::<i64>(&config, "first"), 1);
    assert!(global::<bool>(&config, "seen"));
    assert!(global::<bool>(&config, "missing"));
    assert_eq!(global::<Vec<String>>(&config, "keys"), ["list"]);
}

#[test]
fn function_refused_in_window_state() {
    let (outcome, host) = failed_handler(
        "gband.on('WindowOpened', function(ev)
           local state = gband.window_state(ev.session, ev.window)
           state.agent = 'waiting'
           local x = 1
           state.agent = function() end
         end)",
    );
    let [error] = outcome.errors.as_slice() else {
        panic!("{:?}", outcome.errors);
    };
    assert_eq!(error.location.as_ref().map(|(_, line)| *line), Some(5));
    assert!(error.message.contains("state.agent"), "{error}");
    assert_eq!(
        host.state("work", 1),
        BTreeMap::from([("agent".to_owned(), text("waiting"))])
    );
}

#[test]
fn invalid_keys_are_refused() {
    for assignment in ["state[1] = 'x'", "state[''] = 'x'"] {
        let (outcome, host) = failed_handler(&format!(
            "gband.on('WindowOpened', function(ev)
               local state = gband.window_state(ev.session, ev.window)
               {assignment}
             end)"
        ));
        assert_eq!(outcome.errors.len(), 1, "{assignment}");
        assert!(host.state("work", 1).is_empty());
    }
}

#[test]
fn state_size_limit() {
    let (outcome, host) = failed_handler(
        "gband.on('WindowOpened', function(ev)
           local state = gband.window_state(ev.session, ev.window)
           state.a = string.rep('x', 40000)
           state.b = string.rep('y', 40000)
         end)",
    );
    let [error] = outcome.errors.as_slice() else {
        panic!("{:?}", outcome.errors);
    };
    assert!(error.message.contains("64 KiB"), "{error}");
    assert_eq!(error.location.as_ref().map(|(_, line)| *line), Some(4));
    let state = host.state("work", 1);
    assert_eq!(state.keys().collect::<Vec<_>>(), ["a"]);
}

#[test]
fn agent_state_is_read_only() {
    for assignment in ["state.agent_state = 'x'", "state.agent_state = nil"] {
        let (outcome, host) = failed_handler(&format!(
            "gband.on('WindowOpened', function(ev)
               local state = gband.window_state(ev.session, ev.window)
               state.agent = 'waiting'
               local x = 1
               local y = 2
               local z = 3
               {assignment}
             end)"
        ));
        let [error] = outcome.errors.as_slice() else {
            panic!("{assignment}: {:?}", outcome.errors);
        };
        assert_eq!(error.location.as_ref().map(|(_, line)| *line), Some(7));
        assert!(error.message.contains("agent_state"), "{error}");
        assert_eq!(
            host.state("work", 1),
            BTreeMap::from([("agent".to_owned(), text("waiting"))])
        );
    }
}

#[test]
fn agent_state_is_readable() {
    let host = Fake::with_window("work", 2);
    host.states.lock().unwrap().insert(
        ("work".to_owned(), 2),
        BTreeMap::from([(
            "agent_state".to_owned(),
            Value::Table(vec![
                (Key::string("agent"), text("claude")),
                (Key::string("state"), text("idle")),
            ]),
        )]),
    );
    let (_scratch, config) = server(
        "gband.on('WindowOpened', function(ev)
           seen = gband.window_state(ev.session, ev.window).agent_state.state
         end)",
        Arc::clone(&host),
    );
    clean(&config.runtime.emit_server(&opened("work", 2)));
    assert_eq!(global::<String>(&config, "seen"), "idle");
}

#[test]
fn equal_assignment_changes_nothing() {
    let (outcome, host) = failed_handler(
        "gband.on('WindowOpened', function(ev)
           local state = gband.window_state(ev.session, ev.window)
           state.agent = { name = 'build', n = 1 }
           state.agent = { name = 'build', n = 1 }
           state.absent = nil
         end)",
    );
    clean(&outcome);
    assert_eq!(*host.writes.lock().unwrap(), 1);
}

fn layout_of(windows: usize) -> Layout {
    let mut layout = Layout::new();
    let band = layout.bands()[0].id;
    let mut after = None;
    for _ in 0..windows {
        let window = layout.allocate_window();
        layout.open(window, band, after, None, &halves());
        after = Some(window);
    }
    layout
}

#[test]
fn layout_of_a_session() {
    let host = Arc::new(Fake::default());
    host.sessions
        .lock()
        .unwrap()
        .insert("work".to_owned(), (layout_of(2), vec![4]));
    host.sessions
        .lock()
        .unwrap()
        .insert("play".to_owned(), (layout_of(1), vec![]));
    let (_scratch, config) = server(
        "gband.on('ConfigReloaded', function()
           names = gband.sessions()
           local work = gband.session('work')
           second = work.bands[1].columns[2].windows[1].window
           width = work.bands[1].columns[1].width
           clients = #work.clients
           band = work.bands[1].band
           unknown = gband.session('absent') == nil
         end)",
        host,
    );
    clean(&config.runtime.emit_server(&Event::ConfigReloaded));
    assert_eq!(global::<Vec<String>>(&config, "names"), ["play", "work"]);
    assert_eq!(global::<i64>(&config, "second"), 2);
    assert_eq!(global::<f64>(&config, "width"), 0.5);
    assert_eq!(global::<i64>(&config, "clients"), 1);
    assert_eq!(global::<i64>(&config, "band"), 1);
    assert!(global::<bool>(&config, "unknown"));
}

#[test]
fn tabbed_column_in_the_structure() {
    let host = Arc::new(Fake::default());
    let mut layout = layout_of(2);
    let options = halves();
    for action in [
        SessionAction::ConsumeOrExpel {
            window: WindowId(2),
            direction: gband_core::layout::Direction::Left,
        },
        SessionAction::ToggleTabbed(WindowId(1)),
    ] {
        layout.apply(action, AREA, &options);
    }
    host.sessions
        .lock()
        .unwrap()
        .insert("work".to_owned(), (layout_of(1), vec![]));
    host.sessions
        .lock()
        .unwrap()
        .insert("play".to_owned(), (layout, vec![]));
    let (_scratch, config) = server(
        "gband.on('ConfigReloaded', function()
           tabbed = gband.session('play').bands[1].columns[1].tabbed
           untabbed = gband.session('work').bands[1].columns[1].tabbed
         end)",
        host,
    );
    clean(&config.runtime.emit_server(&Event::ConfigReloaded));
    assert!(global::<bool>(&config, "tabbed"));
    assert!(!global::<bool>(&config, "untabbed"));
}

#[test]
fn tabbed_display_from_the_server() {
    let (_scratch, config) = server(
        "gband.on('WindowOpened', function(ev)
           gband.action.toggle_column_tabbed({ session = ev.session, window = ev.window })
         end)",
        Arc::new(Fake::default()),
    );
    let outcome = config.runtime.emit_server(&opened("work", 1));
    clean(&outcome);
    assert_eq!(
        outcome.dispatched,
        [Dispatch::Targeted {
            session: "work".to_owned(),
            action: SessionAction::ToggleTabbed(WindowId(1)),
        }]
    );
}

#[test]
fn floating_window_in_the_structure() {
    let host = Arc::new(Fake::default());
    let mut layout = layout_of(2);
    let window = WindowId(2);
    let options = halves();
    layout.apply(
        SessionAction::ToggleFloating {
            window,
            after: None,
            floating: None,
        },
        AREA,
        &options,
    );
    let (col, row) = (70, 3);
    layout.apply(
        SessionAction::SetPosition { window, col, row },
        AREA,
        &options,
    );
    host.sessions
        .lock()
        .unwrap()
        .insert("work".to_owned(), (layout, vec![]));
    let (_scratch, config) = server(
        "gband.on('ConfigReloaded', function()
           local band = gband.session('work').bands[1]
           local f = band.floating[1]
           seen = string.format('%d %d %.1f %s %d %d %d', #band.columns, f.window, f.width, tostring(f.full_width), f.rows, f.col, f.row)
         end)",
        host,
    );
    clean(&config.runtime.emit_server(&Event::ConfigReloaded));
    assert_eq!(global::<String>(&config, "seen"), "1 2 0.5 false 20 40 3");
}

#[test]
fn floating_targets() {
    let (_scratch, config) = server(
        "gband.on('WindowOpened', function(ev)
           gband.action.open_window({ session = ev.session, band = 1, floating = true })
           gband.action.toggle_window_floating({ session = ev.session, window = 3, after = ev.window })
           gband.action.toggle_window_floating({ session = ev.session, window = 3 })
           gband.action.toggle_window_floating({ session = ev.session, window = 3, floating = true })
           gband.action.toggle_window_floating({ session = ev.session, window = 3, after = ev.window, floating = false })
           gband.action.move_window_up({ session = ev.session, window = 3 })
         end)",
        Arc::new(Fake::default()),
    );
    let outcome = config.runtime.emit_server(&opened("work", 1));
    clean(&outcome);
    let targeted = |action| Dispatch::Targeted {
        session: "work".to_owned(),
        action,
    };
    assert_eq!(
        outcome.dispatched,
        [
            targeted(SessionAction::OpenWindow {
                band: BandId(1),
                after: None,
                width: None,
                floating: true,
                focus: false,
                content: WindowContent::Program(Launch::default()),
            }),
            targeted(SessionAction::ToggleFloating {
                window: WindowId(3),
                after: Some(WindowId(1)),
                floating: None,
            }),
            targeted(SessionAction::ToggleFloating {
                window: WindowId(3),
                after: None,
                floating: None,
            }),
            targeted(SessionAction::ToggleFloating {
                window: WindowId(3),
                after: None,
                floating: Some(true),
            }),
            targeted(SessionAction::ToggleFloating {
                window: WindowId(3),
                after: Some(WindowId(1)),
                floating: Some(false),
            }),
            targeted(SessionAction::MoveWindow {
                window: WindowId(3),
                direction: Vertical::Up,
            }),
        ]
    );
}

#[test]
fn open_window_target_with_a_program_list() {
    let (_scratch, config) = server(
        "gband.on('WindowOpened', function(ev)
           gband.action.open_window({ session = ev.session, band = 1, after = ev.window, program = { 'htop', '-d', '10' } })
           gband.action.grow_column_width({ session = ev.session, window = ev.window })
         end)",
        Arc::new(Fake::default()),
    );
    let outcome = config.runtime.emit_server(&opened("work", 1));
    clean(&outcome);
    assert_eq!(
        outcome.dispatched,
        [
            Dispatch::Targeted {
                session: "work".to_owned(),
                action: SessionAction::OpenWindow {
                    band: BandId(1),
                    after: Some(WindowId(1)),
                    width: None,
                    floating: false,
                    focus: false,
                    content: WindowContent::Program(
                        Some(Program::Argv(vec![
                            "htop".to_owned(),
                            "-d".to_owned(),
                            "10".to_owned()
                        ]))
                        .into()
                    ),
                },
            },
            Dispatch::Targeted {
                session: "work".to_owned(),
                action: SessionAction::StepWidth {
                    window: WindowId(1),
                    step: gband_core::layout::Step::Grow,
                    by: Proportion::TENTH,
                },
            },
        ]
    );
}

#[test]
fn invalid_action_targets() {
    for (call, mentions) in [
        ("gband.action.close_window({ window = 1 })", "`session`"),
        ("gband.action.close_window({ session = 'w' })", "`window`"),
        (
            "gband.action.close_window({ session = 'w', window = 'x' })",
            "`window`",
        ),
        (
            "gband.action.close_window({ session = 'w', window = 1, band = 1 })",
            "`band`",
        ),
        ("gband.action.open_window({ session = 'w' })", "`band`"),
        (
            "gband.action.open_window({ session = 'w', band = 1, program = {} })",
            "`program`",
        ),
        ("gband.action.close_window(1)", "target table"),
        (
            "gband.action.open_window({ session = 'w', band = 1, after = 1, floating = true })",
            "`after`",
        ),
        (
            "gband.action.open_window({ session = 'w', band = 1, floating = 1 })",
            "`floating`",
        ),
        (
            "gband.action.close_window({ session = 'w', window = 1, after = 2 })",
            "`after`",
        ),
        (
            "gband.action.toggle_window_floating({ session = 'w', window = 3, after = 1, floating = true })",
            "`after`",
        ),
        (
            "gband.action.toggle_window_floating({ session = 'w', window = 3, floating = 1 })",
            "`floating`",
        ),
    ] {
        let (outcome, _) = failed_handler(&format!(
            "gband.on('WindowOpened', function()\n{call}\nend)"
        ));
        let [error] = outcome.errors.as_slice() else {
            panic!("{call}: {:?}", outcome.errors);
        };
        assert!(error.message.contains(mentions), "{call}: {error}");
        assert_eq!(error.location.as_ref().map(|(_, line)| *line), Some(2));
        assert!(outcome.dispatched.is_empty(), "{call}");
    }
}

#[test]
fn grow_by_a_step_from_the_server() {
    let (_scratch, config) = server(
        "gband.on('WindowOpened', function(ev)
           gband.action.grow_column_width({ session = ev.session, window = ev.window, step = 1/4 })
           gband.action.grow_column_width({ session = ev.session, window = ev.window })
           gband.action.shrink_window_height({ session = ev.session, window = ev.window, step = 0.5 })
         end)",
        Arc::new(Fake::default()),
    );
    let outcome = config.runtime.emit_server(&opened("work", 1));
    clean(&outcome);
    let targeted = |action| Dispatch::Targeted {
        session: "work".to_owned(),
        action,
    };
    assert_eq!(
        outcome.dispatched,
        [
            targeted(SessionAction::StepWidth {
                window: WindowId(1),
                step: gband_core::layout::Step::Grow,
                by: Proportion::new(1, 4),
            }),
            targeted(SessionAction::StepWidth {
                window: WindowId(1),
                step: gband_core::layout::Step::Grow,
                by: Proportion::TENTH,
            }),
            targeted(SessionAction::StepHeight {
                window: WindowId(1),
                step: gband_core::layout::Step::Shrink,
                by: Proportion::ONE_HALF,
            }),
        ]
    );
}

#[test]
fn server_step_out_of_range_or_on_another_action() {
    for call in [
        "gband.action.grow_window_height({ session = 'w', window = 1, step = 2 })",
        "gband.action.shrink_column_width({ session = 'w', window = 1, step = 0 })",
        "gband.action.grow_column_width({ session = 'w', window = 1, step = 'big' })",
        "gband.action.close_window({ session = 'w', window = 1, step = 1/4 })",
        "gband.action.open_window({ session = 'w', band = 1, step = 1/4 })",
    ] {
        let (outcome, _) = failed_handler(&format!(
            "gband.on('WindowOpened', function()\n{call}\nend)"
        ));
        let [error] = outcome.errors.as_slice() else {
            panic!("{call}: {:?}", outcome.errors);
        };
        assert!(error.message.contains("step"), "{call}: {error}");
        assert_eq!(error.location.as_ref().map(|(_, line)| *line), Some(2));
        assert!(outcome.dispatched.is_empty(), "{call}");
    }
}

#[test]
fn actions_while_loading_are_an_error() {
    let scratch = Scratch::new("action-loading");
    let path = scratch.server("gband.action.close_window({ session = 'w', window = 1 })");
    let error = scratch.load_server().err().unwrap();
    assert_error_at(&error, &path, 1, "callback");
}

const COMMANDS: &str = "
gband.cmd.register('list', function(args, ctx)
  seen = { session = ctx.session, client = ctx.client }
  ctx.focus(3)
  return { count = args.n }
end)
gband.cmd.register('bad', function() return function() end end)
gband.cmd.register('boom', function() error('boom') end)
gband.on('ConfigReloaded', function()
  ran = gband.cmd.run('list', { n = 1 })
  local_client = seen.client
  bad = gband.cmd.run('bad')
end)
";

#[test]
fn local_run() {
    let (_scratch, config) = server(COMMANDS, Arc::new(Fake::default()));
    let outcome = config.runtime.emit_server(&Event::ConfigReloaded);
    assert!(global::<bool>(&config, "ran"));
    assert!(global::<Option<i64>>(&config, "local_client").is_none());
    assert!(!global::<bool>(&config, "bad"));
    assert_eq!(outcome.errors.len(), 1, "{:?}", outcome.errors);
}

#[test]
fn command_from_a_client() {
    let (_scratch, config) = server(COMMANDS, Arc::new(Fake::default()));
    let focused = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&focused);
    let caller = Caller {
        session: "work".to_owned(),
        client: 7,
        focus: Arc::new(move |window| sink.lock().unwrap().push(window)),
    };
    let args = Value::Table(vec![(Key::string("n"), Value::Int(4))]);
    let (result, outcome) = config.runtime.command("list", args, Some(caller));
    clean(&outcome);
    assert_eq!(
        result,
        Ok(Value::Table(vec![(Key::string("count"), Value::Int(4))]))
    );
    assert_eq!(*focused.lock().unwrap(), [WindowId(3)]);
    let session: String = eval(&config, "return seen.session");
    assert_eq!(session, "work");
    assert_eq!(eval::<i64>(&config, "return seen.client"), 7);
}

#[test]
fn failing_commands() {
    let (_scratch, config) = server(COMMANDS, Arc::new(Fake::default()));
    let (result, _) = config.runtime.command("absent", Value::Nil, None);
    assert!(result.unwrap_err().contains("absent"));
    let (result, outcome) = config.runtime.command("boom", Value::Nil, None);
    assert!(result.unwrap_err().contains("boom"));
    assert_eq!(outcome.errors.len(), 1);
    let (result, outcome) = config.runtime.command("bad", Value::Nil, None);
    assert!(result.unwrap_err().contains("function"));
    assert_eq!(outcome.errors.len(), 1);
}

#[test]
fn spawn_at_load() {
    let scratch = Scratch::new("spawn-loading");
    let path = scratch.server("\n\ngband.spawn({ session = 'work' })");
    let error = scratch.load_server().err().unwrap();
    assert_error_at(&error, &path, 3, "gband.spawn");
}

#[test]
fn missing_session_field() {
    let (outcome, host) =
        failed_handler("gband.on('WindowOpened', function()\ngband.spawn({ cmd = 'fish' })\nend)");
    let [error] = outcome.errors.as_slice() else {
        panic!("{:?}", outcome.errors);
    };
    assert_eq!(error.location.as_ref().map(|(_, line)| *line), Some(2));
    assert!(error.message.contains("`session`"), "{error}");
    assert!(host.spawned().is_empty());
}

#[test]
fn spawn_returns_the_window_from_the_host() {
    let host = Arc::new(Fake::default());
    let (_scratch, config) = server(
        "gband.cmd.register('open', function()
           return gband.spawn({
             session = 'work',
             cmd = { 'claude', '--session-id', 'x' },
             band = 2,
             after = 4,
             cwd = '/src/wt-a',
             env = { CARD = 'a1' },
           })
         end)",
        Arc::clone(&host),
    );
    let (result, outcome) = config.runtime.command("open", Value::Nil, None);
    clean(&outcome);
    assert_eq!(result, Ok(Value::Int(2)));
    assert_eq!(
        host.spawned(),
        [Spawn {
            session: "work".to_owned(),
            band: Some(BandId(2)),
            after: Some(WindowId(4)),
            launch: Launch {
                program: Some(Program::Argv(
                    ["claude", "--session-id", "x"].map(str::to_owned).to_vec()
                )),
                cwd: Some("/src/wt-a".into()),
                env: vec![("CARD".to_owned(), "a1".to_owned())],
            },
        }]
    );
}

#[test]
fn spawn_errors_at_the_call_line() {
    for (call, mentions) in [
        ("gband.spawn({ session = 'work', width = 1 })", "`width`"),
        ("gband.spawn({ session = 'work', band = 'x' })", "`band`"),
        ("gband.spawn({ session = 'work', after = -1 })", "`after`"),
        ("gband.spawn({ session = 'work', cwd = 'rel' })", "`cwd`"),
        ("gband.spawn({ session = 3 })", "`session`"),
        ("gband.spawn('work')", "table"),
        ("gband.spawn({ session = 'gone' })", "gone"),
    ] {
        let (outcome, _) = failed_handler(&format!(
            "gband.on('WindowOpened', function()\n{call}\nend)"
        ));
        let [error] = outcome.errors.as_slice() else {
            panic!("{call}: {:?}", outcome.errors);
        };
        assert_eq!(
            error.location.as_ref().map(|(_, line)| *line),
            Some(2),
            "{call}: {error}"
        );
        assert!(error.message.contains(mentions), "{call}: {error}");
    }
}

#[test]
fn eval_names_the_default_session() {
    let host = Arc::new(Fake::default());
    let (_scratch, config) = server("", Arc::clone(&host));
    let (answer, outcome) = config
        .runtime
        .eval("return gband.spawn({})", &[], Some("cards"));
    clean(&outcome);
    assert_eq!(answer, Ok(vec![Value::Int(2)]));
    assert_eq!(host.spawned()[0].session, "cards");
    let (answer, _) = config.runtime.eval("return gband.spawn({})", &[], None);
    assert!(answer.unwrap_err().contains("`session`"));
    assert_eq!(host.spawned().len(), 1);
}

#[test]
fn eval_sends_keys_to_the_host() {
    let host = Arc::new(Fake::default());
    let (_scratch, config) = server("", Arc::clone(&host));
    let (answer, outcome) = config.runtime.eval(
        "gband.window.send_text(1, 'a\\n')\ngband.window.send_keys(2, { 'escape', 'ctrl+c' })",
        &[],
        Some("work"),
    );
    clean(&outcome);
    assert_eq!(answer, Ok(vec![]));
    let plain = Pressed::plain;
    assert_eq!(
        host.sent(),
        [
            (
                "work".to_owned(),
                WindowId(1),
                vec![plain(KeyCode::Char('a')), plain(KeyCode::Enter)]
            ),
            (
                "work".to_owned(),
                WindowId(2),
                vec![
                    plain(KeyCode::Escape),
                    gband_lua::keys::parse_key("ctrl+c").unwrap()
                ]
            ),
        ]
    );
}

#[test]
fn window_input_from_a_server_command() {
    let host = Arc::new(Fake::default());
    let (_scratch, config) = server(
        "\n\n\ngband.cmd.register('type', function() gband.window.send_text(1, 'x') end)",
        Arc::clone(&host),
    );
    let (result, _) = config.runtime.command("type", Value::Nil, None);
    assert!(
        result.unwrap_err().contains("gband.window.send_text"),
        "the command names the function"
    );
    assert!(host.sent().is_empty());
}

#[test]
fn window_input_at_load() {
    let scratch = Scratch::new("window-input-loading");
    let path = scratch.server("local a = 1\ngband.window.send_keys(1, 'enter')");
    let error = scratch.load_server().err().unwrap();
    assert_error_at(&error, &path, 2, "gband.window.send_keys");
}

#[test]
fn window_input_errors_send_nothing() {
    let host = Arc::new(Fake::default());
    let (_scratch, config) = server("", Arc::clone(&host));
    for (chunk, mentions) in [
        ("gband.window.send_keys(1, { 'enter', 'nokey' })", "nokey"),
        ("gband.window.send_text(1, 'a\\27')", "U+001B"),
        ("gband.window.send_text(1, 3)", "expected a string"),
        ("gband.window.send_keys('x', 'enter')", "window number"),
    ] {
        let (answer, _) = config.runtime.eval(chunk, &[], Some("work"));
        let error = answer.unwrap_err();
        assert!(error.contains(mentions), "{chunk}: {error}");
    }
    let (answer, _) = config
        .runtime
        .eval("gband.window.send_keys(1, 'enter')", &[], None);
    assert!(answer.unwrap_err().contains("gband.window.send_keys"));
    assert!(host.sent().is_empty());
}
