//! Community health summary: aggregated "runs stable / lower FPS / crashed" counts per mod.
//! Kept on disk after a voluntary sync or import; never uploaded by the app itself.

use std::{
    collections::BTreeMap,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::fsx;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stat {
    pub stable: u32,
    pub slow: u32,
    pub crash: u32,
}

impl Stat {
    pub fn total(&self) -> u32 {
        self.stable + self.slow + self.crash
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CommunityHealth {
    pub updated: String,
    pub mods: BTreeMap<String, Stat>,
}

/// A single user's anonymised contribution: only uid -> verdict, no names or paths.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Contribution {
    pub app: String,
    pub version: String,
    pub exported_at: String,
    pub votes: BTreeMap<String, String>,
}

pub fn load(data: &Path) -> CommunityHealth {
    fsx::read_json(&data.join("community_health.json")).unwrap_or_default()
}

pub fn save(data: &Path, health: &CommunityHealth) -> Result<()> {
    fsx::write_json(&data.join("community_health.json"), health)
}

/// Merge a newer summary into the stored one, keeping the larger count per verdict so syncing twice
/// does not double the numbers.
pub fn merge(into: &mut CommunityHealth, other: &CommunityHealth) {
    for (uid, s) in &other.mods {
        let e = into.mods.entry(uid.clone()).or_default();
        e.stable = e.stable.max(s.stable);
        e.slow = e.slow.max(s.slow);
        e.crash = e.crash.max(s.crash);
    }
    if other.updated > into.updated {
        into.updated = other.updated.clone();
    }
}

/// Parse a community summary. Accepts the full object, or a bare `{ "uid": { ... } }` map for convenience.
pub fn parse_summary(text: &str) -> Result<CommunityHealth> {
    let value: serde_json::Value = serde_json::from_str(text).context("社区健康度文件不是有效的 JSON")?;
    if value.get("mods").is_some() {
        let parsed: CommunityHealth = serde_json::from_value(value).context("社区健康度文件格式不正确：mods 字段应为 { uid: { stable, slow, crash } }")?;
        return Ok(parsed);
    }
    let mods: BTreeMap<String, Stat> = serde_json::from_value(value).context("社区健康度文件格式不正确：应为 { mods: { uid: { stable, slow, crash } } }")?;
    Ok(CommunityHealth { updated: String::new(), mods })
}

/// Build a contribution object from local votes; refuses when there is nothing to share.
pub fn contribution(votes: &BTreeMap<String, String>, version: &str) -> Result<Contribution> {
    ensure!(!votes.is_empty(), "本机还没有任何健康度自评，先在模组详情页点「运行稳定 / 帧率下降 / 导致崩溃」。");
    Ok(Contribution {
        app: "GTA6ModManager".into(),
        version: version.into(),
        exported_at: chrono::Local::now().to_rfc3339(),
        votes: votes.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_summary_parses_and_merging_twice_does_not_double() {
        let a = parse_summary(r#"{"updated":"2027-01-02","mods":{"m:a":{"stable":5,"slow":1,"crash":2}}}"#).unwrap();
        let b = parse_summary(r#"{"m:b":{"stable":3,"slow":0,"crash":0}}"#).unwrap();
        let mut into = CommunityHealth::default();
        merge(&mut into, &a);
        merge(&mut into, &a);
        merge(&mut into, &b);
        let sa = &into.mods["m:a"];
        assert_eq!((sa.stable, sa.slow, sa.crash, sa.total()), (5, 1, 2, 8));
        assert_eq!(into.mods["m:b"].stable, 3);
        assert!(parse_summary("not json").is_err());
    }
}
