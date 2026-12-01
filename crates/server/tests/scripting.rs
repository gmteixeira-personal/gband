use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gband_core::input::{Key, KeyCode};
use gband_core::layout::{Program, Proportion, SessionAction, WindowId};
use gband_lua::{LoadOptions, Locations, Side};
use gband_protocol::{
    Answer, ClientMessage, Entry, Key as DataKey, Operation, Process, Requirement, ServerMessage,
    SessionName, Target, Value,
};
use gband_server::{Reloader, Scripting, ServerConfig};
use gband_test_support::*;

struct Scripted {
    server: TestServer,
    reloader: Reloader,
    locations: Locations,
}

fn write(path: &Path, source: &str) -> PathBuf {
    let missing: Vec<&Path> = path
        .ancestors()
        .skip(1)
        .take_while(|directory| !directory.exists())
        .collect();
    for directory in missing.into_iter().rev() {
        fs::create_dir(directory).unwrap();
        fs::set_permissions(directory, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(path, source).unwrap();
    path.to_path_buf()
}

fn locations(runtime_dir: &Path) -> Locations {
    Locations {
        config: runtime_dir.join("config"),
        plugins: Some(runtime_dir.join("plugins")),
    }
}

fn server_file(locations: &Locations) -> PathBuf {
    gband_lua::user_file(&locations.config, Side::Server)
}

fn plugin(runtime_dir: &Path, name: &str, manifest_extra: &str, server: &str) -> PathBuf {
    let directory = locations(runtime_dir).plugins.unwrap().join(name);
    write(
        &directory.join("plugin.lua"),
        &format!("return {{ name = '{name}', version = '0.1.0'{manifest_extra} }}"),
    );
    write(&directory.join("server.lua"), server)
}

fn load(locations: &Locations) -> (gband_lua::Config, Option<gband_lua::ConfigError>) {
    match gband_lua::load(locations, Side::Server, &LoadOptions::default()) {
        Ok(config) => (config, None),
        Err(error) => (
            gband_lua::load_defaults(locations, Side::Server, &LoadOptions::default()).unwrap(),
            Some(error),
        ),
    }
}

async fn start_in(runtime_dir: Scratch, source: &str) -> Scripted {
    let locations = locations(&runtime_dir);
    write(&server_file(&locations), source);
    let (loaded, error) = load(&locations);
    let (scripting, reloader) = Scripting::new(loaded, error);
    let loading = locations.clone();
    let scripting = scripting.with_loader(std::sync::Arc::new(move || {
        gband_lua::load(&loading, Side::Server, &LoadOptions::default())
    }));
    let config = ServerConfig {
        scripting: Some(scripting),
        channel: None,
        ..config(&runtime_dir, &["/bin/sh"])
    };
    let server = TestServer::start_with(runtime_dir, config).await;
    Scripted {
        server,
        reloader,
        locations,
    }
}

async fn start(name: &str, source: &str) -> Scripted {
    start_in(runtime_dir(name), source).await
}

impl Scripted {
    fn reload(&self, source: &str) {
        write(&server_file(&self.locations), source);
        self.reloader.reload(gband_lua::load(
            &self.locations,
            Side::Server,
            &LoadOptions::default(),
        ));
    }

    async fn attach(&self) -> TestClient {
        self.server.attach(80, 24).await
    }

    async fn server_answer(&self, operation: Operation) -> Answer {
        let answer = self
            .server
            .control("default", Target::Server, operation)
            .await;
        let ServerMessage::ControlResults(entries) = answer else {
            panic!("{answer:?}");
        };
        let [
            Entry {
                process: Process::Server,
                answer: Some(answer),
            },
        ] = &entries[..]
        else {
            panic!("{entries:?}");
        };
        answer.clone()
    }
}

fn text(value: &str) -> Value {
    Value::string(value)
}

fn field<'a>(data: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Table(entries) = data else {
        return None;
    };
    entries
        .iter()
        .find(|(key, _)| *key == DataKey::string(name))
        .map(|(_, value)| value)
}

fn list(data: &Value) -> Vec<Value> {
    let Value::Table(entries) = data else {
        return Vec::new();
    };
    let mut entries = entries.clone();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries.into_iter().map(|(_, value)| value).collect()
}

fn events(client: &TestClient, wanted: &str) -> Vec<(Value, bool)> {
    client
        .bridge
        .iter()
        .filter_map(|message| match message {
            ServerMessage::Event {
                name, data, queued, ..
            } if name == wanted => Some((data.clone(), *queued)),
            _ => None,
        })
        .collect()
}

async fn event(client: &mut TestClient, wanted: &str) -> Value {
    client
        .wait_until(|client| !events(client, wanted).is_empty())
        .await;
    events(client, wanted).remove(0).0
}

fn results(client: &TestClient, call: u64) -> Option<Result<Value, String>> {
    client.bridge.iter().find_map(|message| match message {
        ServerMessage::Result {
            call: answered,
            result,
        } if *answered == call => Some(result.clone()),
        _ => None,
    })
}

async fn call(
    client: &mut TestClient,
    call: u64,
    name: &str,
    args: Value,
) -> Result<Value, String> {
    client
        .send(&ClientMessage::Command {
            call,
            name: name.to_owned(),
            args,
        })
        .await;
    client
        .wait_until(|client| results(client, call).is_some())
        .await;
    results(client, call).unwrap()
}

fn errors(client: &TestClient) -> Vec<String> {
    client
        .bridge
        .iter()
        .filter_map(|message| match message {
            ServerMessage::ServerError(error) => Some(error.clone()),
            _ => None,
        })
        .collect()
}

const SETTLE: Duration = Duration::from_millis(500);

#[tokio::test(flavor = "multi_thread")]
async fn exit_then_close() {
    let scripted = start(
        "lua-exit-close",
        "local log = {}
gband.on('WindowExited', function(ev) log[#log + 1] = 'exited ' .. ev.window .. ' ' .. tostring(ev.code) end)
gband.on('WindowClosed', function(ev)
  log[#log + 1] = 'closed ' .. ev.window
  gband.emit('log', log)
end)",
    )
    .await;
    let mut client = scripted.attach().await;
    let first = client.first();
    let second = client.open_after(first).await;
    client.type_line_to(second, "exit 3").await;
    let log = event(&mut client, "log").await;
    assert_eq!(
        list(&log),
        [
            text(&format!("exited {second} 3")),
            text(&format!("closed {second}"))
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn handler_replaced() {
    let scripted = start(
        "lua-replaced",
        "gband.on('WindowOpened', function() gband.emit('one') end)",
    )
    .await;
    let mut client = scripted.attach().await;
    scripted.reload(
        "gband.on('WindowOpened', function() gband.emit('two') end)
gband.on('ConfigReloaded', function() gband.emit('reloaded') end)",
    );
    event(&mut client, "reloaded").await;
    client.bridge.clear();
    let first = client.first();
    client.open_after(first).await;
    event(&mut client, "two").await;
    assert!(events(&client, "one").is_empty());
}

const AGENT: &str = "gband.on('WindowOpened', function(ev)
  gband.window_state(ev.session, ev.window).agent = 'waiting'
  gband.emit('hello', { window = ev.window })
end)";

#[tokio::test(flavor = "multi_thread")]
async fn kept_across_reload() {
    let scripted = start("lua-kept", AGENT).await;
    tokio::time::sleep(SETTLE).await;
    let mut client = scripted.attach().await;
    let first = client.first();
    assert_eq!(client.states[&first]["agent"], text("waiting"));
    scripted.reload("gband.on('ConfigReloaded', function() gband.emit('reloaded') end)");
    event(&mut client, "reloaded").await;
    let later = scripted.attach().await;
    assert_eq!(later.states[&first]["agent"], text("waiting"));
}

#[tokio::test(flavor = "multi_thread")]
async fn every_load_counts_failed_ones_included() {
    let scripted = start("lua-load-number", "").await;
    assert_eq!(
        scripted.server_answer(Operation::Errors).await,
        Answer::Errors {
            load: 1,
            errors: Vec::new(),
        }
    );
    scripted.reload("local = 1");
    let Answer::Errors { load: 2, errors } = scripted.server_answer(Operation::Errors).await else {
        panic!("the failed load was not counted");
    };
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("server.lua:1:"), "{errors:?}");
    write(&server_file(&scripted.locations), "");
    assert_eq!(
        scripted.server_answer(Operation::Reload).await,
        Answer::Loaded {
            load: 3,
            error: None,
        }
    );
    assert_eq!(
        scripted.server_answer(Operation::Errors).await,
        Answer::Errors {
            load: 3,
            errors: Vec::new(),
        }
    );
    write(&server_file(&scripted.locations), "error('bad')");
    let Answer::Loaded {
        load: 4,
        error: Some(error),
    } = scripted.server_answer(Operation::Reload).await
    else {
        panic!("the failed forced load was not counted");
    };
    assert!(error.contains("bad"), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn server_errors_listed_since_the_last_good_load() {
    let scripted = start(
        "lua-error-list",
        "gband.on('WindowOpened', function() error('boom') end)",
    )
    .await;
    let mut client = scripted.attach().await;
    let first = client.first();
    let second = client.open_after(first).await;
    client.open_after(second).await;
    client
        .wait_until(|client| {
            client
                .bridge
                .iter()
                .filter(|message| matches!(message, ServerMessage::ServerError(_)))
                .count()
                >= 2
        })
        .await;
    let Answer::Errors { load: 1, errors } = scripted.server_answer(Operation::Errors).await else {
        panic!("wrong load number");
    };
    assert!(errors.len() >= 2, "{errors:?}");
    assert!(
        errors.iter().all(|error| error.contains("boom")),
        "{errors:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn eval_and_command_in_the_server() {
    let scripted = start(
        "lua-control-eval",
        "gband.cmd.register('double', function(args) return args.n * 2 end)",
    )
    .await;
    assert_eq!(
        scripted
            .server_answer(Operation::Eval {
                source: "return gband.side, ...".to_owned(),
                args: vec![text("a")],
            })
            .await,
        Answer::Values(Ok(vec![text("server"), text("a")]))
    );
    assert_eq!(
        scripted
            .server_answer(Operation::Command {
                name: "double".to_owned(),
                args: Value::Table(vec![(DataKey::string("n"), Value::Int(21))]),
            })
            .await,
        Answer::Values(Ok(vec![Value::Int(42)]))
    );
    let Answer::Values(Err(reason)) = scripted
        .server_answer(Operation::Command {
            name: "absent".to_owned(),
            args: Value::Nil,
        })
        .await
    else {
        panic!("an unknown command answered");
    };
    assert!(reason.contains("absent"), "{reason}");
}

#[tokio::test(flavor = "multi_thread")]
async fn attach_order_with_window_names() {
    let scripted = start("lua-attach-names", AGENT).await;
    let mut client = scripted.attach().await;
    let first = client.first();
    client.open_after(first).await;
    tokio::time::sleep(SETTLE).await;
    let (mut peer, _) = TestClient::accepted(&scripted.server.socket(), 80, 24).await;
    peer.send(&ClientMessage::Attach {
        session: SessionName::default(),
        cwd: "/".into(),
        graphics: false,
        sixel: false,
        cell: None,
    })
    .await;
    let mut received = Vec::new();
    loop {
        let message: ServerMessage = peer.recv().await.unwrap();
        received.push(match message {
            ServerMessage::Requirements(_) => break,
            ServerMessage::Layout { .. } => "layout".to_owned(),
            ServerMessage::Snapshot { window, .. } => format!("snapshot {window}"),
            ServerMessage::WindowName { window, .. } => format!("name {window}"),
            ServerMessage::WindowState { window, .. } => format!("state {window}"),
            other => format!("{other:?}"),
        });
    }
    assert_eq!(
        received,
        [
            "layout",
            "snapshot 1",
            "snapshot 2",
            "name 1",
            "name 2",
            "state 1",
            "state 2"
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn attach_order_with_plugin_state() {
    let runtime_dir = runtime_dir("lua-attach-order");
    plugin(&runtime_dir, "agent-status", ", client = '>= 0.1'", AGENT);
    let scripted = start_in(runtime_dir, "").await;
    tokio::time::sleep(SETTLE).await;
    let mut client = scripted.attach().await;
    let first = client.first();
    event(&mut client, "hello").await;
    assert_eq!(
        client.bridge,
        [
            ServerMessage::WindowState {
                window: first,
                key: "agent".to_owned(),
                value: Some(text("waiting")),
            },
            ServerMessage::Requirements(vec![Requirement {
                plugin: "agent-status".to_owned(),
                requirement: ">= 0.1".to_owned(),
            }]),
            ServerMessage::Event {
                name: "hello".to_owned(),
                data: Value::Table(vec![(DataKey::string("window"), Value::Int(1))]),
                queued: true,
                time: match &client.bridge[2] {
                    ServerMessage::Event { time, .. } => *time,
                    other => panic!("{other:?}"),
                },
            },
        ]
    );
    let mut second = scripted.attach().await;
    second.pump(Duration::from_millis(300)).await;
    assert!(events(&second, "hello").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn handler_error_shown() {
    let runtime_dir = runtime_dir("lua-handler-error");
    let file = plugin(
        &runtime_dir,
        "broken",
        "",
        "gband.on('WindowOpened', function()\n  local a = 1\n  local b = 2\n  error('boom')\nend)",
    );
    let scripted = start_in(runtime_dir, "").await;
    let mut client = scripted.attach().await;
    let first = client.first();
    client.open_after(first).await;
    let expected = format!("broken: {}:4: boom", file.display());
    client
        .wait_until(|client| errors(client).contains(&expected))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_prompt_detected() {
    let scripted = start(
        "lua-prompt",
        "local buffers = {}
gband.on('WindowOutput', function(ev)
  local buffer = (buffers[ev.window] or '') .. ev.data
  buffers[ev.window] = buffer
  if buffer:find('\\nto proceed?', 1, true) then
    gband.emit('found', { buffer = buffer })
    buffers[ev.window] = ''
  end
end)",
    )
    .await;
    let mut client = scripted.attach().await;
    client.wait_for_prompt(client.first()).await;
    client
        .type_line("printf 'Do you want\\nto proceed?\\n'")
        .await;
    let found = event(&mut client, "found").await;
    let Some(Value::Bytes(buffer)) = field(&found, "buffer") else {
        panic!("{found:?}");
    };
    let buffer = String::from_utf8_lossy(buffer);
    assert!(buffer.contains("Do you want\r\nto proceed?"), "{buffer:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn input_notice() {
    let scripted = start(
        "lua-input",
        "gband.on('WindowInput', function(ev)
  local keys = {}
  for key in pairs(ev) do keys[#keys + 1] = key end
  table.sort(keys)
  gband.emit('input', { window = ev.window, client = ev.client, keys = table.concat(keys, ',') })
end)",
    )
    .await;
    let mut client = scripted.attach().await;
    let first = client.first();
    client.key(Key::plain(KeyCode::Char('l'))).await;
    client.key(Key::plain(KeyCode::Char('s'))).await;
    client
        .wait_until(|client| events(client, "input").len() == 2)
        .await;
    for (data, _) in events(&client, "input") {
        assert_eq!(
            field(&data, "window"),
            Some(&Value::Int(i64::from(first.0)))
        );
        assert!(matches!(field(&data, "client"), Some(Value::Int(_))));
        assert_eq!(field(&data, "keys"), Some(&text("client,session,window")));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn input_before_its_output() {
    let scripted = start(
        "lua-input-order",
        "local inputs = {}
local tails = {}
local seen = {}
gband.on('WindowInput', function(ev)
  inputs[ev.window] = (inputs[ev.window] or 0) + 1
end)
gband.on('WindowOutput', function(ev)
  if seen[ev.window] then return end
  local tail = (tails[ev.window] or '') .. ev.data
  if tail:find('input', 1, true) then
    seen[ev.window] = true
    gband.emit('seen', { count = inputs[ev.window] or 0 })
  end
  tails[ev.window] = tail:sub(-4)
end)",
    )
    .await;
    let mut client = scripted.attach().await;
    client.wait_for_prompt(client.first()).await;
    client.type_line("printf 'in%s\\n' put").await;
    let seen = event(&mut client, "seen").await;
    assert_eq!(field(&seen, "count"), Some(&Value::Int(2)));
}

#[tokio::test(flavor = "multi_thread")]
async fn close_from_a_handler() {
    let scripted = start(
        "lua-close",
        "gband.on('WindowOutput', function(ev)
  if ev.data:find('bye', 1, true) then
    gband.action.close_window({ session = ev.session, window = ev.window })
  end
end)",
    )
    .await;
    let mut client = scripted.attach().await;
    let first = client.first();
    let second = client.open_after(first).await;
    client.type_line_to(second, "echo by''e").await;
    client
        .wait_until(|client| !client.layout.contains(second))
        .await;
    assert!(client.layout.contains(first));
}

#[tokio::test(flavor = "multi_thread")]
async fn open_without_stealing_focus() {
    let scripted = start(
        "lua-open",
        "gband.cmd.register('open', function(args, ctx)
  gband.action.open_window({ session = ctx.session, band = 1, after = args.after, program = 'sleep 100' })
  return true
end)",
    )
    .await;
    let mut client = scripted.attach().await;
    let first = client.first();
    let band = client.layout.bands()[0].id.0;
    assert_eq!(band, 1);
    let args = Value::Table(vec![(
        DataKey::string("after"),
        Value::Int(i64::from(first.0)),
    )]);
    assert_eq!(
        call(&mut client, 1, "open", args).await,
        Ok(Value::Bool(true))
    );
    client
        .wait_until(|client| client.windows().len() == 2)
        .await;
    client.pump(Duration::from_millis(300)).await;
    assert!(client.focus.is_empty(), "{:?}", client.focus);
}

#[tokio::test(flavor = "multi_thread")]
async fn action_from_the_servers_lua() {
    let scripted = start(
        "lua-action",
        "gband.on('WindowOpened', function(ev)
  if ev.window > 1 then
    gband.action.grow_column_width({ session = ev.session, window = ev.window })
  end
end)",
    )
    .await;
    let mut client = scripted.attach().await;
    let first = client.first();
    let second = client.open_after(first).await;
    client
        .wait_until(|client| {
            client.layout.bands()[0]
                .columns
                .iter()
                .find(|column| column.windows.contains(&second))
                .is_some_and(|column| {
                    u64::from(column.width.num) * u64::from(Proportion::ONE_HALF.den)
                        > u64::from(Proportion::ONE_HALF.num) * u64::from(column.width.den)
                })
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn float_and_tile_from_the_servers_lua() {
    let scripted = start(
        "lua-floating",
        "gband.on('WindowOpened', function(ev)
  if ev.window == 2 then
    gband.action.toggle_window_floating({ session = ev.session, window = ev.window })
    gband.action.open_window({ session = ev.session, band = ev.band, floating = true })
  end
end)",
    )
    .await;
    let mut client = scripted.attach().await;
    let first = client.first();
    let second = client.open_after(first).await;
    client
        .wait_until(|client| client.layout.bands()[0].floating.len() == 2)
        .await;
    let floating: Vec<_> = client.layout.bands()[0]
        .floating
        .iter()
        .map(|floating| floating.window)
        .collect();
    assert_eq!(floating[0], second);
    assert_eq!(client.layout.bands()[0].columns.len(), 1);
}

async fn first_grown(client: &mut TestClient, first: WindowId) {
    client
        .wait_until(|client| {
            client.layout.bands()[0]
                .columns
                .iter()
                .find(|column| column.windows.contains(&first))
                .is_some_and(|column| column.width != Proportion::ONE_HALF)
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_handlers_float_one_window() {
    let scripted = start(
        "lua-float-twice",
        "for _ = 1, 2 do
  gband.on('WindowOpened', function(ev)
    if ev.window == 2 then
      gband.action.toggle_window_floating({ session = ev.session, window = ev.window, floating = true })
    end
  end)
end
gband.on('WindowOpened', function(ev)
  if ev.window == 2 then
    gband.action.grow_column_width({ session = ev.session, window = 1 })
  end
end)",
    )
    .await;
    let mut client = scripted.attach().await;
    let first = client.first();
    let second = client.open_after(first).await;
    first_grown(&mut client, first).await;
    let floating: Vec<_> = client.layout.bands()[0]
        .floating
        .iter()
        .map(|floating| floating.window)
        .collect();
    assert_eq!(floating, [second]);
    assert!(client.layout.locate(second).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn tile_a_tiled_window_from_the_server() {
    let scripted = start(
        "lua-tile-tiled",
        "gband.on('WindowOpened', function(ev)
  if ev.window == 2 then
    gband.action.toggle_window_floating({ session = ev.session, window = ev.window, floating = false })
    gband.action.grow_column_width({ session = ev.session, window = 1 })
  end
end)",
    )
    .await;
    let mut client = scripted.attach().await;
    let first = client.first();
    let second = client.open_after(first).await;
    first_grown(&mut client, first).await;
    let band = &client.layout.bands()[0];
    assert!(band.floating.is_empty());
    let columns: Vec<_> = band
        .columns
        .iter()
        .map(|column| column.windows.clone())
        .collect();
    assert_eq!(columns, [vec![first], vec![second]]);
}

const COMMANDS: &str = "gband.cmd.register('focus', function(args, ctx)
  ctx.focus(args.window)
  return args.window
end)
gband.cmd.register('boom', function() error('boom') end)
gband.cmd.register('broadcast', function(args, ctx)
  gband.emit('agent.waiting', { window = 1 })
  gband.emit('mine', {}, { session = ctx.session })
  return true
end)";

#[tokio::test(flavor = "multi_thread")]
async fn command_focuses_for_its_caller() {
    let scripted = start("lua-focus", COMMANDS).await;
    let mut caller = scripted.attach().await;
    let mut other = scripted.attach().await;
    let first = caller.first();
    let second = caller.open_after(first).await;
    other.wait_until(|client| client.windows().len() == 2).await;
    let focused_before = caller.focus.len();
    let args = Value::Table(vec![(
        DataKey::string("window"),
        Value::Int(i64::from(first.0)),
    )]);
    assert_eq!(
        call(&mut caller, 7, "focus", args).await,
        Ok(Value::Int(i64::from(first.0)))
    );
    caller
        .wait_until(|client| client.focus.len() > focused_before)
        .await;
    assert_eq!(caller.focus.last(), Some(&first));
    other.pump(Duration::from_millis(300)).await;
    assert!(other.focus.is_empty(), "{:?}", other.focus);
    assert_ne!(first, second);
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_and_failing_commands() {
    let scripted = start("lua-failing", COMMANDS).await;
    let mut client = scripted.attach().await;
    let unknown = call(&mut client, 1, "absent", Value::Nil).await;
    assert!(unknown.unwrap_err().contains("absent"));
    let failed = call(&mut client, 2, "boom", Value::Nil).await;
    assert!(failed.unwrap_err().contains("boom"));
    client
        .wait_until(|client| errors(client).iter().any(|error| error.contains("boom")))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn commands_without_a_server_runtime() {
    let server = TestServer::start("lua-none", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let result = call(&mut client, 1, "anything", Value::Nil).await;
    assert!(result.unwrap_err().contains("anything"));
    assert_eq!(client.bridge[0], ServerMessage::Requirements(Vec::new()));
}

#[tokio::test(flavor = "multi_thread")]
async fn broadcast_and_one_session() {
    let scripted = start("lua-broadcast", COMMANDS).await;
    let mut work = scripted
        .server
        .attach_to("work", Path::new("/"), 80, 24)
        .await;
    let mut play = scripted
        .server
        .attach_to("play", Path::new("/"), 80, 24)
        .await;
    assert_eq!(
        call(&mut work, 1, "broadcast", Value::Nil).await,
        Ok(Value::Bool(true))
    );
    let data = event(&mut play, "agent.waiting").await;
    assert_eq!(field(&data, "window"), Some(&Value::Int(1)));
    event(&mut work, "agent.waiting").await;
    event(&mut work, "mine").await;
    play.pump(Duration::from_millis(300)).await;
    assert!(events(&play, "mine").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn sessions_and_layout() {
    let scripted = start(
        "lua-structure",
        "gband.cmd.register('describe', function(args, ctx)
  local session = gband.session(ctx.session)
  return {
    names = gband.sessions(),
    windows = #session.bands[1].columns,
    clients = #session.clients,
    missing = gband.window_state(ctx.session, 99) == nil,
  }
end)",
    )
    .await;
    let mut client = scripted.attach().await;
    let described = call(&mut client, 1, "describe", Value::Nil).await.unwrap();
    assert_eq!(
        field(&described, "names").map(list),
        Some(vec![text("default")])
    );
    assert_eq!(field(&described, "windows"), Some(&Value::Int(1)));
    assert_eq!(field(&described, "clients"), Some(&Value::Int(1)));
    assert_eq!(field(&described, "missing"), Some(&Value::Bool(true)));
}

const STAND_IN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/claude/stand-in.sh"
);

fn agent_state(client: &TestClient, window: WindowId) -> Option<String> {
    let value = client.states.get(&window)?.get("agent_state")?;
    assert_eq!(field(value, "agent"), Some(&text("claude")), "{value:?}");
    match field(value, "state") {
        Some(Value::Bytes(state)) => Some(String::from_utf8_lossy(state).into_owned()),
        other => panic!("{other:?}"),
    }
}

async fn wait_for_agent(client: &mut TestClient, window: WindowId, state: Option<&str>) {
    client
        .wait_until(|client| agent_state(client, window).as_deref() == state)
        .await;
}

async fn press(client: &mut TestClient, window: WindowId, key: char) {
    client.key_to(window, Key::plain(KeyCode::Char(key))).await;
}

async fn run_stand_in(client: &mut TestClient, window: WindowId) {
    client.wait_for_prompt(window).await;
    client
        .type_line_to(window, &format!("bash -c 'exec -a claude bash {STAND_IN}'"))
        .await;
    wait_for_agent(client, window, Some("idle")).await;
}

async fn agent_beside_a_shell(client: &mut TestClient) -> (WindowId, WindowId) {
    let first = client.first();
    let agent = client.open_after(first).await;
    run_stand_in(client, agent).await;
    (first, agent)
}

async fn done_agent(client: &mut TestClient) -> (WindowId, WindowId) {
    let (first, agent) = agent_beside_a_shell(client).await;
    client.send(&ClientMessage::Focused(Some(first))).await;
    press(client, agent, 'w').await;
    wait_for_agent(client, agent, Some("working")).await;
    press(client, agent, 'i').await;
    wait_for_agent(client, agent, Some("done")).await;
    (first, agent)
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_identified_from_its_arguments() {
    let scripted = start("agent-identified", "").await;
    let mut client = scripted.attach().await;
    let first = client.first();
    let band = client.layout.bands()[0].id;
    let opened = std::time::Instant::now();
    client
        .act(SessionAction::open(
            band,
            Some(first),
            Some(Program::Argv(vec![
                "bash".to_owned(),
                "-c".to_owned(),
                "exec -a claude sleep 3".to_owned(),
            ])),
        ))
        .await;
    client.wait_until(|client| !client.focus.is_empty()).await;
    let window = client.focus[0];
    client
        .wait_until(|client| agent_state(client, window).is_some())
        .await;
    assert!(
        opened.elapsed() < Duration::from_secs(2),
        "{:?}",
        opened.elapsed()
    );
    assert_eq!(agent_state(&client, window).as_deref(), Some("unknown"));
    assert_eq!(agent_state(&client, first), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_dropped_after_it_exits() {
    let scripted = start("agent-dropped", "").await;
    let mut client = scripted.attach().await;
    let first = client.first();
    client.wait_for_prompt(first).await;
    client
        .type_line_to(first, "bash -c 'exec -a claude sleep 3'")
        .await;
    wait_for_agent(&mut client, first, Some("unknown")).await;
    let exited = std::time::Instant::now();
    wait_for_agent(&mut client, first, None).await;
    assert!(
        exited.elapsed() < Duration::from_secs(3),
        "{:?}",
        exited.elapsed()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn key_while_working() {
    let scripted = start("agent-working", "").await;
    let mut client = scripted.attach().await;
    let first = client.first();
    run_stand_in(&mut client, first).await;
    press(&mut client, first, 'w').await;
    wait_for_agent(&mut client, first, Some("working")).await;
    assert_eq!(
        client.states[&first]["agent_state"],
        Value::Table(vec![
            (DataKey::string("agent"), text("claude")),
            (DataKey::string("state"), text("working")),
        ])
    );
    press(&mut client, first, 'b').await;
    wait_for_agent(&mut client, first, Some("blocked")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn key_removed() {
    let scripted = start("agent-removed", "").await;
    let mut client = scripted.attach().await;
    let first = client.first();
    run_stand_in(&mut client, first).await;
    press(&mut client, first, 'q').await;
    wait_for_agent(&mut client, first, None).await;
    assert!(!client.states[&first].contains_key("agent_state"));
}

#[tokio::test(flavor = "multi_thread")]
async fn state_at_attach() {
    let scripted = start("agent-attach", "").await;
    let mut client = scripted.attach().await;
    let first = client.first();
    run_stand_in(&mut client, first).await;
    press(&mut client, first, 'b').await;
    wait_for_agent(&mut client, first, Some("blocked")).await;
    let second = scripted.attach().await;
    assert_eq!(agent_state(&second, first).as_deref(), Some("blocked"));
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_finishes_in_the_focused_window() {
    let scripted = start("agent-focused", "").await;
    let mut client = scripted.attach().await;
    let (_, agent) = agent_beside_a_shell(&mut client).await;
    client.send(&ClientMessage::Focused(Some(agent))).await;
    press(&mut client, agent, 'w').await;
    wait_for_agent(&mut client, agent, Some("working")).await;
    press(&mut client, agent, 'i').await;
    wait_for_agent(&mut client, agent, Some("idle")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_client_looks() {
    let scripted = start("agent-looks", "").await;
    let mut client = scripted.attach().await;
    let (_, agent) = done_agent(&mut client).await;
    let mut second = scripted.attach().await;
    assert_eq!(agent_state(&second, agent).as_deref(), Some("done"));
    second.send(&ClientMessage::Focused(Some(agent))).await;
    wait_for_agent(&mut second, agent, Some("idle")).await;
    wait_for_agent(&mut client, agent, Some("idle")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn done_across_a_detach() {
    let scripted = start("agent-detach", "").await;
    let mut client = scripted.attach().await;
    let (first, agent) = agent_beside_a_shell(&mut client).await;
    client.send(&ClientMessage::Focused(Some(agent))).await;
    press(&mut client, agent, 'l').await;
    wait_for_agent(&mut client, agent, Some("working")).await;
    client.send(&ClientMessage::Detach).await;
    drop(client);
    tokio::time::sleep(Duration::from_millis(2000)).await;
    let mut client = scripted.attach().await;
    client.send(&ClientMessage::Focused(Some(first))).await;
    client.pump(Duration::from_millis(300)).await;
    assert_eq!(agent_state(&client, agent).as_deref(), Some("done"));
}

#[tokio::test(flavor = "multi_thread")]
async fn typed_into() {
    let scripted = start("agent-typed", "").await;
    let mut client = scripted.attach().await;
    let (_, agent) = done_agent(&mut client).await;
    client
        .send(&ClientMessage::Paste {
            window: agent,
            text: "x".to_owned(),
        })
        .await;
    wait_for_agent(&mut client, agent, Some("idle")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn focus_outside_the_session_ignored() {
    let scripted = start("agent-outside", "").await;
    let mut client = scripted.attach().await;
    let (_, agent) = done_agent(&mut client).await;
    client
        .send(&ClientMessage::Focused(Some(WindowId(99))))
        .await;
    client.pump(Duration::from_millis(300)).await;
    assert_eq!(agent_state(&client, agent).as_deref(), Some("done"));
}

const SPAWN: &str = "gband.cmd.register('spawn', function(args)
  return gband.spawn(args)
end)
gband.cmd.register('close_then_spawn', function(args, ctx)
  gband.action.close_window({ session = ctx.session, window = args.window })
  return gband.spawn({ session = ctx.session })
end)
gband.on('SessionCreated', function(ev)
  created = ev.session
end)";

fn table(fields: &[(&str, Value)]) -> Value {
    Value::Table(
        fields
            .iter()
            .map(|(name, value)| (DataKey::string(*name), value.clone()))
            .collect(),
    )
}

fn strings(items: &[&str]) -> Value {
    Value::Table(
        items
            .iter()
            .enumerate()
            .map(|(index, item)| (DataKey::Int(index as i64 + 1), text(item)))
            .collect(),
    )
}

fn columns(client: &TestClient) -> Vec<Vec<WindowId>> {
    client.layout.bands()[0]
        .columns
        .iter()
        .map(|column| column.windows.clone())
        .collect()
}

async fn spawn_failure(client: &mut TestClient, call_number: u64, args: Value, mentions: &str) {
    let before = client.layout.clone();
    let result = call(client, call_number, "spawn", args).await;
    let error = result.unwrap_err();
    assert!(error.contains(mentions), "{error}");
    client.pump(Duration::from_millis(300)).await;
    assert_eq!(client.layout, before);
}

async fn session_names(scripted: &Scripted) -> Vec<String> {
    scripted
        .server
        .list()
        .await
        .into_iter()
        .map(|summary| summary.name.to_string())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn spawn_from_a_server_command() {
    let scripted = start("lua-spawn", SPAWN).await;
    let mut client = scripted.attach().await;
    let first = client.first();
    let args = table(&[
        ("session", text("default")),
        ("cmd", strings(&["sleep", "60"])),
    ]);
    assert_eq!(call(&mut client, 1, "spawn", args).await, Ok(Value::Int(2)));
    client
        .wait_until(|client| client.windows().len() == 2)
        .await;
    assert_eq!(columns(&client), [vec![first], vec![WindowId(2)]]);
    client.pump(Duration::from_millis(300)).await;
    assert!(client.focus.is_empty(), "{:?}", client.focus);
}

#[tokio::test(flavor = "multi_thread")]
async fn spawn_appended_to_the_first_band() {
    let scripted = start("lua-spawn-append", SPAWN).await;
    let mut client = scripted.attach().await;
    let first = client.first();
    let second = client.open_after(first).await;
    client.send(&ClientMessage::Focused(Some(first))).await;
    let spawned = call(
        &mut client,
        1,
        "spawn",
        table(&[("session", text("default"))]),
    )
    .await;
    assert_eq!(spawned, Ok(Value::Int(3)));
    client
        .wait_until(|client| client.windows().len() == 3)
        .await;
    assert_eq!(
        columns(&client),
        [vec![first], vec![second], vec![WindowId(3)]]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn spawn_after_a_named_window() {
    let scripted = start("lua-spawn-after", SPAWN).await;
    let mut client = scripted.attach().await;
    let first = client.first();
    let second = client.open_after(first).await;
    let args = table(&[
        ("session", text("default")),
        ("after", Value::Int(i64::from(first.0))),
    ]);
    assert_eq!(call(&mut client, 1, "spawn", args).await, Ok(Value::Int(3)));
    client
        .wait_until(|client| client.windows().len() == 3)
        .await;
    assert_eq!(
        columns(&client),
        [vec![first], vec![WindowId(3)], vec![second]]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn spawn_in_an_absent_band() {
    let scripted = start("lua-spawn-band", SPAWN).await;
    let mut client = scripted.attach().await;
    let args = table(&[("session", text("default")), ("band", Value::Int(3))]);
    spawn_failure(&mut client, 1, args, "`band`").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn spawn_before_a_queued_action() {
    let scripted = start("lua-spawn-order", SPAWN).await;
    let mut client = scripted.attach().await;
    let first = client.first();
    let args = table(&[("window", Value::Int(i64::from(first.0)))]);
    assert_eq!(
        call(&mut client, 1, "close_then_spawn", args).await,
        Ok(Value::Int(2))
    );
    client
        .wait_until(|client| client.windows() == [WindowId(2)])
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn spawn_of_a_program_that_cannot_start() {
    let scripted = start("lua-spawn-missing", SPAWN).await;
    let mut client = scripted.attach().await;
    let args = table(&[
        ("session", text("default")),
        ("cmd", strings(&["/nonexistent"])),
    ]);
    spawn_failure(&mut client, 1, args, "/nonexistent").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn spawn_in_a_directory_that_does_not_exist() {
    let scripted = start("lua-spawn-no-dir", SPAWN).await;
    let mut client = scripted.attach().await;
    let args = table(&[("session", text("default")), ("cwd", text("/no/such/dir"))]);
    spawn_failure(&mut client, 1, args, "/no/such/dir").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn spawn_creates_a_session_for_an_agent() {
    let scripted = start("lua-spawn-new", SPAWN).await;
    let mut client = scripted.attach().await;
    let args = table(&[
        ("session", text("cards")),
        ("cmd", strings(&["sleep", "60"])),
        ("cwd", text("/tmp")),
    ]);
    assert_eq!(call(&mut client, 1, "spawn", args).await, Ok(Value::Int(1)));
    assert_eq!(
        scripted.server.listed().await,
        [("cards".to_owned(), 1, 0), ("default".to_owned(), 1, 1)]
    );
    let created = Operation::Eval {
        source: "return created".to_owned(),
        args: Vec::new(),
    };
    for _ in 0..50 {
        if scripted.server_answer(created.clone()).await == Answer::Values(Ok(vec![text("cards")]))
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("SessionCreated never ran for cards");
}

#[tokio::test(flavor = "multi_thread")]
async fn window_of_a_new_session_starts_in_its_directory() {
    let scripted = start("lua-spawn-new-dir", SPAWN).await;
    let directory = scripted.server.runtime_dir.join("worktree");
    fs::create_dir(&directory).unwrap();
    let mut client = scripted.attach().await;
    let args = table(&[
        ("session", text("cards")),
        ("cmd", text("pwd; sleep 5")),
        ("cwd", text(&directory.to_string_lossy())),
    ]);
    assert_eq!(call(&mut client, 1, "spawn", args).await, Ok(Value::Int(1)));
    let mut cards = scripted
        .server
        .attach_to("cards", Path::new("/"), 200, 24)
        .await;
    cards
        .wait_for_window_text(WindowId(1), &directory.to_string_lossy())
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn placement_for_a_new_session() {
    let scripted = start("lua-spawn-new-after", SPAWN).await;
    let mut client = scripted.attach().await;
    let args = table(&[("session", text("cards")), ("after", Value::Int(1))]);
    spawn_failure(&mut client, 1, args, "`after`").await;
    assert_eq!(session_names(&scripted).await, ["default"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn new_session_whose_program_cannot_start() {
    let scripted = start("lua-spawn-new-missing", SPAWN).await;
    let mut client = scripted.attach().await;
    let args = table(&[
        ("session", text("cards")),
        ("cmd", strings(&["/nonexistent"])),
    ]);
    spawn_failure(&mut client, 1, args, "/nonexistent").await;
    assert_eq!(session_names(&scripted).await, ["default"]);
}

fn eval(source: &str) -> Operation {
    Operation::Eval {
        source: source.to_owned(),
        args: Vec::new(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn server_input_in_call_order() {
    let scripted = start("lua-input-order", "").await;
    let mut client = scripted.attach().await;
    let first = client.first();
    client.wait_for_prompt(first).await;
    let source = format!(
        "gband.window.send_text({first}, 'echo in-order')\ngband.window.send_keys({first}, 'enter')"
    );
    assert_eq!(
        scripted.server_answer(eval(&source)).await,
        Answer::Values(Ok(Vec::new()))
    );
    client.wait_for_line("in-order").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn server_input_to_a_spawned_window() {
    let scripted = start("lua-input-spawned", "").await;
    let mut client = scripted.attach().await;
    let first = client.first();
    let answer = scripted
        .server_answer(eval(
            "local w = gband.spawn({ cmd = 'cat' })\ngband.window.send_text(w, 'ok\\n')\nreturn w",
        ))
        .await;
    let spawned = WindowId(first.0 + 1);
    assert_eq!(
        answer,
        Answer::Values(Ok(vec![Value::Int(i64::from(spawned.0))]))
    );
    client
        .wait_for_window(spawned, |screen| {
            screen
                .contents()
                .lines()
                .filter(|line| *line == "ok")
                .count()
                == 2
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn server_input_to_an_absent_window() {
    let scripted = start("lua-input-absent", "").await;
    let _client = scripted.attach().await;
    let Answer::Values(Err(reason)) = scripted
        .server_answer(eval("gband.window.send_text(5, 'x')"))
        .await
    else {
        panic!("the eval succeeded");
    };
    assert!(reason.contains("window 5"), "{reason}");
    assert!(reason.contains("default"), "{reason}");
}

async fn typed(scripted: &Scripted) -> Answer {
    scripted.server_answer(eval("return typed")).await
}

#[tokio::test(flavor = "multi_thread")]
async fn server_input_runs_no_input_handler() {
    let scripted = start(
        "lua-input-no-event",
        "typed = 0\ngband.on('WindowInput', function() typed = typed + 1 end)",
    )
    .await;
    let mut client = scripted.attach().await;
    let first = client.first();
    client.wait_for_prompt(first).await;
    let source = format!("gband.window.send_text({first}, 'x')");
    assert_eq!(
        scripted.server_answer(eval(&source)).await,
        Answer::Values(Ok(Vec::new()))
    );
    press(&mut client, first, 'y').await;
    let zero = Answer::Values(Ok(vec![Value::Int(0)]));
    for _ in 0..100 {
        if typed(&scripted).await != zero {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    client.pump(Duration::from_millis(300)).await;
    assert_eq!(
        typed(&scripted).await,
        Answer::Values(Ok(vec![Value::Int(1)]))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn server_input_leaves_a_done_window_done() {
    let scripted = start("lua-input-done", "").await;
    let mut client = scripted.attach().await;
    let (_, agent) = done_agent(&mut client).await;
    let source = format!("gband.window.send_text({agent}, 'x')");
    assert_eq!(
        scripted.server_answer(eval(&source)).await,
        Answer::Values(Ok(Vec::new()))
    );
    client.pump(Duration::from_millis(500)).await;
    assert_eq!(agent_state(&client, agent).as_deref(), Some("done"));
}
