//! Picks a working line of proxies.txt. Format: [socks5://]address:port[@user:password]
use super::wire::{broken, fail};
use super::address;
use crate::core::{Out, log, paths, problem, settings};
use base64::Engine;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The page a proxy has to reach to count as working.
pub const CHECK: &str = "https://auth.roblox.com/";
const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind { Http, Socks4, Socks5 }

#[derive(Clone, Debug, PartialEq)]
struct Proxy { kind: Kind, host: String, port: u16, user: String, password: String }

fn read(line: &str) -> Option<Proxy> {
    let kind = if line.starts_with("socks5://") { Kind::Socks5 } else if line.starts_with("socks4://") { Kind::Socks4 } else { Kind::Http };
    let rest = line.split_once("://").map_or(line, |parts| parts.1);
    let (place, login) = rest.split_once('@').unwrap_or((rest, ""));
    let (user, password) = login.split_once(':').unwrap_or_default();

    let place = place.trim_end_matches('/');
    let (host, port) = match place.rsplit_once(':') { Some((host, port)) => (host, port.parse().ok()?), None => (place, 80) };
    if host.is_empty() || host.contains([' ', '/', '?', '#']) || port == 0 { return None; }
    Some(Proxy { kind, host: host.trim_matches(['[', ']']).into(), port, user: user.into(), password: password.into() })
}

/// The first proxy of a random selection that works, or nothing when proxies are off.
pub fn find() -> Out<Option<Relay>> {
    if !settings::on("General", "UseProxies") { return Ok(None); }
    let Ok(text) = std::fs::read_to_string(paths::proxies()) else { return Ok(None) };

    let mut lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')).collect();
    for i in (1..lines.len()).rev() { lines.swap(i, random(i + 1)); }
    lines.truncate(settings::number("General", "ProxyTestLimit", 1.0, 1000.0) as usize);

    let time = Duration::from_millis(settings::number("General", "ProxyTimeout", 100.0, 120000.0) as u64);
    for proxy in lines.into_iter().filter_map(read) {
        let relay = Relay::start(proxy)?;
        match works(&relay, time) { Ok(()) => return Ok(Some(relay)), Err(error) => log::info(&format!("A proxy did not work: {error}")) }
    }
    problem("None of the proxies worked")
}

fn random(below: usize) -> usize {
    let mut bytes = [0u8; 8];
    let _ = getrandom::fill(&mut bytes);
    (u64::from_le_bytes(bytes) % below as u64) as usize
}

fn works(relay: &Relay, time: Duration) -> Result<(), String> {
    let proxy = ureq::Proxy::new(&format!("http://127.0.0.1:{}", relay.port())).map_err(|error| error.to_string())?;
    let client = ureq::Agent::config_builder().proxy(Some(proxy)).timeout_global(Some(time)).build().new_agent();
    client.get(address(CHECK)).call().map(|_| ()).map_err(|error| error.to_string())
}

/// A proxy on this PC without a login, which passes everything on to the real one. Browsers cannot sign in to a proxy by themselves. Ends when dropped.
pub struct Relay { port: u16, stop: Arc<AtomicBool> }

impl Drop for Relay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port)); // wakes the thread that waits for connections
    }
}

impl Relay {
    pub fn port(&self) -> u16 { self.port }

    fn start(proxy: Proxy) -> Out<Relay> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(fail)?;
        let (port, stop) = (listener.local_addr().map_err(fail)?.port(), Arc::new(AtomicBool::new(false)));
        let (stopped, proxy) = (stop.clone(), Arc::new(proxy));

        std::thread::spawn(move || for client in listener.incoming() {
            if stopped.load(Ordering::SeqCst) { return; }
            let (Ok(client), proxy) = (client, proxy.clone()) else { continue };
            std::thread::spawn(move || { let _ = serve(client, &proxy); });
        });
        Ok(Relay { port, stop })
    }
}

/// Reads up to the empty line that ends the head of a request or answer. Byte by byte, so nothing after it is swallowed.
fn head(stream: &mut TcpStream) -> Out<String> {
    let mut text = Vec::with_capacity(512);
    let mut byte = [0];
    while !text.ends_with(b"\r\n\r\n") {
        if text.len() > 64 * 1024 { return broken("the head is too long"); }
        if stream.read(&mut byte).map_err(fail)? == 0 { return broken("the connection was closed"); }
        text.push(byte[0]);
    }
    Ok(String::from_utf8_lossy(&text).into_owned())
}

fn serve(mut client: TcpStream, proxy: &Proxy) -> Out {
    client.set_read_timeout(Some(PATIENCE)).map_err(fail)?;
    let _ = client.set_nodelay(true);
    let request = head(&mut client)?;
    let mut words = request.split_whitespace();
    let (method, target) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());

    // CONNECT asks for a line to a host. Everything else is a plain request with a full address, which gets a line of its own.
    let direct = method.eq_ignore_ascii_case("CONNECT");
    let (place, path) = if direct { (target, "") } else {
        let rest = target.strip_prefix("http://").ok_or_else(|| fail("no address"))?;
        rest.split_at(rest.find('/').unwrap_or(rest.len()))
    };
    let (host, port) = match place.rsplit_once(':') { Some((host, port)) if !port.contains(']') => (host, port.parse().map_err(fail)?), _ => (place, 80) };

    let mut server = match line(proxy, host.trim_matches(['[', ']']), port) {
        Ok(server) => server,
        Err(error) => { let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"); return Err(error); }
    };

    if direct { client.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").map_err(fail)?; }
    else {
        let mut lines = request.trim_end().split("\r\n");
        let version = lines.next().and_then(|first| first.rsplit(' ').next()).unwrap_or("HTTP/1.1");
        let mut text = format!("{method} {} {version}\r\n", if path.is_empty() { "/" } else { path });
        for header in lines.filter(|header| { let name = header.split(':').next().unwrap_or_default().to_ascii_lowercase(); name != "connection" && !name.starts_with("proxy-") }) { text.push_str(header); text.push_str("\r\n"); }
        text.push_str("Connection: close\r\n\r\n");
        server.write_all(text.as_bytes()).map_err(fail)?;
    }

    client.set_read_timeout(None).map_err(fail)?;
    server.set_read_timeout(None).map_err(fail)?;
    let (mut from, mut to) = (client.try_clone().map_err(fail)?, server.try_clone().map_err(fail)?);
    std::thread::spawn(move || { let _ = std::io::copy(&mut from, &mut to); let _ = to.shutdown(Shutdown::Write); });
    let _ = std::io::copy(&mut server, &mut client);
    let _ = client.shutdown(Shutdown::Both);
    let _ = server.shutdown(Shutdown::Both);
    Ok(())
}

/// Opens a connection to a host through the proxy.
fn line(proxy: &Proxy, host: &str, port: u16) -> Out<TcpStream> {
    let place = (proxy.host.as_str(), proxy.port).to_socket_addrs().map_err(fail)?.next().ok_or_else(|| fail("the address of the proxy is unknown"))?;
    let mut stream = TcpStream::connect_timeout(&place, PATIENCE).map_err(fail)?;
    stream.set_read_timeout(Some(PATIENCE)).map_err(fail)?;
    let _ = stream.set_nodelay(true);
    let login = !proxy.user.is_empty();
    let mut answer = [0u8; 4];

    match proxy.kind {
        Kind::Http => {
            let name = if host.contains(':') { format!("[{host}]") } else { host.to_string() };
            let mut text = format!("CONNECT {name}:{port} HTTP/1.1\r\nHost: {name}:{port}\r\n");
            if login { text.push_str(&format!("Proxy-Authorization: Basic {}\r\n", base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", proxy.user, proxy.password)))); }
            stream.write_all(format!("{text}\r\n").as_bytes()).map_err(fail)?;
            let answer = head(&mut stream)?;
            if answer.split_whitespace().nth(1) != Some("200") { return broken("the proxy refused the connection"); }
        }
        Kind::Socks4 => {
            // The proxy looks up names itself (4a) when the address is 0.0.0.1.
            let known = host.parse::<std::net::Ipv4Addr>().ok();
            let mut text = vec![4, 1];
            text.extend(port.to_be_bytes());
            text.extend(known.map_or([0, 0, 0, 1], |address| address.octets()));
            text.extend(proxy.user.as_bytes());
            text.push(0);
            if known.is_none() { text.extend(host.as_bytes()); text.push(0); }
            stream.write_all(&text).map_err(fail)?;
            stream.read_exact(&mut answer).map_err(fail)?;
            stream.read_exact(&mut [0; 4]).map_err(fail)?;
            if answer[1] != 90 { return broken("the proxy refused the connection"); }
        }
        Kind::Socks5 => {
            stream.write_all(if login { &[5, 2, 0, 2] } else { &[5, 1, 0] }).map_err(fail)?;
            stream.read_exact(&mut answer[..2]).map_err(fail)?;
            match answer[1] {
                0 => {}
                2 if login => {
                    let (user, password) = (proxy.user.as_bytes(), proxy.password.as_bytes());
                    if user.len() > 255 || password.len() > 255 { return broken("the login is too long"); }
                    let mut text = vec![1, user.len() as u8];
                    text.extend(user);
                    text.push(password.len() as u8);
                    text.extend(password);
                    stream.write_all(&text).map_err(fail)?;
                    stream.read_exact(&mut answer[..2]).map_err(fail)?;
                    if answer[1] != 0 { return broken("the proxy refused the login"); }
                }
                _ => return broken("the proxy wants another login"),
            }

            let mut text = vec![5, 1, 0];
            match host.parse::<std::net::IpAddr>() {
                Ok(std::net::IpAddr::V4(address)) => { text.push(1); text.extend(address.octets()); }
                Ok(std::net::IpAddr::V6(address)) => { text.push(4); text.extend(address.octets()); }
                Err(_) if host.len() < 256 => { text.push(3); text.push(host.len() as u8); text.extend(host.as_bytes()); }
                Err(_) => return broken("the name is too long"),
            }
            text.extend(port.to_be_bytes());
            stream.write_all(&text).map_err(fail)?;
            stream.read_exact(&mut answer).map_err(fail)?;
            if answer[1] != 0 { return broken("the proxy refused the connection"); }

            // The address it answers with has no use, but it has to be read.
            let length = match answer[3] { 1 => 4, 4 => 16, _ => { let mut length = [0]; stream.read_exact(&mut length).map_err(fail)?; length[0] as usize } };
            stream.read_exact(&mut vec![0; length + 2]).map_err(fail)?;
        }
    }
    Ok(stream)
}

#[cfg(test)]
#[path = "proxies_checks.rs"]
pub(super) mod checks;
