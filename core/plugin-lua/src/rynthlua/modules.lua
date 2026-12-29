-- `dereth.rynthlua.modules`: what a script's `require` finds: `json`, `storage`, `filesystem`,
-- `enums`, `rynth.ai` and `rynthlua`.

local _, _, _, rynth = ...
local B = require("dereth.rynthlua.base")
local E = require("dereth.rynthlua.enums")
local J = require("dereth.rynthlua.json")
local fail, read, host = B.fail, B.read, B.host
local D_nav = nav

local SAVE_MS = 2000
local MAX_READ = 16 * 1024 * 1024
local RESERVED = {}
for name in string.gmatch("con prn aux nul conin$ conout$", "%S+") do
	RESERVED[name] = true
end
for i = 1, 9 do
	RESERVED["com" .. i], RESERVED["lpt" .. i] = true, true
end

local function named(owner, label)
	return setmetatable(owner, B.meta({
		__tostring = function()
			return label
		end,
	}))
end

local function in_order(names)
	table.sort(names, function(a, b)
		local la, lb = string.lower(a), string.lower(b)
		if la ~= lb then
			return la < lb
		end
		return a < b
	end)
	return names
end

-- A file name of any text.
local function safe_name(text)
	local n = string.gsub(B.trim(text), '[%c"<>|:*?/\\]', "_")
	n = string.gsub(string.sub(string.gsub(n, "[%. ]+$", ""), 1, 80), "[%. ]+$", "")
	if n == "" or string.sub(n, 1, 1) == "." or RESERVED[string.lower(string.match(n, "^[^%.]*"))] then
		n = "_" .. n
	end
	return n
end

return function(ctx)
	local modules = rynth.modules
	local warn = function(text)
		rynth.say(text)
	end

	-- json -------------------------------------------------------------------------------------

	local json = {}
	local function text_of(v, name)
		if type(v) ~= "string" then
			fail("json.%s(text) needs a string, got %s", name, type(v) == "thread" and "coroutine" or type(v))
		end
		return v
	end
	local encode = function(v, pretty)
		return J.encode(v, pretty and true or false, "json.encode")
	end
	local decode = function(text)
		return J.decode(text_of(text, "decode"), "json.decode")
	end
	B.methods(json, {
		encode = encode,
		Encode = encode,
		serialize = encode,
		decode = decode,
		Decode = decode,
		parse = function(text)
			return J.decode(text_of(text, "parse"), "json.parse", J.null)
		end,
		null = function()
			return J.null
		end,
		isnull = function(v)
			return v == nil or J.is_null(v)
		end,
	})
	named(json, "module json")
	ctx.json = json
	modules.json = function()
		return json
	end
	modules.enums = E.module

	-- storage ----------------------------------------------------------------------------------

	local stores = {} -- by file

	-- A file of values by key, each kept as its JSON.
	local function open_store(path)
		local st = stores[path]
		if st ~= nil then
			return st
		end
		st = { path = path, values = {}, changed_at = nil }
		stores[path] = st
		local text = read("files.data", path)
		if text ~= nil then
			local ok, v = pcall(J.decode, text, path, J.null)
			if ok and type(v) == "table" and not J.is_null(v) and (next(v) == nil or type(next(v)) == "string") then
				for k, item in pairs(v) do
					st.values[k] = J.encode(item)
				end
			else
				local name = string.match(path, "[^/]*$")
				pcall(host, "files.save_data", path .. ".unreadable", text)
				warn(string.format(
					"storage: couldn't read %s (%s); starting empty, the old file is kept as %s.unreadable",
					name,
					ok and "the file isn't a JSON object" or B.plain(v),
					name
				))
			end
		end
		return st
	end

	local function save(st)
		if st.changed_at == nil then
			return true
		end
		local names, lines = {}, {}
		for k in pairs(st.values) do
			table.insert(names, k)
		end
		for _, k in ipairs(in_order(names)) do
			table.insert(lines, "  " .. J.encode(k) .. ": " .. st.values[k])
		end
		local text = #lines == 0 and "{}" or "{\n" .. table.concat(lines, ",\n") .. "\n}"
		local ok, err = pcall(host, "files.save_data", st.path, text)
		if ok then
			st.changed_at = nil
			return true
		end
		st.changed_at = rynth.clock()
		if st.told ~= err then
			st.told = err
			warn(string.format("storage: couldn't save %s: %s", string.match(st.path, "[^/]*$"), B.plain(err)))
		end
		return false
	end
	local function changed(st)
		st.changed_at = st.changed_at or rynth.clock()
	end
	table.insert(ctx.polls, function()
		for _, st in pairs(stores) do
			if st.changed_at ~= nil and rynth.clock() - st.changed_at >= SAVE_MS then
				save(st)
			end
		end
	end)
	table.insert(ctx.run.ends, function()
		for _, st in pairs(stores) do
			save(st)
		end
	end)

	local function store_api(which, what)
		local function key_of(v, method)
			if type(v) ~= "string" and type(v) ~= "number" then
				fail("%s.%s(key, ...) needs a key (text), got %s", what, method, type(v))
			end
			local key = tostring(v)
			if key == "" then
				fail("%s.%s: the key can't be empty", what, method)
			elseif #key > 512 then
				fail("%s.%s: keys are at most 512 characters", what, method)
			end
			return key
		end
		local function remove(st, key)
			if st.values[key] == nil then
				return false
			end
			st.values[key] = nil
			changed(st)
			return true
		end
		local t = {}
		B.methods(t, {
			Get = function(key, default)
				key = key_of(key, "Get")
				local text = which().values[key]
				local v = text and J.decode(text, string.format('%s.Get("%s")', what, key))
				if v == nil then
					return default
				end
				return v
			end,
			Set = function(key, value)
				key = key_of(key, "Set")
				local st = which()
				if value == nil then
					remove(st, key)
					return
				end
				local text = J.encode(value, false, string.format('%s.Set("%s")', what, key))
				if st.values[key] ~= text then
					st.values[key] = text
					changed(st)
				end
			end,
			Remove = function(key)
				key = key_of(key, "Remove")
				return remove(which(), key)
			end,
			Has = function(key)
				key = key_of(key, "Has")
				return which().values[key] ~= nil
			end,
			Keys = function()
				local names = {}
				for k in pairs(which().values) do
					table.insert(names, k)
				end
				return in_order(names)
			end,
			Clear = function()
				local st = which()
				if next(st.values) ~= nil then
					st.values = {}
					changed(st)
				end
			end,
			Save = function()
				return save(which())
			end,
		})
		return named(t, what)
	end

	modules.storage = function()
		local storage = store_api(function()
			return open_store("storage.json")
		end, "storage")
		storage.Character = store_api(function()
			local info = read("session.info")
			local name = read("player.get", "name")
			if ctx.player() == 0 or type(name) ~= "string" or name == "" then
				fail("storage.Character needs a logged-in character")
			end
			local world = type(info) == "table" and info.world or ""
			return open_store("characters/" .. safe_name(world .. "_" .. name) .. ".json")
		end, "storage.Character")
		return storage
	end

	-- filesystem -------------------------------------------------------------------------------

	local made = {} -- the empty folders the script asked for

	-- `path` within a folder, its parts joined by `/`; nil and why for one that is not.
	local function resolve(path)
		local rel = string.gsub(B.trim(path), "\\", "/")
		if rel == "" or rel == "." then
			return ""
		end
		if string.sub(rel, 1, 1) == "/" or string.find(rel, ":", 1, true) ~= nil then
			return nil, string.format("'%s': use a path relative to the folder (no drive letters or leading slashes)", path)
		elseif string.find(rel, '[*?"<>|%c]') ~= nil then
			return nil, string.format("'%s': the path has characters a file name can't have", path)
		end
		local parts = {}
		for part in string.gmatch(rel, "[^/]+") do
			local stem = string.lower(string.match(string.gsub(part, "[%. ]+$", ""), "^[^%.]*"))
			if RESERVED[stem] then
				return nil, string.format("'%s': '%s' is a reserved device name", path, part)
			end
			if part == ".." then
				if #parts == 0 then
					return nil, string.format("'%s': outside the script's folder", path)
				end
				table.remove(parts)
			elseif part ~= "." then
				table.insert(parts, part)
			end
		end
		return table.concat(parts, "/")
	end

	local function access(label, writable)
		local function files()
			return read(writable and "files.data_list" or "files.package_list") or {}
		end
		-- The name a file or folder has on the disk, in whatever case it is asked for.
		local function find(path, folder)
			local low = string.lower(path) .. (folder and "/" or "")
			for _, f in ipairs(files()) do
				if folder and string.sub(string.lower(f), 1, #low) == low then
					return string.sub(f, 1, #path)
				elseif not folder and string.lower(f) == low then
					return f
				end
			end
			return folder and made[low] and path or nil
		end
		local function load(path)
			local name = find(path)
			local text = name and host(writable and "files.data" or "files.package", name)
			if text == nil then
				error("no such file", 0)
			elseif #text > MAX_READ then
				error(string.format("the file is over %d MB", MAX_READ / 1048576), 0)
			end
			return (string.gsub(text, "^\239\187\191", ""))
		end
		local function save_text(path, text)
			host("files.save_data", find(path) or path, text)
			return true
		end
		local function under(path, folders)
			local low = path == "" and "" or string.lower(path) .. "/"
			local names, seen = {}, {}
			local function add(f)
				if string.sub(string.lower(f), 1, #low) == low and string.sub(string.lower(f), -4) ~= ".tmp" then
					local rest = string.sub(f, #low + 1)
					local dir = string.match(rest, "^([^/]+)/")
					local name = folders and dir or not folders and dir == nil and rest or nil
					if name and name ~= "" and not seen[string.lower(name)] then
						seen[string.lower(name)] = true
						table.insert(names, (string.gsub(string.sub(f, 1, #low) .. name, "/", "\\")))
					end
				end
			end
			for _, f in ipairs(files()) do
				add(f)
			end
			if folders and writable then
				for _, dir in pairs(made) do
					add(dir .. "/")
				end
			end
			return in_order(names)
		end

		local t = { IsApproved = true, IsReadOnly = not writable }
		local fns = {}
		local function add(name, failed, write, root, body)
			fns[name] = function(path, ...)
				if write and not writable then
					return failed, string.format('%s: the %s is read-only; write to require("filesystem").GetData()', name, label)
				end
				path = B.str(path)
				if not root and B.trim(path) == "" then
					return failed, name .. ": needs a file name"
				end
				local at, why = resolve(path)
				if at == nil then
					return failed, name .. ": " .. why
				end
				local ok, v = pcall(body, at, ...)
				if not ok then
					return failed, name .. ": " .. B.plain(v)
				end
				return v, nil
			end
		end
		add("ReadText", nil, false, false, load)
		add("ReadLines", nil, false, false, function(path)
			local list = {}
			for line in string.gmatch(string.gsub(load(path), "\r\n", "\n") .. "\n", "(.-)\n") do
				table.insert(list, line)
			end
			if list[#list] == "" then
				table.remove(list)
			end
			return list
		end)
		add("WriteText", false, true, false, function(path, text)
			return save_text(path, B.str(text))
		end)
		add("AppendText", false, true, false, function(path, text)
			local ok, old = pcall(load, path)
			return save_text(path, (ok and old or "") .. B.str(text))
		end)
		add("FileExists", false, false, false, function(path)
			return find(path) ~= nil
		end)
		add("DirectoryExists", false, false, true, function(path)
			return path == "" or find(path, true) ~= nil
		end)
		add("CreateDirectory", false, true, true, function(path)
			if path ~= "" then
				made[string.lower(path) .. "/"] = path
			end
			return true
		end)
		add("DeleteFile", false, true, false, function(path)
			local name = find(path)
			if name == nil then
				error("no such file", 0)
			end
			host("files.delete_data", name)
			return true
		end)
		add("GetFiles", nil, false, true, function(path)
			return under(path, false)
		end)
		add("GetDirectories", nil, false, true, function(path)
			return under(path, true)
		end)
		B.methods(t, fns)
		return named(t, string.format("filesystem (%s)", label))
	end

	modules.filesystem = function()
		local data, script
		local fs = {}
		B.methods(fs, {
			GetData = function()
				data = data or access("data folder", true)
				return data
			end,
			GetScript = function()
				if not ctx.run.folder then
					fail("filesystem.GetScript(): only folder scripts (Scripts\\<Name>\\index.lua) have a script folder; use GetData()")
				end
				script = script or access("script folder", false)
				return script
			end,
			GetCustom = function()
				fail("filesystem.GetCustom isn't available in RynthLua; use GetData() (the script's data folder)")
			end,
		})
		return named(fs, "module filesystem")
	end

	-- rynth.ai ---------------------------------------------------------------------------------

	function ctx.setting(name)
		local v = read("automation.option", name)
		if type(v) == "boolean" then
			return v and 1 or 0
		end
		return v
	end
	function ctx.set_setting(name, text)
		local ok, r = pcall(host, "automation.set_option", name, text)
		if not ok then
			rynth.say(name .. ": " .. B.plain(r))
		end
		return ok and type(r) == "table" and r.ok == true
	end

	-- A map coordinate: a number, or text such as "33.5N".
	function ctx.coordinate(v, plus, minus)
		if type(v) == "number" then
			return v
		end
		local t = string.upper(B.trim(B.str(v)))
		local sign, last = 1, string.sub(t, -1)
		if last == minus or last == plus then
			sign = last == minus and -1 or 1
			t = string.sub(t, 1, -2)
		end
		local n = string.match(B.trim(t), "^[-+]?[%d%.]+$") and tonumber(B.trim(t))
		if n == nil then
			fail([[GoTo: can't read coordinate '%s' (use e.g. "33.5N", "44.8W")]], B.str(v))
		end
		return sign * n
	end
	function ctx.go_to(ns, ew)
		local ok, p = pcall(D_nav.path_to, { ns = ns, ew = ew }, { portals = false, recalls = false })
		if not ok then
			rynth.say("GoTo: " .. B.plain(p))
			return false
		end
		p:next(function() end, function(why)
			rynth.say("GoTo: " .. tostring(why))
		end)
		return true
	end
	function ctx.stop_moving()
		if host("automation.running") == "running" then
			ctx.say("/ra stop")
		else
			D_nav.stop()
		end
	end

	local PORTAL, NPC = E.value("ObjectClass", "Portal"), E.value("ObjectClass", "Npc")
	-- The nearest object with `name` in its name, and how far off it is in meters.
	function ctx.nearest(name, portals)
		name = B.trim(name)
		if name == "" then
			return nil
		end
		local me = ctx.position(ctx.player())
		for _, id in ipairs(ctx.find({ name_contains = name, sort = "distance" })) do
			local p = id ~= ctx.player() and ctx.get(id, "container") == nil and ctx.get(id, "wielder") == nil and ctx.position(id)
			local class = p and ctx.class(id)
			if p and me and (not portals or class == PORTAL or class == NPC) then
				return id, math.round(ctx.apart(me, p, false) * 100) / 100
			end
		end
		return nil
	end
	function ctx.path_clear(id)
		return read("nav.sight", id) ~= false
	end

	local setting_names = nil
	local function known_settings()
		if setting_names == nil then
			setting_names = {}
			for name in string.gmatch(require("dereth.rynthlua.settings_data"), "%S+") do
				if ctx.setting(name) ~= nil then
					table.insert(setting_names, name)
				end
			end
		end
		return table.clone(setting_names)
	end

	-- The combat handlers: `rynth.ai`'s `SetAttackHandler` and `SetHealHandler`.
	local MAX_ERRORS, STALL_MS = 3, 1000
	local STALLED = "the handler did not answer within the deadline"
	local LATE = "the handler answered after the deadline (RynthAi had already chosen)"
	local combat = {} -- kind -> { kind, fn, errors, asked, thread, till, next }
	local hooked = false

	-- Hold the kinds that have a handler, and `also`; the host's answer, or nil and why not.
	local function take(also)
		local ok, got = pcall(host, "rynth.combat_take", {
			attack = combat.attack ~= nil or also == "attack",
			heal = combat.heal ~= nil or also == "heal",
		})
		if not ok then
			return nil, B.plain(got)
		end
		return type(got) == "table" and got or {}
	end

	-- The context a handler gets for the request `e` that came at `at`.
	local function context(e, at)
		local function cast(c)
			return {
				seq = c.seq or 0,
				spell = c.spell or 0,
				target = c.target or 0,
				at = c.ago_ms and at - c.ago_ms or 0,
				err = c.err,
			}
		end
		local monsters = {}
		for _, m in ipairs(e.monsters or {}) do
			table.insert(monsters, { id = m.id, distance = math.round((m.distance or 0) * 100) / 100 })
		end
		return {
			seq = e.seq,
			kind = e.kind,
			targetId = e.target or 0,
			targetHealth = e.target_health or -1,
			healthPct = e.health or -1,
			staminaPct = e.stamina or -1,
			manaPct = e.mana or -1,
			healLine = e.heal_line or 0,
			inCombat = e.in_combat == true,
			combatMode = e.combat_mode or 1,
			issuedAt = at,
			deadline = at + (e.left_ms or 0),
			monsters = monsters,
			last = cast(e.last or {}),
			pending = e.pending and cast(e.pending) or nil,
		}
	end

	local FLAGS = { area = true, nojudge = true }
	local WANTED = 'expected "area", "nojudge" or a table { area = true, nojudge = true }'
	local function shown(v)
		local kind = type(v)
		if kind == "string" or kind == "number" or kind == "boolean" then
			return string.format("%s '%s'", kind, tostring(v))
		end
		return kind
	end

	-- What a handler returned as an answer, or what is wrong with it. It runs in the handler's thread.
	local function answer_of(spell, target, flags)
		if not spell then
			return { spell = 0 }
		elseif type(spell) ~= "number" or spell < 0 or spell > 0xFFFFFFFF or spell ~= math.floor(spell) then
			return nil, "returned " .. shown(spell) .. ", expected a spell id (or nil to decline)"
		end
		local a = { spell = spell }
		if target ~= nil and target ~= 0 then
			a.target = B.id(target)
			if a.target == 0 then
				return nil, "returned target " .. shown(target) .. ", expected an object id or object (or nil for the request's target)"
			end
		end
		local function flag(name)
			name = type(name) == "string" and string.lower(B.trim(name))
			return FLAGS[name] and name
		end
		if type(flags) == "string" then
			local name = flag(flags)
			if not name then
				return nil, string.format("returned flag '%s', %s", flags, WANTED)
			end
			a[name] = true
		elseif type(flags) == "table" then
			for key, on in next, flags do
				local name = flag(key)
				if not name then
					return nil, "returned flag " .. shown(key) .. ", expected the keys area and nojudge"
				end
				a[name] = on and true or a[name]
			end
		elseif flags == true then
			a.area = true
		elseif flags then
			return nil, string.format("returned %s flags, %s", type(flags), WANTED)
		end
		return a
	end

	local function reply(h, a)
		a.seq, a.kind = h.asked.seq, h.kind
		pcall(host, "rynth.combat_answer", a)
	end

	-- `h` holds its kind no more, and its running request is nobody's.
	local function drop(h)
		if h.thread ~= nil then
			rynth.abort(h.thread)
			h.thread = nil
		end
		if combat[h.kind] == h then
			combat[h.kind] = nil
		end
	end

	-- A request declined on an error; `printed` when the console has the error already.
	local function refuse(h, why, printed)
		reply(h, { spell = 0 })
		h.errors += 1
		rynth.say(string.format("combat %s handler%s (declined; %d/%d in a row)", h.kind, printed and " failed" or ": " .. why, h.errors, MAX_ERRORS))
		if h.errors < MAX_ERRORS then
			return
		end
		drop(h)
		take()
		local how = (why == STALLED or why == LATE) and "did not answer within the deadline" or "failed"
		local line = string.format(
			"%s: the %s handler %s %d times in a row and was removed; RynthAi chooses the %s spells again.",
			ctx.name, h.kind, how, MAX_ERRORS, h.kind
		)
		rynth.say(line)
		pcall(ctx.show, line)
	end

	local ask

	-- `h`'s request is over; the one that came meanwhile is next.
	local function over(h)
		local later = h.next
		h.next = nil
		if later ~= nil and combat[h.kind] == h then
			ask(h, later[1], later[2])
		end
	end

	-- Ask `h` for its answer to `e`, once its last request is over.
	function ask(h, e, at)
		if h.thread ~= nil then
			h.next = { e, at }
			return
		end
		h.asked, h.till = e, at + (e.left_ms or 0)
		if rynth.clock() > h.till then
			return
		end
		local function done(ok, got)
			h.thread = nil
			if combat[h.kind] ~= h then
				return
			elseif not ok then
				refuse(h, got, true)
			elseif rynth.clock() > h.till then
				refuse(h, LATE)
			elseif got.bad ~= nil then
				refuse(h, got.bad)
			else
				h.errors = 0
				reply(h, got)
			end
			over(h)
		end
		local fn = h.fn
		local ok, t = pcall(rynth.start, function(request)
			local a, bad = answer_of(fn(request))
			return a or { bad = bad }
		end, done, context(e, at))
		if ok then
			h.thread = t
		else
			refuse(h, B.plain(t))
		end
	end

	local function clear_handlers()
		if next(combat) ~= nil then
			for _, kind in ipairs({ "attack", "heal" }) do
				if combat[kind] ~= nil then
					drop(combat[kind])
				end
			end
			take()
		end
	end

	local function hook()
		hooked = true
		B.own("rynth.combat", function(e)
			local h = combat[e.kind]
			if h ~= nil then
				ask(h, e, math.floor(rynth.clock()))
			end
		end)
		table.insert(ctx.polls, function()
			for _, kind in ipairs({ "attack", "heal" }) do
				local h = combat[kind]
				if h ~= nil and h.thread ~= nil and rynth.clock() > h.till + STALL_MS then
					rynth.abort(h.thread)
					h.thread = nil
					refuse(h, STALLED)
					over(h)
				end
			end
		end)
		rynth.keep_alive(function()
			return next(combat) ~= nil
		end)
		table.insert(ctx.run.ends, clear_handlers)
	end

	-- Set (or with nil clear) the script's handler of a kind: true, or false and why not.
	local function set_handler(kind, fn, name)
		if fn ~= nil and type(fn) ~= "function" then
			fail("rynth.ai.%s(fn) needs a function (or nil to clear it)", name)
		end
		local old = combat[kind]
		if fn == nil then
			if old ~= nil then
				drop(old)
				take()
			end
			return true
		end
		if not hooked then
			hook()
		end
		local got, why = take(kind)
		if got == nil then
			return false, why
		elseif not got[kind] then
			local owner = got[kind .. "_owner"]
			return false, owner and string.format("the %s handler is already set by %s", kind, owner) or "RynthAi has no combat hook"
		end
		local h = { kind = kind, fn = fn, errors = 0 }
		combat[kind] = h
		if old ~= nil and old.thread ~= nil then
			-- The request the old handler had not answered is the new one's.
			local e, at = old.asked, old.till - (old.asked.left_ms or 0)
			drop(old)
			ask(h, e, at)
		end
		return true
	end

	modules["rynth.ai"] = function()
		local ai = {}
		local function text(v, what)
			local s = (type(v) == "string" or type(v) == "number") and tostring(v) or ""
			if B.trim(s) == "" then
				fail("rynth.ai.%s needs text", what)
			end
			return s
		end
		local function target(v, what)
			local id = B.id(v)
			if id == 0 and type(v) == "string" then
				id = ctx.nearest(v, false) or 0
			end
			if id == 0 then
				fail("rynth.ai.%s: no object by that id, object or name", what)
			end
			return id
		end
		local function command(v)
			local line = B.trim(B.str(v))
			if line == "" then
				fail("rynth.ai.Command(text) needs a command")
			end
			ctx.say(line)
		end
		B.methods(ai, {
			Evaluate = function(v)
				return ctx.evaluate(text(v, "Evaluate(expression)"))
			end,
			GetSetting = function(v)
				return ctx.setting(text(v, "GetSetting(name)"))
			end,
			SetSetting = function(name, v)
				name = text(name, "SetSetting(name, value)")
				if type(v) == "boolean" then
					v = v and "1" or "0"
				elseif type(v) ~= "number" and type(v) ~= "string" then
					fail('rynth.ai.SetSetting("%s", value): the value must be a number, text or boolean', name)
				end
				return ctx.set_setting(name, tostring(v))
			end,
			SettingNames = known_settings,
			GoTo = function(ns, ew)
				return ctx.go_to(ctx.coordinate(ns, "N", "S"), ctx.coordinate(ew, "E", "W"))
			end,
			Stop = ctx.stop_moving,
			FindNearest = function(name, portals)
				local id, away = ctx.nearest(text(name, "FindNearest(name [, portalsOnly])"), portals)
				if id == nil then
					return nil
				end
				return ctx.wrap(id), away
			end,
			DistanceTo = function(v)
				local a, b = ctx.position(ctx.player()), ctx.position(target(v, "DistanceTo(objectOrId)"))
				return a and b and math.round(ctx.apart(a, b, false) * 100) / 100 or -1
			end,
			IsPathClear = function(v)
				return ctx.path_clear(target(v, "IsPathClear(objectOrIdOrName)"))
			end,
			Command = command,
			SubmitCommand = command,
			SetAttackHandler = function(fn)
				return set_handler("attack", fn, "SetAttackHandler")
			end,
			SetHealHandler = function(fn)
				return set_handler("heal", fn, "SetHealHandler")
			end,
			ClearCombatHandlers = clear_handlers,
		})
		return setmetatable(ai, B.meta({
			__index = function(_, key)
				if key == "Available" or key == "IsLoaded" then
					return true
				elseif key == "MacroRunning" then
					return host("automation.running") == "running"
				elseif key == "CombatHook" then
					local info = read("rynth.combat_info")
					local known = type(info) == "table"
					info = known and info or {}
					return {
						Supported = known,
						AttackOwner = info.attack_owner,
						HealOwner = info.heal_owner,
						Claimed = info.attack_owner ~= nil or info.heal_owner ~= nil,
					}
				end
				return nil
			end,
			__newindex = function(self, key, v)
				if key == "MacroRunning" then
					if (v and true or false) ~= (host("automation.running") == "running") then
						ctx.say(v and "/ra start" or "/ra stop")
					end
				elseif key == "Available" or key == "IsLoaded" or key == "CombatHook" then
					fail("rynth.ai.%s is read-only", key)
				else
					rawset(self, key, v)
				end
			end,
			__tostring = function()
				return "module rynth.ai (RynthAi loaded)"
			end,
		}))
	end

	-- rynthlua ---------------------------------------------------------------------------------

	modules.rynthlua = function()
		return named({
			Name = "RynthLua",
			Version = "2.0.0",
			ScriptName = ctx.name,
			ScriptFolder = ctx.run.folder and "Scripts/" .. ctx.name or nil,
			DataFolder = "Data/" .. ctx.name,
		}, "module rynthlua")
	end
end
