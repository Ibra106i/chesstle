//! Loopback OAuth redirect listener bound to `127.0.0.1` only.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::{AUTH_TIMEOUT, AuthError, LOOPBACK_PORTS};

/// Bind the first free fixed loopback port, returning the listener and port.
pub fn bind_loopback() -> Result<(TcpListener, u16), AuthError> {
    for port in LOOPBACK_PORTS {
        match TcpListener::bind(("127.0.0.1", port)) {
            Ok(listener) => {
                let _ = listener.set_nonblocking(true);
                return Ok((listener, port));
            }
            Err(_) => continue,
        }
    }
    Err(AuthError::Ports)
}

/// Wait for exactly one callback request on `/callback`, validate `state`,
/// answer the browser, and return the authorization code. The listener is
/// dropped by the caller as soon as this returns.
pub fn wait_for_callback(
    listener: &TcpListener,
    expected_state: &str,
    cancel: &AtomicBool,
) -> Result<String, AuthError> {
    let deadline = Instant::now() + AUTH_TIMEOUT;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(AuthError::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(AuthError::TimedOut);
        }
        match listener.accept() {
            Ok((mut stream, _peer)) => {
                let result = handle_request(&mut stream, expected_state);
                let _ = stream.flush();
                match result {
                    // A stray request (for example a favicon) must not abort
                    // the sign-in; keep waiting for the real callback.
                    Ok(None) => continue,
                    Ok(Some(code)) => return Ok(code),
                    Err(e) => return Err(e),
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(_) => return Err(AuthError::Network),
        }
    }
}

fn handle_request(
    stream: &mut TcpStream,
    expected_state: &str,
) -> Result<Option<String>, AuthError> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 512];
    while buf.len() < 16_384 {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                break;
            }
            Err(_) => break,
        }
    }
    let request = String::from_utf8_lossy(&buf);
    let target = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("");
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };
    if path != "/callback" {
        respond(stream, "404 Not Found", "Not found.");
        return Ok(None);
    }
    let params = parse_query(query);
    let get = |name: &str| {
        params
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    };
    if let Some(err) = get("error") {
        let cancelled = matches!(err, "access_denied" | "cancelled" | "canceled");
        respond(
            stream,
            "200 OK",
            "You can close this window and return to Chesstle.",
        );
        return Err(if cancelled {
            AuthError::Cancelled
        } else {
            AuthError::Denied
        });
    }
    match get("state") {
        Some(state) if constant_time_eq(state, expected_state) => {}
        _ => {
            respond(
                stream,
                "400 Bad Request",
                "This sign-in response did not match the request. You can close this window.",
            );
            return Err(AuthError::InvalidToken);
        }
    }
    let Some(code) = get("code").filter(|c| !c.is_empty()) else {
        respond(
            stream,
            "400 Bad Request",
            "The sign-in response was incomplete. You can close this window.",
        );
        return Err(AuthError::InvalidToken);
    };
    respond(
        stream,
        "200 OK",
        "Signed in. You can close this window and return to Chesstle.",
    );
    Ok(Some(code.to_string()))
}

fn respond(stream: &mut TcpStream, status: &str, message: &str) {
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>Chesstle</title>\
         <body style=\"font-family:sans-serif;background:#111;color:#eee;padding:48px\">\
         <p>{message}</p></body>"
    );
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn parse_query(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(k), decode(v))
        })
        .collect()
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hi = hex(bytes[i + 1]);
                let lo = hex(bytes[i + 2]);
                if let (Some(h), Some(l)) = (hi, lo) {
                    out.push(h * 16 + l);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::pkce::encode_component;

    #[test]
    fn query_values_and_plus_decoding() {
        let q = parse_query("code=abc%2Fdef&state=a+b&empty=");
        assert_eq!(q[0], ("code".into(), "abc/def".into()));
        assert_eq!(q[1], ("state".into(), "a b".into()));
        assert_eq!(q[2], ("empty".into(), "".into()));
        assert_eq!(encode_component("a b/c"), "a%20b%2Fc");
    }

    #[test]
    fn loopback_callback_accepts_state_and_rejects_mismatch() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let cancel = AtomicBool::new(false);
            wait_for_callback(&listener, "expected-state", &cancel)
        });
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .write_all(b"GET /callback?code=the-code&state=expected-state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        assert!(reply.contains("200 OK"));
        assert_eq!(handle.join().unwrap().unwrap(), "the-code");
    }

    #[test]
    fn loopback_callback_rejects_wrong_state() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let cancel = AtomicBool::new(false);
            wait_for_callback(&listener, "expected-state", &cancel)
        });
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .write_all(
                b"GET /callback?code=the-code&state=wrong HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            )
            .unwrap();
        let mut reply = String::new();
        let _ = stream.read_to_string(&mut reply);
        assert_eq!(handle.join().unwrap(), Err(AuthError::InvalidToken));
    }
}
