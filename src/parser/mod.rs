//! Unified entry point for importing server links, base64 subscriptions, Clash YAML, and V2Ray JSON.

pub mod clash;
pub mod subscription;
pub mod uri;
pub mod v2ray;

use crate::state::ServerNode;

#[derive(Clone, Debug, Default)]
pub struct ImportReport {
    pub nodes: Vec<ServerNode>,
    pub info_notices: Vec<String>,
    pub title: Option<String>,
    pub upload: Option<u64>,
    pub download: Option<u64>,
    pub total: Option<u64>,
    pub expire: Option<u64>,
    pub errors: Vec<String>,
}

pub fn push_unique_notice(notices: &mut Vec<String>, text: &str) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return;
    }
    if !notices.iter().any(|existing| existing == trimmed) {
        notices.push(trimmed.to_string());
    }
}

fn partition_placeholder_nodes(
    nodes: Vec<ServerNode>,
    is_subscription: bool,
    notices: &mut Vec<String>,
) -> Vec<ServerNode> {
    let mut real = Vec::with_capacity(nodes.len());
    for node in nodes {
        if uri::is_placeholder_info_node(&node, is_subscription) {
            if let Some(remark) = uri::extract_meaningful_notice_name(&node) {
                push_unique_notice(notices, &remark);
            }
        } else {
            real.push(node);
        }
    }
    real
}

fn parse_comment_directives(text: &str, report: &mut ImportReport) {
    for line in text.lines() {
        let l = line.trim();
        let Some(body) = l.strip_prefix('#').map(str::trim) else {
            continue;
        };
        let Some((key, val)) = body.split_once(':') else {
            continue;
        };
        let k = key.trim().to_ascii_lowercase();
        let v = val.trim();
        match k.as_str() {
            "profile-title" => {
                if report.title.is_none() {
                    report.title = subscription::parse_encoded_header(v);
                }
            }
            "announce" => {
                if let Some(msg) = subscription::parse_encoded_header(v) {
                    for part in msg.lines() {
                        push_unique_notice(&mut report.info_notices, part);
                    }
                }
            }
            "subscription-userinfo" => {
                let (up, down, tot, exp) = subscription::parse_userinfo_header(v);
                if report.upload.is_none() {
                    report.upload = up;
                }
                if report.download.is_none() {
                    report.download = down;
                }
                if report.total.is_none() {
                    report.total = tot;
                }
                if report.expire.is_none() {
                    report.expire = exp;
                }
            }
            _ => {}
        }
    }
}

fn finalize_parsed_nodes(
    raw_text: &str,
    nodes: Vec<ServerNode>,
    extra_notices: Vec<String>,
    errors: Vec<String>,
    is_subscription: bool,
) -> ImportReport {
    let mut report = ImportReport {
        errors,
        ..Default::default()
    };
    parse_comment_directives(raw_text, &mut report);
    for n in extra_notices {
        push_unique_notice(&mut report.info_notices, &n);
    }
    // Filter out non-routable placeholder info nodes (e.g. `0:100`) on BOTH subscriptions and manual paste.
    report.nodes = partition_placeholder_nodes(nodes, is_subscription, &mut report.info_notices);
    report
}

/// Auto-detects the input format (V2Ray/Xray JSON, Clash/Mihomo YAML, URI list, or Base64 body)
/// and returns all parsed & validated `ServerNode` entries along with extracted panel info notices
/// and per-item parse diagnostics.
pub fn parse_import_text(raw: &str, subscription_id: Option<String>) -> ImportReport {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return ImportReport::default();
    }
    let is_subscription = subscription_id.is_some();

    // 1. V2Ray / Xray JSON
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        if let Some(out) = v2ray::parse_v2ray_json(trimmed, subscription_id.clone()) {
            return finalize_parsed_nodes(
                trimmed,
                out.nodes,
                out.info_notices,
                out.errors,
                is_subscription,
            );
        }
    }

    // 2. Clash / Mihomo YAML
    if trimmed.contains("proxies:") {
        if let Some(out) = clash::parse_clash_yaml(trimmed, subscription_id.clone()) {
            if !out.nodes.is_empty() || !out.errors.is_empty() || !out.info_notices.is_empty() {
                return finalize_parsed_nodes(
                    trimmed,
                    out.nodes,
                    out.info_notices,
                    out.errors,
                    is_subscription,
                );
            }
        }
    }

    // 3. Plain URI list or comment-directive feed (`#announce:`, `#profile-title:`, etc.)
    if trimmed.contains("://")
        || trimmed.contains("#announce:")
        || trimmed.contains("#profile-title:")
        || trimmed.contains("#subscription-userinfo:")
    {
        return parse_uri_lines(trimmed, subscription_id);
    }

    // 4. Base64-encoded subscription (may contain URIs, Clash YAML, or V2Ray JSON)
    if let Some(decoded) = uri::decode_base64_string(trimmed) {
        let dec = decoded.trim_start_matches('\u{feff}').trim();
        if dec.starts_with('{') || dec.starts_with('[') {
            if let Some(out) = v2ray::parse_v2ray_json(dec, subscription_id.clone()) {
                return finalize_parsed_nodes(
                    dec,
                    out.nodes,
                    out.info_notices,
                    out.errors,
                    is_subscription,
                );
            }
        }
        if dec.contains("proxies:") {
            if let Some(out) = clash::parse_clash_yaml(dec, subscription_id.clone()) {
                if !out.nodes.is_empty() || !out.errors.is_empty() || !out.info_notices.is_empty() {
                    return finalize_parsed_nodes(
                        dec,
                        out.nodes,
                        out.info_notices,
                        out.errors,
                        is_subscription,
                    );
                }
            }
        }
        if dec.contains("://")
            || dec.contains("#announce:")
            || dec.contains("#profile-title:")
            || dec.contains("#subscription-userinfo:")
        {
            return parse_uri_lines(dec, subscription_id);
        }
    }

    ImportReport {
        errors: vec!["Input does not match any supported server link, JSON, YAML, or base64 format".into()],
        ..Default::default()
    }
}

fn parse_uri_lines(text: &str, subscription_id: Option<String>) -> ImportReport {
    let is_subscription = subscription_id.is_some();
    let mut report = ImportReport::default();
    parse_comment_directives(text, &mut report);

    for (idx, line) in text.lines().enumerate() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') || l.starts_with("//") {
            continue;
        }
        match uri::parse_uri(l, subscription_id.clone()) {
            Ok(n) => {
                if uri::is_placeholder_info_node(&n, is_subscription) {
                    if let Some(remark) = uri::extract_meaningful_notice_name(&n) {
                        push_unique_notice(&mut report.info_notices, &remark);
                    }
                } else {
                    report.nodes.push(n);
                }
            }
            Err(e) => {
                if let Some(remark) = uri::extract_placeholder_remark(l, is_subscription) {
                    push_unique_notice(&mut report.info_notices, &remark);
                    continue;
                }
                report.errors.push(format!("Line {}: {e}", idx + 1));
            }
        }
    }
    report
}

pub fn looks_like_subscription_url(input: &str) -> bool {
    let t = input.trim();
    !t.contains('\n')
        && !t.contains('\r')
        && !t.contains(char::is_whitespace)
        && (t.starts_with("https://") || t.starts_with("http://"))
}
