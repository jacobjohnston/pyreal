-- `dereth.rynthlua.lang`: Lua's own libraries as a RynthLua script has them (Lua 5.2, as MoonSharp
-- reads it), where Luau's differ.

local _, _, _, rynth = ...
local B = require("dereth.rynthlua.base")
local native = os

-- The longest text `string.rep` may make: one call is one step, which nothing can pause.
local MAX_REP = 32 * 1024 * 1024

-- `string.format` whose `%s` takes any value, as Lua 5.2's does.
local function format(fmt, ...)
	if type(fmt) ~= "string" then
		return string.format(fmt, ...)
	end
	local args = table.pack(...)
	local i = 0
	for conv in string.gmatch(fmt, "%%[-+ #0]*%d*%.?%d*(.)") do
		if conv ~= "%" then
			i = i + 1
			local v = args[i]
			if conv == "s" and i <= args.n and type(v) ~= "string" and type(v) ~= "number" then
				args[i] = tostring(v)
			end
		end
	end
	return string.format(fmt, unpack(args, 1, args.n))
end

local function rep(s, n, sep)
	s = tostring(s)
	n = math.max(0, math.floor(tonumber(n) or 0))
	sep = sep and tostring(sep) or ""
	local size = #s * n + #sep * math.max(0, n - 1)
	if size > MAX_REP then
		error(string.format("string.rep: the result would be %dM characters (the limit is %dM)", size / 1048576, MAX_REP / 1048576), 2)
	end
	if sep == "" or n < 2 then
		return string.rep(s, n)
	end
	return string.rep(s .. sep, n - 1) .. s
end

-- A merge sort: it ends whatever the comparison answers, and the interrupt can pause it.
local function sort(t, cmp)
	if type(t) ~= "table" then
		error(string.format("bad argument #1 to 'sort' (table expected, got %s)", type(t)), 2)
	elseif cmp ~= nil and type(cmp) ~= "function" then
		error(string.format("bad argument #2 to 'sort' (function expected, got %s)", type(cmp)), 2)
	end
	local n = #t
	local from, to = table.create(n), table.create(n)
	for i = 1, n do
		from[i] = t[i]
	end
	local width = 1
	while width < n do
		for low = 1, n, width * 2 do
			local mid, high = math.min(low + width, n + 1), math.min(low + width * 2, n + 1)
			local a, b = low, mid
			for k = low, high - 1 do
				local second = false
				if a >= mid then
					second = true
				elseif b < high then
					local x, y = from[b], from[a]
					if cmp ~= nil then
						second = cmp(x, y)
					else
						second = x < y
					end
				end
				if second then
					to[k] = from[b]
					b += 1
				else
					to[k] = from[a]
					a += 1
				end
			end
		end
		from, to = to, from
		width *= 2
	end
	for i = 1, n do
		t[i] = from[i]
	end
end

-- Dates --------------------------------------------------------------------------------------------

local AS = {
	D = "%m/%d/%y", F = "%Y-%m-%d", T = "%H:%M:%S", R = "%H:%M", r = "%I:%M:%S %p", h = "%b", n = "\n", t = "\t",
}

-- The ISO week's year and number.
local function iso(d)
	local weekday = (d.wday + 5) % 7 -- Monday is 0
	local week = math.floor((d.yday - 1 - weekday + 10) / 7)
	local function long(year)
		local function p(y)
			return (y + math.floor(y / 4) - math.floor(y / 100) + math.floor(y / 400)) % 7
		end
		return p(year) == 4 or p(year - 1) == 3
	end
	if week < 1 then
		return d.year - 1, long(d.year - 1) and 53 or 52
	elseif week == 53 and not long(d.year) then
		return d.year + 1, 1
	end
	return d.year, week
end

local MORE = {
	C = function(d)
		return string.format("%02d", math.floor(d.year / 100))
	end,
	e = function(d)
		return string.format("%2d", d.day)
	end,
	g = function(d)
		return string.format("%02d", iso(d) % 100)
	end,
	G = function(d)
		return tostring((iso(d)))
	end,
	V = function(d)
		return string.format("%02d", (select(2, iso(d))))
	end,
	u = function(d)
		return tostring((d.wday + 5) % 7 + 1)
	end,
	s = function(_, at)
		return string.format("%.0f", at)
	end,
}

local function date(fmt, at)
	fmt = fmt == nil and "%c" or tostring(fmt)
	at = at == nil and native.time() or tonumber(at)
	if at == nil then
		error("bad argument #2 to 'date' (number expected)", 2)
	end
	at = math.floor(at)
	local utc = string.sub(fmt, 1, 1) == "!"
	local zone = utc and "!" or ""
	fmt = utc and string.sub(fmt, 2) or fmt
	if string.sub(fmt, 1, 2) == "*t" then
		return native.date(zone .. "*t", at)
	end
	local d = native.date(zone .. "*t", at)
	if d == nil then
		return nil
	end
	local out, i = {}, 1
	while i <= #fmt do
		local mark = string.find(fmt, "%", i, true)
		table.insert(out, string.sub(fmt, i, (mark or #fmt + 1) - 1))
		if mark == nil then
			break
		end
		local c = string.sub(fmt, mark + 1, mark + 1)
		i = mark + 2
		if (c == "E" or c == "O") and i <= #fmt then
			c = string.sub(fmt, i, i)
			i += 1
		end
		if MORE[c] ~= nil then
			table.insert(out, MORE[c](d, at))
		elseif c == "n" or c == "t" or c == "%" then
			table.insert(out, AS[c] or "%")
		elseif AS[c] ~= nil or (c ~= "" and string.find("aAbBcdHIjmMpSUwWxXyYzZ", c, 1, true) ~= nil) then
			table.insert(out, native.date(zone .. (AS[c] or "%" .. c), at))
		else
			error(string.format("bad argument #1 to 'date' (invalid conversion specifier '%%%s')", c), 2)
		end
	end
	return table.concat(out)
end

-- Seconds since 1970 of now, or of a table's time, read as UTC.
local function time(t)
	if t == nil then
		return native.time()
	elseif type(t) ~= "table" then
		error(string.format("bad argument #1 to 'time' (table expected, got %s)", type(t)), 2)
	end
	local function field(name, missing)
		local v = tonumber(t[name])
		if v == nil and missing == nil then
			error(string.format("field '%s' missing in date table", name), 3)
		end
		return math.floor(v or missing)
	end
	local year, month, day = field("year"), field("month"), field("day")
	year += math.floor((month - 1) / 12)
	month = (month - 1) % 12 + 1
	-- Days, counted from a year that begins in March.
	local y = month <= 2 and year - 1 or year
	local of_year = math.floor((153 * ((month + 9) % 12) + 2) / 5) + day - 1
	local days = y * 365 + math.floor(y / 4) - math.floor(y / 100) + math.floor(y / 400) + of_year - 719468
	return days * 86400 + field("hour", 12) * 3600 + field("min", 0) * 60 + field("sec", 0)
end

local function through(name, plain)
	return function(t, ...)
		local meta = type(t) == "table" and getmetatable(t)
		local f = type(meta) == "table" and rawget(meta, name)
		if f then
			return f(t, ...)
		end
		return plain(t, ...)
	end
end

-- Put them on `g`; `load(name, text)` compiles text of the script's in its own globals.
return function(g, load)
	local own = rynth.string
	own.format = format
	own.rep = rep
	own.startsWith = function(s, p)
		return string.sub(s, 1, #p) == p
	end
	own.endsWith = function(s, p)
		return p == "" or string.sub(s, -#p) == p
	end
	own.contains = function(s, p)
		return string.find(s, p, 1, true) ~= nil
	end
	own.unicode = own.byte
	g.string = own
	g.math = table.clone(math)
	g.bit32 = table.clone(bit32)
	g.coroutine = table.clone(coroutine)
	g.table = {
		concat = table.concat,
		insert = table.insert,
		remove = table.remove,
		pack = table.pack,
		unpack = table.unpack,
		sort = sort,
	}
	g.os = {
		time = time,
		clock = function()
			return rynth.clock() / 1000
		end,
		date = date,
		difftime = native.difftime,
	}
	g.pairs = through("__pairs", pairs)
	g.ipairs = through("__ipairs", ipairs)
	g._VERSION = "Lua 5.2"

	-- `dynamic.eval(text)`: an expression in the script's globals; `prepare` reads one once.
	local prepared = setmetatable({}, { __mode = "k" })
	local meta = B.meta({
		__tostring = function()
			return "dynamic expression"
		end,
	})
	local function read(text)
		if type(text) ~= "string" then
			B.fail("dynamic: an expression is text, not a %s", type(text))
		end
		return load("dynamic", "return " .. text .. "\n")
	end
	g.dynamic = {
		eval = function(v)
			return (prepared[v] or read(v))()
		end,
		prepare = function(text)
			local p = setmetatable({}, meta)
			prepared[p] = read(text)
			return p
		end,
	}

	-- The plugin interface is not a script's: a name RynthLua does not have is nil.
	for _, k in ipairs({
		"tostring", "tonumber", "type", "select", "next", "error", "assert", "pcall", "xpcall", "rawget", "rawset", "rawequal",
		"rawlen", "setmetatable", "getmetatable", "unpack",
	}) do
		g[k] = _G[k]
	end
end
