use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use tempfile::tempdir;

fn loopback() -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("loopback proxy should bind");
    let address = listener.local_addr().expect("proxy address should exist");
    (listener, address)
}

fn intuigram_with_proxy(
    variable: &str,
    value: &str,
    intuigram_proxy: Option<&str>,
    listeners: &[TcpListener],
) -> Output {
    let root = tempdir().expect("temporary root should open");
    let mut command = Command::new(env!("CARGO_BIN_EXE_intuigram"));
    command.args([
        "--config-dir",
        root.path()
            .join("config")
            .to_str()
            .expect("temporary config path should be UTF-8"),
        "--data-dir",
        root.path()
            .join("data")
            .to_str()
            .expect("temporary data path should be UTF-8"),
        "--cache-dir",
        root.path()
            .join("cache")
            .to_str()
            .expect("temporary cache path should be UTF-8"),
        "--downloads-dir",
        root.path()
            .join("downloads")
            .to_str()
            .expect("temporary downloads path should be UTF-8"),
        "--test-connection",
    ]);
    for variable in [
        "all_proxy",
        "ALL_PROXY",
        "https_proxy",
        "HTTPS_PROXY",
        "http_proxy",
        "HTTP_PROXY",
    ] {
        command.env_remove(variable);
    }
    command
        .env_remove("INTUIGRAM_CONNECTION__PROXIES")
        .env_remove("INTUIGRAM_CONNECTION__DIRECT_FALLBACK");
    if let Some(proxy) = intuigram_proxy {
        command.env("INTUIGRAM_CONNECTION__PROXIES", proxy);
    }
    command
        .env("INTUIGRAM_TELEGRAM__API_ID", "1")
        .env("INTUIGRAM_TELEGRAM__API_HASH", "dummy")
        .env("INTUIGRAM_CONNECTION__TIMEOUT_SECONDS", "1")
        .env(variable, value);

    let done = AtomicBool::new(false);
    thread::scope(|scope| {
        for listener in listeners {
            scope.spawn(|| {
                for stream in listener.incoming() {
                    drop(stream.expect("proxy should accept"));
                    if done.load(Ordering::Acquire) {
                        break;
                    }
                }
            });
        }
        let output = command.output();

        // Wake every accept even if the CLI failed before trying a route.
        done.store(true, Ordering::Release);
        for listener in listeners {
            let address = listener.local_addr().expect("proxy address should exist");
            TcpStream::connect(address).expect("proxy should wake for shutdown");
        }
        output.expect("Intuigram should run")
    })
}

#[test]
fn generic_proxy_variables_route_telegram() {
    for (variable, scheme, route) in [
        ("all_proxy", "socks5h", "SOCKS5"),
        ("ALL_PROXY", "socks5h", "SOCKS5"),
        ("https_proxy", "http", "HTTP CONNECT"),
        ("HTTPS_PROXY", "http", "HTTP CONNECT"),
        ("http_proxy", "http", "HTTP CONNECT"),
        ("HTTP_PROXY", "http", "HTTP CONNECT"),
    ] {
        let (listener, proxy) = loopback();
        let output =
            intuigram_with_proxy(variable, &format!("{scheme}://{proxy}"), None, &[listener]);
        let stderr = String::from_utf8(output.stderr).expect("stderr should be UTF-8");

        assert!(
            !output.status.success(),
            "{variable} unexpectedly succeeded"
        );
        assert!(
            stderr.contains("all 2 Telegram transport routes failed"),
            "{variable}: {stderr}"
        );
        assert!(
            stderr.contains(&format!("{route} {proxy} to 149.154.167.41:443")),
            "{variable}: {stderr}"
        );
        assert!(
            stderr.contains(&format!("{route} {proxy} to [2001:67c:4e8:f002::a]:443")),
            "{variable}: {stderr}"
        );
        assert!(
            !stderr.contains("direct 149.154.167.41:443")
                && !stderr.contains("direct [2001:67c:4e8:f002::a]:443"),
            "{variable}: {stderr}"
        );
    }
}

#[test]
fn https_proxy_credentials_stay_redacted() {
    let (listener, proxy) = loopback();
    let output = intuigram_with_proxy(
        "HTTPS_PROXY",
        &format!("http://proxy-user:proxy-password@{proxy}"),
        None,
        &[listener],
    );
    let stderr = String::from_utf8(output.stderr).expect("stderr should be UTF-8");

    assert!(!output.status.success());
    assert!(stderr.contains(&format!("HTTP CONNECT {proxy}")));
    assert!(!stderr.contains("proxy-user"));
    assert!(!stderr.contains("proxy-password"));
}

#[test]
fn intuigram_proxy_variables_override_generic_proxy() {
    let (generic_listener, generic) = loopback();
    let (listener, proxy) = loopback();
    let output = intuigram_with_proxy(
        "ALL_PROXY",
        &format!("socks5h://{generic}"),
        Some(&format!(
            r#"[{{kind="http-connect",host="{}",port={}}}]"#,
            proxy.ip(),
            proxy.port()
        )),
        &[generic_listener, listener],
    );
    let stderr = String::from_utf8(output.stderr).expect("stderr should be UTF-8");

    assert!(!output.status.success());
    assert!(stderr.contains(&format!("HTTP CONNECT {proxy}")));
    assert!(!stderr.contains(&format!("SOCKS5 {generic}")));
}
