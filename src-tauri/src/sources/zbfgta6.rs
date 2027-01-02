//! 装逼网 (zbfgta6.cn): a Chinese GTA 6 mod download site whose public `resources.js` lists every
//! mod with its versions, categories, screenshots and netdisk links. Files are shared only through
//! Quark and Baidu netdisk pages, so Palm browses the catalog and leaves the download to the user.

use anyhow::{Context, Result, ensure};
use futures_util::future::BoxFuture;
use serde_json::Value;

use super::{Listing, ModInfo, Source, SourceInfo, gta6modsfr::Page};
use crate::net::Net;

pub const ID: &str = "zbfgta6";
const SCRIPT_URL: &str = "https://www.zbfgta6.cn/resources.js";
const HOME: &str = "https://www.zbfgta6.cn/";
const MOD_PAGE: &str = "https://www.zbfgta6.cn/mods/";

pub struct ZbfGta6;

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().trim().to_string()
}

fn image_url(raw: &str) -> Option<String> {
    let u = raw.trim();
    if u.is_empty() {
        return None;
    }
    if u.starts_with("https://") {
        Some(u.to_string())
    } else if u.starts_with("http://") {
        Some(format!("https://{}", &u[7..]))
    } else if u.starts_with('/') {
        Some(format!("https://www.zbfgta6.cn{u}"))
    } else {
        Some(format!("{HOME}{u}"))
    }
}

fn iso_date(raw: &str) -> Option<String> {
    let d = raw.trim();
    if d.is_empty() {
        return None;
    }
    if d.len() == 10 && d.as_bytes().get(4) == Some(&b'-') && d.as_bytes().get(7) == Some(&b'-') {
        Some(format!("{d}T00:00:00Z"))
    } else {
        Some(d.to_string())
    }
}

fn version_text(x: &Value) -> String {
    let shown = text(&x["displayVersion"]);
    if shown.is_empty() { text(&x["version"]) } else { shown }
}

/// The newest version entry: by ISO date, then by version text. The first entry wins ties.
fn newest_version(v: &Value) -> Option<&Value> {
    v["versions"].as_array()?.iter().max_by(|a, b| {
        let (da, db) = (text(&a["date"]), text(&b["date"]));
        da.cmp(&db).then(version_text(a).cmp(&version_text(b)))
    })
}

fn category(label: &str) -> &'static str {
    match label {
        "载具" => "vehicles",
        "人物" | "服装" => "characters",
        "地图" => "maps",
        "画质" => "graphics",
        "工具" => "tools",
        _ => "fun",
    }
}

fn one(v: &Value) -> Option<ModInfo> {
    let id = text(&v["id"]);
    let name = text(&v["title"]);
    if id.is_empty() || name.is_empty() {
        return None;
    }
    let ver = newest_version(v);
    let version = ver.map(version_text).filter(|s| !s.is_empty());
    let updated = ver.and_then(|x| iso_date(&text(&x["date"])));
    let image = image_url(&text(&v["image"])).or_else(|| {
        v["gallery"].as_array()
            .and_then(|a| a.iter().map(text).find(|s| !s.is_empty()))
            .and_then(|s| image_url(&s))
    });
    let page = format!("{MOD_PAGE}{id}/");
    Some(ModInfo {
        uid: format!("{ID}:{id}"),
        source: ID.into(),
        name,
        summary: text(&v["description"]),
        author: text(&v["author"]),
        category: category(&text(&v["category"])).into(),
        version,
        updated: updated.clone(),
        listed: updated,
        image,
        page,
        ..Default::default()
    })
}

/// Parse `window.resources=[{...}]` (a version query is added by the site's own HTML only).
fn parse_script(text: &str) -> Result<Vec<Value>> {
    let start = text.find('[').context("The site did not send its mod list")?;
    let end = text.rfind(']').filter(|e| *e > start).context("The site did not send its mod list")?;
    serde_json::from_str::<Vec<Value>>(&text[start..=end]).context("Unexpected answer from zbfgta6.cn")
}

fn mods(values: &[Value]) -> Vec<ModInfo> {
    values.iter().filter(|v| v["kind"].as_str().is_none_or(|k| k.eq_ignore_ascii_case("mods"))).filter_map(one).collect()
}

pub async fn fetch(net: &Net, fresh: bool) -> Result<Listing> {
    let body = net.get(SCRIPT_URL, super::read_every(), 24 << 20, fresh).await?;
    let body_text = String::from_utf8_lossy(&body.bytes);
    let values = parse_script(&body_text)?;
    let mods = mods(&values);
    ensure!(!mods.is_empty(), "The site changed its mod list");
    Ok(Listing { mods, fetched_at: body.fetched_at, stale: body.stale })
}

/// The mod's own description and install notes from the same public list.
pub async fn page(net: &Net, m: &ModInfo, fresh: bool) -> Result<Page> {
    let id = m.uid.split_once(':').map(|(_, id)| id).unwrap_or_default();
    let body = net.get(SCRIPT_URL, super::read_every(), 24 << 20, fresh).await?;
    let body_text = String::from_utf8_lossy(&body.bytes);
    let values = parse_script(&body_text)?;
    let v = values.iter().find(|x| text(&x["id"]) == id).context("The mod is no longer in the site's list")?;
    let ver = newest_version(v);
    let mut about = text(&v["description"]);
    if let Some(x) = ver {
        let mut meta: Vec<String> = vec![];
        let compat = text(&x["compat"]);
        if !compat.is_empty() {
            meta.push(format!("- 兼容性：{compat}"));
        }
        let lang = text(&x["language"]);
        if !lang.is_empty() {
            meta.push(format!("- 语言：{lang}"));
        }
        let size = text(&x["size"]);
        if !size.is_empty() {
            meta.push(format!("- 大小：{size}"));
        }
        if !meta.is_empty() {
            about.push_str("\n\n### 版本信息\n\n");
            about.push_str(&meta.join("\n"));
        }
        let changes = text(&x["changes"]);
        if !changes.is_empty() {
            about.push_str("\n\n### 更新内容\n\n");
            about.push_str(&changes);
        }
        let install = text(&x["install"]);
        if !install.is_empty() {
            about.push_str("\n\n### 安装说明\n\n");
            about.push_str(&install);
        }
        let limits: Vec<String> = x["limits"].as_array().map(|a| a.iter().map(text).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
        if !limits.is_empty() {
            about.push_str("\n\n### 注意事项\n\n");
            about.push_str(&limits.iter().map(|s| format!("- {s}")).collect::<Vec<_>>().join("\n"));
        }
    }
    let version = ver.map(version_text).filter(|s| !s.is_empty());
    Ok(Page { version, about, home: None })
}

impl Source for ZbfGta6 {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: ID,
            name: "装逼网 ZBFGTA6",
            home: HOME,
            access: "On by default; turn it off in Settings, Mod sources if you do not want it. Reads the public resources.js list of zbfgta6.cn, a Chinese GTA 6 mod download site. The site shares files only through Quark and Baidu netdisk pages: press Download on the mod's page and pick the downloaded file, and Palm takes it from there.",
            browsable: true,
            checked: "2027-01-02T00:00:00Z",
            optional: false,
        }
    }
    fn list<'a>(&'a self, net: &'a Net, fresh: bool) -> BoxFuture<'a, Result<Listing>> {
        Box::pin(fetch(net, fresh))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_zbf_resource_script() {
        let script = r#"window.resources=[{"kind":"mods","id":"demo","title":"示例模组","author":"ann","category":"载具","description":"一句简介","image":"images/demo/01.webp","gallery":["images/demo/01.webp"],"tags":["VODKA"],"versions":[{"version":"1.0.0","date":"2026-12-01","compat":"单机"},{"version":"1.1.0","date":"2026-12-20","displayVersion":"","changes":"修了问题","install":"解压到 mods","limits":["需要 VISE"]}]},{"kind":"tools","id":"skip","title":"不是模组"}]"#;
        let v = parse_script(script).unwrap();
        let mods = mods(&v);
        assert_eq!(mods.len(), 1);
        let m = &mods[0];
        assert_eq!((m.uid.as_str(), m.name.as_str(), m.category.as_str()), ("zbfgta6:demo", "示例模组", "vehicles"));
        assert_eq!((m.version.as_deref(), m.updated.as_deref()), (Some("1.1.0"), Some("2026-12-20T00:00:00Z")));
        assert_eq!(m.image.as_deref(), Some("https://www.zbfgta6.cn/images/demo/01.webp"));
        assert_eq!(m.page, "https://www.zbfgta6.cn/mods/demo/");
    }

    #[test]
    fn maps_all_site_categories() {
        for (label, kind) in [("玩法", "fun"), ("载具", "vehicles"), ("工具", "tools"), ("人物", "characters"), ("服装", "characters"), ("地图", "maps"), ("画质", "graphics")] {
            assert_eq!(category(label), kind, "{label}");
        }
    }
}
