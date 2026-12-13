import gzip
import os
import re
import sys

SKIPPED = {"Metal", "MetalKit", "MetalPerformanceShaders"}
ALIASES = {"UIKitCore": "UIKit", "UIFoundation": "UIKit", "GameCenterFoundation": "GameKit", "GameCenterUI": "GameKit", "iAdCore": "iAd"}
PRIVATE_PREFIXES = ("UI", "NS", "GK", "AD")
OWN_IMAGES = ("/Developer/usr/lib/libMainThreadChecker.dylib",)
IMAGE = re.compile(r"^(?://\s*)?Image:\s*(\S+)")
INTERFACE = re.compile(r"^@interface\s+(\w+)\s*(?::\s*(\w+))?")
METHOD = re.compile(r"^([-+])\s*\(")
KEYWORD = re.compile(r"(\w*):\s*\(")
PROPERTY = re.compile(r"^@property\s*(?:\(([^)]*)\))?.*?(\w+)\s*;\s*$")


def image_framework(path):
    m = re.match(r"^/System/Library/(Private)?Frameworks/(\w+)\.framework/", path)
    if not m:
        return None
    name = m.group(2)
    if m.group(1):
        return ALIASES.get(name)
    return None if name in SKIPPED else name


def skipped_class(name):
    return name.startswith("_") or "Protobuf" in name or "Metal" in name or name.startswith(("MTL", "MTK"))


def method_selector(line):
    m = METHOD.match(line)
    if not m:
        return None
    depth, i = 0, line.index("(")
    while i < len(line):
        depth += {"(": 1, ")": -1}.get(line[i], 0)
        i += 1
        if depth == 0:
            break
    body = line[i:].rstrip().rstrip(";").strip()
    if ":" not in body:
        return m.group(1), body
    return m.group(1), "".join(k + ":" for k in KEYWORD.findall(body))


def kept(sel):
    return bool(sel) and not sel.startswith(("_", ".")) and " " not in sel and re.fullmatch(r"[\w:]+", sel) is not None


def parse_header(path, framework):
    text = open(path, encoding="utf-8", errors="replace").read().splitlines()
    name, superclass, image = None, None, None
    methods = []
    properties = []
    all_methods = set()
    for raw in text:
        line = raw.strip()
        im = IMAGE.match(line)
        if im:
            image = framework if im.group(1) in OWN_IMAGES else image_framework(im.group(1))
            continue
        if name is None:
            iface = INTERFACE.match(line)
            if iface:
                name, superclass = iface.group(1), iface.group(2)
            continue
        found = method_selector(line)
        if found:
            side, sel = found
            all_methods.add(sel)
            if image and kept(sel):
                methods.append((image, side + sel))
            continue
        if line.startswith("@property"):
            p = PROPERTY.match(line)
            if p:
                properties.append((p.group(1) or "", p.group(2)))
    if name is None:
        return None
    accepted = {s[1:] for _, s in methods}
    for attrs, prop in properties:
        parts = [a.strip() for a in attrs.split(",")]
        getter = next((a.split("=", 1)[1] for a in parts if a.startswith("getter=")), prop)
        setter = next((a.split("=", 1)[1] for a in parts if a.startswith("setter=")), "set" + prop[:1].upper() + prop[1:] + ":")
        if getter in all_methods and getter not in accepted:
            continue
        side = "+" if "class" in parts else "-"
        sels = [getter] if "readonly" in parts else [getter, setter]
        methods.extend((framework, side + s) for s in sels if kept(s))
    return name, superclass, methods


def collect(root):
    classes = {}
    for top in ("Frameworks", "PrivateFrameworks"):
        base = os.path.join(root, top)
        for fw in sorted(os.listdir(base)):
            fname = fw[: -len(".framework")]
            framework = ALIASES.get(fname) if top == "PrivateFrameworks" else (None if fname in SKIPPED else fname)
            if framework is None:
                continue
            for dirpath, _, files in os.walk(os.path.join(base, fw)):
                for f in sorted(files):
                    c = f[:-2]
                    if not f.endswith(".h") or c.endswith("-Protocol") or skipped_class(c):
                        continue
                    if top == "PrivateFrameworks" and not c.startswith(PRIVATE_PREFIXES):
                        continue
                    parsed = parse_header(os.path.join(dirpath, f), framework)
                    if parsed is None or parsed[0] != c:
                        continue
                    name, superclass, methods = parsed
                    entry = classes.setdefault(name, {"super": superclass, "framework": framework, "methods": {}})
                    for fwk, sel in methods:
                        entry["methods"].setdefault(fwk, set()).add(sel)
    return classes


def render(classes):
    out = []
    for name in sorted(classes):
        c = classes[name]
        out.append(f"{name} {c['super'] or '.'} {c['framework']}")
        groups = c["methods"]
        own = groups.get(c["framework"], set())
        out.extend(sorted(own))
        for fw in sorted(groups):
            if fw != c["framework"] and groups[fw] - own:
                out.append(":" + fw)
                out.extend(sorted(groups[fw] - own))
    return "\n".join(out) + "\n"


USAGE = "usage: python tools/ios_catalog.py <iOS 12 iOS-Runtime-Headers dir> crates/appemulon-runtime/src/objc/ios_selectors.gz"


def main():
    if len(sys.argv) != 3:
        sys.exit(USAGE)
    classes = collect(sys.argv[1])
    text = render(classes)
    with gzip.GzipFile(sys.argv[2], "wb", compresslevel=9, mtime=0) as o:
        o.write(text.encode())
    sels = sum(len(s) for c in classes.values() for s in c["methods"].values())
    print(f"{len(classes)} classes, {sels} selectors, {len(text)} bytes of text, {os.path.getsize(sys.argv[2])} bytes compressed", file=sys.stderr)


if __name__ == "__main__":
    main()
