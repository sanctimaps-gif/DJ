//! Single stdout writer thread (keeps JSON lines atomic).
use crossbeam_channel::{Receiver, Sender};
use serde_json::Value;
use std::io::Write;

#[derive(Clone)]
pub struct Out {
    tx: Sender<String>,
}

impl Out {
    pub fn spawn<W: Write + Send + 'static>(mut w: W) -> (Self, std::thread::JoinHandle<()>) {
        let (tx, rx): (Sender<String>, Receiver<String>) = crossbeam_channel::unbounded();
        let h = std::thread::Builder::new()
            .name("nexus-ipc-out".into())
            .spawn(move || {
                for line in rx {
                    if w.write_all(line.as_bytes()).is_err() || w.write_all(b"\n").is_err() {
                        break;
                    }
                    if rx_is_empty_hint() {
                        let _ = w.flush();
                    }
                }
                let _ = w.flush();
            })
            .expect("spawn out thread");
        (Self { tx }, h)
    }

    pub fn line(&self, s: String) {
        let _ = self.tx.send(s);
    }
    pub fn event(&self, name: &str, data: Value) {
        self.line(crate::protocol::event(name, data));
    }
    pub fn ok(&self, id: u64, result: Value) {
        self.line(crate::protocol::response_ok(id, result));
    }
    pub fn err(&self, id: u64, e: &crate::protocol::ProtoError) {
        self.line(crate::protocol::response_err(id, e));
    }
    pub fn reply(&self, id: u64, r: crate::protocol::PResult<Value>) {
        match r {
            Ok(v) => self.ok(id, v),
            Err(e) => self.err(id, &e),
        }
    }
}

#[inline]
fn rx_is_empty_hint() -> bool {
    true
}
