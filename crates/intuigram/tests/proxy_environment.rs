use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Output};
use std::sync::Mutex;
use std::thread;

use tempfile::tempdir;

struct Proxy {
    listener: TcpListener,
    address: SocketAddr,
    shutdown: Mutex<Option<SocketAddr>>,
}

impl Proxy {
    fn bind() -> Self {
        let listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("loopback proxy should bind");
        let address = listener.local_addr().expect("proxy address should exist");
        Self {
            listener,
            address,
            shutdown: Mutex::new(None),
        }
    }

    fn reject(&self) -> bool {
        let mut contacted = false;
        loop {
            let (_stream, peer) = self.listener.accept().expect("proxy should accept");
            if Some(peer) == *self.shutdown.lock().expect("shutdown lock should be held") {
                return contacted;
            }
            contacted = true;
        }
    }

    fn stop(&self) {
        // Earlier CLI connections may still be waiting in the accept queue.
        // Publish the wake address before the worker can classify it.
        let mut shutdown = self.shutdown.lock().expect("shutdown lock should be held");
        let wake = TcpStream::connect(self.address).expect("proxy should wake for shutdown");
        *shutdown = Some(wake.local_addr().expect("wake address should exist"));
    }
}

fn intuigram_with_proxy(
    variable: &str,
    url_prefix: &str,
    generic: &Proxy,
    configured: Option<&Proxy>,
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
    // Keep platform variables but isolate the caller's config and log path.
    for (key, _) in std::env::vars_os() {
        if key
            .to_str()
            .and_then(|key| key.split_once('_'))
            .is_some_and(|(prefix, _)| prefix.eq_ignore_ascii_case("INTUIGRAM"))
        {
            command.env_remove(key);
        }
    }
    if let Some(proxy) = configured {
        command.env(
            "INTUIGRAM_CONNECTION__PROXIES",
            format!(
                r#"[{{kind="http-connect",host="{}",port={}}}]"#,
                proxy.address.ip(),
                proxy.address.port()
            ),
        );
    }
    command
        .env("INTUIGRAM_TELEGRAM__API_ID", "1")
        .env("INTUIGRAM_TELEGRAM__API_HASH", "dummy")
        .env("INTUIGRAM_CONNECTION__TIMEOUT_SECONDS", "1")
        .env(variable, format!("{url_prefix}{}", generic.address));

    thread::scope(|scope| {
        let generic_worker = scope.spawn(|| generic.reject());
        if let Some(proxy) = configured {
            scope.spawn(move || proxy.reject());
        }
        let output = command.output();

        generic.stop();
        if let Some(proxy) = configured {
            proxy.stop();
        }
        let output = output.expect("Intuigram should run");
        if configured.is_some() {
            // The CLI's last error cannot reveal earlier proxy attempts.
            assert!(
                !generic_worker.join().expect("generic proxy should stop"),
                "the configured proxy must bypass the generic proxy"
            );
        }
        output
    })
}

#[test]
fn generic_proxy_variables_route_telegram() {
    for (variable, url_prefix, route) in [
        ("all_proxy", "socks5h://", "SOCKS5"),
        ("ALL_PROXY", "socks5h://", "SOCKS5"),
        ("https_proxy", "http://", "HTTP CONNECT"),
        ("HTTPS_PROXY", "http://", "HTTP CONNECT"),
        ("http_proxy", "http://", "HTTP CONNECT"),
        ("HTTP_PROXY", "http://", "HTTP CONNECT"),
    ] {
        let generic = Proxy::bind();
        let proxy = generic.address;
        let output = intuigram_with_proxy(variable, url_prefix, &generic, None);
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
    let generic = Proxy::bind();
    let output = intuigram_with_proxy(
        "HTTPS_PROXY",
        "http://proxy-user:proxy-password@",
        &generic,
        None,
    );
    let stderr = String::from_utf8(output.stderr).expect("stderr should be UTF-8");

    assert!(!output.status.success());
    assert!(stderr.contains(&format!("HTTP CONNECT {}", generic.address)));
    assert!(!stderr.contains("proxy-user"));
    assert!(!stderr.contains("proxy-password"));
}

#[test]
fn intuigram_proxy_variables_override_generic_proxy() {
    let generic = Proxy::bind();
    let configured = Proxy::bind();
    let output = intuigram_with_proxy("ALL_PROXY", "socks5h://", &generic, Some(&configured));
    let stderr = String::from_utf8(output.stderr).expect("stderr should be UTF-8");

    assert!(!output.status.success());
    assert!(stderr.contains(&format!("HTTP CONNECT {}", configured.address)));
    assert!(!stderr.contains(&format!("SOCKS5 {}", generic.address)));
}
