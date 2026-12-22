//! Schannel on the exact socket already connected by the address policy.
//! The worker owns the whole connection. No callbacks nor shared TLS handles.
#[path = "tls/sspi.rs"]
mod sspi;
use sspi::{Record, Session};
use std::{
    io::{Error, ErrorKind, Read, Result, Write},
    net::TcpStream,
    os::windows::io::AsRawSocket,
    time::{Duration, Instant},
};

// An incomplete handshake can span records. Keep the wire queue bounded
// independently of both HTTP limits and any hint from SECBUFFER_MISSING.
const LIMIT: usize = 256 * 1024;
const SLICE: Duration = Duration::from_millis(100);
#[repr(C)]
struct PollFd {
    socket: usize,
    events: i16,
    returned: i16,
}
#[link(name = "ws2_32")]
unsafe extern "system" {
    fn WSAPoll(descriptors: *mut PollFd, count: u32, timeout: i32) -> i32;
    fn WSAGetLastError() -> i32;
}

fn invalid() -> Error {
    ErrorKind::InvalidData.into()
}

fn check(deadline: Instant, cancelled: &dyn Fn() -> bool) -> Result<Duration> {
    // ErrorKind::Interrupted would be retried indefinitely by write_all.
    if cancelled() {
        return Err(ErrorKind::ConnectionAborted.into());
    }
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(ErrorKind::TimedOut.into());
    }
    Ok(left.min(SLICE))
}

pub(super) struct Tls<'a> {
    stream: TcpStream,
    session: Session,
    deadline: Instant,
    cancelled: &'a dyn Fn() -> bool,
    encrypted: Vec<u8>,
    plain: Vec<u8>,
    offset: usize,
    closed: bool,
}

pub(super) fn connect<'a>(
    stream: TcpStream,
    host: &str,
    deadline: Instant,
    cancelled: &'a dyn Fn() -> bool,
) -> Result<Tls<'a>> {
    check(deadline, cancelled)?;
    stream.set_nonblocking(true)?;
    let mut tls = Tls {
        stream,
        session: Session::new(host)?,
        deadline,
        cancelled,
        encrypted: Vec::new(),
        plain: Vec::new(),
        offset: 0,
        closed: false,
    };
    tls.handshake()?;
    Ok(tls)
}

fn keep_tail(bytes: &mut Vec<u8>, extra: usize) {
    let start = bytes.len() - extra;
    bytes.copy_within(start.., 0);
    bytes.truncate(extra);
}

impl Tls<'_> {
    // Use non-blocking I/O plus a bounded wait. A Winsock send timeout can
    // leave the connection state uncertain, so never retry a timed-out send.
    fn poll(&self, events: i16) -> Result<()> {
        let timeout = check(self.deadline, self.cancelled)?.as_millis().max(1) as i32;
        let mut fd = PollFd {
            socket: self.stream.as_raw_socket() as usize,
            events,
            returned: 0,
        };
        // SAFETY: exactly one live socket, borrowed until the call returns.
        if unsafe { WSAPoll(&mut fd, 1, timeout) } < 0 {
            // SAFETY: reads the current thread's Winsock error.
            return Err(Error::from_raw_os_error(unsafe { WSAGetLastError() }));
        }
        Ok(())
    }
    fn receive(&mut self) -> Result<()> {
        let mut block = [0u8; 16 * 1024];
        let space = block.len().min(LIMIT - self.encrypted.len());
        if space == 0 {
            return Err(invalid());
        }
        loop {
            check(self.deadline, self.cancelled)?;
            match self.stream.read(&mut block[..space]) {
                // Only an authenticated TLS close_notify is a stream EOF.
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => {
                    self.encrypted.extend_from_slice(&block[..n]);
                    return Ok(());
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => self.poll(0x100)?, // POLLRDNORM
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
    }
    fn send(&mut self, mut bytes: &[u8]) -> Result<()> {
        while !bytes.is_empty() {
            check(self.deadline, self.cancelled)?;
            match self.stream.write(bytes) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => bytes = &bytes[n..],
                Err(e) if e.kind() == ErrorKind::WouldBlock => self.poll(0x10)?, // POLLWRNORM
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
    fn handshake(&mut self) -> Result<()> {
        let mut token = Vec::new();
        loop {
            check(self.deadline, self.cancelled)?;
            let Some(step) = self.session.step(&mut self.encrypted, &mut token)? else {
                self.receive()?;
                continue;
            };
            self.send(&token)?;
            keep_tail(&mut self.encrypted, step.extra);
            if step.done {
                check(self.deadline, self.cancelled)?;
                return Ok(());
            }
            if self.encrypted.is_empty() {
                self.receive()?;
            }
        }
    }
}

impl Read for Tls<'_> {
    fn read(&mut self, out: &mut [u8]) -> Result<usize> {
        if out.is_empty() || self.closed {
            return Ok(0);
        }
        loop {
            check(self.deadline, self.cancelled)?;
            if self.offset < self.plain.len() {
                let count = out.len().min(self.plain.len() - self.offset);
                out[..count].copy_from_slice(&self.plain[self.offset..self.offset + count]);
                self.offset += count;
                return Ok(count);
            }
            self.plain.clear();
            self.offset = 0;
            if self.encrypted.is_empty() {
                self.receive()?;
            }
            match self.session.open(&mut self.encrypted, &mut self.plain)? {
                Record::More => self.receive()?,
                Record::Eof => {
                    self.closed = true;
                    return Ok(0);
                }
                Record::Ready { extra, handshake } => {
                    keep_tail(&mut self.encrypted, extra);
                    // TLS 1.3 can deliver post-handshake messages, including
                    // session tickets, even without additional record bytes.
                    if handshake {
                        self.handshake()?;
                    }
                }
            }
        }
    }
}

impl Write for Tls<'_> {
    fn write(&mut self, bytes: &[u8]) -> Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        if self.closed {
            return Err(ErrorKind::BrokenPipe.into());
        }
        check(self.deadline, self.cancelled)?;
        let (count, wire) = self.session.seal(bytes)?;
        self.send(&wire)?;
        Ok(count)
    }
    fn flush(&mut self) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_and_expired_work_stops_before_io() {
        let t = Instant::now();
        assert_eq!(
            check(t + Duration::from_secs(30), &|| true)
                .unwrap_err()
                .kind(),
            ErrorKind::ConnectionAborted
        );
        assert_eq!(check(t, &|| false).unwrap_err().kind(), ErrorKind::TimedOut);
        assert_eq!(
            check(t + Duration::from_secs(30), &|| false).unwrap(),
            SLICE
        );
        let mut bytes = b"processednext".to_vec();
        keep_tail(&mut bytes, 4);
        assert_eq!(&bytes, b"next");
        keep_tail(&mut bytes, 0);
        assert!(bytes.is_empty());
    }
    #[test]
    fn schannel_emits_named_hello_and_rejects_fatal_alert_without_network() {
        let host = b"musicbrainz.org";
        assert!(Session::new("bad\0target").is_err());
        let mut session = Session::new(std::str::from_utf8(host).unwrap()).unwrap();
        let mut token = Vec::new();
        let state = session.step(&mut [], &mut token).unwrap().unwrap();
        assert!(!state.done);
        assert_eq!(state.extra, 0);
        assert_eq!(token[0], 22);
        assert!(token.windows(host.len()).any(|s| s == host));
        // A two-byte prefix must be retained on SEC_E_INCOMPLETE_MESSAGE.
        // The complete record is the TLS fatal handshake_failure alert.
        let mut alert = [21, 3, 3, 0, 2, 2, 40];
        assert!(session.step(&mut alert[..2], &mut token).unwrap().is_none());
        assert!(session.step(&mut alert, &mut token).is_err());
    }
}
