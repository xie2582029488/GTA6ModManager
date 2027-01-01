#!/usr/bin/env python3
"""Mirror the community modpack server into docs/modpacks/ (read-only snapshot).

The live server runs on Cloudflare Workers (workers.dev), which mainland China
networks usually cannot reach. GitHub Actions runners can reach it, so this
script saves what readers need:

  docs/modpacks/packs.json        every public modpack card
  docs/modpacks/packs/<id>.json   each modpack's full page (mods + history)
  docs/modpacks/stars.json        star counts for mods and modpacks

If any request fails the script exits non-zero and leaves the previous
snapshot untouched.
"""

from __future__ import annotations

import json
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

BASE = os.environ.get("MODPACKS_URL", "https://palm-modpacks.palm-mods.workers.dev").rstrip("/")
ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "modpacks"
MAX_PAGES = 200


def get_json(path: str, tries: int = 4) -> dict:
    url = f"{BASE}{path}"
    last = None
    for i in range(tries):
        req = urllib.request.Request(
            url,
            headers={
                "User-Agent": "GTA6ModManager-Snapshot/1.0",
                "Accept": "application/json",
            },
        )
        try:
            with urllib.request.urlopen(req, timeout=30) as r:
                return json.loads(r.read().decode("utf-8"))
        except (urllib.error.URLError, TimeoutError, json.JSONDecodeError, OSError) as e:
            last = e
            if i + 1 < tries:
                time.sleep(2 * (i + 1))
    raise RuntimeError(f"GET {path} failed after {tries} tries: {last}")


def main() -> int:
    packs: list[dict] = []
    page = 0
    total = 0
    while page < MAX_PAGES:
        q = urllib.parse.urlencode({"q": "", "runner": "", "intensity": "", "sort": "updated", "page": page})
        got = get_json(f"/v1/packs?{q}")
        batch = got.get("packs") or []
        packs.extend(batch)
        total = int(got.get("total") or 0)
        if not got.get("more") or not batch:
            break
        page += 1

    # De-duplicate just in case the list shifted between pages.
    seen: set[str] = set()
    unique = []
    for p in packs:
        pid = p.get("id")
        if pid and pid not in seen:
            seen.add(pid)
            unique.append(p)
    packs = unique

    details: dict[str, dict] = {}
    for p in packs:
        pid = p["id"]
        details[pid] = get_json(f"/v1/packs/{urllib.parse.quote(pid)}")

    try:
        stars = get_json("/v1/stars")
    except RuntimeError as e:
        print(f"warning: stars snapshot skipped: {e}", file=sys.stderr)
        stars = {"stars": {}, "mine": []}

    OUT.mkdir(parents=True, exist_ok=True)
    detail_dir = OUT / "packs"
    detail_dir.mkdir(parents=True, exist_ok=True)

    now = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    summary = {"at": now, "total": len(packs), "packs": packs}
    (OUT / "packs.json").write_text(json.dumps(summary, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
    (OUT / "stars.json").write_text(json.dumps(stars, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")

    wanted = {f"{pid}.json" for pid in details}
    for old in detail_dir.glob("*.json"):
        if old.name not in wanted:
            old.unlink()
    for pid, detail in details.items():
        (detail_dir / f"{pid}.json").write_text(json.dumps(detail, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")

    print(f"snapshot ok: {len(packs)} packs (server total {total}) at {now}")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as e:  # noqa: BLE001
        print(f"snapshot failed: {e}", file=sys.stderr)
        sys.exit(1)
