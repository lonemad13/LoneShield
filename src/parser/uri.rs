//! Parsers for share link URIs: vless, vmess, trojan, ss, hysteria2/hy2, tuic, wireguard/wg.

use crate::state::{
    new_id, now_ms, ProtocolConfig, RealityConfig, ServerNode, TlsConfig, TlsFragmentConfig,
    TransportConfig,
};
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, CONTROLS};
use serde_json::Value;
use std::collections::HashMap;
use url::Url;

pub fn decode_base64_flex(input: &str) -> Option<Vec<u8>> {
    let cleaned: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned.is_empty() {
        return None;
    }
    STANDARD
        .decode(&cleaned)
        .or_else(|_| STANDARD_NO_PAD.decode(&cleaned))
        .or_else(|_| URL_SAFE.decode(&cleaned))
        .or_else(|_| URL_SAFE_NO_PAD.decode(&cleaned))
        .ok()
}

pub fn decode_base64_string(input: &str) -> Option<String> {
    decode_base64_flex(input).and_then(|b| String::from_utf8(b).ok())
}

fn pct_decode(s: &str) -> String {
    percent_decode_str(s).decode_utf8_lossy().into_owned()
}

/// RFC 3986 query parser preserving literal `+` characters (critical for WireGuard/REALITY
/// Base64 keys where `application/x-www-form-urlencoded` would corrupt `+` into spaces).
fn query_map_ci(u: &Url) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Some(qs) = u.query() else {
        return map;
    };
    for pair in qs.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        let key = pct_decode(k).trim().to_ascii_lowercase();
        if !key.is_empty() {
            map.insert(key, pct_decode(v));
        }
    }
    map
}

fn parse_bool(val: Option<&String>) -> bool {
    matches!(
        val.map(|s| s.trim().to_ascii_lowercase()).as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

fn non_empty(val: Option<&String>) -> Option<String> {
    val.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn split_csv(val: Option<&String>) -> Vec<String> {
    val.map(|s| {
        s.split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect()
    })
    .unwrap_or_default()
}

/// Splits WebSocket `?ed=2048` early-data hint out of the path into sing-box fields.
pub fn split_ws_early_data(raw_path: Option<String>) -> (Option<String>, Option<u32>, Option<String>) {
    let Some(path) = raw_path else {
        return (None, None, None);
    };
    if let Some((base, query)) = path.split_once('?') {
        let mut ed: Option<u32> = None;
        let mut kept = Vec::new();
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k.eq_ignore_ascii_case("ed") {
                    if let Ok(n) = v.parse::<u32>() {
                        if n > 0 {
                            ed = Some(n);
                            continue;
                        }
                    }
                }
            }
            if !pair.is_empty() {
                kept.push(pair);
            }
        }
        let final_path = if kept.is_empty() {
            if base.is_empty() {
                "/".to_string()
            } else {
                base.to_string()
            }
        } else {
            format!("{base}?{}", kept.join("&"))
        };
        let header = ed.map(|_| "Sec-WebSocket-Protocol".to_string());
        (Some(final_path), ed, header)
    } else {
        (Some(path), None, None)
    }
}

fn parse_transport_from_query(q: &HashMap<String, String>) -> Result<TransportConfig, String> {
    let kind = q
        .get("type")
        .or_else(|| q.get("net"))
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "tcp".to_string());
    match kind.as_str() {
        "" | "tcp" | "raw" => {
            if let Some(ht) = q.get("headertype") {
                if !ht.eq_ignore_ascii_case("none") && !ht.trim().is_empty() {
                    return Err(format!("Unsupported TCP headerType: {ht}"));
                }
            }
            Ok(TransportConfig::Tcp)
        }
        "ws" | "websocket" => {
            let (path, max_early_data, default_eh) =
                split_ws_early_data(non_empty(q.get("path")));
            let early_data_header_name = non_empty(q.get("eh")).or(default_eh);
            Ok(TransportConfig::Ws {
                path,
                host: non_empty(q.get("host")),
                max_early_data,
                early_data_header_name,
            })
        }
        "grpc" => Ok(TransportConfig::Grpc {
            service_name: non_empty(q.get("servicename").or_else(|| q.get("path"))),
        }),
        "httpupgrade" => Ok(TransportConfig::HttpUpgrade {
            path: non_empty(q.get("path")),
            host: non_empty(q.get("host")),
        }),
        "http" | "h2" => Ok(TransportConfig::Http {
            path: non_empty(q.get("path")),
            host: non_empty(q.get("host")),
        }),
        "xhttp" | "splithttp" => Ok(TransportConfig::Xhttp {
            path: non_empty(q.get("path")),
            host: non_empty(q.get("host")),
            mode: non_empty(q.get("mode")),
        }),
        other => Err(format!("Unsupported transport type: {other}")),
    }
}

fn parse_tls_from_query(q: &HashMap<String, String>, default_tls: bool) -> Result<TlsConfig, String> {
    let sec = non_empty(q.get("security"))
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| if default_tls { "tls".into() } else { "none".into() });

    let insecure = parse_bool(
        q.get("allowinsecure")
            .or_else(|| q.get("insecure"))
            .or_else(|| q.get("allow_insecure")),
    );
    let sni = non_empty(q.get("sni").or_else(|| q.get("peer")));
    let fp = non_empty(q.get("fp"));
    let alpn = split_csv(q.get("alpn"));
    let fragment = if parse_bool(q.get("fragment")) {
        Some(TlsFragmentConfig {
            enabled: true,
            fallback_delay: non_empty(q.get("fragment_fallback_delay")),
        })
    } else {
        None
    };

    match sec.as_str() {
        "" | "none" => Ok(TlsConfig::default()),
        "tls" | "xtls" => Ok(TlsConfig {
            enabled: true,
            server_name: sni,
            insecure,
            alpn,
            fingerprint: fp,
            reality: None,
            fragment,
        }),
        "reality" => {
            let pbk = non_empty(q.get("pbk"))
                .ok_or_else(|| "REALITY link is missing public key (pbk)".to_string())?;
            let sid = non_empty(q.get("sid"));
            Ok(TlsConfig {
                enabled: true,
                server_name: sni,
                insecure: false,
                alpn: Vec::new(), // REALITY does not negotiate custom ALPN in sing-box
                fingerprint: Some(fp.unwrap_or_else(|| "chrome".to_string())),
                reality: Some(RealityConfig {
                    public_key: pbk,
                    short_id: sid,
                }),
                fragment: None,
            })
        }
        other => Err(format!("Unsupported TLS security mode: {other}")),
    }
}

fn extract_host_port_default(u: &Url, default_port: Option<u16>) -> Result<(String, u16), String> {
    let host = u
        .host_str()
        .ok_or_else(|| "Link is missing host".to_string())?
        .trim_matches(['[', ']'])
        .to_string();
    let port = u
        .port()
        .or(default_port)
        .ok_or_else(|| "Link is missing port".to_string())?;
    Ok((host, port))
}

fn extract_host_port(u: &Url) -> Result<(String, u16), String> {
    extract_host_port_default(u, None)
}

fn extract_name(u: &Url, fallback: &str) -> String {
    u.fragment()
        .map(pct_decode)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

pub fn parse_uri(line: &str, subscription_id: Option<String>) -> Result<ServerNode, String> {
    let trimmed = line.trim();
    let lower = trimmed.to_ascii_lowercase();
    let mut node = if lower.starts_with("vless://") {
        parse_vless(trimmed)?
    } else if lower.starts_with("vmess://") {
        parse_vmess(trimmed)?
    } else if lower.starts_with("trojan://") {
        parse_trojan(trimmed)?
    } else if lower.starts_with("ss://") {
        parse_shadowsocks(trimmed)?
    } else if lower.starts_with("hysteria2://") || lower.starts_with("hy2://") {
        parse_hysteria2(trimmed)?
    } else if lower.starts_with("tuic://") {
        parse_tuic(trimmed)?
    } else if lower.starts_with("wireguard://") || lower.starts_with("wg://") {
        parse_wireguard(trimmed)?
    } else {
        return Err("Unsupported link scheme".into());
    };
    node.subscription_id = subscription_id;
    node.validate()?;
    Ok(node)
}

fn parse_vless(raw: &str) -> Result<ServerNode, String> {
    let u = Url::parse(raw).map_err(|e| format!("Invalid VLESS URI: {e}"))?;
    let (server, port) = extract_host_port(&u)?;
    let uuid = pct_decode(u.username());
    let q = query_map_ci(&u);
    if let Some(enc) = q.get("encryption") {
        if !enc.is_empty() && !enc.eq_ignore_ascii_case("none") {
            return Err(format!("Unsupported VLESS encryption: {enc}"));
        }
    }
    let transport = parse_transport_from_query(&q)?;
    let tls = parse_tls_from_query(&q, false)?;
    let flow = non_empty(q.get("flow"));
    let packet_encoding = non_empty(q.get("packetencoding").or_else(|| q.get("packet_encoding")));
    let name = extract_name(&u, &format!("VLESS {server}:{port}"));
    Ok(ServerNode {
        id: new_id(),
        name,
        server,
        port,
        protocol: ProtocolConfig::Vless {
            uuid,
            flow,
            packet_encoding,
        },
        transport,
        tls,
        subscription_id: None,
        favorite: false,
        created_at: now_ms(),
    })
}

fn parse_trojan(raw: &str) -> Result<ServerNode, String> {
    let u = Url::parse(raw).map_err(|e| format!("Invalid Trojan URI: {e}"))?;
    let (server, port) = extract_host_port(&u)?;
    // Preserve passwords containing ':' (Url splits user:pass into username & password).
    let password = match u.password() {
        Some(p) => format!("{}:{}", pct_decode(u.username()), pct_decode(p)),
        None => pct_decode(u.username()),
    };
    let q = query_map_ci(&u);
    let transport = parse_transport_from_query(&q)?;
    let tls = parse_tls_from_query(&q, true)?;
    let name = extract_name(&u, &format!("Trojan {server}:{port}"));
    Ok(ServerNode {
        id: new_id(),
        name,
        server,
        port,
        protocol: ProtocolConfig::Trojan { password },
        transport,
        tls,
        subscription_id: None,
        favorite: false,
        created_at: now_ms(),
    })
}

fn parse_vmess(raw: &str) -> Result<ServerNode, String> {
    let raw_body = &raw["vmess://".len()..];
    let (body, frag_name) = match raw_body.split_once('#') {
        Some((b, f)) => {
            let decoded_f = pct_decode(f).trim().to_string();
            (b, (!decoded_f.is_empty()).then_some(decoded_f))
        }
        None => (raw_body, None),
    };
    let decoded = decode_base64_string(body)
        .ok_or_else(|| "VMess payload is not valid base64 JSON".to_string())?;
    let v: Value =
        serde_json::from_str(&decoded).map_err(|e| format!("Invalid VMess JSON: {e}"))?;

    let str_field = |k: &str| -> Option<String> {
        v.get(k)
            .and_then(|x| x.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let server = str_field("add")
        .map(|s| s.trim_matches(['[', ']']).to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "VMess missing server (add)".to_string())?;
    let port: u16 = match v.get("port") {
        Some(Value::Number(n)) => n
            .as_u64()
            .and_then(|p| u16::try_from(p).ok())
            .ok_or_else(|| "Invalid VMess port".to_string())?,
        Some(Value::String(s)) => s
            .trim()
            .parse::<u16>()
            .map_err(|_| "Invalid VMess port".to_string())?,
        _ => return Err("VMess missing port".into()),
    };
    let uuid = str_field("id").ok_or_else(|| "VMess missing UUID (id)".to_string())?;
    let alter_id: u16 = match v.get("aid") {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0).min(u16::MAX as u64) as u16,
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    };
    let security = str_field("scy")
        .or_else(|| str_field("security"))
        .unwrap_or_else(|| "auto".to_string());
    let net = str_field("net")
        .unwrap_or_else(|| "tcp".to_string())
        .to_ascii_lowercase();
    let host = str_field("host");
    let path = str_field("path");

    let transport = match net.as_str() {
        "" | "tcp" | "raw" => {
            if let Some(ht) = str_field("type") {
                if !ht.eq_ignore_ascii_case("none") {
                    return Err(format!("Unsupported VMess TCP header type: {ht}"));
                }
            }
            TransportConfig::Tcp
        }
        "ws" | "websocket" => {
            let (clean_path, max_early_data, default_eh) = split_ws_early_data(path);
            let early_data_header_name = str_field("eh").or(default_eh);
            TransportConfig::Ws {
                path: clean_path,
                host: host.clone(),
                max_early_data,
                early_data_header_name,
            }
        }
        "grpc" => TransportConfig::Grpc { service_name: path },
        "httpupgrade" => TransportConfig::HttpUpgrade {
            path,
            host: host.clone(),
        },
        "h2" | "http" => TransportConfig::Http {
            path,
            host: host.clone(),
        },
        "xhttp" | "splithttp" => TransportConfig::Xhttp {
            path,
            host: host.clone(),
            mode: str_field("mode"),
        },
        other => return Err(format!("Unsupported VMess transport: {other}")),
    };

    let tls_enabled = match v.get("tls") {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0) != 0,
        Some(Value::String(s)) => {
            let t = s.trim();
            t.eq_ignore_ascii_case("tls") || t == "1" || t.eq_ignore_ascii_case("true")
        }
        _ => false,
    };
    let sni = str_field("sni");
    let alpn: Vec<String> = match v.get("alpn") {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
            .filter(|s| !s.is_empty())
            .collect(),
        Some(Value::String(s)) => s
            .split(',')
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect(),
        _ => Vec::new(),
    };
    let insecure = v
        .get("allowInsecure")
        .or_else(|| v.get("skip-cert-verify"))
        .or_else(|| v.get("insecure"))
        .map(|x| match x {
            Value::Bool(b) => *b,
            Value::Number(n) => n.as_u64().unwrap_or(0) != 0,
            Value::String(s) => matches!(s.to_ascii_lowercase().as_str(), "1" | "true" | "yes"),
            _ => false,
        })
        .unwrap_or(false);

    let tls = if tls_enabled {
        TlsConfig {
            enabled: true,
            server_name: sni,
            insecure,
            alpn,
            fingerprint: str_field("fp"),
            reality: None,
            fragment: None,
        }
    } else {
        TlsConfig::default()
    };

    let name = str_field("ps")
        .or(frag_name)
        .unwrap_or_else(|| format!("VMess {server}:{port}"));
    Ok(ServerNode {
        id: new_id(),
        name,
        server,
        port,
        protocol: ProtocolConfig::Vmess {
            uuid,
            security,
            alter_id,
        },
        transport,
        tls,
        subscription_id: None,
        favorite: false,
        created_at: now_ms(),
    })
}

fn parse_shadowsocks(raw: &str) -> Result<ServerNode, String> {
    let body = &raw["ss://".len()..];
    let (before_frag, frag) = match body.split_once('#') {
        Some((a, b)) => (a, Some(pct_decode(b))),
        None => (body, None),
    };
    let (main_part, query_part) = match before_frag.split_once('?') {
        Some((a, b)) => (a, Some(b)),
        None => (before_frag, None),
    };

    let mut udp_over_tcp = false;
    if let Some(qs) = query_part {
        for pair in qs.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k.eq_ignore_ascii_case("plugin") && !v.trim().is_empty() {
                    return Err("Shadowsocks SIP003 plugins are not supported".into());
                }
                if k.eq_ignore_ascii_case("uot") && (v == "1" || v.eq_ignore_ascii_case("true")) {
                    udp_over_tcp = true;
                }
            }
        }
    }

    let (method, password, server, port) = if let Some((userinfo, hostport)) = main_part.rsplit_once('@')
    {
        // Percent-decode SIP002 userinfo BEFORE attempting base64 decode or method:pass split.
        let decoded_ui = pct_decode(userinfo);
        let creds = if decoded_ui.contains(':') {
            decoded_ui
        } else {
            decode_base64_string(&decoded_ui)
                .ok_or_else(|| "Invalid Shadowsocks credentials".to_string())?
        };
        let (m, p) = creds
            .split_once(':')
            .ok_or_else(|| "Shadowsocks credentials must be method:password".to_string())?;
        let (h, pt) = split_host_port(hostport)?;
        (m.to_string(), p.to_string(), h, pt)
    } else {
        // Legacy full-base64 form: ss://base64(method:password@host:port)
        let clean_b64 = pct_decode(main_part.trim_end_matches('/'));
        let decoded = decode_base64_string(&clean_b64)
            .ok_or_else(|| "Invalid legacy Shadowsocks base64 URI".to_string())?;
        let (creds, hostport) = decoded
            .rsplit_once('@')
            .ok_or_else(|| "Invalid legacy Shadowsocks format".to_string())?;
        let (m, p) = creds
            .split_once(':')
            .ok_or_else(|| "Shadowsocks credentials must be method:password".to_string())?;
        let (h, pt) = split_host_port(hostport)?;
        (m.to_string(), p.to_string(), h, pt)
    };

    let name = frag
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("SS {server}:{port}"));

    Ok(ServerNode {
        id: new_id(),
        name,
        server,
        port,
        protocol: ProtocolConfig::Shadowsocks {
            method,
            password,
            udp_over_tcp,
        },
        transport: TransportConfig::Tcp,
        tls: TlsConfig::default(),
        subscription_id: None,
        favorite: false,
        created_at: now_ms(),
    })
}

fn parse_hysteria2(raw: &str) -> Result<ServerNode, String> {
    // Normalize hy2:// to hysteria2:// and escape unencoded '/', '+', or extra '@' in the
    // password segment before the final '@' prior to '?'/'#' so Url::parse never splits password.
    let without_scheme = if raw.len() >= 6 && raw[..6].eq_ignore_ascii_case("hy2://") {
        &raw[6..]
    } else if raw.len() >= 12 && raw[..12].eq_ignore_ascii_case("hysteria2://") {
        &raw[12..]
    } else {
        raw
    };
    let head_end = without_scheme
        .find(['?', '#'])
        .unwrap_or(without_scheme.len());
    let (auth_and_host, tail) = without_scheme.split_at(head_end);
    let normalized = if let Some((userinfo, hostport)) = auth_and_host.rsplit_once('@') {
        let safe_user = userinfo
            .replace('/', "%2F")
            .replace('+', "%2B")
            .replace('@', "%40");
        format!("hysteria2://{safe_user}@{hostport}{tail}")
    } else {
        format!("hysteria2://{without_scheme}")
    };
    let u = Url::parse(&normalized).map_err(|e| format!("Invalid Hysteria2 URI: {e}"))?;
    let (server, port) = extract_host_port_default(&u, Some(443))?;
    let password = match u.password() {
        Some(p) => format!("{}:{}", pct_decode(u.username()), pct_decode(p)),
        None => pct_decode(u.username()),
    };
    let q = query_map_ci(&u);
    let obfs_type = non_empty(q.get("obfs")).filter(|s| !s.eq_ignore_ascii_case("none"));
    let obfs_password = non_empty(q.get("obfs-password").or_else(|| q.get("obfspassword")));
    let up_mbps = q.get("upmbps").and_then(|s| s.parse().ok()).filter(|&n| n > 0);
    let down_mbps = q.get("downmbps").and_then(|s| s.parse().ok()).filter(|&n| n > 0);

    let tls = TlsConfig {
        enabled: true,
        server_name: non_empty(q.get("sni").or_else(|| q.get("peer"))),
        insecure: parse_bool(q.get("insecure").or_else(|| q.get("allowinsecure"))),
        alpn: split_csv(q.get("alpn")),
        fingerprint: None,
        reality: None,
        fragment: None,
    };

    let name = extract_name(&u, &format!("Hysteria2 {server}:{port}"));
    Ok(ServerNode {
        id: new_id(),
        name,
        server,
        port,
        protocol: ProtocolConfig::Hysteria2 {
            password,
            obfs_type,
            obfs_password,
            up_mbps,
            down_mbps,
        },
        transport: TransportConfig::Tcp,
        tls,
        subscription_id: None,
        favorite: false,
        created_at: now_ms(),
    })
}

fn parse_tuic(raw: &str) -> Result<ServerNode, String> {
    let u = Url::parse(raw).map_err(|e| format!("Invalid TUIC URI: {e}"))?;
    let (server, port) = extract_host_port(&u)?;
    let uuid = pct_decode(u.username());
    let password = u.password().map(pct_decode).unwrap_or_default();
    let q = query_map_ci(&u);
    let congestion_control = non_empty(q.get("congestion_control"));
    let udp_relay_mode = non_empty(q.get("udp_relay_mode"));

    let tls = TlsConfig {
        enabled: true,
        server_name: non_empty(q.get("sni")),
        insecure: parse_bool(
            q.get("allow_insecure")
                .or_else(|| q.get("allowinsecure"))
                .or_else(|| q.get("insecure")),
        ),
        alpn: {
            let list = split_csv(q.get("alpn"));
            if list.is_empty() {
                vec!["h3".to_string()]
            } else {
                list
            }
        },
        fingerprint: None,
        reality: None,
        fragment: None,
    };

    let name = extract_name(&u, &format!("TUIC {server}:{port}"));
    Ok(ServerNode {
        id: new_id(),
        name,
        server,
        port,
        protocol: ProtocolConfig::Tuic {
            uuid,
            password,
            congestion_control,
            udp_relay_mode,
        },
        transport: TransportConfig::Tcp,
        tls,
        subscription_id: None,
        favorite: false,
        created_at: now_ms(),
    })
}

fn decode_wireguard_reserved(raw: &str) -> Result<Vec<u8>, String> {
    let s = raw.trim();
    if s.contains(',') {
        let nums: Result<Vec<u8>, _> = s.split(',').map(|x| x.trim().parse::<u8>()).collect();
        let v = nums.map_err(|_| format!("Invalid WireGuard reserved bytes: {s}"))?;
        if v.len() == 3 {
            return Ok(v);
        }
        return Err(format!("WireGuard reserved must contain 3 bytes: {s}"));
    }
    let decoded = decode_base64_flex(s)
        .ok_or_else(|| format!("Invalid Base64 WireGuard reserved value: {s}"))?;
    if decoded.len() == 3 {
        Ok(decoded)
    } else {
        Err(format!(
            "WireGuard reserved Base64 must decode to 3 bytes (got {})",
            decoded.len()
        ))
    }
}

fn parse_wireguard(raw: &str) -> Result<ServerNode, String> {
    let without_scheme = if raw.len() >= 5 && raw[..5].eq_ignore_ascii_case("wg://") {
        &raw[5..]
    } else if raw.len() >= 12 && raw[..12].eq_ignore_ascii_case("wireguard://") {
        &raw[12..]
    } else {
        raw
    };
    // Base64 WireGuard private keys may contain unencoded `/` or `+` before `@`,
    // which would confuse `Url::parse`. Encode ONLY raw `/` and `+` (never double-encoding `%`).
    let normalized = if let Some((userinfo, rest)) = without_scheme.split_once('@') {
        let encoded_user = userinfo.replace('+', "%2B").replace('/', "%2F");
        format!("wireguard://{encoded_user}@{rest}")
    } else {
        format!("wireguard://{without_scheme}")
    };
    let u = Url::parse(&normalized).map_err(|e| format!("Invalid WireGuard URI: {e}"))?;
    let (server, port) = extract_host_port(&u)?;
    let private_key = pct_decode(u.username());
    let q = query_map_ci(&u);
    let peer_public_key = non_empty(q.get("publickey").or_else(|| q.get("peer_public_key")))
        .ok_or_else(|| "WireGuard URI is missing publickey".to_string())?;
    let pre_shared_key = non_empty(q.get("presharedkey").or_else(|| q.get("psk")));
    let raw_addresses = split_csv(q.get("address"));
    let mut local_addresses = Vec::new();
    for addr in raw_addresses {
        local_addresses.push(crate::core::singbox::normalize_wg_cidr(&addr)?);
    }
    if local_addresses.is_empty() {
        local_addresses.push("172.16.0.2/32".to_string());
    }
    let reserved = match non_empty(q.get("reserved")) {
        Some(r) => Some(decode_wireguard_reserved(&r)?),
        None => None,
    };
    let mtu = q.get("mtu").and_then(|s| s.parse().ok());
    let name = extract_name(&u, &format!("WireGuard {server}:{port}"));

    Ok(ServerNode {
        id: new_id(),
        name,
        server,
        port,
        protocol: ProtocolConfig::WireGuard {
            private_key,
            peer_public_key,
            pre_shared_key,
            local_addresses,
            reserved,
            mtu,
        },
        transport: TransportConfig::Tcp,
        tls: TlsConfig::default(),
        subscription_id: None,
        favorite: false,
        created_at: now_ms(),
    })
}

fn split_host_port(hp: &str) -> Result<(String, u16), String> {
    let hp = hp.trim().trim_end_matches('/');
    if let Some(rest) = hp.strip_prefix('[') {
        let (h, port_str) = rest
            .split_once("]:")
            .ok_or_else(|| format!("Invalid IPv6 host:port: {hp}"))?;
        let port = port_str
            .parse::<u16>()
            .map_err(|_| format!("Invalid port: {port_str}"))?;
        Ok((h.to_string(), port))
    } else {
        let (h, port_str) = hp
            .rsplit_once(':')
            .ok_or_else(|| format!("Missing port in {hp}"))?;
        let port = port_str
            .parse::<u16>()
            .map_err(|_| format!("Invalid port: {port_str}"))?;
        Ok((h.to_string(), port))
    }
}

const URI_COMPONENT_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'&')
    .add(b'+')
    .add(b'/')
    .add(b':')
    .add(b'<')
    .add(b'=')
    .add(b'>')
    .add(b'?')
    .add(b'@')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

fn pct_encode(s: &str) -> String {
    utf8_percent_encode(s, URI_COMPONENT_SET).to_string()
}

fn format_host_port(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

fn push_query(pairs: &mut Vec<String>, key: &str, val: &str) {
    if !val.is_empty() {
        pairs.push(format!("{key}={}", pct_encode(val)));
    }
}

fn append_transport_query(pairs: &mut Vec<String>, transport: &TransportConfig) {
    match transport {
        TransportConfig::Tcp => push_query(pairs, "type", "tcp"),
        TransportConfig::Ws {
            path,
            host,
            max_early_data,
            early_data_header_name,
        } => {
            push_query(pairs, "type", "ws");
            if path.is_some() || max_early_data.is_some_and(|ed| ed > 0) {
                let mut full_path = path.clone().unwrap_or_else(|| "/".to_string());
                if let Some(ed) = max_early_data {
                    if *ed > 0 {
                        if full_path.contains('?') {
                            full_path.push_str(&format!("&ed={ed}"));
                        } else {
                            full_path.push_str(&format!("?ed={ed}"));
                        }
                    }
                }
                push_query(pairs, "path", &full_path);
            }
            if let Some(eh) = early_data_header_name {
                if !eh.eq_ignore_ascii_case("Sec-WebSocket-Protocol") {
                    push_query(pairs, "eh", eh);
                }
            }
            if let Some(h) = host {
                push_query(pairs, "host", h);
            }
        }
        TransportConfig::Grpc { service_name } => {
            push_query(pairs, "type", "grpc");
            if let Some(sn) = service_name {
                push_query(pairs, "serviceName", sn);
            }
        }
        TransportConfig::HttpUpgrade { path, host } => {
            push_query(pairs, "type", "httpupgrade");
            if let Some(p) = path {
                push_query(pairs, "path", p);
            }
            if let Some(h) = host {
                push_query(pairs, "host", h);
            }
        }
        TransportConfig::Http { path, host } => {
            push_query(pairs, "type", "http");
            if let Some(p) = path {
                push_query(pairs, "path", p);
            }
            if let Some(h) = host {
                push_query(pairs, "host", h);
            }
        }
        TransportConfig::Xhttp { path, host, mode } => {
            push_query(pairs, "type", "xhttp");
            if let Some(p) = path {
                push_query(pairs, "path", p);
            }
            if let Some(h) = host {
                push_query(pairs, "host", h);
            }
            if let Some(m) = mode {
                push_query(pairs, "mode", m);
            }
        }
    }
}

fn append_tls_query(pairs: &mut Vec<String>, tls: &TlsConfig) {
    if !tls.enabled {
        push_query(pairs, "security", "none");
        return;
    }
    if let Some(r) = &tls.reality {
        push_query(pairs, "security", "reality");
        push_query(pairs, "pbk", &r.public_key);
        if let Some(sid) = &r.short_id {
            push_query(pairs, "sid", sid);
        }
    } else {
        push_query(pairs, "security", "tls");
        if tls.insecure {
            push_query(pairs, "allowInsecure", "1");
        }
        if !tls.alpn.is_empty() {
            push_query(pairs, "alpn", &tls.alpn.join(","));
        }
        if let Some(frag) = &tls.fragment {
            if frag.enabled {
                push_query(pairs, "fragment", "1");
                if let Some(d) = &frag.fallback_delay {
                    push_query(pairs, "fragment_fallback_delay", d);
                }
            }
        }
    }
    if let Some(sni) = &tls.server_name {
        push_query(pairs, "sni", sni);
    }
    if let Some(fp) = &tls.fingerprint {
        push_query(pairs, "fp", fp);
    }
}

fn finalize_uri(scheme: &str, userinfo: &str, host: &str, port: u16, pairs: &[String], name: &str) -> String {
    let mut uri = format!("{scheme}://{userinfo}@{}", format_host_port(host, port));
    if !pairs.is_empty() {
        uri.push('?');
        uri.push_str(&pairs.join("&"));
    }
    if !name.trim().is_empty() {
        uri.push('#');
        uri.push_str(&pct_encode(name.trim()));
    }
    uri
}

/// Encodes any `ServerNode` back into a standard shareable URI (`vless://`, `vmess://`,
/// `trojan://`, `ss://`, `hysteria2://`, `tuic://`, `wireguard://`) suitable for Copy & QR codes.
pub fn encode_uri(node: &ServerNode) -> String {
    match &node.protocol {
        ProtocolConfig::Vless {
            uuid,
            flow,
            packet_encoding,
        } => {
            let mut pairs = Vec::new();
            push_query(&mut pairs, "encryption", "none");
            append_transport_query(&mut pairs, &node.transport);
            append_tls_query(&mut pairs, &node.tls);
            if let Some(f) = flow {
                push_query(&mut pairs, "flow", f);
            }
            if let Some(pe) = packet_encoding {
                push_query(&mut pairs, "packetEncoding", pe);
            }
            finalize_uri("vless", &pct_encode(uuid), &node.server, node.port, &pairs, &node.name)
        }
        ProtocolConfig::Vmess {
            uuid,
            security,
            alter_id,
        } => {
            let (net, host, path, xhttp_mode, ws_eh) = match &node.transport {
                TransportConfig::Tcp => ("tcp", String::new(), String::new(), None, None),
                TransportConfig::Ws {
                    path,
                    host,
                    max_early_data,
                    early_data_header_name,
                } => {
                    let mut p = if path.is_some() || max_early_data.is_some_and(|ed| ed > 0) {
                        path.clone().unwrap_or_else(|| "/".to_string())
                    } else {
                        String::new()
                    };
                    if let Some(ed) = max_early_data {
                        if *ed > 0 {
                            if p.contains('?') {
                                p.push_str(&format!("&ed={ed}"));
                            } else {
                                p.push_str(&format!("?ed={ed}"));
                            }
                        }
                    }
                    let eh = early_data_header_name
                        .as_deref()
                        .filter(|h| !h.eq_ignore_ascii_case("Sec-WebSocket-Protocol"))
                        .map(ToString::to_string);
                    ("ws", host.clone().unwrap_or_default(), p, None, eh)
                }
                TransportConfig::Grpc { service_name } => (
                    "grpc",
                    String::new(),
                    service_name.clone().unwrap_or_default(),
                    None,
                    None,
                ),
                TransportConfig::HttpUpgrade { path, host } => (
                    "httpupgrade",
                    host.clone().unwrap_or_default(),
                    path.clone().unwrap_or_default(),
                    None,
                    None,
                ),
                TransportConfig::Http { path, host } => (
                    "h2",
                    host.clone().unwrap_or_default(),
                    path.clone().unwrap_or_default(),
                    None,
                    None,
                ),
                TransportConfig::Xhttp { path, host, mode } => (
                    "xhttp",
                    host.clone().unwrap_or_default(),
                    path.clone().unwrap_or_default(),
                    mode.clone(),
                    None,
                ),
            };
            let mut payload = serde_json::json!({
                "v": "2",
                "ps": node.name,
                "add": node.server,
                "port": node.port.to_string(),
                "id": uuid,
                "aid": alter_id.to_string(),
                "scy": security,
                "net": net,
                "type": "none",
                "host": host,
                "path": path,
                "tls": if node.tls.enabled { "tls" } else { "" },
                "sni": node.tls.server_name.clone().unwrap_or_default(),
                "alpn": node.tls.alpn.join(","),
                "fp": node.tls.fingerprint.clone().unwrap_or_default(),
                "allowInsecure": node.tls.insecure,
            });
            if let Some(obj) = payload.as_object_mut() {
                if let Some(m) = xhttp_mode {
                    obj.insert("mode".into(), Value::String(m));
                }
                if let Some(eh) = ws_eh {
                    obj.insert("eh".into(), Value::String(eh));
                }
            }
            format!("vmess://{}", STANDARD.encode(payload.to_string().as_bytes()))
        }
        ProtocolConfig::Trojan { password } => {
            let mut pairs = Vec::new();
            append_transport_query(&mut pairs, &node.transport);
            append_tls_query(&mut pairs, &node.tls);
            finalize_uri(
                "trojan",
                &pct_encode(password),
                &node.server,
                node.port,
                &pairs,
                &node.name,
            )
        }
        ProtocolConfig::Shadowsocks {
            method,
            password,
            udp_over_tcp,
        } => {
            let userinfo = URL_SAFE_NO_PAD.encode(format!("{method}:{password}").as_bytes());
            let mut pairs = Vec::new();
            if *udp_over_tcp {
                push_query(&mut pairs, "uot", "1");
            }
            finalize_uri("ss", &userinfo, &node.server, node.port, &pairs, &node.name)
        }
        ProtocolConfig::Hysteria2 {
            password,
            obfs_type,
            obfs_password,
            up_mbps,
            down_mbps,
        } => {
            let mut pairs = Vec::new();
            if let Some(sni) = &node.tls.server_name {
                push_query(&mut pairs, "sni", sni);
            }
            if node.tls.insecure {
                push_query(&mut pairs, "insecure", "1");
            }
            if !node.tls.alpn.is_empty() {
                push_query(&mut pairs, "alpn", &node.tls.alpn.join(","));
            }
            if let Some(ot) = obfs_type {
                push_query(&mut pairs, "obfs", ot);
            }
            if let Some(op) = obfs_password {
                push_query(&mut pairs, "obfs-password", op);
            }
            if let Some(up) = up_mbps {
                push_query(&mut pairs, "upmbps", &up.to_string());
            }
            if let Some(dn) = down_mbps {
                push_query(&mut pairs, "downmbps", &dn.to_string());
            }
            finalize_uri(
                "hysteria2",
                &pct_encode(password),
                &node.server,
                node.port,
                &pairs,
                &node.name,
            )
        }
        ProtocolConfig::Tuic {
            uuid,
            password,
            congestion_control,
            udp_relay_mode,
        } => {
            let userinfo = if password.is_empty() {
                pct_encode(uuid)
            } else {
                format!("{}:{}", pct_encode(uuid), pct_encode(password))
            };
            let mut pairs = Vec::new();
            if let Some(sni) = &node.tls.server_name {
                push_query(&mut pairs, "sni", sni);
            }
            if node.tls.insecure {
                push_query(&mut pairs, "allow_insecure", "1");
            }
            if !node.tls.alpn.is_empty() {
                push_query(&mut pairs, "alpn", &node.tls.alpn.join(","));
            }
            if let Some(cc) = congestion_control {
                push_query(&mut pairs, "congestion_control", cc);
            }
            if let Some(urm) = udp_relay_mode {
                push_query(&mut pairs, "udp_relay_mode", urm);
            }
            finalize_uri("tuic", &userinfo, &node.server, node.port, &pairs, &node.name)
        }
        ProtocolConfig::WireGuard {
            private_key,
            peer_public_key,
            pre_shared_key,
            local_addresses,
            reserved,
            mtu,
        } => {
            let mut pairs = Vec::new();
            push_query(&mut pairs, "publickey", peer_public_key);
            if let Some(psk) = pre_shared_key {
                push_query(&mut pairs, "presharedkey", psk);
            }
            if !local_addresses.is_empty() {
                push_query(&mut pairs, "address", &local_addresses.join(","));
            }
            if let Some(res) = reserved {
                let s: Vec<String> = res.iter().map(|b| b.to_string()).collect();
                push_query(&mut pairs, "reserved", &s.join(","));
            }
            if let Some(m) = mtu {
                push_query(&mut pairs, "mtu", &m.to_string());
            }
            finalize_uri(
                "wireguard",
                &pct_encode(private_key),
                &node.server,
                node.port,
                &pairs,
                &node.name,
            )
        }
    }
}

/// Returns true when `host` is a non-routable / panel-info placeholder (e.g. `0`, `0.0.0.0`,
/// `::`, or — inside remote HTTP subscriptions — `127.0.0.1`, `localhost`, or bare single-word labels).
pub fn is_placeholder_host(host: &str, is_subscription: bool) -> bool {
    let h = host.trim().trim_matches(['[', ']']).to_ascii_lowercase();
    if h.is_empty() || h == "0" || h == "0.0.0.0" || h == "::" || h == "::0" {
        return true;
    }
    if let Ok(ip) = h.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => {
                v4.is_unspecified() || v4.octets()[0] == 0 || (is_subscription && v4.is_loopback())
            }
            std::net::IpAddr::V6(v6) => v6.is_unspecified() || (is_subscription && v6.is_loopback()),
        };
    }
    is_subscription && (h == "localhost" || !h.contains('.'))
}

/// Detects non-connectable panel informational nodes (such as Marzban/X-UI `0:100` version, quota,
/// expiry, or service-name banners) so they are shown cleanly as subscription notices instead of
/// colliding on deduplication or failing latency probes.
pub fn is_placeholder_info_node(node: &ServerNode, is_subscription: bool) -> bool {
    if node.port == 0 || is_placeholder_host(&node.server, is_subscription) {
        return true;
    }
    if is_subscription {
        let host = node.server.trim();
        let zero_uuid = match &node.protocol {
            ProtocolConfig::Vless { uuid, .. }
            | ProtocolConfig::Vmess { uuid, .. }
            | ProtocolConfig::Tuic { uuid, .. } => {
                uuid.trim() == "00000000-0000-0000-0000-000000000000"
            }
            _ => false,
        };
        if zero_uuid && (matches!(node.port, 0 | 1 | 100) || host == "1.1.1.1" || host == "8.8.8.8")
        {
            return true;
        }
    }
    false
}

/// Returns the human-readable notice text from a placeholder node, ignoring auto-generated
/// fallback labels like `"VMess 0:100"`.
pub fn extract_meaningful_notice_name(node: &ServerNode) -> Option<String> {
    let trimmed = node.name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let fallback = format!("{} {}", node.protocol.protocol_label(), node.address_display());
    if trimmed.eq_ignore_ascii_case(&fallback) {
        return None;
    }
    Some(trimmed.to_string())
}

/// Fallback extractor for panel info URIs that failed strict proxy validation (e.g. `port: 0`,
/// empty/dummy UUID `"0"`, or `vless://0@0:100#v3.3.1 | ...`), recovering their display remark.
pub fn extract_placeholder_remark(line: &str, is_subscription: bool) -> Option<String> {
    let trimmed = line.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("vmess://") {
        let raw_body = &trimmed["vmess://".len()..];
        let (body, frag_name) = match raw_body.split_once('#') {
            Some((b, f)) => {
                let decoded_f = pct_decode(f).trim().to_string();
                (b, (!decoded_f.is_empty()).then_some(decoded_f))
            }
            None => (raw_body, None),
        };
        let decoded = decode_base64_string(body)?;
        let v: Value = serde_json::from_str(&decoded).ok()?;
        let add = v
            .get("add")
            .and_then(|x| x.as_str())
            .map(str::trim)
            .unwrap_or("");
        let port_num = match v.get("port") {
            Some(Value::Number(n)) => n.as_u64(),
            Some(Value::String(s)) => s.trim().parse::<u64>().ok(),
            _ => None,
        };
        let port_zero = matches!(port_num, None | Some(0));
        let dummy_id = matches!(
            v.get("id").and_then(|x| x.as_str()).map(str::trim),
            None | Some("") | Some("0") | Some("00000000-0000-0000-0000-000000000000")
        );
        let dummy_combo = dummy_id
            && (is_subscription
                && (matches!(port_num, Some(1 | 100)) || add == "1.1.1.1" || add == "8.8.8.8"));
        if is_placeholder_host(add, is_subscription) || port_zero || dummy_combo {
            return v
                .get("ps")
                .and_then(|x| x.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .or(frag_name);
        }
        return None;
    }

    let known_scheme = [
        "vless://",
        "trojan://",
        "ss://",
        "hysteria2://",
        "hy2://",
        "tuic://",
        "wireguard://",
        "wg://",
    ]
    .iter()
    .any(|p| lower.starts_with(p));
    if !known_scheme {
        return None;
    }
    let (before_frag, frag) = trimmed.split_once('#')?;
    let remark = pct_decode(frag).trim().to_string();
    if remark.is_empty() {
        return None;
    }
    // Support legacy full-base64 `ss://base64(method:pass@0:100)#Remark` info placeholders!
    if lower.starts_with("ss://") && !before_frag.contains('@') {
        let body = before_frag["ss://".len()..]
            .split('?')
            .next()
            .unwrap_or("")
            .trim_end_matches('/');
        if let Some(decoded) = decode_base64_string(&pct_decode(body)) {
            if let Some((_, hostport)) = decoded.rsplit_once('@') {
                let (h, p) = match split_host_port(hostport) {
                    Ok((h, p)) => (h, Some(p)),
                    Err(_) => (hostport.split(':').next().unwrap_or("").to_string(), None),
                };
                if is_placeholder_host(&h, is_subscription) || p == Some(0) {
                    return Some(remark);
                }
            }
        }
    }
    if let Ok(u) = Url::parse(before_frag) {
        let host = u.host_str().unwrap_or("");
        let port = u.port();
        let port_zero = port == Some(0);
        let user = pct_decode(u.username());
        let dummy_uuid_user = (lower.starts_with("vless://") || lower.starts_with("tuic://"))
            && matches!(
                user.trim(),
                "" | "0" | "00000000-0000-0000-0000-000000000000"
            )
            && is_subscription
            && (matches!(port, Some(0 | 1 | 100)) || host == "1.1.1.1" || host == "8.8.8.8");
        if is_placeholder_host(host, is_subscription) || port_zero || dummy_uuid_user {
            return Some(remark);
        }
    } else if before_frag.contains("@0:")
        || before_frag.contains("@0.0.0.0:")
        || (is_subscription && before_frag.contains("@127.0.0.1:"))
        || before_frag.ends_with(":0")
        || before_frag.contains(":0?")
    {
        return Some(remark);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_vless_reality_and_ws_early_data() {
        let link = "vless://11111111-2222-3333-4444-555555555555@edge.example.com:443?type=ws&path=%2Fws%3Fed%3D2048&host=cdn.example.com&security=reality&pbk=AbCdEf123456&sid=abcd&sni=www.cloudflare.com&fp=chrome#Iran%20Edge";
        let node = parse_uri(link, Some("sub-1".into())).unwrap();
        assert_eq!(node.name, "Iran Edge");
        assert_eq!(node.subscription_id.as_deref(), Some("sub-1"));
        assert!(node.tls.reality.is_some());
        match node.transport {
            TransportConfig::Ws {
                path,
                max_early_data,
                early_data_header_name,
                ..
            } => {
                assert_eq!(path.as_deref(), Some("/ws"));
                assert_eq!(max_early_data, Some(2048));
                assert_eq!(
                    early_data_header_name.as_deref(),
                    Some("Sec-WebSocket-Protocol")
                );
            }
            _ => panic!("expected ws transport"),
        }
    }

    #[test]
    fn parse_trojan_with_colon_in_password() {
        let link = "trojan://user:pass:with:colons@tr.example.com:443?sni=tr.example.com#MyTrojan";
        let node = parse_uri(link, None).unwrap();
        match node.protocol {
            ProtocolConfig::Trojan { password } => assert_eq!(password, "user:pass:with:colons"),
            _ => panic!("expected trojan"),
        }
    }

    #[test]
    fn parse_ss_percent_encoded_sip002() {
        // base64("aes-256-gcm:secretpass") = "YWVzLTI1Ni1nY206c2VjcmV0cGFzcw=="
        let link = "ss://YWVzLTI1Ni1nY206c2VjcmV0cGFzcw%3D%3D@ss.example.com:8388?uot=1#FastSS";
        let node = parse_uri(link, None).unwrap();
        match node.protocol {
            ProtocolConfig::Shadowsocks {
                method,
                password,
                udp_over_tcp,
            } => {
                assert_eq!(method, "aes-256-gcm");
                assert_eq!(password, "secretpass");
                assert!(udp_over_tcp);
            }
            _ => panic!("expected ss"),
        }
    }

    #[test]
    fn parse_hysteria2_tuic_and_wireguard() {
        let hy2 = "hy2://my-pass@hy.example.com:8443?sni=hy.example.com&obfs=salamander&obfs-password=obfspw&insecure=1#HY2";
        let n1 = parse_uri(hy2, None).unwrap();
        assert_eq!(n1.protocol.protocol_slug(), "hysteria2");

        let tuic = "tuic://11111111-2222-3333-4444-555555555555:pw123@tuic.example.com:443?congestion_control=bbr&sni=tuic.example.com#TUIC";
        let n2 = parse_uri(tuic, None).unwrap();
        assert_eq!(n2.protocol.protocol_slug(), "tuic");

        let wg = "wg://privkey+123=@198.51.100.10:51820?publickey=pubkey+456=&address=10.0.0.2&reserved=1,2,3&mtu=1280#WG";
        let n3 = parse_uri(wg, None).unwrap();
        assert_eq!(n3.protocol.protocol_slug(), "wireguard");
        match &n3.protocol {
            ProtocolConfig::WireGuard {
                peer_public_key,
                local_addresses,
                ..
            } => {
                assert_eq!(peer_public_key, "pubkey+456=");
                assert_eq!(local_addresses, &vec!["10.0.0.2/32".to_string()]);
            }
            _ => panic!("expected wireguard"),
        }

        // Hysteria2 without explicit port defaults to 443
        let hy2_def = parse_uri("hy2://pw@hy.example.com?sni=hy.example.com#DefaultPort", None).unwrap();
        assert_eq!(hy2_def.port, 443);

        // Trojan with empty `?security=` keeps TLS enabled
        let tr_empty = parse_uri("trojan://pw@tr.example.com:443?security=&sni=tr.example.com#Tr", None).unwrap();
        assert!(tr_empty.tls.enabled);
    }

    #[test]
    fn encode_uri_roundtrips_all_protocols() {
        let samples = [
            "vless://11111111-2222-3333-4444-555555555555@edge.example.com:443?type=ws&path=%2Fws%3Fed%3D2048&host=cdn.example.com&security=reality&pbk=AbCdEf123456&sid=abcd&sni=www.cloudflare.com&fp=chrome#Iran%20Edge",
            "trojan://user:pass:with:colons@tr.example.com:443?sni=tr.example.com#MyTrojan",
            "ss://YWVzLTI1Ni1nY206c2VjcmV0cGFzcw%3D%3D@ss.example.com:8388?uot=1#FastSS",
            "hy2://my-pass@hy.example.com:8443?sni=hy.example.com&obfs=salamander&obfs-password=obfspw&insecure=1#HY2",
            "tuic://11111111-2222-3333-4444-555555555555:pw123@tuic.example.com:443?congestion_control=bbr&sni=tuic.example.com#TUIC",
            "wg://privkey123@198.51.100.10:51820?publickey=pubkey456&address=10.0.0.2/32&reserved=1,2,3&mtu=1280#WG",
        ];
        for link in samples {
            let parsed = parse_uri(link, None).unwrap();
            let encoded = encode_uri(&parsed);
            let reparsed = parse_uri(&encoded, None).unwrap();
            assert_eq!(parsed.identity_key(), reparsed.identity_key(), "mismatch on {link} -> {encoded}");
            assert_eq!(parsed.name, reparsed.name);
        }

        // Also verify VMess roundtrip
        let vmess_json = serde_json::json!({
            "v": "2", "ps": "VMess Edge", "add": "vm.example.com", "port": "443",
            "id": "11111111-2222-3333-4444-555555555555", "aid": "0", "scy": "auto",
            "net": "ws", "type": "none", "host": "cdn.example.com", "path": "/vm?ed=2048",
            "tls": "tls", "sni": "vm.example.com", "alpn": "h2,http/1.1", "fp": "chrome"
        });
        let vmess_link = format!("vmess://{}", STANDARD.encode(vmess_json.to_string()));
        let parsed = parse_uri(&vmess_link, None).unwrap();
        let encoded = encode_uri(&parsed);
        let reparsed = parse_uri(&encoded, None).unwrap();
        assert_eq!(parsed.identity_key(), reparsed.identity_key());
        assert_eq!(parsed.name, "VMess Edge");
    }

    #[test]
    fn wireguard_base64_reserved_and_slashes_plus_vmess_xhttp_roundtrip() {
        // WireGuard private key containing '/' & '+' plus Cloudflare WARP Base64 reserved ("AQID" -> [1, 2, 3])
        let wg_link = "wg://ab/cd+ef==@162.159.192.1:2408?publickey=bmXOC+F1FxEMF9dyiK2H5/1SUtzH0JuVo51h2wPfgyo=&address=172.16.0.2/32&reserved=AQID&mtu=1280#WARP";
        let wg = parse_uri(wg_link, None).unwrap();
        match &wg.protocol {
            ProtocolConfig::WireGuard {
                private_key,
                reserved,
                ..
            } => {
                assert_eq!(private_key, "ab/cd+ef==");
                assert_eq!(reserved, &Some(vec![1, 2, 3]));
            }
            _ => panic!("expected wireguard"),
        }

        // VMess xhttp roundtrip
        let vmess_xhttp = serde_json::json!({
            "v": "2", "ps": "VMess XHTTP", "add": "xh.example.com", "port": "443",
            "id": "11111111-2222-3333-4444-555555555555", "aid": "0", "scy": "auto",
            "net": "xhttp", "type": "auto", "host": "cdn.example.com", "path": "/xh",
            "tls": "tls", "sni": "xh.example.com"
        });
        let link = format!("vmess://{}", STANDARD.encode(vmess_xhttp.to_string()));
        let parsed = parse_uri(&link, None).unwrap();
        assert!(matches!(parsed.transport, TransportConfig::Xhttp { .. }));
        let reencoded = encode_uri(&parsed);
        let reparsed = parse_uri(&reencoded, None).unwrap();
        assert_eq!(parsed.identity_key(), reparsed.identity_key());
    }
}
