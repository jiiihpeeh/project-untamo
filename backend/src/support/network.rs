use std::net::{IpAddr, Ipv4Addr, UdpSocket};

use url::Url;

/// Computes the server URL to embed in pairing QR codes.
///
/// If the app reached the backend over a loopback/localhost address (common
/// for desktop dev sessions), replace the host with the machine's LAN IPv4
/// address so a phone on the same network can reach it. Non-loopback origins
/// keep the client's own address, and `UNTAMO_PAIRING_SERVER` can explicitly
/// override the advertised URL.
pub fn pairing_server(origin: &str, override_server: Option<&str>, lan_ip: Option<Ipv4Addr>) -> String {
    if let Some(value) = override_server.map(str::trim).filter(|value| !value.is_empty()) {
        return value.trim_end_matches('/').to_owned();
    }
    let Ok(mut url) = Url::parse(origin) else {
        return String::new();
    };
    let host = url
        .host_str()
        .unwrap_or_default()
        .trim_matches(|character| character == '[' || character == ']')
        .to_ascii_lowercase();
    let is_loopback = matches!(
        host.as_str(),
        "localhost" | "127.0.0.1" | "::1" | "0.0.0.0" | "::" | "10.0.2.2"
    );
    if !is_loopback {
        return String::new();
    }
    let Some(lan_ip) = lan_ip.filter(|ip| !ip.is_loopback() && !ip.is_unspecified()) else {
        return String::new();
    };
    if url.set_host(Some(&lan_ip.to_string())).is_err() {
        return String::new();
    }
    url.set_path("");
    url.set_query(None);
    url.set_fragment(None);
    url.as_str().trim_end_matches('/').to_owned()
}

/// Detect the default-route LAN IPv4 address without sending any packets.
pub fn local_lan_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    for target in ["8.8.8.8:80", "192.168.1.1:80", "10.0.0.1:80"] {
        if socket.connect(target).is_err() {
            continue;
        }
        if let Ok(local) = socket.local_addr()
            && let IpAddr::V4(ip) = local.ip()
            && !ip.is_loopback()
            && !ip.is_unspecified()
        {
            return Some(ip);
        }
    }
    None
}

pub fn pairing_server_from_request(request: &laravel::http::Request) -> String {
    let override_server = std::env::var("UNTAMO_PAIRING_SERVER").ok();
    pairing_server(&request.origin(), override_server.as_deref(), local_lan_ipv4())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_loopback_origins_to_lan_ip() {
        let lan = Some(Ipv4Addr::new(192, 168, 1, 20));
        assert_eq!(
            pairing_server("http://127.0.0.1:3001", None, lan),
            "http://192.168.1.20:3001"
        );
        assert_eq!(
            pairing_server("http://localhost:3001", None, lan),
            "http://192.168.1.20:3001"
        );
        assert_eq!(
            pairing_server("https://[::1]:3443", None, lan),
            "https://192.168.1.20:3443"
        );
        assert_eq!(
            pairing_server("http://10.0.2.2:3001", None, lan),
            "http://192.168.1.20:3001"
        );
    }

    #[test]
    fn leaves_remote_origins_and_uses_explicit_override() {
        let lan = Some(Ipv4Addr::new(192, 168, 1, 20));
        assert_eq!(pairing_server("https://untamo.example", None, lan), "");
        assert_eq!(pairing_server("http://192.168.1.20:3001", None, lan), "");
        assert_eq!(
            pairing_server("http://127.0.0.1:3001", Some("https://pair.example/"), lan),
            "https://pair.example"
        );
        assert_eq!(pairing_server("http://127.0.0.1:3001", None, None), "");
    }
}
