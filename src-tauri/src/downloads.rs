//! Download queue: two at a time, pause and resume, checksum check, and a list that
//! survives a restart.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::{io::AsyncWriteExt, sync::Semaphore};

use crate::{
    fsx,
    net::{Net, friendly},
    sources::ModInfo,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Queued,
    Active,
    Paused,
    Done,
    Failed,
}

/// Result of looking a download's SHA-256 up on VirusTotal (hash only; no file is uploaded).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VirusTotal {
    /// "clean", "suspect", "unknown" or "error".
    pub state: String,
    pub malicious: u32,
    pub suspicious: u32,
    pub undetected: u32,
    pub harmless: u32,
    pub total: u32,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub info: ModInfo,
    pub version: Option<String>,
    pub file: String,
    pub url: String,
    pub path: PathBuf,
    pub sha256: Option<String>,
    pub size: u64,
    pub received: u64,
    pub state: State,
    pub error: Option<String>,
    /// Bytes per second; only meaningful while active.
    #[serde(skip_deserializing, default)]
    pub speed: u64,
    pub etag: Option<String>,
    pub added: String,
    /// SHA-256 of the file as it actually arrived on disk.
    #[serde(default)]
    pub actual_sha256: Option<String>,
    /// "match" (matches the published SHA-256) or "unpublished" (no published hash to compare).
    #[serde(default)]
    pub hash_check: Option<String>,
    /// Windows Defender scan of the finished file: "clean", "threat" or "unavailable".
    #[serde(default)]
    pub scan: Option<String>,
    #[serde(default)]
    pub threat: Option<String>,
    /// Optional VirusTotal hash lookup when the user saved an API key.
    #[serde(default)]
    pub virustotal: Option<VirusTotal>,
}

const RUN: u8 = 0;
const PAUSE: u8 = 1;
const CANCEL: u8 = 2;

/// Seconds to wait before another try after a lost connection.
const PAUSES: [u64; 2] = if cfg!(test) { [0, 0] } else { [2, 6] };
/// Added once every try timed out: what is left for the user to do.
const SLOW: &str = ", and GTA6 Mod Manager tried several times. Your connection to this site is slow or blocked. Retry later, or download the file in your browser and drop it on GTA6 Mod Manager's window.";
/// The same for a GitHub release file, where the mirrors were tried as well.
const SLOW_GITHUB: &str = ", and GTA6 Mod Manager tried several times, directly and through GitHub mirrors. Your connection to this site is slow or blocked. Retry later, or download the file in your browser and drop it on GTA6 Mod Manager's window.";
/// Bytes that must arrive for a try to count as getting on.
const PROGRESS: u64 = if cfg!(test) { 1 } else { 1 << 20 };
/// Most bytes per second all downloads together may take, in KB/s. 0: no limit.
static LIMIT_KBPS: AtomicU64 = AtomicU64::new(0);

/// Public mirrors for GitHub release files, used when github.com is slow or blocked. Each one
/// takes the whole github.com address after its trailing slash.
const GH_MIRRORS: &[&str] = &[
    "https://gh-proxy.org/",
    "https://ghproxy.net/",
    "https://v6.gh-proxy.org/",
    "https://gh-proxy.com/",
    "https://hk.gh-proxy.com/",
    "https://cdn.gh-proxy.com/",
    "https://ghfast.top/",
    "https://gh.llkk.cc/",
    "https://github.moeyy.xyz/",
    "https://mirror.ghproxy.com/",
];
/// The mirrors in use: the user's ordered list, or the defaults above.
static MIRRORS: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(default_mirrors()));
/// How GitHub release files pick a route: 0 = probe direct and mirrors (auto), 1 = direct only, 2 = mirrors only.
static MODE: AtomicU8 = AtomicU8::new(0);

pub fn default_mirrors() -> Vec<String> {
    GH_MIRRORS.iter().map(|m| (*m).to_string()).collect()
}

/// Apply the network settings. An empty mirror list falls back to the defaults.
pub fn configure(mirrors: &[String], mode: &str) {
    let mut clean: Vec<String> = mirrors.iter().map(|m| m.trim().to_string()).filter(|m| m.starts_with("https://") || m.starts_with("http://")).map(|m| if m.ends_with('/') { m } else { format!("{m}/") }).collect();
    if clean.is_empty() {
        clean = default_mirrors();
    }
    *MIRRORS.lock().unwrap_or_else(|e| e.into_inner()) = clean;
    MODE.store(match mode {
        "direct" => 1,
        "mirror" => 2,
        _ => 0,
    }, Ordering::Relaxed);
}

fn mirror_list() -> Vec<String> {
    MIRRORS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// A source line the download page can test: the direct address or one mirror, with speed.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MirrorTest {
    pub label: String,
    pub mirror: bool,
    pub url: String,
    pub ok: bool,
    pub ms: u64,
    pub kbps: u64,
}

/// Probe the direct address and every mirror in parallel for the settings page: latency and speed on a small range.
pub async fn test_sources(client: &reqwest::Client, mirrors: &[String], sample: &str) -> Vec<MirrorTest> {
    let mut jobs = Vec::new();
    jobs.push((format!("直连 github.com"), false, sample.to_string()));
    for m in mirrors {
        let base = if m.ends_with('/') { m.clone() } else { format!("{m}/") };
        let host = reqwest::Url::parse(&base).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_else(|| base.clone());
        jobs.push((host, true, format!("{base}{sample}")));
    }
    let mut set = tokio::task::JoinSet::new();
    for (i, (label, mirror, url)) in jobs.into_iter().enumerate() {
        let client = client.clone();
        set.spawn(async move {
            let started = Instant::now();
            let mut ok = false;
            let mut kbps = 0u64;
            let work = async {
                let resp = client.get(&url).header("Range", "bytes=0-524287").send().await.ok()?;
                let code = resp.status().as_u16();
                if code != 200 && code != 206 {
                    return None;
                }
                let html = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|t| t.to_ascii_lowercase().starts_with("text/html"));
                if html {
                    return None;
                }
                let bytes = resp.bytes().await.ok()?;
                (!bytes.is_empty()).then_some(bytes.len())
            };
            let got = tokio::time::timeout(Duration::from_secs(12), work).await.ok().flatten();
            let ms = started.elapsed().as_millis() as u64;
            if let Some(n) = got {
                ok = true;
                kbps = (n as u64 * 1000 / ms.max(1)) / 1024;
            }
            (i, MirrorTest { label, mirror, url, ok, ms, kbps })
        });
    }
    let mut list: Vec<(usize, MirrorTest)> = Vec::new();
    while let Some(done) = set.join_next().await {
        if let Ok(x) = done {
            list.push(x);
        }
    }
    list.sort_by_key(|(i, _)| *i);
    list.into_iter().map(|(_, v)| v).collect()
}
/// How long one source gets to send its throughput sample.
const PROBE_TIMEOUT: Duration = if cfg!(test) { Duration::from_millis(500) } else { Duration::from_secs(4) };
/// 256 KB is enough to tell a fast mirror from one that only answers quickly and then trickles.
const PROBE_BYTES: usize = 256 << 10;

/// A github.com release file: the kind of address mirrors can carry.
fn is_github_release(url: &str) -> bool {
    url.starts_with("https://github.com/") && url.contains("/releases/download/")
}

/// Mirror addresses for a GitHub release file, in the order the user set them (defaults when unset).
fn mirror_urls(url: &str) -> Vec<String> {
    if !is_github_release(url) {
        return Vec::new();
    }
    mirror_list().iter().map(|m| format!("{m}{url}")).collect()
}

/// Ask one address for up to 256 KB and measure the actual throughput in bytes per second.
/// Headers alone, or a mirror that answers and then stalls, do not count as fast.
async fn probe(client: &reqwest::Client, url: &str) -> Option<u64> {
    let started = Instant::now();
    let work = async {
        let resp = client.get(url).header("Range", format!("bytes=0-{}", PROBE_BYTES - 1)).send().await.ok()?;
        let code = resp.status().as_u16();
        if code != 200 && code != 206 {
            return None;
        }
        let html = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|t| t.to_ascii_lowercase().starts_with("text/html"));
        if html {
            return None;
        }
        let mut body = resp.bytes_stream();
        let mut got = 0usize;
        while got < PROBE_BYTES {
            let Some(chunk) = body.next().await else { break };
            let chunk = chunk.ok()?;
            if chunk.is_empty() {
                break;
            }
            got += chunk.len();
        }
        (got > 0).then_some(got)
    };
    let got = tokio::time::timeout(PROBE_TIMEOUT, work).await.ok()??;
    let ms = started.elapsed().as_millis().max(1) as u64;
    Some(got as u64 * 1000 / ms)
}

/// Sets the download speed cap (KB/s, 0 = no limit). Read at every chunk, so it works on running downloads too.
pub fn set_limit(kbps: u64) {
    LIMIT_KBPS.store(kbps, Ordering::Relaxed);
}

/// Holds a chunk back as long as the cap says: a chunk of N bytes takes N / limit seconds.
async fn pace(bytes: usize) {
    let kbps = LIMIT_KBPS.load(Ordering::Relaxed);
    if kbps > 0 && bytes > 0 {
        tokio::time::sleep(Duration::from_secs_f64(bytes as f64 / (kbps as f64 * 1024.0))).await;
    }
}
/// Files from this size on are fetched over several connections at once when the host takes range requests.
/// Smaller files fit through one connection in a moment, and their handshake is what takes the time.
/// GitHub release files from this size on use several connections at once.
const PARALLEL_FROM: u64 = 2 << 20;
/// How many connections at once, at most. Eight connections turn a 100 KB/s per-connection mirror into a usable speed.
const PARALLEL_PARTS: u64 = 8;
/// The smallest share worth a connection of its own.
const PART_LEAST: u64 = 512 << 10;

pub type Notify = Box<dyn Fn(&[Item]) + Send + Sync>;

pub struct Downloads {
    file: PathBuf,
    net: Arc<Net>,
    items: Mutex<Vec<Item>>,
    /// Held while a list is saved and shown, so an older one never replaces a newer one.
    order: Mutex<()>,
    signals: Mutex<HashMap<String, Arc<AtomicU8>>>,
    slots: Semaphore,
    notify: Notify,
}

/// The connection failed, so trying again may help. Anything else will fail the same way.
#[derive(Debug)]
struct Lost(String);
impl std::fmt::Display for Lost {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Lost {}

/// Word for word as in install.ts, which then downloads the file again.
pub const MOVED: &str = "The downloaded file was moved or deleted";

enum End {
    Done,
    Stopped(u8),
}

impl Downloads {
    pub fn new(file: PathBuf, net: Arc<Net>, notify: Notify) -> Result<Arc<Self>> {
        let mut items: Vec<Item> = fsx::read_json(&file)?;
        for i in &mut items {
            // Interrupted by the app closing: keep what arrived and let the user resume.
            if matches!(i.state, State::Active | State::Queued) {
                i.state = State::Paused;
            }
            if i.state == State::Paused {
                i.received = std::fs::metadata(part(&i.path)).map(|m| m.len()).unwrap_or(0);
            }
            if i.state == State::Done && !i.path.exists() {
                i.state = State::Failed;
                i.error = Some(MOVED.into());
                i.received = 0;
            }
        }
        Ok(Arc::new(Self { file, net, items: Mutex::new(items), order: Mutex::default(), signals: Mutex::default(), slots: Semaphore::new(2), notify }))
    }

    pub fn list(&self) -> Vec<Item> {
        self.items.lock().unwrap().clone()
    }
    pub fn get(&self, id: &str) -> Result<Item> {
        self.list().into_iter().find(|i| i.id == id).context("This download is no longer in the list")
    }

    fn edit(&self, id: &str, save: bool, f: impl FnOnce(&mut Item)) {
        let _in_order = self.order.lock().unwrap();
        let snapshot = {
            let mut items = self.items.lock().unwrap();
            if let Some(i) = items.iter_mut().find(|i| i.id == id) {
                f(i);
            }
            items.clone()
        };
        if save {
            // Losing the list is not worth failing a download over; the next change retries.
            let _ = fsx::write_json(&self.file, &snapshot);
        }
        (self.notify)(&snapshot);
    }

    /// Change one listed download and tell the window, used by the post-download verification.
    pub fn update(&self, id: &str, save: bool, f: impl FnOnce(&mut Item)) {
        self.edit(id, save, f);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add(self: &Arc<Self>, dir: &Path, info: ModInfo, version: Option<String>, file: String, url: String, size: u64, sha256: Option<String>) -> Result<String> {
        ensure!(fsx::safe_name(&file), "The file has an unsafe name: {file}");
        ensure!(url.starts_with("https://"), "Only secure downloads are allowed");
        std::fs::create_dir_all(dir).with_context(|| format!("Cannot use the download folder {}", dir.display()))?;
        // Found, named and added in one go: "Update all" adds several at the same moment, and two
        // with one id or one file would get mixed up.
        let mut items = self.items.lock().unwrap();
        if let Some(i) = items.iter().find(|i| i.url == url && i.sha256 == sha256).cloned() {
            drop(items);
            match i.state {
                State::Failed | State::Paused => self.start(&i.id),
                State::Done if !i.path.exists() => self.start(&i.id),
                _ => {}
            }
            return Ok(i.id);
        }
        let id = format!("{}-{}", chrono::Utc::now().timestamp_millis(), items.len());
        let path = free_name(dir, &file, &items);
        let item = Item {
            id: id.clone(), info, version, file, url, path, sha256, size, received: 0,
            state: State::Queued, error: None, speed: 0, etag: None, added: chrono::Utc::now().to_rfc3339(),
            actual_sha256: None, hash_check: None, scan: None, threat: None, virustotal: None,
        };
        items.insert(0, item);
        drop(items);
        self.start(&id);
        Ok(id)
    }

    /// Start, resume or retry.
    pub fn start(self: &Arc<Self>, id: &str) {
        let signal = Arc::new(AtomicU8::new(RUN));
        {
            let mut signals = self.signals.lock().unwrap();
            if signals.contains_key(id) {
                return; // already running or waiting
            }
            signals.insert(id.into(), signal.clone());
        }
        self.edit(id, true, |i| {
            i.state = State::Queued;
            i.received = std::fs::metadata(part(&i.path)).map(|m| m.len()).unwrap_or(0);
            i.error = None;
            i.actual_sha256 = None;
            i.hash_check = None;
            i.scan = None;
            i.threat = None;
            i.virustotal = None;
        });
        let (me, id) = (self.clone(), id.to_string());
        tokio::spawn(async move {
            let end = {
                // Paused or cancelled while waiting: give the place up at once.
                let slot = tokio::select! {
                    s = me.slots.acquire() => Some(s),
                    () = stopped(&signal) => None,
                };
                match slot {
                    Some(_held) => {
                        let size = || me.get(&id).ok().and_then(|i| std::fs::metadata(part(&i.path)).ok()).map_or(0, |m| m.len());
                        let (mut tries, mut had) = (0, size());
                        let mut end = me.transfer(&id, &signal).await;
                        while end.as_ref().is_err_and(|e| e.is::<Lost>()) {
                            // A large file over a weak line breaks off often. While more of it arrives, it goes on.
                            let has = size();
                            tries = if has >= had + PROGRESS { 0 } else { tries + 1 };
                            // The most so far: a server that starts over each time must not keep this going for ever.
                            had = had.max(has);
                            let Some(pause) = PAUSES.get(tries.max(1) - 1) else { break };
                            let pause = *pause;
                            tokio::select! {
                                () = tokio::time::sleep(Duration::from_secs(pause)) => {}
                                () = stopped(&signal) => {}
                            }
                            end = me.transfer(&id, &signal).await;
                        }
                        end
                    }
                    None => Ok(End::Stopped(signal.load(Ordering::SeqCst))),
                }
            };
            me.signals.lock().unwrap().remove(&id);
            match end {
                Ok(End::Done) => me.edit(&id, true, |i| i.state = State::Done),
                Ok(End::Stopped(CANCEL)) => me.forget(&id),
                Ok(End::Stopped(_)) => me.edit(&id, true, |i| i.state = State::Paused),
                Err(e) => {
                    let mut why = crate::fsx::explain(&e);
                    if why.ends_with("took too long to answer") {
                        let github = me.get(&id).is_ok_and(|i| is_github_release(&i.url));
                        why += if github { SLOW_GITHUB } else { SLOW };
                    }
                    if let Ok(i) = me.get(&id) {
                        me.say(&i, &format!("failed: {why}"));
                    }
                    me.edit(&id, true, |i| {
                        i.state = State::Failed;
                        i.error = Some(why);
                    });
                }
            }
        });
    }

    fn say(&self, i: &Item, what: &str) {
        crate::app::say(self.file.parent().unwrap_or(&self.file), &format!("Download {} ({}) {}: {what}", i.info.uid, i.info.source, i.file));
    }
    fn signal(&self, id: &str, what: u8) -> bool {
        let signals = self.signals.lock().unwrap();
        signals.get(id).inspect(|s| s.store(what, Ordering::SeqCst)).is_some()
    }
    pub fn pause(&self, id: &str) {
        self.signal(id, PAUSE);
    }
    /// Pause every active or waiting download. Keeps the half-received files for resuming.
    pub fn pause_all(&self) {
        let ids: Vec<String> = self.list().into_iter().filter(|i| matches!(i.state, State::Active | State::Queued)).map(|i| i.id).collect();
        for id in ids {
            self.pause(&id);
            self.edit(&id, true, |i| {
                if matches!(i.state, State::Active | State::Queued) {
                    i.state = State::Paused;
                    i.speed = 0;
                }
            });
        }
    }
    /// Start every paused download again.
    pub fn resume_all(self: &Arc<Self>) {
        let ids: Vec<String> = self.list().into_iter().filter(|i| i.state == State::Paused).map(|i| i.id).collect();
        for id in ids {
            self.start(&id);
        }
    }
    /// Stop and remove, including whatever was downloaded so far.
    pub fn cancel(&self, id: &str) {
        if !self.signal(id, CANCEL) {
            self.forget(id);
        }
    }
    fn forget(&self, id: &str) {
        if let Ok(i) = self.get(id) {
            let _ = std::fs::remove_file(part(&i.path));
            for n in 0..PARALLEL_PARTS {
                let _ = std::fs::remove_file(part_part(&i.path, n));
            }
        }
        self.items.lock().unwrap().retain(|i| i.id != id);
        self.edit(id, true, |_| {});
    }
    /// Take one entry off the list: cancel it when still running, optionally delete its file.
    pub fn remove(&self, id: &str, delete: bool) -> Result<()> {
        let i = self.get(id)?;
        if matches!(i.state, State::Active | State::Queued | State::Paused) {
            self.signal(id, CANCEL);
        }
        if delete {
            let _ = std::fs::remove_file(&i.path);
        }
        self.forget(id);
        Ok(())
    }

    /// Put a file the user downloaded by hand into the list as finished, so it can be installed
    /// from the Downloads page like any other download.
    pub fn track(&self, info: ModInfo, version: Option<String>, path: PathBuf) -> Result<String> {
        ensure!(path.is_file(), "The downloaded file is not there");
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut items = self.items.lock().unwrap();
        if let Some(i) = items.iter().find(|i| i.state == State::Done && i.path == path).cloned() {
            return Ok(i.id);
        }
        let id = format!("{}-{}", chrono::Utc::now().timestamp_millis(), items.len());
        let item = Item {
            id: id.clone(), info, version, file, url: format!("file://{}", path.display()), path,
            sha256: None, size, received: size, state: State::Done, error: None, speed: 0, etag: None,
            added: chrono::Utc::now().to_rfc3339(), actual_sha256: None, hash_check: None, scan: None, threat: None, virustotal: None,
        };
        items.insert(0, item);
        drop(items);
        let snapshot = self.list();
        let _ = fsx::write_json(&self.file, &snapshot);
        (self.notify)(&snapshot);
        Ok(id)
    }

    /// Take finished entries off the list. The files stay unless `delete` is set.
    pub fn clear_done(&self, delete: bool) {
        for i in self.list().iter().filter(|i| i.state == State::Done) {
            if delete {
                let _ = std::fs::remove_file(&i.path);
            }
            self.forget(&i.id);
        }
    }

    /// Pick the fastest source for a GitHub release file by real throughput: github.com itself or any
    /// working mirror. All candidates send their first 256 KB at the same time, so a mirror that answers
    /// quickly but trickles does not beat a steadier one. None for every other host (used as it is) and
    /// when nothing answered (left to the direct + API route).
    /// In mirror-only mode only mirrors are tried and an error is returned when none answers.
    async fn pick_source(&self, item: &Item) -> Result<Option<String>> {
        if !is_github_release(&item.url) {
            return Ok(None);
        }
        let mode = MODE.load(Ordering::Relaxed);
        if mode == 1 {
            return Ok(None);
        }
        let mirrors = mirror_urls(&item.url);
        let candidates: Vec<String> = if mode == 2 { mirrors.clone() } else { std::iter::once(item.url.clone()).chain(mirrors.iter().cloned()).collect() };
        let started = Instant::now();
        let mut set = tokio::task::JoinSet::new();
        for url in candidates {
            let client = self.net.client.clone();
            set.spawn(async move {
                let speed = probe(&client, &url).await;
                (url, speed)
            });
        }
        let mut best: Option<(String, u64)> = None;
        let collect = async {
            while let Some(done) = set.join_next().await {
                if let Ok((url, Some(speed))) = done {
                    if best.as_ref().is_none_or(|(_, s)| speed > *s) {
                        best = Some((url, speed));
                    }
                }
            }
        };
        // Give every candidate the same probe window; slower-than-deadline ones cannot win.
        let _ = tokio::time::timeout(PROBE_TIMEOUT + Duration::from_millis(400), collect).await;
        set.abort_all();
        if let Some((url, speed)) = best {
            let mirror = url != item.url;
            let at = reqwest::Url::parse(&url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
            let which = if mirror { format!("mirror {at}") } else { format!("direct {at}") };
            self.say(item, &format!("source picked in {} ms: {which} (~{} KB/s)", started.elapsed().as_millis(), speed / 1024));
            return Ok(Some(url));
        }
        if mode == 2 {
            anyhow::bail!("当前设为「仅用 GitHub 镜像」，但所有镜像都没有响应。换一个镜像，或在设置 → 下载与网络 里改回「自动」或「直连优先」。");
        }
        Ok(None)
    }

    async fn transfer(&self, id: &str, signal: &AtomicU8) -> Result<End> {
        let item = self.get(id)?;
        let tmp = part(&item.path);
        let picked = tokio::select! {
            p = self.pick_source(&item) => p?,
            () = stopped(signal) => return Ok(End::Stopped(signal.load(Ordering::SeqCst))),
        };
        let source = picked.unwrap_or_else(|| item.url.clone());
        let mirror = source != item.url;
        let host = reqwest::Url::parse(&source)?.host_str().unwrap_or_default().to_string();
        if let Some(why) = self.net.waiting(&host) {
            bail!(why);
        }
        let mut have = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
        // Without an ETag there is no telling whether the rest belongs to the same file.
        if item.etag.is_none() || (item.size > 0 && have >= item.size) {
            have = 0;
        }
        let resumed = |req: reqwest::RequestBuilder| match &item.etag {
            // A mirror may hand out its own tag, so resuming asks for the range without If-Range.
            Some(tag) if have > 0 && !mirror => req.header("Range", format!("bytes={have}-")).header("If-Range", tag),
            _ if have > 0 => req.header("Range", format!("bytes={have}-")),
            _ => req,
        };
        let ask = async {
            let e = match resumed(self.net.client.get(&source)).send().await {
                Ok(r) => return Ok(r),
                Err(e) => {
                    let at = if e.is_connect() && !mirror { crate::net::holder(&source).await } else { None };
                    Lost(friendly(at.as_deref().unwrap_or(&host), &e).to_string())
                }
            };
            if mirror {
                return Err(e);
            }
            let Some(req) = self.net.through_api(&item.url).await else { return Err(e) };
            self.say(&item, &format!("{e}, so it is asked for through GitHub's API"));
            resumed(req).send().await.ok().filter(|r| r.status().is_success()).ok_or(e)
        };
        self.edit(id, true, |i| i.state = State::Active);
        let resp = tokio::select! {
            r = ask => r?,
            () = stopped(signal) => return Ok(End::Stopped(signal.load(Ordering::SeqCst))),
        };
        // Hosts only: the full address can carry a token.
        let via = resp.url().host_str().filter(|h| *h != host).map(|h| format!(" -> {h}")).unwrap_or_default();
        let route = if mirror { "mirror" } else { "direct" };
        self.say(&item, &format!("{route} from {host}{via}, HTTP {}", resp.status().as_u16()));
        if self.net.limited(&resp) {
            bail!("{host} is limiting downloads right now. Try again later.");
        }
        if resp.status().is_server_error() {
            bail!(Lost(format!("{host} answered with error {}", resp.status().as_u16())));
        }
        ensure!(resp.status().is_success(), "{host} answered with error {}", resp.status().as_u16());
        let page = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|t| t.starts_with("text/html"));
        ensure!(!page, "{host} sent a web page instead of the file. Open the mod's page and download it there.");
        let resuming = resp.status().as_u16() == 206;
        if !resuming {
            have = 0;
        }
        let total = resp.content_length().map_or(item.size, |n| n + have);
        // Weak tags cannot be used to resume.
        let etag = resp.headers().get("etag").and_then(|v| v.to_str().ok()).filter(|t| !t.starts_with("W/")).map(str::to_owned);
        // Hosts that take range requests: a big file comes over several connections at once, because one
        // connection to a far away server is often held to a small part of the line.
        let rangeable = resp.headers().get("accept-ranges").and_then(|v| v.to_str().ok()).is_some_and(|v| v.eq_ignore_ascii_case("bytes"));
        self.edit(id, true, |i| {
            i.size = total;
            i.received = have;
            if !resuming {
                i.etag = etag.clone();
            }
        });
        let mut fetched = false;
        if !resuming && have == 0 && rangeable && total >= PARALLEL_FROM {
            let tag = if mirror { None } else { etag.as_deref() };
            match self.parts(id, &item, signal, &host, &source, total, tag).await? {
                Parts::Done => {
                    have = total;
                    fetched = true;
                }
                Parts::Stopped(what) => return Ok(End::Stopped(what)),
                // The host promised ranges and did not keep to them: one connection does the rest.
                Parts::Single => {}
            }
        }
        if !fetched {
            let mut file = tokio::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .append(resuming)
                .truncate(!resuming)
                .open(&tmp)
                .await
                .map_err(|e| if e.raw_os_error() == Some(5) { anyhow::anyhow!(fsx::HELD) } else { anyhow::Error::new(e).context(format!("Cannot write to {}", tmp.display())) })?;
            let mut stream = resp.bytes_stream();
            let (mut tick, mut mark) = (Instant::now(), have);
            loop {
                let next = tokio::select! {
                    n = stream.next() => n,
                    () = stopped(signal) => {
                        file.flush().await?;
                        return Ok(End::Stopped(signal.load(Ordering::SeqCst)));
                    }
                };
                let Some(chunk) = next else { break };
                let chunk = match chunk {
                    Ok(c) => c,
                    Err(e) => {
                        file.flush().await?; // keep it for a resume
                        bail!(Lost(friendly(&host, &e).to_string()));
                    }
                };
                file.write_all(&chunk).await.context("Cannot write the download. Is the disk full?")?;
                pace(chunk.len()).await;
                have += chunk.len() as u64;
                let dt = tick.elapsed();
                if dt >= Duration::from_millis(300) {
                    let speed = ((have - mark) as f64 / dt.as_secs_f64()) as u64;
                    (tick, mark) = (Instant::now(), have);
                    self.edit(id, false, |i| {
                        i.received = have;
                        i.speed = speed;
                    });
                }
            }
            file.sync_all().await?;
            drop(file);
        }
        if total > 0 && have != total {
            bail!(Lost(format!("The download ended early ({have} of {total} bytes). Retry to continue.")));
        }
        // Always keep the SHA-256 the file actually has: a published one is compared, otherwise it is shown for reference.
        let want = item.sha256.clone();
        let t = tmp.clone();
        let got = tokio::task::spawn_blocking(move || fsx::sha256_file(&t)).await??;
        if let Some(w) = &want {
            if !got.eq_ignore_ascii_case(w) {
                let _ = std::fs::remove_file(&tmp);
                self.edit(id, false, |i| i.received = 0);
                bail!("The file does not match its published SHA-256, so Palm deleted it. Retry, or tell the author if it keeps happening.");
            }
        }
        std::fs::rename(&tmp, &item.path).with_context(|| format!("Saving {}", item.path.display()))?;
        let hash_check = if want.is_some() { "match" } else { "unpublished" };
        self.edit(id, false, |i| {
            i.received = have;
            i.size = have;
            i.actual_sha256 = Some(got.clone());
            i.hash_check = Some(hash_check.into());
        });
        Ok(End::Done)
    }

    /// Fetch a big file over up to `PARALLEL_PARTS` connections at once, each asking for its own range of
    /// bytes. Parts already on disk are resumed from where they stopped, so a lost connection costs little.
    ///
    /// `Parts::Single` is the answer when the host ignores the ranges: nothing is kept then, and the
    /// caller fetches the file over one connection as before.
    async fn parts(&self, id: &str, item: &Item, signal: &AtomicU8, host: &str, source: &str, total: u64, etag: Option<&str>) -> Result<Parts> {
        let n = (total / PART_LEAST).clamp(1, PARALLEL_PARTS);
        let each = total.div_ceil(n);
        let mut slices: Vec<Slice> = Vec::new();
        for i in 0..n {
            let from = i * each;
            let to = ((i + 1) * each).min(total) - 1;
            let want = to - from + 1;
            let file = part_part(&item.path, i);
            let mut have = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
            if have > want {
                let _ = std::fs::remove_file(&file);
                have = 0;
            }
            slices.push(Slice { file, from, to, want, have });
        }
        self.say(item, &format!("{n} connections at once, {} MB each", each.div_ceil(1 << 20)));
        let got = AtomicU64::new(slices.iter().map(|s| s.have).sum());
        let mark = std::sync::Mutex::new((Instant::now(), got.load(Ordering::SeqCst)));
        let (got, mark) = (&got, &mark);
        // Each part keeps its own count; `got` says where the whole file is.
        let work: Vec<_> = slices.iter().map(|s| (s.file.clone(), s.from, s.to, s.want, s.have)).collect();
        let jobs = work.into_iter().map(|(file, from, to, want, have)| async move {
            self.one_part(id, signal, host, source, etag, &file, Slice { file: PathBuf::new(), from, to, want, have }, got, mark).await
        });
        let results: Vec<Result<(), PartErr>> = futures_util::stream::iter(jobs).buffered(n as usize).collect().await;
        let mut lost: Option<String> = None;
        for r in results {
            match r {
                Ok(()) => {}
                Err(PartErr::Stopped(what)) => return Ok(Parts::Stopped(what)),
                Err(PartErr::Single) => {
                    for s in &slices {
                        let _ = std::fs::remove_file(&s.file);
                    }
                    return Ok(Parts::Single);
                }
                Err(PartErr::Lost(why)) => lost = Some(why),
            }
        }
        if let Some(why) = lost {
            bail!(Lost(why));
        }
        // Put the parts together in order, then the caller checks the checksum and renames as usual.
        let tmp = part(&item.path);
        let joined = async {
            let mut out = tokio::fs::File::create(&tmp).await?;
            for s in &slices {
                let mut f = tokio::fs::File::open(&s.file).await?;
                tokio::io::copy(&mut f, &mut out).await?;
            }
            out.flush().await?;
            out.sync_all().await?;
            Ok::<(), std::io::Error>(())
        };
        joined.await.with_context(|| format!("Cannot write to {}", tmp.display()))?;
        for s in &slices {
            let _ = std::fs::remove_file(&s.file);
        }
        self.edit(id, true, |i| {
            i.received = total;
            i.size = total;
            i.speed = 0;
        });
        Ok(Parts::Done)
    }

    /// One range of a file, asked for again from where it stopped when the connection is lost.
    #[allow(clippy::too_many_arguments)]
    async fn one_part(&self, id: &str, signal: &AtomicU8, host: &str, source: &str, etag: Option<&str>, file: &Path, mut s: Slice, got: &AtomicU64, mark: &std::sync::Mutex<(Instant, u64)>) -> Result<(), PartErr> {
        let mut tries = 0u32;
        loop {
            if signal.load(Ordering::SeqCst) != RUN {
                return Err(PartErr::Stopped(signal.load(Ordering::SeqCst)));
            }
            let mut req = self.net.client.get(source).header("Range", format!("bytes={}-{}", s.from + s.have, s.to));
            if let Some(tag) = etag {
                req = req.header("If-Range", tag);
            }
            let step = async {
                let resp = req.send().await.map_err(|e| PartErr::Lost(friendly(host, &e).to_string()))?;
                match resp.status().as_u16() {
                    // The host promised ranges and now sends the whole file: one connection takes over.
                    200 => return Err(PartErr::Single),
                    206 => {}
                    other => return Err(PartErr::Lost(format!("{host} answered with error {other}"))),
                }
                let mut f = tokio::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(file)
                    .await
                    .map_err(|e| PartErr::Lost(format!("Cannot write to {}: {e}", file.display())))?;
                let mut stream = resp.bytes_stream();
                while s.have < s.want {
                    let next = tokio::select! {
                        n = stream.next() => n,
                        () = stopped(signal) => {
                            let _ = f.flush().await;
                            return Err(PartErr::Stopped(signal.load(Ordering::SeqCst)));
                        }
                    };
                    let Some(chunk) = next else { break };
                    let chunk = chunk.map_err(|e| PartErr::Lost(friendly(host, &e).to_string()))?;
                    let take = (s.want - s.have).min(chunk.len() as u64) as usize;
                    f.write_all(&chunk[..take]).await.map_err(|e| PartErr::Lost(format!("Cannot write the download. Is the disk full? {e}")))?;
                    pace(take).await;
                    s.have += take as u64;
                    let now = got.fetch_add(take as u64, Ordering::SeqCst) + take as u64;
                    let mut m = mark.lock().unwrap();
                    let dt = m.0.elapsed();
                    if dt >= Duration::from_millis(400) {
                        let speed = ((now.saturating_sub(m.1)) as f64 / dt.as_secs_f64()) as u64;
                        *m = (Instant::now(), now);
                        drop(m);
                        self.edit(id, false, |i| {
                            i.received = now;
                            i.speed = speed;
                        });
                    }
                }
                let _ = f.flush().await;
                if s.have < s.want {
                    return Err(PartErr::Lost(format!("The download ended early ({have} of {want} bytes). Retry to continue.", have = s.have, want = s.want)));
                }
                Ok(())
            };
            match step.await {
                Ok(()) => return Ok(()),
                Err(PartErr::Lost(why)) => {
                    // A part that keeps losing its connection is given up after a few tries; the whole file is
                    // tried again by the caller, and what arrived stays on disk for the next round.
                    tries += 1;
                    if tries >= 4 {
                        return Err(PartErr::Lost(why));
                    }
                    let pause = *PAUSES.get(tries as usize - 1).unwrap_or(&PAUSES[PAUSES.len() - 1]);
                    tokio::select! {
                        () = tokio::time::sleep(Duration::from_secs(pause)) => {}
                        () = stopped(signal) => return Err(PartErr::Stopped(signal.load(Ordering::SeqCst))),
                    }
                }
                Err(other) => return Err(other),
            }
        }
    }
}

/// One connection's share of a file fetched in parts.
struct Slice {
    file: PathBuf,
    /// First byte of the whole file this part covers, last byte (both included), and how many bytes it holds.
    from: u64,
    to: u64,
    want: u64,
    /// How many of its bytes are on disk already.
    have: u64,
}

/// Where the parallel download ended.
enum Parts {
    Done,
    Stopped(u8),
    /// The host did not keep to the ranges it promised.
    Single,
}

/// Why one part stopped.
enum PartErr {
    /// The connection broke; asking again from where it stopped may help.
    Lost(String),
    /// Paused or cancelled.
    Stopped(u8),
    /// The host ignored the range: the whole file is fetched over one connection instead.
    Single,
}

/// Where one part of a file fetched in parts is kept while it is on its way.
fn part_part(path: &Path, i: u64) -> PathBuf {
    PathBuf::from(format!("{}.p{i}", part(path).display()))
}
async fn stopped(signal: &AtomicU8) {
    while signal.load(Ordering::SeqCst) == RUN {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn part(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.part", path.display()))
}

/// `name.zip`, or `name (2).zip` when that is taken on disk or in the queue.
pub fn free_name(dir: &Path, file: &str, items: &[Item]) -> PathBuf {
    let (stem, ext) = file.rsplit_once('.').map_or((file, String::new()), |(s, e)| (s, format!(".{e}")));
    (1..)
        .map(|n| dir.join(if n == 1 { file.to_string() } else { format!("{stem} ({n}){ext}") }))
        .find(|p| !p.exists() && !items.iter().any(|i| i.path == *p))
        .expect("unbounded")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracked_hand_downloads_can_be_removed_with_or_without_their_file() {
        let t = tempfile::tempdir().unwrap();
        let net = Net::new(t.path().join("cache"), None).unwrap();
        let all = Downloads::new(t.path().join("downloads.json"), Arc::new(net), Box::new(|_| {})).unwrap();
        let file = t.path().join("by-hand.zip");
        std::fs::write(&file, b"PK fake zip").unwrap();
        let id = all.track(ModInfo::default(), Some("1.0".into()), file.clone()).unwrap();
        let got = all.get(&id).unwrap();
        assert_eq!((got.state, got.size, got.received), (State::Done, 11, 11));
        assert!(got.url.starts_with("file://"));
        // The same file is not listed twice.
        assert_eq!(all.track(ModInfo::default(), Some("1.0".into()), file.clone()).unwrap(), id);
        // Clearing the record keeps the file.
        all.remove(&id, false).unwrap();
        assert!(all.list().is_empty());
        assert!(file.is_file());
        // Deleting removes the file too.
        let id = all.track(ModInfo::default(), Some("1.0".into()), file.clone()).unwrap();
        all.remove(&id, true).unwrap();
        assert!(all.list().is_empty());
        assert!(!file.exists());
    }

    #[test]
    fn names_never_collide() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("a.zip"), "").unwrap();
        assert_eq!(free_name(t.path(), "a.zip", &[]), t.path().join("a (2).zip"));
        assert_eq!(free_name(t.path(), "b.zip", &[]), t.path().join("b.zip"));
    }

    #[test]
    fn only_github_release_files_get_mirrors() {
        let release = "https://github.com/someone/mod/releases/download/v1.2/mod.zip";
        let mirrors = mirror_urls(release);
        assert_eq!(mirrors.len(), GH_MIRRORS.len());
        assert!(mirrors.iter().all(|m| m.ends_with(release) && m.starts_with("https://")));
        assert!(mirrors.iter().all(|m| !m.starts_with("https://github.com/")));
        assert!(mirror_urls("https://github.com/someone/mod/archive/refs/heads/main.zip").is_empty());
        assert!(mirror_urls("https://example.org/mod.zip").is_empty());
        assert!(mirror_urls("https://github.com.evil.example/mod/releases/download/v1/mod.zip").is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_release_file_comes_through_the_api_when_github_does_not_answer() {
        use crate::net::tests::{ok, stand_in};
        let t = tempfile::tempdir().unwrap();
        let url = "https://127.0.0.1:1/ann/mod/releases/download/v1/mod.zip";
        let release = |api: &str| ok(&format!(r#"{{"assets":[{{"browser_download_url":"https://127.0.0.1:1/other","url":"http://{api}/no"}},{{"browser_download_url":"{url}","url":"http://{api}/file"}}]}}"#));
        // The file is on a stand-in of its own, as its address must be known before the release names it.
        let (files, asked) = stand_in(vec![ok("the mod")]);
        let (api, looked) = stand_in(vec![release(&files)]);
        let net = Net::new(t.path().join("cache"), None).unwrap().pointed("https://127.0.0.1:1", &format!("http://{api}"));
        let all = Downloads::new(t.path().join("downloads.json"), Arc::new(net), Box::new(|_| {})).unwrap();
        let id = all.add(t.path(), ModInfo::default(), None, "mod.zip".into(), url.into(), 0, Some(hex::encode(<sha2::Sha256 as sha2::Digest>::digest("the mod")))).unwrap();
        for _ in 0..200 {
            if !matches!(all.get(&id).unwrap().state, State::Queued | State::Active) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let got = all.get(&id).unwrap();
        assert_eq!((got.state, got.error), (State::Done, None));
        assert_eq!(std::fs::read_to_string(got.path).unwrap(), "the mod");
        assert!(looked.recv().unwrap().starts_with("get /repos/ann/mod/releases/tags/v1 "));
        assert!(asked.recv().unwrap().contains("accept: application/octet-stream"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_windows_will_not_let_palm_write_is_explained() {
        use crate::net::tests::{ok, stand_in};
        let t = tempfile::tempdir().unwrap();
        let (host, _asked) = stand_in(vec![ok("the mod")]);
        let net = Net::new(t.path().join("cache"), None).unwrap();
        let all = Downloads::new(t.path().join("downloads.json"), Arc::new(net), Box::new(|_| {})).unwrap();
        // A folder in its place is refused with the same "Access is denied" as a blocked file.
        std::fs::create_dir(t.path().join("mod.zip.part")).unwrap();
        all.items.lock().unwrap().push(Item {
            id: "1".into(), info: ModInfo::default(), version: None, file: "mod.zip".into(), url: format!("http://{host}/mod.zip"), path: t.path().join("mod.zip"),
            sha256: None, size: 0, received: 0, state: State::Queued, error: None, speed: 0, etag: None, added: String::new(),
            actual_sha256: None, hash_check: None, scan: None, threat: None, virustotal: None,
        });
        all.start("1");
        for _ in 0..200 {
            if !matches!(all.get("1").unwrap().state, State::Queued | State::Active) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(all.get("1").unwrap().error.as_deref(), Some(fsx::HELD));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_line_that_keeps_breaking_still_gets_the_whole_file() {
        use crate::net::tests::stand_in;
        let run = async |replies: Vec<String>| {
            let t = tempfile::tempdir().unwrap();
            let (host, asked) = stand_in(replies);
            let net = Net::new(t.path().join("cache"), None).unwrap();
            let all = Downloads::new(t.path().join("downloads.json"), Arc::new(net), Box::new(|_| {})).unwrap();
            // Put in the list by hand: only a secure address may be added.
            let id = "1".to_string();
            all.items.lock().unwrap().push(Item {
                id: id.clone(), info: ModInfo::default(), version: None, file: "mod.zip".into(), url: format!("http://{host}/mod.zip"), path: t.path().join("mod.zip"),
                sha256: None, size: 0, received: 0, state: State::Queued, error: None, speed: 0, etag: None, added: String::new(),
            actual_sha256: None, hash_check: None, scan: None, threat: None, virustotal: None,
            });
            all.start(&id);
            for _ in 0..200 {
                if !matches!(all.get(&id).unwrap().state, State::Queued | State::Active) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let got = all.get(&id).unwrap();
            (got.state, std::fs::read_to_string(got.path).unwrap_or_default(), asked.try_iter().count())
        };
        // Each answer promises the rest and breaks off after one letter.
        let rest = |n: usize, status: &str, sent: &str| format!("HTTP/1.1 {status}\r\nETag: \"a\"\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n{sent}");
        let mut replies = vec![rest(6, "200 OK", "p")];
        replies.extend(["a", "l", "m", "e"].iter().enumerate().map(|(i, c)| rest(5 - i, "206 Partial Content", c)));
        replies.push(rest(1, "206 Partial Content", "r"));
        assert_eq!(run(replies).await, (State::Done, "palmer".into(), 6));
        // A server that starts over each time gets nowhere, so Palm gives up.
        let (state, _, asked) = run((0..9).map(|_| rest(6, "200 OK", "pa")).collect()).await;
        assert!(state == State::Failed && asked < 9, "{asked} tries");
    }

    #[tokio::test]
    #[ignore = "gets a small file from the real GitHub"]
    async fn the_real_api_gives_the_same_file() {
        let t = tempfile::tempdir().unwrap();
        let net = Net::new(t.path().join("cache"), None).unwrap();
        let url = "https://github.com/c4k3ss/GTA-VI-Spotify-Radio/releases/download/v0.3.4/SHA256SUMS.txt";
        let direct = net.client.get(url).send().await.unwrap().text().await.unwrap();
        let r = net.through_api(url).await.unwrap().send().await.unwrap();
        assert!(r.status().is_success() && r.url().host_str() != Some("github.com"), "{}", r.url());
        assert_eq!(r.text().await.unwrap(), direct);
    }

    /// A small server of its own that sends a byte array and, when `ranges` is set, honours `Range: bytes=a-b`.
    fn file_server(body: Vec<u8>, ranges: bool) -> String {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = format!("127.0.0.1:{}", l.local_addr().unwrap().port());
        let body = Arc::new(body);
        std::thread::spawn(move || {
            for conn in l.incoming() {
                let Ok(mut c) = conn else { break };
                let body = body.clone();
                std::thread::spawn(move || {
                    let mut got = vec![];
                    let mut buf = [0; 4096];
                    while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                        match c.read(&mut buf) {
                            Ok(0) | Err(_) => return,
                            Ok(n) => got.extend_from_slice(&buf[..n]),
                        }
                    }
                    let head = String::from_utf8_lossy(&got).to_lowercase();
                    let asked = head.lines().find_map(|l| l.strip_prefix("range: bytes=").map(|r| r.trim().to_string()));
                    let (a, b, partial) = match (asked, ranges) {
                        (Some(r), true) => {
                            let (a, b) = r.split_once('-').unwrap_or(("", ""));
                            let a = a.parse::<usize>().unwrap_or(0);
                            let b = b.parse::<usize>().ok().map_or(body.len() - 1, |b| b.min(body.len() - 1));
                            (a, b, true)
                        }
                        _ => (0, body.len() - 1, false),
                    };
                    let part = &body[a..=b];
                    let ok = if partial { "206 Partial Content" } else { "200 OK" };
                    let mut head = format!("HTTP/1.1 {ok}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"x\"\r\nConnection: close\r\n", part.len());
                    if partial {
                        head.push_str(&format!("Content-Range: bytes {a}-{b}/{}\r\n", body.len()));
                    }
                    head.push_str("\r\n");
                    let _ = c.write_all(head.as_bytes());
                    let _ = c.write_all(part);
                });
            }
        });
        addr
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_big_file_comes_over_several_connections_and_is_put_together_in_order() {
        let body: Vec<u8> = (0..5_000_000usize).map(|i| (i % 251) as u8).collect();
        let addr = file_server(body.clone(), true);
        let t = tempfile::tempdir().unwrap();
        let net = Net::new(t.path().join("cache"), None).unwrap();
        let all = Downloads::new(t.path().join("downloads.json"), Arc::new(net), Box::new(|_| {})).unwrap();
        let sha = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&body));
        all.items.lock().unwrap().push(Item {
            id: "1".into(), info: ModInfo::default(), version: None, file: "mod.zip".into(), url: format!("http://{addr}/mod.zip"), path: t.path().join("mod.zip"),
            sha256: Some(sha), size: 0, received: 0, state: State::Queued, error: None, speed: 0, etag: None, added: String::new(),
            actual_sha256: None, hash_check: None, scan: None, threat: None, virustotal: None,
        });
        all.start("1");
        for _ in 0..400 {
            if !matches!(all.get("1").unwrap().state, State::Queued | State::Active) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let got = all.get("1").unwrap();
        assert_eq!((got.state, got.error.clone()), (State::Done, None));
        assert_eq!(std::fs::read(&got.path).unwrap(), body, "the parts are in order");
        // No part files stay behind.
        let left: Vec<_> = std::fs::read_dir(t.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n.contains(".part")).collect();
        assert!(left.is_empty(), "{left:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_host_that_promises_ranges_but_sends_whole_files_still_gets_through() {
        let body: Vec<u8> = (0..4_500_000usize).map(|i| (i % 241) as u8).collect();
        let addr = file_server(body.clone(), false);
        let t = tempfile::tempdir().unwrap();
        let net = Net::new(t.path().join("cache"), None).unwrap();
        let all = Downloads::new(t.path().join("downloads.json"), Arc::new(net), Box::new(|_| {})).unwrap();
        all.items.lock().unwrap().push(Item {
            id: "1".into(), info: ModInfo::default(), version: None, file: "mod.zip".into(), url: format!("http://{addr}/mod.zip"), path: t.path().join("mod.zip"),
            sha256: None, size: 0, received: 0, state: State::Queued, error: None, speed: 0, etag: None, added: String::new(),
            actual_sha256: None, hash_check: None, scan: None, threat: None, virustotal: None,
        });
        all.start("1");
        for _ in 0..400 {
            if !matches!(all.get("1").unwrap().state, State::Queued | State::Active) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let got = all.get("1").unwrap();
        assert_eq!((got.state, got.error.clone()), (State::Done, None));
        assert_eq!(std::fs::read(&got.path).unwrap(), body);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn downloads_added_at_the_same_moment_stay_apart() {
        let t = tempfile::tempdir().unwrap();
        let net = Arc::new(Net::new(t.path().join("cache"), None).unwrap());
        let all = Downloads::new(t.path().join("downloads.json"), net, Box::new(|_| {})).unwrap();
        let rt = tokio::runtime::Handle::current();
        let go = std::sync::Barrier::new(8);
        std::thread::scope(|s| {
            for n in 0..8 {
                let (all, rt, go, dir) = (&all, &rt, &go, t.path());
                s.spawn(move || {
                    let _in = rt.enter();
                    go.wait();
                    // Nothing answers there; only the list matters.
                    all.add(dir, ModInfo::default(), None, "mod.zip".into(), format!("https://127.0.0.1:1/{n}"), 0, None).unwrap();
                });
            }
        });
        let list = all.list();
        let ids: std::collections::HashSet<_> = list.iter().map(|i| &i.id).collect();
        let paths: std::collections::HashSet<_> = list.iter().map(|i| &i.path).collect();
        assert_eq!((list.len(), ids.len(), paths.len()), (8, 8, 8));
    }
}
