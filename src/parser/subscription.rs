//! Safe streaming HTTP(S) subscription fetcher and deduplicating server merge logic.

use crate::parser::uri::decode_base64_string;
use crate::parser::{parse_import_text, push_unique_notice, ImportReport};
use crate::state::{now_ms, PersistedState, ServerNode};
use futures_util::StreamExt;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

const MAX_SUBSCRIPTION_BYTES: usize = 5 * 1024 * 1024;
const FETCH_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Clone, Debug, Default)]
pub struct FetchedSubscription {
    pub report: ImportReport,
    pub title: Option<String>,
    pub upload: Option<u64>,
    pub download: Option<u64>,
    pub total: Option<u64>,
    pub expire: Option<u64>,
    pub info_notices: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct MergeSummary {
    pub total_in_feed: usize,
    pub added: usize,
    #[allow(dead_code)]
    pub unchanged: usize,
    pub removed: usize,
    #[allow(dead_code)]
    pub active_removed: bool,
    #[allow(dead_code)]
    pub errors: Vec<String>,
}

pub fn parse_userinfo_header(header: &str) -> (Option<u64>, Option<u64>, Option<u64>, Option<u64>) {
    let mut upload = None;
    let mut download = None;
    let mut total = None;
    let mut expire = None;
    for part in header.split(';') {
        if let Some((k, v)) = part.split_once('=') {
            let trimmed = v.trim();
            let val = trimmed.parse::<u64>().ok().or_else(|| {
                trimmed
                    .parse::<f64>()
                    .ok()
                    .filter(|f| f.is_finite() && *f >= 0.0 && *f <= u64::MAX as f64)
                    .map(|f| f.round() as u64)
            });
            match k.trim().to_ascii_lowercase().as_str() {
                "upload" => upload = val,
                "download" => download = val,
                "total" => total = val,
                "expire" => expire = val,
                _ => {}
            }
        }
    }
    (upload, download, total, expire)
}

pub fn parse_encoded_header(header: &str) -> Option<String> {
    let trimmed = header.trim();
    if trimmed
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("base64:"))
    {
        decode_base64_string(&trimmed[7..])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    } else if !trimmed.is_empty() {
        Some(trimmed.to_string())
    } else {
        None
    }
}

/// Extracts a clean subscription name from a provider notice such as `"نام سرویس: LoneShield_Special1"`
/// when the HTTP response did not include a `profile-title` header.
fn derive_name_from_notices(notices: &[String]) -> Option<String> {
    const PERSIAN_PREFIXES: &[&str] = &[
        "نام سرویس:",
        "نام سرويس:",
        "سرویس:",
        "سرويس:",
        "نام اشتراک:",
    ];
    const ASCII_PREFIXES: &[&str] = &["service:", "service name:", "account:", "profile:"];
    for notice in notices {
        let trimmed = notice.trim();
        for prefix in PERSIAN_PREFIXES {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                let name = rest.trim();
                if !name.is_empty() {
                    return Some(name.to_string());
                }
            }
        }
        for prefix in ASCII_PREFIXES {
            if trimmed.len() >= prefix.len()
                && trimmed.is_char_boundary(prefix.len())
                && trimmed[..prefix.len()].eq_ignore_ascii_case(prefix)
            {
                let name = trimmed[prefix.len()..].trim();
                if !name.is_empty() {
                    return Some(name.to_string());
                }
            }
        }
    }
    None
}

pub async fn fetch_subscription(
    client: &reqwest::Client,
    url: &str,
    subscription_id: String,
) -> Result<FetchedSubscription, String> {
    let trimmed = url.trim();
    let parsed_url = url::Url::parse(trimmed)
        .map_err(|_| "Subscription URL must be a valid http:// or https:// URL".to_string())?;
    if !matches!(parsed_url.scheme(), "http" | "https") {
        return Err("Subscription URL must start with http:// or https://".into());
    }
    if let Some(host) = parsed_url.host_str() {
        if crate::platform::is_unsafe_redirect_host(host) {
            return Err("Refusing subscription fetch from local/private network address".into());
        }
    } else {
        return Err("Subscription URL is missing host".into());
    }

    let resp = client
        .get(trimmed)
        .timeout(FETCH_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("Failed to reach subscription URL: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Subscription server returned HTTP {}", resp.status()));
    }

    if let Some(len) = resp.content_length() {
        if len as usize > MAX_SUBSCRIPTION_BYTES {
            return Err("Subscription response exceeds 5 MB limit".into());
        }
    }

    let (h_upload, h_download, h_total, h_expire) = resp
        .headers()
        .get("subscription-userinfo")
        .and_then(|h| h.to_str().ok())
        .map(parse_userinfo_header)
        .unwrap_or((None, None, None, None));

    let h_title = resp
        .headers()
        .get("profile-title")
        .map(|h| String::from_utf8_lossy(h.as_bytes()).into_owned())
        .and_then(|s| parse_encoded_header(&s));

    let h_announce = resp
        .headers()
        .get("announce")
        .map(|h| String::from_utf8_lossy(h.as_bytes()).into_owned())
        .and_then(|s| parse_encoded_header(&s));

    // Stream chunks with strict memory ceiling so chunked responses cannot OOM the app.
    let mut buf = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Error reading subscription stream: {e}"))?;
        if buf.len().saturating_add(bytes.len()) > MAX_SUBSCRIPTION_BYTES {
            return Err("Subscription response exceeds 5 MB limit".into());
        }
        buf.extend_from_slice(&bytes);
    }

    let text = String::from_utf8_lossy(&buf);
    let trimmed_body = text.trim_start_matches('\u{feff}').trim_start();
    let lower_head: String = trimmed_body
        .chars()
        .take(32)
        .collect::<String>()
        .to_ascii_lowercase();
    if lower_head.starts_with("<!doctype html") || lower_head.starts_with("<html") {
        return Err("Subscription URL returned an HTML page instead of a server list".into());
    }

    let report = parse_import_text(&text, Some(subscription_id));
    let mut info_notices = Vec::new();
    if let Some(ann) = h_announce {
        for part in ann.lines() {
            push_unique_notice(&mut info_notices, part);
        }
    }
    for notice in &report.info_notices {
        push_unique_notice(&mut info_notices, notice);
    }

    // Bug fix (TECH-05): Never treat a corrupt HTTP 200 payload with parse errors and 0 valid
    // servers as success just because an `announce` header or placeholder existed — otherwise
    // existing working servers would be wiped!
    if report.nodes.is_empty() && (!report.errors.is_empty() || info_notices.is_empty()) {
        return Err(if report.errors.is_empty() {
            "No valid servers found in subscription".into()
        } else {
            format!("No valid servers found ({})", report.errors[0])
        });
    }

    let title = h_title.or_else(|| report.title.clone());
    let upload = h_upload.or(report.upload);
    let download = h_download.or(report.download);
    let total = h_total.or(report.total);
    let expire = h_expire.or(report.expire);

    Ok(FetchedSubscription {
        report,
        title,
        upload,
        download,
        total,
        expire,
        info_notices,
    })
}

/// Replaces servers belonging to `sub_id` while preserving the `id` and `created_at` of unchanged
/// servers (by `identity_key`) and **never** creating duplicate entries.
/// If the currently connected server was removed upstream while the tunnel is running, it is kept
/// in `state.servers` and marked in `state.removed_server_ids` until disconnect.
pub fn merge_subscription_servers(
    state: &mut PersistedState,
    sub_id: &str,
    fetched: FetchedSubscription,
    tunnel_running: bool,
) -> MergeSummary {
    let old_for_sub: Vec<ServerNode> = state
        .servers
        .iter()
        .filter(|s| s.subscription_id.as_deref() == Some(sub_id))
        .cloned()
        .collect();

    let mut old_by_identity: HashMap<String, Vec<ServerNode>> = HashMap::new();
    for old in &old_for_sub {
        old_by_identity
            .entry(old.identity_key())
            .or_default()
            .push(old.clone());
    }

    let mut deduplicated_new = Vec::new();
    let mut seen_feed_identities = HashSet::new();
    let mut preserved_ids = HashSet::new();
    let mut unchanged = 0usize;

    for mut node in fetched.report.nodes {
        node.subscription_id = Some(sub_id.to_string());
        let key = node.identity_key();
        if !seen_feed_identities.insert(key.clone()) {
            continue;
        }
        if let Some(old_list) = old_by_identity.get_mut(&key) {
            if let Some(old) = old_list.pop() {
                node.id = old.id;
                node.created_at = old.created_at;
                node.favorite = old.favorite;
                preserved_ids.insert(node.id.clone());
                unchanged += 1;
            }
        }
        deduplicated_new.push(node);
    }

    let removed_ids: Vec<String> = old_for_sub
        .iter()
        .filter(|old| !preserved_ids.contains(&old.id))
        .map(|old| old.id.clone())
        .collect();

    let active_id = state.active_server_id.clone();
    let active_removed = active_id
        .as_ref()
        .is_some_and(|aid| removed_ids.contains(aid));
    let keep_active_until_disconnect = active_removed && tunnel_running;

    // Remove ALL previous entries of this subscription EXCEPT an active connected server that was
    // removed upstream (which will be cleaned up on disconnect). Unchanged servers are replaced
    // cleanly by `deduplicated_new` below, preventing any duplication!
    state.servers.retain(|s| {
        if s.subscription_id.as_deref() != Some(sub_id) {
            return true;
        }
        keep_active_until_disconnect && active_id.as_deref() == Some(s.id.as_str())
    });

    // Clear any reappearing preserved IDs out of `removed_server_ids` so they won't be deleted on disconnect!
    if !preserved_ids.is_empty() {
        state
            .removed_server_ids
            .retain(|id| !preserved_ids.contains(id));
    }

    if keep_active_until_disconnect {
        if let Some(aid) = &active_id {
            if !state.removed_server_ids.contains(aid) {
                state.removed_server_ids.push(aid.clone());
            }
        }
    }

    let total_in_feed = deduplicated_new.len();
    state.servers.extend(deduplicated_new);

    if state.active_server_id.is_none() || (active_removed && !keep_active_until_disconnect) {
        state.active_server_id = state
            .servers
            .iter()
            .find(|s| s.subscription_id.as_deref() == Some(sub_id))
            .map(|s| s.id.clone())
            .or_else(|| state.servers.first().map(|s| s.id.clone()));
    }

    let mut merged_notices = Vec::new();
    for n in &fetched.info_notices {
        push_unique_notice(&mut merged_notices, n);
    }
    for n in &fetched.report.info_notices {
        push_unique_notice(&mut merged_notices, n);
    }

    if let Some(sub) = state.subscriptions.iter_mut().find(|s| s.id == sub_id) {
        sub.last_updated = Some(now_ms());
        sub.profile_count = total_in_feed;
        sub.last_error = None;
        sub.upload = fetched.upload;
        sub.download = fetched.download;
        sub.total = fetched.total;
        sub.expire = fetched.expire;
        sub.failed_updates = 0;
        sub.retry_after = None;
        sub.info_notices = merged_notices.clone();
        if sub.auto_name {
            if let Some(title) = fetched
                .title
                .or_else(|| derive_name_from_notices(&merged_notices))
            {
                sub.name = title;
                sub.auto_name = false;
            }
        }
    }

    MergeSummary {
        total_in_feed,
        added: total_in_feed.saturating_sub(unchanged),
        unchanged,
        removed: removed_ids.len(),
        active_removed,
        errors: fetched.report.errors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::uri::parse_uri;
    use crate::state::Subscription;

    #[test]
    fn repeated_subscription_refresh_never_duplicates_servers() {
        let link = "trojan://secret@node1.example.com:443?sni=node1.example.com#Node1";
        let mut state = PersistedState::default();
        state.subscriptions.push(Subscription {
            id: "sub-a".into(),
            name: "Provider".into(),
            url: "https://example.com/sub".into(),
            ..Default::default()
        });

        // Initial refresh
        let node1 = parse_uri(link, Some("sub-a".into())).unwrap();
        let summary1 = merge_subscription_servers(
            &mut state,
            "sub-a",
            FetchedSubscription {
                report: ImportReport {
                    nodes: vec![node1],
                    ..Default::default()
                },
                ..Default::default()
            },
            false,
        );
        assert_eq!(state.servers.len(), 1);
        assert_eq!(summary1.added, 1);
        let original_id = state.servers[0].id.clone();
        state.servers[0].favorite = true;

        // Second refresh with identical server
        let node2 = parse_uri(link, Some("sub-a".into())).unwrap();
        let summary2 = merge_subscription_servers(
            &mut state,
            "sub-a",
            FetchedSubscription {
                report: ImportReport {
                    nodes: vec![node2],
                    ..Default::default()
                },
                ..Default::default()
            },
            false,
        );
        assert_eq!(state.servers.len(), 1, "unchanged servers must never duplicate");
        assert_eq!(state.servers[0].id, original_id);
        assert!(state.servers[0].favorite, "favorite flag must survive subscription refresh");
        assert_eq!(summary2.added, 0);
        assert_eq!(summary2.unchanged, 1);
        assert_eq!(summary2.removed, 0);
    }

    #[test]
    fn extracts_all_placeholder_info_notices_without_dedup_loss_or_fake_servers() {
        use base64::engine::general_purpose::STANDARD;
        use base64::Engine;

        let make_info_vmess = |ps: &str, port: u16, id: &str| {
            let json = serde_json::json!({
                "v": "2",
                "ps": ps,
                "add": "0",
                "port": port,
                "id": id,
                "aid": "0",
                "net": "tcp",
                "type": "none",
                "tls": ""
            });
            format!("vmess://{}", STANDARD.encode(json.to_string()))
        };

        let same_uuid = "11111111-2222-3333-4444-555555555555";
        let feed = [
            "#announce: base64:2LPZhNin2YUg2K/ZiNiz2KrYp9mG",
            &make_info_vmess("v3.3.1 | آپدیت کنید", 100, same_uuid),
            &make_info_vmess("477.65 GB / 500.0 GB - 8m 25d", 100, same_uuid),
            &make_info_vmess("نام سرویس: LoneShield_Special1", 100, same_uuid),
            &make_info_vmess("نسخه پشتیبان v3.3.1", 0, "0"),
            "vless://0@0:100#پشتیبانی%20تلگرام",
            "vless://11111111-2222-3333-4444-555555555555@de1.example.com:443?security=reality&pbk=PubKey123&sni=www.cloudflare.com#DE1",
            "trojan://secret@nl1.example.com:443?sni=nl1.example.com#NL1",
        ]
        .join("\n");

        let report = parse_import_text(&feed, Some("sub-ls".into()));
        assert_eq!(report.nodes.len(), 2, "only real servers must enter state.servers");
        assert!(report.errors.is_empty(), "placeholder info URIs must not be errors: {:?}", report.errors);
        assert_eq!(
            report.info_notices,
            vec![
                "سلام دوستان",
                "v3.3.1 | آپدیت کنید",
                "477.65 GB / 500.0 GB - 8m 25d",
                "نام سرویس: LoneShield_Special1",
                "نسخه پشتیبان v3.3.1",
                "پشتیبانی تلگرام",
            ]
        );

        let mut state = PersistedState::default();
        state.subscriptions.push(Subscription {
            id: "sub-ls".into(),
            name: "Subscription 1".into(),
            auto_name: true,
            url: "https://example.com/sub".into(),
            ..Default::default()
        });

        let summary = merge_subscription_servers(
            &mut state,
            "sub-ls",
            FetchedSubscription {
                info_notices: report.info_notices.clone(),
                report,
                ..Default::default()
            },
            false,
        );
        assert_eq!(summary.total_in_feed, 2);
        assert_eq!(state.servers.len(), 2);
        assert_eq!(state.subscriptions[0].name, "LoneShield_Special1");
        assert_eq!(state.subscriptions[0].info_notices.len(), 6);
        assert_eq!(state.subscriptions[0].info_notices[1], "v3.3.1 | آپدیت کنید");
        let active_id = state.active_server_id.as_deref().unwrap();
        let active_srv = state.servers.iter().find(|s| s.id == active_id).unwrap();
        assert_eq!(active_srv.server, "de1.example.com");
    }

    #[test]
    fn parse_encoded_header_handles_persian_utf8_without_char_boundary_panic() {
        // Byte 7 lands inside a 2-byte Persian character in "سلام" / "سرویس" — must never panic!
        assert_eq!(parse_encoded_header("سلام"), Some("سلام".to_string()));
        assert_eq!(parse_encoded_header("سرویس تست"), Some("سرویس تست".to_string()));
        assert_eq!(
            parse_encoded_header("base64:2LPZhNin2YU="),
            Some("سلام".to_string())
        );
    }
}
