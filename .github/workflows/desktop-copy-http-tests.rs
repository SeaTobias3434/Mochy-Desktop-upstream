use super::write_piece;
use std::{io::{Read, Write}, net::TcpListener, thread, time::Duration};
use tokio::io::AsyncWriteExt;

async fn response(status: &str, range: Option<&str>, announced: usize, body: &[u8], start: u64) -> (reqwest::Response, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/fixture", listener.local_addr().unwrap());
    let range = range.map(|r| format!("Content-Range: {r}\r\n")).unwrap_or_default();
    let head = format!("HTTP/1.1 {status}\r\n{range}Content-Length: {announced}\r\nConnection: close\r\n\r\n");
    let body = body.to_vec();
    let server = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut req = Vec::new();
        let mut byte = [0];
        while !req.ends_with(b"\r\n\r\n") {
            s.read_exact(&mut byte).unwrap();
            req.push(byte[0]);
            assert!(req.len() < 8192);
        }
        s.write_all(head.as_bytes()).unwrap();
        s.write_all(&body).unwrap();
        s.flush().unwrap();
        if body.len() < announced { thread::sleep(Duration::from_millis(150)); }
    });
    let res = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(5)).build().unwrap()
        .get(url).header("Range", format!("bytes={start}-")).send().await.unwrap();
    (res, server)
}

async fn check_reject(status: &str, range: Option<&str>, announced: usize, body: &[u8]) {
    let dir = std::env::temp_dir().join(format!("mochy-copy-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("test.part");
    let mut f = tokio::fs::File::create(&path).await.unwrap();
    f.write_all(b"abc").await.unwrap();
    let mut at = 3;
    let mut total = Some(6);
    let (res, server) = response(status, range, announced, body, at).await;
    let result = write_piece(res, &mut f, &mut at, &mut total).await;
    server.join().unwrap();
    f.flush().await.unwrap();
    drop(f);
    let actual = std::fs::read(&path).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(result.is_err(), "invalid response accepted; at={at}, total={total:?}, bytes={actual:?}");
    assert_eq!(at, 3);
    assert_eq!(total, Some(6));
    assert_eq!(actual, b"abc");
}

#[tokio::test]
async fn rejects_wrong_start() { check_reject("206 Partial Content", Some("bytes 0-2/6"), 3, b"xyz").await; }

#[tokio::test]
async fn rejects_changed_total() { check_reject("206 Partial Content", Some("bytes 3-5/9"), 3, b"xyz").await; }

#[tokio::test]
async fn rejects_malformed_range() { check_reject("206 Partial Content", Some("bytes malformed"), 3, b"xyz").await; }

#[tokio::test]
async fn rejects_changed_full_length() { check_reject("200 OK", None, 9, b"abcdefghi").await; }

#[tokio::test]
async fn handles_valid_prefix_fallback_and_partial_reconnect() {
    let dir = std::env::temp_dir().join(format!("mochy-copy-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("test.part");
    let mut f = tokio::fs::File::create(&path).await.unwrap();
    let mut at = 0;
    let mut total = None;
    let (res, server) = response("206 Partial Content", Some("bytes 0-5/6"), 6, b"abc", at).await;
    write_piece(res, &mut f, &mut at, &mut total).await.unwrap();
    server.join().unwrap();
    assert!((1..=3).contains(&at), "no real partial body read: {at}");
    assert_eq!(total, Some(6));
    let (res, server) = response("200 OK", None, 6, b"abcdef", at).await;
    write_piece(res, &mut f, &mut at, &mut total).await.unwrap();
    server.join().unwrap();
    f.flush().await.unwrap();
    drop(f);
    let actual = std::fs::read(&path).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(at, 6);
    assert_eq!(actual, b"abcdef");
}
