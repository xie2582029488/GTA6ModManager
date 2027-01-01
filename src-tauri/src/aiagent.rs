//! Built-in AI agent capabilities: external SKILL.md packages, external MCP servers over stdio,
//! workspace-aware file creation (Markdown / CSV / XLSX / DOCX / HTML), file reading and commands.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::State as Tauri;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, BufWriter},
    process::{Child, ChildStdin, ChildStdout, Command},
};

use crate::app::{App, McpServer, Res, text as err_text};

// ---- External skills -----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
    pub path: String,
    pub dir: String,
}

fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)
}

/// Every folder searched for external skills: the user's list plus common Doubao / agent folders.
fn skill_roots(app: &App) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = app.settings().agent_skills_dirs.iter().map(|p| PathBuf::from(p.trim())).filter(|p| !p.as_os_str().is_empty()).collect();
    if let Some(h) = home() {
        roots.push(h.join("Doubao").join("skills"));
        roots.push(h.join(".agents").join("skills"));
    }
    roots.push(app.data.join("skills"));
    roots.into_iter().filter(|p| p.is_dir()).collect()
}

fn frontmatter(text: &str) -> (String, String) {
    let mut name = String::new();
    let mut desc = String::new();
    let body = if let Some(rest) = text.strip_prefix("---") {
        let mut lines = rest.lines();
        let mut inside = String::new();
        for line in lines.by_ref() {
            if line.trim() == "---" {
                break;
            }
            inside.push_str(line);
            inside.push('\n');
        }
        inside
    } else {
        String::new()
    };
    for line in body.lines() {
        if let Some(v) = line.strip_prefix("name:") {
            name = v.trim().trim_matches(['"', '\'']).to_string();
        } else if let Some(v) = line.strip_prefix("description:") {
            desc = v.trim().trim_matches(['"', '\'']).to_string();
        }
    }
    (name, desc)
}

fn find_skills(root: &Path, out: &mut Vec<SkillInfo>, depth: usize) {
    if depth > 2 || out.len() >= 300 {
        return;
    }
    let Ok(read) = std::fs::read_dir(root) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "node_modules" || name == "target" {
            continue;
        }
        if path.is_dir() {
            let md = path.join("SKILL.md");
            if md.is_file() {
                if let Ok(text) = std::fs::read_to_string(&md) {
                    let (n, d) = frontmatter(&text);
                    let fallback_name = path.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                    out.push(SkillInfo {
                        name: if n.is_empty() { fallback_name } else { n },
                        description: if d.is_empty() { text.lines().take(8).collect::<Vec<_>>().join(" ") } else { d },
                        path: md.to_string_lossy().to_string(),
                        dir: path.to_string_lossy().to_string(),
                    });
                }
            } else {
                find_skills(&path, out, depth + 1);
            }
        }
    }
}

#[tauri::command(async)]
pub fn agent_skills(s: Tauri<'_, App>) -> Vec<SkillInfo> {
    let mut out = Vec::new();
    for root in skill_roots(&s) {
        find_skills(&root, &mut out, 0);
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

fn inside_any(path: &Path, roots: &[PathBuf]) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let c = canon(path);
    roots.iter().any(|r| c.starts_with(canon(r)))
}

#[tauri::command(async)]
pub fn agent_skill_read(s: Tauri<'_, App>, path: String) -> Res<String> {
    let p = PathBuf::from(&path);
    let roots = skill_roots(&s);
    if !inside_any(&p, &roots) {
        return Err("只能读取已扫描到的外部 Skill 文件".into());
    }
    if !p.is_file() {
        return Err(format!("Skill 文件不存在: {path}"));
    }
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if !["md", "txt", "json", "toml", "yaml", "yml", "py", "js", "ts", "ps1", "sh", ""].contains(&ext.as_str()) {
        return Err("只能读取文本类 Skill 文件".into());
    }
    let bytes = std::fs::read(&p).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(64 << 10)]).to_string();
    Ok(text)
}

// ---- External MCP (stdio) ------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpTool {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub input_schema: Value,
}

fn windows_cmd(command: &str) -> bool {
    let low = command.to_lowercase();
    low == "npx" || low == "npm" || low == "pnpm" || low == "yarn" || low.ends_with(".cmd") || low.ends_with(".bat")
}

async fn mcp_spawn(server: &McpServer) -> Result<(Child, BufReader<ChildStdout>, BufWriter<ChildStdin>)> {
    ensure!(!server.name.trim().is_empty(), "MCP 服务器缺少名称");
    ensure!(!server.command.trim().is_empty(), "MCP 服务器 {} 缺少启动命令", server.name);
    let mut cmd = if cfg!(windows) && windows_cmd(server.command.trim()) {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(server.command.trim()).args(&server.args);
        c
    } else {
        let mut c = Command::new(server.command.trim());
        c.args(&server.args);
        c
    };
    for (k, v) in &server.env {
        cmd.env(k, v);
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    let mut child = cmd.spawn().with_context(|| format!("无法启动外部 MCP 服务器「{}」：{}", server.name, server.command))?;
    let stdin = child.stdin.take().context("MCP 服务器没有标准输入")?;
    let stdout = child.stdout.take().context("MCP 服务器没有标准输出")?;
    Ok((child, BufReader::new(stdout), BufWriter::new(stdin)))
}

async fn mcp_send(w: &mut BufWriter<ChildStdin>, value: &Value) -> Result<()> {
    let mut line = serde_json::to_string(value)?;
    line.push('\n');
    w.write_all(line.as_bytes()).await?;
    w.flush().await?;
    Ok(())
}

/// Read one JSON-RPC message. Supports both newline-delimited JSON and Content-Length framing.
async fn mcp_read(r: &mut BufReader<ChildStdout>) -> Result<Value> {
    loop {
        let mut line = String::new();
        let n = r.read_line(&mut line).await?;
        if n == 0 {
            bail!("MCP 服务器提前关闭了输出");
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(len) = trimmed.strip_prefix("Content-Length:").and_then(|v| v.trim().parse::<usize>().ok()) {
            // Skip headers until the blank line, then read the exact JSON body.
            loop {
                let mut h = String::new();
                if r.read_line(&mut h).await? == 0 {
                    bail!("MCP 服务器输出中断");
                }
                if h.trim().is_empty() {
                    break;
                }
            }
            let mut buf = vec![0u8; len];
            r.read_exact(&mut buf).await?;
            if let Ok(v) = serde_json::from_slice::<Value>(&buf) {
                return Ok(v);
            }
            continue;
        }
        if trimmed.starts_with('{') {
            if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
                return Ok(v);
            }
        }
        // Ignore stray logs some servers print to stdout before JSON.
    }
}

async fn mcp_wait(r: &mut BufReader<ChildStdout>, id: u64) -> Result<Value> {
    loop {
        let v = mcp_read(r).await?;
        if v.get("id").and_then(|i| i.as_u64()) == Some(id) {
            if let Some(err) = v.get("error") {
                let msg = err["message"].as_str().unwrap_or("未知错误");
                bail!("MCP 返回错误：{msg}");
            }
            return Ok(v.get("result").cloned().unwrap_or(Value::Null));
        }
    }
}

async fn mcp_init(child: &mut Child, r: &mut BufReader<ChildStdout>, w: &mut BufWriter<ChildStdin>) -> Result<()> {
    let init = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {"name": "GTA6ModManager", "version": env!("CARGO_PKG_VERSION")}
        }
    });
    mcp_send(w, &init).await?;
    let _ = tokio::time::timeout(Duration::from_secs(15), mcp_wait(r, 1)).await.context("MCP 服务器握手超时")??;
    mcp_send(w, &json!({"jsonrpc":"2.0","method":"notifications/initialized","params":{}})).await?;
    let _ = child;
    Ok(())
}

async fn mcp_close(mut child: Child, w: BufWriter<ChildStdin>) {
    drop(w);
    let _ = child.kill().await;
}

#[tauri::command(async)]
pub async fn agent_mcp_probe(server: McpServer) -> Res<Vec<McpTool>> {
    probe_server(&server).await.map_err(err_text)
}

async fn probe_server(server: &McpServer) -> Result<Vec<McpTool>> {
    let (mut child, mut r, mut w) = mcp_spawn(server).await?;
    let res = async {
        mcp_init(&mut child, &mut r, &mut w).await?;
        mcp_send(&mut w, &json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}})).await?;
        let out = tokio::time::timeout(Duration::from_secs(15), mcp_wait(&mut r, 2)).await.context("MCP tools/list 超时")??;
        let mut tools: Vec<McpTool> = Vec::new();
        if let Some(list) = out["tools"].as_array() {
            for t in list {
                let name = t["name"].as_str().unwrap_or_default().trim().to_string();
                if name.is_empty() {
                    continue;
                }
                tools.push(McpTool {
                    name,
                    description: t["description"].as_str().unwrap_or_default().to_string(),
                    input_schema: if t["inputSchema"].is_object() { t["inputSchema"].clone() } else { json!({"type":"object","properties":{}}) },
                });
            }
        }
        Ok::<_, anyhow::Error>(tools)
    }
    .await;
    mcp_close(child, w).await;
    res
}

#[tauri::command(async)]
pub async fn agent_mcp_call(server: McpServer, tool: String, arguments: Option<Value>) -> Res<Value> {
    call_mcp(&server, &tool, arguments.unwrap_or_else(|| json!({}))).await.map_err(err_text)
}

async fn call_mcp(server: &McpServer, tool: &str, arguments: Value) -> Result<Value> {
    let (mut child, mut r, mut w) = mcp_spawn(server).await?;
    let res = async {
        mcp_init(&mut child, &mut r, &mut w).await?;
        mcp_send(&mut w, &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":tool,"arguments":arguments}})).await?;
        tokio::time::timeout(Duration::from_secs(45), mcp_wait(&mut r, 3)).await.context("MCP 工具调用超时")?
    }
    .await;
    mcp_close(child, w).await;
    res
}

// ---- Permission and files ------------------------------------------------------------------------

fn managed_roots(app: &App) -> Vec<PathBuf> {
    let set = app.settings();
    let mut roots = vec![app.data.clone()];
    if let Some(p) = &set.game_dir {
        roots.push(p.clone());
    }
    if let Some(p) = &set.mods_dir {
        roots.push(p.clone());
    }
    if !set.download_dir.as_os_str().is_empty() {
        roots.push(set.download_dir.clone());
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            roots.push(parent.to_path_buf());
        }
    }
    roots
}

/// Canonical path of something that may not exist yet: canonicalize the nearest existing ancestor.
fn resolve(path: &Path) -> PathBuf {
    let mut p = path.to_path_buf();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !p.exists() {
        match p.file_name() {
            Some(n) => {
                tail.push(n.to_os_string());
                p.pop();
            }
            None => break,
        }
    }
    let mut base = std::fs::canonicalize(&p).unwrap_or(p);
    for t in tail.into_iter().rev() {
        base.push(t);
    }
    base
}

fn check_write_allowed(app: &App, target: &Path) -> Result<()> {
    let mode = app.settings().ai_permission;
    if mode == "workspace" {
        let resolved = resolve(target);
        let roots = managed_roots(app);
        ensure!(
            inside_any(&resolved, &roots),
            "当前权限档位是「只许管理区内」：只能写入管理器数据目录、游戏/模组目录和下载目录，已拒绝 {}",
            target.display()
        );
    }
    Ok(())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

fn col_name(mut n: usize) -> String {
    let mut out = String::new();
    loop {
        out.insert(0, (b'A' + (n % 26) as u8) as char);
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    out
}

fn make_csv(rows: &[Vec<String>]) -> String {
    fn cell(v: &str) -> String {
        if v.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", v.replace('"', "\"\""))
        } else {
            v.to_string()
        }
    }
    let mut out = String::from("\u{feff}");
    for row in rows {
        out.push_str(&row.iter().map(|c| cell(c)).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    }
    out
}

fn make_xlsx(rows: &[Vec<String>], sheet: &str) -> Vec<u8> {
    let name: String = sheet.chars().filter(|c| !matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\')).take(31).collect();
    let name = if name.trim().is_empty() { "Sheet1".to_string() } else { name };
    let mut sheet_xml = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#);
    for (ri, row) in rows.iter().enumerate() {
        sheet_xml.push_str(&format!(r#"<row r="{}">"#, ri + 1));
        for (ci, value) in row.iter().enumerate() {
            let cell = format!("{}{}", col_name(ci), ri + 1);
            sheet_xml.push_str(&format!(r#"<c r="{cell}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#, xml_escape(value)));
        }
        sheet_xml.push_str("</row>");
    }
    sheet_xml.push_str("</sheetData></worksheet>");
    let files: Vec<(&str, Vec<u8>)> = vec![
        (
            "[Content_Types].xml",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#.to_vec(),
        ),
        (
            "_rels/.rels",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.to_vec(),
        ),
        (
            "xl/workbook.xml",
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="{}" sheetId="1" r:id="rId1"/></sheets></workbook>"#, xml_escape(&name)).into_bytes(),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#.to_vec(),
        ),
        ("xl/worksheets/sheet1.xml", sheet_xml.into_bytes()),
    ];
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    use std::io::Write;
    for (n, d) in &files {
        z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(d).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn make_docx(title: &str, content: &str) -> Vec<u8> {
    let mut body = String::new();
    if !title.trim().is_empty() {
        body.push_str(&format!(
            r#"<w:p><w:r><w:rPr><w:b/><w:sz w:val="36"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
            xml_escape(title.trim())
        ));
    }
    for line in content.lines() {
        let trimmed = line.trim_end();
        if let Some(heading) = trimmed.strip_prefix('#') {
            let text = heading.trim_start_matches('#').trim();
            body.push_str(&format!(
                r#"<w:p><w:r><w:rPr><w:b/><w:sz w:val="28"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                xml_escape(text)
            ));
        } else {
            body.push_str(&format!(
                r#"<w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                xml_escape(trimmed)
            ));
        }
    }
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr></w:body></w:document>"#
    );
    let files: Vec<(&str, Vec<u8>)> = vec![
        (
            "[Content_Types].xml",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#.to_vec(),
        ),
        (
            "_rels/.rels",
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.to_vec(),
        ),
        ("word/document.xml", doc.into_bytes()),
    ];
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    use std::io::Write;
    for (n, d) in &files {
        z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(d).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn default_output_dir(app: &App) -> PathBuf {
    app.data.join("AI文件")
}

#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
pub fn agent_write_document(
    s: Tauri<'_, App>,
    path: String,
    format: Option<String>,
    title: Option<String>,
    content: Option<String>,
    rows: Option<Vec<Vec<String>>>,
) -> Res<String> {
    write_document(&s, &path, format.as_deref().unwrap_or(""), title.as_deref().unwrap_or(""), content.as_deref().unwrap_or(""), rows.as_deref()).map_err(err_text)
}

fn write_document(app: &App, path: &str, format: &str, title: &str, content: &str, rows: Option<&[Vec<String>]>) -> Result<String> {
    let raw = path.trim();
    ensure!(!raw.is_empty(), "缺少输出文件路径");
    let mut fmt = format.trim().trim_start_matches('.').to_lowercase();
    let mut target = PathBuf::from(raw);
    if target.is_relative() {
        let clean: PathBuf = target.components().filter(|c| !matches!(c, std::path::Component::ParentDir)).collect();
        target = default_output_dir(app).join(clean);
    }
    if target.extension().is_none() {
        let ext = match fmt.as_str() {
            "word" => "docx",
            "excel" | "sheet" => "xlsx",
            "markdown" => "md",
            other if !other.is_empty() => other,
            _ => "md",
        };
        fmt = ext.to_string();
        target.set_extension(fmt.clone());
    }
    if fmt.is_empty() {
        fmt = target.extension().and_then(|e| e.to_str()).unwrap_or("md").to_lowercase();
    }
    let fmt = match fmt.as_str() {
        "word" | "doc" => "docx".to_string(),
        "excel" | "sheet" => "xlsx".to_string(),
        "markdown" => "md".to_string(),
        other => other.to_string(),
    };
    check_write_allowed(app, &target)?;
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("无法创建目录 {}", parent.display()))?;
    }
    match fmt.as_str() {
        "xlsx" => {
            let data = rows.unwrap_or(&[]).to_vec();
            ensure!(!data.is_empty(), "生成表格需要提供 rows（二维数组）");
            let bytes = make_xlsx(&data, if title.trim().is_empty() { "Sheet1" } else { title.trim() });
            std::fs::write(&target, bytes)?;
        }
        "docx" => {
            let body = if content.trim().is_empty() { title.to_string() } else { content.to_string() };
            let bytes = make_docx(title, &body);
            std::fs::write(&target, bytes)?;
        }
        "csv" => {
            let data = rows.unwrap_or(&[]).to_vec();
            ensure!(!data.is_empty(), "生成 CSV 需要提供 rows（二维数组）");
            std::fs::write(&target, make_csv(&data).as_bytes())?;
        }
        "html" | "htm" => {
            let page = format!(
                "<!doctype html>\n<html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>{}</title><style>body{{font-family:'Microsoft YaHei',system-ui,sans-serif;max-width:860px;margin:40px auto;line-height:1.7;padding:0 18px;color:#222}}h1,h2{{line-height:1.3}}table{{border-collapse:collapse}}td,th{{border:1px solid #bbb;padding:6px 10px}}</style></head><body><h1>{}</h1><pre style=\"white-space:pre-wrap;font-family:inherit\">{}</pre></body></html>",
                xml_escape(title),
                xml_escape(title),
                xml_escape(content)
            );
            std::fs::write(&target, page.as_bytes())?;
        }
        "md" | "txt" | "json" | _ => {
            let mut text = String::new();
            if !title.trim().is_empty() {
                if fmt == "md" {
                    text.push_str(&format!("# {}\n\n", title.trim()));
                } else if fmt == "txt" {
                    text.push_str(&format!("{}\n\n", title.trim()));
                }
            }
            text.push_str(content);
            std::fs::write(&target, text.as_bytes())?;
        }
    }
    Ok(target.to_string_lossy().to_string())
}

#[tauri::command(async)]
pub fn agent_read_file(s: Tauri<'_, App>, path: String) -> Res<String> {
    let mut p = PathBuf::from(path.trim());
    if path.trim().is_empty() {
        return Err("缺少文件路径".into());
    }
    if p.is_relative() {
        let in_ai = default_output_dir(&s).join(&p);
        if in_ai.exists() {
            p = in_ai;
        } else {
            p = s.data.join(&p);
        }
    }
    let mode = s.settings().ai_permission;
    if mode == "workspace" {
        let resolved = resolve(&p);
        let roots = managed_roots(&s);
        if !inside_any(&resolved, &roots) {
            return Err(format!("当前权限档位是「只许管理区内」，不能读取该文件：{}", p.display()));
        }
    }
    if !p.is_file() {
        return Err(format!("文件不存在: {}", p.display()));
    }
    let meta = std::fs::metadata(&p).map_err(|e| e.to_string())?;
    if meta.len() > 512 * 1024 {
        return Err("文件超过 512 KB，请只读取需要的部分或先用命令处理".into());
    }
    let bytes = std::fs::read(&p).map_err(|e| e.to_string())?;
    if bytes.contains(&0) {
        return Err("这是二进制文件，AI 只能读取文本文件".into());
    }
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

#[tauri::command(async)]
pub async fn agent_run_command(s: Tauri<'_, App>, command: String, cwd: Option<String>) -> Res<String> {
    let mode = s.settings().ai_permission;
    if mode == "workspace" {
        return Err("当前权限档位是「只许管理区内」，已禁止执行外部命令；如需执行请在 AI 配置里切到「按需确认」或「全部允许」。".into());
    }
    if command.trim().is_empty() {
        return Err("缺少要执行的命令".into());
    }
    let dir = cwd.map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(|| s.data.clone());
    let mut cmd = Command::new(if cfg!(windows) { "powershell.exe" } else { "sh" });
    if cfg!(windows) {
        cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &command]);
    } else {
        cmd.args(["-lc", &command]);
    }
    cmd.current_dir(&dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let fut = cmd.output();
    let out = tokio::time::timeout(Duration::from_secs(60), fut).await.map_err(|_| "命令执行超过 60 秒，已中止".to_string())?.map_err(|e| e.to_string())?;
    let clip = |b: &[u8]| {
        let s = String::from_utf8_lossy(b);
        let mut t: String = s.chars().take(16_000).collect();
        if s.chars().count() > 16_000 {
            t.push_str("\n…（输出过长，已截断）");
        }
        t
    };
    let code = out.status.code().unwrap_or(-1);
    let stdout = clip(&out.stdout);
    let stderr = clip(&out.stderr);
    let mut text = format!("退出码: {code}\n");
    if !stdout.trim().is_empty() {
        text.push_str(&format!("标准输出:\n{stdout}\n"));
    }
    if !stderr.trim().is_empty() {
        text.push_str(&format!("错误输出:\n{stderr}\n"));
    }
    Ok(text)
}

/// Reserved for future per-conversation bookkeeping; kept here so the module has a testable core.
pub fn empty_env() -> BTreeMap<String, String> {
    BTreeMap::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_real_xlsx_and_docx_packages() {
        let x = make_xlsx(&[vec!["名称".into(), "版本".into()], vec!["ViceCrew".into(), "0.2.0".into()]], "模组列表");
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(x)).unwrap();
        assert!(z.by_name("xl/worksheets/sheet1.xml").is_ok());
        let d = make_docx("测试文档", "# 标题\n正文 <&>");
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(d)).unwrap();
        let mut xml = String::new();
        use std::io::Read;
        z.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
        assert!(xml.contains("标题") && xml.contains("&lt;&amp;&gt;"));
    }

    #[test]
    fn csv_quotes_special_cells() {
        let s = make_csv(&[vec!["a,b".into(), "c\"d".into()]]);
        assert!(s.contains("\"a,b\""));
        assert!(s.contains("\"c\"\"d\""));
    }

    #[test]
    fn columns_are_named_like_excel() {
        assert_eq!(col_name(0), "A");
        assert_eq!(col_name(25), "Z");
        assert_eq!(col_name(26), "AA");
    }

    #[tokio::test]
    async fn mcp_probe_talks_to_a_stdio_server() {
        // A tiny local MCP server in PowerShell: answers initialize and tools/list.
        let script = r#"$ErrorActionPreference='SilentlyContinue'; while($true){ $l=[Console]::In.ReadLine(); if($null -eq $l){break}; $o=$l|ConvertFrom-Json; if($o.method -eq 'initialize'){ [Console]::Out.WriteLine('{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05","capabilities":{},"serverInfo":{"name":"t","version":"1"}}}'); [Console]::Out.Flush() }; if($o.method -eq 'tools/list'){ [Console]::Out.WriteLine('{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"echo","description":"Echo","inputSchema":{"type":"object","properties":{"text":{"type":"string"}}}}]}}'); [Console]::Out.Flush() } }"#;
        let server = McpServer { name: "test".into(), command: "powershell.exe".into(), args: vec!["-NoProfile".into(), "-Command".into(), script.into()], env: BTreeMap::new() };
        let tools = probe_server(&server).await.unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "echo");
    }
}
