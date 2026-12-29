use super::*;
use crate::browsers::checks::{Server, replace};

/// A proxy for the checks: wants a login and leads every connection to one server, whatever name was asked for.
pub fn pretend(kind: &'static str, login: &'static str, to: u16, asked: Arc<std::sync::Mutex<Vec<String>>>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || for client in listener.incoming().flatten() { let asked = asked.clone(); std::thread::spawn(move || { let _ = pretend_one(client, kind, login, to, &asked); }); });
    port
}

fn pretend_one(mut client: TcpStream, kind: &str, login: &str, to: u16, asked: &std::sync::Mutex<Vec<String>>) -> std::io::Result<()> {
    let mut byte = |client: &mut TcpStream| { let mut one = [0]; client.read_exact(&mut one).map(|_| one[0]) };
    let refused = || std::io::Error::other("refused");
    let (user, password) = login.split_once(':').unwrap_or_default();
    let host;
    match kind {
        "http" => {
            let text = head(&mut client).map_err(|_| refused())?;
            let wanted = format!("Proxy-Authorization: Basic {}", base64::engine::general_purpose::STANDARD.encode(login));
            if !login.is_empty() && !text.contains(&wanted) { client.write_all(b"HTTP/1.1 407 Login\r\nContent-Length: 0\r\n\r\n")?; return Err(refused()); }
            host = text.split_whitespace().nth(1).unwrap_or_default().to_string();
            client.write_all(b"HTTP/1.1 200 OK\r\n\r\n")?;
        }
        "socks4" => {
            let mut start = [0; 8];
            client.read_exact(&mut start)?;
            let mut word = |client: &mut TcpStream| -> std::io::Result<String> { let mut text = vec![]; loop { match byte(client)? { 0 => return Ok(String::from_utf8_lossy(&text).into()), one => text.push(one) } } };
            if word(&mut client)? != user { client.write_all(&[0, 93, 0, 0, 0, 0, 0, 0])?; return Err(refused()); }
            let port = u16::from_be_bytes([start[2], start[3]]);
            host = if start[4..7] == [0, 0, 0] { format!("{}:{port}", word(&mut client)?) } else { format!("{}.{}.{}.{}:{port}", start[4], start[5], start[6], start[7]) };
            client.write_all(&[0, 90, 0, 0, 0, 0, 0, 0])?;
        }
        _ => {
            let mut part = |client: &mut TcpStream, length: usize| -> std::io::Result<Vec<u8>> { let mut text = vec![0; length]; client.read_exact(&mut text)?; Ok(text) };
            let start = part(&mut client, 2)?;
            let ways = part(&mut client, start[1] as usize)?;
            if !login.is_empty() {
                if !ways.contains(&2) { client.write_all(&[5, 255])?; return Err(refused()); }
                client.write_all(&[5, 2])?;
                let length = part(&mut client, 2)?[1] as usize;
                let name = part(&mut client, length)?;
                let length = part(&mut client, 1)?[0] as usize;
                let word = part(&mut client, length)?;
                let good = name == user.as_bytes() && word == password.as_bytes();
                client.write_all(&[1, !good as u8])?;
                if !good { return Err(refused()); }
            } else { client.write_all(&[5, 0])?; }
            let start = part(&mut client, 4)?;
            let name = match start[3] { 3 => { let length = part(&mut client, 1)?[0] as usize; String::from_utf8_lossy(&part(&mut client, length)?).into_owned() } _ => part(&mut client, 4)?.iter().map(u8::to_string).collect::<Vec<_>>().join(".") };
            let port = part(&mut client, 2)?;
            host = format!("{name}:{}", u16::from_be_bytes([port[0], port[1]]));
            client.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0])?;
        }
    }
    asked.lock().unwrap().push(host);
    let mut server = TcpStream::connect(("127.0.0.1", to))?;
    let (mut from, mut into) = (client.try_clone()?, server.try_clone()?);
    std::thread::spawn(move || { let _ = std::io::copy(&mut from, &mut into); let _ = into.shutdown(Shutdown::Write); });
    std::io::copy(&mut server, &mut client)?;
    client.shutdown(Shutdown::Both)
}

#[test]
fn reads_lines() {
    let proxy = |kind, host: &str, port, user: &str, password: &str| Some(Proxy { kind, host: host.into(), port, user: user.into(), password: password.into() });
    assert_eq!(read("1.2.3.4:8080"), proxy(Kind::Http, "1.2.3.4", 8080, "", ""));
    assert_eq!(read("http://1.2.3.4:8080@me:se:cret"), proxy(Kind::Http, "1.2.3.4", 8080, "me", "se:cret"));
    assert_eq!(read("socks5://proxy.example:1080@me:secret"), proxy(Kind::Socks5, "proxy.example", 1080, "me", "secret"));
    assert_eq!(read("socks4://1.2.3.4:1080"), proxy(Kind::Socks4, "1.2.3.4", 1080, "", ""));
    assert_eq!(read("1.2.3.4"), proxy(Kind::Http, "1.2.3.4", 80, "", ""));
    assert_eq!(read("1.2.3.4:none"), None);
    assert_eq!(read("not an address"), None);
}

#[test]
fn passes_on() {
    let server = Server::start(|request| ("text/plain", format!("{} {} {}", request.method, request.path, request.head.to_lowercase().contains("proxy-")).into_bytes()));
    for (kind, name) in [(Kind::Http, "http"), (Kind::Socks4, "socks4"), (Kind::Socks5, "socks5")] {
        for login in ["", "me:se:cret"] {
            let asked = Arc::default();
            let port = pretend(name, login, server.port, Arc::clone(&asked));
            let (user, password) = login.split_once(':').unwrap_or_default();
            let relay = Relay::start(Proxy { kind, host: "127.0.0.1".into(), port, user: user.into(), password: password.into() }).unwrap();

            // A plain request the way browsers send it, and a line the way they ask for https.
            let ask = |text: &str| { let mut stream = TcpStream::connect(("127.0.0.1", relay.port())).unwrap(); stream.write_all(text.as_bytes()).unwrap(); let mut all = String::new(); stream.read_to_string(&mut all).unwrap(); all };
            assert!(ask("GET http://far.example/page?a=1 HTTP/1.1\r\nHost: far.example\r\nProxy-Connection: keep-alive\r\n\r\n").ends_with("GET /page?a=1 false"), "{name} {login}");
            let line = ask("CONNECT 10.1.2.3:443 HTTP/1.1\r\nHost: 10.1.2.3:443\r\n\r\nGET /inside HTTP/1.1\r\nHost: x\r\n\r\n");
            assert!(line.starts_with("HTTP/1.1 200 Connection established\r\n\r\n") && line.ends_with("GET /inside false"), "{name} {login}: {line}");
            assert_eq!(*asked.lock().unwrap(), ["far.example:80", "10.1.2.3:443"]);

            if !login.is_empty() {
                let wrong = Relay::start(Proxy { kind, host: "127.0.0.1".into(), port, user: "you".into(), password: "no".into() }).unwrap();
                let mut stream = TcpStream::connect(("127.0.0.1", wrong.port())).unwrap();
                stream.write_all(b"GET http://far.example/ HTTP/1.1\r\n\r\n").unwrap();
                let mut all = String::new();
                stream.read_to_string(&mut all).unwrap();
                assert!(all.starts_with("HTTP/1.1 502"), "{all}");
            }
        }
    }
}

#[test]
fn picks_a_working_one() {
    crate::browsers::checks::with_place(|| {
        assert!(find().unwrap().is_none()); // off
        settings::set("General", "UseProxies", "true");
        assert!(find().unwrap().is_none()); // no file

        let server = Server::start(|_| ("text/plain", b"ok".to_vec()));
        replace(CHECK, "http://auth.example/");
        let port = pretend("socks5", "me:secret", server.port, Arc::default());
        let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();

        std::fs::write(paths::proxies(), format!("# mine\n\n127.0.0.1:{closed}\nsocks5://127.0.0.1:{port}@me:wrong\nsocks5://127.0.0.1:{port}@me:secret\nbroken line\n")).unwrap();
        assert!(find().unwrap().is_some());

        std::fs::write(paths::proxies(), format!("127.0.0.1:{closed}\nsocks5://127.0.0.1:{port}@me:wrong\n")).unwrap();
        assert!(matches!(find(), Err(crate::core::Fail::Problem(text)) if text == "None of the proxies worked"));
        let log = std::fs::read_to_string(paths::log()).unwrap();
        assert!(log.contains("A proxy did not work") && !log.contains("wrong") && !log.contains("secret"));
        settings::set("General", "UseProxies", "false");
    });
}
