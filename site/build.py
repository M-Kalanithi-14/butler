"""Build the Butler site into site/dist: the landing page, the versioned guide and the JSON schemas.
Run from the repository root: python site/build.py   (needs: pip install markdown)

The guide is built only from docs/releases/<slug>/ (frozen at each release, see docs/RELEASING.md).
/docs/ is the newest release; /docs/<slug>/ is every release, the newest included.
The build stops with an error when a page or image is missing, a link or anchor is broken,
releases.json disagrees with site/updates/*.json, warnings.json names an unknown version or lacks a field, a marker below is wrong, or text from the
working-tree docs/guide would be used.

Markdown extensions for the guide. All of them are plain Markdown or HTML comments, so GitHub shows
the source readably. A marker sits on a line of its own, with a blank line before and after it.
Markers inside a fenced code block are ignored. An unknown or unclosed marker stops the build with
file:line.

  > **Tip:** text          a green box with a lamp icon and the word "Tip"
  > **Note:** text         a blue box with an info icon and the word "Note"
  > **Careful:** text      a red box with a warning icon and the word "Careful"
                           (more paragraphs in the same quote stay in the box)

  <!-- steps -->           the ordered list right below becomes numbered step cards
  1. First thing.
  2. Second thing.         (indent code blocks by 4 spaces to keep them inside a step)

  <!-- tabs -->            tabs. Each part starts with a "tab" marker; the label is the tab name.
  <!-- tab: Alfred -->     The chosen tab is remembered for every page. Without JavaScript all
  ...text for Alfred...    parts show, each under its label.
  <!-- tab: Butler -->
  ...text for Butler...
  <!-- /tabs -->

  ![Caption text](../img/shot.png)       an image alone in its paragraph becomes a framed figure; the
  ![Alt text](../img/shot.png "Caption") title (or else the alt text) is the caption; click to enlarge
                                         With img/shot.dark.png next to img/shot.png, the page theme picks the file
                                         (same size; the build stops if the sizes differ or shot.png is missing).

  <!-- on-dark-page: ../img/other.png | Caption on a dark page -->
  ![Caption](../img/shot.png)            the next figure shows other.png with that caption on a dark page. GitHub
                                         ignores the comment and shows shot.png. Used for "the two other themes".

  ```console               a command block: label "What you type" and a Copy button
  ```text                  an output block: label "What you see", no Copy button
"""
import datetime
import difflib
import html
import json
import re
import shutil
import struct
import sys
from pathlib import Path

import markdown

sys.dont_write_bytecode = True  # no __pycache__ in site/ when this file is imported by a test

ROOT = Path(__file__).resolve().parent.parent
SITE = ROOT / "site"
OUT = SITE / "dist"
RELEASES = ROOT / "docs" / "releases"
BASE_URL = "https://m-kalanithi-14.github.io/butler/"
GH = "https://github.com/M-Kalanithi-14/butler"

# Guide pages in reading order, by group: (output name, sidebar title, source names; the first one found is used).
# A page that a release does not have is left out of that release. Pages for later releases are listed already.
GROUPS = [
    ("Start", [
        ("index.html", "Start here", ("index.md",)),
        ("what-is-version-control.html", "What is version control?", ("what-is-version-control.md",)),
        ("install.html", "Install", ("install.md",)),
        ("words.html", "Words used in this guide", ("words.md",)),
    ]),
    ("Alfred", [
        ("alfred-first-steps.html", "First steps with Alfred", ("alfred-first-steps.md",)),
        ("alfred.html", "Alfred, screen by screen", ("alfred.md",)),
    ]),
    ("Butler", [
        ("terminal.html", "Using the terminal", ("terminal.md",)),
        ("butler-first-steps.html", "First steps with Butler", ("butler-first-steps.md", "first-steps.md")),
        ("commands.html", "Every command", ("commands.md",)),
    ]),
    ("Help", [
        ("how-do-i.html", "How do I...?", ("how-do-i.md",)),
        ("problems.html", "Fixing problems", ("problems.md",)),
    ]),
]
DEV_GROUP = "For developers"  # the JSON schemas of the release, closed by default
LEGACY = {"first-steps.html": "butler-first-steps.html"}  # old addresses: a small redirect page is written
LINKMAP = {src: out for _, items in GROUPS for out, _, srcs in items for src in srcs}
PAGE_TITLE = {out: t for _, items in GROUPS for out, t, _ in items}
THEME_BUTTON = (
    '<button class="theme" type="button" aria-label="Dark mode" aria-pressed="false" data-theme-toggle>'
    '<svg class="i-moon" viewBox="0 0 24 24" aria-hidden="true"><path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z"/></svg>'
    '<svg class="i-sun" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/></svg>'
    "</button>"
)
GH_LINK = "<a class=\"gh\" href=\"https://github.com/M-Kalanithi-14/butler\" aria-label=\"Source on GitHub\" title=\"Source on GitHub\"><svg viewBox=\"0 0 16 16\" aria-hidden=\"true\" focusable=\"false\"><path d=\"M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0016 8c0-4.42-3.58-8-8-8z\"/></svg></a>"
STAR_LINK = "<a class=\"star\" href=\"https://github.com/M-Kalanithi-14/butler\" aria-label=\"Star on GitHub\" title=\"Star Butler on GitHub\"><svg viewBox=\"0 0 24 24\" aria-hidden=\"true\" focusable=\"false\"><path d=\"M12 2.5l2.94 5.96 6.56.95-4.75 4.63 1.12 6.54L12 17.4l-5.87 3.18 1.12-6.54-4.75-4.63 6.56-.95z\"/></svg>Star</a>"

# Runs before first paint so the page never flashes the wrong theme.
THEME_SCRIPT = (
    "<script>(function(){var t=null;try{t=localStorage.getItem('theme')}catch(e){}"
    "if(t!=='light'&&t!=='dark'){t=matchMedia('(prefers-color-scheme: dark)').matches?'dark':'light'}"
    "document.documentElement.setAttribute('data-theme',t);document.documentElement.classList.add('js')})();</script>"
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
<link rel="preload" href="__UP__fonts/instrument-sans-latin-400-normal.woff2" as="font" type="font/woff2" crossorigin>
<link rel="preload" href="__UP__fonts/instrument-sans-latin-600-normal.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="__UP__style.css">
<link rel="stylesheet" href="__UP__guide.css">
</head>
<body class="g">
<a class="skip" href="#main">Skip to content</a>
<header class="gbar"><div class="gbar-in">
<button class="gmenu-btn" type="button" aria-expanded="false" aria-controls="guide-nav" data-guide-menu><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h16M4 12h16M4 17h16"/></svg><span>Guide menu</span></button>
<a class="brand" href="__UP__"><img src="__UP__favicon.png" width="24" height="24" alt="">Butler<span class="brand-g">Guide</span></a>
<nav class="gtop-links" aria-label="Main"><a href="__UP__">Home</a><a href="__UP__docs/" aria-current="page">Guide</a><a href="__UP__docs/releases.html">All releases</a><a href="__UP__#feedback">Ask us</a></nav>
<div class="gbar-tools">
<button class="gsearch-btn" type="button" aria-haspopup="dialog" data-search-open aria-label="Search the guide"><svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="6.5"/><path d="M20 20l-4.2-4.2"/></svg><span class="gsearch-t">Search</span><kbd aria-hidden="true">/</kbd></button>
__GH____THEME_BUTTON__
</div>
</div></header>
"""
FOOT = """<footer><div class="wrap"><span>Butler __B__ and Alfred __A__ · MIT OR Apache-2.0 · &copy; 2026 MK</span><nav aria-label="Footer"><a href="__UP__">Home</a><a href="__UP__docs/">Guide</a><a href="__UP__docs/releases.html">All releases</a><a href="https://github.com/M-Kalanithi-14/butler/issues">Issues</a>__GH____STAR__</nav></div></footer>
<div class="sr" id="glive" role="status" aria-live="polite"></div>
<script src="__UP__app.js" defer></script>
<script src="__UP__guide.js" defer></script>
</body></html>
"""
SEARCH_DIALOG = (
    '<dialog id="gsearch" class="gsearch" aria-label="Search the guide" data-index="{index}">'
    '<div class="gs-top"><svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="6.5"/><path d="M20 20l-4.2-4.2"/></svg>'
    '<input id="gs-q" type="search" role="combobox" aria-expanded="false" aria-controls="gs-list" aria-autocomplete="list" '
    'autocomplete="off" spellcheck="false" placeholder="Search this guide" aria-label="Search this guide">'
    '<button class="gs-x" type="button" data-search-close aria-label="Close search">Esc</button></div>'
    '<p class="gs-msg" id="gs-msg" role="status">Type a word or two, such as commit or restore.</p>'
    '<ul id="gs-list" role="listbox" aria-label="Search results"></ul></dialog>'
)
ICONS = {
    "tip": '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M9 18h6M10 21h4M12 3a6 6 0 0 0-3.5 10.9c.6.5 1 1.2 1 2.1h5c0-.9.4-1.6 1-2.1A6 6 0 0 0 12 3z"/></svg>',
    "note": '<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="9"/><path d="M12 11v6M12 7.5v.01"/></svg>',
    "careful": '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3.5l9.5 16.5h-19zM12 10v4.5M12 17.2v.01"/></svg>',
}
COPY_ICON = '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v7.5a2 2 0 0 0 2 2h2.5"/></svg>'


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

def check_archived(archived, rels: list) -> None:
    """`archived` lists tags of replaced releases. They get no link on the site. Only known tags, once each, never a tag of the newest release."""
    if not isinstance(archived, list) or not all(isinstance(t, str) for t in archived):
        fail("releases.json: 'archived' must be a list of tags")
    known = {t for r in rels for t in r["tags"].values()}
    newest = set(rels[0]["tags"].values())
    if len(set(archived)) != len(archived):
        fail("releases.json: a tag is archived twice")
    for t in archived:
        if t not in known:
            fail(f"releases.json: archived tag {t} is not a tag of any release")
        if t in newest:
            fail(f"releases.json: archived tag {t} belongs to the newest release")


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
    check_archived(data.get("archived", []), rels)
    # The newest release must be what the update manifests offer, or the guide and the downloads disagree.
    for name, key in (("butler", "butler"), ("alfred", "alfred")):
        v = json.loads((SITE / "updates" / f"{name}.json").read_text(encoding="utf-8"))["version"]
        if v != latest[0][key]:
            fail(f"releases.json says {name} {latest[0][key]} is the latest, but site/updates/{name}.json says {v}")
    return data

PRODUCTS = ("butler", "alfred")
WARN_TEXT = ("id", "title", "what", "not_affected", "planned")
HAND_WRITTEN = ("alfred.html", "timeline-version")  # the frozen guides of 1.0.0 to 1.2.0 already carry this one on that page


def vkey(v: str) -> tuple:
    return tuple(int(x) for x in v.split("."))


def check_warnings(data, known: dict) -> list:
    """Stop the build, with the warning id, when warnings.json has a wrong type, a missing field or an unknown version."""
    ws = data.get("warnings") if isinstance(data, dict) else None
    if not isinstance(ws, list) or not ws:
        fail("warnings.json: 'warnings' must be a list with at least one warning")
    ids = set()
    for w in ws:
        if not isinstance(w, dict):
            fail("warnings.json: every warning must be an object")
        where = f"warnings.json: warning {w.get('id')!r}"
        extra = set(w) - set(WARN_TEXT) - {"fix", "affected", "fixed_in"}
        if extra:
            fail(f"{where} has an unknown field {sorted(extra)[0]!r}")
        for k in WARN_TEXT:
            if not isinstance(w.get(k), str) or (k != "planned" and not w[k].strip()):
                fail(f"{where} needs text in '{k}'")
        if not re.fullmatch(r"[a-z0-9-]+", w["id"]) or w["id"] in ids:
            fail(f"{where}: the id must be lower-case letters, digits and dashes, and used once")
        ids.add(w["id"])
        fix = w.get("fix")
        if not isinstance(fix, list) or not fix or not all(isinstance(x, str) and x.strip() for x in fix):
            fail(f"{where} needs 'fix': a list of steps, each one text")
        for k in ("affected", "fixed_in"):
            if not isinstance(w.get(k), dict) or set(w[k]) != set(PRODUCTS):
                fail(f"{where} needs '{k}' with the keys butler and alfred")
        for p in PRODUCTS:
            vs, fx = w["affected"][p], w["fixed_in"][p]
            if not isinstance(vs, list) or not all(isinstance(v, str) for v in vs):
                fail(f"{where}: affected.{p} must be a list of version texts")
            for v in vs + ([fx] if isinstance(fx, str) else []):
                if v not in known[p]:
                    fail(f"{where}: {p} version {v} is not in releases.json")
            if fx is not None and not isinstance(fx, str):
                fail(f"{where}: fixed_in.{p} must be a version text or null")
            if fx is not None and (not vs or vkey(fx) <= max(map(vkey, vs))):
                fail(f"{where}: fixed_in.{p} {fx} must be newer than every affected {p} version")
        if not any(w["affected"][p] for p in PRODUCTS):
            fail(f"{where} affects no version")
    return ws


def load_warnings(data: dict) -> list:
    known = {p: {r[p] for r in data["releases"]} for p in PRODUCTS}
    return check_warnings(json.loads((RELEASES / "warnings.json").read_text(encoding="utf-8")), known)


def applies(rel: dict, w: dict) -> list:
    """The products of this release that the warning is about (empty: the release is not affected)."""
    return [p for p in PRODUCTS if rel[p] in w["affected"][p]]


def code(s: str) -> str:
    return re.sub(r"`([^`]+)`", r"<code>\1</code>", e(s))


def update_way(rel: dict, latest: dict, p: str, up: str) -> str:
    new = f"the newest {p.title()}, {latest[p]}"
    page = f'<a href="{up}#download">download page</a>'
    if p == "butler":
        how = "In a terminal, run <code>butler update</code>." if vkey(rel[p]) >= (1, 1, 0) else f"This Butler cannot update itself. Download the new file from the {page}."
    else:
        how = "Open Settings, then Updates, and choose Check now." if vkey(rel[p]) >= (1, 2, 0) else f"This Alfred cannot update itself. Download the new installer from the {page} and run it."
    return f"<p><strong>How to update:</strong> Update to {e(new)}. {how}</p>"


def warn_box(rel: dict, latest: dict, w: dict, up: str) -> str:
    prods = applies(rel, w)
    aff = ". ".join(f"{p.title()} {', '.join(w['affected'][p])}" for p in PRODUCTS if w["affected"][p])
    out = [
        f'<section class="old-note warn" aria-label="Warning: {e(w["title"])}"><p class="warn-t"><strong>Warning: {e(w["title"])}</strong></p>',
        f'<p>{code(w["what"])}</p><p><strong>Not affected:</strong> {code(w["not_affected"])}</p>',
        f"<p><strong>Affected versions:</strong> {e(aff)}.</p>",
    ]
    if any(w["fixed_in"][p] is None for p in prods):
        out.append("<p><strong>What to do for now:</strong></p><ol>" + "".join(f"<li>{code(x)}</li>" for x in w["fix"]) + "</ol>")
        if w["planned"]:
            out.append(f'<p>{e(w["planned"])}</p>')
    out += [update_way(rel, latest, p, up) for p in prods if w["fixed_in"][p] is not None]
    return "".join(out) + "</section>"


def warn_block(rel: dict, latest: dict, ws: list, up: str, skip: tuple = ()) -> str:
    boxes = [warn_box(rel, latest, w, up) for w in ws if applies(rel, w) and w["id"] not in skip]
    return f'<div class="warns">{"".join(boxes)}</div>' if boxes else ""


def landing_warnings(latest: dict, ws: list) -> str:
    """Warnings of the newest Butler and Alfred that have no repair yet, for the start page."""
    open_ws = [w for w in ws if any(w["fixed_in"][p] is None for p in applies(latest, w))]
    return warn_block(latest, latest, open_ws, "")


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


def is_archived(rel: dict, archived: list) -> bool:
    return any(t in archived for t in rel["tags"].values())


def retire_links(text: str, archived: list, up: str) -> str:
    """Replace each link to a release page or file of an archived tag by its words, then "Archived. Use the newest version." with a link."""
    if not archived:
        return text
    tags = "|".join(re.escape(t) for t in archived)
    pat = re.compile(rf'<a\b[^>]*?href="[^"]*?/releases/(?:tag|download)/(?:{tags})(?![\w.-])[^"]*"[^>]*>(.*?)</a>(\.?)', re.S)
    # the note goes in brackets right after the link; a full stop that ended the sentence stays before it
    return pat.sub(lambda m: f'{m.group(1)}{m.group(2)} <span class="archived-note">(Archived. <a href="{up}index.html#download">Use the newest version.</a>)</span>', text)


def release_links(rel: dict, archived: list, up: str) -> str:
    """Downloads and notes of a release as list items. Links of an archived tag are left out; one line says so instead."""
    dead = {p: rel["tags"][p] in archived for p in PRODUCTS}
    items = [(n, u) for n, u in downloads(rel) + release_notes(rel) if not any(re.search(rf"/(?:tag|download)/{re.escape(rel['tags'][p])}/", u + "/") and dead[p] for p in PRODUCTS)]
    out = "".join(f'<li><a href="{e(u)}">{e(n)}</a></li>' for n, u in items)
    names = [f"{p.title()} {rel[p]}" for p in PRODUCTS if dead[p]]
    if names:
        out += f'<li class="archived-note">{" and ".join(names)} {"is" if len(names) == 1 else "are"} archived. <a href="{up}index.html#download">Use the newest version.</a></li>'
    return out


def check_no_archived(archived: list) -> None:
    """The finished site must hold no link to a file or page of an archived tag."""
    if not archived:
        return
    left = re.compile(r"releases/(?:tag|download)/(?:%s)(?![\w.-])" % "|".join(re.escape(t) for t in archived))
    for f in OUT.rglob("*"):
        if f.is_file() and f.suffix in (".html", ".json", ".js", ".xml", ".txt") and left.search(f.read_text(encoding="utf-8", errors="ignore")):
            fail(f"{f.relative_to(OUT)}: still links to an archived release")


def check_readme(archived: list, text: str = "") -> None:
    """README.md must not link an archived tag. During a release the new entry comes first and README.md follows, so the newest tag is not demanded."""
    for t in sorted(set(re.findall(r"/releases/(?:tag|download)/([^/\s)\"]+)", text or (ROOT / "README.md").read_text(encoding="utf-8")))):
        if t in archived:
            fail(f"README.md links to the archived tag {t}: update the Install part to the newest files")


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
        f'<div class="pop"><ul>{"".join(items)}</ul><p class="all"><a href="{allr}">All releases, with downloads</a></p></div></details>'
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
        f'<span class="v">to {e(label(latest))}</span></summary><div class="pop"><ul>'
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
        "</ul></div></details>"
    )


def old_note(rel: dict, latest: dict, page: str, here: str) -> str:
    return (
        '<p class="old-note" role="note"><strong>You are reading the guide for '
        f"{e(label(rel))}.</strong> It describes how things worked in that release. "
        f'<a href="{url_to(latest, latest, page, here)}">Read this page in the latest guide, for {e(label(latest))}</a>.</p>'
    )


def sidebar(rel: dict, plan: list, page: str, up: str) -> str:
    out = ['<nav class="gnav" id="guide-nav" aria-label="Guide pages"><button class="gnav-x" type="button" data-guide-menu aria-label="Close guide menu"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18"/></svg></button>']
    for group, items in plan:
        out.append(f'<p class="gnav-h">{e(group)}</p><ul>')
        for name, title, _ in items:
            cur = ' aria-current="page"' if name == page else ""
            out.append(f'<li><a href="{name}"{cur}>{e(title)}</a></li>')
        out.append("</ul>")
    schemas = sorted(p.name for p in (RELEASES / rel["slug"] / "schemas").glob("*.json"))
    if schemas:
        out.append(
            f'<details class="gnav-dev"><summary>{e(DEV_GROUP)}</summary><ul>'
            + "".join(f'<li><a href="schemas/{e(n)}">{e(n)}</a></li>' for n in schemas)
            + "</ul></details>"
        )
    out.append(
        '<p class="gnav-h gnav-site-h">This site</p><ul class="gnav-site">'
        f'<li><a href="{up}">Home</a></li><li><a href="{up}docs/releases.html">All releases</a></li><li><a href="{up}#feedback">Ask us</a></li></ul>'
    )
    out.append(f'<p class="side-ver">{e(label(rel))}</p></nav>')
    return "".join(out)


def rewrite_links(body: str, present: set) -> str:
    def fix(m: re.Match) -> str:
        target = m.group(1)
        base = target.split("/")[-1].split("#")[0]
        if base not in LINKMAP:
            fail(f"unmapped Markdown link in the guide: {target}")
        if LINKMAP[base] not in present:
            fail(f"a guide page links to {target}, which this release does not have")
        return f'href="{LINKMAP[base]}' + (f'#{target.split("#")[1]}"' if "#" in target else '"')

    body = re.sub(r'href="([^"]*\.md(?:#[^"]*)?)"', fix, body)
    body = re.sub(r"<blockquote>\s*<p><strong>Known problem", '<blockquote class="notice">\n<p><strong>Known problem', body)
    return body.replace('src="../img/', 'src="img/')


# ---- Markdown extensions (syntax: see the top of this file) ---------------------------------

MARKER = re.compile(r"^<!--\s*(steps|tabs|/tabs|tab:\s*(.*?)|on-dark-page:\s*(.*?))\s*-->$")
MARKER_WORDS = ("steps", "tabs", "tab", "/tabs", "/steps", "on-dark-page")
COMMENT = re.compile(r"^<!--\s*(/?[A-Za-z-]+):?")


def near_marker(s: str) -> bool:
    """True for a comment that is (or nearly is) one of our markers, such as <!-- tabss --> or <!-- STEPS -->."""
    m = COMMENT.match(s)
    if not m:
        return False
    w = m.group(1).lower()
    return w in MARKER_WORDS or bool(difflib.get_close_matches(w, MARKER_WORDS, n=1, cutoff=0.8))
FENCE = re.compile(r"^\s*(`{3,}|~{3,})")


def check_markers(text: str, name: str) -> None:
    """Stop with file:line when a steps/tabs marker is unknown, misplaced or not closed."""
    lines = text.splitlines()
    fence = None
    tabs_at = 0
    parts = 0
    seen: set = set()

    def bad(n: int, msg: str) -> None:
        fail(f"{name}:{n}: {msg}")

    for i, raw in enumerate(lines, 1):
        s = raw.strip()
        m = FENCE.match(raw)
        if m:
            fence = None if fence and m.group(1)[0] == fence else (fence or m.group(1)[0])
            continue
        if fence:
            continue
        mk = MARKER.match(s) if near_marker(s) else None
        if tabs_at and parts == 0 and s and not (mk and mk.group(1).startswith("tab:")):
            bad(i, "text between <!-- tabs --> and the first <!-- tab: ... --> marker")
        if not near_marker(s):
            continue
        if not mk:
            bad(i, f"unknown marker {s!r}")
        if (i > 1 and lines[i - 2].strip()) or (i < len(lines) and lines[i].strip()):
            bad(i, "a marker needs a blank line before and after it")
        kind = mk.group(1)
        if kind == "steps":
            nxt = next((x for x in lines[i:] if x.strip()), "")
            if not re.match(r"\s*\d+[.)]\s", nxt):
                bad(i, "<!-- steps --> must be followed by an ordered list (1. 2. 3.)")
        elif kind == "tabs":
            if tabs_at:
                bad(i, f"<!-- tabs --> inside the tabs opened on line {tabs_at}")
            tabs_at, parts, seen = i, 0, set()
        elif kind == "/tabs":
            if not tabs_at:
                bad(i, "<!-- /tabs --> without <!-- tabs -->")
            if parts == 0:
                bad(i, "tabs without any <!-- tab: ... --> part")
            tabs_at = 0
        elif kind.startswith("on-dark-page:"):
            if not re.fullmatch(r"\S+\.png \| \S.*", (mk.group(3) or "").strip()):
                bad(i, "write <!-- on-dark-page: ../img/file.png | Caption -->")
            nxt = next((x for x in lines[i:] if x.strip()), "")
            if not re.fullmatch(r"!\[[^\]]*\]\([^)]*\)", nxt.strip()):
                bad(i, "<!-- on-dark-page: ... --> must be followed by an image alone in its paragraph")
        else:
            lab = (mk.group(2) or "").strip()
            if not tabs_at:
                bad(i, "<!-- tab: ... --> outside <!-- tabs -->")
            if not lab or lab in seen:
                bad(i, "a tab needs its own, non-empty label")
            seen.add(lab)
            parts += 1
    if tabs_at:
        bad(tabs_at, "<!-- tabs --> is never closed with <!-- /tabs -->")
    if fence:
        bad(len(lines), "a code fence is never closed")


def png_size(path: Path):
    head = path.read_bytes()[:24] if path.is_file() else b""
    return struct.unpack(">II", head[16:24]) if head[:8] == b"\x89PNG\r\n\x1a\n" else None


def check_theme_pictures(imgdir: Path) -> None:
    """Every x.dark.png needs an x.png of the same size, so a theme swap changes only the colours."""
    for d in sorted(imgdir.glob("*.dark.png")):
        light = d.with_name(d.name[: -len(".dark.png")] + ".png")
        if png_size(d) is None or png_size(d) != png_size(light):
            fail(f"{d}: not a PNG, or {light.name} is missing or has another size")


def attr(tag: str, name: str) -> str:
    m = re.search(rf'\b{name}="([^"]*)"', tag)
    return m.group(1) if m else ""


FENCED_IN_LIST = re.compile(r"^( +)(`{3,}|~{3,})(\w*)[ \t]*\n(.*?)\n\1\2[ \t]*$", re.S | re.M)


def stash_fences(text: str):
    """Python-Markdown ignores code fences that are indented (inside a step or a list). Swap them for
    a token on a paragraph of its own; extend() puts the finished block back."""
    blocks = []

    def take(m: re.Match) -> str:
        ind = m.group(1)
        code = "\n".join(l[len(ind):] if l.startswith(ind) else l.lstrip() for l in m.group(4).split("\n"))
        blocks.append((m.group(3), code))
        return f"{ind}BTLRBLK{len(blocks) - 1}X"

    return FENCED_IN_LIST.sub(take, text), blocks


def extend(body: str, imgdir: Path, stash: list = ()) -> str:
    """Turn the Markdown extension markers and the plain Markdown shapes into the guide's HTML."""
    # steps: numbered cards
    body = re.sub(r"<!-- steps -->\s*<ol>", '<ol class="steps">', body)

    # tabs: all parts stay visible without JavaScript; guide.js adds the tab list and hides the others
    counter = [0]

    def tabs(m: re.Match) -> str:
        counter[0] += 1
        n = counter[0]
        pieces = re.split(r"<!-- tab: (.*?) -->", m.group(1))
        btns, panels = [], []
        for k, (lab, text) in enumerate(zip(pieces[1::2], pieces[2::2])):
            lab = lab.strip()
            pid = f"tabs{n}-{k}"
            sel = k == 0
            btns.append(
                f'<button type="button" role="tab" id="{pid}-tab" aria-controls="{pid}" aria-selected="{str(sel).lower()}" '
                f'tabindex="{0 if sel else -1}" data-label="{e(lab)}">{e(lab)}</button>'
            )
            panels.append(
                f'<div class="tabpanel{" sel" if sel else ""}" id="{pid}" role="tabpanel" aria-labelledby="{pid}-tab" tabindex="0" '
                f'data-anchors="{" ".join(re.findall(r'\bid="([^"]+)"', text))}">'
                f'<p class="tabhead">{e(lab)}</p>{text}</div>'
            )
        return f'<div class="tabs" data-tabs><div class="tablist" role="tablist">{"".join(btns)}</div>{"".join(panels)}</div>'

    body = re.sub(r"<!-- tabs -->(.*?)<!-- /tabs -->", tabs, body, flags=re.S)

    # Tip, Note, Careful. Quotes written one after the other with only a blank line between them
    # form one Markdown quote, so each box is cut at its own marker.
    def callout(word: str, text: str) -> str:
        return (
            f'<div class="callout {word.lower()}" role="note"><p class="callout-t">{ICONS[word.lower()]}<span>{word}</span></p>'
            f'<div class="callout-b"><p>{text}</div></div>'
        )

    def quote(m: re.Match) -> str:
        chunks = re.split(r"(?=<p><strong>(?:Tip|Note|Careful):</strong>)", m.group(1))
        out = []
        for c in chunks:
            k = re.match(r"<p><strong>(Tip|Note|Careful):</strong>\s*(.*)", c, flags=re.S)
            if k:
                out.append(callout(k.group(1), k.group(2).rstrip()))
            elif c.strip():
                out.append(f"<blockquote>{c}</blockquote>")
        return "".join(out)

    body = re.sub(r"<blockquote>(\s*<p><strong>(?:Tip|Note|Careful):</strong>.*?)</blockquote>", quote, body, flags=re.S)

    # an image alone in its paragraph: a framed figure that opens larger.
    # With a dark file (x.dark.png), or an on-dark-page marker, the figure holds two links; the page theme shows one (guide.css).
    def figure(m: re.Match) -> str:
        other, other_cap, tag = m.group(1), m.group(2), m.group(3)
        src, alt, title = attr(tag, "src"), attr(tag, "alt"), attr(tag, "title")
        cap = title or alt
        size = png_size(imgdir / Path(src).name) if src.startswith("img/") else None
        dims = f' width="{size[0]}" height="{size[1]}"' if size else ""
        shown_alt = alt if title else ""  # the caption already says it; do not read it twice
        dark, dark_cap = None, cap
        if other:
            dark, dark_cap = other.strip().replace("../img/", "img/"), html.escape(other_cap.strip())
        elif src.endswith(".png") and (imgdir / (Path(src).stem + ".dark.png")).is_file():
            dark = src[:-4] + ".dark.png"

        def link(href: str, c: str, a: str, cls: str = "") -> str:
            name = f' aria-label="Enlarge: {c}"' if c else ""
            return (f'<a class="shot-link{cls}" href="{href}"{name}>'
                    f'<img src="{href}" alt="{a}"{dims} loading="lazy" decoding="async"></a>')

        if not dark:
            capt = f"<figcaption>{cap}</figcaption>" if cap else ""
            return f'<figure class="shot">{link(src, cap, shown_alt)}{capt}</figure>'
        dsize = png_size(imgdir / Path(dark).name)
        if size is None or dsize != size:
            fail(f"picture {dark} is missing or not the same size as {src} (a swap must not move the page)")
        dalt = dark_cap if title else ""
        if dark_cap == cap:
            capt = f"<figcaption>{cap}</figcaption>" if cap else ""
        else:
            capt = f'<figcaption><span class="tl">{cap}</span><span class="td">{dark_cap}</span></figcaption>'
        return f'<figure class="shot">{link(src, cap, shown_alt, " tl")}{link(dark, dark_cap, dalt, " td")}{capt}</figure>'

    body = re.sub(r"(?:<!-- on-dark-page: (\S+) \| (.*?) -->\s*)?<p>(<img [^>]*>)</p>", figure, body)

    # code blocks, inline code, tables
    def block_html(lang: str, code: str) -> str:
        code = html.escape(code, quote=False)
        pre = f'<pre tabindex="0"><code>{code}</code></pre>'
        if lang == "console":
            return (
                f'<div class="cmd"><div class="cmd-h"><span>What you type</span>'
                f'<button class="ccopy" type="button" aria-label="Copy these commands">{COPY_ICON}<span>Copy</span></button></div>{pre}</div>'
            )
        if lang == "text":
            return f'<div class="cmd out"><div class="cmd-h"><span>What you see</span></div>{pre}</div>'
        return pre

    def block(m: re.Match) -> str:
        return block_html(m.group(1), m.group(2))

    parts = re.split(r"(<pre>.*?</pre>)", body, flags=re.S)
    for k, seg in enumerate(parts):
        if k % 2:
            parts[k] = re.sub(r'<pre><code(?: class="language-(\w+)")?>(.*?)</code></pre>', block, seg, flags=re.S)
        else:
            seg = re.sub(r"<code>([^<]{1,40})</code>", r'<code class="nw">\1</code>', seg)
            parts[k] = seg.replace("<table>", '<div class="tablewrap" tabindex="0" role="region" aria-label="Table, scrolls sideways"><table>').replace("</table>", "</table></div>")
    return re.sub(r"<p>BTLRBLK(\d+)X</p>", lambda m: block_html(*stash[int(m.group(1))]), "".join(parts))


def flat_toc(tokens: list) -> list:
    out = []
    for t in tokens:
        if t["level"] in (2, 3):
            out.append((t["level"], t["id"], t["name"]))
        out += flat_toc(t.get("children", []))
    return out


def search_sections(raw: str, title: str) -> list:
    """Split a page into (heading, anchor, plain text) at its h2 and h3 headings, for the search index."""
    raw = re.sub(r"<!--.*?-->", "", raw, flags=re.S)
    raw = re.sub(r'<a class="headerlink".*?</a>', "", raw)
    raw = re.sub(r"<thead>.*?</thead>", "", raw, flags=re.S)  # column headings ("Option What it does") are noise in a snippet
    bits = re.split(r'(<h[23] id="[^"]*">.*?</h[23]>)', raw, flags=re.S)

    def plain(h: str) -> str:
        return re.sub(r"\s+", " ", html.unescape(re.sub(r"<[^>]+>", " ", h))).strip()

    out = [(title, "", plain(bits[0]))]
    for k in range(1, len(bits), 2):
        out.append((plain(bits[k]), re.search(r'id="([^"]*)"', bits[k]).group(1), plain(bits[k + 1])))
    return out


def prev_next(plan: list, page: str) -> str:
    flat = [(n, t) for _, items in plan for n, t, _ in items]
    i = [n for n, _ in flat].index(page)
    prev = f'<a class="pn-prev" rel="prev" href="{flat[i-1][0]}"><span>Previous</span>{e(flat[i-1][1])}</a>' if i else "<span></span>"
    nxt = f'<a class="pn-next" rel="next" href="{flat[i+1][0]}"><span>Next</span>{e(flat[i+1][1])}</a>' if i + 1 < len(flat) else "<span></span>"
    return f'<nav class="pn" aria-label="Previous and next page">{prev}{nxt}</nav>'


def toc_html(toc: list) -> tuple:
    if len(toc) < 2:
        return "", ""
    lis = "".join(f'<li class="l{lv}"><a href="#{e(i)}">{e(n)}</a></li>' for lv, i, n in toc)
    return (
        f'<aside class="gtoc" aria-label="On this page"><p class="gtoc-h">On this page</p><ul>{lis}</ul></aside>',
        f'<details class="gtoc-inline"><summary>On this page</summary><ul>{lis}</ul></details>',
    )


def page_html(title: str, up: str, extra: str, inner: str, latest: dict, index_url: str) -> str:
    head = HEAD.replace("{title}", e(title)).replace("__EXTRA__", extra)
    foot = FOOT.replace("__B__", latest["butler"]).replace("__A__", latest["alfred"])
    return fill(head, up) + inner + SEARCH_DIALOG.replace("{index}", index_url) + fill(foot, up)


def redirect_html(old: str, new: str, up: str) -> str:
    # the script keeps the #section; the meta refresh and the link serve those without JavaScript
    return (
        f'<!doctype html><html lang="en-GB"><head><meta charset="utf-8"><title>Moved</title>'
        f'<script>location.replace({json.dumps(new)}+location.hash)</script>'
        f'<meta http-equiv="refresh" content="0;url={new}"><link rel="canonical" href="{new}"><meta name="robots" content="noindex"></head>'
        f'<body><p>This page moved. <a href="{new}">Go to the new page</a>.</p></body></html>'
    )


def render_release(rel: dict, latest: dict, rels: list, pages: dict, plan: list, winget: bool, outdir: Path, here: str, ws: list) -> None:
    up = "../" if here == "" else "../../"
    outdir.mkdir(parents=True, exist_ok=True)
    check_theme_pictures(RELEASES / rel["slug"] / "img")
    shutil.copytree(RELEASES / rel["slug"] / "img", outdir / "img")
    shutil.copytree(RELEASES / rel["slug"] / "schemas", outdir / "schemas")
    md = markdown.Markdown(
        extensions=["tables", "fenced_code", "sane_lists", "toc"],
        extension_configs={"toc": {"permalink": "#", "permalink_title": "Link to this section"}},
    )
    present = pages[rel["slug"]]
    index = []
    for group, items in plan:
        for name, title, src in items:
            text = guide_source(rel, src)
            check_markers(text, f"docs/releases/{rel['slug']}/guide/{src}")
            md.reset()
            text, stash = stash_fences(text)
            raw = md.convert(text)
            toc = flat_toc(md.toc_tokens)
            raw = rewrite_links(raw, present)
            body = extend(raw, RELEASES / rel["slug"] / "img", stash)
            for sec in search_sections(raw, title):
                index.append([title, name, *sec])
            old = rel is not latest
            canon = BASE_URL + "docs/" + ("" if name == "index.html" else name)
            extra = f'<link rel="canonical" href="{canon}">' + ('\n<meta name="robots" content="noindex">' if old else "")
            top = chooser(rels, latest, rel, name, here, pages) + (old_note(rel, latest, name, here) if old else update_box(latest, winget, here))
            side, inline = toc_html(toc)
            body = body.replace("</h1>", f"</h1>{inline}", 1)
            skip = (HAND_WRITTEN[1],) if name == HAND_WRITTEN[0] and "opens the version just older than it" in raw else ()
            inner = (
                f'<div class="glayout">{sidebar(rel, plan, name, up)}'
                f'<main id="main" class="gmain"><div class="gtop docs-top">{top}</div>{warn_block(rel, latest, ws, up, skip)}'
                f'<article class="doc"><p class="eyebrow">{e(group)}</p>{body}</article>'
                f"{prev_next(plan, name)}{ASK}</main>{side}</div>"
            )
            suffix = f"{label(rel)} guide" if old else "Butler guide"
            (outdir / name).write_text(page_html(f"{title} · {suffix}", up, extra, inner, latest, "search.json"), encoding="utf-8")
    for old_name, new_name in LEGACY.items():
        if new_name in present:
            (outdir / old_name).write_text(redirect_html(old_name, new_name, up), encoding="utf-8")
    (outdir / "search.json").write_text(json.dumps({"version": label(rel), "entries": index}, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")


def render_releases_page(rels: list, latest: dict, plan: list, ws: list, archived: list) -> None:
    items = []
    for r in rels:
        links = release_links(r, archived, "../")
        tag = ' <span class="tag">latest</span>' if r is latest else (' <span class="tag">Archived</span>' if is_archived(r, archived) else "")
        guide = "index.html" if r is latest else f"{r['slug']}/index.html"
        items.append(
            f'<li class="rel"><h2>{e(label(r))}{tag}</h2>'
            f'<p class="meta"><time datetime="{r["date"]}">{long_date(r["date"])}</time></p>'
            f'<p>{e(r["changes"])}</p>{warn_block(r, latest, ws, "../")}<ul class="dl-links">{links}</ul>'
            f'<p><a class="btn btn-quiet" href="{guide}">Read the guide for this release</a></p></li>'
        )
    inner = (
        f'<div class="glayout">{sidebar(latest, plan, "", "../")}<main id="main" class="gmain"><article class="doc"><h1>All releases</h1>'
        "<p>Butler (the command line) and Alfred (the desktop window) have their own version numbers, "
        "so a release here is a pair. Each release has its own guide, kept as it was when that release was published. "
        'Most people should use the <a href="index.html">latest guide</a> and the newest files. '
        "Check a download with the SHA-256 sums on its release page.</p>"
        f'<ol class="rels">{"".join(items)}</ol></article>{ASK}</main></div>'
    )
    extra = f'<link rel="canonical" href="{BASE_URL}docs/releases.html">'
    (OUT / "docs" / "releases.html").write_text(page_html("All releases · Butler guide", "../", extra, inner, latest, "search.json"), encoding="utf-8")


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
    if "<!-- warnings -->" not in text:
        fail("site/index.html has no <!-- warnings --> marker in the download section")
    want = f"Alfred {latest['alfred']} and Butler {latest['butler']} for Windows x64"
    if want not in text:
        fail(f"site/index.html does not say '{want}': the landing page and releases.json disagree")


# ---- main ---------------------------------------------------------------------------------

def selftest() -> None:
    """The build checks itself: redirect keeps the hash, tab anchors are listed, near-miss markers stop the build."""
    assert "location.hash" in redirect_html("a.html", "b.html", "../"), "redirect page must copy the #section"
    page = extend(markdown.markdown("<!-- tabs -->\n\n<!-- tab: A -->\n\n## One\n\n<!-- tab: B -->\n\n## Two\n\n<!-- /tabs -->", extensions=["toc"]), Path("."))
    assert 'data-anchors="one"' in page and 'data-anchors="two"' in page, "tab panels must list their anchors"
    for bad in ("<!-- tabss -->", "<!-- STEPS -->", "<!-- step -->", "<!-- Tab: A -->", "<!-- /tab -->"):
        try:
            check_markers(f"# T\n\n{bad}\n\ntext\n", "selftest.md")
        except Fail:
            continue
        raise AssertionError(f"near-miss marker {bad} was accepted")
    known = {"butler": {"1.0.0", "1.1.0"}, "alfred": {"1.0.0", "1.1.0", "1.2.0"}}
    good = {"warnings": [{"id": "x", "title": "T", "what": "W", "not_affected": "N", "planned": "", "fix": ["S"],
                          "affected": {"butler": [], "alfred": ["1.0.0", "1.1.0"]}, "fixed_in": {"butler": None, "alfred": "1.2.0"}}]}
    ws = check_warnings(good, known)
    rel = lambda b, a: {"butler": b, "alfred": a}
    assert applies(rel("1.1.0", "1.1.0"), ws[0]) == ["alfred"] and not applies(rel("1.1.0", "1.2.0"), ws[0]), "only affected releases show a warning"
    assert warn_block(rel("1.1.0", "1.2.0"), rel("1.1.0", "1.2.0"), ws, "") == "", "a release that is not affected shows no warning"
    assert "Warning: T" in warn_block(rel("1.0.0", "1.0.0"), rel("1.1.0", "1.2.0"), ws, "") and "Check now" not in warn_block(rel("1.0.0", "1.0.0"), rel("1.1.0", "1.2.0"), ws, ""), "an old Alfred gets the download link"
    for mutate in (lambda w: w.pop("what"), lambda w: w.update(title=5), lambda w: w["affected"].update(alfred=["9.9.9"]),
                   lambda w: w["fixed_in"].update(alfred="1.1.0"), lambda w: w.update(fix=[]), lambda w: w["fixed_in"].update(butler="1.1.0"),
                   lambda w: w.update(extra=1)):
        bad = json.loads(json.dumps(good))
        mutate(bad["warnings"][0])
        try:
            check_warnings(bad, known)
        except Fail:
            continue
        raise AssertionError("a wrong warnings.json was accepted")
    t = Path(".")
    one = markdown.markdown("<!-- on-dark-page: ../img/b.png | Dark caption -->\n\n![Light caption](../img/a.png)", extensions=["toc"]).replace('src="../img/', 'src="img/')
    try:
        extend(one, t)
        raise AssertionError("a swap picture that does not exist was accepted")
    except Fail:
        pass
    import tempfile
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        head = b"\x89PNG\r\n\x1a\n" + b"\0" * 8
        for n, w in (("a.png", 5), ("b.png", 5), ("c.png", 5), ("c.dark.png", 6)):
            (d / n).write_bytes(head + struct.pack(">II", w, 3))
        out = extend(one, d)
        assert 'class="shot-link tl" href="img/a.png"' in out and 'class="shot-link td" href="img/b.png"' in out, "a dark-page picture must sit next to the light one"
        assert '<span class="tl">Light caption</span><span class="td">Dark caption</span>' in out, "captions follow the picture"
        (d / "a.dark.png").write_bytes(head + struct.pack(">II", 5, 3))
        assert 'href="img/a.dark.png"' in extend('<p><img alt="A" src="img/a.png"></p>', d), "x.dark.png is found by name"
        assert 'dark' not in extend('<p><img alt="A" src="img/b.png"></p>', d), "a picture without a dark file stays as it is"
        try:
            check_theme_pictures(d)
        except Fail:
            pass
        else:
            raise AssertionError("a dark picture of another size was accepted")
    for bad in ("<!-- on-dark-page: x.png -->\n\n![A](a.png)", "<!-- on-dark-page: x.png | C -->\n\ntext"):
        try:
            check_markers(f"# T\n\n{bad}\n", "selftest.md")
        except Fail:
            continue
        raise AssertionError("a wrong on-dark-page marker was accepted")
    two = [{"tags": {"butler": "v1.1.0", "alfred": "alfred-v1.2.2"}}, {"tags": {"butler": "v1.1.0", "alfred": "alfred-v1.2.1"}}]
    check_archived(["alfred-v1.2.1"], two)
    for wrong in (["v9.9.9"], ["alfred-v1.2.1", "alfred-v1.2.1"], ["v1.1.0"], ["alfred-v1.2.2"], "alfred-v1.2.1", [5]):
        try:
            check_archived(wrong, two)
        except Fail:
            continue
        raise AssertionError(f"archived {wrong} was accepted")
    link = '<a href="https://github.com/M-Kalanithi-14/butler/releases/tag/alfred-v1.2.1">Alfred 1.2.1</a> and <a href="https://github.com/M-Kalanithi-14/butler/releases/tag/v1.1.0">Butler 1.1.0</a>'
    out = retire_links(link, ["alfred-v1.2.1"], "../")
    assert "tag/alfred-v1.2.1" not in out and "Alfred 1.2.1 <span" in out and "(Archived. <a" in out and 'href="../index.html#download"' in out, "an archived link keeps its words and points to the newest downloads"
    assert "tag/v1.1.0" in out, "a link of the newest release (mixed entry) stays"
    one = {"butler": "1.1.0", "alfred": "1.2.1", "tags": {"butler": "v1.1.0", "alfred": "alfred-v1.2.1"}}
    got = release_links(one, ["alfred-v1.2.1"], "../")
    assert "Alfred 1.2.1 is archived. <a" in got and "alfred-v1.2.1" not in got and "Alfred_1.2.1" not in got, "archived downloads and notes are left out for one line"
    assert "butler-1.1.0-windows-x64.exe" in got and "Release notes (v1.1.0)" in got, "a mixed entry keeps the links that work"
    both = {"butler": "1.0.0", "alfred": "1.0.0", "tags": {"butler": "v1.0.0", "alfred": "v1.0.0"}}
    got = release_links(both, ["v1.0.0"], "../")
    assert got.count("<li") == 1 and "Butler 1.0.0 and Alfred 1.0.0 are archived." in got, "two archived products give one line"
    assert release_links(one, [], "../").count("<li") == 5, "nothing archived: all links"
    old = "[x](https://github.com/M-Kalanithi-14/butler/releases/download/v1.1.0/a.exe)"
    check_readme([], old)  # a new release is listed first, README.md still names the replaced tag: no stop
    try:
        check_readme(["v1.1.0"], old)
    except Fail:
        pass
    else:
        raise AssertionError("README.md with an archived tag was accepted")
    end = retire_links('<a href="x/releases/tag/v1.0.0">the page</a>. The files', ["v1.0.0"], "")
    assert end.startswith("the page. <span") and end.endswith("</span> The files"), "the full stop stays before the note"
    longer = '<a href="x/releases/tag/v1.0.01">a</a>'
    assert retire_links(longer, ["v1.0.0"], "") == longer, "a tag that only starts like an archived one stays"
    check_markers("# T\n\n<!-- table of options -->\n\ntext\n", "selftest.md")  # an ordinary comment stays allowed


def main() -> None:
    selftest()
    data = load_releases()
    rels = data["releases"]
    latest = rels[0]
    ws = load_warnings(data)
    archived = data.get("archived", [])
    winget = data.get("winget") is True
    pages, plans = {}, {}
    for r in rels:
        gdir = RELEASES / r["slug"] / "guide"
        known = {s for g in GROUPS for _, _, srcs in g[1] for s in srcs}
        for p in sorted(gdir.glob("*.md")):
            if p.name not in known:
                fail(f"docs/releases/{r['slug']}/guide/{p.name} is not in the page list GROUPS in build.py")
        plans[r["slug"]] = [
            (g, [(o, t, next(s for s in srcs if (gdir / s).is_file())) for o, t, srcs in items if any((gdir / s).is_file() for s in srcs)])
            for g, items in GROUPS
        ]
        plans[r["slug"]] = [(g, it) for g, it in plans[r["slug"]] if it]
        pages[r["slug"]] = {o for _, it in plans[r["slug"]] for o, _, _ in it}
        if "index.html" not in pages[r["slug"]]:
            fail(f"page index.md is missing from release {r['slug']}")
    check_landing(latest)

    OUT.mkdir(exist_ok=True)
    for child in OUT.iterdir():  # clear the contents, not the folder: a shell may hold it open
        shutil.rmtree(child) if child.is_dir() else child.unlink()
    (OUT / "docs").mkdir()
    (OUT / "index.html").write_text((SITE / "index.html").read_text(encoding="utf-8").replace("<!-- warnings -->", landing_warnings(latest, ws)), encoding="utf-8")
    for f in ("style.css", "guide.css", "favicon.png", "apple-touch-icon.png", "app.js", "guide.js", "reviews.json"):
        shutil.copy(SITE / f, OUT / f)
    shutil.copytree(SITE / "fonts", OUT / "fonts")
    shutil.copytree(SITE / "updates", OUT / "updates")  # update manifests read by butler update and Alfred

    render_release(latest, latest, rels, pages, plans[latest["slug"]], winget, OUT / "docs", "", ws)  # the stable address
    for r in rels:
        render_release(r, latest, rels, pages, plans[r["slug"]], winget, OUT / "docs" / r["slug"], r["slug"], ws)
    render_releases_page(rels, latest, plans[latest["slug"]], ws, archived)
    for f in OUT.rglob("*.html"):  # frozen guides are not edited: their links to archived files change here
        up = "../" * len(f.relative_to(OUT).parts[:-1])
        t = f.read_text(encoding="utf-8")
        if (r := retire_links(t, archived, up)) != t:
            f.write_text(r, encoding="utf-8")
    check_no_archived(archived)
    check_readme(archived)
    n = check_links()
    print("built", sum(1 for _ in OUT.rglob("*") if _.is_file()), "files in", OUT, f"({n} local links checked)")


if __name__ == "__main__":
    main()
