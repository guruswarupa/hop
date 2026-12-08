//! Which pubs this computer uses, the same way the phone does: the default list (`pubs.json`), minus any
//! default the person removed, plus the pubs they added by invite code. The node is given these at
//! every start, so a pub added once stays.

use std::path::Path;

use hop_core::DefaultPub;
use serde::{Deserialize, Serialize};

const FILE: &str = "pubs-config.json";

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct PubsConfig {
    /// Invite codes of pubs added by hand.
    #[serde(default)]
    pub invites: Vec<String>,
    /// Feed ids of default pubs the person removed; they stay removed.
    #[serde(default)]
    pub removed: Vec<String>,
}

impl PubsConfig {
    pub fn load(dir: &Path) -> PubsConfig {
        std::fs::read_to_string(dir.join(FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(FILE), text).map_err(|e| e.to_string())
    }

    /// The invite codes the node starts with: defaults that were not removed, then the ones added by hand.
    pub fn startup_invites(&self, defaults: &[DefaultPub]) -> Vec<String> {
        let mut out: Vec<String> = defaults
            .iter()
            .filter(|d| !self.removed.contains(&d.feed))
            .map(|d| d.invite.clone())
            .collect();
        for i in &self.invites {
            if !out.contains(i) {
                out.push(i.clone());
            }
        }
        out
    }
}

/// The first Hop invite code (`hop1.` then base32 letters and digits) in pasted text, which may carry
/// quotes, spaces or a whole message around it.
pub fn find_invite(text: &str) -> Option<String> {
    text.split(|c: char| {
        c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '(' | ')' | ',' | ';')
    })
    .map(|t| t.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.'))
    .find(|t| {
        t.strip_prefix("hop1.").is_some_and(|rest| {
            rest.len() >= 20
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
        })
    })
    .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dp(name: &str, feed: &str, invite: &str) -> DefaultPub {
        DefaultPub {
            name: name.into(),
            feed: feed.into(),
            invite: invite.into(),
        }
    }

    #[test]
    fn startup_has_defaults_minus_removed_plus_added_without_duplicates() {
        let defaults = vec![dp("A", "@a", "hop1.aaaa"), dp("B", "@b", "hop1.bbbb")];
        let mut c = PubsConfig::default();
        assert_eq!(c.startup_invites(&defaults), vec!["hop1.aaaa", "hop1.bbbb"]);
        c.removed.push("@b".into());
        c.invites = vec!["hop1.cccc".into(), "hop1.aaaa".into()];
        assert_eq!(c.startup_invites(&defaults), vec!["hop1.aaaa", "hop1.cccc"]);
    }

    #[test]
    fn config_survives_a_restart_and_a_missing_or_broken_file() {
        let dir = std::env::temp_dir().join(format!("hop-pubs-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(PubsConfig::load(&dir), PubsConfig::default());
        let c = PubsConfig {
            invites: vec!["hop1.zzzz".into()],
            removed: vec!["@x".into()],
        };
        c.save(&dir).unwrap();
        assert_eq!(PubsConfig::load(&dir), c);
        std::fs::write(dir.join(FILE), "not json").unwrap();
        assert_eq!(PubsConfig::load(&dir), PubsConfig::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_an_invite_in_pasted_text() {
        let code = "hop1.knzbtgpuia6iaytmcp4uijdvegzmfcwfh6ozp2nnsmcqjwnqh3iqaabza43n4nfueqj26pgpt22wbcwiae";
        assert_eq!(find_invite(code).as_deref(), Some(code));
        assert_eq!(
            find_invite(&format!("  \"{code}\"\n")).as_deref(),
            Some(code)
        );
        assert_eq!(
            find_invite(&format!("Join my pub: {code}, see you!")).as_deref(),
            Some(code)
        );
        assert_eq!(find_invite("hop1.short"), None);
        assert_eq!(find_invite("@abcdef"), None);
        assert_eq!(find_invite("hop1.UPPERCASEUPPERCASEUPPERCASE"), None);
    }
}
