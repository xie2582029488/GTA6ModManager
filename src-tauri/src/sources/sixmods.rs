//! SixMods (six-mods.com) — 国际 GTA VI 模组社区。分类页列出全部模组，每个详情页带
//! schema.org SoftwareApplication 数据（名称、版本、作者、简介、封面、下载量、分类）。
//! 不少模组同时在 GitHub 发布：页面里有仓库地址时交给 GitHub 下载，否则保留页面地址由用户手动下载。

use std::collections::HashSet;
use std::sync::LazyLock;

use anyhow::{Result, ensure};
use futures_util::{StreamExt, future::BoxFuture};
use regex::Regex;
use serde_json::Value;

use super::{Listing, ModInfo, Source, SourceInfo};
use crate::net::{Net, unix};

pub const ID: &str = "sixmods";
pub const PAGES: &str = "https://six-mods.com/mod/";
const LIST: &str = "https://six-mods.com/category/All+Categories";

pub struct SixMods;

fn mod_links(html: &str) -> Vec<String> {
    static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"href="(/mod/[A-Za-z0-9._-]+)"#).unwrap());
    let mut seen = HashSet::new();
    let mut out: Vec<String> = LINK
        .captures_iter(html)
        .map(|c| format!("https://six-mods.com{}", &c[1]))
        .filter(|u| seen.insert(u.clone()))
        .collect();
    out.sort();
    out
}

fn ld_json(html: &str) -> Vec<Value> {
    static LD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?is)<script[^>]*application/ld\+json[^>]*>(.*?)</script>"#).unwrap());
    LD.captures_iter(html).filter_map(|c| serde_json::from_str::<Value>(&c[1]).ok()).collect()
}

fn github_from_html(html: &str) -> String {
    static REPO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https://github\.com/([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+)").unwrap());
    for c in REPO.captures_iter(html) {
        let owner = &c[1];
        let repo = c[2].trim_end_matches(".git");
        if !repo.is_empty() && !["topics", "search", "features", "about", "sponsors"].contains(&owner.to_lowercase().as_str()) {
            return format!("https://github.com/{owner}/{repo}");
        }
    }
    String::new()
}

fn category_of(sub: &str, name: &str) -> &'static str {
    let s = format!("{} {}", sub.to_lowercase(), name.to_lowercase());
    if s.contains("vehicle") || s.contains("car") || s.contains("载具") || s.contains("车辆") {
        "vehicles"
    } else if s.contains("graphics") || s.contains("visual") || s.contains("shader") || s.contains("画质") {
        "graphics"
    } else if s.contains("weapon") || s.contains("combat") || s.contains("武器") {
        "fun"
    } else if s.contains("character") || s.contains("ped") || s.contains("角色") {
        "characters"
    } else if s.contains("map") || s.contains("mlo") || s.contains("地图") {
        "maps"
    } else if s.contains("audio") || s.contains("radio") || s.contains("sound") {
        "audio"
    } else if s.contains("menu") || s.contains("trainer") || s.contains("修改器") {
        "menus"
    } else if s.contains("tool") || s.contains("sdk") || s.contains("工具") {
        "tools"
    } else if s.contains("multiplayer") || s.contains("online") || s.contains("联机") {
        "multiplayer"
    } else {
        "other"
    }
}

fn downloads(v: &Value) -> u32 {
    let all = v.as_array().cloned().unwrap_or_else(|| vec![v.clone()]);
    let n: u64 = all.iter().filter_map(|x| x["userInteractionCount"].as_u64()).sum();
    n.min(u32::MAX.into()) as u32
}

fn convert(url: &str, html: &str) -> Option<ModInfo> {
    let blocks = ld_json(html);
    let app = blocks
        .iter()
        .find(|v| v["@type"] == "SoftwareApplication")
        .or_else(|| blocks.iter().find(|v| v["@type"].as_str().is_some_and(|t| t.contains("SoftwareApplication"))))?;
    let s = |v: &Value| v.as_str().unwrap_or_default().trim().to_string();
    let some = |v: &Value| Some(s(v)).filter(|t| !t.is_empty());
    let name = s(&app["name"]);
    if name.is_empty() {
        return None;
    }
    let slug = url.strip_prefix(PAGES)?;
    let summary = s(&app["description"]);
    let sub = s(&app["applicationSubCategory"]);
    let image = some(&app["image"]).filter(|u| u.starts_with("https://") || u.starts_with("http://"));
    let author = some(&app["author"]["name"]).unwrap_or_else(|| "SixMods".into());
    Some(ModInfo {
        uid: format!("{ID}:{slug}"),
        source: ID.into(),
        category: category_of(&sub, &name).into(),
        name,
        summary,
        author,
        version: some(&app["softwareVersion"]),
        updated: some(&app["dateModified"]),
        listed: some(&app["datePublished"]),
        downloads: downloads(&app["interactionStatistic"]),
        image,
        page: url.into(),
        repo_url: github_from_html(html),
        ..Default::default()
    })
}

async fn read_page(net: &Net, url: &str, fresh: bool) -> Result<ModInfo> {
    let body = net.get(url, super::read_every(), 2 << 20, fresh).await?;
    let html = String::from_utf8_lossy(&body.bytes);
    convert(url, &html).ok_or_else(|| anyhow::anyhow!("six-mods.com 页面缺少模组元数据: {url}"))
}

/// 只要商品标题与地址的简单卡片，详情页偶尔超时或临时 404 时兜底，避免整站丢项。
fn card_fallback(url: &str, html: &str) -> Option<ModInfo> {
    let slug = url.strip_prefix(PAGES)?;
    static TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?is)<h[123][^>]*>(.*?)</h[123]>"#).unwrap());
    static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<[^>]+>").unwrap());
    let title = TITLE
        .captures(html)
        .map(|c| super::gta6modsfr::unescape(&TAGS.replace_all(&c[1], " ")))
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|t| !t.is_empty())?;
    Some(ModInfo {
        uid: format!("{ID}:{slug}"),
        source: ID.into(),
        category: "other".into(),
        name: title,
        author: "SixMods".into(),
        page: url.into(),
        ..Default::default()
    })
}

impl Source for SixMods {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: ID,
            name: "SixMods",
            home: "https://six-mods.com/category/All+Categories",
            access: "公开网页（分类列表 + 页面 JSON-LD）",
            browsable: true,
            checked: "2027-01-02：国际 GTA VI 模组社区，按 Vehicles / Graphics / Mod Menus / Misc 等分类；页面给出下载量与作者，有 GitHub 仓库的可直接下载。",
            optional: false,
        }
    }

    fn list<'a>(&'a self, net: &'a Net, fresh: bool) -> BoxFuture<'a, Result<Listing>> {
        Box::pin(async move {
            let body = net.get(LIST, super::read_every(), 4 << 20, fresh).await?;
            let html = String::from_utf8_lossy(&body.bytes);
            let urls = mod_links(&html);
            ensure!(!urls.is_empty(), "six-mods.com 的模组列表中没有任何模组链接");
            let jobs = urls.into_iter().map(|url| async move {
                if let Ok(m) = read_page(net, &url, fresh).await {
                    return Some(m);
                }
                let body = net.get(&url, super::read_every(), 4 << 20, false).await.ok()?;
                card_fallback(&url, &String::from_utf8_lossy(&body.bytes))
            });
            let mods: Vec<ModInfo> = futures_util::stream::iter(jobs).buffered(6).filter_map(|m| async move { m }).collect().await;
            ensure!(!mods.is_empty(), "six-mods.com 没有读到任何模组");
            Ok(Listing { mods, fetched_at: unix(), stale: None })
        })
    }

    fn home<'a>(&'a self, net: &'a Net, m: &'a ModInfo) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async move {
            if let Some(repo) = super::gta6modscn::github_slug(&m.repo_url) {
                return Ok(Some(repo));
            }
            let body = net.get(&m.page, super::read_every(), 2 << 20, false).await?;
            let html = String::from_utf8_lossy(&body.bytes);
            Ok(super::gta6modscn::github_slug(&github_from_html(&html)))
        })
    }
}

pub async fn page(net: &Net, m: &ModInfo, fresh: bool) -> Result<super::gta6modsfr::Page> {
    ensure!(m.page.starts_with(PAGES), "Unusual page address: {}", m.page);
    let body = net.get(&m.page, super::read_every(), 2 << 20, fresh).await?;
    let html = String::from_utf8_lossy(&body.bytes);
    let blocks = ld_json(&html);
    let mut about = blocks
        .iter()
        .find(|v| v["@type"] == "SoftwareApplication")
        .map(|v| v["description"].as_str().unwrap_or_default().to_string())
        .unwrap_or_else(|| m.summary.clone());
    if !m.author.is_empty() {
        about.push_str(&format!("\n\n**作者：** {}\n\n**来源：** [SixMods]({})", m.author, m.page));
    }
    Ok(super::gta6modsfr::Page { version: m.version.clone(), about, home: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_mod_links_once() {
        let html = r#"<a href="/mod/menyoo-dx12-9f966">x</a><a href="/mod/menyoo-dx12-9f966">y</a><a href="/category/Vehicles">v</a>"#;
        assert_eq!(mod_links(html), vec!["https://six-mods.com/mod/menyoo-dx12-9f966"]);
    }

    #[test]
    fn converts_the_app_json_ld() {
        let html = r#"<script type="application/ld+json">{"@type":"SoftwareApplication","name":"Menyoo DX12","description":"Trainer","softwareVersion":"4.3.2","author":{"@type":"Person","name":"SixMods"},"applicationSubCategory":"Mod Menus","interactionStatistic":{"interactionType":"DownloadAction","userInteractionCount":93},"dateModified":"2026-12-18T23:10:03+00:00","image":"https://images.weserv.nl/?url=x"}</script><a href="https://github.com/joeplenty/menyoo-dx12">src</a>"#;
        let m = convert("https://six-mods.com/mod/menyoo-dx12-9f966", html).unwrap();
        assert_eq!((m.name.as_str(), m.category.as_str(), m.downloads), ("Menyoo DX12", "menus", 93));
        assert_eq!(m.repo_url, "https://github.com/joeplenty/menyoo-dx12");
        assert_eq!(m.image.as_deref(), Some("https://images.weserv.nl/?url=x"));
    }
}
