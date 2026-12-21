"""Build the Butler site into site/dist: the landing page, the user guide and the JSON schemas.
Run from the repository root: python site/build.py   (needs: pip install markdown)
"""
import html
import re
import shutil
from pathlib import Path

import markdown

ROOT = Path(__file__).resolve().parent.parent
SITE = ROOT / "site"
OUT = SITE / "dist"

# (source file, output name, sidebar title, group), in reading order.
DOCS = [
    ("docs/guide/index.md", "index.html", "Start here", "Guide"),
    ("docs/guide/first-steps.md", "first-steps.html", "First steps", "Guide"),
    ("docs/guide/commands.md", "commands.html", "Every command", "Guide"),
    ("docs/guide/alfred.md", "alfred.html", "Alfred, screen by screen", "Guide"),
]
GROUPS = ["Guide"]

LINKMAP = {src.split("/")[-1]: name for src, name, _, _ in DOCS}

THEME_BUTTON = (
    '<button class="theme" type="button" aria-label="Dark mode" aria-pressed="false" data-theme-toggle>'
    '<svg class="i-moon" viewBox="0 0 24 24" aria-hidden="true"><path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z"/></svg>'
    '<svg class="i-sun" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/></svg>'
    "</button>"
)
# Runs before first paint so the page never flashes the wrong theme.
THEME_SCRIPT = (
    "<script>(function(){var t=null;try{t=localStorage.getItem('theme')}catch(e){}"
    "if(t!=='light'&&t!=='dark'){t=matchMedia('(prefers-color-scheme: dark)').matches?'dark':'light'}"
    "document.documentElement.setAttribute('data-theme',t)})();</script>"
)

HEAD = """<!doctype html>
<html lang="en-GB">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title} · Butler guide</title>
__THEME_SCRIPT__
<link rel="icon" href="../favicon.svg" type="image/svg+xml">
<link rel="stylesheet" href="../style.css">
</head>
<body>
<a class="skip" href="#main">Skip to content</a>
<header class="wrap"><nav class="nav" aria-label="Main">
<a class="brand" href="../"><svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true"><rect x="2.75" y="5.75" width="11.5" height="11.5" rx="2"/><path d="M5.75 2.75h9.5a2 2 0 0 1 2 2v9.5"/></svg>Butler</a>
<div class="nav-links"><a href="../#formats">Formats</a><a href="../#how">How it works</a><a href="../#feedback">Feedback</a><a class="keep" href="./" aria-current="page">Guide</a></div>
__THEME_BUTTON__
</nav></header>
<div class="wrap docs">
"""
FOOT = """</div>
<footer><div class="wrap"><span>Butler and Alfred 1.0.0 · MIT OR Apache-2.0 · &copy; 2026 MK</span><nav aria-label="Footer"><a href="../">Home</a><a href="./">Guide</a><a href="https://github.com/M-Kalanithi-14/butler">GitHub</a></nav></div></footer>
<script src="../app.js" defer></script>
</body></html>
"""


def head(title: str) -> str:
    return (
        HEAD.replace("{title}", html.escape(title))
        .replace("__THEME_SCRIPT__", THEME_SCRIPT)
        .replace("__THEME_BUTTON__", THEME_BUTTON)
    )


def sidebar(current: str) -> str:
    out = ['<nav class="side" aria-label="Guide pages">']
    for group in GROUPS:
        out.append(f"<h2>{group}</h2><ul>")
        for _, name, title, g in DOCS:
            if g == group:
                cur = ' aria-current="page"' if name == current else ""
                out.append(f'<li><a href="{name}"{cur}>{html.escape(title)}</a></li>')
        out.append("</ul>")
    out.append('<h2>Reference</h2><ul><li><a href="schemas/status.schema.json">status.schema.json</a></li><li><a href="schemas/changeset.schema.json">changeset.schema.json</a></li></ul>')
    out.append("</nav>")
    return "".join(out)


def rewrite_links(body: str) -> str:
    def fix(m: re.Match) -> str:
        target = m.group(1)
        base = target.split("/")[-1].split("#")[0]
        if base not in LINKMAP:
            raise SystemExit(f"unmapped Markdown link in the guide: {target}")
        return f'href="{LINKMAP[base]}' + (f'#{target.split("#")[1]}"' if "#" in target else '"')

    body = re.sub(r'href="([^"]*\.md(?:#[^"]*)?)"', fix, body)
    return body.replace('src="../img/', 'src="img/')


def page(name: str, title: str, body: str) -> None:
    (OUT / "docs" / name).write_text(
        head(title) + sidebar(name) + f'<main id="main" class="prose">{body}</main>' + FOOT,
        encoding="utf-8",
    )


def main() -> None:
    OUT.mkdir(exist_ok=True)
    for child in OUT.iterdir():  # clear the contents, not the folder: a shell may hold it open
        shutil.rmtree(child) if child.is_dir() else child.unlink()
    (OUT / "docs" / "schemas").mkdir(parents=True)
    for f in ("index.html", "style.css", "favicon.svg", "app.js", "reviews.json"):
        shutil.copy(SITE / f, OUT / f)
    shutil.copytree(SITE / "fonts", OUT / "fonts")
    shutil.copytree(ROOT / "docs" / "img", OUT / "docs" / "img")  # embedded by the guide only
    for f in (ROOT / "docs" / "schemas").glob("*.json"):
        shutil.copy(f, OUT / "docs" / "schemas" / f.name)

    md = markdown.Markdown(extensions=["tables", "fenced_code", "sane_lists", "toc"])
    for src, name, title, _ in DOCS:
        md.reset()
        text = (ROOT / src).read_text(encoding="utf-8")
        page(name, title, rewrite_links(md.convert(text)))

    print("built", sum(1 for _ in OUT.rglob("*") if _.is_file()), "files in", OUT)


if __name__ == "__main__":
    main()
