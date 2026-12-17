use super::*;
use std::{io::{Read, Write}, net::TcpListener, thread, time::Duration};
use crate::stream::Reader;

fn serve(status: &str, content_range: Option<&str>, announced: usize, body: &[u8]) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/fixture", listener.local_addr().unwrap());
    let range = content_range.map(|r| format!("Content-Range: {r}\r\n")).unwrap_or_default();
    let headers = format!("HTTP/1.1 {status}\r\n{range}Content-Length: {announced}\r\nConnection: close\r\n\r\n");
    let body = body.to_vec();
    let handle = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut request = Vec::new();
        let mut byte = [0];
        while !request.ends_with(b"\r\n\r\n") {
            socket.read_exact(&mut byte).unwrap();
            request.push(byte[0]);
            assert!(request.len() < 8192);
        }
        socket.write_all(headers.as_bytes()).unwrap();
        socket.write_all(&body).unwrap();
        socket.flush().unwrap();
        // A short body followed by a socket close is a real transport failure.
        if body.len() < announced { thread::sleep(Duration::from_millis(150)); }
    });
    (url, handle)
}

async fn request(status: &str, range: Option<&str>, announced: usize, body: &[u8], start: u64) -> (reqwest::Response, thread::JoinHandle<()>) {
    let (url, server) = serve(status, range, announced, body);
    let result = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(5)).build().unwrap()
        .get(url).header("Range", format!("bytes={start}-")).send().await.unwrap();
    (result, server)
}
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap()
}
fn read_finished(buffer: Arc<StreamBuffer>) -> Vec<u8> {
    buffer.finish(true);
    let mut result = Vec::new();
    Reader::new(buffer).read_to_end(&mut result).unwrap();
    result
}

#[test]
fn misaligned_partial_response_is_rejected_before_append() {
    runtime().block_on(async {
        let b = StreamBuffer::new();
        // Real playback owns a second Arc while the network producer is active.
        let _player_owner = b.clone();
        b.set_total(6); b.push(b"abc");
        let mut at = 3; let mut total = Some(6);
        let (response, server) = request("206 Partial Content", Some("bytes 0-2/6"), 3, b"xyz", at).await;
        let result = take_answer(response, &b, &mut at, &mut total).await;
        server.join().unwrap();
        assert!(matches!(result, Taken::Stop), "wrong offset accepted; at={at}, len={}", b.len());
        assert_eq!(at, 3); assert_eq!(b.len(), 3);
    });
}

#[test]
fn truncated_real_http_body_can_resume_without_losing_bytes() {
    runtime().block_on(async {
        let b = StreamBuffer::new();
        // Real playback owns a second Arc while the network producer is active.
        let _player_owner = b.clone();
        let mut at = 0; let mut total = None;
        let (response, server) = request("206 Partial Content", Some("bytes 0-5/6"), 6, b"abc", at).await;
        assert!(matches!(take_answer(response, &b, &mut at, &mut total).await, Taken::More));
        server.join().unwrap();
        assert!((1..=3).contains(&at), "expected real partial bytes before disconnect, got {at}");
        assert_eq!(at, b.len()); assert_eq!(total, Some(6));
        let remaining = &b"abcdef"[at as usize..];
        let range = format!("bytes {at}-5/6");
        let (response, server) = request("206 Partial Content", Some(&range), remaining.len(), remaining, at).await;
        assert!(matches!(take_answer(response, &b, &mut at, &mut total).await, Taken::Finished));
        server.join().unwrap();
        assert_eq!(read_finished(b), b"abcdef");
    });
}

#[test]
fn full_response_after_partial_skips_already_downloaded_prefix() {
    runtime().block_on(async {
        let b = StreamBuffer::new();
        // Real playback owns a second Arc while the network producer is active.
        let _player_owner = b.clone(); b.push(b"abc");
        let mut at = 3; let mut total = Some(6);
        let (response, server) = request("200 OK", None, 6, b"abcdef", at).await;
        assert!(matches!(take_answer(response, &b, &mut at, &mut total).await, Taken::Finished));
        server.join().unwrap();
        assert_eq!(read_finished(b), b"abcdef");
    });
}

#[test]
fn changed_total_is_rejected_without_splicing() {
    runtime().block_on(async {
        let b = StreamBuffer::new();
        // Real playback owns a second Arc while the network producer is active.
        let _player_owner = b.clone(); b.push(b"abc");
        let mut at = 3; let mut total = Some(6);
        let (response, server) = request("206 Partial Content", Some("bytes 3-5/7"), 3, b"def", at).await;
        assert!(matches!(take_answer(response, &b, &mut at, &mut total).await, Taken::Stop));
        server.join().unwrap();
        assert_eq!(at, 3); assert_eq!(b.len(), 3);
    });
}
