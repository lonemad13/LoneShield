//! Clash / Mihomo YAML `proxies:` importer supporting VLESS, VMess, Trojan, Shadowsocks,
//! Hysteria2, TUIC, and WireGuard entries.

use crate::core::singbox::normalize_wg_cidr;
use crate::parser::uri::split_ws_early_data;
use crate::state::{
    new_id, now_ms, ProtocolConfig, RealityConfig, ServerNode, TlsConfig, TransportConfig,
};
use serde_yaml::Value;

pub struct ClashParseOutput {
    pub nodes: Vec<ServerNode>,
    pub info_notices: Vec<String>,
    pub errors: Vec<String>,
}

pub fn parse_clash_yaml(text: &str, subscription_id: Option<String>) -> Option<ClashParseOutput> {
    let doc: Value = serde_yaml::from_str(text).ok()?;
    let proxies = doc.get("proxies")?.as_sequence()?;
    let is_subscription = subscription_id.is_some();
    let mut nodes = Vec::new();
    let mut info_notices = Vec::new();
    let mut errors = Vec::new();

    for (idx, item) in proxies.iter().enumerate() {
        match parse_clash_proxy(item, subscription_id.clone()) {
            Ok(node) => {
                if crate::parser::uri::is_placeholder_host(&node.server, is_subscription) {
                    crate::parser::push_unique_notice(&mut info_notices, &node.name);
                } else {
                    nodes.push(node);
                }
            }
            Err(e) => {
                if let Some(notice) = extract_clash_placeholder_notice(item, is_subscription) {
                    crate::parser::push_unique_notice(&mut info_notices, &notice);
                } else {
                    errors.push(format!("Clash proxy #{}: {e}", idx + 1));
                }
            }
        }
    }
    Some(ClashParseOutput {
        nodes,
        info_notices,
        errors,
    })
}

fn extract_clash_placeholder_notice(v: &Value, is_subscription: bool) -> Option<String> {
    let name = s(v, "name")?;
    let server = s(v, "server").unwrap_or_default();
    let port = u16_field(v, "port");
    let dummy_uuid = matches!(
        s(v, "uuid").as_deref(),
        Some("") | Some("0") | Some("00000000-0000-0000-0000-000000000000")
    );
    if crate::parser::uri::is_placeholder_host(&server, is_subscription)
        || matches!(port, None | Some(0))
        || (is_subscription
            && dummy_uuid
            && (matches!(port, Some(1 | 100)) || server == "1.1.1.1" || server == "8.8.8.8"))
    {
        Some(name)
    } else {
        None
    }
}

/// Coerces YAML scalars (String, Number, Bool) to trimmed non-empty strings so unquoted
/// numeric `short-id`, passwords, or host fields parse cleanly.
fn s(v: &Value, key: &str) -> Option<String> {
    let val = v.get(key)?;
    let out = match val {
        Value::String(st) => st.trim().to_string(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => return None,
    };
    (!out.is_empty()).then_some(out)
}

fn b(v: &Value, key: &str) -> bool {
    match v.get(key) {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(st)) => {
            matches!(st.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes")
        }
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0) != 0,
        _ => false,
    }
}

fn u16_field(v: &Value, key: &str) -> Option<u16> {
    match v.get(key)? {
        Value::Number(n) => n.as_u64().and_then(|x| u16::try_from(x).ok()),
        Value::String(st) => st.trim().parse::<u16>().ok(),
        _ => None,
    }
}

/// Parses Clash Hysteria2 bandwidth fields accepting `100`, `"100"`, `"100 Mbps"`, `"10 MBps"`, `"1 Gbps"`.
fn parse_mbps_field(v: &Value, key: &str) -> Option<u32> {
    match v.get(key)? {
        Value::Number(n) => n.as_u64().and_then(|x| u32::try_from(x).ok()).filter(|&x| x > 0),
        Value::String(st) => {
            let trimmed = st.trim();
            let digits: String = trimmed
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            let num: f64 = digits.parse().ok()?;
            let unit = trimmed[digits.len()..].trim();
            let mult = match unit {
                "GBps" | "GB/s" => 8000.0,
                "Gbps" | "gbps" | "Gb/s" | "G" | "g" => 1000.0,
                "MBps" | "MB/s" => 8.0,
                "Mbps" | "mbps" | "Mb/s" | "M" | "m" | "" => 1.0,
                "KBps" | "KB/s" => 0.008,
                "Kbps" | "kbps" | "Kb/s" | "K" | "k" => 0.001,
                "Bps" | "B/s" => 0.000_008,
                "bps" | "b/s" => 0.000_001,
                other => {
                    let lo = other.to_ascii_lowercase();
                    if lo.contains("gbps") || lo.ends_with('g') {
                        1000.0
                    } else if lo.contains("kbps") || lo.ends_with('k') {
                        0.001
                    } else {
                        1.0
                    }
                }
            };
            let mbps = (num * mult).round() as u32;
            (mbps > 0).then_some(mbps)
        }
        _ => None,
    }
}

fn str_list(v: &Value, key: &str) -> Vec<String> {
    match v.get(key) {
        Some(Value::Sequence(seq)) => seq
            .iter()
            .filter_map(|i| match i {
                Value::String(st) => Some(st.trim().to_string()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .filter(|st| !st.is_empty())
            .collect(),
        Some(Value::String(st)) => st
            .split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_clash_transport(v: &Value) -> Result<TransportConfig, String> {
    let net = s(v, "network")
        .unwrap_or_else(|| "tcp".to_string())
        .to_ascii_lowercase();
    match net.as_str() {
        "" | "tcp" => Ok(TransportConfig::Tcp),
        "ws" => {
            let opts = v.get("ws-opts");
            let raw_path = opts.and_then(|o| s(o, "path"));
            let host = opts
                .and_then(|o| o.get("headers"))
                .and_then(|h| s(h, "Host").or_else(|| s(h, "host")));
            if opts.is_some_and(|o| b(o, "v2ray-http-upgrade")) {
                return Ok(TransportConfig::HttpUpgrade {
                    path: raw_path,
                    host,
                });
            }
            let (path, mut max_early_data, mut early_data_header_name) =
                split_ws_early_data(raw_path);
            if max_early_data.is_none() {
                max_early_data = opts
                    .and_then(|o| o.get("max-early-data"))
                    .and_then(|n| n.as_u64())
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|&n| n > 0);
            }
            if early_data_header_name.is_none() {
                early_data_header_name = opts.and_then(|o| s(o, "early-data-header-name"));
            }
            Ok(TransportConfig::Ws {
                path,
                host,
                max_early_data,
                early_data_header_name,
            })
        }
        "httpupgrade" => {
            let opts = v.get("httpupgrade-opts").or_else(|| v.get("ws-opts"));
            let path = opts.and_then(|o| s(o, "path"));
            let host = opts.and_then(|o| {
                s(o, "host").or_else(|| {
                    o.get("headers")
                        .and_then(|h| s(h, "Host").or_else(|| s(h, "host")))
                })
            });
            Ok(TransportConfig::HttpUpgrade { path, host })
        }
        "grpc" => {
            let service_name = v
                .get("grpc-opts")
                .and_then(|o| s(o, "grpc-service-name"));
            Ok(TransportConfig::Grpc { service_name })
        }
        "h2" | "http" => {
            let opts = v.get("h2-opts").or_else(|| v.get("http-opts"));
            let path = opts.and_then(|o| {
                s(o, "path").or_else(|| str_list(o, "path").into_iter().next())
            });
            let host = opts.and_then(|o| {
                s(o, "host")
                    .or_else(|| str_list(o, "host").into_iter().next())
                    .or_else(|| {
                        o.get("headers").and_then(|h| {
                            s(h, "Host")
                                .or_else(|| s(h, "host"))
                                .or_else(|| str_list(h, "Host").into_iter().next())
                                .or_else(|| str_list(h, "host").into_iter().next())
                        })
                    })
            });
            Ok(TransportConfig::Http { path, host })
        }
        other => Err(format!("Unsupported Clash network: {other}")),
    }
}

fn parse_clash_tls(v: &Value, default_tls: bool) -> TlsConfig {
    let reality = v.get("reality-opts").and_then(|ro| {
        s(ro, "public-key").map(|public_key| RealityConfig {
            public_key,
            short_id: s(ro, "short-id"),
        })
    });
    let enabled = default_tls || b(v, "tls") || reality.is_some();
    if !enabled {
        return TlsConfig::default();
    }
    let server_name = s(v, "servername").or_else(|| s(v, "sni"));
    let fp = s(v, "client-fingerprint").or_else(|| {
        if reality.is_some() {
            Some("chrome".to_string())
        } else {
            None
        }
    });
    TlsConfig {
        enabled: true,
        server_name,
        insecure: if reality.is_some() {
            false
        } else {
            b(v, "skip-cert-verify")
        },
        alpn: if reality.is_some() {
            Vec::new()
        } else {
            str_list(v, "alpn")
        },
        fingerprint: fp,
        reality,
        fragment: None,
    }
}

fn parse_clash_proxy(v: &Value, subscription_id: Option<String>) -> Result<ServerNode, String> {
    let kind = s(v, "type")
        .ok_or_else(|| "missing type".to_string())?
        .to_ascii_lowercase();
    let server = s(v, "server")
        .map(|h| h.trim_matches(['[', ']']).to_string())
        .ok_or_else(|| "missing server".to_string())?;
    let port = u16_field(v, "port").ok_or_else(|| "missing port".to_string())?;
    let name = s(v, "name").unwrap_or_else(|| format!("{kind} {server}:{port}"));

    let (protocol, transport, tls) = match kind.as_str() {
        "vless" => {
            if let Some(enc) = s(v, "encryption") {
                if !enc.eq_ignore_ascii_case("none") {
                    return Err(format!("Unsupported VLESS encryption: {enc}"));
                }
            }
            (
                ProtocolConfig::Vless {
                    uuid: s(v, "uuid").ok_or_else(|| "missing uuid".to_string())?,
                    flow: s(v, "flow"),
                    packet_encoding: s(v, "packet-encoding"),
                },
                parse_clash_transport(v)?,
                parse_clash_tls(v, false),
            )
        }
        "vmess" => (
            ProtocolConfig::Vmess {
                uuid: s(v, "uuid").ok_or_else(|| "missing uuid".to_string())?,
                security: s(v, "cipher").unwrap_or_else(|| "auto".to_string()),
                alter_id: u16_field(v, "alterId").unwrap_or(0),
            },
            parse_clash_transport(v)?,
            parse_clash_tls(v, false),
        ),
        "trojan" => (
            ProtocolConfig::Trojan {
                password: s(v, "password").ok_or_else(|| "missing password".to_string())?,
            },
            parse_clash_transport(v)?,
            parse_clash_tls(v, true),
        ),
        "ss" | "shadowsocks" => {
            if s(v, "plugin").is_some() {
                return Err("Shadowsocks SIP003 plugins are not supported".into());
            }
            (
                ProtocolConfig::Shadowsocks {
                    method: s(v, "cipher").ok_or_else(|| "missing cipher".to_string())?,
                    password: s(v, "password").ok_or_else(|| "missing password".to_string())?,
                    udp_over_tcp: b(v, "udp-over-tcp"),
                },
                TransportConfig::Tcp,
                TlsConfig::default(),
            )
        }
        "hysteria2" => (
            ProtocolConfig::Hysteria2 {
                password: s(v, "password").ok_or_else(|| "missing password".to_string())?,
                obfs_type: s(v, "obfs").filter(|o| !o.eq_ignore_ascii_case("none")),
                obfs_password: s(v, "obfs-password"),
                up_mbps: parse_mbps_field(v, "up"),
                down_mbps: parse_mbps_field(v, "down"),
            },
            TransportConfig::Tcp,
            parse_clash_tls(v, true),
        ),
        "tuic" => {
            let mut tls = parse_clash_tls(v, true);
            if tls.alpn.is_empty() {
                tls.alpn = vec!["h3".to_string()];
            }
            (
                ProtocolConfig::Tuic {
                    uuid: s(v, "uuid").ok_or_else(|| "missing uuid".to_string())?,
                    password: s(v, "password").unwrap_or_default(),
                    congestion_control: s(v, "congestion-controller"),
                    udp_relay_mode: s(v, "udp-relay-mode"),
                },
                TransportConfig::Tcp,
                tls,
            )
        }
        "wireguard" => {
            let mut addrs = Vec::new();
            if let Some(ip4) = s(v, "ip") {
                addrs.push(normalize_wg_cidr(&ip4)?);
            }
            if let Some(ip6) = s(v, "ipv6") {
                addrs.push(normalize_wg_cidr(&ip6)?);
            }
            if addrs.is_empty() {
                addrs.push("172.16.0.2/32".into());
            }
            let reserved = match v.get("reserved") {
                Some(Value::Sequence(seq)) => {
                    if seq.len() != 3 {
                        return Err("WireGuard reserved must contain exactly 3 bytes".into());
                    }
                    let mut out = Vec::with_capacity(3);
                    for item in seq {
                        let byte = item
                            .as_u64()
                            .and_then(|n| u8::try_from(n).ok())
                            .ok_or_else(|| {
                                "WireGuard reserved byte out of range (0..=255)".to_string()
                            })?;
                        out.push(byte);
                    }
                    Some(out)
                }
                Some(Value::String(st)) => {
                    let trimmed = st.trim();
                    if trimmed.contains(',') {
                        let nums: Result<Vec<u8>, _> =
                            trimmed.split(',').map(|x| x.trim().parse::<u8>()).collect();
                        let bytes = nums
                            .map_err(|_| "Invalid CSV WireGuard reserved bytes".to_string())?;
                        if bytes.len() != 3 {
                            return Err("WireGuard reserved CSV must contain 3 bytes".into());
                        }
                        Some(bytes)
                    } else {
                        let bytes = crate::parser::uri::decode_base64_flex(trimmed)
                            .ok_or_else(|| "Invalid Base64 WireGuard reserved string".to_string())?;
                        if bytes.len() != 3 {
                            return Err("WireGuard reserved Base64 must decode to 3 bytes".into());
                        }
                        Some(bytes)
                    }
                }
                Some(_) => {
                    return Err("WireGuard reserved must be a 3-byte array or Base64 string".into());
                }
                None => None,
            };
            (
                ProtocolConfig::WireGuard {
                    private_key: s(v, "private-key")
                        .ok_or_else(|| "missing private-key".to_string())?,
                    peer_public_key: s(v, "public-key")
                        .ok_or_else(|| "missing public-key".to_string())?,
                    pre_shared_key: s(v, "pre-shared-key"),
                    local_addresses: addrs,
                    reserved,
                    mtu: v
                        .get("mtu")
                        .and_then(|x| x.as_u64())
                        .and_then(|n| u32::try_from(n).ok())
                        .filter(|&n| n > 0),
                },
                TransportConfig::Tcp,
                TlsConfig::default(),
            )
        }
        other => return Err(format!("Unsupported Clash proxy type: {other}")),
    };

    let node = ServerNode {
        id: new_id(),
        name,
        server,
        port,
        protocol,
        transport,
        tls,
        subscription_id,
        favorite: false,
        created_at: now_ms(),
    };
    node.validate()?;
    Ok(node)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clash_yaml_multi_protocol_and_numeric_scalars() {
        let yaml = r#"
proxies:
  - name: "DE Hysteria2"
    type: hysteria2
    server: de.example.com
    port: "443"
    password: secret-password
    sni: de.example.com
    up: "30 Mbps"
    down: "100 Mbps"
    obfs: none
  - name: "NL VLESS Reality"
    type: vless
    server: nl.example.com
    port: 443
    uuid: 11111111-2222-3333-4444-555555555555
    tls: true
    servername: www.cloudflare.com
    reality-opts:
      public-key: pubkey123
      short-id: 12345678
  - name: "WS Upgrade"
    type: trojan
    server: tr.example.com
    port: 443
    password: 987654
    network: ws
    ws-opts:
      path: /up
      v2ray-http-upgrade: true
      headers:
        Host: cdn.example.com
"#;
        let out = parse_clash_yaml(yaml, Some("sub-clash".into())).unwrap();
        assert!(out.errors.is_empty(), "errors: {:?}", out.errors);
        assert_eq!(out.nodes.len(), 3);
        assert_eq!(out.nodes[0].subscription_id.as_deref(), Some("sub-clash"));
        match &out.nodes[0].protocol {
            ProtocolConfig::Hysteria2 {
                obfs_type,
                up_mbps,
                down_mbps,
                ..
            } => {
                assert!(obfs_type.is_none());
                assert_eq!(*up_mbps, Some(30));
                assert_eq!(*down_mbps, Some(100));
            }
            _ => panic!("expected hy2"),
        }
        assert_eq!(
            out.nodes[1]
                .tls
                .reality
                .as_ref()
                .unwrap()
                .short_id
                .as_deref(),
            Some("12345678")
        );
        assert!(matches!(
            out.nodes[2].transport,
            TransportConfig::HttpUpgrade { .. }
        ));
    }

    #[test]
    fn clash_extracts_placeholder_notices_httpupgrade_and_csv_fields() {
        let yaml = r#"
proxies:
  - name: "v3.7.0 | آپدیت کنید"
    type: trojan
    server: "0"
    port: 100
    password: x
  - name: "HTTPUpgrade Node"
    type: vless
    server: up.example.com
    port: 443
    uuid: 11111111-2222-3333-4444-555555555555
    tls: true
    servername: up.example.com
    alpn: "h2, http/1.1"
    network: httpupgrade
    ws-opts:
      path: /hu
      headers:
        Host: cdn.example.com
  - name: "WG CSV Reserved"
    type: wireguard
    server: wg.example.com
    port: 51820
    ip: 172.16.0.2
    private-key: AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=
    public-key: AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI=
    reserved: "1, 2, 3"
"#;
        let out = parse_clash_yaml(yaml, None).unwrap();
        assert!(out.errors.is_empty(), "errors: {:?}", out.errors);
        assert_eq!(out.info_notices, vec!["v3.7.0 | آپدیت کنید"]);
        assert_eq!(out.nodes.len(), 2);
        assert!(matches!(out.nodes[0].transport, TransportConfig::HttpUpgrade { .. }));
        assert_eq!(out.nodes[0].tls.alpn, vec!["h2", "http/1.1"]);
        match &out.nodes[1].protocol {
            ProtocolConfig::WireGuard { reserved, .. } => assert_eq!(*reserved, Some(vec![1, 2, 3])),
            _ => panic!("expected wg"),
        }
    }
}
