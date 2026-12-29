-- `dereth.rynthlua.world`: `game` itself, `game.World`, its objects, the vendor and the events of
-- the world and the chat.

local _, _, _, rynth = ...
local B = require("dereth.rynthlua.base")
local E = require("dereth.rynthlua.enums")
local fail, read, host = B.fail, B.read, B.host
local subscribe, D_commands = on, commands
local WORDS = { InGame = true }

-- Hear a host event; a host without it says nothing.
local function hear(name, fn)
	pcall(subscribe, name, function(e)
		fn(e or {})
	end)
end
B.hear = hear

-- The number `Decal` gives what an object's public description says, past every property's own.
local EXTRA = 0x0D000000
local OWN_INT = {
	[4] = EXTRA + 13, [9] = EXTRA + 14, [10] = EXTRA + 11, [11] = EXTRA + 7, [12] = EXTRA + 6, [18] = EXTRA + 16,
	[50] = EXTRA + 17, [51] = EXTRA + 15,
}
local OWN_FIELD = { [94] = "target_type", [95] = "radar_color", [133] = "radar_behavior" }

return function(ctx)
	local world, game = {}, {}
	ctx.world, ctx.game = world, game

	-- Reads ------------------------------------------------------------------------------------

	function ctx.player()
		return read("player.get", "id") or 0
	end

	local function get(id, field)
		return read("object.get", id, field)
	end
	ctx.get = get

	local function int(id, key)
		local v = read("object.int", id, key)
		if v == nil and OWN_INT[key] ~= nil then
			v = read("object.int", id, OWN_INT[key])
		end
		if v == nil and OWN_FIELD[key] ~= nil then
			v = get(id, OWN_FIELD[key])
		end
		return v
	end
	ctx.int = int

	local function find(filter)
		return read("world.find", filter) or {}
	end
	ctx.find = find

	local function position(id)
		local p = id ~= 0 and get(id, "position") or nil
		return type(p) == "table" and p.cell ~= nil and p.cell ~= 0 and p or nil
	end
	ctx.position = position

	-- Meters across landblocks, each 192 m a side.
	local function apart(a, b, flat)
		local dx = (bit32.extract(a.cell, 24, 8) - bit32.extract(b.cell, 24, 8)) * 192 + a.x - b.x
		local dy = (bit32.extract(a.cell, 16, 8) - bit32.extract(b.cell, 16, 8)) * 192 + a.y - b.y
		local dz = flat and 0 or a.z - b.z
		return math.sqrt(dx * dx + dy * dy + dz * dz)
	end
	ctx.apart = apart

	local CONTAINER = 0x200

	-- What `id` holds directly: its items, or its side packs.
	local function children(id, packs)
		local list = {}
		for _, c in ipairs(id ~= 0 and find({ container = id }) or {}) do
			local is = bit32.btest(get(c, "type") or 0, CONTAINER)
			if is == packs then
				table.insert(list, c)
			end
		end
		return list
	end
	ctx.children = children

	local function wielded(id)
		return id ~= 0 and find({ wielder = id }) or {}
	end
	ctx.wielded = wielded

	-- Every item in the player's packs, the packs among them; not what is worn.
	function ctx.pack_ids(only_packs)
		local me = ctx.player()
		local packs = children(me, true)
		if only_packs then
			return packs
		end
		local list = children(me, false)
		for _, p in ipairs(packs) do
			table.insert(list, p)
		end
		for _, p in ipairs(packs) do
			for _, c in ipairs(find({ container = p })) do
				table.insert(list, c)
			end
		end
		return list
	end

	-- Everything the player has.
	local function inventory()
		local list, seen = ctx.pack_ids(false), {}
		for _, id in ipairs(list) do
			seen[id] = true
		end
		for _, id in ipairs(wielded(ctx.player())) do
			if not seen[id] then
				table.insert(list, id)
			end
		end
		return list
	end
	ctx.inventory = inventory

	-- Whether `id` is in the player's packs or worn.
	function ctx.owned(id)
		return table.find(read("inventory.items") or {}, id) ~= nil
	end

	function ctx.exists(id)
		return id ~= 0 and read("object.exists", id) == true
	end

	-- Objects ----------------------------------------------------------------------------------

	local objects = setmetatable({}, { __mode = "v" }) -- by id
	local events = {} -- an object's own events, by id and name
	local bound = setmetatable({}, { __mode = "k" }) -- an object's methods, once asked for
	local wrap

	local function wrap_all(ids)
		local list = {}
		for _, id in ipairs(ids) do
			local o = wrap(id)
			if o ~= nil then
				table.insert(list, o)
			end
		end
		return B.list(list)
	end
	ctx.wrap_all = wrap_all

	local function layered(spells, enchantments)
		local list = {}
		for _, s in ipairs(spells or {}) do
			if (s >= 0x80000000) == enchantments then
				table.insert(list, { Id = bit32.band(s, 0x7FFFFFFF) })
			end
		end
		return B.list(list)
	end

	local function all_items(id)
		local list = children(id, false)
		for _, p in ipairs(children(id, true)) do
			for _, c in ipairs(children(p, false)) do
				table.insert(list, c)
			end
		end
		return list
	end

	local function place_of(v)
		local cell, frame = type(v) == "table" and rawget(v, "Landcell"), type(v) == "table" and rawget(v, "Frame")
		local o = type(frame) == "table" and rawget(frame, "Origin")
		if type(cell) ~= "number" or type(o) ~= "table" then
			return nil
		end
		return { cell = cell, x = B.num(rawget(o, "X")), y = B.num(rawget(o, "Y")), z = B.num(rawget(o, "Z")) }
	end
	local function place_apart(name, flat)
		return function(a, b)
			local p, q = place_of(a), place_of(b)
			if p == nil or q == nil then
				fail("%s(position) needs a Position (wo.ServerPosition)", name)
			end
			return apart(p, q, flat)
		end
	end
	local place_methods = { DistanceTo2D = place_apart("DistanceTo2D", true), DistanceTo3D = place_apart("DistanceTo3D", false) }
	local place_meta = B.meta({
		__index = function(_, key)
			return place_methods[key]
		end,
		__tostring = function(self)
			local p = place_of(self)
			if p == nil then
				return "Position"
			end
			return string.format("Position 0x%08X [%.2f %.2f %.2f]", p.cell, p.x, p.y, p.z)
		end,
	})

	local function server_position(id)
		local p = position(id)
		if p == nil then
			return nil
		end
		local half = -(p.heading or 0) * math.pi / 360
		return setmetatable({
			Landcell = p.cell,
			Frame = {
				Origin = { X = p.x, Y = p.y, Z = p.z },
				Orientation = { W = math.cos(half), X = 0, Y = 0, Z = math.sin(half) },
			},
		}, place_meta)
	end

	local function map_position(id)
		local p = position(id)
		return p and { Landcell = p.cell, X = p.x, Y = p.y, Z = p.z, NS = p.ns, EW = p.ew } or nil
	end

	local function topmost(id)
		for _ = 1, 8 do
			local up = get(id, "container") or get(id, "wielder")
			if up == nil or up == 0 or up == id then
				break
			end
			id = up
		end
		return id
	end

	local moves = {} -- the last place told of the objects watched

	local function object_event(id, name)
		local mine = events[id]
		if mine == nil then
			mine = {}
			events[id] = mine
		end
		if mine[name] == nil then
			mine[name] = B.event(string.format("WorldObject.%s:%d", name, id))
		end
		if name == "OnPositionChanged" and moves[id] == nil then
			moves[id] = position(id)
		end
		return mine[name]
	end

	local function own(name)
		return function(id)
			return id == ctx.player() and ctx.character[name] or {}
		end
	end
	local function prop(key)
		return function(id)
			return int(id, key) or 0
		end
	end

	local FIELDS = {
		Name = function(id)
			return get(id, "name") or ""
		end,
		WeenieClassId = function(id)
			return get(id, "wcid") or 0
		end,
		ObjectClass = function(id)
			return ctx.class(id)
		end,
		ObjectClassName = function(id)
			return E.name("ObjectClass", ctx.class(id))
		end,
		ObjectType = function(id)
			return E.typed("ObjectType", get(id, "type") or 0)
		end,
		ValidWieldedLocations = prop(9),
		ClothingPriority = prop(4),
		Material = prop(131),
		AmmoType = prop(50),
		TargetType = prop(94),
		CombatUse = prop(51),
		RadarColor = prop(95),
		RadarBehavior = prop(133),
		IconEffects = prop(18),
		ObjectDescriptionFlag = prop(EXTRA + 23),
		PhysicsState = function(id)
			return get(id, "physics_state") or 0
		end,
		CombatMode = function(id)
			if id == ctx.player() then
				return ctx.character.CombatMode
			end
			return int(id, 40) or 0
		end,
		SpellId = function(id)
			local spell = read("object.did", id, 28) or 0
			if spell == 0 then
				spell = int(id, EXTRA + 8) or 0
			end
			if spell == 0 then
				for _, s in ipairs(get(id, "spells") or {}) do
					if s < 0x80000000 then
						return s
					end
				end
			end
			return spell
		end,
		SpellIds = function(id)
			return layered(get(id, "spells"), false)
		end,
		EnchantmentIds = function(id)
			if id == ctx.player() then
				local list = {}
				for _, e in ipairs(read("player.get", "enchantments") or {}) do
					table.insert(list, { Id = e.spell })
				end
				return B.list(list)
			end
			return layered(get(id, "spells"), true)
		end,
		ItemIds = function(id)
			return B.list(children(id, false))
		end,
		Items = function(id)
			return wrap_all(children(id, false))
		end,
		ContainerIds = function(id)
			return B.list(children(id, true))
		end,
		Containers = function(id)
			return wrap_all(children(id, true))
		end,
		AllItemIds = function(id)
			return B.list(all_items(id))
		end,
		AllItems = function(id)
			return wrap_all(all_items(id))
		end,
		EquipmentIds = function(id)
			return B.list(wielded(id))
		end,
		Equipment = function(id)
			return wrap_all(wielded(id))
		end,
		ServerPosition = server_position,
		Position = map_position,
		Vitals = own("Vitals"),
		Skills = own("Skills"),
		Attributes = own("Attributes"),
		OnPositionChanged = function(id)
			return object_event(id, "OnPositionChanged")
		end,
		OnDestroyed = function(id)
			return object_event(id, "OnDestroyed")
		end,
		ContainerId = function(id)
			return get(id, "container") or 0
		end,
		WielderId = function(id)
			return get(id, "wielder") or 0
		end,
		Container = function(id)
			return wrap(get(id, "container") or 0)
		end,
		Wielder = function(id)
			return wrap(get(id, "wielder") or 0)
		end,
		CurrentWieldedLocation = function(id)
			return get(id, "slot") or int(id, 10) or 0
		end,
		Burden = prop(5),
		StackSize = function(id)
			return ctx.stack(id)
		end,
		HasAppraisalData = function(id)
			return get(id, "appraised") == true
		end,
	}

	function ctx.stack(id)
		return math.max(1, get(id, "stack") or int(id, 12) or 1)
	end

	-- Methods.
	local function property_id(v, name)
		local n = v ~= nil and B.num(v, -1) or -1
		if n < 0 then
			fail("%s(propertyId [, default]) needs a property id number, e.g. wo:%s(5)", name, name)
		end
		return math.floor(n)
	end

	local OPS = {
		StringId = "object.string", FloatId = "object.float", BoolId = "object.bool", DataId = "object.did",
		Int64Id = "object.int64", InstanceId = "object.iid",
	}

	local function reader(name, op, missing)
		return function(_, id)
			return function(key, ...)
				key = property_id(key, name)
				local v
				if op == "object.int" then
					v = int(id, key)
				else
					v = read(op, id, key)
				end
				if v ~= nil then
					return v
				end
				if select("#", ...) > 0 then
					return (...)
				end
				return missing
			end
		end
	end

	-- `wo:Value(key)`: the property's own value and what stands for a missing one.
	local function value(id, key, name)
		local kind, n = B.enum(key)
		if kind ~= nil then
			local op = OPS[kind]
			if op == nil then
				fail("%s(key): %s isn't a property id (use IntId, Int64Id, FloatId, StringId, BoolId, DataId or InstanceId)", name, kind)
			end
			local v = read(op, id, n)
			if kind == "StringId" then
				return v, ""
			elseif kind == "BoolId" then
				return v, false
			end
			if kind == "InstanceId" and v == 0 then
				v = nil
			end
			return v, 0
		end
		if type(key) == "number" then
			return int(id, key), 0
		end
		fail("%s(key [, default]) needs a property id, e.g. wo:%s(IntId.Value) or wo:%s(StringId.Name)", name, name, name)
		return nil
	end

	local function distance(name, flat)
		return function(_, id)
			return function(other)
				local to = B.id(other)
				if to == 0 then
					fail("%s(other) needs a WorldObject or an object id", name)
				end
				local a, b = position(id), position(to)
				if a == nil or b == nil then
					return math.huge
				end
				return apart(a, b, flat)
			end
		end
	end

	local METHODS = {
		IntValue = reader("IntValue", "object.int", 0),
		Int64Value = reader("Int64Value", "object.int64", 0),
		FloatValue = reader("FloatValue", "object.float", 0),
		StringValue = reader("StringValue", "object.string", ""),
		BoolValue = reader("BoolValue", "object.bool", false),
		DataValue = reader("DataValue", "object.did", 0),
		DistanceTo = distance("DistanceTo", false),
		DistanceTo3D = distance("DistanceTo3D", false),
		DistanceTo2D = distance("DistanceTo2D", true),
		DistanceTo2d = distance("DistanceTo2d", true),
		Value = function(_, id)
			return function(key, ...)
				if key == nil then
					return int(id, 19) or 0
				end
				local v, missing = value(id, key, "Value")
				if v ~= nil then
					return v
				end
				if select("#", ...) > 0 then
					return (...)
				end
				return missing
			end
		end,
		HasValue = function(_, id)
			return function(key)
				return value(id, key, "HasValue") ~= nil
			end
		end,
		GetTopmostParent = function(_, id)
			return function()
				return wrap(topmost(id))
			end
		end,
	}
	ctx.object_methods = METHODS

	local object_meta = B.meta({
		__index = function(self, key)
			local id = rawget(self, "Id")
			if type(id) ~= "number" then
				return nil
			end
			local f = FIELDS[key]
			if f ~= nil then
				return f(id)
			end
			local make = METHODS[key]
			if make == nil then
				return nil
			end
			local mine = bound[self]
			if mine == nil then
				mine = {}
				bound[self] = mine
			end
			if mine[key] == nil then
				mine[key] = B.either(self, make(self, id))
			end
			return mine[key]
		end,
		__tostring = function(self)
			local id = B.id(self)
			return string.format("%s [0x%08X]", get(id, "name") or "?", id)
		end,
		__eq = function(a, b)
			local x = B.id(a)
			return x ~= 0 and x == B.id(b)
		end,
	})

	function wrap(id)
		if id == nil or id == 0 then
			return nil
		end
		local o = objects[id]
		if o == nil or rawget(o, "Id") ~= id then
			o = setmetatable({ Id = id, __rynth_object = true }, object_meta)
			objects[id] = o
		end
		return o
	end
	ctx.wrap = wrap

	-- The object's class, named from the item's own words where the host has no finer one.
	function ctx.class(id)
		return get(id, "class_id") or 0
	end

	-- Filters ----------------------------------------------------------------------------------

	-- What a World filter asks: what the host finds by, and a test of an object's table.
	local function parse(v, name)
		if v == nil then
			return {}, nil
		end
		local kind, n = B.enum(v)
		if type(v) == "number" then
			return { class = math.floor(v) }, nil
		elseif type(v) == "string" then
			local d = E.def("ObjectClass")
			for _, m in ipairs(d.list) do
				if m[1] == v then
					return { class = m[2] }, nil
				end
			end
			return { name_contains = v }, nil
		elseif type(v) == "function" then
			return {}, v
		elseif kind == "ObjectType" then
			if n == 0 then
				fail("World.%s(ObjectType): pick at least one ObjectType flag", name)
			end
			return {}, function(o)
				return bit32.band(get(o.Id, "type") or 0, n) == n
			end
		end
		fail("World.%s(filter): the filter is a name, an ObjectClass, an ObjectType or a function(wo) returning true/false, not a %s", name, type(v))
		return nil
	end

	local function landscape(id, me)
		return id ~= me and get(id, "container") == nil and get(id, "wielder") == nil and position(id) ~= nil
	end

	local function collect(ids, test)
		local list = {}
		for _, id in ipairs(ids) do
			local o = wrap(id)
			if o ~= nil and (test == nil or test(o)) then
				table.insert(list, o)
			end
		end
		return list
	end

	local function id_arg(v, name)
		local id = B.id(v)
		if id == 0 and v ~= nil and type(v) ~= "number" then
			local t = B.trim(type(v) == "table" and "table" or tostring(v))
			local hex = string.match(t, "^0[xX](%x+)$")
			id = hex and tonumber(hex, 16) or tonumber(string.match(t, "^%d+$") or "0") or 0
			if id == 0 then
				fail("World.%s: '%s' isn't an object id", name, t)
			end
		end
		return id
	end

	B.methods(world, {
		Get = function(v)
			local id = id_arg(v, "Get(id)")
			return ctx.exists(id) and wrap(id) or nil
		end,
		TryGet = function(v)
			local id = id_arg(v, "TryGet(id)")
			if ctx.exists(id) then
				return true, wrap(id)
			end
			return false, nil
		end,
		Exists = function(v)
			return ctx.exists(id_arg(v, "Exists(id)"))
		end,
		GetAll = function(filter)
			local by, test = parse(filter, "GetAll")
			return collect(find(by), test)
		end,
		GetLandscape = function(filter)
			local by, test = parse(filter, "GetLandscape")
			local me, ids = ctx.player(), {}
			for _, id in ipairs(find(by)) do
				if landscape(id, me) then
					table.insert(ids, id)
				end
			end
			return collect(ids, test)
		end,
		GetInventory = function(filter)
			local by, test = parse(filter, "GetInventory")
			local ids = inventory()
			if next(by) ~= nil then
				local match, kept = {}, {}
				for _, id in ipairs(find(by)) do
					match[id] = true
				end
				for _, id in ipairs(ids) do
					if match[id] then
						table.insert(kept, id)
					end
				end
				ids = kept
			end
			return collect(ids, test)
		end,
		GetNearest = function(filter, kind)
			local by, test = parse(filter, "GetNearest")
			local flat = kind ~= nil and B.num(kind, 1) == 0
			local me = ctx.player()
			local from = position(me)
			if from == nil then
				return nil
			end
			local near = {}
			for _, id in ipairs(find(by)) do
				local p = landscape(id, me) and position(id)
				if p then
					table.insert(near, { id = id, away = apart(from, p, flat) })
				end
			end
			table.sort(near, function(a, b)
				if a.away ~= b.away then
					return a.away < b.away
				end
				return a.id < b.id
			end)
			for _, n in ipairs(near) do
				local o = wrap(n.id)
				if test == nil or test(o) then
					return o
				end
			end
			return nil
		end,
	})

	-- The world's events -----------------------------------------------------------------------

	local function event(owner, key, name, watch)
		owner[name] = B.event(key .. name, watch)
		return owner[name]
	end

	event(world, "World.", "OnObjectCreated", function()
		hear("world.object_created", function(e)
			B.fire(world.OnObjectCreated, { ObjectId = e.id, Object = wrap(e.id) })
		end)
	end)
	event(world, "World.", "OnObjectReleased")
	event(world, "World.", "OnSelected", function()
		hear("world.selection_changed", function(e)
			B.fire(world.OnSelected, { ObjectId = e.id or 0, PreviousId = e.previous or 0, Object = wrap(e.id or 0) })
		end)
	end)
	world.OnObjectSelected = world.OnSelected
	event(world, "World.", "OnTick")

	-- The script may hold its events' tables, so the library fires the ones it made.
	local released = world.OnObjectReleased
	local world_tick = world.OnTick
	hear("world.object_removed", function(e)
		B.fire(released, { ObjectId = e.id })
		local mine = events[e.id]
		events[e.id], moves[e.id], objects[e.id] = nil, nil, nil
		if mine ~= nil and mine.OnDestroyed ~= nil then
			B.fire(mine.OnDestroyed, { ObjectId = e.id })
		end
	end)

	local function poll_places()
		for id, mine in pairs(events) do
			local e = mine.OnPositionChanged
			if e ~= nil and B.heard(e) then
				local p, was = position(id), moves[id]
				if p ~= nil then
					moves[id] = p
					if was ~= nil and (was.cell ~= p.cell or was.x ~= p.x or was.y ~= p.y or was.z ~= p.z) then
						B.fire(e, { Weenie = wrap(id), Position = server_position(id) })
					end
				end
			end
		end
	end

	-- The container on the ground that is open.
	event(world, "World.", "OnContainerOpened")
	event(world, "World.", "OnContainerClosed")
	local opened, closed = world.OnContainerOpened, world.OnContainerClosed
	local open_now = nil
	local function poll_container()
		if not (B.heard(opened) or B.heard(closed)) then
			open_now = nil
			return
		end
		local id = read("inventory.open_container") or 0
		if open_now == nil then
			open_now = id
		elseif id ~= open_now then
			local was = open_now
			open_now = id
			if was ~= 0 then
				B.fire(closed, { Container = wrap(was) })
			end
			if id ~= 0 then
				B.fire(opened, { Container = wrap(id) })
			end
		end
	end

	-- Chat -------------------------------------------------------------------------------------

	local ROOMS = {
		allegiance = 1, general = 2, trade = 3, lfg = 4, roleplay = 5, olthoi = 6, society = 7, ["celestial hand"] = 8,
		["eldrytch web"] = 9, ["radiant blood"] = 10,
	}

	-- Who a line is from and what it says: `name, id, body, whether it is a tell`.
	local function sender(line)
		local at, last = string.find(line, ' tells you, "', 1, true)
		local tell = at ~= nil and at > 1
		if not tell then
			at, last = string.find(line, ' says, "', 1, true)
			if at == nil or at <= 1 then
				return "", 0, line, false
			end
		end
		local who, body = string.sub(line, 1, at - 1), string.sub(line, last + 1)
		if string.sub(body, -1) == '"' then
			body = string.sub(body, 1, -2)
		end
		local id = 0
		local link, rest = string.match(who, "^<Tell:([^>]*)>(.*)$")
		if link ~= nil then
			local num, name = string.match(link, "^[^:]*:(%d+):?([^:]*)")
			id = tonumber(num or "0") or 0
			who = string.match(rest, "^(.-)<\\Tell>") or (name ~= nil and name ~= "" and name) or rest
		end
		return B.trim(who), id, body, tell
	end

	local chat = {}
	local function chat_event(name)
		chat[name] = event(world, "World.", name)
	end
	for _, name in ipairs({ "OnChatText", "OnTell", "OnLocalMessage", "OnChannelMessage", "OnFellowMessage", "OnEmote" }) do
		chat_event(name)
	end
	local hear_input
	chat.OnChatInput = event(world, "World.", "OnChatInput", function()
		hear_input()
	end)

	hear("chat.line", function(e)
		local line, ty = string.gsub(tostring(e.text or ""), "[\r\n]+$", ""), e.type or 0
		if ctx.on_line ~= nil then
			ctx.on_line(line, ty)
		end
		local rest, tag = line, string.match(line, "^%[([^%]]+)%]")
		if tag ~= nil then
			rest = string.match(line, "^%[[^%]]+%]%s*(.*)$")
		end
		local name, id, body, tell = sender(rest)
		local room, which = 0, nil
		if tag ~= nil then
			if string.lower(tag) == "fellowship" then
				which = "OnFellowMessage"
			elseif ROOMS[string.lower(tag)] ~= nil then
				which, room = "OnChannelMessage", ROOMS[string.lower(tag)]
			end
		elseif tell and ty == 3 then
			which = "OnTell"
		elseif not tell and name ~= "" and ty == 2 then
			which = "OnLocalMessage"
		elseif ty == 12 then
			which, body = "OnEmote", line
		end
		-- `Eat` on a line that came in does nothing, as on Windows.
		local function args(text)
			return { Message = text, Type = ty, SenderName = name, SenderId = id, Room = room, Eat = false }
		end
		B.fire(chat.OnChatText, args(line))
		if which ~= nil then
			B.fire(chat[which], args(body))
		end
	end)

	-- Commands ---------------------------------------------------------------------------------

	local claimed = {} -- the script's command words, each with its function
	ctx.claimed = claimed

	-- What the player typed for one of the script's words, and `OnChatInput` of it where the host
	-- does not send it such lines.
	local told_words = false
	local function typed(word, args)
		if not told_words and B.heard(chat.OnChatInput) then
			B.fire(chat.OnChatInput, { Text = "/" .. word .. (args ~= "" and " " .. args or ""), Eat = true })
		end
		local fn = claimed[word]
		if type(fn) == "function" then
			rynth.spawn(fn, args)
		end
	end

	ctx.typed = typed

	local function claim(word, fn)
		if claimed[word] == nil then
			local ok, err = pcall(D_commands.add, word, "", function(args)
				typed(word, B.trim(tostring(args or "")))
			end)
			if not ok then
				err = string.gsub(tostring(err), "^.-:%d+: ", "")
				fail("%s", string.match(err, "^[^\n]*"))
			end
		end
		claimed[word] = fn
	end

	local function word_of(v)
		local cmd = B.trim(B.str(v))
		return string.lower(string.match(cmd, "^/*(.*)$")), cmd
	end

	-- A line the player typed, which waits until its handlers' first turns are over: with `Eat` true
	-- it goes no further. A line of one of the script's own words is eaten by its command.
	function hear_input()
		B.own("chat.input", function(e)
			local line = tostring(e.text or "")
			local word = string.match(line, "^/(%S+)")
			local mine = word ~= nil and claimed[string.lower(word)] ~= nil
			local args = { Text = line, Eat = mine }
			told_words = told_words or mine
			B.fire(chat.OnChatInput, args, true)
			if not mine and rawget(args, "Eat") then
				pcall(host, "rynth.eat")
			end
		end)
	end

	-- The vendor -------------------------------------------------------------------------------

	local vendor = {}
	world.Vendor = vendor
	local v_open, v_closed = event(vendor, "World.Vendor.", "OnOpened"), event(vendor, "World.Vendor.", "OnClosed")
	hear("commerce.vendor_opened", function()
		B.fire(v_open, {})
	end)
	hear("commerce.vendor_closed", function()
		if ctx.clear_carts ~= nil then
			ctx.clear_carts()
		end
		B.fire(v_closed, {})
	end)

	local function vendor_items(info)
		local list = {}
		for _, it in ipairs(info and info.stock or {}) do
			table.insert(list, {
				ObjectId = it.id,
				Name = it.name or "",
				Amount = it.unlimited and -1 or it.amount or 1,
				UnitPrice = it.price or 0,
				StackSize = it.stack or 1,
				MaxStackSize = it.max_stack or 1,
				ObjectType = E.typed("ObjectType", it.type or 0),
			})
		end
		return B.list(list)
	end
	local VENDOR = {
		IsOpen = function(i)
			return i ~= nil
		end,
		VendorId = function(i)
			return i and i.id or 0
		end,
		Name = function(i)
			return i and i.name or ""
		end,
		MinBuyValue = function(i)
			return i and i.buys and i.buys.min_value or 0
		end,
		MaxBuyValue = function(i)
			return i and i.buys and i.buys.max_value or 0
		end,
		Magic = function(i)
			return i and i.buys and i.buys.magic and 1 or 0
		end,
		BuyPriceModifier = function(i)
			return i and i.buy_rate or 0
		end,
		SellPriceModifier = function(i)
			return i and i.sell_rate or 0
		end,
		CurrencyType = function(i)
			return i and i.currency and i.currency.wcid or 0
		end,
		CurrencyName = function(i)
			return i and (i.currency and i.currency.name or "Pyreal") or ""
		end,
		PlayerCurrencyAmount = function(i)
			return i and (i.currency and i.currency.server_count or i.money) or 0
		end,
		Category = function(i)
			return E.typed("ObjectType", i and i.buys and i.buys.types or 0)
		end,
		Items = vendor_items,
	}
	function ctx.vendor()
		local info = read("vendor.info")
		return type(info) == "table" and info or nil
	end
	setmetatable(vendor, B.meta({
		__index = function(_, key)
			local f = VENDOR[key]
			if f == nil then
				return nil
			end
			return f(ctx.vendor())
		end,
		__tostring = function()
			local i = ctx.vendor()
			return i and string.format("Vendor %s (0x%08X)", i.name or "", i.id or 0) or "Vendor (closed)"
		end,
	}))

	setmetatable(world, B.meta({
		__index = function(_, key)
			if type(key) == "number" then
				local id = B.id(key)
				return ctx.exists(id) and wrap(id) or nil
			elseif key == "Selected" then
				return wrap(read("world.selection") or 0)
			elseif key == "OpenContainer" then
				return wrap(read("inventory.open_container") or 0)
			end
			return nil
		end,
		__tostring = function()
			return string.format("game.World (%d known objects)", #find({}))
		end,
	}))

	-- `game` -----------------------------------------------------------------------------------

	local state = "CharacterSelect"
	local game_tick, changed = event(game, "Game.", "OnTick"), event(game, "Game.", "OnStateChanged")
	ctx.script_end = event(game, "Game.", "OnScriptEnd")
	game.ScriptName = ctx.name
	game.World = world
	local last_tick = math.floor(rynth.clock())

	local function set_state(to)
		if to ~= state then
			state = to
			B.fire(changed, { NewState = to })
		end
	end
	function ctx.in_game()
		return WORDS[state] == true
	end
	do
		local info = read("session.info")
		if ctx.player() ~= 0 and (type(info) ~= "table" or info.context == nil or info.context == "world") then
			state = "InGame"
		end
	end
	hear("session.login", function()
		set_state("InGame")
		if ctx.on_login ~= nil then
			ctx.on_login()
		end
		rynth.fire_legacy("login")
	end)
	hear("session.logout", function()
		set_state("LoggingOut")
		if ctx.on_logout ~= nil then
			ctx.on_logout()
		end
		rynth.fire_legacy("logout")
	end)
	hear("session.pregame", function()
		if state == "LoggingOut" then
			set_state("CharacterSelect")
		end
	end)

	local caps = {}
	B.methods(caps, {
		Get = function()
			return 1
		end,
		Has = function(want)
			want = B.num(want, 0)
			return want ~= 0 and bit32.band(1, want) == want
		end,
	})
	game.Capabilities = caps

	B.methods(game, {
		RegisterCommand = function(cmd, fn)
			local word, raw = word_of(cmd)
			if raw == "" or word == "" or type(fn) ~= "function" then
				fail('RegisterCommand("/name", function(args) end) needs a command and a function')
			end
			claim(word, fn)
		end,
		UnregisterCommand = function(cmd)
			local word = word_of(cmd)
			if claimed[word] ~= nil then
				claimed[word] = nil
				pcall(D_commands.remove, word)
			end
		end,
	})
	rynth.keep_alive(function()
		return next(claimed) ~= nil
	end)

	setmetatable(game, B.meta({
		__index = function(_, key)
			if key == "ServerName" then
				local info = read("session.info")
				return type(info) == "table" and info.world or ""
			elseif key == "AccountName" then
				return ""
			elseif key == "CharacterId" then
				return ctx.player()
			elseif key == "State" then
				return state
			elseif key == "LastTick" then
				return last_tick
			end
			return nil
		end,
		__tostring = function()
			return "game"
		end,
	}))

	table.insert(rynth.each_tick, function()
		last_tick = math.floor(rynth.clock())
		poll_places()
		poll_container()
		for _, f in ipairs(ctx.polls) do
			f()
		end
		B.fire(game_tick, {})
		B.fire(world_tick, {})
	end)
end
