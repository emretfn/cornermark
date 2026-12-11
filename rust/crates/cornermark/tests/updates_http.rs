//! The real HTTP client against a server on 127.0.0.1 that this test runs: what actually goes on
//! the wire. The server answers with GitHub's recorded responses; nothing reaches GitHub.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::mpsc;

use cornermark::updates::UpdateService;
use cornermark::updates::feed::{Feed, LiveHttp, user_agent};
use cornermark_core::update::AppVersion;

const GITHUB: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/updates/github");

/// Serves `body` once per connection, `count` times, and sends back each request's head lines.
fn serve(body: Vec<u8>, count: usize) -> (String, mpsc::Receiver<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for _ in 0..count {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = Vec::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let line = line.trim_end().to_owned();
                if line.is_empty() {
                    break;
                }
                head.push(line);
            }
            let mut out = stream;
            write!(out, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())
                .unwrap();
            out.write_all(&body).unwrap();
            out.flush().unwrap();
            tx.send(head).unwrap();
        }
    });
    (base, rx)
}

fn headers(head: &[String]) -> Vec<(String, String)> {
    head[1..]
        .iter()
        .map(|l| {
            let (n, v) = l.split_once(':').unwrap();
            (n.trim().to_ascii_lowercase(), v.trim().to_owned())
        })
        .collect()
}

#[test]
fn the_request_on_the_wire_names_only_the_app_and_its_version() {
    let body = std::fs::read(format!("{GITHUB}/releases-latest.json")).unwrap();
    let (base, heads) = serve(body, 1);
    let version = Some(AppVersion::new(0, 5, 0));
    let feed = Feed::new(Arc::new(LiveHttp::new(&user_agent(version))), version).with_urls(
        format!("{base}/repos/emretfn/cornermark/releases/latest"),
        format!("{base}/history"),
        true,
    );
    let release = feed.latest_release().unwrap().expect("the recorded release");
    assert_eq!(release.version, AppVersion::new(0, 6, 0));

    let head = heads.recv().unwrap();
    assert_eq!(head[0], "GET /repos/emretfn/cornermark/releases/latest HTTP/1.1");
    let headers = headers(&head);
    let agents: Vec<&str> = headers.iter().filter(|(n, _)| n == "user-agent").map(|(_, v)| v.as_str()).collect();
    assert_eq!(agents, ["Cornermark/0.5.0"], "one User-Agent, the app's name and version only");
    let names: Vec<&str> = headers.iter().map(|(n, _)| n.as_str()).collect();
    for name in &names {
        assert!(["host", "user-agent", "accept"].contains(name), "an unexpected header {name}: {headers:?}");
    }
    assert!(headers.contains(&("accept".into(), "application/vnd.github+json".into())), "{headers:?}");
}

#[test]
fn the_history_reads_through_the_same_client() {
    let body = std::fs::read(format!("{GITHUB}/releases.json")).unwrap();
    let (base, heads) = serve(body, 1);
    let version = Some(AppVersion::new(0, 6, 0));
    let feed = Feed::new(Arc::new(LiveHttp::new(&user_agent(version))), version).with_urls(
        format!("{base}/latest"),
        format!("{base}/releases?per_page=20"),
        true,
    );
    let history = feed.release_history().unwrap();
    assert_eq!(history.len(), 6);
    let head = heads.recv().unwrap();
    assert_eq!(head[0], "GET /releases?per_page=20 HTTP/1.1");
    assert!(headers(&head).contains(&("user-agent".into(), "Cornermark/0.6.0".into())));
    assert_eq!(user_agent(None), "Cornermark/unknown", "an app with no known version says so, and nothing more");
}
