//! A fake release for the updater tests: a minisign key generated here, and a server on
//! 127.0.0.1 that answers with fixed files. Nothing reaches GitHub.

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use cornermark_updater::manifest::{GeneratedKey, generate_key};

/// One key for the whole test binary: deriving it takes a moment.
pub fn key() -> &'static GeneratedKey {
    static KEY: std::sync::OnceLock<GeneratedKey> = std::sync::OnceLock::new();
    KEY.get_or_init(|| generate_key("test password").expect("a test key"))
}

/// A second key, for signatures the app must refuse.
pub fn other_key() -> &'static GeneratedKey {
    static KEY: std::sync::OnceLock<GeneratedKey> = std::sync::OnceLock::new();
    KEY.get_or_init(|| generate_key("").expect("another test key"))
}

/// Serves `routes` (path → body; anything else is 404) until the test ends, and keeps each
/// requested path.
pub struct Server {
    pub base: String,
    routes: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    pub requests: Arc<Mutex<Vec<String>>>,
}

impl Server {
    pub fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
        let base = format!("http://{}", listener.local_addr().unwrap());
        let routes: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::default();
        let requests: Arc<Mutex<Vec<String>>> = Arc::default();
        let (r, q) = (routes.clone(), requests.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).map_or(true, |n| n == 0) || header == "\r\n" {
                        break;
                    }
                }
                let path = line.split_whitespace().nth(1).unwrap_or("/").to_owned();
                q.lock().unwrap().push(path.clone());
                let body = r.lock().unwrap().get(&path).cloned();
                let (status, body) = match body {
                    Some(b) => ("200 OK", b),
                    None => ("404 Not Found", b"not found".to_vec()),
                };
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(&body));
            }
        });
        Server { base, routes, requests }
    }

    pub fn serve(&self, path: &str, body: impl Into<Vec<u8>>) {
        self.routes.lock().unwrap().insert(path.to_owned(), body.into());
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}
