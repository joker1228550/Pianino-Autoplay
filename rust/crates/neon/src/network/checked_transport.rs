//! Reject the entire DNS answer if any address is private. The validated
//! socket address goes to connect_timeout with no second name lookup.
use super::{
    Result,
    address::{self, Address},
    check, http, tls,
};
use std::{
    io::Write,
    net::{SocketAddr, TcpStream, ToSocketAddrs},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
const DNS: &str = "Не удалось определить адрес сайта. Проверьте подключение.";
const FAIL: &str = "Не удалось подключиться к сайту. Проверьте доступ к сети.";
const TLS: &str = "Не удалось установить защищённое соединение с сайтом.";

static RESOLVING: AtomicBool = AtomicBool::new(false);
struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        RESOLVING.store(false, Ordering::Release);
    }
}
fn connect(addr: &Address, deadline: Instant, cancel: &AtomicBool) -> Result<TcpStream> {
    if RESOLVING.swap(true, Ordering::Acquire) {
        return Err(DNS.into());
    }
    let guard = Guard;
    let name = format!("{}.", addr.host);
    let (send, recv) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("public-https-dns".into())
        .spawn(move || {
            let answers = (name.as_str(), 443)
                .to_socket_addrs()
                .map(|a| a.take(65).collect::<Vec<_>>());
            drop(guard);
            let _ = send.send(answers);
        })
        .map_err(|_| DNS)?;
    let dns_end = deadline.min(Instant::now() + Duration::from_secs(5));
    let mut addresses = loop {
        check(dns_end, cancel)?;
        match recv.recv_timeout(Duration::from_millis(45)) {
            Ok(Ok(a)) => break a,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            _ => return Err(DNS.into()),
        }
    };
    if addresses.is_empty()
        || addresses.len() > 64
        || addresses.iter().any(|a| !address::public(a.ip()))
    {
        return Err(address::BLOCKED.into());
    }
    addresses.sort_by_key(SocketAddr::is_ipv6);
    for ip in addresses {
        check(deadline, cancel)?;
        let timeout = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(1500));
        if let Ok(socket) = TcpStream::connect_timeout(&ip, timeout) {
            check(deadline, cancel)?;
            if socket.peer_addr().ok() != Some(ip) {
                return Err(address::BLOCKED.into());
            }
            return Ok(socket);
        }
    }
    Err(FAIL.into())
}
// This module is also compiled into the companion executable. Each consumer
// uses one of these two body routes, with the same DNS/TLS policy.
#[allow(dead_code)]
pub(super) fn get(
    url: &Address,
    deadline: Instant,
    flag: &AtomicBool,
    accept: &str,
    limit: usize,
    user_agent: &str,
) -> Result<http::Reply> {
    exchange(url, deadline, flag, accept, user_agent, |stream| {
        http::read(stream, limit).map_err(str::to_owned)
    })
}

#[allow(dead_code)]
pub(super) fn get_into(
    url: &Address,
    deadline: Instant,
    flag: &AtomicBool,
    accept: &str,
    limit: usize,
    user_agent: &str,
    sink: http::Sink<'_>,
) -> Result<(http::Reply, usize)> {
    exchange(url, deadline, flag, accept, user_agent, |stream| {
        http::read_into(stream, limit, sink).map_err(str::to_owned)
    })
}

fn exchange<T>(
    url: &Address,
    deadline: Instant,
    flag: &AtomicBool,
    accept: &str,
    user_agent: &str,
    receive: impl FnOnce(tls::Tls<'_>) -> Result<T>,
) -> Result<T> {
    let socket = connect(url, deadline, flag)?;
    let cancelled = || flag.load(Ordering::Acquire);
    let mut stream = tls::connect(socket, &url.host, deadline, &cancelled).map_err(|_| TLS)?;
    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {user_agent}\r\nAccept: {accept}\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
        url.path, url.host
    );
    check(deadline, flag)?;
    stream.write_all(request.as_bytes()).map_err(|_| FAIL)?;
    let reply = receive(stream);
    check(deadline, flag)?;
    reply
}
