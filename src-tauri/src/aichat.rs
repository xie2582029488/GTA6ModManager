//! Built-in AI assistant backend: forwards an OpenAI-compatible chat completion request with the
//! provider, model and key chosen in the app. Tool calls are executed in the window by the assistant page.

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use crate::app::App;

async fn post_json(client: &reqwest::Client, url: &str, key: &str, body: Value) -> reqwest::Result<reqwest::Response> {
    client
        .post(url)
        .bearer_auth(key)
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .await
}

pub async fn chat(s: &App, messages: Vec<Value>, tools: Vec<Value>) -> Result<Value> {
    let set = s.settings();
    ensure!(!set.ai_api_key.trim().is_empty(), "还没有配置 AI 的 API Key：点页面右上角「AI 配置」，选择服务商并填入 API Key。");
    let base = set.ai_base_url.trim().trim_end_matches('/');
    ensure!(!base.is_empty(), "AI 服务地址为空：点在页面右上角「AI 配置」里填写。");
    let url = if base.ends_with("/chat/completions") { base.to_string() } else { format!("{base}/chat/completions") };
    ensure!(url.starts_with("https://") || url.starts_with("http://"), "AI 服务地址需要以 https:// 或 http:// 开头");
    let model = if set.ai_model.trim().is_empty() { "deepseek-chat".to_string() } else { set.ai_model.trim().to_string() };
    let mut body = json!({
        "model": model,
        "messages": messages,
        "temperature": 0.3,
        "stream": false,
    });
    if !tools.is_empty() {
        body["tools"] = Value::Array(tools);
        body["tool_choice"] = json!("auto");
    }
    let effort = set.ai_reasoning.trim().to_lowercase();
    let with_effort = matches!(effort.as_str(), "low" | "medium" | "high");
    if with_effort {
        body["reasoning_effort"] = json!(effort);
    }
    let client = crate::net::long_client()?;
    let key = set.ai_api_key.trim().to_string();
    let mut resp = post_json(&client, &url, &key, body.clone())
        .await
        .map_err(|e| anyhow::anyhow!("请求 AI 服务失败：{e}"))?;
    let mut status = resp.status();
    let mut text = resp.text().await.unwrap_or_default();
    // Some OpenAI-compatible providers reject unknown fields such as reasoning_effort. Retry once without it.
    if with_effort && matches!(status.as_u16(), 400 | 404 | 422) && text.to_lowercase().contains("reasoning") {
        body.as_object_mut().map(|o| o.remove("reasoning_effort"));
        resp = post_json(&client, &url, &key, body)
            .await
            .map_err(|e| anyhow::anyhow!("请求 AI 服务失败：{e}"))?;
        status = resp.status();
        text = resp.text().await.unwrap_or_default();
    }
    if !status.is_success() {
        let msg = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.pointer("/error/message").and_then(|m| m.as_str()).map(str::to_string))
            .unwrap_or_else(|| text.chars().take(400).collect());
        bail!("AI 服务返回错误 {}：{}", status.as_u16(), msg);
    }
    serde_json::from_str(&text).context("AI 服务返回的不是有效的 JSON")
}

/// Lightweight connection check used by the configuration panel.
pub async fn test(s: &App) -> Result<String> {
    let reply = chat(s, vec![json!({"role": "user", "content": "请只回复两个字：在线"})], vec![]).await?;
    let content = reply["choices"][0]["message"]["content"].as_str().unwrap_or("").trim().to_string();
    ensure!(!content.is_empty(), "AI 已返回，但没有文字内容");
    Ok(format!("连接成功，模型回复：{}", content.chars().take(60).collect::<String>()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn chat_posts_to_the_configured_endpoint_with_the_key() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let n = sock.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let body = r#"{"choices":[{"message":{"role":"assistant","content":"在线"}}]}"#;
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            sock.write_all(resp.as_bytes()).await.unwrap();
            req
        });
        let t = tempfile::tempdir().unwrap();
        let app = crate::app::App::open(t.path().join("data"), true, &|| Box::new(|_| {})).unwrap();
        let mut set = app.settings();
        set.ai_base_url = format!("http://{addr}/v1");
        set.ai_api_key = "test-key".into();
        set.ai_model = "mock-model".into();
        app.save_settings(set).unwrap();
        let reply = chat(&app, vec![json!({"role": "user", "content": "在吗"})], vec![]).await.unwrap();
        assert_eq!(reply["choices"][0]["message"]["content"], "在线");
        let req = server.await.unwrap();
        assert!(req.starts_with("POST /v1/chat/completions "), "unexpected request line: {req}");
        assert!(req.to_lowercase().contains("bearer test-key"));
    }

    #[tokio::test]
    async fn a_missing_key_is_explained_in_chinese() {
        let t = tempfile::tempdir().unwrap();
        let app = crate::app::App::open(t.path().join("data"), true, &|| Box::new(|_| {})).unwrap();
        let err = chat(&app, vec![json!({"role": "user", "content": "hi"})], vec![]).await.unwrap_err().to_string();
        assert!(err.contains("API Key"), "{err}");
    }
}
