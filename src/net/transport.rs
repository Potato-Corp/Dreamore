//! Передача по TCP на потоках std, без Bevy. Игра раз в кадр забирает события (`poll`), отправка
//! не блокирует кадр: у каждого соединения свой поток записи с очередью.
//!
//! - `Server`: слушает порт, на каждое соединение — поток чтения и поток записи.
//! - `Client`: соединение с таймаутом в отдельном потоке (кадр не ждёт), потом те же два потока.

use super::wire::{self, Msg};
use std::collections::HashMap;
use std::io::{self, BufReader, BufWriter, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// Сколько ждать соединения.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(6);

#[derive(Debug)]
pub enum Event {
    Connected(u32),
    Msg(u32, Msg),
    /// Соединение закрыто; причина для журнала.
    Closed(u32, String),
}

/// Одно соединение: очередь на запись и копия сокета, чтобы закрыть его из игры.
struct Link {
    out: Sender<Arc<[u8]>>,
    sock: TcpStream,
}

impl Link {
    /// Запускает потоки чтения и записи. События чтения идут в `events` с номером `id`.
    fn start(sock: TcpStream, id: u32, events: Sender<Event>) -> io::Result<Self> {
        let _ = sock.set_nodelay(true);
        let reader = sock.try_clone()?;
        let writer = sock.try_clone()?;
        let (out, rx) = mpsc::channel::<Arc<[u8]>>();
        thread::Builder::new().name(format!("net-read-{id}")).spawn(move || {
            let mut r = BufReader::new(reader);
            let why = loop {
                match wire::read_msg(&mut r) {
                    Ok(m) => {
                        if events.send(Event::Msg(id, m)).is_err() {
                            break "игра закрыла сеть".to_string();
                        }
                    }
                    Err(e) => break e.to_string(),
                }
            };
            let _ = r.get_ref().shutdown(Shutdown::Both);
            let _ = events.send(Event::Closed(id, why));
        })?;
        thread::Builder::new().name(format!("net-write-{id}")).spawn(move || {
            let mut w = BufWriter::new(writer);
            // Очередь закрыта (соединение убрали) — выходим и закрываем сокет.
            while let Ok(buf) = rx.recv() {
                let mut ok = w.write_all(&buf).is_ok();
                // Сначала всё, что уже накопилось, потом один flush.
                while ok && let Ok(more) = rx.try_recv() {
                    ok = w.write_all(&more).is_ok();
                }
                if !ok || w.flush().is_err() {
                    break;
                }
            }
            let _ = w.flush();
            let _ = w.get_ref().shutdown(Shutdown::Both);
        })?;
        Ok(Self { out, sock })
    }

    fn send(&self, frame: Arc<[u8]>) {
        let _ = self.out.send(frame);
    }

    fn close(self) {
        // Очередь закрывается вместе с `out`: поток записи допишет и закроет сокет.
        // Поток чтения проснётся от shutdown чтения.
        let _ = self.sock.shutdown(Shutdown::Read);
    }
}

pub struct Server {
    pub port: u16,
    /// В Mutex: ресурс Bevy должен быть Sync.
    events: Mutex<Receiver<Event>>,
    links: Arc<Mutex<HashMap<u32, Link>>>,
    stop: Arc<AtomicBool>,
}

impl Server {
    /// Слушает `bind` (обычно все сетевые карты, "0.0.0.0") на `port` (0 — любой свободный, для тестов).
    pub fn start(bind: &str, port: u16) -> io::Result<Self> {
        let listener = TcpListener::bind((bind, port))?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let (tx, events) = mpsc::channel();
        let links: Arc<Mutex<HashMap<u32, Link>>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (l2, s2) = (links.clone(), stop.clone());
        thread::Builder::new().name("net-accept".into()).spawn(move || {
            // Номер 0 у самого хоста.
            let mut next = 1u32;
            while !s2.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((sock, _)) => {
                        let _ = sock.set_nonblocking(false);
                        let id = next;
                        next += 1;
                        if let Ok(link) = Link::start(sock, id, tx.clone()) {
                            l2.lock().unwrap().insert(id, link);
                            if tx.send(Event::Connected(id)).is_err() {
                                break;
                            }
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(30)),
                    Err(_) => thread::sleep(Duration::from_millis(200)),
                }
            }
        })?;
        Ok(Self { port, events: Mutex::new(events), links, stop })
    }

    pub fn poll(&self) -> Vec<Event> {
        let out: Vec<Event> = self.events.lock().unwrap().try_iter().collect();
        // Закрытые соединения убираем сразу.
        let mut links = self.links.lock().unwrap();
        for e in &out {
            if let Event::Closed(id, _) = e {
                links.remove(id);
            }
        }
        out
    }

    pub fn send(&self, id: u32, msg: &Msg) {
        if let Some(l) = self.links.lock().unwrap().get(&id) {
            l.send(wire::encode(msg).into());
        }
    }

    /// Всем, кроме `except`.
    pub fn broadcast(&self, msg: &Msg, except: Option<u32>) {
        let frame: Arc<[u8]> = wire::encode(msg).into();
        for (id, l) in self.links.lock().unwrap().iter() {
            if Some(*id) != except {
                l.send(frame.clone());
            }
        }
    }

    /// Закрыть одно соединение (после `send` — сообщение успеет уйти).
    pub fn kick(&self, id: u32) {
        if let Some(l) = self.links.lock().unwrap().remove(&id) {
            l.close();
        }
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        for (_, l) in self.links.lock().unwrap().drain() {
            l.close();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Соединение с хостом. Пока идёт подключение, `poll` пуст; потом — `Connected(0)` или `Closed`.
pub struct Client {
    /// В Mutex: ресурс Bevy должен быть Sync.
    events: Mutex<Receiver<Event>>,
    link: Arc<Mutex<Option<Link>>>,
    cancelled: Arc<AtomicBool>,
}

impl Client {
    pub fn connect(addr: &str) -> Self {
        let addr = addr.to_string();
        let (tx, events) = mpsc::channel();
        let link: Arc<Mutex<Option<Link>>> = Arc::default();
        let cancelled = Arc::new(AtomicBool::new(false));
        let (l2, c2) = (link.clone(), cancelled.clone());
        let _ = thread::Builder::new().name("net-connect".into()).spawn(move || {
            let addr = super::srv::resolve(&addr);
            let res = open(&addr).and_then(|sock| Link::start(sock, 0, tx.clone()));
            match res {
                Ok(l) if !c2.load(Ordering::Relaxed) => {
                    *l2.lock().unwrap() = Some(l);
                    let _ = tx.send(Event::Connected(0));
                }
                Ok(l) => l.close(),
                Err(e) => {
                    let _ = tx.send(Event::Closed(0, e.to_string()));
                }
            }
        });
        Self { events: Mutex::new(events), link, cancelled }
    }

    pub fn poll(&self) -> Vec<Event> {
        self.events.lock().unwrap().try_iter().collect()
    }

    pub fn send(&self, msg: &Msg) {
        if let Some(l) = self.link.lock().unwrap().as_ref() {
            l.send(wire::encode(msg).into());
        }
    }

    pub fn close(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        if let Some(l) = self.link.lock().unwrap().take() {
            l.close();
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.close();
    }
}

/// Разбор имени и соединение с каждым адресом по очереди, с таймаутом.
fn open(addr: &str) -> io::Result<TcpStream> {
    let addrs: Vec<_> = addr
        .to_socket_addrs()
        .map_err(|_| io::Error::new(io::ErrorKind::NotFound, "адрес не найден"))?
        .collect();
    let mut last = io::Error::new(io::ErrorKind::NotFound, "адрес не найден");
    for a in addrs {
        match TcpStream::connect_timeout(&a, CONNECT_TIMEOUT) {
            Ok(s) => return Ok(s),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Ошибка соединения словами для игрока.
pub fn explain(err: &str) -> String {
    let e = err.to_lowercase();
    if e.contains("адрес не найден") {
        "Адрес не найден. Проверь, что он написан верно.".into()
    } else if e.contains("refused") || e.contains("10061") || e.contains("отверг") {
        "Никто не ждёт на этом адресе: мир не открыт для сети или порт другой.".into()
    } else if e.contains("timed out") || e.contains("10060") || e.contains("время ожидания") {
        "Хост не отвечает. Проверь адрес, туннель playit или брандмауэр Windows.".into()
    } else if e.contains("eof") || e.contains("reset") || e.contains("10054") || e.contains("разорвано") {
        "Соединение оборвалось.".into()
    } else {
        format!("Ошибка сети: {err}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Ждёт событий, пока `pred` не скажет «хватит» (не дольше 3 с).
    fn wait<F: FnMut(&Event) -> bool>(mut poll: impl FnMut() -> Vec<Event>, mut pred: F) -> Event {
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            for e in poll() {
                if pred(&e) {
                    return e;
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("не дождались события");
    }

    #[test]
    fn host_and_client_talk_and_part() {
        let server = Server::start("127.0.0.1", 0).unwrap();
        let client = Client::connect(&format!("127.0.0.1:{}", server.port));
        wait(|| client.poll(), |e| matches!(e, Event::Connected(0)));
        let Event::Connected(id) = wait(|| server.poll(), |e| matches!(e, Event::Connected(_))) else { unreachable!() };

        client.send(&Msg::Hello { version: wire::VERSION, nick: "a".into(), skin: None, face: 0 });
        let e = wait(|| server.poll(), |e| matches!(e, Event::Msg(..)));
        assert!(matches!(e, Event::Msg(i, Msg::Hello { .. }) if i == id));

        // Большой кадр (снимок мира) проходит целиком, порядок сохраняется.
        let world = "x".repeat(3 << 20);
        server.send(id, &Msg::Welcome { you: id, nick: "a".into(), seed: 7, world: world.clone(), players: vec![], host_pose: Default::default() });
        server.broadcast(&Msg::Time { t: 5.0 }, None);
        let mut got = Vec::new();
        wait(|| client.poll(), |e| {
            if let Event::Msg(_, m) = e {
                got.push(m.clone());
            }
            matches!(e, Event::Msg(_, Msg::Time { .. }))
        });
        assert!(matches!(&got[..], [Msg::Welcome { world: w, .. }, Msg::Time { .. }] if w.len() == world.len()), "{}", got.len());

        client.close();
        assert!(matches!(wait(|| server.poll(), |e| matches!(e, Event::Closed(..))), Event::Closed(i, _) if i == id));
    }

    #[test]
    fn kick_and_stop_reach_client() {
        let server = Server::start("127.0.0.1", 0).unwrap();
        let client = Client::connect(&format!("127.0.0.1:{}", server.port));
        wait(|| client.poll(), |e| matches!(e, Event::Connected(0)));
        let Event::Connected(id) = wait(|| server.poll(), |e| matches!(e, Event::Connected(_))) else { unreachable!() };
        server.send(id, &Msg::Reject { reason: "нет".into() });
        server.kick(id);
        let mut rejected = false;
        wait(|| client.poll(), |e| {
            rejected |= matches!(e, Event::Msg(_, Msg::Reject { .. }));
            matches!(e, Event::Closed(..))
        });
        assert!(rejected, "причина дошла до закрытия");

        let c2 = Client::connect(&format!("127.0.0.1:{}", server.port));
        wait(|| c2.poll(), |e| matches!(e, Event::Connected(0)));
        server.stop();
        wait(|| c2.poll(), |e| matches!(e, Event::Closed(..)));
    }

    #[test]
    fn refused_connection_is_reported() {
        // Свободный порт, который никто не слушает.
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let client = Client::connect(&format!("127.0.0.1:{port}"));
        let Event::Closed(_, why) = wait(|| client.poll(), |e| matches!(e, Event::Closed(..))) else { unreachable!() };
        assert!(explain(&why).contains("не открыт"), "{why} → {}", explain(&why));
    }
}
