#!/usr/bin/env python3
"""Extract the user's own copy of Slime Feet into a RomFS data directory.

The repository contains no game assets.  The build tool reads the PC game
folder the user already owns (the folder with `resources/app.asar`, or a
pre-extracted `src` folder) and writes only the data the Switch port needs:

  story.txt, assets.txt, miasma_1..9.txt, images/, music/, fonts/

Usage:
  python3 tools/extract_game.py --game <pc-game-folder-or-app.asar-or-src> --out <romfs>
"""
import argparse
import os
import re
import shutil
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from asar import AsarArchive  # noqa: E402

FONT_FILES = ["x68000_sans.ttf", "consola.ttf", "pc-9800.ttf"]
EXTRA_IMAGES = ["BG_TEXTURE1.png", "logo_bg.png", "logo_front.png", "blank.png"]
REQUIRED_FILES = ["story.txt", "assets.js", "code.js"]


class GameSource:
    """Uniform read access to either an app.asar or an extracted src folder."""

    def __init__(self, game_path):
        self.archive = None
        self.src_dir = None
        p = os.path.abspath(game_path)
        candidates = [
            p,
            os.path.join(p, "src"),
            os.path.join(p, "resources", "app.asar"),
            os.path.join(p, "app.asar"),
            os.path.join(p, "resources"),
        ]
        # 1) plain extracted src dir
        for c in candidates:
            if os.path.isdir(c) and all(os.path.isfile(os.path.join(c, f)) for f in REQUIRED_FILES):
                self.src_dir = c
                return
        # 2) app.asar (directly, or inside a folder)
        asar_path = None
        for c in candidates:
            if os.path.isfile(c) and c.lower().endswith(".asar"):
                asar_path = c
                break
        if asar_path is None:
            raise SystemExit(
                "Could not find the game data in %r.\n"
                "Pass the PC game folder (the one containing resources/app.asar), "
                "the app.asar file, or an extracted src folder." % game_path
            )
        self.archive = AsarArchive(asar_path)
        missing = [f for f in REQUIRED_FILES if not self.archive.is_file("src/" + f)]
        if missing:
            raise SystemExit("ASAR %r is missing src files: %s" % (asar_path, ", ".join(missing)))

    def exists(self, rel):
        if self.src_dir is not None:
            return os.path.isfile(os.path.join(self.src_dir, rel))
        return self.archive.is_file("src/" + rel) or self.archive.is_file(rel)

    def read(self, rel):
        if self.src_dir is not None:
            with open(os.path.join(self.src_dir, rel), "rb") as f:
                return f.read()
        # src/ prefix first, then archive root
        if self.archive.is_file("src/" + rel):
            return self.archive.read("src/" + rel)
        return self.archive.read(rel)

    def list_images(self):
        if self.src_dir is not None:
            d = os.path.join(self.src_dir, "images")
            if not os.path.isdir(d):
                return []
            return sorted(n for n in os.listdir(d) if os.path.isfile(os.path.join(d, n)))
        names = []
        for f in self.archive.list_files("src/images"):
            rest = f[len("src/images/"):]
            if rest and "/" not in rest:
                names.append(rest)
        return sorted(names)


def parse_js_object(assets_js, name):
    """Parse a `const NAME = { key: "value", ... };` object literal."""
    m = re.search(r"(?:const|let|var)\s+" + re.escape(name) + r"\s*=\s*\{(.*?)\};", assets_js, re.S)
    if not m:
        raise SystemExit("Could not find `%s` in assets.js" % name)
    body = re.sub(r"//[^\n]*", "", m.group(1))
    body = re.sub(r"/\*.*?\*/", "", body, flags=re.S)
    out = []
    for km in re.finditer(r"([A-Za-z_]\w*|\"[^\"]*\"|'[^']*')\s*:\s*(\"[^\"]*\"|'[^']*'|[A-Za-z_]\w*)", body):
        key = km.group(1).strip("\"'")
        val = km.group(2).strip("\"'")
        out.append((key, val))
    return out


def extract_miasma_logs(code_js):
    """Pull the template literals used for MIASMALOG_1..9 out of code.js."""
    logs = {}
    for n in range(1, 10):
        tag = 'MIASMALOG_%d"' % n
        pos = code_js.find(tag)
        if pos < 0:
            continue
        assign = code_js.find("log.innerHTML", pos)
        if assign < 0:
            continue
        start = code_js.find("`", assign)
        if start < 0:
            continue
        end = code_js.find("`", start + 1)
        if end < 0:
            continue
        logs[n] = code_js[start + 1:end]
    return logs


def html_to_plain_for_warning(html):
    return re.sub(r"<[^>]+>", "", html)


def write_text(path, text):
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write(text)


def first_diff(expected, actual):
    """Describe the first difference between two byte strings."""
    n = min(len(expected), len(actual))
    for i in range(n):
        if expected[i] != actual[i]:
            line = expected[:i].count(b"\n") + 1
            col = i - expected.rfind(b"\n", 0, i)
            return "line %d col %d (expected %r, got %r)" % (
                line, col, expected[i:i + 1], actual[i:i + 1])
    if len(expected) != len(actual):
        return "length differs (expected %d bytes, got %d)" % (len(expected), len(actual))
    return ""


def verify_extraction(src, out, assets_text, logs, copied_images, copied_music):
    """Check the extracted RomFS tree against the game source.

    Returns (errors, warnings).  Errors mean the RomFS data is wrong or
    incomplete; warnings are references the shipped game itself lacks.
    """
    errors = []
    warnings = []

    # 1) Required output files.
    for rel in (["story.txt", "assets.txt"] +
                ["miasma_%d.txt" % n for n in range(1, 10)] +
                ["fonts/x68000_sans.ttf", "fonts/consola.ttf"]):
        if not os.path.isfile(os.path.join(out, rel)):
            errors.append("missing output file: %s" % rel)

    # 2) story.txt must be byte-identical to the game's story.txt.
    story_src = src.read("story.txt")
    story_out_path = os.path.join(out, "story.txt")
    if os.path.isfile(story_out_path):
        with open(story_out_path, "rb") as f:
            story_out = f.read()
        if story_out != story_src:
            errors.append("story.txt differs from source: %s" % first_diff(story_src, story_out))

    # 3) assets.txt must match the parsed assets.js maps exactly.
    assets_out_path = os.path.join(out, "assets.txt")
    if os.path.isfile(assets_out_path):
        with open(assets_out_path, "rb") as f:
            assets_out = f.read()
        want = assets_text.encode("utf-8")
        if assets_out != want:
            errors.append("assets.txt differs from assets.js: %s" % first_diff(want, assets_out))

    # 4) Log diffing: each miasma_N.txt must equal the JS template literal.
    for n in range(1, 10):
        path = os.path.join(out, "miasma_%d.txt" % n)
        if not os.path.isfile(path):
            continue
        with open(path, "rb") as f:
            got = f.read()
        want = logs.get(n, "").encode("utf-8")
        if got != want:
            errors.append("miasma_%d.txt differs from code.js template: %s" % (
                n, first_diff(want, got)))
    if len(logs) != 9:
        warnings.append("code.js defines only %d/9 miasma logs" % len(logs))

    # 5) Copied binary assets must be byte-identical to the game source.
    for name in copied_images:
        if src.read("images/" + name) != open(os.path.join(out, "images", name), "rb").read():
            errors.append("images/%s differs from source" % name)
    for name in copied_music:
        if src.read("music/" + name) != open(os.path.join(out, "music", name), "rb").read():
            errors.append("music/%s differs from source" % name)
    for font in FONT_FILES:
        if src.exists(font):
            path = os.path.join(out, "fonts", font)
            if not os.path.isfile(path) or open(path, "rb").read() != src.read(font):
                errors.append("fonts/%s differs from source" % font)

    # 6) Story references: BG_/FG_/MUS_/SFX_ tokens must exist in assets.js.
    story_text = story_src.decode("utf-8", "replace")
    asset_keys = set()
    for line in assets_text.splitlines():
        parts = line.split("\t")
        if len(parts) >= 2:
            asset_keys.add(parts[1])
    for tok in sorted(set(re.findall(r"\b(?:BG|FG|MUS|SFX)_\w+", story_text))):
        if tok not in asset_keys:
            warnings.append("story uses unknown asset token: %s" % tok)

    # 7) GOTO / CHOICE / CHECK destinations must exist as chapter titles.
    chapters = set()
    for block in story_text.strip().split("###"):
        block = block.strip()
        if block:
            chapters.add(block.split("\n")[0].strip())
    targets = set(re.findall(r"GOTO:(\w+)", story_text))
    targets.update(re.findall(r"CHOICE\w*:\[[^\]]*\]:(\w+)", story_text))
    for m in re.finditer(r"CHECK:(\w+):(\w+):(\w+):(\w+):(\w+)", story_text):
        targets.add(m.group(4))
        targets.add(m.group(5))
    for tok in sorted(targets):
        if tok not in chapters:
            warnings.append("story jumps to unknown chapter: %s" % tok)

    return errors, warnings


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--game", required=True, help="PC game folder, app.asar, or extracted src folder")
    ap.add_argument("--out", required=True, help="RomFS output directory")
    ap.add_argument("--icon", default="", help="Optional output path for a 256x256 JPEG icon")
    args = ap.parse_args()

    src = GameSource(args.game)
    out = os.path.abspath(args.out)
    if os.path.isdir(out):
        shutil.rmtree(out)
    os.makedirs(out)

    assets_js = src.read("assets.js").decode("utf-8", "replace")
    code_js = src.read("code.js").decode("utf-8", "replace")
    story = src.read("story.txt")
    with open(os.path.join(out, "story.txt"), "wb") as f:
        f.write(story)

    bgs = parse_js_object(assets_js, "BGs")
    fgs = parse_js_object(assets_js, "FGs")
    music = parse_js_object(assets_js, "MUSIC")
    speakers = parse_js_object(assets_js, "SPEAKERS")

    lines = []
    lines += ["BG\t%s\t%s" % (k, v) for k, v in bgs]
    lines += ["FG\t%s\t%s" % (k, v) for k, v in fgs]
    lines += ["MUS\t%s\t%s" % (k, v) for k, v in music]
    lines += ["SPEAKER\t%s\t%s" % (k, v) for k, v in speakers]
    write_text(os.path.join(out, "assets.txt"), "\n".join(lines) + "\n")

    logs = extract_miasma_logs(code_js)
    for n in range(1, 10):
        write_text(os.path.join(out, "miasma_%d.txt" % n), logs.get(n, ""))

    # Images: referenced ones + CSS backgrounds.
    os.makedirs(os.path.join(out, "images"), exist_ok=True)
    existing_images = set(src.list_images())
    wanted = set()
    for _, v in bgs + fgs:
        if v.startswith("images/"):
            wanted.add(v[len("images/"):])
    wanted.update(EXTRA_IMAGES)
    copied_images = []
    for name in sorted(wanted):
        if name in existing_images:
            with open(os.path.join(out, "images", name), "wb") as f:
                f.write(src.read("images/" + name))
            copied_images.append(name)
        else:
            print("  warning: image referenced but not shipped by the game: images/%s" % name)

    # Music.
    os.makedirs(os.path.join(out, "music"), exist_ok=True)
    copied_music = []
    for _, v in music:
        if not v.startswith("music/"):
            continue
        rel = v[len("music/"):]
        if src.exists("music/" + rel):
            with open(os.path.join(out, "music", rel), "wb") as f:
                f.write(src.read("music/" + rel))
            copied_music.append(rel)
        else:
            print("  warning: music referenced but not shipped by the game: %s" % v)

    # Fonts.
    os.makedirs(os.path.join(out, "fonts"), exist_ok=True)
    for font in FONT_FILES:
        if src.exists(font):
            with open(os.path.join(out, "fonts", font), "wb") as f:
                f.write(src.read(font))
        elif font != "pc-9800.ttf":
            raise SystemExit("Required font %s not found in game data" % font)

    # Optional Switch icon (needs Pillow; skipped when PIL is missing).
    if args.icon:
        try:
            from PIL import Image
            png = src.read("slimefeet.png")
            import io
            im = Image.open(io.BytesIO(png)).convert("RGB")
            side = min(im.size)
            left = (im.width - side) // 2
            top = (im.height - side) // 2
            im = im.crop((left, top, left + side, top + side)).resize((256, 256), Image.LANCZOS)
            os.makedirs(os.path.dirname(os.path.abspath(args.icon)), exist_ok=True)
            im.save(args.icon, "JPEG", quality=92)
            print("icon: %s" % args.icon)
        except Exception as e:  # icon is optional
            print("  note: icon not generated (%s)" % e)

    assets_text = "\n".join(lines) + "\n"
    errors, warnings = verify_extraction(src, out, assets_text, logs, copied_images, copied_music)
    print("extracted game data -> %s" % out)
    print("  images: %d, music: %d, miasma logs: %d, speakers: %d" % (
        len(copied_images), len(copied_music), len(logs), len(speakers)))
    print("  story.txt: %d bytes, %d chapters" % (len(story), len(story.decode("utf-8", "replace").strip().split("###"))))
    for w in warnings:
        print("  verify warning: %s" % w)
    if errors:
        for e in errors:
            print("  verify ERROR: %s" % e, file=sys.stderr)
        raise SystemExit("extract verification failed with %d error(s)" % len(errors))
    print("  verify: extraction checks passed (story, assets, 9 miasma logs, images, music, fonts)")


if __name__ == "__main__":
    main()
