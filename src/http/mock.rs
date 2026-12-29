//! Test-only loopback services. They never delegate requests to a provider.
use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

#[derive(Clone, Debug)]
pub struct Request {
    pub head: String,
    pub body: Vec<u8>,
}
fn read(sock: &mut TcpStream) -> std::io::Result<Request> {
    sock.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(sock);
    let mut head = String::new();
    let mut size = 0;
    loop {
        let start = head.len();
        if reader.read_line(&mut head)? <= 2 {
            break;
        }
        let line = head[start..].to_ascii_lowercase();
        if let Some(len) = line.strip_prefix("content-length:") {
            size = len.trim().parse().unwrap()
        }
    }
    let mut body = vec![0; size];
    reader.read_exact(&mut body)?;
    Ok(Request { head, body })
}
pub fn reply(code: u16, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {code} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}
pub struct Server {
    addr: SocketAddr,
    requests: Arc<Mutex<Vec<Request>>>,
    stop: Cancel,
    handle: Option<JoinHandle<()>>,
}
impl Server {
    pub fn new(handler: impl Fn(usize, &Request) -> Vec<u8> + Send + 'static) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = requests.clone();
        let stop = Cancel::default();
        let done = stop.clone();
        let handle = thread::spawn(move || {
            for (i, s) in listener.incoming().enumerate() {
                if done.stopped() {
                    break;
                }
                let mut s = s.unwrap();
                let req = read(&mut s).unwrap();
                captured.lock().unwrap().push(req.clone());
                let response = handler(i, &req);
                let _ = s.write_all(&response);
            }
        });
        Self {
            addr,
            requests,
            stop,
            handle: Some(handle),
        }
    }
    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }
    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.cancel();
        let _ = TcpStream::connect(self.addr);
        if let Some(thread) = self.handle.take()
            && thread.join().is_err()
            && !thread::panicking()
        {
            panic!("loopback fixture failed")
        }
    }
}
