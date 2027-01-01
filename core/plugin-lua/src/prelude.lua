-- The plugin API's Lua-level bindings: every namespace a plugin sees, written over one host call.
--
-- This chunk runs once per VM, before the sandbox is sealed. It receives the host call, a compiler
-- for the plugin's own modules, the traceback function, the sources of the host's libraries
-- written in Lua, a function answering the milliseconds of its budget the entry in progress has
-- left and one giving the entry a load's time from now (for the host's own meta runner; it answers
-- the milliseconds), and returns the API table (whose entries become read-only globals) and the
-- event dispatcher (which the engine keeps and never exposes).

local hostcall, compile, traceback, libraries, budget_left, load_time, budget_spent, slots, rynth = ...

-- A RynthLua script's VM: the interrupt pauses a script thread whose turn is over (a yield nobody
-- in the script asked for). A coroutine the script made passes the pause up to the thread's turn.
if rynth ~= nil then
	local resume, yield, status = coroutine.resume, coroutine.yield, coroutine.status
	local running, yieldable = coroutine.running, coroutine.isyieldable
	local yielder = nil
	rynth.resume, rynth.pause = resume, yield
	-- Whether `co` gave way by its own `coroutine.yield` since it was last resumed.
	rynth.gave_way = function(co)
		return yielder == co
	end
	rynth.fresh = function()
		yielder = nil
	end
	coroutine.yield = function(...)
		yielder = running()
		return yield(...)
	end
	coroutine.resume = function(co, ...)
		yielder = nil
		local r = table.pack(resume(co, ...))
		while r[1] and status(co) == "suspended" and yielder ~= co do
			if yieldable() then
				yield()
			end
			yielder = nil
			r = table.pack(resume(co))
		end
		return unpack(r, 1, r.n)
	end
	coroutine.wrap = function(f)
		local co = coroutine.create(f)
		return function(...)
			local r = table.pack(coroutine.resume(co, ...))
			if not r[1] then
				error(r[2], 0)
			end
			return unpack(r, 2, r.n)
		end
	end
	rynth.hostcall, rynth.compile, rynth.traceback = hostcall, compile, traceback
	rynth.budget_left = budget_left
	rynth.events = {}
end

-- The library's `string.find` of a plain text, `string.split`, `table.move` and a `table.sort` of
-- texts run to their end in one step the time budget cannot stop, so work too long for one step is
-- done here in several.
do
	local find, split, move, sort = string.find, string.split, table.move, table.sort
	local STEP = 2 ^ 27 -- most bytes compared in one step
	local MOST = 2 ^ 24 -- more elements than a plugin's memory holds

	local function text(v, n, name)
		local kind = type(v)
		if kind ~= "string" and kind ~= "number" then
			error(string.format("invalid argument #%d to '%s' (string expected, got %s)", n, name, kind), 3)
		end
	end

	-- The first place of `p`, as it is, in `s` from `at` on.
	local function seek(s, p, at)
		local size = #p
		local places = math.max(1, STEP // size)
		while at + size - 1 <= #s do
			local i = find(string.sub(s, at, at + places + size - 2), p, 1, true)
			if i then
				return at + i - 1
			end
			at += places
		end
		return nil
	end

	string.find = function(s, p, init, plain)
		if type(s) ~= "string" or type(p) ~= "string" then
			text(s, 1, "find")
			text(p, 2, "find")
		elseif #s * #p > STEP
			and (init == nil or type(init) == "number")
			and (plain or not find(p, "[%^%$%*%+%?%.%(%[%%%-]"))
		then
			local at = if init == nil or init == 0 then 1
				elseif init < 0 then math.max(1, #s + init + 1)
				else init
			local i = seek(s, p, math.floor(at))
			if i then
				return i, i + #p - 1
			end
			return nil
		end
		return find(s, p, init, plain)
	end

	string.split = function(s, by)
		if type(s) ~= "string" then
			text(s, 1, "split")
		elseif type(by) == "string" and #s * #by > STEP then
			local out, at = {}, 1
			while true do
				local i = seek(s, by, at)
				table.insert(out, string.sub(s, at, (i or #s + 1) - 1))
				if not i then
					return out
				end
				at = i + #by
			end
		end
		return split(s, by)
	end

	table.move = function(from, first, last, to, into)
		if type(first) == "number" and type(last) == "number" and last - first >= MOST then
			error("too many elements to move", 2)
		end
		return move(from, first, last, to, into)
	end

	local function less(a, b)
		return a < b
	end

	table.sort = function(t, by)
		if by == nil and type(t) == "table" and type(rawget(t, 1)) == "string" then
			local n, longest = rawlen(t), 0
			for i = 1, n do
				local v = rawget(t, i)
				if type(v) == "string" then
					longest = math.max(longest, #v)
				end
			end
			if n * longest * math.log(n + 1, 2) > STEP then
				by = less
			end
		end
		return sort(t, by)
	end
end

local api = {}
local handlers = {} -- event name -> list of functions, in registration order
local timers = {} -- timer id -> { fn = function } or { co = coroutine }, and repeats
local commands = {} -- command name -> function
local modules = {} -- module name -> loaded value
local promises = {} -- action id -> its promise, until it settles
local services = {} -- service name -> the function that answers it

-- Events -----------------------------------------------------------------------------------------

function api.on(name, fn)
	assert(type(name) == "string", "on(name, fn): name must be a string")
	assert(type(fn) == "function", "on(name, fn): fn must be a function")
	local list = handlers[name]
	if list == nil then
		hostcall("events.subscribe", name)
		list = {}
		handlers[name] = list
	end
	table.insert(list, fn)
	return fn
end

function api.off(name, fn)
	local list = handlers[name]
	if list == nil then
		return false
	end
	for i, f in ipairs(list) do
		if f == fn then
			table.remove(list, i)
			if #list == 0 then
				handlers[name] = nil
				hostcall("events.unsubscribe", name)
			end
			return true
		end
	end
	return false
end

-- Output -----------------------------------------------------------------------------------------

function api.print(...)
	local parts = table.pack(...)
	for i = 1, parts.n do
		parts[i] = tostring(parts[i])
	end
	hostcall("console.print", table.concat(parts, "\t", 1, parts.n))
end

api.chat = {
	print = function(text, style)
		hostcall("chat.print", tostring(text), style)
	end,
	-- Say a line, or type a command, as the player would in the chat bar (`chat.send`).
	say = function(text)
		hostcall("chat.send", tostring(text))
	end,
	command = function(line)
		line = tostring(line)
		if string.sub(line, 1, 1) ~= "/" and string.sub(line, 1, 1) ~= "@" then
			line = "/" .. line
		end
		hostcall("chat.send", line)
	end,
	-- Hide an incoming line: `chat.hide(e)` or `chat.hide(e.line)` in a `chat.line` handler.
	hide = function(line)
		if type(line) == "table" then
			line = line.line
		end
		hostcall("chat.hide", line)
	end,
}

-- Type a meta's or a route's line as a command, or say it. `engine.command` answers it first when
-- given (with the meta's expression variables, `env`); a bot's command word (/vt, /ra, /mt, /ub)
-- the host refuses to send is left with a line in the console.
local function meta_line(line, engine, env)
	-- An empty line says nothing.
	if string.match(line, "^%s*$") ~= nil then
		return
	end
	if engine ~= nil and engine.command ~= nil and engine.command(line, env, engine.note) == true then
		return
	end
	local first = string.sub(line, 1, 1)
	local send = (first == "/" or first == "@") and api.chat.command or api.chat.say
	local ok, err = pcall(send, line)
	if not ok then
		if string.find(tostring(err), "bot's command word", 1, true) ~= nil then
			api.print("Not sent to the world: " .. line)
			return
		end
		error(err, 0)
	end
end

-- Commands ---------------------------------------------------------------------------------------

api.commands = {
	add = function(name, help, fn)
		assert(type(name) == "string", "commands.add(name, help, fn): name must be a string")
		assert(type(fn) == "function", "commands.add(name, help, fn): fn must be a function")
		hostcall("commands.add", name, help or "")
		commands[name] = fn
	end,
	remove = function(name)
		hostcall("commands.remove", name)
		commands[name] = nil
	end,
}

-- Tasks ------------------------------------------------------------------------------------------

local tasks = setmetatable({}, { __mode = "k" }) -- the coroutines `task.spawn` made

local function report(err)
	hostcall("task.error", tostring(err))
end

local function resume(co, ...)
	local ok, err = coroutine.resume(co, ...)
	if not ok then
		report(traceback(co, tostring(err)))
	end
end

api.task = {
	every = function(ms, fn)
		assert(type(fn) == "function", "task.every(ms, fn): fn must be a function")
		local id = hostcall("task.timer", ms, true)
		timers[id] = { fn = fn, again = true }
		return id
	end,
	after = function(ms, fn)
		assert(type(fn) == "function", "task.after(ms, fn): fn must be a function")
		local id = hostcall("task.timer", ms, false)
		timers[id] = { fn = fn }
		return id
	end,
	cancel = function(id)
		if timers[id] ~= nil then
			timers[id] = nil
			hostcall("task.cancel", id)
		end
	end,
	spawn = function(fn, ...)
		assert(type(fn) == "function", "task.spawn(fn, ...): fn must be a function")
		local co = coroutine.create(fn)
		tasks[co] = true
		resume(co, ...)
		return co
	end,
	sleep = function(ms)
		assert(coroutine.isyieldable(), "task.sleep can only be called inside task.spawn")
		local co = coroutine.running()
		local id = hostcall("task.timer", ms, false)
		timers[id] = { co = co }
		coroutine.yield()
	end,
	-- The milliseconds of its time budget the entry in progress has left (0 once it has run out),
	-- so that a task's long loop can sleep before it is stopped.
	budget_left = function()
		return budget_left()
	end,
	-- `task.checkpoint()`, between the pieces of long work: in a task, once the entry has spent a
	-- quarter of its budget, the work goes on in the plugin's next entry, which may come in the
	-- same frame while the host has time there. Elsewhere it does nothing.
	checkpoint = function()
		local co = coroutine.running()
		if co ~= nil and tasks[co] and coroutine.isyieldable() and budget_spent() >= 0.25 then
			local id = hostcall("task.soon")
			timers[id] = { co = co }
			coroutine.yield()
		end
	end,
}

-- The store --------------------------------------------------------------------------------------

local function scope(name)
	return setmetatable({}, {
		__index = function(_, key)
			return hostcall("store.get", name, key)
		end,
		__newindex = function(_, key, value)
			hostcall("store.set", name, key, value)
		end,
	})
end

api.store = { character = scope("character"), world = scope("world"), global = scope("global") }

-- The plugin's own files, read-only.
api.files = {
	package = function(path)
		assert(type(path) == "string", "files.package(path): path must be a string")
		return hostcall("files.package", path)
	end,
	-- Every file of the plugin's own package, by path.
	package_list = function()
		return hostcall("files.package_list")
	end,
	-- The plugin's data folder: files the player puts there, and files it saves there.
	data = function(path)
		assert(type(path) == "string", "files.data(path): path must be a string")
		return hostcall("files.data", path)
	end,
	data_list = function()
		return hostcall("files.data_list")
	end,
	save_data = function(path, text)
		assert(type(path) == "string" and type(text) == "string", "files.save_data(path, text) takes two strings")
		return hostcall("files.save_data", path, text)
	end,
	-- A report the next one replaces, written in the background (at most 64 KiB).
	publish_data = function(path, text)
		assert(type(path) == "string" and type(text) == "string", "files.publish_data(path, text) takes two strings")
		return hostcall("files.publish_data", path, text)
	end,
}

-- Promises -----------------------------------------------------------------------------------------

-- A property table keyed by number, from the host's text keys.
local function numbered(t)
	if t == nil then
		return nil
	end
	local out = {}
	for k, v in pairs(t) do
		out[tonumber(k) or k] = v
	end
	return out
end

local promise_methods = {}
local promise_meta = {
	__index = promise_methods,
	__tostring = function(p)
		return "promise " .. tostring(p.action) .. " (" .. p.state .. ")"
	end,
}

local function new_promise(id, action, transform)
	local p = setmetatable(
		{ id = id, action = action, state = "pending", waiters = {}, callbacks = {}, transform = transform },
		promise_meta
	)
	promises[id] = p
	return p
end

-- End promise `p`: completed with `value`, or failed with `value` as its reason; `call(f, arg)`
-- runs each callback.
local function settle(p, ok, value, call, door, creature)
	if ok then
		p.state, p.value = "completed", value
		if p.transform ~= nil then
			p.value = p.transform(p.value)
		end
	else
		p.state, p.reason = "failed", value
		p.door, p.creature = door, creature
	end
	for _, cb in ipairs(p.callbacks) do
		local f = cb[1]
		local arg = p.value
		if p.state == "failed" then
			f, arg = cb[2], p.reason
		end
		if f ~= nil then
			call(f, arg, p.door)
		end
	end
	for _, co in ipairs(p.waiters) do
		resume(co)
	end
end

-- `p:next(on_done, on_failed)`: call one of them when the action ends (at once if it has).
-- `on_failed` is called with the reason, and for a move along a door stopped, that door (`p.door`).
function promise_methods:next(on_done, on_failed)
	if self.state == "completed" then
		if on_done then
			on_done(self.value)
		end
	elseif self.state == "failed" then
		if on_failed then
			on_failed(self.reason, self.door)
		end
	else
		table.insert(self.callbacks, { on_done, on_failed })
	end
	return self
end

-- Waits for a promise inside `task.spawn`: answers its value, or raises its failure.
function api.await(p)
	assert(getmetatable(p) == promise_meta, "await(p): p must be a promise")
	if p.state == "pending" then
		assert(coroutine.isyieldable(), "await can only be called inside task.spawn")
		table.insert(p.waiters, coroutine.running())
		coroutine.yield()
	end
	if p.state == "completed" then
		return p.value
	end
	error(tostring(p.action) .. " failed: " .. tostring(p.reason), 2)
end

-- As `await`, but answers `true, value` or `false, reason` instead of raising.
function api.pawait(p)
	local ok, v = pcall(api.await, p)
	if ok then
		return true, v
	end
	return false, p.reason
end

local function request(name, args, transform)
	return new_promise(hostcall("act.request", name, args or {}), name, transform)
end

-- An appraisal's property tables keyed by number.
local function appraisal_value(a)
	if type(a) ~= "table" then
		return a
	end
	for _, k in ipairs({ "ints", "int64s", "floats", "strings", "bools" }) do
		a[k] = numbered(a[k])
	end
	return a
end

api.act = {
	select = function(id)
		return request("act.select", { id = id })
	end,
	clear_selection = function()
		return request("act.clear_selection")
	end,
	-- `act.close_container([id])`: the open corpse or chest closed.
	close_container = function(id)
		return request("act.close_container", { id = id })
	end,
	use = function(id)
		return request("act.use", { id = id })
	end,
	-- `act.use_on(item, target, { purpose = "heal" })`: a wielded item's own spell used as a heal
	-- counts as one.
	use_on = function(item, target, opts)
		opts = opts or {}
		return request("act.use_on", { item = item, target = target, purpose = opts.purpose })
	end,
	appraise = function(id)
		return request("act.appraise", { id = id }, appraisal_value)
	end,
	-- `act.confirm(question, yes)`: the answer to a `craft.confirm` question about the plugin's own
	-- combine.
	confirm = function(question, yes)
		return request("act.confirm", { question = question, yes = yes })
	end,
}

api.craft = {
	-- `craft.recipes(ids)`: what the character's items make used on one another, where the world
	-- answers.
	recipes = function(items)
		return request("craft.recipes", { items = items })
	end,
}

-- The character's contracts, as the game's quest tracker keeps them.
api.quests = {
	list = function()
		return hostcall("quests.list")
	end,
	get = function(id)
		return hostcall("quests.get", id)
	end,
	-- `quests.abandon(id)`: give up a contract; settled once the server takes it away.
	abandon = function(id)
		return request("quests.abandon", { id = id })
	end,
	-- The character's quest flags as the server last listed them, or that it does not share them;
	-- nil before the first answer.
	flags = function()
		return hostcall("quests.flags")
	end,
	-- `quests.refresh_flags()`: ask the server for them; settled with the answer.
	refresh_flags = function()
		return request("quests.refresh_flags")
	end,
}

-- The player's keys, by what they do: an action's name (`"UseQuickSlot_5"`) or one of the
-- plugin's own commands (`{ command = "pin 3" }`).
api.bindings = {
	-- The keys on it, by name.
	of = function(target)
		return hostcall("bindings.of", target)
	end,
	-- What giving it the key `token` stands for would do: `{ state, from }`.
	check = function(target, token)
		return hostcall("bindings.check", target, token)
	end,
	-- `bindings.capture()`: the host's prompt for a key; settled with `{ key, token }`, or nil
	-- when the player cancels. Only after a gesture.
	capture = function()
		return request("bindings.capture")
	end,
	-- `bindings.bind(target, token)`: give it the key, taken from whatever had it. Only after a
	-- gesture.
	bind = function(target, token)
		return request("bindings.bind", { target = target, token = token })
	end,
	-- `bindings.unbind(target, key)`: take the key named `key` off it. Only after a gesture.
	unbind = function(target, key)
		return request("bindings.unbind", { target = target, key = key })
	end,
}

-- The game's shortcut bar.
api.toolbar = {
	-- `{ slots }`: each slot that holds something; nil before the character is in the world.
	get = function()
		return hostcall("toolbar.get")
	end,
}

-- The status board between the plugins in this client: short values each publishes under keys of
-- its own, read by the others or heard as `status.changed` once they subscribe.
api.status = {
	-- `status.publish(key, value)`: publish a value under one of the plugin's keys; nil withdraws it.
	publish = function(key, value)
		return hostcall("status.publish", key, value)
	end,
	read = function(plugin, key)
		return hostcall("status.read", plugin, key)
	end,
	read_all = function(plugin)
		return hostcall("status.read_all", plugin)
	end,
	subscribe = function(plugin)
		return hostcall("status.subscribe", plugin)
	end,
	unsubscribe = function(plugin)
		return hostcall("status.unsubscribe", plugin)
	end,
}

api.items = {
	move = function(id, container, slot)
		return request("items.move", { id = id, container = container, slot = slot })
	end,
	split = function(id, count, container)
		return request("items.split", { id = id, count = count, container = container })
	end,
	merge = function(id, target, count)
		return request("items.merge", { id = id, target = target, count = count })
	end,
	drop = function(id)
		return request("items.drop", { id = id })
	end,
	give = function(id, target, count)
		return request("items.give", { id = id, target = target, count = count })
	end,
	wield = function(id, opts)
		return request("items.wield", { id = id, purpose = opts and opts.purpose, offhand = opts and opts.offhand })
	end,
	unwield = function(id, opts)
		return request("items.unwield", { id = id, purpose = opts and opts.purpose })
	end,
	inscribe = function(id, text)
		return request("items.inscribe", { id = id, text = text })
	end,
	salvage = function(ids, tool)
		return request("items.salvage", { ids = ids, tool = tool })
	end,
}

api.vendor = {
	-- `vendor.buy{ {id = …, count = …}, … }`
	buy = function(items)
		return request("vendor.buy", { items = items })
	end,
	sell = function(ids)
		return request("vendor.sell", { ids = ids })
	end,
	close = function()
		return request("vendor.close")
	end,
	fill_components = function(max_price)
		return request("vendor.fill_components", { max_price = max_price })
	end,
	info = function()
		return hostcall("vendor.info")
	end,
}

api.trade = {
	open = function(player)
		return request("trade.open", { id = player })
	end,
	add = function(id)
		return request("trade.add", { id = id })
	end,
	accept = function()
		return request("trade.accept")
	end,
	decline = function()
		return request("trade.decline")
	end,
	reset = function()
		return request("trade.reset")
	end,
	close = function()
		return request("trade.close")
	end,
	info = function()
		return hostcall("trade.info")
	end,
}

api.social = {
	fellowship_create = function(name, share_xp)
		return request("social.fellowship_create", { name = name, share_xp = share_xp })
	end,
	fellowship_quit = function(disband)
		return request("social.fellowship_quit", { disband = disband })
	end,
	fellowship_recruit = function(id)
		return request("social.fellowship_recruit", { id = id })
	end,
	fellowship_dismiss = function(id)
		return request("social.fellowship_dismiss", { id = id })
	end,
	fellowship_leader = function(id)
		return request("social.fellowship_leader", { id = id })
	end,
	fellowship_openness = function()
		return request("social.fellowship_openness")
	end,
	friend_add = function(name)
		return request("social.friend_add", { name = name })
	end,
	answer = function(question, yes)
		return request("social.answer", { question = question, yes = yes })
	end,
	friend_remove = function(id)
		return request("social.friend_remove", { id = id })
	end,
}

api.character = {
	raise_skill = function(id)
		return request("character.raise_skill", { id = id })
	end,
	train_skill = function(id)
		return request("character.train_skill", { id = id })
	end,
	raise_attribute = function(id)
		return request("character.raise_attribute", { id = id })
	end,
	raise_vital = function(id)
		return request("character.raise_vital", { id = id })
	end,
	set_shortcut = function(slot, id)
		return request("character.set_shortcut", { slot = slot, id = id })
	end,
	-- `character.use_shortcut(slot)`: use what shortcut slot `slot` (1 to 18) holds, as `act.use`.
	use_shortcut = function(slot)
		return request("character.use_shortcut", { slot = slot })
	end,
	set_option = function(name, value)
		return request("character.set_option", { name = name, value = value })
	end,
}

api.magic = {
	-- `magic.cast(spell, target, { purpose = "heal" })`: a Life spell cast as a heal counts as one.
	cast = function(spell, target, opts)
		opts = opts or {}
		return request("magic.cast", { spell = spell, target = target, purpose = opts.purpose })
	end,
	spell = function(id)
		return hostcall("magic.spell", id)
	end,
	find = function(name)
		return hostcall("magic.find", name)
	end,
	known = function(from, count)
		return hostcall("magic.known", from, count)
	end,
}

-- An object handle or id as an id; anything else unchanged.
local function id_or(v)
	if type(v) == "table" and rawget(v, "id") ~= nil and getmetatable(v) ~= nil then
		return rawget(v, "id")
	end
	return v
end

-- Lines of sight to `targets` (objects, handles or places) with `opts`, as `nav.sights` answers:
-- each target, and `opts.from`, as an id where it is an object.
local function sight_records(targets, opts)
	local list = {}
	for i, t in ipairs(targets) do
		list[i] = id_or(t)
	end
	local o
	if opts ~= nil then
		o = {}
		for k, v in pairs(opts) do
			o[k] = v
		end
		if o.from ~= nil then
			o.from = id_or(o.from)
		end
	end
	return hostcall("nav.sights", list, o)
end

-- Point `i` of a list of places: a plain list's own table, or, for a packed list (a table of
-- parallel lists of numbers, one for each field of a point), a place made of the lists' entries `i`.
-- A packed list goes to the host as it is: only a point asked for is made into a table.
local function point_at(points, i)
	if points[1] ~= nil then
		return points[i]
	end
	local p = {}
	for k, list in pairs(points) do
		p[k] = list[i]
	end
	return p
end

-- A movement target: an object (handle or id) or a place table.
local function target_of(t)
	t = id_or(t)
	if type(t) == "number" then
		return { object = t }
	end
	return { position = t }
end

-- A journey's target: an object, a place, a cell alone, a known portal's destination, a recall's
-- landing.
local function journey_target(t)
	t = id_or(t)
	if type(t) == "number" then
		return { object = t }
	end
	if type(t) == "table" and (t.portal ~= nil or t.recall ~= nil) then
		return { portal = t.portal, recall = t.recall }
	end
	if type(t) == "table" and t.cell ~= nil and t.x == nil and t.ns == nil then
		return { cell = t.cell }
	end
	return { position = t }
end

api.combat = {
	-- "peace", or "combat": the mode the held equipment calls for.
	set_mode = function(mode, opts)
		return request("combat.set_mode", { mode = mode, purpose = opts and opts.purpose })
	end,
	-- `combat.attack(target, { height = "medium", power = 0.5 })`: one swing (or shot) at target.
	attack = function(target, opts)
		opts = opts or {}
		return request("combat.attack", { target = id_or(target), height = opts.height, power = opts.power })
	end,
	-- Stop attacking: the attack being charged or repeated is cancelled, and this plugin's
	-- attacks queued or in flight fail as "stopped".
	stop = function()
		return request("combat.stop")
	end,
	-- Whether the character is in a combat mode.
	fighting = function()
		return hostcall("player.get", "combat_mode") ~= 1
	end,
}

api.nav = {
	move_to = function(target, range)
		local args = target_of(target)
		args.range = range
		return request("nav.move_to", args)
	end,
	-- `nav.move_along(points, { range, on_point })`: one movement through a list of places, plain
	-- or packed, strictly: run with the forward key and steered between them, each come within
	-- `range` of (2 m) in turn and no corner cut. `on_point(i, point)` hears each reached.
	move_along = function(points, opts)
		opts = opts or {}
		local p = request("nav.move_along", { points = points, range = opts.range })
		if opts.on_point then
			local function heard(e)
				if e.id == p.id then
					opts.on_point(e.index, point_at(points, e.index))
				end
			end
			api.on("nav.point_reached", heard)
			local function done()
				api.off("nav.point_reached", heard)
			end
			p:next(done, done)
		end
		return p
	end,
	follow = function(object, range)
		return request("nav.follow", { object = id_or(object), range = range })
	end,
	-- `nav.face(heading, { at_once })`: turn to `heading` (degrees); `at_once`, set it on the
	-- spot instead, standing or running.
	face = function(heading, opts)
		opts = opts or {}
		return request("nav.face", { heading = heading, at_once = opts.at_once })
	end,
	-- `nav.jump{ ms, heading, walk, direction }`: face `heading` (when given), charge the jump for
	-- `ms` (0 to 1000; the power bar is full at 1000) holding the walk key when `walk` and the
	-- `direction` it leaps in (`forward`, `backward`, `strafe_left`, `strafe_right`), then leap.
	jump = function(opts)
		opts = opts or {}
		return request("nav.jump", {
			ms = opts.ms or 0,
			heading = opts.heading,
			walk = opts.walk and true or false,
			direction = opts.direction,
		})
	end,
	-- `nav.sit()`: sit until the movement is stopped, replaced or interrupted, then stand.
	sit = function()
		return request("nav.sit", {})
	end,
	-- `nav.motion(kind, ms, { walk })`: hold one movement control (`forward`, `backward`,
	-- `strafe_left`, `strafe_right`, `turn_left`, `turn_right`) for `ms`, then let go; with no
	-- `ms`, until `nav.release(kind)`.
	motion = function(kind, ms, opts)
		return request("nav.motion", {
			kind = kind,
			ms = ms,
			walk = opts ~= nil and opts.walk and true or false,
		})
	end,
	-- `nav.release(kind)`: let go of the control a motion with no `ms` holds.
	release = function(kind)
		hostcall("act.request", "nav.release", { kind = kind })
	end,
	autorun = function(on)
		return request("nav.autorun", { on = on and true or false })
	end,
	-- `nav.stop()`: end the plugin's movement; given a movement's promise, only if it is that one.
	stop = function(movement)
		local only = type(movement) == "table" and movement.state ~= nil and movement.id or nil
		hostcall("act.request", "nav.stop", { id = only })
	end,
	-- The id of the plugin moving the character, or nil.
	owner = function()
		return hostcall("nav.owner")
	end,
	-- `nav.path_to(target, opts)`: a journey there, by walking, portals and recalls, as one
	-- promise. `target` is an object, a place, `{ cell = 0x… }`, `{ portal = "name" }` (where a
	-- known portal sends) or `{ recall = "lifestone" | "marketplace" | spell }` (where a recall
	-- landed). `opts`: `portals`, `recalls` (false leaves them out), `show` (false: the host does
	-- not draw it), `max_fall_health_share` (0 to 1: the drops off ledges may cost, together, up
	-- to that share of the character's health; 0, the default, only drops it lands from unhurt),
	-- and `on_planned`, `on_leg`, `on_learned`, called with this journey's events.
	path_to = function(target, opts)
		opts = opts or {}
		local p = request("nav.path_to", {
			target = journey_target(target),
			opts = {
				portals = opts.portals,
				recalls = opts.recalls,
				show = opts.show,
				max_fall_health_share = opts.max_fall_health_share,
			},
		})
		local heard = {}
		for name, fn in pairs({
			["nav.journey_planned"] = opts.on_planned,
			["nav.journey_leg"] = opts.on_leg,
			["nav.journey_learned"] = opts.on_learned,
		}) do
			local h = function(e)
				if e.id == p.id then
					fn(e)
				end
			end
			api.on(name, h)
			table.insert(heard, { name, h })
		end
		local function done()
			for _, h in ipairs(heard) do
				api.off(h[1], h[2])
			end
		end
		p:next(done, done)
		return p
	end,
	-- `nav.plan(target, opts)`: the journey `nav.path_to` would take, without moving: a promise of
	-- `{ legs, seconds }`.
	plan = function(target, opts)
		opts = opts or {}
		return request("nav.plan", {
			target = journey_target(target),
			opts = {
				portals = opts.portals,
				recalls = opts.recalls,
				max_fall_health_share = opts.max_fall_health_share,
			},
		})
	end,
	-- `nav.path(target, opts)`: the walking route there as the client plans it, round walls and
	-- through doors, without moving: a promise of `{ points, doors, length, complete }`. `target`
	-- is an object, a place or `{ cell = 0x… }`; `opts.from` (an object or a place) plans it from
	-- there, and `opts.near` (metres) ends it within that far of the target.
	path = function(target, opts)
		local from = opts ~= nil and opts.from or nil
		return request("nav.path", {
			target = journey_target(target),
			from = from ~= nil and id_or(from) or nil,
			near = opts ~= nil and opts.near or nil,
		})
	end,
	-- `nav.sight(target [, from [, opts]])`: whether a straight line from the character (or
	-- `from`) to an object or a place is clear, a metre above each end; nil where the host cannot
	-- tell. `opts` asks what `nav.sights` does of each line.
	sight = function(target, from, opts)
		if opts == nil then
			return hostcall("nav.sight", id_or(target), from ~= nil and id_or(from) or nil)
		end
		local o = {}
		for k, v in pairs(opts) do
			o[k] = v
		end
		o.from = from
		return sight_records({ target }, o)[1].clear
	end,
	-- `nav.sights(targets, opts)`: lines of sight to up to 64 objects or places at once, one record
	-- per target in order: `{ clear, at, object }`, `{}` where the host cannot tell, or
	-- `{ busy = true }` past the frame's budget. `opts`: `from`, `margin`, `creatures`, `height`,
	-- `target_height`.
	sights = sight_records,
	-- `nav.walkable(from, to)`: whether a body walking straight from one object or place to
	-- another gets there: `{ clear = true }`, or `{ clear = false, stop, why, object }`.
	walkable = function(from, to)
		return hostcall("nav.walkable", id_or(from), id_or(to))
	end,
	-- `nav.stand(place, opts)`: the place a body is put down to stand at or near an object or a
	-- place, within `opts.within` metres: `{ at, ground, distance }`, or `{}` where none is that
	-- near.
	stand = function(place, opts)
		return hostcall("nav.stand", id_or(place), opts)
	end,
	-- `nav.ray(from, to, opts)`: where a ray between two objects or places first meets something:
	-- `{ clear = true }`, or `{ clear = false, at, what, object, normal }`.
	ray = function(from, to, opts)
		return hostcall("nav.ray", id_or(from), id_or(to), opts)
	end,
	-- `nav.where(place)`: a promise of what ground an object or a place is on:
	-- `{ kind, landblock, cell, area }`, two places with the same `area` joined by walking.
	where = function(place)
		return request("nav.where", { place = id_or(place) })
	end,
	-- `nav.shot(from, to, opts)`: whether a projectile launched at `opts.speed` metres a second
	-- reaches from one object or place to another, along what arc, and whether the arc is clear:
	-- `{ reach = false }`, or `{ reach = true, angle, apex, seconds, clear, at, what, object }`.
	-- `opts`: `speed`, `high` (the lob), `straight` (no fall), `radius`, `height`,
	-- `target_height`.
	shot = function(from, to, opts)
		return hostcall("nav.shot", id_or(from), id_or(to), opts)
	end,
	-- `nav.rooms(place)`: a promise of the rooms of the dungeon or building an object or a place is
	-- in, and the ways between them: `{ kind, rooms, ways }`.
	rooms = function(place)
		return request("nav.rooms", { place = id_or(place) })
	end,
	-- The journey this plugin has under way, or nil.
	journey = function()
		return hostcall("nav.journey")
	end,
	-- Show or hide the host's drawing of this plugin's journey.
	show_journey = function(on)
		return hostcall("nav.show_journey", on and true or false)
	end,
	-- The portals this world's store knows; `filter` (optional) keeps those whose name holds
	-- `name`, within `within` meters of `near` (a place; the character when left out), nearest
	-- first when measured, at most `limit` of them.
	-- `nav.search(text, opts)`: the portals and places whose names have words beginning with
	-- `text`'s, nearest first: `{ total, items }` (see the reference).
	search = function(text, opts)
		return hostcall("nav.search", text or "", opts)
	end,
	-- `nav.knowledge()`: how many portals and places the client knows, by where it learned them.
	knowledge = function()
		return hostcall("nav.knowledge")
	end,
	-- The portals this world's store knows. `filter` (optional): `name`, `landblock`, `near`,
	-- `within`, `limit` and `from`. With nothing that narrows it, a page: the 100 nearest (or
	-- `limit`, at most 250) from the `from`th; the next page is `from + limit`.
	known_portals = function(filter)
		return hostcall("nav.known_portals", filter)
	end,
	-- The places the client knows of this world: those the game's data names (towns, landmarks
	-- and houses, `source = "data"`), and those it learned by sight or the server publishes.
	-- `filter` (optional) as `known_portals`'s, paged the same way, and `kind`, a kind or a list
	-- of kinds.
	known_places = function(filter)
		return hostcall("nav.known_places", filter)
	end,
	-- Where the character's recalls have sent it.
	recalls = function()
		return hostcall("nav.recalls")
	end,
}

api.session = {
	info = function()
		return hostcall("session.info")
	end,
	select_character = function(character)
		return request("session.select_character", { character = character })
	end,
	-- `opts.notice`: a short text for the character screen.
	logout = function(opts)
		return request("session.logout", type(opts) == "table" and { notice = opts.notice } or nil)
	end,
	quit = function()
		return request("session.quit")
	end,
}

api.automation = {
	state = function(activity)
		return hostcall("automation.state", activity)
	end,
	take = function(activity)
		return hostcall("automation.take", tostring(activity))
	end,
	release = function(activity)
		return hostcall("automation.release", tostring(activity))
	end,
	set = function(activity, on)
		return hostcall("automation.set", tostring(activity), on == true)
	end,
	set_option = function(name, value)
		return hostcall("automation.set_option", tostring(name), value)
	end,
	publish = function(activity, doing)
		return hostcall("automation.publish", tostring(activity), doing)
	end,
	-- A meta's engine (`meta.load_met(text, { engine = automation.engine() })`): its options by
	-- VTank name switch the native features, and "get option" reads them.
	engine = function()
		return {
			-- The run as the meta follows it: "running", "paused", "stopped" or "off".
			running = function()
				return hostcall("automation.running")
			end,
			-- RynthAi's ranav[]: the route walked, as one JSON line.
			nav = function()
				return hostcall("automation.nav")
			end,
			-- Whether the route walked is none, has no points or is walked to its end (`NavEmpty`).
			route_empty = function()
				return hostcall("automation.route_empty") == true
			end,
			-- Metres over the ground to the route's nearest point to walk to, or nil.
			route_distance = function()
				local p = api.game.player.position
				return p and p.x and hostcall("automation.route_distance", p.cell, p.x, p.y) or nil
			end,
			set_option = function(name, value)
				local r = hostcall("automation.set_option", tostring(name), value)
				return r ~= nil and r.ok == true, r and r.why
			end,
			option = function(name)
				local r = hostcall("automation.option", tostring(name))
				return r
			end,
			-- A meta's line that is a bot's command word (`/vt`, `/mt`, `/ub`, `/ra`), answered by
			-- `dereth.botwords`: the world's words through the plugin interface, the automation's
			-- through `automation.command`. `env`: the meta's expression variables (`/ub mexec`).
			-- What isn't done is printed; `note(text, failed)` hears every answer instead.
			command = function(line, env, note)
				return api.require("dereth.botwords").run(line, { env = env, note = note })
			end,
			-- The priority Auto-Combat's monster rules give a monster (`MonsterPriorityCountWithin`).
			priority = function(obj)
				return hostcall("automation.priority", type(obj) == "table" and obj.id or obj)
			end,
			-- A meta's NeedToBuff: Auto-Buff has a buff due (or would, were it on).
			need_to_buff = function()
				return hostcall("automation.need_to_buff") == true
			end,
		}
	end,
}

api.peers = {
	send = function(channel, data)
		hostcall("peers.send", tostring(channel), data)
	end,
}

api.net = {
	-- `net.fetch(url)` or `net.fetch{ url = …, method = …, headers = { … }, body = …, as = "image" }`
	fetch = function(req)
		if type(req) == "string" then
			req = { url = req }
		end
		return request("net.fetch", req)
	end,
}

-- Regular expressions in the dialect VTank metas are written in: `regex.match(pattern, text,
-- ignore_case)` answers { text, groups = { … }, named = { … } } for the first match, or nil.
api.regex = {
	match = function(pattern, text, ignore_case)
		return hostcall("text.match", tostring(pattern), tostring(text), ignore_case and true or false)
	end,
}

api.policy = {
	info = function()
		return hostcall("policy.info")
	end,
}

-- Markers ------------------------------------------------------------------------------------------

local marker_meta = {
	__index = {
		remove = function(self)
			return hostcall("overlay.remove", self.id)
		end,
	},
}

local function marker_fields(t)
	local out = {}
	for k, v in pairs(t or {}) do
		out[k] = v
	end
	if out.object ~= nil then
		out.object = id_or(out.object)
	end
	if out.to_object ~= nil then
		out.to_object = id_or(out.to_object)
	end
	return out
end

local function marker_kind(kind)
	return {
		add = function(_, t)
			local id = hostcall("overlay.add", kind, marker_fields(t))
			return setmetatable({ id = id }, marker_meta)
		end,
		clear = function(_)
			hostcall("overlay.clear", kind)
		end,
	}
end

api.markers = {
	world = marker_kind("world"),
	radar = marker_kind("radar"),
	map = marker_kind("map"),
	-- One arrow per plugin: `markers.arrow:set{ object = … }` or `{ position = … }`.
	arrow = {
		set = function(_, t)
			local id = hostcall("overlay.add", "arrow", marker_fields(t))
			return setmetatable({ id = id }, marker_meta)
		end,
		clear = function(_)
			hostcall("overlay.clear", "arrow")
		end,
	},
	clear = function()
		hostcall("overlay.clear")
	end,
}

-- World drawing: lines, rings, squares and floating text in the 3-D view (`overlay.world`).
-- `draw.line{ object|position, to_object|to_position, color, width, height }`,
-- `draw.ring{ object|position, radius, … }`, `draw.square{ object|position, radius, … }`,
-- `draw.text{ object|position, label, height, color }`,
-- `draw.path{ points, look, image, width, height, color, glow, fade, drift, reach, from_player }`
-- (kept by the host, which draws it from the character on and moves it as time passes; its points
-- a list of places, or packed lists of numbers handed over as they are); each
-- answers a handle with `:remove()`. What stands in front of a shape hides it unless it says
-- `on_top = true`.
local function shape(name)
	return function(t)
		local f = marker_fields(t)
		f.shape = name
		local id = hostcall("overlay.add", "shape", f)
		return setmetatable({ id = id }, marker_meta)
	end
end
api.draw = {
	line = shape("line"),
	ring = shape("ring"),
	square = shape("square"),
	text = shape("text"),
	path = shape("path"),
	-- `draw.batch{ lines, rings, triangles, on_top }`: the plugin's whole batch of world drawing,
	-- replacing the one before; nil draws none.
	batch = function(t)
		hostcall("overlay.batch", t)
	end,
	clear = function()
		hostcall("overlay.clear", "shape")
	end,
	-- The nametags layer: a label over every player, monster, NPC or portal (as named) within
	-- `within` metres, the nearest `limit` of them, with its health when `health` is true. One a
	-- plugin; nil turns it off.
	nametags = function(t)
		hostcall("overlay.clear", "nametags")
		if t == nil then
			return nil
		end
		local id = hostcall("overlay.add", "nametags", marker_fields(t))
		return setmetatable({ id = id }, marker_meta)
	end,
}

-- Game state -------------------------------------------------------------------------------------

local object_methods = {
	distance = function(self)
		return hostcall("object.distance", rawget(self, "id"))
	end,
	int = function(self, key)
		return hostcall("object.int", rawget(self, "id"), key)
	end,
	float = function(self, key)
		return hostcall("object.float", rawget(self, "id"), key)
	end,
	str = function(self, key)
		return hostcall("object.string", rawget(self, "id"), key)
	end,
	bool = function(self, key)
		return hostcall("object.bool", rawget(self, "id"), key)
	end,
	int64 = function(self, key)
		return hostcall("object.int64", rawget(self, "id"), key)
	end,
	did = function(self, key)
		return hostcall("object.did", rawget(self, "id"), key)
	end,
	iid = function(self, key)
		return hostcall("object.iid", rawget(self, "id"), key)
	end,
	-- What the client knows of its health: { current, max, fraction }, { fraction } for the
	-- selected object's bar alone, or nil.
	health = function(self)
		return hostcall("object.health", rawget(self, "id"))
	end,
	-- Any property by its type's name: "int", "int64", "float", "string", "bool", "did", "iid".
	prop = function(self, ty, key)
		local op = ({ int = "object.int", int64 = "object.int64", float = "object.float",
			string = "object.string", bool = "object.bool", did = "object.did", iid = "object.iid" })[ty]
		assert(op ~= nil, "prop(type, key): type is int, int64, float, string, bool, did or iid")
		return hostcall(op, rawget(self, "id"), key)
	end,
	-- The last appraisal, or nil: { success, ints, int64s, floats, strings, bools, spells }.
	appraisal = function(self)
		return appraisal_value(hostcall("object.appraisal", rawget(self, "id")))
	end,
	-- Every property the client knows of it, by number: { ints, int64s, floats, strings, bools,
	-- dids, iids }; with `ty` ("int", "string", ...), that type's table alone; nil once it is gone.
	properties = function(self, ty)
		local t = hostcall("object.properties", rawget(self, "id"), ty)
		if t == nil then
			return nil
		end
		if ty ~= nil then
			return numbered(t)
		end
		local out = {}
		for k, v in pairs(t) do
			out[k] = numbered(v)
		end
		return out
	end,
}

-- What the game has answered in this entry: the game is the frame's for the whole entry, so a
-- field read again is not asked of the host again. The host empties it as each entry begins.
-- `game.player`'s fields, each object's fields by its id (those that are not tables: a table read
-- again is a new one, as the plugin may change what it is given), and the handles of the player's
-- items.
local player_seen = {}
local object_seen = {}
local items_seen = nil
local NOTHING = {}

local object_meta = {}
object_meta.__index = function(obj, key)
	local m = object_methods[key]
	if m ~= nil then
		return m
	end
	local id = rawget(obj, "id")
	local seen = object_seen[id]
	local v = seen and seen[key]
	if v == nil then
		v = hostcall("object.get", id, key)
		if type(v) ~= "table" then
			if seen == nil then
				seen = {}
				object_seen[id] = seen
			end
			seen[key] = v == nil and NOTHING or v
		end
		return v
	end
	if v == NOTHING then
		return nil
	end
	return v
end
object_meta.__newindex = function()
	error("an object handle is read-only", 2)
end
object_meta.__tostring = function(obj)
	return string.format("object 0x%08X", rawget(obj, "id"))
end

local function object(id)
	if id == nil then
		return nil
	end
	return setmetatable({ id = id }, object_meta)
end

-- Entries into the VM so far: what a library reads of the game can be kept for one entry.
local entries = 0
local function new_entry()
	entries = entries + 1
	table.clear(player_seen)
	table.clear(object_seen)
	items_seen = nil
end
local function entry()
	return entries
end

api.game = {
	player = setmetatable({}, {
		__index = function(_, key)
			local v = player_seen[key]
			if v == nil then
				v = hostcall("player.get", key)
				player_seen[key] = v == nil and NOTHING or v
				return v
			end
			if v == NOTHING then
				return nil
			end
			return v
		end,
		__newindex = function()
			error("game.player is read-only", 2)
		end,
	}),
	world = {
		get = function(_, id)
			if hostcall("object.exists", id) then
				return object(id)
			end
			return nil
		end,
		-- `find(filter, pred)`: the objects the filter matches (see `api.md`), kept only where
		-- `pred(object)` is true when a predicate is given.
		find = function(_, filter, pred)
			if type(filter) == "function" then
				filter, pred = nil, filter
			end
			local found = {}
			for _, id in ipairs(hostcall("world.find", filter or {})) do
				local o = object(id)
				if pred == nil or pred(o) then
					table.insert(found, o)
				end
			end
			return found
		end,
		-- The first object `find` answers, or nil.
		first = function(self, filter, pred)
			return self:find(filter, pred)[1]
		end,
	},
	selection = function()
		return object(hostcall("world.selection"))
	end,
	-- The character's own integer property `key` (a game property number), or nil.
	player_int = function(key)
		return hostcall("player.int", key)
	end,
	-- The ambient light the world is drawn with (`world.light`): `{ ambient, without_floor, floor }`,
	-- each `0xRRGGBB`; nil while no world is drawn.
	light = function()
		return hostcall("world.light")
	end,
	-- A floor under that light, `0xRRGGBB`, from the next frame; 0 takes it away.
	light_floor = function(floor)
		hostcall("world.light_floor", floor)
	end,
	inventory = setmetatable({
		-- Every item the player holds, as handles: a new list each call, of handles made once an
		-- entry from ids asked of the host once an entry.
		items = function()
			if items_seen == nil then
				items_seen = {}
				for _, id in ipairs(hostcall("inventory.items")) do
					table.insert(items_seen, object(id))
				end
			end
			return table.clone(items_seen)
		end,
		-- The packs, the main pack first and then the side packs in the order it shows them:
		-- `{ id, name, capacity, used }` each.
		packs = function()
			return hostcall("inventory.packs") or {}
		end,
	}, {
		__index = function(_, key)
			if key == "open_container" then
				return hostcall("inventory.open_container")
			elseif key == "free_slots" then
				return hostcall("inventory.free_slots")
			end
			return nil
		end,
	}),
}

-- The equipment slots by name (`game.slots`), each its bit of the location mask an object's
-- `slot` holds, read only.
api.game.slots = table.freeze(slots)

-- The game's own data, read only (`game.data`): a landblock's terrain and cells, a dungeon cell's
-- place, portals and floor, for maps.
api.game.data = {
	landblock = function(id)
		return hostcall("data.landblock", id)
	end,
	cell = function(id)
		return hostcall("data.cell", id)
	end,
}

-- A file the player picks for the plugin, each time in a dialog the host owns (`files.import`):
-- `files.import{ prompt = "…", extensions = { "met" } }` is a promise of `{ name, text }`, failed
-- `refused` when the player declines.
api.files.import = function(t)
	return request("files.import", t or {})
end
-- Sounds (`audio.play`): `audio.play(sound, volume)` plays one of the game's own by its id, or a
-- WAV file of the package by its path, once, at a volume from 0 to 1 (1 when absent).
api.audio = {
	play = function(sound, volume)
		hostcall("audio.play", sound, volume)
	end,
}

-- The game's own panels (`retail_ui`): hide, show or move one; `reset` gives it back as the
-- player had it. `open` and `close` one of its pages; `pages` says which there are and are open.
api.retail_ui = {
	panels = { "chat", "vitals", "side_vitals", "toolbar", "radar", "panels", "environment", "combat",
		"power_bar", "examination" },
	hide = function(panel)
		hostcall("retail_ui.set", panel, { hidden = true })
	end,
	show = function(panel)
		hostcall("retail_ui.set", panel, { hidden = false })
	end,
	move = function(panel, x, y)
		hostcall("retail_ui.set", panel, { x = x, y = y })
	end,
	set = function(panel, t)
		hostcall("retail_ui.set", panel, t)
	end,
	reset = function(panel)
		hostcall("retail_ui.reset", panel)
	end,
	open = function(page)
		return hostcall("retail_ui.open", page)
	end,
	close = function(page)
		return hostcall("retail_ui.close", page)
	end,
	pages = function()
		return hostcall("retail_ui.pages")
	end,
}

-- Declared UI ------------------------------------------------------------------------------------

local function declare(kind)
	return function(t)
		t = t or {}
		local node = { kind = kind, children = {} }
		for _, child in ipairs(t) do
			table.insert(node.children, child)
		end
		for k, v in pairs(t) do
			if type(k) ~= "number" then
				node[k] = v
			end
		end
		return node
	end
end

local node_meta = {}
node_meta.__index = function(h, key)
	return hostcall("ui.get", rawget(h, "window"), rawget(h, "node"), key)
end
node_meta.__newindex = function(h, key, value)
	hostcall("ui.set", rawget(h, "window"), rawget(h, "node"), key, value)
end

local function node_handle(window, id)
	return setmetatable({ window = window, node = id }, node_meta)
end

local window_methods = {}
function window_methods:get(id)
	return node_handle(self.id, id)
end
function window_methods:close()
	hostcall("ui.close", self.id)
end
function window_methods:show()
	hostcall("ui.show", self.id)
end
local window_meta = { __index = window_methods }

api.ui = {}
for _, kind in ipairs({ "row", "column", "group", "separator", "label", "button", "toggle", "meter", "list", "image", "tabs", "number", "choice", "canvas", "chart", "input", "textbox", "slider", "hotkey" }) do
	api.ui[kind] = declare(kind)
end
api.ui.window = function(t)
	local node = declare("window")(t)
	assert(type(node.id) == "string", "ui.window{...}: a window needs an id")
	hostcall("ui.window", node)
	return setmetatable({ id = node.id }, window_meta)
end
-- A line shown briefly at the top of the screen, with the plugin's name.
api.ui.drag = function(object)
	hostcall("ui.drag", object)
end

api.ui.camera = function(control, pressed)
	return hostcall("ui.camera", control, pressed)
end
api.ui.toast = function(text, seconds)
	return hostcall("ui.toast", text, seconds)
end
-- Windows of the plugin's own drawing (`ui.immediate`): each frame's windows and triangles, the
-- vertices and indices in one buffer (`frame` names their ranges in it); textures by the plugin's
-- own ids, RGBA in a buffer.
api.ui.immediate = {
	frame = function(frame, data)
		hostcall("ui.immediate.frame", frame, data)
	end,
	texture = function(id, width, height, pixels)
		hostcall("ui.immediate.texture", id, width, height, nil, pixels)
	end,
	region = function(id, x, y, width, height, pixels)
		hostcall("ui.immediate.texture", id, 0, 0, { x, y, width, height }, pixels)
	end,
	release = function(id)
		hostcall("ui.immediate.release", id)
	end,
	-- Put text on the clipboard, while one of the plugin's own windows has the focus.
	copy = function(text)
		hostcall("ui.immediate.copy", text)
	end,
}
-- What the plugin bar shows the plugin doing: "running", "paused" or "idle".
api.ui.status = function(s)
	hostcall("ui.status", s)
end

-- An always-on-screen HUD: a window with no frame, placed by `anchor` (`top_left` … `bottom_right`).
api.ui.hud = function(t)
	local node = declare("hud")(t)
	assert(type(node.id) == "string", "ui.hud{...}: a HUD needs an id")
	hostcall("ui.hud", node)
	return setmetatable({ id = node.id }, window_meta)
end
-- `ui.get("window.node")`: a node of one of the plugin's windows.
api.ui.get = function(path)
	local window, id = string.match(path, "^([^.]+)%.(.+)$")
	assert(window ~= nil, "ui.get(path): path is window.node")
	return node_handle(window, id)
end

-- The message stream: each message the client received or sent, decoded, read only (needs the
-- `messages` permission and a host with the `messages` capability). `messages.on(name, fn)` hears
-- one message by the name the opcode table gives it (`Item_SetAppraiseInfo`), by its type
-- (`0x02CD`), or every one (`any`); the handler gets `{ name, opcode, dir, recipient, codec,
-- fields }`. There is no way to send one.
api.messages = setmetatable({
	on = function(name, fn)
		assert(type(name) == "string", "messages.on(name, fn): name must be a string")
		return api.on("messages." .. name, fn)
	end,
	off = function(name, fn)
		return api.off("messages." .. name, fn)
	end,
}, {
	-- `messages.version`: the stream's own version, which follows the decoders.
	__index = function(_, key)
		if key == "version" then
			return hostcall("host.info").messages
		end
		return nil
	end,
})

-- Services: what this plugin offers the others in this client, and calls to theirs.
-- `services.offer(name, fn [, { allow = { plugin ids } }])`: `fn(args, call)` answers each call
-- (`call.from` the calling plugin, `call.gesture` whether it followed the player's gesture); what
-- it returns is the answer, and an error it raises fails the call.
-- `services.call(plugin, name, args)`: a promise of the answer (needs `plugins.call`).
api.services = {
	offer = function(name, fn, opts)
		assert(type(fn) == "function", "services.offer(name, fn): fn must be a function")
		hostcall("services.offer", name, opts and opts.allow or nil)
		services[name] = fn
	end,
	withdraw = function(name)
		services[name] = nil
		hostcall("services.withdraw", name)
	end,
	call = function(plugin, name, args)
		return request("services.call", { plugin = plugin, service = name, args = args })
	end,
	list = function()
		return hostcall("services.list")
	end,
}

-- The host ---------------------------------------------------------------------------------------

api.permissions = {
	has = function(name)
		return hostcall("permissions.has", name)
	end,
	-- Seconds left of the activation the player's last gesture gave (0 when none is live).
	activation = function()
		return hostcall("permissions.activation")
	end,
}

api.host = setmetatable({
	has = function(capability)
		return hostcall("host.has", capability)
	end,
}, {
	-- `api`, `name` and `version`, read from the host each time.
	__index = function(_, key)
		return hostcall("host.info")[key]
	end,
})

-- `os` keeps what a sandbox may have, on the host's clock.
local os_date, os_difftime = os.date, os.difftime
api.os = {
	clock = function()
		return hostcall("time.clock")
	end,
	time = function(t)
		if t ~= nil then
			error("os.time(table) is unavailable to plugins", 2)
		end
		return hostcall("time.unix")
	end,
	date = function(fmt, t)
		return os_date(fmt, t or hostcall("time.unix"))
	end,
	difftime = os_difftime,
}

-- The host's own libraries, which `require` finds before the plugin's package.
local builtin = {}

-- `dereth.loot`: loot profiles (`.utl`) read and matched by the host.
builtin["dereth.loot"] = function()
	local profile_methods = {}
	local function id_of(item)
		if type(item) == "table" then
			return item.id
		end
		return item
	end
	-- The rule `item` meets first, as { name, action, keep, count }, or nil.
	function profile_methods:classify(item)
		return hostcall("loot.classify", self.handle, id_of(item))
	end
	profile_methods.match = profile_methods.classify
	-- Whether the profile needs `item` appraised before it can decide it.
	function profile_methods:needs_appraisal(item)
		return hostcall("loot.needs_appraisal", self.handle, id_of(item))
	end
	function profile_methods:rules()
		return hostcall("loot.rules", self.handle)
	end
	-- The profile's salvage combining: { default, materials } of workmanship ranges, or nil.
	function profile_methods:salvage_combine()
		return hostcall("loot.salvage_combine", self.handle)
	end
	local profile_meta = { __index = profile_methods }
	return {
		load = function(text)
			assert(type(text) == "string", "loot.load(text): text must be the profile's contents")
			return setmetatable({ handle = hostcall("loot.load", text) }, profile_meta)
		end,
	}
end

-- `dereth.nav`: routes of waypoints, each stretch of plain points run as one `nav.move_along`;
-- VTank `.nav` files read.
builtin["dereth.nav"] = function()
	local route_methods = {}
	local route_meta = { __index = route_methods }

	-- How far from its landblock's corner a place inside a dungeon lies at most, meters.
	local DUNGEON_REACH = 1000

	-- A waypoint's map coordinates, read inside the dungeon the character is in: the same
	-- landblock's cell and offset, as a dungeon's waypoints are written in map coordinates. Any
	-- other place, and any place outdoors, is answered as it is.
	local function in_dungeon(where)
		local me = api.game.player.position
		if type(where) ~= "table" or where.ns == nil or where.ew == nil or me == nil or me.ns ~= nil
			or me.cell == nil or me.cell % 0x10000 < 0x100 then
			return where
		end
		local bx = math.floor(me.cell / 0x1000000)
		local by = math.floor(me.cell / 0x10000) % 0x100
		local x = (where.ew + 101.95) * 240 - bx * 192
		local y = (where.ns + 101.95) * 240 - by * 192
		if math.abs(x) > DUNGEON_REACH or math.abs(y) > DUNGEON_REACH then
			return where
		end
		return { cell = me.cell, x = x, y = y, z = where.z or 0 }
	end

	-- The most points run as one movement: a longer stretch is run as several, one after another.
	local STRETCH = 256

	-- Whether a walk plans round what stands in a straight line's way.
	local function plans(straight)
		return not straight and api.host.has("nav.journey") and api.host.has("nav.path")
	end

	-- Whether something stands in the straight line to `where`.
	local function out_of_sight(where)
		return api.nav.sight(in_dungeon(where)) == false
	end

	-- Whether a walk goes to this point: a pause and a recall are made where the character is.
	local function walked_to(p)
		return p.kind ~= "pause" and p.kind ~= "recall" and p.position ~= nil
	end

	-- The index after `i` walking by `step`, and the step from there on; nil at a walk's end.
	local function following(route, i, step)
		local n = i + step
		if n <= #route.points and n >= 1 then
			return n, step
		end
		if route.kind == "circular" then
			return 1, step
		elseif route.kind == "linear" then
			n = i - step
			if n >= 1 and n <= #route.points then
				return n, -step
			end
		end
		return nil, step
	end

	-- The stretch from `i`: the plain points on from it as far as the first point to stop at,
	-- the route's turn or its end.
	local function stretch(route, i, step)
		local indices, places = { i }, { route.points[i].position }
		local j = i
		while route.points[j].kind == "point" and #indices < STRETCH do
			local n = j + step
			local p = route.points[n]
			if p == nil or not walked_to(p) then
				break
			end
			table.insert(indices, n)
			table.insert(places, p.position)
			j = n
		end
		return indices, places
	end

	-- A stretch's places packed for the host, as parallel lists of numbers: by map coordinates
	-- where every place has them, else by cell and offset where every place has a cell, each list
	-- as the host reads a place's field (a height or an offset not given is 0). Nil where they
	-- are of two forms or a field is not a number the packed form takes: those go as they are.
	local function packed(places)
		local function number(v)
			return type(v) == "number" and v == v and v ~= math.huge and v ~= -math.huge
		end
		local by_map = true
		for _, p in ipairs(places) do
			if p.ns == nil or p.ew == nil then
				by_map = false
				break
			end
		end
		local fields = by_map and { "ns", "ew", "z" } or { "cell", "x", "y", "z" }
		local lists = {}
		for _, f in ipairs(fields) do
			lists[f] = {}
		end
		for k, p in ipairs(places) do
			if not by_map and p.ns ~= nil and p.ew ~= nil then
				-- The host reads this one by its map coordinates, the others by their cells.
				return nil
			end
			for _, f in ipairs(fields) do
				local v = p[f]
				if v == nil and f ~= "ns" and f ~= "ew" and f ~= "cell" then
					v = 0
				end
				if not number(v) or (f == "cell" and (v % 1 ~= 0 or v < 0 or v > 0xFFFFFFFF)) then
					return nil
				end
				lists[f][k] = v
			end
		end
		return lists
	end

	-- Run one stretch from `i`, telling `on_point` each point short of its last as it is passed.
	-- It is broken off where the rest is to be walked otherwise: the next leg to be planned
	-- round what stands in it, the point's `on_point` still at work (the character waits for
	-- it), the route changed. Answers the index to walk on from and false, or the stretch's last
	-- index and true once that is reached; raises the movement's failure.
	local function run_stretch(route, i, step, range, on_point, planning)
		local indices, places = stretch(route, i, step)
		local passed, cut, busy, failed = 0, false, false, nil
		local move
		move = api.nav.move_along(packed(places) or places, {
			range = range,
			on_point = function(k)
				if cut or k >= #places then
					return
				end
				passed = k
				route.at = indices[k]
				if on_point then
					busy = true
					api.task.spawn(function()
						local ok, err = pcall(on_point, indices[k], route.points[indices[k]])
						if not ok then
							failed = { err }
						end
						busy = false
					end)
				end
				local ahead = route.points[indices[k + 1]]
				if busy or failed or ahead == nil or ahead.position ~= places[k + 1]
					or (planning and out_of_sight(places[k + 1])) then
					cut = true
					api.nav.stop(move)
				else
					route.at = indices[k + 1]
				end
			end,
		})
		local ok, why = api.pawait(move)
		while busy do
			api.task.sleep(0)
		end
		if failed then
			error(failed[1], 0)
		end
		if ok then
			return indices[#indices], true
		elseif cut then
			return indices[passed + 1], false
		end
		error("nav.move_along failed: " .. tostring(why), 0)
	end

	-- Walk the route inside `task.spawn`: each stretch of plain points run as one movement,
	-- through each of them, stopping at pauses, chat lines, jumps, recalls and the other points
	-- with something to do. A circular route starts over, a linear one turns back, a once route
	-- ends. `opts.range` is how near each point is come (3 m); `opts.on_point(i, point)` hears
	-- each point reached; `opts.straight` walks each leg straight at its point, as VTank does,
	-- rather than round what stands in the way. Answers when a once route ends, or raises the
	-- movement's failure.
	function route_methods:walk(opts)
		opts = opts or {}
		local range = opts.range or 3
		local planning = plans(opts.straight)
		local along = api.host.has("nav.journey")
		-- A follow route follows its player: by id while the client knows it, else the nearest
		-- of its name, held within range; lost, it is looked for again a second later.
		if self.kind == "follow" then
			while true do
				local o = self.target_id and api.game.world:get(self.target_id) or nil
				if o == nil or (self.target ~= nil and o.name ~= self.target) then
					o = self.target and api.game.world:first({ name = self.target, sort = "distance" }) or nil
				end
				if o ~= nil then
					api.pawait(api.nav.follow(o.id, range))
				end
				api.task.sleep(1000)
			end
		end
		local step = 1
		local i = self.at or 1
		-- Whether the walk last moved the character, which may be running still.
		local moved = false
		local function halt()
			if moved then
				moved = false
				api.nav.stop()
				-- A frame for the character to stand, before what is done standing.
				api.task.sleep(0)
			end
		end
		while true do
			if #self.points == 0 then
				return
			end
			if self.points[i] == nil then
				-- The route was shortened under the walk: round again from its first point.
				if self.kind ~= "circular" and self.kind ~= "linear" then
					self.at = nil
					return
				end
				i, step = 1, 1
			end
			local p = self.points[i]
			self.at = i
			local reached = true
			if p.kind ~= "pause" and p.kind ~= "recall" then
				-- The client's walking route round what stands in the straight line to it; what
				-- is left of the way when that ends short is walked straight.
				if planning and out_of_sight(p.position) then
					api.pawait(api.nav.path_to(in_dungeon(p.position), { portals = false, recalls = false, show = false }))
				end
				if along and walked_to(p) then
					i, reached = run_stretch(self, i, step, range, opts.on_point, planning)
					p = self.points[i] or p
					self.at = i
				else
					api.await(api.nav.move_to(p.position, range))
				end
				moved = true
			end
			if reached then
				if p.kind ~= "point" then
					halt()
				end
				if p.kind == "pause" then
					api.task.sleep(p.ms or 0)
				elseif p.kind == "chat" then
					local first = string.sub(p.text, 1, 1)
					meta_line((first == "/" or first == "@") and p.text or "/" .. p.text)
				elseif p.kind == "recall" then
					api.await(api.magic.cast(p.spell))
				elseif p.kind == "jump" then
					api.await(api.nav.jump({ heading = p.heading, walk = p.shift, ms = p.ms }))
				end
				if opts.on_point then
					opts.on_point(i, p)
				end
				local nexti
				nexti, step = following(self, i, step)
				if nexti == nil then
					if self.kind ~= "linear" then
						self.at = nil
					end
					return
				end
				i = nexti
			end
		end
	end

	-- The index of the point nearest the character (by position), to start a walk there.
	function route_methods:nearest()
		local best, best_d = nil, nil
		local me = api.game.player.position
		if me == nil then
			return nil
		end
		for i, p in ipairs(self.points or {}) do
			local at = p.position
			if at ~= nil and at.ns ~= nil and me.ns ~= nil then
				local d = (at.ns - me.ns) ^ 2 + (at.ew - me.ew) ^ 2
				if best_d == nil or d < best_d then
					best, best_d = i, d
				end
			end
		end
		return best
	end

	return {
		-- A route from a VTank `.nav` file's text.
		load = function(text)
			assert(type(text) == "string", "nav.load(text): text must be the route's contents")
			return setmetatable(hostcall("nav.parse", text), route_meta)
		end,
		-- A route from places: `nav.route({ place, … }, "circular" | "linear" | "once")`.
		route = function(places, kind)
			local points = {}
			for _, p in ipairs(places) do
				table.insert(points, { kind = "point", position = p })
			end
			return setmetatable({ kind = kind or "once", points = points }, route_meta)
		end,
	}
end

-- `dereth.profiles`: VTank settings profiles (`.usd`) read by the host.
builtin["dereth.profiles"] = function()
	return {
		-- `{ <table name> = { row, … }, … }`, each row a map of its columns.
		usd = function(text)
			assert(type(text) == "string", "profiles.usd(text): text must be the profile's contents")
			return hostcall("profile.usd", text)
		end,
	}
end

-- `dereth.meta`: state machines of condition -> action rules, in the manner of VTank's metas.
builtin["dereth.meta"] = function()
	local M = {}
	local meta_methods = {}
	local meta_meta = { __index = meta_methods }
	local X = api.require("dereth.expr")

	-- What went wrong in a meta's rule: told by its engine (once a meta), else in the console.
	local function complain(m, text)
		local e = m.engine
		if e ~= nil and e.note ~= nil then
			e.note(text, true)
		else
			api.print(text)
		end
	end

	-- An action run so that its failure ends it alone: the actions and rules after it still run.
	local function run_action(fn, ctx)
		local state = ctx.meta.state
		local ok, err = pcall(fn, ctx)
		if not ok then
			-- Stopped by the time budget, the action is not at fault.
			if budget_left() <= 0 then
				error(err, 0)
			end
			complain(ctx.meta, "Meta action failed in state " .. state .. " (" .. tostring(err) .. ").")
		end
	end

	-- Runs the rest of `left`'s actions; it stays the meta's `left` if the time budget stops them.
	local function run_actions(left)
		local m = left.ctx.meta
		m.left = left
		while left.at < left.as.n do
			left.at = left.at + 1
			run_action(left.as[left.at], left.ctx)
		end
		m.left = left.over
	end

	local function count_items(name)
		local n, want = 0, string.lower(name)
		for _, it in ipairs(api.game.inventory.items()) do
			if string.lower(it.name or "") == want then
				n = n + (it.stack or 1)
			end
		end
		return n
	end

	local function vital_fraction(v)
		local x = api.game.player[v]
		if x == nil or x.max == nil or x.max == 0 then
			return nil
		end
		return x.current / x.max
	end

	local function time_left(spell)
		for _, e in ipairs(api.game.player.enchantments or {}) do
			if e.spell == spell then
				return e.remaining or math.huge
			end
		end
		return nil
	end

	-- Conditions: each a function(ctx) answering true or false.
	function M.always()
		return function()
			return true
		end
	end
	function M.never()
		return function()
			return false
		end
	end
	function M.all(...)
		local cs = table.pack(...)
		return function(ctx)
			for i = 1, cs.n do
				if not cs[i](ctx) then
					return false
				end
			end
			return true
		end
	end
	function M.any(...)
		local cs = table.pack(...)
		return function(ctx)
			for i = 1, cs.n do
				if cs[i](ctx) then
					return true
				end
			end
			return false
		end
	end
	function M.no(c)
		return function(ctx)
			return not c(ctx)
		end
	end
	-- Whether a meta is RynthSuite's own (its runner's): it answers as RynthAi does where a
	-- plugin's meta answers as it always has.
	local function rynth(m)
		return m.engine ~= nil and m.engine.rynthsuite == true
	end
	-- The newest chat line the rule at hand matched.
	local function matched(ctx, i)
		if ctx.lines ~= nil then
			ctx.matched = math.max(ctx.matched or 0, ctx.lines[i].seq)
		end
	end
	-- A chat line since the last check matching a Lua pattern; its captures are kept in
	-- ctx.captures for the rule's action.
	function M.chat_match(pattern)
		return function(ctx)
			for i, line in ipairs(ctx.chat) do
				local caps = table.pack(string.match(line, pattern))
				if caps[1] ~= nil then
					ctx.captures = caps
					matched(ctx, i)
					return true
				end
			end
			return false
		end
	end
	-- A chat line since the last check matching a regular expression (see `regex.match`).
	function M.chat_regex(pattern)
		return function(ctx)
			for i, line in ipairs(ctx.chat) do
				local m = api.regex.match(pattern, line)
				if m ~= nil then
					ctx.captures = m.groups
					matched(ctx, i)
					return true
				end
			end
			return false
		end
	end
	-- A match's groups as VTank numbers them: the unnamed ones, then the named.
	local function numbered(pattern, groups)
		local plain, named, n, i, class = {}, {}, 0, 1, false
		while i <= #pattern do
			local c = string.sub(pattern, i, i)
			if c == "\\" then
				i = i + 1
			elseif class then
				class = c ~= "]"
			elseif c == "[" then
				class = true
				-- A bracket first in a class is one of its characters.
				i = select(2, string.find(pattern, "^%[%^?%]?", i))
			elseif c == "(" and string.sub(pattern, i + 1, i + 1) ~= "?" then
				n = n + 1
				table.insert(plain, groups[n])
			elseif c == "(" and string.find(pattern, "^%(%?P?<[%w_]", i) then
				n = n + 1
				table.insert(named, groups[n])
			end
			i = i + 1
		end
		if n ~= #groups then
			return groups
		end
		return table.move(named, 1, #named, #plain + 1, plain)
	end
	-- `text` with {0}, {1} and so on filled in from the rule's Chat Capture, in a RynthSuite meta.
	local function fill(ctx, text)
		local match = ctx and ctx.match
		if match == nil or type(text) ~= "string" or string.find(text, "{%d+}") == nil then
			return text
		end
		for i = 0, #match.groups do
			local v = i == 0 and match.text or match.groups[i]
			text = string.gsub(text, "{" .. i .. "}", function()
				return v
			end)
		end
		return text
	end
	-- The value of an expression in a check. `late`: one that may name captures, so it is compiled
	-- again with them filled in, and one that doesn't compile without them fails only when it runs.
	local function evaluator(text, late)
		if not late or string.find(text, "{%d+}") == nil then
			local e = X.compile(text)
			return function(ctx)
				return e(ctx.meta.env)
			end
		end
		local ok, e = pcall(X.compile, text)
		return function(ctx)
			local t = fill(ctx, text)
			if t ~= text then
				return X.compile(t)(ctx.meta.env)
			end
			if not ok then
				error(e, 0)
			end
			return e(ctx.meta.env)
		end
	end
	-- As `chat_regex`, and each named group `name` is kept in the meta's variable
	-- `capturegroup_name` for expressions to read. With `colors` (a list of chat line types, or
	-- their numbers in text separated by semicolons, as VTank's color string), only lines of those
	-- types match; the type of the line matched is kept in `capturecolor`.
	function M.chat_capture(pattern, colors)
		local only = nil
		if type(colors) == "string" then
			for n in string.gmatch(colors, "%d+") do
				only = only or {}
				only[tonumber(n)] = true
			end
		elseif type(colors) == "table" and #colors > 0 then
			only = {}
			for _, n in ipairs(colors) do
				only[n] = true
			end
		end
		return function(ctx)
			for i, line in ipairs(ctx.chat) do
				local ty = ctx.chat_types and ctx.chat_types[i]
				if only == nil or (ty ~= nil and only[ty]) then
					local m = api.regex.match(pattern, line)
					if m ~= nil then
						ctx.captures = m.groups
						matched(ctx, i)
						if rynth(ctx.meta) then
							ctx.match = { text = m.text, groups = numbered(pattern, m.groups) }
						end
						for k, v in pairs(m.named) do
							ctx.meta.env.set("vars", "capturegroup_" .. k, v)
						end
						ctx.meta.env.set("vars", "capturecolor", ty)
						return true
					end
				end
			end
			return false
		end
	end
	function M.pack_slots_le(n)
		return function()
			local free = api.game.inventory.free_slots
			return free ~= nil and free <= n
		end
	end
	function M.item_count_le(name, n)
		return function()
			return count_items(name) <= n
		end
	end
	function M.item_count_ge(name, n)
		return function()
			return count_items(name) >= n
		end
	end
	-- At least `n` monsters within `metres`; with `name`, only those whose name matches it (a
	-- regular expression).
	function M.monsters_within(n, metres, name)
		return function()
			local found = api.game.world:find({ monster = true, within = metres })
			if name == nil then
				return #found >= n
			end
			local k = 0
			for _, o in ipairs(found) do
				if api.regex.match(name, o.name or "", true) ~= nil then
					k = k + 1
				end
			end
			return k >= n
		end
	end
	function M.no_monsters_within(metres)
		return function()
			return #api.game.world:find({ monster = true, within = metres }) == 0
		end
	end
	function M.landblock(id)
		return function()
			local p = api.game.player.position
			return p ~= nil and math.floor(p.cell / 65536) == id
		end
	end
	function M.landcell(id)
		return function()
			local p = api.game.player.position
			return p ~= nil and p.cell == id
		end
	end
	function M.vendor_open()
		return function()
			return api.vendor.info() ~= nil
		end
	end
	-- No vendor's window is open; in a RynthSuite meta, one closed since the last check (RynthAi's).
	function M.vendor_closed()
		return function(ctx)
			if rynth(ctx.meta) then
				return ctx.events.vendor_closed == true
			end
			return api.vendor.info() == nil
		end
	end
	-- A vital (health, stamina, mana) at or below a fraction of its maximum.
	function M.vital_le(vital, fraction)
		return function()
			local f = vital_fraction(vital)
			return f ~= nil and f <= fraction
		end
	end
	-- RynthAi's: a vital (health, stamina, mana) at most `value` points, or at least `percent` of its
	-- maximum. Neither holds before the vitals are known.
	function M.vital_value_le(vital, value)
		return function()
			local x = api.game.player[vital]
			local h = api.game.player.health
			return x ~= nil and x.current ~= nil and h ~= nil and (h.max or 0) > 0 and x.current <= value
		end
	end
	function M.vital_percent_ge(vital, percent)
		return function()
			local x = api.game.player[vital]
			return x ~= nil and x.current ~= nil and (x.max or 0) > 0 and x.current * 100 / x.max >= percent
		end
	end
	-- The vitae penalty at least `percent`.
	function M.vitae_ge(percent)
		return function()
			local v = api.game.player.vitae or 1
			return 100 - math.floor(v * 100 + 0.5) >= percent
		end
	end
	-- No kill of the character's own for at least `minutes`, counted from the later of its last
	-- kill and the meta's start.
	function M.no_kills_for(minutes)
		return function(ctx)
			return api.os.clock() - ctx.meta.kill_since >= minutes * 60
		end
	end
	-- A spell on the character with at most `seconds` left, or not on it at all.
	function M.spell_time_le(spell, seconds)
		return function()
			local left = time_left(spell)
			return left == nil or left <= seconds
		end
	end
	-- A spell on the character with at least `seconds` left.
	function M.spell_time_ge(spell, seconds)
		return function()
			local left = time_left(spell)
			return left ~= nil and left >= seconds
		end
	end
	-- The character's burden at or above `percent` of its capacity.
	function M.burden_ge(percent)
		return function()
			local b = api.game.player.burden
			return b ~= nil and b * 100 >= percent
		end
	end
	-- The meta has been in its state at least `seconds`, counted since it entered the state or was
	-- last started (`m:restart_clock()` too); `seconds_in_state_persist_ge` counts since it entered
	-- the state, however often it was stopped and started (VTank's "(P)" condition).
	function M.seconds_in_state_ge(seconds)
		return function(ctx)
			return ctx.state_seconds >= seconds
		end
	end
	function M.seconds_in_state_persist_ge(seconds)
		return function(ctx)
			return ctx.state_seconds_persist >= seconds
		end
	end
	function M.navigating()
		return function()
			return api.nav.owner() ~= nil
		end
	end
	-- No route is being walked by this meta (or, driving an engine, by the engine).
	function M.route_empty()
		return function(ctx)
			local e = ctx.meta.engine
			if e ~= nil and e.route_empty ~= nil then
				return e.route_empty() == true
			end
			return not ctx.meta.walking
		end
	end
	-- The character is at least `metres` from every point of the route this meta walks (true
	-- when it walks none).
	function M.route_distance_ge(metres)
		return function(ctx)
			local e = ctx.meta.engine
			if e ~= nil and e.route_distance ~= nil then
				local d = e.route_distance()
				-- No route is no distance, as RynthAi has it.
				if d == nil then
					return not rynth(ctx.meta)
				end
				return d >= metres
			end
			local r = ctx.meta.route
			local me = api.game.player.position
			if r == nil or me == nil or me.ns == nil then
				return true
			end
			for _, pt in ipairs(r.points or {}) do
				local at = pt.position
				if at ~= nil and at.ns ~= nil then
					local d = math.sqrt(((at.ns - me.ns) * 240) ^ 2 + ((at.ew - me.ew) * 240) ^ 2)
					if d < metres then
						return false
					end
				end
			end
			return true
		end
	end
	-- The character entered, or left, portal space since the last check; or is in it now.
	function M.portal_entered()
		return function(ctx)
			return ctx.events.portal_enter
		end
	end
	function M.portal_exited()
		return function(ctx)
			return ctx.events.portal_exit
		end
	end
	function M.in_portal()
		return function()
			local s = api.session.info()
			return s ~= nil and s.portal_space == true
		end
	end
	-- The character died since the last check.
	function M.died()
		return function(ctx)
			return ctx.events.death
		end
	end
	-- At least `count` monsters within `metres` whose priority (as `priority(obj)` answers) is at
	-- least `min`.
	function M.monsters_with_priority(count, metres, min, priority)
		return function()
			local n = 0
			for _, o in ipairs(api.game.world:find({ monster = true, within = metres })) do
				if (priority(o) or 0) >= min then
					n = n + 1
				end
			end
			return n >= count
		end
	end

	-- The meta's `need_to_buff` function answers true (none set: never).
	function M.need_to_buff()
		return function(ctx)
			local f = ctx.meta.need_to_buff
			return f ~= nil and f(ctx) == true
		end
	end
	-- Any Lua function of the context, or an expression's text (true when its value is).
	function M.expr(fn)
		if type(fn) == "string" then
			local e = X.compile(fn)
			return function(ctx)
				return X.truthy(e(ctx.meta.env))
			end
		end
		return fn
	end

	-- Actions: each a function(ctx).
	function M.none()
		return function() end
	end
	function M.set_state(name)
		return function(ctx)
			ctx.meta:set_state(fill(ctx, name))
		end
	end
	function M.call_state(name, back)
		return function(ctx)
			ctx.meta:call(fill(ctx, back) or ctx.meta.state)
			ctx.meta:set_state(fill(ctx, name))
		end
	end
	function M.return_state()
		return function(ctx)
			local back, paused = table.remove(ctx.meta.stack), table.remove(ctx.meta.paused)
			if back ~= nil then
				ctx.meta:set_state(back, nil, paused or nil)
			end
		end
	end
	-- Type a command (a line beginning with / or @), or say the line (`chat.send`). Driving an
	-- engine, a command the engine answers (VTank's own, say) goes to it instead.
	function M.chat(line)
		return function(ctx)
			line = fill(ctx, line)
			-- An empty line (an expression that says nothing) is no line.
			if line ~= "" then
				meta_line(line, ctx and ctx.meta.engine, ctx and ctx.meta.env)
			end
		end
	end
	-- As `chat`, the line being an expression's value.
	function M.chat_expr(text, late)
		local e = evaluator(text, late)
		return function(ctx)
			local line = X.str(e(ctx))
			if line ~= "" then
				meta_line(line, ctx.meta.engine, ctx.meta.env)
			end
		end
	end
	-- Run an expression for what it does.
	function M.run(text, late)
		local e = evaluator(text, late)
		return function(ctx)
			e(ctx)
		end
	end
	function M.print(text)
		return function()
			api.chat.print(text)
		end
	end
	-- Walk a route (from dereth.nav) until it ends or the state changes; driving an engine, hand
	-- the route to the engine, which walks it between its fights.
	function M.walk(route, opts)
		return function(ctx)
			local m = ctx.meta
			if m.engine ~= nil and m.engine.route ~= nil then
				m.route = route
				m.engine.route(route, ctx.resumed)
				return
			end
			if m.walking then
				return
			end
			m.walking = true
			m.route = route
			m.walk_task = api.task.spawn(function()
				local ok = pcall(route.walk, route, opts)
				if m.route == route then
					m.walking = false
				end
				if ok and route.kind == "once" then
					m.route = nil
				end
			end)
		end
	end
	function M.stop_nav()
		return function(ctx)
			if ctx.meta.engine ~= nil and ctx.meta.engine.route ~= nil then
				ctx.meta.engine.route(nil)
				ctx.meta.route = nil
				return
			end
			api.nav.stop()
			ctx.meta.walking = false
			ctx.meta.route = nil
		end
	end
	-- If the character has not moved `metres` within `seconds`, call `state` (re-entering it
	-- when it is the current one), as VTank calls it, so a return there comes back. The watchdog
	-- lasts until cleared, fired, or the state changes, and setting it while one runs does nothing
	-- (RynthAi's `SetWatchdog`).
	function M.watchdog_set(state, metres, seconds)
		return function(ctx)
			if ctx.meta.watchdog ~= nil then
				return
			end
			local p = api.game.player.position
			ctx.meta.watchdog = {
				state = state,
				metres = metres,
				seconds = seconds,
				at = p,
				since = api.os.clock(),
				owner = ctx.meta.state,
			}
		end
	end
	function M.watchdog_clear()
		return function(ctx)
			ctx.meta.watchdog = nil
		end
	end
	-- The meta's options (VTank's settings, by name), which a plugin reads to steer itself.
	function M.set_option(name, value)
		return function(ctx)
			ctx.meta:set_option(name, value)
		end
	end
	-- SetOpt as VTank runs it: its value is an expression (`True`, `.018`, `getvar[range]`),
	-- evaluated each time the rule runs. Text that doesn't read as an expression, or whose
	-- evaluation fails, is the value as written.
	function M.set_option_expr(name, value, late)
		if type(value) ~= "string" then
			return M.set_option(name, value)
		end
		-- The two literals VTank writes most need no expression.
		if value == "0" or value == "1" then
			return M.set_option(name, tonumber(value))
		end
		local ok, e = pcall(evaluator, value, late)
		if not ok then
			return M.set_option(name, value)
		end
		return function(ctx)
			local done, v = pcall(e, ctx)
			if not done or v == nil then
				v = fill(ctx, value)
			end
			ctx.meta:set_option(fill(ctx, name), v)
		end
	end
	function M.get_option(name, var)
		return function(ctx)
			local name, var = fill(ctx, name), fill(ctx, var)
			local e = ctx.meta.engine
			if e ~= nil and e.option ~= nil then
				ctx.meta.env.set("vars", var, e.option(name))
				return
			end
			ctx.meta.env.set("vars", var, ctx.meta.options[string.lower(name)])
		end
	end
	-- A meta view: VTank's view markup shown as a plugin window (see `meta.view`).
	function M.create_view(name, xml)
		return function(ctx)
			ctx.meta:create_view(name, xml)
		end
	end
	function M.destroy_view(name)
		return function(ctx)
			ctx.meta:destroy_view(name)
		end
	end
	function M.destroy_all_views()
		return function(ctx)
			for name in pairs(ctx.meta.views) do
				ctx.meta:destroy_view(name)
			end
		end
	end
	function M.multiple(...)
		local as = table.pack(...)
		return function(ctx)
			run_actions({ as = as, at = 0, ctx = ctx, over = ctx.meta.left })
		end
	end
	function M.lua(fn)
		return fn
	end

	-- A meta: `meta.new{ states = { Default = { { cond, action }, ... } }, start = "Default",
	-- every = 293, once = false }`. Each check runs, in order, the action of every rule of the
	-- current state whose condition holds; with `once = true` (VTank's rule) each rule runs at most
	-- once per stay in its state, and setting a meta's state to the state it is in enters it again.
	-- A rule whose action changes or re-enters the state ends the check.
	function M.new(t)
		assert(type(t) == "table" and type(t.states) == "table", "meta.new{ states = { … } }")
		local m = setmetatable({
			states = t.states,
			state = t.start or "Default",
			every = t.every or 293,
			once = t.once == true,
			ran = {},
			entries = 0,
			stops = 0,
			stack = {},
			-- For each state on the stack, its persistent seconds if it is the one that called.
			paused = {},
			-- A RynthSuite meta's chat lines of the last second, and the last one each rule fired on.
			recent = {},
			heard = 0,
			fired_on = {},
			since = 0,
			since_persist = api.os.clock(),
			chat = {},
			chat_types = {},
			chat_at = {},
			events = {},
			listeners = {},
			option_listeners = {},
			options = {},
			vars = t.vars or {},
			views = {},
			need_to_buff = t.need_to_buff,
			engine = t.engine,
			kill_since = api.os.clock(),
		}, meta_meta)
		assert(m.states[m.state] ~= nil, "meta.new: no state " .. tostring(m.state))
		-- The name `k` is kept under, in whatever case, or nil.
		local function kept_name(s, k)
			if s[k] ~= nil or type(k) ~= "string" then
				return k
			end
			local l = string.lower(k)
			for name in pairs(s) do
				if type(name) == "string" and string.lower(name) == l then
					return name
				end
			end
			return nil
		end
		local function kept(scope)
			local key = "dereth.meta." .. scope
			return setmetatable({}, {
				__index = function(_, k)
					local ok, s = pcall(function()
						return (scope == "pvars" and api.store.character or api.store.global)[key]
					end)
					-- A saved `false` is a value, not a missing one.
					if not ok or s == nil then
						return nil
					end
					local name = kept_name(s, k)
					local v = name and s[name]
					-- A list is kept as its text; what a function changes in it is kept in turn.
					local l = X.read_list(v)
					if l == nil then
						return v
					end
					X.keep_list(l, function()
						m.env.set(scope, k, l)
					end)
					return l
				end,
				__clear = function()
					pcall(function()
						local st = scope == "pvars" and api.store.character or api.store.global
						st[key] = nil
					end)
				end,
				__newindex = function(_, k, v)
					pcall(function()
						local st = scope == "pvars" and api.store.character or api.store.global
						local s = st[key] or {}
						if type(v) == "table" and getmetatable(v) ~= nil then
							v = X.list_text(v) or X.str(v)
						end
						s[kept_name(s, k) or k] = v
						st[key] = s
					end)
				end,
			})
		end
		m.env = X.env({ vars = m.vars, pvars = kept("pvars"), gvars = kept("gvars") })
		m.env.meta = m
		return m
	end

	-- The most calls a meta that never returns keeps.
	local MAX_CALLS = 1024

	-- `back` kept for the next return.
	function meta_methods:call(back)
		if #self.stack >= MAX_CALLS then
			table.remove(self.stack, 1)
			table.remove(self.paused, 1)
		end
		table.insert(self.stack, back)
		local here = self:state_named(back) == self.state
		table.insert(self.paused, here and api.os.clock() - self.since_persist or false)
	end

	-- The meta's state called `name`, in whatever case, or nil.
	function meta_methods:state_named(name)
		if self.states[name] ~= nil then
			return name
		end
		local l = string.lower(tostring(name))
		for s in pairs(self.states) do
			if string.lower(s) == l then
				return s
			end
		end
		return nil
	end

	-- `paused`: the persistent seconds a return goes on from.
	function meta_methods:set_state(name, again, paused)
		name = self:state_named(name) or name
		assert(self.states[name] ~= nil, "meta: no state " .. tostring(name))
		if name ~= self.state or again or self.once then
			local old = self.state
			self.state = name
			self.entries = self.entries + 1
			self.ran, self.before = {}, nil
			self.since = api.os.clock()
			-- In a RynthSuite meta the persistent clock starts over in another state alone (RynthAi's).
			if not rynth(self) then
				self.since_persist = self.since
			elseif name ~= old then
				self.since_persist = self.since - (paused or 0)
			end
			self.watchdog = nil
			for _, fn in ipairs(self.listeners) do
				fn(name, old)
			end
		end
	end

	function meta_methods:on_state(fn)
		table.insert(self.listeners, fn)
	end

	function meta_methods:set_option(name, value)
		-- Driving an engine that takes options, the engine is told too.
		local e = self.engine
		if e ~= nil and e.set_option ~= nil then
			e.set_option(name, value)
		end
		name = string.lower(name)
		self.options[name] = value
		for _, fn in ipairs(self.option_listeners) do
			fn(name, value)
		end
	end

	-- `m:on_option(function(name, value) … end)`: hear the meta setting an option (names lower
	-- case, values as the meta gave them).
	function meta_methods:on_option(fn)
		table.insert(self.option_listeners, fn)
	end

	-- The watchdog: moved far enough (it starts over from here) or out of time (it fires). The
	-- distance is the one RynthAi measures, between the places in their cells, so it counts
	-- indoors too, where there are no map coordinates. Nothing is looked at while there is no
	-- place to read.
	function meta_methods:watch()
		local w = self.watchdog
		if w == nil then
			return
		end
		local p = api.game.player.position
		if p == nil or p.x == nil then
			return
		end
		local at = w.at or { x = 0, y = 0, z = 0 }
		local moved = math.sqrt((p.x - at.x) ^ 2 + (p.y - at.y) ^ 2 + (p.z - at.z) ^ 2)
		local now = api.os.clock()
		if moved >= w.metres then
			w.at, w.since = p, now
		elseif now - w.since >= w.seconds then
			self:call(self.state)
			-- No rule sent it there, whatever ran last.
			self.last_rule = nil
			self:set_state(w.state, true)
		end
	end

	-- The chat lines a RynthSuite meta's rules may match, as RynthAi keeps them: those of the last
	-- second, at most 64, so a state sees the line that led to it. One not checked yet stays.
	local RECENT_SECS, RECENT_MOST = 1.0, 64
	function meta_methods:hear(now)
		local kept = {}
		for _, l in ipairs(self.recent) do
			if l.unheard or now - l.at <= RECENT_SECS then
				table.insert(kept, l)
			end
		end
		for i, text in ipairs(self.chat) do
			self.heard = self.heard + 1
			table.insert(kept, {
				seq = self.heard,
				at = self.chat_at[i] or now,
				text = text,
				type = self.chat_types[i],
				unheard = true,
			})
		end
		local over = #kept - RECENT_MOST
		self.recent = over > 0 and table.move(kept, over + 1, #kept, 1, {}) or kept
	end

	-- Gives `ctx` the lines `rule` has not fired on yet.
	function meta_methods:lines_for(rule, ctx)
		local last = self.fired_on[rule] or 0
		ctx.lines, ctx.chat, ctx.chat_types, ctx.matched = {}, {}, {}, nil
		for _, l in ipairs(self.recent) do
			if l.seq > last then
				table.insert(ctx.lines, l)
				table.insert(ctx.chat, l.text)
				ctx.chat_types[#ctx.chat] = l.type
			end
		end
	end

	-- One check (the timer calls it; a test may too, and a plugin driving an engine calls it as its
	-- macro decides what to do).
	function meta_methods:check(force)
		-- Driving an engine, the meta follows its run: nothing is checked while it is paused or
		-- stopped, and on the way back every rule of the state is re-armed and the state's clock
		-- starts over (VTank's macro start). `force` checks once anyway (Check Once).
		local e = self.engine
		if not force and e ~= nil and e.running ~= nil then
			local run = e.running()
			if run == "paused" or run == "stopped" then
				self.held = true
				self.left, self.unheard = nil, nil
				self.chat, self.chat_types, self.chat_at, self.events = {}, {}, {}, {}
				self.recent = {}
				return
			end
			if self.held then
				self.held = nil
				self.before, self.ran = self.ran, {}
				self.since = api.os.clock()
				-- As a macro start in RynthAi: the time stopped is no time stuck.
				if rynth(self) then
					self.watchdog = nil
				end
			end
		end
		-- What the time budget cut off in the last check comes first, its lines and events heard
		-- again by the rules it did not reach.
		while self.left ~= nil do
			run_actions(self.left)
		end
		local missed = self.unheard
		self.unheard = nil
		if missed ~= nil and missed.entries == self.entries then
			for i, line in ipairs(self.chat) do
				table.insert(missed.chat, line)
				missed.chat_types[#missed.chat] = self.chat_types[i]
			end
			for e in pairs(self.events) do
				missed.events[e] = true
			end
			self.chat, self.chat_types, self.events = missed.chat, missed.chat_types, missed.events
		end
		self:watch()
		local now = api.os.clock()
		local recalls = rynth(self)
		if recalls then
			self:hear(now)
			-- The lines kept are all there is to hear again.
			self.chat, self.chat_types = {}, {}
		end
		local ctx = {
			meta = self,
			chat = self.chat,
			chat_types = self.chat_types,
			events = self.events,
			state_seconds = now - self.since,
			state_seconds_persist = now - self.since_persist,
		}
		self.chat = {}
		self.chat_types = {}
		self.chat_at = {}
		self.events = {}
		if self.once then
			self.unheard = { chat = ctx.chat, chat_types = ctx.chat_types, events = ctx.events, entries = self.entries }
		end
		local state, entries, stops = self.state, self.entries, self.stops
		for i, rule in ipairs(self.states[state]) do
			if not (self.once and self.ran[i]) then
				-- What a rule captured is that rule's alone.
				ctx.match = nil
				if recalls then
					self:lines_for(rule, ctx)
				end
				local ok, hit = pcall(rule[1], ctx)
				if not ok then
					if budget_left() <= 0 then
						error(hit, 0)
					end
					complain(self, "Meta condition failed in state " .. state .. " (" .. tostring(hit) .. ").")
					hit = false
				end
				if hit then
					if self.once then
						self.ran[i] = true
					end
					self.fired_on[rule] = recalls and ctx.matched or self.fired_on[rule]
					self.last_rule = { state = state, index = i, at = now }
					-- Run again for the start alone: a route it walks keeps its place.
					ctx.resumed = self.before ~= nil and self.before[i] == true
					self.env.resumed = ctx.resumed
					run_action(rule[2], ctx)
					-- A state changed, or the meta stopped (another taking its place), ends the check.
					if self.entries ~= entries or self.stops ~= stops then
						break
					end
				end
			end
		end
		self.unheard = nil
		for _, l in ipairs(self.recent) do
			l.unheard = nil
		end
	end

	-- Whether the meta's timer runs (between `m:start()` and `m:stop()`).
	function meta_methods:running()
		return self.timer ~= nil
	end

	-- "Seconds in state" counts from now, as on a start.
	function meta_methods:restart_clock()
		self.since = api.os.clock()
	end

	function meta_methods:start()
		if self.timer ~= nil then
			return
		end
		self.since = api.os.clock()
		self.kill_since = self.since
		self.before, self.ran = self.ran, {}
		self.held = nil
		self.handlers = {
			["chat.line"] = function(e)
				if #self.chat < 256 then
					table.insert(self.chat, e.text)
					self.chat_types[#self.chat] = e.type
					self.chat_at[#self.chat] = api.os.clock()
				end
			end,
			["session.portal_enter"] = function()
				self.events.portal_enter = true
			end,
			["session.portal_exit"] = function()
				self.events.portal_exit = true
			end,
			["character.death"] = function()
				self.events.death = true
			end,
			["combat.kill"] = function(e)
				if e.own == true then
					self.kill_since = api.os.clock()
				end
			end,
			["ui.clicked"] = function(e)
				self:view_clicked(e)
			end,
			["commerce.vendor_closed"] = rynth(self) and function()
				self.events.vendor_closed = true
			end or nil,
		}
		for name, fn in pairs(self.handlers) do
			api.on(name, fn)
		end
		self.timer = api.task.every(self.every, function()
			self:check()
		end)
	end

	function meta_methods:stop()
		self.stops = self.stops + 1
		self.left, self.unheard = nil, nil
		if self.timer ~= nil then
			api.task.cancel(self.timer)
			for name, fn in pairs(self.handlers) do
				api.off(name, fn)
			end
			self.timer = nil
			self.watchdog = nil
		end
	end

	-- Meta views ---------------------------------------------------------------------------------

	local function unescape(s)
		return (string.gsub(s, "&(%a+);", { quot = '"', amp = "&", lt = "<", gt = ">", apos = "'" }))
	end

	local function attributes(tag)
		local a = {}
		for k, v in string.gmatch(tag, '([%w_]+)%s*=%s*"([^"]*)"') do
			a[string.lower(k)] = unescape(v)
		end
		return a
	end

	-- A view's markup as { title, controls = { { type, name, text, top, left, … }, … } }: every
	-- control, in document order, whatever layout holds it.
	function M.parse_view(xml)
		local view = { controls = {} }
		local head = string.match(xml, "<view(.-)>")
		assert(head ~= nil, "a meta view begins with <view …>")
		local va = attributes(head)
		view.title = va.title or "View"
		for tag in string.gmatch(xml, "<control(.-)/?>") do
			local a = attributes(tag)
			a.type = string.lower(a.type or "")
			if a.type ~= "layout" and a.type ~= "" then
				a.top = tonumber(a.top) or 0
				a.left = tonumber(a.left) or 0
				table.insert(view.controls, a)
			end
		end
		return view
	end

	-- The UI tree for a parsed view: controls at the same height share a row, rows top to bottom,
	-- each row left to right. Buttons, check boxes and text become buttons, toggles and labels; a
	-- control of another kind shows as a label naming it.
	function M.view_tree(name, view)
		local sorted = table.clone(view.controls)
		table.sort(sorted, function(a, b)
			if a.top ~= b.top then
				return a.top < b.top
			end
			return a.left < b.left
		end)
		local rows, row, top = {}, nil, nil
		for i, c in ipairs(sorted) do
			local id = "c" .. i .. ":" .. (c.name or "")
			c.node = id
			local node
			if c.type == "button" then
				node = api.ui.button({ id = id, text = c.text or c.name or "" })
			elseif c.type == "checkbox" then
				node = api.ui.toggle({ id = id, text = c.text or c.name or "", value = c.checked == "true" })
			elseif c.type == "statictext" or c.type == "text" or c.type == "label" then
				node = api.ui.label({ id = id, text = c.text or "" })
			else
				node = api.ui.label({ id = id, text = "[" .. c.type .. "] " .. (c.text or c.name or "") })
			end
			if row == nil or math.abs(c.top - top) > 4 then
				row = { kind = "row", children = {} }
				top = c.top
				table.insert(rows, row)
			end
			table.insert(row.children, node)
		end
		local win = api.ui.column(rows)
		return { id = "view:" .. name, title = view.title, win }
	end

	function meta_methods:create_view(name, xml)
		local ok, view = pcall(M.parse_view, xml)
		if not ok then
			api.print("meta: the view " .. name .. " does not read: " .. tostring(view))
			return
		end
		local tree = M.view_tree(name, view)
		local by_node = {}
		for _, c in ipairs(view.controls) do
			by_node[c.node] = c
		end
		self.views[name] = { window = api.ui.window(tree), controls = by_node }
	end

	function meta_methods:destroy_view(name)
		local v = self.views[name]
		if v ~= nil then
			v.window:close()
			self.views[name] = nil
		end
	end

	-- A click on a view's control: its `setstate`, then its `actionexpr`.
	function meta_methods:view_clicked(e)
		local name = string.match(e.window or "", "^view:(.*)$")
		local v = name and self.views[name]
		local c = v and v.controls[e.id]
		if c == nil then
			return
		end
		if c.setstate ~= nil and c.setstate ~= "" and self:state_named(c.setstate) ~= nil then
			self:set_state(c.setstate)
		end
		if c.actionexpr ~= nil and c.actionexpr ~= "" then
			local ok, err = pcall(function()
				X.compile(c.actionexpr)(self.env)
			end)
			if not ok then
				api.print("Meta view action failed (" .. tostring(err) .. ").")
			end
		end
	end

	-- VTank's `.met` files ---------------------------------------------------------------------------

	-- `meta.read_met(text)`: a VTank `.met` file's rules as data, `{ rules = { { state,
	-- condition = { kind, data }, action = { kind, data } }, … } }`, in file order.
	function M.read_met(text)
		assert(type(text) == "string", "meta.read_met(text): text must be the meta's contents")
		return hostcall("meta.parse", text)
	end

	-- The kinds as the file numbers them, and how each one's data is written: `none` (no data),
	-- `s` or `i` (a text or a whole number), `list` (nested kinds), `route` (an embedded route), or
	-- named fields, each `{ key, type }` (`s` text, `i` a whole number, `d` a number, `ba` a block
	-- of bytes).
	local CONDITION_KINDS = {
		never = { 0, "none" }, always = { 1, "none" }, all = { 2, "list" }, any = { 3, "list" },
		chat_match = { 4, "s" }, pack_slots_le = { 5, "i" }, seconds_in_state_ge = { 6, "i" },
		route_empty = { 7, "none" }, died = { 8, "none" }, vendor_open = { 9, "none" },
		vendor_closed = { 10, "none" }, item_count_le = { 11, { { "n", "s" }, { "c", "i" } } },
		item_count_ge = { 12, { { "n", "s" }, { "c", "i" } } },
		monster_count_within = { 13, { { "n", "s" }, { "c", "i" }, { "r", "d" } } },
		monster_priority_count_within = { 14, { { "p", "i" }, { "c", "i" }, { "r", "d" } } },
		need_to_buff = { 15, "none" }, no_monsters_within = { 16, { { "r", "d" } } }, landblock = { 17, "i" },
		landcell = { 18, "i" }, portal_entered = { 19, "none" }, portal_exited = { 20, "none" }, no = { 21, "list" },
		seconds_in_state_persist_ge = { 22, "i" }, spell_time_ge = { 23, { { "sid", "i" }, { "sec", "i" } } },
		burden_ge = { 24, "i" }, route_distance_ge = { 25, { { "dist", "d" } } }, expr = { 26, { { "e", "s" } } },
		chat_capture = { 28, { { "p", "s" }, { "c", "s" } } }, dialog_popup = { 27, "raw" },
	}
	local ACTION_KINDS = {
		none = { 0, "none" }, set_state = { 1, "s" }, chat = { 2, "s" }, multiple = { 3, "list" }, walk = { 4, "route" },
		call_state = { 5, { { "st", "s" }, { "ret", "s" } } }, return_state = { 6, "none" },
		expr = { 7, { { "e", "s" } } }, chat_expr = { 8, { { "e", "s" } } },
		watchdog_set = { 9, { { "s", "s" }, { "r", "d" }, { "t", "d" } } }, watchdog_clear = { 10, {} },
		get_option = { 11, { { "o", "s" }, { "v", "s" } } }, set_option = { 12, { { "o", "s" }, { "v", "s" } } },
		create_view = { 13, { { "n", "s" }, { "x", "ba" } } }, destroy_view = { 14, { { "n", "s" } } },
		destroy_all_views = { 15, {} },
	}
	M.CONDITION_KINDS, M.ACTION_KINDS = CONDITION_KINDS, ACTION_KINDS

	-- A number as the file writes it: a whole one bare, any other in its shortest form.
	local function number_text(v)
		v = tonumber(v) or 0
		if v == math.floor(v) and math.abs(v) < 2 ^ 53 then
			return string.format("%d", v)
		end
		for digits = 1, 17 do
			local s = string.format("%." .. digits .. "g", v)
			if tonumber(s) == v then
				return s
			end
		end
		return string.format("%.17g", v)
	end

	-- `meta.write_met(file)`: the text of a VTank `.met` file holding `file`'s rules (the shape
	-- `read_met` answers), lines ended `\r\n` as VTank writes them. An embedded route is written
	-- from its `text` (a `.nav` file's text) under its `name`.
	function M.write_met(file)
		assert(type(file) == "table" and type(file.rules) == "table", "meta.write_met{ rules = { … } }")
		local out = {}
		-- A line that runs straight into the next one (a view's markup, as VTank writes it).
		local joined = {}
		local function line(s)
			table.insert(out, tostring(s))
		end
		local function cell(ty, v)
			line(ty)
			if ty == "i" or ty == "d" then
				line(number_text(v))
			elseif ty == "b" then
				line(v and "True" or "False")
			elseif ty == "ba" then
				-- Counted as the file's own line ends, `\r\n`.
				local text = string.gsub((string.gsub(tostring(v or ""), "\r\n", "\n")), "\n", "\r\n")
				line(#text)
				line(text)
				joined[#out] = true
			else
				line(tostring(v or ""))
			end
		end
		local function table_head(names, rows)
			line("TABLE")
			line(#names)
			for _, n in ipairs(names) do
				line(n)
			end
			for _ in ipairs(names) do
				line("n")
			end
			line(rows)
		end
		-- Data of a kind known only by its number, written back by its own types: a number, a text, a
		-- truth, or named fields of them.
		local function raw(d)
			if type(d) == "number" then
				cell(d == math.floor(d) and "i" or "d", d)
			elseif type(d) == "boolean" then
				cell("b", d)
			elseif type(d) == "table" then
				local keys = {}
				for k in pairs(d) do
					table.insert(keys, tostring(k))
				end
				table.sort(keys)
				table_head({ "k", "v" }, #keys)
				for _, k in ipairs(keys) do
					cell("s", k)
					raw(d[k])
				end
			else
				cell("s", d)
			end
		end
		-- A kind's number and how its data is written; a kind read as `unknown:<n>` keeps its number.
		local function kind_of(kinds, kind)
			local k = kinds[kind]
			if k ~= nil then
				return k[1], k[2]
			end
			local n = tonumber(string.match(tostring(kind), "^unknown:(%-?%d+)$"))
			assert(n ~= nil, "meta.write_met: no kind " .. tostring(kind))
			return n, "raw"
		end
		local entry
		local function data(kinds, kind, d)
			local _, how = kind_of(kinds, kind)
			if how == "raw" then
				raw(d)
			elseif how == "none" then
				cell("i", 0)
			elseif how == "s" or how == "i" then
				cell(how, d)
			elseif how == "list" then
				local items = type(d) == "table" and d or {}
				table_head({ "K", "V" }, #items)
				for _, x in ipairs(items) do
					entry(kinds, x)
				end
			elseif how == "route" then
				assert(type(d) == "table" and type(d.text) == "string", "an embedded route is written from its text")
				local lines = {}
				local name = (d.name == nil or d.name == "") and "[None]" or tostring(d.name)
				table.insert(lines, name)
				local count = 0
				if type(d.route) == "table" then
					count = d.route.kind == "follow" and 1 or #(d.route.points or {})
				end
				table.insert(lines, tostring(count))
				for l in string.gmatch(string.gsub(d.text, "\r\n", "\n"), "([^\n]*)\n?") do
					table.insert(lines, l)
				end
				while lines[#lines] == "" do
					table.remove(lines)
				end
				local bytes = 0
				for _, l in ipairs(lines) do
					bytes = bytes + #l + 2
				end
				line("ba")
				line(bytes)
				for _, l in ipairs(lines) do
					line(l)
				end
			else
				local fields = type(d) == "table" and d or {}
				table_head({ "k", "v" }, #how)
				for _, f in ipairs(how) do
					cell("s", f[1])
					cell(f[2], fields[f[1]])
				end
			end
		end
		function entry(kinds, e)
			cell("i", (kind_of(kinds, e.kind)))
			data(kinds, e.kind, e.data)
		end
		for _, l in ipairs({ "1", "CondAct", "5", "CType", "AType", "CData", "AData", "State", "n", "n", "n", "n", "n" }) do
			line(l)
		end
		-- A `.met` has no disabled rules: one marked so is left out rather than written to run.
		local rules = {}
		for _, r in ipairs(file.rules) do
			if r.disabled ~= true then
				table.insert(rules, r)
			end
		end
		line(#rules)
		for _, r in ipairs(rules) do
			cell("i", (kind_of(CONDITION_KINDS, r.condition.kind)))
			cell("i", (kind_of(ACTION_KINDS, r.action.kind)))
			data(CONDITION_KINDS, r.condition.kind, r.condition.data)
			data(ACTION_KINDS, r.action.kind, r.action.data)
			cell("s", r.state)
		end
		local text = {}
		for i, l in ipairs(out) do
			table.insert(text, l)
			if not joined[i] then
				table.insert(text, "\r\n")
			end
		end
		return table.concat(text)
	end

	-- `meta.load_met(text or file, opts)`: a meta from a VTank `.met` file's text (or its rules as
	-- `read_met` answers them), checked by VTank's rule (each rule runs at most once per stay in its
	-- state). `opts` go to `meta.new` (`every`, `need_to_buff`, `engine`: the macro the meta drives,
	-- see `automation.md`); `opts.start` picks the first state (else `Default`, else the first
	-- rule's); `opts.pause` is called between its rules and expressions, for a task to sleep in.
	-- What the import could not carry is listed in the meta's `unsupported`, each once.
	function M.load_met(text, opts)
		opts = opts or {}
		local pause = opts.pause or function() end
		local navlib = api.require("dereth.nav")
		local file = type(text) == "table" and text or hostcall("meta.parse", text)
		local unsupported, seen = {}, {}
		local function missing(what)
			if not seen[what] then
				seen[what] = true
				table.insert(unsupported, what)
			end
		end
		local function field(d, ...)
			for _, k in ipairs({ ... }) do
				if type(d) == "table" and d[k] ~= nil then
					return d[k]
				end
			end
			return nil
		end
		-- A builder's result for a source, kept for this load: each evaluates against the meta's
		-- environment when it runs, so rules with the same expression share one.
		local builds = {}
		local function compiled(kind, builder, arg)
			local cache = builds[builder]
			if cache == nil then
				cache = {}
				builds[builder] = cache
			elseif cache[arg] ~= nil then
				return cache[arg]
			end
			pause()
			local ok, f = pcall(builder, arg)
			if ok then
				cache[arg] = f
				return f
			end
			-- Stopped by the time budget, the expression is not at fault.
			if budget_left() <= 0 then
				error(f, 0)
			end
			missing(kind .. ": " .. tostring(f))
			return nil
		end
		-- In a RynthSuite meta an action's expression may name what a Chat Capture caught.
		local late = rynth(opts)
		local function run_late(t)
			return M.run(t, late)
		end
		local function chat_expr_late(t)
			return M.chat_expr(t, late)
		end
		-- Whether a condition's pattern compiles; one that doesn't is listed, not tried at each check.
		local function compiles(pattern)
			local ok, why = pcall(api.regex.match, pattern, "")
			if not ok then
				-- The host's own words, without the engine's around them.
				why = string.gsub(tostring(why), "^runtime error: ", "")
				missing((string.gsub(why, "\nstack traceback:.*$", "")))
			end
			return ok
		end
		-- Conditions the import could not carry; a `Not` over one stays false rather than matching.
		local broken = setmetatable({}, { __mode = "k" })
		local function unusable()
			local c = M.never()
			broken[c] = true
			return c
		end
		-- A state's name as the file first spells it, its rules' states before the ones its actions name.
		local spelled = {}
		local function state_name(s)
			s = tostring(s)
			local l = string.lower(s)
			spelled[l] = spelled[l] or s
			return spelled[l]
		end
		for _, r in ipairs(file.rules) do
			state_name(r.state)
		end
		local cond, act
		function cond(e)
			local k, d = e.kind, e.data
			if k == "never" then
				return M.never()
			elseif k == "always" then
				return M.always()
			elseif k == "all" or k == "any" then
				local parts, bad = {}, false
				for _, x in ipairs(d or {}) do
					local c = cond(x)
					bad = bad or broken[c] == true
					table.insert(parts, c)
				end
				local c = (k == "all" and M.all or M.any)(table.unpack(parts))
				if bad then
					broken[c] = true
				end
				return c
			elseif k == "no" then
				-- RynthAi's: a Not with nothing in it never holds.
				if (d or {})[1] == nil then
					return M.never()
				end
				local c = cond(d[1])
				if broken[c] then
					return unusable()
				end
				return M.no(c)
			elseif (k == "chat_match" and tostring(d) == "")
				or ((k == "chat_capture" or k == "expr") and tostring(field(d, "p", "e") or "") == "")
			then
				-- RynthAi's: a pattern or expression left empty never holds.
				return M.never()
			elseif k == "chat_match" then
				return compiles(tostring(d)) and M.chat_regex(tostring(d)) or unusable()
			elseif k == "chat_capture" then
				local p = tostring(field(d, "p") or "")
				return compiles(p) and M.chat_capture(p, field(d, "c") and tostring(field(d, "c")) or nil) or unusable()
			elseif k == "pack_slots_le" then
				return M.pack_slots_le(tonumber(d) or 0)
			elseif k == "seconds_in_state_ge" then
				return M.seconds_in_state_ge(tonumber(d) or 0)
			elseif k == "seconds_in_state_persist_ge" then
				return M.seconds_in_state_persist_ge(tonumber(d) or 0)
			elseif k == "route_empty" then
				return M.route_empty()
			elseif k == "died" then
				return M.died()
			elseif k == "vendor_open" then
				return M.vendor_open()
			elseif k == "vendor_closed" then
				return M.vendor_closed()
			elseif k == "item_count_le" then
				return M.item_count_le(field(d, "n") or "", tonumber(field(d, "c")) or 0)
			elseif k == "item_count_ge" then
				return M.item_count_ge(field(d, "n") or "", tonumber(field(d, "c")) or 0)
			elseif k == "monster_count_within" then
				local name = field(d, "n")
				if name ~= nil and not compiles(tostring(name)) then
					return unusable()
				end
				return M.monsters_within(tonumber(field(d, "c")) or 1, tonumber(field(d, "r")) or 0, name)
			elseif k == "monster_priority_count_within" then
				if opts.engine == nil or opts.engine.priority == nil then
					missing("monster priorities (counted as any monster)")
					return M.monsters_within(tonumber(field(d, "c")) or 1, tonumber(field(d, "r")) or 0)
				end
				return M.monsters_with_priority(tonumber(field(d, "c")) or 1, tonumber(field(d, "r")) or 0,
					tonumber(field(d, "p")) or 0, opts.engine.priority)
			elseif k == "no_monsters_within" then
				local r = tonumber(field(d, "r")) or 0
				-- RynthAi's: a distance of 0, or none, is 20 m.
				return M.no_monsters_within(late and r <= 0 and 20 or r)
			elseif k == "need_to_buff" then
				return M.need_to_buff()
			elseif k == "landblock" then
				return M.landblock(math.floor(((tonumber(d) or 0) % 4294967296) / 65536))
			elseif k == "landcell" then
				return M.landcell((tonumber(d) or 0) % 4294967296)
			elseif k == "portal_entered" then
				return M.portal_entered()
			elseif k == "portal_exited" then
				return M.portal_exited()
			elseif k == "spell_time_ge" then
				return M.spell_time_ge(tonumber(field(d, "sid", "s")) or 0, tonumber(field(d, "sec", "t")) or 0)
			elseif k == "spell_time_le" then
				return M.spell_time_le(tonumber(field(d, "sid", "s")) or 0, tonumber(field(d, "sec", "t")) or 0)
			elseif k == "vital_value_le" then
				return M.vital_value_le(tostring(field(d, "v") or "health"), tonumber(field(d, "n")) or 0)
			elseif k == "vital_percent_ge" then
				return M.vital_percent_ge(tostring(field(d, "v") or "health"), tonumber(field(d, "p")) or 0)
			elseif k == "vitae_ge" then
				return M.vitae_ge(tonumber(d) or 0)
			elseif k == "no_kills_for" then
				return M.no_kills_for(tonumber(d) or 0)
			elseif k == "burden_ge" then
				return M.burden_ge(tonumber(d) or 0)
			elseif k == "route_distance_ge" then
				return M.route_distance_ge(tonumber(field(d, "dist", "d")) or tonumber(d) or 0)
			elseif k == "expr" then
				return compiled("expression", M.expr, tostring(field(d, "e") or "")) or unusable()
			end
			missing("condition " .. tostring(k))
			return unusable()
		end
		function act(e)
			local k, d = e.kind, e.data
			if k == "none" then
				return M.none()
			elseif k == "set_state" then
				-- No state named: nothing to do.
				return (d == nil or d == "") and M.none() or M.set_state(state_name(d))
			elseif k == "chat" then
				return M.chat(tostring(d))
			elseif k == "multiple" then
				local parts = {}
				for _, x in ipairs(d or {}) do
					table.insert(parts, act(x))
				end
				return M.multiple(table.unpack(parts))
			elseif k == "walk" then
				if type(d) == "table" and d.route ~= nil then
					if d.route.name == nil and d.name ~= nil then
						d.route.name = tostring(d.name)
					end
					local route = setmetatable(d.route, getmetatable(navlib.route({})))
					if route.kind ~= "follow" and #route.points == 0 then
						return M.stop_nav()
					end
					return M.walk(route, { range = opts.route_range or 3 })
				end
				missing("embedded route " .. tostring(type(d) == "table" and (d.error or d.name) or ""))
				return M.none()
			elseif k == "call_state" then
				local to, back = field(d, "st"), field(d, "ret")
				if to == nil or to == "" then
					return M.none()
				end
				-- No state named to return to: the one that calls.
				return M.call_state(state_name(to), back ~= nil and back ~= "" and state_name(back) or nil)
			elseif k == "return_state" then
				return M.return_state()
			elseif k == "expr" then
				return compiled("expression", run_late, tostring(field(d, "e") or "")) or M.none()
			elseif k == "chat_expr" then
				return compiled("expression", chat_expr_late, tostring(field(d, "e") or "")) or M.none()
			elseif k == "watchdog_set" then
				return M.watchdog_set(state_name(field(d, "s") or ""), tonumber(field(d, "r")) or 0,
					tonumber(field(d, "t")) or 0)
			elseif k == "watchdog_clear" then
				return M.watchdog_clear()
			elseif k == "set_option" then
				return M.set_option_expr(tostring(field(d, "o") or ""), field(d, "v"), late)
			elseif k == "get_option" then
				return M.get_option(tostring(field(d, "o") or ""), tostring(field(d, "v") or ""))
			elseif k == "create_view" then
				return M.create_view(tostring(field(d, "n") or "view"), tostring(field(d, "x") or ""))
			elseif k == "destroy_view" then
				return M.destroy_view(tostring(field(d, "n") or ""))
			elseif k == "destroy_all_views" then
				return M.destroy_all_views()
			end
			missing("action " .. tostring(k))
			return M.none()
		end
		local states, first_state, rule_ids = {}, nil, {}
		for n, r in ipairs(file.rules) do
			pause()
			local s = state_name(r.state)
			first_state = first_state or s
			states[s] = states[s] or {}
			rule_ids[s] = rule_ids[s] or {}
			-- A rule RynthAi marked disabled is kept out of its state's rules.
			if r.disabled ~= true then
				table.insert(states[s], { cond(r.condition), act(r.action) })
				-- Each rule's place in the file, for whoever shows the rules.
				table.insert(rule_ids[s], n)
			end
		end
		-- A state named only by an action still exists, with no rules.
		local function touch(e)
			if e == nil then
				return
			end
			if e.kind == "set_state" or e.kind == "call_state" then
				local to, back = e.data, nil
				if e.kind == "call_state" then
					to, back = field(e.data, "st"), field(e.data, "ret")
				end
				for _, s in ipairs({ to or "", back or "" }) do
					if s ~= "" then
						states[state_name(s)] = states[state_name(s)] or {}
					end
				end
			elseif e.kind == "watchdog_set" then
				local s = state_name(field(e.data, "s") or "")
				states[s] = states[s] or {}
			elseif e.kind == "multiple" then
				for _, x in ipairs(e.data or {}) do
					touch(x)
				end
			end
		end
		for _, r in ipairs(file.rules) do
			pause()
			touch(r.action)
		end
		-- Default when a rule is in it, else the first rule's state (a file's own `opts.begins`).
		local begins = opts.begins and state_name(opts.begins) or first_state
		if rule_ids[spelled.default or ""] ~= nil or begins == nil then
			begins = state_name("Default")
		end
		local start = opts.start and state_name(opts.start) or begins
		states[start] = states[start] or {}
		local m = M.new({
			states = states,
			start = start,
			every = opts.every,
			once = true,
			need_to_buff = opts.need_to_buff or (opts.engine and opts.engine.need_to_buff),
			engine = opts.engine,
			vars = opts.vars,
		})
		m.unsupported = unsupported
		m.rule_ids = rule_ids
		m.start_state = begins
		return m
	end

	return M
end

-- `dereth.botwords`: the bots' command words a meta's lines type (`/mt usep Portal`, `/ub jumpsw
-- 90 500`, `/vt nav load Hunt`), answered by the client. The words that act on the world go
-- through the plugin interface (`act`, `items`, `nav`, `social`, `combat`, `magic`, `session`),
-- held to the world's policy as any plugin's actions; the rest go to the client's automation
-- (`automation.command`). `botwords.run(line, { env = …, note = function(text, failed) … })`
-- answers whether the line was a bot's word; a word the client has nothing for, or one that
-- fails, is told through `note`, never dropped.
builtin["dereth.botwords"] = function()
	local B = {}
	local VERBS = { vt = true, mt = true, ub = true, ra = true }

	local function trim(s)
		return (string.match(tostring(s or ""), "^%s*(.-)%s*$"))
	end

	-- The verb (lower case), the words after it, and the text after the first word.
	function B.parse(line)
		local verb, rest = string.match(tostring(line), "^%s*[/@](%a+)%s*(.-)%s*$")
		if verb == nil or not VERBS[string.lower(verb)] then
			return nil
		end
		local words = {}
		for w in string.gmatch(rest, "%S+") do
			table.insert(words, w)
		end
		return string.lower(verb), words, string.match(rest, "^%S+%s+(.-)$") or ""
	end

	local function held_ids()
		local set = {}
		for _, it in ipairs(api.game.inventory.items() or {}) do
			set[it.id] = true
		end
		return set
	end

	-- The object `name` names: its whole name (any case) or, `partial`, a name holding it; among
	-- what the character holds (`inv`) and what lies about (`land`), what is held first, then the
	-- nearest. `closestnpc`, `closestvendor` and `closestportal` name the nearest of their kind.
	function B.find(name, inv, land, partial)
		name = trim(name)
		if name == "" then
			return nil
		end
		local lname = string.lower(name)
		local kinds = { closestnpc = "Npc", closestvendor = "Vendor", closestportal = "Portal" }
		if kinds[lname] ~= nil and land then
			return api.game.world:find({ class = kinds[lname], sort = "distance", limit = 1 })[1]
		end
		local me = api.game.player.id
		local held = inv and held_ids() or {}
		local best_inv, best_land
		for _, o in ipairs(api.game.world:find({ name_contains = lname, sort = "distance" })) do
			local n = string.lower(o.name or "")
			if o.id ~= me and (partial or n == lname) then
				if held[o.id] then
					best_inv = best_inv or o
				elseif o.container == nil and o.wielder == nil then
					best_land = best_land or o
				end
			end
		end
		return (inv and best_inv) or (land and best_land) or nil
	end

	-- A word's search flags from what follows its stem: i (held only), l (about only), p (part
	-- of the name).
	local function flags(suffix)
		local i, l = string.find(suffix, "i", 1, true) ~= nil, string.find(suffix, "l", 1, true) ~= nil
		return i or not l, l or not i, string.find(suffix, "p", 1, true) ~= nil
	end

	-- Ask the world through `fn`, a refusal or a failure told through `say`.
	local function act(line, say, fn, ...)
		local ok, p = pcall(fn, ...)
		if not ok then
			say(line .. ": " .. tostring(p), true)
			return
		end
		if type(p) == "table" and type(p.next) == "function" then
			p:next(nil, function(why)
				say(line .. ": " .. tostring(why), true)
			end)
		end
	end

	-- `<a> on <b>` (or `<a> to <b>`), split.
	local function split_on(text, sep)
		local a, b = string.match(text, "^(.-)%s+" .. sep .. "%s+(.+)$")
		if a == nil then
			local lower = string.lower(text)
			local at = string.find(lower, " " .. sep .. " ", 1, true)
			if at ~= nil then
				a, b = string.sub(text, 1, at - 1), string.sub(text, at + #sep + 2)
			end
		end
		return trim(a or text), b and trim(b) or nil
	end

	-- `<item> to <someone>` split at its last `to`: an item's name may hold one.
	local function split_to(text)
		local a, b = string.match(text, "^(.*)%s+[Tt][Oo]%s+(.-)$")
		return trim(a or text), b
	end

	-- The heading from the character to `42.1N, 33.6E`, in degrees, or nil.
	local function heading_to(text)
		local ns, nsd, ew, ewd = string.match(string.upper(text), "([%d%.]+)%s*([NS])%s*,?%s*([%d%.]+)%s*([EW])")
		local p = api.game.player.position
		if ns == nil or p == nil or p.ns == nil then
			return nil
		end
		local tns = tonumber(ns) * (nsd == "S" and -1 or 1)
		local tew = tonumber(ew) * (ewd == "W" and -1 or 1)
		return math.deg(math.atan2(tew - p.ew, tns - p.ns)) % 360
	end

	-- A jump: `letters` (s walk, w forward, x backward, z left, c right), a heading and a hold.
	local DIRECTIONS = { w = "forward", x = "backward", z = "strafe_left", c = "strafe_right" }
	local function jump(line, say, letters, heading, ms)
		local direction
		for k, d in pairs(DIRECTIONS) do
			if string.find(letters, k, 1, true) ~= nil then
				direction = d
			end
		end
		act(line, say, api.nav.jump, {
			ms = math.max(0, math.min(1000, math.floor(tonumber(ms) or 0))),
			heading = heading,
			walk = string.find(letters, "s", 1, true) ~= nil,
			direction = direction,
		})
	end

	-- The words acted on the world here, by `/mt` and `/ub` (and `/ra`) word: function(ctx).
	local world = {}

	local function use_word(fn)
		return function(c)
			local inv, land, partial = flags(c.suffix)
			-- An item's own name may hold "on"; only a use takes a target.
			local what, on = c.after, nil
			local item = B.find(what, inv, land, partial)
			if item == nil and fn == api.act.use then
				what, on = split_on(c.after, "on")
				item = on ~= nil and B.find(what, inv, land, partial) or nil
			end
			if item == nil then
				return c.say(c.line .. ": nothing called " .. what .. " is here.", true)
			end
			if on ~= nil then
				local target = B.find(on, inv, land, partial)
				if target == nil then
					return c.say(c.line .. ": nothing called " .. on .. " is here.", true)
				end
				return act(c.line, c.say, api.act.use_on, item.id, target.id)
			end
			act(c.line, c.say, fn, item.id)
		end
	end

	-- The gives asked for, one sent at a time: `{ c, matches, target, left, one, given, skip }`,
	-- `left` how many are still to go (nil: every match), `one` for the first match alone.
	local gives, giving = {}, false
	local GIVE_BUSY_MS, GIVE_BUSY_SECS, GIVE_AGAIN_MS, GIVE_TRIES = 300, 60, 3000, 3
	-- The server's "You're too busy" and "is too busy to accept gifts".
	-- What is left to give is dropped as the character leaves, and when `B.gives_over` says so.
	local leaving = false
	local function drop_gives()
		gives, giving = {}, false
	end
	local GIVE_BUSY = { busy = true, ["refused (0x001D)"] = true, ["refused (0x001E)"] = true, ["refused (0x04CE)"] = true }

	-- How many of the held item `id` there are, 0 once it is gone.
	local function held_count(id)
		for _, it in ipairs(api.game.inventory.items() or {}) do
			if it.id == id then
				return it.stack or 1
			end
		end
		return 0
	end

	local function give_next()
		if B.gives_over ~= nil and B.gives_over() then
			-- One asked since the run ended goes on.
			for i = #gives, 1, -1 do
				if not gives[i].after_stop then
					table.remove(gives, i)
				end
			end
		end
		local g = gives[1]
		giving = g ~= nil
		if g == nil then
			return
		end
		local me = api.game.player.id
		local item
		for _, it in ipairs(api.game.inventory.items() or {}) do
			if it.wielder ~= me and not g.skip[it.id] and g.matches(string.lower(it.name or "")) then
				-- A counted give goes by the count alone, as RynthAi's.
				local loot = g.spares and (g.read[it.id] and "read" or "all") or nil
				local why = not g.counted and hostcall("automation.give_kept", it.id, g.target.class == "Player", loot)
				if why == "unread" then
					-- Only its appraisal tells whether the loot profile keeps it.
					g.read[it.id] = true
					local function again()
						if gives[1] == g then
							give_next()
						end
					end
					local ok, p = pcall(api.act.appraise, it.id)
					if ok and type(p) == "table" and type(p.next) == "function" then
						p:next(again, again)
						return
					end
					why = hostcall("automation.give_kept", it.id, g.target.class == "Player", "read")
				end
				if why then
					g.skip[it.id], g.kept, g.why = true, g.kept + 1, why
				else
					item = it
					break
				end
			end
		end
		local function done()
			table.remove(gives, 1)
			if g.failed == nil and g.given == 0 and g.kept > 0 then
				g.failed = "no items transferred. All matching items were kept (" .. tostring(g.why) .. ")."
			end
			if g.failed ~= nil then
				g.c.say(g.c.line .. ": " .. tostring(g.failed), true)
			end
			give_next()
		end
		if item == nil then
			return done()
		end
		local id, before = item.id, item.stack or 1
		local function again()
			if gives[1] == g then
				give_next()
			end
		end
		local function answered(why)
			if gives[1] ~= g then
				return
			end
			local gone = before - held_count(id)
			if gone > 0 then
				g.given, g.tries, g.busy_since = g.given + gone, 0, nil
				g.left = g.left and g.left - gone
				if g.one or (g.left ~= nil and g.left <= 0) then
					return done()
				end
				return give_next()
			end
			local now = api.os.clock()
			if GIVE_BUSY[tostring(why)] and now - (g.busy_since or now) < GIVE_BUSY_SECS then
				g.busy_since = g.busy_since or now
				api.task.after(GIVE_BUSY_MS, again)
				return
			end
			g.tries = g.tries + 1
			-- The walk to the one given to was cut short, by a route going on say.
			if tostring(why) == "refused (0x0036)" and g.tries < GIVE_TRIES then
				api.task.after(GIVE_AGAIN_MS, again)
				return
			end
			if tostring(why) ~= "timeout" or g.tries >= GIVE_TRIES then
				g.skip[id], g.tries, g.busy_since = true, 0, nil
				g.failed = why or g.failed
				if g.one then
					return done()
				end
			end
			give_next()
		end
		local ok, p = pcall(api.items.give, id, g.target.id, math.min(before, g.left or before))
		if ok and type(p) == "table" and type(p.next) == "function" then
			p:next(function()
				answered(nil)
			end, answered)
		else
			g.failed = not ok and p or nil
			done()
		end
	end

	-- `/mt give[p]` gives the first match, `/ub give[p]` every match or as many as its count, the
	-- one given to by part of the name; `/ra give[p]` the first match, or its count. RynthAi's `givea`
	-- gives every match, and `x` before the last letter finds the one given to by part of the name.
	local function give_word(c)
		local text = c.after
		local count
		local all = string.sub(c.word, 5, 5) == "a"
		if c.verb ~= "mt" and not all then
			local n, rest = string.match(text, "^(%d+)%s+(.+)$")
			if n ~= nil and tonumber(n) > 0 then
				count, text = tonumber(n), rest
			end
		end
		local what, to = split_to(text)
		if to == nil or what == "" then
			return c.say(c.line .. ": use give <item> to <someone>.", true)
		end
		local loose = c.verb ~= "ra" or string.match(c.word, "[xp]p$") ~= nil
		local target = B.find(to, false, true, false) or (loose and B.find(to, false, true, true) or nil)
		if target == nil then
			return c.say(c.line .. ": no one called " .. to .. " is here.", true)
		end
		local partial = string.match(c.word, "x?p$") == "p"
		local lname = string.lower(what)
		local function matches(n)
			return n == lname or (partial and string.find(n, lname, 1, true) ~= nil)
		end
		local held = false
		for _, it in ipairs(api.game.inventory.items() or {}) do
			held = held or (it.wielder ~= api.game.player.id and matches(string.lower(it.name or "")))
		end
		if not held then
			return c.say(c.line .. ": you hold nothing called " .. what .. ".", true)
		end
		if not leaving then
			leaving = true
			api.on("session.logout", drop_gives)
		end
		table.insert(gives, {
			c = c,
			matches = matches,
			target = target,
			left = count,
			counted = count ~= nil,
			one = count == nil and c.verb ~= "ub" and not all,
			-- A meta's own give of every match leaves what the loot profile keeps too.
			spares = count == nil and c.verb == "ub" and c.env ~= nil and not c.outside,
			after_stop = B.gives_over ~= nil and B.gives_over(),
			given = 0,
			kept = 0,
			tries = 0,
			skip = {},
			read = {},
		})
		if not giving then
			give_next()
		end
	end

	-- The member of the fellowship `f` named `name`, or with it in the name.
	local function fellow_named(f, name, partial)
		local lname = string.lower(name)
		for _, m in ipairs(f.members or {}) do
			local n = string.lower(m.name or "")
			if n == lname or (partial and string.find(n, lname, 1, true) ~= nil) then
				return m
			end
		end
		return nil
	end

	-- RynthAi's `/ra fellow`, and `/ub fellow status`: what the fellowship is.
	local function fellow_info(c, sub, name)
		local f = api.game.player.fellowship
		if f == nil then
			return c.say(c.line .. ": your character is not in a fellowship.", true)
		end
		local names, leader = {}, "?"
		for _, m in ipairs(f.members or {}) do
			table.insert(names, m.name)
			if m.id == f.leader then
				leader = m.name
			end
		end
		local yes = function(b)
			return b and "yes" or "no"
		end
		local lines = {
			leader = "Leader: " .. leader .. ".",
			count = "Fellowship size: " .. #names .. ".",
			names = "Fellowship members: " .. table.concat(names, ", ") .. ".",
			name = "Fellowship: " .. tostring(f.name) .. ".",
			open = "Open: " .. yes(f.open) .. ".",
			locked = "Locked: " .. yes(f.locked) .. ".",
			sharexp = "XP sharing: " .. yes(f.share_xp) .. ".",
		}
		if sub == "" or sub == "status" then
			for _, k in ipairs({ "name", "leader", "names", "open", "locked", "sharexp" }) do
				api.chat.print(lines[k])
			end
		elseif sub == "ismember" and name ~= "" then
			local is = fellow_named(f, name, false) ~= nil
			api.chat.print(name .. (is and " is in the fellowship." or " is not in the fellowship."))
		elseif lines[sub] ~= nil then
			api.chat.print(lines[sub])
		else
			c.say(c.line .. ": use fellow status, leader, count, names, name, open, locked, sharexp or ismember <name>.", true)
		end
	end

	local function fellow_word(c)
		local sub = string.lower(c.words[2] or "")
		local name = trim(table.concat(c.words, " ", 3))
		if c.verb == "ra" or sub == "status" then
			return fellow_info(c, sub, name)
		end
		local f = api.game.player.fellowship
		if sub == "create" then
			if name == "" then
				return c.say(c.line .. ": fellow create <name>.", true)
			end
			act(c.line, c.say, api.social.fellowship_create, name, true)
		elseif sub == "quit" or sub == "disband" then
			if f == nil then
				return
			end
			act(c.line, c.say, api.social.fellowship_quit, sub == "disband")
		elseif sub == "recruit" or sub == "recruitp" then
			local who = B.find(name, false, true, sub == "recruitp")
			if who == nil then
				return c.say(c.line .. ": no one called " .. name .. " is here.", true)
			end
			act(c.line, c.say, api.social.fellowship_recruit, who.id)
		elseif sub == "open" or sub == "close" then
			if f == nil then
				return c.say(c.line .. ": your character is not in a fellowship.", true)
			end
			-- The game toggles it: asked only when it is the other way.
			if (f.open == true) ~= (sub == "open") then
				act(c.line, c.say, api.social.fellowship_openness)
			end
		elseif sub == "dismiss" or sub == "dismissp" or sub == "leader" or sub == "leaderp" then
			local m = f ~= nil and name ~= "" and fellow_named(f, name, string.sub(sub, -1) == "p") or nil
			if m == nil then
				return c.say(c.line .. ": " .. name .. " is not a member of this fellowship.", true)
			end
			local fn = string.sub(sub, 1, 6) == "leader" and api.social.fellowship_leader
				or api.social.fellowship_dismiss
			act(c.line, c.say, fn, m.id)
		else
			c.say(
				c.line .. ": use fellow create <name>, open, close, quit, disband, recruit, dismiss, leader <name> or status.",
				true
			)
		end
	end

	local function combat_word(c)
		local mode = string.lower(c.words[2] or "")
		if mode == "peace" then
			act(c.line, c.say, api.combat.set_mode, "peace")
		elseif mode == "melee" or mode == "missile" or mode == "magic" then
			-- The game's combat mode is the one what is wielded calls for.
			act(c.line, c.say, api.combat.set_mode, "combat")
		else
			c.say(c.line .. ": combatstate peace, melee, missile or magic.", true)
		end
	end

	local function face_word(c)
		local h = tonumber(c.words[2])
		if h == nil or c.words[3] ~= nil then
			h = heading_to(c.after)
		end
		if h == nil then
			return c.say(c.line .. ": use face <degrees> or face 42.1N, 33.6E.", true)
		end
		act(c.line, c.say, api.nav.face, h)
	end

	-- The item `/mt loot` waits for until its container is open and known (`PendingMtLootTimeoutMs`).
	local LOOT_WAIT_SECS, LOOT_LOOK_MS = 8, 250
	local waited
	local function loot_word(c)
		local lname = string.lower(trim(c.after))
		if lname == "" then
			return c.say(c.line .. ": use loot <item>.", true)
		end
		local partial = string.sub(c.word, -1) == "p"
		local function take()
			local open = api.game.inventory.open_container
			if open == nil or open == 0 then
				return false, "no corpse or chest opened within " .. LOOT_WAIT_SECS .. " seconds"
			end
			for _, o in ipairs(api.game.world:find({ container = open })) do
				local n = string.lower(o.name or "")
				if n == lname or (partial and string.find(n, lname, 1, true) ~= nil) then
					act(c.line, c.say, api.items.move, o.id, api.game.player.id)
					return true
				end
			end
			return false, "the open container holds nothing called " .. c.after
		end
		waited = nil
		if take() then
			return
		end
		local mine, till = {}, api.os.clock() + LOOT_WAIT_SECS
		waited = mine
		local function look()
			if waited ~= mine then
				return
			end
			local taken, why = take()
			if taken then
				waited = nil
			elseif api.os.clock() >= till then
				waited = nil
				c.say(c.line .. ": " .. why .. ".", true)
			else
				api.task.after(LOOT_LOOK_MS, look)
			end
		end
		api.task.after(LOOT_LOOK_MS, look)
	end

	local function drop_word(c)
		local item = B.find(c.after, true, false, string.sub(c.word, -1) == "p")
		if item == nil then
			return c.say(c.line .. ": you hold nothing called " .. c.after .. ".", true)
		end
		act(c.line, c.say, api.items.drop, item.id)
	end

	local function cast_word(c)
		local what, on = split_on(c.after, "on")
		local spell = tonumber(what)
		if spell == nil then
			local found = api.magic.find(what) or {}
			spell = found[1] and found[1].id
		end
		if spell == nil then
			return c.say(c.line .. ": no spell called " .. what .. ".", true)
		end
		local target
		if on ~= nil then
			local t = B.find(on, true, true, string.sub(c.word, -1) == "p")
			if t == nil then
				return c.say(c.line .. ": nothing called " .. on .. " is here.", true)
			end
			target = t.id
		end
		act(c.line, c.say, api.magic.cast, spell, target)
	end

	-- `/mt jump[wxzc] <ms>` and `/mt sjump…`; `/ub jump[swzxc] [heading] [ms]`, with `/vt` too.
	local function jump_word(c)
		local letters = string.gsub(c.word, "^s?jump", "")
		if string.sub(c.word, 1, 1) == "s" then
			letters = letters .. "s"
		end
		local a, b = tonumber(c.words[2]), tonumber(c.words[3])
		if c.verb == "mt" or b == nil then
			return jump(c.line, c.say, letters, nil, a)
		end
		jump(c.line, c.say, letters, a, b)
	end

	-- `/ub portal[p] <name>` and `/ub closestportal`: the nearest portal, or townsperson of that name.
	local function portal_word(c)
		local lname, best = string.lower(trim(c.after)), nil
		if c.word == "closestportal" then
			best = B.find("closestportal", false, true, false)
		elseif lname == "" then
			return c.say(c.line .. ": use portal <name>.", true)
		else
			for _, o in ipairs(api.game.world:find({ name_contains = lname, sort = "distance" })) do
				if
					(o.class == "Portal" or o.class == "Npc")
					and (c.word == "portalp" or string.lower(o.name or "") == lname)
				then
					best = o
					break
				end
			end
		end
		if best == nil then
			return c.say(c.line .. ": no matching portal was found nearby.", true)
		end
		act(c.line, c.say, api.act.use, best.id)
	end

	-- `/ub delay <ms> <command>`: the command once the time is over, dropped with the run it was
	-- asked in.
	local function delay_word(c)
		local ms, line = string.match(c.after, "^(%d+)%s+(.+)$")
		if ms == nil then
			return c.say(c.line .. ": use delay <milliseconds> <command>.", true)
		end
		local after_stop = B.gives_over ~= nil and B.gives_over()
		local answers = {
			command = function(l, env, note)
				return B.run(l, { env = env, note = note })
			end,
			note = c.say,
		}
		api.task.after(tonumber(ms), function()
			if after_stop or B.gives_over == nil or not B.gives_over() then
				meta_line(line, answers, c.env)
			end
		end)
	end

	-- `/ub count item <name>` and `/ub count player <meters>`, with `think` to tell yourself, which a
	-- meta watches for.
	local function count_word(c)
		local words, think = {}, false
		for i = 2, #c.words do
			local w = string.lower(c.words[i])
			if w == "think" then
				think = true
			elseif w ~= "debug" then
				table.insert(words, c.words[i])
			end
		end
		local kind, what = string.lower(words[1] or ""), table.concat(words, " ", 2)
		local n, said = 0, nil
		if kind == "item" and what ~= "" then
			for _, it in ipairs(api.game.inventory.items() or {}) do
				if string.lower(it.name or "") == string.lower(what) then
					n = n + (it.stack or 1)
				end
			end
			said = "You have " .. n .. " " .. what .. "."
		elseif kind == "player" and tonumber(what) ~= nil then
			for _, o in ipairs(api.game.world:find({ class = "Player", within = tonumber(what) })) do
				n = n + (o.id ~= api.game.player.id and 1 or 0)
			end
			said = "Player count: " .. n .. " within " .. what .. " m."
		else
			return c.say(c.line .. ": use count item <name> or count player <meters>.", true)
		end
		if think then
			act(c.line, c.say, api.chat.command, "/tell " .. api.game.player.name .. ", " .. said)
		else
			api.chat.print(said)
		end
	end

	local function mexec_word(c)
		local X = api.require("dereth.expr")
		local env = c.env or X.env()
		local ok, err = pcall(function()
			local v = X.compile(c.after)(env)
			if c.typed then
				api.chat.print(c.after .. " = " .. X.str(v))
			end
		end)
		if not ok then
			c.say(c.line .. ": " .. string.gsub(tostring(err), "\nstack traceback:.*$", ""), true)
		end
	end

	-- `/ub prepclick yes [seconds]`: Yes to the next yes-or-no question asked within that time
	-- (`PrepClickMs`), and `no` leaves it to the player.
	local PREP_SECS, PREP_MIN_SECS, PREP_MAX_SECS = 15, 5, 300
	local yes_until
	local function prepclick_word(c)
		local say = string.lower(c.words[2] or "yes")
		if say == "no" or say == "n" or say == "off" or say == "cancel" or say == "stop" then
			yes_until = nil
			return
		elseif say ~= "yes" and say ~= "y" then
			return c.say(c.line .. ": use prepclick yes or no followed by the duration in seconds.", true)
		end
		local secs = math.clamp(tonumber(c.words[3]) or PREP_SECS, PREP_MIN_SECS, PREP_MAX_SECS)
		if yes_until == nil then
			-- Heard from the first use on: a question after an act of its own, and any other's.
			local function answer(fn)
				return function(e)
					local armed = yes_until ~= nil and api.os.clock() <= yes_until
					if armed and e.type == "yes_no" then
						yes_until = 0
						act(c.line, c.say, fn, e.question, true)
					end
				end
			end
			if not B.answers then
				B.answers = true
				api.on("game.confirm", answer(api.act.confirm))
				api.on("social.question", answer(api.social.answer))
			end
		end
		yes_until = api.os.clock() + secs
	end

	local function session_word(c)
		local w = c.word
		local fn = (w == "logout" or w == "logoff") and api.session.logout or api.session.quit
		act(c.line, c.say, fn)
	end

	-- What RynthAi's own `/ra loot` takes, which the automation answers.
	local RA_LOOT = { [""] = true, why = true, today = true, mode = true }

	-- The word for `verb` and its first word (`next` after it), or nil.
	local function world_word(verb, w, next)
		if verb ~= "mt" and verb ~= "ub" and verb ~= "ra" then
			return nil
		end
		if verb == "ra" and w == "loot" and RA_LOOT[next] then
			return nil
		end
		local suffix = string.match(w, "^use([ilp]*)$")
		if suffix ~= nil then
			return use_word(api.act.use), suffix
		end
		suffix = string.match(w, "^select([ilp]*)$")
		if suffix ~= nil then
			return use_word(api.act.select), suffix
		end
		if string.match(w, "^givea?x?p?$") and w ~= "givex" and w ~= "giveax" or w == "givepp" or w == "giveapp" then
			return give_word
		elseif w == "fellow" then
			return fellow_word
		elseif w == "combatstate" then
			return combat_word
		elseif w == "face" then
			return face_word
		elseif w == "loot" or w == "lootp" then
			return loot_word
		elseif w == "drop" or w == "dropp" then
			return drop_word
		elseif w == "cast" or w == "castp" then
			return cast_word
		elseif string.match(w, "^s?jump[swxzc]*$") then
			return jump_word
		elseif w == "mexec" then
			return mexec_word
		elseif verb == "ub" and (w == "portal" or w == "portalp" or w == "closestportal") then
			return portal_word
		elseif verb == "ub" and w == "delay" then
			return delay_word
		elseif verb == "ub" and w == "count" then
			return count_word
		elseif verb == "ub" and w == "prepclick" then
			return prepclick_word
		elseif w == "myquests" and verb == "ub" then
			return function()
				api.require("dereth.expr").refresh_quests()
			end
		elseif w == "clearallvars" and verb == "ub" then
			return function(c)
				if c.env ~= nil then
					c.env.clear("vars")
				end
			end
		elseif w == "close" and verb == "ub" then
			return function(c)
				local open = api.game.inventory.open_container
				if open ~= nil and open ~= 0 then
					act(c.line, c.say, api.act.use, open)
				end
			end
		elseif verb == "mt" and (w == "exit" or w == "quit" or w == "logout" or w == "logoff") then
			return session_word
		end
		return nil
	end

	-- What the walk word of VTank's jump is in `jump`'s letters.
	local VT_WALK = { ["true"] = "s", ["1"] = "s", ["false"] = "", ["0"] = "" }

	-- `/vt`'s own words answered here.
	local function vtank_word(w)
		if w == "echo" then
			return function(c)
				api.chat.print(c.after)
			end
		elseif w == "mexec" then
			return mexec_word
		elseif string.match(w, "^jump[swxzc]*$") then
			-- VTank's `/vt jump <heading> <walk true|false> [ms]`, else as `/ub jump` is written.
			return function(c)
				local walk = VT_WALK[string.lower(c.words[3] or "")]
				if w ~= "jump" or walk == nil then
					return jump_word(c)
				end
				jump(c.line, c.say, walk, tonumber(c.words[2]), tonumber(c.words[4]))
			end
		elseif w == "tapjump" then
			return function(c)
				jump(c.line, c.say, "", nil, 0)
			end
		end
		return nil
	end

	-- `line` answered: true when it is a bot's word (done, asked of the automation, or said not to
	-- be available), false when it is no bot's word at all.
	function B.run(line, opts)
		opts = opts or {}
		local verb, words, after = B.parse(line)
		if verb == nil then
			return false
		end
		local say = opts.note or function(text, failed)
			if failed then
				api.print(text)
			end
		end
		local word = string.lower(words[1] or "")
		local fn, suffix
		if verb == "vt" then
			fn = vtank_word(word)
		else
			fn, suffix = world_word(verb, word, string.lower(words[2] or ""))
		end
		if fn ~= nil then
			fn({
				line = trim(line),
				verb = verb,
				word = word,
				words = words,
				after = trim(after),
				suffix = suffix or "",
				env = opts.env,
				typed = opts.typed == true,
				outside = opts.outside == true,
				say = say,
			})
			return true
		end
		local r = hostcall("automation.command", verb, words, opts.env ~= nil and opts.env.resumed == true)
		if r ~= nil and r.ok == true then
			if r.said ~= nil then
				say(trim(line) .. ": " .. tostring(r.said), false)
			end
		else
			say(trim(line) .. ": " .. tostring(r and r.why or "not answered"), true)
		end
		return true
	end

	return B
end

-- `dereth.expr`: expressions in the language VTank metas use (`getvar[x]==1`, `$n=$n+1`,
-- `chatbox[\/say hi]`), compiled once and evaluated against the game and a set of variables.
-- `pyreal.metas_runner`: the client's own meta runner, which the host loads as its built-in
-- package. It plays the meta chosen on the Automation window's Metas tab over `dereth.meta`,
-- driving the native engine, while the meta's switch is on and automation runs. Its
-- `automation.metas_*` calls are answered for that package alone.
builtin["pyreal.metas_runner"] = function()
	local metalib = api.require("dereth.meta")

	local engine = api.automation.engine()
	engine.rynthsuite = true
	-- The meta chooses the route Auto-Combat hunts.
	engine.route = function(route, resumed)
		hostcall("automation.metas_route", route, resumed == true)
	end

	-- What the meta's lines and options come to, in the automation log: what was done each time,
	-- what wasn't (a word or an option the client has nothing for, a refusal) once a meta.
	local noted = {}
	engine.note = function(text, failed)
		text = tostring(text)
		if failed then
			if noted[text] then
				return
			end
			noted[text] = true
		end
		hostcall("automation.metas_note", text)
	end
	-- The client's own work on a word or an option (a setting kept on the disk) is not the meta's
	-- time: the entry has a load's before it and after it.
	local command = engine.command
	engine.command = function(...)
		load_time()
		local answered = command(...)
		load_time()
		return answered
	end
	local set_option = engine.set_option
	engine.set_option = function(name, value)
		load_time()
		local ok, why = set_option(name, value)
		load_time()
		if not ok then
			engine.note("SetOpt " .. tostring(name) .. ": " .. tostring(why or "not set"), true)
		end
		return ok, why
	end

	-- What a cast of `spell` comes to now: RynthAi's answer, and the step to take before it.
	engine.cast = function(spell)
		return hostcall("automation.metas_cast", spell)
	end

	-- Its gives end with the run (Stop All, the panic key, a safety stop).
	api.require("dereth.botwords").gives_over = function()
		return hostcall("automation.running") == "stopped"
	end

	local m -- the meta loaded
	local file -- its rules as `meta.parse` reads them
	local loaded -- its file name
	local err -- why the chosen meta did not load
	local visits = {} -- state -> when it was last left
	local fired = {} -- the rules that ran, by place in the file -> when
	local seen_last -- the last rule that ran, as last seen
	local polls = 0
	local vars = {} -- the metas' variables, which one leaves for the next until the next login
	local asks = {} -- what the host asked, not answered yet
	local typed_env -- the variables of a typed expression with no meta loaded
	local worker -- the task answering them

	-- A meta is loaded once, so its load has a plugin's load time in place of an entry's, and a
	-- large one is spread over frames: its task sleeps after each slice.
	local SLICE_MS = 4
	local STOPPED = "its loading was stopped for taking too long"
	local full = 0

	local function pause()
		if budget_left() < full - SLICE_MS then
			api.task.sleep(0)
			full = load_time()
		end
	end

	-- The meta of the rules `parsed`, or nil and why not.
	local function load_rules(parsed, start, begins)
		local opts = { engine = engine, start = start, begins = begins, pause = pause, vars = vars }
		local ok, meta = pcall(metalib.load_met, parsed, opts)
		if ok then
			return meta
		end
		return nil, budget_left() > 0 and tostring(meta) or STOPPED
	end

	-- `given`: the meta as the host read it, with the routes it walks from the routes folder.
	local function load(name, text, given, begins)
		m, file, loaded, err, visits, noted, fired, seen_last = nil, nil, nil, nil, {}, {}, {}, nil
		local ok, parsed = true, given
		if parsed == nil then
			ok, parsed = pcall(metalib.read_met, text)
		end
		if not ok then
			err = tostring(parsed)
			return
		end
		local meta, why = load_rules(parsed, nil, begins)
		if meta == nil then
			err = why
			return
		end
		m, file, loaded = meta, parsed, name
		m:on_state(function(state, old)
			visits[old] = api.os.clock()
			local r = m.last_rule
			local id = r and r.state == old and m.rule_ids[old] and m.rule_ids[old][r.index] or nil
			hostcall("automation.metas_state", state, old, id)
		end)
		hostcall("automation.metas_state", m.state, nil, nil)
	end

	-- What a rule's condition reads now, for the Waiting On list.
	local function count_items(name)
		local n, want = 0, string.lower(name)
		for _, it in ipairs(api.game.inventory.items()) do
			if string.lower(it.name or "") == want then
				n = n + (it.stack or 1)
			end
		end
		return n
	end

	local function field(d, k)
		return type(d) == "table" and d[k] or nil
	end

	local function reading(c)
		local k, d = c.kind, c.data
		if k == "pack_slots_le" then
			local free = api.game.inventory.free_slots
			return free and ("Now " .. free .. ".") or nil
		elseif k == "item_count_le" or k == "item_count_ge" then
			return "Now " .. count_items(tostring(field(d, "n") or "")) .. "."
		elseif k == "seconds_in_state_ge" then
			return "Now " .. math.floor(api.os.clock() - m.since) .. " seconds."
		elseif k == "seconds_in_state_persist_ge" then
			return "Now " .. math.floor(api.os.clock() - m.since_persist) .. " seconds."
		elseif k == "no_monsters_within" or k == "monster_count_within" then
			local r = tonumber(field(d, "r")) or 0
			if k == "no_monsters_within" and r <= 0 then
				r = 20
			end
			local n = #api.game.world:find({ monster = true, within = r })
			return n == 1 and "1 monster is that close now." or (n .. " monsters are that close now.")
		elseif k == "burden_ge" then
			local b = api.game.player.burden
			return b and ("Now " .. math.floor(b * 100) .. " percent.") or nil
		elseif k == "no_kills_for" then
			local mins = math.floor((api.os.clock() - m.kill_since) / 60)
			return "Last kill " .. mins .. " minutes ago."
		end
		return nil
	end

	local function publish()
		local view = { loaded = loaded, error = err }
		if m ~= nil then
			local now = api.os.clock()
			view.state = m.state
			view.start = m.start_state
			view.seconds = now - m.since
			view.unsupported = m.unsupported
			view.running = m:running()
			local ids = m.rule_ids[m.state] or {}
			local ran, readings = {}, {}
			for i, id in ipairs(ids) do
				if m.ran[i] then
					table.insert(ran, id)
				end
				local rule = file.rules[id]
				if rule ~= nil then
					local ok, text = pcall(reading, rule.condition)
					if ok and text ~= nil then
						readings[tostring(id)] = text
					end
				end
			end
			view.ran = ran
			view.readings = readings
			local r = m.last_rule
			if r ~= nil and m.rule_ids[r.state] ~= nil then
				view.last = { id = m.rule_ids[r.state][r.index], ago = now - r.at }
			end
			local v = {}
			for s, t in pairs(visits) do
				v[s] = now - t
			end
			view.visits = v
			local f = {}
			for id, t in pairs(fired) do
				f[tostring(id)] = now - t
			end
			view.fired = f
			local w = m.watchdog
			if w ~= nil then
				view.watchdog = { state = w.state, left = math.max(0, w.seconds - (now - w.since)) }
			end
		end
		hostcall("automation.metas_publish", view)
	end

	local function ask(a)
		if a.kind == "clear" then
			if m ~= nil then
				m:stop()
				m.gone = a.unloaded ~= true
			end
			m, file, loaded, err, visits = nil, nil, nil, nil, {}
		elseif a.kind == "choose" then
			if m ~= nil then
				m:stop()
			end
			load(a.name, a.text, a.meta, a.start)
		elseif a.kind == "line" then
			-- A line the player typed, or a chat point of the route walked, in the words a meta's own
			-- lines answer: the player is told of one with no meta to hear it.
			local note = a.tell and function(text)
				hostcall("automation.metas_tell", tostring(text))
			end or engine.note
			typed_env = typed_env or api.require("dereth.expr").env({ vars = vars })
			local env = m ~= nil and m.env or typed_env
			api.require("dereth.botwords").run(a.text, { env = env, note = note, typed = a.tell == true, outside = true })
		elseif m == nil then
			return
		elseif a.kind == "goto" and m:state_named(a.state) ~= nil then
			m:set_state(a.state, true)
		elseif a.kind == "rules" then
			-- The Meta panel edited the rules. The state, its clocks and the watchdog stay, and a
			-- rule that ran in this stay stays ran (`keep`: each new place in the file, the old).
			local meta, why = load_rules(a.meta, m.state, m.start_state)
			if meta == nil then
				err = why
				return
			end
			local had = {}
			for i, id in ipairs(m.rule_ids[m.state] or {}) do
				if m.ran[i] then
					had[id] = true
				end
			end
			local old_fired = fired
			fired = {}
			for new_id, old_id in pairs(a.keep or {}) do
				local n = tonumber(new_id)
				if n ~= nil and old_fired[old_id] ~= nil then
					fired[n] = old_fired[old_id]
				end
			end
			-- The states it returns to and its watchdog's are kept, though no rule names them now.
			for _, s in ipairs(m.stack) do
				meta.states[s] = meta.states[s] or {}
			end
			if m.watchdog ~= nil then
				meta.states[m.watchdog.state] = meta.states[m.watchdog.state] or {}
			end
			m.states, m.rule_ids, m.unsupported = meta.states, meta.rule_ids, meta.unsupported
			m.start_state = meta.start_state
			local ran = {}
			for i, id in ipairs(m.rule_ids[m.state] or {}) do
				local was = (a.keep or {})[tostring(id)]
				if was ~= nil and had[was] then
					ran[i] = true
				end
			end
			m.ran = ran
			m.last_rule = nil
			file, err = a.meta, nil
			if a.reset then
				m:set_state(m.state, true)
			end
		end
	end

	-- The host's asks answered in their order, over as many entries as they take.
	local function answer()
		worker = coroutine.running()
		while #asks > 0 do
			ask(table.remove(asks, 1))
		end
		worker = nil
		publish()
	end

	api.on("session.login", function()
		vars, typed_env = {}, nil
	end)
	-- Its rules never run once for the next character before the host's word to clear it comes.
	api.on("session.logout", function()
		ask({ kind = "clear" })
	end)
	api.task.every(293, function()
		full = load_time()
		local p = hostcall("automation.metas_poll")
		if p == nil then
			return
		end
		for _, a in ipairs(p.asks or {}) do
			table.insert(asks, a)
		end
		if worker ~= nil and coroutine.status(worker) == "dead" then
			-- Stopped with no word of its own.
			worker, err = nil, STOPPED
			publish()
		end
		if worker == nil and #asks > 0 then
			api.task.spawn(answer)
		end
		if m ~= nil then
			if p.on and not m:running() then
				m:start()
				-- Its first state's rules at once, so a state that rests a feature does so before it acts.
				m:check()
			elseif not p.on and m:running() then
				m:stop()
			end
		end
		-- The rule that ran last, kept with when, for the Meta panel's lit rows and Meta Debug.
		local r = m ~= nil and m.last_rule or nil
		if r ~= nil and r ~= seen_last then
			seen_last = r
			local id = m.rule_ids[r.state] and m.rule_ids[r.state][r.index]
			if id ~= nil then
				fired[id] = r.at
			end
		end
		polls = polls + 1
		if polls % 3 == 0 then
			publish()
		end
	end)
	return {}
end

builtin["dereth.expr"] = function()
	local X = {}

	-- A parse error, without a place in this file.
	local function need(ok, msg)
		if not ok then
			error(msg, 0)
		end
		return ok
	end

	local list_meta = { __name = "list" }
	local coord_meta = { __name = "coordinates" }
	local dict_meta = { __name = "dictionary" }
	local watch_meta = { __name = "stopwatch" }
	X.dict_meta, X.watch_meta = dict_meta, watch_meta
	X.control_meta = { __name = "control" }

	local function is_object(v)
		return type(v) == "table" and getmetatable(v) ~= nil and getmetatable(v) ~= list_meta
			and getmetatable(v) ~= coord_meta and rawget(v, "id") ~= nil
	end

	local function truthy(v)
		if v == nil or v == false then
			return false
		elseif type(v) == "number" then
			return v ~= 0
		elseif type(v) == "string" then
			local l = string.lower(v)
			return v ~= "" and l ~= "false" and v ~= "0"
		end
		return true
	end
	X.truthy = truthy

	local function num(v)
		if v == true then
			return 1
		elseif v == false or v == nil then
			return 0
		elseif type(v) == "number" then
			return v
		elseif type(v) == "string" then
			return tonumber(v)
		end
		return nil
	end

	-- Text such as `0x1A`, which no sum takes for a number.
	local function is_hex(v)
		return type(v) == "string" and string.match(v, "^%s*[+-]?0[xXbB]") ~= nil
	end

	-- A variable's value, 0 for one never set, as RynthAi and UtilityBelt read it.
	local function get(env, scope, name)
		local v = env.get(scope, name)
		if v == nil then
			return 0
		end
		return v
	end

	-- A value's whole part in 64 bits, as the bitwise operators take it.
	local function whole(v)
		v = num(v) or 0
		if v ~= v then
			return 0
		end
		v = math.max(-2 ^ 63, math.min(2 ^ 63, v))
		return v < 0 and math.ceil(v) or math.floor(v)
	end

	-- `f` (a `bit32` function) of two whole numbers' 64 bits, a half at a time.
	local function bitwise(f, a, b)
		a, b = whole(a), whole(b)
		local low = f(a % 2 ^ 32, b % 2 ^ 32)
		local high = f(math.floor(a / 2 ^ 32) % 2 ^ 32, math.floor(b / 2 ^ 32) % 2 ^ 32)
		return (high >= 2 ^ 31 and high - 2 ^ 32 or high) * 2 ^ 32 + low
	end

	local function str(v)
		if v == nil then
			return ""
		elseif v == true then
			return "True"
		elseif v == false then
			return "False"
		elseif type(v) == "number" then
			if v == math.floor(v) and math.abs(v) < 2 ^ 53 then
				return string.format("%d", v)
			end
			return tostring(v)
		elseif is_object(v) then
			return tostring(rawget(v, "id"))
		elseif getmetatable(v) == coord_meta then
			return string.format("%.3f%s, %.3f%s", math.abs(v.ns), v.ns >= 0 and "N" or "S", math.abs(v.ew),
				v.ew >= 0 and "E" or "W")
		elseif getmetatable(v) == list_meta then
			local parts = {}
			for i, x in ipairs(v) do
				parts[i] = str(x)
			end
			return "[" .. table.concat(parts, ",") .. "]"
		elseif getmetatable(v) == dict_meta then
			local parts = {}
			for i, k in ipairs(v.keys) do
				parts[i] = k .. ":" .. str(v.values[k])
			end
			return "{" .. table.concat(parts, ",") .. "}"
		elseif getmetatable(v) == watch_meta then
			return tostring(v.elapsed)
		end
		return tostring(v)
	end
	X.str = str

	-- A list as RynthAi writes one, `[a,[b,c],d\\,e]`: an item's own commas, brackets and backslashes
	-- behind a backslash. Nil for a value that is no list.
	function X.list_text(v)
		if getmetatable(v) ~= list_meta then
			return nil
		end
		local parts = {}
		for i, x in ipairs(v) do
			parts[i] = X.list_text(x) or string.gsub(str(x), "[\\,%[%]]", "\\%0")
		end
		return "[" .. table.concat(parts, ",") .. "]"
	end

	-- The list `text` is, as `X.list_text` writes one, or nil.
	function X.read_list(text)
		if type(text) ~= "string" or string.sub(text, 1, 1) ~= "[" or string.sub(text, -1) ~= "]" then
			return nil
		end
		local at = 2
		local function items()
			local out, buf, nested = {}, {}, nil
			local function item()
				local s = table.concat(buf)
				local n = tonumber(s)
				-- A number is one again when it reads the same.
				table.insert(out, nested or (n ~= nil and str(n) == s and n) or s)
				buf, nested = {}, nil
			end
			while at <= #text do
				local c = string.sub(text, at, at)
				at = at + 1
				if c == "\\" then
					table.insert(buf, string.sub(text, at, at))
					at = at + 1
				elseif c == "[" then
					nested = items()
					if nested == nil then
						return nil
					end
				elseif c == "," or c == "]" then
					if c == "," or #out > 0 or #buf > 0 or nested ~= nil then
						item()
					end
					if c == "]" then
						return setmetatable(out, list_meta)
					end
				else
					table.insert(buf, c)
				end
			end
			return nil
		end
		local l = items()
		return l ~= nil and at > #text and X.list_text(l) == text and l or nil
	end

	-- What keeps a list read from a store, once a function changed it.
	local keepers = setmetatable({}, { __mode = "k" })
	function X.keep_list(l, keep)
		keepers[l] = keep
	end
	local function changed(l)
		if keepers[l] ~= nil then
			keepers[l]()
		end
		return l
	end

	-- Whether an expression is a RynthSuite meta's, answered as RynthAi answers it.
	local function rynth(env)
		return env ~= nil and env.meta ~= nil and env.meta.engine ~= nil and env.meta.engine.rynthsuite == true
	end

	-- Text is compared in any case in a RynthSuite meta, exactly elsewhere.
	local function equal(a, b, env)
		if is_object(a) and is_object(b) then
			return rawget(a, "id") == rawget(b, "id")
		end
		local na, nb = num(a), num(b)
		if na ~= nil and nb ~= nil then
			return na == nb
		end
		if rynth(env) then
			return string.lower(str(a)) == string.lower(str(b))
		end
		return str(a) == str(b)
	end

	-- Tokens ------------------------------------------------------------------------------------

	local two = {
		["&&"] = true, ["||"] = true, ["=="] = true, ["!="] = true, ["<="] = true, [">="] = true,
		["<<"] = true, [">>"] = true,
	}
	local single = {}
	for c in string.gmatch("+-*/%=!<>#()[],;{}~^|", ".") do
		single[c] = true
	end

	local function tokenize(src)
		local toks = {}
		local i, n = 1, #src
		local braces = 0
		local function at(k)
			return string.sub(src, k, k)
		end
		-- Whether the identifier starting at `k` is a function call (its name then `[`).
		local function call_at(k)
			local j = k
			while j <= n and string.match(at(j), "[%w_]") do
				j = j + 1
			end
			return j > k and at(j) == "["
		end
		while i <= n do
			local c = at(i)
			local pair = string.sub(src, i, i + 1)
			if string.match(c, "%s") then
				i = i + 1
			elseif c == "`" then
				local buf = {}
				i = i + 1
				while i <= n and at(i) ~= "`" do
					-- Only `\`` and `\\` are escapes in here, so a pattern's `\d` stays as it is.
					if at(i) == "\\" and (at(i + 1) == "`" or at(i + 1) == "\\") then
						i = i + 1
					end
					table.insert(buf, at(i))
					i = i + 1
				end
				need(i <= n, "an unclosed ` string")
				i = i + 1
				table.insert(toks, { t = "str", v = table.concat(buf) })
			elseif two[pair] then
				table.insert(toks, { t = pair })
				i = i + 2
			elseif c == ":" and braces > 0 then
				table.insert(toks, { t = ":" })
				i = i + 1
			elseif c == "&" and (not string.match(at(i + 1), "[%a_]") or call_at(i + 1)) then
				-- A bitwise and: `1&getcharintprop[322]`.
				table.insert(toks, { t = "&" })
				i = i + 1
			elseif (c == "$" or c == "&" or c == "@") and string.match(at(i + 1), "[%w_]") then
				local j = i + 1
				while j <= n and (string.match(at(j), "[%w_%.]")
					or (at(j) == "-" and string.match(at(j + 1), "[%a_]"))) do
					j = j + 1
				end
				-- `$` this run's variables, `@` the character's kept ones, `&` the machine's.
				local scope = c == "$" and "vars" or (c == "@" and "pvars" or "gvars")
				table.insert(toks, { t = "var", scope = scope, v = string.sub(src, i + 1, j - 1) })
				i = j
			elseif single[c] then
				if c == "{" then
					braces = braces + 1
				elseif c == "}" then
					braces = math.max(0, braces - 1)
				end
				table.insert(toks, { t = c })
				i = i + 1
			else
				-- A bare run: words, numbers and escaped characters up to the next operator.
				local buf, escaped, kept = {}, false, 0
				while i <= n do
					local d = at(i)
					if d == "\\" and i < n then
						escaped = true
						table.insert(buf, at(i + 1))
						kept = #buf
						i = i + 2
					elseif d == "`" or two[string.sub(src, i, i + 1)] or (d == ":" and braces > 0)
						or (d == "&" and (not string.match(at(i + 1), "[%a_]") or call_at(i + 1))) then
						break
					elseif single[d] then
						-- A hyphen between letters belongs to the word (`qnxc-chars`).
						if d == "-" and #buf > 0 and string.match(buf[1], "[%a_]") and string.match(buf[#buf], "[%w_]")
							and string.match(at(i + 1), "[%a_]") then
							table.insert(buf, d)
							i = i + 1
						else
							break
						end
					else
						table.insert(buf, d)
						i = i + 1
					end
				end
				-- Spaces before an operator are no part of the text, but for a `+`, which joins them
				-- (`\/vt nav load +getvar[nav]`); an escaped one stays.
				local joins = at(i) == "+"
				if not joins then
					while #buf > kept and string.match(buf[#buf], "%s") do
						table.remove(buf)
					end
				end
				local raw = table.concat(buf)
				local trimmed = string.match(raw, "^%s*(.-)%s*$")
				local spaced = joins and raw ~= trimmed and string.match(trimmed, "^[%a_]") ~= nil
				if escaped then
					table.insert(toks, { t = "str", v = raw })
				elseif trimmed ~= "" then
					local number = tonumber(trimmed)
					if number ~= nil then
						table.insert(toks, { t = "num", v = number })
					elseif string.match(trimmed, "^[%a_][%w_]*$") and at(i) == "[" then
						table.insert(toks, { t = "fn", v = string.lower(trimmed) })
					elseif string.match(trimmed, "^[%w_%.%-]+$") then
						local l = string.lower(trimmed)
						if spaced and l ~= "true" and l ~= "false" then
							table.insert(toks, { t = "str", v = raw })
						else
							table.insert(toks, { t = "word", v = trimmed })
						end
					else
						table.insert(toks, { t = "str", v = raw })
					end
				end
			end
		end
		return toks
	end

	-- Parsing into closures ------------------------------------------------------------------------

	local fns = {}
	X.functions = fns
	-- Functions whose arguments are evaluated only as they need them (`ifthen`).
	local lazy_fns = {}
	X.lazy_functions = lazy_fns

	local function compile(src)
		local toks = tokenize(src)
		local p = 1
		local function peek()
			return toks[p] and toks[p].t
		end
		local function take(t)
			local tok = toks[p]
			-- A bracket left open at the very end is closed there, as the metas' authors relied on.
			if tok == nil and (t == "]" or t == ")" or t == "}") then
				return { t = t }
			end
			need(tok ~= nil and tok.t == t, "expected " .. t .. " in " .. src)
			p = p + 1
			return tok
		end
		local expr
		local primary
		local assigned
		-- `v{i}`, `v{key}`, `v{from:to}` (either end may be left out; a negative counts from the
		-- end): an item of a list or a string, a dictionary's value, or a slice.
		local function postfix(node)
			while peek() == "{" do
				p = p + 1
				local from, to, slice = nil, nil, false
				if peek() ~= ":" then
					from = expr()
				end
				if peek() == ":" then
					p = p + 1
					slice = true
					if peek() ~= "}" then
						to = expr()
					end
				end
				take("}")
				local base, a, b = node, from, to
				node = function(env)
					return X.index(base(env), a and a(env), b and b(env), slice)
				end
			end
			return node
		end

		local function atom()
			local tok = toks[p]
			need(tok ~= nil, "an expression ends early: " .. src)
			p = p + 1
			if tok.t == "num" then
				local v = tok.v
				return function()
					return v
				end
			elseif tok.t == "str" then
				local v = tok.v
				return function()
					return v
				end
			elseif tok.t == "word" then
				local w = tok.v
				local l = string.lower(w)
				if l == "true" then
					return function()
						return true
					end
				elseif l == "false" then
					return function()
						return false
					end
				end
				return function()
					return w
				end
			elseif tok.t == "var" then
				local scope, name = tok.scope, tok.v
				if peek() == "=" then
					p = p + 1
					local value = assigned()
					return function(env)
						local v = value(env)
						env.set(scope, name, v)
						return v
					end
				end
				return function(env)
					return get(env, scope, name)
				end
			elseif tok.t == "fn" then
				local name = tok.v
				take("[")
				local args = {}
				if peek() ~= "]" then
					table.insert(args, expr())
					while peek() == "," do
						p = p + 1
						table.insert(args, expr())
					end
				end
				take("]")
				local lazy = lazy_fns[name]
				if lazy ~= nil then
					return lazy(args)
				end
				local f = fns[name]
				if f == nil then
					error("the expression function " .. name .. "[] is not supported", 0)
				end
				return function(env)
					local vals = {}
					for i, a in ipairs(args) do
						vals[i] = a(env)
					end
					return f(env, table.unpack(vals, 1, #args))
				end
			elseif tok.t == "(" then
				local inner = expr()
				take(")")
				return inner
			elseif tok.t == "!" then
				local inner = primary()
				return function(env)
					return not truthy(inner(env))
				end
			elseif tok.t == "-" then
				local inner = primary()
				return function(env)
					return -(num(inner(env)) or 0)
				end
			elseif tok.t == "~" then
				local inner = primary()
				return function(env)
					return -whole(inner(env)) - 1
				end
			end
			error("unexpected " .. tok.t .. " in " .. src, 0)
		end
		primary = function()
			return postfix(atom())
		end

		local function binary(next_level, ops, apply)
			return function()
				local left = next_level()
				while toks[p] ~= nil and ops[toks[p].t] do
					local op = toks[p].t
					p = p + 1
					local right = next_level()
					left = apply(op, left, right)
				end
				return left
			end
		end

		local mul = binary(primary, { ["*"] = true, ["/"] = true, ["%"] = true }, function(op, l, r)
			return function(env)
				local a, b = num(l(env)) or 0, num(r(env)) or 0
				if op == "*" then
					return a * b
				elseif b == 0 then
					-- As RynthAi answers it, so a meta's sum never becomes infinite.
					return 0
				elseif op == "/" then
					return a / b
				end
				return math.fmod(a, b)
			end
		end)
		local add = binary(mul, { ["+"] = true, ["-"] = true }, function(op, l, r)
			return function(env)
				local a, b = l(env), r(env)
				local na, nb = num(a), num(b)
				if op == "-" then
					return (na or 0) - (nb or 0)
				end
				-- Text that reads as a number adds as one (a chat capture's count), as in RynthAi.
				if na ~= nil and nb ~= nil and not (is_hex(a) or is_hex(b)) then
					return na + nb
				end
				return str(a) .. str(b)
			end
		end)
		local shift = binary(add, { ["<<"] = true, [">>"] = true }, function(op, l, r)
			return function(env)
				local a, by = whole(l(env)), 2 ^ (whole(r(env)) % 64)
				if op == ">>" then
					return math.floor(a / by)
				end
				local v = math.fmod(a * by, 2 ^ 64)
				return v >= 2 ^ 63 and v - 2 ^ 64 or (v < -2 ^ 63 and v + 2 ^ 64 or v)
			end
		end)
		local match = binary(shift, { ["#"] = true }, function(_, l, r)
			return function(env)
				return api.regex.match(str(l(env)), str(r(env)), true) ~= nil
			end
		end)
		local rel = binary(match, { ["<"] = true, [">"] = true, ["<="] = true, [">="] = true }, function(op, l, r)
			return function(env)
				-- Text that is no number is 0 here, as in RynthAi.
				local na, nb = num(l(env)) or 0, num(r(env)) or 0
				if op == "<" then
					return na < nb
				elseif op == ">" then
					return na > nb
				elseif op == "<=" then
					return na <= nb
				end
				return na >= nb
			end
		end)
		-- `$a > 1 == $b > 1` compares the two answers.
		local cmp = binary(rel, { ["=="] = true, ["!="] = true }, function(op, l, r)
			return function(env)
				return equal(l(env), r(env), env) == (op == "==")
			end
		end)
		local function bits(next_level, op, f)
			return binary(next_level, { [op] = true }, function(_, l, r)
				return function(env)
					return bitwise(f, l(env), r(env))
				end
			end)
		end
		local band = bits(cmp, "&", bit32.band)
		local bxor = bits(band, "^", bit32.bxor)
		local bor = bits(bxor, "|", bit32.bor)
		-- What `$name=` takes: everything up to a `&&`, `||` or `;`.
		assigned = bor
		local function logic(next_level, op_name, short)
			return function()
				local left = next_level()
				while peek() == op_name do
					p = p + 1
					local l, r = left, next_level()
					left = function(env)
						local a = l(env)
						if truthy(a) == short then
							return short
						end
						return truthy(r(env))
					end
				end
				return left
			end
		end
		local conj = logic(bor, "&&", false)
		local disj = logic(conj, "||", true)
		expr = function()
			local seq = {}
			if peek() ~= ";" then
				seq[1] = disj()
				if peek() ~= ";" then
					return seq[1]
				end
			end
			while peek() == ";" do
				p = p + 1
				-- An empty part (`a;;b`) is skipped.
				if peek() ~= nil and peek() ~= ")" and peek() ~= "]" and peek() ~= "," and peek() ~= ";" then
					table.insert(seq, disj())
				end
			end
			return function(env)
				local v
				for _, e in ipairs(seq) do
					v = e(env)
				end
				return v
			end
		end
		if #toks == 0 then
			return function()
				return ""
			end
		end
		local whole = expr()
		-- A stray closing bracket at the very end is let be, as the metas' authors relied on.
		while toks[p] ~= nil and (toks[p].t == "]" or toks[p].t == ")") do
			p = p + 1
		end
		need(p > #toks, "unexpected " .. tostring(toks[p] and toks[p].t) .. " in " .. src)
		return whole
	end

	-- The functions ---------------------------------------------------------------------------------

	local function list(...)
		return setmetatable({ ... }, list_meta)
	end

	local function obj(id)
		if id == nil or id == 0 then
			return 0
		end
		return api.game.world:get(id) or 0
	end

	local function id_of(v)
		if is_object(v) then
			return rawget(v, "id")
		end
		return num(v)
	end

	local function coords_of(pos)
		if pos == nil or pos.ns == nil then
			return 0
		end
		return setmetatable({ ns = pos.ns, ew = pos.ew, z = (pos.z or 0) / 240 }, coord_meta)
	end

	local function nearest(filter, pred)
		local best, bd = nil, nil
		for _, o in ipairs(api.game.world:find(filter or {})) do
			if pred == nil or pred(o) then
				local d = o:distance()
				if d ~= nil and (bd == nil or d < bd) then
					best, bd = o, d
				end
			end
		end
		return best or 0
	end

	for _, scope in ipairs({ { "", "vars" }, { "p", "pvars" }, { "g", "gvars" } }) do
		local s, key = scope[1], scope[2]
		fns["get" .. s .. "var"] = function(env, name)
			return get(env, key, str(name))
		end
		fns["set" .. s .. "var"] = function(env, name, v)
			env.set(key, str(name), v)
			return v
		end
		fns["test" .. s .. "var"] = function(env, name)
			return env.get(key, str(name)) ~= nil
		end
		fns["touch" .. s .. "var"] = function(env, name)
			if env.get(key, str(name)) == nil then
				env.set(key, str(name), 0)
				return false
			end
			return true
		end
		fns["clear" .. s .. "var"] = function(env, name)
			local there = env.get(key, str(name)) ~= nil
			env.set(key, str(name), nil)
			return there
		end
	end
	fns.clearallvars = function(env)
		env.clear("vars")
		return true
	end
	-- RynthAi's are of exactly 1 and exactly 0.
	fns.istrue = function(env, v)
		if rynth(env) then
			return v == true or v == 1 or v == "1"
		end
		return truthy(v)
	end
	fns.isfalse = function(env, v)
		if rynth(env) then
			return v == false or v == 0 or v == "0"
		end
		return not truthy(v)
	end
	-- The chosen branch alone runs; text that is no number chooses the third.
	lazy_fns.iif = function(args)
		local c, a, b = args[1], args[2], args[3]
		return function(env)
			local v = c and c(env)
			if type(v) == "string" then
				v = tonumber(v)
			end
			local branch = b
			if truthy(v) then
				branch = a
			end
			if branch == nil then
				return ""
			end
			return branch(env)
		end
	end
	fns.cstr = function(_, v)
		return str(v)
	end
	fns.cnumber = function(_, v)
		return num(v) or 0
	end
	fns.strlen = function(_, v)
		local s = str(v)
		return utf8.len(s) or #s
	end
	fns.echo = function(_, text, _color)
		api.chat.print(str(text))
		return true
	end
	-- RynthAi's ranav[]: the route walked as one JSON line ("{}" with no engine to ask).
	fns.ranav = function(env)
		local e = env and env.meta and env.meta.engine
		if e ~= nil and e.nav ~= nil then
			return str(e.nav())
		end
		return "{}"
	end
	fns.chatbox = function(env, text)
		meta_line(str(text), env and env.meta and env.meta.engine, env)
		return true
	end
	fns.getcharintprop = function(_, key)
		return api.game.player_int(num(key)) or 0
	end
	fns.getcharstringprop = function(_, key)
		if num(key) == 1 then
			return api.game.player.name or ""
		end
		return ""
	end
	fns.getplayerlandcell = function()
		local p = api.game.player.position
		return p and p.cell or 0
	end
	fns.getplayercoordinates = function()
		return coords_of(api.game.player.position)
	end
	fns.coordinatedistancewithz = function(_, a, b)
		if getmetatable(a) ~= coord_meta or getmetatable(b) ~= coord_meta then
			return 0
		end
		return math.sqrt(((a.ns - b.ns) * 240) ^ 2 + ((a.ew - b.ew) * 240) ^ 2 + ((a.z - b.z) * 240) ^ 2)
	end
	fns.coordinatedistanceflat = function(_, a, b)
		if getmetatable(a) ~= coord_meta or getmetatable(b) ~= coord_meta then
			return 0
		end
		return math.sqrt(((a.ns - b.ns) * 240) ^ 2 + ((a.ew - b.ew) * 240) ^ 2)
	end
	fns.coordinatetostring = function(_, c)
		return str(c)
	end
	fns.coordinategetns = function(_, c)
		return getmetatable(c) == coord_meta and c.ns or 0
	end
	fns.coordinategetwe = function(_, c)
		return getmetatable(c) == coord_meta and c.ew or 0
	end
	fns.isportaling = function()
		local s = api.session.info()
		return s ~= nil and s.portal_space == true
	end
	fns.getcharvital_current = function(_, which)
		local v = ({ "health", "stamina", "mana" })[num(which) or 0]
		local x = v and api.game.player[v]
		return x and x.current or 0
	end
	fns.getcharvital_base = function(_, which)
		local v = ({ "health", "stamina", "mana" })[num(which) or 0]
		local x = v and api.game.player[v]
		return x and x.max or 0
	end
	fns.getcharburden = function()
		return math.floor((api.game.player.burden or 0) * 100 + 0.5)
	end
	fns.getinventorycountbyname = function(_, name)
		local n, want = 0, string.lower(str(name))
		for _, it in ipairs(api.game.inventory.items()) do
			if string.lower(it.name or "") == want then
				n = n + (it.stack or 1)
			end
		end
		return n
	end
	fns.wobjectgetplayer = function()
		return obj(api.game.player.id)
	end
	fns.wobjectgetselection = function()
		return api.game.selection() or 0
	end
	fns.wobjectgetopencontainer = function()
		return obj(api.game.inventory.open_container)
	end
	fns.wobjectfindbyid = function(_, id)
		return obj(num(id))
	end
	fns.wobjectgetname = function(_, o)
		return is_object(o) and (o.name or "") or ""
	end
	fns.wobjectgetid = function(_, o)
		return is_object(o) and rawget(o, "id") or 0
	end
	fns.wobjectgetobjectclass = function(_, o)
		return is_object(o) and (o.class_id or 0) or 0
	end
	fns.wobjectgetphysicscoordinates = function(_, o)
		return is_object(o) and coords_of(o.position) or 0
	end
	fns.wobjectfindnearestmonster = function()
		return nearest({ monster = true })
	end
	fns.wobjectfindnearestbyobjectclass = function(_, class)
		local c = num(class)
		return nearest({}, function(o)
			return o.class_id == c and rawget(o, "id") ~= api.game.player.id
		end)
	end
	fns.wobjectfindnearestbynameandobjectclass = function(env, class, name)
		local c, n = num(class), str(name)
		-- RynthAi's is a pattern, in any case, found anywhere in the name.
		if rynth(env) then
			if n == "" then
				return 0
			end
			return nearest({}, function(o)
				return o.class_id == c and rawget(o, "id") ~= api.game.player.id
					and api.regex.match("(?i)" .. n, o.name or "") ~= nil
			end)
		end
		return nearest({ name = n }, function(o)
			return o.class_id == c
		end)
	end
	fns.wobjectfindininventorybyname = function(_, name)
		local want = string.lower(str(name))
		for _, it in ipairs(api.game.inventory.items()) do
			if string.lower(it.name or "") == want then
				return it
			end
		end
		return 0
	end
	fns.actiontryselect = function(_, o)
		local id = id_of(o)
		if id == nil or id == 0 then
			return false
		end
		api.act.select(id)
		return true
	end
	fns.actiontryuseitem = function(_, o)
		local id = id_of(o)
		if id == nil or id == 0 then
			return false
		end
		api.act.use(id)
		return true
	end
	fns.actiontryapplyitem = function(_, a, b)
		local x, y = id_of(a), id_of(b)
		if not x or x == 0 or not y or y == 0 then
			return false
		end
		api.act.use_on(x, y)
		return true
	end
	-- In a meta driving an engine: RynthAi's answer, 0 not yet (a step towards the magic stance was
	-- taken or waited for), 1 cast, 2 it can't be cast. Elsewhere the cast is sent as it is.
	local function meta_cast(e, spell, target)
		if spell % 1 ~= 0 then
			return 2
		end
		local a = e.cast(math.floor(spell))
		if a.wield then
			api.items.wield(a.wield)
		elseif a.stance then
			api.combat.set_mode("combat")
		elseif a.wand == false then
			e.note("The meta could not cast the spell. Equip a wand, staff or orb, or keep one in your packs.", true)
		elseif a.answer == 1 then
			api.magic.cast(spell, target or (a.on_self and api.game.player.id) or nil)
		end
		return a.answer
	end
	fns.actiontrycastbyid = function(env, spell)
		local s = num(spell)
		local e = env and env.meta and env.meta.engine
		if s == nil or s == 0 then
			return e ~= nil and e.cast ~= nil and 2 or false
		end
		if e ~= nil and e.cast ~= nil then
			return meta_cast(e, s)
		end
		api.magic.cast(s)
		return true
	end
	fns.actiontrycastbyidontarget = function(env, spell, o)
		local s, t = num(spell), id_of(o)
		local e = env and env.meta and env.meta.engine
		if s == nil or s == 0 or t == nil or t == 0 then
			return e ~= nil and e.cast ~= nil and 2 or false
		end
		if e ~= nil and e.cast ~= nil then
			return meta_cast(e, s, t)
		end
		api.magic.cast(s, t)
		return true
	end
	fns.listcreate = function(_, ...)
		return list(...)
	end
	fns.listadd = function(_, l, v)
		if getmetatable(l) == list_meta then
			table.insert(l, v)
			changed(l)
		end
		return l
	end
	fns.listcontains = function(env, l, v)
		if getmetatable(l) ~= list_meta then
			return false
		end
		for _, x in ipairs(l) do
			if equal(x, v, env) then
				return true
			end
		end
		return false
	end
	fns.listcount = function(_, l)
		return getmetatable(l) == list_meta and #l or 0
	end
	fns.listgetitem = function(_, l, i)
		return getmetatable(l) == list_meta and l[(num(i) or 0) + 1] or 0
	end
	fns.listremove = function(env, l, v)
		if getmetatable(l) == list_meta then
			for i, x in ipairs(l) do
				if equal(x, v, env) then
					table.remove(l, i)
					changed(l)
					break
				end
			end
		end
		return l
	end
	fns.listclear = function(_, l)
		if getmetatable(l) == list_meta then
			table.clear(l)
			changed(l)
		end
		return l
	end
	fns.getgametime = function()
		return api.os.time()
	end
	-- UtilityBelt's additions to the language ---------------------------------------------------
	-- Dictionaries, the list and string library, math, stopwatches, the character's and the
	-- world's reads, quests, the calendar, and the macro's own state, as UtilityBelt names them.

	local dict_meta, watch_meta = X.dict_meta, X.watch_meta
	local function is_list(v)
		return getmetatable(v) == list_meta
	end
	local function is_dict(v)
		return getmetatable(v) == dict_meta
	end
	local function new_dict()
		return setmetatable({ keys = {}, values = {} }, dict_meta)
	end
	local function dict_set(d, k, v)
		k = str(k)
		if d.values[k] == nil then
			table.insert(d.keys, k)
		end
		d.values[k] = v
	end
	local function dict_remove(d, k)
		k = str(k)
		if d.values[k] == nil then
			return false
		end
		d.values[k] = nil
		for i, x in ipairs(d.keys) do
			if x == k then
				table.remove(d.keys, i)
				break
			end
		end
		return true
	end
	local function list_of(t)
		return setmetatable(t, list_meta)
	end
	local function copy(l)
		return list_of(table.clone(l))
	end
	-- A list index from 0, a negative one counting from the end: the Lua index, or nil outside.
	local function at_index(n, i, len)
		i = whole(i)
		if i < 0 then
			i = len + i
		end
		if i < 0 or i >= len then
			return nil
		end
		return i + 1
	end
	local function slice_bounds(len, a, b)
		local function norm(v, d)
			if v == nil then
				return d
			end
			v = whole(v)
			if v < 0 then
				v = len + v
			end
			return math.max(0, math.min(len, v))
		end
		return norm(a, 0), norm(b, len)
	end

	-- `v{i}`, `v{key}`, `v{from:to}`.
	function X.index(v, a, b, slice)
		if is_list(v) then
			if slice then
				local from, to = slice_bounds(#v, a, b)
				local out = {}
				for k = from + 1, to do
					table.insert(out, v[k])
				end
				return list_of(out)
			end
			local k = at_index(nil, a, #v)
			return k and v[k] or 0
		elseif is_dict(v) then
			local x = v.values[str(a)]
			if x == nil then
				return 0
			end
			return x
		elseif type(v) == "string" or type(v) == "number" then
			local s = str(v)
			-- Counted in characters, each whole; text that is no UTF-8, in bytes.
			local n = utf8.len(s)
			local function part(from, to)
				if n == nil or n == #s then
					return string.sub(s, from, to)
				end
				return string.sub(s, utf8.offset(s, from), utf8.offset(s, to + 1) - 1)
			end
			if slice then
				local from, to = slice_bounds(n or #s, a, b)
				return from < to and part(from + 1, to) or ""
			end
			local k = at_index(nil, a, n or #s)
			return k and part(k, k) or ""
		end
		return 0
	end

	-- Evaluate `text` once per item with `$0` the count and `$1` the item (and `$2`), keeping the
	-- variables they shadow.
	local function with_items(env, text)
		local f = compile(str(text))
		return function(i, a, b)
			local saved = { env.get("vars", "0"), env.get("vars", "1"), env.get("vars", "2") }
			env.set("vars", "0", i)
			env.set("vars", "1", a)
			env.set("vars", "2", b)
			local ok, v = pcall(f, env)
			env.set("vars", "0", saved[1])
			env.set("vars", "1", saved[2])
			env.set("vars", "2", saved[3])
			if not ok then
				error(v, 0)
			end
			return v
		end
	end

	-- Lists -------------------------------------------------------------------------------------

	fns.listinsert = function(_, l, v, i)
		if is_list(l) then
			local k = whole(num(i) or #l)
			if k < 0 then
				k = #l + k + 1
			end
			table.insert(l, math.max(1, math.min(#l + 1, k + 1)), v)
			changed(l)
		end
		return l
	end
	fns.listremoveat = function(_, l, i)
		if is_list(l) then
			local k = at_index(nil, i, #l)
			if k then
				table.remove(l, k)
				changed(l)
			end
		end
		return l
	end
	fns.listindexof = function(env, l, v)
		if is_list(l) then
			for i, x in ipairs(l) do
				if equal(x, v, env) then
					return i - 1
				end
			end
		end
		return -1
	end
	fns.listlastindexof = function(env, l, v)
		if is_list(l) then
			for i = #l, 1, -1 do
				if equal(l[i], v, env) then
					return i - 1
				end
			end
		end
		return -1
	end
	fns.listcopy = function(_, l)
		return is_list(l) and copy(l) or list()
	end
	fns.listreverse = function(_, l)
		local out = {}
		if is_list(l) then
			for i = #l, 1, -1 do
				table.insert(out, l[i])
			end
		end
		return list_of(out)
	end
	fns.listpop = function(_, l, i)
		if not is_list(l) or #l == 0 then
			return 0
		end
		local k = at_index(nil, i == nil and -1 or i, #l)
		if k == nil then
			return 0
		end
		local item = table.remove(l, k)
		changed(l)
		return item
	end
	fns.listfilter = function(env, l, text)
		local f, out = with_items(env, text), {}
		for i, x in ipairs(is_list(l) and l or {}) do
			if truthy(f(i - 1, x)) then
				table.insert(out, x)
			end
		end
		return list_of(out)
	end
	fns.listmap = function(env, l, text)
		local f, out = with_items(env, text), {}
		for i, x in ipairs(is_list(l) and l or {}) do
			table.insert(out, f(i - 1, x))
		end
		return list_of(out)
	end
	fns.listreduce = function(env, l, text)
		local f, acc = with_items(env, text), 0
		for i, x in ipairs(is_list(l) and l or {}) do
			acc = f(i - 1, x, acc)
		end
		return acc
	end
	-- `l` sorted by `less`, equal items in their order. A merge sort: unlike `table.sort` it takes any
	-- `less` a meta writes, one that contradicts itself too.
	local function merge_sorted(l, less)
		local width, from = 1, l
		while width < #l do
			local out = {}
			for start = 1, #l, width * 2 do
				local a, mid = start, math.min(start + width, #l + 1)
				local b, stop = mid, math.min(start + width * 2, #l + 1)
				for k = start, stop - 1 do
					if b >= stop or (a < mid and not less(from[b], from[a])) then
						out[k] = from[a]
						a = a + 1
					else
						out[k] = from[b]
						b = b + 1
					end
				end
			end
			from, width = out, width * 2
		end
		return from == l and copy(l) or list_of(from)
	end
	fns.listsort = function(env, l, text)
		if not is_list(l) then
			return list()
		end
		if text == nil then
			return merge_sorted(l, function(a, b)
				-- RynthAi's order is the text's, numbers too.
				local na, nb = num(a), num(b)
				if rynth(env) then
					na = nil
				end
				if na ~= nil and nb ~= nil then
					return na < nb
				end
				return str(a) < str(b)
			end)
		end
		local f = with_items(env, text)
		if rynth(env) then
			-- A whole number under 0 puts the first item first; true, which is 1, puts it after.
			return merge_sorted(l, function(a, b)
				local v = f(0, a, b)
				if type(v) == "boolean" then
					return not v and f(0, b, a) == true
				end
				return (num(v) or 0) <= -1
			end)
		end
		return merge_sorted(l, function(a, b)
			local v = f(0, a, b)
			if type(v) == "boolean" then
				return v
			end
			return (num(v) or 0) < 0
		end)
	end
	-- The longest list `listfromrange` makes.
	local MAX_RANGE = 65536
	fns.listfromrange = function(_, a, b)
		local out = {}
		local from, to = whole(a), whole(b)
		need(math.abs(to - from) < MAX_RANGE, "listfromrange can generate up to " .. MAX_RANGE .. " numbers")
		local step = from <= to and 1 or -1
		for i = from, to, step do
			table.insert(out, i)
		end
		return list_of(out)
	end

	-- Dictionaries ------------------------------------------------------------------------------

	fns.dictcreate = function(_, ...)
		local d, args = new_dict(), table.pack(...)
		for i = 1, args.n - 1, 2 do
			dict_set(d, args[i], args[i + 1])
		end
		return d
	end
	fns.dictgetitem = function(_, d, k)
		return X.index(d, k)
	end
	-- Whether the key was there already.
	fns.dictadditem = function(_, d, k, v)
		if not is_dict(d) then
			return false
		end
		local there = d.values[str(k)] ~= nil
		dict_set(d, k, v)
		return there
	end
	fns.dicthaskey = function(_, d, k)
		return is_dict(d) and d.values[str(k)] ~= nil
	end
	fns.dictremovekey = function(_, d, k)
		return is_dict(d) and dict_remove(d, k)
	end
	fns.dictkeys = function(_, d)
		return list_of(is_dict(d) and table.clone(d.keys) or {})
	end
	fns.dictvalues = function(_, d)
		local out = {}
		for _, k in ipairs(is_dict(d) and d.keys or {}) do
			table.insert(out, d.values[k])
		end
		return list_of(out)
	end
	fns.dictsize = function(_, d)
		return is_dict(d) and #d.keys or 0
	end
	fns.dictclear = function(_, d)
		if is_dict(d) then
			table.clear(d.keys)
			table.clear(d.values)
		end
		return d
	end
	fns.dictcopy = function(_, d)
		local out = new_dict()
		for _, k in ipairs(is_dict(d) and d.keys or {}) do
			dict_set(out, k, d.values[k])
		end
		return out
	end

	-- Strings and math --------------------------------------------------------------------------

	fns.tostring = function(_, v)
		return str(v)
	end
	fns.getregexmatch = function(_, text, pattern)
		local m = api.regex.match(str(pattern), str(text), true)
		return m and m.text or ""
	end
	-- A number's digits grouped by thousands ("1234567" -> "1,234,567"), a sign kept.
	local function grouped(int)
		local sign, digits = string.match(int, "^(-?)(%d*)$")
		digits = string.reverse((string.gsub(string.reverse(digits or ""), "(%d%d%d)", "%1,")))
		return (sign or "") .. string.gsub(digits, "^,", "")
	end
	-- `n` without its sign, to `places` after the point: the whole part's digits and the rest's. Its
	-- first 15 digits are rounded, a half up, as .NET's custom formats round.
	local function rounded(n, places)
		local first, rest, e = string.match(string.format("%.14e", math.abs(n)), "^(%d)%.(%d+)e([+-]%d+)$")
		local digits, point = first .. rest, tonumber(e) + 1
		if point < 1 then
			digits, point = string.rep("0", 1 - point) .. digits, 1
		end
		local keep = point + places
		if keep < #digits then
			local up = string.byte(digits, keep + 1) >= 53
			digits = string.sub(digits, 1, keep)
			if up then
				local head, nines = string.match(digits, "^(.-)(9*)$")
				if head == "" then
					head, point = "0", point + 1
				end
				digits = string.sub(head, 1, -2) .. string.char(string.byte(head, -1) + 1) .. string.rep("0", #nines)
			end
		end
		digits = digits .. string.rep("0", keep - #digits)
		return string.sub(digits, 1, point), string.sub(digits, point + 1)
	end
	-- A number in .NET's custom format (`0.00`, `#,##0.0`, `0%`, with text around it): `0` a digit
	-- always shown, `#` one shown when it counts, `,` in the whole part grouping by thousands, `%`
	-- the number as a percentage.
	local function custom(n, f)
		local first = string.find(f, "[0#]")
		if first == nil then
			return f
		end
		local last = first
		for i = first, #f do
			if string.find(string.sub(f, i, i), "[0#,%.]") then
				last = i
			else
				break
			end
		end
		local prefix, pattern, suffix = string.sub(f, 1, first - 1), string.sub(f, first, last), string.sub(f, last + 1)
		if string.find(prefix .. suffix, "%%") then
			n = n * 100
		end
		local whole, frac = string.match(pattern, "^([^%.]*)%.?(.*)$")
		local max_frac = math.min(99, #(string.gsub(frac, "[^0#]", "")))
		local min_frac = #(string.match(frac, "^0*"))
		local min_int = #(string.gsub(string.match(whole, "0[0,]*$") or "", ",", ""))
		local int, dec = rounded(n, max_frac)
		while #dec > min_frac and string.sub(dec, -1) == "0" do
			dec = string.sub(dec, 1, -2)
		end
		if int == "0" and min_int == 0 then
			int = ""
		end
		while #int < min_int do
			int = "0" .. int
		end
		if string.find(whole, ",") then
			int = grouped(int)
		end
		local digits = int .. (#dec > 0 and ("." .. dec) or "")
		return (n < 0 and digits ~= "" and "-" or "") .. prefix .. digits .. suffix
	end
	-- A number formatted as .NET formats it: the standard formats `C`, `D`, `E`, `F`, `G`, `N`,
	-- `P`, `R` and `X` (with a precision, as `N2`), or a custom one (`0.00`, `#,##0`, `0%`).
	fns.cstrf = function(_, v, fmt)
		local n, f = num(v) or 0, str(fmt)
		if n ~= n or math.abs(n) == math.huge or f == "" then
			return str(n)
		end
		local letter, digits = string.match(f, "^([CcDdEeFfGgNnPpRrXx])(%d*)$")
		digits = tonumber(digits or "")
		digits = digits and math.min(digits, 99)
		if letter == nil then
			return custom(n, f)
		end
		local l = string.lower(letter)
		if l == "f" or l == "n" or l == "c" or l == "p" then
			local x = l == "p" and n * 100 or n
			local s = string.format("%." .. (digits or 2) .. "f", math.abs(x))
			if l ~= "f" then
				local int, frac = string.match(s, "^(%d+)(.*)$")
				s = grouped(int) .. frac
			end
			if l == "c" then
				s = "$" .. s
			elseif l == "p" then
				s = s .. " %"
			end
			return (x < 0 and "-" or "") .. s
		elseif l == "d" then
			local s = tostring(math.abs(math.floor(n)))
			while #s < (digits or 0) do
				s = "0" .. s
			end
			return (n < 0 and "-" or "") .. s
		elseif l == "x" then
			local s = string.sub(fns.hexstr(nil, n), 3)
			s = letter == "X" and s or string.lower(s)
			while #s < (digits or 0) do
				s = "0" .. s
			end
			return s
		elseif l == "e" then
			local s = string.format("%." .. (digits or 6) .. "e", n)
			local mant, sign, exp = string.match(s, "^(.-)e([%+%-])(%d+)$")
			while #exp < 3 do
				exp = "0" .. exp
			end
			return mant .. (letter == "E" and "E" or "e") .. sign .. exp
		end
		-- G and R: the shortest form.
		return str(n)
	end
	fns.ord = function(_, c)
		local s = str(c)
		if s == "" then
			return 0
		end
		return utf8.len(s) and utf8.codepoint(s, 1) or string.byte(s)
	end
	fns.chr = function(_, n)
		n = whole(n)
		-- No character has a number past these, or among the halves of a pair.
		if n < 0 or n > 0xFFFF or (n >= 0xD800 and n <= 0xDFFF) then
			return ""
		end
		return utf8.char(n)
	end
	fns.hexstr = function(_, n)
		n = whole(n)
		local high, low = math.floor(n / 2 ^ 32) % 2 ^ 32, n % 2 ^ 32
		return high > 0 and string.format("0x%X%08X", high, low) or string.format("0x%X", low)
	end
	for _, name in ipairs({ "floor", "abs", "sqrt", "sin", "cos", "tan", "sinh", "cosh", "tanh", "asin", "acos", "atan" }) do
		local f = math[name]
		fns[name] = function(_, v)
			return f(num(v) or 0)
		end
	end
	fns.ceiling = function(_, v)
		return math.ceil(num(v) or 0)
	end
	fns.round = function(_, v)
		local n = num(v) or 0
		return n >= 0 and math.floor(n + 0.5) or -math.floor(-n + 0.5)
	end
	fns.atan2 = function(_, y, x)
		return math.atan2(num(y) or 0, num(x) or 0)
	end
	fns.randint = function(_, a, b)
		local lo = math.max(-2 ^ 31, math.min(2 ^ 31 - 1, whole(a)))
		local hi = math.max(-2 ^ 31, math.min(2 ^ 31 - 1, whole(b)))
		if hi - lo >= 2 ^ 31 then
			hi = lo + 2 ^ 31 - 1
		end
		if hi <= lo then
			return lo
		end
		return math.random(lo, hi - 1)
	end

	-- Logic and evaluation ----------------------------------------------------------------------

	lazy_fns.ifthen = function(args)
		local c, a, b = args[1], args[2], args[3]
		return function(env)
			local branch = b
			if c ~= nil and truthy(c(env)) then
				branch = a
			end
			local v = branch and branch(env)
			-- A branch given as text (`` `chatbox[...]` ``) is the expression to run.
			if type(v) == "string" then
				local ok, f = pcall(compile, v)
				if ok then
					return f(env)
				end
			end
			return v or 0
		end
	end
	fns.exec = function(env, text)
		return compile(str(text))(env)
	end
	fns.delayexec = function(env, ms, text)
		local f = compile(str(text))
		api.task.after(math.max(0, num(ms) or 0), function()
			-- Nothing a meta put off for one character runs for another.
			if env.meta ~= nil and env.meta.gone then
				return
			end
			local ok, err = pcall(f, env)
			if not ok then
				api.print("delayexec: " .. tostring(err))
			end
		end)
		return true
	end
	fns.clearallpvars = function(env)
		env.clear("pvars")
		return true
	end
	fns.clearallgvars = function(env)
		env.clear("gvars")
		return true
	end

	-- Stopwatches -------------------------------------------------------------------------------

	fns.stopwatchcreate = function()
		return setmetatable({ elapsed = 0, since = nil }, watch_meta)
	end
	fns.stopwatchstart = function(_, w)
		if getmetatable(w) == watch_meta and w.since == nil then
			w.since = api.os.clock()
		end
		return w
	end
	fns.stopwatchstop = function(_, w)
		if getmetatable(w) == watch_meta and w.since ~= nil then
			w.elapsed = w.elapsed + api.os.clock() - w.since
			w.since = nil
		end
		return w
	end
	fns.stopwatchelapsedseconds = function(_, w)
		if getmetatable(w) ~= watch_meta then
			return 0
		end
		return w.elapsed + (w.since and api.os.clock() - w.since or 0)
	end

	-- The character -----------------------------------------------------------------------------

	local function me()
		local id = api.game.player.id
		return id and api.game.world:get(id)
	end
	local function prop_of(o, ty, key)
		if not is_object(o) then
			return 0
		end
		local v = o:prop(ty, num(key) or 0)
		if v == nil then
			return ty == "string" and "" or 0
		end
		return v
	end
	fns.getchardoubleprop = function(_, k)
		return prop_of(me(), "float", k)
	end
	fns.getcharquadprop = function(_, k)
		return prop_of(me(), "int64", k)
	end
	fns.getcharboolprop = function(_, k)
		return prop_of(me(), "bool", k)
	end
	fns.getcharstringprop = function(_, k)
		if num(k) == 1 then
			return api.game.player.name or ""
		end
		return prop_of(me(), "string", k)
	end
	local VITALS = { "health", "stamina", "mana" }
	fns.getcharvital_buffedmax = function(_, which)
		local x = VITALS[num(which) or 0] and api.game.player[VITALS[num(which)]]
		return x and x.max or 0
	end
	fns.getcharvital_base = function(_, which)
		local name = VITALS[num(which) or 0]
		for _, v in ipairs(name and api.game.player.vital_stats or {}) do
			if v.name == name and v.base ~= nil then
				return v.base
			end
		end
		local x = name and api.game.player[name]
		return x and x.max or 0
	end
	local function skill(id)
		for _, s in ipairs(api.game.player.skills or {}) do
			if s.id == num(id) then
				return s
			end
		end
		return nil
	end
	fns.getcharskill_traininglevel = function(_, id)
		local s = skill(id)
		return s and ({ untrained = 1, trained = 2, specialized = 3 })[s.training] or 0
	end
	fns.getcharskill_base = function(_, id)
		local s = skill(id)
		return s and s.base or 0
	end
	fns.getcharskill_buffed = function(_, id)
		local s = skill(id)
		return s and s.current or 0
	end
	local function attribute(id)
		for _, a in ipairs(api.game.player.attributes or {}) do
			if a.id == num(id) then
				return a
			end
		end
		return nil
	end
	fns.getcharattribute_base = function(_, id)
		local a = attribute(id)
		return a and a.base or 0
	end
	fns.getcharattribute_buffed = function(_, id)
		local a = attribute(id)
		return a and a.current or 0
	end
	fns.vitae = function()
		local v = api.game.player.vitae
		if v == nil then
			return 0
		end
		return math.floor((1 - v) * 100 + 0.5)
	end
	fns.getcombatstate = function()
		return ({ [1] = "Peace", [2] = "Melee", [4] = "Missile", [8] = "Magic" })[api.game.player.combat_mode] or "Peace"
	end
	fns.setcombatstate = function(_, state)
		local s = string.match(string.lower(str(state)), "^%s*(.-)%s*$")
		if not ({ peace = 1, noncombat = 1, combat = 1, melee = 1, missile = 1, magic = 1 })[s] then
			return false
		end
		api.combat.set_mode((s == "peace" or s == "noncombat") and "peace" or "combat")
		return true
	end
	fns.getbusystate = function()
		return api.game.player.busy and 1 or 0
	end
	fns.getequippedweapontype = function()
		local id = api.game.player.id
		for _, it in ipairs(api.game.inventory.items()) do
			local kind = ({ [1] = "Melee", [9] = "Missile", [31] = "Wand" })[it.class_id]
			if it.wielder == id and kind ~= nil then
				return kind
			end
		end
		return "None"
	end

	-- Places and movement -----------------------------------------------------------------------

	fns.getplayerlandblock = function()
		local p = api.game.player.position
		return p and p.cell and (p.cell - p.cell % 65536) or 0
	end
	fns.coordinategetz = function(_, c)
		return getmetatable(c) == coord_meta and c.z or 0
	end
	-- `42.1N, 33.6E` or `42.1N, 33.6E, 0.2Z`, its comma quoted, escaped or not.
	fns.coordinateparse = function(_, ...)
		local parts = table.pack(...)
		for i = 1, parts.n do
			parts[i] = str(parts[i])
		end
		local s = string.upper(table.concat(parts, ",", 1, parts.n))
		local a, ns, b, ew, rest = string.match(s, "(%d+%.?%d*)%s*([NS])[%s,]*(%d+%.?%d*)%s*([EW])(.*)$")
		if a == nil then
			return 0
		end
		local n, e = tonumber(a), tonumber(b)
		local z = tonumber(string.match(rest, "^%s*,?%s*(%-?%d+%.?%d*)Z")) or 0
		return setmetatable({ ns = ns == "S" and -n or n, ew = ew == "W" and -e or e, z = z }, coord_meta)
	end
	fns.getheading = function(_, o)
		local p = is_object(o) and o.position
		return p and p.heading or 0
	end
	fns.getheadingto = function(_, o)
		local a, b = api.game.player.position, is_object(o) and o.position
		if a == nil or not b or a.ns == nil or b.ns == nil then
			return 0
		end
		local d = math.deg(math.atan2(b.ew - a.ew, b.ns - a.ns))
		return d % 360
	end
	-- The run lock is the one motion a plugin holds (it never holds a key): `Forward` sets it.
	fns.setmotion = function(_, motion, state)
		if string.lower(str(motion)) ~= "forward" then
			return false
		end
		api.nav.autorun(truthy(state))
		return true
	end
	fns.getmotion = function(_, motion)
		if string.lower(str(motion)) ~= "forward" then
			return 0
		end
		return api.game.player.autorun and 1 or 0
	end
	fns.clearmotion = function()
		if api.game.player.autorun then
			api.nav.autorun(false)
		end
		return true
	end

	-- Time and the world ------------------------------------------------------------------------

	local function game_time(field)
		local t = api.game.player.game_time
		local v = t and t[field]
		return v == nil and 0 or v
	end
	fns.getgameyear = function()
		return game_time("year")
	end
	fns.getgamemonth = function()
		return game_time("month")
	end
	fns.getgameday = function()
		return game_time("day")
	end
	fns.getgamehour = function()
		return game_time("hour")
	end
	fns.getgameticks = function()
		return game_time("ticks")
	end
	fns.getisday = function()
		return game_time("is_day") == true
	end
	fns.getisnight = function()
		return game_time("is_day") == false
	end
	fns.getminutesuntilday = function()
		return game_time("minutes_until_day")
	end
	fns.getminutesuntilnight = function()
		return game_time("minutes_until_night")
	end
	local MONTHS = { "Morningthaw", "Solclaim", "Seedsow", "Leafdawning", "Verdantine", "Thistledown",
		"Harvestgain", "Leafcull", "Frostfell", "Snowreap", "Coldeve", "Wintersebb" }
	local HOURS = { "Darktide", "Darktide-and-Half", "Foredawn", "Foredawn-and-Half", "Dawnsong",
		"Dawnsong-and-Half", "Morntide", "Morntide-and-Half", "Midsong", "Midsong-and-Half", "Warmtide",
		"Warmtide-and-Half", "Evensong", "Evensong-and-Half", "Gloaming", "Gloaming-and-Half" }
	fns.getgamemonthname = function(_, i)
		return MONTHS[(num(i) or 0) + 1] or ""
	end
	fns.getgamehourname = function(_, i)
		return HOURS[(num(i) or 0) + 1] or ""
	end
	fns.getworldname = function()
		local s = api.session.info()
		return s and s.world or ""
	end
	fns.getaccounthash = function()
		local s = api.session.info()
		local h = 2166136261
		for c in string.gmatch((s and s.account) or "", ".") do
			h = (bit32.bxor(h, string.byte(c)) * 16777619) % 4294967296
		end
		return string.format("%08X", h)
	end
	-- .NET's date letters, by how many of each: the `%` form, or with a dot its value without a
	-- leading zero.
	local NET_DATE = {
		y = { ".y", "%y", "%Y", "%Y" }, M = { ".m", "%m", "%b", "%B" }, d = { ".d", "%d", "%a", "%A" },
		H = { ".H", "%H" }, h = { ".I", "%I" }, m = { ".M", "%M" }, s = { ".S", "%S" }, t = { "t", "%p" },
	}
	local function date(utc, fmt)
		local f, now = str(fmt), api.os.time()
		local function put(form)
			return api.os.date((utc and "!" or "") .. form, now)
		end
		if string.find(f, "%", 1, true) then
			return put(f)
		elseif #f < 2 then
			return put("%Y-%m-%d %H:%M:%S")
		end
		-- RynthAi's formats are .NET's, as `HH:mm`.
		local out, i = {}, 1
		while i <= #f do
			local c = string.sub(f, i, i)
			local kinds = NET_DATE[c]
			if kinds ~= nil then
				local run = #string.match(f, "^" .. c .. "+", i)
				local form = kinds[math.min(run, #kinds)]
				if string.sub(form, 1, 1) == "." then
					form = tostring(tonumber(put("%" .. string.sub(form, 2))))
				elseif form == "t" then
					form = string.sub(put("%p"), 1, 1)
				else
					form = put(form)
				end
				table.insert(out, form)
				i = i + run
			elseif c == "'" or c == '"' then
				local stop = string.find(f, c, i + 1, true) or #f + 1
				table.insert(out, string.sub(f, i + 1, stop - 1))
				i = stop + 1
			else
				-- A backslash takes the next character as it is.
				i = i + (c == "\\" and i < #f and 1 or 0)
				table.insert(out, string.sub(f, i, i))
				i = i + 1
			end
		end
		return table.concat(out)
	end
	fns.getdatetimelocal = function(_, fmt)
		return date(false, fmt)
	end
	fns.getdatetimeutc = function(_, fmt)
		return date(true, fmt)
	end
	fns.getunixtime = function()
		return api.os.time()
	end

	-- Spells ------------------------------------------------------------------------------------

	fns.getisspellknown = function(_, id)
		local s = api.magic.spell(num(id) or 0)
		return s ~= nil and s.known == true
	end
	-- Whether the character knows a spell and casts it reliably: its buffed skill in the spell's
	-- school at least the spell's difficulty and the threshold more (VTank's
	-- SpellDiffExcessThreshold-Hunt or -Buff, as the engine a meta drives has it, else VTank's
	-- defaults, 25 and 5). Without a skill or a difficulty to compare, a known spell counts.
	local function can_cast(env, id, setting, default)
		local s = api.magic.spell(num(id) or 0)
		if s == nil or s.known ~= true then
			return false
		end
		local school_skill = ({ "War Magic", "Life Magic", "Item Enchantment", "Creature Enchantment", "Void Magic" })[s.school or 0]
		local skill = nil
		for _, sk in ipairs(api.game.player.skills or {}) do
			if sk.name == school_skill then
				skill = sk.current
			end
		end
		if skill == nil or s.difficulty == nil then
			return true
		end
		local e = env.meta and env.meta.engine
		local excess = e and e.option and tonumber(e.option(setting)) or default
		return skill >= s.difficulty + excess
	end
	fns.getcancastspell_hunt = function(env, id)
		return can_cast(env, id, "SpellDiffExcessThreshold-Hunt", 25)
	end
	fns.getcancastspell_buff = function(env, id)
		return can_cast(env, id, "SpellDiffExcessThreshold-Buff", 5)
	end
	local function remaining(pred)
		local best = 0
		for _, e in ipairs(api.game.player.enchantments or {}) do
			if pred(e) then
				best = math.max(best, e.remaining or math.huge)
			end
		end
		return best == math.huge and 999999 or best
	end
	fns.getspellexpiration = function(_, id)
		local want = num(id)
		return remaining(function(e)
			return e.spell == want
		end)
	end
	fns.getspellexpirationbyname = function(_, name)
		local want = string.lower(str(name))
		return remaining(function(e)
			return want ~= "" and string.find(string.lower(e.name or ""), want, 1, true) ~= nil
		end)
	end
	fns.spellname = function(_, id)
		local s = api.magic.spell(num(id) or 0)
		return s and s.name or ""
	end
	fns.spelldata = function(_, id)
		local s, d = api.magic.spell(num(id) or 0), new_dict()
		for _, k in ipairs({ "id", "name", "school", "level", "category", "difficulty", "mana", "description" }) do
			if s and s[k] ~= nil then
				dict_set(d, k, s[k])
			end
		end
		return d
	end
	fns.getknownspells = function()
		local out = {}
		for _, s in ipairs(api.magic.known()) do
			table.insert(out, s.id)
		end
		return list_of(out)
	end

	-- Quests: the server's quest list (`@myquests`). Where the host keeps it (`quests.flags`), from
	-- the host's reading of it; elsewhere read from its lines as they arrive ------------------------

	local quests = { flags = {}, refreshing = false, listening = false }
	X.quests = quests
	-- The host's flags, keyed as the expressions name them.
	local function take_flags()
		local answer = api.quests.flags()
		if answer == nil then
			return
		end
		local flags = {}
		for _, f in ipairs(answer.flags or {}) do
			flags[string.lower(f.name)] = {
				solves = f.solves,
				last = f.last_solved,
				max = f.max_solves or 0,
				delta = f.delay or 0,
			}
		end
		quests.flags = flags
	end
	local function listen_quests()
		if quests.listening then
			return
		end
		quests.listening = true
		-- The next character's own are not read yet.
		api.on("session.logout", function()
			quests.flags, quests.refreshing, quests.asked = {}, false, false
		end)
		if api.host.has("quests.flags") then
			take_flags()
			api.on("quests.flags_changed", take_flags)
			return
		end
		api.on("chat.line", function(e)
			local name, solves, last, rest = string.match(e.text or "", '^(%S+) %- (%d+) solves %((%d+)%)(.*)$')
			if name ~= nil then
				local max, delta = string.match(rest, '"[^"]*"%s+(%-?%d+)%s+(%d+)')
				quests.flags[string.lower(name)] = {
					solves = tonumber(solves),
					last = tonumber(last),
					max = tonumber(max or "0"),
					delta = tonumber(delta or "0"),
				}
				quests.refreshing = false
			elseif e.text == "Quest list is empty." then
				quests.refreshing = false
			end
		end)
	end
	-- `expr.refresh_quests()`: ask the server for the character's quest list (two chat lines of the
	-- plugin's allowance where the host keeps the list, one elsewhere).
	function X.refresh_quests()
		listen_quests()
		quests.refreshing = true
		if api.host.has("quests.flags") then
			api.quests.refresh_flags():next(function()
				quests.refreshing = false
				take_flags()
			end, function()
				quests.refreshing = false
			end)
		else
			api.chat.command("/myquests")
		end
	end
	local function quest(env, flag)
		listen_quests()
		-- RynthAi has read the list since login: a RynthSuite meta's first question asks for it.
		if rynth(env) and not quests.asked and not quests.refreshing and api.host.has("quests.flags")
			and api.quests.flags() == nil then
			quests.asked = pcall(X.refresh_quests)
			quests.refreshing = quests.asked
		end
		return quests.flags[string.lower(str(flag))]
	end
	fns.testquestflag = function(env, flag)
		return quest(env, flag) ~= nil
	end
	fns.getqueststatus = function(env, flag)
		local q = quest(env, flag)
		if q == nil then
			return 1
		end
		-- One that can be done once and is done is never ready again.
		local over = q.max == 1 and q.solves <= 1
		return (not over and q.last + q.delta <= api.os.time()) and 1 or 0
	end
	fns.getquestktprogress = function(env, flag)
		local q = quest(env, flag)
		return q and q.solves or 0
	end
	fns.getquestktrequired = function(env, flag)
		local q = quest(env, flag)
		return q and q.max or 0
	end
	fns.isrefreshingquests = function()
		listen_quests()
		return quests.refreshing
	end

	-- World objects -----------------------------------------------------------------------------

	local function ids_list(objs)
		return list_of(objs)
	end
	local function rx(pattern)
		local p = str(pattern)
		return function(o)
			return api.regex.match(p, o.name or "", true) ~= nil
		end
	end
	local function by_class(c)
		local want = num(c)
		return function(o)
			return o.class_id == want
		end
	end
	local function by_template(t)
		local want = num(t)
		return function(o)
			return o.wcid == want
		end
	end
	local function inventory(pred)
		local out = {}
		for _, it in ipairs(api.game.inventory.items()) do
			if pred == nil or pred(it) then
				table.insert(out, it)
			end
		end
		return out
	end
	local function landscape(o)
		return o.container == nil and o.wielder == nil and rawget(o, "id") ~= api.game.player.id
	end
	local function both(a, b)
		return function(o)
			return a(o) and b(o)
		end
	end
	fns.wobjectfindnearestdoor = function()
		return nearest({ class = "Door" })
	end
	fns.wobjectfindnearestbytemplatetype = function(_, t)
		return nearest({ wcid = num(t) or 0 })
	end
	fns.wobjectfindininventorybytemplatetype = function(_, t)
		return inventory(by_template(t))[1] or 0
	end
	fns.wobjectfindininventorybynamerx = function(_, p)
		return inventory(rx(p))[1] or 0
	end
	fns.wobjectfindallinventory = function()
		return ids_list(inventory())
	end
	fns.wobjectfindallinventorybyobjectclass = function(_, c)
		return ids_list(inventory(by_class(c)))
	end
	fns.wobjectfindallinventorybytemplatetype = function(_, t)
		return ids_list(inventory(by_template(t)))
	end
	fns.wobjectfindallinventorybynamerx = function(_, p)
		return ids_list(inventory(rx(p)))
	end
	fns.wobjectfindall = function()
		return ids_list(api.game.world:find({}))
	end
	fns.wobjectfindallbyobjectclass = function(_, c)
		return ids_list(api.game.world:find({ class = num(c) or 0 }))
	end
	fns.wobjectfindallbytemplatetype = function(_, t)
		return ids_list(api.game.world:find({ wcid = num(t) or 0 }))
	end
	fns.wobjectfindallbynamerx = function(_, p)
		return ids_list(api.game.world:find({}, rx(p)))
	end
	fns.wobjectfindalllandscape = function()
		return ids_list(api.game.world:find({}, landscape))
	end
	fns.wobjectfindalllandscapebyobjectclass = function(_, c)
		return ids_list(api.game.world:find({ class = num(c) or 0 }, landscape))
	end
	fns.wobjectfindalllandscapebytemplatetype = function(_, t)
		return ids_list(api.game.world:find({ wcid = num(t) or 0 }, landscape))
	end
	fns.wobjectfindalllandscapebynamerx = function(_, p)
		return ids_list(api.game.world:find({}, both(landscape, rx(p))))
	end
	fns.wobjectfindallbycontainer = function(_, c)
		return ids_list(api.game.world:find({ container = id_of(c) or 0 }))
	end
	fns.wobjectgettemplatetype = function(_, o)
		return is_object(o) and (o.wcid or 0) or 0
	end
	-- Properties a RynthSuite meta reads may only come with an appraisal, so one is asked for as
	-- RynthAi asks: one item at a time, each at most once in 10 seconds.
	local identifying, asked_at = nil, {}
	local function identify(env, o)
		if not rynth(env) or not is_object(o) or o.appraised == true then
			return
		end
		local id, now = rawget(o, "id"), api.os.clock()
		if id == api.game.player.id or now - (asked_at[id] or -10) < 10
			or identifying ~= nil and now - identifying < 10 then
			return
		end
		identifying, asked_at[id] = now, now
		local function over()
			identifying = nil
		end
		local ok, p = pcall(api.act.appraise, id)
		if ok and type(p) == "table" and type(p.next) == "function" then
			p:next(over, over)
		else
			over()
		end
	end
	fns.wobjectgetintprop = function(env, o, k)
		identify(env, o)
		return prop_of(o, "int", k)
	end
	fns.wobjectgetdoubleprop = function(env, o, k)
		identify(env, o)
		return prop_of(o, "float", k)
	end
	fns.wobjectgetboolprop = function(env, o, k)
		identify(env, o)
		return prop_of(o, "bool", k)
	end
	fns.wobjectgetstringprop = function(env, o, k)
		identify(env, o)
		if num(k) == 1 then
			return is_object(o) and (o.name or "") or ""
		end
		return prop_of(o, "string", k)
	end
	fns.wobjectgethealth = function(_, o)
		local h = is_object(o) and o:health()
		return h and h.fraction or -1
	end
	fns.wobjectgetspellids = function(_, o)
		return list_of(is_object(o) and table.clone(o.spells or {}) or {})
	end
	fns.wobjectgetactivespellids = function(_, o)
		local out = {}
		if is_object(o) and rawget(o, "id") == api.game.player.id then
			for _, e in ipairs(api.game.player.enchantments or {}) do
				table.insert(out, e.spell)
			end
		end
		return list_of(out)
	end
	fns.wobjecthasdata = function(_, o)
		return is_object(o) and o.appraised == true
	end
	fns.wobjectrequestdata = function(_, o)
		local id = id_of(o)
		if id == nil or id == 0 then
			return false
		end
		api.act.appraise(id)
		return true
	end
	fns.wobjectgetisdooropen = function(_, o)
		return is_object(o) and o.open == true
	end
	-- When its last appraisal arrived, in seconds on the plugin's clock (`os.clock`); 0 when none.
	fns.wobjectlastidtime = function(_, o)
		local t = is_object(o) and o.appraised_at
		if t == nil then
			return 0
		end
		return t
	end
	fns.wobjectisvalid = function(_, o)
		return is_object(o) and api.game.world:get(rawget(o, "id")) ~= nil
	end
	fns.getobjectinternaltype = function(_, v)
		if v == nil then
			return 0
		elseif type(v) == "number" or type(v) == "boolean" then
			return 1
		elseif type(v) == "string" then
			return 3
		elseif is_object(v) then
			return 7
		elseif is_list(v) then
			return 8
		elseif is_dict(v) then
			return 10
		elseif getmetatable(v) == coord_meta then
			return 6
		elseif getmetatable(v) == watch_meta then
			return 9
		end
		return 0
	end

	-- Inventory ---------------------------------------------------------------------------------

	local function count(items)
		local n = 0
		for _, it in ipairs(items) do
			n = n + (it.stack or 1)
		end
		return n
	end
	fns.getitemcountininventorybyname = function(_, name)
		local want = string.lower(str(name))
		return count(inventory(function(o)
			return string.lower(o.name or "") == want
		end))
	end
	fns.getitemcountininventorybynamerx = function(_, p)
		return count(inventory(rx(p)))
	end
	fns.getinventorycountbytemplatetype = function(_, t)
		return count(inventory(by_template(t)))
	end
	-- The container `c` names: nil for the character's own pack, false for what is none.
	local function container_of(c)
		if c == nil or c == "" then
			return nil
		end
		local id = id_of(c)
		if id == api.game.player.id then
			return nil
		end
		return is_object(c) and c or (id ~= nil and id ~= 0 and api.game.world:get(id)) or false
	end
	local function free_in(o, key, pred)
		local cap = o and o:int(key) or 0
		if cap <= 0 then
			return -1
		end
		return math.max(0, cap - #api.game.world:find({ container = rawget(o, "id") }, pred))
	end
	fns.getfreeitemslots = function(_, c)
		local o = container_of(c)
		if o == nil then
			return api.game.inventory.free_slots or 0
		end
		return free_in(o, 0x0D000004)
	end
	fns.getfreecontainerslots = function(_, c)
		local o = container_of(c)
		if o ~= nil then
			return free_in(o, 0x0D000005, function(it)
				return it.class_id == 10
			end)
		end
		local p = me()
		local cap = p and p:int(0x0D000005) or 0
		-- The first of the packs is the character's own.
		return math.max(0, cap - math.max(0, #api.game.inventory.packs() - 1))
	end
	fns.getcontaineritemcount = function(_, c)
		local o = container_of(c)
		if o == nil then
			local own = api.game.inventory.packs()[1]
			return own and own.used or 0
		end
		return o and #api.game.world:find({ container = rawget(o, "id") }) or -1
	end

	-- Actions -----------------------------------------------------------------------------------

	fns.actiontrygiveitem = function(_, item, target)
		local a, b = id_of(item), id_of(target)
		if not a or a == 0 or not b or b == 0 then
			return false
		end
		api.items.give(a, b)
		return true
	end
	fns.actiontryequipanywand = function(env)
		local id = api.game.player.id
		-- RynthAi's is true once one is held, and until then takes one up.
		local asked = not rynth(env)
		for _, it in ipairs(api.game.inventory.items()) do
			if it.class_id == 31 then
				if it.wielder == id then
					return true
				end
				api.items.wield(rawget(it, "id"))
				return asked
			end
		end
		return false
	end

	-- Fellowship --------------------------------------------------------------------------------

	local function fellowship()
		return api.game.player.fellowship
	end
	local function members_sorted(by)
		local f, out = fellowship(), {}
		for _, m in ipairs(f and f.members or {}) do
			table.insert(out, m)
		end
		table.sort(out, function(a, b)
			return a[by] < b[by]
		end)
		return out
	end
	fns.getfellowshipstatus = function()
		return fellowship() ~= nil
	end
	fns.getfellowshipname = function()
		local f = fellowship()
		return f and f.name or ""
	end
	fns.getfellowshipcount = function()
		local f = fellowship()
		return f and #f.members or 0
	end
	fns.getfellowshipleaderid = function()
		local f = fellowship()
		return f and f.leader or 0
	end
	fns.getfellowid = function(_, i)
		local m = members_sorted("name")[(num(i) or 0) + 1]
		return m and m.id or 0
	end
	fns.getfellowname = function(_, i)
		local m = members_sorted("name")[(num(i) or 0) + 1]
		return m and m.name or ""
	end
	fns.getfellowshiplocked = function()
		local f = fellowship()
		return f ~= nil and f.locked == true
	end
	fns.getfellowshipisleader = function()
		local f = fellowship()
		return f ~= nil and f.leader == api.game.player.id
	end
	fns.getfellowshipisopen = function()
		local f = fellowship()
		return f ~= nil and f.open == true
	end
	-- Nine where the server's limit isn't known, and 0 is no limit.
	local function fellowship_has_room(f)
		local limit = f.limit or 9
		return limit == 0 or #f.members < limit
	end
	fns.getfellowshipisfull = function()
		local f = fellowship()
		return f ~= nil and not fellowship_has_room(f)
	end
	fns.getfellowshipcanrecruit = function()
		local f = fellowship()
		return f ~= nil and fellowship_has_room(f) and (f.open == true or f.leader == api.game.player.id)
	end
	fns.getfellownames = function()
		local out = {}
		for _, m in ipairs(members_sorted("name")) do
			table.insert(out, m.name)
		end
		return list_of(out)
	end
	fns.getfellowids = function()
		local out = {}
		for _, m in ipairs(members_sorted("id")) do
			table.insert(out, m.id)
		end
		return list_of(out)
	end

	-- A status HUD: lines of key and value -------------------------------------------------------

	local status = { keys = {}, values = {} }
	local function show_status()
		local rows = {}
		for _, k in ipairs(status.keys) do
			table.insert(rows, { k, str(status.values[k]) })
		end
		api.ui.hud({ id = "expr:status", anchor = "top_right",
			api.ui.list({ id = "rows", columns = { "", "" }, rows = rows, height = math.max(1, #rows) }) })
	end
	fns.statushud = function(_, key, value)
		local k = str(key)
		if status.values[k] == nil then
			table.insert(status.keys, k)
		end
		status.values[k] = value
		show_status()
		return true
	end
	fns.statushudcolored = function(env, key, value)
		return fns.statushud(env, key, value)
	end

	-- Meta views --------------------------------------------------------------------------------

	local function view_of(env, name)
		local m = env.meta
		return m and m.views and m.views[str(name)]
	end
	fns.uiviewexists = function(env, name)
		return view_of(env, name) ~= nil
	end
	fns.uiviewvisible = function(env, name)
		return view_of(env, name) ~= nil
	end
	fns.uigetcontrol = function(env, name, control)
		local v = view_of(env, name)
		if v == nil then
			return 0
		end
		for node, c in pairs(v.controls) do
			if c.name == str(control) then
				return setmetatable({ view = str(name), node = node }, X.control_meta)
			end
		end
		return 0
	end
	fns.uisetlabel = function(env, c, text)
		if getmetatable(c) ~= X.control_meta then
			return false
		end
		local v = view_of(env, c.view)
		if v == nil then
			return false
		end
		v.window:get(c.node).text = str(text)
		return true
	end

	-- The macro's own state: VTank's and UtilityBelt's settings, the meta's state -----------------

	fns.vtgetmetastate = function(env)
		return env.meta and env.meta.state or ""
	end
	fns.vtsetmetastate = function(env, name)
		local m, s = env.meta, str(name)
		if m == nil or m:state_named(s) == nil then
			return false
		end
		m:set_state(s)
		return true
	end
	fns.setmetastate = function(env, name)
		return fns.vtsetmetastate(env, name)
	end
	-- Seconds since the meta's character last killed a monster (since the meta started, with none).
	fns.secondssincelastkill = function(env)
		local m = env.meta
		if m == nil or m.kill_since == nil then
			return 0
		end
		return api.os.clock() - m.kill_since
	end
	fns.vtgetsetting = function(env, name)
		local m = env.meta
		local v = m and m.options[string.lower(str(name))]
		-- Driving an engine, the engine's own setting (what a meta set reaches it too).
		local e = m and m.engine
		if e ~= nil and e.option ~= nil then
			local ev = e.option(str(name))
			if ev ~= nil then
				v = ev
			end
		end
		if v == nil then
			return 0
		end
		return v
	end
	fns.vtankgetsetting = function(env, name)
		return fns.vtgetsetting(env, name)
	end
	fns.vtsetsetting = function(env, name, value)
		if env.meta == nil then
			return false
		end
		env.meta:set_option(str(name), value)
		return true
	end
	fns.uboptget = function(env, name)
		local m = env.meta
		local v = m and m.options["ub:" .. string.lower(str(name))]
		if v == nil then
			return 0
		end
		return v
	end
	fns.uboptset = function(env, name, value)
		if env.meta == nil then
			return false
		end
		env.meta:set_option("ub:" .. str(name), value)
		return true
	end

	-- RynthAi's own, and the other names it and UtilityBelt give the functions above.
	lazy_fns["if"] = function(args)
		local c, a = args[1], args[2]
		return function(env)
			return c ~= nil and a ~= nil and truthy(c(env)) and a(env) or ""
		end
	end
	fns.refreshquests = function()
		X.refresh_quests()
		return true
	end
	-- The landcell as RynthAi writes it: `0xA9B4001C`.
	fns.getcellid = function(env)
		return string.format("0x%08X", fns.getplayerlandcell(env))
	end
	fns.getcharburden_total = function(env)
		return fns.getcharintprop(env, 5)
	end
	for name, same in pairs({
		createlist = "listcreate", getmonthname = "getgamemonthname",
		wobjectgetobjclass = "wobjectgetobjectclass", getmetastate = "vtgetmetastate", ragetmetastate = "vtgetmetastate",
		rasetmetastate = "vtsetmetastate", raoptget = "uboptget", raoptset = "uboptset",
	}) do
		fns[name] = fns[same]
	end

	-- The API -------------------------------------------------------------------------------------

	-- `expr.compile(text)`: a function of an environment (see `expr.env`) answering the value.
	-- Raises when the text does not parse, or names a function this host does not support.
	X.compile = compile

	-- An environment over plain tables: `vars` (this run's), `pvars` (kept per character) and
	-- `gvars` (kept on this machine), with hooks the meta fills in.
	function X.env(t)
		t = t or {}
		local stores = { vars = t.vars or {}, pvars = t.pvars or {}, gvars = t.gvars or {} }
		-- A name read or set in another case is the same variable, kept under the spelling it was
		-- first set by: each store's spellings, by their lower case.
		local spelled = { vars = {}, pvars = {}, gvars = {} }
		for scope, s in pairs(stores) do
			for name in pairs(s) do
				if type(name) == "string" then
					spelled[scope][string.lower(name)] = name
				end
			end
		end
		local function spelling(scope, name)
			if type(name) ~= "string" or stores[scope][name] ~= nil then
				return name
			end
			local other = spelled[scope][string.lower(name)]
			if other ~= nil and stores[scope][other] ~= nil then
				return other
			end
			return name
		end
		local e = {}
		function e.get(scope, name)
			return stores[scope][spelling(scope, name)]
		end
		function e.set(scope, name, v)
			name = spelling(scope, name)
			if type(name) == "string" then
				spelled[scope][string.lower(name)] = name
			end
			stores[scope][name] = v
			if t.on_set then
				t.on_set(scope, name, v)
			end
		end
		function e.clear(scope)
			local s = stores[scope]
			local mt = getmetatable(s)
			if mt ~= nil and mt.__clear ~= nil then
				mt.__clear()
			else
				table.clear(s)
			end
		end
		e.stores = stores
		return e
	end

	-- `expr.eval(text, env)`: compile and run once.
	function X.eval(text, env)
		return compile(text)(env or X.env())
	end

	return X
end

-- `dereth.combat`: helpers for the parts of a fight that repeat, healing and debuffing, in the
-- manner of VTank's.
builtin["dereth.combat"] = function()
	local C = {}

	local function fraction(vital)
		local x = api.game.player[vital]
		if x == nil or x.max == nil or x.max == 0 then
			return nil
		end
		return x.current / x.max
	end

	local function known(id)
		local s = api.magic.spell(id)
		return s ~= nil and s.known == true
	end

	local MAGIC = 8

	-- The weapon held (melee, missile other than ammunition, or a caster), or nil.
	local function held_weapon()
		local me = api.game.player.id
		if me == nil then
			return nil
		end
		for _, it in ipairs(api.game.world:find({ wielder = me })) do
			local n = string.lower(it.name or "")
			local ammo = it.slot == slots.missile_ammo or (it.slot == nil
				and (n:find("arrow") or n:find("bolt") or n:find("quarrel") or n:find("dart")))
			if it.wielder == me and it.slot ~= slots.shield and (it.class == "MeleeWeapon" or it.class == "WandStaffOrb"
				or (it.class == "MissileWeapon" and not ammo)) then
				return it
			end
		end
		return nil
	end

	-- `combat.take_up(item [, opts])`, inside a task: wield `item` (an object, or a name in the
	-- pack) in place of the weapon held, in peace stance; `opts.purpose` (`buff`, `heal` or
	-- `support`) is a caster's, for the spells of that domain. Answers true, or false and why.
	function C.take_up(item, opts)
		local purpose = opts and { purpose = opts.purpose } or nil
		if type(item) == "string" then
			local want = string.lower(item)
			local found = nil
			for _, it in ipairs(api.game.inventory.items()) do
				if string.lower(it.name or "") == want then
					found = it
				end
			end
			if found == nil then
				return false, "not_held"
			end
			item = found
		end
		local me = api.game.player
		if item.wielder == me.id then
			return true
		end
		if (me.combat_mode or 1) > 1 then
			local ok, why = pawait(api.combat.set_mode("peace", purpose))
			if not ok then
				return false, why
			end
		end
		local held = held_weapon()
		if held ~= nil then
			local ok, why = pawait(api.items.unwield(held.id, purpose))
			if not ok then
				return false, why
			end
		end
		return pawait(api.items.wield(item.id, purpose))
	end

	-- `combat.ready_magic{ caster = name, purpose = domain }`, inside a task: into magic stance,
	-- where spells are cast. A caster already held is kept; otherwise the one named (else the first
	-- in the pack) is taken up in place of the weapon held, and the combat stance entered; with a
	-- purpose (`buff`, `heal` or `support`), each step is that domain's. Answers true and the
	-- weapon put away (nil when none was), or false and why (`no_caster`, or the failed step's).
	function C.ready_magic(opts)
		opts = opts or {}
		local me = api.game.player
		if me.combat_mode == MAGIC then
			return true
		end
		local held = held_weapon()
		local caster = nil
		local want = opts.caster and string.lower(opts.caster) or nil
		if held ~= nil and held.class == "WandStaffOrb" and (want == nil or string.lower(held.name or "") == want) then
			caster = held
		end
		for _, it in ipairs(api.game.inventory.items()) do
			if caster == nil and it.class == "WandStaffOrb" and (want == nil or string.lower(it.name or "") == want) then
				caster = it
			end
		end
		if caster == nil then
			return false, "no_caster"
		end
		local put_away = nil
		local purpose = opts.purpose and { purpose = opts.purpose } or nil
		if caster.wielder ~= me.id then
			local ok, why = C.take_up(caster, purpose)
			if not ok then
				return false, why
			end
			put_away = held
		end
		local ok, why = pawait(api.combat.set_mode("combat", purpose))
		if not ok then
			return false, why
		end
		if api.game.player.combat_mode ~= MAGIC then
			return false, "not_in_magic_mode"
		end
		return true, put_away
	end

	-- `combat.heal{ vital = "health", below = 0.5, spells = { id, … }, kits = { name, … } }`: when
	-- the vital is at or below `below` of its maximum, cast the first of `spells` the character
	-- knows on itself as a heal, or else use the first of `kits` it holds on itself. Answers the
	-- action's promise, or nil when the vital is above the mark or nothing can heal it.
	function C.heal(opts)
		opts = opts or {}
		local f = fraction(opts.vital or "health")
		if f == nil or f > (opts.below or 0.5) then
			return nil
		end
		for _, id in ipairs(opts.spells or {}) do
			if known(id) then
				return api.magic.cast(id, nil, { purpose = "heal" })
			end
		end
		for _, name in ipairs(opts.kits or {}) do
			for _, it in ipairs(api.game.inventory.items()) do
				if it.name == name then
					return api.act.use_on(it.id, api.game.player.id)
				end
			end
		end
		return nil
	end

	local debuffer_methods = {}
	local debuffer_meta = { __index = debuffer_methods }

	-- `combat.debuffer{ spells = { id, … }, recast = 60 }`: a debuffer remembers what it cast on
	-- which target. `d:next(target)` casts, on the target, the first of `spells` the character knows
	-- and has not landed on it in the last `recast` seconds (a spell's own `recast` may be given as
	-- `{ id = …, recast = … }`), and answers the cast's promise; nil when all are up. A cast that
	-- fails is not remembered, so the next call tries it again.
	function C.debuffer(opts)
		opts = opts or {}
		return setmetatable({ spells = opts.spells or {}, recast = opts.recast or 60, landed = {} },
			debuffer_meta)
	end

	function debuffer_methods:next(target)
		local tid = type(target) == "table" and target.id or target
		if tid == nil or api.game.world:get(tid) == nil then
			self.landed[tid or 0] = nil
			return nil
		end
		local now = api.os.clock()
		local on = self.landed[tid] or {}
		self.landed[tid] = on
		for _, s in ipairs(self.spells) do
			local id = type(s) == "table" and s.id or s
			local recast = type(s) == "table" and s.recast or self.recast
			if known(id) and (on[id] == nil or now - on[id] >= recast) then
				local p = api.magic.cast(id, tid)
				p:next(function()
					on[id] = api.os.clock()
				end)
				return p
			end
		end
		return nil
	end

	-- Forget a target (it died or left), or every target.
	function debuffer_methods:forget(target)
		if target == nil then
			self.landed = {}
		else
			self.landed[type(target) == "table" and target.id or target] = nil
		end
	end

	return C
end

-- Modules of the package that did not compile, by name, with their error: never compiled again.
local unbuilt = {}

-- `require` resolves the host's libraries, then only inside the plugin's own package.
function api.require(name)
	assert(type(name) == "string", "require(name): name must be a string")
	local loaded = modules[name]
	if loaded ~= nil then
		return loaded
	end
	if unbuilt[name] ~= nil then
		error(unbuilt[name], 2)
	end
	if builtin[name] ~= nil then
		loaded = builtin[name]()
		modules[name] = loaded
		return loaded
	end
	-- The host's libraries written in Lua, compiled the first time one is named; each is handed
	-- the compiler, for the modules of the package it runs, and the count of entries into the VM.
	local library = libraries[name]
	if library ~= nil then
		loaded = compile(name, library)(name, compile, entry, rynth)
		if loaded == nil then
			loaded = true
		end
		modules[name] = loaded
		return loaded
	end
	local source = hostcall("module.source", name)
	if source == nil then
		error("module " .. name .. " is not in this plugin's package", 2)
	end
	local ok, fn = pcall(compile, name, source)
	if not ok then
		unbuilt[name] = fn
		error(fn, 2)
	end
	local value = fn(name)
	if value == nil then
		value = true
	end
	modules[name] = value
	return value
end

-- The dispatcher ---------------------------------------------------------------------------------

-- The message of an error raised by a host call is not a string; the traceback needs one.
local function handler(err)
	return traceback(tostring(err), 2)
end

-- Runs every handler of one event; answers the first failure's message, or nil.
local function dispatch(name, data)
	local first_error = nil
	if rynth ~= nil then
		api.require("dereth.rynthlua")
		if rynth.events[name] ~= nil then
			return rynth.events[name](data)
		end
	end
	local function call(fn, ...)
		local ok, err = xpcall(fn, handler, ...)
		if not ok and first_error == nil then
			first_error = tostring(err)
		end
	end
	if name == "task.timer" then
		local t = timers[data.id]
		if t ~= nil then
			if not t.again then
				timers[data.id] = nil
			end
			if t.co ~= nil then
				resume(t.co)
			else
				call(t.fn)
			end
		end
		return first_error
	elseif name == "command" then
		local fn = commands[data.name]
		if fn ~= nil then
			call(fn, data.args, data.words)
		end
		return first_error
	elseif name == "service.call" then
		local fn = services[data.service]
		if fn == nil then
			hostcall("services.reply", data.id, nil, "no_service")
			return nil
		end
		local ok, v = pcall(fn, data.args, { from = data.from, gesture = data.gesture })
		if ok then
			hostcall("services.reply", data.id, v, nil)
		else
			hostcall("services.reply", data.id, nil, tostring(v))
		end
		return nil
	elseif name == "action.completed" or name == "action.failed" then
		local p = promises[data.id]
		if p ~= nil then
			promises[data.id] = nil
			if name == "action.completed" then
				settle(p, true, data.value, call)
			else
				settle(p, false, data.reason, call, data.door, data.creature)
			end
		end
	end
	local list = handlers[name]
	if list ~= nil then
		-- A handler may remove itself or another; the copy keeps the walk stable.
		local copy = table.clone(list)
		for _, fn in ipairs(copy) do
			call(fn, data)
		end
	end
	return first_error
end

return api, dispatch, new_entry
