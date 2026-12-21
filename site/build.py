"""Build the Butler site into site/dist: the landing page plus the Markdown docs as HTML.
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

# (source file, output name, title, group)
DOCS = [
    ("docs/STATUS.md", "status.html", "Status log", "Project"),
    ("docs/OPEN_QUESTIONS.md", "open-questions.html", "Open questions", "Project"),
    ("docs/FORMAT.md", "format.html", "On-disk format", "Reference"),
    ("docs/adr/0001-rust-core.md", "adr-0001.html", "ADR 0001: Rust core", "Reference"),
]
# Words that name a person in the source docs are generalised on the public copy.
SCRUB = [("three real files from MK", "three real files from the project owner")]

LINKMAP = {src.split("/")[-1]: name for src, name, _, _ in DOCS}

HEAD = """<!doctype html>
<html lang="en-GB">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title} · Butler</title>
<link rel="icon" href="../favicon.svg" type="image/svg+xml">
<link rel="stylesheet" href="../style.css">
</head>
<body>
<a class="skip" href="#main">Skip to content</a>
<header class="wrap"><nav class="nav" aria-label="Main">
<a class="brand" href="../"><svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true"><rect x="2.75" y="5.75" width="11.5" height="11.5" rx="2"/><path d="M5.75 2.75h9.5a2 2 0 0 1 2 2v9.5"/></svg>Butler</a>
<div class="nav-links"><a href="../#formats">Formats</a><a href="../#how">How it works</a><a href="../#status">Status</a><a class="keep" href="./" aria-current="page">Docs</a></div>
</nav></header>
<div class="wrap docs">
"""
FOOT = """</div>
<footer><div class="wrap"><span>Butler and Alfred 1.0.0 · MIT OR Apache-2.0 · &copy; 2026 MK</span><nav aria-label="Footer"><a href="../">Home</a><a href="./">Docs</a></nav></div></footer>
</body></html>
"""


def sidebar(current: str) -> str:
    out = ['<nav class="side" aria-label="Docs">', '<h2>Docs</h2><ul><li><a href="./"%s>Overview</a></li></ul>' % (' aria-current="page"' if current == "index.html" else "")]
    for group in ("Project", "Reference"):
        out.append(f"<h2>{group}</h2><ul>")
        for _, name, title, g in DOCS:
            if g == group:
                cur = ' aria-current="page"' if name == current else ""
                out.append(f'<li><a href="{name}"{cur}>{html.escape(title)}</a></li>')
        out.append("</ul>")
    out.append('<h2>Schemas</h2><ul><li><a href="schemas/status.schema.json">status.schema.json</a></li><li><a href="schemas/changeset.schema.json">changeset.schema.json</a></li></ul>')
    out.append("</nav>")
    return "".join(out)


def rewrite_links(body: str) -> str:
    def fix(m: re.Match) -> str:
        target = m.group(1)
        base = target.split("/")[-1].split("#")[0]
        if base in LINKMAP:
            return f'href="{LINKMAP[base]}"'
        return m.group(0)

    return re.sub(r'href="([^"]*\.md(?:#[^"]*)?)"', fix, body)


def page(name: str, title: str, body: str) -> None:
    (OUT / "docs" / name).write_text(
        HEAD.format(title=html.escape(title)) + sidebar(name) + f'<main id="main" class="prose">{body}</main>' + FOOT,
        encoding="utf-8",
    )


def main() -> None:
    OUT.mkdir(exist_ok=True)
    for child in OUT.iterdir():  # clear the contents, not the folder: a shell may hold it open
        shutil.rmtree(child) if child.is_dir() else child.unlink()
    (OUT / "docs" / "schemas").mkdir(parents=True)
    for f in ("index.html", "style.css", "favicon.svg"):
        shutil.copy(SITE / f, OUT / f)
    shutil.copytree(SITE / "fonts", OUT / "fonts")
    shutil.copytree(ROOT / "docs" / "img", OUT / "img")
    for f in (ROOT / "docs" / "schemas").glob("*.json"):
        shutil.copy(f, OUT / "docs" / "schemas" / f.name)

    md = markdown.Markdown(extensions=["tables", "fenced_code", "sane_lists"])
    for src, name, title, _ in DOCS:
        text = (ROOT / src).read_text(encoding="utf-8")
        for a, b in SCRUB:
            text = text.replace(a, b)
        md.reset()
        page(name, title, rewrite_links(md.convert(text)))

    items = "".join(f'<li><a href="{n}">{html.escape(t)}</a></li>' for _, n, t, _ in DOCS)
    overview = (
        "<h1>Docs</h1>"
        "<p>Butler keeps one version history for every file in a project folder. These pages come from the <code>docs</code> folder of the repository and are rebuilt on each change.</p>"
        "<h2>Read first</h2><ul>"
        '<li><a href="status.html">Status log</a>: what each milestone built, how it was tested, and its known limits.</li>'
        '<li><a href="format.html">On-disk format</a>: how a repository stores objects, refs and packs.</li>'
        '<li><a href="open-questions.html">Open questions</a>: decisions that still wait for an answer.</li></ul>'
        "<h2>All pages</h2><ul>" + items + "</ul>"
        "<h2>JSON schemas</h2><p>The <code>--json</code> output of <code>status</code> and the change set of <code>diff</code> follow these schemas.</p><ul>"
        '<li><a href="schemas/status.schema.json">status.schema.json</a></li><li><a href="schemas/changeset.schema.json">changeset.schema.json</a></li></ul>'
    )
    page("index.html", "Docs", overview)
    print("built", sum(1 for _ in OUT.rglob("*") if _.is_file()), "files in", OUT)


if __name__ == "__main__":
    main()
