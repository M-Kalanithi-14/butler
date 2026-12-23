"""Build the Butler site into site/dist: the landing page, the versioned guide and the JSON schemas.
Run from the repository root: python site/build.py   (needs: pip install markdown)

The guide is built only from docs/releases/<slug>/ (frozen at each release, see docs/RELEASING.md).
/docs/ is the newest release; /docs/<slug>/ is every release, the newest included.
The build stops with an error when a page or image is missing, a link or anchor is broken,
releases.json disagrees with site/updates/*.json, or text from the working-tree docs/guide would be used.
"""
import datetime
import html
import json
import re
import shutil
from pathlib import Path

import markdown

ROOT = Path(__file__).resolve().parent.parent
SITE = ROOT / "site"
OUT = SITE / "dist"
RELEASES = ROOT / "docs" / "releases"
BASE_URL = "https://m-kalanithi-14.github.io/butler/"
GH = "https://github.com/M-Kalanithi-14/butler"

# (file name in the frozen guide, output name, sidebar title), in reading order.
DOCS = [
    ("index.md", "index.html", "Start here"),
    ("first-steps.md", "first-steps.html", "First steps"),
    ("commands.md", "commands.html", "Every command"),
    ("alfred.md", "alfred.html", "Alfred, screen by screen"),
]
LINKMAP = {md: name for md, name, _ in DOCS}
THEME_BUTTON = (
    '<button class="theme" type="button" aria-label="Dark mode" aria-pressed="false" data-theme-toggle>'
    '<svg class="i-moon" viewBox="0 0 24 24" aria-hidden="true"><path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z"/></svg>'
    '<svg class="i-sun" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/></svg>'
    "</button>"
)
GH_LINK = "<a class=\"gh\" href=\"https://github.com/M-Kalanithi-14/butler\" aria-label=\"Source on GitHub\" title=\"Source on GitHub\"><svg viewBox=\"0 0 16 16\" aria-hidden=\"true\" focusable=\"false\"><path d=\"M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0016 8c0-4.42-3.58-8-8-8z\"/></svg></a>"
STAR_LINK = "<a class=\"star\" href=\"https://github.com/M-Kalanithi-14/butler\" aria-label=\"Star on GitHub\" title=\"Star Butler on GitHub\"><svg viewBox=\"0 0 24 24\" aria-hidden=\"true\" focusable=\"false\"><path d=\"M12 2.5l2.94 5.96 6.56.95-4.75 4.63 1.12 6.54L12 17.4l-5.87 3.18 1.12-6.54-4.75-4.63 6.56-.95z\"/></svg>Star</a>"
MENU_BUTTON = "<button class=\"menu-btn\" type=\"button\" aria-label=\"Menu\" aria-expanded=\"false\" aria-controls=\"site-menu\" data-menu-toggle> <svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M4 7h16M4 12h16M4 17h16\"/></svg> </button>"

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
<title>{title}</title>
__EXTRA__
__THEME_SCRIPT__
<link rel="icon" href="__UP__favicon.png" type="image/png">
<link rel="apple-touch-icon" href="__UP__apple-touch-icon.png">
<link rel="stylesheet" href="__UP__style.css">
<noscript><style>@media (max-width:960px){.menu-btn{display:none}.nav{flex-wrap:wrap;height:auto;padding:8px 0}.nav-links{order:3;flex-basis:100%;position:static;display:flex;flex-wrap:wrap;gap:4px 20px;margin:0;padding:0;background:none;border:0;box-shadow:none;opacity:1;visibility:visible;transform:none}}</style></noscript>
</head>
<body>
<a class="skip" href="#main">Skip to content</a>
<header class="wrap"><nav class="nav" aria-label="Main">
<a class="brand" href="__UP__"><img src="__UP__favicon.png" width="24" height="24" alt="">Butler</a>
<div class="nav-links" id="site-menu"><a href="__UP__#formats">Formats</a><a href="__UP__#how">How it works</a><a href="__UP__#feedback">Ask us</a><a class="keep" href="__UP__docs/" aria-current="page">Guide</a></div>
<div class="nav-tools">__GH____STAR____THEME_BUTTON____MENU__</div>
</nav></header>
<div class="wrap docs__ONE__">
"""
FOOT = """</div>
<footer><div class="wrap"><span>Butler __B__ and Alfred __A__ · MIT OR Apache-2.0 · &copy; 2026 MK</span><nav aria-label="Footer"><a href="__UP__">Home</a><a href="__UP__docs/">Guide</a><a href="__UP__docs/releases.html">All releases</a><a href="https://github.com/M-Kalanithi-14/butler/issues">Issues</a>__GH____STAR__</nav></div></footer>
<script src="__UP__app.js" defer></script>
</body></html>
"""


ASK = (
    '<aside class="ask"><h2>Still have a question?</h2>'
    '<p><a href="https://docs.google.com/forms/d/e/1FAIpQLSdRWFoRvF4u3Csy8uVrl1GZpuF95JDZNZMysz8Any_ON_uItg/viewform" rel="noopener">Ask a question or share feedback</a></p>'
    '<p>Opens a Google Form. Questions get a reply by e-mail, and feedback can be anonymous.</p></aside>'
)


class Fail(SystemExit):
    pass


def fail(msg: str) -> None:
    raise Fail(f"build failed: {msg}")


def fill(text: str, up: str) -> str:
    return (
        text.replace("__THEME_SCRIPT__", THEME_SCRIPT)
        .replace("__GH__", GH_LINK)
        .replace("__STAR__", STAR_LINK)
        .replace("__THEME_BUTTON__", THEME_BUTTON)
        .replace("__MENU__", MENU_BUTTON)
        .replace("__UP__", up)
    )


def long_date(iso: str) -> str:
    d = datetime.date.fromisoformat(iso)
    return f"{d.day} {d.strftime('%B %Y')}"


def label(rel: dict) -> str:
    return f"Butler {rel['butler']} and Alfred {rel['alfred']}"


def e(s: str) -> str:
    return html.escape(s, quote=True)


# ---- data ---------------------------------------------------------------------------------

def load_releases() -> dict:
    data = json.loads((RELEASES / "releases.json").read_text(encoding="utf-8"))
    rels = data["releases"]
    if not rels:
        fail("releases.json has no releases")
    slugs = [r["slug"] for r in rels]
    if len(set(slugs)) != len(slugs):
        fail("releases.json: a slug is used twice")
    latest = [r for r in rels if r.get("latest")]
    if len(latest) != 1 or rels[0] is not latest[0]:
        fail("releases.json: exactly one release must be marked latest, and it must be first")
    ver = re.compile(r"\d+\.\d+\.\d+")
    for r in rels:
        if not (ver.fullmatch(r["butler"]) and ver.fullmatch(r["alfred"])):
            fail(f"releases.json: {r['slug']} has a version that is not digits and dots (X.Y.Z)")
        if r["slug"] != f"butler-{r['butler']}-alfred-{r['alfred']}" or not re.fullmatch(r"butler-\d+\.\d+\.\d+-alfred-\d+\.\d+\.\d+", r["slug"]):
            fail(f"releases.json: slug {r['slug']} does not match its versions")
        if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", r["date"]):
            fail(f"releases.json: {r['slug']} date {r['date']} is not YYYY-MM-DD")
        datetime.date.fromisoformat(r["date"])
        tags = r.get("tags", {})
        if not (re.fullmatch(r"v\d+\.\d+\.\d+", tags.get("butler", "")) and re.fullmatch(r"(alfred-)?v\d+\.\d+\.\d+", tags.get("alfred", ""))):
            fail(f"releases.json: {r['slug']} has a tag that does not look like vX.Y.Z or alfred-vX.Y.Z")
        if tags["butler"][1:] != r["butler"] or tags["alfred"].split("v")[-1] != r["alfred"]:
            fail(f"releases.json: the tags of {r['slug']} do not match its versions")
        if not isinstance(r.get("changes"), str) or not r["changes"].strip():
            fail(f"releases.json: {r['slug']} has no 'changes' text")
        d = RELEASES / r["slug"]
        for sub in ("guide", "img", "schemas"):
            if not (d / sub).is_dir():
                fail(f"docs/releases/{r['slug']}/{sub} is missing")
    # The newest release must be what the update manifests offer, or the guide and the downloads disagree.
    for name, key in (("butler", "butler"), ("alfred", "alfred")):
        v = json.loads((SITE / "updates" / f"{name}.json").read_text(encoding="utf-8"))["version"]
        if v != latest[0][key]:
            fail(f"releases.json says {name} {latest[0][key]} is the latest, but site/updates/{name}.json says {v}")
    return data


def guide_source(rel: dict, md: str) -> str:
    path = (RELEASES / rel["slug"] / "guide" / md).resolve()
    # Text of the working-tree guide describes unreleased features; it must never reach the site.
    if (ROOT / "docs" / "guide").resolve() in path.parents or RELEASES.resolve() not in path.parents:
        fail(f"{path} is not a frozen guide page")
    if not path.is_file():
        fail(f"page {md} is missing from release {rel['slug']}")
    return path.read_text(encoding="utf-8")


def downloads(rel: dict) -> list:
    a, b, ta, tb = rel["alfred"], rel["butler"], rel["tags"]["alfred"], rel["tags"]["butler"]
    d = f"{GH}/releases/download"
    return [
        ("Alfred installer", f"{d}/{ta}/Alfred_{a}_x64-setup.exe"),
        ("Alfred MSI", f"{d}/{ta}/Alfred_{a}_x64_en-US.msi"),
        ("butler command line", f"{d}/{tb}/butler-{b}-windows-x64.exe"),
    ]


def release_notes(rel: dict) -> list:
    tags = [rel["tags"]["alfred"]]
    if rel["tags"]["butler"] not in tags:
        tags.append(rel["tags"]["butler"])
    return [(f"Release notes ({t})", f"{GH}/releases/tag/{t}") for t in tags]


# ---- page parts ---------------------------------------------------------------------------

def url_to(rel: dict, latest: dict, page: str, here: str) -> str:
    """Link from a page of release `here` (a slug, or "" for the stable /docs/) to `page` of release `rel`."""
    if rel is latest:
        return page if here == "" else f"../{page}"
    return f"{rel['slug']}/{page}" if here == "" else (page if here == rel["slug"] else f"../{rel['slug']}/{page}")


def chooser(rels: list, latest: dict, cur: dict, page: str, here: str, pages: dict) -> str:
    items = []
    for r in rels:
        target = page if page in pages[r["slug"]] else "index.html"
        note = long_date(r["date"]) + (" · latest" if r is latest else "")
        current = ' aria-current="page"' if r is cur else ""
        items.append(f'<li><a href="{url_to(r, latest, target, here)}"{current}><span>{e(label(r))}</span><small>{e(note)}</small></a></li>')
    allr = "releases.html" if here == "" else "../releases.html"
    tag = ' <span class="tag">latest</span>' if cur is latest else ""
    return (
        '<details class="chooser"><summary><span class="k">Guide version</span>'
        f'<span class="v">{e(label(cur))}{tag}</span></summary>'
        f'<ul>{"".join(items)}</ul><p class="all"><a href="{allr}">All releases, with downloads</a></p></details>'
    )


def copy_row(cid: str, text: str, what: str) -> str:
    return (
        f'<div class="hash"><code id="{cid}">{e(text)}</code>'
        f'<button type="button" class="copy" data-copy="{cid}" aria-label="Copy {e(what)}" hidden>Copy</button></div>'
    )


def update_box(latest: dict, winget: bool, here: str) -> str:
    dl = downloads(latest)
    allr = "releases.html" if here == "" else "../releases.html"
    winget_html = ""
    if winget:
        winget_html = (
            '<li><strong>winget.</strong> '
            + copy_row("u-winget1", "winget upgrade MK.Alfred", "the winget command for Alfred")
            + copy_row("u-winget2", "winget upgrade MK.Butler", "the winget command for Butler")
            + "</li>"
        )
    return (
        '<details class="upd" id="how-to-update"><summary><span class="k">How to update</span>'
        f'<span class="v">to {e(label(latest))}</span></summary><ul>'
        "<li><strong>Alfred.</strong> Open Settings, then Updates, and choose Check now. "
        "If a newer version is there, choose Download and install. Alfred 1.2.0 and later can do this; "
        f'an older Alfred must be replaced with the <a href="{e(dl[0][1])}">new installer</a>.</li>'
        "<li><strong>Command line.</strong> In a terminal, run this. It asks before it changes anything. "
        "It needs Butler 1.1.0 or later; with Butler 1.0.0, download the new file instead."
        + copy_row("u-butler", "butler update", "the butler update command")
        + "</li>"
        "<li><strong>Scoop.</strong> If you installed with Scoop, run the line for what you installed."
        + copy_row("u-scoop1", "scoop update butler", "the Scoop command for Butler")
        + copy_row("u-scoop2", "scoop update alfred", "the Scoop command for Alfred")
        + "<p>Turn off Butler's own update check if you update with Scoop: "
        + "<code>butler config set update.auto_check false</code>. "
        + "Alfred's own updater installs a separate copy, so turn off its automatic check in Settings, Updates.</p></li>"
        + winget_html
        + "<li><strong>Download.</strong> "
        + " · ".join(f'<a href="{e(u)}">{e(n)}</a>' for n, u in dl)
        + f' · <a href="{allr}">All releases</a></li>'
        "</ul></details>"
    )


def old_note(rel: dict, latest: dict, page: str, here: str) -> str:
    return (
        '<p class="old-note" role="note"><strong>You are reading the guide for '
        f"{e(label(rel))}.</strong> It describes how things worked in that release. "
        f'<a href="{url_to(latest, latest, page, here)}">Read this page in the latest guide, for {e(label(latest))}</a>.</p>'
    )


def sidebar(rel: dict, pages: dict, page: str) -> str:
    out = ['<nav class="side" aria-label="Guide pages"><h2>Guide</h2><ul>']
    for md, name, title in DOCS:
        cur = ' aria-current="page"' if name == page else ""
        out.append(f'<li><a href="{name}"{cur}>{e(title)}</a></li>')
    out.append("</ul>")
    schemas = sorted(p.name for p in (RELEASES / rel["slug"] / "schemas").glob("*.json"))
    if schemas:
        out.append("<h2>Reference</h2><ul>" + "".join(f'<li><a href="schemas/{n}">{e(n)}</a></li>' for n in schemas) + "</ul>")
    out.append(f'<p class="side-ver">{e(label(rel))}</p></nav>')
    return "".join(out)


def rewrite_links(body: str) -> str:
    def fix(m: re.Match) -> str:
        target = m.group(1)
        base = target.split("/")[-1].split("#")[0]
        if base not in LINKMAP:
            fail(f"unmapped Markdown link in the guide: {target}")
        return f'href="{LINKMAP[base]}' + (f'#{target.split("#")[1]}"' if "#" in target else '"')

    body = re.sub(r'href="([^"]*\.md(?:#[^"]*)?)"', fix, body)
    body = re.sub(r"<blockquote>\s*<p><strong>Known problem", '<blockquote class="notice">\n<p><strong>Known problem', body)
    return body.replace('src="../img/', 'src="img/')


def page_html(title: str, up: str, extra: str, one: bool, inner: str, latest: dict) -> str:
    head = HEAD.replace("{title}", e(title)).replace("__EXTRA__", extra).replace("__ONE__", " docs-one" if one else "")
    foot = FOOT.replace("__B__", latest["butler"]).replace("__A__", latest["alfred"])
    return fill(head, up) + inner + fill(foot, up)


def render_release(rel: dict, latest: dict, rels: list, pages: dict, winget: bool, outdir: Path, here: str) -> None:
    up = "../" if here == "" else "../../"
    outdir.mkdir(parents=True, exist_ok=True)
    shutil.copytree(RELEASES / rel["slug"] / "img", outdir / "img")
    shutil.copytree(RELEASES / rel["slug"] / "schemas", outdir / "schemas")
    md = markdown.Markdown(extensions=["tables", "fenced_code", "sane_lists", "toc"])
    for src, name, title in DOCS:
        md.reset()
        body = rewrite_links(md.convert(guide_source(rel, src)))
        old = rel is not latest
        canon = BASE_URL + "docs/" + ("" if name == "index.html" else name)
        extra = f'<link rel="canonical" href="{canon}">' + ('\n<meta name="robots" content="noindex">' if old else "")
        top = chooser(rels, latest, rel, name, here, pages) + (old_note(rel, latest, name, here) if old else update_box(latest, winget, here))
        inner = (
            f'<div class="docs-top">{top}</div>{sidebar(rel, pages, name)}'
            f'<main id="main" class="prose">{body}{ASK}</main>'
        )
        suffix = f"{label(rel)} guide" if old else "Butler guide"
        (outdir / name).write_text(page_html(f"{title} · {suffix}", up, extra, False, inner, latest), encoding="utf-8")


def render_releases_page(rels: list, latest: dict) -> None:
    items = []
    for r in rels:
        links = "".join(f'<li><a href="{e(u)}">{e(n)}</a></li>' for n, u in downloads(r) + release_notes(r))
        tag = ' <span class="tag">latest</span>' if r is latest else ""
        guide = "index.html" if r is latest else f"{r['slug']}/index.html"
        items.append(
            f'<li class="rel"><h2>{e(label(r))}{tag}</h2>'
            f'<p class="meta"><time datetime="{r["date"]}">{long_date(r["date"])}</time></p>'
            f'<p>{e(r["changes"])}</p><ul class="dl-links">{links}</ul>'
            f'<p><a class="btn btn-quiet" href="{guide}">Read the guide for this release</a></p></li>'
        )
    inner = (
        '<main id="main" class="prose"><h1>All releases</h1>'
        "<p>Butler (the command line) and Alfred (the desktop window) have their own version numbers, "
        "so a release here is a pair. Each release has its own guide, kept as it was when that release was published. "
        'Most people should use the <a href="index.html">latest guide</a> and the newest files. '
        "Check a download with the SHA-256 sums on its release page.</p>"
        f'<ol class="rels">{"".join(items)}</ol></main>'
    )
    extra = f'<link rel="canonical" href="{BASE_URL}docs/releases.html">'
    (OUT / "docs" / "releases.html").write_text(page_html("All releases · Butler guide", "../", extra, True, inner, latest), encoding="utf-8")


# ---- checks -------------------------------------------------------------------------------

ATTR = re.compile(r'\b(?:href|src)="([^"]*)"')
ID = re.compile(r'\bid="([^"]+)"')


def check_links() -> int:
    ids = {}
    pages = [q.resolve() for q in OUT.rglob("*.html")]
    for p in pages:
        ids[p] = set(ID.findall(p.read_text(encoding="utf-8")))
    n = 0
    for p in pages:
        for url in ATTR.findall(p.read_text(encoding="utf-8")):
            url = html.unescape(url)
            if not url or re.match(r"(?:[a-z][a-z0-9+.-]*:|//)", url, re.I):
                continue
            path, _, frag = url.partition("#")
            path = path.partition("?")[0]
            target = p if path == "" else (p.parent / path).resolve()
            if target.is_dir() or path.endswith("/"):
                target = target / "index.html"
            n += 1
            if not target.is_file():
                fail(f"{p.relative_to(OUT.resolve())}: broken link or image {url}")
            if frag and target.suffix == ".html" and frag not in ids.get(target, set()):
                fail(f"{p.relative_to(OUT.resolve())}: broken anchor {url}")
    return n


def check_landing(latest: dict) -> None:
    text = (SITE / "index.html").read_text(encoding="utf-8")
    want = f"Alfred {latest['alfred']} and Butler {latest['butler']} for Windows x64"
    if want not in text:
        fail(f"site/index.html does not say '{want}': the landing page and releases.json disagree")


# ---- main ---------------------------------------------------------------------------------

def main() -> None:
    data = load_releases()
    rels = data["releases"]
    latest = rels[0]
    winget = data.get("winget") is True
    pages = {}
    for r in rels:
        pages[r["slug"]] = {name for md, name, _ in DOCS if (RELEASES / r["slug"] / "guide" / md).is_file()}
        for md, name, _ in DOCS:
            if name not in pages[r["slug"]]:
                fail(f"page {md} is missing from release {r['slug']}")
    check_landing(latest)

    OUT.mkdir(exist_ok=True)
    for child in OUT.iterdir():  # clear the contents, not the folder: a shell may hold it open
        shutil.rmtree(child) if child.is_dir() else child.unlink()
    (OUT / "docs").mkdir()
    for f in ("index.html", "style.css", "favicon.png", "apple-touch-icon.png", "app.js", "reviews.json"):
        shutil.copy(SITE / f, OUT / f)
    shutil.copytree(SITE / "fonts", OUT / "fonts")
    shutil.copytree(SITE / "updates", OUT / "updates")  # update manifests read by butler update and Alfred

    render_release(latest, latest, rels, pages, winget, OUT / "docs", "")  # the stable address
    for r in rels:
        render_release(r, latest, rels, pages, winget, OUT / "docs" / r["slug"], r["slug"])
    render_releases_page(rels, latest)
    n = check_links()
    print("built", sum(1 for _ in OUT.rglob("*") if _.is_file()), "files in", OUT, f"({n} local links checked)")


if __name__ == "__main__":
    main()
