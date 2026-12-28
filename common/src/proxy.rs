//! Static HTTPS proxy settings for curl. Explicit environment settings take precedence.
pub fn curl_args() -> Vec<String> {
    if ["HTTPS_PROXY", "ALL_PROXY"].iter().any(|v| std::env::var_os(v).is_some_and(|v| !v.is_empty())) {
        return vec![];
    }
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    if crate::reg::get_dword(key, "ProxyEnable") != Some(1) {
        return vec![];
    }
    crate::reg::get_text(key, "ProxyServer").as_deref().and_then(for_https)
        .map_or(vec![], |p| vec!["--proxy".into(), p])
}

/// `host:port` for everything, or a list by protocol: `http=host:port;https=host:port;socks=host:port`.
fn for_https(server: &str) -> Option<String> {
    let parts = || server.split([';', ' ']).map(str::trim).filter(|p| !p.is_empty());
    let named = |name: &str| parts().filter_map(|p| p.split_once('=')).find(|(n, a)| n.eq_ignore_ascii_case(name) && !a.is_empty()).map(|(_, a)| a);
    let address = named("https").or_else(|| parts().find(|p| !p.contains('='))).map(str::to_string)
        // Windows speaks SOCKS 4 to it; 4a leaves looking up the name to the proxy
        .or_else(|| named("socks").map(|a| if a.contains("://") { a.to_string() } else { format!("socks4a://{a}") }))?;
    address.chars().all(|c| c.is_ascii_alphanumeric() || ".:-_[]/".contains(c)).then_some(address)
}

#[cfg(test)]
mod tests {
    use super::for_https;

    #[test]
    fn the_proxy_for_https_is_found() {
        let is = |s: &str, want: &str| assert_eq!(for_https(s).as_deref(), Some(want), "{s}");
        is("127.0.0.1:7890", "127.0.0.1:7890");
        is("http://proxy.example.com:8080", "http://proxy.example.com:8080");
        is("http=a:1;https=b:2;socks=c:3", "b:2");
        is("http=a:1; HTTPS=[::1]:2", "[::1]:2");
        is("socks=127.0.0.1:1080", "socks4a://127.0.0.1:1080");
        is("socks=socks5://127.0.0.1:1080", "socks5://127.0.0.1:1080");
    }

    #[test]
    fn without_a_usable_address_there_is_no_proxy() {
        for s in ["", " ; ", "http=a:1", "https=", "user@host:1", "a:1\"-o"] {
            assert_eq!(for_https(s), None, "{s}");
        }
    }
}
