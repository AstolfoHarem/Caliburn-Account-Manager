use super::*;
use crate::browsers::checks::{Server, replace, with_place};
use crate::browsers::proxies::checks::pretend;
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Instant;

fn free() -> u16 { TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port() }
fn proxy(kind: Kind, host: &str, port: u16) -> Proxy { Proxy { kind, host: host.into(), port, user: String::new(), password: String::new() } }
fn write(text: &str) { std::fs::write(paths::proxies(), text).unwrap() }
fn written() -> String { std::fs::read_to_string(paths::proxies()).unwrap_or_default() }

#[test]
fn reads_public_lists() {
    let found = read_list(r#"[
        {"protocol":"http","ip":"93.184.1.2","port":8080,"country":"Germany","country_code":"DE","ssl":true,"latency_ms":80.5},
        {"protocol":"http","ip":"93.184.1.3","port":3128,"country_code":"US","ssl":false},
        {"proxy":"socks5://93.184.1.4:1080","protocol":"socks5","ip":"93.184.1.4","port":1080,"https":false,"geolocation":{"country":"fr","city":"Paris"}},
        {"protocol":"socks4","ip":"93.184.1.5","port":"4145","geolocation":{"country":null}},
        {"protocol":"socks5","ip":"2606:4700::1111","port":1080,"country_code":"ZZZ"},
        {"protocol":"http","ip":"192.168.1.1","port":80,"ssl":true}, {"protocol":"socks5","ip":"127.0.0.1","port":1080}, {"protocol":"socks5","ip":"10.0.0.8","port":1080}, {"protocol":"socks5","ip":"100.64.0.1","port":1080},
        {"protocol":"socks5","ip":"169.254.1.1","port":1080}, {"protocol":"socks5","ip":"0.0.0.0","port":1080}, {"protocol":"socks5","ip":"224.0.0.1","port":1080}, {"protocol":"socks5","ip":"::1","port":1080}, {"protocol":"socks5","ip":"fd00::1","port":1080}, {"protocol":"socks5","ip":"::ffff:10.0.0.1","port":1080},
        {"protocol":"socks5","ip":"router.example","port":1080}, {"protocol":"socks5","ip":"93.184.1.6","port":0}, {"protocol":"socks5","ip":"93.184.1.6","port":70000}, {"protocol":"vmess","ip":"93.184.1.6","port":443}, {"ip":"93.184.1.6"}, 7, null
    ]"#);
    let short: Vec<_> = found.iter().map(|found| (found.proxy.line(), found.country.as_str(), found.secure)).collect();
    assert_eq!(short, [("93.184.1.2:8080".into(), "DE", true), ("93.184.1.3:3128".into(), "US", false), ("socks5://93.184.1.4:1080".into(), "FR", true), ("socks4://93.184.1.5:4145".into(), "", true), ("socks5://[2606:4700::1111]:1080".to_string(), "", true)]);
    for broken in ["", "<html>404</html>", "{}", "[", "[[]]"] { assert!(read_list(broken).is_empty(), "{broken}") }
}

#[test]
fn reads_typed_lines() {
    let line = |text: &str| read_any(text).map(|proxy| proxy.line()).unwrap_or_default();
    assert_eq!(line("1.2.3.4:8080"), "1.2.3.4:8080");
    assert_eq!(line("http://1.2.3.4:8080"), "1.2.3.4:8080");
    assert_eq!(line("1.2.3.4:8080:me:se:cret"), "1.2.3.4:8080@me:se:cret");
    assert_eq!(line("me:secret@proxy.example:8080"), "proxy.example:8080@me:secret");
    assert_eq!(line("socks5://me:1234@1.2.3.4:1080"), "socks5://1.2.3.4:1080@me:1234");
    assert_eq!(line("SOCKS5H://1.2.3.4:1080"), "socks5://1.2.3.4:1080");
    // The own way of writing it stays what it was, also with a login that looks like an address.
    assert_eq!(line("socks5://1.2.3.4:1080@me:secret"), "socks5://1.2.3.4:1080@me:secret");
    assert_eq!(line("1.2.3.4:1080@a.b:80"), "1.2.3.4:1080@a.b:80");
    assert_eq!(line("socks5://[2606:4700::1]:1080"), "socks5://[2606:4700::1]:1080");
    for wrong in ["", "hello there", "1.2.3.4:none", "a b:80"] { assert_eq!(line(wrong), "", "{wrong}") }
}

/// Which ones work, how long the slow ones may take, and that the wrong page or a refusal does not count.
#[test]
fn tests_many_at_once() {
    with_place(|| {
        settings::set("General", "ProxyTimeout", "700");
        replace(proxies::CHECK, "http://auth.example/");
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        // Roblox has no page there, so its normal answer is 404.
        let answers = |line: &'static str| { let gate = TcpListener::bind("127.0.0.1:0").unwrap(); let port = gate.local_addr().unwrap().port(); std::thread::spawn(move || for mut client in gate.incoming().flatten() { use std::io::{Read, Write}; let _ = client.read(&mut [0; 4096]); let _ = client.write_all(format!("{line}\r\nContent-Length: 0\r\n\r\n").as_bytes()); }); port };
        let (good, refused, busy, strange) = (answers("HTTP/1.1 404 Not Found"), answers("HTTP/1.1 403 Forbidden"), answers("HTTP/1.1 429 Slow"), answers("SSH-2.0-x"));

        // One that takes the connection and never says anything, and one that sends a byte now and then.
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let drops = TcpListener::bind("127.0.0.1:0").unwrap();
        let (silent_port, drop_port) = (silent.local_addr().unwrap().port(), drops.local_addr().unwrap().port());
        std::thread::spawn(move || for mut client in drops.incoming().flatten() { std::thread::spawn(move || while std::io::Write::write_all(&mut client, b"x").is_ok() { pause(50) }); });

        let mut list = vec![proxy(Kind::Http, "127.0.0.1", free()), proxy(Kind::Http, "127.0.0.1", silent_port), proxy(Kind::Http, "127.0.0.1", drop_port)];
        for kind in ["http", "socks4", "socks5"] { for to in [good, refused, busy, strange] { list.push(proxy(match kind { "http" => Kind::Http, "socks4" => Kind::Socks4, _ => Kind::Socks5 }, "127.0.0.1", pretend(kind, "", to, asked.clone()))) } }
        list.push(Proxy { user: "me".into(), password: "secret".into(), ..proxy(Kind::Socks5, "127.0.0.1", pretend("socks5", "me:secret", good, asked.clone())) });
        // One that answers twice and then not again.
        let twice = TcpListener::bind("127.0.0.1:0").unwrap();
        let twice_port = twice.local_addr().unwrap().port();
        std::thread::spawn(move || for mut client in twice.incoming().flatten().take(2) { use std::io::{Read, Write}; let _ = client.read(&mut [0; 4096]); let _ = client.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"); });
        list.push(proxy(Kind::Http, "127.0.0.1", pretend("http", "", twice_port, asked.clone())));
        let list: Vec<_> = list.iter().map(|proxy| (id(proxy), proxy.clone())).collect();

        let heard: Arc<Mutex<Vec<Value>>> = Arc::default();
        let hears = heard.clone();
        ui::connect(move |name, data| if name == "proxies" { lock(&hears).push(data) });
        let begun = Instant::now();
        assert_eq!(try_all(&list, &Stop::default()), 4);
        assert!(begun.elapsed() < Duration::from_secs(3), "{:?}", begun.elapsed());

        let heard = lock(&heard);
        let results: HashMap<String, bool> = heard.iter().flat_map(|news| news["tested"].items().to_vec()).map(|one| (one[0].words(), one[1].is_number())).collect();
        assert_eq!((results.len(), heard.last().unwrap()["done"].whole(), heard.last().unwrap()["total"].whole()), (list.len(), Some(list.len() as i64), Some(list.len() as i64)));
        for (i, (id, proxy)) in list.iter().enumerate() { assert_eq!(results[id], matches!(i, 3 | 7 | 11 | 15), "{i} {}", proxy.place()) }
        assert!(lock(&asked).iter().all(|host| host == "auth.example:80"));
        assert!(!heard.iter().any(|news| news.to_string().contains("secret")));
        ui::connect(|_, _| {});
    });
}

/// From the list on the web to the line in proxies.txt.
#[test]
fn finds_and_keeps() {
    with_place(|| {
        let entry = |last: u8, port: u16| format!(r#"{{"protocol":"socks5","ip":"93.184.1.{last}","port":{port},"country_code":"DE"}}"#);
        let (one, two) = (format!("[{0},{1},{0},{2}]", entry(1, 1080), entry(2, 1080), entry(3, 1080)), format!("[{}]", entry(4, 1080)));
        // Both lists come from this PC. The second one is only asked when the first one is missing or empty.
        let both = Server::start(move |request| ("application/json", if request.path == "/one" { one.clone().into_bytes() } else { two.clone().into_bytes() }));
        crate::core::http::answer_with(crate::core::http::network);
        replace(LISTS[0], &format!("http://127.0.0.1:{}/", free()));
        replace(LISTS[1], &both.address("/two"));
        assert_eq!(load().unwrap()[0].proxy.line(), "socks5://93.184.1.4:1080");
        replace(LISTS[0], &both.address("/one"));
        let all = load().unwrap();
        assert_eq!(all.iter().map(|found| found.proxy.line()).collect::<Vec<_>>(), ["socks5://93.184.1.1:1080", "socks5://93.184.1.2:1080", "socks5://93.184.1.3:1080"]);
        *lock(&FOUND) = all.into_iter().map(|found| (id(&found.proxy), found)).collect();
        replace(LISTS[0], "http://127.0.0.1:1/"); replace(LISTS[1], "http://127.0.0.1:1/");
        assert!(matches!(load(), Err(Fail::Problem(text)) if text == "No proxy list could be loaded"));

        // What the user wrote stays, with comments, order and a last line without an end.
        write("\u{feff}# mine\r\nproxy.example:80@me:secret\r\n\r\nbroken line\r\n1.2.3.4:80");
        let ids: Vec<String> = lock(&FOUND).iter().map(|(id, _)| id.clone()).collect();
        let view = save(&ids[1..]).unwrap();
        assert_eq!(written(), "\u{feff}# mine\r\nproxy.example:80@me:secret\r\n\r\nbroken line\r\n1.2.3.4:80\r\nsocks5://93.184.1.2:1080\r\nsocks5://93.184.1.3:1080\r\n");
        assert!(!view.to_string().contains("secret") && view["saved"].items().len() == 4 && view["saved"][0]["login"].yes() && view["saved"][2]["country"] == "DE");
        save(&ids[1..]).unwrap();
        assert_eq!(saved().unwrap().len(), 4); // not twice

        let answer = add("socks5://5.6.7.8:1080:you:word\n1.2.3.4:80\nnonsense here\n").unwrap();
        assert_eq!((answer["added"].whole(), answer["wrong"].whole()), (Some(1), Some(1)));
        assert!(written().ends_with("socks5://5.6.7.8:1080@you:word\r\n") && !answer.to_string().contains("word"));
        assert!(matches!(add("nothing\n# note"), Err(Fail::Problem(_))));

        let gone: Vec<String> = [view["saved"][0]["id"].words(), ids[1].clone()].into();
        remove(&gone).unwrap();
        assert_eq!(written(), "\u{feff}# mine\r\n\r\nbroken line\r\n1.2.3.4:80\r\nsocks5://93.184.1.3:1080\r\nsocks5://5.6.7.8:1080@you:word\r\n");

        // A file that can't be read is never replaced.
        std::fs::write(paths::proxies(), [0xff, 0xfe, 0x31, 0x00]).unwrap();
        assert!(add("1.1.1.1:80").is_err() && remove(&gone).is_err());
        assert_eq!(std::fs::read(paths::proxies()).unwrap(), [0xff, 0xfe, 0x31, 0x00]);
        std::fs::remove_file(paths::proxies()).unwrap();
        close();
        assert!(lock(&FOUND).is_empty() && lock(&WORK).is_none());
    });
}

/// A second search ends the first one, and closing the window ends it too.
#[test]
fn stops() {
    with_place(|| {
        settings::set("General", "ProxyTimeout", "400");
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = silent.local_addr().unwrap().port();
        let list: Vec<_> = (0..5000).map(|i| (i.to_string(), proxy(Kind::Http, "127.0.0.1", port))).collect();
        let first = begin();
        let begun = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| try_all(&list, &first));
            pause(300);
            let second = begin();
            assert!(first.stopped() && !second.stopped());
            close();
            assert!(second.stopped());
        });
        assert!(begun.elapsed() < Duration::from_secs(4), "{:?}", begun.elapsed());
    });
}

#[test]
fn knows_countries() {
    assert_eq!(own_country().len(), 2);
    assert!(country_name("DE").len() > 2);
    assert_eq!(country_name("ZQ"), "ZQ");
}

// By hand, with the real lists: --ignored --exact browsers::scraper::checks::real_lists

/// A proxy that leads to another website instead of Roblox has to fail because of the certificate.
#[test]
#[ignore = "needs the internet"]
fn real_certificate() {
    with_place(|| {
        use std::net::ToSocketAddrs;
        let gate = |host: &'static str| { let gate = TcpListener::bind("127.0.0.1:0").unwrap(); let port = gate.local_addr().unwrap().port(); std::thread::spawn(move || for mut client in gate.incoming().flatten() {
            use std::io::{Read, Write};
            let mut text = vec![]; let mut one = [0]; while !text.ends_with(b"\r\n\r\n") && client.read_exact(&mut one).is_ok() { text.push(one[0]) }
            let mut server = std::net::TcpStream::connect((host, 443).to_socket_addrs().unwrap().next().unwrap()).unwrap();
            client.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
            let (mut from, mut into) = (client.try_clone().unwrap(), server.try_clone().unwrap());
            std::thread::spawn(move || { let _ = std::io::copy(&mut from, &mut into); });
            std::thread::spawn(move || { let _ = std::io::copy(&mut server, &mut client); });
        }); port };
        let time = Duration::from_secs(8);
        println!("honest: {:?}", proxies::test(&proxy(Kind::Http, "127.0.0.1", gate("auth.roblox.com")), time));
        println!("other website: {:?}", proxies::test(&proxy(Kind::Http, "127.0.0.1", gate("github.com")), time));
    });
}

#[test]
#[ignore = "needs the internet"]
fn real_lists() {
    with_place(|| {
        crate::core::http::answer_with(crate::core::http::network);
        let texts: Vec<String> = LISTS.iter().map(|list| Ask::get(*list).send().unwrap().body).collect();
        let begun = Instant::now();
        for (name, text) in ["first", "second"].iter().zip(&texts) {
            let all = read_list(text);
            println!("{name}: {} in the list", all.len());
            for (kind, secure) in [(Kind::Http, true), (Kind::Http, false), (Kind::Socks4, true), (Kind::Socks5, true)] {
                let some: Vec<_> = all.iter().filter(|found| found.proxy.kind == kind && found.secure == secure).step_by(if *name == "second" { 7 } else { 1 }).map(|found| (id(&found.proxy), found.proxy.clone())).collect();
                let from = Instant::now();
                println!("{name} {kind:?} secure {secure}: {} of {} work, {:.0} s", try_all(&some, &Stop::default()), some.len(), from.elapsed().as_secs_f32());
            }
        }
        println!("all {:.0} s", begun.elapsed().as_secs_f32());
    });
}

/// Tests the same proxies with more and with fewer at a time, and shows why they fail. The file is named in CHECK_PROXIES.
#[test]
#[ignore = "needs the internet"]
fn real_again() {
    with_place(|| {
        let list: Vec<Proxy> = std::fs::read_to_string(std::env::var("CHECK_PROXIES").unwrap()).unwrap().lines().filter_map(proxy_in).collect();
        for at_once in [100, 25, 100] {
            let (next, all, begun) = (AtomicUsize::new(0), Mutex::new(vec![]), Instant::now());
            std::thread::scope(|scope| for _ in 0..at_once { scope.spawn(|| while let Some(proxy) = list.get(next.fetch_add(1, Ordering::Relaxed)) { let result = proxies::test(proxy, Duration::from_secs(3)); lock(&all).push(result); }); });
            let all = lock(&all);
            let mut times: Vec<u128> = all.iter().filter_map(|result| result.as_ref().ok().map(|time| time.as_millis())).collect();
            times.sort();
            let mut why: HashMap<String, usize> = HashMap::new();
            for result in all.iter() { if let Err(error) = result { *why.entry(error.to_string().chars().take(70).collect()).or_default() += 1 } }
            let mut why: Vec<_> = why.into_iter().collect();
            why.sort_by_key(|one| std::cmp::Reverse(one.1));
            println!("{at_once} at once: {} of {} work in {:.0} s, the middle one takes {:?} ms", times.len(), list.len(), begun.elapsed().as_secs_f32(), times.get(times.len() / 2));
            for (text, n) in why.iter().take(6) { println!("    {n} x {text}") }
        }
    });
}

/// Tests the whole list, then those that worked two more times.
#[test]
#[ignore = "needs the internet"]
fn real_twice() {
    with_place(|| {
        crate::core::http::answer_with(crate::core::http::network);
        let before: Vec<Proxy> = std::fs::read_to_string(std::env::var("CHECK_PROXIES").unwrap()).unwrap().lines().filter_map(proxy_in).collect();
        let round = |list: &[Proxy], at_once: usize| -> Vec<(usize, u128)> {
            let (next, good) = (AtomicUsize::new(0), Mutex::new(vec![]));
            std::thread::scope(|scope| for _ in 0..at_once { scope.spawn(|| loop { let i = next.fetch_add(1, Ordering::Relaxed); let Some(proxy) = list.get(i) else { break }; if let Ok(time) = proxies::steady(proxy, Duration::from_secs(3)) { lock(&good).push((i, time.as_millis())) } }); });
            let mut good = good.into_inner().unwrap(); good.sort(); good
        };
        let begun = Instant::now();
        let list: Vec<Proxy> = load().unwrap().into_iter().map(|found| found.proxy).collect();
        let first = round(&list, 100);
        println!("{:.0} s: {} of {} work, {} of them are in the file", begun.elapsed().as_secs_f32(), first.len(), list.len(), first.iter().filter(|(i, _)| before.contains(&list[*i])).count());
        let good: Vec<Proxy> = first.iter().map(|(i, _)| list[*i].clone()).collect();
        for wait in [0, 5] {
            pause(wait * 1000);
            let again = round(&good, 100);
            let marks: String = (0..good.len()).map(|i| if again.iter().any(|one| one.0 == i) { '1' } else { '0' }).collect();
            println!("{:.0} s: {} of {} work again: {marks}", begun.elapsed().as_secs_f32(), again.len(), good.len());
        }
    });
}
