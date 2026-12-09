//! Import parsers. Every supported input (share links, V2Ray JSON, subscription bodies) is
//! converted into the canonical `Profile`. Error messages describe the problem and the line
//! number; they never echo the input line, so credentials cannot leak through an error.

use crate::model::{new_id, now_ms, Profile, Protocol, Reality, Tls, Transport};
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use percent_encoding::percent_decode_str;
use serde_json::Value;
use std::collections::HashMap;
use url::Url;

pub const MAX_SUBSCRIPTION_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Debug, Default)]
pub struct ImportReport {
    pub profiles: Vec<Profile>,
    pub errors: Vec<String>,
}

/// Auto-detects the input format: V2Ray JSON, a base64 subscription body, or one link per line.
pub fn parse_import_text(text: &str, subscription_id: Option<&str>) -> ImportReport {
    let trimmed = text.trim();
    let mut report = ImportReport::default();
    if trimmed.is_empty() {
        report.errors.push("Nothing to import".into());
        return report;
    }

    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        match parse_v2ray_json(trimmed) {
            Ok((profiles, errors)) => {
                report.profiles = profiles;
                report.errors = errors;
            }
            Err(e) => report.errors.push(e),
        }
    } else {
        let body = if trimmed.contains("://") {
            trimmed.to_string()
        } else {
            // Many subscription providers send the whole list base64-encoded.
            match b64_decode(trimmed).ok().and_then(|b| String::from_utf8(b).ok()) {
                Some(decoded) if decoded.contains("://") => decoded,
                _ => trimmed.to_string(),
            }
        };
        for (idx, line) in body.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
                continue;
            }
            match parse_link(line) {
                Ok(mut p) => {
                    p.subscription_id = subscription_id.map(|s| s.to_string());
                    report.profiles.push(p);
                }
                Err(e) => report.errors.push(format!("Line {}: {e}", idx + 1)),
            }
        }
    }

    for p in &report.profiles {
        if let Err(e) = p.validate() {
            report.errors.push(format!("{}: {e}", p.name));
        }
    }
    report.profiles.retain(|p| p.validate().is_ok());
    if report.profiles.is_empty() && report.errors.is_empty() {
        report.errors.push("No supported proxy configuration was found".into());
    }
    report
}

/// Parses one share link (vless://, vmess://, trojan://, ss://).
pub fn parse_link(line: &str) -> Result<Profile, String> {
    let lower = line.to_ascii_lowercase();
    if lower.starts_with("vless://") {
        parse_vless_or_trojan(line, Protocol::Vless)
    } else if lower.starts_with("trojan://") {
        parse_vless_or_trojan(line, Protocol::Trojan)
    } else if lower.starts_with("vmess://") {
        parse_vmess(line)
    } else if lower.starts_with("ss://") {
        parse_shadowsocks(line)
    } else {
        Err("Unsupported link scheme (expected vless, vmess, trojan or ss)".into())
    }
}

fn parse_vless_or_trojan(line: &str, protocol: Protocol) -> Result<Profile, String> {
    let u = Url::parse(line).map_err(|_| "Malformed URL".to_string())?;
    let server = host_of(&u)?;
    let port = u.port().ok_or("Port is missing")?;
    let secret = percent_decode(u.username());
    if secret.is_empty() {
        return Err("Credentials are missing".into());
    }
    let params: HashMap<String, String> = u.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();

    if protocol == Protocol::Vless {
        let enc = params.get("encryption").map(|s| s.to_lowercase()).unwrap_or_else(|| "none".into());
        if enc != "none" && !enc.is_empty() {
            return Err(format!("Unsupported VLESS encryption: {enc}"));
        }
    }

    let transport = transport_from_params(&params)?;
    let default_tls = protocol == Protocol::Trojan;
    let tls = tls_from_params(&params, default_tls)?;

    let mut p = blank_profile(protocol, fragment_name(&u).unwrap_or_default(), server, port);
    match protocol {
        Protocol::Vless => {
            p.uuid = Some(secret);
            p.flow = params.get("flow").filter(|s| !s.is_empty()).cloned();
        }
        _ => p.password = Some(secret),
    }
    p.transport = transport;
    p.tls = tls;
    Ok(p)
}

fn parse_vmess(line: &str) -> Result<Profile, String> {
    let body = &line["vmess://".len()..];
    let decoded = b64_decode(body.trim()).map_err(|_| "VMess payload is not valid base64".to_string())?;
    let v: Value = serde_json::from_slice(&decoded).map_err(|_| "VMess payload is not valid JSON".to_string())?;

    let server = json_str(&v, "add").ok_or("Server address is missing")?;
    let port = json_str(&v, "port")
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or("Port is invalid")?;
    let uuid = json_str(&v, "id").ok_or("UUID is missing")?;
    let name = json_str(&v, "ps").unwrap_or_default();
    let net = json_str(&v, "net").unwrap_or_default().to_lowercase();
    let header_type = json_str(&v, "type").unwrap_or_default().to_lowercase();
    if (net.is_empty() || net == "tcp") && !header_type.is_empty() && header_type != "none" {
        return Err("VMess TCP header obfuscation is not supported".into());
    }
    let host = json_str(&v, "host");
    let path = json_str(&v, "path");

    let transport = match net.as_str() {
        "" | "tcp" => Transport { kind: "tcp".into(), ..Default::default() },
        "ws" => Transport { kind: "ws".into(), path, host, service_name: None },
        "grpc" => Transport { kind: "grpc".into(), path: None, host: None, service_name: path },
        "h2" | "http" => Transport { kind: "http".into(), path, host, service_name: None },
        "httpupgrade" => Transport { kind: "httpupgrade".into(), path, host, service_name: None },
        other => return Err(format!("Unsupported VMess network: {other}")),
    };

    let tls_on = json_str(&v, "tls").map(|s| s.eq_ignore_ascii_case("tls")).unwrap_or(false);
    let tls = Tls {
        enabled: tls_on,
        server_name: json_str(&v, "sni"),
        insecure: false,
        alpn: json_str(&v, "alpn").map(|s| split_list(&s)).unwrap_or_default(),
        fingerprint: json_str(&v, "fp"),
        reality: None,
    };

    let security = json_str(&v, "scy").unwrap_or_else(|| "auto".into());
    let mut p = blank_profile(Protocol::Vmess, name, server, port);
    p.uuid = Some(uuid);
    p.method = Some(security);
    p.transport = transport;
    p.tls = tls;
    Ok(p)
}

fn parse_shadowsocks(line: &str) -> Result<Profile, String> {
    let rest = &line["ss://".len()..];
    let (rest, fragment) = match rest.split_once('#') {
        Some((a, b)) => (a, Some(b)),
        None => (rest, None),
    };
    let (rest, query) = match rest.split_once('?') {
        Some((a, b)) => (a, Some(b)),
        None => (rest, None),
    };
    if let Some(q) = query {
        if q.contains("plugin=") {
            return Err("Shadowsocks plugins (SIP003) are not supported".into());
        }
    }
    let rest = rest.trim_end_matches('/');

    // Three layouts exist: SIP002 (base64 userinfo @ host), plain (method:password@host) and
    // legacy (base64 of the whole "method:password@host:port").
    let (userinfo, hostport) = match rest.rfind('@') {
        Some(idx) => (rest[..idx].to_string(), rest[idx + 1..].to_string()),
        None => {
            let decoded = b64_string(rest)?;
            let idx = decoded.rfind('@').ok_or("Shadowsocks link has no host")?;
            (decoded[..idx].to_string(), decoded[idx + 1..].to_string())
        }
    };
    let creds = if userinfo.contains(':') {
        percent_decode(&userinfo)
    } else {
        b64_string(&userinfo)?
    };
    let (method, password) = creds.split_once(':').ok_or("Shadowsocks credentials are malformed")?;
    let (server, port) = split_host_port(&hostport)?;

    let name = fragment.map(|f| percent_decode(f)).unwrap_or_default();
    let mut p = blank_profile(Protocol::Shadowsocks, name, server, port);
    p.method = Some(method.to_string());
    p.password = Some(password.to_string());
    Ok(p)
}

/// Parses a V2Ray/Xray JSON document. Returns every proxy outbound it contains; direct, block
/// and DNS outbounds are skipped silently.
pub fn parse_v2ray_json(text: &str) -> Result<(Vec<Profile>, Vec<String>), String> {
    let v: Value = serde_json::from_str(text).map_err(|_| "Invalid JSON document".to_string())?;
    let outbounds: Vec<Value> = if let Some(arr) = v.get("outbounds").and_then(|x| x.as_array()) {
        arr.clone()
    } else if let Some(arr) = v.as_array() {
        arr.clone()
    } else {
        vec![v.clone()]
    };

    let mut profiles = Vec::new();
    let mut errors = Vec::new();
    for (idx, ob) in outbounds.iter().enumerate() {
        let proto = ob.get("protocol").and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
        let result = match proto.as_str() {
            "vless" => v2_vless(ob),
            "vmess" => v2_vmess(ob),
            "trojan" => v2_trojan(ob),
            "shadowsocks" => v2_shadowsocks(ob),
            _ => continue,
        };
        match result {
            Ok(p) => profiles.push(p),
            Err(e) => errors.push(format!("Outbound {}: {e}", idx + 1)),
        }
    }
    Ok((profiles, errors))
}

fn v2_vless(ob: &Value) -> Result<Profile, String> {
    let vnext = ob.pointer("/settings/vnext/0").ok_or("VLESS vnext is missing")?;
    let user = vnext.pointer("/users/0").ok_or("VLESS user is missing")?;
    let server = json_str(vnext, "address").ok_or("Server address is missing")?;
    let port = vnext.get("port").and_then(num_port).ok_or("Port is invalid")?;
    let uuid = json_str(user, "id").ok_or("UUID is missing")?;
    if let Some(enc) = json_str(user, "encryption") {
        if enc != "none" {
            return Err(format!("Unsupported VLESS encryption: {enc}"));
        }
    }
    let (transport, tls) = v2_stream(ob, false)?;
    let mut p = blank_profile(Protocol::Vless, v2_name(ob, "vless", &server), server, port);
    p.uuid = Some(uuid);
    p.flow = json_str(user, "flow");
    p.transport = transport;
    p.tls = tls;
    Ok(p)
}

fn v2_vmess(ob: &Value) -> Result<Profile, String> {
    let vnext = ob.pointer("/settings/vnext/0").ok_or("VMess vnext is missing")?;
    let user = vnext.pointer("/users/0").ok_or("VMess user is missing")?;
    let server = json_str(vnext, "address").ok_or("Server address is missing")?;
    let port = vnext.get("port").and_then(num_port).ok_or("Port is invalid")?;
    let uuid = json_str(user, "id").ok_or("UUID is missing")?;
    let (transport, tls) = v2_stream(ob, false)?;
    let mut p = blank_profile(Protocol::Vmess, v2_name(ob, "vmess", &server), server, port);
    p.uuid = Some(uuid);
    p.method = Some(json_str(user, "security").unwrap_or_else(|| "auto".into()));
    p.transport = transport;
    p.tls = tls;
    Ok(p)
}

fn v2_trojan(ob: &Value) -> Result<Profile, String> {
    let srv = ob.pointer("/settings/servers/0").ok_or("Trojan server is missing")?;
    let server = json_str(srv, "address").ok_or("Server address is missing")?;
    let port = srv.get("port").and_then(num_port).ok_or("Port is invalid")?;
    let password = json_str(srv, "password").ok_or("Trojan password is missing")?;
    let (transport, tls) = v2_stream(ob, true)?;
    let mut p = blank_profile(Protocol::Trojan, v2_name(ob, "trojan", &server), server, port);
    p.password = Some(password);
    p.transport = transport;
    p.tls = tls;
    Ok(p)
}

fn v2_shadowsocks(ob: &Value) -> Result<Profile, String> {
    let srv = ob.pointer("/settings/servers/0").ok_or("Shadowsocks server is missing")?;
    let server = json_str(srv, "address").ok_or("Server address is missing")?;
    let port = srv.get("port").and_then(num_port).ok_or("Port is invalid")?;
    let method = json_str(srv, "method").ok_or("Cipher is missing")?;
    let password = json_str(srv, "password").ok_or("Password is missing")?;
    let mut p = blank_profile(Protocol::Shadowsocks, v2_name(ob, "shadowsocks", &server), server, port);
    p.method = Some(method);
    p.password = Some(password);
    Ok(p)
}

/// Reads `streamSettings` of a V2Ray outbound into our transport and TLS models.
fn v2_stream(ob: &Value, tls_by_default: bool) -> Result<(Transport, Tls), String> {
    let stream = ob.get("streamSettings").cloned().unwrap_or(Value::Null);
    let network = json_str(&stream, "network").unwrap_or_else(|| "tcp".into()).to_lowercase();
    let transport = match network.as_str() {
        "tcp" | "raw" => {
            let header = stream.pointer("/tcpSettings/header/type").and_then(|x| x.as_str()).unwrap_or("none");
            if header != "none" {
                return Err("TCP header obfuscation is not supported".into());
            }
            Transport { kind: "tcp".into(), ..Default::default() }
        }
        "ws" => Transport {
            kind: "ws".into(),
            path: stream.pointer("/wsSettings/path").and_then(str_val),
            host: stream.pointer("/wsSettings/headers/Host").and_then(str_val),
            service_name: None,
        },
        "grpc" => Transport {
            kind: "grpc".into(),
            path: None,
            host: None,
            service_name: stream.pointer("/grpcSettings/serviceName").and_then(str_val),
        },
        "httpupgrade" => Transport {
            kind: "httpupgrade".into(),
            path: stream.pointer("/httpupgradeSettings/path").and_then(str_val),
            host: stream.pointer("/httpupgradeSettings/host").and_then(str_val),
            service_name: None,
        },
        "h2" | "http" => Transport {
            kind: "http".into(),
            path: stream.pointer("/httpSettings/path").and_then(str_val),
            host: stream.pointer("/httpSettings/host/0").and_then(str_val),
            service_name: None,
        },
        other => return Err(format!("Unsupported V2Ray network: {other}")),
    };

    let security = json_str(&stream, "security").unwrap_or_else(|| {
        if tls_by_default { "tls".into() } else { "none".into() }
    });
    let tls = match security.to_lowercase().as_str() {
        "none" | "" => Tls::default(),
        "tls" => Tls {
            enabled: true,
            server_name: stream.pointer("/tlsSettings/serverName").and_then(str_val),
            insecure: stream.pointer("/tlsSettings/allowInsecure").and_then(|x| x.as_bool()).unwrap_or(false),
            alpn: stream
                .pointer("/tlsSettings/alpn")
                .and_then(|x| x.as_array())
                .map(|a| a.iter().filter_map(str_val).collect())
                .unwrap_or_default(),
            fingerprint: stream.pointer("/tlsSettings/fingerprint").and_then(str_val),
            reality: None,
        },
        "reality" => {
            let pbk = stream.pointer("/realitySettings/publicKey").and_then(str_val).ok_or("REALITY publicKey is missing")?;
            Tls {
                enabled: true,
                server_name: stream.pointer("/realitySettings/serverName").and_then(str_val),
                insecure: false,
                alpn: vec![],
                fingerprint: stream.pointer("/realitySettings/fingerprint").and_then(str_val).or(Some("chrome".into())),
                reality: Some(Reality {
                    public_key: pbk,
                    short_id: stream.pointer("/realitySettings/shortId").and_then(str_val),
                }),
            }
        }
        other => return Err(format!("Unsupported V2Ray security: {other}")),
    };
    Ok((transport, tls))
}

fn v2_name(ob: &Value, proto: &str, server: &str) -> String {
    json_str(ob, "tag").unwrap_or_else(|| format!("{proto}-{server}"))
}

fn blank_profile(protocol: Protocol, name: String, server: String, port: u16) -> Profile {
    let name = if name.trim().is_empty() {
        format!("{}-{}", protocol.as_str(), server)
    } else {
        name.trim().to_string()
    };
    Profile {
        id: new_id(),
        name,
        protocol,
        server,
        port,
        uuid: None,
        flow: None,
        password: None,
        method: None,
        transport: Transport::default(),
        tls: Tls::default(),
        subscription_id: None,
        created_at: now_ms(),
    }
}

fn transport_from_params(p: &HashMap<String, String>) -> Result<Transport, String> {
    if let Some(h) = p.get("headerType") {
        if !h.is_empty() && h != "none" {
            return Err("TCP header obfuscation is not supported".into());
        }
    }
    let kind = match p.get("type").map(|s| s.to_lowercase()).unwrap_or_default().as_str() {
        "" | "tcp" | "raw" => "tcp",
        "ws" => "ws",
        "grpc" => "grpc",
        "httpupgrade" => "httpupgrade",
        "h2" | "http" => "http",
        other => return Err(format!("Unsupported transport type: {other}")),
    };
    Ok(Transport {
        kind: kind.into(),
        path: p.get("path").filter(|s| !s.is_empty()).cloned(),
        host: p.get("host").filter(|s| !s.is_empty()).cloned(),
        service_name: p.get("serviceName").or_else(|| p.get("servicename")).filter(|s| !s.is_empty()).cloned(),
    })
}

fn tls_from_params(p: &HashMap<String, String>, default_tls: bool) -> Result<Tls, String> {
    let security = p
        .get("security")
        .map(|s| s.to_lowercase())
        .unwrap_or_else(|| if default_tls { "tls".into() } else { "none".into() });
    let sni = p.get("sni").filter(|s| !s.is_empty()).cloned();
    let fingerprint = p.get("fp").filter(|s| !s.is_empty()).cloned();
    let insecure = p
        .get("allowInsecure")
        .or_else(|| p.get("insecure"))
        .map(|s| s == "1" || s.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let alpn = p.get("alpn").map(|s| split_list(s)).unwrap_or_default();
    match security.as_str() {
        "" | "none" => Ok(Tls::default()),
        "tls" => Ok(Tls { enabled: true, server_name: sni, insecure, alpn, fingerprint, reality: None }),
        "reality" => {
            let pbk = p.get("pbk").filter(|s| !s.is_empty()).cloned().ok_or("REALITY public key (pbk) is missing")?;
            Ok(Tls {
                enabled: true,
                server_name: sni,
                insecure: false,
                alpn,
                fingerprint: fingerprint.or(Some("chrome".into())),
                reality: Some(Reality {
                    public_key: pbk,
                    short_id: p.get("sid").filter(|s| !s.is_empty()).cloned(),
                }),
            })
        }
        other => Err(format!("Unsupported security: {other}")),
    }
}

fn host_of(u: &Url) -> Result<String, String> {
    let h = u.host_str().ok_or("Server address is missing")?;
    Ok(h.trim_start_matches('[').trim_end_matches(']').to_string())
}

fn fragment_name(u: &Url) -> Option<String> {
    u.fragment().map(percent_decode).filter(|s| !s.is_empty())
}

fn percent_decode(s: &str) -> String {
    percent_decode_str(s).decode_utf8_lossy().trim().to_string()
}

fn split_host_port(s: &str) -> Result<(String, u16), String> {
    let (host, port) = if let Some(rest) = s.strip_prefix('[') {
        let end = rest.find(']').ok_or("Malformed IPv6 address")?;
        let port = rest[end + 1..].strip_prefix(':').ok_or("Port is missing")?;
        (rest[..end].to_string(), port)
    } else {
        let (h, p) = s.rsplit_once(':').ok_or("Port is missing")?;
        (h.to_string(), p)
    };
    let port = port.parse::<u16>().map_err(|_| "Port is invalid".to_string())?;
    Ok((host, port))
}

fn split_list(s: &str) -> Vec<String> {
    s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}

fn json_str(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(str_val)
}

fn str_val(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn num_port(v: &Value) -> Option<u16> {
    match v {
        Value::Number(n) => n.as_u64().and_then(|x| u16::try_from(x).ok()),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    for engine in [&STANDARD, &STANDARD_NO_PAD, &URL_SAFE, &URL_SAFE_NO_PAD] {
        if let Ok(bytes) = engine.decode(&clean) {
            return Ok(bytes);
        }
    }
    Err("Invalid base64".into())
}

fn b64_string(s: &str) -> Result<String, String> {
    String::from_utf8(b64_decode(s)?).map_err(|_| "Decoded data is not UTF-8".to_string())
}

/// A subscription body plus optional quota metadata sent by common providers.
#[derive(Debug, Default)]
pub struct FetchedSubscription {
    pub body: String,
    pub upload: Option<u64>,
    pub download: Option<u64>,
    pub total: Option<u64>,
    pub expire: Option<u64>,
}

fn parse_subscription_userinfo(value: &str) -> FetchedSubscription {
    let mut usage = FetchedSubscription::default();
    for pair in value.split(';') {
        let Some((key, raw)) = pair.trim().split_once('=') else { continue };
        let Ok(value) = raw.trim().parse::<u64>() else { continue };
        match key.trim().to_ascii_lowercase().as_str() {
            "upload" => usage.upload = Some(value),
            "download" => usage.download = Some(value),
            "total" => usage.total = Some(value),
            "expire" => usage.expire = Some(value),
            _ => {}
        }
    }
    usage
}

/// Downloads a subscription body. Only http(s) URLs are accepted, and the size is capped.
pub async fn fetch_subscription(client: &reqwest::Client, url: &str) -> Result<FetchedSubscription, String> {
    let parsed = Url::parse(url.trim()).map_err(|_| "Subscription URL is not valid".to_string())?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("Subscription URL must be http or https".into());
    }
    let resp = client
        .get(parsed)
        .timeout(std::time::Duration::from_secs(25))
        .send()
        .await
        .map_err(|e| format!("Download failed: {}", e.without_url()))?;
    if !resp.status().is_success() {
        return Err(format!("Server returned HTTP {}", resp.status().as_u16()));
    }
    if let Some(len) = resp.content_length() {
        if len > MAX_SUBSCRIPTION_BYTES {
            return Err("Subscription is larger than 5 MB".into());
        }
    }
    let mut usage = resp.headers().get("subscription-userinfo").and_then(|v| v.to_str().ok()).map(parse_subscription_userinfo).unwrap_or_default();
    let bytes = resp.bytes().await.map_err(|e| format!("Download failed: {}", e.without_url()))?;
    if bytes.len() as u64 > MAX_SUBSCRIPTION_BYTES {
        return Err("Subscription is larger than 5 MB".into());
    }
    usage.body = String::from_utf8(bytes.to_vec()).map_err(|_| "Subscription is not UTF-8 text".to_string())?;
    Ok(usage)
}

#[cfg(test)]
mod tests {
    use super::*;

    const UUID: &str = "11111111-2222-3333-4444-555555555555";

    #[test]
    fn subscription_userinfo_is_parsed_and_ignores_unknown_fields() {
        let usage = parse_subscription_userinfo("upload=10; download=20; total=100; expire=1900000000; foo=bar");
        assert_eq!((usage.upload, usage.download, usage.total, usage.expire), (Some(10), Some(20), Some(100), Some(1_900_000_000)));
    }

    #[test]
    fn vless_ws_tls() {
        let link = format!("vless://{UUID}@example.com:443?encryption=none&security=tls&sni=cdn.example.com&type=ws&host=cdn.example.com&path=%2Fws&fp=chrome#My%20Server");
        let p = parse_link(&link).unwrap();
        assert_eq!(p.protocol, Protocol::Vless);
        assert_eq!(p.server, "example.com");
        assert_eq!(p.port, 443);
        assert_eq!(p.uuid.as_deref(), Some(UUID));
        assert_eq!(p.name, "My Server");
        assert_eq!(p.transport.kind, "ws");
        assert_eq!(p.transport.path.as_deref(), Some("/ws"));
        assert!(p.tls.enabled);
        assert_eq!(p.tls.server_name.as_deref(), Some("cdn.example.com"));
    }

    #[test]
    fn vless_reality_ipv6() {
        let link = format!("vless://{UUID}@[2001:db8::1]:8443?security=reality&sni=www.microsoft.com&fp=firefox&pbk=PUBKEY&sid=ab12&type=tcp&flow=xtls-rprx-vision#r");
        let p = parse_link(&link).unwrap();
        assert_eq!(p.server, "2001:db8::1");
        assert_eq!(p.flow.as_deref(), Some("xtls-rprx-vision"));
        assert_eq!(p.tls.reality.as_ref().unwrap().public_key, "PUBKEY");
        assert_eq!(p.tls.reality.as_ref().unwrap().short_id.as_deref(), Some("ab12"));
    }

    #[test]
    fn trojan_defaults_to_tls() {
        let p = parse_link("trojan://pa%40ss@t.example.org:2083?sni=t.example.org#tj").unwrap();
        assert_eq!(p.protocol, Protocol::Trojan);
        assert_eq!(p.password.as_deref(), Some("pa@ss"));
        assert!(p.tls.enabled);
    }

    #[test]
    fn vmess_base64_json() {
        let json = r#"{"v":"2","ps":"vm","add":"vm.example.com","port":"10086","id":"11111111-2222-3333-4444-555555555555","aid":"0","scy":"auto","net":"ws","type":"none","host":"vm.example.com","path":"/vm","tls":"tls","sni":"vm.example.com"}"#;
        let link = format!("vmess://{}", STANDARD.encode(json));
        let p = parse_link(&link).unwrap();
        assert_eq!(p.protocol, Protocol::Vmess);
        assert_eq!(p.port, 10086);
        assert_eq!(p.transport.kind, "ws");
        assert!(p.tls.enabled);
    }

    #[test]
    fn shadowsocks_sip002_and_legacy() {
        let userinfo = URL_SAFE_NO_PAD.encode("aes-256-gcm:secret");
        let p = parse_link(&format!("ss://{userinfo}@ss.example.com:8388#one")).unwrap();
        assert_eq!(p.method.as_deref(), Some("aes-256-gcm"));
        assert_eq!(p.password.as_deref(), Some("secret"));
        assert_eq!(p.name, "one");

        let legacy = STANDARD.encode("chacha20-ietf-poly1305:pw@1.2.3.4:9000");
        let q = parse_link(&format!("ss://{legacy}")).unwrap();
        assert_eq!(q.server, "1.2.3.4");
        assert_eq!(q.port, 9000);
    }

    #[test]
    fn shadowsocks_plugin_rejected() {
        assert!(parse_link("ss://YWVzLTI1Ni1nY206cHc=@h.example.com:1?plugin=obfs-local").is_err());
    }

    #[test]
    fn subscription_base64_body() {
        let body = format!("trojan://pw@a.example.com:443?sni=a#a\nvless://{UUID}@b.example.com:443?security=tls#b\nbogus://x");
        let encoded = STANDARD.encode(body);
        let report = parse_import_text(&encoded, Some("sub1"));
        assert_eq!(report.profiles.len(), 2);
        assert_eq!(report.errors.len(), 1);
        assert_eq!(report.profiles[0].subscription_id.as_deref(), Some("sub1"));
    }

    #[test]
    fn v2ray_json_outbounds() {
        let json = format!(
            r#"{{"outbounds":[
                {{"protocol":"vless","tag":"V","settings":{{"vnext":[{{"address":"v.example.com","port":443,"users":[{{"id":"{UUID}","encryption":"none"}}]}}]}},
                  "streamSettings":{{"network":"grpc","security":"tls","grpcSettings":{{"serviceName":"svc"}},"tlsSettings":{{"serverName":"v.example.com","alpn":["h2"]}}}}}},
                {{"protocol":"direct","tag":"direct"}}]}}"#
        );
        let report = parse_import_text(&json, None);
        assert_eq!(report.profiles.len(), 1, "errors: {:?}", report.errors);
        assert_eq!(report.profiles[0].transport.kind, "grpc");
        assert_eq!(report.profiles[0].transport.service_name.as_deref(), Some("svc"));
        assert_eq!(report.profiles[0].tls.alpn, vec!["h2".to_string()]);
    }

    #[test]
    fn invalid_uuid_is_rejected() {
        let report = parse_import_text("vless://not-a-uuid@example.com:443#x", None);
        assert!(report.profiles.is_empty());
        assert!(!report.errors.is_empty());
        assert!(!report.errors.join(" ").contains("not-a-uuid"), "errors must not echo credentials");
    }
}
