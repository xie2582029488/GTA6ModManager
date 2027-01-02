//! Mod lists that a community site publishes as one JSON file, and the custom sources a user adds by address.
//!
//! The shape is the one Vre+ (vreone.cn) serves for Tequila: `{ "mods": [ { "id", "title", "summary",
//! "description", "author", "version", "updated_at", "categories": ["脚本与玩法", …], "thumbnails": [...],
//! "downloads", "homepage", … } ] }`. Categories are the site's own Chinese labels and are mapped onto Palm's
//! kinds here, so sorting, the type filter and the runner marks keep working.

use std::sync::LazyLock;

use anyhow::{Context, Result, ensure};
use futures_util::future::BoxFuture;
use serde_json::Value;

use super::{Listing, ModInfo, Source, SourceInfo, gta6modsfr::Page, said::Said};
use crate::net::Net;

pub const VREONE: &str = "vreone";
pub const VREONE_URL: &str = "https://vreone.cn/api/tequila/mods.json";
pub const VREONE_HOME: &str = "https://vreone.cn/";
/// The prefix of a source the user added in the settings.
pub const CUSTOM: &str = "custom-";

/// Where each such source's JSON list lives, by source id: set when a list is fetched and when the
/// user's own sources are laid out at start, so a mod's description can be looked up by its id.
static LISTS: LazyLock<std::sync::Mutex<std::collections::HashMap<String, String>>> = LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

fn remember(source: &str, url: &str) {
    if let Ok(mut map) = LISTS.lock() {
        map.insert(source.to_string(), url.trim().to_string());
    }
}

/// Palm's kind for a site category, in Chinese or English words.
pub fn category(labels: &[String]) -> String {
    static MAP: LazyLock<Vec<(&'static str, &'static [&'static str])>> = LazyLock::new(|| {
        vec![
            ("vehicles", &["载具", "车辆", "vehicle", "car"]),
            ("characters", &["角色", "服装", "人物", "character", "skin", "clothes", "outfit"]),
            ("audio", &["电台", "音乐", "音频", "audio", "radio", "music", "sound"]),
            ("maps", &["地图", "室内", "地点", "map", "interior"]),
            ("menus", &["修改器", "menu", "trainer"]),
            ("hooks", &["加载器", "hook", "loader"]),
            ("fixes", &["修复", "性能", "优化", "fix", "performance", "bug"]),
            ("multiplayer", &["多人", "联机", "multiplayer", "co-op"]),
            ("saves", &["存档", "save"]),
            ("tools", &["工具", "开发", "tool", "sdk"]),
            ("graphics", &["画面", "界面", "hud", "摄影", "镜头", "reshade", "画质", "图形", "graphic", "visual"]),
            ("other", &["汉化", "翻译", "其他", "translation", "localization"]),
        ]
    });
    for label in labels {
        let l = label.to_lowercase();
        if let Some((kind, _)) = MAP.iter().find(|(_, words)| words.iter().any(|w| l.contains(w))) {
            return (*kind).into();
        }
    }
    // The site's own kind, if any, is kept when it is one Palm knows; `genre` sorts it further from the words.
    "fun".into()
}

/// `id` of a custom source: made from its address, so the same address keeps the same id.
pub fn custom_id(url: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(url.trim().as_bytes());
    format!("{CUSTOM}{}", digest.iter().take(4).map(|b| format!("{b:02x}")).collect::<String>())
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().trim().to_string()
}

fn one(v: &Value, source: &str) -> Option<ModInfo> {
    let id = text(&v["id"]);
    let name = text(&v["title"]);
    if id.is_empty() || name.is_empty() {
        return None;
    }
    let summary = text(&v["summary"]);
    let labels: Vec<String> = v["categories"].as_array().map(|a| a.iter().map(text).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
    // The list's own thumbnails are 320 wide; the same address at 800 stays sharp in Palm's tiles.
    let image = v["thumbnails"]
        .as_array()
        .and_then(|a| a.iter().map(text).find(|u| u.starts_with("https://")))
        .map(|u| u.replace("?w=320", "?w=800"));
    let updated = v["updated_at"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let version = v["version"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let page = text(&v["homepage"]);
    let page = if page.starts_with("https://") { page } else { format!("https://vreone.cn/#mod/{id}") };
    let author = text(&v["author"]);
    // The list exists for Tequila: its authors say the mods run there.
    let said = vec![Said { runner: crate::runner::TEQUILA.into(), yes: true, quote: "Vre+ 的 Tequila 模组列表".into() }];
    Some(ModInfo {
        uid: format!("{source}:{id}"),
        source: source.into(),
        name,
        summary,
        author,
        category: category(&labels),
        version,
        updated: updated.clone(),
        listed: updated,
        downloads: v["downloads"].as_u64().unwrap_or(0).min(u32::MAX as u64) as u32,
        image,
        page,
        said,
        ..Default::default()
    })
}

/// The mods of one such list, read from the JSON answer.
pub fn mods(v: &Value, source: &str) -> Vec<ModInfo> {
    v["mods"].as_array().map(|a| a.iter().filter_map(|m| one(m, source)).collect()).unwrap_or_default()
}

/// Read a list from its address. `source` is the id its mods carry.
pub async fn fetch(net: &Net, source: &str, url: &str, fresh: bool) -> Result<Listing> {
    ensure!(url.starts_with("https://"), "A source needs an https address");
    remember(source, url);
    let body = net.get(url, super::read_every(), 24 << 20, fresh).await?;
    let v: Value = serde_json::from_slice(&body.bytes).with_context(|| format!("Unexpected answer from {url}"))?;
    let mods = mods(&v, source);
    ensure!(!mods.is_empty(), "The site changed its mod list");
    Ok(Listing { mods, fetched_at: body.fetched_at, stale: body.stale })
}

/// The author's description of one such mod, for its page in Palm. Works for Vre+ and for the
/// lists the user added themselves: the address of whichever list holds the mod is looked up.
pub async fn page(net: &Net, m: &ModInfo, fresh: bool) -> Result<Page> {
    let id = m.uid.split_once(':').map(|(_, id)| id).unwrap_or_default().to_string();
    let url = if m.source == VREONE { VREONE_URL.to_string() } else { LISTS.lock().ok().and_then(|map| map.get(&m.source).cloned()).unwrap_or_default() };
    ensure!(!url.is_empty() && url.starts_with("https://"), "This source's list has not been read yet, so its description is not at hand");
    let body = net.get(&url, super::read_every(), 24 << 20, fresh).await?;
    let v: Value = serde_json::from_slice(&body.bytes).context("Unexpected answer from the site")?;
    let about = v["mods"]
        .as_array()
        .and_then(|a| a.iter().find(|x| text(&x["id"]) == id))
        .map(|x| text(&x["description"]))
        .unwrap_or_default();
    Ok(Page { version: m.version.clone(), about, home: None })
}

pub struct Vreone;

impl Source for Vreone {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: VREONE,
            name: "Vre+",
            home: VREONE_HOME,
            access: "On by default; turn it off in Settings, Mod sources if you do not want it. Vre+ publishes its Tequila mod list as one JSON file (vreone.cn/api/tequila/mods.json), with Chinese names and descriptions. The site's files are downloaded by hand: press Download on the mod's page and Palm does the rest.",
            browsable: true,
            checked: "2027-01-02T00:00:00Z",
            optional: false,
        }
    }
    fn list<'a>(&'a self, net: &'a Net, fresh: bool) -> BoxFuture<'a, Result<Listing>> {
        Box::pin(fetch(net, VREONE, VREONE_URL, fresh))
    }
}

/// A source the user added in the settings: the same JSON shape, at their own address.
pub fn custom_info(c: &crate::app::CustomSource) -> crate::app::CustomSourceInfo {
    remember(&c.id, &c.url);
    crate::app::CustomSourceInfo {
        id: c.id.clone(),
        name: c.name.clone(),
        home: c.url.clone(),
        access: "A source you added yourself. It must serve a JSON list shaped like Vre+'s (vreone.cn/api/tequila/mods.json). Nobody has reviewed it: check what you add.".into(),
        browsable: true,
        checked: String::new(),
        optional: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_vre_categories_into_palms_kinds() {
        let c = |s: &str| category(&[s.to_string()]);
        assert_eq!(c("脚本与玩法"), "fun");
        assert_eq!(c("载具"), "vehicles");
        assert_eq!(c("电台与音乐"), "audio");
        assert_eq!(c("角色与服装"), "characters");
        assert_eq!(c("修改器"), "menus");
        assert_eq!(c("地图与室内"), "maps");
        assert_eq!(c("画面与 ReShade"), "graphics");
        assert_eq!(c("界面与 HUD"), "graphics");
        assert_eq!(c("修复与性能"), "fixes");
        assert_eq!(c("汉化与翻译"), "other");
        assert_eq!(c("其他资源"), "other");
        assert_eq!(c("工具"), "tools");
    }

    #[test]
    fn reads_a_vre_mod() {
        let v: Value = serde_json::from_str(
            r#"{"mods":[{"id":"up1","title":"测试模组","author":"ann","version":"1.0","updated_at":"2026-12-30T16:50:41.690Z","summary":"简介","description":"说明","categories":["载具"],"thumbnails":["https://vreone.cn/image/1?w=320"],"downloads":12,"homepage":"https://vreone.cn/api/tequila/mods/1"}]}"#,
        )
        .unwrap();
        let m = &mods(&v, VREONE)[0];
        assert_eq!((m.uid.as_str(), m.name.as_str(), m.category.as_str(), m.image.as_deref()), ("vreone:up1", "测试模组", "vehicles", Some("https://vreone.cn/image/1?w=800")));
        assert_eq!((m.downloads, m.version.as_deref()), (12, Some("1.0")));
        assert_eq!(m.said[0].runner, crate::runner::TEQUILA);
        assert_eq!(custom_id("https://example.com/a.json"), custom_id(" https://example.com/a.json "));
        assert!(custom_id("https://example.com/a.json").starts_with(CUSTOM));
    }
}
