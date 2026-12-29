-- Looks for each name RynthLua documents (`names.txt`, from its `Types/*.lua`), on an example of
-- each class, and prints `missing Class.Name` for those that answer nothing. Optional names, whose
-- value may be nil, are read and must not raise.

local views, imgui = require("views"), require("imgui")
local heard = {}
local function hears(class, event)
  event.Add(function(e) heard[class] = heard[class] or e end)
end
local ch, w = game.Character, game.World
local enchantment = ch.Enchantments()[1]
hears("StateChangedArgs", game.OnStateChanged)
hears("ObjectCreatedArgs", w.OnObjectCreated)
hears("ObjectReleasedArgs", w.OnObjectReleased)
hears("ChatTextArgs", w.OnChatText)
hears("ChatInputArgs", w.OnChatInput)
hears("ContainerArgs", w.OnContainerOpened)
hears("SelectedArgs", w.OnSelected)
hears("PositionChangedArgs", w.Get(0x80000010).OnPositionChanged)
hears("VitalChangedArgs", ch.OnVitalChanged)
hears("DeathArgs", ch.OnDeath)
hears("CombatModeChangedArgs", ch.OnCombatModeChanged)
hears("EnchantmentsChangedArgs", ch.OnEnchantmentsChanged)
hears("LevelChangedArgs", ch.OnLevelChanged)
hears("VitaeChangedArgs", ch.OnVitaeChanged)
hears("TotalExperienceChangedArgs", ch.OnTotalExperienceChanged)
hears("LuminanceChangedArgs", ch.OnAvailableLuminanceChanged)
hears("TradeArgs", ch.Trade.OnStarted)
local ai = require("rynth.ai")
ai.SetHealHandler(function() end)
ai.SetAttackHandler(function(c)
  heard.CombatContext, heard.CombatMonster, heard.CombatLast, heard.CombatPending = c, c.monsters[1], c.last, c.pending
end)

function walk()
  local a = game.Actions
  local drudge, sword = w.Get(0x80000010), w.Get(0x80000001)
  local action = a.Sleep(1)
  local empty = {}
  local on = game.OnTick
  local one = {
    globals = _G, EnumValue = SkillId.MeleeDefense, Me = me, V1RynthAi = RynthAi, EmptyArgs = empty,
    Game = game, Capabilities = game.Capabilities, Position = drudge.Position,
    ServerPosition = drudge.ServerPosition, WorldObject = drudge, World = w, Vendor = w.Vendor,
    VendorItem = w.Vendor.Items[1], Vital = ch.Vitals.Health, Vitals = ch.Vitals,
    Skill = ch.Skills[SkillId.WarMagic], Skills = ch.Skills, Attribute = ch.Attributes.Strength,
    Attributes = ch.Attributes, Enchantment = enchantment, SpellBook = ch.SpellBook,
    Prompt = ch.LastPrompt, Character = ch, Trade = ch.Trade, ActionOptions = ActionOptions.new(),
    Action = action, ObjectAction = a.ObjectUseOn(sword, drudge), MoveAction = a.ObjectMove(sword, ch.Id, 0, false),
    SplitAction = a.ObjectSplit(0x80000002, ch.Id, 10, 0), WieldAction = a.ObjectWield(sword, 1),
    CastSpellAction = a.CastSpell(2, ch.Id), CombatModeAction = a.SetCombatMode(CombatMode.Magic),
    SleepAction = action, InvokeChatAction = a.InvokeChat("hello"), RunAllOrderedAction = a.RunAllOrdered({ a.Blank() }),
    ActionSummary = game.ActionQueue.Queue[1], Actions = a, ActionOptionsType = ActionOptions,
    ActionQueue = game.ActionQueue, JsonModule = require("json"), Storage = require("storage"),
    StorageModule = require("storage"), FileAccess = require("filesystem").GetData(),
    FileSystemModule = require("filesystem"), RynthAiModule = ai, CombatHookInfo = ai.CombatHook,
    InfoModule = require("rynthlua"),
    Vector2 = Vector2(1, 2), Vector4 = Vector4(1, 2, 3, 4), Vector2Global = Vector2, Vector4Global = Vector4,
    Hud = views.Huds.CreateHud("Names"), HudManager = views.Huds,
    IconTexture = views.Huds.GetIconTexture(1), ViewsModule = views, ImGuiStyle = imgui.GetStyle(), ImGui = imgui,
  }
  for class, e in pairs(heard) do one[class] = e end
  for line in NAMES:gmatch("[^\n]+") do
    local class, names = line:match("^(%S+): ?(.*)$")
    local v = one[class]
    if class:find("^Event%.") then v = on end
    if class:find("^Enum%.") then v = _G[class:sub(6)] end
    if v == nil then
      print("missing " .. class)
    else
      for name in names:gmatch("%S+") do
        if name:sub(1, 1) ~= "[" then
          local ok, got = pcall(function() return v[(name:gsub("%?$", ""))] end)
          if not ok then print("raised " .. class .. "." .. name .. ": " .. tostring(got))
          elseif got == nil and name:sub(-1) ~= "?" then print("missing " .. class .. "." .. name) end
        end
      end
    end
  end
  print("walked")
end
