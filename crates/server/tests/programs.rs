use std::time::Duration;

use gband_core::input::{Key, KeyCode};
use gband_core::layout::{Launch, Program, SessionAction, WindowId};
use gband_test_support::*;

async fn converges(name: &str, program: &str) -> TestClient {
    let script = format!("read line; {program}; exec sleep 100");
    let server = TestServer::start(name, &["/bin/sh", "-c", &script]).await;
    let mut client = server.attach(80, 24).await;
    client.key(Key::plain(KeyCode::Enter)).await;
    client.wait_for_text("done").await;
    assert_converges(&server, &mut client).await;
    client
}

#[tokio::test(flavor = "multi_thread")]
async fn colours_and_attributes() {
    converges(
        "prog-sgr",
        r"printf '\033[1;31mbold red\033[0m \033[2;3;4mdim italic underline\033[0m\n\033[7minverse\033[0m \033[38;5;208mindexed\033[0m \033[48;2;1;2;3mtruecolour\033[0m\ndone'",
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn wide_characters() {
    let client = converges(
        "prog-wide",
        r"printf '漢字 x ｗｉｄｅ\n日本語のテキスト\ndone'",
    )
    .await;
    assert!(client.screen().contents().contains("漢字 x"));
}

#[tokio::test(flavor = "multi_thread")]
async fn cursor_addressing_and_erase() {
    converges(
        "prog-cup",
        r"printf '\033[2J\033[5;10Hxyz\033[3;1Habcdefgh\033[3;3H\033[K\033[5;11H\033[1K\033[8;4Hmid\033[8;5H\033[X\033[12;1Hdone'",
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn alternate_screen_with_application_cursor() {
    let client = converges(
        "prog-alt",
        r"printf 'main screen\033[?1049h\033[?1h\033[2;2Halternate\033[4;1Hdone'",
    )
    .await;
    assert!(client.screen().modes().application_cursor);
    assert!(!client.screen().contents().contains("main screen"));
}

#[tokio::test(flavor = "multi_thread")]
async fn scroll_region() {
    converges(
        "prog-region",
        r"printf '\033[2J\033[1;1Htop\033[20;1Hbottom\033[5;10r\033[10;1H'; for i in 1 2 3 4 5 6 7 8 9 10 11 12; do printf '\nline %s' $i; done; printf '\033[r\033[15;1Hdone'",
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn output_longer_than_one_screen() {
    let client = converges(
        "prog-long",
        r"for i in $(seq 1 200); do printf 'line %s\n' $i; done; printf done",
    )
    .await;
    assert!(client.screen().contents().contains("line 200"));
}

async fn open_running(client: &mut TestClient, launch: impl Into<Launch>) -> WindowId {
    let first = client.first();
    let band = client.layout.bands()[0].id;
    client
        .act(SessionAction::open(band, Some(first), launch.into()))
        .await;
    client.wait_until(|client| !client.focus.is_empty()).await;
    client.focus[0]
}

#[tokio::test(flavor = "multi_thread")]
async fn command_line_program_runs_in_the_user_shell() {
    let server = TestServer::start("prog-line", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let window = open_running(
        &mut client,
        Some(Program::CommandLine(
            "echo $GBAND_WINDOW; sleep 5".to_owned(),
        )),
    )
    .await;
    let id = window.to_string();
    client
        .wait_for_window(window, |screen| {
            screen.contents().lines().any(|line| line.trim() == id)
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn old_environment_variable_is_not_set() {
    let server = TestServer::start("prog-old-variable", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let window = open_running(
        &mut client,
        Some(Program::CommandLine(
            "echo \"[$GBAND_PANE] $GBAND_WINDOW\"; sleep 5".to_owned(),
        )),
    )
    .await;
    let expected = format!("[] {window}");
    client
        .wait_for_window(window, |screen| {
            screen
                .contents()
                .lines()
                .any(|line| line.trim() == expected)
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn argument_list_program_runs_without_a_shell() {
    let server = TestServer::start("prog-argv", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let argv = [
        "awk",
        r#"BEGIN { printf "%s-%s", ARGV[1], ARGV[2]; getline line < "-" }"#,
        "a",
        "b",
    ]
    .map(str::to_owned)
    .to_vec();
    let window = open_running(&mut client, Some(Program::Argv(argv))).await;
    client.wait_for_window_text(window, "a-b").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn program_that_cannot_start_leaves_the_layout() {
    let server = TestServer::start("prog-missing", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let before = client.layout.clone();
    let band = before.bands()[0].id;
    client
        .act(SessionAction::open(
            band,
            Some(client.first()),
            Some(Program::Argv(vec!["/nonexistent".to_owned()])),
        ))
        .await;
    assert!(client.pump(Duration::from_millis(500)).await);
    assert_eq!(client.layout, before);
    assert!(client.focus.is_empty());
    client.type_line("echo still-serving").await;
    client.wait_for_text("still-serving\n").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn window_closed_before_its_focus() {
    let server = TestServer::start("prog-closed-focus", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let first = client.first();
    let band = client.layout.bands()[0].id;
    for _ in 0..30 {
        client
            .act(SessionAction::open(
                band,
                Some(first),
                Some(Program::Argv(vec!["true".to_owned()])),
            ))
            .await;
        assert!(client.pump(Duration::from_millis(100)).await);
    }
    assert_eq!(client.windows(), vec![first]);
}

#[tokio::test(flavor = "multi_thread")]
async fn working_directory_of_the_action() {
    let server = TestServer::start("prog-cwd", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let directory = server.runtime_dir.join("worktree");
    std::fs::create_dir(&directory).unwrap();
    let window = open_running(
        &mut client,
        Launch {
            program: Some(Program::CommandLine("pwd; sleep 5".to_owned())),
            cwd: Some(directory.clone()),
            env: Vec::new(),
        },
    )
    .await;
    let expected = directory.to_string_lossy().into_owned();
    client
        .wait_for_window(window, |screen| {
            screen
                .contents()
                .lines()
                .any(|line| line.trim() == expected)
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn variables_of_the_action() {
    let server = TestServer::start("prog-env", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let window = open_running(
        &mut client,
        Launch {
            program: Some(Program::CommandLine(
                "echo \"[$CARD $GBAND_SESSION]\"; sleep 5".to_owned(),
            )),
            cwd: None,
            env: vec![
                ("CARD".to_owned(), "a1".to_owned()),
                ("GBAND_SESSION".to_owned(), "other".to_owned()),
            ],
        },
    )
    .await;
    client
        .wait_for_window(window, |screen| {
            screen
                .contents()
                .lines()
                .any(|line| line.trim() == "[a1 default]")
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn working_directory_that_does_not_exist() {
    let server = TestServer::start("prog-no-cwd", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let before = client.layout.clone();
    let band = before.bands()[0].id;
    client
        .act(SessionAction::open(
            band,
            Some(client.first()),
            Launch {
                program: None,
                cwd: Some("/no/such/dir".into()),
                env: Vec::new(),
            },
        ))
        .await;
    assert!(client.pump(Duration::from_millis(500)).await);
    assert_eq!(client.layout, before);
    assert!(client.focus.is_empty());
}
