//! Игра через интернет с туннелем playit.gg.
//!
//! Что есть у playit на самом деле (проверено по исходникам агента 2.1.0, github.com/playit-cloud/playit-agent):
//! - Установщик MSI кладёт программы в `%ProgramFiles%\playit_gg\bin` (`playit-gui.exe` — окно, на него
//!   ведёт ярлык «Playit.gg»; `playit.exe` — консольная версия; `playitd.exe` — служба Windows `playitd`;
//!   `playitd-tray.exe` — значок в трее) и добавляет эту папку в PATH. Старые версии ставили только
//!   `playit.exe` туда же. Есть и переносной `playit-windows-x86_64.exe` без установки.
//! - Адрес туннеля показывают окно агента и панель на сайте playit.gg. У службы 2.x есть локальный канал
//!   `\\.\pipe\playitd-system` (JSON по строкам, со своей версией протокола), но он не документирован
//!   для чужих программ, поэтому адрес здесь НЕ читается автоматически: хост вписывает его сам.
//!
//! Что делает модуль (для меню):
//! - `find_agent`, `agent_running` (tasklist без окна; медленно — в меню звать `agent_running_cached`),
//!   `launch_agent` (окно агента со ссылкой входа), `open_download_page`.
//! - `load_address` / `save_address`: адрес туннеля в `<save::root()>/playit.txt`.
//! - Проверка туннеля: меню пишет сообщение `ProbePlayit(адрес)`, результат — в ресурсе `PlayitCheck`.
//!   Работает только пока мир открыт для сети (иначе `Fail("Сначала открой мир")`); адрес при этом
//!   сохраняется в `playit.txt`. Поток соединяется с публичным адресом (до `PROBE_TIMEOUT` на соединение
//!   и столько же на ответ) и шлёт `Msg::Probe { nonce }`. Хост в `host_msg` отвечает через
//!   `answer_probe`: запоминает число, шлёт `ProbeOk` и закрывает соединение. «Ok» только если ответ
//!   пришёл с тем же числом И это число услышал именно наш сервер — значит, туннель ведёт в этот мир.
//!   Сеть закрыта — состояние сбрасывается в `Idle`.

// Функции агента и адреса зовёт меню; пока оно их не подключило, они «не используются».

use super::transport::Server;
use super::wire::{self, Msg};
use super::{Net, Status};
use crate::save;
use bevy::prelude::*;
use std::collections::VecDeque;
use std::io::{self, BufReader, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const DOWNLOAD_URL: &str = "https://playit.gg/download";
/// Сколько ждать соединения и потом ответа.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(6);
/// Окно без консоли для служебных программ (tasklist).
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Консольному агенту — своё окно (у игры в релизе консоли нет).
#[cfg(windows)]
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

/// Имена программ агента (в нижнем регистре), по которым видно, что он запущен.
const AGENT_PROCESSES: [&str; 5] = ["playit.exe", "playit-gui.exe", "playitd.exe", "playitd-tray.exe", "playit-windows-x86_64.exe"];

// ---------- Агент ----------

/// Где искать установленный агент: папки установщика, потом PATH.
fn candidates() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        if let Some(p) = std::env::var_os(var) {
            dirs.push(PathBuf::from(p).join("playit_gg").join("bin"));
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    let mut out = Vec::new();
    // Сначала окно (2.x), потом консольная версия.
    for name in ["playit-gui.exe", "playit.exe"] {
        for d in &dirs {
            out.push(d.join(name));
        }
    }
    out
}

/// Путь к агенту playit, если он установлен (или лежит в PATH).
pub fn find_agent() -> Option<PathBuf> {
    candidates().into_iter().find(|p| p.is_file())
}

/// Запущен ли агент (окно, консоль или служба). Спрашивает tasklist — десятки-сотни мс, не каждый кадр.
pub fn agent_running() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let out = Command::new("tasklist").args(["/FO", "CSV", "/NH"]).creation_flags(CREATE_NO_WINDOW).output();
        out.is_ok_and(|o| running_in(&String::from_utf8_lossy(&o.stdout)))
    }
    #[cfg(not(windows))]
    {
        Command::new("pgrep").arg("playit").output().is_ok_and(|o| o.status.success())
    }
}

/// Есть ли агент в выводе `tasklist /FO CSV /NH` (первое поле — имя программы в кавычках).
fn running_in(tasklist: &str) -> bool {
    tasklist.lines().any(|l| {
        let name = l.trim().trim_start_matches('"').split('"').next().unwrap_or("").to_lowercase();
        AGENT_PROCESSES.contains(&name.as_str())
    })
}

/// То же, но без ожидания: последний известный ответ, проверка обновляется в фоне раз в 2 с.
/// Можно звать каждый кадр.
pub fn agent_running_cached() -> bool {
    struct Cache {
        running: bool,
        checked: Option<Instant>,
        busy: bool,
    }
    static CACHE: Mutex<Cache> = Mutex::new(Cache { running: false, checked: None, busy: false });
    let mut c = CACHE.lock().unwrap();
    let due = c.checked.is_none_or(|t| t.elapsed() > Duration::from_secs(2));
    if due && !c.busy {
        c.busy = true;
        let spawned = std::thread::Builder::new().name("playit-tasklist".into()).spawn(|| {
            let running = agent_running();
            let mut c = CACHE.lock().unwrap();
            c.running = running;
            c.checked = Some(Instant::now());
            c.busy = false;
        });
        if spawned.is_err() {
            c.busy = false;
        }
    }
    c.running
}

/// Запустить установленный агент. Он сам покажет окно (при первом запуске — со ссылкой для входа).
pub fn launch_agent() -> Result<(), String> {
    let exe = find_agent().ok_or_else(|| "Программа playit не найдена. Нажми «Скачать playit», установи её и попробуй снова.".to_string())?;
    spawn_agent(&exe).map_err(|e| format!("Не удалось запустить playit: {e}"))
}

fn spawn_agent(exe: &Path) -> io::Result<()> {
    let mut cmd = Command::new(exe);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let console = exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("playit.exe"));
        if console {
            cmd.creation_flags(CREATE_NEW_CONSOLE);
        }
    }
    cmd.spawn().map(|_| ())
}

/// Открыть страницу загрузки playit в браузере по умолчанию.
pub fn open_download_page() {
    #[cfg(windows)]
    let res = Command::new("explorer").arg(DOWNLOAD_URL).spawn();
    #[cfg(target_os = "macos")]
    let res = Command::new("open").arg(DOWNLOAD_URL).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let res = Command::new("xdg-open").arg(DOWNLOAD_URL).spawn();
    if let Err(e) = res {
        warn!("playit: не открылась страница загрузки: {e}");
    }
}

// ---------- Адрес туннеля ----------

fn address_file() -> PathBuf {
    save::root().join("playit.txt")
}

/// Сохранённый адрес туннеля (пусто — ещё не вписан).
pub fn load_address() -> String {
    load_from(&address_file())
}

pub fn save_address(addr: &str) {
    if let Err(e) = save_to(&address_file(), addr) {
        warn!("playit: не сохранился адрес: {e}");
    }
}

fn load_from(path: &Path) -> String {
    std::fs::read_to_string(path).ok().and_then(|s| s.lines().next().map(|l| l.trim().to_string())).unwrap_or_default()
}

fn save_to(path: &Path, addr: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, addr.trim())
}

// ---------- Проверка туннеля ----------

#[derive(Clone, Debug, PartialEq, Default)]
pub enum ProbeState {
    #[default]
    Idle,
    Checking,
    /// Туннель доводит до этого мира.
    Ok,
    /// Не дошло; причина для игрока.
    Fail(String),
}

/// Результат проверки туннеля для меню.
#[derive(Resource, Default)]
pub struct PlayitCheck {
    pub state: ProbeState,
    /// Какой адрес проверялся последним.
    pub address: String,
}

/// Проверить туннель: меню пишет `ProbePlayit(адрес)`.
#[derive(Message, Clone, Debug)]
pub struct ProbePlayit(pub String);

/// Числа проверок, которые услышал наш сервер (последние несколько).
static HEARD: Mutex<VecDeque<u64>> = Mutex::new(VecDeque::new());

/// Хост: ответ на `Msg::Probe` от нового соединения. Игроком не считается, в чат ничего не пишется.
pub fn answer_probe(server: &Server, id: u32, nonce: u64) {
    {
        let mut heard = HEARD.lock().unwrap();
        heard.push_back(nonce);
        while heard.len() > 16 {
            heard.pop_front();
        }
    }
    server.send(id, &Msg::ProbeOk { nonce });
    server.kick(id);
}

fn heard_by_us(nonce: u64) -> bool {
    HEARD.lock().unwrap().contains(&nonce)
}

fn new_nonce() -> u64 {
    static SALT: OnceLock<u64> = OnceLock::new();
    let salt = *SALT.get_or_init(|| u64::from(std::process::id()).rotate_left(32));
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    // Перемешать (splitmix64), чтобы числа не шли подряд.
    let mut z = t ^ salt;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Адрес этого компьютера или локальной сети — это не туннель.
fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified(),
    }
}

/// Проверка туннеля целиком (блокирует до ~2×`timeout`). `port` — порт, на котором открыт мир
/// (для подсказки). `allow_local` — для тестов на 127.0.0.1.
pub fn probe(addr: &str, port: u16, timeout: Duration, allow_local: bool) -> Result<(), String> {
    let addr = addr.trim();
    if addr.is_empty() {
        return Err("Впиши адрес туннеля из окна playit или с сайта playit.gg".into());
    }
    let full = super::srv::resolve(addr);
    let addrs: Vec<SocketAddr> = full
        .to_socket_addrs()
        .map_err(|_| "Адрес не найден. Проверь, что он скопирован из playit целиком (например abc.gl.joinmc.link или x.ply.gg:12345)".to_string())?
        .collect();
    if addrs.is_empty() {
        return Err("Адрес не найден. Проверь, что он скопирован из playit целиком".into());
    }
    if !allow_local && addrs.iter().all(|a| is_local(a.ip())) {
        return Err("Это адрес этого компьютера или локальной сети, а не туннеля. Впиши адрес, который показывает playit".into());
    }
    let unreachable = format!("Туннель не отвечает: агент playit не запущен или туннель не создан для TCP-порта {port}");
    let mut sock = None;
    let mut last: Option<io::Error> = None;
    for a in &addrs {
        match TcpStream::connect_timeout(a, timeout) {
            Ok(s) => {
                sock = Some(s);
                break;
            }
            Err(e) => last = Some(e),
        }
    }
    let mut sock = match (sock, last) {
        (Some(s), _) => s,
        (None, Some(e)) if e.kind() == io::ErrorKind::ConnectionRefused => {
            return Err(format!("По адресу никто не ждёт соединения: туннель playit выключен или настроен не на порт {port}"));
        }
        (None, _) => return Err(unreachable),
    };
    let nonce = new_nonce();
    let _ = sock.set_read_timeout(Some(timeout));
    let _ = sock.set_write_timeout(Some(timeout));
    let wrong_port = format!("Туннель есть, но до игры не доводит: в playit укажи локальный порт {port} (TCP) и проверь, что агент запущен");
    sock.write_all(&wire::encode(&Msg::Probe { nonce })).map_err(|_| wrong_port.clone())?;
    match wire::read_msg(&mut BufReader::new(&sock)) {
        Ok(Msg::ProbeOk { nonce: n }) if n == nonce && heard_by_us(nonce) => Ok(()),
        Ok(Msg::ProbeOk { .. }) => Err("Ответил другой мир Dreamore, а не этот: туннель ведёт на другой компьютер".into()),
        Ok(_) => Err("Ответила другая версия Dreamore: проверь, что у вас одна версия игры".into()),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => Err(format!("По адресу отвечает не Dreamore: туннель ведёт на другую программу, а нужен порт {port}")),
        Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
            Err(format!("Туннель принял соединение, но игра не ответила: агент playit не запущен или туннель ведёт не на порт {port}"))
        }
        Err(_) => Err(wrong_port),
    }
}

pub struct PlayitPlugin;

impl Plugin for PlayitPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlayitCheck>().add_message::<ProbePlayit>().add_systems(Update, run_probe);
    }
}

/// Идущая проверка: ответ потока.
#[derive(Default)]
struct Task(Option<Mutex<Receiver<Result<(), String>>>>);

fn run_probe(mut asks: MessageReader<ProbePlayit>, net: Res<Net>, mut check: ResMut<PlayitCheck>, mut task: Local<Task>) {
    let hosting = match net.status {
        Status::Hosting { port } => Some(port),
        _ => None,
    };
    if let Some(ProbePlayit(addr)) = asks.read().last() {
        let addr = addr.trim().to_string();
        save_address(&addr);
        check.address = addr.clone();
        task.0 = None;
        match hosting {
            None => check.state = ProbeState::Fail("Сначала открой мир".into()),
            Some(port) => {
                let (tx, rx) = mpsc::channel();
                let spawned = std::thread::Builder::new().name("playit-probe".into()).spawn(move || {
                    let _ = tx.send(probe(&addr, port, PROBE_TIMEOUT, false));
                });
                check.state = match spawned {
                    Ok(_) => {
                        task.0 = Some(Mutex::new(rx));
                        ProbeState::Checking
                    }
                    Err(e) => ProbeState::Fail(format!("Не удалось начать проверку: {e}")),
                };
            }
        }
        return;
    }
    // Мир закрыт для сети — прошлый результат больше не правда.
    if hosting.is_none() {
        task.0 = None;
        if matches!(check.state, ProbeState::Ok | ProbeState::Checking) {
            check.state = ProbeState::Idle;
        }
        return;
    }
    let done = task.0.as_ref().and_then(|rx| rx.lock().unwrap().try_recv().ok());
    if let Some(res) = done {
        task.0 = None;
        check.state = match res {
            Ok(()) => ProbeState::Ok,
            Err(e) => ProbeState::Fail(e),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::transport::Event;
    use std::net::TcpListener;
    use std::thread;

    /// Сервер, который отвечает на проверки, как `host_msg` (в своём потоке).
    fn probe_host() -> (u16, std::sync::Arc<std::sync::atomic::AtomicBool>) {
        let server = Server::start("127.0.0.1", 0).unwrap();
        let port = server.port;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let s2 = stop.clone();
        thread::spawn(move || {
            while !s2.load(std::sync::atomic::Ordering::Relaxed) {
                for e in server.poll() {
                    if let Event::Msg(id, Msg::Probe { nonce }) = e {
                        answer_probe(&server, id, nonce);
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
        });
        (port, stop)
    }

    #[test]
    fn probe_reaches_our_server() {
        let (port, stop) = probe_host();
        let res = probe(&format!("127.0.0.1:{port}"), port, Duration::from_secs(3), true);
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(res, Ok(()));
    }

    #[test]
    fn local_address_is_not_a_tunnel() {
        let err = probe("127.0.0.1:47310", 47310, Duration::from_secs(1), false).unwrap_err();
        assert!(err.contains("не туннеля"), "{err}");
        assert!(probe("  ", 47310, Duration::from_secs(1), true).unwrap_err().contains("Впиши"));
    }

    #[test]
    fn probe_errors_are_explained() {
        // Никто не слушает.
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let err = probe(&format!("127.0.0.1:{port}"), 47310, Duration::from_secs(2), true).unwrap_err();
        assert!(err.contains("никто не ждёт") || err.contains("не отвечает"), "{err}");

        // Слушает не Dreamore: отвечает мусором.
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        thread::spawn(move || {
            if let Ok((mut s, _)) = l.accept() {
                // Сначала дочитать проверку: закрытие с непрочитанным даёт сброс вместо ответа.
                let _ = wire::read_msg(&mut BufReader::new(s.try_clone().unwrap()));
                let _ = s.write_all(b"\x05\x00\x00\x00hello");
                thread::sleep(Duration::from_millis(300));
            }
        });
        let err = probe(&format!("127.0.0.1:{port}"), 47310, Duration::from_secs(2), true).unwrap_err();
        assert!(err.contains("не Dreamore"), "{err}");

        // Принимает и молчит (туннель есть, агент не доводит).
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        thread::spawn(move || {
            let held = l.accept();
            thread::sleep(Duration::from_secs(3));
            drop(held);
        });
        let err = probe(&format!("127.0.0.1:{port}"), 47310, Duration::from_millis(500), true).unwrap_err();
        assert!(err.contains("не ответила"), "{err}");

        // Принимает и сразу закрывает (как playit без запущенной игры).
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        thread::spawn(move || drop(l.accept()));
        let err = probe(&format!("127.0.0.1:{port}"), 47310, Duration::from_secs(2), true).unwrap_err();
        assert!(err.contains("не доводит"), "{err}");

        // Отвечает чужой ProbeOk (другой сервер, число не наше).
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        thread::spawn(move || {
            if let Ok((mut s, _)) = l.accept() {
                let mut r = BufReader::new(s.try_clone().unwrap());
                if let Ok(Msg::Probe { nonce }) = wire::read_msg(&mut r) {
                    let _ = s.write_all(&wire::encode(&Msg::ProbeOk { nonce }));
                }
            }
        });
        let err = probe(&format!("127.0.0.1:{port}"), 47310, Duration::from_secs(2), true).unwrap_err();
        assert!(err.contains("другой мир"), "{err}");
    }

    #[test]
    fn tasklist_output_is_parsed() {
        let out = "\"System Idle Process\",\"0\",\"Services\",\"0\",\"8 K\"\r\n\"playitd.exe\",\"4242\",\"Services\",\"0\",\"9 000 K\"\r\n";
        assert!(running_in(out));
        assert!(running_in("\"Playit-GUI.exe\",\"1\""));
        assert!(!running_in("\"dreamore.exe\",\"1\"\r\n\"notplayit.exe\",\"2\""));
    }

    #[test]
    fn address_file_round_trip() {
        let dir = std::env::temp_dir().join(format!("dreamore-playit-{}", std::process::id()));
        let path = dir.join("sub").join("playit.txt");
        assert_eq!(load_from(&path), "", "файла ещё нет");
        save_to(&path, "  abc.gl.joinmc.link \n").unwrap();
        let got = load_from(&path);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(got, "abc.gl.joinmc.link");
    }
}
