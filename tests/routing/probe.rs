//! Prints what a web server answers to this program. / Печатает, что веб-сервер отвечает этой программе.
use std::{io::{Read, Write}, net::{TcpStream, ToSocketAddrs}, time::Duration};

fn main() {
    let host = std::env::args().nth(1).unwrap();
    let wait = Duration::from_secs(8);
    let address = (host.as_str(), 80).to_socket_addrs().expect("name").find(|a| a.is_ipv4()).expect("IPv4");
    let mut s = TcpStream::connect_timeout(&address, wait).expect("connect");
    s.set_read_timeout(Some(wait)).unwrap();
    write!(s, "GET / HTTP/1.0\r\nHost: {host}\r\n\r\n").unwrap();
    let mut text = String::new();
    s.read_to_string(&mut text).expect("read");
    println!("{}", text.split_once("\r\n\r\n").expect("answer").1.trim());
}
