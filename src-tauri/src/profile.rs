//! Personal profile bundles (settings, sources, favourites, lists, presets, load order, glossary,
//! hand translations, health votes) and the storage usage overview.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{
    app::Settings,
    fsx,
    net::Net,
    presets::Presets,
    translate::{self, Glossary, TranslationEntry},
};

/// The keys of settings that travel between PCs. Paths, runner choices and secrets stay behind.
const SHARE_KEYS: &[&str] = &[
    "sourcesOff", "sourcesOn", "links", "favourites", "lists", "notes", "accent", "reduceMotion", "sounds", "startPage",
    "refreshOnStart", "sourceRefreshMins", "backupDays", "deleteAfterInstall", "saveCopies", "language", "uiScale", "autoStart",
    "tray", "downloadLimitKbps", "translateEngine", "hotkey", "autoFastSources", "loadOrder", "healthVotes", "customSources",
    "autoUpdate", "crashReports", "allowPrograms", "allowedPrograms", "modpacksServer", "fetchLoaders", "loadersByHand", "pkgAiAssist",
    "pagesInBrowser", "agentsOn", "agentsMayChange", "proxyUrl", "networkMode", "ghMirrors", "watchSeen", "aiBaseUrl", "aiModel",
    "communityHealthUrl",
];

pub const BUNDLE_APP: &str = "GTA6ModManager";
pub const BUNDLE_KIND: &str = "profile";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    pub presets: usize,
    pub glossary: usize,
    pub overrides: usize,
    pub settings: usize,
}

/// Build the portable bundle from what is on this PC right now.
pub fn bundle(net: &Net, data: &Path, settings: &Settings) -> Result<Value> {
    let full = serde_json::to_value(settings)?;
    let mut kept = Map::new();
    if let Some(obj) = full.as_object() {
        for k in SHARE_KEYS {
            if let Some(v) = obj.get(*k) {
                kept.insert((*k).to_string(), v.clone());
            }
        }
    }
    let presets: Presets = fsx::read_json(&data.join("presets.json")).unwrap_or_default();
    let glossary: Vec<Glossary> = translate::glossary(net);
    let overrides: Vec<TranslationEntry> = translate::entries(net).into_iter().filter(|e| e.engine == "manual").collect();
    Ok(json!({
        "app": BUNDLE_APP,
        "kind": BUNDLE_KIND,
        "format": 1,
        "version": env!("CARGO_PKG_VERSION"),
        "exportedAt": chrono::Local::now().to_rfc3339(),
        "settings": Value::Object(kept),
        "presets": presets.presets,
        "glossary": glossary,
        "overrides": overrides,
    }))
}

/// Write the bundle to `path`.
pub fn export(net: &Net, data: &Path, settings: &Settings, path: &Path) -> Result<String> {
    let b = bundle(net, data, settings)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    fsx::write_json(path, &b)?;
    Ok(path.display().to_string())
}

/// Read a bundle, merge the portable parts into this PC, and return the settings to save plus counts.
/// Machine paths (game folder, runner, download folder, API key) are always kept from `current`.
pub fn apply(net: &Net, data: &Path, value: &Value, current: &Settings) -> Result<(Settings, Applied)> {
    ensure!(value.get("app").and_then(|v| v.as_str()) == Some(BUNDLE_APP), "这不是 GTA6 模组管理器的个人资料包");
    ensure!(value.get("kind").and_then(|v| v.as_str()).unwrap_or(BUNDLE_KIND) == BUNDLE_KIND, "资料包类型不正确");
    let mut base = serde_json::to_value(current)?;
    let mut applied = Applied::default();
    if let (Some(dst), Some(src)) = (base.as_object_mut(), value.get("settings").and_then(|v| v.as_object())) {
        for k in SHARE_KEYS {
            if let Some(v) = src.get(*k) {
                dst.insert((*k).to_string(), v.clone());
                applied.settings += 1;
            }
        }
    }
    let mut next: Settings = serde_json::from_value(base).context("资料包里的设置无法读取（可能来自更新的版本）")?;
    // Keep secrets and local-only acknowledgements from this PC.
    next.ai_api_key = current.ai_api_key.clone();
    next.onboarded = current.onboarded;
    next.seen_notes = current.seen_notes.clone();
    next.seen_vodka = current.seen_vodka;
    next.seen_warnings = current.seen_warnings;
    next.seen_crash = current.seen_crash;
    next.crash_from = current.crash_from;

    // Presets: overwrite same-named presets, keep the rest.
    if let Some(v) = value.get("presets") {
        let incoming: Presets = serde_json::from_value(v.clone()).context("资料包里的配置档格式不正确")?;
        let mut now: Presets = fsx::read_json(&data.join("presets.json")).unwrap_or_default();
        for (name, p) in incoming.presets {
            applied.presets += 1;
            now.presets.insert(name, p);
        }
        fsx::write_json(&data.join("presets.json"), &now)?;
    }
    if let Some(v) = value.get("glossary") {
        let terms: Vec<Glossary> = serde_json::from_value(v.clone()).context("资料包里的术语表格式不正确")?;
        applied.glossary = terms.len();
        translate::set_glossary(net, terms)?;
    }
    if let Some(v) = value.get("overrides") {
        let items: Vec<TranslationEntry> = serde_json::from_value(v.clone()).context("资料包里的手工译文格式不正确")?;
        applied.overrides = items.len();
        translate::set_overrides(net, items)?;
    }
    Ok((next, applied))
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StorageUse {
    pub id: String,
    pub label: String,
    pub bytes: u64,
    pub files: u64,
    pub clearable: bool,
    pub path: String,
}

fn dir_stats(dir: &Path) -> (u64, u64) {
    let mut bytes = 0u64;
    let mut files = 0u64;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if let Ok(meta) = e.metadata() {
                if meta.is_dir() {
                    let (b, f) = dir_stats(&p);
                    bytes += b;
                    files += f;
                } else {
                    bytes += meta.len();
                    files += 1;
                }
            }
        }
    }
    (bytes, files)
}

fn is_translation_file(name: &str) -> bool {
    name.starts_with("translations") || name.starts_with("translation_overrides") || name.starts_with("glossary")
}

/// Sizes of the folders and caches this app uses, for the storage panel.
pub fn storage(net: &Net, data: &Path, downloads: &Path) -> Vec<StorageUse> {
    let mut out = Vec::new();
    let (db, df) = dir_stats(downloads);
    out.push(StorageUse { id: "downloads".into(), label: "下载的模组文件".into(), bytes: db, files: df, clearable: false, path: downloads.display().to_string() });

    let backups = data.join("backups");
    let (bb, bf) = dir_stats(&backups);
    out.push(StorageUse { id: "backups".into(), label: "安装与更新备份".into(), bytes: bb, files: bf, clearable: false, path: backups.display().to_string() });

    let cache = data.join("cache");
    let (mut cb, mut cf, mut tb, mut tf) = (0u64, 0u64, 0u64, 0u64);
    if let Ok(entries) = std::fs::read_dir(&cache) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Ok(meta) = e.metadata() {
                if meta.is_file() {
                    if is_translation_file(&name) {
                        tb += meta.len();
                        tf += 1;
                    } else {
                        cb += meta.len();
                        cf += 1;
                    }
                }
            }
        }
    }
    out.push(StorageUse { id: "cache".into(), label: "图片与来源缓存".into(), bytes: cb, files: cf, clearable: true, path: cache.display().to_string() });
    let entries = translate::cache_len(net) as u64;
    out.push(StorageUse { id: "translations".into(), label: "翻译缓存、术语表与手工译文".into(), bytes: tb, files: tf.max(entries), clearable: true, path: cache.join("translations.kept").display().to_string() });

    let reports = data.join("reports");
    let (rb, rf) = dir_stats(&reports);
    out.push(StorageUse { id: "reports".into(), label: "崩溃与问题报告草稿".into(), bytes: rb, files: rf, clearable: false, path: reports.display().to_string() });

    let (lb, lf) = ["palm.log", "palm.old.log"].iter().fold((0u64, 0u64), |(b, f), name| match std::fs::metadata(data.join(name)) {
        Ok(m) => (b + m.len(), f + 1),
        Err(_) => (b, f),
    });
    out.push(StorageUse { id: "logs".into(), label: "运行日志".into(), bytes: lb, files: lf, clearable: true, path: data.join("palm.log").display().to_string() });

    out
}

/// Clear one cache category. Hand corrections, glossary and personal data are never touched.
pub fn clear(net: &Net, data: &Path, id: &str) -> Result<u64> {
    let mut freed = 0u64;
    match id {
        "translations" => translate::clear_cache(net)?,
        "cache" => {
            let cache = data.join("cache");
            if let Ok(entries) = std::fs::read_dir(&cache) {
                for e in entries.flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if is_translation_file(&name) {
                        continue;
                    }
                    let p = e.path();
                    if p.is_file() {
                        if let Ok(meta) = e.metadata() {
                            if std::fs::remove_file(&p).is_ok() {
                                freed += meta.len();
                            }
                        }
                    }
                }
            }
        }
        "logs" => {
            let old = data.join("palm.old.log");
            if let Ok(meta) = std::fs::metadata(&old) {
                if std::fs::remove_file(&old).is_ok() {
                    freed += meta.len();
                }
            }
            let now = data.join("palm.log");
            if let Ok(meta) = std::fs::metadata(&now) {
                if meta.len() > 64 * 1024 {
                    if std::fs::write(&now, b"").is_ok() {
                        freed += meta.len();
                    }
                }
            }
        }
        _ => anyhow::bail!("这个分类不支持一键清理"),
    }
    Ok(freed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_bundle_carries_preferences_but_not_secrets_or_paths() {
        let t = tempfile::tempdir().unwrap();
        let net = crate::net::Net::new(t.path().join("cache"), None).unwrap();
        let mut s = Settings::default();
        s.proxy_url = "http://127.0.0.1:7890".into();
        s.ai_api_key = "sk-secret".into();
        s.favourites = vec!["m:one".into()];
        s.game_dir = Some(Path::new("D:/Games/VI").to_path_buf());
        s.gh_mirrors = vec!["https://mirror.example/".into()];
        let b = bundle(&net, t.path(), &s).unwrap();
        let text = b.to_string();
        assert!(!text.contains("sk-secret"));
        assert!(!text.contains("Games/VI"));
        assert!(text.contains("127.0.0.1:7890"));
        assert!(text.contains("m:one"));

        let mut local = Settings::default();
        local.ai_api_key = "local-key".into();
        local.game_dir = Some(Path::new("C:/Local").to_path_buf());
        let (next, applied) = apply(&net, t.path(), &b, &local).unwrap();
        assert_eq!(next.ai_api_key, "local-key");
        assert_eq!(next.game_dir, Some(Path::new("C:/Local").to_path_buf()));
        assert_eq!(next.proxy_url, "http://127.0.0.1:7890");
        assert!(next.favourites.contains(&"m:one".to_string()));
        assert!(applied.settings > 0);
    }
}
