//! Commands added for the v0.7 line: network settings, translation centre, profile bundles,
//! storage overview, community health, built-in AI assistant and desktop notifications.

use std::path::Path;

use serde_json::Value;
use tauri::{AppHandle, State as Tauri};

use crate::{
    app::{App, Res, text as err_text},
    aichat, community, downloads, fsx, profile, translate,
};

// ---- Network ---------------------------------------------------------------------------------

#[tauri::command(async)]
pub async fn test_download_sources(s: Tauri<'_, App>, mirrors: Vec<String>, sample: Option<String>) -> Res<Vec<downloads::MirrorTest>> {
    let sample = sample.unwrap_or_else(|| "https://github.com/0x000NULL/vicehook/releases/download/v0.40.0/ViceHook-0.40.0-windows-x64.zip".into());
    if !(sample.starts_with("https://github.com/") && sample.contains("/releases/download/")) {
        return Err("测速示例需要是 GitHub Release 文件地址".into());
    }
    Ok(downloads::test_sources(&s.net.client, &mirrors, &sample).await)
}

#[tauri::command(async)]
pub fn downloads_pause_all(s: Tauri<'_, App>) {
    s.downloads.pause_all();
}

#[tauri::command(async)]
pub fn downloads_resume_all(s: Tauri<'_, App>) {
    s.downloads.resume_all();
}

// ---- Translation centre ------------------------------------------------------------------------

#[tauri::command(async)]
pub fn translation_center(s: Tauri<'_, App>) -> Vec<translate::TranslationEntry> {
    translate::entries(&s.net)
}

#[tauri::command(async)]
pub fn translation_override(s: Tauri<'_, App>, from: String, to: String, text: String) -> Res<()> {
    translate::set_override(&s.net, &from, &to, &text).map_err(err_text)
}

#[tauri::command(async)]
pub fn translation_override_remove(s: Tauri<'_, App>, from: String, to: String) -> Res<()> {
    translate::remove_override(&s.net, &from, &to).map_err(err_text)
}

#[tauri::command(async)]
pub fn translation_clear(s: Tauri<'_, App>) -> Res<()> {
    translate::clear_cache(&s.net).map_err(err_text)
}

#[tauri::command(async)]
pub fn glossary_get(s: Tauri<'_, App>) -> Vec<translate::Glossary> {
    translate::glossary(&s.net)
}

#[tauri::command(async)]
pub fn glossary_save(s: Tauri<'_, App>, entries: Vec<translate::Glossary>) -> Res<Vec<translate::Glossary>> {
    translate::set_glossary(&s.net, entries.clone()).map_err(err_text)?;
    Ok(translate::glossary(&s.net))
}

#[tauri::command(async)]
pub fn glossary_export(s: Tauri<'_, App>, path: String) -> Res<()> {
    if let Some(parent) = Path::new(&path).parent() {
        std::fs::create_dir_all(parent).ok();
    }
    fsx::write_json(Path::new(&path), &translate::glossary(&s.net)).map_err(err_text)
}

#[tauri::command(async)]
pub fn glossary_import(s: Tauri<'_, App>, path: String) -> Res<Vec<translate::Glossary>> {
    let incoming: Vec<translate::Glossary> = fsx::read_json(Path::new(&path)).map_err(|e| err_text(e.context("术语表文件格式不正确")))?;
    translate::set_glossary(&s.net, incoming).map_err(err_text)?;
    Ok(translate::glossary(&s.net))
}

// ---- Profile bundle & storage --------------------------------------------------------------------

#[tauri::command(async)]
pub fn profile_export(s: Tauri<'_, App>, path: String) -> Res<String> {
    profile::export(&s.net, &s.data, &s.settings(), Path::new(&path)).map_err(err_text)
}

#[tauri::command(async)]
pub fn profile_import(s: Tauri<'_, App>, path: String) -> Res<Value> {
    (|| -> anyhow::Result<Value> {
        let value: Value = fsx::read_json(Path::new(&path)).map_err(|e| anyhow::anyhow!("读取个人资料包失败：{e:#}"))?;
        let current = s.settings();
        let (next, applied) = profile::apply(&s.net, &s.data, &value, &current)?;
        s.save_settings(next)?;
        Ok(serde_json::to_value(applied)?)
    })()
    .map_err(err_text)
}

#[tauri::command(async)]
pub fn storage_usage(s: Tauri<'_, App>) -> Vec<profile::StorageUse> {
    let set = s.settings();
    profile::storage(&s.net, &s.data, &set.download_dir)
}

#[tauri::command(async)]
pub fn storage_clear(s: Tauri<'_, App>, id: String) -> Res<u64> {
    profile::clear(&s.net, &s.data, &id).map_err(err_text)
}

// ---- Community health -----------------------------------------------------------------------------

#[tauri::command(async)]
pub fn community_health_get(s: Tauri<'_, App>) -> community::CommunityHealth {
    community::load(&s.data)
}

#[tauri::command]
pub async fn community_health_sync(s: Tauri<'_, App>, url: Option<String>) -> Res<community::CommunityHealth> {
    let set = s.settings();
    let url = url.unwrap_or(set.community_health_url).trim().to_string();
    if url.is_empty() {
        return Err("还没有填写社区健康度汇总地址。".into());
    }
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("社区健康度地址需要以 https:// 或 http:// 开头".into());
    }
    let resp = tokio::time::timeout(std::time::Duration::from_secs(20), s.net.client.get(&url).send())
        .await
        .map_err(|_| "同步社区健康度超时，请检查网络或代理设置。".to_string())?
        .map_err(|e| format!("同步社区健康度失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("社区健康度地址返回 {}（如果是私有仓库，请把汇总文件放到可公开访问的地址）。", resp.status().as_u16()));
    }
    let body = resp.text().await.map_err(|e| format!("读取社区健康度内容失败：{e}"))?;
    let incoming = community::parse_summary(&body).map_err(err_text)?;
    let mut stored = community::load(&s.data);
    community::merge(&mut stored, &incoming);
    stored.updated = chrono::Local::now().to_rfc3339();
    community::save(&s.data, &stored).map_err(err_text)?;
    Ok(stored)
}

#[tauri::command(async)]
pub fn community_health_import(s: Tauri<'_, App>, path: String) -> Res<community::CommunityHealth> {
    (|| -> anyhow::Result<community::CommunityHealth> {
        let body = std::fs::read_to_string(&path).map_err(|e| anyhow::anyhow!("读取汇总文件失败：{e}"))?;
        let incoming = community::parse_summary(&body)?;
        let mut stored = community::load(&s.data);
        community::merge(&mut stored, &incoming);
        stored.updated = chrono::Local::now().to_rfc3339();
        community::save(&s.data, &stored)?;
        Ok(stored)
    })()
    .map_err(err_text)
}

#[tauri::command(async)]
pub fn community_contribution(s: Tauri<'_, App>) -> Res<String> {
    let set = s.settings();
    let c = community::contribution(&set.health_votes, env!("CARGO_PKG_VERSION")).map_err(err_text)?;
    Ok(serde_json::to_string_pretty(&c).unwrap_or_default())
}

#[tauri::command(async)]
pub fn community_contribution_save(s: Tauri<'_, App>, path: String) -> Res<String> {
    let set = s.settings();
    let c = community::contribution(&set.health_votes, env!("CARGO_PKG_VERSION")).map_err(err_text)?;
    let text = serde_json::to_string_pretty(&c).map_err(|e| e.to_string())?;
    if let Some(parent) = Path::new(&path).parent() {
        std::fs::create_dir_all(parent).ok();
    }
    std::fs::write(&path, text).map_err(|e| format!("保存贡献文件失败：{e}"))?;
    Ok(path)
}

// ---- Built-in AI assistant ------------------------------------------------------------------------

#[tauri::command]
pub async fn ai_chat(s: Tauri<'_, App>, messages: Vec<Value>, tools: Option<Vec<Value>>) -> Res<Value> {
    aichat::chat(&s, messages, tools.unwrap_or_default()).await.map_err(err_text)
}

#[tauri::command]
pub async fn ai_test(s: Tauri<'_, App>) -> Res<String> {
    aichat::test(&s).await.map_err(err_text)
}

// ---- Desktop notifications & tray status -------------------------------------------------------------

#[tauri::command(async)]
pub fn notify(app: AppHandle, title: String, body: String) -> Res<()> {
    use tauri_plugin_notification::NotificationExt;
    app.notification().builder().title(title).body(body).show().map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn tray_update(app: AppHandle, updates: usize, active: usize, paused: bool) {
    crate::app::refresh_tray(&app, updates, active, paused);
}
