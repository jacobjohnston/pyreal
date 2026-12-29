-- `dereth.rynthlua.character`: `game.Character`, its stats, enchantments, inventory, questions and
-- trade, and its events.

local _, _, _, rynth = ...
local B = require("dereth.rynthlua.base")
local E = require("dereth.rynthlua.enums")
local fail, read = B.fail, B.read
local hear = B.hear
local D_act, D_social = act, social
local unix = os.time

local TRAINING = { untrained = 1, trained = 2, specialized = 3 }
local TRAINING_NAMES = { [0] = "Unusable", "Untrained", "Trained", "Specialized" }
local MODES = { [1] = "NonCombat", [2] = "Melee", [4] = "Missile", [8] = "Magic" }
local VITALS = { { 1, "Health", "health" }, { 3, "Stamina", "stamina" }, { 5, "Mana", "mana" } }

local YES_NO = 7
local MAX_ARM_MS, ARM_MS = 30000, 5000
local SLOW_MS, SETTLE_MS, DEATH_MS = 500, 10000, 30000

return function(ctx)
	local ch = {}
	ctx.character = ch
	ctx.game.Character = ch

	-- The player's fields, each read once a turn.
	local turn = {}
	table.insert(ctx.polls, 1, function()
		turn = {}
	end)
	local function me(field)
		local v = turn[field]
		if v == nil then
			v = read("player.get", field)
			turn[field] = v
		end
		return v
	end

	local function mode_name(mode)
		return MODES[mode] or tostring(mode)
	end
	ctx.mode_name = mode_name
	function ctx.combat_mode()
		return read("player.get", "combat_mode") or 1
	end
	function ctx.busy()
		return read("player.get", "busy") == true
	end

	-- Stats ------------------------------------------------------------------------------------

	local function by_id(field, id)
		for _, s in ipairs(me(field) or {}) do
			if s.id == id then
				return s
			end
		end
		return nil
	end

	local function skill(id)
		local s = by_id("skills", id)
		return s and s.current or 0, s and s.base or 0, s and TRAINING[s.training] or 0
	end
	local function attribute(id)
		local a = by_id("attributes", id)
		return a and a.current or 0, a and a.base or 0
	end
	local function vital(id)
		for _, v in ipairs(VITALS) do
			if v[1] == id then
				local now = read("player.get", v[3])
				local stat = by_id("vital_stats", id)
				return now and now.current or 0, now and now.max or 0, stat and stat.base or 0
			end
		end
		return 0, 0, 0
	end

	-- A live object per id: `fields(id, key)` answers what is not its Id, Type and Name.
	local function objects(kind, label, fields, shown)
		local t, by_name = {}, E.def(kind).by_name
		local meta = B.meta({
			__index = function(self, key)
				return fields(rawget(self, "Id"), key)
			end,
			__tostring = function(self)
				return shown(rawget(self, "Id"), rawget(self, "Name"))
			end,
		})
		for id, name in pairs(E.def(kind).names) do
			t[id] = setmetatable({ Id = id, Type = id, Name = name }, meta)
		end
		local all = table.clone(t)
		return setmetatable(t, B.meta({
			__index = function(_, key)
				if type(key) == "string" then
					return all[by_name[string.lower((string.gsub(key, " ", "")))]]
				end
				return nil
			end,
			__tostring = function()
				return label
			end,
		})), all
	end

	local skills, all_skills = objects("SkillId", "Skills", function(id, key)
		local current, base, training = skill(id)
		if key == "Current" then
			return current
		elseif key == "Base" then
			return base
		elseif key == "Training" then
			return training
		elseif key == "TrainingName" then
			return TRAINING_NAMES[training]
		elseif key == "IsTrained" then
			return training >= 2
		end
		return nil
	end, function(id, name)
		local current, base, training = skill(id)
		return string.format("Skill %s: %d (base %d, %s)", name, current, base, TRAINING_NAMES[training])
	end)
	local attributes, all_attributes = objects("AttributeId", "Attributes", function(id, key)
		local current, base = attribute(id)
		if key == "Current" then
			return current
		elseif key == "Base" then
			return base
		end
		return nil
	end, function(id, name)
		local current, base = attribute(id)
		return string.format("Attribute %s: %d (base %d)", name, current, base)
	end)

	local vitals, all_vitals = {}, {}
	local vital_meta = B.meta({
		__index = function(self, key)
			local current, max, base = vital(rawget(self, "Id"))
			if key == "Current" then
				return current
			elseif key == "Max" then
				return max
			elseif key == "Base" then
				return base
			end
			return nil
		end,
		__tostring = function(self)
			local current, max = vital(rawget(self, "Id"))
			return string.format("%s %d/%d", rawget(self, "Name"), current, max)
		end,
	})
	for _, v in ipairs(VITALS) do
		local o = setmetatable({ Id = v[1], Type = v[1], Name = v[2] }, vital_meta)
		vitals[v[2]], all_vitals[v[1]] = o, o
	end
	setmetatable(vitals, B.meta({
		__index = function(_, key)
			if type(key) == "string" then
				key = E.value("VitalId", key)
			end
			return all_vitals[key]
		end,
		__tostring = function()
			local parts = {}
			for _, v in ipairs(VITALS) do
				local current, max = vital(v[1])
				table.insert(parts, string.format("%s %d/%d", v[2], current, max))
			end
			return "Vitals: " .. table.concat(parts, ", ")
		end,
	}))
	ch.Vitals, ch.Skills, ch.Attributes = vitals, skills, attributes

	local function stat(v, kind, list, name, example)
		local id = nil
		if type(v) == "number" then
			id = math.floor(v)
		elseif type(v) == "string" then
			id = E.value(kind, (string.gsub(v, " ", "")))
		end
		if id == nil or list[id] == nil then
			fail("%s(%s): unknown %s; use a name or number, e.g. %s", name, v == nil and "" or tostring(v), string.lower(name), example)
		end
		return list[id]
	end

	-- Spells and enchantments ------------------------------------------------------------------

	local known, known_at = {}, -math.huge -- the spellbook, sorted

	local function spellbook()
		local now = rynth.clock()
		if now - known_at >= (#known > 0 and 3000 or 1000) then
			known_at = now
			local list, from = {}, 1
			while true do
				local part = read("magic.known", from, 500)
				if type(part) ~= "table" or #part == 0 then
					break
				end
				for _, s in ipairs(part) do
					table.insert(list, type(s) == "table" and s.id or s)
				end
				if #part < 500 then
					break
				end
				from += #part
			end
			if #list > 0 then
				table.sort(list)
				known = list
			end
		end
		return known
	end
	-- Whether the character knows a spell; nil while the book is not known.
	function ctx.knows_spell(id)
		local book = spellbook()
		if #book == 0 then
			return nil
		end
		return table.find(book, id) ~= nil
	end

	local names = {}
	local function spell_name(id)
		if names[id] == nil then
			local s = read("magic.spell", id)
			names[id] = type(s) == "table" and s.name or nil
		end
		return names[id]
	end
	ctx.spell_name = spell_name

	local function spell_arg(v, name)
		if type(v) == "number" and v > 0 then
			return bit32.band(math.floor(v), 0xFFFF)
		end
		fail("%s(spellId) needs a spell id (a number)", name)
		return 0
	end

	local book = {}
	local function known_ids()
		return table.clone(spellbook())
	end
	B.methods(book, {
		IsKnown = function(id)
			return ctx.knows_spell(spell_arg(id, "SpellBook.IsKnown")) == true
		end,
		KnownSpellIds = known_ids,
		Name = function(id)
			return spell_name(spell_arg(id, "SpellBook.Name"))
		end,
	})
	ch.SpellBook = setmetatable(book, B.meta({
		__index = function(_, key)
			if key == "Count" then
				return #spellbook()
			elseif key == "KnownSpellsIds" then
				return B.list(known_ids())
			end
			return nil
		end,
		__tostring = function()
			return string.format("SpellBook (%d spells)", #known)
		end,
	}))

	local durations = {} -- by spell, as the last casts told them

	local function enchantment(e)
		local t = { SpellId = e.spell, Name = e.name or spell_name(e.spell), Permanent = e.remaining == nil }
		if t.Permanent then
			t.Remaining, t.ExpiresAt, t.Duration = math.huge, math.huge, -1
		else
			t.Remaining, t.ExpiresAt, t.Duration = e.remaining, unix() + e.remaining, durations[e.spell]
		end
		return t
	end
	local function enchantments()
		local list = {}
		for _, e in ipairs(read("player.get", "enchantments") or {}) do
			table.insert(list, enchantment(e))
		end
		return B.list(list)
	end

	-- The server's questions -------------------------------------------------------------------

	local armed, last_prompt, prompt_seq = nil, nil, 0
	local QUESTIONS = { yes_no = YES_NO, augmentation = 6, fellowship = 4, allegiance = 1 }

	local function question(e, kind, answer)
		prompt_seq += 1
		local percent = e.chance and math.floor(e.chance * 100 + 0.5) or tonumber(string.match(tostring(e.text or ""), "(%d+)%s*%%?%s*percent") or "") or -1
		local p = { seq = prompt_seq, type = kind, id = e.question or 0, percent = percent, outcome = "Shown", at = rynth.clock() }
		last_prompt = p
		local a = armed
		if a == nil or a.type ~= kind or rynth.clock() > a.till then
			return
		end
		armed = nil
		local yes = a.min <= 0 or percent >= a.min
		local ok = pcall(function()
			answer(e.question, yes):next(function()
				p.outcome = yes and "Accepted" or "Declined"
			end, function()
				p.outcome = "SendFailed"
			end)
		end)
		if not ok then
			p.outcome = "SendFailed"
		end
	end
	hear("craft.confirm", function(e)
		question(e, 5, D_act.confirm)
	end)
	hear("game.confirm", function(e)
		question(e, QUESTIONS[e.type] or YES_NO, D_act.confirm)
	end)
	hear("social.question", function(e)
		question(e, QUESTIONS[e.type] or YES_NO, D_social.answer)
	end)

	-- Inventory --------------------------------------------------------------------------------

	-- How a filter tests: by id, by the object, or not at all.
	local function filter_of(f, name)
		if f == nil then
			return nil
		end
		if type(f) == "string" then
			for _, m in ipairs(E.def("ObjectClass").list) do
				if m[1] == f then
					f = m[2]
					break
				end
			end
		end
		if type(f) == "string" then
			local needle = string.lower(f)
			return function(id)
				return string.find(string.lower(ctx.get(id, "name") or ""), needle, 1, true) ~= nil
			end
		elseif type(f) == "number" then
			return function(id)
				return ctx.class(id) == f
			end
		elseif type(f) == "function" then
			return function(_, o)
				return f(o)
			end
		end
		fail("%s(filter): a filter is a name, an ObjectClass value or a function(wo) that returns true", name)
		return nil
	end

	local function matching(ids, f, name)
		local test, list, seen = filter_of(f, name), {}, {}
		for _, id in ipairs(ids) do
			local o = not seen[id] and ctx.wrap(id) or nil
			seen[id] = true
			if o ~= nil and (test == nil or test(id, o)) then
				table.insert(list, o)
			end
		end
		return list
	end
	local function count(f, name)
		if f == nil then
			fail("%s(nameOrFilter) needs a name, an ObjectClass value or a function(wo)", name)
		end
		local n = 0
		for _, o in ipairs(matching(ctx.inventory(), f, name)) do
			n += ctx.stack(o.Id)
		end
		return n
	end
	local function needs(f, name)
		if f == nil then
			fail("%s(filter) needs a name, an ObjectClass value or a function(wo)", name)
		end
	end

	-- `Inventory`, `Equipment` and `Containers`: a list, which called with a filter answers one.
	local LISTS = {
		Inventory = ctx.inventory,
		Equipment = function()
			return ctx.wielded(ctx.player())
		end,
		Containers = function()
			return ctx.pack_ids(true)
		end,
	}
	local function list(name)
		return B.list(matching(LISTS[name](), nil, name), B.either(ch, function(f)
			return B.list(matching(LISTS[name](), f, name))
		end))
	end

	B.methods(ch, {
		Skill = function(v)
			return stat(v, "SkillId", all_skills, "Skill", '"WarMagic" or SkillId.WarMagic')
		end,
		Attribute = function(v)
			return stat(v, "AttributeId", all_attributes, "Attribute", '"Strength" or AttributeId.Strength')
		end,
		Vital = function(v)
			return stat(v, "VitalId", all_vitals, "Vital", '"Health" or VitalId.Health')
		end,
		Enchantments = enchantments,
		ActiveEnchantments = enchantments,
		AllEnchantments = enchantments,
		HasEnchantment = function(v)
			if type(v) ~= "number" and type(v) ~= "string" then
				fail("HasEnchantment(spellId) needs a spell id (or a spell name)")
			end
			for _, e in ipairs(read("player.get", "enchantments") or {}) do
				if type(v) == "number" and e.spell == bit32.band(math.floor(v), 0xFFFF) then
					return true
				elseif type(v) == "string" and string.lower(e.name or "") == string.lower(v) then
					return true
				end
			end
			return false
		end,
		KnowsSpell = function(id)
			return ctx.knows_spell(spell_arg(id, "KnowsSpell")) == true
		end,
		IsBusy = ctx.busy,
		AnswerNextPrompt = function(kind, timeout, min)
			kind = kind == nil and YES_NO or B.num(kind, -1)
			if kind < 1 or kind > 7 then
				return false
			end
			timeout = timeout == nil and ARM_MS or math.min(MAX_ARM_MS, B.num(timeout, ARM_MS))
			min = min == nil and 0 or math.clamp(B.num(min, 0), 0, 100)
			armed = timeout > 0 and { type = kind, min = min, till = rynth.clock() + timeout } or nil
			return true
		end,
		GetInventory = function(f)
			needs(f, "GetInventory")
			return B.list(matching(ctx.inventory(), f, "GetInventory"))
		end,
		GetFirstInventory = function(f)
			needs(f, "GetFirstInventory")
			return matching(ctx.inventory(), f, "GetFirstInventory")[1]
		end,
		GetInventoryCount = function(f)
			return count(f, "GetInventoryCount")
		end,
		InventoryCount = function(f)
			return count(f, "InventoryCount")
		end,
	})

	-- Properties -------------------------------------------------------------------------------

	local function part(field, key)
		local v = read("player.get", field)
		return type(v) == "table" and v[key] or 0
	end
	local PROPS = {
		Id = ctx.player,
		Name = function()
			return me("name") or ""
		end,
		Weenie = function()
			return ctx.wrap(ctx.player())
		end,
		Level = function()
			return me("level") or 0
		end,
		CombatMode = ctx.combat_mode,
		CombatModeName = function()
			return mode_name(ctx.combat_mode())
		end,
		InPortalSpace = function()
			local info = read("session.info")
			return type(info) == "table" and info.portal_space == true
		end,
		Vitae = function()
			return read("player.get", "vitae") or 1
		end,
		Busy = ctx.busy,
		LastPrompt = function()
			local p = last_prompt
			return p and {
				Seq = p.seq,
				Type = p.type,
				ContextId = p.id,
				Percent = p.percent,
				Outcome = p.outcome,
				AgeMs = math.floor(rynth.clock() - p.at),
			} or nil
		end,
		BurdenUnits = function()
			return part("info", "encumbrance")
		end,
		MaxBurdenUnits = function()
			return part("info", "capacity")
		end,
		Burden = function()
			local units, capacity = part("info", "encumbrance"), part("info", "capacity")
			return capacity > 0 and units * 100 / capacity or 0
		end,
		TotalExperience = function()
			return part("xp", "total")
		end,
		UnassignedExperience = function()
			return part("xp", "unassigned")
		end,
		AvailableLuminance = function()
			return part("luminance", "earned")
		end,
		MaximumLuminance = function()
			return part("luminance", "max")
		end,
	}
	for _, v in ipairs(VITALS) do
		PROPS[v[2]] = function()
			return (vital(v[1]))
		end
		PROPS["Max" .. v[2]] = function()
			return (select(2, vital(v[1])))
		end
	end
	setmetatable(ch, B.meta({
		__index = function(_, key)
			if LISTS[key] ~= nil then
				return list(key)
			end
			local f = PROPS[key]
			if f == nil then
				return nil
			end
			return f()
		end,
		__tostring = function()
			local id = ctx.player()
			if id == 0 then
				return "Character (not logged in)"
			end
			return string.format("Character %s (0x%08X)", me("name") or "", id)
		end,
	}))

	-- Events -----------------------------------------------------------------------------------

	local ev = {}
	for _, name in ipairs({
		"OnVitalChanged", "OnPortalSpaceEntered", "OnPortalSpaceExited", "OnDeath", "OnCombatModeChanged",
		"OnEnchantmentsChanged", "OnLevelChanged", "OnVitaeChanged", "OnTotalExperienceChanged", "OnAvailableLuminanceChanged",
	}) do
		ev[name] = B.event("Character." .. name)
		ch[name] = ev[name]
	end

	hear("session.portal_enter", function()
		B.fire(ev.OnPortalSpaceEntered, {})
	end)
	hear("session.portal_exit", function()
		B.fire(ev.OnPortalSpaceExited, {})
	end)

	local began = rynth.clock() -- when this character's changes began to be told
	local was = {} -- the last value seen of each thing watched
	local mode_from, enchanted, dirty, added, next_slow = nil, nil, false, {}, 0
	local death_at, death_text, death_text_at, death_pending = -math.huge, "", -math.huge, nil

	local function forget()
		began = rynth.clock()
		was, mode_from, enchanted, dirty, added, next_slow, death_pending = {}, nil, nil, false, {}, 0, nil
		durations, known, known_at = {}, {}, -math.huge
	end
	ctx.on_login, ctx.on_logout = forget, function()
		forget()
		if ctx.actions_logout ~= nil then
			ctx.actions_logout()
		end
	end

	local function changed(key, now)
		local old = was[key]
		was[key] = now
		return old ~= nil and now ~= nil and old ~= now, old
	end

	-- Combat mode, told once however it was seen: `v1` hears it too.
	local function combat_mode(now)
		if mode_from == nil then
			mode_from = now
		elseif now ~= mode_from then
			local old = mode_from
			mode_from = now
			B.fire(ev.OnCombatModeChanged, { NewMode = now, OldMode = old, NewModeName = mode_name(now), OldModeName = mode_name(old) })
			rynth.fire_legacy("combatmode", now, old)
		end
	end

	local DEATH = { "you have died", "you died", "you were killed", "you have been killed", "you've been killed", "you are dead" }

	local function die(text)
		death_pending, death_at = nil, rynth.clock()
		B.fire(ev.OnDeath, { Text = text, KillerId = 0 })
	end
	local function death_signal()
		if rynth.clock() - death_at >= DEATH_MS and death_pending == nil then
			death_pending = rynth.clock() + 1000
		end
	end
	hear("character.death", death_signal)

	function ctx.on_line(line, _)
		if #line > 200 or string.find(line, '"', 1, true) ~= nil or not ctx.in_game() then
			return
		end
		line = B.trim(line)
		local low, dead = string.lower(line), false
		for _, p in ipairs(DEATH) do
			dead = dead or string.sub(low, 1, #p) == p
		end
		dead = dead or string.match(low, "killed you[!.]$") ~= nil
			or (string.find(line, "(Killing blow:", 1, true) ~= nil and string.find(line, " You had ", 1, true) ~= nil)
		if dead then
			death_text, death_text_at = line, rynth.clock()
			if rynth.clock() - death_at >= DEATH_MS then
				die(line)
			end
		end
	end

	hear("character.enchantment_added", function(e)
		if e.spell ~= nil then
			if e.remaining ~= nil and e.remaining > 0 then
				durations[e.spell] = e.remaining
			end
			added[e.spell] = true
		end
		dirty = true
	end)
	hear("character.enchantment_removed", function()
		dirty = true
	end)

	local function enchantments_changed()
		local now, list = rynth.clock() / 1000, {}
		for _, e in ipairs(read("player.get", "enchantments") or {}) do
			local till = e.remaining and now + e.remaining or math.huge
			local old = list[e.spell]
			if old == nil or till > old.till then
				list[e.spell] = { till = till, e = e }
			end
		end
		local function tell(kind, spell, x, refreshed)
			local t = {
				Type = kind == "Added" and 0 or 1,
				TypeName = kind,
				SpellId = spell,
				Name = x.e.name or spell_name(spell),
				Refreshed = refreshed,
				LayeredSpellId = { Id = spell },
				Enchantment = enchantment(x.e),
			}
			B.fire(ev.OnEnchantmentsChanged, t)
		end
		if enchanted ~= nil then
			for spell, x in pairs(list) do
				local old = enchanted[spell]
				if old == nil then
					tell("Added", spell, x, false)
				elseif added[spell] or (x.till > old.till + 1 and old.till ~= math.huge) then
					tell("Added", spell, x, true)
				end
			end
			for spell, x in pairs(enchanted) do
				if list[spell] == nil then
					tell("Removed", spell, x, false)
				end
			end
		end
		added, dirty, enchanted = {}, false, list
	end

	local trade_tick

	table.insert(ctx.polls, function()
		if not ctx.in_game() or ctx.player() == 0 then
			return
		end
		local now = rynth.clock()
		if B.heard(ev.OnCombatModeChanged) or ctx.v1.combatmode then
			combat_mode(ctx.combat_mode())
		end
		if B.heard(ev.OnVitalChanged) or B.heard(ev.OnDeath) then
			for _, v in ipairs(VITALS) do
				local value, max = vital(v[1])
				if max > 0 then
					local yes, old = changed(v[2], value)
					if yes then
						B.fire(ev.OnVitalChanged, { Type = v[1], TypeName = v[2], Value = value, OldValue = old })
						if v[1] == 1 and value == 0 and now - began >= SETTLE_MS then
							death_signal()
						end
					end
				end
			end
		end
		if death_pending ~= nil and now >= death_pending then
			die(now - death_text_at < 5000 and death_text or "")
		end
		if not B.heard(ev.OnEnchantmentsChanged) then
			enchanted, added, dirty = nil, {}, false
		elseif enchanted == nil or dirty then
			enchantments_changed()
		end
		trade_tick()
		if now < next_slow then
			return
		end
		next_slow = now + SLOW_MS
		local function watch(e, key, value, fields)
			if not B.heard(e) then
				was[key] = nil
				return
			end
			local yes, old = changed(key, value)
			if yes then
				B.fire(e, fields(value, old))
			end
		end
		watch(ev.OnVitaeChanged, "vitae", read("player.get", "vitae"), function(v, old)
			return { Vitae = v, OldVitae = old }
		end)
		local level = me("level")
		watch(ev.OnLevelChanged, "level", level ~= 0 and level or nil, function(v, old)
			return { Level = v, OldLevel = old }
		end)
		local xp = part("xp", "total")
		watch(ev.OnTotalExperienceChanged, "xp", xp > 0 and xp or nil, function(v, old)
			return { TotalExperience = v, OldTotalExperience = old }
		end)
		watch(ev.OnAvailableLuminanceChanged, "luminance", part("luminance", "earned"), function(v, old)
			return { AvailableLuminance = v, OldAvailableLuminance = old }
		end)
	end)

	-- Trade ------------------------------------------------------------------------------------

	local trade, tev = {}, {}
	ch.Trade = trade
	for _, name in ipairs({
		"OnStarted", "OnObjectAdded", "OnAccepted", "OnDeclined", "OnReset", "OnFailedToAddObject", "OnCompleted", "OnEnded",
		"OnFailed",
	}) do
		tev[name] = B.event("Character.Trade." .. name)
		trade[name] = tev[name]
	end

	local function ids_of(items)
		local out = {}
		for _, it in ipairs(items or {}) do
			table.insert(out, type(it) == "table" and it.id or it)
		end
		return out
	end
	-- The trade that is open: `{ partner, mine, theirs, me, them }`, nil for none.
	local function trade_now()
		local t = read("trade.info")
		if type(t) ~= "table" then
			return nil
		end
		return {
			partner = t.partner or 0,
			mine = ids_of(t.mine),
			theirs = ids_of(t.theirs),
			me = t.accepted == true,
			them = t.partner_accepted == true,
		}
	end
	ctx.trade = trade_now

	local TRADE = {
		IsOpen = function(t)
			return t ~= nil
		end,
		PartnerId = function(t)
			return t and t.partner or 0
		end,
		YouAccepted = function(t)
			return t ~= nil and t.me
		end,
		PartnerAccepted = function(t)
			return t ~= nil and t.them
		end,
		YourItemIds = function(t)
			return B.list(t and t.mine or {})
		end,
		PartnerItemIds = function(t)
			return B.list(t and t.theirs or {})
		end,
	}
	setmetatable(trade, B.meta({
		__index = function(_, key)
			local f = TRADE[key]
			if f == nil then
				return nil
			end
			return f(trade_now())
		end,
		__tostring = function()
			local t = trade_now()
			return t and string.format("Trade with 0x%08X", t.partner) or "Trade (closed)"
		end,
	}))

	-- The trade as the last turn saw it, whether the server said it went through, and whether both
	-- have accepted it.
	local before, done, agreed = nil, false, {}
	-- The server's own words for how a trade went, which its closing does not say.
	hear("chat.line", function(e)
		if before ~= nil and string.find(string.lower(tostring(e.text or "")), "trade complete", 1, true) ~= nil then
			done = true
		end
	end)

	local function completed()
		done, agreed = false, {}
		B.fire(tev.OnCompleted, {
			PartnerId = before.partner,
			YourItemIds = B.list(before.mine),
			PartnerItemIds = B.list(before.theirs),
		})
	end

	local TOLD = {
		opened = function(who, me)
			local now = trade_now()
			before, done, agreed = now, false, {}
			B.fire(tev.OnStarted, { InitiatorId = who, PartnerId = now and now.partner or who ~= me and who or 0 })
		end,
		added = function(who, me, e)
			agreed = {}
			B.fire(tev.OnObjectAdded, { ObjectId = e.item or 0, Side = who == me and 1 or 2 })
		end,
		accepted = function(who, me)
			agreed[who == me and "me" or "them"] = true
			B.fire(tev.OnAccepted, { AcceptorId = who })
		end,
		declined = function(who)
			agreed = {}
			B.fire(tev.OnDeclined, { DeclinerId = who })
		end,
		reset = function(who)
			agreed = {}
			B.fire(tev.OnReset, { ResetterObjectId = who })
		end,
		failed = function(_, _, e)
			B.fire(tev.OnFailedToAddObject, { ObjectId = e.item or 0, Reason = e.reason or 0 })
		end,
		ended = function(_, _, e)
			if before ~= nil and (done or agreed.me and agreed.them) then
				completed()
			end
			before, done, agreed = nil, false, {}
			B.fire(tev.OnEnded, { Reason = e.reason or 0 })
		end,
	}
	B.own("rynth.trade", function(e)
		local f = TOLD[e.what]
		if f ~= nil then
			f(e.who or 0, ctx.player(), e)
		end
	end)

	-- That a trade went through is told by nothing but the server's words.
	function trade_tick()
		if before ~= nil and done then
			completed()
		end
		before = trade_now()
	end
end
