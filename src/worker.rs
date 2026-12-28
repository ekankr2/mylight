// SPDX-License-Identifier: GPL-2.0-only
//! Talks to the hardware on its own thread and only ever applies the newest request.

use crate::board;
use crate::gpu::Gpu;
use crate::look::Look;
use crate::models::Hardware;
use crate::lang::{t, Msg};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

const RETRY: Duration = Duration::from_secs(3);
const MAX_RETRIES: u32 = 5;

#[derive(Clone)]
struct Request {
    look: Option<Look>,
    count_code: u8,
    reset: bool,
}

#[derive(Default)]
struct Shared {
    pending: Option<Request>,
    stop: bool,
    status: Status,
}

#[derive(Default, Clone)]
pub struct Status {
    pub text: String,
    pub ok: bool,
    pub board_chip: String,
    pub gpu_chip: String,
}

pub struct Worker {
    shared: Arc<(Mutex<Shared>, Condvar)>,
    thread: JoinHandle<()>,
}

impl Worker {
    /// `notify` runs on the worker thread whenever the status has changed.
    pub fn start(hw: &Hardware, notify: impl Fn() + Send + 'static) -> Worker {
        let shared = Arc::new((Mutex::new(Shared::default()), Condvar::new()));
        let (s, board, gpu) = (shared.clone(), hw.board.clone(), hw.gpu.clone());
        let names = (
            board.as_ref().map(|b| (b.name.clone(), b.verified)).unwrap_or_default(),
            gpu.as_ref().map(|g| (g.name.to_string(), g.verified)).unwrap_or_default(),
        );
        let (mut board, mut gpu) = (board.map(board::driver), gpu.map(Gpu::new));
        let run = move || {
            let mut last: Option<Request> = None;
            let mut retries = 0;
            let mut failed = false;
            loop {
                let request = {
                    let mut g = s.0.lock().unwrap();
                    loop {
                        if let Some(r) = g.pending.take() {
                            retries = 0;
                            break r;
                        }
                        if g.stop {
                            return;
                        }
                        // Devices can be slow to appear at logon.
                        if let Some(l) = last.clone().filter(|_| failed && retries < MAX_RETRIES) {
                            let (guard, timeout) = s.1.wait_timeout(g, RETRY).unwrap();
                            g = guard;
                            if timeout.timed_out() && g.pending.is_none() && !g.stop {
                                retries += 1;
                                break l;
                            }
                        } else {
                            g = s.1.wait(g).unwrap();
                        }
                    }
                };
                let mut lines = Vec::new();
                let mut all_ok = true;
                let mut add = |ok: bool, (name, verified): &(String, bool), error: &str| {
                    all_ok &= ok;
                    lines.push(match (ok, verified) {
                        (true, true) => format!("{name}: {}", t(Msg::Connected)),
                        (true, false) => format!("{name}: {}", t(Msg::Experimental)),
                        _ => format!("{name}: ✕ {error}"),
                    });
                };
                if let Some(b) = &mut board {
                    if request.reset {
                        b.reset();
                    }
                    let ok = if cfg!(feature = "demo") {
                        true
                    } else {
                        match &request.look {
                            Some(l) => b.apply(l, request.count_code),
                            None => b.open(),
                        }
                    };
                    add(ok, &names.0, b.error());
                }
                if let Some(g) = &mut gpu {
                    if request.reset {
                        g.reset();
                    }
                    let ok = cfg!(feature = "demo") || g.update(request.look.as_ref());
                    add(ok, &names.1, &g.error);
                }
                failed = !all_ok;
                last = Some(Request { reset: false, ..request });
                s.0.lock().unwrap().status = Status {
                    text: lines.join("\n"),
                    ok: all_ok,
                    board_chip: board.as_ref().map(|b| b.chip().to_string()).unwrap_or_default(),
                    gpu_chip: gpu.as_ref().map(|g| g.chip.clone()).unwrap_or_default(),
                };
                notify();
            }
        };
        let thread = std::thread::Builder::new().stack_size(256 * 1024).spawn(run).expect("worker thread");
        Worker { shared, thread }
    }

    /// Without a look, only the connection is checked and no lighting changes.
    pub fn send(&self, look: Option<Look>, count_code: u8, reset: bool) {
        let mut g = self.shared.0.lock().unwrap();
        let reset = reset || g.pending.as_ref().is_some_and(|p| p.reset);
        g.pending = Some(Request { look, count_code, reset });
        self.shared.1.notify_one();
    }

    pub fn status(&self) -> Status {
        self.shared.0.lock().unwrap().status.clone()
    }

    /// Finishes a waiting request, then ends.
    pub fn stop(self) {
        self.shared.0.lock().unwrap().stop = true;
        self.shared.1.notify_one();
        let _ = self.thread.join();
    }
}
