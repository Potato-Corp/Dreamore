//! Поиск миров в локальной сети («Подключиться локально»).
//!
//! - Хост, пока `Net.status` = `Hosting`, раз в секунду шлёт UDP-объявление на порт `DISCOVERY_PORT`:
//!   на 255.255.255.255, на широковещательный адрес своей сети (x.y.z.255 для каждого адреса из
//!   `lan_addresses`) и на 127.0.0.1 (второе окно игры на этом же компьютере). Только локальная сеть.
//! - Объявление — 5 строк текста: `DREAMORE`, версия протокола, TCP-порт, ник хоста, название мира.
//!   Магия и версия первыми: другая версия разбирается и показывается как «другая версия».
//! - Меню включает поиск: `LanWorlds.listening = true`. Тогда открывается неблокирующий сокет на
//!   0.0.0.0:`DISCOVERY_PORT`, пакеты читаются каждый кадр, мир пропадает из списка через
//!   `FORGET_AFTER` секунд тишины. `listening = false` — сокет закрыт, список очищен.
//! - Адрес мира = адрес отправителя + объявленный порт. Пакеты с адресов этого компьютера
//!   сводятся к 127.0.0.1, чтобы один мир не показывался дважды.
//! - Сокет без SO_REUSEADDR (в std его нет, socket2 в проекте нет): искать можно только в одном
//!   окне игры на компьютере, во втором будет `error`. Хост слушающий порт не занимает (шлёт
//!   с любого свободного), поэтому «хост + ищущий» на одном компьютере работают.

use super::{Net, Status, wire};
use crate::save::Slot;
use bevy::prelude::*;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};

/// Порт объявлений (UDP), рядом с TCP-портом игры.
pub const DISCOVERY_PORT: u16 = 47_311;
const MAGIC: &str = "DREAMORE";
/// Как часто хост объявляет мир.
const ANNOUNCE_EVERY: f64 = 1.0;
/// Мир без объявлений дольше — убирается из списка.
pub const FORGET_AFTER: f64 = 4.0;
/// Больше пакет не бывает (ник 16 символов, название мира урезается).
const MAX_PACKET: usize = 512;
const MAX_WORLD: usize = 48;
/// Сколько пакетов читать за кадр, не больше.
const READS_PER_FRAME: usize = 64;

/// Найденные миры. Меню ставит `listening` и показывает `found` и `error`.
#[derive(Resource, Default)]
pub struct LanWorlds {
    /// Искать миры (меню включает на экране «Подключиться локально» и выключает при уходе).
    pub listening: bool,
    pub found: Vec<LanWorld>,
    /// Почему поиск не работает (по-русски), `None` — всё в порядке.
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LanWorld {
    /// «ip:порт» — сразу для `Req::Join`.
    pub addr: String,
    pub nick: String,
    pub world: String,
    /// Версия протокола совпадает — можно подключаться.
    pub version_ok: bool,
    /// Когда было последнее объявление (`Time<Real>`, секунды).
    pub seen: f64,
}

/// Объявление хоста.
#[derive(Clone, Debug, PartialEq)]
pub struct Announce {
    pub version: u32,
    pub port: u16,
    pub nick: String,
    pub world: String,
}

/// Одна строка без управляющих символов, не длиннее `max` символов.
fn one_line(s: &str, max: usize) -> String {
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    s.trim().chars().take(max).collect()
}

pub fn encode(a: &Announce) -> Vec<u8> {
    let text = format!("{MAGIC}\n{}\n{}\n{}\n{}", a.version, a.port, one_line(&a.nick, wire::MAX_NICK), one_line(&a.world, MAX_WORLD));
    let mut out = text.into_bytes();
    // На случай длинных многобайтовых символов — не больше пакета (обрезка по границе символа).
    if out.len() > MAX_PACKET {
        let mut cut = MAX_PACKET;
        while std::str::from_utf8(&out[..cut]).is_err() {
            cut -= 1;
        }
        out.truncate(cut);
    }
    out
}

/// Разбор объявления. Мусор, чужие пакеты, порт 0 — `None`.
pub fn parse(bytes: &[u8]) -> Option<Announce> {
    if bytes.len() > MAX_PACKET {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text.split('\n');
    if lines.next()? != MAGIC {
        return None;
    }
    let version = lines.next()?.trim().parse().ok()?;
    let port: u16 = lines.next()?.trim().parse().ok()?;
    let nick = wire::clean_nick(lines.next()?);
    let world = one_line(lines.next()?, MAX_WORLD);
    if port == 0 || lines.next().is_some() {
        return None;
    }
    Some(Announce { version, port, nick, world })
}

/// Обновить список по пакету от `from`. `local` — адреса этого компьютера (сводятся к 127.0.0.1).
fn note(found: &mut Vec<LanWorld>, a: Announce, from: IpAddr, local: &[IpAddr], now: f64) {
    let ip = if from.is_loopback() || local.contains(&from) { IpAddr::V4(Ipv4Addr::LOCALHOST) } else { from };
    let addr = SocketAddr::new(ip, a.port).to_string();
    let entry = LanWorld { addr, nick: a.nick, world: a.world, version_ok: a.version == wire::VERSION, seen: now };
    match found.iter_mut().find(|w| w.addr == entry.addr) {
        Some(w) => *w = entry,
        None => found.push(entry),
    }
}

/// Куда объявлять: общий широковещательный, x.y.z.255 своих сетей, этот компьютер.
fn targets() -> Vec<SocketAddr> {
    let mut out = vec![SocketAddr::from((Ipv4Addr::BROADCAST, DISCOVERY_PORT))];
    for ip in super::lan_addresses() {
        if let IpAddr::V4(v4) = ip {
            let [a, b, c, _] = v4.octets();
            out.push(SocketAddr::from((Ipv4Addr::new(a, b, c, 255), DISCOVERY_PORT)));
        }
    }
    out.push(SocketAddr::from((Ipv4Addr::LOCALHOST, DISCOVERY_PORT)));
    out.dedup();
    out
}

/// Сокет поиска. Ошибка — словами для игрока.
pub fn open_listener(port: u16) -> Result<UdpSocket, String> {
    let sock = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)).map_err(|e| {
        if e.kind() == io::ErrorKind::AddrInUse {
            format!("Порт поиска {port} занят: наверное, поиск уже открыт в другом окне игры")
        } else {
            format!("Не удалось начать поиск миров: {e}")
        }
    })?;
    sock.set_nonblocking(true).map_err(|e| format!("Не удалось начать поиск миров: {e}"))?;
    Ok(sock)
}

/// Все пакеты, что уже пришли (не ждёт).
fn drain(sock: &UdpSocket) -> Vec<(Announce, IpAddr)> {
    let mut out = Vec::new();
    let mut buf = [0u8; MAX_PACKET + 1];
    for _ in 0..READS_PER_FRAME {
        match sock.recv_from(&mut buf) {
            Ok((n, from)) => {
                if let Some(a) = parse(&buf[..n]) {
                    out.push((a, from.ip()));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
            // Слишком большой пакет, сброс от ICMP и прочее — пропустить.
            Err(_) => continue,
        }
    }
    out
}

pub struct DiscoveryPlugin;

impl Plugin for DiscoveryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LanWorlds>().add_systems(Update, (announce, listen));
    }
}

#[derive(Default)]
struct Announcer {
    sock: Option<UdpSocket>,
    targets: Vec<SocketAddr>,
    nick: String,
    next: f64,
}

/// Хост: объявление раз в секунду. Не хост — сокет закрыт.
fn announce(net: Res<Net>, slot: Res<Slot>, time: Res<Time<Real>>, mut st: Local<Announcer>) {
    let Status::Hosting { port } = net.status else {
        st.sock = None;
        return;
    };
    let now = time.elapsed_secs_f64();
    if st.sock.is_none() {
        let Ok(sock) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else {
            return;
        };
        let _ = sock.set_broadcast(true);
        let _ = sock.set_nonblocking(true);
        st.sock = Some(sock);
        st.targets = targets();
        st.nick = super::my_nick();
        st.next = now;
    }
    if now < st.next {
        return;
    }
    st.next = now + ANNOUNCE_EVERY;
    let world = slot.0.as_ref().map(|m| m.name.clone()).unwrap_or_default();
    let packet = encode(&Announce { version: wire::VERSION, port, nick: st.nick.clone(), world });
    if let Some(sock) = &st.sock {
        for t in &st.targets {
            // Нет сети или адрес недоступен — не страшно, через секунду ещё раз.
            let _ = sock.send_to(&packet, t);
        }
    }
}

#[derive(Default)]
struct Listener {
    sock: Option<UdpSocket>,
    /// Адреса этого компьютера.
    local: Vec<IpAddr>,
    /// Ошибка открытия уже показана — не пытаться каждый кадр, только раз в 2 с.
    retry_at: f64,
}

fn listen(mut lan: ResMut<LanWorlds>, time: Res<Time<Real>>, mut st: Local<Listener>) {
    let now = time.elapsed_secs_f64();
    if !lan.listening {
        if st.sock.take().is_some() || !lan.found.is_empty() || lan.error.is_some() {
            lan.found.clear();
            lan.error = None;
        }
        st.retry_at = 0.0;
        return;
    }
    if st.sock.is_none() {
        if now < st.retry_at {
            return;
        }
        match open_listener(DISCOVERY_PORT) {
            Ok(s) => {
                st.sock = Some(s);
                st.local = super::lan_addresses();
                lan.error = None;
            }
            Err(e) => {
                st.retry_at = now + 2.0;
                if lan.error.as_ref() != Some(&e) {
                    lan.error = Some(e);
                }
                return;
            }
        }
    }
    let Some(sock) = &st.sock else {
        return;
    };
    let got = drain(sock);
    let stale = lan.found.iter().any(|w| now - w.seen > FORGET_AFTER);
    if got.is_empty() && !stale {
        // Без изменений — не трогать ресурс (меню может смотреть `is_changed`).
        return;
    }
    let local = st.local.clone();
    for (a, from) in got {
        note(&mut lan.found, a, from, &local, now);
    }
    lan.found.retain(|w| now - w.seen <= FORGET_AFTER);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn sample() -> Announce {
        Announce { version: wire::VERSION, port: 47_310, nick: "Сергей".into(), world: "Мой мир".into() }
    }

    #[test]
    fn announce_round_trip() {
        assert_eq!(parse(&encode(&sample())), Some(sample()));
        // Управляющие символы и длинное название не ломают разбор.
        let odd = Announce { version: 99, port: 1, nick: "a\nb".into(), world: "x\n".repeat(400) };
        let back = parse(&encode(&odd)).unwrap();
        assert_eq!((back.version, back.port, back.nick.as_str()), (99, 1, "a b"));
        assert!(back.world.chars().count() <= MAX_WORLD);
    }

    #[test]
    fn garbage_is_ignored() {
        for junk in [&b""[..], b"DREAMORE", b"hello\n1\n2\n3\n4", b"DREAMORE\nx\n47310\na\nb", b"DREAMORE\n1\n0\na\nb", b"DREAMORE\n1\n70000\na\nb", b"DREAMORE\n1\n5\na\nb\nc", &[0xff, 0xfe, 0x00]] {
            assert_eq!(parse(junk), None, "{junk:?}");
        }
        assert_eq!(parse(&vec![b'a'; MAX_PACKET + 1]), None);
    }

    #[test]
    fn list_keeps_one_entry_per_host() {
        let me: IpAddr = "192.168.1.5".parse().unwrap();
        let mut found = Vec::new();
        note(&mut found, sample(), me, &[me], 1.0);
        note(&mut found, sample(), "127.0.0.1".parse().unwrap(), &[me], 1.5);
        note(&mut found, Announce { version: 0, ..sample() }, "192.168.1.9".parse().unwrap(), &[me], 2.0);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].addr, "127.0.0.1:47310");
        assert_eq!(found[0].seen, 1.5);
        assert_eq!(found[1].addr, "192.168.1.9:47310");
        assert!(found[0].version_ok && !found[1].version_ok);
    }

    #[test]
    fn loopback_announce_is_received() {
        // Слушатель на свободном порту, объявление на 127.0.0.1 — как два окна на одном компьютере.
        let rx = open_listener(0).unwrap();
        let port = rx.local_addr().unwrap().port();
        let tx = UdpSocket::bind("127.0.0.1:0").unwrap();
        tx.send_to(b"garbage", ("127.0.0.1", port)).unwrap();
        tx.send_to(&encode(&sample()), ("127.0.0.1", port)).unwrap();
        let end = Instant::now() + Duration::from_secs(3);
        let mut got = Vec::new();
        while got.is_empty() && Instant::now() < end {
            got = drain(&rx);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(got.len(), 1, "мусор пропущен, объявление пришло");
        let mut found = Vec::new();
        let (a, from) = got.remove(0);
        note(&mut found, a, from, &[], 0.0);
        assert_eq!(found[0].addr, "127.0.0.1:47310");
        assert_eq!(found[0].nick, "Сергей");
    }

    #[test]
    fn busy_port_is_explained() {
        let a = open_listener(0).unwrap();
        let port = a.local_addr().unwrap().port();
        let err = open_listener(port).unwrap_err();
        assert!(err.contains("занят"), "{err}");
    }
}
