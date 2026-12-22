//! Самопроверка: открывает локальную страницу и сверяет, что видит сайт, с профилем.

use crate::{
    browser::{Browser, Options},
    geo::{distance, Point},
    profile::Profile,
    track::Fix,
};
use anyhow::Result;
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    thread,
    time::Duration,
};

pub const PAGE: &str = include_str!("check.html");
pub const SW: &str = r#"onmessage = e => { const o = Intl.DateTimeFormat().resolvedOptions();
e.source.postMessage({ tz: o.timeZone, locale: o.locale, languages: [...navigator.languages],
winter: new Date(2026,0,15).getTimezoneOffset(), summer: new Date(2026,6,15).getTimezoneOffset() }); };
onactivate = e => e.waitUntil(clients.claim());"#;

pub struct Line {
    pub ok: Option<bool>,
    pub name: String,
    pub detail: String,
}

fn serve() -> Result<u16> {
    let l = TcpListener::bind("127.0.0.1:0")?;
    let port = l.local_addr()?.port();
    thread::spawn(move || {
        for s in l.incoming().flatten() {
            thread::spawn(move || {
                let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
                let mut lines = BufReader::new(&s).lines().map_while(|l| l.ok());
                let first = lines.next().unwrap_or_default();
                let mut lang = String::new();
                for h in lines.take_while(|h| !h.is_empty()) {
                    if let Some((k, v)) = h.split_once(':') {
                        if k.eq_ignore_ascii_case("accept-language") {
                            lang = v.trim().to_string();
                        }
                    }
                }
                let (mime, body) = match first.split(' ').nth(1).unwrap_or("/") {
                    "/lang" => ("text/plain", lang.as_str()),
                    "/sw.js" => ("text/javascript", SW),
                    _ => ("text/html; charset=utf-8", PAGE),
                };
                let _ = write!(
                    &s,
                    "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    Ok(port)
}

pub fn run(opt: &Options, profile: &Profile, fix: Fix, with_ip: bool, shot: Option<(&str, &std::path::Path)>) -> Result<Vec<Line>> {
    let port = serve()?;
    let mut b = Browser::launch(opt, profile, fix)?;
    b.navigate(&format!("http://127.0.0.1:{port}/"))?;
    let mut ready = false;
    for _ in 0..50 {
        b.pump(Duration::from_millis(100))?;
        if b.eval("typeof collect === 'function' && document.readyState === 'complete'")? == true {
            ready = true;
            break;
        }
    }
    anyhow::ensure!(ready, "страница проверки не загрузилась");
    let r = b.eval(&format!("collect({with_ip})"))?;
    let lines = compare(&r, profile, fix);
    if let Some((url, file)) = shot {
        use anyhow::Context;
        b.navigate(url)?;
        b.pump(Duration::from_secs(5))?;
        let s = b.page().context("нет вкладки")?;
        let r = b.call("Page.captureScreenshot", serde_json::json!({"format": "png"}), Some(&s))?;
        std::fs::write(file, base64(r["data"].as_str().unwrap_or("")))?;
    }
    b.close();
    Ok(lines)
}

fn compare(r: &Value, p: &Profile, fix: Fix) -> Vec<Line> {
    let mut out = vec![];
    let mut add = |ok: Option<bool>, name: &str, detail: String| out.push(Line { ok, name: name.into(), detail });
    let main = &r["region"];

    for (name, g) in [
        ("Координаты: страница", &r["geo"]),
        ("Координаты: фрейм", &r["same"]["geo"]),
        ("Координаты: чужой фрейм", &r["cross"]["geo"]),
    ] {
        match (g["lat"].as_f64(), g["lon"].as_f64()) {
            (Some(lat), Some(lon)) => {
                let d = distance(Point { lat, lon }, fix.point);
                add(Some(d < 1.0), name, format!("{lat:.6}, {lon:.6}, расхождение {d:.1} м"));
            }
            _ => add(Some(false), name, format!("нет данных: {}", g["error"])),
        }
    }
    for (name, v) in [
        ("страница", main),
        ("фрейм", &r["same"]["region"]),
        ("чужой фрейм", &r["cross"]["region"]),
        ("worker", &r["worker"]),
        ("service worker", &r["service"]),
    ] {
        let tz = v["tz"].as_str().unwrap_or("нет данных");
        // Смещения сверяем с основной страницей: Date и Intl обязаны совпадать во всех контекстах.
        let same = v["winter"] == main["winter"] && v["summer"] == main["summer"];
        add(
            Some(same_zone(tz, &p.timezone) && same),
            &format!("Часовой пояс: {name}"),
            format!("{tz}, смещение зимой {} мин, летом {} мин", v["winter"], v["summer"]),
        );
        let langs: Vec<&str> = v["languages"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        let locale = v["locale"].as_str().unwrap_or("нет данных");
        let short = |s: &str| s.split('-').next().unwrap_or("").to_string();
        add(
            Some(langs.first() == Some(&p.locale()) && short(locale) == short(p.locale())),
            &format!("Язык: {name}"),
            format!("{} / Intl {locale}", langs.join(",")),
        );
    }
    let header = r["header"].as_str().unwrap_or("");
    add(Some(header.starts_with(p.locale())), "Заголовок Accept-Language", header.to_string());

    if let Some(ip) = r.get("ip") {
        match ip["country"].as_str() {
            Some(cc) => {
                let ok = (!p.country_code.is_empty()).then_some(cc == p.country_code);
                add(ok, "Страна по IP", format!("{cc}, {} ({})", ip["city"].as_str().unwrap_or("?"), ip["org"].as_str().unwrap_or("?")));
            }
            None => add(Some(false), "Страна по IP", format!("не удалось узнать: {}", ip["error"])),
        }
    }
    add(None, "Признак автоматизации", format!("navigator.webdriver = {}", r["webdriver"]));
    out
}

/// Переименованные зоны (Kiev/Kyiv, Calcutta/Kolkata) Chrome возвращает под старым именем.
fn same_zone(a: &str, b: &str) -> bool {
    let canon = |s: &str| match s {
        "Europe/Kyiv" => "Europe/Kiev".to_string(),
        "Asia/Kolkata" => "Asia/Calcutta".into(),
        "Asia/Ho_Chi_Minh" => "Asia/Saigon".into(),
        "Asia/Kathmandu" => "Asia/Katmandu".into(),
        "Asia/Yangon" => "Asia/Rangoon".into(),
        "America/Argentina/Buenos_Aires" => "America/Buenos_Aires".into(),
        _ => s.to_string(),
    };
    canon(a) == canon(b)
}

fn base64(s: &str) -> Vec<u8> {
    let (mut out, mut acc, mut bits) = (vec![], 0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_decodes() {
        assert_eq!(super::base64("aGVsbG8gZ2Vv"), b"hello geo");
        assert_eq!(super::base64("aGk="), b"hi");
    }
}
