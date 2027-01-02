//! Community modpacks: lists of mods that users publish for each other on Palm's modpack server (`modpacks/` in
//! the repository). A pack names mods and never carries files. What it says about a mod is its publisher's word,
//! so Palm finds, downloads and checks each mod by itself, and looks for programs before anything is installed.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tauri::State as Tauri;

use crate::{
    app::{self, App, Res, say, text},
    foundation, fsx,
    library::Record,
    peek, plan, policy,
    runner::{self, Runner},
    signin::{Auth, Vault},
    sources::{self, ModInfo, forge},
};

/// An address is no secret, and no key belongs here.
const SERVER: &str = "https://palm-modpacks.palm-mods.workers.dev";
/// A read-only copy of the community server, refreshed by GitHub Actions every 30 minutes.
/// Mainland networks usually cannot reach workers.dev, so lists and pack pages fall back to this snapshot.
const SNAPSHOT: &str = "https://raw.githubusercontent.com/xie2582029488/GTA6ModManager/main/docs/modpacks";
const SILENT: &str = "The modpack server is not answering right now. Try again later.";
const HERE: &str = "modpacks.json";
const STARRED: &str = "stars.json";

/// PALM_MODPACKS_URL points a debug build at a server on this PC.
fn server() -> String {
    let test = if cfg!(debug_assertions) { std::env::var("PALM_MODPACKS_URL").ok() } else { None };
    test.unwrap_or_else(|| SERVER.into())
}

/// The address in use: the mirror the user set in the settings file (modpacksServer), else the built-in server.
fn server_for(s: &App) -> String {
    let own = s.settings().modpacks_server.trim().trim_end_matches('/').to_string();
    if own.is_empty() { server() } else { own }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct For {
    /// "specific", "custom" or "universal".
    kind: String,
    name: String,
    /// Where to get a custom runner.
    link: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Program {
    file: String,
    /// Why the pack's creator says it is there.
    why: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PackMod {
    uid: String,
    name: String,
    /// `None`: the newest.
    version: Option<String>,
    programs: Vec<Program>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Pack {
    id: String,
    name: String,
    about: String,
    creator: String,
    runner: For,
    intensity: String,
    version: u32,
    created: String,
    updated: String,
    count: u32,
    programs: u32,
    faces: Vec<String>,
    stars: u32,
    /// Only on a pack's own page.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    mods: Vec<PackMod>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    history: Vec<Release>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Release {
    version: u32,
    at: String,
    note: String,
    changes: Changes,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Changes {
    added: Vec<String>,
    removed: Vec<String>,
    changed: Vec<Changed>,
    info: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Changed {
    name: String,
    from: Option<String>,
    to: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    packs: Vec<Pack>,
    more: bool,
    total: u32,
    /// True when the live server could not be reached and this list came from the GitHub snapshot.
    #[serde(default)]
    snapshot: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Mine {
    /// Empty until something was published.
    name: String,
    packs: Vec<Pack>,
}

/// What a creator fills in.
#[derive(Debug, Serialize, Deserialize)]
pub struct Draft {
    name: String,
    about: String,
    runner: For,
    intensity: String,
    mods: Vec<PackMod>,
}

/// A pack installed on this PC.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Here {
    id: String,
    name: String,
    version: u32,
    runner_dir: PathBuf,
    at: String,
    /// Mods that came with the pack. The user had the others before.
    added: Vec<String>,
    /// Mods of the pack that were left out or failed.
    missing: Vec<String>,
}

// ---- Asking the server

async fn ask<T: DeserializeOwned>(s: &App, method: reqwest::Method, path: &str, key: Option<&str>, body: Option<Value>) -> Result<T> {
    let wait = if method == reqwest::Method::GET { 6 } else { 20 };
    let mut r = s.net.client.request(method, format!("{}/v1/{path}", server_for(s))).timeout(Duration::from_secs(wait));
    if let Some(k) = key {
        r = r.bearer_auth(k);
    }
    if let Some(b) = &body {
        r = r.json(b);
    }
    let r = r.send().await.ok().context("The modpack server could not be reached. Check your connection.")?;
    let code = r.status();
    let got: Value = r.json().await.ok().context(SILENT)?;
    if !code.is_success() {
        bail!("{}", got["error"].as_str().filter(|_| !code.is_server_error()).unwrap_or(SILENT));
    }
    serde_json::from_value(got).ok().context(SILENT)
}

/// It is part of an address.
fn id_ok(id: &str) -> Result<()> {
    ensure!(id.len() == 10 && id.starts_with("M-") && id[2..].bytes().all(|b| b.is_ascii_alphanumeric()), "This is no modpack");
    Ok(())
}

async fn fetch(s: &App, id: &str) -> Result<Pack> {
    id_ok(id)?;
    // 1) Our own repository snapshot is the default source for modpack previews.
    if let Ok((p, _)) = s.net.json::<Pack>(&format!("{SNAPSHOT}/packs/{id}.json"), 600, false).await {
        return Ok(p);
    }
    // 1b) Player-submitted modpacks merged into our repository's own directory.
    if let Ok((p, _)) = s.net.json::<Pack>(&format!("{SNAPSHOT}/user-packs/{id}.json"), 600, false).await {
        return Ok(p);
    }
    // 2) A pack this PC submitted locally (not merged into docs/modpacks yet).
    if let Ok(text) = std::fs::read_to_string(submissions(&s).join(format!("{id}.json"))) {
        if let Ok(p) = serde_json::from_str::<Pack>(&text) {
            return Ok(p);
        }
    }
    // 3) Legacy live server only as a last resort.
    ask(s, reqwest::Method::GET, &format!("packs/{id}"), None, None).await
}

/// The server did not answer at all (or answered with a server error): a mirrored copy may stand in for it.
fn unreachable(e: &anyhow::Error) -> bool {
    let w = e.to_string();
    w == SILENT || w.starts_with("The modpack server could not be reached")
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Snapshot {
    packs: Vec<Pack>,
}

/// Filter, sort and page the mirrored pack list the same way modpacks/worker.js does.
async fn snapshot_list(s: &App, q: &str, runner: &str, intensity: &str, sort: &str, page: u32) -> Result<Page> {
    let (snap, _) = s.net.json::<Snapshot>(&format!("{SNAPSHOT}/packs.json"), 600, false).await?;
    // Player submissions live beside the community snapshot in our repository. They are optional:
    // a missing or old user-packs.json never breaks the community list.
    let own = s.net.json::<Snapshot>(&format!("{SNAPSHOT}/user-packs.json"), 600, false).await.map(|x| x.0.packs).unwrap_or_default();
    let runners = ["Vodka", "Shadder", "LMB", "Suspect", "Vodka Continued", "Tequila"];
    let intensities = ["light", "moderate", "heavy", "very-heavy"];
    let words: Vec<String> = q.split_whitespace().map(|w| w.to_lowercase()).collect();
    // Newer submissions win over a community pack with the same id, then the rest of the snapshot follows.
    let mut merged: Vec<Pack> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for p in own.into_iter().chain(snap.packs.into_iter()) {
        if seen.insert(p.id.clone()) {
            merged.push(p);
        }
    }
    let mut packs: Vec<Pack> = merged
        .into_iter()
        .filter(|p| {
            let fits_runner = if runners.contains(&runner) {
                p.runner.kind == "universal" || (p.runner.kind == "specific" && p.runner.name == runner)
            } else if runner == "custom" || runner == "universal" {
                p.runner.kind == runner
            } else {
                true
            };
            let fits_intensity = intensity.is_empty() || !intensities.contains(&intensity) || p.intensity == intensity;
            let hay = format!("{} {} {}", p.name, p.about, p.creator).to_lowercase();
            fits_runner && fits_intensity && words.iter().all(|w| hay.contains(w))
        })
        .collect();
    match sort {
        "stars" => packs.sort_by(|a, b| b.stars.cmp(&a.stars).then_with(|| b.updated.cmp(&a.updated))),
        "created" => packs.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| a.id.cmp(&b.id))),
        "mods" => packs.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| b.updated.cmp(&a.updated))),
        "name" => packs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.id.cmp(&b.id))),
        _ => packs.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id))),
    }
    let total = packs.len() as u32;
    let per = 30usize;
    let from = (page as usize).saturating_mul(per);
    let more = packs.len() > from.saturating_add(per);
    let packs = packs.into_iter().skip(from).take(per).collect();
    Ok(Page { packs, more, total, snapshot: true })
}

// ---- The creator's key. Whoever has it owns the packs, so it stays in the Credential Manager.

const TARGET: &str = if cfg!(test) { "Palm-test/modpacks" } else if cfg!(debug_assertions) { "Palm-debug/modpacks" } else { "Palm/modpacks" };
/// The name until the server took it.
const NAMELESS: &str = "?";

fn vault(s: &App) -> Vault {
    Vault::named(TARGET, &s.data)
}

#[cfg(windows)]
fn new_key() -> Result<String> {
    use windows_sys::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    let mut b = [0u8; 32];
    // SAFETY: the buffer is as long as said.
    let done = unsafe { BCryptGenRandom(std::ptr::null_mut(), b.as_mut_ptr(), b.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    ensure!(done == 0, "Windows could not make a key");
    Ok(hex::encode(b))
}

/// The user's key, made when there is none. Kept before it is sent: when the answer gets lost, what was done with it is still the user's.
fn key(s: &App) -> Result<Auth> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let v = vault(s);
    if let Some(a) = v.read() {
        return Ok(a);
    }
    let a = Auth { login: NAMELESS.into(), token: new_key()? };
    v.write(&a)?;
    Ok(a)
}

fn key_ok(k: &str) -> bool {
    k.len() == 64 && k.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The creator name on this PC, once the server took it.
fn creator(s: &App) -> Option<String> {
    vault(s).read().map(|a| a.login).filter(|n| n != NAMELESS)
}

// ---- Does it fit, and what would installing do

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fit {
    /// "fits", "none" (no runner), "other" (made for another runner), "needsCustom" (the runner in use is not the custom
    /// one), "custom" and "unknown": Palm cannot tell, so the user confirms.
    state: &'static str,
    /// The runner in use.
    runner: String,
    /// The right runner, when it is set up in Palm too.
    switch_to: Option<PathBuf>,
}

const KNOWN: [&str; 6] = ["Vodka", "Shadder", runner::LMB, runner::SUSPECT, runner::CONTINUED, runner::TEQUILA];

fn fit(want: &For, using: Option<(&str, bool)>, others: &[PathBuf]) -> Fit {
    let Some((name, custom)) = using else { return Fit { state: "none", runner: String::new(), switch_to: None } };
    let known = !custom && KNOWN.contains(&name);
    let state = match want.kind.as_str() {
        "universal" if known => "fits",
        "universal" => "unknown",
        "custom" if known => "needsCustom",
        "custom" => "custom",
        _ if known && name == want.name => "fits",
        _ => "other",
    };
    let switch_to = (state == "other").then(|| others.iter().find(|e| runner::kind(e) == Some(want.name.as_str())).cloned()).flatten();
    Fit { state, runner: name.into(), switch_to }
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Step {
    uid: String,
    /// "install", "update", or why it stays as it is: "have", "newer", "kept", "gone".
    act: &'static str,
    /// The version that is there.
    have: Option<String>,
}

/// A repository Palm can find without a mod list.
fn repository(uid: &str) -> Option<String> {
    uid.strip_prefix("github:").map(|r| format!("https://github.com/{r}"))
}

fn step(s: &App, m: &PackMod, r: Option<&Runner>, here: &[&Record]) -> Step {
    let make = |act, have| Step { uid: m.uid.clone(), act, have };
    if let Some(rec) = here.iter().find(|x| x.info.uid == m.uid) {
        let act = match (&m.version, &rec.version) {
            (Some(want), Some(have)) if app::is_newer(want, have) => if rec.keep { "kept" } else { "update" },
            (Some(want), Some(have)) if app::is_newer(have, want) => "newer",
            _ => "have",
        };
        return make(act, rec.version.clone());
    }
    // A loader that was put there by hand has no record.
    if r.is_some_and(|r| m.uid == foundation::VISE && r.vise.is_some() || m.uid == foundation::VICEHOOK && r.vicehook_native) {
        return make("have", None);
    }
    let listed = match s.find(&m.uid) {
        Ok(info) => !policy::unlisted(&info),
        Err(_) => repository(&m.uid).is_some(),
    };
    make(if listed { "install" } else { "gone" }, None)
}

#[derive(Serialize)]
pub struct Leaving {
    /// The installed mod, to uninstall it.
    id: String,
    name: String,
}

#[derive(Serialize)]
pub struct Opened {
    pack: Pack,
    mine: bool,
    fit: Fit,
    steps: Vec<Step>,
    here: Option<Here>,
    /// Mods an earlier version of the pack brought that are no longer in it.
    leaving: Vec<Leaving>,
}

fn all_here(s: &App) -> Vec<Here> {
    fsx::read_json(&s.data.join(HERE)).unwrap_or_default()
}

/// A mod that several sites list is one entry in Discover, and which one depends on the sources that are on.
/// The pack may name another of its entries: take the one that is here.
fn settle(mods: &mut Vec<PackMod>, installed: &[&ModInfo], listed: &[ModInfo]) {
    for m in mods.iter_mut() {
        if installed.iter().any(|i| i.uid == m.uid) {
            continue;
        }
        let same = |i: &&ModInfo| i.pages().iter().any(|p| sources::is_page_of(&m.uid, p));
        // What is installed first, or the same mod would be offered a second time.
        let here = installed.iter().copied().find(same);
        if let Some(i) = here.or_else(|| if listed.iter().any(|i| i.uid == m.uid) { None } else { listed.iter().find(same) }) {
            m.uid = i.uid.clone();
        }
    }
    let mut seen = std::collections::HashSet::new();
    mods.retain(|m| seen.insert(m.uid.clone()));
}

fn look(s: &App, mut pack: Pack) -> Result<Opened> {
    let r = s.runner()?;
    let records = s.library.load()?;
    let mine: Vec<&Record> = records.iter().filter(|x| r.as_ref().is_some_and(|r| runner::same_path(&x.runner_dir, &r.dir))).collect();
    settle(&mut pack.mods, &mine.iter().map(|x| &x.info).collect::<Vec<_>>(), &s.listed());
    let here = all_here(s).into_iter().find(|h| h.id == pack.id && r.as_ref().is_some_and(|r| runner::same_path(&h.runner_dir, &r.dir)));
    let steps = pack.mods.iter().map(|m| step(s, m, r.as_ref(), &mine)).collect();
    let left = |uid: &String| !pack.mods.iter().any(|m| m.uid == *uid);
    let leaving = here.iter().flat_map(|h| &h.added).filter(|u| left(u)).filter_map(|u| mine.iter().find(|x| x.info.uid == *u)).map(|x| Leaving { id: x.id.clone(), name: x.info.name.clone() }).collect();
    let others: Vec<PathBuf> = s.settings().targets.into_iter().map(|t| t.exe).filter(|e| runner::there(e)).collect();
    Ok(Opened { mine: creator(s).is_some_and(|n| n == pack.creator), fit: fit(&pack.runner, r.as_ref().map(|r| (r.name.as_str(), r.custom)), &others), steps, here, leaving, pack })
}

// ---- The program filter

#[derive(Debug, PartialEq, Serialize)]
pub struct Found {
    file: String,
    size: u64,
    /// What its name suggests: "setup", "runtime", "updater", "converter", "settings", "launcher" or "unknown".
    kind: &'static str,
    /// "alone": the mod is a program. "inside": among the mod's files. "beside": apart from them.
    place: &'static str,
    /// The mod author's own words about it.
    said: Option<String>,
    /// Only the mod's installer. Palm puts the files in place itself, so it never reaches the user.
    left_out: bool,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Odd {
    file: String,
    why: &'static str,
    /// Palm does not install it, so it never reaches the user.
    left_out: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct Scan {
    /// "clean", "programs", "later" (it can only be looked into once downloaded), "hand" (the user downloads it on its site), "gone" or "failed".
    state: &'static str,
    why: Option<String>,
    /// The release this is about, by its own tag.
    version: Option<String>,
    size: u64,
    sha256: Option<String>,
    programs: Vec<Found>,
    odd: Vec<Odd>,
    /// The user already allowed this mod's programs.
    allowed: bool,
}

fn base(f: &str) -> &str {
    f.rsplit(['/', '\\']).next().unwrap_or(f)
}

pub(crate) fn kind(file: &str) -> &'static str {
    let n = base(file).to_ascii_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| n.contains(x));
    if has(&["redist", "dotnet", "directx", "dxsetup", "webview2"]) {
        "runtime"
    } else if has(&["setup", "install", "unins"]) {
        "setup"
    } else if has(&["updat"]) {
        "updater"
    } else if has(&["conver", "import", "export", "pack", "extract", "ffmpeg", "encode", "decode"]) {
        "converter"
    } else if has(&["config", "setting", "editor", "customi"]) {
        "settings"
    } else if has(&["launch", "start", "inject"]) {
        "launcher"
    } else {
        "unknown"
    }
}

const HIDES: &str = "Its name hides what kind of file it is. That is a common trick of harmful files.";

/// Does the name pretend to be another kind of file?
pub(crate) fn disguised(file: &str) -> bool {
    static DISGUISED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\.(?:txt|pdf|docx?|xlsx?|png|jpe?g|gif|mp[34]|zip|rar|asi|dll|ini|json|luau?)[\s_]*\.(?:exe|scr|com|pif|msi|bat|cmd|lnk)$|\s{3,}\.\w+$").unwrap());
    let n = base(file).to_ascii_lowercase();
    DISGUISED.is_match(&n) || n.chars().any(|c| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}

/// Files that are unexpected in a mod. By name only: nothing is downloaded yet.
fn odd(file: &str) -> Option<&'static str> {
    if disguised(file) {
        return Some(HIDES);
    }
    let n = base(file).to_ascii_lowercase();
    match n.rsplit_once('.').map(|(_, e)| e).unwrap_or_default() {
        "bat" | "cmd" | "ps1" | "vbs" | "vbe" | "jse" | "wsf" | "hta" | "reg" | "lnk" | "jar" => Some("A script or shortcut Windows can run. Mods rarely need one. Do not open it."),
        "sys" | "cpl" | "ocx" => Some("A part for Windows itself. A game mod has no need for it."),
        "zip" | "rar" | "7z" | "iso" | "img" | "cab" => Some("A packed file inside the download. Palm cannot see into it."),
        _ if plan::stand_in(&n) => Some("It takes the place of a Windows library. Palm leaves it out."),
        _ => None,
    }
}

pub(crate) fn place(file: &str, all: &[(String, u64)]) -> &'static str {
    let mod_file = |f: &str| [".asi", ".luau", ".rpf", ".dll"].iter().any(|e| f.to_ascii_lowercase().ends_with(e));
    if !all.iter().any(|(f, _)| mod_file(f)) {
        "alone"
    } else if file.to_ascii_lowercase().split(['/', '\\']).rev().skip(1).any(|d| ["mods", "plugins", "scripts", "packages"].contains(&d)) {
        "inside"
    } else {
        "beside"
    }
}

/// The first line of the author's description that names the program.
pub(crate) fn said(readme: &str, file: &str) -> Option<String> {
    static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!?\[([^\]]*)\]\([^)]*\)|<[^>]*>|[*`#>|]+").unwrap());
    let name = base(file).to_lowercase();
    readme.lines().find(|l| l.to_lowercase().contains(&name)).map(|l| MARKS.replace_all(l, "$1").trim().trim_start_matches("- ").chars().take(260).collect::<String>()).filter(|t: &String| t.chars().count() > name.chars().count() + 8)
}

fn sorted(files: &[(String, u64)], readme: &str) -> (Vec<Found>, Vec<Odd>) {
    let programs: Vec<Found> = files.iter().filter(|(f, _)| policy::is_program(f)).map(|(f, size)| Found { file: f.clone(), size: *size, kind: kind(f), place: place(f, files), said: said(readme, f), left_out: plan::is_setup(f) && place(f, files) != "alone" && !disguised(f) }).collect();
    // An allowed program brings the files around it along, scripts too.
    let alone = programs.iter().all(|p| p.left_out);
    let odd = files.iter().filter_map(|(f, _)| odd(f).map(|why| Odd { file: f.clone(), why, left_out: alone && why != HIDES && plan::left_out(f) })).collect();
    (programs, odd)
}

/// The names in a ZIP. A file with a published checksum is only asked for once: a pack's new version brings
/// the same files for the mods it did not change.
async fn listed(s: &App, url: &str, sha256: Option<&str>) -> Option<Vec<(String, u64)>> {
    static KNOWN: std::sync::Mutex<std::collections::BTreeMap<String, Vec<(String, u64)>>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
    if let Some(files) = sha256.and_then(|h| app::lock(&KNOWN).get(h).cloned()) {
        return Some(files);
    }
    let files = peek::files(&s.net, url).await?;
    if let Some(h) = sha256 {
        app::lock(&KNOWN).insert(h.into(), files.clone());
    }
    Some(files)
}

/// Look into the very file Palm would download for this mod, without downloading it.
async fn scan(s: &App, uid: &str, version: Option<&str>) -> Result<Scan> {
    static TURNS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let _turn = TURNS.acquire().await?;
    let info = match s.find(uid) {
        Ok(m) => m,
        // Only on this one's list once it is installed.
        Err(e) => forge::from_link(&s.net, &repository(uid).ok_or(e)?).await?,
    };
    ensure!(info.uid == uid, "This mod is now somewhere else. Palm does not follow it by itself.");
    if policy::unlisted(&info) {
        bail!("{}", policy::refused(&info).unwrap_or("Palm does not support this mod."));
    }
    let allowed = s.allows(uid);
    let mut all = app::releases_of(s, info.clone(), false).await?;
    forge::allow_programs(&mut all);
    let same = |tag: &str, want: &str| tag == want || !app::is_newer(tag, want) && !app::is_newer(want, tag);
    let empty = all.iter().all(|r| r.assets.is_empty());
    if let Some(want) = version {
        // The exact tag first: a test version can share its number with the release.
        let exact = all.iter().any(|r| r.tag == want);
        all.retain(|r| if exact { r.tag == want } else { same(&r.tag, want) });
    }
    let Some((r, a)) = forge::best(&all) else {
        return Ok(if empty {
            Scan { state: if sources::by_hand(&info.source) { "hand" } else { "later" }, version: version.map(Into::into).or(info.version.clone()), allowed, ..Default::default() }
        } else {
            Scan { state: "gone", version: version.map(Into::into), allowed, ..Default::default() }
        });
    };
    let mut out = Scan { state: "clean", version: Some(r.tag.clone()), size: a.size, sha256: a.sha256.clone(), allowed, ..Default::default() };
    let files = match a.name.to_ascii_lowercase().rsplit_once('.').map(|(_, e)| e.to_owned()).unwrap_or_default().as_str() {
        "zip" => listed(s, &a.url, a.sha256.as_deref()).await,
        "rar" | "7z" => {
            (out.state, out.why) = ("later", Some("Before the download, Palm can only look into ZIP files.".into()));
            return Ok(out);
        }
        _ => Some(vec![(a.name.clone(), a.size)]),
    };
    let Some(files) = files else {
        (out.state, out.why) = match peek::answers(&s.net, &a.url).await {
            Ok(()) => ("later", Some("Its server does not let Palm look inside the file.".into())),
            Err(why) => ("failed", Some(why.unwrap_or_else(|| "The server with its file does not answer, so the download may fail too.".into()))),
        };
        return Ok(out);
    };
    let readme = if files.iter().any(|(f, _)| policy::is_program(f)) { app::readme_of(s, info.clone()).await.unwrap_or_default() } else { String::new() };
    (out.programs, out.odd) = sorted(&files, &readme);
    // Palm knows what VISE and ViceHook bring, and which of it to install.
    if foundation::info(uid).is_some() {
        out.programs.clear();
        out.odd.clear();
    }
    if !out.programs.is_empty() {
        out.state = "programs";
    }
    Ok(out)
}

// ---- Commands

#[tauri::command]
pub async fn packs_list(s: Tauri<'_, App>, q: String, runner: String, intensity: String, sort: String, page: u32) -> Res<Page> {
    // The default preview source is our own GitHub repository snapshot, never the original Palm server.
    match snapshot_list(&s, &q, &runner, &intensity, &sort, page).await {
        Ok(p) => Ok(p),
        Err(e) => match ask::<Page>(&s, reqwest::Method::GET, &format!("packs?q={}&runner={}&intensity={}&sort={}&page={}", q, runner, intensity, sort, page), None, None).await {
            Ok(p) => Ok(p),
            Err(_) => Err(text(e)),
        },
    }
}

/// Local copies of packs the player submitted through GitHub Issues, kept so My modpacks still works offline.
fn submissions(s: &App) -> PathBuf {
    s.data.join("modpack-submissions")
}

/// A player's modpack draft -> JSON file on this PC, ready to attach to the GitHub submission Issue.
#[tauri::command]
pub fn pack_submit(s: Tauri<'_, App>, pack: Value) -> Res<PathBuf> {
    let id = pack.get("id").and_then(Value::as_str).unwrap_or_default();
    id_ok(id).map_err(|e| e.to_string())?;
    let dir = submissions(&s);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{id}.json"));
    fs::write(&path, serde_json::to_string_pretty(&pack).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(path)
}

#[tauri::command]
pub async fn packs_mine(s: Tauri<'_, App>) -> Res<Mine> {
    // Our own repository flow has no creator server: list the packs submitted from this PC instead.
    let mut packs = Vec::new();
    if let Ok(entries) = fs::read_dir(submissions(&s)) {
        for entry in entries.flatten() {
            if entry.path().extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(text) = fs::read_to_string(entry.path()) {
                if let Ok(p) = serde_json::from_str::<Pack>(&text) {
                    packs.push(p);
                }
            }
        }
    }
    packs.sort_by(|a, b| b.updated.cmp(&a.updated));
    Ok(Mine { name: String::new(), packs })
}

#[tauri::command]
pub async fn pack_open(s: Tauri<'_, App>, id: String) -> Res<Opened> {
    let pack = fetch(&s, &id).await.map_err(text)?;
    look(&s, pack).map_err(text)
}

#[tauri::command]
pub async fn pack_scan(s: Tauri<'_, App>, uid: String, version: Option<String>) -> Res<Scan> {
    Ok(scan(&s, &uid, version.as_deref()).await.unwrap_or_else(|e| Scan { state: "failed", why: Some(text(e)), version, ..Default::default() }))
}

/// A new pack, or with `id` a new version of the creator's own. `base`: the version the changes were made to.
#[tauri::command]
pub async fn pack_publish(s: Tauri<'_, App>, mut draft: Draft, name: String, id: Option<String>, base: Option<u32>, note: String) -> Res<Pack> {
    publish(&s, &mut draft, name, id, base, note).await.map_err(text)
}

async fn publish(s: &App, draft: &mut Draft, name: String, id: Option<String>, base: Option<u32>, note: String) -> Result<Pack> {
    for m in &mut draft.mods {
        // Mods of an earlier version may have left this PC's list since. They stay as they were published.
        let Ok(info) = s.find(&m.uid) else { continue };
        ensure!(info.source != "file", "{} came from a file on your PC. Others could not get it.", info.name);
        if policy::unlisted(&info) {
            bail!("{}: {}", info.name, policy::refused(&info).unwrap_or("Palm does not support this mod."));
        }
        m.name = info.name;
    }
    let v = vault(s);
    ensure!(id.is_none() || v.read().is_some(), "The creator key is missing");
    let auth = key(s)?;
    let pack: Pack = match &id {
        Some(id) => {
            id_ok(id)?;
            ask(s, reqwest::Method::PUT, &format!("packs/{id}"), Some(&auth.token), Some(json!({"base": base, "note": note, "pack": draft}))).await?
        }
        None => ask(s, reqwest::Method::POST, "packs", Some(&auth.token), Some(json!({"creator": name, "pack": draft}))).await?,
    };
    if auth.login != pack.creator {
        v.write(&Auth { login: pack.creator.clone(), token: auth.token })?;
    }
    say(&s.data, &format!("Published modpack {} version {}", pack.id, pack.version));
    Ok(pack)
}

#[tauri::command]
pub async fn pack_delete(s: Tauri<'_, App>, id: String) -> Res<()> {
    id_ok(&id).map_err(text)?;
    let a = vault(&s).read().ok_or("The creator key is missing")?;
    ask::<Value>(&s, reqwest::Method::DELETE, &format!("packs/{id}"), Some(&a.token), None).await.map_err(text)?;
    say(&s.data, &format!("Took modpack {id} down"));
    Ok(())
}

/// The creator's key, to keep a copy or take it to another PC. With `set`, use that one here.
#[tauri::command]
pub async fn pack_key(s: Tauri<'_, App>, set: Option<String>) -> Res<String> {
    let v = vault(&s);
    let Some(k) = set.map(|k| k.trim().to_ascii_lowercase()) else {
        return Ok(v.read().ok_or("The creator key is missing")?.token);
    };
    if !key_ok(&k) {
        return Err("This is no creator key. It has 64 letters and digits.".into());
    }
    let got: Mine = ask(&s, reqwest::Method::GET, "mine", Some(&k), None).await.map_err(text)?;
    if got.name.is_empty() {
        return Err("No creator belongs to this key.".into());
    }
    v.write(&Auth { login: got.name.clone(), token: k }).map_err(text)?;
    Ok(got.name)
}

// ---- Stars

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stars {
    /// How many each mod has.
    stars: std::collections::HashMap<String, u32>,
    /// The mods and modpacks the user starred.
    mine: std::collections::BTreeSet<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Count {
    stars: u32,
}

/// What the user starred, at once, also without a connection.
#[tauri::command(async)]
pub fn stars_mine(s: Tauri<App>) -> Stars {
    Stars { mine: fsx::read_json(&s.data.join(STARRED)).unwrap_or_default(), ..Default::default() }
}

#[tauri::command]
pub async fn stars(s: Tauri<'_, App>) -> Res<Stars> {
    let mine = fsx::read_json(&s.data.join(STARRED)).unwrap_or_default();
    match ask::<Stars>(&s, reqwest::Method::GET, "stars", None, None).await {
        Ok(got) => Ok(Stars { mine, ..got }),
        Err(e) => match s.net.json::<Stars>(&format!("{SNAPSHOT}/stars.json"), 600, false).await {
            Ok((got, _)) => Ok(Stars { mine, ..got }),
            Err(_) => Err(text(e)),
        },
    }
}

/// Give a star, or take it back. Returns how many there are now.
#[tauri::command]
pub async fn star(s: Tauri<'_, App>, target: String, on: bool) -> Res<u32> {
    give(&s, &target, on).await.map_err(text)
}

async fn give(s: &App, target: &str, on: bool) -> Result<u32> {
    let mut u = reqwest::Url::parse("https://x/")?;
    // A mod's id may hold a slash, so it goes as one part of the address.
    u.path_segments_mut().ok().context("Unusual address")?.push(target);
    let method = if on { reqwest::Method::PUT } else { reqwest::Method::DELETE };
    let got: Count = ask(s, method, &format!("stars{}", u.path()), Some(&key(s)?.token), None).await?;
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let file = s.data.join(STARRED);
    let mut mine: std::collections::BTreeSet<String> = fsx::read_json(&file).unwrap_or_default();
    if on { mine.insert(target.into()) } else { mine.remove(target) };
    fsx::write_json(&file, &mine)?;
    Ok(got.stars)
}

#[derive(Serialize)]
pub struct Followed {
    #[serde(flatten)]
    here: Here,
    /// The newest version. `None`: not known right now.
    latest: Option<u32>,
    /// Its creator took it down.
    gone: bool,
}

/// The packs installed for the runner in use, each with its newest version.
#[tauri::command]
pub async fn packs_here(s: Tauri<'_, App>) -> Res<Vec<Followed>> {
    let Some(r) = s.runner().map_err(text)? else { return Ok(vec![]) };
    let own: Vec<Here> = all_here(&s).into_iter().filter(|h| runner::same_path(&h.runner_dir, &r.dir)).collect();
    let news = futures_util::future::join_all(own.iter().map(|h| fetch(&s, &h.id))).await;
    Ok(own.into_iter().zip(news).map(|(here, got)| Followed { here, latest: got.as_ref().ok().map(|p| p.version), gone: got.is_err_and(|e| e.to_string() == GONE) }).collect())
}

/// The server's words, as in `modpacks/worker.js`.
const GONE: &str = "This modpack is no longer there";

/// Remember what an install of a pack did.
#[tauri::command(async)]
pub fn pack_done(s: Tauri<App>, id: String, name: String, version: u32, added: Vec<String>, missing: Vec<String>) -> Res<()> {
    let r = s.runner().map_err(text)?.ok_or("Set up a runner first")?;
    note(&s.data, Here { id, name, version, runner_dir: r.dir, at: chrono::Utc::now().to_rfc3339(), added, missing }).map_err(text)
}

fn note(data: &Path, mut new: Here) -> Result<()> {
    let mut all: Vec<Here> = fsx::read_json(&data.join(HERE)).unwrap_or_default();
    if let Some(i) = all.iter().position(|h| h.id == new.id && runner::same_path(&h.runner_dir, &new.runner_dir)) {
        for u in all.remove(i).added {
            if !new.added.contains(&u) {
                new.added.push(u);
            }
        }
    }
    all.insert(0, new);
    fsx::write_json(&data.join(HERE), &all)
}

/// The runner's folder is another one now: the packs installed in it are followed there.
pub(crate) fn rehome(data: &Path, old: &Path, new: &Path) -> Result<()> {
    let mut all: Vec<Here> = fsx::read_json(&data.join(HERE)).unwrap_or_default();
    let there: Vec<String> = all.iter().filter(|h| runner::same_path(&h.runner_dir, new)).map(|h| h.id.clone()).collect();
    let mut going = all.iter_mut().filter(|h| runner::same_path(&h.runner_dir, old) && !there.contains(&h.id)).peekable();
    if going.peek().is_none() {
        return Ok(());
    }
    going.for_each(|h| h.runner_dir = new.to_path_buf());
    fsx::write_json(&data.join(HERE), &all)
}

/// Stop following a pack. Its mods stay.
#[tauri::command(async)]
pub fn pack_forget(s: Tauri<App>, id: String) -> Res<()> {
    let Some(r) = s.runner().map_err(text)? else { return Ok(()) };
    let mut all = all_here(&s);
    all.retain(|h| h.id != id || !runner::same_path(&h.runner_dir, &r.dir));
    fsx::write_json(&s.data.join(HERE), &all).map_err(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runner_mismatch_never_passes() {
        let want = |kind: &str, name: &str| For { kind: kind.into(), name: name.into(), link: String::new() };
        let state = |w: &For, using| fit(w, using, &[]).state;
        let (lmb, own, any) = (want("specific", "LMB"), want("custom", "Mine"), want("universal", ""));
        assert_eq!(state(&lmb, Some(("LMB", false))), "fits");
        assert_eq!(state(&lmb, Some(("Shadder", false))), "other");
        assert_eq!(state(&lmb, Some((runner::CUSTOM, true))), "other");
        assert_eq!(state(&own, Some(("LMB", false))), "needsCustom");
        // Vodka Continued is a runner of its own: a pack for the original is not one for it.
        let continued = Some((runner::CONTINUED, false));
        assert_eq!((state(&any, continued), state(&own, continued), state(&want("specific", runner::CONTINUED), continued)), ("fits", "needsCustom", "fits"));
        assert_eq!((state(&want("specific", "Vodka"), continued), state(&want("specific", runner::CONTINUED), Some(("Vodka", false)))), ("other", "other"));
        assert_eq!(state(&own, Some((runner::CUSTOM, true))), "custom");
        assert_eq!(state(&own, Some(("other-runner", false))), "custom");
        assert_eq!(state(&any, Some(("Vodka", false))), "fits");
        assert_eq!(state(&any, Some((runner::CUSTOM, true))), "unknown");
        // Whatever else the server may say, it is no match.
        assert_eq!(state(&want("", ""), Some(("LMB", false))), "other");
        for w in [&lmb, &own, &any] {
            assert_eq!(state(w, None), "none");
        }
        let vodka = PathBuf::from(r"C:\V\vodka.exe");
        assert_eq!(fit(&want("specific", "Vodka"), Some(("LMB", false)), &[vodka.clone()]).switch_to, Some(vodka.clone()));
        assert_eq!(fit(&want("specific", "Shadder"), Some(("LMB", false)), &[vodka]).switch_to, None);
    }

    #[test]
    fn programs_and_odd_files_are_named_and_placed() {
        let files: Vec<(String, u64)> = ["plugins/shop.asi", "plugins/shop/TexConvert.exe", "tools/Setup.EXE", "docs/run.bat", "Readme.txt.exe", "dinput8.dll", "extra/more.zip", "readme.txt"].iter().map(|f| ((*f).into(), 9)).collect();
        let readme = "# Shop\n- `TexConvert.exe` turns your [pictures](https://x.org) into game textures.\nSetup.exe\n";
        let (programs, odd) = sorted(&files, readme);
        let short: Vec<_> = programs.iter().map(|p| (p.file.as_str(), p.kind, p.place, p.said.as_deref())).collect();
        assert_eq!(short, [
            ("plugins/shop/TexConvert.exe", "converter", "inside", Some("TexConvert.exe turns your pictures into game textures.")),
            ("tools/Setup.EXE", "setup", "beside", None),
            ("Readme.txt.exe", "unknown", "beside", None),
        ]);
        assert_eq!(odd.iter().map(|o| o.file.as_str()).collect::<Vec<_>>(), ["docs/run.bat", "Readme.txt.exe", "dinput8.dll", "extra/more.zip"]);
        assert!(odd.iter().all(|o| !o.left_out), "a program may bring its neighbours along");
        let plain: Vec<(String, u64)> = ["mods/a.asi", "Install.cmd", "mods/a/xinput1_4.dll", "notes.txt.bat", "more.zip"].iter().map(|f| ((*f).into(), 9)).collect();
        assert_eq!(sorted(&plain, "").1.iter().map(|o| (o.file.as_str(), o.left_out)).collect::<Vec<_>>(), [("Install.cmd", true), ("mods/a/xinput1_4.dll", true), ("notes.txt.bat", false), ("more.zip", false)]);
        assert_eq!(sorted(&[("Tool.exe".into(), 1)], "").0[0].place, "alone");
        // Only an installer beside a mod needs no decision: not one that is the whole download or hides its kind.
        let out = |all: &[&str]| sorted(&all.iter().map(|f| ((*f).into(), 9)).collect::<Vec<_>>(), "").0.iter().map(|p| p.left_out).collect::<Vec<_>>();
        assert_eq!((out(&["mods/a.asi", "A-Setup-1.2.exe", "a/tool.exe"]), out(&["Setup.exe"]), out(&["mods/a.asi", "setup.txt.exe"])), (vec![true, false], vec![false], vec![false]));
        assert!(sorted(&[("mods/a.asi".into(), 1), ("mods/a.ini".into(), 1)], "").1.is_empty());
    }

    #[test]
    fn a_mod_is_found_under_its_other_listing() {
        let info = |uid: &str, also: &[&str]| ModInfo { uid: uid.into(), also: also.iter().map(|a| a.to_string()).collect(), ..Default::default() };
        let run = |uids: &[&str], installed: &[&ModInfo], listed: &[ModInfo]| {
            let mut mods: Vec<PackMod> = uids.iter().map(|u| PackMod { uid: u.to_string(), ..Default::default() }).collect();
            settle(&mut mods, installed, listed);
            mods.into_iter().map(|m| m.uid).collect::<Vec<_>>()
        };
        let faster = info("github:z/faster", &["https://gta6-mods.fr/en/faster-startup/", "https://libertycity.net/files/gta-6/251370-faster-startup.html", "https://vicemods.net/mods/faster"]);
        let own = info("gta6modsfr:faster-startup", &[]);
        for uid in ["gta6modsfr:faster-startup", "libertycity:251370", "vicemods:faster"] {
            assert_eq!(run(&[uid], &[], &[faster.clone()]), ["github:z/faster"]);
        }
        for uid in ["gta6modsfr:faster", "gta6modsfr:", "libertycity:25137", "vicemods:faster-startup", "gta6mods:faster-startup", "github:x/y"] {
            assert_eq!(run(&[uid], &[], &[faster.clone()]), [uid], "another mod");
        }
        // As it is listed or installed here it stays, but an installed twin wins over the list.
        assert_eq!(run(&[&own.uid], &[], &[faster.clone(), own.clone()]), [own.uid.as_str()]);
        assert_eq!(run(&[&own.uid], &[&own], &[faster.clone()]), [own.uid.as_str()]);
        assert_eq!(run(&[&own.uid], &[&faster], &[own.clone()]), ["github:z/faster"]);
        assert_eq!(run(&[&own.uid, "github:z/faster"], &[], &[faster]), ["github:z/faster"], "once");
    }

    #[test]
    fn what_a_pack_brought_is_remembered_through_its_updates() {
        let t = tempfile::tempdir().unwrap();
        let here = |version, dir: &str, added: &[&str]| Here { id: "M-22222222".into(), version, runner_dir: dir.into(), added: added.iter().map(|s| s.to_string()).collect(), ..Default::default() };
        note(t.path(), here(1, r"C:\A", &["x"])).unwrap();
        note(t.path(), here(1, r"C:\B", &["z"])).unwrap();
        note(t.path(), here(2, r"c:\a", &["y"])).unwrap();
        let all: Vec<Here> = fsx::read_json(&t.path().join(HERE)).unwrap();
        assert_eq!(all.iter().map(|h| (h.version, h.added.join(","))).collect::<Vec<_>>(), [(2, "y,x".into()), (1, "z".into())]);
        // Its runner moved to another folder, once to a free one and once to one that has the pack.
        let dirs = || fsx::read_json::<Vec<Here>>(&t.path().join(HERE)).unwrap().into_iter().map(|h| h.runner_dir).collect::<Vec<_>>();
        rehome(t.path(), Path::new(r"C:\A"), Path::new(r"C:\N")).unwrap();
        assert_eq!(dirs(), [PathBuf::from(r"C:\N"), r"C:\B".into()]);
        rehome(t.path(), Path::new(r"C:\N"), Path::new(r"C:\B")).unwrap();
        assert_eq!(dirs(), [PathBuf::from(r"C:\N"), r"C:\B".into()]);
    }

    #[test]
    fn only_a_packs_id_becomes_part_of_an_address() {
        assert!(id_ok("M-2ABCDEFG").is_ok());
        for bad in ["", "M-", "../v1/mine", "M-2ABC/EFG", "M-2ABCDEFGH", "M-üüüü"] {
            assert!(id_ok(bad).is_err(), "{bad}");
        }
        let k = new_key().unwrap();
        assert!(key_ok(&k) && k != new_key().unwrap() && !key_ok("x"));
    }

    /// `node modpacks/local.mjs`, then with PALM_MODPACKS_URL=http://127.0.0.1:8788:
    #[tokio::test]
    #[ignore = "needs the local modpack server and GitHub"]
    async fn a_pack_travels_to_the_server_and_back() {
        assert!(server().starts_with("http://127.0.0.1:"), "never against the real server");
        let t = tempfile::tempdir().unwrap();
        let s = App::open(t.path().into(), true, &|| Box::new(|_| {})).unwrap();
        struct Gone(Vault);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = self.0.delete();
            }
        }
        let _gone = Gone(vault(&s));
        let vise = scan(&s, foundation::VISE, None).await.unwrap();
        assert!(vise.version.is_some() && vise.state == "clean" && vise.odd.is_empty());
        let gone = scan(&s, foundation::VISE, Some("v0.0.0-never")).await.unwrap();
        assert_eq!(gone.state, "gone");

        let mut draft = Draft {
            name: "Round trip".into(),
            about: "Made by a test of Palm.".into(),
            runner: For { kind: "custom".into(), name: "Mine".into(), link: "http://not-secure.example".into() },
            intensity: "light".into(),
            mods: vec![PackMod { uid: foundation::VISE.into(), name: "x".into(), version: vise.version.clone(), programs: vec![] }],
        };
        // A name stays taken, so each run needs its own.
        let me = format!("T{}", &new_key().unwrap()[..12]);
        let send = async |d: &mut Draft, id: Option<String>, base| publish(&s, d, me.clone(), id, base, "More".into()).await.map_err(text);
        assert_eq!(send(&mut draft, None, None).await.unwrap_err(), "A custom runner needs a link that starts with https://");
        draft.runner.link = "https://example.com/runner".into();
        let one = send(&mut draft, None, None).await.unwrap();
        assert_eq!((one.version, creator(&s).as_deref()), (1, Some(me.as_str())));
        draft.intensity = "heavy".into();
        assert_eq!(send(&mut draft, Some(one.id.clone()), Some(1)).await.unwrap().version, 2);
        // Made from a version that is no longer the newest.
        draft.intensity = "light".into();
        assert!(send(&mut draft, Some(one.id.clone()), Some(1)).await.unwrap_err().contains("changed from another place"));

        let o = look(&s, fetch(&s, &one.id).await.unwrap()).unwrap();
        assert_eq!((o.mine, o.fit.state, o.pack.version, o.pack.history.len(), o.steps[0].act), (true, "none", 2, 2, "install"));
        assert_eq!(o.pack.history[0].changes.info, ["intensity"]);
        assert_eq!(give(&s, &one.id, true).await.unwrap_err().to_string(), "You cannot star your own modpack");
        assert_eq!(give(&s, "github:Some-One/mod.name", true).await.unwrap(), 1);
        assert_eq!(fsx::read_json::<Vec<String>>(&s.data.join(STARRED)).unwrap(), ["github:Some-One/mod.name"]);
        assert_eq!(give(&s, "github:Some-One/mod.name", false).await.unwrap(), 0);
        let key = vault(&s).read().unwrap().token;
        ask::<Value>(&s, reqwest::Method::DELETE, &format!("packs/{}", one.id), Some(&key), None).await.unwrap();
        assert_eq!(fetch(&s, &one.id).await.unwrap_err().to_string(), GONE);
    }
}
