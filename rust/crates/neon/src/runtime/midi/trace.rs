use super::*;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU64},
};

const LIMIT: usize = 16_384;

/// Only the explicit CI simulation allocates this recorder. It records actual
/// Session deliveries, including owned cleanup, and never calls WinMM.
pub(in crate::runtime) struct Trace {
    messages: Mutex<Vec<u32>>,
    closed: AtomicBool,
    remaining: AtomicU64,
    overflow: AtomicBool,
    source_port: u8,
    channels: u16,
    port: u32,
}
impl Trace {
    pub(super) fn new(port: u32, source_port: u8, channels: Channels) -> Self {
        Self {
            messages: Mutex::new(Vec::with_capacity(LIMIT)),
            closed: AtomicBool::new(false),
            remaining: AtomicU64::new(0),
            overflow: AtomicBool::new(false),
            source_port,
            channels: channels.mask(),
            port,
        }
    }
    pub(super) fn owned(&self, remaining: u16) {
        self.remaining.store(u64::from(remaining), Release);
    }
    pub(super) fn finish(&self, remaining: u16) {
        self.owned(remaining);
        self.closed.store(true, Release);
    }
    pub(in crate::runtime) fn metric(&self, command: usize, index: usize) -> isize {
        match command {
            0 => self
                .messages
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .len() as isize,
            1 => self
                .messages
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(index)
                .map_or(-1, |&m| m as isize),
            2 => isize::from(self.closed.load(Acquire)),
            3 => self.remaining.load(Acquire) as isize,
            4 => isize::from(self.overflow.load(Acquire)),
            5 => isize::from(self.source_port),
            6 => self.channels as isize,
            7 => self.port as isize,
            _ => -1,
        }
    }
}

pub(super) struct TraceSink(pub(super) Arc<Trace>);
impl Sink for TraceSink {
    fn short(&mut self, message: Message) -> Result<(), String> {
        let mut messages = self.0.messages.lock().unwrap_or_else(|e| e.into_inner());
        if messages.len() == LIMIT {
            self.0.overflow.store(true, Release);
            return Err("Диагностический журнал MIDI достиг предела".into());
        }
        messages.push(message.packed());
        Ok(())
    }
}
