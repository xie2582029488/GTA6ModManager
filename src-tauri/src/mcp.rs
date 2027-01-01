//! One-click MCP connection: writes this program into the settings of the AI clients found on
//! this PC, so the user does not have to edit `mcp.json` by hand. Unknown clients (such as
//! Doubao) take the JSON that the settings page copies.
//!
//! Every write keeps the file as it was the first time this program touched it, and a file that
//! is not a JSON object is never overwritten.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::fsx;

/// The key this program's server goes by in every MCP client.
pub const SERVER: &str = "gta6modmanager";

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct McpClient {
    pub id: String,
    pub name: String,
    pub path: String,
    /// The folder the client keeps its settings in exists: it is very likely installed.
    pub installed: bool,
    /// The settings file itself exists.
    pub exists: bool,
    /// This program is already written into its settings.
    pub connected: bool,
    /// Found on the PC, but it only takes a pasted JSON (such as Doubao): shown so the user sees it and copies.
    pub manual: bool,
}

#[derive(Clone)]
struct Spec {
    id: &'static str,
    name: &'static str,
    path: PathBuf,
    /// Where the client keeps its servers: `mcpServers` almost everywhere, `servers` in VS Code.
    key: &'static str,
    /// VS Code wants the transport type stated.
    vscode: bool,
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).filter(|p| !p.as_os_str().is_empty())
}

fn specs(appdata: Option<PathBuf>, home: Option<PathBuf>) -> Vec<Spec> {
    let mut v = Vec::new();
    if let Some(a) = appdata {
        v.push(Spec { id: "claude", name: "Claude Desktop", path: a.join("Claude").join("claude_desktop_config.json"), key: "mcpServers", vscode: false });
        v.push(Spec {
            id: "cline",
            name: "Cline (VS Code)",
            path: a.join("Code").join("User").join("globalStorage").join("saoudrizwan.claude-dev").join("settings").join("cline_mcp_settings.json"),
            key: "mcpServers",
            vscode: false,
        });
        v.push(Spec { id: "vscode", name: "VS Code", path: a.join("Code").join("User").join("mcp.json"), key: "servers", vscode: true });
    }
    if let Some(h) = home {
        v.push(Spec { id: "cursor", name: "Cursor", path: h.join(".cursor").join("mcp.json"), key: "mcpServers", vscode: false });
        v.push(Spec { id: "windsurf", name: "Windsurf", path: h.join(".codeium").join("windsurf").join("mcp_config.json"), key: "mcpServers", vscode: false });
    }
    v
}

fn view(s: &Spec) -> McpClient {
    let installed = s.path.parent().is_some_and(|d| d.is_dir());
    let exists = s.path.is_file();
    let connected = exists && fsx::read_json::<Value>(&s.path).ok().is_some_and(|v| v[s.key].get(SERVER).is_some());
    McpClient { id: s.id.into(), name: s.name.into(), path: s.path.display().to_string(), installed, exists, connected, manual: false }
}

/// The clients on this PC, with whether this program is already in their settings.
pub fn clients() -> Vec<McpClient> {
    let mut v = clients_in(env_dir("APPDATA"), env_dir("USERPROFILE").or_else(|| env_dir("HOME")));
    v.extend(found_others());
    v
}

/// AI apps found on this PC that keep their MCP servers somewhere this program cannot write. They are
/// only reported, so the connect window can show them with the JSON to paste into their own settings.
fn found_others() -> Vec<McpClient> {
    let local = env_dir("LOCALAPPDATA");
    let roam = env_dir("APPDATA");
    let home = env_dir("USERPROFILE").or_else(|| env_dir("HOME"));
    let mut v = Vec::new();
    let mut push = |id: &str, name: &str, hit: Option<PathBuf>| {
        if let Some(path) = hit {
            v.push(McpClient { id: id.into(), name: name.into(), path: path.display().to_string(), installed: true, exists: false, connected: false, manual: true });
        }
    };
    push(
        "doubao",
        "豆包 (Doubao)",
        [
            local.as_ref().map(|p| p.join("Doubao")),
            local.as_ref().map(|p| p.join("Programs").join("Doubao")),
            roam.as_ref().map(|p| p.join("Doubao")),
            roam.as_ref().map(|p| p.join("Microsoft").join("Windows").join("Start Menu").join("Programs").join("豆包.lnk")),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.exists()),
    );
    push("cherry", "Cherry Studio", roam.as_ref().map(|p| p.join("CherryStudio")).filter(|p| p.exists()));
    push("chatbox", "Chatbox", local.as_ref().map(|p| p.join("Chatbox")).filter(|p| p.exists()));
    push("claude_code", "Claude Code", home.as_ref().map(|p| p.join(".claude")).filter(|p| p.exists()));
    v
}

pub fn clients_in(appdata: Option<PathBuf>, home: Option<PathBuf>) -> Vec<McpClient> {
    specs(appdata, home).iter().map(view).collect()
}

/// Write this program (run with `--mcp`) into the settings of client `id`.
pub fn connect(id: &str, exe: &Path) -> Result<McpClient> {
    connect_in(id, exe, env_dir("APPDATA"), env_dir("USERPROFILE").or_else(|| env_dir("HOME")))
}

pub fn connect_in(id: &str, exe: &Path, appdata: Option<PathBuf>, home: Option<PathBuf>) -> Result<McpClient> {
    let spec = specs(appdata, home).into_iter().find(|s| s.id == id).with_context(|| format!("Unknown AI client: {id}"))?;
    let mut root = read_root(&spec)?;
    let exe = exe.display().to_string();
    let entry = if spec.vscode { json!({ "type": "stdio", "command": exe, "args": ["--mcp"] }) } else { json!({ "command": exe, "args": ["--mcp"] }) };
    servers_mut(&mut root, &spec)?.insert(SERVER.to_string(), entry);
    write_root(&spec, &root)?;
    Ok(view(&spec))
}

/// Take this program out of the client's settings again. Everything else is left alone.
pub fn disconnect(id: &str) -> Result<McpClient> {
    disconnect_in(id, env_dir("APPDATA"), env_dir("USERPROFILE").or_else(|| env_dir("HOME")))
}

pub fn disconnect_in(id: &str, appdata: Option<PathBuf>, home: Option<PathBuf>) -> Result<McpClient> {
    let spec = specs(appdata, home).into_iter().find(|s| s.id == id).with_context(|| format!("Unknown AI client: {id}"))?;
    if !spec.path.is_file() {
        return Ok(view(&spec));
    }
    let mut root = read_root(&spec)?;
    if let Some(holder) = root.as_object_mut().and_then(|o| o.get_mut(spec.key)).and_then(|h| h.as_object_mut()) {
        holder.remove(SERVER);
    }
    write_root(&spec, &root)?;
    Ok(view(&spec))
}

fn read_root(spec: &Spec) -> Result<Value> {
    if !spec.path.exists() {
        return Ok(json!({}));
    }
    let text = fs::read_to_string(&spec.path).with_context(|| format!("Could not read {}", spec.path.display()))?;
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    let v: Value = serde_json::from_str(&text).with_context(|| format!("{} is not valid JSON; nothing was changed", spec.path.display()))?;
    if !v.is_object() {
        bail!("{} does not hold a JSON object; nothing was changed", spec.path.display());
    }
    Ok(v)
}

fn servers_mut<'a>(root: &'a mut Value, spec: &Spec) -> Result<&'a mut Map<String, Value>> {
    let obj = root.as_object_mut().context("the settings are not a JSON object")?;
    let holder = obj.entry(spec.key.to_string()).or_insert_with(|| json!({}));
    holder.as_object_mut().with_context(|| format!("{} in {} is not a JSON object; nothing was changed", spec.key, spec.path.display()))
}

fn write_root(spec: &Spec, root: &Value) -> Result<()> {
    if let Some(dir) = spec.path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("Could not create {}", dir.display()))?;
    }
    // The file as it was the first time this program touched it, kept beside it.
    if spec.path.is_file() {
        let bak = spec.path.with_file_name(format!("{}.before-gta6modmanager", spec.path.file_name().and_then(|n| n.to_str()).unwrap_or("settings.json")));
        if !bak.exists() {
            let _ = fs::copy(&spec.path, &bak);
        }
    }
    fsx::write_json(&spec.path, root).with_context(|| format!("Could not write {}", spec.path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exe() -> &'static Path {
        Path::new("C:/Apps/GTA6ModManager/GTA6ModManager.exe")
    }

    #[test]
    fn writes_into_claude_desktop_and_leaves_the_rest_alone() {
        let t = tempfile::tempdir().unwrap();
        let appdata = t.path().join("Roaming");
        let claude = appdata.join("Claude");
        fs::create_dir_all(&claude).unwrap();
        fs::write(claude.join("claude_desktop_config.json"), r#"{"mcpServers":{"other":{"command":"x"}},"theme":"dark"}"#).unwrap();
        let before: Value = serde_json::from_str(&fs::read_to_string(claude.join("claude_desktop_config.json")).unwrap()).unwrap();

        let c = connect_in("claude", exe(), Some(appdata.clone()), None).unwrap();
        assert!(c.connected && c.installed && c.exists);
        let v: Value = fsx::read_json(&claude.join("claude_desktop_config.json")).unwrap();
        assert_eq!(v["theme"], "dark", "other settings kept");
        assert_eq!(v["mcpServers"]["other"]["command"], "x", "other servers kept");
        assert_eq!(v["mcpServers"][SERVER]["command"], "C:/Apps/GTA6ModManager/GTA6ModManager.exe");
        assert_eq!(v["mcpServers"][SERVER]["args"][0], "--mcp");
        assert!(claude.join("claude_desktop_config.json.before-gta6modmanager").is_file(), "backup kept");
        let bak: Value = fsx::read_json(&claude.join("claude_desktop_config.json.before-gta6modmanager")).unwrap();
        assert_eq!(bak, before, "backup is the untouched file");

        // Twice is the same as once.
        connect_in("claude", exe(), Some(appdata.clone()), None).unwrap();
        let v: Value = fsx::read_json(&claude.join("claude_desktop_config.json")).unwrap();
        assert_eq!(v["mcpServers"].as_object().unwrap().len(), 2);

        let gone = disconnect_in("claude", Some(appdata.clone()), None).unwrap();
        assert!(!gone.connected);
        let v: Value = fsx::read_json(&claude.join("claude_desktop_config.json")).unwrap();
        assert!(v["mcpServers"].get(SERVER).is_none() && v["mcpServers"]["other"]["command"] == "x" && v["theme"] == "dark");
    }

    #[test]
    fn creates_the_file_for_a_client_that_has_none_yet() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("me");
        fs::create_dir_all(home.join(".cursor")).unwrap();
        let c = connect_in("cursor", exe(), None, Some(home.clone())).unwrap();
        assert!(c.connected && c.installed && c.exists, "{c:?}");
        let v: Value = fsx::read_json(&home.join(".cursor").join("mcp.json")).unwrap();
        assert_eq!(v["mcpServers"][SERVER]["args"][0], "--mcp");
        // Other clients on the list that have no file yet are simply not connected.
        let all = clients_in(None, Some(home.clone()));
        assert!(all.iter().find(|x| x.id == "cursor").unwrap().connected);
        let windsurf = all.iter().find(|x| x.id == "windsurf").unwrap();
        assert!(!windsurf.connected && !windsurf.exists && !windsurf.installed);
    }

    #[test]
    fn vscode_gets_its_servers_key_and_stdio_type() {
        let t = tempfile::tempdir().unwrap();
        let appdata = t.path().join("Roaming");
        fs::create_dir_all(appdata.join("Code").join("User")).unwrap();
        let c = connect_in("vscode", exe(), Some(appdata.clone()), None).unwrap();
        assert!(c.connected, "{c:?}");
        let v: Value = fsx::read_json(&appdata.join("Code").join("User").join("mcp.json")).unwrap();
        assert!(v.get("mcpServers").is_none(), "VS Code uses servers, not mcpServers");
        assert_eq!(v["servers"][SERVER]["type"], "stdio");
        assert_eq!(v["servers"][SERVER]["command"], "C:/Apps/GTA6ModManager/GTA6ModManager.exe");
        let ids: Vec<String> = clients_in(Some(appdata.clone()), None).into_iter().map(|x| x.id).collect();
        assert_eq!(ids, ["claude", "cline", "vscode"]);
        assert!(clients_in(Some(appdata), None).iter().find(|x| x.id == "vscode").unwrap().connected);
    }

    #[test]
    fn a_broken_file_is_not_overwritten() {
        let t = tempfile::tempdir().unwrap();
        let appdata = t.path().join("Roaming");
        let claude = appdata.join("Claude");
        fs::create_dir_all(&claude).unwrap();
        let file = claude.join("claude_desktop_config.json");
        fs::write(&file, "{ not json").unwrap();
        assert!(connect_in("claude", exe(), Some(appdata.clone()), None).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "{ not json", "left as it was");
        fs::write(&file, "[1,2]").unwrap();
        assert!(connect_in("claude", exe(), Some(appdata), None).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "[1,2]");
        assert!(connect_in("no-such-client", exe(), None, None).is_err());
    }

    #[test]
    fn unknown_ids_and_empty_roots_are_harmless() {
        assert!(clients_in(None, None).is_empty());
        assert!(connect_in("claude", exe(), None, None).is_err());
        assert!(disconnect_in("cursor", None, None).is_err());
    }
}
