//! 读取操作系统的系统代理设置（不依赖环境变量）：
//! - macOS：解析 `scutil --proxy`
//! - Windows：读注册表 HKCU\...\Internet Settings
//!
//! 返回形如 `http://127.0.0.1:10808` 的代理地址；没有启用则 `None`。

#[cfg(target_os = "macos")]
pub fn system_proxy() -> Option<String> {
    let out = std::process::Command::new("scutil").arg("--proxy").output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    // scutil 输出形如：
    //   HTTPSProxy : 127.0.0.1
    //   HTTPSPort : 10808
    let get = |host_key: &str, port_key: &str| -> Option<(String, u16)> {
        let mut host = None;
        let mut port = None;
        for line in text.lines() {
            let line = line.trim();
            if let Some(v) = line.strip_prefix(&format!("{host_key} : ")) {
                host = Some(v.trim().to_string());
            }
            if let Some(v) = line.strip_prefix(&format!("{port_key} : ")) {
                port = v.trim().parse::<u16>().ok();
            }
        }
        match (host, port) {
            (Some(h), Some(p)) if !h.is_empty() && p > 0 => Some((h, p)),
            _ => None,
        }
    };
    // HTTPS 代理优先（我们的请求几乎都是 https），退回 HTTP 代理
    get("HTTPSProxy", "HTTPSPort")
        .or_else(|| get("HTTPProxy", "HTTPPort"))
        .map(|(h, p)| format!("http://{h}:{p}"))
}

#[cfg(target_os = "windows")]
pub fn system_proxy() -> Option<String> {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let key = hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings").ok()?;
    let enabled: u32 = key.get_value("ProxyEnable").ok()?;
    if enabled == 0 {
        return None;
    }
    let server: String = key.get_value("ProxyServer").ok()?;
    // ProxyServer 形如 "127.0.0.1:10808" 或 "http=…;https=…"
    let https = server
        .split(';')
        .find_map(|kv| kv.trim().strip_prefix("https=").map(|s| s.trim().to_string()));
    let addr = https.or(Some(server))?;
    if addr.is_empty() {
        return None;
    }
    if addr.starts_with("http") {
        Some(addr)
    } else {
        Some(format!("http://{addr}"))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn system_proxy() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn parse_scutil_shape() {
        let text = "<dictionary> {\n  HTTPEnable : 1\n  HTTPProxy : 127.0.0.1\n  HTTPPort : 10808\n  HTTPSEnable : 1\n  HTTPSProxy : 127.0.0.1\n  HTTPSPort : 10808\n}\n";
        let get = |host_key: &str, port_key: &str| -> Option<(String, u16)> {
            let mut host = None;
            let mut port = None;
            for line in text.lines() {
                let line = line.trim();
                if let Some(v) = line.strip_prefix(&format!("{host_key} : ")) {
                    host = Some(v.trim().to_string());
                }
                if let Some(v) = line.strip_prefix(&format!("{port_key} : ")) {
                    port = v.trim().parse::<u16>().ok();
                }
            }
            match (host, port) {
                (Some(h), Some(p)) if !h.is_empty() && p > 0 => Some((h, p)),
                _ => None,
            }
        };
        let (h, p) = get("HTTPSProxy", "HTTPSPort").unwrap();
        assert_eq!((h.as_str(), p), ("127.0.0.1", 10808));
    }
}
