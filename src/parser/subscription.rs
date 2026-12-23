//! Safe streaming HTTP(S) subscription fetcher and deduplicating server merge logic.

use crate::parser::uri::decode_base64_string;
use crate::parser::{parse_import_text, ImportReport};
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

fn parse_profile_title(header: &str) -> Option<String> {
    let trimmed = header.trim();
    if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("base64:") {
        decode_base64_string(&trimmed[7..])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    } else if !trimmed.is_empty() {
        Some(trimmed.to_string())
    } else {
        None
    }
}

pub async fn fetch_subscription(
    client: &reqwest::Client,
    url: &str,
    subscription_id: String,
) -> Result<FetchedSubscription, String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("Subscription URL must start with http:// or https://".into());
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

    let (upload, download, total, expire) = resp
        .headers()
        .get("subscription-userinfo")
        .and_then(|h| h.to_str().ok())
        .map(parse_userinfo_header)
        .unwrap_or((None, None, None, None));

    let title = resp
        .headers()
        .get("profile-title")
        .map(|h| String::from_utf8_lossy(h.as_bytes()).into_owned())
        .and_then(|s| parse_profile_title(&s));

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
    let report = parse_import_text(&text, Some(subscription_id));
    if report.nodes.is_empty() {
        return Err(if report.errors.is_empty() {
            "No valid servers found in subscription".into()
        } else {
            format!("No valid servers found ({})", report.errors[0])
        });
    }

    Ok(FetchedSubscription {
        report,
        title,
        upload,
        download,
        total,
        expire,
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
        if sub.auto_name {
            if let Some(title) = fetched.title {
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
                    errors: vec![],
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
                    errors: vec![],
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
}
