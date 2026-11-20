//! `remember` with any link the model gives: http and https links to public hosts are read; other schemes, userinfo and
//! addresses on this machine's own network (loopback, private, link-local) are refused, also as a redirect target.
//!
//! Tests that read a public host need the network and are skipped, with a line saying so, when there is none. The
//! refusals need none. The redirect test uses a local server on 127.0.0.1 opened for its one port through the test-only
//! `allow_local_port` switch; nothing else on this machine is opened.

use dm::memory::links::{self, Limits};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream, ToSocketAddrs},
    thread,
    time::Duration,
};

async fn refused(link: &str) -> String {
    let err = links::read(link, Limits::default())
        .await
        .expect_err(link);
    format!("{err:#}")
}

fn online(host: &str) -> bool {
    (host, 443u16)
        .to_socket_addrs()
        .ok()
        .and_then(|mut a| a.next())
        .is_some_and(|a| TcpStream::connect_timeout(&a, Duration::from_secs(3)).is_ok())
}

#[tokio::test]
async fn an_https_link_to_a_public_host_is_read() {
    if !online("example.com") {
        eprintln!("skipped: no network");
        return;
    }
    let page = links::read("https://example.com/", Limits::default())
        .await
        .unwrap();
    assert!(page.text.contains("Example Domain"), "{}", page.text);
}

#[tokio::test]
async fn a_plain_http_link_to_a_public_host_is_read() {
    let reachable = ("example.com", 80u16)
        .to_socket_addrs()
        .ok()
        .and_then(|mut a| a.next())
        .is_some_and(|a| TcpStream::connect_timeout(&a, Duration::from_secs(3)).is_ok());
    if !reachable {
        eprintln!("skipped: no network");
        return;
    }
    let page = links::read("http://example.com/", Limits::default())
        .await
        .unwrap();
    assert!(page.text.contains("Example Domain"), "{}", page.text);
}

#[tokio::test]
async fn a_file_link_is_refused() {
    assert!(refused("file:///etc/hosts")
        .await
        .contains("only public http or https links"));
}

#[tokio::test]
async fn links_to_this_machines_own_network_are_refused() {
    for link in [
        "http://127.0.0.1/x",
        "http://127.0.0.1:8080/x",
        "https://10.0.0.1/x",
        "http://192.168.0.1/x",
        "http://169.254.169.254/latest/meta-data/",
        "http://[::1]/x",
        "http://[fe80::1]/x",
        "http://[fd12::1]/x",
        "http://localhost/x",
    ] {
        assert!(
            refused(link).await.contains("only public http or https links"),
            "{link}"
        );
    }
}

#[tokio::test]
async fn a_link_with_userinfo_is_refused() {
    assert!(refused("https://user:pass@example.com/x")
        .await
        .contains("only public http or https links"));
    assert!(refused("https://user@example.com/x")
        .await
        .contains("only public http or https links"));
}

#[tokio::test]
async fn a_redirect_to_a_private_address_is_refused() {
    for target in [
        "http://169.254.169.254/latest/meta-data/",
        "http://10.0.0.1/x",
        "http://127.0.0.1:1/x",
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        links::allow_local_port(port);
        let location = target.to_string();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let _ = write!(
                    stream,
                    "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
            }
        });
        let err = refused(&format!("http://127.0.0.1:{port}/start")).await;
        assert!(
            err.contains("could not be reached") || err.contains("redirect"),
            "{target}: {err}"
        );
    }
}
