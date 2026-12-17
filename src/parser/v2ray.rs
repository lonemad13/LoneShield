//! V2Ray / Xray JSON outbound importer.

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
        if matches!(proto.as_str(), "freedom" | "blackhole" | "dns" | "direct" | "block" | "") {
            continue;
        }
        match parse_outbound(item, &proto, subscription_id.clone()) {
            Ok(node) => nodes.push(node),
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

fn parse_stream_settings(ss: Option<&Value>) -> Result<(TransportConfig, TlsConfig), String> {
    let Some(ss) = ss else {
        return Ok((TransportConfig::Tcp, TlsConfig::default()));
    };
    let net = ptr_str(ss, "/network")
        .unwrap_or_else(|| "tcp".into())
        .to_ascii_lowercase();
    let transport = match net.as_str() {
        "" | "tcp" | "raw" => TransportConfig::Tcp,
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
                .map(|s| s.to_string()),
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
        .unwrap_or_else(|| "none".into())
        .to_ascii_lowercase();
    let tls = match sec.as_str() {
        "" | "none" => TlsConfig::default(),
        "tls" => {
            let alpn = ss
                .pointer("/tlsSettings/alpn")
                .and_then(|x| x.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(String::from))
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
) -> Result<ServerNode, String> {
    let tag = ptr_str(v, "/tag");
    let (transport, tls) = parse_stream_settings(v.get("streamSettings"))?;

    let (server, port, protocol) = match proto {
        "vless" => {
            let server = ptr_str(v, "/settings/vnext/0/address")
                .ok_or_else(|| "VLESS JSON missing address".to_string())?;
            let port = v
                .pointer("/settings/vnext/0/port")
                .and_then(|x| x.as_u64())
                .and_then(|n| u16::try_from(n).ok())
                .ok_or_else(|| "VLESS JSON missing port".to_string())?;
            let uuid = ptr_str(v, "/settings/vnext/0/users/0/id")
                .ok_or_else(|| "VLESS JSON missing user id".to_string())?;
            let flow = ptr_str(v, "/settings/vnext/0/users/0/flow");
            (
                server,
                port,
                ProtocolConfig::Vless {
                    uuid,
                    flow,
                    packet_encoding: None,
                },
            )
        }
        "vmess" => {
            let server = ptr_str(v, "/settings/vnext/0/address")
                .ok_or_else(|| "VMess JSON missing address".to_string())?;
            let port = v
                .pointer("/settings/vnext/0/port")
                .and_then(|x| x.as_u64())
                .and_then(|n| u16::try_from(n).ok())
                .ok_or_else(|| "VMess JSON missing port".to_string())?;
            let uuid = ptr_str(v, "/settings/vnext/0/users/0/id")
                .ok_or_else(|| "VMess JSON missing user id".to_string())?;
            let security = ptr_str(v, "/settings/vnext/0/users/0/security")
                .unwrap_or_else(|| "auto".into());
            let alter_id = v
                .pointer("/settings/vnext/0/users/0/alterId")
                .and_then(|x| x.as_u64())
                .unwrap_or(0) as u16;
            (
                server,
                port,
                ProtocolConfig::Vmess {
                    uuid,
                    security,
                    alter_id,
                },
            )
        }
        "trojan" => {
            let server = ptr_str(v, "/settings/servers/0/address")
                .ok_or_else(|| "Trojan JSON missing address".to_string())?;
            let port = v
                .pointer("/settings/servers/0/port")
                .and_then(|x| x.as_u64())
                .and_then(|n| u16::try_from(n).ok())
                .ok_or_else(|| "Trojan JSON missing port".to_string())?;
            let password = ptr_str(v, "/settings/servers/0/password")
                .ok_or_else(|| "Trojan JSON missing password".to_string())?;
            (server, port, ProtocolConfig::Trojan { password })
        }
        "shadowsocks" => {
            let server = ptr_str(v, "/settings/servers/0/address")
                .ok_or_else(|| "SS JSON missing address".to_string())?;
            let port = v
                .pointer("/settings/servers/0/port")
                .and_then(|x| x.as_u64())
                .and_then(|n| u16::try_from(n).ok())
                .ok_or_else(|| "SS JSON missing port".to_string())?;
            let method = ptr_str(v, "/settings/servers/0/method")
                .ok_or_else(|| "SS JSON missing method".to_string())?;
            let password = ptr_str(v, "/settings/servers/0/password")
                .ok_or_else(|| "SS JSON missing password".to_string())?;
            (
                server,
                port,
                ProtocolConfig::Shadowsocks {
                    method,
                    password,
                    udp_over_tcp: false,
                },
            )
        }
        other => return Err(format!("Unsupported V2Ray JSON protocol: {other}")),
    };

    let name = tag.unwrap_or_else(|| format!("{} {server}:{port}", protocol.protocol_label()));
    let node = ServerNode {
        id: new_id(),
        name,
        server,
        port,
        protocol,
        transport,
        tls,
        subscription_id,
        created_at: now_ms(),
    };
    node.validate()?;
    Ok(node)
}
