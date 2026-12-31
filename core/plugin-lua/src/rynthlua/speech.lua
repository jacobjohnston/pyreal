-- `dereth.rynthlua.speech`: the lines a script sends (chat, commands and the bots' words), and the
-- expressions it asks the meta language.

local _, _, _, rynth = ...
local B = require("dereth.rynthlua.base")
local X = require("dereth.expr")
local fail, host = B.fail, B.host
local say = rynth.say
local D_store = store

-- The most lines waiting, and how long until a line the host had no room for is tried again.
local MAX_WAITING, AGAIN_MS = 200, 250
local BOTS = { vt = true, ra = true, mt = true, ub = true }

-- An error's own text, without where in the library it was raised.
local function plain(err)
	local text = string.match(tostring(err), "^[^\n]*")
	text = string.gsub(text, "^runtime error: ", "")
	return (string.gsub(text, "^[%w%._]+:%d+: ", ""))
end
B.plain = plain

-- A command line's word (lower case) and the rest; nil for a line that is none. Wide letters and
-- odd spaces are read as the plain ones they look like.
local function verb_of(text)
	local t = string.gsub(text, "\239\188([\129-\191])", function(c)
		return string.char(string.byte(c) - 129 + 33)
	end)
	t = string.gsub(t, "\239\189([\128-\158])", function(c)
		return string.char(string.byte(c) - 128 + 96)
	end)
	t = string.gsub(string.gsub(t, "\226\128[\128-\143\168-\175]", " "), "[\194\227][\160\128][\128]?", " ")
	t = string.gsub(t, "%c", " ")
	local word, rest = string.match(t, "^%s*[/@][%s/@]*([^%s]*)%s*(.-)%s*$")
	if word == nil then
		return nil
	end
	return string.lower((string.gsub(word, ",+$", ""))), rest
end

return function(ctx)
	local queue, next_try = {}, 0

	-- Refuse what no script may type: the script manager's own command.
	function ctx.may_say(text)
		if verb_of(text) == "lua" then
			fail("a script can't use /lua")
		end
	end

	local evaluate

	-- `line` to whoever answers it: the script's own word, a bot's, or (true) the game.
	local function route(text)
		local verb, rest = verb_of(text)
		if verb == nil then
			return true
		end
		if type(ctx.claimed[verb]) == "function" then
			ctx.typed(verb, rest)
			return false
		end
		if not BOTS[verb] then
			return true
		end
		local first, after = string.match(rest, "^(%S+)%s*(.-)$")
		if string.lower(first or "") == "mexec" then
			local ok, v = pcall(evaluate, after)
			if not ok then
				say(plain(v))
			end
			return false
		end
		local words = {}
		for w in string.gmatch(rest, "%S+") do
			table.insert(words, w)
		end
		local ok, r = pcall(host, "automation.command", verb, words)
		if not ok then
			error(plain(r), 0)
		end
		local why = type(r) == "table" and (r.ok and r.said or not r.ok and (r.why or "not answered")) or nil
		if why then
			say(text .. ": " .. tostring(why))
		end
		return false
	end

	-- Put a line in the queue, for the object `to` alone when given.
	local function enqueue(text, done, to)
		if #queue >= MAX_WAITING then
			fail("too many chat lines are waiting (the limit is %d)", MAX_WAITING)
		end
		local line = { text = string.gsub(text, "%s*[\r\n]+%s*", " "), done = done, to = to }
		table.insert(queue, line)
		return line
	end

	-- Send a line, or put it in the queue; `done(ok, why)` hears how it went.
	function ctx.say(text, done)
		ctx.may_say(text)
		return enqueue(text, done)
	end
	-- The same, as a tell to an object.
	function ctx.tell(object, text, done)
		return enqueue(text, done, object)
	end
	function ctx.unsay(line)
		local i = table.find(queue, line)
		if i ~= nil then
			table.remove(queue, i)
		end
	end

	local function flush()
		while #queue > 0 and rynth.clock() >= next_try do
			local line = queue[1]
			local ok, err = pcall(function()
				if line.to ~= nil then
					host("rynth.tell", line.to, line.text)
				elseif route(line.text) then
					host("chat.send", line.text)
				end
			end)
			if not ok and string.find(tostring(err), "one chat line a second", 1, true) ~= nil then
				next_try = rynth.clock() + AGAIN_MS
				return
			end
			table.remove(queue, 1)
			if line.done ~= nil then
				line.done(ok, not ok and plain(err) or nil)
			elseif not ok then
				say(line.text .. ": " .. plain(err))
			end
		end
	end
	table.insert(ctx.polls, flush)
	rynth.keep_alive(function()
		return #queue > 0
	end)

	-- Lines in the chat window that the script alone writes there.
	function ctx.show(text)
		for line in string.gmatch(string.gsub(text, "\r", "") .. "\n", "(.-)\n") do
			host("chat.print", line)
		end
	end

	-- Expressions ------------------------------------------------------------------------------

	local function kept(scope, at)
		local key = "rynth.expr." .. scope
		return setmetatable({}, {
			__index = function(_, k)
				local ok, s = pcall(function()
					return D_store[at][key]
				end)
				return ok and s and s[k] or nil
			end,
			__newindex = function(_, k, v)
				pcall(function()
					local s = D_store[at][key] or {}
					if type(v) == "table" then
						v = X.str(v)
					end
					s[k] = v
					D_store[at][key] = s
				end)
			end,
			__clear = function()
				pcall(function()
					D_store[at][key] = nil
				end)
			end,
		})
	end

	local env = X.env({ pvars = kept("pvars", "character"), gvars = kept("gvars", "global") })
	local engine = {
		rynthsuite = true,
		command = function(line)
			ctx.say(line)
			return true
		end,
		option = function(name)
			return host("automation.option", tostring(name))
		end,
		nav = function()
			return host("automation.nav")
		end,
		need_to_buff = function()
			return host("automation.need_to_buff") == true
		end,
	}
	env.meta = {
		engine = engine,
		options = {},
		views = {},
		state = "",
		vars = env.stores.vars,
		state_named = function() end,
		set_state = function() end,
		set_option = function(self, name, value)
			local r = host("automation.set_option", name, value)
			if type(r) ~= "table" or r.ok ~= true then
				self.options[string.lower(name)] = value
			end
		end,
	}

	function evaluate(text)
		local v = X.eval(text, env)
		if type(v) == "boolean" then
			return v and 1 or 0
		elseif type(v) == "number" then
			return v
		elseif v == nil then
			return ""
		end
		local s = X.str(v)
		if string.match(s, "^%s*[-+]?%.?%d[%d%.]*[eE]?[-+]?%d*%s*$") ~= nil then
			return tonumber(s) or s
		end
		return s
	end

	-- `expr(text)`: its value, or an error that names it.
	function ctx.evaluate(text)
		local ok, v = pcall(evaluate, text)
		if not ok then
			fail("%s", text .. ": " .. plain(v))
		end
		return v
	end
	ctx.functions = X.functions
end
