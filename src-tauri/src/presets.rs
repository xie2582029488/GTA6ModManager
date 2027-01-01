//! Presets: a named snapshot of what is switched on — the mods, their load order, the game's key
//! bindings and the graphics settings files — brought back with one click and shareable as a code.
//!
//! Only the portable parts go into a share code: mod uids, loose file names, order by uid and the
//! text of the settings files. Absolute paths and the moment of saving stay on this PC.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

/// The code always starts with this, so a pasted text is recognised.
pub const CODE_PREFIX: &str = "G6P1.";
/// The most text one preset may hold, in bytes.
pub const MOST_TEXT: usize = 512 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PresetFile {
    /// What the file is: `bindings`, `runner_settings` or `launcher_settings`, with the data folder's name after a colon.
    pub key: String,
    pub label: String,
    /// Where it was read or is written on this PC. Never part of a share code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preset {
    pub name: String,
    pub at: String,
    /// Uids of the mods that were switched on.
    pub mods: Vec<String>,
    /// Their names as shown, for the list on the page.
    pub mod_names: Vec<String>,
    /// Names of switched-on files Palm has no install record of.
    pub loose: Vec<String>,
    pub vise: bool,
    /// Load order, by uid.
    pub order: Vec<String>,
    pub files: Vec<PresetFile>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Presets {
    pub presets: BTreeMap<String, Preset>,
}

/// What the presets page lists for one preset.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetInfo {
    pub name: String,
    pub at: String,
    pub mods: usize,
    pub mod_names: Vec<String>,
    pub files: Vec<String>,
    pub order: usize,
    pub vise: bool,
}

impl Preset {
    pub fn info(&self) -> PresetInfo {
        PresetInfo {
            name: self.name.clone(),
            at: self.at.clone(),
            mods: self.mods.len(),
            mod_names: self.mod_names.clone(),
            files: self.files.iter().map(|f| f.label.clone()).collect(),
            order: self.order.len(),
            vise: self.vise,
        }
    }
}

fn children(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    out.sort();
    out
}

/// The settings files that belong to a preset, as they lie on this PC right now.
/// - `bindings`: the game's key bindings (`bindings.ini` in the game folder)
/// - `runner_settings:<data folder>`: Tequila's graphics settings under the runner's `data`
/// - `launcher_settings:<data folder>`: Tequila launcher's own copy of them under `%APPDATA%\app.tequila.launcher\data`
pub fn discover(game_dir: Option<&Path>, runner_dir: &Path, appdata: Option<&Path>) -> Vec<(String, String, PathBuf)> {
    let mut out = vec![];
    if let Some(g) = game_dir {
        out.push(("bindings".to_string(), "游戏键位 · bindings.ini".to_string(), g.join("bindings.ini")));
    }
    for (base, key, what) in [
        (runner_dir.join("data"), "runner_settings", "画质设置 · 游戏内 settings.ini"),
        (appdata.map(|a| a.join("app.tequila.launcher").join("data")).unwrap_or_default(), "launcher_settings", "画质设置 · 启动器 settings.ini"),
    ] {
        for d in children(&base) {
            if let Some(name) = d.file_name().and_then(|n| n.to_str()) {
                out.push((format!("{key}:{name}"), what.to_string(), d.join("settings.ini")));
            }
        }
    }
    out
}

/// The files that exist right now with their text, for saving a preset.
pub fn capture_files(game_dir: Option<&Path>, runner_dir: &Path, appdata: Option<&Path>) -> Vec<PresetFile> {
    let mut out = vec![];
    for (key, label, path) in discover(game_dir, runner_dir, appdata) {
        let Ok(meta) = std::fs::metadata(&path) else { continue };
        if !meta.is_file() || meta.len() as usize > MOST_TEXT {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&path) {
            out.push(PresetFile { key, label, path: Some(path), text });
        }
    }
    out
}

/// A short, URL-safe code holding everything portable about a preset.
pub fn encode(p: &Preset) -> String {
    #[derive(Serialize)]
    struct File<'a> {
        k: &'a str,
        l: &'a str,
        t: &'a str,
    }
    #[derive(Serialize)]
    struct Code<'a> {
        v: u8,
        n: &'a str,
        m: &'a [String],
        l: &'a [String],
        s: bool,
        o: &'a [String],
        f: Vec<File<'a>>,
    }
    let code = Code {
        v: 1,
        n: &p.name,
        m: &p.mods,
        l: &p.loose,
        s: p.vise,
        o: &p.order,
        f: p.files.iter().map(|f| File { k: &f.key, l: &f.label, t: &f.text }).collect(),
    };
    format!("{CODE_PREFIX}{}", b64_encode(&serde_json::to_vec(&code).unwrap_or_default()))
}

/// Read a share code back into a preset. The name is kept from the code; the moment is now.
pub fn decode(code: &str) -> Result<Preset> {
    let trimmed = code.trim();
    let body = trimmed.strip_prefix(CODE_PREFIX).or_else(|| trimmed.strip_prefix(&CODE_PREFIX.to_ascii_lowercase())).context("这不是 GTA6 模组管理器的配置分享码（应以 G6P1. 开头）")?;
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        k: String,
        #[serde(default)]
        l: String,
        #[serde(default)]
        t: String,
    }
    #[derive(Deserialize)]
    struct Code {
        #[serde(default = "one")]
        v: u8,
        #[serde(default)]
        n: String,
        #[serde(default)]
        m: Vec<String>,
        #[serde(default)]
        l: Vec<String>,
        #[serde(default)]
        s: bool,
        #[serde(default)]
        o: Vec<String>,
        #[serde(default)]
        f: Vec<File>,
    }
    fn one() -> u8 {
        1
    }
    let bytes = b64_decode(body)?;
    let code: Code = serde_json::from_slice(&bytes).context("分享码内容损坏，无法读取")?;
    ensure!(code.v == 1, "这个分享码来自更新版本的 GTA6 模组管理器，请先更新");
    let mut total = 0usize;
    for f in &code.f {
        total += f.t.len();
    }
    ensure!(total <= MOST_TEXT, "分享码里的设置文件太大");
    ensure!(code.m.len() <= 500 && code.o.len() <= 500, "分享码里的内容太多");
    let name: String = code.n.trim().chars().take(40).collect();
    let mut mods = code.m;
    mods.retain(|m| !m.trim().is_empty());
    mods.dedup();
    Ok(Preset {
        name: if name.is_empty() { "导入的配置档".into() } else { name },
        at: chrono::Local::now().to_rfc3339(),
        mod_names: vec![],
        loose: code.l,
        mods,
        vise: code.s,
        order: code.o,
        files: code
            .f
            .into_iter()
            .filter(|f| !f.k.trim().is_empty())
            .map(|f| PresetFile { key: f.k, label: if f.l.is_empty() { "导入的设置文件".into() } else { f.l }, path: None, text: f.t })
            .collect(),
    })
}

/// A name made unique among the presets, by adding a number: "剧情" → "剧情 (2)".
pub fn unique_name(presets: &Presets, wanted: &str) -> String {
    let base: String = wanted.trim().chars().take(40).collect();
    if !presets.presets.contains_key(&base) {
        return base;
    }
    for n in 2..=999 {
        let try_name = format!("{base} ({n})");
        if !presets.presets.contains_key(&try_name) {
            return try_name;
        }
    }
    base
}

/// Check a preset name from the interface.
pub fn check_name(name: &str) -> Result<String> {
    let n = name.trim().to_string();
    ensure!(!n.is_empty() && n.chars().count() <= 40, "给配置档起个名字（最多 40 个字）");
    Ok(n)
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64url without the padding `=`.
pub fn b64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[n as usize & 63] as char);
        }
    }
    out
}

/// The reverse of [`b64_encode`].
pub fn b64_decode(text: &str) -> Result<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some(u32::from(c - b'A')),
            b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
            b'-' | b'+' => Some(62),
            b'_' | b'/' => Some(63),
            _ => None,
        }
    };
    let clean: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=').collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        if chunk.len() == 1 {
            bail!("分享码不完整");
        }
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            let v = val(*c).context("分享码里有无法识别的字符")?;
            n |= v << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_roundtrips_every_length() {
        for len in 0..=40usize {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 7 + 3) as u8).collect();
            let enc = b64_encode(&bytes);
            assert!(enc.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'), "url safe");
            assert_eq!(b64_decode(&enc).unwrap(), bytes, "len {len}");
        }
        assert_eq!(b64_encode(b"GTA6"), "R1RBNg");
        assert!(b64_decode("!!!").is_err());
    }

    #[test]
    fn a_preset_survives_a_trip_through_a_share_code() {
        let p = Preset {
            name: "帧率优先".into(),
            at: "2027-01-02T12:00:00+08:00".into(),
            mods: vec!["github:a/b".into(), "gta6mods:x".into()],
            mod_names: vec!["B".into(), "X".into()],
            loose: vec!["loose.asi".into()],
            vise: true,
            order: vec!["github:a/b".into()],
            files: vec![PresetFile {
                key: "bindings".into(),
                label: "游戏键位 · bindings.ini".into(),
                path: Some(PathBuf::from(r"D:\Game\bindings.ini")),
                text: "Sensitivity = 0.2\n".into(),
            }],
        };
        let code = encode(&p);
        assert!(code.starts_with("G6P1."));
        assert!(!code.contains("bindings.ini") && !code.contains("D:"), "no paths in the code");
        let back = decode(&code).unwrap();
        assert_eq!(back.name, p.name);
        assert_eq!(back.mods, p.mods);
        assert_eq!((back.loose.clone(), back.vise, back.order.clone()), (p.loose.clone(), true, p.order.clone()));
        assert_eq!(back.files.len(), 1);
        assert_eq!((back.files[0].key.as_str(), back.files[0].text.as_str(), back.files[0].path.clone()), ("bindings", "Sensitivity = 0.2\n", None));
        assert_eq!(back.mod_names.len(), 0, "names are rebuilt on this PC, not trusted from the code");
    }

    #[test]
    fn wrong_or_broken_codes_are_refused() {
        assert!(decode("hello").is_err());
        assert!(decode("G6P1.!!!").is_err());
        assert!(decode("G6P1.").is_err());
    }

    #[test]
    fn files_are_found_in_the_tequila_folders_and_the_game_folder() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let game = root.join("game");
        let runner = root.join("runner");
        let appdata = root.join("roam");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(runner.join("data").join("7952987A")).unwrap();
        std::fs::create_dir_all(appdata.join("app.tequila.launcher").join("data").join("7952987A")).unwrap();
        std::fs::write(game.join("bindings.ini"), "Sensitivity = 0.1\n").unwrap();
        std::fs::write(runner.join("data").join("7952987A").join("settings.ini"), "[picture]\nupscaler = dlss\n").unwrap();
        std::fs::write(appdata.join("app.tequila.launcher").join("data").join("7952987A").join("settings.ini"), "[picture]\nfps = 60\n").unwrap();
        let files = capture_files(Some(&game), &runner, Some(&appdata));
        let keys: Vec<&str> = files.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(keys, ["bindings", "runner_settings:7952987A", "launcher_settings:7952987A"]);
        assert!(files[1].text.contains("dlss"));
        // Every discovered file has a place to write back to.
        let targets: Vec<String> = discover(Some(&game), &runner, Some(&appdata)).into_iter().map(|(k, _, _)| k).collect();
        assert_eq!(targets, keys);
    }

    #[test]
    fn a_name_taken_gets_a_number() {
        let mut ps = Presets::default();
        ps.presets.insert("剧情".into(), Preset::default());
        assert_eq!(unique_name(&ps, "剧情"), "剧情 (2)");
        assert_eq!(unique_name(&ps, "画质"), "画质");
        assert!(check_name("  ").is_err());
        assert_eq!(check_name("  帧率  ").unwrap(), "帧率");
    }
}
