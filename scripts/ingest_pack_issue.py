#!/usr/bin/env python3
"""Merge a player's modpack submission from a GitHub Issue into docs/modpacks/user-packs/.

The manager's "upload modpack" flow opens a pre-filled Issue on our repository with the
pack JSON in a ```json block. This script validates it and stores it in the repository so
every player can load it in Modpacks -> Preview without needing the old Palm server.

Environment:
  ISSUE_BODY  issue body text
  ISSUE_USER  GitHub login of the issue author (fallback creator)
  RESULT_FILE where to write a short comment for the issue (optional)
"""

from __future__ import annotations

import json
import os
import re
import sys
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "modpacks"
USER_DIR = OUT / "user-packs"
INDEX = OUT / "user-packs.json"
COMMUNITY_DIR = OUT / "packs"
MARKER = "### 模组包投稿"
ID_RE = re.compile(r"^M-[A-Za-z0-9]{8}$")
INTENSITIES = {"light", "moderate", "heavy", "very-heavy"}
RUNNER_KINDS = {"specific", "custom", "universal"}


def result(msg: str) -> None:
    path = os.environ.get("RESULT_FILE", "").strip()
    if path:
        Path(path).write_text(msg, encoding="utf-8")
    print(msg)


def fail(msg: str) -> None:
    result(f"❌ 模组包自动收录失败：{msg}\n\n请按提示修改 Issue 内容（编辑后工作流会自动重试），或联系作者「孤独的狼」手动处理。")
    sys.exit(1)


def find_pack(body: str) -> dict | None:
    for block in re.findall(r"```json\s*\n(.*?)```", body, re.S):
        try:
            data = json.loads(block)
        except json.JSONDecodeError:
            continue
        if isinstance(data, dict) and data.get("id") and isinstance(data.get("mods"), list):
            return data
    return None


def card(p: dict) -> dict:
    keys = ["id", "name", "about", "intensity", "version", "created", "updated", "programs", "creator", "stars", "runner", "count", "faces"]
    return {k: p.get(k) for k in keys if k in p}


def main() -> int:
    body = os.environ.get("ISSUE_BODY", "")
    if MARKER not in body:
        print("not a modpack submission issue; nothing to do")
        return 0
    raw = find_pack(body)
    if raw is None:
        if "```json" in body:
            fail("没有找到可解析的模组包 JSON 代码块，请编辑 Issue 补全 ```json ... ``` 内容。")
        fail("模组 JSON 超出链接长度时不会自动附在正文中。请把管理器生成的 `<ID>.json` 文件拖到本 Issue 评论区发送，等待作者手动合并。")

    pid = str(raw.get("id", "")).strip()
    if not ID_RE.match(pid):
        fail(f"模组包 ID `{pid}` 无效（应形如 M-XXXXXXXX）。请在管理器里重新生成投稿。")
    name = str(raw.get("name", "")).strip()
    if not name:
        fail("模组包名称不能为空。")
    mods_raw = raw.get("mods")
    if not isinstance(mods_raw, list) or not mods_raw:
        fail("模组包至少需要包含 1 个模组。")

    mods = []
    for i, m in enumerate(mods_raw, 1):
        if not isinstance(m, dict) or not str(m.get("uid", "")).strip() or not str(m.get("name", "")).strip():
            fail(f"第 {i} 个模组缺少 uid 或 name。")
        progs = []
        for pr in m.get("programs") or []:
            if isinstance(pr, dict) and str(pr.get("file", "")).strip():
                progs.append({"file": str(pr.get("file", "")).strip(), "why": str(pr.get("why", "")).strip()})
        mods.append({
            "uid": str(m.get("uid", "")).strip(),
            "name": str(m.get("name", "")).strip(),
            "version": m.get("version") or None,
            "programs": progs,
        })

    runner = raw.get("runner") if isinstance(raw.get("runner"), dict) else {}
    kind = str(runner.get("kind", "universal")).strip()
    if kind not in RUNNER_KINDS:
        kind = "universal"
    runner_out = {
        "kind": kind,
        "name": str(runner.get("name", "")).strip(),
        "link": str(runner.get("link", "")).strip(),
    }
    intensity = str(raw.get("intensity", "light")).strip()
    if intensity not in INTENSITIES:
        intensity = "light"

    creator = str(raw.get("creator", "")).strip() or os.environ.get("ISSUE_USER", "anonymous").strip() or "anonymous"
    try:
        version = max(1, int(raw.get("version") or 1))
    except (TypeError, ValueError):
        version = 1
    try:
        stars = max(0, int(raw.get("stars") or 0))
    except (TypeError, ValueError):
        stars = 0

    now = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.000Z")
    created = str(raw.get("created", "")).strip() or now
    pack = {
        "id": pid,
        "name": name,
        "about": str(raw.get("about", "")).strip(),
        "creator": creator,
        "runner": runner_out,
        "intensity": intensity,
        "version": version,
        "created": created,
        "updated": now,
        "count": len(mods),
        "programs": sum(len(m["programs"]) for m in mods),
        "faces": [m["uid"] for m in mods[:4]],
        "stars": stars,
        "mods": mods,
        "history": raw.get("history") if isinstance(raw.get("history"), list) else [],
    }

    USER_DIR.mkdir(parents=True, exist_ok=True)
    target = USER_DIR / f"{pid}.json"
    community = COMMUNITY_DIR / f"{pid}.json"
    if community.exists():
        fail(f"模组包 ID `{pid}` 与社区模组包冲突，请在管理器里重新生成投稿 ID。")
    if target.exists():
        try:
            old = json.loads(target.read_text(encoding="utf-8"))
        except Exception:  # noqa: BLE001
            old = {}
        old_creator = str(old.get("creator", "")).strip()
        if old_creator and old_creator != creator:
            fail(f"模组包 `{pid}` 已被作者 `{old_creator}` 投稿，不能覆盖别人的模组包，请重新生成投稿 ID。")

    target.write_text(json.dumps(pack, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    packs: list[dict] = []
    if INDEX.exists():
        try:
            old_index = json.loads(INDEX.read_text(encoding="utf-8"))
            packs = [p for p in (old_index.get("packs") or []) if isinstance(p, dict) and p.get("id") != pid]
        except Exception:  # noqa: BLE001
            packs = []
    packs.append(card(pack))
    packs.sort(key=lambda p: str(p.get("updated") or ""), reverse=True)
    INDEX.write_text(json.dumps({"at": now, "total": len(packs), "packs": packs}, ensure_ascii=False, separators=(",", ":")) + "\n", encoding="utf-8")

    result(
        f"✅ 已自动收录模组包「{name}」（`{pid}`，v{version}，{len(mods)} 个模组）。\n\n"
        "仓库中的 `docs/modpacks/user-packs.json` 与 `docs/modpacks/user-packs/" + pid + ".json` 已更新，"
        "玩家打开管理器「模组包 → 预览」即可看到。若需修改，直接编辑本 Issue 正文中的 JSON 后稍等片刻会自动更新。"
    )
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except SystemExit:
        raise
    except Exception as e:  # noqa: BLE001
        fail(str(e))
