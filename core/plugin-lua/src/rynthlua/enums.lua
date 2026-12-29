-- `dereth.rynthlua.enums`: RynthLua's enums, and the vectors ImGui takes.
--
-- Most enums are plain numbers by name; the ids of the properties `wo:Value` reads, and
-- `ObjectType`, are values that know their enum.

local _, _, _, rynth = ...
local B = require("dereth.rynthlua.base")
local data = require("dereth.rynthlua.enum_data")
local errors = require("dereth.rynthlua.error_data")
local fail = B.fail

local E = {}

local TYPED = { Int64Id = true, FloatId = true, StringId = true, BoolId = true, DataId = true, InstanceId = true, ObjectType = true }

-- Definitions --------------------------------------------------------------------------------------

local defs = {}

local function single_bit(n)
	return n > 0 and math.log(n, 2) % 1 == 0
end

-- An enum's members: `{ list = { { name, value }, ... }, by_name (lower case), names, flags }`.
local function def(kind)
	local d = defs[kind]
	if d ~= nil or data[kind] == nil then
		return d
	end
	d = { list = {}, by_name = {}, names = {}, flags = false }
	local bits, others = 0, false
	for name, text in string.gmatch(data[kind], "(%S+)=(%-?%d+)") do
		local n = tonumber(text)
		table.insert(d.list, { name, n })
		d.by_name[string.lower(name)] = n
		if d.names[n] == nil then
			d.names[n] = name
		end
		if single_bit(n) then
			bits += 1
		elseif n ~= 0 then
			others = true
		end
	end
	d.flags = bits > 3 and not others
	defs[kind] = d
	return d
end
E.def = def

function E.name(kind, n)
	local d = def(kind)
	if d == nil then
		return tostring(n)
	end
	if d.names[n] ~= nil then
		return d.names[n]
	end
	if d.flags and n > 0 then
		local parts, rest = {}, n
		for _, m in ipairs(d.list) do
			if m[2] ~= 0 and bit32.btest(rest, m[2]) then
				table.insert(parts, m[1])
				rest -= m[2]
			end
		end
		if rest == 0 then
			return table.concat(parts, ", ")
		end
	end
	return tostring(n)
end

-- The number a name of `kind` stands for, in any case.
function E.value(kind, name)
	return def(kind).by_name[string.lower(name)]
end

-- Values -------------------------------------------------------------------------------------------

local function number(v)
	if type(v) == "number" then
		return v
	end
	local _, n = B.enum(v)
	return n
end

local function bits(v, what)
	local n = number(v)
	if n == nil then
		fail("%s: expected an enum value or a number, got %s", what, type(v))
	end
	return n
end

local HIGH = 4294967296

-- `op` over whole numbers of up to 53 bits.
local function wide(op, a, b)
	if a >= 0 and a < HIGH and b >= 0 and b < HIGH then
		return op(a, b)
	end
	return op(math.floor(a / HIGH), math.floor(b / HIGH)) * HIGH + op(a % HIGH, b % HIGH)
end

local function without(a, b)
	return bit32.band(a, bit32.bnot(b))
end

-- `ToNumber`, `HasFlags`, `AddFlags` and `RemoveFlags`; `make` wraps the last two's answers.
local function helpers(make)
	return {
		ToNumber = function(self)
			return bits(self, "ToNumber")
		end,
		HasFlags = function(self, ...)
			local n = bits(self, "HasFlags")
			for i = 1, select("#", ...) do
				local f = bits((select(i, ...)), "HasFlags")
				if wide(bit32.band, n, f) ~= f then
					return false
				end
			end
			return true
		end,
		AddFlags = function(self, ...)
			local n = bits(self, "AddFlags")
			for i = 1, select("#", ...) do
				n = wide(bit32.bor, n, bits((select(i, ...)), "AddFlags"))
			end
			return make(n)
		end,
		RemoveFlags = function(self, ...)
			local n = bits(self, "RemoveFlags")
			for i = 1, select("#", ...) do
				n = wide(without, n, bits((select(i, ...)), "RemoveFlags"))
			end
			return make(n)
		end,
	}
end

local plain = helpers(function(n)
	return n
end)
rynth.number_meta(B.meta({
	__index = function(_, key)
		local f = plain[key]
		if f == nil then
			fail("attempt to index a number value (field '%s')", tostring(key))
		end
		return f
	end,
}))

local function text(v)
	local kind, n = B.enum(v)
	if kind ~= nil then
		return E.name(kind, n)
	end
	return tostring(v)
end

local typed = {} -- by enum: its values' metatable and the values made

-- The value `n` of `kind` that knows its enum.
function E.typed(kind, n)
	local t = typed[kind]
	if t == nil then
		t = { made = {} }
		typed[kind] = t
		local methods = helpers(function(v)
			return E.typed(kind, v)
		end)
		t.meta = B.meta({
			__index = function(_, key)
				return methods[key]
			end,
			__tostring = text,
			__eq = function(a, b)
				local ka, na = B.enum(a)
				local kb, nb = B.enum(b)
				return ka ~= nil and ka == kb and na == nb
			end,
			__lt = function(a, b)
				return bits(a, "<") < bits(b, "<")
			end,
			__le = function(a, b)
				return bits(a, "<=") <= bits(b, "<=")
			end,
			__add = function(a, b)
				local x, y = number(a), number(b)
				if x == nil or y == nil then
					fail("attempt to add an enum value and a non-number")
				end
				return x + y
			end,
			__sub = function(a, b)
				local x, y = number(a), number(b)
				if x == nil or y == nil then
					fail("attempt to subtract an enum value and a non-number")
				end
				return x - y
			end,
			__concat = function(a, b)
				return text(a) .. text(b)
			end,
		})
	end
	local v = t.made[n]
	if v == nil then
		v = setmetatable({ __enum = kind, __value = n }, t.meta)
		t.made[n] = v
	end
	return v
end

-- The tables a script reads ------------------------------------------------------------------------

local tables = {}

local function by_name(name, label, lower)
	return B.meta({
		__index = function(_, key)
			return type(key) == "string" and lower[string.lower(key)] or nil
		end,
		__tostring = function()
			return label .. name
		end,
	})
end

local STATES = {
	{ "Initial", "Initial" }, { "Game_Started", "Game_Started" }, { "Character_Select_Screen", "CharacterSelect" },
	{ "Creating_Character", "Creating_Character" }, { "Entering_Game", "Entering_Game" },
	{ "PlayerDesc_Received", "PlayerDesc_Received" }, { "In_Game", "InGame" }, { "Logging_Out", "LoggingOut" },
	{ "Disconnected", "Disconnected" },
}
local ACTION_TYPES = {
	{ "Immediate", 2147483647 }, { "Wield", 20000 }, { "RestoreHealth", 19000 }, { "RestoreStamina", 18000 },
	{ "RestoreMana", 17000 }, { "LoginLogoff", 16000 }, { "Vendor", 15500 }, { "Trade", 15000 }, { "Combat", 14000 },
	{ "CastSpell", 13000 }, { "Navigation", 12000 }, { "Fellow", 11000 }, { "Allegiance", 10000 }, { "Inventory", 9000 },
	{ "Misc", 8000 },
}

local function words(name, list)
	local t, lower = {}, {}
	for _, m in ipairs(list) do
		t[m[1]] = m[2]
		lower[string.lower(m[1])] = m[2]
	end
	return setmetatable(t, by_name(name, "enum ", lower))
end

-- The table of an enum, made as it is first asked for; nil for a name that is none.
function E.table(name)
	if name == "ChatMessageType" then
		name = "ChatType"
	end
	local t = tables[name]
	if t ~= nil then
		return t
	end
	if name == "ClientState" then
		t = words(name, STATES)
	elseif name == "ActionType" then
		t = words(name, ACTION_TYPES)
		for _, m in ipairs(ACTION_TYPES) do
			t[m[2]] = m[1]
		end
	elseif name == "ActionError" then
		local list = {}
		for n in string.gmatch(errors.names, "%S+") do
			table.insert(list, { n, n })
		end
		t = words(name, list)
	else
		local d = def(name)
		if d == nil then
			return nil
		end
		t = {}
		local lower = {}
		for _, m in ipairs(d.list) do
			local v = TYPED[name] and E.typed(name, m[2]) or m[2]
			t[m[1]] = v
			lower[string.lower(m[1])] = v
			if t[m[2]] == nil then
				t[m[2]] = m[1]
			end
		end
		setmetatable(t, by_name(name, "enum ", lower))
	end
	tables[name] = t
	return t
end

function E.names()
	local names = { "ChatMessageType", "ClientState", "ActionType", "ActionError" }
	for name in pairs(data) do
		table.insert(names, name)
	end
	table.sort(names)
	return names
end

-- `require("enums")`.
function E.module()
	local m, lower = {}, {}
	for _, name in ipairs(E.names()) do
		m[name] = E.table(name)
		lower[string.lower(name)] = m[name]
	end
	return setmetatable(m, B.meta({
		__tostring = function()
			return "module enums"
		end,
	}))
end

-- Vectors ------------------------------------------------------------------------------------------

local UPPER = { "X", "Y", "Z", "W" }
local LOWER = { "x", "y", "z", "w" }
local ALIAS = { x = 1, y = 2, z = 3, w = 4 }
local metas = {}

-- The first `n` parts of a vector, `{ x, y }` or `{ x = , y = }`; nil when one is missing.
local function parts(v, n)
	if type(v) ~= "table" then
		return nil
	end
	local out = {}
	for i = 1, n do
		local c = rawget(v, UPPER[i])
		if c == nil then
			c = rawget(v, LOWER[i])
		end
		if c == nil then
			c = rawget(v, i)
		end
		if type(c) == "string" then
			c = tonumber(c)
		end
		if type(c) ~= "number" then
			return nil
		end
		out[i] = c
	end
	return out
end
E.parts = parts

local function vector(n, c)
	local t = {}
	for i = 1, n do
		t[UPPER[i]] = c[i]
	end
	return setmetatable(t, metas[n])
end

function E.vec2(x, y)
	return vector(2, { x, y })
end

local function trimmed(v)
	local s = string.format("%.6f", v)
	s = string.gsub(string.gsub(s, "0+$", ""), "%.$", "")
	return s == "-0" and "0" or s
end

local function vectors(n, name)
	local function operand(v)
		if type(v) == "number" then
			return { v, v, v, v }
		end
		return parts(v, n)
	end
	local function kind(v)
		return parts(v, n) ~= nil and name or type(v)
	end
	local function arith(verb, op)
		return function(a, b)
			local l, r = operand(a), operand(b)
			if l == nil or r == nil then
				fail("attempt to %s a %s and a %s", verb, kind(a), kind(b))
			end
			local c = {}
			for i = 1, n do
				c[i] = op(l[i], r[i])
			end
			return vector(n, c)
		end
	end
	metas[n] = B.meta({
		__index = function(self, key)
			local i = ALIAS[key]
			return i ~= nil and i <= n and rawget(self, UPPER[i]) or nil
		end,
		__newindex = function(self, key, v)
			local i = ALIAS[key]
			rawset(self, i ~= nil and i <= n and UPPER[i] or key, v)
		end,
		__add = arith("add", function(a, b)
			return a + b
		end),
		__sub = arith("subtract", function(a, b)
			return a - b
		end),
		__mul = arith("multiply", function(a, b)
			return a * b
		end),
		__div = arith("divide", function(a, b)
			return a / b
		end),
		__unm = function(a)
			local c = parts(a, n)
			if c == nil then
				fail("attempt to negate a bad %s", name)
			end
			for i = 1, n do
				c[i] = -c[i]
			end
			return vector(n, c)
		end,
		__eq = function(a, b)
			local l, r = parts(a, n), parts(b, n)
			if l == nil or r == nil then
				return false
			end
			for i = 1, n do
				if l[i] ~= r[i] then
					return false
				end
			end
			return true
		end,
		__tostring = function(a)
			local c = parts(a, n)
			if c == nil then
				return name .. "(?)"
			end
			for i = 1, n do
				c[i] = trimmed(c[i])
			end
			return name .. "(" .. table.concat(c, ", ") .. ")"
		end,
	})
	local g = {}
	local function make(...)
		local args = table.pack(...)
		if args.n == 1 and type(args[1]) == "number" then
			return vector(n, { args[1], args[1], args[1], args[1] })
		end
		local c = {}
		for i = 1, n do
			local v = args[i]
			c[i] = v == nil and 0 or tonumber(v)
			if c[i] == nil then
				fail("%s.new: component %d must be a number, got %s", name, i, type(v))
			end
		end
		return vector(n, c)
	end
	g.new = B.either(g, make)
	return setmetatable(g, B.meta({
		__call = function(_, ...)
			return make(...)
		end,
		__index = function(_, key)
			if key == "Zero" then
				return vector(n, { 0, 0, 0, 0 })
			elseif key == "One" then
				return vector(n, { 1, 1, 1, 1 })
			end
			return nil
		end,
		__tostring = function()
			return name
		end,
	}))
end

E.Vector2 = vectors(2, "Vector2")
E.Vector4 = vectors(4, "Vector4")

return E
