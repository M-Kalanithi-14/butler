"""Butler reference external adapter for IFC (SPEC 8.6). Needs IfcOpenShell: pip install ifcopenshell.

Canonical form: {"entities": {GlobalId: {"type", "name", "psets"}}}.
Diff: add, remove and modify by GlobalId. Run with the adapter folder as the working directory.
"""
import json
import sys


def reply(**kw):
    print(json.dumps({"protocol": 1, **kw}, default=str))


def extract(path):
    import ifcopenshell
    import ifcopenshell.util.element as el

    model = ifcopenshell.open(path)
    ents = {}
    for e in model.by_type("IfcRoot"):
        ents[e.GlobalId] = {"type": e.is_a(), "name": getattr(e, "Name", None), "psets": el.get_psets(e)}
    return {"entities": ents}


def diff(a, b, max_changes):
    ea, eb = a["entities"], b["entities"]
    changes = []

    def add(op, gid, ent, before=None, after=None):
        c = {"op": op, "kind": ent["type"].lower(), "locator": gid, "label": ent.get("name") or ""}
        if before is not None:
            c["before"] = before
        if after is not None:
            c["after"] = after
        changes.append(c)

    for gid, x in ea.items():
        y = eb.get(gid)
        if y is None:
            add("remove", gid, x, before=json.dumps(x, default=str, sort_keys=True))
        elif x != y:
            add("modify", gid, y, before=json.dumps(x, default=str, sort_keys=True), after=json.dumps(y, default=str, sort_keys=True))
    for gid, y in eb.items():
        if gid not in ea:
            add("add", gid, y, after=json.dumps(y, default=str, sort_keys=True))
    count = lambda op: sum(1 for c in changes if c["op"] == op)
    return {
        "schema": "butler.changeset/1", "path": "", "adapter": "ifc", "adapter_version": 1, "old": None, "new": None,
        "summary": {"added": count("add"), "removed": count("remove"), "modified": count("modify"), "moved": 0},
        "changes": changes[:max_changes], "notes": [], "truncated": len(changes) > max_changes,
    }


def main():
    req = json.load(sys.stdin)
    try:
        if req["op"] == "extract":
            reply(ok=True, canonical=extract(req["input_path"]))
        elif req["op"] == "diff":
            reply(ok=True, changeset=diff(req["a"], req["b"], req.get("options", {}).get("max_changes", 2000)))
        else:
            reply(ok=False, error={"code": "unsupported_op", "message": req["op"]})
    except Exception as e:  # report, never crash silently
        reply(ok=False, error={"code": "parse_error", "message": str(e)})


main()
