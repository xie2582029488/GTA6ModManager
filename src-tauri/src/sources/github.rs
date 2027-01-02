//! Repositories their authors tagged for GTA VI, through GitHub's documented search API.
//! Nobody reviews these, so the app labels them as unreviewed.

use anyhow::Result;
use futures_util::future::BoxFuture;
use serde::Deserialize;

use super::{Listing, ModInfo, Source, SourceInfo};
use crate::net::Net;

const QUERIES: &[&str] = &["topic:gta6-mods", "topic:vicehook", "topic:vise+gta"];
/// GitHub's search API returns at most 100 repositories per page and 1000 results per query.
const PAGE: usize = 100;
const MOST_PAGES: usize = 10;

pub struct GitHub;

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    total_count: u32,
    items: Vec<Repo>,
}

/// Whether the search has another page after this one. `got` is how many items the page held.
fn more_pages(got: usize, page: usize, total: u32) -> bool {
    got == PAGE && page < MOST_PAGES && (total == 0 || page * PAGE < total as usize)
}

#[derive(Deserialize)]
pub struct Repo {
    full_name: String,
    name: String,
    description: Option<String>,
    html_url: String,
    stargazers_count: u32,
    pushed_at: Option<String>,
    created_at: Option<String>,
    archived: bool,
    #[serde(default)]
    topics: Vec<String>,
    owner: Owner,
    license: Option<Licence>,
}
#[derive(Deserialize)]
struct Owner {
    login: String,
}
#[derive(Deserialize)]
struct Licence {
    spdx_id: Option<String>,
}

/// GitHub has no categories, so the author's own words have to do.
/// Only the kinds other code relies on: `genre` sorts the rest by whole words.
pub fn category(name: &str, about: &str) -> &'static str {
    let (name, about) = (name.to_lowercase().replace(['-', '_'], " "), about.to_lowercase());
    let t = format!("{name} {about}");
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
    if has(&["multiplayer", "co-op", "coop"]) {
        "multiplayer"
    } else if has(&["trainer", "mod menu", "mod-menu"]) {
        "menus"
    // Most mods say which loader or SDK they are built with, so only the name makes one a loader.
    } else if ["script hook", "scripthook", "mod loader", "modloader", "asi loader", "framework", "toolkit", "sdk"].iter().any(|w| name.contains(w))
        || has(&["mod loader for", "asi loader for", "modding framework"])
    {
        "hooks"
    } else {
        "fun"
    }
}

pub fn convert(r: Repo, source: &str) -> ModInfo {
    ModInfo {
        category: category(&r.name, r.description.as_deref().unwrap_or_default()).into(),
        uid: format!("github:{}", r.full_name.to_lowercase()),
        source: source.into(),
        name: r.name.replace(['-', '_'], " "),
        summary: r.description.unwrap_or_default(),
        author: r.owner.login,
        updated: r.pushed_at,
        listed: r.created_at,
        stars: r.stargazers_count,
        licence: r.license.and_then(|l| l.spdx_id).filter(|l| l != "NOASSERTION"),
        page: r.html_url.clone(),
        repo_url: r.html_url,
        forge: "github".into(),
        repo: r.full_name,
        archived: r.archived,
        ..Default::default()
    }
}

/// Topics like `vise` are shared with unrelated projects.
fn is_gta_vi(r: &Repo) -> bool {
    // VIper mods only come through VIper's own launcher, and templates are not mods.
    if r.owner.login.eq_ignore_ascii_case("viper-mods") || r.name.to_lowercase().contains("template") {
        return false;
    }
    super::facts::names_gta_vi(&format!("{} {} {}", r.full_name, r.description.as_deref().unwrap_or_default(), r.topics.join(" ")))
}

impl Source for GitHub {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: "github",
            name: "GitHub",
            home: "https://github.com/topics/gta6-mods",
            access: "Uses GitHub's public search API for repositories tagged as GTA VI mods. Not reviewed by anyone.",
            browsable: true,
            checked: super::CHECKED,
            optional: false,
        }
    }
    fn list<'a>(&'a self, net: &'a Net, fresh: bool) -> BoxFuture<'a, Result<Listing>> {
        Box::pin(async move {
            // The three queries are asked side by side so a slow page of one query does not eat
            // the whole source's time budget. Each query keeps the pages it already read when a
            // later page is limited or fails; a failed query is skipped if another one answered.
            let per_query = futures_util::future::join_all(QUERIES.iter().map(|q| async move {
                let mut items = Vec::new();
                let mut fetched_at = u64::MAX;
                let mut stale = None;
                let mut ok = false;
                let mut last_err = None;
                for n in 1..=MOST_PAGES {
                    let url = format!("https://api.github.com/search/repositories?q={q}&per_page={PAGE}&page={n}");
                    let (page, body) = match net.json::<Page>(&url, super::read_every(), fresh).await {
                        Ok(got) => got,
                        // A later page may hit the search rate limit or the 1000-result cap.
                        Err(_) if n > 1 => break,
                        Err(e) => {
                            last_err = Some(e);
                            break;
                        }
                    };
                    ok = true;
                    fetched_at = fetched_at.min(body.fetched_at);
                    stale = stale.or(body.stale);
                    let got = page.items.len();
                    let total = page.total_count;
                    items.extend(page.items);
                    if !more_pages(got, n, total) {
                        break;
                    }
                }
                (items, fetched_at, stale, ok, last_err)
            }))
            .await;

            let mut out = Listing { mods: vec![], fetched_at: u64::MAX, stale: None };
            let mut any_ok = false;
            let mut last_err = None;
            for (items, fetched_at, stale, ok, err) in per_query {
                if !ok {
                    last_err = err;
                    continue;
                }
                any_ok = true;
                out.fetched_at = out.fetched_at.min(fetched_at);
                out.stale = out.stale.or(stale);
                for r in items.into_iter().filter(is_gta_vi) {
                    let m = convert(r, "github");
                    if !out.mods.iter().any(|o| o.uid == m.uid) {
                        out.mods.push(m);
                    }
                }
            }
            if !any_ok {
                return Err(last_err.unwrap_or_else(|| anyhow::anyhow!("GitHub search returned no data")));
            }
            Ok(out)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_result_page_of_a_query() {
        // Real totals on 2027-01-02: topic:gta6-mods 162, topic:vicehook 137, topic:vise gta 160.
        assert!(more_pages(100, 1, 162));
        assert!(!more_pages(62, 2, 162));
        assert!(more_pages(100, 1, 160));
        assert!(!more_pages(100, 10, 5000));
        assert!(more_pages(100, 1, 0), "an unknown total keeps reading while pages are full");
        let page: Page = serde_json::from_str(r#"{"total_count":137,"items":[]}"#).unwrap();
        assert_eq!(page.total_count, 137);
    }
}
