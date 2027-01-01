#!/usr/bin/env python3
"""Mirror GitHub user-attachment preview images into docs/image-mirror/.

github.com/user-attachments/assets/<id> answers 302 to an S3 bucket, which is
very slow from mainland China. The app rewrites those URLs to
  https://raw.githubusercontent.com/<owner>/<repo>/main/docs/image-mirror/<sha256(url)[:16]>.webp
before falling back to the original. raw.githubusercontent.com is reachable.

The list of images comes from:
  * every github.com/user-attachments URL found in src-tauri/src/sources/seed.json
  * every URL listed in docs/image-mirror/sources.txt (one URL per line, # comments allowed)

Existing mirrored files are immutable (content-addressed) and skipped.
"""

from __future__ import annotations

import hashlib
import io
import re
import sys
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "image-mirror"
SEED = ROOT / "src-tauri" / "src" / "sources" / "seed.json"
EXTRA = OUT / "sources.txt"
URL_RE = re.compile(r"https://github\.com/user-attachments/assets/[A-Za-z0-9-]+")
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36"
MAX_WIDTH = 1280


def urls() -> list[str]:
    found: list[str] = []
    if SEED.exists():
        found += URL_RE.findall(SEED.read_text(encoding="utf-8"))
    if EXTRA.exists():
        for line in EXTRA.read_text(encoding="utf-8").splitlines():
            line = line.strip()
            if line and not line.startswith("#"):
                found += URL_RE.findall(line) or ([line] if line.startswith("https://github.com/user-attachments/assets/") else [])
    out: list[str] = []
    for u in found:
        if u not in out:
            out.append(u)
    return out


def key(url: str) -> str:
    return hashlib.sha256(url.encode("utf-8")).hexdigest()[:16]


def download(url: str) -> bytes:
    last = None
    for i in range(4):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": UA, "Accept": "image/avif,image/webp,image/*,*/*;q=0.8"})
            with urllib.request.urlopen(req, timeout=90) as r:
                data = r.read()
                if data and len(data) < 25 * 1024 * 1024:
                    return data
        except Exception as e:  # noqa: BLE001
            last = e
            time.sleep(2 * (i + 1))
    raise RuntimeError(f"download failed for {url}: {last}")


def main() -> int:
    from PIL import Image

    OUT.mkdir(parents=True, exist_ok=True)
    all_urls = urls()
    if not all_urls:
        print("no GitHub attachment image URLs found")
        return 0
    made = skipped = failed = 0
    for url in all_urls:
        target = OUT / f"{key(url)}.webp"
        if target.exists() and target.stat().st_size > 0:
            skipped += 1
            continue
        try:
            raw = download(url)
            im = Image.open(io.BytesIO(raw))
            im.seek(0)
            if im.mode in ("RGBA", "LA") or (im.mode == "P" and "transparency" in im.info):
                im = im.convert("RGBA")
            else:
                im = im.convert("RGB")
            if im.width > MAX_WIDTH:
                im = im.resize((MAX_WIDTH, round(im.height * MAX_WIDTH / im.width)), Image.LANCZOS)
            buf = io.BytesIO()
            im.save(buf, format="WEBP", quality=82, method=6)
            target.write_bytes(buf.getvalue())
            made += 1
            print(f"mirrored {url} -> {target.name} ({len(raw)} -> {len(buf.getvalue())} bytes)")
        except Exception as e:  # noqa: BLE001
            failed += 1
            print(f"failed {url}: {e}", file=sys.stderr)
    print(f"done: {made} mirrored, {skipped} skipped, {failed} failed")
    return 0 if made or skipped else 1


if __name__ == "__main__":
    sys.exit(main())
