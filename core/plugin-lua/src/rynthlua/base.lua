-- `dereth.rynthlua.base`: what the modules of the script API share. None of it is a script's to
-- reach: what an object keeps for the library is in a weak table here or in its module, never in a
-- field, and every metatable of the library's is closed to scripts by `__metatable`.

local _, _, _, rynth = ...

local B = {}

local hostcall = rynth.hostcall
B.host = hostcall

function B.fail(text, ...)
	error(select("#", ...) > 0 and string.format(text, ...) or text, 0)
end

-- The host's answer to a read, nil where it has none now (no character, or a refused read).
function B.read(...)
	local ok, v = pcall(hostcall, ...)
	if ok then
		return v
	end
	return nil
end

-- Take a host event for the library alone.
function B.own(name, fn)
	rynth.events[name] = function(e)
		local ok, err = pcall(fn, e or {})
		if not ok then
			rynth.say("error: " .. tostring(err))
		end
		return nil
	end
	pcall(hostcall, "events.subscribe", name)
end

-- A metatable no script can read or replace.
function B.meta(mt)
	mt.__metatable = "library"
	return mt
end

-- A function of `owner`'s that is called with `.` or `:` alike.
function B.either(owner, fn)
	return function(first, ...)
		if rawequal(first, owner) then
			return fn(...)
		end
		return fn(first, ...)
	end
end

-- Put `fns` on `owner`, each callable with `.` or `:`.
function B.methods(owner, fns)
	for name, fn in pairs(fns) do
		rawset(owner, name, B.either(owner, fn))
	end
	return owner
end

-- Values -------------------------------------------------------------------------------------------

-- An enum value's kind and number, for the values of `enums.lua`.
function B.enum(v)
	if type(v) == "table" then
		local kind, n = rawget(v, "__enum"), rawget(v, "__value")
		if type(kind) == "string" and type(n) == "number" then
			return kind, n
		end
	end
	return nil
end

function B.num(v, fallback)
	if type(v) == "number" then
		return v
	end
	local _, n = B.enum(v)
	if n ~= nil then
		return n
	end
	if type(v) == "string" then
		return tonumber(v) or fallback or 0
	end
	return fallback or 0
end

function B.str(v)
	if v == nil then
		return ""
	end
	return tostring(v)
end

-- The object id of a number or of an object's table, 0 for anything else.
function B.id(v)
	if type(v) == "table" then
		v = rawget(v, "Id")
	end
	if type(v) == "number" and v > 0 and v <= 0xFFFFFFFF then
		return math.floor(v)
	end
	return 0
end

function B.is_object(v)
	return type(v) == "table" and (rawget(v, "__rynth_object") ~= nil or type(rawget(v, "Id")) == "number")
end

function B.trim(s)
	return (string.match(s, "^%s*(.-)%s*$"))
end

-- Lists --------------------------------------------------------------------------------------------

-- `list()` answers the list, and `for x in list do` walks it, as RynthLua's lists do.
local cursor = setmetatable({}, { __mode = "k" })

local function step(self, control)
	local i
	if control == nil then
		i = 1
	else
		local c = cursor[self]
		if c ~= nil and rawequal(self[c], control) then
			i = c + 1
		else
			for k = 1, #self do
				if rawequal(self[k], control) then
					i = k + 1
					break
				end
			end
			if i == nil then
				return nil
			end
		end
	end
	cursor[self] = i
	return self[i]
end

local plain = B.meta({
	__call = function(self, ...)
		local a, b = ...
		if select("#", ...) == 2 and a == nil then
			return step(self, b)
		end
		return self
	end,
	-- `for x in list do` without a call, in Luau's own words.
	__iter = function(self)
		return function(_, control)
			return step(self, control)
		end, self, nil
	end,
})

-- `items` as a list; calling it with a filter calls `on_call`.
function B.list(items, on_call)
	if on_call == nil then
		return setmetatable(items, plain)
	end
	return setmetatable(items, B.meta({
		__call = function(self, ...)
			local a, b = ...
			if select("#", ...) == 2 and a == nil then
				return step(self, b)
			end
			return on_call(...)
		end,
		__iter = plain.__iter,
	}))
end

-- Events -------------------------------------------------------------------------------------------

-- An event a script adds handlers to. `watch(first)` is called as its first handler is added.
local states = setmetatable({}, { __mode = "k" })
local event_meta = B.meta({
	__tostring = function(self)
		local st = states[self]
		return string.format("Event %s (%d handler(s))", st.key, #st.handlers)
	end,
})

function B.event(key, watch)
	local st = { key = key, handlers = {}, watch = watch }
	rynth.keep_event(st)
	local e = {}
	states[e] = st
	local function adder(name, mode)
		return B.either(e, function(fn)
			if type(fn) ~= "function" then
				B.fail("%s(function) needs a function", name)
			end
			table.insert(st.handlers, { fn = fn, mode = mode })
			if st.watch ~= nil then
				local w = st.watch
				st.watch = nil
				w()
			end
		end)
	end
	e.Add, e.Once, e.Until = adder("Add"), adder("Once", "once"), adder("Until", "until")
	e.Remove = B.either(e, function(fn)
		for i = #st.handlers, 1, -1 do
			if st.handlers[i].fn == fn then
				table.remove(st.handlers, i)
			end
		end
	end)
	e.add, e.once, e["until"], e.remove = e.Add, e.Once, e.Until, e.Remove
	return setmetatable(e, event_meta), st
end

-- With `now`, each handler's first turn is over before this answers.
function B.fire(e, arg, now)
	rynth.fire(states[e], arg, now)
end

function B.heard(e)
	return #states[e].handlers > 0
end

function B.handlers(e)
	return states[e].handlers
end

return B
