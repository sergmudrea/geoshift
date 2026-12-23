//! A small web server for the panel: one thread per connection, one request per connection.
//! tiny_http was replaced because its thread pool sometimes left a request waiting for a busy thread.
//! Маленький веб-сервер панели: один поток и один запрос на соединение.
//! tiny_http заменён, потому что его пул потоков иногда оставлял запрос ждать занятый поток.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    time::Duration,
};

const HEAD: u64 = 64 * 1024;
const BODY: u64 = 1024 * 1024;

pub struct Request {
    pub post: bool,
    pub path: String,
    pub body: Vec<u8>,
    headers: Vec<(String, String)>,
}

impl Request {
    /// None: not a request, or it is too large. / None: это не запрос, или он слишком большой.
    pub fn read(stream: &TcpStream) -> Option<Request> {
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
        Self::parse(BufReader::new(stream))
    }

    fn parse(input: impl BufRead) -> Option<Request> {
        let mut input = input.take(HEAD);
        let mut line = || -> Option<String> {
            let mut s = String::new();
            input.read_line(&mut s).ok()?;
            Some(s.strip_suffix('\n')?.trim_end_matches('\r').to_string())
        };
        let first = line()?;
        let mut parts = first.split(' ');
        let (method, url) = (parts.next()?, parts.next()?);
        if !parts.next()?.starts_with("HTTP/1.") {
            return None;
        }
        let (post, path) = (method == "POST", url.split('?').next()?.to_string());
        let mut headers = vec![];
        loop {
            let l = line()?;
            if l.is_empty() {
                break;
            }
            let (k, v) = l.split_once(':')?;
            headers.push((k.to_string(), v.trim().to_string()));
        }
        let mut r = Request { post, path, body: vec![], headers };
        let length = match r.header("Content-Length") {
            "" => 0,
            n => n.parse::<u64>().ok().filter(|n| *n <= BODY)?,
        };
        input.set_limit(length);
        input.read_to_end(&mut r.body).ok()?;
        (r.body.len() as u64 == length).then_some(r)
    }

    pub fn header(&self, name: &str) -> &str {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map_or("", |(_, v)| v)
    }
}

pub fn respond(mut stream: &TcpStream, code: u16, mime: &str, body: &[u8]) {
    let text = match code {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        _ => "Not Found",
    };
    let head = format!(
        "HTTP/1.1 {code} {text}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(&[head.as_bytes(), body].concat());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_parsed() {
        let parse = |s: &str| Request::parse(s.as_bytes());
        let r = parse("POST /api/on?x HTTP/1.1\r\nhost: 127.0.0.1:47800\r\nContent-Length: 2\r\n\r\n{}extra").unwrap();
        assert!(r.post);
        assert_eq!((r.path.as_str(), r.header("Host"), r.body.as_slice()), ("/api/on", "127.0.0.1:47800", &b"{}"[..]));
        assert!(!parse("GET / HTTP/1.1\r\n\r\n").unwrap().post);
        for bad in ["", "GET /\r\n\r\n", "GET / HTTP/1.1\r\nHost: a", "GET / HTTP/1.1\r\nContent-Length: 9\r\n\r\n{}", "GET / HTTP/1.1\r\nContent-Length: 99999999\r\n\r\n", "hello\r\n"] {
            assert!(parse(bad).is_none(), "{bad:?}");
        }
        assert!(parse(&format!("GET / HTTP/1.1\r\nA: {}\r\n\r\n", "x".repeat(70_000))).is_none());
    }
}
