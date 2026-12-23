use std::net::{IpAddr, Ipv6Addr};

/// Refuse upstream URLs that point back at the local gateway itself.
/// Never echoes query parameters or credentials in the returned error.
pub fn ensure_url_not_self_loopback(raw_url: &str, listen_port: u16) -> Result<(), String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || listen_port == 0 {
        return Ok(());
    }
    let Ok(parsed) = url::Url::parse(trimmed) else {
        return Ok(());
    };
    let Some(port) = parsed.port_or_known_default() else {
        return Ok(());
    };
    if port != listen_port {
        return Ok(());
    }
    let Some(host_str) = parsed.host_str() else {
        return Ok(());
    };
    if is_loopback_or_unspecified_host(host_str) {
        return Err(
            "Upstream URL targets the local gateway itself (self-loop refused)".to_string(),
        );
    }
    Ok(())
}

fn is_loopback_or_unspecified_host(raw_host: &str) -> bool {
    let host = raw_host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") || host == "ip6-localhost" {
        return true;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return is_loopback_or_unspecified_ip(ip);
    }
    false
}

fn is_loopback_or_unspecified_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_unspecified(),
        IpAddr::V6(v6) => {
            if v6.is_loopback() || v6.is_unspecified() {
                return true;
            }
            if let Some(mapped) = ipv6_to_mapped_ipv4(v6) {
                return mapped.is_loopback() || mapped.is_unspecified();
            }
            false
        }
    }
}

fn ipv6_to_mapped_ipv4(v6: Ipv6Addr) -> Option<std::net::Ipv4Addr> {
    v6.to_ipv4_mapped()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_loopback_and_unspecified_on_listen_port() {
        for url in [
            "http://127.0.0.1:15721/v1",
            "http://127.0.0.2:15721/anthropic",
            "http://localhost:15721/v1?api_key=secret-token",
            "http://proxy.localhost:15721/v1",
            "http://[::1]:15721/v1",
            "http://[::ffff:127.0.0.1]:15721/v1",
            "http://0.0.0.0:15721/v1",
            "http://[::]:15721/v1",
        ] {
            let err = ensure_url_not_self_loopback(url, 15721).unwrap_err();
            assert!(!err.contains("secret-token"), "must not leak query params: {err}");
        }
    }

    #[test]
    fn allows_different_port_or_remote_host() {
        for url in [
            "http://127.0.0.1:11434/v1",
            "http://localhost:8080/anthropic",
            "https://api.openai.com/v1",
            "http://192.0.2.10:15721/v1",
        ] {
            assert!(ensure_url_not_self_loopback(url, 15721).is_ok(), "{url}");
        }
    }
}
