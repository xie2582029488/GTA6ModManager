//! Live machine translation of what mod authors write, with several free web translators tried
//! one after another until one answers: Bing, Caiyun, Youdao, MyMemory and Google, plus free
//! Chinese services (Sogou, Alibaba, Iciba, Iflyrec, Baidu with a free key) and Reverso,
//! iTranslate and Lingvanex.
//!
//! Text is cut into pieces small enough for the translators, and the pieces a translator would
//! spoil — code blocks, inline code, links, HTML tags — are hidden behind plain tokens and put
//! back afterwards. Results are kept in memory and in `translations.kept`, so a page read twice
//! is not sent twice.

use std::{
    collections::HashMap,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use aes::{
    Aes128,
    cipher::{Array, BlockCipherDecrypt, BlockCipherEncrypt, KeyInit},
};
use anyhow::{Context, Result, bail, ensure};
use base64::Engine as _;
use futures_util::{StreamExt, TryStreamExt};
use md5::{Digest as Md5Digest, Md5};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::net::{Net, unix};

/// A browser's name: the translators refuse a program's own.
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
/// How many characters one piece sent to a translator may hold.
const PIECE: usize = 1200;
/// How many pieces go to the translators at the same time. A long readme is mostly short paragraphs,
/// each its own piece: sending several side by side is what makes it quick.
const BOTH: usize = 8;
/// The translators, in the order they are tried when nothing is known about their speed yet.
const ENGINES: usize = 14;
const NAMES: [&str; ENGINES] = ["Bing", "Bing 全球", "彩云小译", "有道", "MyMemory", "Google", "搜狗翻译", "百度翻译", "阿里翻译", "金山爱词霸", "讯飞翻译", "Reverso", "iTranslate", "Lingvanex"];
const IDS: [&str; ENGINES] = ["bing", "bing_global", "caiyun", "youdao", "mymemory", "google", "sogou", "baidu", "alibaba", "iciba", "iflyrec", "reverso", "itranslate", "lingvanex"];

/// Baidu's official free translation API needs an AppID and key from fanyi-api.baidu.com; the user
/// enters them in Settings → Translation centre. Empty until configured.
static BAIDU: LazyLock<Mutex<(String, String)>> = LazyLock::new(|| Mutex::new((String::new(), String::new())));
/// Baidu's free quota allows about one request a second, so calls wait their turn.
static BAIDU_GATE: LazyLock<tokio::sync::Mutex<Option<Instant>>> = LazyLock::new(|| tokio::sync::Mutex::new(None));

/// Apply the Baidu AppID and key from the saved settings.
pub fn configure_baidu(app_id: &str, key: &str) {
    *BAIDU.lock().unwrap_or_else(|e| e.into_inner()) = (app_id.trim().to_string(), key.trim().to_string());
    // Let auto mode try it again now that it may be configured.
    if let Some(i) = IDS.iter().position(|x| *x == "baidu") {
        SPEED[i].store(0, Ordering::Relaxed);
    }
}

fn baidu_ready() -> bool {
    let g = BAIDU.lock().unwrap_or_else(|e| e.into_inner());
    !g.0.is_empty() && !g.1.is_empty()
}
/// How long each translator took to answer its last request, in milliseconds. 0: not measured yet;
/// `FAILED`: it did not answer. Auto mode picks the fastest that answered.
static SPEED: [AtomicU64; ENGINES] = [const { AtomicU64::new(0) }; ENGINES];
/// A translator that did not answer is ranked after all that did.
const FAILED: u64 = 60_000;
/// Assumed speed of a translator not measured yet, so a fast measured one goes before it.
const UNSEEN: u64 = 3000;

/// The engine with this id, or `None` for auto and unknown ids.
fn engine_index(id: &str) -> Option<usize> {
    if id == "auto" || id.is_empty() {
        return None;
    }
    IDS.iter().position(|x| x == &id)
}

/// In what order to ask the translators for one piece: the chosen engine first when the user picked
/// one, then the rest — in auto mode the quickest that answered first.
fn try_order(chosen: Option<usize>) -> Vec<usize> {
    let mut rest: Vec<usize> = (0..ENGINES).collect();
    rest.sort_by_key(|&i| match SPEED[i].load(Ordering::Relaxed) {
        0 => UNSEEN,
        l => l,
    });
    if let Some(c) = chosen {
        rest.retain(|&i| i != c);
        rest.insert(0, c);
    } else {
        // A translator that just answered goes first while nobody has been timed yet.
        let last = PREFERRED.load(Ordering::Relaxed) % ENGINES;
        if SPEED[last].load(Ordering::Relaxed) == 0 {
            rest.retain(|&i| i != last);
            rest.insert(0, last);
        }
    }
    rest
}

/// Not answering because the input is too long or shaped wrong says nothing about its speed.
fn slow_blame(e: &anyhow::Error) -> bool {
    let m = format!("{e:#}");
    !(m.contains("Too long") || m.contains("joins lines") || m.contains("set up for Chinese") || m.contains("only takes English") || m.contains("needs a free Baidu"))
}
/// How long a Bing page's token is used before a fresh one is fetched.
const SESSION_FOR: u64 = 40 * 60;
/// Where finished translations are kept on disk (beside the other caches).
const STORE: &str = "translations";

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Translation {
    pub text: String,
    pub engine: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct Saved {
    engine: String,
    text: String,
    /// The source text and target language, added so the translation centre can show and edit them.
    #[serde(default)]
    from: String,
    #[serde(default)]
    to: String,
}

/// One row of the translation centre.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TranslationEntry {
    pub key: String,
    pub from: String,
    pub to: String,
    pub text: String,
    pub engine: String,
}

/// A term the user wants translated one fixed way everywhere.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Glossary {
    pub from: String,
    pub to: String,
}

/// Translations already made, by `sha256(to, text)`. `None` until the first use.
static CACHE: LazyLock<Mutex<Option<HashMap<String, Saved>>>> = LazyLock::new(|| Mutex::new(None));
static LOADED: AtomicBool = AtomicBool::new(false);
/// Hand-corrected translations, by the same key. These win over machine answers.
static OVERRIDES: LazyLock<Mutex<Option<HashMap<String, Saved>>>> = LazyLock::new(|| Mutex::new(None));
static OVERRIDES_LOADED: AtomicBool = AtomicBool::new(false);
/// Fixed terms (人名、车型、枪名、启动器名…).
static GLOSSARY: LazyLock<Mutex<Option<Vec<Glossary>>>> = LazyLock::new(|| Mutex::new(None));
static GLOSSARY_LOADED: AtomicBool = AtomicBool::new(false);

fn load(net: &Net, slot: &mut Option<HashMap<String, Saved>>) {
    if slot.is_none() && !LOADED.swap(true, Ordering::SeqCst) {
        let saved: HashMap<String, Saved> = net.recall(STORE);
        *slot = Some(saved);
    }
    if slot.is_none() {
        *slot = Some(HashMap::new());
    }
}

fn load_overrides(net: &Net, slot: &mut Option<HashMap<String, Saved>>) {
    if slot.is_none() && !OVERRIDES_LOADED.swap(true, Ordering::SeqCst) {
        let saved: HashMap<String, Saved> = net.recall("translation_overrides");
        *slot = Some(saved);
    }
    if slot.is_none() {
        *slot = Some(HashMap::new());
    }
}

fn key(to: &str, text: &str) -> String {
    hex::encode(Sha256::digest(format!("{to}\0{text}").as_bytes()))
}

fn hit(net: &Net, k: &str) -> Option<Translation> {
    {
        let mut over = OVERRIDES.lock().unwrap();
        load_overrides(net, &mut over);
        if let Some(s) = over.as_ref().and_then(|m| m.get(k)) {
            return Some(Translation { text: s.text.clone(), engine: "manual".into() });
        }
    }
    let mut guard = CACHE.lock().unwrap();
    load(net, &mut guard);
    guard.as_ref().and_then(|m| m.get(k)).map(|s| Translation { text: s.text.clone(), engine: s.engine.clone() })
}

fn remember(net: &Net, k: &str, from: &str, to: &str, t: &Translation) {
    let mut guard = CACHE.lock().unwrap();
    load(net, &mut guard);
    let Some(map) = guard.as_mut() else { return };
    map.insert(k.to_string(), Saved { engine: t.engine.clone(), text: t.text.clone(), from: from.to_string(), to: to.to_string() });
    let _ = net.keep(STORE, &*map);
}

/// The user's glossary, loaded once from disk.
pub fn glossary(net: &Net) -> Vec<Glossary> {
    let mut slot = GLOSSARY.lock().unwrap();
    if slot.is_none() && !GLOSSARY_LOADED.swap(true, Ordering::SeqCst) {
        *slot = Some(net.recall("glossary"));
    }
    slot.clone().unwrap_or_default()
}

pub fn set_glossary(net: &Net, list: Vec<Glossary>) -> Result<()> {
    let clean: Vec<Glossary> = list.into_iter().map(|g| Glossary { from: g.from.trim().to_string(), to: g.to.trim().to_string() }).filter(|g| !g.from.is_empty() && !g.to.is_empty()).collect();
    net.keep("glossary", &clean)?;
    *GLOSSARY.lock().unwrap() = Some(clean);
    Ok(())
}

/// Replace every glossary term in a translated text, whole words for Latin names.
pub fn apply_glossary(text: &str, list: &[Glossary]) -> String {
    let mut out = text.to_string();
    for g in list {
        let from = g.from.trim();
        if from.is_empty() || g.to.trim().is_empty() || from == g.to.trim() {
            continue;
        }
        let mut pat = regex::escape(from);
        if from.chars().next().is_some_and(|c| c.is_alphanumeric()) {
            pat = format!(r"\b{pat}");
        }
        if from.chars().last().is_some_and(|c| c.is_alphanumeric()) {
            pat = format!(r"{pat}\b");
        }
        if let Ok(re) = regex::RegexBuilder::new(&pat).case_insensitive(true).build() {
            out = re.replace_all(&out, g.to.trim()).into_owned();
        }
    }
    out
}

fn exact_glossary(list: &[Glossary], text: &str) -> Option<String> {
    let want = text.trim();
    list.iter().find(|g| !g.from.is_empty() && g.from.trim().eq_ignore_ascii_case(want)).map(|g| g.to.trim().to_string())
}

/// Translate `text` into Chinese, from the cache when it was translated before. A hand-corrected
/// translation or an exact glossary term wins; glossary terms also replace inside machine results.
pub async fn or_translate(net: &Net, text: &str, to: &str, engine: Option<&str>) -> Result<Translation> {
    let k = key(to, text);
    if let Some(done) = hit(net, &k) {
        return Ok(done);
    }
    let terms = glossary(net);
    if let Some(exact) = exact_glossary(&terms, text) {
        let out = Translation { text: exact, engine: "glossary".into() };
        remember(net, &k, text, to, &out);
        return Ok(out);
    }
    let mut out = translate(&net.client, text, to, engine).await?;
    if !terms.is_empty() {
        out.text = apply_glossary(&out.text, &terms);
    }
    remember(net, &k, text, to, &out);
    Ok(out)
}

/// Short texts, several at a time, in the order given; `None` for one every translator refused.
pub async fn or_translate_many(net: &Net, texts: &[String], to: &str, engine: Option<&str>) -> Vec<Option<Translation>> {
    let texts: Vec<String> = texts.iter().take(64).cloned().collect();
    let terms = glossary(net);
    let jobs = texts.into_iter().map(move |t| {
        let terms = terms.clone();
        async move {
            if t.trim().is_empty() {
                return None;
            }
            let k = key(to, &t);
            if let Some(done) = hit(net, &k) {
                return Some(done);
            }
            if let Some(exact) = exact_glossary(&terms, &t) {
                let out = Translation { text: exact, engine: "glossary".into() };
                remember(net, &k, &t, to, &out);
                return Some(out);
            }
            match translate(&net.client, &t, to, engine).await {
                Ok(mut res) => {
                    if !terms.is_empty() {
                        res.text = apply_glossary(&res.text, &terms);
                    }
                    remember(net, &k, &t, to, &res);
                    Some(res)
                }
                Err(_) => None,
            }
        }
    });
    futures_util::stream::iter(jobs).buffered(BOTH).collect().await
}

/// Every remembered translation that knows its source text, merged with hand corrections (which win).
pub fn entries(net: &Net) -> Vec<TranslationEntry> {
    let mut map: HashMap<String, Saved> = {
        let mut guard = CACHE.lock().unwrap();
        load(net, &mut guard);
        guard.clone().unwrap_or_default()
    };
    {
        let mut over = OVERRIDES.lock().unwrap();
        load_overrides(net, &mut over);
        for (k, v) in over.clone().unwrap_or_default() {
            map.insert(k, Saved { engine: "manual".into(), ..v });
        }
    }
    let mut out: Vec<TranslationEntry> = map
        .into_iter()
        .filter(|(_, s)| !s.from.trim().is_empty())
        .map(|(k, s)| TranslationEntry { key: k, from: s.from, to: if s.to.is_empty() { "zh".into() } else { s.to }, text: s.text, engine: s.engine })
        .collect();
    out.sort_by(|a, b| a.from.to_lowercase().cmp(&b.from.to_lowercase()));
    out
}

/// Save a hand-corrected translation; it is used from now on instead of the machine answer.
pub fn set_override(net: &Net, from: &str, to: &str, text: &str) -> Result<()> {
    ensure!(!from.trim().is_empty() && !text.trim().is_empty(), "原文和译文都不能为空");
    let to = if to.trim().is_empty() { "zh" } else { to.trim() };
    let k = key(to, from);
    let mut slot = OVERRIDES.lock().unwrap();
    load_overrides(net, &mut slot);
    let map = slot.as_mut().unwrap();
    map.insert(k.clone(), Saved { engine: "manual".into(), text: text.trim().to_string(), from: from.to_string(), to: to.to_string() });
    net.keep("translation_overrides", &*map)?;
    Ok(())
}

/// Remove a hand correction (and forget the cached row) so the translators are asked again.
pub fn remove_override(net: &Net, from: &str, to: &str) -> Result<()> {
    let to = if to.trim().is_empty() { "zh" } else { to.trim() };
    let k = key(to, from);
    {
        let mut slot = OVERRIDES.lock().unwrap();
        load_overrides(net, &mut slot);
        if let Some(map) = slot.as_mut() {
            map.remove(&k);
            net.keep("translation_overrides", &*map)?;
        }
    }
    let mut guard = CACHE.lock().unwrap();
    load(net, &mut guard);
    if let Some(map) = guard.as_mut() {
        map.remove(&k);
        let _ = net.keep(STORE, &*map);
    }
    Ok(())
}

/// Replace the hand corrections with the given list (used when importing a profile bundle).
pub fn set_overrides(net: &Net, items: Vec<TranslationEntry>) -> Result<()> {
    let map: HashMap<String, Saved> = items
        .into_iter()
        .filter(|e| !e.from.trim().is_empty() && !e.text.trim().is_empty())
        .map(|e| {
            let to = if e.to.trim().is_empty() { "zh".to_string() } else { e.to.clone() };
            let k = key(&to, &e.from);
            (k, Saved { engine: "manual".into(), text: e.text, from: e.from, to })
        })
        .collect();
    net.keep("translation_overrides", &map)?;
    *OVERRIDES.lock().unwrap() = Some(map);
    Ok(())
}

/// Drop machine translations (keeps hand corrections and glossary terms).
pub fn clear_cache(net: &Net) -> Result<()> {
    let mut guard = CACHE.lock().unwrap();
    load(net, &mut guard);
    if let Some(map) = guard.as_mut() {
        map.clear();
        net.keep(STORE, &*map)?;
    }
    Ok(())
}

pub fn cache_len(net: &Net) -> usize {
    let mut guard = CACHE.lock().unwrap();
    load(net, &mut guard);
    guard.as_ref().map_or(0, |m| m.len())
}

/// One piece of the text: kept as written, or translated with its hidden tokens put back.
enum Seg {
    Keep(String),
    Tr { raw: String, hidden: Vec<String> },
}

fn protect(text: &str) -> (String, Vec<String>) {
    static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`[^`\n]+`").unwrap());
    static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"https?://[^\s)<>\]"']+"#).unwrap());
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>\n]+>").unwrap());
    // Names of the runners, the loaders and the game itself: a translator must leave them as they are.
    static PROPER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(?:tequila|vodka(?:\s+continued)?|vicehook|vise|shadder|lmb|suspect|gta\s?(?:vi|6|v)|reshade|luau|lua|scripthook|rockstar(?:\s+games)?)\b").unwrap());
    let hidden = std::cell::RefCell::new(Vec::<String>::new());
    let out = CODE.replace_all(text, |m: &regex::Captures| {
        let mut h = hidden.borrow_mut();
        h.push(m[0].to_string());
        format!("xqzk{}vq", h.len() - 1)
    });
    let out = URL.replace_all(&out, |m: &regex::Captures| {
        let mut h = hidden.borrow_mut();
        h.push(m[0].to_string());
        format!("xqzk{}vq", h.len() - 1)
    });
    let out = TAG.replace_all(&out, |m: &regex::Captures| {
        let mut h = hidden.borrow_mut();
        h.push(m[0].to_string());
        format!("xqzk{}vq", h.len() - 1)
    });
    let out = PROPER.replace_all(&out, |m: &regex::Captures| {
        let mut h = hidden.borrow_mut();
        h.push(m[0].to_string());
        format!("xqzk{}vq", h.len() - 1)
    });
    (out.into_owned(), hidden.into_inner())
}

fn restore(text: &str, hidden: &[String]) -> String {
    static TOK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)xqzk\s*(\d+)\s*vq").unwrap());
    TOK.replace_all(text, |c: &regex::Captures| {
        c[1].parse::<usize>().ok().and_then(|n| hidden.get(n).cloned()).unwrap_or_else(|| c[0].to_string())
    })
    .into_owned()
}

fn push_keep(out: &mut Vec<Seg>, s: &str) {
    if let Some(Seg::Keep(k)) = out.last_mut() {
        k.push_str(s);
    } else {
        out.push(Seg::Keep(s.to_string()));
    }
}

fn flush(out: &mut Vec<Seg>, buf: &mut String) {
    if buf.is_empty() {
        return;
    }
    if buf.chars().filter(|c| c.is_ascii_alphabetic()).count() < 2 {
        push_keep(out, buf);
    } else {
        let (raw, hidden) = protect(buf);
        out.push(Seg::Tr { raw, hidden });
    }
    buf.clear();
}

/// Is there enough of a language written in Latin, Greek or Cyrillic letters here to translate?
fn western(line: &str) -> usize {
    line.chars().filter(|c| c.is_ascii_alphabetic() || ('\u{00C0}'..='\u{024F}').contains(c) || ('\u{0370}'..='\u{04FF}').contains(c)).count()
}

/// Split a long line into parts no longer than `limit` characters, at spaces or stops when one is near.
fn hard_split(s: &str, limit: usize) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut n = 0usize;
    let mut last: Option<(usize, usize)> = None;
    for ch in s.chars() {
        cur.push(ch);
        n += 1;
        if ch.is_whitespace() || matches!(ch, '.' | '!' | '?' | ';' | ',' | '。' | '！' | '？' | '，' | '；') {
            last = Some((cur.len(), n));
        }
        if n >= limit {
            match last.filter(|(_, cn)| *cn > limit / 2) {
                Some((at, cn)) => {
                    let rest = cur.split_off(at);
                    parts.push(std::mem::take(&mut cur));
                    cur = rest;
                    n -= cn;
                }
                None => {
                    parts.push(std::mem::take(&mut cur));
                    n = 0;
                }
            }
            last = None;
        }
    }
    if !cur.is_empty() {
        parts.push(cur);
    }
    parts
}

/// Cut the text into pieces a translator can take: code and non-Latin lines stay as written,
/// short lines join up to `limit`, long ones break at sentences.
fn segments(text: &str, limit: usize) -> Vec<Seg> {
    let mut out: Vec<Seg> = vec![];
    let mut buf = String::new();
    let mut in_code = false;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            flush(&mut out, &mut buf);
            in_code = !in_code;
            push_keep(&mut out, line);
            continue;
        }
        if in_code {
            push_keep(&mut out, line);
            continue;
        }
        let cjk = line.chars().filter(|c| ('\u{3400}'..='\u{9FFF}').contains(c) || ('\u{F900}'..='\u{FAFF}').contains(c)).count();
        // Nothing to translate in blank lines, numbers, tables and lines already in Chinese.
        if western(line) < 2 || western(line) <= cjk || trimmed.starts_with('|') {
            flush(&mut out, &mut buf);
            push_keep(&mut out, line);
            continue;
        }
        if buf.chars().count() + line.chars().count() > limit {
            flush(&mut out, &mut buf);
        }
        if line.chars().count() > limit {
            for part in hard_split(line, limit) {
                buf.push_str(&part);
                flush(&mut out, &mut buf);
            }
            continue;
        }
        buf.push_str(line);
    }
    flush(&mut out, &mut buf);
    out
}

/// `application/x-www-form-urlencoded` for one value.
fn enc(s: &str) -> String {
    let mut u = reqwest::Url::parse("https://x.invalid/").expect("a valid address");
    u.query_pairs_mut().append_pair("q", s);
    u.query().unwrap_or_default().trim_start_matches("q=").to_string()
}

fn html_unescape(s: &str) -> String {
    s.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&apos;", "'").replace("&amp;", "&")
}

// ---------------------------------------------------------------------------------------------
// Bing: the translator page hands out a key and a token, and `ttranslatev3` takes the text.

#[derive(Clone)]
struct Session {
    ig: String,
    key: String,
    token: String,
    cookie: String,
    at: u64,
}

static BING: LazyLock<Mutex<HashMap<&'static str, Session>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

async fn bing_session(client: &reqwest::Client, host: &'static str, again: bool) -> Result<Session> {
    if !again {
        if let Some(s) = BING.lock().unwrap().get(host) {
            if unix().saturating_sub(s.at) < SESSION_FOR {
                return Ok(s.clone());
            }
        }
    }
    let resp = client
        .get(format!("https://{host}/translator"))
        .header(reqwest::header::USER_AGENT, UA)
        .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .context("Bing did not answer")?;
    ensure!(resp.status().is_success(), "Bing answered with error {}", resp.status().as_u16());
    let cookie: Vec<String> =
        resp.headers().get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()).filter_map(|c| c.split(';').next()).map(str::trim).filter(|c| !c.is_empty()).map(str::to_string).collect();
    let html = resp.text().await.context("Bing sent no page")?;
    let helper = Regex::new(r#"params_AbusePreventionHelper\s*=\s*\[(\d+),"([^"]+)",(\d+)\]"#).unwrap();
    let ig = Regex::new(r#"IG:"([^"]+)""#).unwrap();
    let m = helper.captures(&html).context("Bing's page changed: no key")?;
    let ig = ig.captures(&html).map(|c| c[1].to_string()).context("Bing's page changed: no IG")?;
    let s = Session { ig, key: m[1].to_string(), token: m[2].to_string(), cookie: cookie.join("; "), at: unix() };
    BING.lock().unwrap().insert(host, s.clone());
    Ok(s)
}

async fn bing(client: &reqwest::Client, host: &'static str, text: &str, to: &str) -> Result<String> {
    ensure!(text.chars().count() <= 4000, "Too long for Bing");
    let to = if to == "zh" { "zh-Hans" } else { to };
    let mut wrong = String::new();
    for attempt in 0..2 {
        let s = bing_session(client, host, attempt > 0).await?;
        let form = format!("fromLang=auto-detect&text={}&to={}&token={}&key={}", enc(text), enc(to), s.token, s.key);
        let url = format!("https://{host}/ttranslatev3?isVertical=1&&IG={}&IID=translator.5023", s.ig);
        let resp = client
            .post(&url)
            .header(reqwest::header::USER_AGENT, UA)
            .header("Accept", "*/*")
            .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
            .header("Origin", format!("https://{host}"))
            .header("Referer", format!("https://{host}/translator"))
            .header("Cookie", &s.cookie)
            .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .timeout(Duration::from_secs(25))
            .body(form)
            .send()
            .await
            .context("Bing did not answer")?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if status.is_success() {
            if let Ok(v) = serde_json::from_str::<Value>(&body) {
                if let Some(t) = v[0]["translations"][0]["text"].as_str().filter(|t| !t.trim().is_empty()) {
                    return Ok(t.to_string());
                }
            }
        }
        wrong = format!("Bing answered {status}");
        BING.lock().unwrap().remove(host);
    }
    bail!("{wrong}")
}

// ---------------------------------------------------------------------------------------------
// Google: the gtx endpoint the translate box uses, one plain GET. Unreachable where Google is
// blocked, so it is marked as not answering then and auto mode passes it over.

async fn google(client: &reqwest::Client, text: &str, to: &str) -> Result<String> {
    ensure!(text.chars().count() <= 1500, "Too long for Google");
    let tl = if to == "zh" { "zh-CN" } else { to };
    let url = format!("https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl={tl}&dt=t&q={}", enc(text));
    let resp = client.get(&url).header(reqwest::header::USER_AGENT, UA).timeout(Duration::from_secs(8)).send().await.context("Google did not answer")?;
    ensure!(resp.status().is_success(), "Google answered with error {}", resp.status().as_u16());
    let v: Value = resp.json().await.context("Google sent no JSON")?;
    let mut out = String::new();
    if let Some(parts) = v.get(0).and_then(|x| x.as_array()) {
        for p in parts {
            if let Some(s) = p.get(0).and_then(|x| x.as_str()) {
                out.push_str(s);
            }
        }
    }
    ensure!(!out.trim().is_empty(), "Google sent nothing");
    Ok(out)
}
// ---------------------------------------------------------------------------------------------
// Caiyun: the web translator's own endpoint, one small token.

async fn caiyun(client: &reqwest::Client, text: &str, to: &str) -> Result<String> {
    ensure!(to == "zh", "Caiyun is set up for Chinese only");
    let body = json!({ "source": [text], "trans_type": "auto2zh", "request_id": format!("palm-{}", unix()), "detect": true });
    let resp = client
        .post("https://api.interpreter.caiyunai.com/v1/translator")
        .header(reqwest::header::USER_AGENT, UA)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header("x-authorization", "token 3975l6lr5pcbvidl6jl2")
        .header("Referer", "https://fanyi.caiyunapp.com/")
        .header("Origin", "https://fanyi.caiyunapp.com")
        .timeout(Duration::from_secs(25))
        .body(body.to_string())
        .send()
        .await
        .context("Caiyun did not answer")?;
    let status = resp.status().as_u16();
    let v: Value = resp.json().await.context("Caiyun sent no JSON")?;
    ensure!(status == 200 && v["rc"].as_i64() == Some(0), "Caiyun refused ({}): {}", status, v["message"].as_str().unwrap_or("no word"));
    let t = v["target"].as_array().and_then(|a| a.first()).and_then(|x| x.as_str()).filter(|t| !t.trim().is_empty()).context("Caiyun sent nothing")?;
    Ok(t.to_string())
}

// ---------------------------------------------------------------------------------------------
// Youdao: the mobile page's form. It joins lines into one, so only single lines are given to it.

async fn youdao(client: &reqwest::Client, text: &str, to: &str) -> Result<String> {
    ensure!(to == "zh", "Youdao is set up for Chinese only");
    ensure!(!text.contains('\n'), "Youdao joins lines into one");
    ensure!(text.chars().count() <= 800, "Too long for Youdao");
    let form = format!("inputtext={}&type=AUTO", enc(text));
    let resp = client
        .post("https://m.youdao.com/translate")
        .header(reqwest::header::USER_AGENT, UA)
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header("Referer", "https://m.youdao.com/")
        .timeout(Duration::from_secs(25))
        .body(form)
        .send()
        .await
        .context("Youdao did not answer")?;
    ensure!(resp.status().is_success(), "Youdao answered with error {}", resp.status().as_u16());
    let html = resp.text().await.context("Youdao sent no page")?;
    let list = Regex::new(r#"(?s)<ul id="translateResult">(.*?)</ul>"#).unwrap();
    let item = Regex::new(r#"(?s)<li[^>]*>(.*?)</li>"#).unwrap();
    let tag = Regex::new(r"<[^>]+>").unwrap();
    let Some(block) = list.captures(&html) else { bail!("Youdao sent no result") };
    let items: Vec<String> = item
        .captures_iter(&block[1])
        .map(|c| html_unescape(&tag.replace_all(&c[1], " ")).split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
        .collect();
    if items.is_empty() {
        bail!("Youdao sent no result");
    }
    Ok(items.join("\n"))
}

// ---------------------------------------------------------------------------------------------
// MyMemory: a plain GET for one short string at a time; lines stay lines.

async fn mymemory_one(client: &reqwest::Client, text: &str) -> Result<String> {
    let url = format!("https://api.mymemory.translated.net/get?q={}&langpair=autodetect|zh-CN", enc(text));
    let resp = client.get(&url).header(reqwest::header::USER_AGENT, UA).timeout(Duration::from_secs(20)).send().await.context("MyMemory did not answer")?;
    let v: Value = resp.json().await.context("MyMemory sent no JSON")?;
    let t = v["responseData"]["translatedText"].as_str().unwrap_or_default().trim().to_string();
    ensure!(v["responseStatus"].as_i64().unwrap_or(0) == 200 && !t.starts_with("MYMEMORY WARNING") && !t.is_empty(), "MyMemory has nothing left to give");
    Ok(html_unescape(&t))
}

async fn mymemory(client: &reqwest::Client, text: &str, to: &str) -> Result<String> {
    ensure!(to == "zh", "MyMemory is set up for Chinese only");
    let mut out = String::new();
    let mut calls = 0usize;
    for line in text.split_inclusive('\n') {
        let nl = line.ends_with('\n');
        let core = line.trim_end_matches('\n');
        if western(core) < 2 {
            out.push_str(line);
            continue;
        }
        let trimmed = core.trim_start();
        let lead = &core[..core.len() - trimmed.len()];
        let body = trimmed.trim_end();
        let trail = &trimmed[body.len()..];
        out.push_str(lead);
        for part in hard_split(body, 440) {
            if western(&part) < 2 {
                out.push_str(&part);
                continue;
            }
            calls += 1;
            ensure!(calls <= 20, "Too many lines for MyMemory");
            out.push_str(&mymemory_one(client, part.trim()).await?);
        }
        out.push_str(trail);
        if nl {
            out.push('\n');
        }
    }
    ensure!(calls > 0, "Nothing for MyMemory to translate");
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Free web translators added in 0.9.1: Sogou, Alibaba, Iciba, Iflyrec, Reverso, iTranslate,
// Lingvanex and Baidu (official free API, needs a free AppID and key).

fn md5_hex(s: &str) -> String {
    hex::encode(Md5::digest(s.as_bytes()))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn pseudo_uuid() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    format!("{:08x}-{:04x}-4{:03x}-a{:03x}-{:012x}", (t & 0xffff_ffff) as u32, ((t >> 32) & 0xffff) as u16, (n & 0xfff) as u16, ((n >> 12) & 0xfff) as u16, ((t >> 16) ^ n) & 0xffff_ffff_ffff)
}

fn absorb_cookies(jar: &mut String, resp: &reqwest::Response) {
    for v in resp.headers().get_all("set-cookie").iter().filter_map(|x| x.to_str().ok()) {
        let Some(pair) = v.split(';').next().map(str::trim).filter(|p| p.contains('=')) else { continue };
        let name = pair.split('=').next().unwrap_or("").trim();
        let mut pairs: Vec<String> = jar.split("; ").filter(|p| !p.is_empty() && p.split('=').next() != Some(name)).map(str::to_string).collect();
        pairs.push(pair.to_string());
        *jar = pairs.join("; ");
    }
}

/// Reverso and Lingvanex need an explicit source language; only hand them text that looks English
/// (French, German and Spanish accents are left to the engines that detect the language themselves).
fn looks_english(text: &str) -> bool {
    !text.chars().any(|c| matches!(c, 'à' | 'â' | 'ä' | 'é' | 'è' | 'ê' | 'ë' | 'î' | 'ï' | 'ô' | 'ö' | 'ù' | 'û' | 'ü' | 'ç' | 'ñ' | 'ß' | 'œ' | 'æ' | 'å' | 'ø' | 'ã' | 'õ' | 'á' | 'í' | 'ó' | 'ú'))
}

fn aes_ecb_encrypt_b64(key: &[u8; 16], data: &[u8]) -> String {
    let k = Array::from(*key);
    let cipher = Aes128::new(&k);
    let mut buf = data.to_vec();
    let pad = 16 - (buf.len() % 16);
    buf.extend(std::iter::repeat_n(pad as u8, pad));
    for chunk in buf.chunks_exact_mut(16) {
        let mut block = Array::from(<[u8; 16]>::try_from(&chunk[..]).expect("16 bytes"));
        cipher.encrypt_block(&mut block);
        chunk.copy_from_slice(&block[..]);
    }
    base64::engine::general_purpose::STANDARD.encode(buf)
}

fn aes_ecb_decrypt_b64(key: &[u8; 16], text: &str) -> Result<Vec<u8>> {
    let k = Array::from(*key);
    let cipher = Aes128::new(&k);
    let data = base64::engine::general_purpose::STANDARD.decode(text.trim()).context("Iciba sent bad base64")?;
    ensure!(!data.is_empty() && data.len() % 16 == 0, "Iciba sent bad data");
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks_exact(16) {
        let mut block = Array::from(<[u8; 16]>::try_from(chunk).expect("16 bytes"));
        cipher.decrypt_block(&mut block);
        out.extend_from_slice(&block[..]);
    }
    let pad = *out.last().unwrap_or(&0) as usize;
    ensure!((1..=16).contains(&pad) && out.len() >= pad, "Iciba sent bad padding");
    out.truncate(out.len() - pad);
    Ok(out)
}

/// Sogou: one page visit for the cookies, then a signed form post.
async fn sogou(client: &reqwest::Client, text: &str, to: &str) -> Result<String> {
    ensure!(to == "zh", "Sogou is set up for Chinese only");
    ensure!(text.chars().count() <= 4000, "Too long for Sogou");
    let page = client
        .get("https://fanyi.sogou.com/text")
        .header(reqwest::header::USER_AGENT, UA)
        .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .context("Sogou did not answer")?;
    ensure!(page.status().is_success(), "Sogou answered with error {}", page.status().as_u16());
    let mut jar = String::new();
    absorb_cookies(&mut jar, &page);
    let _ = page.text().await;
    let uid = pseudo_uuid();
    let sign = md5_hex(&format!("autozh-CHS{}109984457", text));
    let form = format!("from=auto&to=zh-CHS&text={}&uuid={}&s={}&client=pc&fr=browser_pc&needQc=1", enc(text), uid, sign);
    let mut req = client
        .post("https://fanyi.sogou.com/api/transpc/text/result")
        .header(reqwest::header::USER_AGENT, UA)
        .header("Accept", "*/*")
        .header("Referer", "https://fanyi.sogou.com/text")
        .header("Origin", "https://fanyi.sogou.com")
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .timeout(Duration::from_secs(20))
        .body(form);
    if !jar.is_empty() {
        req = req.header("Cookie", jar);
    }
    let resp = req.send().await.context("Sogou did not answer")?;
    ensure!(resp.status().is_success(), "Sogou answered with error {}", resp.status().as_u16());
    let v: Value = resp.json().await.context("Sogou sent no JSON")?;
    let code = v["data"]["translate"]["errorCode"].as_str().unwrap_or("0");
    let out = v["data"]["translate"]["dit"].as_str().unwrap_or_default().trim();
    ensure!(code == "0" && !out.is_empty(), "Sogou sent nothing");
    Ok(out.to_string())
}

/// Baidu: the official free general translation API (fanyi-api.baidu.com). Needs the user's free
/// AppID and key from the Baidu translation open platform, entered in Settings → Translation centre.
async fn baidu(client: &reqwest::Client, text: &str, to: &str) -> Result<String> {
    ensure!(to == "zh", "Baidu is set up for Chinese only");
    ensure!(text.chars().count() <= 1800, "Too long for Baidu");
    let (appid, key) = BAIDU.lock().unwrap_or_else(|e| e.into_inner()).clone();
    ensure!(!appid.is_empty() && !key.is_empty(), "Baidu needs a free AppID and key from fanyi-api.baidu.com (Settings → Translation centre)");
    {
        let mut gate = BAIDU_GATE.lock().await;
        if let Some(t) = *gate {
            let min = Duration::from_millis(1100);
            if t.elapsed() < min {
                tokio::time::sleep(min - t.elapsed()).await;
            }
        }
        *gate = Some(Instant::now());
    }
    static SALT: AtomicU64 = AtomicU64::new(0);
    let salt = format!("{}{}", now_ms(), SALT.fetch_add(1, Ordering::Relaxed));
    let sign = md5_hex(&format!("{appid}{text}{salt}{key}"));
    let url = format!("https://fanyi-api.baidu.com/api/trans/vip/translate?q={}&from=auto&to=zh&appid={}&salt={salt}&sign={sign}", enc(text), enc(&appid));
    let resp = client.get(&url).header(reqwest::header::USER_AGENT, UA).timeout(Duration::from_secs(20)).send().await.context("Baidu did not answer")?;
    ensure!(resp.status().is_success(), "Baidu answered with error {}", resp.status().as_u16());
    let v: Value = resp.json().await.context("Baidu sent no JSON")?;
    if let Some(code) = v["error_code"].as_str().filter(|c| *c != "52000") {
        bail!("Baidu refused ({code}): {}", v["error_msg"].as_str().unwrap_or("no word"));
    }
    let out = v["trans_result"].as_array().map(|a| a.iter().filter_map(|x| x["dst"].as_str()).collect::<Vec<_>>().join("\n")).unwrap_or_default();
    ensure!(!out.trim().is_empty(), "Baidu sent nothing");
    Ok(out)
}

/// Alibaba: the web translator behind translate.alibaba.com. It needs the visitor cookies plus a CSRF token.
async fn alibaba(client: &reqwest::Client, text: &str, to: &str) -> Result<String> {
    ensure!(to == "zh", "Alibaba is set up for Chinese only");
    ensure!(text.chars().count() <= 4000, "Too long for Alibaba");
    let mut jar = String::new();
    let home = client.get("https://translate.alibaba.com").header(reqwest::header::USER_AGENT, UA).timeout(Duration::from_secs(15)).send().await.context("Alibaba did not answer")?;
    absorb_cookies(&mut jar, &home);
    let _ = home.text().await;
    let mut csrf = Value::Null;
    for _ in 0..2 {
        let r = client
            .get("https://translate.alibaba.com/api/translate/csrftoken")
            .header(reqwest::header::USER_AGENT, UA)
            .header("Referer", "https://translate.alibaba.com/")
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .context("Alibaba did not answer")?;
        ensure!(r.status().is_success(), "Alibaba answered with error {}", r.status().as_u16());
        absorb_cookies(&mut jar, &r);
        csrf = r.json().await.context("Alibaba sent no JSON")?;
    }
    let header = csrf["headerName"].as_str().filter(|s| !s.is_empty()).unwrap_or("X-XSRF-TOKEN");
    let token = csrf["token"].as_str().filter(|s| !s.is_empty()).context("Alibaba sent no CSRF token")?;
    let form = reqwest::multipart::Form::new()
        .text("query", text.to_string())
        .text("srcLang", "auto")
        .text("tgtLang", "zh")
        .text("_csrf", token.to_string())
        .text("domain", "general");
    let mut req = client
        .post("https://translate.alibaba.com/api/translate/text")
        .header(reqwest::header::USER_AGENT, UA)
        .header(header, token)
        .header("Origin", "https://translate.alibaba.com")
        .header("Referer", "https://translate.alibaba.com/")
        .timeout(Duration::from_secs(20))
        .multipart(form);
    if !jar.is_empty() {
        req = req.header("Cookie", jar);
    }
    let resp = req.send().await.context("Alibaba did not answer")?;
    ensure!(resp.status().is_success(), "Alibaba answered with error {}", resp.status().as_u16());
    let v: Value = resp.json().await.context("Alibaba sent no JSON")?;
    let out = v["data"]["translateText"].as_str().unwrap_or_default().trim();
    ensure!(v["success"].as_bool().unwrap_or(true) && !out.is_empty(), "Alibaba sent nothing");
    Ok(out.to_string())
}

/// Iciba (金山爱词霸): signed with MD5 + AES-128-ECB, answer encrypted the same way.
async fn iciba(client: &reqwest::Client, text: &str, to: &str) -> Result<String> {
    ensure!(to == "zh", "Iciba is set up for Chinese only");
    ensure!(text.chars().count() <= 2500, "Too long for Iciba");
    let home = client.get("https://www.iciba.com/fy").header(reqwest::header::USER_AGENT, UA).timeout(Duration::from_secs(15)).send().await.context("Iciba did not answer")?;
    ensure!(home.status().is_success(), "Iciba answered with error {}", home.status().as_u16());
    let _ = home.text().await;
    let digest = md5_hex(&format!("6key_web_new_fanyi6dVjYLFyzfkFkk{text}"));
    let sign = aes_ecb_encrypt_b64(b"L4fBtD5fLC9FQw22", &digest.as_bytes()[..16]);
    let url = format!("https://ifanyi.iciba.com/index.php?c=trans&m=fyV2&client=6&auth_user=key_web_new_fanyi&sign={}", enc(&sign));
    let form = format!("from=auto&to=auto&q={}", enc(text));
    let resp = client
        .post(&url)
        .header(reqwest::header::USER_AGENT, UA)
        .header("Referer", "https://www.iciba.com/fy")
        .header("Origin", "https://www.iciba.com")
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .timeout(Duration::from_secs(20))
        .body(form)
        .send()
        .await
        .context("Iciba did not answer")?;
    ensure!(resp.status().is_success(), "Iciba answered with error {}", resp.status().as_u16());
    let v: Value = resp.json().await.context("Iciba sent no JSON")?;
    let content = v["content"].as_str().filter(|s| !s.is_empty()).context("Iciba sent no result")?;
    let raw = aes_ecb_decrypt_b64(b"aahc3TfyfCEmER33", content)?;
    let d: Value = serde_json::from_slice(&raw).context("Iciba sent bad JSON")?;
    let out = d["out"].as_str().unwrap_or_default().trim();
    ensure!(!out.is_empty(), "Iciba sent nothing");
    Ok(out.to_string())
}

/// Iflyrec (讯飞翻译): detects the source language first, then translates line by line.
async fn iflyrec(client: &reqwest::Client, text: &str, to: &str) -> Result<String> {
    ensure!(to == "zh", "Iflyrec is set up for Chinese only");
    ensure!(text.chars().count() <= 1900, "Too long for Iflyrec");
    let mut jar = String::new();
    let home = client.get("https://fanyi.iflyrec.com").header(reqwest::header::USER_AGENT, UA).timeout(Duration::from_secs(15)).send().await.context("Iflyrec did not answer")?;
    absorb_cookies(&mut jar, &home);
    let _ = home.text().await;
    let headers = |req: reqwest::RequestBuilder| {
        let req = req.header(reqwest::header::USER_AGENT, UA).header("Origin", "https://fanyi.iflyrec.com").header("Referer", "https://fanyi.iflyrec.com/");
        if jar.is_empty() { req } else { req.header("Cookie", jar.clone()) }
    };
    // Detect the source language (1 zh, 2 en, 3 ja, 4 ko, 5 ru, 6 fr, 7 es, 8 vi, 9 yue, 12 ar, 13 de, 14 it).
    let detect = headers(client.post(format!("https://fanyi.iflyrec.com/TranslationService/v1/languageDetection?t={}", now_ms())).json(&json!({"originalText": text})).timeout(Duration::from_secs(15))).send().await.ok();
    let detected = match detect {
        Some(r) if r.status().is_success() => r.json::<Value>().await.ok().and_then(|v| v["biz"][0]["detectionLanguage"].as_i64()).unwrap_or(2),
        _ => 2,
    };
    let from_id = if detected == 1 { 2 } else { detected };
    let contents: Vec<Value> = text.split('\n').filter(|l| !l.trim().is_empty()).map(|l| json!({"text": l.trim(), "frontBlankLine": 0})).collect();
    let body = json!({"from": from_id, "to": 1, "openTerminology": "false", "contents": contents});
    let resp = headers(client.post(format!("https://fanyi.iflyrec.com/TranslationService/v1/textAutoTranslation?t={}", now_ms())).json(&body).timeout(Duration::from_secs(20))).send().await.context("Iflyrec did not answer")?;
    ensure!(resp.status().is_success(), "Iflyrec answered with error {}", resp.status().as_u16());
    let v: Value = resp.json().await.context("Iflyrec sent no JSON")?;
    let out = v["biz"].as_array().map(|a| a.iter().filter_map(|x| x["translateResult"].as_str()).collect::<Vec<_>>().join("\n")).unwrap_or_default();
    ensure!(!out.trim().is_empty(), "Iflyrec sent nothing");
    Ok(out)
}

/// Reverso: one JSON post; only English source text here (it needs an explicit source language).
async fn reverso(client: &reqwest::Client, text: &str, to: &str) -> Result<String> {
    ensure!(to == "zh", "Reverso is set up for Chinese only");
    ensure!(looks_english(text), "Reverso only takes English here");
    ensure!(text.chars().count() <= 2000, "Too long for Reverso");
    let body = json!({
        "format": "text",
        "from": "eng",
        "to": "chi",
        "input": text,
        "options": {"contextResults": "true", "languageDetection": "true", "sentenceSplitter": "true", "origin": "translation.web"}
    });
    let resp = client
        .post("https://api.reverso.net/translate/v1/translation")
        .header(reqwest::header::USER_AGENT, UA)
        .header("Origin", "https://www.reverso.net")
        .header("Referer", "https://www.reverso.net/text-translation")
        .header("X-Reverso-Origin", "translation.web")
        .json(&body)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .context("Reverso did not answer")?;
    ensure!(resp.status().is_success(), "Reverso answered with error {}", resp.status().as_u16());
    let v: Value = resp.json().await.context("Reverso sent no JSON")?;
    let out = v["translation"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join("")).unwrap_or_default();
    ensure!(!out.trim().is_empty(), "Reverso sent nothing");
    Ok(out)
}

/// iTranslate: its public API key is read from the web app's own JavaScript and kept for an hour.
async fn itranslate(client: &reqwest::Client, text: &str, to: &str) -> Result<String> {
    static KEY: LazyLock<Mutex<Option<(String, u64)>>> = LazyLock::new(|| Mutex::new(None));
    ensure!(to == "zh", "iTranslate is set up for Chinese only");
    ensure!(text.chars().count() <= 950, "Too long for iTranslate");
    let key = {
        let cached = KEY.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match cached.filter(|(_, at)| unix().saturating_sub(*at) < 3600) {
            Some((k, _)) => k,
            None => {
                let manifest: Value = client
                    .get("https://itranslate-webapp-production.web.app/manifest.json")
                    .header(reqwest::header::USER_AGENT, UA)
                    .timeout(Duration::from_secs(15))
                    .send()
                    .await
                    .context("iTranslate did not answer")?
                    .json()
                    .await
                    .context("iTranslate sent no manifest")?;
                let main = manifest["main.js"].as_str().filter(|s| !s.is_empty()).context("iTranslate's manifest changed")?;
                let js = client.get(main).header(reqwest::header::USER_AGENT, UA).timeout(Duration::from_secs(15)).send().await.context("iTranslate did not answer")?.text().await.context("iTranslate sent no script")?;
                let re = Regex::new(r#""API-KEY":"([^"]+)""#).unwrap();
                let k = re.captures(&js).map(|c| c[1].to_string()).context("iTranslate's script changed: no key")?;
                *KEY.lock().unwrap_or_else(|e| e.into_inner()) = Some((k.clone(), unix()));
                k
            }
        }
    };
    let body = json!({"source": {"dialect": "auto", "text": text, "with": ["synonyms"]}, "target": {"dialect": "zh-CN"}});
    let resp = client
        .post("https://web-api.itranslateapp.com/v3/texts/translate")
        .header(reqwest::header::USER_AGENT, UA)
        .header("API-KEY", key)
        .header("Origin", "https://itranslate.com")
        .header("Referer", "https://itranslate.com/translate")
        .json(&body)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .context("iTranslate did not answer")?;
    ensure!(resp.status().is_success(), "iTranslate answered with error {}", resp.status().as_u16());
    let v: Value = resp.json().await.context("iTranslate sent no JSON")?;
    let out = v["target"]["text"].as_str().unwrap_or_default().trim();
    ensure!(!out.is_empty(), "iTranslate sent nothing");
    Ok(out.to_string())
}

/// Lingvanex: bearer token read from its translate page, kept for an hour; English source only.
async fn lingvanex(client: &reqwest::Client, text: &str, to: &str) -> Result<String> {
    static TOKEN: LazyLock<Mutex<Option<(String, u64)>>> = LazyLock::new(|| Mutex::new(None));
    ensure!(to == "zh", "Lingvanex is set up for Chinese only");
    ensure!(looks_english(text), "Lingvanex only takes English here");
    ensure!(text.chars().count() <= 950, "Too long for Lingvanex");
    let token = {
        let cached = TOKEN.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match cached.filter(|(_, at)| unix().saturating_sub(*at) < 3600) {
            Some((t, _)) => t,
            None => {
                let html = client.get("https://lingvanex.com/en/translate/").header(reqwest::header::USER_AGENT, UA).timeout(Duration::from_secs(15)).send().await.context("Lingvanex did not answer")?.text().await.context("Lingvanex sent no page")?;
                let re = Regex::new(r#"const API_BEARER_TOKEN = "([^"]+)""#).unwrap();
                let t = re.captures(&html).map(|c| c[1].to_string()).context("Lingvanex's page changed: no token")?;
                *TOKEN.lock().unwrap_or_else(|e| e.into_inner()) = Some((t.clone(), unix()));
                t
            }
        }
    };
    let form = format!("from=en_GB&to=zh-Hans_CN&text={}&platform=dp", enc(text));
    let resp = client
        .post("https://api-b2b.backenster.com/b1/api/v3/translate/?client=site&feature=seo_text&lang_pair=en_te")
        .header(reqwest::header::USER_AGENT, UA)
        .header("Authorization", token)
        .header("Origin", "https://lingvanex.com")
        .header("Referer", "https://lingvanex.com/")
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(form)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .context("Lingvanex did not answer")?;
    ensure!(resp.status().is_success(), "Lingvanex answered with error {}", resp.status().as_u16());
    let v: Value = resp.json().await.context("Lingvanex sent no JSON")?;
    let out = v["result"].as_str().unwrap_or_default().replace("\n ", "\n");
    ensure!(!out.trim().is_empty(), "Lingvanex sent nothing");
    Ok(out)
}

async fn run(engine: usize, client: &reqwest::Client, text: &str, to: &str) -> Result<String> {
    match engine {
        0 => bing(client, "cn.bing.com", text, to).await,
        1 => bing(client, "www.bing.com", text, to).await,
        2 => caiyun(client, text, to).await,
        3 => youdao(client, text, to).await,
        4 => mymemory(client, text, to).await,
        5 => google(client, text, to).await,
        6 => sogou(client, text, to).await,
        7 => baidu(client, text, to).await,
        8 => alibaba(client, text, to).await,
        9 => iciba(client, text, to).await,
        10 => iflyrec(client, text, to).await,
        11 => reverso(client, text, to).await,
        12 => itranslate(client, text, to).await,
        _ => lingvanex(client, text, to).await,
    }
}

/// What one translator's speed test came to, for the list in the interface.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    pub id: &'static str,
    pub name: &'static str,
    /// Milliseconds until it answered. 0 and `ok` false when it did not answer.
    pub ms: u64,
    pub ok: bool,
    /// Why it cannot answer yet, such as Baidu waiting for its free key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Asks every translator at once how fast it answers on a short greeting. The times are kept in
/// `SPEED`, which is also what auto mode ranks the engines by.
pub async fn probe(client: &reqwest::Client) -> Vec<Probe> {
    let jobs = (0..ENGINES).map(|i| async move {
        let began = Instant::now();
        let r = tokio::time::timeout(Duration::from_secs(7), run(i, client, "Hello, world", "zh")).await;
        let ok = matches!(&r, Ok(Ok(t)) if !t.trim().is_empty());
        let ms = began.elapsed().as_millis() as u64;
        SPEED[i].store(if ok { ms.max(1) } else { FAILED }, Ordering::Relaxed);
        let note = (IDS[i] == "baidu" && !baidu_ready()).then(|| "需在翻译中心填写免费 AppID 和密钥".to_string());
        Probe { id: IDS[i], name: NAMES[i], ms: if ok { ms } else { 0 }, ok, note }
    });
    futures_util::stream::iter(jobs).buffered(ENGINES).collect().await
}

/// Markdown or plain text in, the same shape in Chinese: a few pieces are sent side by side, each
/// keeping to the translator that answered last until it stops answering, and the next one takes
/// over when it does. `engine` names the ones that helped.
pub async fn translate(client: &reqwest::Client, text: &str, to: &str, engine: Option<&str>) -> Result<Translation> {
    ensure!(to == "zh", "Only Chinese is translated right now");
    if text.trim().is_empty() {
        return Ok(Translation { text: text.to_string(), engine: String::new() });
    }
    let segs = segments(text, PIECE);
    if !segs.iter().any(|s| matches!(s, Seg::Tr { .. })) {
        return Ok(Translation { text: text.to_string(), engine: String::new() });
    }
    let chosen = engine.and_then(engine_index);
    let used: Mutex<Vec<&'static str>> = Mutex::new(vec![]);
    let jobs = segs.into_iter().map(|seg| {
        let (used, chosen) = (&used, chosen);
        async move {
            match seg {
                Seg::Keep(s) => Ok(s),
                Seg::Tr { raw, hidden } => {
                    let mut last: Option<anyhow::Error> = None;
                    for i in try_order(chosen) {
                        let began = Instant::now();
                        match run(i, client, &raw, to).await {
                            Ok(t) if !t.trim().is_empty() => {
                                SPEED[i].store((began.elapsed().as_millis() as u64).max(1), Ordering::Relaxed);
                                PREFERRED.store(i, Ordering::Relaxed);
                                let mut u = used.lock().unwrap();
                                if !u.contains(&NAMES[i]) {
                                    u.push(NAMES[i]);
                                }
                                return Ok(restore(&t, &hidden));
                            }
                            Ok(_) => {
                                SPEED[i].store(FAILED, Ordering::Relaxed);
                            }
                            Err(e) => {
                                if slow_blame(&e) {
                                    SPEED[i].store(FAILED, Ordering::Relaxed);
                                }
                                last = Some(e);
                            }
                        }
                    }
                    let why = last.map(|e| format!("{e:#}")).unwrap_or_else(|| "no translator answered".into());
                    bail!("{why}")
                }
            }
        }
    });
    let done: Vec<String> = futures_util::stream::iter(jobs).buffered(BOTH).try_collect().await?;
    let used = used.into_inner().unwrap();
    Ok(Translation { text: done.concat(), engine: used.join(" + ") })
}

/// The translator that last answered, tried first for the next piece. 0 is Bing.
static PREFERRED: AtomicUsize = AtomicUsize::new(0);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_code_and_links_and_puts_them_back() {
        let (raw, hidden) = protect("use `LoadMod(x)` from https://a.b/c `ok` <b>hi</b>");
        assert!(!raw.contains("https://"));
        assert!(!raw.contains('`'));
        let back = restore(&raw.replace("xqzk0vq", "xqzk 0 vq"), &hidden);
        assert!(back.contains("`LoadMod(x)`") && back.contains("https://a.b/c") && back.contains("<b>hi</b>"));
        assert_eq!(restore("nothing hidden", &hidden), "nothing hidden");
    }

    #[test]
    fn code_lines_and_chinese_lines_stay_as_written() {
        let text = "# Bank Heist\n\n```lua\nlocal x = LoadMod('a')\n```\n\n这是一段中文说明，不翻译。\nHold F to drill.\n";
        let segs = segments(text, 1200);
        let keep: String = segs
            .iter()
            .filter_map(|s| match s {
                Seg::Keep(k) => Some(k.as_str()),
                _ => None,
            })
            .collect();
        assert!(keep.contains("local x = LoadMod('a')"), "code kept");
        assert!(keep.contains("这是一段中文说明"), "Chinese kept");
        let tr: Vec<&str> = segs
            .iter()
            .filter_map(|s| match s {
                Seg::Tr { raw, .. } => Some(raw.as_str()),
                _ => None,
            })
            .collect();
        assert!(tr.iter().any(|t| t.contains("Bank Heist")), "heading translated");
        assert!(tr.iter().any(|t| t.contains("Hold F to drill.")), "line translated");
        assert!(!tr.iter().any(|t| t.contains("LoadMod")));
    }

    #[test]
    fn long_text_is_cut_into_pieces_that_join_back() {
        let line = "word ".repeat(400); // 2000 characters on one line
        let segs = segments(&line, 1200);
        let mut joined = String::new();
        let mut pieces = 0;
        for s in &segs {
            match s {
                Seg::Keep(k) => joined.push_str(k),
                Seg::Tr { raw, .. } => {
                    pieces += 1;
                    assert!(raw.chars().count() <= 1200, "piece of {} characters", raw.chars().count());
                    joined.push_str(raw);
                }
            }
        }
        assert!(pieces >= 2, "was cut");
        assert_eq!(joined.trim_end(), line.trim_end());
    }

    #[test]
    fn names_of_the_runners_are_left_alone() {
        let (raw, hidden) = protect("Its author says it works on Tequila with VISE, not on Vodka Continued.");
        assert!(!raw.contains("Tequila") && !raw.contains("VISE") && !raw.contains("Vodka"));
        let back = restore(&raw, &hidden);
        assert!(back.contains("Tequila") && back.contains("VISE") && back.contains("Vodka Continued"));
    }

    #[test]
    fn a_missing_token_does_not_break_the_rest() {
        assert_eq!(restore("见 xqzk7vq 和 xqzk0vq", &["A".into()]), "见 xqzk7vq 和 A");
        let (raw, hidden) = protect("`only code`");
        // A translator that drops the token loses the code span, but nothing panics and nothing is left half-swapped.
        assert_eq!(restore("缺失", &hidden), "缺失");
        assert!(raw.contains("xqzk0vq"));
    }

    #[tokio::test]
    #[ignore = "asks the real translators on the internet"]
    async fn one_big_piece_takes_seconds() {
        let client = reqwest::Client::builder().user_agent(UA).build().unwrap();
        let para = "Hold F near the vault to start the drill. Press O and P to balance the gauges. When the drill overheats, release the trigger and wait for the pressure to drop.\n";
        for n in [1usize, 6, 12] {
            let text: String = para.repeat(n);
            let began = std::time::Instant::now();
            let r = bing(&client, "cn.bing.com", &text, "zh").await;
            println!("{n} lines ({} chars) one Bing call: {:?} in {:.1} s", text.chars().count(), r.as_ref().map(|t| t.chars().count()), began.elapsed().as_secs_f32());
        }
        // Three at once, as translate() sends them.
        let began = std::time::Instant::now();
        let a = para.repeat(6);
        let b = para.repeat(7);
        let c = para.repeat(8);
        let (ra, rb, rc) = tokio::join!(bing(&client, "cn.bing.com", &a, "zh"), bing(&client, "cn.bing.com", &b, "zh"), bing(&client, "www.bing.com", &c, "zh"));
        println!("three at once: {:?} {:?} {:?} in {:.1} s", ra.as_ref().map(|t| t.len()), rb.as_ref().map(|t| t.len()), rc.as_ref().map(|t| t.len()), began.elapsed().as_secs_f32());
    }

    #[tokio::test]
    #[ignore = "asks the real translators on the internet"]
    async fn a_long_page_comes_back_in_a_few_seconds() {
        let client = reqwest::Client::builder().user_agent(UA).build().unwrap();
        let para = "Hold F near the vault to start the drill. Press O and P to balance the gauges. When the drill overheats, release the trigger and wait for the pressure to drop.\n\n";
        // About 7.5 KB: like a long README, cut into three pieces that go out side by side.
        let doc = format!("# Bank Heist\n\n{}", para.repeat(35));
        let began = std::time::Instant::now();
        let r = translate(&client, &doc, "zh", None).await.unwrap();
        let took = began.elapsed().as_secs_f32();
        println!("{} bytes in {took:.1} s by {}: {} Chinese characters", doc.len(), r.engine, r.text.chars().filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c)).count());
        assert!(r.text.chars().filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c)).count() > 100, "translated");
    }

    #[tokio::test]
    #[ignore = "asks the real translators on the internet"]
    async fn every_engine_answers_on_its_own() {
        let client = reqwest::Client::builder().user_agent(UA).build().unwrap();
        let sample = "Hold F near the vault to start the drill. Press O and P to balance the gauges.";
        for (i, name) in NAMES.iter().enumerate() {
            match run(i, &client, sample, "zh").await {
                Ok(t) => println!("{name}: {t}"),
                Err(e) => println!("{name} FAILED: {e:#}"),
            }
        }
        let doc = "# Bank Heist\n\nThis mod adds a vault drill minigame.\n\n## Features\n- Press F near the vault `LoadMod()` to start\n- Works on game version 1.0.2.1\n\n```lua\nprint('not translated')\n```\n";
        let r = translate(&client, doc, "zh", None).await.unwrap();
        println!("--- full translate by {} ---\n{}", r.engine, r.text);
        assert!(r.text.contains("```lua\nprint('not translated')\n```"));
        assert!(r.text.contains("`LoadMod()`"));
        assert!(r.text.chars().filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c)).count() > 10);
        let short = translate(&client, "Hold O and P to balance the gauges.", "zh", None).await.unwrap();
        println!("--- short by {} ---\n{}", short.engine, short.text);
    }

    /// Lists how long every translator takes here. Run with: cargo test --lib probe_times_every_engine -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn probe_times_every_engine() {
        let client = reqwest::Client::builder().build().unwrap();
        let r = probe(&client).await;
        for p in &r {
            println!("{} {} ok={} {}ms", p.id, p.name, p.ok, p.ms);
        }
        assert!(r.iter().any(|p| p.ok), "no engine answered");
    }

    /// Prints what the translators make of market mod names. Run with cargo test --lib names_from_market -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn names_from_market_translate() {
        let dir = tempfile::tempdir().unwrap();
        let net = Net::new(dir.path().to_path_buf(), None).unwrap();
        let names = [
            "Toyota Supra MK4 (JZA80) 1.0 – Left-Hand Drive (Tailgater Replacement)",
            "Malunggay Pandesal Cart [Add-On] v1.0 by Jesse Strife",
            "Muscle Car Wheelies",
            "Purple Wobbler Weapon",
            "AirPods Max",
        ];
        let texts: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        let out = or_translate_many(&net, &texts, "zh", None).await;
        for (n, r) in names.iter().zip(out) {
            match r {
                Some(t) => println!("{n} => [{}] {}", t.engine, t.text),
                None => println!("{n} => NOTHING"),
            }
        }
    }
}

#[cfg(test)]
mod glossary_tests {
    use super::*;

    #[test]
    fn glossary_terms_replace_whole_words_and_exact_matches() {
        let list = vec![Glossary { from: "Tequila".into(), to: "龙舌兰启动器".into() }, Glossary { from: "ViceHook".into(), to: "罪恶钩子".into() }];
        assert_eq!(apply_glossary("Install with Tequila and vicehook now", &list), "Install with 龙舌兰启动器 and 罪恶钩子 now");
        assert_eq!(apply_glossary("Tequilaesque", &list), "Tequilaesque");
        assert_eq!(exact_glossary(&list, "  tequila ").as_deref(), Some("龙舌兰启动器"));
        assert!(exact_glossary(&list, "something else").is_none());
    }

    #[test]
    fn manual_translations_and_glossary_persist_and_clear_keeps_them() {
        let t = tempfile::tempdir().unwrap();
        let net = Net::new(t.path().join("cache"), None).unwrap();
        set_glossary(&net, vec![Glossary { from: "Tequila".into(), to: "龙舌兰启动器".into() }]).unwrap();
        assert_eq!(glossary(&net).len(), 1);
        set_override(&net, "Hold the button to open the menu", "zh", "按住按键打开菜单").unwrap();
        let list = entries(&net);
        assert!(list.iter().any(|e| e.engine == "manual" && e.from == "Hold the button to open the menu" && e.text == "按住按键打开菜单"));
        clear_cache(&net).unwrap();
        assert!(entries(&net).iter().any(|e| e.engine == "manual"), "manual translations survive clearing the machine cache");
        remove_override(&net, "Hold the button to open the menu", "zh").unwrap();
        assert!(entries(&net).iter().all(|e| e.engine != "manual"));
        set_glossary(&net, vec![]).unwrap();
    }
}