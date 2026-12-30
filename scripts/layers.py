#!/usr/bin/env python3
"""Layer check: fails when a workspace crate takes a dependency that is not listed here.

Crates are listed by name, so a renamed or new crate fails until this file says where it belongs.
"""
import json
import subprocess
import sys

# Every workspace crate, and the Porthmos crates it may depend on directly.
ALLOWED = {
    "porthmos-api": ["porthmos-error", "porthmos-ops"],
    "porthmos-audit": [],
    "porthmos-blueprint": [
        "porthmos-error", "porthmos-exec", "porthmos-manifest", "porthmos-redact", "porthmos-shell-risk",
    ],
    "porthmos-ca": [],
    "porthmos-error": ["porthmos-audit", "porthmos-redact"],
    "porthmos-exec": ["porthmos-error"],
    "porthmos-log": [],
    "porthmos-manifest": ["porthmos-error", "porthmos-ops", "porthmos-redact"],
    "porthmos-ops": ["porthmos-error", "porthmos-shell-risk"],
    "porthmos-redact": [],
    "porthmos-shell-risk": [],
}
# A published library depending on a `publish = false` crate. Only what already existed; add no more.
EXCEPTIONS = set()
# Third-party crates no workspace crate may reach, directly or not (except those named).
BANNED = {"iced": []}

meta = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--all-features"]))
packages = {p["id"]: p for p in meta["packages"]}
members = {packages[i]["name"]: packages[i] for i in meta["workspace_members"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}


def ours(package):
    # by where it comes from, never by what it is called
    source = package["source"]
    return source is None or "github.com/Tolmon/" in source + (package["repository"] or "")


def edges(package_id):
    for dep in nodes[package_id]["deps"]:
        if any(k["kind"] in (None, "build") for k in dep["dep_kinds"]):
            yield packages[dep["pkg"]]


errors = [f"{n}: workspace crate is not listed" for n in members.keys() - ALLOWED.keys()]
errors += [f"{n}: listed, but not a workspace crate" for n in ALLOWED.keys() - members.keys()]
for name, package in members.items():
    for dep in edges(package["id"]):
        if not ours(dep) or dep["name"] == name:
            continue
        if dep["name"] not in ALLOWED.get(name, []):
            errors.append(f"{name} must not depend on {dep['name']}")
        if package["publish"] != [] and dep["publish"] == [] and (name, dep["name"]) not in EXCEPTIONS:
            errors.append(f"{name} is published and must not depend on the internal crate {dep['name']}")
    seen, queue = set(), [package["id"]]
    while queue:
        for dep in edges(queue.pop()):
            if dep["id"] not in seen:
                seen.add(dep["id"])
                queue.append(dep["id"])
    for banned, exempt in BANNED.items():
        if name not in exempt and any(packages[i]["name"] == banned for i in seen):
            errors.append(f"{name} must not depend on {banned}")

if errors:
    sys.exit("\n".join(sorted(errors)))
