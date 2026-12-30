"""Rebuild native preview assets from the existing Mochy repository."""
import json
import shutil
import subprocess
from pathlib import Path
from fontTools.ttLib import TTFont

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
DEST = HERE / "assets"
KINDS = {
    "installer": ROOT / "windows" / "Mochy-Desktop-Installer-Kit",
    "uninstaller": ROOT / "windows" / "Mochy-Desktop-Uninstaller-Kit",
}

def prepare():
    for name, kit in KINDS.items():
        out = DEST / name
        out.mkdir(parents=True, exist_ok=True)
        raw = (kit / "src" / "messages.mjs").read_text(encoding="utf-8-sig")
        # JSON object embedded in the original ES module, never execute JS.
        messages, _ = json.JSONDecoder().raw_decode(raw[raw.index("{"):])
        assert set(messages) == {"en", "es-419", "fr", "ko", "pt-BR"}
        assert all(set(catalog) == set(messages["en"]) for catalog in messages.values())
        assert len(messages["en"]["steps"]) == (5 if name == "installer" else 3)
        (out / "messages.json").write_text(json.dumps(messages, ensure_ascii=False, indent=2), encoding="utf-8")
        for image in ("poster.png", "farewell-poster.png", "logo.png"):
            path = kit / "assets" / image
            if path.is_file():
                shutil.copyfile(path, out / image)
    fonts = KINDS["installer"] / "assets" / "fonts"
    for name in ("inter-400Regular", "inter-700Bold", "kr", "kr-bold"):
        font = TTFont(fonts / (name + ".woff"))
        font.flavor = None
        font.save(DEST / (name + ".ttf"))
    for name in ("OFL-Inter.txt", "LICENSE-Noto-CJK.txt"):
        shutil.copyfile(fonts / name, DEST / name)
    for kind, src, dst in (
        ("installer", "greet-loop", "greet"),
        ("installer", "setup-loop", "setup"),
        ("installer", "progress-loop", "progress"),
        ("installer", "finish", "finish"),
        ("uninstaller", "farewell", "farewell"),
    ):
        folder = DEST / "frames" / dst
        folder.mkdir(parents=True, exist_ok=True)
        for old in folder.glob("*.jpg"):
            old.unlink()
        subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-i",
                        str(KINDS[kind] / "assets" / "mascot" / (src + ".mp4")),
                        "-vf", "fps=15", "-q:v", "4", str(folder / "%04d.jpg")], check=True)
        assert len(list(folder.glob("*.jpg"))) > 0
    print("Prepared all five locales, fonts and native animation frames.")

if __name__ == "__main__":
    prepare()
