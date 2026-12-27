//! A small web server on this computer, for tests that download.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Default)]
struct Shared {
    files: HashMap<String, Vec<u8>>,
    asked: Vec<String>,
}

pub struct Server {
    pub address: String,
    shared: Arc<Mutex<Shared>>,
}

#[allow(dead_code, reason = "not every test needs all of it")]
impl Server {
    pub fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let shared: Arc<Mutex<Shared>> = Arc::default();
        let served = shared.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let first = lines.next().unwrap().unwrap();
                while lines.next().is_some_and(|line| !line.unwrap().is_empty()) {}
                let path = first.split(' ').nth(1).unwrap().to_string();
                let mut shared = served.lock().unwrap();
                let (status, body) = match shared.files.get(&path) {
                    Some(body) => ("200 OK", body.clone()),
                    None => ("404 Not Found", Vec::new()),
                };
                shared.asked.push(path);
                drop(shared);
                let size = body.len();
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        Self { address, shared }
    }

    pub fn serve(&self, path: &str, body: impl Into<Vec<u8>>) {
        let mut shared = self.shared.lock().unwrap();
        shared.files.insert(path.into(), body.into());
    }

    pub fn clear(&self) {
        self.shared.lock().unwrap().files.clear();
    }

    /// Every path that was asked for since the last time.
    pub fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.shared.lock().unwrap().asked)
    }
}
