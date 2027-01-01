"""Build the Butler site into site/dist: the landing page, the versioned guide and the JSON schemas.
Run from the repository root: python site/build.py   (needs: pip install markdown)

The guide is built only from docs/releases/<slug>/ (frozen at each release).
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
                                         ignores the comment and shows shot.png. Theme examples show both figures.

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
        ("install.html", "Install and update", ("install.md",)),
        ("words.html", "Words explained", ("words.md",)),
        ("whats-new.html", "What is new", ("whats-new.md",)),
    ]),
    ("Alfred", [
        ("alfred-first-steps.html", "Alfred: your first ten minutes", ("alfred-first-steps.md",)),
        ("alfred.html", "Alfred, screen by screen", ("alfred.md",)),
    ]),
    ("Butler", [
        ("terminal.html", "The terminal in five minutes", ("terminal.md",)),
        ("butler-first-steps.html", "Butler: your first ten minutes", ("butler-first-steps.md", "first-steps.md")),
        ("commands.html", "Every command", ("commands.md",)),
    ]),
    ("Help", [
        ("how-do-i.html", "How do I...?", ("how-do-i.md",)),
        ("problems.html", "When something goes wrong", ("problems.md",)),
    ]),
]
DEV_GROUP = "For developers"  # one generated page, "JSON output": the schema files of the release in text boxes (json_output)
LEGACY = {"first-steps.html": "butler-first-steps.html"}  # old addresses: a small redirect page is written
LINKMAP = {src: out for _, items in GROUPS for out, _, srcs in items for src in srcs}
PAGE_TITLE = {out: t for _, items in GROUPS for out, t, _ in items}
THEME_BUTTON = (
    '<button class="theme" type="button" aria-label="Theme: System" title="Theme: System" data-theme-toggle>'
    '<svg class="i-sys" viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/></svg>'
    '<svg class="i-moon" viewBox="0 0 24 24" aria-hidden="true"><path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z"/></svg>'
    '<svg class="i-sun" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/></svg>'
    "</button>"
)
GH_LINK = "<a class=\"gh\" href=\"https://github.com/M-Kalanithi-14/butler\" aria-label=\"Source on GitHub\" title=\"Source on GitHub\"><svg viewBox=\"0 0 16 16\" aria-hidden=\"true\" focusable=\"false\"><path d=\"M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0016 8c0-4.42-3.58-8-8-8z\"/></svg></a>"
STAR_LINK = "<a class=\"star\" href=\"https://github.com/M-Kalanithi-14/butler\" aria-label=\"Star on GitHub\" title=\"Star Butler on GitHub\"><svg viewBox=\"0 0 24 24\" aria-hidden=\"true\" focusable=\"false\"><path d=\"M12 2.5l2.94 5.96 6.56.95-4.75 4.63 1.12 6.54L12 17.4l-5.87 3.18 1.12-6.54-4.75-4.63 6.56-.95z\"/></svg>Star</a>"

# Runs before first paint so the page never flashes the wrong theme.
THEME_SCRIPT = (
    "<script>(function(){var t=null;try{t=localStorage.getItem('theme')}catch(e){}"
    "if(t!=='light'&&t!=='dark'&&t!=='black')t='system';"
    "document.documentElement.setAttribute('data-mode',t);"
    "if(t==='system'){t=matchMedia('(prefers-color-scheme: dark)').matches?'dark':'light'}"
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
<a class="brand" href="__UP__"><picture>
<source media="(prefers-color-scheme: dark)" srcset="__UP__favicon-dark.png">
<img src="__UP__favicon.png" width="24" height="24" alt="">
</picture>Butler<span class="brand-g">Guide</span></a>
<nav class="gtop-links" aria-label="Main"><a href="__UP__">Home</a><a href="__UP__docs/" aria-current="page">Guide</a><a href="__UP__docs/releases.html">All releases</a><a href="__UP__#feedback">Ask us</a></nav>
<div class="gbar-tools">
<button class="gsearch-btn" type="button" aria-haspopup="dialog" data-search-open aria-label="Search the guide"><svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="6.5"/><path d="M20 20l-4.2-4.2"/></svg><span class="gsearch-t">Search</span><kbd aria-hidden="true">/</kbd></button>
__GH____THEME_BUTTON__
</div>
</div></header>
"""
FOOT = """<footer><div class="wrap"><span>Butler __B__ and Alfred __A__ · MIT OR Apache-2.0 · &copy; 2026 MK</span>__NOTICES__<nav aria-label="Footer"><a href="__UP__">Home</a><a href="__UP__docs/">Guide</a><a href="__UP__file-types/">File types</a><a href="__UP__docs/releases.html">All releases</a><a href="https://github.com/M-Kalanithi-14/butler/issues">Issues</a>__GH____STAR__</nav></div></footer>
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
    # A repair may be in the source tree before its release is published.
    import tomllib
    known['butler'].add(tomllib.loads((ROOT / 'Cargo.toml').read_text('utf-8'))['workspace']['package']['version'])
    known['alfred'].add(json.loads((ROOT / 'crates/butler-gui/src-tauri/tauri.conf.json').read_bytes())['version'])
    return check_warnings(json.loads((RELEASES / "warnings.json").read_text(encoding="utf-8")), known)


def applies(rel: dict, w: dict) -> list:
    """The products of this release that the warning is about (empty: the release is not affected)."""
    return [p for p in PRODUCTS if rel[p] in w["affected"][p]]


def code(s: str) -> str:
    return re.sub(r"`([^`]+)`", r"<code>\1</code>", e(s))


def update_way(rel: dict | None, latest: dict, p: str, up: str) -> str:
    new = f"the newest {p.title()}, {latest[p]}"
    page = f'<a href="{up}#download">download page</a>'
    if p == "butler":
        since = "1.1.0"
        auto = "In a terminal, run <code>butler update</code>."
        manual = f"Download the new file from the {page}."
    else:
        since = "1.2.0"
        auto = "Open Settings, then Updates, and choose Check now."
        manual = f"Download the new installer from the {page} and run it."
    if rel is None:
        how = f"From {p.title()} {since} onwards: {auto} For older versions: {manual}"
    else:
        how = auto if vkey(rel[p]) >= vkey(since) else f"This {p.title()} cannot update itself. {manual}"
    how += f" If Scoop installed it, run <code>scoop update</code>, then <code>scoop update {p}</code>."
    return f"<p><strong>How to update:</strong> Update to {e(new)}. {how}</p>"


def warn_box(rel: dict | None, latest: dict, w: dict, up: str) -> str:
    # All releases (rel=None): one card per id, with each applicable update route.
    prods = applies(rel, w) if rel else [p for p in PRODUCTS if w["affected"][p]]
    aff = ". ".join(f"{p.title()} {', '.join(w['affected'][p])}" for p in PRODUCTS if w["affected"][p])
    out = [
        f'<div class="old-note warn" data-warn-id="{e(w["id"])}"><details><summary class="warn-t">'
        '<svg class="warn-i" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M12 3.5 2.8 19.5h18.4z"/><path d="M12 10v4.5M12 17.2v.1"/></svg>'
        f'<strong>Warning: {e(w["title"])}</strong></summary><div class="warn-body">',
        f'<p>{code(w["what"])}</p><p><strong>Not affected:</strong> {code(w["not_affected"])}</p>',
        f"<p><strong>Affected versions:</strong> {e(aff)}.</p>",
    ]
    if any(w["fixed_in"][p] is None for p in prods):
        out.append("<p><strong>What to do for now:</strong></p><ol>" + "".join(f"<li>{code(x)}</li>" for x in w["fix"]) + "</ol>")
        if w["planned"]:
            out.append(f'<p>{e(w["planned"])}</p>')
    for p in prods:
        fixed = w['fixed_in'][p]
        if fixed is not None:
            out.append(f'<p>Repaired in {p.title()} {e(fixed)}.</p>')
            if vkey(latest[p]) >= vkey(fixed):
                out.append(update_way(rel, latest, p, up))
            else:
                out.append('<p>This version is not published yet. ' + code(w['fix'][0]) + '</p>')
    return "".join(out) + "</div></details></div>"


def warn_block(rel: dict | None, latest: dict, ws: list, up: str, skip: tuple = ()) -> str:
    boxes = [warn_box(rel, latest, w, up) for w in ws if (rel is None or applies(rel, w)) and w["id"] not in skip]
    dock = " data-warn-dock" if rel is not None else ""  # All releases stays inline.
    return f'<div class="warns"{dock}>{"".join(boxes)}</div>' if boxes else ""


def landing_warnings(latest: dict, ws: list) -> str:
    """Warnings of the newest Butler and Alfred that have no repair yet, for the start page."""
    open_ws = [w for w in ws if applies(latest, w)]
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
    # releases.json says "butler_setup": true from the first release that has the Butler setup; older ones never list it.
    setup = [("Butler installer", f"{d}/{tb}/Butler_{b}_x64-setup.exe")] if rel.get("butler_setup") else []
    return [
        ("Alfred installer", f"{d}/{ta}/Alfred_{a}_x64-setup.exe"),
        ("Alfred MSI", f"{d}/{ta}/Alfred_{a}_x64_en-US.msi"),
        *setup,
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


def copy_pieces(text: str) -> str:
    """A command as pieces that never break inside. Breaks are allowed only at a space and after a / of an address."""
    if " " not in text and "/" not in text:  # a checksum stays as it is
        return e(text)
    out = []
    for tok in re.split(r"( +)", text):
        if not tok:
            continue
        if tok.isspace():
            out.append(tok)
            continue
        pieces = [p for p in re.split(r"(?<=[^:/]/)", tok) if p]
        out.append("<wbr>".join(f'<span class="nb">{e(p)}</span>' for p in pieces))
    return "".join(out)


def copy_row(cid: str, text: str, what: str) -> str:
    return (
        f'<div class="hash"><code id="{cid}">{copy_pieces(text)}</code>'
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
    # The frozen guide used to alternate its light and dark examples. Update the search text too.
    body = body.replace("<p>The pictures above show Alfred in one theme. The two other themes look like this:</p>",
                        "<p>Here is how Alfred looks in all three themes:</p>")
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


def is_theme_demo(src: str, caption: str = "") -> bool:
    if Path(src).stem.lower() in ("light", "dark", "black", "oled"):
        return True
    # The first sentence must label the theme. Later sentences may explain how to switch.
    return re.match(
        r"(?:(?:Alfred\s+)?in\s+(?:the\s+)?)?"
        r"(?:(?:light|dark|black(?:\s+OLED)?|OLED)\s+(?:theme|mode)|OLED)"
        r"(?:$|\.(?:\s|$))", caption.strip(), re.I
    ) is not None


def check_theme_pictures(imgdir: Path, demo_only: dict | None = None) -> list:
    """Every x.dark.png needs an x.png of the same size, so a theme swap changes only the colours.
    Returns a list of pictures that have no dark partner."""
    warnings = []
    for d in sorted(imgdir.glob("*.dark.png")):
        light = d.with_name(d.name[: -len(".dark.png")] + ".png")
        if png_size(d) is None or png_size(d) != png_size(light):
            fail(f"{d}: not a PNG, or {light.name} is missing or has another size")
    # A picture used only to illustrate a specific theme does not need a partner.
    for p in sorted(imgdir.glob("*.png")):
        src = f"img/{p.name}"
        if p.name.endswith(".dark.png") or is_theme_demo(src) or (demo_only and demo_only.get(src)):
            continue
        if not p.with_suffix(".dark.png").is_file():
            warnings.append(src)
    return warnings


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


def extend(body: str, imgdir: Path, stash: list = (), demo_only: dict | None = None) -> str:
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
    # Theme demonstrations stay literal; ordinary pictures with x.dark.png swap with the page theme.
    def figure(m: re.Match) -> str:
        other, other_cap, tag = m.group(1), m.group(2), m.group(3)
        src, alt, title = attr(tag, "src"), attr(tag, "alt"), attr(tag, "title")
        cap = title or alt
        size = png_size(imgdir / Path(src).name) if src.startswith("img/") else None
        shown_alt = alt if title else ""  # the caption already says it; do not read it twice
        demo = is_theme_demo(src, cap)
        if other:
            other, other_cap = e(other.replace("../img/", "img/")), e(other_cap.strip())
            demo = demo or is_theme_demo(other, other_cap)
        if demo_only is not None:
            # settings.png can also appear as an ordinary screenshot elsewhere in the same guide.
            for path in (src, other):
                if path:
                    demo_only[path] = demo and demo_only.get(path, True)
        if not other and not demo and src.endswith(".png") and (imgdir / (Path(src).stem + ".dark.png")).is_file():
            other, other_cap = src[:-4] + ".dark.png", cap

        def link(href: str, c: str, a: str, dimensions, cls: str = "") -> str:
            name = f' aria-label="Enlarge: {c}"' if c else ""
            dims = f' width="{dimensions[0]}" height="{dimensions[1]}"' if dimensions else ""
            return (f'<a class="shot-link{cls}" href="{href}"{name}>'
                    f'<img src="{href}" alt="{a}"{dims} loading="lazy" decoding="async"></a>')

        def single(href: str, c: str, a: str, dimensions) -> str:
            capt = f"<figcaption>{c}</figcaption>" if c else ""
            return f'<figure class="shot">{link(href, c, a, dimensions)}{capt}</figure>'

        if not other:
            return single(src, cap, shown_alt, size)
        other_size = png_size(imgdir / Path(other).name)
        if size is None or other_size is None:
            fail(f"picture {src} or {other} is missing or not a PNG")
        if demo:
            return single(other, other_cap, "", other_size) + single(src, cap, shown_alt, size)
        if other_size != size:
            fail(f"picture {other} is not the same size as {src} (a swap must not move the page)")
        other_alt = other_cap if title else ""
        if other_cap == cap:
            capt = f"<figcaption>{cap}</figcaption>" if cap else ""
        else:
            capt = f'<figcaption><span class="tl">{cap}</span><span class="td">{other_cap}</span></figcaption>'
        return f'<figure class="shot">{link(src, cap, shown_alt, size, " tl")}{link(other, other_cap, other_alt, size, " td")}{capt}</figure>'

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
        f'<aside class="gtoc" aria-label="On this page"><p class="gtoc-h">On this page</p>'
        '<svg class="gtoc-track" aria-hidden="true" width="20" height="0">'
        '<clipPath id="gtoc-clip"><rect width="20"/></clipPath>'
        '<path class="gtoc-rail"/><path class="gtoc-active" clip-path="url(#gtoc-clip)"/>'
        f'</svg><ul>{lis}</ul></aside>',
        f'<details class="gtoc-inline"><summary>On this page</summary><ul>{lis}</ul></details>',
    )


def notice_links(latest: dict) -> str:
    notices = []
    for name, first in (("Butler", (1, 3, 0)), ("Alfred", (1, 4, 0))):
        product = name.lower()
        if tuple(map(int, latest[product].split("."))) >= first:
            tag = latest["tags"][product]
            url = f"https://github.com/M-Kalanithi-14/butler/releases/download/{tag}/{name}-THIRD-PARTY.txt"
            notices.append(f'<a href="{url}">{name} third-party licences</a>')
    return " ".join(notices)


def page_html(title: str, up: str, extra: str, inner: str, latest: dict, index_url: str) -> str:
    head = HEAD.replace("{title}", e(title)).replace("__EXTRA__", extra)
    foot = FOOT.replace("__B__", latest["butler"]).replace("__A__", latest["alfred"])
    foot = foot.replace("__NOTICES__", notice_links(latest))
    return fill(head, up) + inner + SEARCH_DIALOG.replace("{index}", index_url) + fill(foot, up)


def redirect_html(old: str, new: str, up: str) -> str:
    # the script keeps the #section; the meta refresh and the link serve those without JavaScript
    script_url = json.dumps(new).replace("</", "<\\/")
    url = e(new)
    return (
        '<!doctype html><html lang="en-GB"><head><meta charset="utf-8"><title>Moved</title>'
        f'<script>location.replace({script_url}+location.hash)</script>'
        f'<meta http-equiv="refresh" content="0;url={url}"><link rel="canonical" href="{url}"><meta name="robots" content="noindex"></head>'
        f'<body><p>This page moved. <a href="{url}">Go to the new page</a>.</p></body></html>'
    )


JSON_PAGE = ("json-output.html", "JSON output")
# One plain sentence per schema file, by file name; a file without one fails the build, so a new file is not forgotten.
# The heading is the file's own "title" unless a plain heading is given here.
JSON_TEXT = {
    "autosaves.schema.json": (None, "Lists the automatic saves that Butler made while you worked."),
    "blame.schema.json": (None, "Shows, for each line, row or paragraph of a file, which version last changed it."),
    "changeset.schema.json": (
        "butler diff --json",
        "Describes what changed in one file: each change with its place. This is the answer of butler diff --json for every file, "
        "and the answer an add-on sends back when Butler asks it to compare two versions of a file.",
    ),
    "graph.schema.json": (None, "Gives the branches and merges as data: one row for each version, the lane it sits in and the lines that join the lanes."),
    "search.schema.json": (None, "Lists the changes that added or removed the text you searched for, each with its version, file and place."),
    "status.schema.json": (None, "Tells what changed in the project folder since the last version: new, changed, deleted and renamed files, and the branch you are on."),
}


def json_output(rel: dict) -> tuple:
    """The page "JSON output": every schema file of this release in a text box with the guide's Copy button.
    The box holds the file as it is (escaped), read now, so it cannot differ from the published file."""
    files = sorted((RELEASES / rel["slug"] / "schemas").glob("*.json"))
    secs, toc = [], []
    for p in files:
        if p.name not in JSON_TEXT:
            fail(f"build.py: {p.name} of release {rel['slug']} has no sentence in JSON_TEXT")
        text = p.read_bytes().decode("utf-8").replace("\r\n", "\n")
        heading, sentence = JSON_TEXT[p.name]
        heading = heading or json.loads(text)["title"]
        sid = p.name.split(".")[0]
        toc.append((2, sid, heading))
        secs.append(
            f'<h2 id="{sid}">{e(heading)}</h2><p>{e(sentence)}</p>'
            f'<div class="cmd jbox"><div class="cmd-h"><span>{e(p.name)}</span>'
            f'<button class="ccopy" type="button" aria-label="Copy {e(p.name)}">{COPY_ICON}<span>Copy</span></button></div>'
            f'<pre tabindex="0" role="region" aria-label="{e(p.name)}, scrolls" data-exact><code>{html.escape(text, quote=False)}</code></pre></div>'
        )
    body = (
        "<h1>JSON output</h1>"
        "<p>This page is for people who write a script or an add-on. If you only use Butler or Alfred, you can skip it.</p>"
        "<p>Many commands print their answer as JSON when you add <code>--json</code>. JSON is plain text that a program can read. "
        "Each box below describes the shape of one answer: the fields, their types and which of them are always there (a JSON Schema). "
        "The boxes hold the files of this release as they are published. A tool that needs a web address finds them in the <code>schemas</code> folder next to this page.</p>"
        + "".join(secs)
    )
    return body, toc


def render_release(rel: dict, latest: dict, rels: list, pages: dict, plan: list, winget: bool, outdir: Path, here: str, ws: list) -> None:
    up = "../" if here == "" else "../../"
    outdir.mkdir(parents=True, exist_ok=True)
    imgdir = RELEASES / rel["slug"] / "img"
    demo_only = {}
    shutil.copytree(imgdir, outdir / "img")
    shutil.copytree(RELEASES / rel["slug"] / "schemas", outdir / "schemas")
    md = markdown.Markdown(
        extensions=["tables", "fenced_code", "sane_lists", "toc"],
        extension_configs={"toc": {"permalink": "#", "permalink_title": "Link to this section"}},
    )
    present = pages[rel["slug"]]
    index = []
    for group, items in plan:
        for name, title, src in items:
            if src is None:  # the generated page "JSON output"
                body, toc = json_output(rel)
                raw = re.sub(r'<div class="cmd jbox">.*?</pre></div>', "", body, flags=re.S)  # the boxes are not searched
            else:
                text = guide_source(rel, src)
                check_markers(text, f"docs/releases/{rel['slug']}/guide/{src}")
                md.reset()
                text, stash = stash_fences(text)
                raw = md.convert(text)
                toc = flat_toc(md.toc_tokens)
                raw = rewrite_links(raw, present)
                body = extend(raw, imgdir, stash, demo_only)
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
    warnings = check_theme_pictures(imgdir, demo_only)
    if here and warnings:  # latest is also rendered at the stable address
        print(f"warning: {here} missing .dark.png partners: {', '.join(warnings)}")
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
            f'<p>{e(r["changes"])}</p><ul class="dl-links">{links}</ul>'
            f'<p><a class="btn btn-quiet" href="{guide}">Read the guide for this release</a></p></li>'
        )
    inner = (
        f'<div class="glayout">{sidebar(latest, plan, "", "../")}<main id="main" class="gmain"><article class="doc"><h1>All releases</h1>'
        "<p>Butler (the command line) and Alfred (the desktop window) have their own version numbers, "
        "so a release here is a pair. Each release has its own guide, kept as it was when that release was published. "
        'Most people should use the <a href="index.html">latest guide</a> and the newest files. '
        "Check a download with the SHA-256 sums on its release page.</p>"
        f'{warn_block(None, latest, ws, "../")}<ol class="rels">{"".join(items)}</ol></article>{ASK}</main></div>'
    )
    extra = f'<link rel="canonical" href="{BASE_URL}docs/releases.html">'
    (OUT / "docs" / "releases.html").write_text(page_html("All releases · Butler guide", "../", extra, inner, latest, "search.json"), encoding="utf-8")


# ---- file type pages (file-types/) --------------------------------------------------------
# One list, site/file-types.json, feeds the rolling band on the start page, the overview and the pages below.
# A new type is one entry there plus its card text in FT_CARD (the in-progress ones need no card text).

FT_LIST = json.loads((SITE / "file-types.json").read_text(encoding="utf-8"))
FT_PAGES = [  # (key, file, menu title)
    ("overview", "index.html", "Overview"),
    ("text-and-data", "text-and-data.html", "Text and data"),
    ("office", "office.html", "Office files"),
    ("pdf-pictures", "pdf-pictures.html", "PDF, pictures and DICOM"),
    ("other", "other.html", "Other files"),
]
FT_FILE = {k: f for k, f, _ in FT_PAGES}


def ft_icon(i: str, mark: str = "") -> str:
    svg = f'<svg class="ft" viewBox="0 0 64 64" aria-hidden="true" focusable="false"><use href="{{up}}file-types.svg#ft-{i}"/></svg>'
    return f'<span class="ico">{svg}<b>{e(mark)}</b></span>' if mark else svg


def ft_exts(t: dict, n: int = 2) -> str:
    return " ".join("." + x for x in t["exts"][:n])


def ft_row(items: list) -> str:
    """One row of tiles. The list is repeated four times (hidden from screen readers) so the row is wider than any window; app.js moves the rows."""
    def track(hidden: bool) -> str:
        lis = "".join(
            f'<li class="{"soon" if t["state"] == "progress" else t["family"]}">{ft_icon(t["icon"], t.get("mark", ""))}'
            f'<span class="nm">{e(t["name"])}</span><small>{"soon" if t["state"] == "progress" else e(ft_exts(t) or "saved whole")}</small></li>'
            for t in items
        )
        return f'<ul class="band-track"{" aria-hidden=\"true\"" if hidden else ""}>{lis}</ul>'

    return f'<div class="band-row"><div class="band-mask">{track(False)}{track(True) * 4}</div></div>'


def file_band() -> str:
    """The rolling band of the start page: two rows on top of each other, the whole band is one link to the file type pages."""
    r1 = [t for t in FT_LIST if t["row"] == 1]
    r2 = [t for t in FT_LIST if t["row"] == 2]
    return (
        '<p class="band-label band-note">Top row: read inside, so the diff names the paragraph, cell or tag. '
        "Bottom row: text is read line by line, and everything else is saved whole.</p>"
        '<a class="band" href="file-types/" aria-label="See how each file type is tracked" data-band>'
        + ft_row(r1)
        + ft_row(r2)
        + "</a>"
    ).replace("{up}", "")


def ft_r(sign: str, text: str) -> str:
    return f'<p class="r {"m" if sign == "-" else "a"}"><i aria-hidden="true">{sign}</i><span>{text}</span></p>'


LOCK = "Take a lock first (<code>butler lock</code>) so others see the file is yours for now. If both change it anyway, Butler keeps yours in place and writes theirs and the common start beside it; you combine them by hand."
STORE = "If both change it, Butler keeps yours in place and writes theirs and the common start beside it, and you choose."
# id -> (example html, what Butler shows, two people, limit or None)
FT_CARD = {
    "text": (
        '<p class="h">line=3 [lines]</p>' + ft_r("-", "The soil was <mark>dry</mark> in the north field.") + ft_r("+", "The soil was <mark>wet</mark> in the north field."),
        "Lines, with the changed words marked.",
        "Different lines join by themselves. The same line on both sides is a conflict, marked in the file.",
        "Only UTF-8 and UTF-16 text. Other bytes show as binary.",
    ),
    "csv": (
        '<p class="h">row=3,col=ph [cell]</p><table><tr><th>plot</th><th>ph</th><th>moisture</th></tr><tr><td>A3</td><td class="ch"><del>6.6</del> <ins>6.9</ins></td><td>19</td></tr></table>',
        "Rows and cells. A reordered file with one edited cell shows one change.",
        "Rows join as lines: changes to different rows join by themselves; the same row on both sides is a conflict, marked in the file.",
        "Rows are matched by position, not by a key column.",
    ),
    "json": (
        '<p class="h">/depth_cm [value]</p>' + ft_r("-", "<mark>15</mark>") + ft_r("+", "<mark>20</mark>"),
        "Keys and values, by path.",
        "Different keys join by themselves. The same key on both sides is a conflict.",
        None,
    ),
    "ipynb": (
        '<p class="h">cells/1 [cell_source]</p>' + ft_r("-", "df = pd.read_csv('plots.csv')") + ft_r("+", "df = pd.read_csv('plots.csv')<mark>.dropna()</mark>"),
        "Cells, matched by their ids.",
        "Different cells join by themselves. The same cell on both sides is a conflict.",
        None,
    ),
    "docx": (
        '<p class="h">block=3 [paragraph]</p>' + ft_r("-", "The mean pH was <mark>6.4</mark>.") + ft_r("+", "The mean pH was <mark>6.8</mark>."),
        "Paragraphs, tables, pictures, comments and footnotes. A re-save with no edit shows no change.",
        LOCK + " Word's Compare helps.",
        "Bold and italic are not compared.",
    ),
    "xlsx": (
        '<p class="h">Plots!B2 [cell_value]</p><table><tr><th></th><th>A</th><th>B</th><th>C</th></tr><tr><th>1</th><td>plot</td><td>ph</td><td>moisture</td></tr>'
        '<tr><th>2</th><td>A1</td><td class="ch"><del>6.4</del> <ins>6.8</ins></td><td>21</td></tr></table>',
        "Cells by sheet: the value and the formula, each on its own.",
        LOCK,
        "Formulas are not calculated. A value that Excel only recalculated is hidden unless you ask.",
    ),
    "pptx": (
        '<p class="h">slide=1 [slide_title]</p>' + ft_r("-", "Slide 1") + ft_r("+", "<mark>Slide one, revised</mark>"),
        "Slides in order, with title, text, notes, pictures and layout.",
        LOCK,
        "Positions and colours are not compared.",
    ),
    "pdf": (
        '<p class="h">page=1,line=1 [page_text]</p>' + ft_r("-", "Mean pH <mark>6.4</mark> across twelve plots") + ft_r("+", "Mean pH <mark>6.8</mark> across twelve plots"),
        "Text, page by page.",
        STORE,
        "Needs <code>pdftotext</code> (poppler) on the computer. Without it the file shows as binary.",
    ),
    "image": (
        '<p class="h">image [dimensions]</p>' + ft_r("-", "400x300") + ft_r("+", "280x210")
        + '<p class="h" style="margin-top:4px">image [pixels_changed]</p><div class="thumbs"><svg viewBox="0 0 80 60" aria-hidden="true"><use href="#scene"/></svg>'
        '<svg viewBox="12 4 56 42" aria-hidden="true"><use href="#scene"/></svg></div>',
        "Size, colour type and a fingerprint of the look. A crop shows its new size; a re-encoded copy shows only <code>pixels_similar</code>.",
        STORE,
        "Camera data (EXIF) is not read.",
    ),
    "dicom": (
        '<p class="h">(0018,0050) [tag]</p>' + ft_r("-", "3.0") + ft_r("+", "5.0"),
        "Header tags and a fingerprint of the pixels. With the clinical profile on, a save is refused while any of nine identifying tags (such as the patient&rsquo;s name) is filled in.",
        STORE,
        "Big-endian and compressed (deflate) files show as binary.",
    ),
    "any": (
        '<p class="h">file [binary]</p>' + ft_r("-", "64 bytes") + ft_r("+", "80 bytes"),
        "Size and a fingerprint. The file is stored whole, so nothing is dropped.",
        STORE,
        "No content is shown.",
    ),
    "export": (
        '<p class="h">.butlerattributes</p><p>models/*.rvt policy=lock proxy=exports/ifc/{stem}.ifc</p>'
        '<p class="h" style="margin-top:8px">butler diff</p><p>modified models/plant.rvt (binary)</p><p>&nbsp;&nbsp;via proxy: exports/ifc/plant.ifc (text)</p>',
        "The file itself shows as binary. Under it Butler compares the export that you keep beside it, marked &ldquo;via proxy&rdquo;.",
        "As you set it in the same line. The example locks the file.",
        "You make the export. Butler warns when the file changed and its export did not.",
    ),
    "ifc": (
        '<p class="h">butler-adapter.toml</p><p>id = "ifc"</p><p>extensions = ["ifc"]</p><p>default_policy = "lock"</p>',
        "Whatever the adapter reports. A reference adapter for IFC building models is in the source.",
        "As you set it. The example locks.",
        "Needs an extra step: Python and IfcOpenShell, and your say-so with <code>butler adapters trust</code> before Butler runs the adapter.",
    ),
}


def ft_card(t: dict, big: bool = False) -> str:
    soon = t["state"] == "progress"
    exts = " ".join("." + x for x in t["exts"]) or "any extension"
    head = f'<header>{ft_icon(t["icon"], t.get("mark", ""))}<div><h3>{e(t["name"])}</h3><p class="exts">{e(exts)}</p></div></header>'
    if soon:
        return (
            f'<article class="card soon" id="{t["id"]}">{head}<p class="pill-soon">In progress</p>'
            "<p>Not read inside yet; saved whole today. A reader for DWG drawings is planned as an add-on. "
            "Until then Butler saves a DWG exactly like any other file, so nothing is lost, and shows only its size and a fingerprint.</p></article>"
        )
    ex, shows, team, limit = FT_CARD[t["id"]]
    lim = f"<div><dt>Limit</dt><dd>{limit}</dd></div>" if limit else ""
    chips = ""
    if t["id"] == "any":
        chips = '<p class="exts">' + ", ".join(f'{e(o["name"].lower())} ({e(ft_exts(o))})' for o in FT_LIST if o.get("of") == "any") + "</p>"
    return (
        f'<article class="card {t["family"]}" id="{t["id"]}">{head}{chips}'
        f'<div class="ex">{ex}</div>'
        f"<dl><div><dt>Butler shows</dt><dd>{shows}</dd></div><div><dt>Two people</dt><dd>{team}</dd></div>{lim}</dl></article>"
    )


def ft_parts(n: int, new: list, label: str) -> str:
    cells = "".join(f'<i class="new"></i>' if k in new else "<i></i>" for k in range(n))
    return f'<div class="parts" role="img" aria-label="{e(label)}">{cells}</div>'


def ft_fig(inner: str, cap: str) -> str:
    return f"<figure class=\"ftfig\">{inner}<figcaption>{cap}</figcaption></figure>"


FT_PROSE = {
    "text-and-data": (
        "Text and data",
        "Plain text, code, tables, JSON and notebooks. Butler can read these line by line or cell by cell, and it can join two people&rsquo;s changes.",
        "<p>A text file is saved like every other file: as its exact bytes, cut into parts. Butler does not keep a list of changed lines. "
        "It cuts the file where the content says, so a change in the middle leaves the parts around it alone. A part that is already stored is never stored twice, and each part is packed smaller when that saves at least 5 %.</p>"
        "<p>The lines you see in a diff are worked out later, when you ask, by reading the two versions. Restoring puts the same parts back in order, so the file returns byte for byte.</p>"
        + ft_fig(
            ft_parts(8, [], "A file cut into eight parts, then the same file with one changed part")
            + ft_parts(8, [4], "The same eight parts, the fifth one new"),
            "A 709 KB log of 20,000 lines, cut into 8 parts. The first save stored 11 new objects (8 parts and 3 small records). "
            "After one line changed, the second save stored 4: one new part, plus the file&rsquo;s list of parts, the folder list and the version. Butler 1.1.0.",
        ),
        ["text", "csv", "json", "ipynb"],
    ),
    "office": (
        "Office files",
        "Word, Excel and PowerPoint files. Butler reads inside them, so a diff names a paragraph, a cell or a slide.",
        "<p>An Office file is a ZIP package: a small folder of files that were squeezed into one. The text of a slide is one file inside, each picture is another. "
        "Butler saves the package as its exact bytes, but it starts a new part at the start of every inner file. A small edit then changes only the parts of the inner files that changed, and the big pictures keep the parts they had.</p>"
        "<p>To compare, Butler opens the package and reads the inner files that matter. Restoring puts the same bytes back, so Word or Excel never sees a difference.</p>"
        + ft_fig(
            '<div class="zip" role="img" aria-label="A PowerPoint file shown as a ZIP package of inner files; only the slide text file is new"><span>deck.pptx, a ZIP package</span>'
            "<i>[Content_Types].xml</i><i>ppt/presentation.xml</i><i>ppt/slideMasters/slideMaster1.xml</i><i class=\"new\">ppt/slides/slide1.xml</i><i>ppt/media/image1.png</i><i>ppt/media/image2.png</i><i>docProps/thumbnail.jpeg</i></div>",
            "A 571 KB deck with two pictures, cut into 52 parts. The first save stored 55 new objects. After the title of one slide changed, the second save stored 5: "
            "two new parts, plus the file&rsquo;s list of parts, the folder list and the version. Butler 1.1.0.",
        ),
        ["docx", "xlsx", "pptx"],
    ),
    "pdf-pictures": (
        "PDF, pictures and DICOM",
        "Files that other programs make and that nobody edits by hand. Butler saves them whole and reads what it can for the diff.",
        "<p>These are binary files: bytes that are not text. Butler cuts them into parts exactly as it does any file, and keeps every part once. "
        "A small change in the middle of a big file stores only the parts around the change.</p>"
        "<p>The reading is separate from the saving. For a diff Butler pulls out the text of a PDF, the size and look of a picture, or the tags of a scan. It never changes the stored bytes, and restoring gives the original file back.</p>"
        + ft_fig(
            ft_parts(15, [], "A 1 MB file cut into fifteen parts") + ft_parts(15, [7], "The same file, one part new"),
            "A 1 MB binary file, cut into 15 parts. The first save stored 18 new objects. After 100 bytes in the middle changed, the second save stored 4: one new part and the 3 small records. Butler 1.1.0.",
        ),
        ["pdf", "image", "dicom"],
    ),
    "other": (
        "Other files",
        "Everything that has no reader of its own: video, audio, archives, drawings and more. Nothing is dropped.",
        "<p>A file that Butler cannot read inside is saved exactly like the ones it can: cut into parts, each part kept once, packed smaller when that helps. "
        "The diff then shows only that the file changed, how its size changed and a fingerprint. Files under 64 KB are a single part.</p>"
        "<p>When a binary file matters, two things help. Keep a text export beside it and tell Butler (a proxy), or add a small adapter program that reads the format.</p>"
        + ft_fig(
            ft_parts(15, [], "A 1 MB file cut into fifteen parts") + ft_parts(15, [7], "The same file, one part new"),
            "Same drawing as on the page before: 18 new objects the first time, 4 after a small change. Butler 1.1.0.",
        ),
        ["any", "export", "ifc", "dwg"],
    ),
}


def ft_nav(cur: str) -> str:
    out = ['<nav class="gnav" id="guide-nav" aria-label="File type pages"><button class="gnav-x" type="button" data-guide-menu aria-label="Close menu"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18"/></svg></button><p class="gnav-h">File types</p><ul>']
    for k, f, title in FT_PAGES:
        out.append(f'<li><a href="{f}"{" aria-current=\"page\"" if k == cur else ""}>{e(title)}</a></li>')
    out.append('</ul><p class="gnav-h gnav-site-h">This site</p><ul class="gnav-site"><li><a href="../">Home</a></li><li><a href="../docs/">Guide</a></li></ul></nav>')
    return "".join(out)


def ft_page(key: str, title: str, inner: str, latest: dict) -> str:
    up = "../"
    prev_next = ""
    keys = [k for k, _, _ in FT_PAGES]
    i = keys.index(key)
    links = []
    if i > 0:
        links.append(f'<a rel="prev" href="{FT_PAGES[i - 1][1]}">&larr; {e(FT_PAGES[i - 1][2])}</a>')
    if i < len(keys) - 1:
        links.append(f'<a rel="next" href="{FT_PAGES[i + 1][1]}">{e(FT_PAGES[i + 1][2])} &rarr;</a>')
    prev_next = f'<nav class="ftnav" aria-label="Other file type pages">{"".join(links)}</nav>'
    body = (
        f'<div class="glayout ftl">{ft_nav(key)}<main id="main" class="gmain"><article class="doc ftp">{inner}{prev_next}</article></main></div>'
        '<svg width="0" height="0" style="position:absolute" aria-hidden="true" focusable="false"><symbol id="scene" viewBox="0 0 80 60"><rect width="80" height="60" fill="var(--raised)" stroke="none"/>'
        '<circle cx="40" cy="26" r="16" fill="var(--f-data)" stroke="none"/><rect x="4" y="48" width="72" height="8" fill="var(--f-ext)" stroke="none"/></symbol></svg>'
    )
    page = page_html(f"{title} · File types · Butler", up, f'<link rel="canonical" href="{BASE_URL}file-types/{FT_FILE[key] if key != "overview" else ""}">', body, latest, "")
    page = re.sub(r'<button class="gsearch-btn".*?</button>', "", page, count=1, flags=re.S)  # the search index is the guide's, not this set's
    page = re.sub(r'<dialog id="gsearch".*?</dialog>', "", page, flags=re.S)
    page = page.replace('<a href="../docs/" aria-current="page">Guide</a>', '<a href="../docs/">Guide</a>')
    return page.replace("{up}", up)


TIER = {"docx": "s6", "xlsx": "s6", "pptx": "s3", "pdf": "s3", "dicom": "s3", "image": "s3", "export": "s6", "ifc": "s6"}  # the rest are small


def ft_tile(t: dict) -> str:
    size = TIER.get(t["id"], "s3 small")
    anchor = t["id"]
    fam = "soon" if t["state"] == "progress" else t["family"]
    extra = f'<div class="ex">{FT_CARD[t["id"]][0]}</div>' if size == "s6" else ""
    return (
        f'<a class="tile {size} {fam}" href="{FT_FILE[t["page"]]}#{anchor}"><span class="th">{ft_icon(t["icon"], t.get("mark", ""))}'
        f'<span><b>{e(t["name"])}</b><small>{e(ft_exts(t, 3) or "any extension")}</small></span></span>{extra}<span class="bl">{e(t["blurb"])}</span></a>'
    )


def render_file_types(latest: dict) -> None:
    out = OUT / "file-types"
    out.mkdir()
    ids = {t["id"]: t for t in FT_LIST}
    read = [t for t in FT_LIST if not t.get("of") and t["state"] == "released" and t.get("adapter") not in (None, "binary")]
    minis = [t for t in FT_LIST if t.get("of") == "any"] + [ids["any"]]
    wide = (
        '<a class="tile s12 f-any wide" href="other.html#any"><span class="th"><span><b>Video, audio, archives and every other file</b>'
        '<small>any extension</small></span></span><span class="minis">'
        + "".join(f'<span class="mini">{ft_icon(t["icon"])}{e(t["name"])}</span>' for t in minis)
        + '</span><span class="bl">Butler keeps every byte. The diff shows the size and a fingerprint, so nothing is dropped.</span></a>'
    )
    pagecards = "".join(
        f'<li><a href="{f}"><b>{e(title)}</b><span>{e(d)}</span></a></li>'
        for (k, f, title), d in zip(FT_PAGES[1:], ["Text, code, tables, JSON and notebooks", "Word, Excel and PowerPoint", "Files that other programs make", "Video, audio, drawings and your own adapters"])
    )
    inner = (
        "<h1>How each file type is saved and compared</h1>"
        "<p>Butler treats every file in two steps. First it saves the exact bytes, so any file comes back unchanged. Then, for the types it knows, it reads inside the file to show what changed in words.</p>"
        '<h2 id="saving">Saving, in one minute</h2>'
        "<p>Butler cuts each file into parts and keeps every part once, in any file and any version. When you save again, only the parts that changed are new. "
        "That is why a hundred versions of a big file do not take a hundred times the room. These pages show it for each kind of file.</p>"
        f'<ul class="pagecards">{pagecards}</ul>'
        '<h2 id="read">Read inside</h2><p>The diff names the paragraph, cell or tag that changed.</p>'
        f'<div class="ov">{"".join(ft_tile(t) for t in read)}</div>'
        '<h2 id="whole">Everything else</h2><p>Saved whole, or read by a small add-on.</p>'
        f'<div class="ov">{wide}{ft_tile(ids["export"])}{ft_tile(ids["ifc"])}</div>'
        '<h2 id="progress">In progress</h2>'
        f'<div class="ov"><div class="tile s12 soon static"><span class="th">{ft_icon("cad")}<span><b>Drawings (DWG)</b><small>.dwg</small></span></span>'
        '<span class="pill-soon">In progress</span><span class="bl">Not read inside yet; saved whole today. A reader is planned as an add-on.</span></div></div>'
    )
    (out / "index.html").write_text(ft_page("overview", "Overview", inner, latest), encoding="utf-8")
    for key, (title, lead, saved, tids) in FT_PROSE.items():
        cards = "".join(ft_card(ids[i]) for i in tids)
        inner = f'<h1>{title}</h1><p>{lead}</p><h2 id="saved">How it is saved</h2>{saved}<h2 id="types">The types</h2><div class="fgrid">{cards}</div>'
        (out / FT_FILE[key]).write_text(ft_page(key, title, inner, latest), encoding="utf-8")


def check_file_types() -> None:
    """The list must be complete and every released type needs its card text."""
    ids = [t["id"] for t in FT_LIST]
    if len(set(ids)) != len(ids):
        fail("file-types.json: an id is used twice")
    icons = set(re.findall(r'id="ft-([a-z]+)"', (SITE / "file-types.svg").read_text(encoding="utf-8")))
    on_pages = {i for *_, ii in FT_PROSE.values() for i in ii}
    for t in FT_LIST:
        if t["icon"] not in icons:
            fail(f"file-types.json: {t['id']} uses an icon that file-types.svg does not have")
        if t["page"] not in FT_FILE:
            fail(f"file-types.json: {t['id']} names an unknown page {t['page']}")
        if t.get("of"):
            if t["of"] not in ids:
                fail(f"file-types.json: {t['id']} belongs to {t['of']}, which is not in the list")
            continue
        if t["state"] == "released" and t["id"] not in FT_CARD:
            fail(f"build.py: file type {t['id']} has no text in FT_CARD")
        if t["id"] not in on_pages:
            fail(f"build.py: file type {t['id']} is on no page (FT_PROSE)")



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
    if "<!-- file-band -->" not in text:
        fail("site/index.html has no <!-- file-band --> marker in the Formats section")
    download = text.partition('<section id="download">')[2].partition('</section>')[0]
    if text.count("<!-- warnings -->") != 1 or "<!-- warnings -->" not in download:
        fail("site/index.html needs one <!-- warnings --> marker, inside the download section")
    if "<!-- install-line -->" not in text:
        fail("site/index.html has no <!-- install-line --> marker in the download section")
    want = f"Alfred {latest['alfred']} and Butler {latest['butler']} for Windows x64"
    if want not in text:
        fail(f"site/index.html does not say '{want}': the landing page and releases.json disagree")
    if latest.get("butler_setup"):
        name = f"Butler_{latest['butler']}_x64-setup.exe"
        if f'download/{latest["tags"]["butler"]}/{name}' not in text or not re.search(r'<code id="h3">[0-9a-f]{64}</code>', text):
            fail(f"site/index.html has no download row with a SHA-256 for {name}; the release script fills it in")


# ---- install.ps1 (the one line for PowerShell) ---------------------------------------------
INSTALL_VALUES = ("BV", "BSHA", "AV", "ASHA")


def install_script(rels: list) -> str | None:
    """Returns the text of install.ps1 when it is filled in and matches the newest release that has a Butler setup, else None.
    Placeholders mean: not released yet, nothing is published. A half filled or wrong script stops the build."""
    path = ROOT / "install.ps1"
    if not path.is_file():
        return None
    text = path.read_text(encoding="utf-8")
    got = {}
    for k in INSTALL_VALUES:
        m = re.findall(r"\$" + k + r" = '([^']*)'", text)
        if len(m) != 1:
            fail(f"install.ps1: the line of ${k} is not there exactly once")
        got[k] = m[0]
    if all(v.startswith("@") and v.endswith("@") for v in got.values()):
        return None
    for k, v in got.items():
        if not re.fullmatch(r"\d+\.\d+\.\d+" if k in ("BV", "AV") else r"[0-9a-f]{64}", v):
            fail(f"install.ps1: ${k} is neither a placeholder nor a proper value (the release script fills it in)")
    rel = next((r for r in rels if r.get("butler_setup")), None)
    if rel is None:
        fail("install.ps1 is filled in, but no release in releases.json has butler_setup true")
    if got["BV"] != rel["butler"] or got["AV"] != rel["alfred"]:
        fail(f"install.ps1 holds Butler {got['BV']} and Alfred {got['AV']}, but the newest release with a setup is Butler {rel['butler']} and Alfred {rel['alfred']}")
    return text


def alfred_script(script: str) -> str:
    call = "Install-Butler ([bool]$Alfred)"
    lines = script.splitlines()
    if lines.count(call) != 1 or lines[-1] != call:
        fail(f"install.ps1: expected '{call}' exactly once, on the last line")
    before, _, ending = script.rpartition(call)
    # If the script is cut off between the parentheses, PowerShell reports a syntax error and runs nothing.
    return before + "Install-Butler ($true)" + ending


def linux_files(latest: dict) -> str:
    rows = []
    for product in PRODUCTS:
        for name, sha in latest.get(product + '_linux', {}).items():
            if not re.fullmatch(r'[A-Za-z0-9_.+-]+', name) or not re.fullmatch('[0-9a-f]{64}', sha):
                fail('Invalid Linux filename or checksum in releases.json')
            url = f'{GH}/releases/download/{latest["tags"][product]}/{name}'
            rows.append(f'<div class="dl-row"><a class="dl-name" href="{url}">{name}</a>'
                        + copy_row(f'linux-{len(rows)}', sha, 'SHA-256 of ' + name) + '</div>')
    if not rows:
        return ''
    command = ''
    if latest.get('butler_linux'):
        script = f'{GH}/releases/download/{latest["tags"]["butler"]}/install.sh'
        command = (
            '<div class="oneline"><h3>Install Butler for your account</h3>'
            f'<p>Download <a href="{script}">install.sh</a> and read it. '
            'Then run this command in the download folder without <code>sudo</code>:</p>'
            + copy_row('cmd-linux', 'sh install.sh', 'the Linux install command') + '</div>'
        )
    return command + '<div class="dl">' + ''.join(rows) + '</div>'


def install_block(script: str | None) -> str:
    if script is None:
        return ""
    url = BASE_URL + "install.ps1"
    one = f"irm {url} | iex"
    two = f"irm {BASE_URL}install-alfred.ps1 | iex"
    return (
        '<div class="oneline"><h3>Or install with one line in PowerShell</h3>'
        f'{copy_row("cmd-b", one, "the PowerShell line for Butler")}'
        '<p class="small">With Alfred too:</p>'
        f'{copy_row("cmd-a", two, "the PowerShell line for Butler and Alfred")}'
        '<p class="small">It installs for you only, without administrator rights, and checks the file before it runs it. '
        '<a href="docs/install.html#install-with-one-line-in-powershell">How it works</a></p></div>'
    )


# ---- main ---------------------------------------------------------------------------------

def selftest() -> None:
    """The build checks itself: redirect keeps the hash, tab anchors are listed, near-miss markers stop the build."""
    assert not linux_files({}), 'no Linux links before the first release'
    linux = linux_files({'tags': {'butler': 'v1.3.0'}, 'butler_linux': {'butler-1.3.0-linux-x64': 'a' * 64, 'install.sh': 'b' * 64}})
    assert 'download/v1.3.0/butler-1.3.0-linux-x64' in linux and 'a' * 64 in linux and 'data-copy="cmd-linux"' in linux
    assert 'download/v1.3.0/install.sh' in linux and 'sh install.sh' in re.sub('<[^>]+>', '', linux) and '| sh' not in linux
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
    old = rel("1.0.0", "1.0.0")
    latest = rel("1.1.0", "1.2.0")
    pending = dict(ws[0], id="y", title="U", fixed_in={"butler": None, "alfred": None})
    mixed = dict(ws[0], affected={"butler": [], "alfred": ["1.0.0", "1.2.0"]}, fixed_in={"butler": None, "alfred": "1.2.1"})
    overview = warn_block(None, rel("1.1.0", "1.2.1"), [mixed, pending], "../")
    assert overview.count('data-warn-id=') == 2 and 'href="../#download"' in overview and 'Check now' in overview, "all releases: one card per warning with both update routes"
    stack = warn_block(old, latest, [*ws, pending], "../")
    assert 'data-warn-dock' in stack and 'data-warn-dock' not in overview, "only individual releases get the dock"
    assert 'data-warn-dock' in landing_warnings(old, [pending]), "download warnings get the dock"
    assert re.findall(r'data-warn-id="([^"]+)"', stack) == ["x", "y"], "warning ids must survive rendering"
    assert stack.count('<details><summary class="warn-t">') == stack.count('</details>') == 2, "one closed disclosure per warning"
    bodies = re.findall(r'<div class="warn-body">(.*?)</div></details>', stack)
    assert len(bodies) == 2 and all("<p>W</p>" in b and "Not affected:" in b for b in bodies), "each disclosure has its content without JavaScript"
    assert all(f'<strong>Warning: {t}</strong></summary>' in stack for t in "TU"), "titles stay visible in closed disclosures"
    assert 'href="../#download"' in stack and "Check now" not in stack, "an old Alfred gets the download link"
    assert '<ol><li>S</li></ol>' in stack and '<p>W</p>' in stack, "the problem and temporary steps stay in the card"
    assert landing_warnings(old, [*ws, pending]) == warn_block(old, old, [*ws, pending], ""), "unpublished repairs must not hide warnings"
    assert not landing_warnings(latest, ws), "published fixes clear the warning"
    assert "Check now" in update_way(latest, rel("1.1.0", "1.2.1"), "alfred", ""), "newer Alfred can check for updates"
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
        for name in ("settings.png", "settings.dark.png", "dark.png", "oled.png"):
            (d / name).write_bytes(head + struct.pack(">II", 5, 3))
        examples = markdown.markdown(
            "The pictures above show Alfred in one theme. The two other themes look like this:\n\n"
            "<!-- on-dark-page: ../img/settings.png | Alfred in the light theme. -->\n\n"
            "![Alfred in the dark theme](../img/dark.png)\n\n![Alfred in the black OLED theme](../img/oled.png)"
        )
        out = extend(rewrite_links(examples, set()), d)
        assert out.count('<figure class="shot">') == 3 and "two other themes" not in out, "show all three themes together"
        assert re.findall(r'class="shot-link" href="img/(.*?)"', out) == ["settings.png", "dark.png", "oled.png"], "each demo has its own fixed link"
        assert re.findall(r"<figcaption>(.*?)</figcaption>", out) == [
            "Alfred in the light theme.", "Alfred in the dark theme", "Alfred in the black OLED theme"
        ], "keep the light caption from the marker as well as the dark and OLED captions"
        assert "settings.dark.png" not in extend('<p><img src="img/settings.png" title="Alfred in the light theme"></p>', d), "a theme caption prevents automatic pairing"
        assert "settings.dark.png" in extend('<p><img src="img/settings.png" alt="Alfred settings screen"></p>', d), "ordinary uses of the same picture still swap"
        for caption in ("Switch to dark mode", "Choose the light theme", "OLED settings",
                        "Open Alfred in the dark theme", "In the light theme, click Save"):
            out = extend(f'<p><img src="img/settings.png" alt="{caption}"></p>', d)
            assert 'class="shot-link td" href="img/settings.dark.png"' in out, caption
        for caption in ("Alfred in the dark theme", "OLED", "in the light theme",
                        "Alfred in the black OLED theme. Switch to light mode in Settings."):
            out = extend(f'<p><img src="img/settings.png" alt="{caption}"></p>', d)
            assert 'class="shot-link" href="img/settings.png"' in out, caption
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
    line = "irm https://m-kalanithi-14.github.io/butler/install-alfred.ps1 | iex"
    row = copy_row("x", line, "the line")
    code_html = re.search(r"<code[^>]*>(.*?)</code>", row, re.S).group(1)
    assert html.unescape(re.sub(r"<[^>]+>", "", code_html)) == line, "copy_row must keep the copied text exactly"
    assert '<span class="nb">install-alfred.ps1</span>' in row, "install-alfred.ps1 must stay unbroken in one span"
    assert code_html.count("<wbr>") == 2, "the PowerShell line breaks only after the two slashes of its address"
    assert any(piece.endswith('https://m-kalanithi-14.github.io/</span>') for piece in code_html.split("<wbr>")), "the address starts a piece that ends at its first slash"
    prefix = "param([switch]$Alfred)\n"
    for ending in ("", "\n", "\r\n"):
        script = prefix + "Install-Butler ([bool]$Alfred)" + ending
        assert alfred_script(script) == prefix + "Install-Butler ($true)" + ending, "only the last call changes for Alfred"


def main() -> None:
    import argparse
    parser = argparse.ArgumentParser()
    parser.add_argument('--repo', type=Path, help='repo directory from the pages-repo branch')
    args = parser.parse_args()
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
        if any((RELEASES / r["slug"] / "schemas").glob("*.json")):
            plans[r["slug"]].append((DEV_GROUP, [(JSON_PAGE[0], JSON_PAGE[1], None)]))
        pages[r["slug"]] = {o for _, it in plans[r["slug"]] for o, _, _ in it}
        if "index.html" not in pages[r["slug"]]:
            fail(f"page index.md is missing from release {r['slug']}")
    check_landing(latest)
    if latest.get('butler_linux'):
        import hashlib
        pins = latest['butler_linux']
        shell = (ROOT / 'install.sh').read_bytes()
        entry = json.loads((SITE / 'updates/butler.json').read_bytes())['platforms']['linux-x64']
        version = latest['butler']
        sha = pins.get(f'butler-{version}-linux-x64')
        if (not sha or entry['version'] != version or entry['sha256'] != sha or
                hashlib.sha256(shell).hexdigest() != pins.get('install.sh') or
                re.findall(rb"(?m)^    (?:BV|BSHA)='([^']+)'$", shell) != [version.encode(), sha.encode()]):
            fail('install.sh, Linux downloads and Butler update manifest disagree')
    check_file_types()
    script = install_script(rels)

    OUT.mkdir(exist_ok=True)
    for child in OUT.iterdir():  # clear the contents, not the folder: a shell may hold it open
        shutil.rmtree(child) if child.is_dir() else child.unlink()
    (OUT / "docs").mkdir()
    landing = (SITE / "index.html").read_text(encoding="utf-8")
    files = linux_files(latest)
    landing = landing.replace('<!-- linux-files -->', files)
    linux_guide = (
        ' Linux downloads are not published yet. When available, download <code>install.sh</code>, '
        'read it, then run <code>sh install.sh</code>. '
        f'See <a href="{GH}/blob/main/docs/guide/install.md#install-on-linux">Install on Linux</a>.'
    )
    if files:
        linux_guide = ' See <a href="docs/install.html#install-on-linux">Linux installation and signature checks</a>.'
    landing = landing.replace('<!-- linux-guide -->', linux_guide)
    (OUT / "index.html").write_text(landing.replace("<!-- notices -->", notice_links(latest)).replace("<!-- warnings -->", landing_warnings(latest, ws)).replace("<!-- file-band -->", file_band()).replace("<!-- install-line -->", install_block(script)), encoding="utf-8")
    for f in ("style.css", "guide.css", "letter.css", "favicon.png", "favicon-dark.png", "apple-touch-icon.png", "app.js", "guide.js", "letter.js", "reviews.json", "file-types.svg"):
        shutil.copy(SITE / f, OUT / f)
    shutil.copytree(SITE / "fonts", OUT / "fonts")
    shutil.copytree(SITE / "voice", OUT / "voice")
    if script is not None:
        (OUT / "install.ps1").write_text(script, encoding="utf-8", newline="")  # as it is: the SHA-256 in it is of the setup, not of this file
        (OUT / "install-alfred.ps1").write_text(alfred_script(script), encoding="utf-8", newline="")
    shutil.copytree(SITE / "updates", OUT / "updates")  # update manifests read by butler update and Alfred

    render_release(latest, latest, rels, pages, plans[latest["slug"]], winget, OUT / "docs", "", ws)  # the stable address
    for r in rels:
        render_release(r, latest, rels, pages, plans[r["slug"]], winget, OUT / "docs" / r["slug"], r["slug"], ws)
    render_releases_page(rels, latest, plans[latest["slug"]], ws, archived)
    render_file_types(latest)
    credit = ('<small class="lt-credit">Voice: Hugo, generated with '
              '<a href="https://elevenlabs.io" rel="noopener">elevenlabs.io</a></small>')
    for f in OUT.rglob("*.html"):  # frozen guides are not edited: their links to archived files change here
        up = "../" * len(f.relative_to(OUT).parts[:-1])
        t = f.read_text(encoding="utf-8")
        assets = f'<link rel="stylesheet" href="{up}letter.css">\n<script src="{up}letter.js"></script>\n'
        page = retire_links(t, archived, up).replace("</head>", assets + "</head>", 1)
        if "</footer>" not in page:  # legacy redirect pages
            if "</body>" not in page:
                raise ValueError(f"{f}: cannot insert voice credit without </footer> or </body>")
            page = page.replace("</body>", "<footer></footer></body>", 1)
        before, after = page.rsplit("</footer>", 1)
        page = f'{before}<div class="wrap">{credit}</div></footer>{after}'
        f.write_text(page, encoding="utf-8")
    check_no_archived(archived)
    check_readme(archived)
    n = check_links()
    if args.repo is not None:
        required = ('butler-archive-keyring.asc', 'butler.repo', 'apt/dists/stable/InRelease',
                    'apt/dists/stable/Release.gpg', 'rpm/repodata/repomd.xml', 'rpm/repodata/repomd.xml.asc')
        if args.repo.is_symlink() or any(p.is_symlink() for p in args.repo.rglob('*')):
            fail('Package repository contains a symbolic link')
        for name in required:
            if not (args.repo / name).is_file():
                fail(f'Incomplete package repository: missing {name}')
        shutil.copytree(args.repo, OUT / 'repo')
    if sum(p.stat().st_size for p in OUT.rglob('*') if p.is_file()) > 900_000_000:
        fail('Pages site exceeds 900 MB')
    print("built", sum(1 for _ in OUT.rglob("*") if _.is_file()), "files in", OUT, f"({n} local links checked)")


if __name__ == "__main__":
    main()
