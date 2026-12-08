//! One generic entry point from the web view into the core: `api(method, args)`.
//! Each method maps onto a `HopNode` call; results are the core's records as JSON.

use std::path::Path;

use hop_core::{HopError, HopNode, ImageInput};
use serde::Serialize;
use serde_json::{Value, json};

use crate::audio::CallAudio;
use crate::b64;
use crate::pubs::{self, PubsConfig};

type R = Result<Value, String>;

fn err(e: HopError) -> String {
    match e {
        HopError::Invalid { msg } => msg,
        HopError::NotFound => "Not found".into(),
        HopError::Network { msg } => format!("Network: {msg}"),
        HopError::Storage { msg } => format!("Storage: {msg}"),
        HopError::Crypto { msg } => format!("Crypto: {msg}"),
    }
}

fn out<T: Serialize>(r: Result<T, HopError>) -> R {
    let v = r.map_err(err)?;
    serde_json::to_value(v).map_err(|e| e.to_string())
}

fn s(a: &Value, k: &str) -> Result<String, String> {
    a.get(k)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("missing {k}"))
}
fn opt_s(a: &Value, k: &str) -> Option<String> {
    a.get(k).and_then(Value::as_str).map(str::to_owned)
}
fn num(a: &Value, k: &str, default: u32) -> u32 {
    a.get(k)
        .and_then(Value::as_u64)
        .map(|n| n as u32)
        .unwrap_or(default)
}
fn opt_i(a: &Value, k: &str) -> Option<i64> {
    a.get(k).and_then(Value::as_i64)
}
fn flag(a: &Value, k: &str) -> bool {
    a.get(k).and_then(Value::as_bool).unwrap_or(false)
}
fn list(a: &Value, k: &str) -> Vec<String> {
    a.get(k)
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn images(a: &Value) -> Result<Vec<ImageInput>, String> {
    let Some(items) = a.get("images").and_then(Value::as_array) else {
        return Ok(vec![]);
    };
    items
        .iter()
        .map(|i| {
            Ok(ImageInput {
                data: b64::decode(&s(i, "data")?)?,
                preview: b64::decode(&s(i, "preview")?)?,
                width: num(i, "width", 0) as u16,
                height: num(i, "height", 0) as u16,
                mime: s(i, "mime")?,
            })
        })
        .collect()
}

pub fn call(node: &HopNode, audio: &CallAudio, dir: &Path, method: &str, a: &Value) -> R {
    match method {
        // --- me
        "me" => out(node.me()),
        "export_mnemonic" => Ok(json!(node.export_mnemonic())),
        "status" => out(node.status()),
        "set_profile" => out(node.set_profile(opt_s(a, "display_name"), opt_s(a, "bio"))),
        "set_avatar" => {
            let bytes = match opt_s(a, "image") {
                Some(b) => Some(b64::decode(&b)?),
                None => None,
            };
            out(node.set_avatar(bytes))
        }
        // --- posting
        "post" => out(node.post(s(a, "text")?, opt_s(a, "reply_to"), opt_s(a, "quote"))),
        "post_with_images" => out(node.post_with_images(
            s(a, "text")?,
            opt_s(a, "reply_to"),
            opt_s(a, "quote"),
            images(a)?,
        )),
        "like" => out(node.like(s(a, "id")?)),
        "unlike" => out(node.unlike(s(a, "id")?)),
        "repost" => out(node.repost(s(a, "id")?)),
        "delete_post" => out(node.delete_post(s(a, "id")?)),
        // --- reading
        "home_timeline" => out(node.home_timeline(num(a, "limit", 30), opt_i(a, "before_ts"))),
        "network_timeline" => {
            out(node.network_timeline(num(a, "limit", 30), opt_i(a, "before_ts")))
        }
        "thread" => out(node.thread(s(a, "id")?)),
        "reply_summary" => out(node.reply_summary(s(a, "id")?)),
        "profile" => out(node.profile(s(a, "feed")?)),
        "posts_by" => out(node.posts_by(s(a, "feed")?, num(a, "limit", 30), opt_i(a, "before_ts"))),
        "replies_by" => {
            out(node.replies_by(s(a, "feed")?, num(a, "limit", 30), opt_i(a, "before_ts")))
        }
        "likes_by" => out(node.likes_by(s(a, "feed")?, num(a, "limit", 30), opt_i(a, "before_ts"))),
        "following" => out(node.following(s(a, "feed")?)),
        "followers" => out(node.followers(s(a, "feed")?)),
        "suggestions" => out(node.suggestions(num(a, "limit", 10))),
        "search" => out(node.search(s(a, "query")?)),
        "notifications" => out(node.notifications_grouped(num(a, "limit", 60))),
        "mark_notifications_read" => out(node.mark_notifications_read()),
        // --- people
        "follow" => out(node.follow(s(a, "feed")?)),
        "unfollow" => out(node.unfollow(s(a, "feed")?)),
        "block" => out(node.block(s(a, "feed")?)),
        "unblock" => out(node.unblock(s(a, "feed")?)),
        // --- images
        "image" => Ok(node
            .image(s(a, "hash")?)
            .map(|b| Value::String(b64::data_url(&b)))
            .unwrap_or(Value::Null)),
        "fetch_image" => out(node.fetch_image(s(a, "hash")?)),
        "storage_usage" => out(node.storage_usage()),
        "set_image_cache_limit" => out(node.set_image_cache_limit(
            a.get("bytes")
                .and_then(Value::as_u64)
                .unwrap_or(200_000_000),
        )),
        // --- messages
        "conversations" => out(node.conversations()),
        "messages" => out(node.messages(s(a, "with_feed")?, num(a, "limit", 200))),
        "send_message" => out(node.send_message(s(a, "to_feed")?, s(a, "text")?)),
        // --- groups
        "groups" => out(node.groups()),
        "create_group" => out(node.create_group(s(a, "name")?, list(a, "members"))),
        "group_add" => out(node.group_add(s(a, "group_id")?, list(a, "members"))),
        "group_remove" => out(node.group_remove(s(a, "group_id")?, list(a, "members"))),
        "group_rename" => out(node.group_rename(s(a, "group_id")?, s(a, "name")?)),
        "leave_group" => out(node.leave_group(s(a, "group_id")?)),
        "group_messages" => out(node.group_messages(s(a, "group_id")?, num(a, "limit", 200))),
        "send_group_message" => out(node.send_group_message(s(a, "group_id")?, s(a, "text")?)),
        // --- invites and pubs
        "create_invite" => out(node.create_invite()),
        "accept_invite" => out(node.accept_invite(s(a, "code")?)),
        "pubs_info" => pubs_info(node, dir),
        "add_pub" => add_pub(node, dir, &s(a, "text")?),
        "remove_pub" => remove_pub(node, dir, &s(a, "feed")?),
        "set_auto_pubs" => out(node.set_auto_pubs(flag(a, "on"))),
        "auto_pubs_enabled" => Ok(json!(node.auto_pubs_enabled())),
        // --- calls (voice)
        "call_start" => out(node.call_start(s(a, "feed")?, false)),
        "call_accept" => out(node.call_accept(s(a, "call_id")?, false)),
        "call_decline" => out(node.call_decline(s(a, "call_id")?)),
        "call_end" => out(node.call_end(s(a, "call_id")?)),
        "call_set_muted" => {
            let muted = flag(a, "muted");
            audio.set_muted(muted);
            out(node.call_set_muted(s(a, "call_id")?, muted))
        }
        "call_stats" => out(node.call_stats(s(a, "call_id")?)),
        // --- sound check for the Settings page (no network, no account)
        "audio_info" => Ok(crate::audio::describe()),
        "audio_test_tone" => crate::audio::test_tone().map(|_| Value::Null),
        "audio_mic_level" => crate::audio::mic_level().map(|l| json!(l)),
        other => Err(format!("unknown method: {other}")),
    }
}

/// The pubs in use, each labelled the way the phone labels them: a default, one chosen automatically,
/// or one the person added.
fn pubs_info(node: &HopNode, dir: &Path) -> R {
    let defaults: Vec<String> = hop_core::default_pubs_cached(dir)
        .into_iter()
        .map(|d| d.feed)
        .collect();
    let rows = node.pubs_info().map_err(err)?;
    Ok(Value::Array(
        rows.into_iter()
            .map(|p| {
                let label = if defaults.contains(&p.feed) { "Default" } else if p.auto { "Auto" } else { "Added by you" };
                json!({ "feed": p.feed, "name": p.name, "auto": p.auto, "connected": p.connected, "label": label })
            })
            .collect(),
    ))
}

/// Adds a pub from its invite code (`hop1.…`), or by its node id (`@…`). The invite is kept, so the pub
/// is joined again at every start.
fn add_pub(node: &HopNode, dir: &Path, text: &str) -> R {
    let mut cfg = PubsConfig::load(dir);
    if let Some(code) = pubs::find_invite(text) {
        let info = hop_core::parse_invite(code.clone())
            .map_err(|_| "That invite code isn't valid.".to_string())?;
        if !info.is_pub {
            return Err(
                "That's a friend's invite, not a pub's. Friends' invites go on the Invite page."
                    .into(),
            );
        }
        cfg.removed.retain(|f| f != &info.inviter);
        if !cfg.invites.contains(&code) {
            cfg.invites.push(code.clone());
        }
        cfg.save(dir)?;
        let p = node.accept_invite(code).map_err(err)?;
        let name = p
            .display_name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or(p.generated_name);
        return Ok(json!({ "message": format!("Added {name}") }));
    }
    let id = text.trim();
    if id.starts_with('@') && id.len() > 10 {
        cfg.removed.retain(|f| f != id);
        cfg.save(dir)?;
        node.join_pub(id.to_string()).map_err(err)?;
        return Ok(json!({ "message": "Pub added" }));
    }
    Err("Paste a pub's invite (hop1.…) or its node id (@…).".into())
}

/// Stops using a pub, and remembers it: a removed default does not come back at the next start.
fn remove_pub(node: &HopNode, dir: &Path, feed: &str) -> R {
    let mut cfg = PubsConfig::load(dir);
    if hop_core::default_pubs_cached(dir)
        .iter()
        .any(|d| d.feed == feed)
        && !cfg.removed.iter().any(|f| f == feed)
    {
        cfg.removed.push(feed.to_string());
    }
    cfg.invites.retain(|i| {
        hop_core::parse_invite(i.clone())
            .map(|x| x.inviter != feed)
            .unwrap_or(true)
    });
    cfg.save(dir)?;
    out(node.remove_pub(feed.to_string()))
}
