use gband_core::input::{Key, KeyCode};
use gband_core::layout::{SessionAction, TargetPlace, WindowContent, WindowId};
use gband_protocol::{ClientMessage, Hello, HelloReply, PROTOCOL_VERSION, ServerMessage};
use gband_test_support::*;

#[tokio::test(flavor = "multi_thread")]
async fn snapshot_and_updates_match_the_server() {
    let server = TestServer::start("match", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    client
        .type_line(r"printf '\033[1;31mred\033[0m \033[42mgreen\033[0m\033[?1h\033[?2004h done\n'")
        .await;
    client.wait_for_text("green done").await;
    assert_converges(&server, &mut client).await;
    assert!(client.screen().modes().application_cursor);
    assert!(client.screen().modes().bracketed_paste);
}

#[tokio::test(flavor = "multi_thread")]
async fn slow_client_converges() {
    let runtime_dir = runtime_dir("slow");
    let first_marker = runtime_dir.join("first");
    let second_marker = runtime_dir.join("second");
    let server = TestServer::start_in(runtime_dir, &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let first = client.first();
    let second = client.open_after(first).await;
    client
        .type_line_to(
            first,
            &format!("seq 1 10000; touch {}", first_marker.display()),
        )
        .await;
    client
        .type_line_to(
            second,
            &format!("seq 5 10005; touch {}", second_marker.display()),
        )
        .await;
    wait_for_file(&first_marker).await;
    wait_for_file(&second_marker).await;
    assert_converges(&server, &mut client).await;
    assert!(client.window_screen(first).contents().contains("10000"));
    assert!(client.window_screen(second).contents().contains("10005"));
}

#[tokio::test(flavor = "multi_thread")]
async fn mismatched_version_is_rejected_and_server_keeps_serving() {
    let server = TestServer::start("version", &["/bin/sh"]).await;
    let mut peer = Peer::connect(&server.socket()).await;
    peer.send(&Hello {
        version: PROTOCOL_VERSION + 1,
        cols: 80,
        rows: 24,
    })
    .await;
    let reply: HelloReply = peer.recv().await.unwrap();
    assert_eq!(
        reply,
        HelloReply::Rejected {
            version: PROTOCOL_VERSION
        }
    );
    assert!(peer.closes().await);
    server.attach(80, 24).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn version_seventeen_client_is_rejected_by_version_twenty_two() {
    let server = TestServer::start("version-seventeen", &["/bin/sh"]).await;
    let mut peer = Peer::connect(&server.socket()).await;
    peer.send(&Hello {
        version: 17,
        cols: 80,
        rows: 24,
    })
    .await;
    let reply: HelloReply = peer.recv().await.unwrap();
    assert_eq!(reply, HelloReply::Rejected { version: 22 });
    assert!(peer.closes().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn version_eighteen_client_is_rejected_by_version_twenty_two() {
    let server = TestServer::start("version-eighteen", &["/bin/sh"]).await;
    let mut peer = Peer::connect(&server.socket()).await;
    peer.send(&Hello {
        version: 18,
        cols: 80,
        rows: 24,
    })
    .await;
    let reply: HelloReply = peer.recv().await.unwrap();
    assert_eq!(reply, HelloReply::Rejected { version: 22 });
    assert!(peer.closes().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn version_nineteen_client_is_rejected_by_version_twenty_two() {
    let server = TestServer::start("version-nineteen", &["/bin/sh"]).await;
    let mut peer = Peer::connect(&server.socket()).await;
    peer.send(&Hello {
        version: 19,
        cols: 80,
        rows: 24,
    })
    .await;
    let reply: HelloReply = peer.recv().await.unwrap();
    assert_eq!(reply, HelloReply::Rejected { version: 22 });
    assert!(peer.closes().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn version_twenty_client_is_rejected_by_version_twenty_two() {
    let server = TestServer::start("version-twenty", &["/bin/sh"]).await;
    let mut peer = Peer::connect(&server.socket()).await;
    peer.send(&Hello {
        version: 20,
        cols: 80,
        rows: 24,
    })
    .await;
    let reply: HelloReply = peer.recv().await.unwrap();
    assert_eq!(reply, HelloReply::Rejected { version: 22 });
    assert!(peer.closes().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn version_twenty_one_client_is_rejected_by_version_twenty_two() {
    let server = TestServer::start("version-twenty-one", &["/bin/sh"]).await;
    let mut peer = Peer::connect(&server.socket()).await;
    peer.send(&Hello {
        version: 21,
        cols: 80,
        rows: 24,
    })
    .await;
    let reply: HelloReply = peer.recv().await.unwrap();
    assert_eq!(reply, HelloReply::Rejected { version: 22 });
    assert!(peer.closes().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn bare_attach_request() {
    let server = TestServer::start("bare-request", &["/bin/sh"]).await;
    let mut client = server
        .attach_to("work", std::path::Path::new("/"), 80, 24)
        .await;
    let first = client.first();
    let second = client.open_after(first).await;
    let (mut peer, answer) = server.bare_answer("work", Some(second), 100, 30).await;
    assert_eq!(answer, ServerMessage::Bare(second));
    let next: ServerMessage = peer.recv().await.unwrap();
    let ServerMessage::Snapshot {
        window,
        cols,
        rows,
        contents,
    } = next
    else {
        panic!("expected a snapshot, got {next:?}");
    };
    assert_eq!(window, second);
    let mut grid = Grid::new(gband_core::geometry::Size::new(cols, rows));
    grid.process(&contents);
    let mut bare = BareClient {
        peer,
        window: second,
        grid: Some(grid),
        exited: false,
    };
    client.type_line_to(first, "echo one").await;
    client.wait_for_window_text(first, "one").await;
    bare.type_line("echo two").await;
    bare.wait_for_text("two").await;
    bare.send(&ClientMessage::Detach).await;
    assert!(bare.peer.closes().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn bare_client_shows_the_chosen_client_focus() {
    let server = TestServer::start("bare-focused", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let first = client.first();
    let second = client.open_after(first).await;
    client.send(&ClientMessage::Focused(Some(second))).await;
    client.pump(std::time::Duration::from_millis(200)).await;
    let bare = server.bare("default", None, 80, 24).await;
    assert_eq!(bare.window, second);
}

#[tokio::test(flavor = "multi_thread")]
async fn bare_client_without_a_client_shows_the_first_column_top() {
    let server = TestServer::start("bare-first", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let first = client.first();
    let second = client.open_after(first).await;
    client.send(&ClientMessage::Focused(Some(second))).await;
    client.send(&ClientMessage::Detach).await;
    client.drain_to_end().await;
    let bare = server.bare("default", None, 80, 24).await;
    assert_eq!(bare.window, first);
}

#[tokio::test(flavor = "multi_thread")]
async fn bare_attach_for_an_absent_session() {
    let server = TestServer::start("bare-absent", &["/bin/sh"]).await;
    let (mut peer, answer) = server.bare_answer("absent", None, 80, 24).await;
    assert_eq!(answer, ServerMessage::NoSuchSession);
    assert!(peer.closes().await);
    assert_eq!(server.listed().await, [("default".to_owned(), 1, 0)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn bare_attach_for_an_absent_window() {
    let server = TestServer::start("bare-no-window", &["/bin/sh"]).await;
    let (mut peer, answer) = server
        .bare_answer("default", Some(WindowId(9)), 80, 24)
        .await;
    assert_eq!(
        answer,
        ServerMessage::NoSuchWindow {
            window: WindowId(9),
            drawn: false
        }
    );
    assert!(peer.closes().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn bare_attach_for_a_drawn_window() {
    let server = TestServer::start("bare-drawn", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let band = client.layout.bands()[0].id;
    client
        .act(SessionAction::OpenWindow {
            band,
            after: Some(client.first()),
            width: None,
            floating: false,
            focus: false,
            content: WindowContent::Plugin { request: 1 },
        })
        .await;
    client.wait_until(|client| !client.opened.is_empty()).await;
    let drawn = client.opened[0].1.expect("a drawn window opened");
    let (mut peer, answer) = server.bare_answer("default", Some(drawn), 80, 24).await;
    assert_eq!(
        answer,
        ServerMessage::NoSuchWindow {
            window: drawn,
            drawn: true
        }
    );
    assert!(peer.closes().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn bare_client_receives_exited_when_its_window_leaves() {
    let server = TestServer::start("bare-exited", &["/bin/sh"]).await;
    let mut client = server.attach(80, 24).await;
    let first = client.first();
    let second = client.open_after(first).await;
    let mut bare = server.bare("default", Some(second), 80, 24).await;
    client.type_line_to(second, "exit").await;
    bare.wait_until(|bare| bare.exited).await;
    assert!(bare.peer.closes().await);
    client
        .wait_until(|client| client.windows() == [first])
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn non_hello_first_frame_is_closed() {
    let server = TestServer::start("nonhello", &["/bin/sh"]).await;
    let mut peer = Peer::connect(&server.socket()).await;
    peer.send(&ClientMessage::Detach).await;
    if let Some(reply) = peer.recv::<HelloReply>().await {
        assert_eq!(
            reply,
            HelloReply::Rejected {
                version: PROTOCOL_VERSION
            }
        );
    }
    assert!(peer.closes().await);
    server.attach(80, 24).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn later_hello_with_other_fields_is_rejected() {
    let server = TestServer::start("later-hello", &["/bin/sh"]).await;
    let mut peer = Peer::connect(&server.socket()).await;
    peer.send(&(PROTOCOL_VERSION + 1, [0xffu8, 0xff, 0xff]))
        .await;
    let reply: HelloReply = peer.recv().await.unwrap();
    assert_eq!(
        reply,
        HelloReply::Rejected {
            version: PROTOCOL_VERSION
        }
    );
    assert!(peer.closes().await);
    server.attach(80, 24).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn matching_version_with_a_truncated_size_is_closed_unanswered() {
    let server = TestServer::start("truncated", &["/bin/sh"]).await;
    let mut peer = Peer::connect(&server.socket()).await;
    peer.send(&(PROTOCOL_VERSION, 80u16)).await;
    assert_eq!(peer.recv::<HelloReply>().await, None);
    server.attach(80, 24).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn empty_first_frame_is_closed_unanswered() {
    let server = TestServer::start("empty", &["/bin/sh"]).await;
    let mut peer = Peer::connect(&server.socket()).await;
    peer.send_bytes(&[0, 0, 0, 0]).await;
    assert_eq!(peer.recv::<HelloReply>().await, None);
    server.attach(80, 24).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn oversized_frame_is_closed() {
    let server = TestServer::start("oversized", &["/bin/sh"]).await;
    let mut peer = Peer::connect(&server.socket()).await;
    peer.send_bytes(&(33u32 * 1024 * 1024).to_be_bytes()).await;
    assert!(peer.closes().await);
    server.attach(80, 24).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn undecodable_frame_is_closed() {
    let server = TestServer::start("garbage", &["/bin/sh"]).await;
    let mut peer = Peer::connect(&server.socket()).await;
    peer.send_bytes(&[0, 0, 0, 1, 0xff]).await;
    assert!(peer.closes().await);
    server.attach(80, 24).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn up_is_encoded_with_application_cursor_mode() {
    let server = TestServer::start(
        "decckm",
        &[
            "/bin/sh",
            "-c",
            r"stty raw -echo; printf '\033[?1hready'; head -c 3 | od -An -tx1; exec sleep 100",
        ],
    )
    .await;
    let mut client = server.attach(80, 24).await;
    client
        .wait_for(|screen| screen.modes().application_cursor && screen.contents().contains("ready"))
        .await;
    client.key(Key::plain(KeyCode::Up)).await;
    client.wait_for_text("1b 4f 41").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn keys_from_two_clients_reach_the_program() {
    let server = TestServer::start(
        "twokeys",
        &[
            "/bin/sh",
            "-c",
            r"stty raw -echo; printf ready; head -c 2 | od -An -c; exec sleep 100",
        ],
    )
    .await;
    let mut first = server.attach(80, 24).await;
    let mut second = server.attach(80, 24).await;
    first.wait_for_text("ready").await;
    first.key(Key::plain(KeyCode::Char('a'))).await;
    second.key(Key::plain(KeyCode::Char('b'))).await;
    first
        .wait_for(|screen| {
            let contents = screen.contents();
            contents.contains('a') && contents.lines().any(|line| line.contains(" b"))
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn move_to_place_reaches_every_client() {
    let server = TestServer::start("move-to-place", &["/bin/sh"]).await;
    let mut first = server.attach(80, 24).await;
    let mut second = server.attach(80, 24).await;
    let a = first.first();
    let b = first.open_after(a).await;
    let c = first.open_after(b).await;
    first
        .act(SessionAction::MoveToPlace {
            window: a,
            reference: b,
            place: TargetPlace::ColumnRight,
        })
        .await;
    let moved = |client: &TestClient| {
        client.layout.bands()[0]
            .columns
            .iter()
            .map(|column| column.windows.clone())
            .collect::<Vec<_>>()
            == [vec![b], vec![a], vec![c]]
    };
    first.wait_until(moved).await;
    second.wait_until(moved).await;
}
