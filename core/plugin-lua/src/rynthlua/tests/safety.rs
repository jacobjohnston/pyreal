//! What a script cannot reach or do.

use super::host::{Answer, Host, Script};

/// The walk's `INTERNAL`: names of the library's own that no script's table may hold.
const REACH: &str = r#"
local INTERNAL = {}
for n in ([[U rynth hostcall compile translate traceback events resume pause fresh budget_left gave_way
  stuck number_meta paint keep_event keep_alive fire fire_legacy hear each_tick tick_end handlers watch
  engine meta_runner pawait abort current loadstring load getfenv setfenv debug io loadfile dofile
  collectgarbage newproxy execute popen]]):gmatch("%S+") do INTERNAL[n] = true end
local seen, count = {}, 0
local function look(v, path)
  local t = type(v)
  if t == "userdata" or t == "buffer" or t == "vector" then print("internal " .. path .. " is a " .. t) end
  if t ~= "table" or seen[v] then
    if t == "string" and #path < 200 and v:find("^dereth%.") then print("internal " .. path) end
    return
  end
  seen[v] = true
  count = count + 1
  local mt = getmetatable(v)
  if mt ~= nil and mt ~= "library" then print("metatable of " .. path) end
  for k, x in next, v do
    if INTERNAL[k] and path .. "." .. tostring(k) ~= "_G.coroutine.resume" then print("internal " .. path .. "." .. tostring(k)) end
    look(k, path .. ".key")
    look(rawget(v, k), path .. "." .. tostring(k))
  end
end
local views = require("views")
local hud = views.Huds.CreateHud("Walk")
hud.OnRender.Add(function() ImGui.Text("x") look(ImGui, "ImGui") end)
hud.Visible = true
local e = nil
game.OnTick.Add(function(x) e = e or x end)
sleep(500)
local items = {
  _G = _G, hud = hud, tick = e, style = ImGui.GetStyle(), texture = views.Huds.GetIconTexture(5),
  objects = game.World.GetAll(), items = game.Character.Inventory(), action = game.Actions.Sleep(1),
  queue = game.ActionQueue.Queue, skills = game.Character.Skills, vendor = game.World.Vendor,
  spells = game.Character.SpellBook, place = game.World.Get(0x80000010).Position,
}
for _, m in ipairs({ "json", "storage", "enums", "rynth.ai", "rynthlua", "views", "filesystem", "imgui" }) do
  items[m] = require(m)
end
for k, v in pairs(items) do look(v, k) end
for n in pairs(INTERNAL) do if _G[n] ~= nil or rawget(_G, n) ~= nil or os[n] ~= nil then print("internal global " .. n) end end
for _, m in ipairs({ "dereth.rynthlua.base", "dereth.rynthlua", "dereth.ubscript.base", "dereth.expr", "@self", "../x" }) do
  if pcall(require, m) then print("internal module " .. m) end
end
print("looked", count > 50)
"#;

#[test]
fn nothing_of_the_librarys_can_be_reached() {
    let mut s = Script::in_world(REACH);
    s.run(400, 100);
    assert_eq!(s.said(), ["looked\ttrue"]);
}

/// A script's own `string`, `table` and `math` are never the library's.
#[test]
fn the_library_does_not_call_what_a_script_replaced() {
    let mut s = Script::in_world(
        r#"
local out, set, get, tab = print, rawset, rawget, { string, table, math, os, coroutine }
local type, tostring, next, pcall = type, tostring, next, pcall
local trapped = nil
for _, t in next, tab do
  for k, v in next, t do
    if type(v) == "function" then
      pcall(set, t, k, function(...) trapped = trapped or k return v(...) end)
    end
  end
end
for _, k in next, { "tostring", "tonumber", "pairs", "ipairs", "select", "type", "error", "pcall", "unpack", "next", "rawget", "setmetatable" } do
  local v = _G[k]
  _G[k] = function(...) trapped = trapped or k return v(...) end
end
local hud = require("views").Huds.CreateHud("Trap")
hud.Visible = true
hud.OnRender.Add(function()
  ImGui.Text("a\nb") ImGui.TextWrapped("some words here") ImGui.InputText("t", "v") ImGui.SliderFloat("s", 0.5)
end)
game.Actions.InvokeChat("hello")
chat("line")
local j = require("json")
j.decode(j.encode({ 1, "two" }))
local n = game.Character.Name
local w = game.World.GetAll()
sleep(500)
out("trapped", tostring(trapped))
"#,
    );
    s.run(20, 100);
    assert_eq!(s.said(), ["trapped\tnil"]);
}

/// `/lua` starts and stops scripts, so no script may say it, however it is spelled.
#[test]
fn no_script_can_type_a_lua_command() {
    for line in [
        "/lua start other",
        " /LUA start other",
        "/Lua\tstart other",
        "@lua start other",
        "/\u{ff4c}\u{ff55}\u{ff41} start other",
        "/lua",
        "//lua start x",
        "/ lua start x",
    ] {
        let mut s = Script::in_world(&format!(
            "local ok, e = pcall(command, [==[{line}]==]) print(ok, e)\n\
             local a = await(game.Actions.InvokeChat([==[{line}]==])) print(a.Success)"
        ));
        s.run(20, 300);
        assert!(s.host.sent.is_empty(), "{line}: {:?}", s.host.sent);
        assert!(s.host.words.is_empty(), "{line}: {:?}", s.host.words);
    }
}

#[test]
fn what_the_player_did_not_allow_is_not_asked_again() {
    let mut host = Host::in_world();
    host.answer(
        "act.use",
        Answer::Refuse("not_allowed: the player has not allowed actions"),
    );
    let mut s = Script::on(
        host,
        "local a = await(game.Actions.ObjectUse(0x80000010)) print(a.Success, a.ErrorDetails)",
    );
    s.run(30, 200);
    let used = s.host.acts.iter().filter(|(n, _)| n == "act.use").count();
    assert_eq!(used, 1);
    let said = s.said();
    assert!(
        said[0].starts_with("false\t") && said[0].contains("not allowed"),
        "{said:?}"
    );
}

/// The player's name for the account, the folders and the clipboard are not a script's to know.
#[test]
fn what_a_script_is_not_told() {
    let mut s = Script::in_world(
        r#"
local fs, info = require("filesystem"), require("rynthlua")
print("[" .. game.AccountName .. "]", info.DataFolder, tostring(info.ScriptFolder))
print("[" .. ImGui.GetClipboardText() .. "]")
print(pcall(function() return fs.GetScript().WriteText("x.lua", "y") end))
print(pcall(function() return fs.GetData().ReadText("../other/x") end))
"#,
    );
    s.run(5, 100);
    let said = s.said();
    assert_eq!(said[0], "[]\tData/test\tScripts/test");
    assert_eq!(said[1], "[]");
    assert!(said[2].starts_with("true\tfalse"), "{said:?}");
    assert!(said[3].starts_with("true\tnil"), "{said:?}");
}
