//! Vodka integration. Folder order, host rules and the on/off file names mirror Vodka's
//! own code (`apps/larp/src/mods.rs`, `launcher/src-tauri/src/mods.rs`) and VISE's
//! `docs/launcher-integration.md`, so a mod toggled here shows the same state in Vodka's
//! Mods page and the other way round.

use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{fsx, pe};

pub const GAME_EXE: &str = "game_scarlett_master.exe";
const PROXY: &str = "xinput1_4.dll";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Runner {
    pub exe: PathBuf,
    pub dir: PathBuf,
    /// True for `vodka*.exe`. Other larp-family runners share the loader but are not Vodka.
    pub is_vodka: bool,
    /// What to call it: Vodka, Shadder, LMB, Suspect or the exe's own name.
    pub name: String,
    /// Shadder's, LMB's or Suspect's own data folder, where its saves live.
    pub data_dir: Option<PathBuf>,
    pub version: Option<String>,
    /// A test build, such as a release candidate, going by its version or folder name.
    pub test: bool,
    /// Where new native mods go: the extra folder when one is set, else `mods` beside the exe.
    pub native_dir: PathBuf,
    /// Folders Vodka reads, in its order. The first copy of a file name wins.
    pub native_dirs: Vec<PathBuf>,
    pub native_disabled: Option<String>,
    pub launcher_config: Option<PathBuf>,
    pub vise: Option<Vise>,
    pub vicehook_native: bool,
    pub running: bool,
    pub warnings: Vec<String>,
    /// A mod folder the user chose without a supported runner. Palm only copies files into it.
    pub custom: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Vise {
    pub version: Option<String>,
    pub target_build: Option<String>,
    pub enabled: bool,
    pub plugins: String,
    pub scripts: String,
    pub has_luau: bool,
    pub has_vfs: bool,
    pub has_vicehook: bool,
    /// The runner's launcher brings this VISE and switches it, so Palm changes none of its files.
    pub own: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Slot {
    Native,
    Plugin,
    Script,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundMod {
    pub name: String,
    pub path: PathBuf,
    pub slot: Slot,
    pub enabled: bool,
    pub size: u64,
    /// A same-named file in an earlier folder is loaded instead of this one.
    pub shadowed: bool,
}

/// Mod packages the runner's own launcher keeps track of (Tequila's `ModLibrary\state.json`):
/// package id, title and the files it owns. Used to group and name mods added by the launcher
/// before GTA6 Mod Manager was ever used.
pub fn launcher_packages(r: &Runner) -> Vec<(String, String, Vec<PathBuf>)> {
    if r.name != TEQUILA {
        return vec![];
    }
    let json: Value = fsx::read_json(&r.dir.join("ModLibrary").join("state.json")).unwrap_or_default();
    let Some(packages) = json.get("packages").and_then(Value::as_object) else { return vec![] };
    let mut out = Vec::new();
    for (id, package) in packages {
        let title = package
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id.as_str())
            .to_string();
        let files: Vec<PathBuf> = package
            .get("files")
            .and_then(Value::as_object)
            .map(|files| {
                files
                    .keys()
                    .filter(|rel| !Path::new(rel).is_absolute())
                    .map(|rel| r.dir.join(rel.replace(['/', '\\'], std::path::MAIN_SEPARATOR_STR)))
                    .filter(|p| p.is_file())
                    .collect()
            })
            .unwrap_or_default();
        if !files.is_empty() {
            out.push((id.clone(), title, files));
        }
    }
    out
}

/// The parts of Vodka's `launcher-config.json` Palm reads. Palm never writes this file.
#[derive(Debug, Default, Clone)]
pub struct LauncherConfig {
    pub path: PathBuf,
    pub runner: Option<PathBuf>,
    pub game: Option<PathBuf>,
    pub mods_dir: Option<PathBuf>,
    pub data: Option<PathBuf>,
    pub native_disabled: bool,
}

pub fn launcher_config(roaming: &Path) -> Option<LauncherConfig> {
    read_config(roaming.join("app.skuza.vodka").join("launcher-config.json"))
}

/// The launcher settings that count for this runner. Vodka Continued's may lie beside its launcher, and else
/// where the original's are. Tequila's lie beside its launcher too, or in a folder of its own.
pub fn config_for(exe: &Path, roaming: &Path) -> Option<LauncherConfig> {
    let own = exe.parent().filter(|_| kind(exe).and_then(own_launcher).is_some()).and_then(|d| read_config(d.join("launcher-config.json")));
    // No program named there: the launcher starts the one beside it.
    let own = own.map(|c| LauncherConfig { runner: c.runner.or_else(|| Some(exe.to_path_buf())), ..c });
    own.filter(|c| c.runner.as_deref().is_some_and(|r| same_path(r, exe))).or_else(|| if kind(exe) == Some(TEQUILA) { tequila_config(roaming) } else { launcher_config(roaming) })
}

/// Tequila's launcher settings, unless it keeps them beside itself.
pub fn tequila_config(roaming: &Path) -> Option<LauncherConfig> {
    read_config(roaming.join("app.tequila.launcher").join("launcher-config.json"))
}

fn read_config(path: PathBuf) -> Option<LauncherConfig> {
    let json: Value = fsx::read_json(&path).ok()?;
    let dir = |k: &str| json["paths"][k].as_str().filter(|s| !s.is_empty()).map(PathBuf::from);
    json.is_object().then(|| LauncherConfig {
        runner: dir("larpExe"),
        game: dir("gameDir"),
        mods_dir: dir("modsDir"),
        data: dir("dataDir"),
        native_disabled: json["launch"]["disableNativeMods"] == true,
        path,
    })
}

pub fn is_runner_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".exe")
        && (n.starts_with("vodka") || n.starts_with("tequila") || n.starts_with("larp") || is_shadder(&n) || is_suspect_name(&n))
        // LMB's own tools are larp-baker.exe and larp-convert.exe, Tequila's tequila-mods.exe and tequila-native.exe,
        // which prepares its Native engine and starts it.
        && !["launcher", "setup", "update", "install", "crash", "baker", "convert", "tequila-mods", "tequila-native"].iter().any(|w| n.contains(w))
}

/// The version a runner's own folder names.
pub fn version_of(exe: &Path) -> Option<String> {
    let dir = exe.parent()?;
    match kind(exe) {
        Some(LMB) => lmb_version(dir),
        Some(SUSPECT) => return suspect_version(dir),
        Some(CNF) => cnf_version(dir),
        _ => None,
    }
    .or_else(|| version(dir))
}

fn cnf_version(dir: &Path) -> Option<String> {
    let home = cnf_home(dir)?;
    let re = regex::Regex::new(r"v?(\d+\.\d+\.\d+(?:-[0-9A-Za-z.]+)?)").ok()?;
    for file in ["CHANGELOG.md", "changelog.md", "BUILD.txt", "VERSION", "version.txt"] {
        if let Ok(t) = fs::read_to_string(home.join(file))
            && let Some(c) = re.captures(&t)
        {
            return Some(c[1].to_string());
        }
    }
    let json: Value = fsx::read_json(&home.join("bin").join("version.json")).unwrap_or_default();
    json["version"].as_str().map(|v| v.trim_start_matches('v').to_string()).filter(|v| !v.is_empty())
}

/// "Vodka", "Vodka Continued", "Tequila", "Shadder", "LMB" or "Suspect" from the exe's own name and place, even when the file is gone.
pub fn kind(exe: &Path) -> Option<&'static str> {
    let n = exe.file_name()?.to_str()?.to_ascii_lowercase();
    if n.starts_with("vodka") {
        Some(if n.contains("continued") { CONTINUED } else { "Vodka" })
    } else if n.starts_with("tequila") {
        Some(TEQUILA)
    } else if is_shadder(&n) {
        Some("Shadder")
    } else if n.starts_with("larp") && is_runner_name(&n) && lmb_home(exe.parent()?).is_some() {
        Some(LMB)
    } else if n == "larp.exe" && cnf_from_bin(exe.parent()?).is_some() {
        Some(CNF)
    } else if is_suspect_name(&n) && is_runner_name(&n) {
        Some(SUSPECT)
    } else {
        None
    }
}

/// Suspect, up to 2.4 VIctory Suspect. Its launcher is one program in any folder. Everything else is in its home,
/// where each version of its Classic engine has a folder of its own: `versions\v3.0.0\suspect-classic.exe`.
pub const SUSPECT: &str = "Suspect";
const SUSPECT_ENGINES: [&str; 2] = ["suspect-classic.exe", "victory-suspect.exe"];
/// Since 3.0 there is a second engine, in one folder for every version: `native\suspect-native.exe` prepares the
/// game and starts `native\native\suspect-native.exe`, which it made and which is the runner.
const SUSPECT_NATIVE: &str = "suspect-native.exe";

fn is_suspect_name(lower: &str) -> bool {
    lower.starts_with("victory-suspect") || lower.starts_with("suspect-classic") || lower == SUSPECT_NATIVE
}

/// The Classic engine in a version's folder, under the name that version has.
pub fn suspect_classic(dir: &Path) -> Option<PathBuf> {
    SUSPECT_ENGINES.iter().map(|n| dir.join(n)).find(|e| e.is_file())
}

pub fn is_suspect_native(exe: &Path) -> bool {
    exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case(SUSPECT_NATIVE))
}

/// Suspect Native's own starter, which also prepares shaders after the game was closed. It is not the game.
pub fn is_suspect_starter(exe: &Path) -> bool {
    is_suspect_native(exe) && !exe.parent().and_then(Path::parent).is_some_and(is_native_dir)
}

fn is_native_dir(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("native"))
}

pub fn is_suspect_launcher(path: &Path) -> bool {
    path.file_name().is_some_and(|n| {
        let n = n.to_string_lossy().to_ascii_lowercase();
        (n.starts_with("victory-suspect") || n.starts_with("suspect")) && n.contains("launcher") && n.ends_with(".exe")
    })
}

/// Suspect's home as its launcher finds it.
pub fn suspect_root(local: &Path) -> PathBuf {
    if let Some(set) = ["SUSPECT_HOME", "VICTORY_SUSPECT_HOME"].iter().find_map(|v| env::var_os(v).map(PathBuf::from).filter(|p| p.is_absolute())) {
        return set;
    }
    let (new, old) = (local.join("Suspect"), local.join("VIctorySuspect"));
    // The user chose another folder in the launcher.
    if let Ok(text) = fs::read_to_string(new.join("home.txt")) {
        let chosen = PathBuf::from(text.trim_start_matches('\u{feff}').trim());
        if chosen.is_absolute() {
            return chosen;
        }
    }
    // Its launcher gives the old folder the new name once, unless something is in the way.
    let used = |d: &Path| ["versions", "data", "native"].iter().any(|n| d.join(n).is_dir());
    if used(&old) && !(renamed_suspect(&new) && used(&new)) { old } else { new }
}

/// Whether a launcher from 3.0 on looks after this home. It brings no VISE and has no switch for it.
pub fn renamed_suspect(home: &Path) -> bool {
    home.join("launcher").join("home.lock").is_file()
}

/// The home an engine's folder belongs to. An engine kept elsewhere uses the usual one.
pub fn suspect_home(dir: &Path) -> PathBuf {
    if let Some(up) = dir.parent().filter(|_| is_native_dir(dir)) {
        return up.parent().filter(|_| is_native_dir(up)).unwrap_or(up).to_path_buf();
    }
    let versions = dir.parent().filter(|v| v.file_name().is_some_and(|n| n.eq_ignore_ascii_case("versions")));
    versions.and_then(Path::parent).map_or_else(|| suspect_root(&env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default()), Path::to_path_buf)
}

/// What Palm reads from the launcher's `config.json`. Only `suspect` writes to it: the menu switch.
#[derive(Debug)]
pub struct SuspectConfig {
    pub game: Option<PathBuf>,
    selected: String,
    native: bool,
    /// VISE, which the launcher calls the menu in the game: every start puts it there, or parks it.
    pub menu: bool,
}

pub fn suspect_config(home: &Path) -> SuspectConfig {
    let json: Value = fsx::read_json(&home.join("launcher").join("config.json")).unwrap_or_default();
    SuspectConfig {
        game: json["game_dir"].as_str().filter(|s| !s.is_empty()).map(PathBuf::from),
        selected: json["selected"].as_str().unwrap_or_default().into(),
        native: json["engine"] == "native",
        menu: json["mod_menu"] != false && !renamed_suspect(home),
    }
}

/// The engine the launcher starts: Native when it is chosen or alone, else the chosen version of Classic, else the
/// newest one installed, by its own order. Native counts once it has made the game's program, at its first start.
pub fn suspect_engine(home: &Path) -> Option<PathBuf> {
    let SuspectConfig { selected: chosen, native: wanted, .. } = suspect_config(home);
    let native = Some(home.join("native").join("native").join(SUSPECT_NATIVE)).filter(|e| e.is_file());
    if wanted && native.is_some() {
        return native;
    }
    let mut all: Vec<(String, PathBuf, Value)> = fs::read_dir(home.join("versions"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
        .filter(|(tag, _)| tag.starts_with('v'))
        .filter_map(|(tag, dir)| Some((tag, suspect_classic(&dir)?, dir)))
        .map(|(tag, exe, dir)| (tag, exe, fsx::read_json(&dir.join("suspect-install.json")).unwrap_or_default()))
        .collect();
    // An engine that reads suspect.toml is newer than one that does not, whatever its number.
    all.sort_by(|(at, _, a), (bt, _, b)| {
        let toml = |v: &Value| v["settings"] == "suspect.toml";
        let version = |v: &Value, tag: &str| v["version"].as_str().filter(|s| !s.is_empty()).unwrap_or(tag).to_string();
        toml(b).cmp(&toml(a)).then_with(|| semver(&version(b, bt)).cmp(&semver(&version(a, at)))).then_with(|| b["installed"].as_u64().cmp(&a["installed"].as_u64()))
    });
    let at = all.iter().position(|(tag, ..)| *tag == chosen).unwrap_or(0);
    (at < all.len()).then(|| all.swap_remove(at).1).or(native)
}

/// A version in the launcher's order: a pre-release comes before its release.
pub fn semver(v: &str) -> (Vec<u64>, bool, Vec<(u64, String)>) {
    let (core, pre) = v.trim_start_matches('v').split_once('-').unwrap_or((v.trim_start_matches('v'), ""));
    let part = |p: &str| p.parse().map_or_else(|_| (u64::MAX, p.to_string()), |n| (n, String::new()));
    (core.split('.').map(|p| p.parse().unwrap_or(0)).collect(), pre.is_empty(), pre.split('.').filter(|p| !p.is_empty()).map(part).collect())
}

/// The version its launcher noted, else the one its folder is named after.
fn suspect_version(dir: &Path) -> Option<String> {
    let native = dir.parent().filter(|up| is_native_dir(dir) && is_native_dir(up)).map(|up| up.join("suspect-native.json"));
    let json: Value = fsx::read_json(&native.unwrap_or_else(|| dir.join("suspect-install.json"))).unwrap_or_default();
    let tag = || dir.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| n.starts_with('v') && n[1..].starts_with(|c: char| c.is_ascii_digit()));
    json["version"].as_str().filter(|v| !v.is_empty()).map(str::to_owned).or_else(tag).map(|v| v.trim_start_matches('v').to_string())
}

/// What the user picked, as the runner Palm manages and the launcher that starts it. Suspect is
/// chosen by its launcher, which says nothing about where its engine is.
pub fn picked(exe: PathBuf, local: &Path) -> Result<(PathBuf, Option<PathBuf>)> {
    if !is_suspect_launcher(&exe) {
        let known = known_as(exe.clone());
        if exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case(CNF_LAUNCHER)) {
            ensure!(known != exe, "CNF's game engine is not in bin\\larp.exe yet. Open Americas Launcher / CNF's launcher once to install the CNF runner, then choose it again.");
        }
        if let Some((name, program, _)) = LIKE_VODKA.iter().find(|l| kind(&known) == Some(l.0)) {
            ensure!(known == exe || there(&known), "{program} is not beside this launcher. Extract the whole {name} download into one folder, then choose the launcher again.");
        }
        ensure!(known == exe || there(&known), NOT_SET_UP);
        return Ok((known, None));
    }
    ensure!(exe.is_file(), "{} does not exist or cannot be opened", exe.display());
    let engine = suspect_engine(&suspect_root(local)).context("Suspect has no engine yet. Open its launcher once, let it install the engine, then choose it again.")?;
    Ok((engine, Some(exe)))
}

/// Vodka is discontinued and set up as a custom runner. Palm still knows its layout, so for a folder that
/// holds it that is used: as a plain folder, native mods would land beside vodka.exe, where nothing loads them.
/// Vodka Continued and Tequila have the same layout, and come first where they lie beside it.
pub fn vodka_in(dir: &Path) -> Option<PathBuf> {
    if !is_custom(dir) {
        return None;
    }
    let mut all: Vec<PathBuf> = fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| matches!(kind(p), Some("Vodka" | CONTINUED | TEQUILA)) && is_runner_name(&p.file_name().unwrap_or_default().to_string_lossy()) && p.is_file()).collect();
    all.sort_by_key(|p| (kind(p) != Some("Vodka"), p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("vodka.exe")), p.clone()));
    all.pop()
}

/// larp-more-better, by the short name its own launcher uses.
pub const LMB: &str = "LMB";
/// Others carry Vodka on under this name, with the same layout. Palm supports it; the original is discontinued.
pub const CONTINUED: &str = "Vodka Continued";
const CONTINUED_EXE: &str = "vodka-continued.exe";
pub const CONTINUED_LAUNCHER: &str = "vodka-continued-launcher.exe";
/// Built on Vodka and VK, with Vodka's layout and launcher settings. Its second engine, Native, loads the same
/// `mods` folder and the VISE beside `tequila.exe`, so one copy of each mod serves both.
pub const TEQUILA: &str = "Tequila";
/// CNF / LarpCity. The engine is `Larp\bin\larp.exe`, the game mods sit in `Larp\mods`, and
/// VISE lives beside the engine in `Larp\bin`. Its launcher, when present, is in `Larp\`.
pub const CNF: &str = "CNF";
pub const CNF_LAUNCHER: &str = "larpcity-launcher.exe";
/// Runners with a launcher like Vodka's beside them: name, program, launcher.
const LIKE_VODKA: [(&str, &str, &str); 2] = [(CONTINUED, CONTINUED_EXE, CONTINUED_LAUNCHER), (TEQUILA, "tequila.exe", "tequila-launcher.exe")];

/// The launcher beside this runner, if it is one that works like Vodka's.
pub fn own_launcher(runner: &str) -> Option<&'static str> {
    LIKE_VODKA.iter().find(|l| l.0 == runner).map(|l| l.2)
}

/// Tequila's launcher keeps its switches for mods in files: all off, its safe mode, or its Vanilla profile.
fn tequila_off(dir: &Path, mods: &[PathBuf]) -> bool {
    let library: Value = fsx::read_json(&dir.join("ModLibrary").join("state.json")).unwrap_or_default();
    library["safe"] == true || library["active"] == "Vanilla" || mods.iter().any(|d| d.join("all-off.txt").is_file())
}

/// CNF's home is the folder above `bin`, holding `mods`, `data` and optionally the launcher.
/// For an exe in `bin`, the folder must look like LarpCity rather than LMB's old `bin`.
fn cnf_from_bin(dir: &Path) -> Option<PathBuf> {
    let home = dir.parent().filter(|_| dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin")))?;
    let marker = [CNF_LAUNCHER, "series-x.cmd", "series-s.cmd", "configure.cmd", "launch.cmd"].iter().any(|f| home.join(f).is_file());
    (marker || home.file_name().is_some_and(|n| n.eq_ignore_ascii_case("larp"))).then(|| home.to_path_buf())
}

pub fn cnf_home(dir: &Path) -> Option<PathBuf> {
    if dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin")) {
        return cnf_from_bin(dir);
    }
    dir.join("bin").join("larp.exe").is_file().then(|| dir.to_path_buf())
}

pub const LMB_LAUNCHER: &str = "larp-launcher.exe";

/// The folder of LMB's launcher, settings and saves, for the folder of either engine. The older one is in
/// `bin`; since 0.9 LMB's setup makes one `larp.exe` beside the launcher, and that one looks for mods and
/// VISE beside itself, not in `bin`. A `bin` that is gone is judged by its name alone.
pub fn lmb_home(dir: &Path) -> Option<PathBuf> {
    if let Some(home) = dir.parent().filter(|_| dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin")))
        && ([LMB_LAUNCHER, "lmb.toml", r"bin\version.json"].iter().any(|f| home.join(f).is_file()) || !dir.is_dir())
    {
        return Some(home.to_path_buf());
    }
    dir.join(LMB_LAUNCHER).is_file().then(|| dir.to_path_buf())
}

const NOT_SET_UP: &str = "LMB has not set up the game yet. Open its launcher, finish Native Setup, then choose it again.";

/// The engine LMB's setup made beside its launcher, which then starts that one.
fn lmb_new(dir: &Path) -> Option<PathBuf> {
    let home = lmb_home(dir)?;
    Some(home.join("larp.exe")).filter(|e| e.is_file() && home.join(LMB_LAUNCHER).is_file())
}

/// Vodka Continued has a second, experimental renderer in a program of its own: `native\\vodka-native.exe`. It is the
/// same runner. So is Tequila's Native engine: `native\\tequila.exe`, and `tequila-native.exe` beside it.
fn second_renderer(exe: &Path) -> Option<PathBuf> {
    let native = exe.parent().filter(|d| is_native_dir(d))?;
    let main = match exe.file_name()?.to_string_lossy().to_ascii_lowercase().as_str() {
        "vodka-native.exe" => CONTINUED_EXE,
        "tequila.exe" | "tequila-native.exe" => "tequila.exe",
        _ => return None,
    };
    Some(native.parent()?.join(main)).filter(|e| e.is_file())
}

/// The engine that runs when this one is chosen. For anything of LMB, also its launcher, that is the one the launcher starts.
pub fn known_as(exe: PathBuf) -> PathBuf {
    let name = exe.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if name == CNF_LAUNCHER {
        if let Some(engine) = exe.parent().and_then(cnf_home).map(|h| h.join("bin").join("larp.exe")).filter(|e| e.is_file()) {
            return engine;
        }
    }
    if let Some((_, program, _)) = LIKE_VODKA.iter().find(|l| l.2 == name) {
        return exe.with_file_name(program);
    }
    if let Some(main) = second_renderer(&exe) {
        return main;
    }
    if is_suspect_starter(&exe) {
        return Some(exe.with_file_name("native").join(SUSPECT_NATIVE)).filter(|e| e.is_file()).unwrap_or(exe);
    }
    let Some(dir) = exe.parent().filter(|_| name == LMB_LAUNCHER || kind(&exe) == Some(LMB)) else { return exe };
    match lmb_new(dir) {
        Some(new) => new,
        None if dir.join(LMB_LAUNCHER).is_file() => dir.join("bin").join("larp.exe"),
        None => exe,
    }
}

/// The place of LMB's other engine, whether or not it is there: mods may still lie beside it.
pub fn lmb_other(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent().filter(|_| kind(exe) == Some(LMB))?;
    let home = lmb_home(dir)?;
    Some(if same_path(&home, dir) { home.join("bin") } else { home }.join("larp.exe"))
}

/// Whether the runner is still there.
pub fn there(exe: &Path) -> bool {
    exe.is_file()
}

/// Whether a file or folder name says it is the build for LMB, which is a larp runner.
pub fn names_lmb(name: &str) -> bool {
    name.to_ascii_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).any(|w| ["lmb", "larp", "larpmorebetter"].contains(&w))
}

/// Whether a file or folder name says it is the build made for this runner. Vodka's is the usual one.
pub fn names_own(runner: &str, file: &str) -> bool {
    match runner {
        LMB => names_lmb(file),
        CONTINUED => file.to_ascii_lowercase().replace(|c: char| !c.is_ascii_alphanumeric(), "").contains("vodkacontinued"),
        TEQUILA => file.to_ascii_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == "tequila"),
        SUSPECT => file.to_ascii_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).any(|w| ["suspect", "victorysuspect"].contains(&w)),
        CNF => file.to_ascii_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).any(|w| ["cnf", "larpcity"].contains(&w)),
        _ => false,
    }
}

/// The `key = value` lines under `[section]` of LMB's `lmb.toml`, texts without their quotes.
/// shortcut: one value per line, as LMB writes it; use a TOML parser if it starts to write more.
pub fn toml_section(text: &str, section: &str) -> Vec<(String, String)> {
    let mut here = false;
    let mut out = vec![];
    for line in text.lines().map(str::trim) {
        if let Some(head) = line.strip_prefix('[') {
            here = head.split(']').next().is_some_and(|s| s.trim() == section);
        } else if let Some((k, v)) = line.split_once('=').filter(|_| here && !line.starts_with('#')) {
            let v = v.trim();
            let value = match v.chars().next() {
                Some('\'') => v[1..].split('\'').next().unwrap_or_default().to_string(),
                // A basic string escapes like JSON does.
                Some('"') => serde_json::Deserializer::from_str(v).into_iter::<String>().next().and_then(Result::ok).unwrap_or_default(),
                _ => v.split('#').next().unwrap_or_default().trim().to_string(),
            };
            out.push((k.trim().trim_matches(['"', '\'']).to_string(), value));
        }
    }
    out
}

fn toml_value(text: &str, section: &str, key: &str) -> Option<String> {
    toml_section(text, section).into_iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v)
}

/// What Palm reads from `lmb.toml`. Palm never writes this file.
#[derive(Debug, Default)]
pub struct LmbConfig {
    pub game: Option<PathBuf>,
    /// The launcher's first setup is finished, so it can start the game by itself.
    pub ready: bool,
    /// Why LMB starts without native mods.
    no_mods: Option<&'static str>,
    /// Where the saves are. None: the folder all larp builds share.
    data: Option<PathBuf>,
}

pub fn lmb_config(home: &Path) -> LmbConfig {
    let text = fs::read_to_string(home.join("lmb.toml")).unwrap_or_default();
    let game = toml_value(&text, "meta", "game_dir").filter(|v| !v.trim().is_empty()).map(|v| PathBuf::from(v.trim()));
    LmbConfig {
        // The setting may name the game's exe instead of its folder.
        game: game.map(|g| if g.is_file() { g.parent().unwrap_or(&g).to_path_buf() } else { g }),
        ready: toml_value(&text, "meta", "setup_done").as_deref() == Some("true"),
        no_mods: if toml_value(&text, "mods", "clean_launch").as_deref() == Some("true") {
            Some("Clean Session is on in LMB's launcher, so the game starts without mods.")
        } else if toml_value(&text, "overrides", "LARP_NO_MODS").as_deref() == Some("1") {
            Some("LARP_NO_MODS=1 is set in LMB's launcher, so it loads no native mods.")
        } else {
            None
        },
        // LMB drops the variable when the override is empty, and the engine then uses the shared folder.
        data: match toml_value(&text, "overrides", "LARP_DATA_DIR") {
            Some(v) if v.is_empty() => None,
            Some(v) if Path::new(&v).is_absolute() => Some(v.into()),
            _ => Some(home.join("data")),
        },
    }
}

fn lmb_version(dir: &Path) -> Option<String> {
    if lmb_home(dir).is_some_and(|h| same_path(&h, dir)) { lmb_release(dir) } else { lmb_noted(&dir.join("version.json")) }
}

/// The version LMB's launcher and its files are from, since 0.9.
fn lmb_release(dir: &Path) -> Option<String> {
    lmb_noted(&lmb_home(dir)?.join("release-manifest.json"))
}

fn lmb_noted(file: &Path) -> Option<String> {
    let json: Value = fsx::read_json(file).ok()?;
    json["version"].as_str().map(|v| v.trim_start_matches('v').to_string()).filter(|v| !v.is_empty())
}

/// Shadder's engine (`engine\shadder-v11-engine.exe`) is a Vodka-based runner with the same mod folders.
fn is_shadder(lower: &str) -> bool {
    lower.starts_with("shadder") && lower.contains("engine")
}

/// `DataDir` from Shadder's `shadder-*.ini`, one folder above the engine.
fn shadder_data(dir: &Path) -> Option<PathBuf> {
    let top = dir.parent()?;
    let ini = fs::read_dir(top).ok()?.flatten().map(|e| e.path()).find(|p| {
        let n = p.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        n.starts_with("shadder") && n.ends_with(".ini")
    })?;
    let text = fs::read_to_string(ini).ok()?;
    let v = text.lines().find_map(|l| l.trim().strip_prefix("DataDir=").map(str::trim))?;
    Some(PathBuf::from(v)).filter(|p| p.is_absolute())
}

pub fn validate_exe(exe: &Path) -> Result<PathBuf> {
    ensure!(exe.is_absolute(), "Choose a full path to the runner's program");
    let name = exe.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    ensure!(
        !name.to_ascii_lowercase().starts_with("shadder") || is_runner_name(name),
        "That is Shadder's launcher. Choose engine\\shadder-v11-engine.exe in the same folder instead."
    );
    ensure!(!name.eq_ignore_ascii_case(LMB_LAUNCHER), "That is LMB's launcher. Choose larp.exe in the bin folder beside it instead.");
    ensure!(!name.eq_ignore_ascii_case(CNF_LAUNCHER), "That is CNF's launcher. Choose larp.exe in the Larp\\bin folder beside it instead.");
    ensure!(
        is_runner_name(name),
        "{name} is not a supported runner. Choose Shadder's engine program, larp-launcher.exe, larp.exe (CNF), vodka-continued.exe, tequila.exe or Suspect's launcher."
    );
    ensure!(there(exe) || !(kind(exe) == Some(LMB) && exe.parent().and_then(lmb_home).is_some_and(|h| h.join(LMB_LAUNCHER).is_file())), NOT_SET_UP);
    ensure!(there(exe), "{} does not exist or cannot be opened", exe.display());
    let dir = exe.parent().context("Runner has no folder")?;
    ensure!(
        !dir.join(GAME_EXE).exists() || dir.join("SDL3.dll").exists(),
        "This folder holds only the game. Choose the folder where the runner is installed."
    );
    Ok(dir.to_path_buf())
}

/// Read the game build from the manifest shipped beside the game. `None` means unknown.
pub fn game_build(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join("MicrosoftGame.Config")).ok()?;
    let re = regex::Regex::new(r#"<Identity[^>]*\sVersion="([\d.]+)""#).unwrap();
    Some(re.captures(&text)?[1].to_string())
}

pub fn validate_game(dir: &Path) -> Result<()> {
    ensure!(dir.is_dir(), "{} does not exist or cannot be opened", dir.display());
    ensure!(
        dir.join(GAME_EXE).is_file(),
        "{GAME_EXE} is not in this folder. Choose the folder that holds it."
    );
    Ok(())
}

/// Vodka stamps no version into its exe. The launcher notes the tag it installed: in `.al-release.txt`
/// beside the exe of a downloaded release (3.5.4 on), in `.launcher-source` at the source root of
/// one it built. Either names a release candidate in full (0.9.0-rc.4).
/// Otherwise the changelog's first release heading is the only local source, beside the exe in
/// a release or at the source root of a local build; it names a candidate as its release (0.9.0).
fn version(dir: &Path) -> Option<String> {
    let number = r"v?(\d+\.\d+\.\d+(?:-[0-9A-Za-z.]+)?)";
    let read = |file: &str, re: &str| {
        let re = regex::Regex::new(re).unwrap();
        dir.ancestors().take(3).find_map(|d| Some(re.captures(&fs::read_to_string(d.join(file)).ok()?)?[1].to_string()))
    };
    let tag = format!(r"(?m)^tag={number}\s*$");
    // Vodka Continued writes "## 1.1.4 Beta 1 - ..." over a test version.
    let logged = || read("CHANGELOG.md", r"(?m)^## v?(\d+\.\d+\.\d+(?:-[0-9A-Za-z.]+| (?i:alpha|beta|rc) ?\d+)?)").map(|v| v.replacen(' ', "-", 1).replace(' ', ".").to_ascii_lowercase());
    read(".al-release.txt", &tag).or_else(|| read(".launcher-source", &tag)).or_else(logged)
}

/// A test build: its version has a pre-release part (0.9.0-rc.4), or its folder or the one
/// above is named like one (Vodka-0.9.0-rc.2, Vodka Beta). The user can say otherwise in Palm.
pub fn is_test_build(exe: &Path, version: Option<&str>) -> bool {
    const RELEASE: &[&str] = &["rc", "beta", "alpha", "preview", "pre", "prerelease", "nightly", "canary", "experimental"];
    // Plain words only count on the exe's own folder: C:\dev\Vodka or C:\Test\Vodka is a stable Vodka.
    const PLAIN: &[&str] = &["test", "testing", "dev"];
    let named = exe.ancestors().skip(1).take(2).enumerate().filter_map(|(i, d)| Some((i, d.file_name()?.to_str()?))).any(|(i, n)| {
        n.to_ascii_lowercase()
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|w| RELEASE.contains(&w) || (i == 0 && PLAIN.contains(&w)) || (w.starts_with("rc") && w[2..].chars().all(|c| c.is_ascii_digit())))
    });
    named || version.is_some_and(|v| v.contains('-'))
}

fn vise(dir: &Path, warnings: &mut Vec<String>) -> Option<Vise> {
    if !dir.join("vise_core.dll").is_file() {
        return None;
    }
    let bundle: Value = fsx::read_json(&dir.join("vise-bundle.json")).unwrap_or_default();
    let (mut plugins, mut scripts) = ("plugins".to_string(), "scripts".to_string());
    for line in fs::read_to_string(dir.join("vise.ini")).unwrap_or_default().lines() {
        let line = line.split([';', '#']).next().unwrap_or_default();
        let Some((k, v)) = line.split_once('=') else { continue };
        let slot = match k.trim().to_ascii_lowercase().as_str() {
            "plugins_dir" => &mut plugins,
            "scripts_dir" => &mut scripts,
            _ => continue,
        };
        match fsx::safe_rel(v.trim()) {
            Ok(rel) => *slot = rel,
            Err(e) => warnings.push(format!("vise.ini: {e}")),
        }
    }
    let plugin = |n: &str| dir.join(&plugins).join(n).is_file();
    // Without the profile for its build VISE loads, matches nothing and runs no plugin or script.
    if let Some(b) = bundle["target_build"].as_str()
        && !dir.join("profiles").join(format!("{b}.json")).is_file()
    {
        warnings.push(format!("VISE is missing profiles\\{b}.json, so VISE and its mods will not load. Update or reinstall VISE."));
    }
    Some(Vise {
        version: bundle["version"].as_str().map(str::to_owned),
        target_build: bundle["target_build"].as_str().map(str::to_owned),
        enabled: dir.join(PROXY).is_file(),
        has_luau: plugin("vise-luau.asi"),
        has_vfs: plugin("vise-vfs.asi"),
        has_vicehook: dir.join("ViceHook.dll").is_file(),
        own: false,
        plugins,
        scripts,
    })
}

/// Suspect's launcher puts its own VISE into the engine's folder when the game starts, or parks it.
/// Until the first start there are no files, and mods for it can be installed all the same.
fn suspect_vise(dir: &Path, home: &Path, warnings: &mut Vec<String>) -> Vise {
    let there = dir.join(PROXY).is_file();
    let on = if suspect_config(home).menu {
        // What the last start could not do, noted for "<version> on": an antivirus took a file, or another loader is there.
        let note = fs::read_to_string(home.join("launcher").join("menu-problem.txt")).unwrap_or_default();
        let of = format!("{} on", dir.file_name().unwrap_or_default().to_string_lossy());
        let failed = !there && note.lines().next() == Some(of.as_str());
        if failed {
            warnings.push("Suspect's launcher could not put VISE in place at the last start, so mods that need VISE do not load. The launcher's Mods page says why.".into());
        }
        !failed
    } else {
        // Switched off, the launcher parks its VISE, except while one of these needs it.
        let cars = ["vehicles", "rvr_generated"].iter().any(|d| fs::read_dir(dir.join("mods/stream").join(d)).is_ok_and(|mut e| e.next().is_some()));
        there && (cars || crate::suspect::foreign(dir).is_some() || ["plugins/Kerosene.asi", "plugins/SpotifyRadioVise.asi", "plugins/vi-emotes-pose.asi", "scripts/vi_emotes.luau"].iter().any(|f| dir.join(f).is_file()))
    };
    match vise(dir, warnings) {
        // A part that is missing or switched off is put back by the next start.
        Some(v) => Vise { enabled: on, own: true, has_luau: true, has_vfs: true, ..v },
        None => Vise {
            version: None,
            target_build: None,
            enabled: on,
            plugins: "plugins".into(),
            scripts: "scripts".into(),
            has_luau: true,
            has_vfs: true,
            has_vicehook: false,
            own: true,
        },
    }
}

/// `any`: every runner exe in that folder counts. LMB's launcher starts the build made for the
/// PC's processor, such as larp-znver5.exe. Suspect's engines share a mods folder, so any of them counts.
/// Suspect Native's starter counts too: it still works with these files.
pub(crate) fn is_running(exe: &Path, any: bool) -> bool {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    // If Windows will not list processes, a running game still holds its files open, which
    // stops the change and rolls it back.
    let Ok(mut sys) = System::new() else { return false };
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    let low = |p: &Path| p.to_string_lossy().to_ascii_lowercase();
    let suspect = |e: &Path| (kind(e) == Some(SUSPECT)).then(|| e.parent().map(|d| low(&suspect_home(d)))).flatten();
    // LMB has engines in two folders.
    let lmb = |e: &Path| (kind(e) == Some(LMB)).then(|| e.parent().and_then(lmb_home)).flatten().map(|h| low(&h));
    let sibling = |e: &Path| any && lmb(e).is_some_and(|h| lmb(exe) == Some(h)) || any && suspect(e).is_some_and(|h| suspect(exe) == Some(h)) || any && e.parent().map(low) == exe.parent().map(low) && e.file_name().is_some_and(|n| is_runner_name(&n.to_string_lossy()));
    sys.processes().values().any(|p| p.exe().is_some_and(|e| low(e) == low(exe) || sibling(e) || second_renderer(e).is_some_and(|m| low(&m) == low(exe))))
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    // Spelled the same is the usual case, and needs no look at the disk.
    if a.as_os_str().eq_ignore_ascii_case(b.as_os_str()) {
        return true;
    }
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()),
    }
}

/// The name a custom mod folder goes by, so it is never taken for an official runner.
pub const CUSTOM: &str = "Custom folder";

/// A folder the user chose to install mods into. It must exist and take new files.
pub fn custom(dir: &Path) -> Result<Runner> {
    ensure!(dir.is_absolute(), "Enter a full path, such as C:\\Games\\mods");
    ensure!(dir.is_dir(), "{} does not exist or is not a folder", dir.display());
    ensure!(!dir.join(GAME_EXE).exists(), "That is the game's own folder. Choose a separate mod folder.");
    let probe = dir.join(".palm-write-check");
    fs::write(&probe, b"").with_context(|| format!("Palm cannot write to {}", dir.display()))?;
    let _ = fs::remove_file(&probe);
    let mut warnings = Vec::new();
    Ok(Runner {
        is_vodka: false,
        name: CUSTOM.into(),
        data_dir: None,
        version: None,
        test: false,
        vicehook_native: dir.join("ViceHook.dll").is_file(),
        native_dir: dir.to_path_buf(),
        native_dirs: vec![dir.to_path_buf()],
        native_disabled: None,
        launcher_config: None,
        vise: vise(dir, &mut warnings),
        running: false,
        exe: dir.to_path_buf(),
        dir: dir.to_path_buf(),
        warnings,
        custom: true,
    })
}

/// A path without `.exe` is a custom mod folder.
pub fn is_custom(path: &Path) -> bool {
    !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

/// Inspect a runner. `extra` is the separate mod folder chosen in Palm, if any.
pub fn inspect(exe: &Path, extra: Option<&Path>, launcher: Option<&LauncherConfig>) -> Result<Runner> {
    if is_custom(exe) {
        return custom(exe);
    }
    let dir = validate_exe(exe)?;
    let mut warnings = Vec::new();
    let cnf = kind(exe) == Some(CNF);
    let cnf_home = cnf.then(|| cnf_home(&dir)).flatten();
    let default = cnf_home.as_ref().map_or_else(|| dir.join("mods"), |h| h.join("mods"));
    let suspect = (kind(exe) == Some(SUSPECT)).then(|| suspect_home(&dir));
    let home = kind(exe).filter(|k| *k == LMB).and_then(|_| lmb_home(&dir));
    let lmb = home.as_deref().map(lmb_config);
    // Vodka's launcher config only applies when that launcher starts this very exe.
    let launcher = launcher.filter(|l| l.runner.as_deref().is_some_and(|r| same_path(r, exe)));
    let from_vodka = launcher
        .and_then(|l| l.mods_dir.clone())
        .or_else(|| env::var_os("LARP_MODS_DIR").filter(|v| home.is_none() && suspect.is_none() && !v.is_empty()).map(PathBuf::from))
        .or_else(|| home.as_ref().or(suspect.as_ref()).map(|h| h.join("mods")));
    let mut native_dirs: Vec<PathBuf> = from_vodka.iter().cloned().collect();
    // LMB reads the `mods` one folder above its engine first. For the one beside its launcher that is outside LMB.
    if home.as_ref().is_some_and(|h| same_path(h, &dir)) {
        native_dirs.splice(0..0, dir.parent().map(|d| d.join("mods")).filter(|d| d.is_dir()));
    }
    if cnf && let Some(local) = env::var_os("LOCALAPPDATA").map(PathBuf::from).map(|l| l.join("larp").join("mods")).filter(|d| d.is_dir() && !same_path(d, &default)) {
        native_dirs.push(local);
    }
    if let Some(h) = &suspect {
        native_dirs.push(h.join("versions").join("mods"));
        if let Some(now) = suspect_engine(h).filter(|now| !same_path(now, exe)) {
            warnings.push(format!("Suspect now starts another version, {}. Mods in the plugins and scripts folders of this one do not load there.", version_of(&now).unwrap_or_default()));
        }
    }
    if !native_dirs.iter().any(|d| same_path(d, &default)) {
        native_dirs.push(default.clone());
    }
    if home.is_some()
        && lmb_new(&dir).is_none()
        && let (Some(new), Some(old)) = (lmb_release(&dir), lmb_version(&dir))
        && new != old
    {
        warnings.push(format!("LMB was updated to {new}, but the game still runs on its {old} engine. Open LMB's launcher and finish Native Setup once."));
    }
    if suspect.is_some() {
        // The last place it looks, another one only when VICTORY_SUSPECT_HOME moved its home.
        for name in ["Suspect", "VIctorySuspect"] {
            let usual = env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join(name).join("mods"));
            native_dirs.extend(usual.filter(|d| d.is_dir() && !native_dirs.iter().any(|x| same_path(x, d))));
        }
    }
    if home.is_some() {
        // The last place LMB looks, shared with other larp builds.
        native_dirs.extend(env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("larp").join("mods")).filter(|d| d.is_dir()));
    }
    let native_dir = match extra {
        Some(chosen) => {
            if !native_dirs.iter().any(|d| same_path(d, chosen)) {
                warnings.push(if suspect.is_some() {
                    format!("Suspect does not read {}. Clear the separate mod folder in Palm's Settings.", chosen.display())
                } else if home.is_some() {
                    format!("LMB does not read {}. Clear the separate mod folder in Palm's Settings.", chosen.display())
                } else {
                    format!(
                        "{0} does not read {1} yet. Set it as the extra mods folder in {0}'s launcher, or clear the separate mod folder in Palm's Settings.",
                        kind(exe).unwrap_or("Vodka"),
                        chosen.display()
                    )
                });
            }
            chosen.to_path_buf()
        }
        // Suspect's engines come and go with each update. The folder in its home stays.
        None => suspect.as_ref().map_or(default, |h| h.join("mods")),
    };
    let tequila = kind(exe) == Some(TEQUILA);
    // Tequila 2 mirrors the root VISE into native\ on Play; that copy is ours and is fine. Only a
    // native VISE with no VISE at the root is the launcher's own and wins over Palm's mods.
    if tequila && dir.join("native").join("vise_core.dll").is_file() && !dir.join("vise_core.dll").is_file() {
        warnings.push("Tequila's launcher has put a VISE of its own into the native folder. Its Native engine then uses that one and does not load the VISE mods Palm installs. Turn VISE off in Tequila's launcher and install it with Palm.".into());
    }
    // Suspect's launcher takes every SUSPECT_ variable of Windows away before it starts the game, so none counts.
    let native_disabled = if launcher.is_some_and(|l| l.native_disabled) || tequila && tequila_off(&dir, &native_dirs) {
        Some(format!("Native mods are switched off in {}'s launcher.", kind(exe).unwrap_or("Vodka")))
    } else if let Some(why) = lmb.as_ref().and_then(|l| l.no_mods) {
        Some(why.to_string())
    } else if suspect.is_none() && env::var("LARP_NO_MODS").is_ok_and(|v| v.trim() == "1") {
        Some("LARP_NO_MODS=1 is set, so the runner loads no native mods.".to_string())
    } else {
        None
    };
    let name = exe.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let vise = match &suspect {
        Some(h) if !crate::suspect::ours(&dir) && !renamed_suspect(h) => Some(suspect_vise(&dir, h, &mut warnings)),
        _ => vise(&dir, &mut warnings),
    };
    let shadder = is_shadder(&name);
    let version = version_of(exe);
    Ok(Runner {
        is_vodka: name.starts_with("vodka"),
        name: kind(exe).map_or_else(|| name.trim_end_matches(".exe").into(), Into::into),
        data_dir: if shadder { shadder_data(&dir) } else { suspect.as_ref().map(|h| if is_suspect_native(exe) { h.join("native").join("home").join("data") } else { h.join("data") }).or(lmb.and_then(|l| l.data)).or_else(|| cnf_home.as_ref().map(|h| h.join("data"))) },
        test: is_test_build(exe, version.as_deref()),
        version,
        vicehook_native: native_dirs.iter().any(|d| d.join("ViceHook.dll").is_file()),
        native_dir,
        native_dirs,
        native_disabled,
        launcher_config: launcher.map(|l| l.path.clone()),
        vise,
        running: is_running(exe, home.is_some() || suspect.is_some()),
        exe: exe.to_path_buf(),
        dir,
        warnings,
        custom: false,
    })
}

/// `x.asi.off` and `x.asi.disabled` are both parked forms of `x.asi`.
fn active_name(file: &str) -> (&str, bool) {
    match file.rsplit_once('.') {
        Some((base, s)) if s.eq_ignore_ascii_case("off") || s.eq_ignore_ascii_case("disabled") => (base, false),
        _ => (file, true),
    }
}

/// Where a plugin of VISE may lie: switched on first, then parked by Palm or, as `x.asi.disabled`, by
/// LMB's launcher. Empty for other files.
pub fn plugin_forms(path: &Path) -> Vec<PathBuf> {
    let Some((dir, file)) = path.parent().zip(path.file_name().and_then(|n| n.to_str())) else { return vec![] };
    let (name, _) = active_name(file);
    if !has_ext(name, &["asi"]) {
        return vec![];
    }
    let home = dir.parent().filter(|_| dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case(".disabled"))).unwrap_or(dir);
    vec![home.join(name), home.join(".disabled").join(name), home.join(format!("{name}.disabled")), home.join(format!("{name}.off"))]
}

fn has_ext(name: &str, exts: &[&str]) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| exts.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Everything the loaders would pick up, on or off, whoever put it there.
pub fn scan(r: &Runner) -> Vec<FoundMod> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut read = |dir: &Path, slot: Slot, parked: bool, exts: &[&str]| {
        let Ok(entries) = fs::read_dir(dir) else { return };
        let mut files: Vec<_> = entries.flatten().collect();
        files.sort_by_key(|e| e.file_name());
        for entry in files {
            let Ok(file) = entry.file_name().into_string() else { continue };
            let Ok(meta) = fs::symlink_metadata(entry.path()) else { continue };
            let (name, active) = active_name(&file);
            if !meta.is_file() || !has_ext(name, exts) || file == crate::keylist::SCRIPT {
                continue;
            }
            let enabled = active && !parked;
            let shadowed = slot == Slot::Native && enabled && !seen.insert(name.to_ascii_lowercase());
            found.push(FoundMod { name: name.into(), path: entry.path(), slot, enabled, size: meta.len(), shadowed });
        }
    };
    for dir in &r.native_dirs {
        read(dir, Slot::Native, false, &["asi", "dll"]);
    }
    if !r.native_dirs.iter().any(|d| same_path(d, &r.native_dir)) {
        read(&r.native_dir, Slot::Native, false, &["asi", "dll"]);
    }
    if let Some(v) = &r.vise {
        for (rel, slot, ext) in [(&v.plugins, Slot::Plugin, "asi"), (&v.scripts, Slot::Script, "luau")] {
            let dir = r.dir.join(rel);
            read(&dir, slot, false, &[ext]);
            read(&dir.join(".disabled"), slot, true, &[ext]);
            if r.name == SUSPECT || (slot == Slot::Script && r.name == LMB) {
                read(&dir.join("disabled"), slot, true, &[ext]);
            }
        }
        let root = r.dir.join(packages_beside(&v.scripts));
        for (dir, enabled) in [(root.clone(), true), (root.join(".disabled"), false)] {
            let mut all: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().collect();
            all.sort_by_key(|e| e.file_name());
            for e in all {
                let (path, name) = (e.path().join(PACKAGE), e.file_name().to_string_lossy().into_owned());
                if let Some(meta) = fs::metadata(&path).ok().filter(|m| m.is_file() && !name.starts_with('.')) {
                    found.push(FoundMod { name, path, slot: Slot::Plugin, enabled, size: meta.len(), shadowed: false });
                }
            }
        }
    }
    found
}

/// Suspect's launcher parks the mods it can switch in `plugins\disabled` and `scripts\disabled`.
pub fn is_suspect_dir(dir: &Path) -> bool {
    suspect_classic(dir).is_some() || dir.join(SUSPECT_NATIVE).is_file()
}

/// The manifest of a VISE package: a mod with a folder of its own, `packages\\<id>`.
pub const PACKAGE: &str = "vise.mod.json";

pub fn is_package(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n.eq_ignore_ascii_case(PACKAGE))
}

/// VISE looks for packages beside its scripts folder.
pub fn packages_beside(scripts: &str) -> String {
    scripts.rsplit_once(['/', '\\']).map_or("packages".into(), |(d, _)| format!("{d}/packages"))
}

/// Where a file of a package lies while that package is on, or off: VISE parks the whole folder in
/// `packages\\.disabled`. None when the file belongs to no package that is there.
pub fn package_form(path: &Path, on: bool) -> Option<PathBuf> {
    let parts: Vec<_> = path.components().map(|c| c.as_os_str()).collect();
    let named = |i: usize, n: &str| parts.get(i).is_some_and(|c| c.eq_ignore_ascii_case(n));
    (0..parts.len()).rev().filter(|i| named(*i, "packages")).find_map(|i| {
        let at = i + 1 + usize::from(named(i + 1, ".disabled"));
        let rest: PathBuf = parts.get(at + 1..).filter(|r| !r.is_empty())?.iter().collect();
        let root: PathBuf = parts[..=i].iter().collect();
        let (yes, no) = (root.join(parts[at]), root.join(".disabled").join(parts[at]));
        // A runner may itself lie in some folder called packages.
        [&yes, &no].iter().any(|d| d.join(PACKAGE).is_file()).then(|| if on { yes.join(rest) } else { no.join(rest) })
    })
}

/// The path a loadable file moves to when switched on or off. LMB's launcher parks scripts in
/// `scripts\disabled`; everything else that has a folder for it uses `.disabled`.
pub fn toggled_path(path: &Path, slot: Slot, enable: bool) -> Result<PathBuf> {
    if let Some(p) = package_form(path, enable) {
        return Ok(p);
    }
    let file = path.file_name().and_then(|n| n.to_str()).context("Unreadable file name")?;
    let (name, _) = active_name(file);
    let parent = path.parent().context("No parent folder")?;
    let lmb = |scripts: Option<&Path>| slot == Slot::Script && scripts.and_then(Path::parent).is_some_and(|d| lmb_home(d).is_some());
    let in_parked = parent.file_name().is_some_and(|n| n.eq_ignore_ascii_case(".disabled") || (n.eq_ignore_ascii_case("disabled") && (lmb(parent.parent()) || (slot != Slot::Native && parent.parent().and_then(Path::parent).is_some_and(is_suspect_dir)))));
    let home = if in_parked { parent.parent().context("No parent folder")? } else { parent };
    Ok(match (enable, slot) {
        (true, _) => home.join(name),
        (false, Slot::Native) => home.join(format!("{name}.disabled")),
        (false, _) => home.join(if lmb(Some(home)) { "disabled" } else { ".disabled" }).join(name),
    })
}

/// Move one loadable file on or off, or the whole folder of a package. Never replaces a file that is already
/// there: an old copy in the place for switched off files is set aside under another name.
pub fn toggle(path: &Path, slot: Slot, enable: bool) -> Result<PathBuf> {
    let to = toggled_path(path, slot, enable)?;
    if to == path {
        return Ok(to);
    }
    let (from, dest) = moved(path, &to);
    let _ = fs::remove_dir(dest); // only when it is an empty folder
    let aside = if enable || !dest.exists() { None } else { Some(set_aside(dest)?) };
    ensure!(!dest.exists(), "{} already exists, so nothing was changed", dest.display());
    fs::create_dir_all(dest.parent().context("No parent folder")?)?;
    if let Err(e) = fsx::rename_new(from, dest) {
        if let Some(old) = aside {
            let _ = fsx::rename_new(&old, dest);
        }
        return Err(e);
    }
    // Leave no empty `.disabled` folder behind; this fails harmlessly while others are parked.
    if let Some(parked) = from.parent().filter(|_| enable && slot != Slot::Native && from.parent() != dest.parent()) {
        let _ = fs::remove_dir(parked);
    }
    Ok(to)
}

/// What is renamed to bring `from` to `to`: a package moves as a folder, so its manifest keeps the folder's name.
fn moved<'a>(from: &'a Path, to: &'a Path) -> (&'a Path, &'a Path) {
    match from.parent().zip(to.parent()) {
        Some((a, b)) if is_package(from) && a.file_name() == b.file_name() => (a, b),
        _ => (from, to),
    }
}

/// Undo a `toggle` that brought `from` to `to`.
pub fn toggle_back(from: &Path, to: &Path) -> Result<()> {
    let (from, to) = moved(from, to);
    fs::create_dir_all(from.parent().context("No parent folder")?)?;
    fsx::rename_new(to, from)
}

/// Give an old copy a name nothing loads, `x.asi.disabled.old`.
fn set_aside(old: &Path) -> Result<PathBuf> {
    let free = (1..1000).map(|n| PathBuf::from(format!("{}.old{}", old.display(), if n > 1 { n.to_string() } else { String::new() }))).find(|p| !p.exists());
    let to = free.context("Too many old copies of this file")?;
    fsx::rename_new(old, &to)?;
    Ok(to)
}

/// Switch VISE itself on or off, after confirming the proxy really is VISE's.
pub fn toggle_vise(r: &Runner, enable: bool) -> Result<()> {
    ensure!(r.vise.is_some(), "VISE is not installed");
    ensure!(!r.vise.as_ref().is_some_and(|v| v.own), "Suspect's launcher switches its VISE itself. Turn the menu on or off on the launcher's Mods page.");
    let on = r.dir.join(PROXY);
    let offs: Vec<_> =
        ["off", "disabled"].iter().map(|s| r.dir.join(format!("{PROXY}.{s}"))).filter(|p| p.exists()).collect();
    ensure!(
        on.exists() as usize + offs.len() == 1,
        "Expected exactly one xinput1_4.dll, on or off. Sort out the extra copies first."
    );
    let from = if on.exists() { on.clone() } else { offs[0].clone() };
    ensure!(is_vise_proxy(&from), "{} is not VISE's loader, so it was left alone", from.display());
    let to = if enable { on } else { r.dir.join(format!("{PROXY}.off")) };
    if from != to { fsx::rename_new(&from, &to) } else { Ok(()) }
}

/// VISE's proxy is recognised by the bootstrap symbol it looks up, as Vodka does.
pub fn is_vise_proxy(path: &Path) -> bool {
    let needle = b"vise_core_bootstrap\0";
    fs::metadata(path).is_ok_and(|m| m.len() < 16 << 20)
        && fs::read(path).is_ok_and(|b| b.starts_with(b"MZ") && b.windows(needle.len()).any(|w| w == needle))
}

/// What an existing native library needs, for the Vodka page.
pub fn needs_vicehook(path: &Path) -> bool {
    pe::inspect(path).is_some_and(|p| p.imports_from("vicehook.dll"))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A runner folder with VISE, shaped like the real ones. No real install is touched.
    pub fn fixture() -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("runner");
        fs::create_dir_all(dir.join("mods")).unwrap();
        fs::create_dir_all(dir.join("plugins")).unwrap();
        fs::create_dir_all(dir.join("scripts")).unwrap();
        fs::write(dir.join("vodka.exe"), "MZ").unwrap();
        fs::write(dir.join("SDL3.dll"), "MZsdl").unwrap();
        fs::write(dir.join("vise_core.dll"), "MZ").unwrap();
        fs::write(dir.join("ViceHook.dll"), "MZ").unwrap();
        fs::write(dir.join(PROXY), b"MZ..vise_core_bootstrap\0..").unwrap();
        fs::write(dir.join("plugins/vise-luau.asi"), "MZ").unwrap();
        fs::write(dir.join("plugins/vise-vfs.asi"), "MZ").unwrap();
        fs::write(dir.join("vise-bundle.json"), r#"{"version":"0.6.2","target_build":"1.0.2.1"}"#).unwrap();
        fs::create_dir_all(dir.join("profiles")).unwrap();
        fs::write(dir.join("profiles/1.0.2.1.json"), "{}").unwrap();
        let exe = dir.join("vodka.exe");
        (t, exe)
    }

    #[test]
    fn the_launchers_tag_names_a_release_candidate_the_changelog_does_not() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("target").join("release");
        fs::create_dir_all(&dir).unwrap();
        fs::write(t.path().join("CHANGELOG.md"), "# Changelog\n\n## 0.9.0 - Smooth frame pacing\n\n## 0.8.2 - Older\n").unwrap();
        assert_eq!(version(&dir).as_deref(), Some("0.9.0"));
        fs::write(t.path().join(".launcher-source"), "channel=version\ntag=v0.9.0-rc.4\nhead=2c10381\n").unwrap();
        assert_eq!(version(&dir).as_deref(), Some("0.9.0-rc.4"));
        assert!(is_test_build(&dir.join("vodka.exe"), version(&dir).as_deref()));
        // A tag that is no version, such as a branch build, leaves the changelog's word
        fs::write(t.path().join(".launcher-source"), "channel=branch\ntag=main\n").unwrap();
        assert_eq!(version(&dir).as_deref(), Some("0.9.0"));
        // A release the launcher downloaded has its tag beside the exe
        fs::write(dir.join(".al-release.txt"), "tag=v0.9.1-rc.1\nexe=vodka.exe\nprerelease=1\n").unwrap();
        assert_eq!(version(&dir).as_deref(), Some("0.9.1-rc.1"));
    }

    #[test]
    fn toggles_use_vodkas_own_names_and_round_trip() {
        let (_t, exe) = fixture();
        let dir = exe.parent().unwrap();
        for (rel, slot, off) in [
            ("mods/a.asi", Slot::Native, "mods/a.asi.disabled"),
            ("plugins/p.asi", Slot::Plugin, "plugins/.disabled/p.asi"),
            ("scripts/s.luau", Slot::Script, "scripts/.disabled/s.luau"),
        ] {
            fs::write(dir.join(rel), "x").unwrap();
            let parked = toggle(&dir.join(rel), slot, false).unwrap();
            assert_eq!(parked, dir.join(off));
            let r = inspect(&exe, None, None).unwrap();
            assert!(scan(&r).iter().any(|m| m.path == parked && !m.enabled));
            assert_eq!(toggle(&parked, slot, true).unwrap(), dir.join(rel));
        }
    }

    #[test]
    fn toggle_refuses_to_replace() {
        let (_t, exe) = fixture();
        let mods = exe.parent().unwrap().join("mods");
        fs::write(mods.join("a.asi"), "new").unwrap();
        fs::write(mods.join("a.asi.disabled"), "old").unwrap();
        assert!(toggle(&mods.join("a.asi.disabled"), Slot::Native, true).is_err());
        assert_eq!(fs::read_to_string(mods.join("a.asi")).unwrap(), "new");
    }

    /// Reports: a mod could never be switched off again once an old copy lay in that place.
    #[test]
    fn an_old_copy_does_not_stop_switching_off() {
        let (_t, exe) = fixture();
        let mods = exe.parent().unwrap().join("mods");
        for body in ["one", "two", "three"] {
            fs::write(mods.join("a.asi"), body).unwrap();
            toggle(&mods.join("a.asi"), Slot::Native, false).unwrap();
        }
        let read = |f: &str| fs::read_to_string(mods.join(f)).unwrap();
        assert_eq!((read("a.asi.disabled"), read("a.asi.disabled.old"), read("a.asi.disabled.old2")), ("three".into(), "one".into(), "two".into()));
        let r = inspect(&exe, None, None).unwrap();
        assert_eq!(scan(&r).iter().filter(|m| m.name.starts_with("a.asi")).count(), 1, "the old copies are no mods");
    }

    #[test]
    fn a_package_is_switched_as_a_whole_folder() {
        let (_t, exe) = fixture();
        let dir = exe.parent().unwrap();
        let on = dir.join("packages/shop/vise.mod.json");
        fs::create_dir_all(dir.join("packages/shop/scripts")).unwrap();
        fs::write(&on, "{}").unwrap();
        fs::write(dir.join("packages/shop/scripts/main.luau"), "x").unwrap();
        let off = toggle(&on, Slot::Plugin, false).unwrap();
        assert_eq!(off, dir.join("packages/.disabled/shop/vise.mod.json"));
        assert!(!dir.join("packages/shop").exists() && dir.join("packages/.disabled/shop/scripts/main.luau").is_file());
        let r = inspect(&exe, None, None).unwrap();
        assert!(scan(&r).iter().any(|m| m.name == "shop" && m.path == off && !m.enabled));
        assert_eq!(toggle(&off, Slot::Plugin, true).unwrap(), on);
        assert!(!dir.join("packages/.disabled").exists());
        toggle_back(&off, &on).unwrap();
        assert!(off.is_file() && !on.exists());
        assert_eq!((packages_beside("scripts"), packages_beside("custom/scripts")), ("packages".into(), "custom/packages".into()));
        // A runner in a folder of that name is no package.
        assert_eq!(package_form(Path::new(r"C:\packages\Vodka\mods\a.asi"), false), None);
    }

    #[test]
    fn launcher_settings_apply_only_to_the_runner_it_starts() {
        let (t, exe) = fixture();
        let extra = t.path().join("extra");
        fs::create_dir_all(&extra).unwrap();
        fs::write(extra.join("x.asi"), "1").unwrap();
        fs::write(exe.parent().unwrap().join("mods/X.ASI"), "2").unwrap();
        let mut l = LauncherConfig {
            runner: Some(exe.clone()),
            mods_dir: Some(extra.clone()),
            native_disabled: true,
            ..Default::default()
        };
        let r = inspect(&exe, None, Some(&l)).unwrap();
        assert_eq!(r.native_dirs[0], extra);
        assert!(r.native_disabled.is_some());
        let shadowed: Vec<_> = scan(&r).into_iter().filter(|m| m.shadowed).collect();
        assert_eq!(shadowed.len(), 1);
        assert_eq!(shadowed[0].name, "X.ASI");
        l.runner = Some(t.path().join("other.exe"));
        let r = inspect(&exe, None, Some(&l)).unwrap();
        assert_eq!(r.native_dirs.len(), 1);
        assert!(r.native_disabled.is_none());
    }

    #[test]
    fn vise_toggle_checks_the_proxy() {
        let (_t, exe) = fixture();
        let r = inspect(&exe, None, None).unwrap();
        assert_eq!(r.vise.as_ref().unwrap().version.as_deref(), Some("0.6.2"));
        toggle_vise(&r, false).unwrap();
        assert!(r.dir.join("xinput1_4.dll.off").exists());
        toggle_vise(&r, true).unwrap();
        fs::write(r.dir.join(PROXY), "MZ someone else").unwrap();
        assert!(toggle_vise(&r, false).is_err());
    }

    #[test]
    fn shadder_engine_is_a_runner_with_its_own_data_folder() {
        let t = tempfile::tempdir().unwrap();
        let top = t.path().join("SHADDER-v10.0-Windows");
        let eng = top.join("engine");
        fs::create_dir_all(eng.join("mods")).unwrap();
        fs::write(top.join("Shadder.exe"), "MZ").unwrap();
        fs::write(eng.join("shadder-v10-engine.exe"), "MZ").unwrap();
        let data = t.path().join("data");
        fs::write(top.join("shadder-v10.ini"), format!("GameExe=C:\\x\\game_scarlett_master.exe\nDataDir={}\n", data.display())).unwrap();
        assert!(validate_exe(&top.join("Shadder.exe")).unwrap_err().to_string().contains("engine"));
        let r = inspect(&eng.join("shadder-v10-engine.exe"), None, None).unwrap();
        assert_eq!((r.name.as_str(), r.is_vodka), ("Shadder", false));
        assert_eq!(r.data_dir, Some(data));
        assert_eq!(r.native_dir, eng.join("mods"));
    }

    /// An LMB folder as its release unpacks it, with VISE in `bin`. Returns the engine's exe.
    pub fn lmb_fixture() -> (tempfile::TempDir, PathBuf) {
        let (t, old) = fixture();
        let home = t.path().join("LarpMoreBetter-0.8.1");
        fs::create_dir_all(home.join("mods")).unwrap();
        fs::rename(old.parent().unwrap(), home.join("bin")).unwrap();
        fs::rename(home.join("bin/vodka.exe"), home.join("bin/larp.exe")).unwrap();
        fs::write(home.join("bin/larp-znver5.exe"), "MZ").unwrap();
        fs::write(home.join("bin/version.json"), r#"{"version":"v0.8.1"}"#).unwrap();
        fs::write(home.join(LMB_LAUNCHER), "MZ").unwrap();
        (t, home.join("bin").join("larp.exe"))
    }

    #[test]
    fn lmb_is_read_from_bin_and_the_folder_above() {
        let (t, exe) = lmb_fixture();
        let bin = exe.parent().unwrap();
        let home = bin.parent().unwrap();
        let r = inspect(&exe, None, None).unwrap();
        assert_eq!((r.name.as_str(), r.is_vodka, r.version.as_deref(), r.test), (LMB, false, Some("0.8.1"), false));
        assert_eq!(r.native_dirs[..2], [home.join("mods"), bin.join("mods")], "LMB's own order");
        assert_eq!((&r.native_dir, r.data_dir.clone()), (&bin.join("mods"), Some(home.join("data"))));
        assert!(r.native_disabled.is_none() && r.vise.is_some());
        assert!(validate_exe(&home.join(LMB_LAUNCHER)).unwrap_err().to_string().contains("bin folder"));

        // The launcher's settings, written as TOML in either kind of quotes
        let game = t.path().join("GTA VI");
        fs::write(home.join("lmb.toml"), format!("[meta]\ngame_dir = '{}' # mine\nsetup_done = true\n[mods]\nclean_launch = true\n[overrides]\nLARP_DATA_DIR = \"E:\\\\Saves\\\\larp\"\n", game.display())).unwrap();
        let c = lmb_config(home);
        assert_eq!((c.game, c.ready), (Some(game), true));
        let r = inspect(&exe, None, None).unwrap();
        assert_eq!(r.data_dir, Some(PathBuf::from(r"E:\Saves\larp")));
        assert!(r.native_disabled.unwrap().contains("Clean Session"));

        // Known by its place once the folder is gone; a plain larp build elsewhere is not LMB
        assert_eq!(kind(Path::new(r"C:\gone\LMB\bin\larp.exe")), Some(LMB));
        assert_eq!(kind(Path::new(r"C:\gone\larp\larp.exe")), None);
        let other = t.path().join("other").join("bin");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("larp.exe"), "MZ").unwrap();
        assert_eq!(inspect(&other.join("larp.exe"), None, None).unwrap().name, "larp");
    }

    #[test]
    fn lmb_parks_scripts_where_its_launcher_does() {
        let (_t, exe) = lmb_fixture();
        let bin = exe.parent().unwrap();
        for (rel, slot, off) in [
            ("scripts/s.luau", Slot::Script, "scripts/disabled/s.luau"),
            ("plugins/p.asi", Slot::Plugin, "plugins/.disabled/p.asi"),
            ("../mods/a.asi", Slot::Native, "../mods/a.asi.disabled"),
        ] {
            let on = bin.join(rel);
            fs::write(&on, "x").unwrap();
            let parked = toggle(&on, slot, false).unwrap();
            assert_eq!(parked, bin.join(off));
            let name = on.file_name().unwrap().to_string_lossy().into_owned();
            assert!(scan(&inspect(&exe, None, None).unwrap()).iter().any(|m| m.name == name && !m.enabled), "{rel}");
            assert_eq!(toggle(&parked, slot, true).unwrap(), on);
        }
        assert!(!bin.join("scripts/disabled").exists());
        // Parked by Palm before it knew LMB
        assert_eq!(toggled_path(&bin.join("scripts/.disabled/s.luau"), Slot::Script, true).unwrap(), bin.join("scripts/s.luau"));
    }

    #[test]
    #[ignore = "looks at the LMB in PALM_LMB, changes nothing"]
    fn reads_a_real_lmb() {
        let r = inspect(&PathBuf::from(std::env::var("PALM_LMB").unwrap()), None, None).unwrap();
        println!("{} {:?} {:?} running {} warnings {:?}", r.name, r.version, r.dir, r.running, r.warnings);
    }

    /// What Native Setup of LMB 0.9 leaves: an engine beside the launcher, the older one still in `bin`.
    pub fn lmb_native(old: &Path) -> PathBuf {
        let home = lmb_home(old.parent().unwrap()).unwrap();
        fs::write(home.join("release-manifest.json"), r#"{"version":"0.9.1"}"#).unwrap();
        fs::write(home.join("larp.exe"), "MZ").unwrap();
        home.join("larp.exe")
    }

    #[test]
    fn lmb_is_the_engine_its_launcher_starts() {
        let (t, exe) = lmb_fixture();
        let bin = exe.parent().unwrap();
        let home = bin.parent().unwrap();
        let of = |e: &Path| inspect(e, None, None).unwrap();
        // The launcher is updated, its setup not run: the older engine still starts.
        fs::write(home.join("release-manifest.json"), r#"{"version":"0.9.1"}"#).unwrap();
        let r = of(&exe);
        assert_eq!((r.version.as_deref(), &r.dir), (Some("0.8.1"), &bin.to_path_buf()));
        assert!(r.warnings.iter().any(|w| w.contains("0.9.1") && w.contains("Native Setup")), "{:?}", r.warnings);

        let new = lmb_native(&exe);
        let all = [home.join(LMB_LAUNCHER), new.clone(), exe.clone(), bin.join("larp-znver5.exe")];
        for e in all.clone() {
            assert_eq!(picked(e, home).unwrap(), (new.clone(), None));
        }
        let r = of(&new);
        assert_eq!((r.name.as_str(), r.version.as_deref(), &r.dir, &r.native_dir), (LMB, Some("0.9.1"), &home.to_path_buf(), &home.join("mods")));
        assert_eq!(r.native_dirs[0], home.join("mods"));
        assert!(!r.native_dirs.contains(&bin.join("mods")), "the new engine does not look there");
        assert_eq!(r.data_dir, Some(home.join("data")));
        assert!(r.vise.is_none() && !r.warnings.iter().any(|w| w.contains("Native Setup")), "the VISE in bin is not this engine's");
        assert_eq!(lmb_other(&new), Some(exe.clone()));
        assert_eq!(toggled_path(&home.join("scripts/s.luau"), Slot::Script, false).unwrap(), home.join("scripts/disabled/s.luau"));
        // It looks one folder above itself first, as in LMB's own code.
        fs::create_dir_all(t.path().join("mods")).unwrap();
        assert_eq!(of(&new).native_dirs[..2], [t.path().join("mods"), home.join("mods")]);

        // The user goes back by renaming the new engine.
        fs::rename(&new, home.join("larp.exe.off")).unwrap();
        for e in [all[0].clone(), new.clone(), exe.clone()] {
            assert_eq!(known_as(e), exe);
        }
        assert_eq!((of(&exe).dir, of(&exe).version.as_deref()), (bin.to_path_buf(), Some("0.8.1")));
        // Before the first setup there is no engine at all.
        fs::remove_file(&exe).unwrap();
        assert!(picked(home.join(LMB_LAUNCHER), home).unwrap_err().to_string().contains("Native Setup"));
        assert!(!is_runner_name("larp-baker.exe") && !is_runner_name("larp-convert.exe"));
    }

    /// A Suspect home after its launcher installed one engine and before the game was ever started.
    /// Returns the engine's exe and the launcher, which lies somewhere else.
    pub fn suspect_fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let exe = suspect_install(&t.path().join("VIctorySuspect"), "v2.2.1", "suspect.toml", 100);
        let launcher = t.path().join("Runners").join("VIctory-Suspect-Launcher.exe");
        fs::create_dir_all(launcher.parent().unwrap()).unwrap();
        fs::write(&launcher, "MZ").unwrap();
        (t, exe, launcher)
    }

    pub fn suspect_install(home: &Path, tag: &str, settings: &str, installed: u64) -> PathBuf {
        let dir = home.join("versions").join(tag);
        fs::create_dir_all(&dir).unwrap();
        for f in ["victory-suspect.exe", "victory-suspect-znver5.exe", "SDL3.dll"] {
            fs::write(dir.join(f), "MZ").unwrap();
        }
        let note = serde_json::json!({ "tag": tag, "version": tag.trim_start_matches('v'), "settings": settings, "installed": installed });
        fs::write(dir.join("suspect-install.json"), note.to_string()).unwrap();
        dir.join("victory-suspect.exe")
    }

    #[test]
    fn suspect_3_has_new_names_and_a_second_engine() {
        let t = tempfile::tempdir().unwrap();
        let (old, home) = (t.path().join("VIctorySuspect"), t.path().join("Suspect"));
        let put = |p: PathBuf, text: &str| {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        };
        assert_eq!(suspect_root(t.path()), home, "nothing there yet");
        suspect_install(&old, "v2.4.0", "suspect.toml", 100);
        assert_eq!(suspect_root(t.path()), old);
        put(home.join("launcher/home.lock"), "");
        assert_eq!(suspect_root(t.path()), old, "a new folder without data never hides the old one");
        fs::rename(old.join("versions"), home.join("versions")).unwrap();
        assert_eq!(suspect_root(t.path()), home);
        // The old engine keeps its name beside the new one, and the launcher brings no VISE any more.
        let before = home.join("versions").join("v2.4.0").join("victory-suspect.exe");
        assert_eq!(suspect_engine(&home), Some(before));
        let classic = home.join("versions").join("v3.1.0").join("suspect-classic.exe");
        put(classic.clone(), "MZ");
        put(classic.with_file_name("suspect-install.json"), r#"{"version":"3.1.0","settings":"suspect.toml","installed":200}"#);
        let r = inspect(&classic, None, None).unwrap();
        assert_eq!((suspect_engine(&home), r.name.as_str(), r.version.as_deref(), r.vise.is_none()), (Some(classic.clone()), SUSPECT, Some("3.1.0"), true));
        assert_eq!((&r.native_dir, r.data_dir.as_ref()), (&home.join("mods"), Some(&home.join("data"))));
        // Native counts once it made the game's program.
        suspect_settings(&home, serde_json::json!({ "engine": "native", "selected": "v3.1.0" }));
        let starter = home.join("native").join("suspect-native.exe");
        let native = home.join("native").join("native").join("suspect-native.exe");
        put(starter.clone(), "MZ");
        assert_eq!((suspect_engine(&home), known_as(starter.clone())), (Some(classic), starter.clone()));
        put(native.clone(), "MZ");
        put(home.join("native/suspect-native.json"), r#"{"version":"v3.1.0"}"#);
        assert_eq!((suspect_engine(&home), known_as(starter.clone())), (Some(native.clone()), native.clone()));
        assert!(is_suspect_starter(&starter) && !is_suspect_starter(&native));
        let r = inspect(&native, None, None).unwrap();
        assert_eq!((r.name.as_str(), r.version.as_deref(), &r.native_dir), (SUSPECT, Some("3.1.0"), &home.join("mods")));
        assert_eq!((r.data_dir, suspect_home(starter.parent().unwrap())), (Some(home.join("native").join("home").join("data")), home.clone()));
        fs::remove_dir_all(home.join("versions")).unwrap();
        suspect_settings(&home, serde_json::json!({}));
        assert_eq!(suspect_engine(&home), Some(native), "alone it needs no choice");
        // Another folder the user chose in the launcher.
        put(home.join("home.txt"), &t.path().join("Mine").to_string_lossy());
        assert_eq!(suspect_root(t.path()), t.path().join("Mine"));
        assert!(is_suspect_launcher(Path::new("C:/x/Suspect-Launcher.exe")) && !is_runner_name("Suspect-Launcher.exe") && !is_runner_name("Suspect-Native-3.1.0.exe"));
    }

    fn suspect_settings(home: &Path, json: Value) {
        fs::create_dir_all(home.join("launcher")).unwrap();
        fs::write(home.join("launcher/config.json"), json.to_string()).unwrap();
    }

    #[test]
    fn suspect_is_read_from_its_home_before_the_game_ever_started() {
        let (_t, exe, launcher) = suspect_fixture();
        let dir = exe.parent().unwrap();
        let home = suspect_home(dir);
        let r = inspect(&exe, None, None).unwrap();
        assert_eq!((r.name.as_str(), r.version.as_deref(), r.is_vodka, r.test), (SUSPECT, Some("2.2.1"), false, false));
        assert_eq!((&r.native_dir, r.data_dir.clone()), (&home.join("mods"), Some(home.join("data"))));
        assert_eq!(r.native_dirs[..3], [home.join("mods"), home.join("versions/mods"), dir.join("mods")], "Suspect's own order");
        assert!(r.warnings.is_empty() && r.native_disabled.is_none(), "{:?}", r.warnings);
        let v = r.vise.clone().unwrap();
        assert!(v.own && v.enabled && v.has_luau && v.version.is_none(), "its launcher brings VISE with the first start");
        assert!(toggle_vise(&r, false).unwrap_err().to_string().contains("Mods page"));
        suspect_settings(&home, serde_json::json!({ "mod_menu": false }));
        assert!(!inspect(&exe, None, None).unwrap().vise.unwrap().enabled);
        assert!(kind(&launcher).is_none() && is_suspect_launcher(&launcher) && !is_suspect_launcher(&exe));
        assert_eq!(kind(Path::new(r"C:\gone\victory-suspect-znver5.exe")), Some(SUSPECT));
        assert!(validate_exe(&launcher).is_err());
    }

    #[test]
    fn suspects_vise_is_on_only_when_the_next_start_loads_it() {
        let (_t, exe, _) = suspect_fixture();
        let dir = exe.parent().unwrap();
        let home = suspect_home(dir);
        let put = |f: &str, text: &str| {
            fs::create_dir_all(home.join(f).parent().unwrap()).unwrap();
            fs::write(home.join(f), text).unwrap();
        };
        let look = || {
            let r = inspect(&exe, None, None).unwrap();
            (r.vise.unwrap().enabled, r.warnings.len())
        };
        // An antivirus took it at the last start: the launcher noted that and plays without it.
        put("launcher/menu-problem.txt", "v2.2.1 on\nmenu_blocked:plugins/vise-menu.asi\ntried 1 launcher 2.2.1 engine 100");
        assert_eq!(look(), (false, 1));
        put("launcher/menu-problem.txt", "v2.1.0 on\nmenu_blocked:plugins/vise-menu.asi");
        assert_eq!(look(), (true, 0), "another engine's problem");
        // Switched off, but the launcher leaves it in place while a mod of the user's needs it.
        suspect_settings(&home, serde_json::json!({ "mod_menu": false }));
        fs::write(dir.join(PROXY), "MZ").unwrap();
        assert_eq!(look(), (false, 0), "the next start parks it");
        for f in ["mods/stream/vehicles/car.ytd", "plugins/Kerosene.asi", "plugins/vi-emotes-pose.asi"] {
            put(&format!("versions/v2.2.1/{f}"), "x");
            assert_eq!(look(), (true, 0), "{f}");
            fs::remove_file(dir.join(f)).unwrap();
        }
        assert_eq!(look(), (false, 0));
    }

    #[test]
    fn a_plugin_parked_by_suspects_launcher_is_found_and_comes_back() {
        let (_t, exe, _) = suspect_fixture();
        let dir = exe.parent().unwrap();
        let parked = dir.join("plugins/disabled/SpotifyRadioVise.asi");
        fs::create_dir_all(parked.parent().unwrap()).unwrap();
        fs::write(&parked, "MZ").unwrap();
        let on = dir.join("plugins/SpotifyRadioVise.asi");
        let f = crate::library::RecFile { path: on.clone(), sha256: String::new(), slot: Some(Slot::Plugin), backup: None, game: false };
        assert_eq!(f.locate(), Some((parked.clone(), false)), "it is off, not missing");
        assert!(scan(&inspect(&exe, None, None).unwrap()).iter().any(|m| m.path == parked && !m.enabled));
        assert_eq!(toggle(&parked, Slot::Plugin, true).unwrap(), on);
    }

    #[test]
    fn the_engine_suspect_starts_is_the_chosen_one_or_the_newest() {
        let (_t, old, _) = suspect_fixture();
        let home = suspect_home(old.parent().unwrap());
        for (tag, settings, at) in [("v9.0.0", "settings.ini", 900), ("v2.10.0-beta.2", "suspect.toml", 300), ("v2.10.0-beta.10", "suspect.toml", 200)] {
            suspect_install(&home, tag, settings, at);
        }
        fs::create_dir_all(home.join("versions/v99.0.0")).unwrap(); // still being unpacked
        let now = || suspect_engine(&home).unwrap().parent().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(now(), "v2.10.0-beta.10");
        suspect_install(&home, "v2.10.0", "suspect.toml", 50);
        assert_eq!(now(), "v2.10.0");
        assert!(inspect(&old, None, None).unwrap().warnings[0].contains("2.10.0"));
        suspect_settings(&home, serde_json::json!({ "selected": "v2.2.1" }));
        assert_eq!(now(), "v2.2.1");
        suspect_settings(&home, serde_json::json!({ "selected": "v3.0.0" }));
        assert_eq!(now(), "v2.10.0", "a chosen version that is gone");
        assert_eq!(suspect_engine(&home.join("nothing")), None);
    }

    #[test]
    fn refuses_launchers_and_the_game_itself() {
        let (_t, exe) = fixture();
        let dir = exe.parent().unwrap();
        for n in ["vodka-launcher.exe", GAME_EXE] {
            fs::write(dir.join(n), "MZ").unwrap();
            assert!(validate_exe(&dir.join(n)).is_err());
        }
        assert!(validate_exe(Path::new("vodka.exe")).is_err());
    }

    #[test]
    fn a_custom_folder_is_its_own_mod_folder_and_never_an_official_runner() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("my mods");
        fs::create_dir_all(&dir).unwrap();
        let r = inspect(&dir, None, None).unwrap();
        assert!(r.custom && !r.is_vodka);
        assert_eq!((r.name.as_str(), &r.native_dir, &r.dir), (CUSTOM, &dir, &dir));
        assert!(!dir.join(".palm-write-check").exists());
        assert!(inspect(&t.path().join("missing"), None, None).unwrap_err().to_string().contains("does not exist"));
        assert!(inspect(Path::new("relative"), None, None).is_err());
        fs::write(dir.join(GAME_EXE), "MZ").unwrap();
        assert!(inspect(&dir, None, None).unwrap_err().to_string().contains("game"));
    }

    #[test]
    fn a_vodka_folder_chosen_as_custom_runner_is_used_as_vodka() {
        let (_t, exe) = fixture();
        let dir = exe.parent().unwrap();
        assert_eq!(vodka_in(dir), Some(exe.clone()));
        assert_eq!(vodka_in(&exe), None, "the program itself needs no search");
        let r = inspect(&vodka_in(dir).unwrap(), None, None).unwrap();
        assert_eq!((r.name.as_str(), &r.native_dir, r.custom), ("Vodka", &dir.join("mods"), false));
        // A renamed offline copy, and folders without one
        fs::write(dir.join("vodka-launcher.exe"), "MZ").unwrap();
        fs::rename(&exe, dir.join("vodka-offline.exe")).unwrap();
        assert_eq!(vodka_in(dir), Some(dir.join("vodka-offline.exe")));
        fs::remove_file(dir.join("vodka-offline.exe")).unwrap();
        assert_eq!(vodka_in(dir), None, "its launcher is no runner");
        assert_eq!(vodka_in(&dir.join("gone")), None);
    }

    /// It has Vodka's layout, but is not the discontinued Vodka.
    #[test]
    fn vodka_continued_is_a_runner_of_its_own() {
        let (_t, exe) = fixture();
        let dir = exe.parent().unwrap();
        let own = dir.join("Vodka-Continued.exe");
        fs::write(&own, "MZ").unwrap();
        assert_eq!(vodka_in(dir).and_then(|e| e.file_name().map(|n| n.to_ascii_lowercase())), Some("vodka-continued.exe".into()), "also with a vodka.exe beside it");
        let r = inspect(&own, None, None).unwrap();
        assert_eq!((r.name.as_str(), &r.native_dir, r.is_vodka, r.custom), (CONTINUED, &dir.join("mods"), true, false));
        assert_eq!((kind(&own), kind(&exe), kind(&dir.join("vodka-offline.exe"))), (Some(CONTINUED), Some("Vodka"), Some("Vodka")));
    }

    /// As version 1.1.4 Beta 1 lies on disk.
    pub fn continued_fixture() -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("VodkaContinued");
        fs::create_dir_all(dir.join("native")).unwrap();
        for f in [CONTINUED_EXE, CONTINUED_LAUNCHER, "native/vodka-native.exe"] {
            fs::write(dir.join(f), "MZ").unwrap();
        }
        fs::write(dir.join("CHANGELOG.md"), "# Changelog\n\n## 1.1.4 Beta 1 - Path tracing\n\n## 1.1.3 - A fix\n").unwrap();
        (t, dir.join(CONTINUED_EXE))
    }

    #[test]
    fn vodka_continued_is_chosen_by_its_launcher_and_read_with_its_own_settings() {
        let (t, exe) = continued_fixture();
        let (dir, roaming) = (exe.parent().unwrap(), t.path().join("roaming"));
        let launcher = dir.join(CONTINUED_LAUNCHER);
        assert_eq!(picked(launcher.clone(), t.path()).unwrap(), (exe.clone(), None));
        assert_eq!(known_as(dir.join("native/vodka-native.exe")), exe, "its second renderer is no runner of its own");
        assert_eq!(known_as(t.path().join("native/vodka-native.exe")), t.path().join("native/vodka-native.exe"));
        assert_eq!(version_of(&exe).as_deref(), Some("1.1.4-beta.1"));
        fs::write(dir.join("CHANGELOG.md"), "# Changelog\n\n## 1.1.4 - Path tracing\n\n## 1.1.4 Beta 1 - Path tracing\n").unwrap();
        assert_eq!(version_of(&exe).as_deref(), Some("1.1.4"));

        // The original's place, for a copy that was set up there.
        let shared = roaming.join("app.skuza.vodka");
        fs::create_dir_all(&shared).unwrap();
        let config = |runner: &Path, mods: &str| serde_json::json!({ "paths": { "larpExe": runner, "modsDir": mods }, "launch": { "disableNativeMods": true } }).to_string();
        fs::write(shared.join("launcher-config.json"), config(&exe, "D:\\shared")).unwrap();
        assert_eq!(config_for(&exe, &roaming).unwrap().mods_dir, Some("D:\\shared".into()));
        // Beside it wins, unless that names another program.
        fs::write(dir.join("launcher-config.json"), config(&exe, "D:\\own")).unwrap();
        let own = config_for(&exe, &roaming).unwrap();
        assert_eq!(own.mods_dir, Some("D:\\own".into()));
        let r = inspect(&exe, None, Some(&own)).unwrap();
        assert_eq!(r.native_dirs, [PathBuf::from("D:\\own"), dir.join("mods")]);
        assert_eq!(r.native_disabled.as_deref(), Some("Native mods are switched off in Vodka Continued's launcher."));
        fs::write(dir.join("launcher-config.json"), config(&dir.join("other.exe"), "D:\\own")).unwrap();
        assert_eq!(config_for(&exe, &roaming).unwrap().mods_dir, Some("D:\\shared".into()));
        assert_eq!(config_for(&dir.join("vodka.exe"), &roaming).unwrap().path, shared.join("launcher-config.json"), "the original only has the one");

        fs::remove_file(&exe).unwrap();
        assert!(picked(launcher, t.path()).unwrap_err().to_string().contains("not beside this launcher"));
        assert!(names_own(CONTINUED, "Mod-Vodka_Continued-1.0.zip") && !names_own(CONTINUED, "Mod-vodka.zip"));
    }

    /// LarpCity / CNF: engine and VISE in Larp\bin, game mods in Larp\mods.
    pub fn cnf_fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("Larp");
        let bin = home.join("bin");
        fs::create_dir_all(bin.join("plugins")).unwrap();
        fs::create_dir_all(bin.join("scripts")).unwrap();
        fs::create_dir_all(home.join("mods")).unwrap();
        let exe = bin.join("larp.exe");
        let launcher = home.join(CNF_LAUNCHER);
        for f in [&exe, &launcher, &bin.join("vise_core.dll"), &bin.join("xinput1_4.dll")] {
            fs::write(f, "MZ").unwrap();
        }
        fs::write(home.join("series-x.cmd"), "@echo off").unwrap();
        (t, exe, launcher)
    }

    #[test]
    fn cnf_larpcity_runner_is_understood() {
        let (t, exe, launcher) = cnf_fixture();
        assert_eq!(known_as(launcher.clone()), exe);
        assert_eq!(picked(launcher.clone(), t.path()).unwrap(), (exe.clone(), None));
        let r = inspect(&exe, None, None).unwrap();
        let home = exe.parent().unwrap().parent().unwrap();
        assert_eq!((r.name.as_str(), &r.dir, &r.native_dir), (CNF, &exe.parent().unwrap().to_path_buf(), &home.join("mods")));
        assert!(r.vise.is_some() && r.warnings.is_empty(), "{:?}", r.warnings);
        assert!(names_own(CNF, "Mod_CNF-1.0.zip") && names_own(CNF, "LarpCity_Patch.zip") && !names_own(CNF, "Mod_Tequila.zip"));

        fs::remove_file(&exe).unwrap();
        assert!(picked(launcher.clone(), t.path()).unwrap_err().to_string().contains("CNF's game engine"));
    }

    /// As version 0.8.2 lies on disk once its Native engine is set up.
    pub fn tequila_fixture() -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("Tequila");
        fs::create_dir_all(dir.join("native")).unwrap();
        for f in ["tequila.exe", "tequila-launcher.exe", "tequila-mods.exe", "native/tequila.exe", "native/tequila-native.exe"] {
            fs::write(dir.join(f), "MZ").unwrap();
        }
        fs::write(dir.join("CHANGELOG.md"), "# Changelog — Tequila\n\n## v0.8.2 (2026-12-29) — Mod Manager V2\n\n## v0.8.1 (2026-12-28) — Stability\n").unwrap();
        (t, dir.join("tequila.exe"))
    }

    #[test]
    fn tequila_is_one_runner_with_two_engines() {
        let (t, exe) = tequila_fixture();
        let (dir, roaming) = (exe.parent().unwrap(), t.path().join("roaming"));
        let launcher = dir.join("tequila-launcher.exe");
        assert_eq!(picked(launcher.clone(), t.path()).unwrap(), (exe.clone(), None));
        for f in ["native/tequila.exe", "native/tequila-native.exe"] {
            assert_eq!(known_as(dir.join(f)), exe, "{f}");
        }
        assert!(!is_runner_name("tequila-mods.exe") && !is_runner_name("tequila-native.exe") && is_runner_name("Tequila.exe"));
        assert_eq!(vodka_in(dir), Some(exe.clone()), "a folder chosen as a custom runner");
        let r = inspect(&exe, None, None).unwrap();
        assert_eq!((r.name.as_str(), &r.native_dir, r.version.as_deref(), r.is_vodka, r.test), (TEQUILA, &dir.join("mods"), Some("0.8.2"), false, false));
        assert!(r.native_disabled.is_none() && r.warnings.is_empty(), "{:?}", r.warnings);

        // Its settings: in a folder of its own, not Vodka's, unless they lie beside it.
        let config = |data: &str| serde_json::json!({ "paths": { "larpExe": exe, "dataDir": data } }).to_string();
        for (folder, data) in [("app.skuza.vodka", "D:\\vodka"), ("app.tequila.launcher", "D:\\tequila")] {
            fs::create_dir_all(roaming.join(folder)).unwrap();
            fs::write(roaming.join(folder).join("launcher-config.json"), config(data)).unwrap();
        }
        assert_eq!(config_for(&exe, &roaming).unwrap().data, Some("D:\\tequila".into()));
        fs::write(dir.join("launcher-config.json"), config("D:\\own")).unwrap();
        assert_eq!(config_for(&exe, &roaming).unwrap().data, Some("D:\\own".into()));

        // Each way its launcher switches mods off.
        let off = || inspect(&exe, None, None).unwrap().native_disabled;
        fs::create_dir_all(dir.join("mods")).unwrap();
        fs::write(dir.join("mods/all-off.txt"), "").unwrap();
        assert_eq!(off().as_deref(), Some("Native mods are switched off in Tequila's launcher."));
        fs::remove_file(dir.join("mods/all-off.txt")).unwrap();
        fs::create_dir_all(dir.join("ModLibrary")).unwrap();
        for (state, is_off) in [(r#"{"active":"Vanilla"}"#, true), (r#"{"active":"Default","safe":true}"#, true), (r#"{"active":"Default","safe":false}"#, false)] {
            fs::write(dir.join("ModLibrary/state.json"), state).unwrap();
            assert_eq!(off().is_some(), is_off, "{state}");
        }

        // Its launcher's own VISE takes the place of Palm's in the Native engine.
        fs::write(dir.join("native/vise_core.dll"), "MZ").unwrap();
        assert!(inspect(&exe, None, None).unwrap().warnings[0].contains("Turn VISE off in Tequila's launcher"));
        // Tequila 2 mirrors Palm's root VISE into native\; that copy is not a conflict.
        fs::write(dir.join("vise_core.dll"), "MZ").unwrap();
        assert!(inspect(&exe, None, None).unwrap().warnings.is_empty());

        fs::remove_file(&exe).unwrap();
        assert!(picked(launcher, t.path()).unwrap_err().to_string().starts_with("tequila.exe is not beside this launcher. Extract the whole Tequila download"));
        assert!(names_own(TEQUILA, "Mod_Tequila-1.0.zip") && !names_own(TEQUILA, "Mod-vodka.zip"));
    }

    #[test]
    fn tells_test_builds_from_stable_ones() {
        let p = |s: &str| PathBuf::from(s);
        assert!(is_test_build(&p(r"C:\Games\Vodka-0.9.0-rc.2\vodka.exe"), Some("0.9.0")));
        assert!(is_test_build(&p(r"C:\Games\Vodka Beta\vodka.exe"), None));
        assert!(is_test_build(&p(r"C:\Games\Vodka\vodka.exe"), Some("0.9.1-rc.1")));
        assert!(is_test_build(&p(r"C:\Games\VodkaRC3\vodka.exe"), None) == false, "only whole words count");
        assert!(is_test_build(&p(r"C:\Games\Vodka rc3\vodka.exe"), None));
        assert!(!is_test_build(&p(r"C:\Games\Vodka\vodka.exe"), Some("0.8.2")));
        assert!(!is_test_build(&p(r"D:\Devices\Vodka\vodka.exe"), None));
        assert!(!is_test_build(&p(r"C:\dev\Vodka\vodka.exe"), Some("0.8.2")), "a plain word above the folder is not a test build");
        assert!(is_test_build(&p(r"C:\Games\Vodka Test\vodka.exe"), None));
        assert!(is_test_build(&p(r"C:\Games\Vodka-0.9.0-rc.2\Vodka\vodka.exe"), None));
        assert!(!is_test_build(&p(r"C:\Users\x\Desktop\Vodka-0.8.2\vodka.exe"), Some("0.8.2")));
    }
}
