//! GTA6Mods.cn — 中文 GTA6 模组社区。站点用 sitemap 列出全部模组页，每个模组页都带
//! schema.org JSON-LD（原英文名、中文名、版本、作者、简介、封面、GitHub 源码地址）。
//! 文件多托管在 GitHub Releases 或作者网盘：有 GitHub 仓库的模组可直接在管理器下载，
//! 其余模组保留页面地址，由用户打开原页下载。

use std::sync::LazyLock;

use anyhow::{Result, ensure};
use futures_util::{StreamExt, future::BoxFuture};
use regex::Regex;
use serde_json::Value;

use super::{Listing, ModInfo, Source, SourceInfo};
use crate::net::{Net, unix};

pub const ID: &str = "gta6modscn";
pub const PAGES: &str = "https://gta6mods.cn/mods/";
const SITEMAP: &str = "https://gta6mods.cn/sitemap.xml";
/// 站点目前约 300 余个模组；留出余量，避免以后新增被截断。
const MOST: usize = 700;

pub struct Gta6ModsCn;

fn mod_pages(sitemap: &str) -> Vec<String> {
    let re = Regex::new(r"<loc>([^<]+)</loc>").unwrap();
    let mut seen = std::collections::HashSet::new();
    let mut list: Vec<String> = re
        .captures_iter(sitemap)
        .filter_map(|c| {
            let url = c[1].trim();
            let slug = url.strip_prefix(PAGES)?;
            (!slug.is_empty() && !slug.contains(['/', '#', '?']) && slug.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-'))
                .then(|| url.to_string())
        })
        .filter(|u| seen.insert(u.clone()))
        .take(MOST)
        .collect();
    list.sort();
    list
}

fn ld_json(html: &str) -> Vec<Value> {
    static LD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?is)<script[^>]*application/ld\+json[^>]*>(.*?)</script>"#).unwrap());
    LD.captures_iter(html).filter_map(|c| serde_json::from_str::<Value>(&c[1]).ok()).collect()
}

/// GitHub `owner/repo` from any github.com link, ignoring deeper paths.
pub(super) fn github_slug(url: &str) -> Option<String> {
    static REPO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^https://github\.com/([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+)").unwrap());
    let c = REPO.captures(url.trim())?;
    let repo = c[2].trim_end_matches(".git");
    (!repo.is_empty()).then(|| format!("{}/{}", &c[1], repo))
}

fn category_of(slug: &str, name: &str) -> &'static str {
    let s = slug.to_lowercase();
    if s.contains("vehicle") || s.contains("car") || s.contains("载具") || s.contains("车辆") {
        "vehicles"
    } else if s.contains("graphic") || s.contains("visual") || s.contains("画质") || s.contains("画面") {
        "graphics"
    } else if s.contains("weapon") || s.contains("武器") || s.contains("战斗") {
        "fun"
    } else if s.contains("character") || s.contains("角色") || s.contains("人物") {
        "characters"
    } else if s.contains("map") || s.contains("mlo") || s.contains("地图") || s.contains("地点") {
        "maps"
    } else if s.contains("audio") || s.contains("radio") || s.contains("音效") || s.contains("电台") {
        "audio"
    } else if s.contains("trainer") || s.contains("menu") || s.contains("修改器") || s.contains("菜单") {
        "menus"
    } else if s.contains("tool") || s.contains("工具") || s.contains("sdk") {
        "tools"
    } else if s.contains("online") || s.contains("multiplayer") || s.contains("联机") || s.contains("多人") {
        "multiplayer"
    } else if name.contains("修复") || s.contains("fix") {
        "fixes"
    } else {
        "fun"
    }
}

fn convert(url: &str, html: &str) -> Option<ModInfo> {
    let blocks = ld_json(html);
    let page = blocks.iter().find(|v| v["@type"] == "WebPage")?;
    let entity = &page["mainEntity"];
    if entity.is_null() {
        return None;
    }
    let s = |v: &Value| v.as_str().unwrap_or_default().trim().to_string();
    let some = |v: &Value| Some(s(v)).filter(|t| !t.is_empty());
    let real = s(&entity["name"]);
    let alt = s(&entity["alternateName"]);
    let name = if alt.is_empty() { real.clone() } else if real.is_empty() || alt == real { alt } else { format!("{alt} ({real})") };
    if name.is_empty() {
        return None;
    }
    let slug = url.strip_prefix(PAGES)?;
    let summary = s(&entity["description"]);
    let breadcrumb = blocks.iter().find(|v| v["@type"] == "BreadcrumbList");
    let crumb = breadcrumb
        .and_then(|v| v["itemListElement"].as_array())
        .and_then(|a| a.iter().find(|i| i["position"] == 2))
        .map(|i| (s(&i["name"]), s(&i["item"])))
        .unwrap_or_default();
    let cat_slug = crumb.1.rsplit('/').next().unwrap_or_default().to_string();
    let category = category_of(&format!("{cat_slug} {}", crumb.0), &name).to_string();
    let repo_url = github_slug(&s(&entity["url"])).map(|r| format!("https://github.com/{r}")).unwrap_or_default();
    let image = some(&entity["image"]).filter(|u| u.starts_with("https://gta6mods.cn/") || u.starts_with("https://www.gta6mods.cn/"));
    let version = some(&entity["version"]);
    let author = some(&entity["creditText"]).unwrap_or_else(|| "GTA6Mods.cn".into());
    Some(ModInfo {
        uid: format!("{ID}:{slug}"),
        source: ID.into(),
        category,
        name,
        summary,
        author,
        version,
        updated: some(&entity["datePublished"]),
        listed: some(&entity["datePublished"]),
        image,
        page: url.into(),
        repo_url,
        ..Default::default()
    })
}

async fn read_page(net: &Net, url: &str, fresh: bool) -> Result<ModInfo> {
    let body = net.get(url, super::read_every(), 2 << 20, fresh).await?;
    let html = String::from_utf8_lossy(&body.bytes);
    convert(url, &html).ok_or_else(|| anyhow::anyhow!("gta6mods.cn 页面缺少模组元数据: {url}"))
}

impl Source for Gta6ModsCn {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: ID,
            name: "GTA6Mods.cn",
            home: "https://gta6mods.cn/mods",
            access: "公开网页（sitemap + 页面 JSON-LD）",
            browsable: true,
            checked: "2027-01-02：中文 GTA6 模组社区，约 321 个模组；有 GitHub 仓库的模组可直接下载，其余在模组页打开原下载页。",
            optional: false,
        }
    }

    fn list<'a>(&'a self, net: &'a Net, fresh: bool) -> BoxFuture<'a, Result<Listing>> {
        Box::pin(async move {
            let body = net.get(SITEMAP, super::read_every(), 2 << 20, fresh).await?;
            let xml = String::from_utf8_lossy(&body.bytes);
            let urls = mod_pages(&xml);
            ensure!(!urls.is_empty(), "gta6mods.cn 的 sitemap 没有列出模组");
            let jobs = urls.into_iter().map(|url| async move { read_page(net, &url, fresh).await.ok() });
            let mods: Vec<ModInfo> = futures_util::stream::iter(jobs).buffered(8).filter_map(|m| async move { m }).collect().await;
            ensure!(!mods.is_empty(), "gta6mods.cn 没有读到任何模组");
            Ok(Listing { mods, fetched_at: unix(), stale: None })
        })
    }

    fn home<'a>(&'a self, net: &'a Net, m: &'a ModInfo) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async move {
            if let Some(repo) = github_slug(&m.repo_url) {
                return Ok(Some(repo));
            }
            let body = net.get(&m.page, super::read_every(), 2 << 20, false).await?;
            let html = String::from_utf8_lossy(&body.bytes);
            let repo = convert(&m.page, &html).and_then(|x| github_slug(&x.repo_url));
            Ok(repo)
        })
    }
}

/// 详情页文字：有 GitHub 仓库时详情走仓库 README；没有仓库时用页面描述。
pub async fn page(net: &Net, m: &ModInfo, fresh: bool) -> Result<super::gta6modsfr::Page> {
    ensure!(m.page.starts_with(PAGES), "Unusual page address: {}", m.page);
    let body = net.get(&m.page, super::read_every(), 2 << 20, fresh).await?;
    let html = String::from_utf8_lossy(&body.bytes);
    let blocks = ld_json(&html);
    let entity = blocks.iter().find(|v| v["@type"] == "WebPage").map(|v| &v["mainEntity"]);
    let desc = entity.and_then(|e| e["description"].as_str()).unwrap_or_default();
    let mut about = desc.to_string();
    if !m.author.is_empty() {
        about.push_str(&format!("\n\n**作者：** {}\n\n**来源：** [GTA6Mods.cn]({})", m.author, m.page));
    }
    Ok(super::gta6modsfr::Page { version: m.version.clone(), about, home: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_mod_pages_once_from_sitemap() {
        let xml = r#"<urlset><url><loc>https://gta6mods.cn/mods/vicecrew-gta6</loc></url><url><loc>https://gta6mods.cn/mods/vicecrew-gta6</loc></url><url><loc>https://gta6mods.cn/en/mods/x</loc></url><url><loc>https://gta6mods.cn/mods/other-mod</loc></url></urlset>"#;
        assert_eq!(mod_pages(xml), vec!["https://gta6mods.cn/mods/other-mod", "https://gta6mods.cn/mods/vicecrew-gta6"]);
    }

    #[test]
    fn converts_the_page_json_ld() {
        let html = r#"<script type="application/ld+json">{"@type":"BreadcrumbList","itemListElement":[{"position":1,"name":"首页","item":"https://gta6mods.cn/"},{"position":2,"name":"玩法与脚本","item":"https://gta6mods.cn/category/gameplay"}]}</script><script type="application/ld+json">{"@type":"WebPage","mainEntity":{"@type":"CreativeWork","name":"ViceCrew","alternateName":"帮派招募与据点经营","description":"在手机里创建帮派。","version":"v0.2.0","datePublished":"2026-12-31","creditText":"pdkomito","url":"https://github.com/pdkomito/vicecrew-gta6/tree/abc","image":"https://gta6mods.cn/media/large/a.webp"}}</script>"#;
        let m = convert("https://gta6mods.cn/mods/vicecrew-gta6", html).unwrap();
        assert_eq!(m.name, "帮派招募与据点经营 (ViceCrew)");
        assert_eq!(m.category, "fun");
        assert_eq!(m.author, "pdkomito");
        assert_eq!(m.source, "gta6modscn");
        assert_eq!(m.repo_url, "https://github.com/pdkomito/vicecrew-gta6");
        assert_eq!(m.version.as_deref(), Some("v0.2.0"));
    }
}
