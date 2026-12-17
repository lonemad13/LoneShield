//! Clash / Mihomo YAML `proxies:` importer supporting VLESS, VMess, Trojan, Shadowsocks,
//! Hysteria2, TUIC, and WireGuard entries.

use crate::parser::uri::split_ws_early_data;
use crate::state::{
    new_id, now_ms, ProtocolConfig, RealityConfig, ServerNode, TlsConfig, TransportConfig,
};
use serde_yaml::Value;

pub struct ClashParseOutput {
    pub nodes: Vec<ServerNode>,
    pub errors: Vec<String>,
}

pub fn parse_clash_yaml(text: &str, subscription_id: Option<String>) -> Option<ClashParseOutput> {
    let doc: Value = serde_yaml::from_str(text).ok()?;
    let proxies = doc.get("proxies")?.as_sequence()?;
    let mut nodes = Vec::new();
    let mut errors = Vec::new();

    for (idx, item) in proxies.iter().enumerate() {
        match parse_clash_proxy(item, subscription_id.clone()) {
            Ok(node) => nodes.push(node),
            Err(e) => errors.push(format!("Clash proxy #{}: {e}", idx + 1)),
        }
    }
    Some(ClashParseOutput { nodes, errors })
}

fn s(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
}

fn b(v: &Value, key: &str) -> bool {
    v.get(key).and_then(|x| x.as_bool()).unwrap_or(false)
}

fn u16_field(v: &Value, key: &str) -> Option<u16> {
    v.get(key)
        .and_then(|x| x.as_u64())
        .and_then(|n| u16::try_from(n).ok())
}

fn str_list(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(|x| x.as_sequence())
        .map(|seq| {
            seq.iter()
                .filter_map(|i| i.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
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
            let (path, mut max_early_data, mut early_data_header_name) =
                split_ws_early_data(raw_path);
            if max_early_data.is_none() {
                max_early_data = opts
                    .and_then(|o| o.get("max-early-data"))
                    .and_then(|n| n.as_u64())
                    .map(|n| n as u32);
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
        "grpc" => {
            let service_name = v
                .get("grpc-opts")
                .and_then(|o| s(o, "grpc-service-name"));
            Ok(TransportConfig::Grpc { service_name })
        }
        "h2" | "http" => {
            let opts = v.get("h2-opts").or_else(|| v.get("http-opts"));
            let path = opts.and_then(|o| s(o, "path"));
            let host = opts.and_then(|o| {
                s(o, "host").or_else(|| str_list(o, "host").into_iter().next())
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
        insecure: b(v, "skip-cert-verify"),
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
    let server = s(v, "server").ok_or_else(|| "missing server".to_string())?;
    let port = u16_field(v, "port").ok_or_else(|| "missing port".to_string())?;
    let name = s(v, "name").unwrap_or_else(|| format!("{kind} {server}:{port}"));

    let (protocol, transport, tls) = match kind.as_str() {
        "vless" => (
            ProtocolConfig::Vless {
                uuid: s(v, "uuid").ok_or_else(|| "missing uuid".to_string())?,
                flow: s(v, "flow"),
                packet_encoding: s(v, "packet-encoding"),
            },
            parse_clash_transport(v)?,
            parse_clash_tls(v, false),
        ),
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
        "ss" | "shadowsocks" => (
            ProtocolConfig::Shadowsocks {
                method: s(v, "cipher").ok_or_else(|| "missing cipher".to_string())?,
                password: s(v, "password").ok_or_else(|| "missing password".to_string())?,
                udp_over_tcp: b(v, "udp-over-tcp"),
            },
            TransportConfig::Tcp,
            TlsConfig::default(),
        ),
        "hysteria2" => (
            ProtocolConfig::Hysteria2 {
                password: s(v, "password").ok_or_else(|| "missing password".to_string())?,
                obfs_type: s(v, "obfs"),
                obfs_password: s(v, "obfs-password"),
                up_mbps: v.get("up").and_then(|x| x.as_u64()).map(|n| n as u32),
                down_mbps: v.get("down").and_then(|x| x.as_u64()).map(|n| n as u32),
            },
            TransportConfig::Tcp,
            parse_clash_tls(v, true),
        ),
        "tuic" => (
            ProtocolConfig::Tuic {
                uuid: s(v, "uuid").ok_or_else(|| "missing uuid".to_string())?,
                password: s(v, "password").unwrap_or_default(),
                congestion_control: s(v, "congestion-controller"),
                udp_relay_mode: s(v, "udp-relay-mode"),
            },
            TransportConfig::Tcp,
            parse_clash_tls(v, true),
        ),
        "wireguard" => {
            let mut addrs = Vec::new();
            if let Some(ip4) = s(v, "ip") {
                addrs.push(if ip4.contains('/') {
                    ip4
                } else {
                    format!("{ip4}/32")
                });
            }
            if let Some(ip6) = s(v, "ipv6") {
                addrs.push(if ip6.contains('/') {
                    ip6
                } else {
                    format!("{ip6}/128")
                });
            }
            if addrs.is_empty() {
                addrs.push("172.16.0.2/32".into());
            }
            let reserved = v.get("reserved").and_then(|r| {
                r.as_sequence().map(|seq| {
                    seq.iter()
                        .filter_map(|x| x.as_u64().map(|n| n as u8))
                        .collect::<Vec<_>>()
                })
            });
            (
                ProtocolConfig::WireGuard {
                    private_key: s(v, "private-key")
                        .ok_or_else(|| "missing private-key".to_string())?,
                    peer_public_key: s(v, "public-key")
                        .ok_or_else(|| "missing public-key".to_string())?,
                    pre_shared_key: s(v, "pre-shared-key"),
                    local_addresses: addrs,
                    reserved,
                    mtu: v.get("mtu").and_then(|x| x.as_u64()).map(|n| n as u32),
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
        created_at: now_ms(),
    };
    node.validate()?;
    Ok(node)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clash_yaml_multi_protocol() {
        let yaml = r#"
proxies:
  - name: "DE Hysteria2"
    type: hysteria2
    server: de.example.com
    port: 443
    password: secret-password
    sni: de.example.com
  - name: "NL VLESS Reality"
    type: vless
    server: nl.example.com
    port: 443
    uuid: 11111111-2222-3333-4444-555555555555
    tls: true
    servername: www.cloudflare.com
    reality-opts:
      public-key: pubkey123
      short-id: 1a2b
"#;
        let out = parse_clash_yaml(yaml, Some("sub-clash".into())).unwrap();
        assert!(out.errors.is_empty());
        assert_eq!(out.nodes.len(), 2);
        assert_eq!(out.nodes[0].subscription_id.as_deref(), Some("sub-clash"));
        assert_eq!(out.nodes[0].protocol.protocol_slug(), "hysteria2");
        assert_eq!(out.nodes[1].protocol.protocol_slug(), "vless");
    }
}
