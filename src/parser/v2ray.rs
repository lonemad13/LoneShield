//! V2Ray / Xray JSON outbound importer.
//! Iterates all `vnext` / `servers` entries, enforces VLESS encryption & TCP header checks,
//! supports string ports, and applies protocol-appropriate TLS defaults.

use crate::parser::uri::split_ws_early_data;
use crate::state::{
    new_id, now_ms, ProtocolConfig, RealityConfig, ServerNode, TlsConfig, TransportConfig,
};
use serde_json::Value;

pub struct V2RayParseOutput {
    pub nodes: Vec<ServerNode>,
    pub errors: Vec<String>,
}

pub fn parse_v2ray_json(text: &str, subscription_id: Option<String>) -> Option<V2RayParseOutput> {
    let doc: Value = serde_json::from_str(text).ok()?;
    let list: Vec<&Value> = if let Some(arr) = doc.get("outbounds").and_then(|x| x.as_array()) {
        arr.iter().collect()
    } else if let Some(arr) = doc.as_array() {
        arr.iter().collect()
    } else if doc.get("protocol").is_some() {
        vec![&doc]
    } else {
        return None;
    };

    let mut nodes = Vec::new();
    let mut errors = Vec::new();
    for (idx, item) in list.into_iter().enumerate() {
        let proto = item
            .get("protocol")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(
            proto.as_str(),
            "freedom" | "blackhole" | "dns" | "direct" | "block" | ""
        ) {
            continue;
        }
        match parse_outbound(item, &proto, subscription_id.clone()) {
            Ok(parsed) => nodes.extend(parsed),
            Err(e) => errors.push(format!("JSON outbound #{}: {e}", idx + 1)),
        }
    }
    Some(V2RayParseOutput { nodes, errors })
}

fn ptr_str(v: &Value, pointer: &str) -> Option<String> {
    v.pointer(pointer)
        .and_then(|x| x.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn val_str(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn val_port(v: &Value, key: &str) -> Option<u16> {
    match v.get(key)? {
        Value::Number(n) => n.as_u64().and_then(|x| u16::try_from(x).ok()),
        Value::String(s) => s.trim().parse::<u16>().ok(),
        _ => None,
    }
}

fn parse_stream_settings(
    ss: Option<&Value>,
    default_tls: bool,
) -> Result<(TransportConfig, TlsConfig), String> {
    let Some(ss) = ss else {
        let tls = if default_tls {
            TlsConfig {
                enabled: true,
                ..Default::default()
            }
        } else {
            TlsConfig::default()
        };
        return Ok((TransportConfig::Tcp, tls));
    };
    let net = ptr_str(ss, "/network")
        .unwrap_or_else(|| "tcp".into())
        .to_ascii_lowercase();
    let transport = match net.as_str() {
        "" | "tcp" | "raw" => {
            if let Some(ht) = ptr_str(ss, "/tcpSettings/header/type") {
                if !ht.eq_ignore_ascii_case("none") {
                    return Err(format!("Unsupported V2Ray TCP header type: {ht}"));
                }
            }
            TransportConfig::Tcp
        }
        "ws" | "websocket" => {
            let raw_path = ptr_str(ss, "/wsSettings/path");
            let host = ptr_str(ss, "/wsSettings/host")
                .or_else(|| ptr_str(ss, "/wsSettings/headers/Host"))
                .or_else(|| ptr_str(ss, "/wsSettings/headers/host"));
            let (path, max_early_data, early_data_header_name) = split_ws_early_data(raw_path);
            TransportConfig::Ws {
                path,
                host,
                max_early_data,
                early_data_header_name,
            }
        }
        "grpc" => TransportConfig::Grpc {
            service_name: ptr_str(ss, "/grpcSettings/serviceName"),
        },
        "httpupgrade" => TransportConfig::HttpUpgrade {
            path: ptr_str(ss, "/httpupgradeSettings/path"),
            host: ptr_str(ss, "/httpupgradeSettings/host"),
        },
        "h2" | "http" => TransportConfig::Http {
            path: ptr_str(ss, "/httpSettings/path"),
            host: ss
                .pointer("/httpSettings/host/0")
                .and_then(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
        },
        "xhttp" | "splithttp" => TransportConfig::Xhttp {
            path: ptr_str(ss, "/xhttpSettings/path")
                .or_else(|| ptr_str(ss, "/splithttpSettings/path")),
            host: ptr_str(ss, "/xhttpSettings/host")
                .or_else(|| ptr_str(ss, "/splithttpSettings/host")),
            mode: ptr_str(ss, "/xhttpSettings/mode"),
        },
        other => return Err(format!("Unsupported V2Ray transport: {other}")),
    };

    let sec = ptr_str(ss, "/security")
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| if default_tls { "tls".into() } else { "none".into() });
    let tls = match sec.as_str() {
        "" | "none" => TlsConfig::default(),
        "tls" | "xtls" => {
            let alpn = ss
                .pointer("/tlsSettings/alpn")
                .and_then(|x| x.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            TlsConfig {
                enabled: true,
                server_name: ptr_str(ss, "/tlsSettings/serverName"),
                insecure: ss
                    .pointer("/tlsSettings/allowInsecure")
                    .and_then(|x| x.as_bool())
                    .unwrap_or(false),
                alpn,
                fingerprint: ptr_str(ss, "/tlsSettings/fingerprint"),
                reality: None,
                fragment: None,
            }
        }
        "reality" => {
            let pbk = ptr_str(ss, "/realitySettings/publicKey")
                .ok_or_else(|| "V2Ray REALITY missing publicKey".to_string())?;
            TlsConfig {
                enabled: true,
                server_name: ptr_str(ss, "/realitySettings/serverName"),
                insecure: false,
                alpn: Vec::new(),
                fingerprint: Some(
                    ptr_str(ss, "/realitySettings/fingerprint")
                        .unwrap_or_else(|| "chrome".into()),
                ),
                reality: Some(RealityConfig {
                    public_key: pbk,
                    short_id: ptr_str(ss, "/realitySettings/shortId"),
                }),
                fragment: None,
            }
        }
        other => return Err(format!("Unsupported V2Ray security: {other}")),
    };
    Ok((transport, tls))
}

fn parse_outbound(
    v: &Value,
    proto: &str,
    subscription_id: Option<String>,
) -> Result<Vec<ServerNode>, String> {
    let tag = ptr_str(v, "/tag");
    let default_tls = proto == "trojan";
    let (transport, tls) = parse_stream_settings(v.get("streamSettings"), default_tls)?;

    let mut nodes = Vec::new();
    match proto {
        "vless" => {
            let vnext = v
                .pointer("/settings/vnext")
                .and_then(|x| x.as_array())
                .filter(|a| !a.is_empty())
                .ok_or_else(|| "VLESS JSON missing settings.vnext".to_string())?;
            let multi = vnext.len() > 1;
            for (i, entry) in vnext.iter().enumerate() {
                let server = val_str(entry, "address")
                    .map(|h| h.trim_matches(['[', ']']).to_string())
                    .ok_or_else(|| "VLESS JSON missing address".to_string())?;
                let port =
                    val_port(entry, "port").ok_or_else(|| "VLESS JSON missing port".to_string())?;
                let user = entry
                    .pointer("/users/0")
                    .ok_or_else(|| "VLESS JSON missing user".to_string())?;
                if let Some(enc) = val_str(user, "encryption") {
                    if !enc.eq_ignore_ascii_case("none") {
                        return Err(format!("Unsupported VLESS encryption: {enc}"));
                    }
                }
                let uuid =
                    val_str(user, "id").ok_or_else(|| "VLESS JSON missing user id".to_string())?;
                let flow = val_str(user, "flow");
                let protocol = ProtocolConfig::Vless {
                    uuid,
                    flow,
                    packet_encoding: None,
                };
                let name = match (&tag, multi) {
                    (Some(t), true) => format!("{t} #{}", i + 1),
                    (Some(t), false) => t.clone(),
                    (None, _) => format!("{} {server}:{port}", protocol.protocol_label()),
                };
                let node = ServerNode {
                    id: new_id(),
                    name,
                    server,
                    port,
                    protocol,
                    transport: transport.clone(),
                    tls: tls.clone(),
                    subscription_id: subscription_id.clone(),
                    favorite: false,
                    created_at: now_ms(),
                };
                node.validate()?;
                nodes.push(node);
            }
        }
        "vmess" => {
            let vnext = v
                .pointer("/settings/vnext")
                .and_then(|x| x.as_array())
                .filter(|a| !a.is_empty())
                .ok_or_else(|| "VMess JSON missing settings.vnext".to_string())?;
            let multi = vnext.len() > 1;
            for (i, entry) in vnext.iter().enumerate() {
                let server = val_str(entry, "address")
                    .map(|h| h.trim_matches(['[', ']']).to_string())
                    .ok_or_else(|| "VMess JSON missing address".to_string())?;
                let port =
                    val_port(entry, "port").ok_or_else(|| "VMess JSON missing port".to_string())?;
                let user = entry
                    .pointer("/users/0")
                    .ok_or_else(|| "VMess JSON missing user".to_string())?;
                let uuid =
                    val_str(user, "id").ok_or_else(|| "VMess JSON missing user id".to_string())?;
                let security = val_str(user, "security").unwrap_or_else(|| "auto".into());
                let alter_id = user
                    .get("alterId")
                    .and_then(|x| x.as_u64())
                    .unwrap_or(0)
                    .min(u16::MAX as u64) as u16;
                let protocol = ProtocolConfig::Vmess {
                    uuid,
                    security,
                    alter_id,
                };
                let name = match (&tag, multi) {
                    (Some(t), true) => format!("{t} #{}", i + 1),
                    (Some(t), false) => t.clone(),
                    (None, _) => format!("{} {server}:{port}", protocol.protocol_label()),
                };
                let node = ServerNode {
                    id: new_id(),
                    name,
                    server,
                    port,
                    protocol,
                    transport: transport.clone(),
                    tls: tls.clone(),
                    subscription_id: subscription_id.clone(),
                    favorite: false,
                    created_at: now_ms(),
                };
                node.validate()?;
                nodes.push(node);
            }
        }
        "trojan" => {
            let servers = v
                .pointer("/settings/servers")
                .and_then(|x| x.as_array())
                .filter(|a| !a.is_empty())
                .ok_or_else(|| "Trojan JSON missing settings.servers".to_string())?;
            let multi = servers.len() > 1;
            for (i, entry) in servers.iter().enumerate() {
                let server = val_str(entry, "address")
                    .map(|h| h.trim_matches(['[', ']']).to_string())
                    .ok_or_else(|| "Trojan JSON missing address".to_string())?;
                let port =
                    val_port(entry, "port").ok_or_else(|| "Trojan JSON missing port".to_string())?;
                let password = val_str(entry, "password")
                    .ok_or_else(|| "Trojan JSON missing password".to_string())?;
                let protocol = ProtocolConfig::Trojan { password };
                let name = match (&tag, multi) {
                    (Some(t), true) => format!("{t} #{}", i + 1),
                    (Some(t), false) => t.clone(),
                    (None, _) => format!("{} {server}:{port}", protocol.protocol_label()),
                };
                let node = ServerNode {
                    id: new_id(),
                    name,
                    server,
                    port,
                    protocol,
                    transport: transport.clone(),
                    tls: tls.clone(),
                    subscription_id: subscription_id.clone(),
                    favorite: false,
                    created_at: now_ms(),
                };
                node.validate()?;
                nodes.push(node);
            }
        }
        "shadowsocks" => {
            let servers = v
                .pointer("/settings/servers")
                .and_then(|x| x.as_array())
                .filter(|a| !a.is_empty())
                .ok_or_else(|| "SS JSON missing settings.servers".to_string())?;
            let multi = servers.len() > 1;
            for (i, entry) in servers.iter().enumerate() {
                let server = val_str(entry, "address")
                    .map(|h| h.trim_matches(['[', ']']).to_string())
                    .ok_or_else(|| "SS JSON missing address".to_string())?;
                let port =
                    val_port(entry, "port").ok_or_else(|| "SS JSON missing port".to_string())?;
                let method =
                    val_str(entry, "method").ok_or_else(|| "SS JSON missing method".to_string())?;
                let password = val_str(entry, "password")
                    .ok_or_else(|| "SS JSON missing password".to_string())?;
                let protocol = ProtocolConfig::Shadowsocks {
                    method,
                    password,
                    udp_over_tcp: false,
                };
                let name = match (&tag, multi) {
                    (Some(t), true) => format!("{t} #{}", i + 1),
                    (Some(t), false) => t.clone(),
                    (None, _) => format!("{} {server}:{port}", protocol.protocol_label()),
                };
                let node = ServerNode {
                    id: new_id(),
                    name,
                    server,
                    port,
                    protocol,
                    transport: TransportConfig::Tcp,
                    tls: TlsConfig::default(),
                    subscription_id: subscription_id.clone(),
                    favorite: false,
                    created_at: now_ms(),
                };
                node.validate()?;
                nodes.push(node);
            }
        }
        other => return Err(format!("Unsupported V2Ray JSON protocol: {other}")),
    }

    Ok(nodes)
}
