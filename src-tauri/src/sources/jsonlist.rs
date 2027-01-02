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
/// Vre+'s public Tequila-style list. Kept for custom sources and older links.
pub const VREONE_URL: &str = "https://vreone.cn/api/tequila/mods.json";
/// The site's complete live list: `mods` (author submissions + staff curated) plus `io68` (built-in curated).
pub const VREONE_LIST_URL: &str = "https://vreone.cn/api/mod-list433";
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
            ("hooks", &["加载器", "启动器", "hook", "loader"]),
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

/// `id` is a string in the Tequila list and a number in the site's list projection.
fn id_text(v: &Value) -> String {
    match &v["id"] {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn iso_from_ms(v: &Value) -> Option<String> {
    let ms = v["created"].as_i64()?;
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms).map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

/// Palm's kind for Vre+'s numeric category ids (`cats` in the site's own script).
fn vre_site_kind(cat: u64) -> &'static str {
    match cat {
        1 => "fun",
        2 => "hooks",
        3 | 16 => "menus",
        4 => "tools",
        5 => "saves",
        6 => "audio",
        7 | 11 | 14 => "graphics",
        8 => "vehicles",
        9 => "fixes",
        10 => "characters",
        12 | 15 => "other",
        13 => "maps",
        _ => "fun",
    }
}

/// One entry from Vre+'s complete site list (`/api/mod-list433`).
/// `builtin` marks the `io68` array (station-curated built-ins) whose ids already look like `io0`.
fn vre_site_one(v: &Value, builtin: bool) -> Option<ModInfo> {
    let raw = id_text(v);
    let name = text(&v["title"]);
    if raw.is_empty() || name.is_empty() {
        return None;
    }
    let (uid, page, image) = if builtin {
        let image = text(&v["pic"]);
        (
            format!("{VREONE}:{raw}"),
            format!("{VREONE_HOME}#mod/{raw}"),
            image.starts_with("https://").then_some(image),
        )
    } else {
        (
            format!("{VREONE}:up{raw}"),
            format!("https://vreone.cn/api/tequila/mods/{raw}"),
            Some(format!("https://vreone.cn/image/{raw}?w=800")),
        )
    };
    let version = text(&v["modVersion"]);
    let author = {
        let a = text(&v["author"]);
        if a.is_empty() { text(&v["originalAuthor"]) } else { a }
    };
    let updated = iso_from_ms(v);
    let kind = vre_site_kind(v["cat"].as_u64().unwrap_or(1));
    Some(ModInfo {
        uid,
        source: VREONE.into(),
        name,
        summary: text(&v["desc"]),
        author,
        category: kind.into(),
        version: (!version.is_empty()).then_some(version),
        updated: updated.clone(),
        listed: updated,
        downloads: v["downloads"].as_u64().unwrap_or(0).min(u32::MAX as u64) as u32,
        image,
        page,
        said: vec![Said { runner: crate::runner::TEQUILA.into(), yes: true, quote: "Vre+ 站点模组列表".into() }],
        ..Default::default()
    })
}

/// All live mods from Vre+'s site projection: `mods` + `io68` (1560 + 20 at the time of writing).
pub fn vre_site_mods(v: &Value) -> Vec<ModInfo> {
    use std::collections::HashSet;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (key, builtin) in [("mods", false), ("io68", true)] {
        for m in v[key].as_array().into_iter().flatten() {
            if let Some(info) = vre_site_one(m, builtin).filter(|info| seen.insert(info.uid.clone())) {
                out.push(info);
            }
        }
    }
    out
}

fn one(v: &Value, source: &str) -> Option<ModInfo> {
    let id = id_text(v);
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

/// Vre+ itself: the site's complete live list, not only the 891-entry Tequila export.
pub async fn fetch_vreone(net: &Net, fresh: bool) -> Result<Listing> {
    let body = net.get(VREONE_LIST_URL, super::read_every(), 24 << 20, fresh).await?;
    let v: Value = serde_json::from_slice(&body.bytes).with_context(|| format!("Unexpected answer from {VREONE_LIST_URL}"))?;
    let mods = vre_site_mods(&v);
    ensure!(!mods.is_empty(), "Vre+ changed its mod list");
    Ok(Listing { mods, fetched_at: body.fetched_at, stale: body.stale })
}

/// The author's description of one such mod, for its page in Palm. Works for Vre+ and for the
/// lists the user added themselves: the address of whichever list holds the mod is looked up.
pub async fn page(net: &Net, m: &ModInfo, fresh: bool) -> Result<Page> {
    let id = m.uid.split_once(':').map(|(_, id)| id).unwrap_or_default().to_string();
    if m.source == VREONE {
        let body = net.get(VREONE_LIST_URL, super::read_every(), 24 << 20, fresh).await?;
        let v: Value = serde_json::from_slice(&body.bytes).context("Unexpected answer from the site")?;
        let about = if let Some(num) = id.strip_prefix("up") {
            v["mods"].as_array().and_then(|a| a.iter().find(|x| id_text(x) == num)).map(|x| text(&x["desc"]))
        } else {
            v["io68"].as_array().and_then(|a| a.iter().find(|x| id_text(x) == id)).map(|x| text(&x["desc"]))
        }
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| m.summary.clone());
        return Ok(Page { version: m.version.clone(), about, home: None });
    }
    let url = LISTS.lock().ok().and_then(|map| map.get(&m.source).cloned()).unwrap_or_default();
    ensure!(!url.is_empty() && url.starts_with("https://"), "This source's list has not been read yet, so its description is not at hand");
    let body = net.get(&url, super::read_every(), 24 << 20, fresh).await?;
    let v: Value = serde_json::from_slice(&body.bytes).context("Unexpected answer from the site")?;
    let about = v["mods"]
        .as_array()
        .and_then(|a| a.iter().find(|x| id_text(x) == id))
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
            access: "On by default; turn it off in Settings, Mod sources if you do not want it. Vre+ publishes its complete live mod list (author submissions, staff-curated and community mods) at vreone.cn/api/mod-list433, with Chinese names and descriptions. The site's files are downloaded by hand: press Download on the mod's page and Palm does the rest.",
            browsable: true,
            checked: "2027-01-02T00:00:00Z",
            optional: false,
        }
    }
    fn list<'a>(&'a self, net: &'a Net, fresh: bool) -> BoxFuture<'a, Result<Listing>> {
        Box::pin(fetch_vreone(net, fresh))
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
        assert_eq!(c("启动器"), "hooks");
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

    #[test]
    fn reads_the_complete_vre_site_list() {
        let v: Value = serde_json::from_str(
            r#"{
              "totalMods":2,"totalBuiltins":1,
              "mods":[
                {"id":1665,"title":"新模组","cat":8,"state":"live","created":1798893788693,"author":"HuangM","desc":"简介","downloads":34,"modVersion":"1.1.5","src":"staff"},
                {"id":1,"title":"脚本模组","cat":1,"state":"live","created":1797449736284,"author":"ann","desc":"说明","downloads":5,"src":"reader"}
              ],
              "io68":[{"id":"io0","title":"作者整合","cat":15,"type":"mod","pic":"https://media.gta6-mods.io/covers/a.webp","author":"maf","created":1797077075729,"desc":"已整合","downloads":18}]
            }"#,
        )
        .unwrap();
        let all = vre_site_mods(&v);
        assert_eq!(all.len(), 3, "mods + builtins");
        let a = all.iter().find(|m| m.uid == "vreone:up1665").unwrap();
        assert_eq!((a.name.as_str(), a.category.as_str(), a.page.as_str(), a.image.as_deref()), ("新模组", "vehicles", "https://vreone.cn/api/tequila/mods/1665", Some("https://vreone.cn/image/1665?w=800")));
        assert_eq!((a.author.as_str(), a.version.as_deref(), a.downloads, a.summary.as_str()), ("HuangM", Some("1.1.5"), 34, "简介"));
        assert_eq!(a.updated.as_deref(), Some("2027-01-02T12:43:08Z"));
        let b = all.iter().find(|m| m.uid == "vreone:io0").unwrap();
        assert_eq!((b.name.as_str(), b.category.as_str(), b.page.as_str(), b.image.as_deref()), ("作者整合", "other", "https://vreone.cn/#mod/io0", Some("https://media.gta6-mods.io/covers/a.webp")));
        assert_eq!(vre_site_kind(2), "hooks");
        assert_eq!(vre_site_kind(3), "menus");
        assert_eq!(vre_site_kind(12), "other");
        assert_eq!(vre_site_kind(16), "menus");
    }
}
