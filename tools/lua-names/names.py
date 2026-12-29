"""The Lua window's suggestions, from RynthLua's editor definitions (RynthSuite, MIT, Copyright (c)
2025 tombohar): a line per name, its owner and a dot before it, a tab, then what it is.

    python3 -I tools/lua-names/names.py <RynthSuite>/Plugins/RynthCore.Plugin.RynthLua/Types/rynthlua.d.lua \
        > pyreal/client/crates/horizon/src/ui/panels/lua_window/names.tsv
"""

import re
import sys

# A module's class, and the name scripts give it (`local json = require("json")`).
MODULES = {
    "JsonModule": "json",
    "StorageModule": "storage",
    "FileSystemModule": "filesystem",
    "RynthAiModule": "ai",
    "InfoModule": "rynthlua",
    "ViewsModule": "views",
    "ImGui": "ImGui",
}
# What Luau and RynthLua's core give every script.
CORE = {
    "math": "abs ceil cos exp floor fmod huge log max min modf pi pow random sin sqrt tan",
    "string": "byte char find format gmatch gsub len lower match rep reverse sub upper",
    "table": "concat insert remove sort unpack",
    "os": "clock date difftime time",
    "coroutine": "create resume running status wrap yield",
    "": "assert error getmetatable ipairs next pairs pcall print rawequal rawget rawset require "
    "select setmetatable tonumber tostring type unpack xpcall",
}
DEEP = 3


def main(path):
    members, parents, local, fields = {}, {}, {}, {}
    found = {}
    cls = kind = None
    enum = None
    globals_ = {}
    for line in open(path, encoding="utf-8"):
        line = line.rstrip()
        if enum is not None:
            m = re.match(r"\s+(\w+)\s*=", line)
            if m:
                found[f"{enum}.{m[1]}"] = "value"
            if line.startswith("}"):
                enum = None
            continue
        if m := re.match(r"---@class ([\w.]+)(?:\s*:\s*([\w.]+))?", line):
            cls = m[1].removeprefix("RynthLua.")
            members.setdefault(cls, {})
            if m[2]:
                parents[cls] = m[2].removeprefix("RynthLua.")
        elif m := re.match(r"---@field (\w+)\??\s+(\S+)", line):
            if cls:
                members[cls][m[1]] = m[2]
        elif m := re.match(r"---@type ([\w.]+)", line):
            kind = m[1].removeprefix("RynthLua.")
        elif m := re.match(r"local (\w+) = \{\}", line):
            local[m[1]] = cls
        elif m := re.match(r"function (\w+)\(", line):
            found[m[1]] = "function"
        elif m := re.match(r"function (\w+)[.:](\w+)\(", line):
            if m[1] in local:
                members[local[m[1]]][m[2]] = "fun"
            else:
                found[f"{m[1]}.{m[2]}"] = "function"
        elif m := re.match(r"(\w+) = \{(\})?$", line):
            globals_[m[1]] = kind or cls
            found[m[1]] = "table"
            if not m[2]:
                enum = m[1]
        elif m := re.match(r"(\w+) = (\w+)$", line):
            found[m[1]] = "table"
        if not line.startswith("---"):
            kind = None
            if line:
                cls = None

    def all_members(c):
        out = dict(all_members(parents[c])) if c in parents else {}
        out.update(members.get(c, {}))
        return out

    def add(owner, c, deep):
        for name, t in all_members(c).items():
            t = t.removeprefix("RynthLua.")
            called = t.startswith("fun")
            inner = members.get(t) is not None and not called
            found[f"{owner}.{name}"] = "function" if called else "table" if inner else "value"
            if inner and t != c and deep > 1:
                add(f"{owner}.{name}", t, deep - 1)

    for name, c in globals_.items():
        if c:
            add(name, c, DEEP)
    for c, name in MODULES.items():
        found.setdefault(name, "table")
        add(name, c, 2)
    for owner, names in CORE.items():
        if owner:
            found[owner] = "table"
        for n in names.split():
            is_value = n in ("huge", "pi")
            found.setdefault(f"{owner}.{n}" if owner else n, "value" if is_value else "function")
    for name in sorted(found):
        print(f"{name}\t{found[name]}")


main(sys.argv[1])
