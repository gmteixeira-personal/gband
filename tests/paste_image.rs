mod common;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use common::*;

const MIB: usize = 1024 * 1024;

fn command(env: &TestEnv, args: &[&str]) -> Command {
    let mut command = env.command(GBAND, args);
    command.env_remove("GBAND_SESSION");
    command
}

fn gband(env: &TestEnv, args: &[&str]) -> Output {
    command(env, args).stdin(Stdio::null()).output().unwrap()
}

fn with_input(mut command: Command, input: Vec<u8>) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let writer = thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap();
    output
}

fn paste(env: &TestEnv, args: &[&str], input: Vec<u8>) -> Output {
    let mut arguments = vec!["paste-image"];
    arguments.extend_from_slice(args);
    with_input(command(env, &arguments), input)
}

fn report(output: &Output) -> String {
    format!(
        "status {:?}\nstdout:\n{}\nstderr:\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn one_line_failure(output: &Output) -> String {
    assert_eq!(output.status.code(), Some(1), "{}", report(output));
    let stderr = String::from_utf8(output.stderr.clone()).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{}", report(output));
    stderr
}

fn scratch_file(env: &TestEnv, name: &str) -> PathBuf {
    env.config_home().parent().unwrap().join(name)
}

struct Server {
    child: Child,
    temp: PathBuf,
}

impl Server {
    fn start(env: &TestEnv) -> Self {
        let temp = scratch_file(env, "tmp");
        fs::create_dir_all(&temp).unwrap();
        let child = command(env, &["server"])
            .env("TMPDIR", &temp)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        wait_until(|| env.socket().exists(), "the server socket");
        Self { child, temp }
    }

    fn images(&self) -> Vec<PathBuf> {
        fs::read_dir(self.temp.join("gband-images"))
            .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
            .unwrap_or_default()
    }

    fn image(&self) -> PathBuf {
        let images = self.images();
        assert_eq!(images.len(), 1, "{images:?}");
        images.into_iter().next().unwrap()
    }

    fn stop(mut self, env: &TestEnv) {
        assert!(gband(env, &["kill-server"]).status.success());
        wait_process_exit(&mut self.child);
    }
}

fn spawn(env: &TestEnv, session: &str, argv: &[&str]) -> String {
    let words: Vec<String> = argv.iter().map(|word| format!("{word:?}")).collect();
    let chunk = format!("return gband.spawn({{ cmd = {{ {} }} }})", words.join(", "));
    let output = gband(env, &["eval", "--on-server", "-s", session, &chunk]);
    assert!(output.status.success(), "{}", report(&output));
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn recorder(env: &TestEnv, session: &str) -> PathBuf {
    let capture = scratch_file(env, &format!("{session}.capture"));
    let ready = scratch_file(env, &format!("{session}.ready"));
    let script = format!(
        "printf '\\033[?2004h'; stty raw -echo; : > '{}'; exec cat > '{}'",
        ready.display(),
        capture.display()
    );
    spawn(env, session, &["sleep", "60"]);
    assert_eq!(spawn(env, session, &["sh", "-c", &script]), "2");
    wait_until(|| ready.exists(), "the recorder in window 2");
    thread::sleep(Duration::from_millis(200));
    capture
}

fn bracketed(path: &Path) -> Vec<u8> {
    [
        b"\x1b[200~".as_slice(),
        path.to_str().unwrap().as_bytes(),
        b"\x1b[201~",
    ]
    .concat()
}

fn wait_for_paste(capture: &Path, path: &Path) {
    let wanted = bracketed(path);
    wait_until(
        || fs::read(capture).is_ok_and(|bytes| bytes.len() >= wanted.len()),
        "the pasted path",
    );
    thread::sleep(Duration::from_millis(200));
    assert_eq!(
        String::from_utf8_lossy(&fs::read(capture).unwrap()),
        String::from_utf8_lossy(&wanted)
    );
}

#[test]
fn paste_a_png_with_no_client_attached() {
    let env = TestEnv::new("paste-image-png");
    let server = Server::start(&env);
    let capture = recorder(&env, "work");
    let png = b"\x89PNG\r\n\x1a\nimage".to_vec();
    let output = paste(
        &env,
        &["-s", "work", "--window", "2", "--mime", "image/png"],
        png.clone(),
    );
    assert_eq!(output.status.code(), Some(0), "{}", report(&output));
    assert!(output.stdout.is_empty(), "{}", report(&output));
    assert!(output.stderr.is_empty(), "{}", report(&output));
    let image = server.image();
    assert!(image.is_absolute());
    assert_eq!(image.extension().and_then(|ext| ext.to_str()), Some("png"));
    assert_eq!(fs::read(&image).unwrap(), png);
    wait_for_paste(&capture, &image);
    server.stop(&env);
}

#[test]
fn paste_image_in_a_windows_session() {
    let env = TestEnv::new("paste-image-window-session");
    let server = Server::start(&env);
    let capture = recorder(&env, "work");
    let output = with_input(
        {
            let mut command = env.command(
                GBAND,
                &["paste-image", "--window", "2", "--mime", "image/png"],
            );
            command.env("GBAND_SESSION", "work");
            command
        },
        b"PNG".to_vec(),
    );
    assert_eq!(output.status.code(), Some(0), "{}", report(&output));
    wait_for_paste(&capture, &server.image());
    server.stop(&env);
}

#[test]
fn jpeg_name() {
    let env = TestEnv::new("paste-image-jpeg");
    let server = Server::start(&env);
    let output = paste(
        &env,
        &["--window", "1", "--mime", "image/jpeg"],
        vec![255, 216, 255],
    );
    assert_eq!(output.status.code(), Some(0), "{}", report(&output));
    assert_eq!(
        server.image().extension().and_then(|ext| ext.to_str()),
        Some("jpg")
    );
    server.stop(&env);
}

#[test]
fn other_type() {
    let env = TestEnv::new("paste-image-gif");
    let server = Server::start(&env);
    let output = paste(
        &env,
        &["--window", "1", "--mime", "image/gif"],
        b"GIF89a".to_vec(),
    );
    assert_eq!(output.status.code(), Some(0), "{}", report(&output));
    assert_eq!(
        server.image().extension().and_then(|ext| ext.to_str()),
        Some("bin")
    );
    server.stop(&env);
}

#[test]
fn not_a_client() {
    let env = TestEnv::new("paste-image-not-client");
    let server = Server::start(&env);
    spawn(&env, "work", &["sh"]);
    let mut stream = command(&env, &["events", "-s", "work"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let (sender, lines) = mpsc::channel();
    let stdout = BufReader::new(stream.stdout.take().unwrap());
    thread::spawn(move || {
        for line in stdout.lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                return;
            }
        }
    });
    let first = lines.recv_timeout(TIMEOUT).unwrap();
    assert!(first.contains(r#""event":"Snapshot""#), "{first}");
    let output = paste(
        &env,
        &["-s", "work", "--window", "1", "--mime", "image/png"],
        b"PNG".to_vec(),
    );
    assert_eq!(output.status.code(), Some(0), "{}", report(&output));
    assert!(
        gband(&env, &["-s", "work", "kill-session"])
            .status
            .success()
    );
    let seen: Vec<String> = std::iter::from_fn(|| lines.recv_timeout(TIMEOUT).ok()).collect();
    assert_eq!(
        seen.last().map(String::as_str),
        Some(r#"{"event":"SessionEnded"}"#)
    );
    assert!(
        !seen.iter().any(|line| line.contains("ClientAttached")),
        "{seen:#?}"
    );
    stream.wait().unwrap();
    server.stop(&env);
}

#[test]
fn image_of_20_mib() {
    let env = TestEnv::new("paste-image-20");
    let server = Server::start(&env);
    let image = vec![0x5a; 20 * MIB];
    let output = paste(
        &env,
        &["--window", "1", "--mime", "image/png"],
        image.clone(),
    );
    assert_eq!(output.status.code(), Some(0), "{}", report(&output));
    assert_eq!(fs::read(server.image()).unwrap(), image);
    server.stop(&env);
}

#[test]
fn image_over_the_limit() {
    let env = TestEnv::new("paste-image-31");
    let server = Server::start(&env);
    let output = paste(
        &env,
        &["--window", "1", "--mime", "image/png"],
        vec![0x5a; 31 * MIB],
    );
    let stderr = one_line_failure(&output);
    assert!(stderr.contains("30 MiB"), "{stderr}");
    assert!(server.images().is_empty());
    server.stop(&env);
}

#[test]
fn empty_input() {
    let env = TestEnv::new("paste-image-empty");
    let output = paste(&env, &["--window", "1", "--mime", "image/png"], Vec::new());
    let stderr = one_line_failure(&output);
    assert!(stderr.contains("standard input holds no image"), "{stderr}");
    assert!(!env.socket().exists());
}

#[test]
fn no_server() {
    let env = TestEnv::new("paste-image-no-server");
    let output = paste(
        &env,
        &["--window", "1", "--mime", "image/png"],
        b"PNG".to_vec(),
    );
    let stderr = one_line_failure(&output);
    assert!(stderr.contains(env.socket().to_str().unwrap()), "{stderr}");
    assert!(!env.socket().exists());
}

#[test]
fn no_such_session() {
    let env = TestEnv::new("paste-image-no-session");
    let server = Server::start(&env);
    let output = paste(
        &env,
        &["-s", "absent", "--window", "1", "--mime", "image/png"],
        b"PNG".to_vec(),
    );
    let stderr = one_line_failure(&output);
    assert!(stderr.contains("absent"), "{stderr}");
    let listed = gband(&env, &["list-sessions"]);
    assert_eq!(String::from_utf8(listed.stdout).unwrap(), "default\t1\t0\n");
    assert!(server.images().is_empty());
    server.stop(&env);
}

#[test]
fn no_such_window() {
    let env = TestEnv::new("paste-image-no-window");
    let server = Server::start(&env);
    spawn(&env, "work", &["sh"]);
    spawn(&env, "work", &["sh"]);
    let output = paste(
        &env,
        &["-s", "work", "--window", "9", "--mime", "image/png"],
        b"PNG".to_vec(),
    );
    let stderr = one_line_failure(&output);
    assert!(stderr.contains("window 9"), "{stderr}");
    assert!(server.images().is_empty());
    server.stop(&env);
}
