//! Live FasterMP server list for the Multiplayer page. The official public API is read directly;
//! the frontend only previews it and lets the user copy a join address or open the official site.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Result, anyhow};
use serde::Serialize;
use serde_json::Value;
use tauri::State as Tauri;

use crate::app::{App, Res, text as err_text};

const LIST_URL: &str = "https://fastermp.app/api/servers";
const STATS_URL: &str = "https://fastermp.app/api/stats";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MpServer {
    pub name: String,
    pub description: String,
    pub tags: Vec<String>,
    pub players: u32,
    pub max_players: u32,
    pub version: Option<u64>,
    pub join: String,
    pub since: Option<u64>,
    pub seen: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MpServerList {
    pub platform: &'static str,
    pub players: u32,
    pub servers: u32,
    pub fetched_at: u64,
    pub items: Vec<MpServer>,
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn u64_of(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64)).or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

fn text_of(v: &Value) -> String {
    v.as_str().map(str::trim).unwrap_or("").to_string()
}

fn parse_items(v: &Value) -> Vec<MpServer> {
    let arr = v.get("servers").and_then(Value::as_array).or_else(|| v.as_array());
    let Some(arr) = arr else { return Vec::new() };
    let mut out = Vec::new();
    for item in arr {
        let name = text_of(&item["name"]);
        if name.is_empty() {
            continue;
        }
        let description: String = text_of(&item["description"]).chars().take(800).collect();
        let tags: Vec<String> = item["tags"].as_array().map(|a| a.iter().filter_map(|t| t.as_str().map(|s| s.to_lowercase())).collect()).unwrap_or_default();
        let players = item
            .get("player_count")
            .and_then(u64_of)
            .or_else(|| item.get("players").and_then(Value::as_array).map(|a| a.len() as u64))
            .or_else(|| item.get("players").and_then(u64_of))
            .unwrap_or(0) as u32;
        let max_players = item.get("max_players").and_then(u64_of).unwrap_or(0) as u32;
        let port = item.get("port").and_then(u64_of);
        let address = text_of(&item["address"]);
        let mut join = text_of(&item["join"]);
        if join.is_empty() {
            if !address.is_empty() {
                join = if address.contains(':') || port.is_none() { address.clone() } else { format!("{address}:{}", port.unwrap()) };
            } else if let Some(p) = port {
                join = format!("127.0.0.1:{p}");
            }
        }
        let version = item.get("version").and_then(u64_of);
        let since = item.get("since").and_then(u64_of);
        let seen = item.get("seen").and_then(u64_of);
        out.push(MpServer { name, description, tags, players, max_players, version, join, since, seen });
    }
    out
}

fn parse_payload(v: &Value, stats: Option<&Value>, fetched_at: u64) -> MpServerList {
    let mut items = parse_items(v);
    items.sort_by(|a, b| b.players.cmp(&a.players).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    let sum_players = items.iter().map(|s| s.players).sum::<u32>();
    let count = items.len() as u32;
    let (players, servers) = stats
        .and_then(|s| s.get("now"))
        .map(|now| {
            (
                now.get("players").and_then(u64_of).unwrap_or(sum_players as u64) as u32,
                now.get("servers").and_then(u64_of).unwrap_or(count as u64) as u32,
            )
        })
        .unwrap_or((sum_players, count));
    MpServerList { platform: "fastermp", players, servers, fetched_at, items }
}

async fn fetch_json(client: &reqwest::Client, url: &str, secs: u64) -> Result<Value> {
    let res = client
        .get(url)
        .header("User-Agent", "GTA6ModManager")
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(secs))
        .send()
        .await
        .map_err(|e| anyhow!("连接 FasterMP 服务器列表失败：{e}"))?;
    if !res.status().is_success() {
        return Err(anyhow!("FasterMP 服务器列表返回 HTTP {}", res.status().as_u16()));
    }
    res.json::<Value>().await.map_err(|e| anyhow!("FasterMP 服务器列表数据格式异常：{e}"))
}

async fn fetch_servers(client: &reqwest::Client) -> Result<MpServerList> {
    let list = fetch_json(client, LIST_URL, 18).await?;
    let stats = fetch_json(client, STATS_URL, 8).await.ok();
    Ok(parse_payload(&list, stats.as_ref(), now_secs()))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MpLocal {
    pub installed: bool,
    pub path: Option<String>,
    pub size: u64,
    pub modified: Option<u64>,
    pub searched: Vec<String>,
}

#[tauri::command(async)]
pub async fn mp_servers(s: Tauri<'_, App>) -> Res<MpServerList> {
    fetch_servers(&s.net.client).await.map_err(err_text)
}

fn find_fastermp(dirs: &[PathBuf]) -> Option<PathBuf> {
    let is_exe = |p: &Path| {
        p.file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.to_ascii_lowercase())
            .is_some_and(|n| n == "fastermp.exe" || n == "fastermp-launcher.exe" || n == "fastermp_launcher.exe")
    };
    for base in dirs {
        if !base.is_dir() {
            continue;
        }
        // Shallow breadth-first search: the runner folder itself and up to three nested folders.
        let mut queue: Vec<(PathBuf, u8)> = vec![(base.clone(), 0)];
        while let Some((dir, depth)) = queue.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            let entries: Vec<_> = rd.flatten().collect();
            for e in &entries {
                let p = e.path();
                if p.is_file() && is_exe(&p) {
                    return Some(p);
                }
            }
            if depth < 3 {
                for e in entries {
                    let p = e.path();
                    if p.is_dir()
                        && p.file_name()
                            .and_then(|n| n.to_str())
                            .map(|n| {
                                let low = n.to_ascii_lowercase();
                                !low.starts_with('.') && low != "node_modules" && low != "target" && low != "cache"
                            })
                            .unwrap_or(false)
                    {
                        queue.push((p, depth + 1));
                    }
                }
            }
        }
    }
    None
}

#[tauri::command(async)]
pub async fn mp_local(runner_dir: Option<String>, game_dir: Option<String>) -> Res<MpLocal> {
    let dirs: Vec<PathBuf> = [runner_dir, game_dir]
        .into_iter()
        .flatten()
        .map(|d| PathBuf::from(d.trim()))
        .filter(|d| !d.as_os_str().is_empty())
        .collect();
    let searched = dirs.iter().map(|d| d.to_string_lossy().to_string()).collect();
    let found = find_fastermp(&dirs);
    let (size, modified) = found
        .as_ref()
        .and_then(|p| std::fs::metadata(p).ok())
        .map(|m| {
            (
                m.len(),
                m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()),
            )
        })
        .unwrap_or((0, None));
    Ok(MpLocal { installed: found.is_some(), path: found.map(|p| p.to_string_lossy().to_string()), size, modified, searched })
}

/// Start a FasterMP client previously found in the runner/game folders. Never downloads or starts anything unknown.
#[tauri::command(async)]
pub async fn mp_launch_fastermp(runner_dir: Option<String>, game_dir: Option<String>) -> Res<()> {
    let dirs: Vec<PathBuf> = [runner_dir, game_dir]
        .into_iter()
        .flatten()
        .map(|d| PathBuf::from(d.trim()))
        .filter(|d| !d.as_os_str().is_empty())
        .collect();
    let exe = find_fastermp(&dirs).ok_or_else(|| "未在启动器或游戏目录中检测到 FasterMP 客户端（FasterMP.exe）".to_string())?;
    let mut cmd = Command::new(&exe);
    if let Some(parent) = exe.parent() {
        cmd.current_dir(parent);
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("启动 FasterMP 失败：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_servers_reads_players_count_and_join_fallback() {
        let v = json!({
            "servers": [
                { "name": "Beta RP", "description": "hello", "tags": ["RolePlay", "zh"], "players": ["A", "B"], "max_players": 64, "version": 11, "address": "1.2.3.4", "port": 30120, "seen": 100, "since": 50 },
                { "name": "Alpha", "description": "desc", "tags": [], "player_count": 9, "max_players": 32, "join": "5.6.7.8:30120" }
            ]
        });
        let stats = json!({ "now": { "players": 123, "servers": 42 } });
        let out = parse_payload(&v, Some(&stats), 1000);
        assert_eq!(out.players, 123);
        assert_eq!(out.servers, 42);
        assert_eq!(out.items.len(), 2);
        assert_eq!(out.items[0].name, "Alpha");
        assert_eq!(out.items[0].players, 9);
        let beta = &out.items[1];
        assert_eq!(beta.players, 2);
        assert_eq!(beta.join, "1.2.3.4:30120");
        assert_eq!(beta.tags, vec!["roleplay".to_string(), "zh".to_string()]);
        assert_eq!(beta.version, Some(11));
    }

    #[test]
    fn parse_without_stats_sums_players() {
        let v = json!({ "servers": [ { "name": "A", "players": [], "player_count": 3, "max_players": 10 }, { "name": "B", "players": [], "player_count": 4, "max_players": 10 } ] });
        let out = parse_payload(&v, None, 5);
        assert_eq!((out.players, out.servers), (7, 2));
        assert_eq!(out.fetched_at, 5);
    }

    #[test]
    fn empty_or_malformed_returns_empty_list() {
        let out = parse_payload(&json!({"servers": []}), None, 1);
        assert!(out.items.is_empty());
        let out = parse_payload(&json!({"oops": 1}), None, 1);
        assert!(out.items.is_empty());
    }

    #[test]
    fn finds_fastermp_exe_in_nested_runner_folder() {
        let dir = std::env::temp_dir().join(format!("palm-mp-test-{}", std::process::id()));
        let sub = dir.join("mods").join("multiplayer");
        std::fs::create_dir_all(&sub).unwrap();
        let exe = sub.join("FasterMP.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        let found = find_fastermp(&[dir.clone()]).unwrap();
        assert_eq!(found, exe);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
