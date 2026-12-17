//! Unified entry point for importing server links, base64 subscriptions, Clash YAML, and V2Ray JSON.

pub mod clash;
pub mod subscription;
pub mod uri;
pub mod v2ray;

use crate::state::ServerNode;

#[derive(Clone, Debug, Default)]
pub struct ImportReport {
    pub nodes: Vec<ServerNode>,
    pub errors: Vec<String>,
}

/// Auto-detects the input format (V2Ray/Xray JSON, Clash/Mihomo YAML, URI list, or Base64 body)
/// and returns all parsed & validated `ServerNode` entries along with per-item parse diagnostics.
pub fn parse_import_text(raw: &str, subscription_id: Option<String>) -> ImportReport {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return ImportReport::default();
    }

    // 1. V2Ray / Xray JSON
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        if let Some(out) = v2ray::parse_v2ray_json(trimmed, subscription_id.clone()) {
            return ImportReport {
                nodes: out.nodes,
                errors: out.errors,
            };
        }
    }

    // 2. Clash / Mihomo YAML
    if trimmed.contains("proxies:") {
        if let Some(out) = clash::parse_clash_yaml(trimmed, subscription_id.clone()) {
            if !out.nodes.is_empty() || !out.errors.is_empty() {
                return ImportReport {
                    nodes: out.nodes,
                    errors: out.errors,
                };
            }
        }
    }

    // 3. Plain URI list
    if trimmed.contains("://") {
        return parse_uri_lines(trimmed, subscription_id);
    }

    // 4. Base64-encoded subscription (may contain URIs, Clash YAML, or V2Ray JSON)
    if let Some(decoded) = uri::decode_base64_string(trimmed) {
        let dec = decoded.trim_start_matches('\u{feff}').trim();
        if dec.starts_with('{') || dec.starts_with('[') {
            if let Some(out) = v2ray::parse_v2ray_json(dec, subscription_id.clone()) {
                return ImportReport {
                    nodes: out.nodes,
                    errors: out.errors,
                };
            }
        }
        if dec.contains("proxies:") {
            if let Some(out) = clash::parse_clash_yaml(dec, subscription_id.clone()) {
                if !out.nodes.is_empty() || !out.errors.is_empty() {
                    return ImportReport {
                        nodes: out.nodes,
                        errors: out.errors,
                    };
                }
            }
        }
        if dec.contains("://") {
            return parse_uri_lines(dec, subscription_id);
        }
    }

    ImportReport {
        nodes: Vec::new(),
        errors: vec!["Input does not match any supported server link, JSON, YAML, or base64 format".into()],
    }
}

fn parse_uri_lines(text: &str, subscription_id: Option<String>) -> ImportReport {
    let mut nodes = Vec::new();
    let mut errors = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') || l.starts_with("//") {
            continue;
        }
        match uri::parse_uri(l, subscription_id.clone()) {
            Ok(n) => nodes.push(n),
            Err(e) => errors.push(format!("Line {}: {e}", idx + 1)),
        }
    }
    ImportReport { nodes, errors }
}

pub fn looks_like_subscription_url(input: &str) -> bool {
    let t = input.trim();
    !t.contains('\n')
        && !t.contains('\r')
        && !t.contains(char::is_whitespace)
        && (t.starts_with("https://") || t.starts_with("http://"))
}
