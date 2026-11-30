use std::fs;
use std::path::Path;

use gband_core::event::LayoutEvent;
use gband_core::input::{Key, KeyCode};
use gband_core::layout::{Direction, SessionAction, WindowId};
use gband_lua::{LoadOptions, Locations, Side};
use gband_protocol::{
    ClientMessage, Key as DataKey, ServerMessage, StreamEvent, Value, socket_path,
};
use gband_server::{CAPACITY, Published, Scripting, ServerConfig, SessionEvent};
use gband_test_support::*;
use tokio::sync::broadcast::{self, Receiver, error::RecvError};
use tokio::time::timeout;

const STAND_IN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/claude/stand-in.sh"
);

async fn start(name: &str) -> (TestServer, Receiver<Published>) {
    let runtime_dir = runtime_dir(name);
    let (sender, receiver) = broadcast::channel(CAPACITY);
    let socket = socket_path(&runtime_dir);
    let server = gband_server::run_with_events(config(&runtime_dir, &["/bin/sh"]), sender);
    let server = TestServer::start_running(runtime_dir, socket, server).await;
    (server, receiver)
}

async fn scripted(name: &str, source: &str) -> (TestServer, Receiver<Published>) {
    let runtime_dir = runtime_dir(name);
    let locations = Locations {
        config: runtime_dir.join("config"),
        plugins: None,
    };
    let file = gband_lua::user_file(&locations.config, Side::Server);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, source).unwrap();
    let loaded = gband_lua::load(&locations, Side::Server, &LoadOptions::default()).unwrap();
    let (scripting, _) = Scripting::new(loaded, None);
    let config = ServerConfig {
        scripting: Some(scripting),
        channel: None,
        ..config(&runtime_dir, &["/bin/sh"])
    };
    let (sender, receiver) = broadcast::channel(CAPACITY);
    let socket = socket_path(&runtime_dir);
    let server = gband_server::run_with_events(config, sender);
    let server = TestServer::start_running(runtime_dir, socket, server).await;
    (server, receiver)
}

async fn next(events: &mut Receiver<Published>) -> SessionEvent {
    let published = timeout(TIMEOUT, events.recv())
        .await
        .expect("no session event arrived")
        .expect("the bus failed");
    assert_eq!(published.session.as_str(), "default");
    published.event
}

async fn until(
    events: &mut Receiver<Published>,
    wanted: impl Fn(&SessionEvent) -> bool,
) -> Vec<SessionEvent> {
    let mut seen = Vec::new();
    loop {
        let event = next(events).await;
        let done = wanted(&event);
        seen.push(event);
        if done {
            return seen;
        }
    }
}

fn opened(event: &SessionEvent) -> Option<WindowId> {
    match event {
        SessionEvent::Layout(LayoutEvent::WindowOpened { window, .. }) => Some(*window),
        _ => None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn subscriber_sees_a_window_opened_by_a_client() {
    let (server, mut events) = start("ev-open").await;
    let mut client = server.attach(80, 24).await;
    let first = client.first();
    until(&mut events, |event| {
        matches!(event, SessionEvent::ClientAttached { .. })
    })
    .await;

    let second = client.open_after(first).await;
    assert_eq!(opened(&next(&mut events).await), Some(second));
}

#[tokio::test(flavor = "multi_thread")]
async fn window_exit_comes_before_its_close() {
    let (server, mut events) = start("ev-exit").await;
    let mut client = server.attach(80, 24).await;
    let first = client.first();
    let second = client.open_after(first).await;
    until(&mut events, |event| opened(event) == Some(second)).await;

    client.type_line_to(second, "exit 3").await;
    let seen = until(&mut events, |event| {
        matches!(
            event,
            SessionEvent::Layout(LayoutEvent::WindowClosed { window, .. }) if *window == second
        )
    })
    .await;
    let exited = seen
        .iter()
        .position(
            |event| matches!(event, SessionEvent::WindowExited { window, .. } if *window == second),
        )
        .expect("no exit before the close");
    assert_eq!(exited, seen.len() - 2, "{seen:?}");
    let SessionEvent::WindowExited { code, signal, .. } = &seen[exited] else {
        unreachable!();
    };
    assert_eq!((*code, *signal), (Some(3), None));
}

#[tokio::test(flavor = "multi_thread")]
async fn attach_then_detach_name_the_same_client() {
    let (server, mut events) = start("ev-attach").await;
    let mut client = server.attach(80, 24).await;
    let seen = until(&mut events, |event| {
        matches!(event, SessionEvent::ClientAttached { .. })
    })
    .await;
    let Some(SessionEvent::ClientAttached { client: attached }) = seen.last().cloned() else {
        unreachable!();
    };

    client.send(&ClientMessage::Detach).await;
    assert_eq!(
        next(&mut events).await,
        SessionEvent::ClientDetached { client: attached }
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn lagging_subscriber_is_told_and_blocks_nothing() {
    let (server, mut events) = start("ev-lag").await;
    let mut client = server.attach(80, 24).await;
    let window = client.first();
    for _ in 0..2000 {
        client.act(SessionAction::CycleWidth(window)).await;
    }
    client.act(SessionAction::ToggleFullWidth(window)).await;
    client
        .wait_until(|client| client.layout.bands()[0].columns[0].full_width)
        .await;

    match events.recv().await {
        Err(RecvError::Lagged(missed)) => assert!(missed > 0),
        other => panic!("expected a lag, got {other:?}"),
    }
    assert!(matches!(
        next(&mut events).await,
        SessionEvent::Layout(LayoutEvent::ColumnWidthChanged { .. })
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn subscriber_sees_floating_and_moves() {
    let (server, mut events) = start("ev-floating").await;
    let mut client = server.attach(80, 24).await;
    let first = client.first();
    let second = client.open_after(first).await;
    until(&mut events, |event| opened(event) == Some(second)).await;
    for action in [
        SessionAction::MoveColumn {
            window: second,
            direction: Direction::Left,
        },
        SessionAction::ToggleFloating {
            window: second,
            after: None,
            floating: None,
        },
        SessionAction::MoveColumn {
            window: second,
            direction: Direction::Right,
        },
        SessionAction::ToggleFloating {
            window: second,
            after: Some(first),
            floating: None,
        },
    ] {
        client.act(action).await;
    }
    let band = client.layout.bands()[0].id;
    let SessionEvent::Layout(LayoutEvent::ColumnMoved { from, to, .. }) = next(&mut events).await
    else {
        panic!("expected a column moved event");
    };
    assert_eq!((from, to), (1, 0));
    let SessionEvent::Layout(LayoutEvent::WindowFloated { window, record, .. }) =
        next(&mut events).await
    else {
        panic!("expected a window floated event");
    };
    assert_eq!((window, record.col), (second, 20));
    let SessionEvent::Layout(LayoutEvent::FloatingBoxChanged { record, .. }) =
        next(&mut events).await
    else {
        panic!("expected a floating box changed event");
    };
    assert_eq!(record.col, 28);
    assert_eq!(
        next(&mut events).await,
        SessionEvent::Layout(LayoutEvent::WindowTiled {
            window: second,
            band,
            column: 1,
            width: record.width,
            full_width: false,
        })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn naming_the_own_layer_publishes_nothing() {
    let (server, mut events) = start("ev-own-layer").await;
    let mut client = server.attach(80, 24).await;
    let first = client.first();
    let second = client.open_after(first).await;
    until(&mut events, |event| opened(event) == Some(second)).await;
    let toggle = |floating| SessionAction::ToggleFloating {
        window: second,
        after: Some(first),
        floating: Some(floating),
    };
    for action in [
        toggle(false),
        toggle(true),
        toggle(true),
        SessionAction::ToggleFullWidth(first),
    ] {
        client.act(action).await;
    }
    assert!(matches!(
        next(&mut events).await,
        SessionEvent::Layout(LayoutEvent::WindowFloated { window, .. }) if window == second
    ));
    assert!(matches!(
        next(&mut events).await,
        SessionEvent::Layout(LayoutEvent::ColumnWidthChanged { .. })
    ));
}

fn agent(state: &str) -> Value {
    Value::Table(vec![
        (DataKey::string("agent"), Value::string("claude")),
        (DataKey::string("state"), Value::string(state)),
    ])
}

fn state_change(event: &SessionEvent, key: &str) -> bool {
    matches!(event, SessionEvent::WindowState { key: changed, .. } if changed == key)
}

fn agent_set(event: &SessionEvent, state: &str) -> bool {
    matches!(event, SessionEvent::WindowState { value: Some(value), .. } if *value == agent(state))
}

async fn press(client: &mut TestClient, window: WindowId, key: char) {
    client.key_to(window, Key::plain(KeyCode::Char(key))).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_state_change_through_the_bus() {
    let (server, mut events) = scripted("ev-agent", "").await;
    let mut client = server.attach(80, 24).await;
    let first = client.first();
    let agent_window = client.open_after(first).await;
    client
        .type_line_to(
            agent_window,
            &format!("bash -c 'exec -a claude bash {STAND_IN}'"),
        )
        .await;
    until(&mut events, |event| agent_set(event, "idle")).await;
    press(&mut client, agent_window, 'w').await;
    until(&mut events, |event| agent_set(event, "working")).await;
    press(&mut client, agent_window, 'b').await;
    let seen = until(&mut events, |event| state_change(event, "agent_state")).await;
    assert_eq!(
        seen.last(),
        Some(&SessionEvent::WindowState {
            window: agent_window,
            key: "agent_state".to_owned(),
            value: Some(agent("blocked")),
            previous: Some(agent("working")),
        })
    );
}

const NOTE: &str = "gband.on('WindowOutput', function(ev)
  if ev.data:find('setnote', 1, true) then
    gband.window_state(ev.session, ev.window).note = 'x'
  end
  if ev.data:find('clearnote', 1, true) then
    gband.window_state(ev.session, ev.window).note = nil
  end
end)";

const SET_NOTE: &str = "printf 'se%s\\n' tnote";
const CLEAR_NOTE: &str = "printf 'cl%s\\n' earnote";

#[tokio::test(flavor = "multi_thread")]
async fn state_set_from_lua_through_the_bus() {
    let (server, mut events) = scripted("ev-note", NOTE).await;
    let mut client = server.attach(80, 24).await;
    let first = client.first();
    client.type_line_to(first, SET_NOTE).await;
    let seen = until(&mut events, |event| state_change(event, "note")).await;
    assert_eq!(
        seen.last(),
        Some(&SessionEvent::WindowState {
            window: first,
            key: "note".to_owned(),
            value: Some(Value::string("x")),
            previous: None,
        })
    );
    client.type_line_to(first, CLEAR_NOTE).await;
    let seen = until(&mut events, |event| state_change(event, "note")).await;
    assert_eq!(
        seen.last(),
        Some(&SessionEvent::WindowState {
            window: first,
            key: "note".to_owned(),
            value: None,
            previous: Some(Value::string("x")),
        })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn equal_value_publishes_nothing() {
    let (server, mut events) = scripted("ev-equal", NOTE).await;
    let mut client = server.attach(80, 24).await;
    let first = client.first();
    client.type_line_to(first, SET_NOTE).await;
    until(&mut events, |event| state_change(event, "note")).await;
    client.type_line_to(first, SET_NOTE).await;
    client.type_line_to(first, CLEAR_NOTE).await;
    let seen = until(&mut events, |event| state_change(event, "note")).await;
    assert!(
        matches!(
            seen.last(),
            Some(SessionEvent::WindowState {
                value: None,
                previous: Some(_),
                ..
            })
        ),
        "{seen:?}"
    );
}

async fn watch(server: &TestServer, name: &str) -> (Peer, ServerMessage) {
    let (mut peer, _) = TestClient::accepted(&server.socket(), 0, 0).await;
    peer.send(&ClientMessage::Events {
        session: session(name),
    })
    .await;
    let answer = timeout(TIMEOUT, peer.recv())
        .await
        .expect("no answer to the events request")
        .expect("the server closed without answering");
    (peer, answer)
}

async fn streamed(peer: &mut Peer) -> StreamEvent {
    let message = timeout(TIMEOUT, peer.recv::<ServerMessage>())
        .await
        .expect("no streamed message arrived")
        .expect("the server closed the stream");
    let ServerMessage::Streamed(event) = message else {
        panic!("expected a streamed message, got {message:?}");
    };
    event
}

async fn streamed_until(
    peer: &mut Peer,
    wanted: impl Fn(&StreamEvent) -> bool,
) -> Vec<StreamEvent> {
    let mut seen = Vec::new();
    loop {
        let event = streamed(peer).await;
        let done = wanted(&event);
        seen.push(event);
        if done {
            return seen;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn events_request_for_an_absent_session() {
    let server = TestServer::start("ev-absent", &["/bin/sh"]).await;
    let _client = server.attach(80, 24).await;
    let (mut peer, answer) = watch(&server, "absent").await;
    assert_eq!(answer, ServerMessage::NoSuchSession);
    assert!(peer.closes().await);
    assert_eq!(server.listed().await, [("default".to_owned(), 1, 1)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn watching_comes_before_streamed_events() {
    let server = TestServer::start("ev-watching", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let first = client.first();
    let second = client.open_after(first).await;
    let band = client.layout.bands()[0].id;
    let (mut peer, answer) = watch(&server, "default").await;
    let ServerMessage::Watching { session, windows } = answer else {
        panic!("expected watching, got {answer:?}");
    };
    assert_eq!(session.as_str(), "default");
    let listed: Vec<(WindowId, bool)> = windows
        .iter()
        .map(|watched| (watched.window, watched.floating))
        .collect();
    assert_eq!(listed, [(first, false), (second, false)]);
    assert!(windows.iter().all(|watched| watched.band == band));
    let third = client.open_after(second).await;
    let seen = streamed_until(&mut peer, |event| {
        matches!(event, StreamEvent::Layout(LayoutEvent::WindowOpened { .. }))
    })
    .await;
    assert_eq!(
        seen.last(),
        Some(&StreamEvent::Layout(LayoutEvent::WindowOpened {
            window: third,
            band,
        }))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn events_stream_counts_as_no_client() {
    let server = TestServer::start("ev-no-client", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let first = client.first();
    let (mut peer, answer) = watch(&server, "default").await;
    assert!(matches!(answer, ServerMessage::Watching { .. }));
    assert_eq!(server.listed().await, [("default".to_owned(), 1, 1)]);
    client.act(SessionAction::ToggleFullWidth(first)).await;
    let seen = streamed_until(&mut peer, |event| {
        matches!(
            event,
            StreamEvent::Layout(LayoutEvent::ColumnWidthChanged { .. })
        )
    })
    .await;
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, StreamEvent::ClientAttached { .. })),
        "{seen:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn session_end_closes_the_stream() {
    let server = TestServer::start("ev-end", &["/bin/sh"]).await;
    let _client = server.attach_to("work", Path::new("/"), 80, 24).await;
    let (mut peer, answer) = watch(&server, "work").await;
    assert!(matches!(answer, ServerMessage::Watching { .. }));
    assert_eq!(server.kill("work").await, ServerMessage::Killed);
    let seen = streamed_until(&mut peer, |event| *event == StreamEvent::Ended).await;
    assert_eq!(seen.last(), Some(&StreamEvent::Ended));
    assert!(peer.closes().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn stopped_reader_gets_a_missed_count() {
    let server = TestServer::start("ev-missed", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let window = client.first();
    let (mut peer, answer) = watch(&server, "default").await;
    assert!(matches!(answer, ServerMessage::Watching { .. }));
    for _ in 0..3000 {
        client.act(SessionAction::CycleWidth(window)).await;
    }
    client.act(SessionAction::ToggleFullWidth(window)).await;
    client
        .wait_until(|client| client.layout.bands()[0].columns[0].full_width)
        .await;
    let seen = streamed_until(&mut peer, |event| matches!(event, StreamEvent::Missed(_))).await;
    assert!(matches!(seen.last(), Some(StreamEvent::Missed(missed)) if *missed > 0));
    assert!(matches!(
        streamed(&mut peer).await,
        StreamEvent::Layout(LayoutEvent::ColumnWidthChanged { .. })
    ));
}
