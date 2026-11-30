mod common;

use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader};
use std::process::{Child, ChildStdout, Command, ExitStatus, Output, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use common::*;
use serde_json::{Value as Json, json};

const STAND_IN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/crates/server/tests/fixtures/claude/stand-in.sh"
);

fn command(env: &TestEnv, args: &[&str]) -> Command {
    let mut command = env.command(GBAND, args);
    command.env_remove("GBAND_SESSION");
    command
}

fn gband(env: &TestEnv, args: &[&str]) -> Output {
    command(env, args).stdin(Stdio::null()).output().unwrap()
}

fn report(output: &Output) -> String {
    format!(
        "status {:?}\nstdout:\n{}\nstderr:\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn eval(env: &TestEnv, source: &str) {
    let output = gband(env, &["eval", source]);
    assert!(output.status.success(), "{}", report(&output));
}

fn attach(env: &TestEnv, args: &[&str]) -> Attached {
    let mut client = Attached::start_with(env, GBAND, args, 120, 30, |_| {});
    client.wait_for_prompt();
    client.shell_pid(env);
    client
}

fn open_window(env: &TestEnv, client: &mut Attached) {
    let before = client.tiles().len();
    eval(env, "gband.action.open_window()");
    client.wait_for("one more tile", |screen| tiles(screen).len() == before + 1);
    client.wait_for_prompt();
    client.shell_pid(env);
}

struct Stream {
    child: Child,
    stdout: Option<BufReader<ChildStdout>>,
    lines: Option<Receiver<String>>,
}

impl Stream {
    fn start(env: &TestEnv, args: &[&str]) -> Self {
        let mut arguments = vec!["events"];
        arguments.extend_from_slice(args);
        let mut child = command(env, &arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdout: Some(stdout),
            lines: None,
        }
    }

    fn lines(&mut self) -> &Receiver<String> {
        self.lines.get_or_insert_with(|| {
            let stdout = self.stdout.take().expect("the output was closed");
            let (sender, receiver) = mpsc::channel();
            thread::spawn(move || {
                for line in stdout.lines() {
                    let Ok(line) = line else { return };
                    if sender.send(line).is_err() {
                        return;
                    }
                }
            });
            receiver
        })
    }

    fn try_next(&mut self, wait: Duration) -> Option<Json> {
        let line = self.lines().recv_timeout(wait).ok()?;
        Some(serde_json::from_str(&line).unwrap_or_else(|_| panic!("not JSON: {line}")))
    }

    fn next(&mut self) -> Json {
        self.try_next(TIMEOUT).expect("no line arrived")
    }

    fn until(&mut self, wanted: impl Fn(&Json) -> bool) -> Vec<Json> {
        let mut seen = Vec::new();
        loop {
            let line = self
                .try_next(TIMEOUT)
                .unwrap_or_else(|| panic!("the wanted line never arrived; saw {seen:#?}"));
            let done = wanted(&line);
            seen.push(line);
            if done {
                return seen;
            }
        }
    }

    fn rest(&mut self) -> Vec<Json> {
        let mut seen = Vec::new();
        while let Some(line) = self.try_next(TIMEOUT) {
            seen.push(line);
        }
        seen
    }

    fn close_output(&mut self) {
        self.stdout = None;
        self.lines = None;
    }

    fn finish(&mut self) -> (ExitStatus, String) {
        let deadline = Instant::now() + TIMEOUT;
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < deadline, "gband events did not exit");
            thread::sleep(Duration::from_millis(20));
        };
        let mut stderr = String::new();
        std::io::Read::read_to_string(&mut self.child.stderr.take().unwrap(), &mut stderr).unwrap();
        (status, stderr)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn snapshot(env: &TestEnv) -> Json {
    let mut stream = Stream::start(env, &[]);
    stream.next()
}

fn named(event: &str) -> impl Fn(&Json) -> bool + '_ {
    move |line| line["event"] == event
}

fn windows(snapshot: &Json) -> Vec<u64> {
    snapshot["windows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|window| window["window"].as_u64().unwrap())
        .collect()
}

fn agent_state(snapshot: &Json, window: u64) -> Option<String> {
    snapshot["windows"]
        .as_array()?
        .iter()
        .find(|entry| entry["window"] == window)?["state"]["agent_state"]["state"]
        .as_str()
        .map(str::to_owned)
}

fn start_agent(env: &TestEnv, client: &mut Attached) {
    open_window(env, client);
    client.run(&format!("bash -c 'exec -a claude bash {STAND_IN}'"));
    wait_until(
        || agent_state(&snapshot(env), 2).as_deref() == Some("idle"),
        "window 2 idle",
    );
}

fn agent(state: &str) -> Json {
    json!({ "agent": "claude", "state": state })
}

#[test]
fn stream_from_a_pipe() {
    let env = TestEnv::new("events-pipe");
    let _client = attach(&env, &["attach"]);
    let mut stream = Stream::start(&env, &[]);
    let first = stream.next();
    assert_eq!(first["event"], "Snapshot");
    assert_eq!(windows(&first), [1]);
    thread::sleep(Duration::from_millis(300));
    assert!(stream.child.try_wait().unwrap().is_none());
}

#[test]
fn from_a_window() {
    let env = TestEnv::new("events-window");
    let _default = attach(&env, &["-S", "feature", "attach"]);
    let mut work = attach(&env, &["-S", "feature", "attach", "-s", "work"]);
    let path = env.config_home().parent().unwrap().join("events.jsonl");
    work.run(&format!("'{GBAND}' events > '{}' &", path.display()));
    wait_until(
        || {
            fs::read_to_string(&path)
                .is_ok_and(|text| text.lines().next().is_some_and(|line| !line.is_empty()))
        },
        "the snapshot in the file",
    );
    let text = fs::read_to_string(&path).unwrap();
    let first: Json = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(first["session"], "work");
}

#[test]
fn not_a_client() {
    let env = TestEnv::new("events-not-client");
    let _default = attach(&env, &["attach"]);
    let mut work = attach(&env, &["attach", "-s", "work"]);
    work.kill();
    let listed = || String::from_utf8(gband(&env, &["list-sessions"]).stdout).unwrap();
    wait_until(|| listed().contains("work\t1\t0"), "work without a client");
    let mut stream = Stream::start(&env, &["-s", "work"]);
    assert_eq!(stream.next()["event"], "Snapshot");
    assert!(listed().contains("work\t1\t0"), "{}", listed());
    let output = gband(&env, &["kill-session", "-s", "work"]);
    assert!(output.status.success(), "{}", report(&output));
    let seen = stream.rest();
    assert!(!seen.iter().any(named("ClientAttached")), "{seen:#?}");
    assert_eq!(seen.last(), Some(&json!({ "event": "SessionEnded" })));
}

#[test]
fn extra_argument() {
    let env = TestEnv::new("events-extra");
    let output = gband(&env, &["events", "extra"]);
    assert_eq!(output.status.code(), Some(2), "{}", report(&output));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("'extra'"),
        "{}",
        report(&output)
    );
    assert!(!env.socket().exists());
}

#[test]
fn one_event_per_line() {
    let env = TestEnv::new("events-lines");
    let _client = attach(&env, &["attach"]);
    let mut stream = Stream::start(&env, &[]);
    stream.next();
    eval(
        &env,
        "gband.action.open_window({ band = gband.layout().bands[2].id })",
    );
    let seen = stream.until(named("WindowOpened"));
    assert_eq!(
        seen.last(),
        Some(&json!({ "event": "WindowOpened", "window": 2, "band": 2 }))
    );
    assert_eq!(
        stream.next(),
        json!({ "event": "BandAdded", "band": 3, "position": 2 })
    );
}

#[test]
fn snapshot_of_agent_windows() {
    let env = TestEnv::new("events-agent-snapshot");
    let mut client = attach(&env, &["attach"]);
    start_agent(&env, &mut client);
    assert_eq!(
        snapshot(&env),
        json!({
            "event": "Snapshot",
            "session": "default",
            "windows": [
                { "window": 1, "band": 1, "floating": false, "state": {} },
                {
                    "window": 2,
                    "band": 1,
                    "floating": false,
                    "state": { "agent_state": agent("idle") },
                },
            ],
        })
    );
}

#[test]
fn snapshot_order() {
    let env = TestEnv::new("events-order");
    let mut client = attach(&env, &["attach"]);
    open_window(&env, &mut client);
    eval(&env, "gband.action.consume_or_expel_left({ window = 2 })");
    eval(&env, "gband.action.open_window({ floating = true })");
    eval(
        &env,
        "gband.action.open_window({ band = gband.layout().bands[2].id })",
    );
    wait_until(|| windows(&snapshot(&env)).len() == 4, "four windows");
    let first = snapshot(&env);
    let order: Vec<(u64, u64, bool)> = first["windows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|window| {
            (
                window["window"].as_u64().unwrap(),
                window["band"].as_u64().unwrap(),
                window["floating"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        order,
        [(1, 1, false), (2, 1, false), (3, 1, true), (4, 2, false)]
    );
}

#[test]
fn no_change_lost_or_repeated() {
    let env = TestEnv::new("events-no-loss");
    let _client = attach(&env, &["attach"]);
    let script = format!(
        "for i in $(seq 20); do '{GBAND}' eval 'gband.action.open_window()' >/dev/null; sleep 0.01; done"
    );
    let mut opener = env
        .command("sh", &["-c", &script])
        .env_remove("GBAND_SESSION")
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_millis(100));
    let mut stream = Stream::start(&env, &[]);
    let first = stream.next();
    assert!(opener.wait().unwrap().success());
    let all: HashSet<u64> = windows(&snapshot(&env)).into_iter().collect();
    assert_eq!(all.len(), 21);
    let snapshotted: HashSet<u64> = windows(&first).into_iter().collect();
    let mut opened = Vec::new();
    while !all
        .iter()
        .all(|window| snapshotted.contains(window) || opened.contains(window))
    {
        let line = stream.next();
        if line["event"] == "WindowOpened" {
            opened.push(line["window"].as_u64().unwrap());
        }
    }
    let unique: HashSet<u64> = opened.iter().copied().collect();
    assert_eq!(unique.len(), opened.len(), "repeated: {opened:?}");
    assert!(
        unique.is_disjoint(&snapshotted),
        "{opened:?} {snapshotted:?}"
    );
}

#[test]
fn agent_state_change() {
    let env = TestEnv::new("events-agent-change");
    let mut client = attach(&env, &["attach"]);
    start_agent(&env, &mut client);
    let mut stream = Stream::start(&env, &[]);
    stream.next();
    client.send(b"w");
    stream.until(|line| line["event"] == "WindowStateChanged" && line["value"] == agent("working"));
    client.send(b"b");
    let seen = stream.until(named("WindowStateChanged"));
    assert_eq!(
        seen.last(),
        Some(&json!({
            "event": "WindowStateChanged",
            "window": 2,
            "key": "agent_state",
            "value": agent("blocked"),
            "previous": agent("working"),
        }))
    );
}

#[test]
fn agent_exits() {
    let env = TestEnv::new("events-agent-exit");
    let mut client = attach(&env, &["attach"]);
    start_agent(&env, &mut client);
    let mut stream = Stream::start(&env, &[]);
    stream.next();
    let sent = Instant::now();
    client.send(b"q");
    let seen = stream.until(named("WindowStateChanged"));
    assert!(
        sent.elapsed() < Duration::from_secs(1),
        "{:?}",
        sent.elapsed()
    );
    assert_eq!(
        seen.last(),
        Some(&json!({
            "event": "WindowStateChanged",
            "window": 2,
            "key": "agent_state",
            "value": null,
            "previous": agent("idle"),
        }))
    );
}

#[test]
fn program_exits() {
    let env = TestEnv::new("events-exit");
    let mut client = attach(&env, &["attach"]);
    open_window(&env, &mut client);
    eval(&env, "gband.action.focus_column_left()");
    client.wait_for("the first tile focused", |screen| {
        tiles(screen).first().is_some_and(|tile| tile.focused)
    });
    let mut stream = Stream::start(&env, &[]);
    stream.next();
    client.run("exit 3");
    let seen = stream.until(|line| line["event"] == "WindowClosed" && line["window"] == 1);
    let exited = seen
        .iter()
        .position(named("WindowExited"))
        .unwrap_or_else(|| panic!("no exit: {seen:#?}"));
    assert_eq!(
        seen[exited],
        json!({ "event": "WindowExited", "window": 1, "code": 3, "signal": null })
    );
    assert_eq!(exited, seen.len() - 2, "{seen:#?}");
}

#[test]
fn move_a_column() {
    let env = TestEnv::new("events-move");
    let mut client = attach(&env, &["attach"]);
    open_window(&env, &mut client);
    open_window(&env, &mut client);
    let mut stream = Stream::start(&env, &[]);
    stream.next();
    eval(&env, "gband.action.move_column_right({ window = 1 })");
    let seen = stream.until(named("ColumnMoved"));
    assert_eq!(
        seen.last(),
        Some(&json!({ "event": "ColumnMoved", "band": 1, "from": 0, "to": 1 }))
    );
}

#[test]
fn attach_and_detach() {
    let env = TestEnv::new("events-attach");
    let _default = attach(&env, &["attach"]);
    let mut work = attach(&env, &["attach", "-s", "work"]);
    work.kill();
    let mut stream = Stream::start(&env, &["-s", "work"]);
    stream.next();
    let mut again = attach(&env, &["attach", "-s", "work"]);
    let attached = stream.until(named("ClientAttached"));
    again.kill();
    let detached = stream.until(named("ClientDetached"));
    let client = attached.last().unwrap()["client"].clone();
    assert!(client.is_u64(), "{attached:#?}");
    assert_eq!(detached.last().unwrap()["client"], client);
}

#[test]
fn slow_reader() {
    let env = TestEnv::new("events-slow");
    let _client = attach(&env, &["attach"]);
    let mut stream = Stream::start(&env, &[]);
    let mut first = String::new();
    stream
        .stdout
        .as_mut()
        .unwrap()
        .read_line(&mut first)
        .unwrap();
    assert!(first.contains("Snapshot"), "{first}");
    eval(
        &env,
        "for _ = 1, 5000 do gband.action.cycle_column_width() end
gband.action.toggle_full_width()",
    );
    wait_until(
        || {
            let output = gband(
                &env,
                &[
                    "eval",
                    "return gband.layout().bands[1].columns[1].full_width",
                ],
            );
            String::from_utf8_lossy(&output.stdout).trim() == "true"
        },
        "every change applied",
    );
    let mut missed = 0;
    while let Some(line) = stream.try_next(Duration::from_secs(1)) {
        if line["event"] == "EventsMissed" {
            missed += 1;
            assert!(line["count"].as_u64().unwrap() > 0, "{line}");
        }
    }
    assert_eq!(missed, 1);
}

#[test]
fn session_ends() {
    let env = TestEnv::new("events-end");
    let _default = attach(&env, &["attach"]);
    let _work = attach(&env, &["attach", "-s", "work"]);
    let mut stream = Stream::start(&env, &["-s", "work"]);
    stream.next();
    let output = gband(&env, &["kill-session", "-s", "work"]);
    assert!(output.status.success(), "{}", report(&output));
    let seen = stream.rest();
    assert_eq!(seen.last(), Some(&json!({ "event": "SessionEnded" })));
    let (status, stderr) = stream.finish();
    assert_eq!(status.code(), Some(0), "{stderr}");
}

#[test]
fn no_server() {
    let env = TestEnv::new("events-no-server");
    let output = gband(&env, &["events"]);
    assert_eq!(output.status.code(), Some(1), "{}", report(&output));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert!(
        stderr.contains(&env.socket().display().to_string()),
        "{stderr}"
    );
}

#[test]
fn no_such_session() {
    let env = TestEnv::new("events-no-session");
    let _client = attach(&env, &["attach"]);
    let output = gband(&env, &["events", "-s", "absent"]);
    assert_eq!(output.status.code(), Some(1), "{}", report(&output));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert!(stderr.contains("absent"), "{stderr}");
}

#[test]
fn reader_closes_the_pipe() {
    let env = TestEnv::new("events-head");
    let mut client = attach(&env, &["attach"]);
    let mut stream = Stream::start(&env, &[]);
    let mut first = String::new();
    stream
        .stdout
        .as_mut()
        .unwrap()
        .read_line(&mut first)
        .unwrap();
    assert!(first.contains("Snapshot"), "{first}");
    stream.close_output();
    open_window(&env, &mut client);
    let (status, stderr) = stream.finish();
    assert_eq!(status.code(), Some(0), "{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
}

#[test]
fn server_stops() {
    let env = TestEnv::new("events-server-stops");
    let _client = attach(&env, &["attach"]);
    let mut stream = Stream::start(&env, &[]);
    stream.next();
    let output = gband(&env, &["kill-server"]);
    assert!(output.status.success(), "{}", report(&output));
    let (status, stderr) = stream.finish();
    assert_eq!(status.code(), Some(0), "{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
}
