//! Translate the text a mod shows in the game: Lua/Luau string literals, JSON values, INI values and
//! plain text/markup files. Originals are kept under `mod-translations/<record id>` so a translation
//! can be restored, and every written file is fingerprinted so an update that replaces it is noticed.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tauri::State as Tauri;

use crate::{
    aichat,
    app::{App, Res, text as err_text},
    fsx,
    library::Record,
    translate,
};

/// More than this is a library, not a text file a mod shows.
const MOST_BYTES: u64 = 384 * 1024;
/// Keep one mod's job bounded.
const MOST_FILES: usize = 160;
const MOST_TEXTS: usize = 1200;

const STATE_FILE: &str = "mod-translations.json";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileReport {
    pub path: String,
    pub file: String,
    pub kind: String,
    pub candidates: usize,
    pub chinese: usize,
    pub translated_by_manager: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub record_id: String,
    pub uid: String,
    pub name: String,
    pub language: String,
    pub needs_translation: bool,
    pub has_translation: bool,
    pub translated_by_manager: bool,
    pub explicit_locale: bool,
    pub translatable: usize,
    pub ai_configured: bool,
    pub files: Vec<FileReport>,
    pub mode: Option<String>,
    pub backup_at: Option<String>,
    /// A previous manager translation exists but the mod was updated and some files changed: translate again incrementally.
    pub stale: bool,
    /// How many source strings are remembered for this mod (incremental translation memory).
    pub memory_entries: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewItem {
    pub file: String,
    pub path: String,
    pub kind: String,
    pub source: String,
    pub translation: String,
    /// True when taken from this mod's translation memory instead of newly asked this time.
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub record_id: String,
    pub uid: String,
    pub name: String,
    pub mode: String,
    pub engine: String,
    pub items: Vec<PreviewItem>,
    pub strings: usize,
    pub cached: usize,
    pub ai_configured: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    pub record_id: String,
    pub uid: String,
    pub name: String,
    pub mode: String,
    pub engine: String,
    pub files: Vec<String>,
    pub strings: usize,
    pub translated: usize,
    pub reused: usize,
    pub newly_translated: usize,
    pub backup_dir: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SavedState {
    #[serde(default)]
    mods: BTreeMap<String, SavedMod>,
    /// Mod uid -> source text -> translation. Kept across updates and restores for incremental translation.
    #[serde(default)]
    memory: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SavedMod {
    #[serde(default)]
    at: String,
    #[serde(default)]
    language: String,
    #[serde(default)]
    mode: String,
    #[serde(default)]
    files: Vec<SavedFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedFile {
    path: String,
    backup: String,
    translated_sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Script,
    Json,
    Ini,
    Text,
    Markup,
}

impl Kind {
    fn id(self) -> &'static str {
        match self {
            Kind::Script => "lua",
            Kind::Json => "json",
            Kind::Ini => "ini",
            Kind::Text => "text",
            Kind::Markup => "markup",
        }
    }
}

fn kind_of(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    match ext.as_str() {
        "luau" | "lua" => Some(Kind::Script),
        "json" => Some(Kind::Json),
        "ini" | "cfg" | "conf" | "toml" => Some(Kind::Ini),
        "txt" | "md" => Some(Kind::Text),
        "xml" | "html" | "htm" => Some(Kind::Markup),
        _ => None,
    }
}

fn state_path(s: &App) -> PathBuf {
    s.data.join(STATE_FILE)
}

fn load_state(s: &App) -> SavedState {
    let p = state_path(s);
    if p.exists() {
        fsx::read_json(&p).unwrap_or_default()
    } else {
        SavedState::default()
    }
}

fn save_state(s: &App, state: &SavedState) -> Result<()> {
    fsx::write_json(&state_path(s), state)
}

fn backup_dir(s: &App, record_id: &str) -> PathBuf {
    let safe: String = record_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    s.data.join("mod-translations").join(safe)
}

fn sanitize_name(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' }).collect()
}

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn file_sha(p: &Path) -> Option<String> {
    fs::read(p).ok().map(|b| sha(&b))
}

fn target_language(s: &App) -> String {
    let l = s.settings().language.to_lowercase();
    match l.as_str() {
        "en" => "en".into(),
        "de" => "de".into(),
        _ => "zh".into(),
    }
}

fn ai_configured(s: &App) -> bool {
    !s.settings().ai_api_key.trim().is_empty()
}

fn saved_is_active(saved: &SavedMod) -> bool {
    saved.files.iter().any(|f| {
        let p = Path::new(&f.path);
        file_sha(p).as_deref().is_some_and(|h| h == f.translated_sha256)
    })
}

/// A `zh-CN.json`, `locales/zh`, `chinese.txt` or similar file already ships the mod's Chinese text.
fn has_explicit_chinese_locale(rec: &Record) -> bool {
    rec.files.iter().any(|f| {
        let p = f.path.to_string_lossy().replace('\\', "/").to_lowercase();
        let base = f.path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let stem = f.path.file_stem().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        p.contains("/locales/zh") || p.contains("/locale/zh") || p.contains("/lang/zh") || p.contains("/language/zh")
            || p.contains("/zh-cn/") || p.contains("/zh_cn/") || p.contains("/zh/")
            || base.starts_with("zh-cn") || base.starts_with("zh_cn") || base.starts_with("zh-tw") || base.starts_with("zh_tw")
            || base == "zh.json" || base == "zh.txt" || base == "zh.ini" || base == "zh.lua" || base == "zh.luau"
            || stem == "chinese" || stem.contains("chinese") || stem.contains("简体") || stem.contains("中文")
    })
}

fn has_cjk(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}'))
}

fn skip_key(key: &str) -> bool {
    let k = key.trim().to_lowercase();
    matches!(
        k.as_str(),
        "id" | "key" | "keys" | "action" | "command" | "cmd" | "type" | "event" | "file" | "path" | "url" | "href" | "src"
            | "icon" | "image" | "img" | "color" | "colour" | "font" | "sound" | "audio" | "slot" | "mode" | "lang" | "locale"
            | "language" | "code" | "class" | "function" | "callback" | "require" | "script" | "version" | "author" | "sha"
            | "hash" | "checksum" | "uuid" | "guid" | "namespace" | "resource" | "binding" | "bind" | "shortcut" | "hotkey"
            | "keybind" | "keybinding" | "control" | "controls" | "format" | "pattern" | "regex" | "iconpath" | "texture"
            | "model" | "weapon" | "hashname"
    ) || k.ends_with("_id")
        || k.ends_with("id")
        || k.ends_with("_path")
        || k.ends_with("_url")
        || k.ends_with("_file")
        || k.ends_with("_key")
        || k.ends_with("_color")
}

/// Decide whether a string looks like something a player sees rather than a script identifier, path, URL,
/// key name, format template or hash.
fn is_translatable(text: &str) -> bool {
    let t = text.trim();
    if t.chars().count() < 2 || t.chars().count() > 400 {
        return false;
    }
    if has_cjk(t) {
        return false;
    }
    if t.contains('\r') || t.contains('\t') || t.contains('\\') {
        return false;
    }
    let letters = t.chars().filter(|c| c.is_ascii_alphabetic()).count();
    if letters < 2 {
        return false;
    }
    let low = t.to_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") || low.starts_with("www.") || low.starts_with("0x") || low.starts_with("rtx") {
        return false;
    }
    if t.contains("://") || t.contains('@') && !t.contains(' ') && t.contains('.') {
        return false;
    }
    if t.contains('/') || t.contains('\\') || t.contains("::") {
        // Paths and native names; a sentence with a slash is rare in mod UI.
        if !t.contains(' ') {
            return false;
        }
    }
    if t.contains('_') && !t.contains(' ') {
        return false;
    }
    if t.contains('=') || t.contains('{') || t.contains('}') && t.starts_with('{') {
        return false;
    }
    let has_space = t.contains(' ');
    if !has_space {
        // Single tokens: identifiers, code names, keys and hex values. A Capitalised word ("Professional")
        // or an all-caps UI label may be shown, so keep those.
        if t.len() > 24 {
            return false;
        }
        if t.contains('.') || t.contains(':') || t.contains(',') || t.contains('(') || t.contains(')') {
            return false;
        }
        let first = t.chars().next().unwrap_or(' ');
        let all_lower = t.chars().all(|c| !c.is_alphabetic() || c.is_lowercase());
        if all_lower && first.is_alphabetic() {
            return false;
        }
        // Key names such as F4, LB, Ctrl+S.
        if t.chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-') && t.chars().filter(|c| c.is_ascii_digit()).count() > 0 && t.len() <= 4 {
            return false;
        }
    } else {
        // Mostly punctuation / hex / numbers.
        let alnum = t.chars().filter(|c| c.is_ascii_alphanumeric()).count();
        if alnum * 2 < t.chars().count() {
            return false;
        }
        // Log prefixes and code-ish dotted names.
        if t.contains(" = ") || t.contains("==") || t.contains("~=") || t.contains("..") || t.contains("->") {
            return false;
        }
    }
    true
}

fn translate_inner(raw: &str, map: &HashMap<String, String>) -> Option<String> {
    if raw.is_empty() || raw != raw.trim() {
        let lead: String = raw.chars().take_while(|c| c.is_whitespace()).collect();
        let trail: String = raw.chars().rev().take_while(|c| c.is_whitespace()).collect::<String>().chars().rev().collect();
        let core = raw.trim();
        let to = map.get(core)?;
        return Some(format!("{lead}{to}{trail}"));
    }
    map.get(raw).cloned()
}

// ---- Lua / Luau string literals ---------------------------------------------------------------------

#[derive(Debug, Clone)]
enum StrKind {
    Quote(u8),
    Long(usize),
}

#[derive(Debug, Clone)]
struct StrSpan {
    start: usize,
    end: usize,
    inner: String,
    kind: StrKind,
}

fn long_bracket_open(bytes: &[u8], at: usize) -> Option<(usize, usize)> {
    if bytes.get(at) != Some(&b'[') {
        return None;
    }
    let mut j = at + 1;
    let mut level = 0;
    while bytes.get(j) == Some(&b'=') {
        level += 1;
        j += 1;
    }
    if bytes.get(j) == Some(&b'[') {
        Some((level, j + 1))
    } else {
        None
    }
}

fn lua_spans(src: &str) -> Vec<StrSpan> {
    let b = src.as_bytes();
    let n = b.len();
    let mut i = 0;
    let mut out = Vec::new();
    while i < n {
        if b[i] == b'-' && i + 1 < n && b[i + 1] == b'-' {
            // Comment: long or line.
            i += 2;
            if let Some((level, content)) = long_bracket_open(b, i) {
                let close = format!("]{}]", "=".repeat(level));
                if let Some(rel) = src[content..].find(&close) {
                    i = content + rel + close.len();
                    continue;
                }
            }
            while i < n && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b[i] == b'[' {
            if let Some((level, content)) = long_bracket_open(b, i) {
                let close = format!("]{}]", "=".repeat(level));
                if let Some(rel) = src[content..].find(&close) {
                    let end = content + rel + close.len();
                    out.push(StrSpan { start: i, end, inner: src[content..content + rel].to_string(), kind: StrKind::Long(level) });
                    i = end;
                    continue;
                }
            }
        }
        if b[i] == b'"' || b[i] == b'\'' {
            let quote = b[i];
            let start = i;
            let content = i + 1;
            let mut j = content;
            let mut closed = false;
            while j < n {
                if b[j] == b'\\' {
                    j += 2;
                    continue;
                }
                if b[j] == quote {
                    closed = true;
                    break;
                }
                if b[j] == b'\n' {
                    break;
                }
                j += 1;
            }
            if closed {
                out.push(StrSpan { start, end: j + 1, inner: src[content..j].to_string(), kind: StrKind::Quote(quote) });
                i = j + 1;
                continue;
            }
            i = content;
            continue;
        }
        i += 1;
    }
    out
}

/// The text a Lua string literal shows: long strings keep their content (backslashes are literal there),
/// quoted strings decode common Lua escapes (\" \' \\ \n \t \r \z) so they can be translated as text.
fn lua_text(sp: &StrSpan) -> String {
    match sp.kind {
        StrKind::Long(_) => sp.inner.clone(),
        StrKind::Quote(_) => {
            let mut out = String::with_capacity(sp.inner.len());
            let mut it = sp.inner.chars();
            while let Some(c) = it.next() {
                if c != '\\' {
                    out.push(c);
                    continue;
                }
                match it.next() {
                    Some('n') => out.push('\n'),
                    Some('r') => {}
                    Some('t') => out.push(' '),
                    Some('\\') => out.push('\\'),
                    Some('"') => out.push('"'),
                    Some('\'') => out.push('\''),
                    Some('z') => {
                        while matches!(it.clone().next(), Some(x) if x.is_whitespace()) {
                            it.next();
                        }
                    }
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            }
            out
        }
    }
}

fn collect_lua(src: &str) -> Vec<String> {
    lua_spans(src)
        .into_iter()
        .filter_map(|s| {
            let t = lua_text(&s);
            if is_translatable(&t) {
                Some(t.trim().to_string())
            } else {
                None
            }
        })
        .collect()
}

fn rewrite_lua(src: &str, map: &HashMap<String, String>) -> String {
    let spans = lua_spans(src);
    let mut out = src.to_string();
    for sp in spans.into_iter().rev() {
        let key = lua_text(&sp);
        let Some(to) = translate_inner(&key, map) else { continue };
        let safe = to.replace('\r', "");
        let rep = match sp.kind {
            StrKind::Quote(q) => {
                let mut body = String::with_capacity(safe.len() + 8);
                for c in safe.chars() {
                    match c {
                        '\\' => body.push_str("\\\\"),
                        '\n' => body.push_str("\\n"),
                        '\t' => body.push(' '),
                        c if c == q as char => {
                            body.push('\\');
                            body.push(c);
                        }
                        c => body.push(c),
                    }
                }
                format!("{}{}{}", q as char, body, q as char)
            }
            StrKind::Long(level) => {
                let eq = "=".repeat(level);
                let close = format!("]{eq}]");
                if safe.contains(&close) {
                    // The translation would close the long string early: leave it as the original text.
                    format!("[{eq}[{}]{eq}]", sp.inner)
                } else {
                    format!("[{eq}[{safe}]{eq}]")
                }
            }
        };
        out.replace_range(sp.start..sp.end, &rep);
    }
    out
}

// ---- JSON -------------------------------------------------------------------------------------------

fn json_collect(v: &Value, key: Option<&str>, out: &mut Vec<String>) {
    match v {
        Value::String(s) => {
            let skip = key.is_some_and(skip_key);
            if !skip && is_translatable(s) {
                out.push(s.clone());
            }
        }
        Value::Array(a) => a.iter().for_each(|x| json_collect(x, key, out)),
        Value::Object(o) => {
            for (k, x) in o {
                json_collect(x, Some(k), out);
            }
        }
        _ => {}
    }
}

fn json_rewrite(v: &mut Value, map: &HashMap<String, String>, key: Option<&str>) -> usize {
    match v {
        Value::String(s) => {
            if !key.is_some_and(skip_key) {
                if let Some(to) = map.get(s.trim()) {
                    if s == s.trim() {
                        *s = to.clone();
                        return 1;
                    }
                }
            }
            0
        }
        Value::Array(a) => a.iter_mut().map(|x| json_rewrite(x, map, key)).sum(),
        Value::Object(o) => {
            let mut n = 0;
            for (k, x) in o.iter_mut() {
                n += json_rewrite(x, map, Some(k));
            }
            n
        }
        _ => 0,
    }
}

// ---- INI / CFG / TOML -------------------------------------------------------------------------------

fn split_ini(line: &str) -> Option<(&str, &str)> {
    let no_comment = line.split_once(';').map(|(a, _)| a).unwrap_or(line);
    let no_comment = no_comment.split_once('#').map(|(a, _)| a).unwrap_or(no_comment);
    let eq = no_comment.find('=')?;
    Some((&no_comment[..eq], &no_comment[eq + 1..]))
}

fn collect_ini(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in src.lines() {
        let Some((k, v)) = split_ini(line) else { continue };
        if skip_key(k.trim()) {
            continue;
        }
        let v = v.trim().trim_matches(|c| c == '"' || c == '\'');
        if is_translatable(v) {
            out.push(v.to_string());
        }
    }
    out
}

fn rewrite_ini(src: &str, map: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while !rest.is_empty() {
        let (line, sep) = match rest.find('\n') {
            Some(i) => (&rest[..i], "\n"),
            None => (rest, ""),
        };
        let mut replaced: Option<String> = None;
        if let (Some((k, v)), Some(eq)) = (split_ini(line), line.find('=')) {
            if !skip_key(k.trim()) {
                let raw = v.trim().trim_matches(|c| c == '"' || c == '\'').trim();
                if let Some(to) = map.get(raw) {
                    let value_part = &line[eq + 1..];
                    let lead: String = value_part.chars().take_while(|c| c.is_whitespace()).collect();
                    let after_lead = value_part.trim_start();
                    let quote = after_lead.chars().next().filter(|c| *c == '"' || *c == '\'').map(|c| c.to_string()).unwrap_or_default();
                    let trail_len = value_part.len() - value_part.trim_end_matches(['\r', ' ', '\t']).len();
                    let trail_start = value_part.len().saturating_sub(trail_len);
                    let trail = if trail_start >= value_part.trim_start().len() { &value_part[trail_start..] } else { "" };
                    replaced = Some(format!("{}{}{}{}{}{}", &line[..eq + 1], lead, quote, to, quote, trail));
                }
            }
        }
        match replaced {
            Some(t) => out.push_str(&t),
            None => out.push_str(line),
        }
        out.push_str(sep);
        rest = &rest[line.len() + sep.len()..];
    }
    out
}

// ---- Markup (xml/html text nodes) -------------------------------------------------------------------

fn markup_parts(src: &str) -> Vec<(bool, String)> {
    // true = tag, false = text
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_tag = false;
    for ch in src.chars() {
        if ch == '<' {
            if !cur.is_empty() {
                parts.push((in_tag, std::mem::take(&mut cur)));
            }
            in_tag = true;
            cur.push(ch);
        } else if ch == '>' && in_tag {
            cur.push(ch);
            parts.push((true, std::mem::take(&mut cur)));
            in_tag = false;
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        parts.push((in_tag, cur));
    }
    parts
}

fn collect_markup(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip_depth = 0usize;
    for (is_tag, s) in markup_parts(src) {
        if is_tag {
            let low = s.to_lowercase();
            if low.starts_with("<script") || low.starts_with("<style") {
                skip_depth += 1;
            } else if low.starts_with("</script") || low.starts_with("</style") {
                skip_depth = skip_depth.saturating_sub(1);
            }
            continue;
        }
        if skip_depth == 0 && is_translatable(&s) {
            out.push(s.trim().to_string());
        }
    }
    out
}

fn rewrite_markup(src: &str, map: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(src.len());
    let mut skip_depth = 0usize;
    for (is_tag, s) in markup_parts(src) {
        if is_tag {
            let low = s.to_lowercase();
            if low.starts_with("<script") || low.starts_with("<style") {
                skip_depth += 1;
            } else if low.starts_with("</script") || low.starts_with("</style") {
                skip_depth = skip_depth.saturating_sub(1);
            }
            out.push_str(&s);
            continue;
        }
        if skip_depth == 0 {
            if let Some(to) = translate_inner(&s, map) {
                out.push_str(&to);
                continue;
            }
        }
        out.push_str(&s);
    }
    out
}

// ---- Plain text / Markdown --------------------------------------------------------------------------

fn collect_text(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut fenced = false;
    for line in src.lines() {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced || t.is_empty() || t.starts_with("![") || t.starts_with("http://") || t.starts_with("https://") {
            continue;
        }
        if is_translatable(t) {
            out.push(t.to_string());
        }
    }
    out
}

fn rewrite_text(src: &str, map: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    let mut fenced = false;
    while !rest.is_empty() {
        let (line, sep) = match rest.find('\n') {
            Some(i) => (&rest[..i], "\n"),
            None => (rest, ""),
        };
        let t = line.trim();
        let replaced = if t.starts_with("```") || t.starts_with("~~~") {
            fenced = !fenced;
            None
        } else if fenced || t.is_empty() || t.starts_with("![") || t.starts_with("http://") || t.starts_with("https://") {
            None
        } else {
            let lead: String = line.chars().take_while(|c| c.is_whitespace()).collect();
            let trail: String = line.chars().rev().take_while(|c| c.is_whitespace()).collect::<String>().chars().rev().collect();
            map.get(t).map(|to| format!("{lead}{to}{trail}"))
        };
        out.push_str(replaced.as_deref().unwrap_or(line));
        out.push_str(sep);
        rest = &rest[line.len() + sep.len()..];
    }
    out
}

// ---- Translation engines ----------------------------------------------------------------------------

fn placeholders(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' {
            let mut j = i + 1;
            while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '$') {
                j += 1;
            }
            if j < chars.len() && matches!(chars[j], 's' | 'd' | 'i' | 'f' | 'x' | 'X' | 'q' | '%') {
                out.push(chars[i..=j].iter().collect());
                i = j + 1;
                continue;
            }
        } else if chars[i] == '{' || chars[i] == '$' && chars.get(i + 1) == Some(&'{') {
            let open = if chars[i] == '$' { i + 1 } else { i };
            let mut j = open + 1;
            let mut found = None;
            while j < chars.len() && j - open <= 48 && !chars[j].is_whitespace() {
                if chars[j] == '}' {
                    found = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(end) = found {
                out.push(chars[i..=end].iter().collect());
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn placeholders_ok(src: &str, dst: &str) -> bool {
    let a = placeholders(src);
    let b = placeholders(dst);
    if a.is_empty() && b.is_empty() {
        return true;
    }
    let mut a = a;
    let mut b = b;
    a.sort();
    b.sort();
    a == b
}

async fn translate_chunk_ai(s: &App, chunk: &[String]) -> Result<Vec<String>> {
    ensure!(ai_configured(s), "尚未配置 AI API Key，无法使用 AI 辅助翻译");
    let sys = "你是 GTA6 模组的简体中文本地化引擎。用户会给出一个 JSON 字符串数组，每一项都是模组游戏内显示的文字（菜单、提示、对话、设置项等）。\
请把每一项翻译成自然、简洁的简体中文，并严格保持数组长度和顺序不变。\
要求：保留占位符（如 %s、%1$s、{0}、{name}、${var}）、转义字符、颜色代码、按键名称、URL 与纯标识符；不要翻译代码标识符；不要添加解释。\
只返回 JSON 字符串数组，例如 [\"译文1\",\"译文2\"]。";
    let user = serde_json::to_string(chunk)?;
    let reply = aichat::chat(s, vec![serde_json::json!({"role":"system","content":sys}), serde_json::json!({"role":"user","content":user})], Vec::new()).await?;
    let content = reply["choices"][0]["message"]["content"].as_str().ok_or_else(|| anyhow!("AI 没有返回翻译内容"))?;
    let trimmed = content.trim();
    let trimmed = trimmed.strip_prefix("```json").or_else(|| trimmed.strip_prefix("```")).unwrap_or(trimmed);
    let trimmed = trimmed.strip_suffix("```").unwrap_or(trimmed).trim();
    let start = trimmed.find('[');
    let end = trimmed.rfind(']');
    let body = match (start, end) {
        (Some(a), Some(b)) if b >= a => &trimmed[a..=b],
        _ => trimmed,
    };
    let v: Value = serde_json::from_str(body).map_err(|_| anyhow!("AI 返回的不是有效的 JSON 数组：{}", trimmed.chars().take(220).collect::<String>()))?;
    let arr = if let Some(a) = v.as_array() {
        a.clone()
    } else if let Some(a) = v.get("translations").and_then(|x| x.as_array()) {
        a.clone()
    } else {
        bail!("AI 返回格式不正确（需要字符串数组）");
    };
    ensure!(arr.len() == chunk.len(), "AI 返回的条目数（{}）与待翻译条数（{}）不一致，请重试", arr.len(), chunk.len());
    let mut out = Vec::with_capacity(arr.len());
    for x in arr {
        let t = x.as_str().ok_or_else(|| anyhow!("AI 返回的数组里有非字符串项"))?;
        out.push(t.trim().to_string());
    }
    Ok(out)
}

async fn translate_texts(s: &App, texts: &[String], mode: &str, engine: Option<&str>) -> Result<HashMap<String, String>> {
    let mut map = HashMap::new();
    if mode == "ai" {
        ensure!(ai_configured(s), "尚未配置 AI API Key，无法使用 AI 辅助翻译");
        for chunk in texts.chunks(40) {
            let got = translate_chunk_ai(s, chunk).await?;
            for (src, dst) in chunk.iter().zip(got.into_iter()) {
                if !dst.trim().is_empty() && dst != *src && placeholders_ok(src, &dst) {
                    map.insert(src.clone(), dst);
                }
            }
        }
    } else {
        let eng = engine.filter(|e| !e.is_empty() && *e != "auto");
        for chunk in texts.chunks(48) {
            let got = translate::or_translate_many(&s.net, chunk, "zh", eng).await;
            for (src, res) in chunk.iter().zip(got.into_iter()) {
                if let Some(t) = res {
                    let dst = t.text.trim().to_string();
                    if !dst.is_empty() && dst != *src && placeholders_ok(src, &dst) {
                        map.insert(src.clone(), dst);
                    }
                }
            }
        }
    }
    Ok(map)
}

// ---- Scanning and rewriting files -------------------------------------------------------------------

fn file_candidates(kind: Kind, text: &str) -> Vec<String> {
    match kind {
        Kind::Script => collect_lua(text),
        Kind::Json => {
            let mut out = Vec::new();
            if let Ok(v) = serde_json::from_str::<Value>(text) {
                json_collect(&v, None, &mut out);
            }
            out
        }
        Kind::Ini => collect_ini(text),
        Kind::Text => collect_text(text),
        Kind::Markup => collect_markup(text),
    }
}

fn rewrite_file(kind: Kind, text: &str, map: &HashMap<String, String>) -> Result<String> {
    Ok(match kind {
        Kind::Script => rewrite_lua(text, map),
        Kind::Json => {
            let mut v: Value = serde_json::from_str(text).map_err(|e| anyhow!("JSON 解析失败：{e}"))?;
            let n = json_rewrite(&mut v, map, None);
            if n == 0 {
                text.to_string()
            } else {
                let mut s = serde_json::to_string_pretty(&v)?;
                if text.ends_with('\n') {
                    s.push('\n');
                }
                s
            }
        }
        Kind::Ini => rewrite_ini(text, map),
        Kind::Text => rewrite_text(text, map),
        Kind::Markup => rewrite_markup(text, map),
    })
}

struct CandidateFile {
    path: PathBuf,
    kind: Kind,
    texts: Vec<String>,
}

/// File scan cache: record id + path -> (mtime secs, length, candidate strings). Invalidated whenever
/// the file's size or modification time changes, so repeated previews/scans of unchanged files are fast.
static SCAN_CACHE: LazyLock<Mutex<HashMap<String, (u64, u64, Vec<String>)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn scan_stamp(meta: &fs::Metadata) -> (u64, u64) {
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    (mtime, meta.len())
}

fn scan_record_files(rec: &Record, limit: usize) -> Vec<CandidateFile> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for f in &rec.files {
        if out.len() >= MOST_FILES {
            break;
        }
        let path = &f.path;
        if !seen.insert(path.clone()) {
            continue;
        }
        let Some(kind) = kind_of(path) else { continue };
        let Ok(meta) = fs::metadata(path) else { continue };
        if meta.len() > MOST_BYTES || meta.len() == 0 {
            continue;
        }
        let stamp = scan_stamp(&meta);
        let cache_key = format!("{}\u{1}{}", rec.id, path.to_string_lossy());
        let cached = SCAN_CACHE.lock().ok().and_then(|c| c.get(&cache_key).cloned()).filter(|(mt, len, _)| (*mt, *len) == stamp);
        let all_texts = if let Some((_, _, texts)) = cached {
            texts
        } else {
            let Ok(bytes) = fs::read(path) else { continue };
            let Ok(text) = String::from_utf8(bytes) else { continue };
            let texts: Vec<String> = file_candidates(kind, text.as_str()).into_iter().filter(|t| is_translatable(t)).collect();
            if let Ok(mut cache) = SCAN_CACHE.lock() {
                if cache.len() > 4000 {
                    cache.clear();
                }
                cache.insert(cache_key, (stamp.0, stamp.1, texts.clone()));
            }
            texts
        };
        if all_texts.is_empty() {
            continue;
        }
        let texts: Vec<String> = all_texts.into_iter().take(limit).collect();
        out.push(CandidateFile { path: path.clone(), kind, texts });
    }
    out
}

fn resolve(s: &App, key: &str) -> Result<Record> {
    let key = key.trim();
    ensure!(!key.is_empty(), "没有指定模组");
    let low = key.to_lowercase();
    let recs = s.library.load()?;
    recs.into_iter()
        .find(|r| r.id.eq_ignore_ascii_case(key) || r.info.uid.eq_ignore_ascii_case(key) || r.info.name.to_lowercase() == low || r.info.name.eq_ignore_ascii_case(key))
        .ok_or_else(|| anyhow!("没有找到已安装的模组「{key}」"))
}

fn report_for(s: &App, rec: &Record, state: &SavedState) -> Report {
    let lang = target_language(s);
    let ai_on = ai_configured(s);
    let memory_entries = state.memory.get(&rec.info.uid).map(|m| m.len()).unwrap_or(0);
    let base = |needs: bool, has: bool, by_mgr: bool, explicit: bool, translatable: usize, files: Vec<FileReport>, mode: Option<String>, backup_at: Option<String>, stale: bool| Report {
        record_id: rec.id.clone(),
        uid: rec.info.uid.clone(),
        name: rec.info.name.clone(),
        language: lang.clone(),
        needs_translation: needs,
        has_translation: has,
        translated_by_manager: by_mgr,
        explicit_locale: explicit,
        translatable,
        ai_configured: ai_on,
        files,
        mode,
        backup_at,
        stale,
        memory_entries,
    };
    if lang != "zh" {
        return base(false, true, false, false, 0, Vec::new(), None, None, false);
    }
    let saved_here = state.mods.get(&rec.id);
    let saved_stale = saved_here.is_some_and(|m| !saved_is_active(m));
    if let Some(saved) = saved_here {
        if !saved_stale {
            let files: Vec<FileReport> = saved
                .files
                .iter()
                .map(|f| {
                    let p = Path::new(&f.path);
                    FileReport {
                        path: f.path.clone(),
                        file: p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                        kind: kind_of(p).map(|k| k.id().to_string()).unwrap_or_else(|| "text".into()),
                        candidates: 0,
                        chinese: 0,
                        translated_by_manager: true,
                    }
                })
                .collect();
            return base(false, true, true, false, 0, files, Some(saved.mode.clone()), Some(saved.at.clone()), false);
        }
    }
    if has_explicit_chinese_locale(rec) {
        return base(false, true, false, true, 0, Vec::new(), None, None, false);
    }
    let scanned = scan_record_files(rec, MOST_TEXTS);
    let mut unique: HashSet<String> = HashSet::new();
    let mut chinese: HashSet<String> = HashSet::new();
    let mut files = Vec::new();
    for cf in &scanned {
        let mut fc = 0usize;
        let mut fzh = 0usize;
        let mut seen = HashSet::new();
        for t in &cf.texts {
            if !seen.insert(t.clone()) {
                continue;
            }
            if has_cjk(t) {
                fzh += 1;
                chinese.insert(t.clone());
            } else {
                fc += 1;
                unique.insert(t.clone());
            }
        }
        files.push(FileReport {
            path: cf.path.to_string_lossy().to_string(),
            file: cf.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            kind: cf.kind.id().to_string(),
            candidates: fc,
            chinese: fzh,
            translated_by_manager: false,
        });
    }
    let translatable = unique.len();
    let has = translatable == 0 && !chinese.is_empty() || (translatable > 0 && chinese.len() * 2 >= (translatable + chinese.len()));
    // After a mod update, files that were translated before can reappear in English. Keep it "needs
    // translation" and flag it as stale so the UI offers an incremental re-translation from memory.
    let needs = translatable > 0 && (!has || saved_stale);
    base(needs, has && !saved_stale, false, false, translatable, files, None, None, saved_stale)
}

#[tauri::command(async)]
pub fn mod_translate_list(s: Tauri<'_, App>) -> Res<Vec<Report>> {
    let recs = s.library.load().map_err(err_text)?;
    let state = load_state(&s);
    let mut out: Vec<Report> = recs.iter().map(|r| report_for(&s, r, &state)).collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(out)
}

#[tauri::command(async)]
pub fn mod_translate_scan(s: Tauri<'_, App>, id: String) -> Res<Report> {
    resolve(&s, &id).map(|rec| report_for(&s, &rec, &load_state(&s))).map_err(err_text)
}

#[tauri::command]
pub async fn mod_translate_run(s: Tauri<'_, App>, id: String, mode: Option<String>, engine: Option<String>, overrides: Option<HashMap<String, String>>) -> Res<RunResult> {
    run_inner(&s, id, mode, engine, overrides).await.map_err(err_text)
}

/// Unique translatable strings of a mod in file order, with the first file each string appears in.
fn unique_candidates(rec: &Record) -> Vec<(String, String, PathBuf, Kind)> {
    let scanned = scan_record_files(rec, MOST_TEXTS);
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for cf in &scanned {
        for t in &cf.texts {
            if !has_cjk(t) && seen.insert(t.clone()) {
                out.push((t.clone(), cf.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), cf.path.clone(), cf.kind));
                if out.len() >= MOST_TEXTS {
                    return out;
                }
            }
        }
    }
    out
}

/// Preview every translatable string with its translation, reusing this mod's translation memory and
/// only asking the engine/AI for strings not remembered yet. Nothing is written to mod files here.
#[tauri::command]
pub async fn mod_translate_preview(s: Tauri<'_, App>, id: String, mode: Option<String>, engine: Option<String>) -> Res<Preview> {
    preview_inner(&s, id, mode, engine).await.map_err(err_text)
}

async fn preview_inner(s: &App, id: String, mode: Option<String>, engine: Option<String>) -> Result<Preview> {
    let rec = resolve(s, &id)?;
    ensure!(target_language(s) == "zh", "当前界面语言不是中文，不需要翻译模组");
    let mode = mode.unwrap_or_else(|| "machine".into());
    ensure!(mode == "machine" || mode == "ai", "未知的翻译模式");
    if mode == "ai" {
        ensure!(ai_configured(s), "尚未配置 AI API Key，无法使用 AI 辅助翻译。请先在 AI 配置中填写 API Key，或选择普通翻译。");
    }
    if has_explicit_chinese_locale(&rec) {
        bail!("「{}」已自带中文语言文件，无需翻译", rec.info.name);
    }
    let cands = unique_candidates(&rec);
    ensure!(!cands.is_empty(), "「{}」没有找到可翻译的游戏内文字（可能是纯二进制模组）", rec.info.name);
    let mut state = load_state(s);
    let mut memory = state.memory.get(&rec.info.uid).cloned().unwrap_or_default();
    let missing: Vec<String> = cands.iter().map(|(t, _, _, _)| t.clone()).filter(|t| !memory.contains_key(t)).collect();
    if !missing.is_empty() {
        let fresh = translate_texts(s, &missing, &mode, engine.as_deref()).await?;
        for (k, v) in fresh {
            memory.insert(k, v);
        }
        // Keep what was learned even if the user closes the preview without applying it.
        if !memory.is_empty() {
            state.memory.insert(rec.info.uid.clone(), memory.clone());
            save_state(s, &state)?;
        }
    }
    let mut cached = 0usize;
    let items: Vec<PreviewItem> = cands
        .iter()
        .map(|(source, file, path, kind)| {
            let was_cached = !missing.iter().any(|m| m == source);
            if was_cached && memory.get(source).is_some() {
                cached += 1;
            }
            PreviewItem {
                file: file.clone(),
                path: path.to_string_lossy().to_string(),
                kind: kind.id().to_string(),
                source: source.clone(),
                translation: memory.get(source).cloned().unwrap_or_default(),
                cached: was_cached,
            }
        })
        .collect();
    Ok(Preview {
        record_id: rec.id.clone(),
        uid: rec.info.uid.clone(),
        name: rec.info.name.clone(),
        mode: mode.clone(),
        engine: if mode == "ai" { "ai".into() } else { engine.unwrap_or_else(|| "auto".into()) },
        strings: items.len(),
        cached,
        ai_configured: ai_configured(s),
        items,
    })
}

async fn run_inner(s: &App, id: String, mode: Option<String>, engine: Option<String>, overrides: Option<HashMap<String, String>>) -> Result<RunResult> {
    let rec = resolve(s, &id)?;
    let lang = target_language(s);
    ensure!(lang == "zh", "当前界面语言不是中文，不需要翻译模组");
    let mode = mode.unwrap_or_else(|| "machine".into());
    ensure!(mode == "machine" || mode == "ai", "未知的翻译模式");
    if mode == "ai" {
        ensure!(ai_configured(s), "尚未配置 AI API Key，无法使用 AI 辅助翻译。请先在 AI 配置中填写 API Key，或选择普通翻译。");
    }
    if has_explicit_chinese_locale(&rec) {
        bail!("「{}」已自带中文语言文件，无需翻译", rec.info.name);
    }
    let scanned = scan_record_files(&rec, MOST_TEXTS);
    let cands = unique_candidates(&rec);
    let unique: Vec<String> = cands.iter().map(|(t, _, _, _)| t.clone()).collect();
    ensure!(!unique.is_empty(), "「{}」没有找到可翻译的游戏内文字（可能是纯二进制模组）", rec.info.name);

    let mut state = load_state(s);
    let mut memory = state.memory.get(&rec.info.uid).cloned().unwrap_or_default();
    // User-edited translations from the preview take priority; invalid edits with changed placeholders are ignored.
    if let Some(edits) = &overrides {
        for (src, dst) in edits {
            let dst = dst.trim();
            if !dst.is_empty() && dst != src && placeholders_ok(src, dst) {
                memory.insert(src.clone(), dst.to_string());
            }
        }
    }
    let missing: Vec<String> = unique.iter().filter(|t| !memory.contains_key(*t)).cloned().collect();
    if !missing.is_empty() {
        let fresh = translate_texts(s, &missing, &mode, engine.as_deref()).await?;
        for (k, v) in fresh {
            memory.insert(k, v);
        }
    }
    let map: HashMap<String, String> = unique.iter().filter_map(|k| memory.get(k).map(|v| (k.clone(), v.clone()))).collect();
    ensure!(!map.is_empty(), "翻译引擎没有返回可用译文，请稍后重试或在设置中切换翻译引擎");
    state.memory.insert(rec.info.uid.clone(), memory);
    let reused = unique.len().saturating_sub(missing.len());
    let newly_translated = map.len().saturating_sub(reused);

    let dir = backup_dir(s, &rec.id);
    fs::create_dir_all(&dir).with_context(|| format!("无法创建备份目录 {}", dir.display()))?;
    let stale = state.mods.get(&rec.id).map(|m| !saved_is_active(m)).unwrap_or(true);
    let old_saved = state.mods.get(&rec.id).cloned();
    let mut saved_files: Vec<SavedFile> = Vec::new();
    let mut changed_names = Vec::new();
    let mut total_changed = 0usize;

    for (idx, cf) in scanned.iter().enumerate() {
        let original_bytes = fs::read(&cf.path).with_context(|| format!("无法读取 {}", cf.path.display()))?;
        let original = match String::from_utf8(original_bytes.clone()) {
            Ok(x) => x,
            Err(_) => continue,
        };
        let (bom, body) = match original.strip_prefix('\u{feff}') {
            Some(rest) => (true, rest),
            None => (false, original.as_str()),
        };
        let rewritten = match rewrite_file(cf.kind, body, &map) {
            Ok(x) => x,
            Err(_) => continue,
        };
        if rewritten == body {
            continue;
        }
        let final_text = if bom { format!("\u{feff}{rewritten}") } else { rewritten };
        let final_bytes = final_text.as_bytes();
        let backup = dir.join(format!("{}-{}.bak", idx, sanitize_name(&cf.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into()))));
        let existing = old_saved.as_ref().and_then(|m| m.files.iter().find(|f| f.path == cf.path.to_string_lossy()));
        let backup_str = if let Some(ex) = existing {
            if !stale && Path::new(&ex.backup).exists() {
                ex.backup.clone()
            } else {
                fs::write(&backup, &original_bytes).with_context(|| format!("无法备份 {}", cf.path.display()))?;
                backup.to_string_lossy().to_string()
            }
        } else {
            fs::write(&backup, &original_bytes).with_context(|| format!("无法备份 {}", cf.path.display()))?;
            backup.to_string_lossy().to_string()
        };
        fsx::write_atomic(&cf.path, final_bytes)?;
        saved_files.push(SavedFile {
            path: cf.path.to_string_lossy().to_string(),
            backup: backup_str,
            translated_sha256: sha(final_bytes),
        });
        total_changed += map.keys().filter(|k| cf.texts.iter().any(|t| t == *k)).count();
        changed_names.push(cf.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
    }
    ensure!(!saved_files.is_empty(), "没有写入任何译文（文件可能无法解析或已被修改）");
    let at = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let file_count = saved_files.len();
    state.mods.insert(rec.id.clone(), SavedMod { at: at.clone(), language: lang, mode: mode.clone(), files: saved_files });
    save_state(s, &state)?;
    let _ = total_changed;
    Ok(RunResult {
        record_id: rec.id.clone(),
        uid: rec.info.uid.clone(),
        name: rec.info.name.clone(),
        mode: mode.clone(),
        engine: if mode == "ai" { "ai".into() } else { engine.unwrap_or_else(|| "auto".into()) },
        files: changed_names,
        strings: unique.len(),
        translated: map.len(),
        reused,
        newly_translated,
        backup_dir: dir.to_string_lossy().to_string(),
        message: format!("已翻译 {} 条文本（其中沿用翻译记忆 {} 条、新译 {} 条）并写入 {} 个文件，原文件已备份，可随时还原", map.len(), reused, newly_translated, file_count),
    })
}

#[tauri::command(async)]
pub fn mod_translate_restore(s: Tauri<'_, App>, id: String) -> Res<RunResult> {
    restore_inner(&s, id).map_err(err_text)
}

fn restore_inner(s: &App, id: String) -> Result<RunResult> {
    let rec = resolve(s, &id)?;
    let mut state = load_state(s);
    let saved = state.mods.get(&rec.id).cloned().ok_or_else(|| anyhow!("这个模组没有管理器添加的翻译备份"))?;
    let mut restored = Vec::new();
    for f in &saved.files {
        let backup = Path::new(&f.backup);
        if backup.exists() {
            let bytes = fs::read(backup).with_context(|| format!("无法读取备份 {}", backup.display()))?;
            fsx::write_atomic(Path::new(&f.path), &bytes).with_context(|| format!("无法还原 {}", f.path))?;
            restored.push(Path::new(&f.path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
        }
    }
    state.mods.remove(&rec.id);
    save_state(s, &state)?;
    let _ = fs::remove_dir_all(backup_dir(s, &rec.id));
    Ok(RunResult {
        record_id: rec.id.clone(),
        uid: rec.info.uid.clone(),
        name: rec.info.name.clone(),
        mode: saved.mode.clone(),
        engine: "restore".into(),
        files: restored.clone(),
        strings: 0,
        translated: 0,
        reused: 0,
        newly_translated: 0,
        backup_dir: backup_dir(s, &rec.id).to_string_lossy().to_string(),
        message: format!("已还原 {} 个文件为翻译前的原文", restored.len()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lua_keeps_identifiers_and_rewrites_display_text() {
        let src = r#"
local EDITION = "no_honor"
local LOG = "no honor: "
local TIERS = {
    { id = "professional", name = "Professional" },
    { id = "hardened", name = "Hardened" },
}
local fmt = string.format("%s failed: %s", "menu", "Professional")
-- "Professional" in a comment is not touched
"#;
        let found = collect_lua(src);
        assert!(found.contains(&"Professional".to_string()));
        assert!(found.contains(&"Hardened".to_string()));
        assert!(!found.iter().any(|x| x == "no_honor"), "identifier must stay: {found:?}");
        assert!(!found.iter().any(|x| x.starts_with("string.format")), "code must stay: {found:?}");
        let mut map = HashMap::new();
        map.insert("Professional".to_string(), "职业罪犯".to_string());
        map.insert("Hardened".to_string(), "惯犯".to_string());
        let out = rewrite_lua(src, &map);
        assert!(out.contains("local EDITION = \"no_honor\""));
        assert!(out.contains("name = \"职业罪犯\""));
        assert!(out.contains("name = \"惯犯\""));
        assert!(out.contains("-- \"Professional\" in a comment"), "comment unchanged: {out}");
    }

    #[test]
    fn no_honor_script_if_present() {
        let p = Path::new(r"E:\BaiduNetdiskDownload\GTA6\qdq\tequila\scripts\no_honor.luau");
        if !p.exists() {
            return;
        }
        let src = fs::read_to_string(p).unwrap();
        let found = collect_lua(&src);
        assert!(found.iter().any(|x| x == "Professional"), "display tier names found: {found:?}");
        assert!(found.iter().any(|x| x == "Hardened"), "tier labels found: {found:?}");
        assert!(!found.iter().any(|x| x == "no_honor"), "internal edition stays");
        let mut map = HashMap::new();
        map.insert("Professional".to_string(), "职业罪犯".to_string());
        let out = rewrite_lua(&src, &map);
        assert!(out.contains("name = \"职业罪犯\""));
        assert!(out.contains("local EDITION = \"no_honor\""));
    }

    #[test]
    fn json_ini_markup_text_work() {
        let json = r#"{"id":"menu","title":"Open Menu","settings":{"name":"Settings"}}"#;
        let mut out = Vec::new();
        let v: Value = serde_json::from_str(json).unwrap();
        json_collect(&v, None, &mut out);
        out.sort(); assert_eq!(out, vec!["Open Menu".to_string(), "Settings".to_string()]);
        let mut map = HashMap::new();
        map.insert("Open Menu".to_string(), "打开菜单".to_string());
        map.insert("Settings".to_string(), "设置".to_string());
        let rewritten = rewrite_file(Kind::Json, json, &map).unwrap();
        let parsed: Value = serde_json::from_str(&rewritten).unwrap();
        assert_eq!(parsed["title"], "打开菜单");
        assert_eq!(parsed["id"], "menu");

        let ini = "name=Demo Mod\r\nkey=F4\r\nlabel = \"Hello World\"\r\n";
        let found = collect_ini(ini);
        assert_eq!(found, vec!["Demo Mod".to_string(), "Hello World".to_string()]);
        let mut im = HashMap::new();
        im.insert("Hello World".to_string(), "你好世界".to_string());
        let iout = rewrite_ini(ini, &im);
        assert!(iout.contains("label = \"你好世界\"\r\n"));

        let html = "<div title=\"Open\">Hello World <b>Settings</b></div>";
        assert!(collect_markup(html).contains(&"Hello World".to_string()));
        let mout = rewrite_markup(html, &im);
        assert!(mout.contains(">你好世界 <b>"));

        let txt = "# Title\nHello World\n```\nHello World\n```\n";
        assert_eq!(collect_text(txt), vec!["# Title".to_string(), "Hello World".to_string()]);
        let tout = rewrite_text(txt, &im);
        assert!(tout.contains("你好世界"));
        assert!(tout.contains("```\nHello World\n```"), "fenced code stays");
    }

    #[test]
    fn lua_escapes_and_long_strings_are_translated() {
        let src = "local a = \"Hello \\\"friend\\\"\\nSecond line\"\nlocal b = [[\nLong text\nsecond line\n]]\nlocal c = 'It\\'s fine'";
        let found = collect_lua(src);
        let expected = "Hello \"friend\"\nSecond line";
        assert!(found.contains(&expected.to_string()), "escaped quoted string decoded: {found:?}");
        assert!(found.contains(&"It's fine".to_string()), "{found:?}");
        assert!(found.iter().any(|x| x.contains("Long text") && x.contains("second line")), "long string kept: {found:?}");
        let mut map = HashMap::new();
        map.insert(expected.to_string(), "你好 \"朋友\"\n第二行".to_string());
        map.insert("It's fine".to_string(), "没问题".to_string());
        map.insert("Long text\nsecond line".to_string(), "长文本\n第二行".to_string());
        let out = rewrite_lua(src, &map);
        assert!(out.contains("\"你好 \\\"朋友\\\"\\n第二行\""), "escapes re-encoded: {out}");
        assert!(out.contains("'没问题'"), "{out}");
        assert!(out.contains("[[\n长文本\n第二行\n]]"), "long string rewritten: {out}");
    }
}
