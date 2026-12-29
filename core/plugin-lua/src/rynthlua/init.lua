-- `dereth.rynthlua`: a RynthLua script's scheduler and its core globals.
--
-- Every piece of the script's code is a thread: its file, each handler of an event, each `spawn`.
-- `rynth.tick` runs those that are due for the turn's time. `sleep`, `await` and the interrupt all
-- pause a thread where it is, and an error ends its own thread and nothing else.

local _, compile, _, rynth = ...
local D_files = files

local clock = function()
	return math.floor(rynth.clock())
end
local resume, pause, status = rynth.resume, rynth.pause, coroutine.status

local BOT_TICK_MS = 250
-- The most threads at once, and how often in a minute one may have to be stopped.
local MAX_THREADS = 1000
local MAX_STUCK = 5

-- Threads ----------------------------------------------------------------------------------------

local threads = {} -- in the order they were started
local current = nil -- the one running
local from = 0 -- where the turns begin
local chunks = {} -- the script's own files, by the name errors give them
local ended = nil -- why the script is over, once it is
local begun = false
local events = setmetatable({}, { __mode = "k" })
local legacy = {} -- `on(name, fn)`'s handlers
local alive = {} -- what else keeps the script running, each answering whether it does
local env, api, run

local function say(text)
	for line in string.gmatch(string.gsub(tostring(text), "\r", "") .. "\n", "(.-)\n") do
		rynth.hostcall("console.print", line)
	end
end
rynth.say = say

-- An error as the script's author reads it: at the script's own line, whichever part of the
-- library raised it.
local function told(co, err)
	local text = string.match(tostring(err), "^(.-)\nstack traceback:") or tostring(err)
	text = string.gsub(string.gsub(text, "^runtime error: ", ""), "^syntax error: ", "")
	local at = string.match(text, "^(.-):%d+: ")
	if at ~= nil and chunks[at] then
		return text
	end
	while at ~= nil and (at == "bindings" or string.sub(at, 1, 7) == "dereth.") do
		text = string.gsub(text, "^.-:%d+: ", "", 1)
		at = string.match(text, "^(.-):%d+: ")
	end
	if at ~= nil and chunks[at] then
		return text
	end
	for line in string.gmatch(rynth.traceback(co) or "", "[^\n]+") do
		local name, n = string.match(line, "^%s*(.-):(%d+)")
		if name ~= nil and chunks[name] then
			return name .. ":" .. n .. ": " .. text
		end
	end
	return text
end

local function spawn(fn, ...)
	if #threads >= MAX_THREADS then
		error(string.format("too many threads at once (the limit is %d)", MAX_THREADS), 0)
	end
	local t = { fn = fn, args = table.pack(...) }
	table.insert(threads, t)
	return t
end
rynth.spawn = spawn

-- Run `fn(...)` as a thread; `done(ok, value or error)` hears it end.
function rynth.start(fn, done, ...)
	local t = spawn(fn, ...)
	t.done = done
	return t
end

function rynth.current()
	return current
end

function rynth.abort(t)
	t.over = true
	t.done = nil
end

-- Wait in the running thread until `ready()`.
function rynth.wait(ready)
	if ready() then
		return
	end
	if current ~= nil and current.no_wait ~= nil then
		error(current.no_wait, 0)
	end
	if current == nil or not coroutine.isyieldable() then
		error("waiting is only possible in the script's own code, not in a metatable's function or string.gsub's", 3)
	end
	current.ready = ready
	repeat
		pause()
	until current == nil or current.ready == nil
end

function rynth.sleep(ms)
	local wake = rynth.clock() + math.max(0, tonumber(ms) or 0)
	local began = false
	rynth.wait(function()
		-- `sleep(0)` gives way for a turn all the same.
		local due = began and rynth.clock() >= wake
		began = true
		return due
	end)
end

function rynth.pawait(p)
	rynth.wait(function()
		return p.state ~= "pending"
	end)
	if p.state == "completed" then
		return true, p.value
	end
	return false, p.reason
end

function rynth.keep_event(st)
	events[st] = true
end

local crowded = false
local turn

-- A handler's thread. With too many already, the event is not heard, and the console says so once.
local function handle(fn, ...)
	if #threads < MAX_THREADS then
		crowded = false
		return spawn(fn, ...)
	elseif not crowded then
		crowded = true
		say(string.format("events are being missed: %d threads are still running", MAX_THREADS))
	end
	return nil
end

-- Hand `arg` to each of an event's handlers, each a thread of its own; with `now` each has its
-- first turn before this answers.
function rynth.fire(st, arg, now)
	for _, h in ipairs(table.clone(st.handlers)) do
		if ended ~= nil then
			return
		end
		local t
		local function drop()
			local i = table.find(st.handlers, h)
			if i ~= nil then
				table.remove(st.handlers, i)
			end
		end
		if h.mode == "once" then
			drop()
			t = handle(h.fn, arg)
		elseif h.mode == "until" then
			t = handle(function()
				if not h.over and h.fn(arg) then
					h.over = true
					drop()
				end
			end)
		else
			t = handle(h.fn, arg)
		end
		if now and t ~= nil then
			turn(t)
		end
	end
end

local function fire_legacy(name, ...)
	for _, fn in ipairs(table.clone(legacy[name] or {})) do
		handle(fn, ...)
	end
end
rynth.fire_legacy = fire_legacy

function rynth.keep_alive(f)
	table.insert(alive, f)
end

local function bot_tick()
	local f = env and rawget(env, "OnBotTick")
	return type(f) == "function" and f or nil
end

local function running()
	if #threads > 0 or bot_tick() ~= nil then
		return true
	end
	for _, list in pairs(legacy) do
		if #list > 0 then
			return true
		end
	end
	for st in pairs(events) do
		if #st.handlers > 0 then
			return true
		end
	end
	for _, f in ipairs(alive) do
		if f() then
			return true
		end
	end
	return false
end

-- The script's `OnScriptEnd`, now: its handlers cannot wait.
local function script_end()
	if run == nil or run.ending then
		return
	end
	run.ending = true
	for _, h in ipairs(table.clone(api.ending())) do
		local ok, err = pcall(h.fn, {})
		if not ok then
			say("OnScriptEnd: " .. told(nil, err))
		end
	end
	for _, f in ipairs(run.ends) do
		pcall(f)
	end
end

local function finish(reason)
	if ended == nil then
		script_end()
		ended = reason
		threads = {}
		rynth.hostcall("rynth.ended", reason)
	end
end

-- One thread's turn; answers whether the script goes on.
function turn(t)
	current = t
	if t.co == nil then
		t.co = coroutine.create(t.fn)
	end
	local r
	while true do
		rynth.fresh()
		if t.started then
			r = table.pack(resume(t.co))
		else
			t.started = true
			r = table.pack(resume(t.co, unpack(t.args, 1, t.args.n)))
			t.args = nil
		end
		if not r[1] or status(t.co) == "dead" then
			t.over = true
			break
		end
		-- Paused by the interrupt: it goes on while the turn has time.
		if t.ready ~= nil or rynth.gave_way(t.co) or rynth.budget_left() <= 0 or ended ~= nil then
			break
		end
	end
	current = nil
	if not t.over then
		return
	end
	local done = t.done
	if r[1] then
		if done ~= nil then
			done(true, r[2])
		end
		return
	end
	local err = told(t.co, r[2])
	if string.find(err, "not enough memory", 1, true) then
		say("error: the script used all the memory a script may have")
		finish("stopped: it used all the memory a script may have")
		return
	end
	if not t.quiet then
		say("error: " .. err)
	end
	if done ~= nil then
		done(false, err)
	end
end

local next_bot, bot_thread = 0, nil
local stuck = { seen = 0, count = 0, since = 0 }

rynth.events["rynth.tick"] = function(e)
	if ended ~= nil or not begun then
		return nil
	end
	for _, f in ipairs(rynth.each_tick) do
		local ok, err = pcall(f, e)
		if not ok then
			say("error: " .. told(nil, err))
		end
	end
	if not running() then
		finish("finished")
		return nil
	end
	local now = rynth.clock()
	local bot = bot_tick()
	if e.macro and bot ~= nil and now >= next_bot and (bot_thread == nil or bot_thread.over) then
		next_bot = now + BOT_TICK_MS
		bot_thread = spawn(bot)
	end
	-- New threads first, in the order they were started, so handlers run in the order of their
	-- events; then the others in turn, so a busy one cannot hold up the rest.
	local n = #threads
	local order = {}
	for _, t in ipairs(threads) do
		if not t.started then
			table.insert(order, t)
		end
	end
	for k = 0, n - 1 do
		local t = threads[(from + k) % n + 1]
		if t.started then
			table.insert(order, t)
		end
	end
	from = n > 0 and (from + 1) % n or 0
	for _, t in ipairs(order) do
		if ended ~= nil or (rynth.budget_left() <= 0) then
			break
		end
		if not t.over then
			local due = true
			if t.ready ~= nil then
				local ok, yes = pcall(t.ready)
				due = not ok or yes
				if due then
					t.ready = nil
				end
			end
			if due then
				turn(t)
			end
		end
	end
	local left = {}
	for _, t in ipairs(threads) do
		if not t.over then
			table.insert(left, t)
		end
	end
	threads = left
	for _, f in ipairs(rynth.tick_end) do
		pcall(f)
	end
	local n_stuck = rynth.stuck()
	if n_stuck > stuck.seen then
		if now - stuck.since > 60000 then
			stuck.since, stuck.count = now, 0
		end
		stuck.count += n_stuck - stuck.seen
		stuck.seen = n_stuck
		if stuck.count >= MAX_STUCK then
			say("error: the script was stopped: it kept running too long without a pause")
			finish("stopped: it kept running too long without a pause")
		end
	end
	return nil
end

-- The script's globals -----------------------------------------------------------------------------

local function source_of(name, text)
	api.names(text)
	if string.find(text, "_ENV", 1, true) then
		env._ENV = env
	end
	return compile(name, rynth.translate(name, text), env)
end

local function core(g)
	g.print = function(...)
		local parts = table.pack(...)
		for i = 1, parts.n do
			parts[i] = tostring(parts[i])
		end
		say(table.concat(parts, "\t", 1, parts.n))
	end
	g.clock = clock
	g.sleep = rynth.sleep
	g.wait = rynth.sleep
	g.spawn = function(fn, ...)
		if type(fn) ~= "function" then
			error("spawn(function, ...) needs a function", 2)
		end
		spawn(fn, ...)
	end
	g.stop = function()
		finish("stopped by script")
	end
	g.waitfor = function(cond, timeout)
		local till = timeout and clock() + timeout
		while not cond() do
			if till and clock() >= till then
				return false
			end
			rynth.sleep(100)
		end
		return true
	end
	g.on = function(name, fn)
		if type(name) ~= "string" or name == "" or type(fn) ~= "function" then
			error("on(event, function) needs an event name and a function", 2)
		end
		name = string.lower(name)
		if legacy[name] == nil then
			legacy[name] = {}
			rynth.hear(name)
		end
		table.insert(legacy[name], fn)
	end
	g.off = function(name, fn)
		local list = legacy[string.lower(tostring(name))]
		if list == nil then
			return
		end
		if fn == nil then
			table.clear(list)
			return
		end
		for i = #list, 1, -1 do
			if list[i] == fn then
				table.remove(list, i)
			end
		end
	end
end

-- `require(name)`: RynthLua's own modules, then the files of the script's folder.
local function require_module(name)
	name = string.match(tostring(name or ""), "^%s*(.-)%s*$")
	if name == "" then
		error("require(name) needs a module name", 2)
	end
	local key = string.lower(name)
	if run.loaded[key] ~= nil then
		return run.loaded[key]
	end
	local own = rynth.modules[key]
	if own ~= nil then
		run.loaded[key] = own(run)
		return run.loaded[key]
	end
	if not run.folder then
		error(string.format('require("%s"): no such module (single-file scripts can only require built-in modules)', name), 2)
	end
	local path = string.gsub(string.gsub(string.gsub(name, "%.lua$", ""), "\\", "/"), "%.", "/") .. ".lua"
	local text = D_files.package(path)
	if text == nil then
		error(string.format('require("%s"): no module or file %s in the script\'s folder', name, path), 2)
	end
	chunks[path] = true
	local v = source_of(path, text)()
	if v == nil then
		v = true
	end
	run.loaded[key] = v
	return v
end

-- Starting, and what else the host asks -----------------------------------------------------------

-- `on(name)`'s game events, until the script API says how each is heard.
rynth.hear = function() end

rynth.events["rynth.start"] = function(e)
	run = { name = e.name, folder = e.folder == true, ends = {}, loaded = {} }
	rynth.modules = {}
	rynth.each_tick, rynth.tick_end = {}, {}
	env = {}
	env._G = env
	core(env)
	env.require = require_module
	require("dereth.rynthlua.lang")(env, source_of)
	api = require("dereth.rynthlua.api")(env, run)
	chunks[e.file] = true
	chunks.exec, chunks.dynamic = true, true
	begun = true
	local ok, fn = pcall(source_of, e.file, e.source)
	if not ok then
		say("error: " .. told(nil, fn))
		finish("failed to load")
		return nil
	end
	spawn(fn)
	return nil
end

rynth.events["rynth.exec"] = function(e)
	local ok, fn = pcall(source_of, "exec", e.code)
	if not ok then
		say("error: " .. told(nil, fn))
		return nil
	end
	spawn(fn)
	return nil
end

rynth.events["rynth.stop"] = function()
	script_end()
	ended = "stopped"
	return nil
end

return rynth
