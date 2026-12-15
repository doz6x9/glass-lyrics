"""Build the Chrome Web Store zip: only the files the extension needs."""
import json
import zipfile
from pathlib import Path

root = Path(__file__).resolve().parent.parent
version = json.loads((root / "manifest.json").read_text(encoding="utf-8"))["version"]
out = root / "dist" / f"glass-lyrics-{version}.zip"
out.parent.mkdir(exist_ok=True)

files = ["manifest.json", "background.js", "bridge.js", "loader.js", "popup.html", "popup.js", "LICENSE"]
paths = [root / name for name in files]
for folder in ("modules", "styles", "images"):
    paths += sorted(p for p in (root / folder).rglob("*") if p.is_file())

with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
    for path in paths:
        archive.write(path, path.relative_to(root).as_posix())
print(f"{out} ({out.stat().st_size // 1024} KB, {len(paths)} files)")
