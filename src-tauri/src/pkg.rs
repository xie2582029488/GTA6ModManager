//! Local installer packages ("package mods"): a mod folder that ships its own PowerShell
//! installer which rebuilds the game's files (`Install.ps1` / `Uninstall.ps1` / `Status.ps1`).
//!
//! Palm's normal pipeline copies files into the runner's folders; a package cannot go through it.
//! Here each package is installed by running its own script after the user confirmed it, and
//! uninstalled by running its own uninstall script. What was installed is written to
//! `packages.json` in Palm's data folder, together with the size of the game's `data.rpf` before
//! the install, so the uninstall can be checked against it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// The environment key Tequila v1.1.0 native needs when a package rebuilds the game's files.
const ENV_KEY: &str = "LARP_MOD_TITLE_SIZE";
const DOC: &str = "packages.json";
const PS: &str = "powershell.exe";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct PkgDoc {
    /// Folders the user added; each holds packages, or is one itself.
    pub roots: Vec<String>,
    /// Installed packages, by lower-case folder path.
    pub installed: BTreeMap<String, InstalledPkg>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct InstalledPkg {
    pub dir: String,
    pub name: String,
    pub at: i64,
    /// Length of the game's data.rpf before the install; the uninstall must give it back.
    pub data_rpf_len: Option<u64>,
    /// Palm wrote the environment key itself (the installer may have written it already).
    pub env_set: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageInfo {
    pub id: String,
    pub dir: String,
    pub name: String,
    pub version: String,
    pub runner: String,
    pub game: String,
    pub install_script: String,
    pub uninstall_script: String,
    pub status_script: String,
    pub install_sha256: String,
    pub installed: bool,
    pub installed_at: Option<i64>,
    /// The value the Tequila environment key has now, if any.
    pub env: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PkgRun {
    pub ok: bool,
    pub code: i32,
    pub output: String,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn s(p: &Path) -> String {
    p.to_string_lossy().trim_end_matches(['\\', '/']).to_string()
}

fn key(p: &Path) -> String {
    s(p).replace('/', "\\").to_lowercase()
}

fn read(data: &Path) -> PkgDoc {
    crate::fsx::read_json(&data.join(DOC)).unwrap_or_default()
}

fn save(data: &Path, doc: &PkgDoc) {
    let _ = crate::fsx::write_json(&data.join(DOC), doc);
}

/// Text of a PowerShell file: UTF-16 with BOM, or UTF-8 (with or without BOM).
fn read_text(p: &Path) -> String {
    let b = fs::read(p).unwrap_or_default();
    if b.starts_with(&[0xFF, 0xFE]) {
        let u: Vec<u16> = b[2..].chunks(2).map(|c| if c.len() == 2 { u16::from_le_bytes([c[0], c[1]]) } else { 0 }).collect();
        String::from_utf16_lossy(&u)
    } else {
        String::from_utf8_lossy(&b).into_owned()
    }
}

/// A `$script:Name = 'value'` line of Common.ps1.
fn ps_var(text: &str, name: &str) -> Option<String> {
    for line in text.lines() {
        let t = line.trim();
        if !t.contains(name) || !t.contains('=') {
            continue;
        }
        let eq = t.find('=')?;
        let rhs = t[eq + 1..].trim();
        if let Some(rest) = rhs.strip_prefix('\'') {
            return rest.split('\'').next().map(str::to_string);
        }
        if let Some(rest) = rhs.strip_prefix('"') {
            return rest.split('"').next().map(str::to_string);
        }
    }
    None
}

fn script_base(dir: &Path) -> PathBuf {
    let inner = dir.join("scripts");
    if inner.is_dir() { inner } else { dir.to_path_buf() }
}

fn pick(base: &Path, names: &[&str]) -> Option<PathBuf> {
    names.iter().map(|n| base.join(n)).find(|p| p.is_file())
}

/// A folder that holds a package's own PowerShell installer and uninstaller.
pub fn is_package(dir: &Path) -> bool {
    let b = script_base(dir);
    pick(&b, &["Install.ps1", "Install-Larp.ps1"]).is_some() && pick(&b, &["Uninstall.ps1", "Uninstall-Larp.ps1"]).is_some()
}

fn detect(dir: &Path) -> Option<PackageInfo> {
    let b = script_base(dir);
    let install = pick(&b, &["Install.ps1", "Install-Larp.ps1"])?;
    let uninstall = pick(&b, &["Uninstall.ps1", "Uninstall-Larp.ps1"])?;
    let status = pick(&b, &["Status.ps1", "Status-Larp.ps1"]).unwrap_or_default();
    let common = read_text(&b.join("Common.ps1"));
    let name = ps_var(&common, "PackName")
        .filter(|x| !x.is_empty())
        .unwrap_or_else(|| dir.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default());
    let version = ps_var(&common, "PackVersion").unwrap_or_default();
    let sha = crate::fsx::sha256_file(&install).unwrap_or_default();
    Some(PackageInfo {
        id: key(dir),
        dir: s(dir),
        name,
        version,
        runner: String::new(),
        game: String::new(),
        install_script: s(&install),
        uninstall_script: s(&uninstall),
        status_script: if status.as_os_str().is_empty() { String::new() } else { s(&status) },
        install_sha256: sha,
        installed: false,
        installed_at: None,
        env: None,
    })
}

fn query_env() -> Option<String> {
    let cmd = format!("[Environment]::GetEnvironmentVariable('{ENV_KEY}','User')");
    let mut c = Command::new(PS);
    c.args(["-NoProfile", "-NonInteractive", "-Command", &cmd]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let out = c.output().ok()?;
    let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!v.is_empty()).then_some(v)
}

fn set_env(v: &str) {
    let cmd = if v.is_empty() {
        format!("[Environment]::SetEnvironmentVariable('{ENV_KEY}',$null,'User')")
    } else {
        format!("[Environment]::SetEnvironmentVariable('{ENV_KEY}','{v}','User')")
    };
    let mut c = Command::new(PS);
    c.args(["-NoProfile", "-NonInteractive", "-Command", &cmd]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let _ = c.output();
}

/// Every package under the folders the user added, with its install state.
pub fn list(data: &Path, runner: Option<&Path>, game: Option<&Path>) -> Vec<PackageInfo> {
    let doc = read(data);
    let env = query_env();
    let mut out: Vec<PackageInfo> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut dirs: Vec<PathBuf> = Vec::new();
    for root in &doc.roots {
        let r = PathBuf::from(root);
        if is_package(&r) {
            dirs.push(r.clone());
        }
        if let Ok(rd) = fs::read_dir(&r) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() && is_package(&p) {
                    dirs.push(p);
                }
            }
        }
    }
    dirs.sort();
    for d in dirs {
        let k = key(&d);
        if !seen.insert(k.clone()) {
            continue;
        }
        let Some(mut info) = detect(&d) else { continue };
        info.runner = runner.map(s).unwrap_or_default();
        info.game = game.map(s).unwrap_or_default();
        info.env = env.clone();
        if let Some(rec) = doc.installed.get(&k) {
            info.installed = true;
            info.installed_at = Some(rec.at);
        }
        out.push(info);
    }
    out
}

/// Add a folder to the list and read it. A package folder itself adds its parent.
pub fn add_root(data: &Path, path: &str, runner: Option<&Path>, game: Option<&Path>) -> Result<Vec<PackageInfo>, String> {
    let p = PathBuf::from(path);
    if !p.is_dir() {
        return Err("That folder does not exist.".into());
    }
    let root = if is_package(&p) { p.parent().map(Path::to_path_buf).unwrap_or_else(|| p.clone()) } else { p };
    let r = s(&root);
    let mut doc = read(data);
    if !doc.roots.iter().any(|x| x.eq_ignore_ascii_case(&r)) {
        doc.roots.push(r);
        save(data, &doc);
    }
    Ok(list(data, runner, game))
}

pub fn remove_root(data: &Path, path: &str, runner: Option<&Path>, game: Option<&Path>) -> Vec<PackageInfo> {
    let p = PathBuf::from(path);
    let k = key(&p);
    let mut doc = read(data);
    doc.roots.retain(|x| !x.eq_ignore_ascii_case(path) && !x.eq_ignore_ascii_case(&k));
    save(data, &doc);
    list(data, runner, game)
}

/// Read one of a package's scripts as text (used by the AI-assisted install pre-check).
pub fn script_text(dir: &str, action: &str) -> Result<String, String> {
    let d = PathBuf::from(dir);
    let Some(info) = detect(&d) else {
        return Err(format!("No PowerShell installer found in {dir}."));
    };
    let path = match action {
        "install" => info.install_script,
        "uninstall" => info.uninstall_script,
        "status" if !info.status_script.is_empty() => info.status_script,
        "status" => return Err("This package has no Status.ps1.".into()),
        _ => return Err(format!("Unknown action: {action}")),
    };
    Ok(read_text(Path::new(&path)))
}

fn quote(x: &str) -> String {
    format!("'{}'", x.replace('\'', "''"))
}

/// Run a package's own script: `install`, `uninstall` or `status`. Blocks until it ends.
pub fn run(data: &Path, dir: &str, action: &str, runner: Option<&Path>, game: Option<&Path>) -> PkgRun {
    let fail = |msg: String| PkgRun { ok: false, code: -1, output: msg };
    let d = PathBuf::from(dir);
    let Some(info) = detect(&d) else {
        return fail(format!("No PowerShell installer found in {dir}."));
    };
    let runner_s = runner.map(s).unwrap_or_default();
    let game_s = game.map(s).unwrap_or_default();
    if action != "status" && runner_s.is_empty() {
        return fail("No runner is set in Palm yet. Choose the game folder and the runner first (Settings).".into());
    }
    if action == "install" && game_s.is_empty() {
        return fail("No game folder is set in Palm yet. Choose it first (Settings).".into());
    }
    let script = match action {
        "install" => info.install_script.clone(),
        "uninstall" => info.uninstall_script.clone(),
        "status" => {
            if info.status_script.is_empty() {
                return fail("This package has no Status.ps1.".into());
            }
            info.status_script.clone()
        }
        _ => return fail(format!("Unknown action: {action}")),
    };
    let args = match action {
        "install" => format!("-GameDir {} -GameRoot {} -Yes -NoDialog", quote(&runner_s), quote(&game_s)),
        "uninstall" => format!("-GameDir {} -Yes", quote(&runner_s)),
        _ => format!("-GameDir {}", quote(&runner_s)),
    };
    // The script writes to the console in UTF-8 so its Chinese lines come back readable.
    let ps = format!(
        "$ProgressPreference='SilentlyContinue'; [Console]::OutputEncoding=[System.Text.Encoding]::UTF8; $OutputEncoding=[Console]::OutputEncoding; & {} {}; exit $LASTEXITCODE",
        quote(&script),
        args
    );
    let before_len = if action == "install" {
        fs::metadata(Path::new(&game_s).join("data.rpf")).ok().map(|m| m.len())
    } else {
        None
    };
    let mut cmd = Command::new(PS);
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &ps]);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let (ok, code, mut text) = match cmd.output() {
        Ok(o) => {
            let mut t = String::from_utf8_lossy(&o.stdout).into_owned();
            let e = String::from_utf8_lossy(&o.stderr);
            if !e.trim().is_empty() {
                t.push_str("\n[stderr]\n");
                t.push_str(&e);
            }
            (o.status.success(), o.status.code().unwrap_or(-1), t)
        }
        Err(e) => (false, -1, format!("Could not start PowerShell: {e}")),
    };
    let mut notes = String::new();
    if ok && action == "install" {
        let mut doc = read(data);
        let mut env_set = false;
        if query_env().as_deref() != Some("0") {
            set_env("0");
            env_set = true;
            notes.push_str(&format!("\n[manager] Set the user environment variable {ENV_KEY}=0.\n"));
        }
        doc.installed.insert(
            key(&d),
            InstalledPkg { dir: s(&d), name: info.name.clone(), at: now(), data_rpf_len: before_len, env_set },
        );
        save(data, &doc);
    }
    if ok && action == "uninstall" {
        let mut doc = read(data);
        let rec = doc.installed.remove(&key(&d));
        save(data, &doc);
        if let Some(rec) = rec
            && let Some(before) = rec.data_rpf_len
        {
            match fs::metadata(Path::new(&game_s).join("data.rpf")) {
                Ok(m) if m.len() == before => {
                    notes.push_str(&format!("\n[manager] Checked: data.rpf is back to its size before the install ({before} bytes).\n"))
                }
                Ok(m) => notes.push_str(&format!(
                    "\n[manager] Warning: data.rpf is {} bytes now, it was {before} bytes before the install; the original may not be fully back.\n",
                    m.len()
                )),
                Err(e) => notes.push_str(&format!("\n[manager] Could not read data.rpf after the uninstall: {e}\n")),
            }
        }
        if query_env().as_deref() == Some("0") {
            set_env("");
            notes.push_str(&format!("[manager] Removed the user environment variable {ENV_KEY}=0.\n"));
        }
    }
    text.push_str(&notes);
    PkgRun { ok, code, output: text }
}

/// Headless use from a console: `--pkg list | add <folder> | install <dir> | uninstall <dir> | status <dir> [--out <file>]`.
/// Returns the exit code when the arguments ask for it; None for the normal start of the window.
pub fn cli() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some("--pkg") {
        return None;
    }
    let mut rest: Vec<String> = args.iter().skip(2).cloned().collect();
    let mut out: Option<PathBuf> = None;
    if let Some(i) = rest.iter().position(|a| a == "--out") {
        if i + 1 < rest.len() {
            out = Some(PathBuf::from(rest.remove(i + 1)));
        }
        rest.remove(i);
    }
    let data = crate::app::data_dir(|| {
        let appdata = std::env::var_os("APPDATA").ok_or_else(|| anyhow::anyhow!("Windows did not say where APPDATA is"))?;
        Ok(PathBuf::from(appdata).join("app.gta6modmanager"))
    })
    .ok()?;
    let set: crate::app::Settings = crate::fsx::read_json(&data.join("settings.json")).unwrap_or_default();
    let runner = set.runner_exe.as_deref().and_then(Path::parent).map(Path::to_path_buf);
    let game = set.game_dir.clone();
    let action = rest.first().map(String::as_str).unwrap_or("");
    let (text, code) = match action {
        "list" => (serde_json::to_string_pretty(&list(&data, runner.as_deref(), game.as_deref())).unwrap_or_default(), 0),
        "add" => match rest.get(1) {
            Some(p) => match add_root(&data, p, runner.as_deref(), game.as_deref()) {
                Ok(l) => (serde_json::to_string_pretty(&l).unwrap_or_default(), 0),
                Err(e) => (e, 1),
            },
            None => ("missing folder".to_string(), 1),
        },
        "install" | "uninstall" | "status" => match rest.get(1) {
            Some(dir) => {
                let r = run(&data, dir, action, runner.as_deref(), game.as_deref());
                let code = if r.ok { 0 } else { 1 };
                (serde_json::to_string_pretty(&r).unwrap_or_default(), code)
            }
            None => ("missing package folder".to_string(), 1),
        },
        _ => ("usage: --pkg list | add <folder> | install|uninstall|status <package folder> [--out <file>]".to_string(), 2),
    };
    if let Some(p) = out {
        let _ = fs::write(&p, text.as_bytes());
    } else {
        println!("{text}");
    }
    Some(code)
}
