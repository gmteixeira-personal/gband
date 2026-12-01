use std::time::Duration;

use gband_core::layout::{SessionAction, WindowContent, WindowId};
use gband_protocol::{ClientMessage, ServerMessage};
use gband_server::{CLIPBOARD_IMAGE_SUBDIR, prune_clipboard_images, write_clipboard_image};
use gband_test_support::*;

const HOUR: Duration = Duration::from_secs(3600);

#[test]
fn writes_a_png_under_the_images_subdir() {
    let base = runtime_dir("clip-write");
    let path = write_clipboard_image(&base, "image/png", b"PNG").expect("a written image");
    assert_eq!(path.extension().and_then(|ext| ext.to_str()), Some("png"));
    assert_eq!(
        path.parent()
            .and_then(|dir| dir.file_name())
            .and_then(|name| name.to_str()),
        Some(CLIPBOARD_IMAGE_SUBDIR)
    );
    assert!(path.starts_with(&*base));
    assert_eq!(std::fs::read(&path).unwrap(), b"PNG");
}

#[test]
fn jpeg_gets_a_jpg_extension() {
    let base = runtime_dir("clip-jpeg");
    let path = write_clipboard_image(&base, "image/jpeg", b"JPEG").expect("a written image");
    assert_eq!(path.extension().and_then(|ext| ext.to_str()), Some("jpg"));
}

#[test]
fn prunes_files_older_than_the_max_age() {
    let base = runtime_dir("clip-prune");
    let dir = base.join(CLIPBOARD_IMAGE_SUBDIR);
    std::fs::create_dir_all(&dir).unwrap();
    let old = dir.join("old.png");
    std::fs::write(&old, b"x").unwrap();
    let born = std::fs::metadata(&old).unwrap().modified().unwrap();
    prune_clipboard_images(&dir, born + 2 * HOUR, HOUR);
    assert!(!old.exists());
}

#[test]
fn keeps_files_within_the_max_age() {
    let base = runtime_dir("clip-keep");
    let dir = base.join(CLIPBOARD_IMAGE_SUBDIR);
    std::fs::create_dir_all(&dir).unwrap();
    let recent = dir.join("recent.png");
    std::fs::write(&recent, b"x").unwrap();
    let born = std::fs::metadata(&recent).unwrap().modified().unwrap();
    prune_clipboard_images(&dir, born + Duration::from_secs(600), HOUR);
    assert!(recent.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn pastes_the_image_path_into_the_focused_window() {
    let dir = runtime_dir("clip-paste");
    let mut server_config = config(&dir, &["/bin/sh"]);
    server_config.clipboard_image_dir = Some(dir.join("shots"));
    let server = TestServer::start_with(dir, server_config).await;
    let mut client = server.attach(80, 24).await;
    let window = client.first();
    client.paste_image(window, "image/png", b"PNG").await;
    client
        .wait_until(|client| {
            client
                .window_screen(window)
                .contents()
                .split_whitespace()
                .collect::<String>()
                .contains("gband-images")
        })
        .await;
    let images = server
        .runtime_dir
        .join("shots")
        .join(CLIPBOARD_IMAGE_SUBDIR);
    let written: Vec<_> = std::fs::read_dir(&images).unwrap().flatten().collect();
    assert_eq!(written.len(), 1);
    assert_eq!(std::fs::read(written[0].path()).unwrap(), b"PNG");
}

async fn image_paste(
    server: &TestServer,
    name: &str,
    window: WindowId,
    data: Vec<u8>,
) -> (Peer, ServerMessage) {
    let (mut peer, _) = TestClient::accepted(&server.socket(), 80, 24).await;
    peer.send(&ClientMessage::ImagePaste {
        session: session(name),
        window,
        mime: "image/png".to_owned(),
        data,
    })
    .await;
    let answer = peer.recv().await.expect("an answer to the image paste");
    (peer, answer)
}

fn written_images(server: &TestServer) -> Vec<std::path::PathBuf> {
    let images = server
        .runtime_dir
        .join("shots")
        .join(CLIPBOARD_IMAGE_SUBDIR);
    std::fs::read_dir(&images)
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default()
}

async fn shots_server(name: &str) -> TestServer {
    let dir = runtime_dir(name);
    let mut server_config = config(&dir, &["/bin/sh"]);
    server_config.clipboard_image_dir = Some(dir.join("shots"));
    TestServer::start_with(dir, server_config).await
}

#[tokio::test(flavor = "multi_thread")]
async fn image_paste_request_pastes_the_path_into_the_window() {
    let server = shots_server("image-paste").await;
    let mut client = server
        .attach_to("work", std::path::Path::new("/"), 80, 24)
        .await;
    let first = client.first();
    let second = client.open_after(first).await;
    let (mut peer, answer) = image_paste(&server, "work", second, b"PNG".to_vec()).await;
    assert_eq!(answer, ServerMessage::Pasted(Ok(())));
    assert!(peer.closes().await);
    let written = written_images(&server);
    assert_eq!(written.len(), 1);
    assert_eq!(
        written[0].extension().and_then(|ext| ext.to_str()),
        Some("png")
    );
    assert_eq!(std::fs::read(&written[0]).unwrap(), b"PNG");
    let file = written[0].file_name().unwrap().to_str().unwrap().to_owned();
    client
        .wait_until(|client| {
            client
                .window_screen(second)
                .contents()
                .split_whitespace()
                .collect::<String>()
                .contains(&file)
        })
        .await;
    assert!(
        !client
            .window_screen(first)
            .contents()
            .contains("gband-images")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn image_paste_for_an_absent_window() {
    let server = shots_server("image-paste-absent-window").await;
    let (mut peer, answer) = image_paste(&server, "default", WindowId(9), b"PNG".to_vec()).await;
    assert_eq!(
        answer,
        ServerMessage::NoSuchWindow {
            window: WindowId(9),
            drawn: false
        }
    );
    assert!(peer.closes().await);
    assert!(written_images(&server).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn image_paste_for_a_drawn_window() {
    let server = shots_server("image-paste-drawn").await;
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
    let (mut peer, answer) = image_paste(&server, "default", drawn, b"PNG".to_vec()).await;
    assert_eq!(
        answer,
        ServerMessage::NoSuchWindow {
            window: drawn,
            drawn: true
        }
    );
    assert!(peer.closes().await);
    assert!(written_images(&server).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn image_paste_for_an_absent_session() {
    let server = shots_server("image-paste-absent-session").await;
    let (mut peer, answer) = image_paste(&server, "absent", WindowId(1), b"PNG".to_vec()).await;
    assert_eq!(answer, ServerMessage::NoSuchSession);
    assert!(peer.closes().await);
    assert_eq!(server.listed().await, [("default".to_owned(), 1, 0)]);
    assert!(written_images(&server).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn image_paste_frame_over_the_old_limit() {
    let server = shots_server("image-paste-large").await;
    let image = vec![0x5a; 20 * 1024 * 1024];
    let (mut peer, answer) = image_paste(&server, "default", WindowId(1), image.clone()).await;
    assert_eq!(answer, ServerMessage::Pasted(Ok(())));
    assert!(peer.closes().await);
    let written = written_images(&server);
    assert_eq!(written.len(), 1);
    assert_eq!(std::fs::read(&written[0]).unwrap(), image);
}

#[tokio::test(flavor = "multi_thread")]
async fn image_paste_into_a_directory_that_cannot_be_written() {
    let dir = runtime_dir("image-paste-unwritable");
    let blocker = dir.join("blocker");
    std::fs::write(&blocker, b"").unwrap();
    let mut server_config = config(&dir, &["/bin/sh"]);
    server_config.clipboard_image_dir = Some(blocker);
    let server = TestServer::start_with(dir, server_config).await;
    let (mut peer, answer) = image_paste(&server, "default", WindowId(1), b"PNG".to_vec()).await;
    let ServerMessage::Pasted(Err(reason)) = answer else {
        panic!("expected a failed paste, got {answer:?}");
    };
    assert!(!reason.is_empty());
    assert!(peer.closes().await);
}
