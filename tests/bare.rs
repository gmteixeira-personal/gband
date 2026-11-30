mod common;

use std::process::Output;

use common::*;

fn full(env: &TestEnv) -> Attached {
    let mut client = Attached::start(env, 80, 24);
    client.wait_for_prompt();
    client.shell_pid(env);
    label(&mut client);
    client
}

fn label(client: &mut Attached) {
    client.run("echo window=$GBAND_WINDOW");
    client.wait_for_focused("the window label", |lines| {
        lines.iter().any(|line| line.starts_with("window="))
    });
}

fn open(client: &mut Attached) {
    client.send(b"\x00n\r");
    client.wait_for_focused("a new window", |lines| {
        lines.iter().any(|line| line.ends_with('$'))
            && !lines.iter().any(|line| line.starts_with("window="))
    });
    label(client);
}

fn with_windows(env: &TestEnv, count: usize) -> Attached {
    let mut client = full(env);
    for _ in 1..count {
        open(&mut client);
    }
    client
}

fn bare(env: &TestEnv, args: &[&str], cols: u16, rows: u16) -> Attached {
    let args = [&["attach", "--bare"], args].concat();
    Attached::start_with(env, GBAND, &args, cols, rows, |_| {})
}

fn shows(client: &Attached, text: &str) {
    client.wait_for(text, |screen| screen.contents().contains(text));
}

fn line(screen: &Grid, row: usize) -> String {
    screen
        .contents()
        .lines()
        .nth(row)
        .unwrap_or_default()
        .to_owned()
}

fn type_line(client: &mut Attached, line: &str) {
    client.send(format!("{line}\r").as_bytes());
}

fn size(client: &mut Attached, expected: &str) {
    let deadline = std::time::Instant::now() + TIMEOUT;
    loop {
        type_line(client, "clear; stty size");
        std::thread::sleep(std::time::Duration::from_millis(300));
        if client
            .contents()
            .lines()
            .any(|line| line.trim_end() == expected)
        {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the window never reached {expected}; screen:\n{}",
            client.contents()
        );
    }
}

fn list(env: &TestEnv) -> String {
    let output = env.command(GBAND, &["list-sessions"]).output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn refused(client: &mut Attached, text: &str) {
    assert_eq!(client.wait_exit(), 1);
    shows(client, text);
    assert!(!client.screen().alternate_screen());
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

fn shell_of_bare(client: &mut Attached, env: &TestEnv) -> i32 {
    type_line(client, "echo pid=$$");
    client.wait_for("the shell pid", |screen| {
        screen
            .contents()
            .lines()
            .any(|line| line.starts_with("pid="))
    });
    let pid = client
        .contents()
        .lines()
        .find_map(|line| line.strip_prefix("pid=")?.trim().parse().ok())
        .unwrap();
    env.track_shell(pid);
    pid
}

#[test]
fn named_window() {
    let env = TestEnv::new("bare-named");
    let _client = with_windows(&env, 3);
    let viewer = bare(&env, &["--window", "2"], 80, 24);
    shows(&viewer, "window=2");
    assert!(!viewer.contents().contains("window=3"));
}

#[test]
fn focused_window_of_the_chosen_client() {
    let env = TestEnv::new("bare-focused");
    let _client = with_windows(&env, 3);
    let viewer = bare(&env, &[], 80, 24);
    shows(&viewer, "window=3");
}

#[test]
fn no_client_attached() {
    let env = TestEnv::new("bare-no-client");
    let mut client = with_windows(&env, 2);
    client.send(b"\x00D");
    assert_eq!(client.wait_exit(), 0);
    let viewer = bare(&env, &[], 80, 24);
    shows(&viewer, "window=1");
}

#[test]
fn no_server() {
    let env = TestEnv::new("bare-no-server");
    let mut viewer = bare(&env, &[], 80, 24);
    refused(&mut viewer, &env.socket().display().to_string());
    assert!(!env.socket().exists());
}

#[test]
fn no_session() {
    let env = TestEnv::new("bare-no-session");
    let _client = full(&env);
    let mut viewer = bare(&env, &["-s", "work"], 80, 24);
    refused(&mut viewer, "no session named work");
    assert_eq!(list(&env), "default\t1\t1\n");
}

#[test]
fn no_window() {
    let env = TestEnv::new("bare-no-window");
    let _client = with_windows(&env, 2);
    let mut viewer = bare(&env, &["--window", "9"], 80, 24);
    refused(&mut viewer, "no window 9 in session default");
}

#[test]
fn drawn_window() {
    let env = TestEnv::new("bare-drawn");
    let _client = full(&env);
    let output = env
        .command(
            GBAND,
            &[
                "eval",
                "gband.win.open({ kind = 'tiled', lines = { 'drawn' } })",
            ],
        )
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    wait_until(|| list(&env) == "default\t2\t1\n", "the drawn window");
    let mut viewer = bare(&env, &["--window", "2"], 80, 24);
    refused(&mut viewer, "window 2 of session default runs no program");
}

#[test]
fn whole_terminal() {
    let env = TestEnv::new("bare-whole");
    let _client = full(&env);
    let mut viewer = bare(&env, &["--window", "1"], 100, 30);
    size(&mut viewer, "30 100");
    type_line(&mut viewer, "clear; printf 'top\\033[30;1Hend'; sleep 100");
    viewer.wait_for("top and end", |screen| {
        line(screen, 0).starts_with("top") && line(screen, 29).starts_with("end")
    });
    let contents = viewer.contents();
    assert!(
        !contents.contains(['│', '─', '┌', '╭', '┃', '━']),
        "{contents}"
    );
}

#[test]
fn no_sidebar() {
    let env = TestEnv::new("bare-sidebar");
    let _client = full(&env);
    let mut viewer = bare(&env, &["--window", "1"], 80, 24);
    type_line(&mut viewer, "clear; echo first-column");
    viewer.wait_for("the window at column 0", |screen| {
        line(screen, 0).trim_end() == "first-column"
    });
}

#[test]
fn prefix_key_reaches_the_window() {
    let env = TestEnv::new("bare-prefix");
    let _client = full(&env);
    let mut viewer = bare(&env, &["--window", "1"], 80, 24);
    type_line(&mut viewer, "clear; cat -v");
    viewer.send(b"\x00d\r");
    shows(&viewer, "^@d");
    assert!(viewer.child.try_wait().unwrap().is_none());
}

#[test]
fn paste_reaches_the_window() {
    let env = TestEnv::new("bare-paste");
    let _client = full(&env);
    let mut viewer = bare(&env, &["--window", "1"], 80, 24);
    viewer.send(b"\x1b[200~echo pasted-$((40 + 2))\x1b[201~\r");
    shows(&viewer, "pasted-42");
}

#[test]
fn ctrl_c_reaches_the_program() {
    let env = TestEnv::new("bare-ctrl-c");
    let _client = full(&env);
    let mut viewer = bare(&env, &["--window", "1"], 80, 24);
    let shell = shell_of_bare(&mut viewer, &env);
    type_line(&mut viewer, "sleep 100");
    viewer.wait_for_child(shell, "sleep");
    viewer.send(b"\x03");
    type_line(&mut viewer, "echo back-$((40 + 2))");
    shows(&viewer, "back-42");
}

#[test]
fn mouse_at_the_same_cell() {
    let env = TestEnv::new("bare-mouse");
    let _client = full(&env);
    let mut viewer = bare(&env, &["--window", "1"], 80, 24);
    let shell = shell_of_bare(&mut viewer, &env);
    type_line(
        &mut viewer,
        "clear; printf '\\033[?1000h\\033[?1006h'; cat -v",
    );
    viewer.wait_for_child(shell, "cat");
    viewer.send(b"\x1b[<0;11;5M\x1b[<0;11;5m\r");
    shows(&viewer, "[<0;11;5M");
}

#[test]
fn window_takes_the_terminal_size() {
    let env = TestEnv::with_half_columns("bare-size");
    let client = full(&env);
    let mut viewer = bare(&env, &["--window", "1"], 120, 40);
    size(&mut viewer, "40 120");
    let tiles = client.tiles();
    assert_eq!(tiles.len(), 1, "{}", client.contents());
}

#[test]
fn bare_resize() {
    let env = TestEnv::new("bare-resize");
    let _client = full(&env);
    let mut viewer = bare(&env, &["--window", "1"], 80, 24);
    size(&mut viewer, "24 80");
    viewer.resize(100, 30);
    size(&mut viewer, "30 100");
    type_line(&mut viewer, "exit");
    assert_eq!(viewer.wait_exit(), 0);
    shows(&viewer, "[exited]");
}

#[test]
fn program_exits() {
    let env = TestEnv::new("bare-program-exits");
    let _client = with_windows(&env, 2);
    let mut viewer = bare(&env, &["--window", "2"], 80, 24);
    shows(&viewer, "window=2");
    type_line(&mut viewer, "exec true");
    assert_eq!(viewer.wait_exit(), 0);
    shows(&viewer, "[exited]");
    assert_eq!(list(&env), "default\t1\t1\n");
}

#[test]
fn bare_window_closes() {
    let env = TestEnv::new("bare-window-closes");
    let _client = with_windows(&env, 2);
    let mut viewer = bare(&env, &["--window", "2"], 80, 24);
    shows(&viewer, "window=2");
    type_line(&mut viewer, "exit");
    assert_eq!(viewer.wait_exit(), 0);
    shows(&viewer, "[exited]");
    assert!(!viewer.screen().alternate_screen());
    assert_eq!(list(&env), "default\t1\t1\n");
}

#[test]
fn terminal_closes() {
    let env = TestEnv::new("bare-terminal-closes");
    let _client = with_windows(&env, 2);
    let mut viewer = bare(&env, &["--window", "2"], 80, 24);
    shows(&viewer, "window=2");
    viewer.kill();
    assert_eq!(list(&env), "default\t2\t1\n");
}

#[test]
fn not_counted() {
    let env = TestEnv::new("bare-not-counted");
    let _client = full(&env);
    let viewer = bare(&env, &[], 80, 24);
    shows(&viewer, "window=1");
    assert_eq!(list(&env), "default\t1\t1\n");
}

#[test]
fn not_chosen() {
    let env = TestEnv::new("bare-not-chosen");
    let mut server = env.start_server("/bin/sh");
    env.shell_of(&server);
    let mut viewer = bare(&env, &[], 80, 24);
    type_line(&mut viewer, "echo bare-ready");
    shows(&viewer, "bare-ready");
    let output = env.command(GBAND, &["eval", "return 1"]).output().unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        stderr(&output).contains("session default has no client"),
        "{output:?}"
    );
    viewer.finish();
    env.command(GBAND, &["kill-server"]).output().unwrap();
    wait_process_exit(&mut server);
}

#[test]
fn bare_client_of_another_window() {
    let env = TestEnv::with_half_columns("bare-another");
    let mut client = with_windows(&env, 2);
    client.send(b"\x00h");
    client.send(b"\r");
    client.wait_for_focused("window 1 focused", |lines| {
        lines.iter().any(|line| line == "window=1")
    });
    client.run(&format!("clear; {GBAND} attach --bare --window 2"));
    client.wait_for("window 2 in both tiles", |screen| {
        tiles_with_line(screen, "window=2") == 2
    });
}

#[test]
fn bare_client_of_its_own_window() {
    let env = TestEnv::new("bare-own");
    let mut client = full(&env);
    let error = env.root.join("bare-error");
    client.run(&format!(
        "{GBAND} attach --bare --window 1 2> {}; echo status=$?",
        error.display()
    ));
    client.wait_for_line("status=1");
    let error = std::fs::read_to_string(error).unwrap();
    assert_eq!(error.lines().count(), 1, "{error}");
    assert!(
        error.contains("would show the window it runs in"),
        "{error}"
    );
}

#[test]
fn bare_client_starts_no_server() {
    let env = TestEnv::new("bare-starts-nothing");
    let mut viewer = bare(&env, &[], 80, 24);
    assert_eq!(viewer.wait_exit(), 1);
    assert!(!env.socket().exists());
    assert!(!env.lock().exists());
}
