//! Адреса без порта из Minecraft-туннелей playit (`xxx.gl.joinmc.link`): настоящий адрес и порт
//! лежат в DNS-записи SRV `_minecraft._tcp.<имя>`, как их ищет сам Minecraft.
//! Запрос через системный `dnsapi.dll`, без сторонних библиотек.

use super::wire;
use std::net::IpAddr;

/// Адрес для соединения: с портом — как есть; имя без порта — сначала SRV, иначе порт по умолчанию.
/// Блокирует на время DNS-запроса: звать только из фонового потока.
pub fn resolve(addr: &str) -> String {
    let a = clean(addr);
    let full = wire::with_port(a);
    if full.len() == a.len() || !a.contains('.') || a.parse::<IpAddr>().is_ok() {
        return full;
    }
    match lookup(&format!("_minecraft._tcp.{a}")) {
        Some((host, port)) => format!("{host}:{port}"),
        None => full,
    }
}

/// Адрес, как его вставили из сайта playit: без `tcp://` и подобного спереди и `/` в конце.
pub fn clean(addr: &str) -> &str {
    let a = addr.trim();
    let a = a.split_once("://").map_or(a, |(_, rest)| rest);
    a.trim_end_matches('/').trim()
}

#[cfg(windows)]
fn lookup(name: &str) -> Option<(String, u16)> {
    use std::ffi::c_void;

    #[repr(C)]
    struct SrvData {
        target: *const u16,
        priority: u16,
        weight: u16,
        port: u16,
        _pad: u16,
    }
    #[repr(C)]
    struct Record {
        next: *mut Record,
        name: *const u16,
        kind: u16,
        _len: u16,
        _flags: u32,
        _ttl: u32,
        _reserved: u32,
        data: SrvData,
    }
    #[link(name = "dnsapi")]
    unsafe extern "system" {
        fn DnsQuery_W(name: *const u16, kind: u16, options: u32, extra: *mut c_void, out: *mut *mut Record, reserved: *mut c_void) -> i32;
        fn DnsRecordListFree(list: *mut Record, free_type: i32);
    }
    const DNS_TYPE_SRV: u16 = 33;
    const DNS_FREE_RECORD_LIST: i32 = 1;

    fn wide_to_string(p: *const u16) -> String {
        if p.is_null() {
            return String::new();
        }
        let mut n = 0;
        // SAFETY: строка от dnsapi заканчивается нулём.
        unsafe {
            while *p.add(n) != 0 {
                n += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
        }
    }

    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut list: *mut Record = std::ptr::null_mut();
    // SAFETY: имя с нулём в конце, список освобождается ниже тем же API.
    let status = unsafe { DnsQuery_W(wide.as_ptr(), DNS_TYPE_SRV, 0, std::ptr::null_mut(), &mut list, std::ptr::null_mut()) };
    if status != 0 || list.is_null() {
        return None;
    }
    let mut best: Option<(u16, String, u16)> = None;
    let mut r = list;
    while !r.is_null() {
        // SAFETY: r — элемент списка, который вернул DnsQuery_W.
        let rec = unsafe { &*r };
        if rec.kind == DNS_TYPE_SRV && rec.data.port != 0 {
            let host = wide_to_string(rec.data.target).trim_end_matches('.').to_string();
            if !host.is_empty() && best.as_ref().is_none_or(|b| rec.data.priority < b.0) {
                best = Some((rec.data.priority, host, rec.data.port));
            }
        }
        r = rec.next;
    }
    // SAFETY: список получен от DnsQuery_W и больше не используется.
    unsafe { DnsRecordListFree(list, DNS_FREE_RECORD_LIST) };
    best.map(|(_, h, p)| (h, p))
}

#[cfg(not(windows))]
fn lookup(_name: &str) -> Option<(String, u16)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_port_ip_and_lan_names() {
        assert_eq!(resolve(" x.ply.gg:12345 "), "x.ply.gg:12345");
        assert_eq!(resolve("192.168.1.5"), format!("192.168.1.5:{}", wire::DEFAULT_PORT));
        assert_eq!(resolve("DESKTOP-PC"), format!("DESKTOP-PC:{}", wire::DEFAULT_PORT));
        assert_eq!(resolve("[::1]:5000"), "[::1]:5000");
    }

    #[test]
    fn pasted_scheme_and_slash_are_dropped() {
        assert_eq!(resolve("tcp://x.ply.gg:12345/"), "x.ply.gg:12345");
        assert_eq!(resolve(" minecraft://192.168.1.5 "), format!("192.168.1.5:{}", wire::DEFAULT_PORT));
    }

    #[test]
    fn no_srv_falls_back_to_default_port() {
        assert_eq!(resolve("nothing.invalid"), format!("nothing.invalid:{}", wire::DEFAULT_PORT));
    }

    /// Настоящий DNS: `cargo test srv_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn srv_live() {
        // Любая публичная SRV-запись.
        let r = lookup("_xmpp-server._tcp.jabber.org");
        println!("{r:?}");
        assert!(r.is_some());
    }
}
