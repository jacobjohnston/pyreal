-- `dereth.rynthlua.api`: a script's globals: `game`, the enums, `json`, and RynthLua's first
-- interface (`me`, `meta`, `expr`, `getvar`, `Settings`, `RynthAi`, `chat`, `command`, `on`).

local _, _, _, rynth = ...
local B = require("dereth.rynthlua.base")
local E = require("dereth.rynthlua.enums")
local fail, read = B.fail, B.read

local DAMAGE = { slash = 1, pierce = 2, bludgeon = 4, cold = 8, fire = 16, acid = 32, lightning = 64, nether = 1024 }

-- The enums a source names, put on `g` before it runs.
local function enums_for(g)
	local names = E.names()
	return function(text)
		for i = #names, 1, -1 do
			if string.find(text, names[i], 1, true) ~= nil then
				local name = table.remove(names, i)
				if rawget(g, name) == nil then
					rawset(g, name, E.table(name))
				end
			end
		end
	end
end

local function joined(...)
	local parts = table.pack(...)
	for i = 1, parts.n do
		parts[i] = tostring(parts[i])
	end
	return table.concat(parts, " ", 1, parts.n)
end

-- The first interface's events, each heard once a script asks for it.
local function heard(ctx)
	local hear, fire = B.hear, rynth.fire_legacy
	local last_line, last_at = "", -math.huge
	local HEAR = {
		chat = function()
			hear("chat.line", function(e)
				fire("chat", tostring(e.text or ""), e.type or 0)
			end)
		end,
		target = function()
			hear("world.selection_changed", function(e)
				fire("target", e.id or 0, e.previous or 0)
			end)
		end,
		combatmode = function()
			ctx.v1.combatmode = true
		end,
		objectcreated = function()
			hear("world.object_created", function(e)
				fire("objectcreated", e.id)
			end)
		end,
		objectdeleted = function()
			hear("world.object_removed", function(e)
				fire("objectdeleted", e.id)
			end)
		end,
		health = function()
			hear("combat.health", function(e)
				local ok, h = pcall(B.host, "object.health", e.id)
				h = ok and type(h) == "table" and h or {}
				fire("health", e.id, e.fraction or 0, h.current or 0, h.max or 0)
			end)
		end,
		kill = function()
			hear("chat.line", function(e)
				last_line, last_at = tostring(e.text or ""), rynth.clock()
			end)
			hear("combat.kill", function(e)
				if e.own then
					local name = tostring(e.name or "")
					local told = rynth.clock() - last_at < 1000 and string.find(last_line, name, 1, true) ~= nil
					fire("kill", told and last_line or string.format("You killed %s!", name))
				end
			end)
		end,
		enchantmentadded = function()
			hear("character.enchantment_added", function(e)
				fire("enchantmentadded", e.spell, e.remaining or -1)
			end)
		end,
		enchantmentremoved = function()
			hear("character.enchantment_removed", function(e)
				fire("enchantmentremoved", e.spell)
			end)
		end,
		vendoropen = function()
			hear("commerce.vendor_opened", function(e)
				fire("vendoropen", e.id)
			end)
		end,
		vendorclose = function()
			hear("commerce.vendor_closed", function(e)
				fire("vendorclose", e.id or 0)
			end)
		end,
	}
	local function damage()
		hear("combat.damage", function(e)
			fire(e.side == "dealt" and "damagedealt" or "damagetaken", e.amount or 0, DAMAGE[e.type] or 0, e.critical == true)
		end)
	end
	HEAR.damagedealt, HEAR.damagetaken = damage, damage
	rynth.hear = function(name)
		local f = HEAR[name]
		if f ~= nil then
			if f == damage then
				HEAR.damagedealt, HEAR.damagetaken = nil, nil
			end
			HEAR[name] = nil
			f()
		end
	end
end

local function first_interface(ctx, g)
	g.chat = function(...)
		ctx.show(joined(...))
	end
	g.command = function(...)
		local text = B.trim(joined(...))
		if text ~= "" then
			ctx.say(text)
		end
	end
	g.expr = function(text)
		return ctx.evaluate(B.str(text))
	end

	-- `meta.name(...)`: the expression `name[...]`, each text quoted as it is.
	local function call(name, ...)
		local args = table.pack(...)
		for i = 1, args.n do
			local v = args[i]
			if type(v) == "boolean" then
				args[i] = v and "1" or "0"
			elseif type(v) == "number" then
				args[i] = tostring(v)
			elseif v == nil then
				args[i] = ""
			else
				args[i] = "`" .. string.gsub(tostring(v), "`", "'") .. "`"
			end
		end
		return ctx.evaluate(string.format("%s[%s]", name, table.concat(args, ",", 1, args.n)))
	end
	g.getvar = function(...)
		return call("getvar", ...)
	end
	g.setvar = function(...)
		return call("setvar", ...)
	end
	g.meta = setmetatable({}, B.meta({
		__index = function(_, name)
			if type(name) ~= "string" or name == "" then
				return nil
			end
			return function(...)
				return call(name, ...)
			end
		end,
	}))

	local ch = ctx.character
	local ME = {
		name = function()
			return ch.Name
		end,
		id = ctx.player,
		landcell = function()
			local p = ctx.position(ctx.player())
			return p and p.cell or 0
		end,
		coords = function()
			return ctx.evaluate("coordinatetostring[getplayercoordinates[]]")
		end,
	}
	for _, v in ipairs({ "Health", "Stamina", "Mana" }) do
		ME[string.lower(v)] = function()
			return ch[v]
		end
		ME["max" .. string.lower(v)] = function()
			return ch["Max" .. v]
		end
	end
	g.me = setmetatable({}, B.meta({
		__index = function(_, key)
			local f = ME[string.lower(B.str(key))]
			if f == nil then
				return nil
			end
			return f()
		end,
	}))

	g.Settings = setmetatable({}, B.meta({
		__index = function(_, key)
			return ctx.setting(B.str(key))
		end,
		__newindex = function(_, key, v)
			if type(v) == "boolean" then
				v = v and "1" or "0"
			end
			if not ctx.set_setting(B.str(key), B.str(v)) then
				fail("Settings.%s: no such setting", B.str(key))
			end
		end,
	}))

	-- Its methods are called with a colon.
	local function at(axis)
		return function()
			local p = ctx.position(ctx.player())
			return p and p[axis] or 0
		end
	end
	g.RynthAi = {
		GoTo = function(_, ns, ew)
			ns, ew = ctx.coordinate(ns, "N", "S"), ctx.coordinate(ew, "E", "W")
			ctx.go_to(ns, ew)
			ctx.show(string.format("Going to %.2f%s, %.2f%s", math.abs(ns), ns < 0 and "S" or "N", math.abs(ew), ew < 0 and "W" or "E"))
		end,
		Stop = function()
			ctx.stop_moving()
		end,
		UsePortal = function(_, name)
			name = B.str(name)
			local id = ctx.nearest(name, true)
			if id == nil then
				rynth.say(string.format("UsePortal: no portal or NPC named like '%s' nearby.", name))
				return false
			end
			ctx.game.Actions.ObjectUse(id)
			return true
		end,
		GetDistance = function(_, name)
			local id, away = ctx.nearest(B.str(name), false)
			return id ~= nil and away or -1
		end,
		GetPlayerNS = at("ns"),
		GetPlayerEW = at("ew"),
		GetPlayerZ = at("z"),
		IsPathClear = function(_, v)
			local id = B.id(v)
			if id == 0 and type(v) == "string" then
				id = ctx.nearest(v, false) or 0
			end
			if id == 0 then
				fail("IsPathClear(target): no target by that name or id")
			end
			return ctx.path_clear(id)
		end,
	}
end

local OPTIONS_META = B.meta({
	__tostring = function()
		return "ActionOptions"
	end,
})

-- Put the script's globals on `g`; answers what the scheduler asks of them.
return function(g, run)
	local ctx = { name = run.name, run = run, polls = {}, v1 = {} }
	require("dereth.rynthlua.world")(ctx)
	require("dereth.rynthlua.character")(ctx)
	require("dereth.rynthlua.speech")(ctx)
	require("dereth.rynthlua.actions")(ctx)
	require("dereth.rynthlua.modules")(ctx)
	require("dereth.rynthlua.imgui")(ctx)
	heard(ctx)
	first_interface(ctx, g)
	g.game = ctx.game
	g.json = ctx.json
	g.await = ctx.await
	g.Vector2, g.Vector4, g.ImGui = E.Vector2, E.Vector4, ctx.imgui
	local function options()
		return setmetatable({ SkipChecks = false }, OPTIONS_META)
	end
	g.ActionOptions = setmetatable({ new = options, __new = options }, B.meta({
		__call = options,
		__tostring = OPTIONS_META.__tostring,
	}))
	return {
		names = enums_for(g),
		ending = function()
			return B.handlers(ctx.script_end)
		end,
	}
end
