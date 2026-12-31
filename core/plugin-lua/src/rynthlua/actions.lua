-- `dereth.rynthlua.actions`: `game.Actions` and `game.ActionQueue`.
--
-- The queue is RynthLua's: one action at a time, the highest priority first and then the oldest;
-- a sleep and a chat line run beside it. Each turn steps the action that runs: it waits until the
-- client is idle, makes RynthLua's own checks, asks the host, and ends with the host's answer. While
-- the client's own automation has the character, an action waits and is asked for again, until its
-- own timeout.

local _, _, _, rynth = ...
local B = require("dereth.rynthlua.base")
local E = require("dereth.rynthlua.enums")
local errors = require("dereth.rynthlua.error_data")
local fail, read = B.fail, B.read
local D = { act = act, items = items, magic = magic, combat = combat, nav = nav, vendor = vendor, trade = trade }

local PRIORITY = {
	Wield = 20000, CastSpell = 13000, Combat = 14000, Navigation = 12000, Vendor = 15500, Trade = 15000, Inventory = 9000,
	Misc = 8000, Immediate = 2147483647,
}
local ASK_AGAIN_MS = 250
-- What the host refuses only for now: someone else has the character.
local GIVE_WAY = {
	automation_running = "Pyreal's automation was working",
	automation_paused = "Pyreal's automation was paused",
	player_moving = "the player was moving",
}
local CASTER, CONTAINER_UST = 0x8000, 40

local NOT_IN_ENGINE = {
	Login = "no host function logs a character in",
	Logout = "no host function logs out",
	SkillAdvance = "no host function trains a skill",
	AttributeAddExperience = "no host function spends experience",
	SkillAddExperience = "no host function spends experience",
	VitalAddExperience = "no host function spends experience",
	AllegianceSwear = "no host functions for the allegiance",
	AllegianceBreak = "no host functions for the allegiance",
	Inscribe = "no host function inscribes an item",
}
for _, k in ipairs({ "Create", "Disband", "Dismiss", "SetLeader", "Quit", "Recruit", "SetOpen" }) do
	NOT_IN_ENGINE["Fellow" .. k] = "no host functions for the fellowship"
end

-- The game's codes: `{ name, error }` by number.
local CODES = {}
for code, name, err in string.gmatch(errors.codes, "(%x+):([%w_]+):(%w+)") do
	CODES[tonumber(code, 16)] = { name, err }
end

local function hex(id)
	return string.format("0x%08X", id)
end

return function(ctx)
	local kinds = {} -- by name: how each action is made and run
	local queue, immediate, running = {}, {}, nil
	local records = setmetatable({}, { __mode = "k" }) -- an action's own, by its table
	local next_id = 1
	local cart = { buy = {}, sell = {} }
	local salvage = {}

	function ctx.clear_carts()
		cart.buy, cart.sell = {}, {}
	end

	-- What the checks ask ----------------------------------------------------------------------

	local get, player = ctx.get, ctx.player

	local function exists(id)
		return id ~= 0 and (get(id, "name") or "") ~= ""
	end
	local function mine(id)
		local me = player()
		if id == 0 or me == 0 then
			return false
		end
		if id == me or get(id, "wielder") == me then
			return true
		end
		local c = get(id, "container")
		return c ~= nil and c ~= 0 and (c == me or get(c, "container") == me)
	end
	local function describe(id)
		local name = get(id, "name") or ""
		return name ~= "" and string.format("%s (%s)", name, hex(id)) or hex(id)
	end
	local function need_object(id)
		if not exists(id) then
			return "InvalidSourceObject", string.format("no object %s (not known to the client)", hex(id))
		end
		return nil
	end
	local function need_mine(id)
		local e, d = need_object(id)
		if e == nil and not mine(id) then
			e, d = "SourceItemNotInInventory", describe(id) .. " isn't in your inventory"
		end
		return e, d
	end
	local function wielded_caster()
		for _, id in ipairs(ctx.wielded(player())) do
			if bit32.btest(get(id, "type") or 0, CASTER) then
				return id
			end
		end
		return nil
	end
	local function ust()
		for _, id in ipairs(ctx.inventory()) do
			if ctx.class(id) == CONTAINER_UST then
				return id
			end
		end
		return nil
	end

	-- An action's life -------------------------------------------------------------------------

	local function show(a)
		local t = a.t
		t.Priority = a.priority
		t.IsStarted = a.phase ~= "queued"
		t.IsRunning = a.phase == "waiting" or a.phase == "sent" or a.phase == "retry"
		t.Success = a.success == true
		t.Error, t.ErrorDetails = a.error or "None", a.details or ""
		t.Result = a.result
		t.CurrentRetryCount = a.retry
		t.StartedAt, t.FinishedAt = a.started, a.finished
		t.IsFinished = a.phase == "finished"
	end

	local function complete(a, success, err, details, result)
		if a.phase == "finished" then
			return
		end
		a.phase, a.success, a.error, a.details, a.result = "finished", success, err, details, result
		a.finished = math.floor(rynth.clock())
		a.started = a.started or a.finished
		if a.line ~= nil then
			ctx.unsay(a.line)
		end
		show(a)
		if a.children ~= nil then
			for _, c in ipairs(a.children) do
				if c.a ~= nil and c.a.owner == a then
					complete(c.a, false, "Cancelled", "RunAllOrdered stopped")
				end
			end
		end
		if a.callback ~= nil and not a.silent then
			rynth.spawn(a.callback, a.t)
		end
	end
	local function done(a, result)
		complete(a, true, "None", "", result)
	end
	local function failed(a, err, details)
		if a.phase ~= "finished" and (err == "TooBusy" or err == "SpellFizzled") and a.retry < a.retries then
			a.retry += 1
			a.phase, a.promise = "retry", nil
			a.at = rynth.clock() + (err == "TooBusy" and 400 * a.retry or 250)
			a.details = details
			show(a)
			return
		end
		complete(a, false, err, details)
	end

	-- Why the host's own answer is no, as RynthLua names it.
	local function refused(reason, what)
		local code = tonumber(string.match(reason, "0[xX](%x+)") or "", 16)
		if code ~= nil then
			local c = CODES[code]
			local said = string.sub(reason, 1, 6) == "failed" and "the server's UseDone" or what or "the server refused it"
			return c and c[2] or "ServerError", c and string.format("%s (0x%04X %s)", said, code, c[1]) or string.format("%s (0x%04X)", said, code)
		end
		if string.sub(reason, 1, 11) == "not_allowed" then
			return "not_allowed", reason
		elseif reason == "busy" then
			return "TooBusy", "the client stayed busy"
		elseif reason == "timeout" then
			return "TimedOut", "no completion signal from the server"
		elseif reason == "target_gone" then
			return "InvalidTargetObject", "the target is gone"
		elseif reason == "vendor changed" then
			return "VendorNotOpen", "the vendor closed"
		elseif string.sub(reason, 1, 7) == "refused" and string.sub(reason, 1, 21) ~= "refused by the client" then
			return "ServerError", "the server said no (" .. (string.match(reason, "%((.*)%)") or reason) .. ")"
		end
		return "PreconditionFailed", reason
	end

	-- Ask the host for what the action does; its answer is looked at from the next turn.
	local function ask(a, now)
		a.asked = now
		local ok, p = pcall(a.kind.ask, a)
		if not ok then
			local why = tostring(p)
			why = string.match(why, "^[^\n]*")
			why = string.gsub(string.gsub(why, "^runtime error: ", ""), "^[%w%._]+:%d+: ", "")
			local held = string.match(why, "automation_running") or string.match(why, "automation_paused") or string.match(why, "player_moving")
			if held ~= nil then
				a.held = held
			else
				failed(a, refused(why))
			end
			return
		end
		if type(p) == "table" then
			a.promise = p
		elseif a.phase == "sent" and a.kind.poll == nil and a.line == nil then
			done(a, true)
		end
	end

	local function step(a, now)
		if a.phase == "finished" then
			return
		end
		if a.phase == "queued" then
			a.phase, a.started, a.attempt = "waiting", math.floor(now), now
			show(a)
		end
		if a.phase == "retry" then
			if now < a.at then
				return
			end
			a.phase, a.attempt = "waiting", now
			show(a)
		end
		local late = a.timeout > 0 and now - a.attempt >= a.timeout
		if a.phase == "waiting" then
			if a.kind.login ~= false and not a.skip and not (ctx.in_game() and player() ~= 0) then
				failed(a, "NotLoggedIn", "not in game")
				return
			end
			if a.kind.idle and not a.skip and (ctx.busy() or ctx.character.InPortalSpace) then
				if late then
					failed(a, "TimedOut", string.format("the client stayed busy for %d ms, the action was never sent", a.timeout))
				end
				return
			end
			if a.kind.check ~= nil and not a.skip then
				local err, details = a.kind.check(a)
				if err ~= nil then
					failed(a, err, details)
					return
				end
			end
			a.phase, a.held = "sent", nil
			show(a)
			ask(a, now)
			return
		end
		-- Sent.
		if a.held ~= nil then
			if late then
				failed(a, "TimedOut", string.format("%s for %d ms, the action was never sent", GIVE_WAY[a.held], a.timeout))
			elseif now - a.asked >= ASK_AGAIN_MS then
				a.held = nil
				ask(a, now)
			end
			return
		end
		local p = a.promise
		if p ~= nil and p.state == "failed" then
			local reason = tostring(p.reason)
			a.promise = nil
			if GIVE_WAY[reason] ~= nil then
				a.held, a.asked = reason, now
				return
			end
			failed(a, refused(reason, a.kind.refusal))
			return
		end
		if p ~= nil and p.state == "completed" then
			a.promise = nil
			if a.kind.result == nil then
				done(a)
				return
			end
			a.answered = true
		end
		if a.kind.poll ~= nil then
			a.kind.poll(a, now)
		elseif a.answered then
			done(a, a.kind.result(a))
		end
		if a.phase == "sent" and late then
			failed(a, "TimedOut", string.format("no completion signal within %d ms", a.timeout))
		end
	end

	-- The kinds --------------------------------------------------------------------------------

	local function wrapped(a)
		return ctx.wrap(a.t.ObjectId)
	end

	local function use(on)
		return {
			idle = true,
			timeout = 10000,
			check = function(a)
				local id, target = a.object, a.target
				local e, d = need_object(id)
				if e ~= nil or target == 0 then
					return e, d
				end
				if target == id then
					return "CantUseOnItself", "can't use an object on itself"
				elseif not exists(target) then
					return "InvalidTargetObject", "no target " .. hex(target)
				end
				return nil
			end,
			ask = function(a)
				if a.target == 0 then
					return D.act.use(a.object)
				end
				return D.act.use_on(a.object, a.target)
			end,
			fields = { "object", on and "target!" or "target?" },
		}
	end
	kinds.ObjectUse, kinds.ObjectUseOn = use(false), use(true)

	kinds.ObjectGive = {
		idle = true,
		priority = PRIORITY.Inventory,
		timeout = 10000,
		check = function(a)
			local e, d = need_mine(a.object)
			if e == nil and (a.target == player() or not exists(a.target)) then
				return "InvalidTargetObject", string.format("no one to give to (%s)", hex(a.target))
			end
			return e, d
		end,
		ask = function(a)
			return D.items.give(a.object, a.target)
		end,
		fields = { "object", "target!" },
	}

	local function merge_stack(a)
		local id = a.object
		if not a.stack or (get(id, "max_stack") or 0) <= 1 then
			return nil
		end
		local wcid = get(id, "wcid")
		for _, c in ipairs(ctx.find({ container = a.target, wcid = wcid })) do
			if c ~= id and ctx.stack(c) < (get(c, "max_stack") or 0) then
				return c
			end
		end
		return nil
	end
	kinds.ObjectMove = {
		idle = true,
		priority = PRIORITY.Inventory,
		check = function(a)
			local e, d = need_object(a.object)
			if e == nil and a.target ~= player() and not exists(a.target) then
				return "TargetItemNotInInventoryOrLandscape", "no container " .. hex(a.target)
			end
			return e, d
		end,
		ask = function(a)
			if get(a.object, "container") == a.target and get(a.object, "wielder") == nil then
				done(a, wrapped(a))
				return nil
			end
			if mine(a.object) and (a.target == player() or mine(a.target)) then
				local into = merge_stack(a)
				if into ~= nil then
					return D.items.merge(a.object, into)
				end
			end
			return D.items.move(a.object, a.target, a.slot > 0 and a.slot or nil)
		end,
		result = function(a)
			return exists(a.object) and wrapped(a) or nil
		end,
	}

	kinds.ObjectSplit = {
		idle = true,
		priority = PRIORITY.Inventory,
		check = function(a)
			local e, d = need_mine(a.object)
			if e ~= nil then
				return e, d
			end
			local n = ctx.stack(a.object)
			if n <= 1 then
				return "CantSplitThisObject", describe(a.object) .. " isn't a stack"
			elseif a.amount >= n then
				return "ObjectSplitAmountTooBig", string.format("can't split %d off a stack of %d", a.amount, n)
			end
			return nil
		end,
		ask = function(a)
			local into = a.target ~= 0 and a.target or get(a.object, "container") or player()
			a.into, a.before = into, {}
			for _, c in ipairs(ctx.find({ container = into })) do
				a.before[c] = true
			end
			return D.items.split(a.object, a.amount, into)
		end,
		result = function() end,
		poll = function(a, now)
			local wcid = get(a.object, "wcid")
			for _, c in ipairs(ctx.find({ container = a.into, wcid = wcid })) do
				if c ~= a.object and not a.before[c] then
					a.t.NewStackObjectId = c
					done(a, ctx.wrap(c))
					return
				end
			end
			if a.answered then
				a.seen = a.seen or now
				if now - a.seen >= 1500 then
					done(a)
				end
			end
		end,
	}

	kinds.ObjectDrop = {
		idle = true,
		priority = PRIORITY.Inventory,
		check = function(a)
			return need_mine(a.object)
		end,
		ask = function(a)
			return D.items.drop(a.object)
		end,
		fields = { "object" },
	}

	kinds.ObjectWield = {
		idle = true,
		priority = PRIORITY.Wield,
		check = function(a)
			local e, d = need_object(a.object)
			if e ~= nil then
				return e, d
			end
			if get(a.object, "wielder") == player() then
				return "ItemAlreadyWielded", describe(a.object) .. " is already wielded"
			end
			local fits = ctx.int(a.object, 9) or 0
			if a.slot ~= 0 and fits ~= 0 and not bit32.btest(fits, a.slot) then
				return "InvalidInventoryLocation", string.format("%s can't go in slot 0x%08X (it fits 0x%08X)", describe(a.object), a.slot, bit32.band(fits, 0xFFFFFFFF))
			end
			return nil
		end,
		ask = function(a)
			-- The left hand is asked for by name; elsewhere an item goes where it goes.
			local offhand = a.slot == 0x200000 and ctx.class(a.object) == 1
			return D.items.wield(a.object, offhand and { offhand = true } or nil)
		end,
		result = wrapped,
	}

	kinds.ObjectSelect = {
		check = function(a)
			return need_object(a.object)
		end,
		ask = function(a)
			return D.act.select(a.object)
		end,
		result = wrapped,
		fields = { "object" },
	}
	kinds.ObjectAppraise = {
		check = function(a)
			return need_object(a.object)
		end,
		ask = function(a)
			return D.act.appraise(a.object)
		end,
		result = wrapped,
		fields = { "object" },
	}

	kinds.CastSpell = {
		idle = true,
		priority = PRIORITY.CastSpell,
		timeout = 15000,
		check = function(a)
			if a.spell <= 0 then
				return "UnknownSpellId", string.format("spell id %d", a.spell)
			elseif ctx.knows_spell(a.spell) == false then
				return "YouDontKnowThatSpell", string.format("spell %d isn't in your spellbook", a.spell)
			elseif ctx.combat_mode() ~= 8 then
				return "InvalidCombatMode", 'not in magic mode (game.Actions.SetCombatMode("Magic") first)'
			elseif a.target ~= 0 and not exists(a.target) then
				return "InvalidTargetObject", "no target " .. hex(a.target)
			end
			return nil
		end,
		ask = function(a)
			return D.magic.cast(a.spell, a.target ~= 0 and a.target or nil)
		end,
	}

	kinds.SetCombatMode = {
		idle = true,
		priority = PRIORITY.Combat,
		ask = function(a)
			if ctx.combat_mode() == a.mode then
				done(a)
				return nil
			end
			return D.combat.set_mode(a.mode == 1 and "peace" or "combat")
		end,
		result = function() end,
		poll = function(a)
			if ctx.combat_mode() == a.mode then
				done(a)
			end
		end,
	}

	kinds.Sleep = {
		immediate = true,
		login = false,
		timeout = 0,
		retries = 0,
		ask = function(a)
			a.till = rynth.clock() + a.t.Milliseconds
			return nil
		end,
		poll = function(a, now)
			if now >= a.till then
				done(a)
			end
		end,
	}

	-- A line waits its turn in the script's own queue of them, and ends once it has been sent.
	local function spoken(a)
		return function(ok, why)
			a.line = nil
			if ok then
				done(a, true)
			else
				failed(a, refused(why))
			end
		end
	end
	kinds.InvokeChat = {
		immediate = true,
		login = false,
		timeout = 0,
		retries = 0,
		ask = function(a)
			a.line = ctx.say(a.t.Text, spoken(a))
			return nil
		end,
	}
	-- By id, so a townsperson hears it too.
	kinds.SendTellById = {
		immediate = true,
		timeout = 0,
		retries = 0,
		check = function(a)
			if not exists(a.object) then
				return "InvalidTargetObject", "no one with id " .. hex(a.object)
			end
			return nil
		end,
		ask = function(a)
			a.line = ctx.tell(a.object, a.t.Message, spoken(a))
			return nil
		end,
	}

	kinds.Blank = {
		login = false,
		ask = function(a)
			done(a)
			return nil
		end,
	}
	kinds.SetAutorun = {
		priority = PRIORITY.Navigation,
		ask = function(a)
			return D.nav.autorun(a.t.Enabled)
		end,
	}
	kinds.CastEquippedWandSpell = {
		idle = true,
		priority = PRIORITY.CastSpell,
		check = function(a)
			a.wand = wielded_caster()
			if a.wand == nil then
				return "InvalidSourceObject", "you aren't wielding a wand, staff or orb"
			elseif a.target ~= 0 and not exists(a.target) then
				return "InvalidTargetObject", "no target " .. hex(a.target)
			end
			return nil
		end,
		ask = function(a)
			local wand = a.wand or wielded_caster()
			if wand == nil then
				failed(a, "InvalidSourceObject", "you aren't wielding a wand, staff or orb")
				return nil
			end
			return D.act.use_on(wand, a.target ~= 0 and a.target or player())
		end,
	}

	kinds.SalvageAdd = {
		idle = true,
		priority = PRIORITY.Inventory,
		check = function(a)
			return need_mine(a.object)
		end,
		ask = function(a)
			if ust() == nil then
				failed(a, "NoUst", "no Ust in your inventory")
				return nil
			end
			if table.find(salvage, a.object) == nil then
				table.insert(salvage, a.object)
			end
			done(a)
			return nil
		end,
		fields = { "object" },
	}
	kinds.Salvage = {
		idle = true,
		priority = PRIORITY.Inventory,
		timeout = 10000,
		retries = 0,
		check = function()
			for i = #salvage, 1, -1 do
				if not exists(salvage[i]) then
					table.remove(salvage, i)
				end
			end
			if #salvage == 0 then
				return "NoActions", "nothing is in the salvage panel (SalvageAdd first)"
			end
			return nil
		end,
		ask = function()
			local ids = salvage
			salvage = {}
			return D.items.salvage(ids, ust())
		end,
	}

	local function vendor_list(change, check)
		return {
			immediate = true,
			priority = PRIORITY.Vendor,
			retries = 0,
			check = function(a)
				if check == nil then
					return nil
				end
				local info = ctx.vendor()
				if info == nil then
					return "VendorNotOpen", "no vendor is open"
				end
				return check(a, info)
			end,
			ask = function(a)
				change(a)
				done(a)
				return nil
			end,
		}
	end
	kinds.VendorAddToBuyList = vendor_list(function(a)
		for _, it in ipairs(cart.buy) do
			if it.id == a.object then
				it.count += a.amount
				return
			end
		end
		table.insert(cart.buy, { id = a.object, count = a.amount })
	end, function(a, info)
		if a.amount < 1 then
			return "InvalidInventoryLocation", "buy at least 1"
		end
		for _, it in ipairs(info.stock or {}) do
			if it.id == a.object then
				if not it.unlimited and it.amount ~= nil and it.amount >= 0 and a.amount > it.amount then
					return "VendorDoesntHaveEnoughOfThisItem", string.format("the vendor has %d, not %d", it.amount, a.amount)
				end
				return nil
			end
		end
		return "VendorDoesntHaveThisItem", "the vendor doesn't sell " .. hex(a.object)
	end)
	kinds.VendorAddToSellList = vendor_list(function(a)
		if table.find(cart.sell, a.object) == nil then
			table.insert(cart.sell, a.object)
		end
	end, function(a)
		if not mine(a.object) then
			return "SourceItemNotInInventory", describe(a.object) .. " isn't in your inventory"
		end
		return nil
	end)
	kinds.VendorAddToSellList.fields = { "object" }
	kinds.VendorClearBuyList = vendor_list(function()
		cart.buy = {}
	end)
	kinds.VendorClearSellList = vendor_list(function()
		cart.sell = {}
	end)

	local function vendor_trade(which)
		return {
			idle = true,
			priority = PRIORITY.Vendor,
			timeout = 12000,
			retries = 0,
			refusal = "the vendor said no",
			check = function()
				if ctx.vendor() == nil then
					return "VendorNotOpen", "no vendor is open"
				elseif #cart[which] == 0 then
					return "NoActions", string.format("the %s list is empty", which)
				end
				return nil
			end,
			ask = function(a)
				a.list = cart[which]
				return D.vendor[which](a.list)
			end,
			result = function(a)
				if cart[which] == a.list then
					cart[which] = {}
				end
				return nil
			end,
		}
	end
	kinds.VendorBuyAll, kinds.VendorSellAll = vendor_trade("buy"), vendor_trade("sell")

	local function trade_kind(send, check)
		return {
			priority = PRIORITY.Trade,
			timeout = 5000,
			retries = 0,
			refusal = "the trade refused the item",
			check = function(a)
				if ctx.trade() == nil then
					return "NoTradePartner", "no trade is open"
				end
				return check and check(a)
			end,
			ask = send,
		}
	end
	kinds.TradeAdd = trade_kind(function(a)
		return D.trade.add(a.object)
	end, function(a)
		if not mine(a.object) then
			return "SourceItemNotInInventory", describe(a.object) .. " isn't in your inventory"
		end
		return nil
	end)
	kinds.TradeAdd.fields = { "object" }
	for name, fn in pairs({ TradeAccept = "accept", TradeDecline = "decline", TradeReset = "reset", TradeEnd = "close" }) do
		kinds[name] = trade_kind(function()
			return D.trade[fn]()
		end)
	end

	for name, why in pairs(NOT_IN_ENGINE) do
		kinds[name] = {
			login = false,
			retries = 0,
			ask = function(a)
				failed(a, "Exception", string.format("%s isn't available in RynthLua yet: it needs engine support (%s)", name, why))
				return nil
			end,
		}
	end

	kinds.RunAllOrdered = {
		login = false,
		timeout = 0,
		retries = 0,
		ask = function()
			return nil
		end,
		poll = function(a, now)
			while a.index <= #a.children do
				local c = a.children[a.index]
				local success, err, details
				if c.a == nil then
					success, err, details = c.t.Success == true, B.str(c.t.Error), "an action in the list had already failed"
				else
					if c.a.phase ~= "finished" then
						if c.a.owner ~= a then
							return
						end
						step(c.a, now)
						if c.a.phase ~= "finished" then
							return
						end
					end
					success, err, details = c.a.success, c.a.error, c.a.details
				end
				if not success then
					failed(a, err, string.format("step %d of %d: %s", a.index, #a.children, details))
					return
				end
				a.index += 1
			end
			local list = {}
			for _, c in ipairs(a.children) do
				table.insert(list, c.t)
			end
			done(a, list)
		end,
	}

	-- Making them ------------------------------------------------------------------------------

	local function options_of(t)
		local o = {}
		local p = t.Priority
		if type(p) == "number" then
			o.priority = math.floor(p)
		elseif type(p) == "string" then
			local v = E.table("ActionType")
			for _, n in ipairs({ "Immediate", "Wield", "RestoreHealth", "RestoreStamina", "RestoreMana", "LoginLogoff", "Vendor", "Trade", "Combat", "CastSpell", "Navigation", "Fellow", "Allegiance", "Inventory", "Misc" }) do
				if string.lower(n) == string.lower(p) then
					o.priority = rawget(v, n)
				end
			end
			if type(o.priority) ~= "number" then
				fail('Priority "%s": use a number or an ActionType name (Wield, CastSpell, Inventory, Misc, ...)', p)
			end
		end
		if type(t.TimeoutMilliseconds) == "number" then
			o.timeout = math.clamp(math.floor(t.TimeoutMilliseconds), 0, 2147483647)
		end
		if type(t.MaxRetryCount) == "number" then
			o.retries = math.clamp(math.floor(t.MaxRetryCount), 0, 1000)
		end
		o.skip = t.SkipChecks and true or false
		if type(t.Name) == "string" and t.Name ~= "" then
			o.name = t.Name
		end
		return o
	end

	-- What an action was called with: a function is its callback, a table that is no object its
	-- options, and the rest its arguments.
	local function split(...)
		local pos, options, callback = { n = 0 }, {}, nil
		for i = 1, select("#", ...) do
			local v = (select(i, ...))
			if type(v) == "function" then
				callback = v
			elseif type(v) == "table" and not B.is_object(v) and B.enum(v) == nil then
				options = options_of(v)
			else
				pos.n += 1
				pos[pos.n] = v
			end
		end
		while pos.n > 0 and pos[pos.n] == nil do
			pos.n -= 1
		end
		return pos, options, callback
	end

	local function object_at(v, kind, what)
		local id = B.id(v)
		if id == 0 then
			fail("%s needs %s (a WorldObject or an id)", kind, what == nil and "an object" or "a " .. what)
		end
		return id
	end

	local action_meta = B.meta({
		__tostring = function(self)
			local a = records[self]
			local state = "running"
			if a.phase == "queued" then
				state = "queued"
			elseif a.phase == "finished" then
				state = a.success and "succeeded" or "failed: " .. tostring(a.error)
			end
			return string.format("Action %s #%d (%s)", a.name, a.id, state)
		end,
	})

	local function finish(name, a, options, callback)
		local kind = kinds[name]
		a.kind, a.phase, a.retry, a.id = kind, "queued", 0, next_id
		next_id += 1
		local category = kind.immediate and PRIORITY.Immediate or kind.priority or PRIORITY.Misc
		a.priority = options.priority or kind.priority or PRIORITY.Misc
		a.timeout = options.timeout or a.timeout or kind.timeout or 5000
		a.retries = options.retries or kind.retries or 3
		a.skip, a.name, a.callback = options.skip == true, options.name or name, callback
		local t = a.t
		t.ActionId, t.ActionType, t.Kind, t.Name, t.ScriptName, t.__rynth_action = a.id, category, name, a.name, ctx.name, true
		t.Options = {
			Priority = a.priority,
			TimeoutMilliseconds = a.timeout,
			MaxRetryCount = a.retries,
			SkipChecks = a.skip,
			Name = a.name,
		}
		if a.object ~= nil then
			t.ObjectId = a.object
		end
		if a.target ~= nil then
			t.TargetId = a.target
		end
		t.Cancel = function()
			complete(a, false, "Cancelled", "cancelled by the script")
		end
		t.Await = function()
			return ctx.await(t)
		end
		records[t] = a
		setmetatable(t, action_meta)
		show(a)
		table.insert(kind.immediate and immediate or queue, a)
		return t
	end

	local MODES = { noncombat = 1, melee = 2, missile = 4, magic = 8 }

	local BUILD = {
		ObjectMove = function(a, pos, kind)
			a.object, a.target = object_at(pos[1], kind), object_at(pos[2], kind, "container")
			a.slot = math.max(0, math.floor(B.num(pos[3], 0)))
			a.stack = pos[4] == nil or pos[4] ~= false
			a.t.Slot, a.t.Stack = a.slot, a.stack
			a.timeout = mine(a.object) and 5000 or 10000
		end,
		ObjectSplit = function(a, pos, kind)
			a.object = object_at(pos[1], kind)
			local amount, slot = pos[2], 0
			a.target = 0
			if pos.n >= 3 then
				a.target, amount, slot = B.id(pos[2]), pos[3], pos[4]
			end
			a.amount = math.floor(B.num(amount, 0))
			if a.amount < 1 then
				fail("ObjectSplit needs the size of the new stack (1 or more)")
			end
			a.t.NewStackSize, a.t.Slot = a.amount, math.max(0, math.floor(B.num(slot, 0)))
		end,
		ObjectWield = function(a, pos, kind)
			a.object, a.target = object_at(pos[1], kind), 0
			a.slot = math.max(0, math.floor(B.num(pos[2], 0)))
			a.t.Slot = a.slot
		end,
		CastSpell = function(a, pos)
			local spell = pos[1]
			if type(spell) ~= "number" and tonumber(type(spell) == "string" and spell or "") == nil then
				fail("CastSpell(spellId [, target]) needs a spell id")
			end
			a.spell, a.target = math.floor(B.num(spell)), B.id(pos[2])
			a.t.SpellId = a.spell
		end,
		SetCombatMode = function(a, pos)
			local v = pos[1]
			local mode = type(v) == "string" and MODES[string.lower(B.trim(v))] or v
			if mode ~= 1 and mode ~= 2 and mode ~= 4 and mode ~= 8 then
				fail("SetCombatMode(mode) needs CombatMode.NonCombat/Melee/Missile/Magic (1, 2, 4, 8) or its name")
			end
			a.mode = mode
			a.t.CombatMode, a.t.CombatModeName = mode, ctx.mode_name(mode)
		end,
		InvokeChat = function(a, pos)
			local text = B.trim(B.str(pos[1]))
			if text == "" then
				fail("InvokeChat(text) needs some text")
			end
			ctx.may_say(text)
			a.t.Text = text
		end,
		Sleep = function(a, pos)
			if type(pos[1]) ~= "number" then
				fail("Sleep(milliseconds) needs a number")
			end
			a.t.Milliseconds = math.clamp(math.floor(pos[1]), 0, 2147483647)
		end,
		SetAutorun = function(a, pos)
			a.t.Enabled = pos[1] and true or false
		end,
		SendTellById = function(a, pos, kind)
			a.object = object_at(pos[1], kind, "player")
			local text = B.trim(B.str(pos[2]))
			if text == "" then
				fail("SendTellById(id, message) needs a message")
			end
			a.t.Message = text
		end,
		CastEquippedWandSpell = function(a, pos)
			a.target = B.id(pos[1])
		end,
		VendorAddToBuyList = function(a, pos, kind)
			a.object = object_at(pos[1], kind)
			a.amount = pos[2] == nil and 1 or math.floor(B.num(pos[2], 1))
			a.t.Amount = a.amount
		end,
	}

	local OBJECT_KINDS = { ObjectUse = true, ObjectUseOn = true, ObjectGive = true, ObjectDrop = true, ObjectSelect = true, ObjectAppraise = true }

	local function build(name, pos)
		local a = { t = {} }
		if BUILD[name] ~= nil then
			BUILD[name](a, pos, name)
			return a
		end
		local fields = kinds[name].fields or {}
		if fields[1] ~= nil then
			a.object = object_at(pos[1], name)
		end
		if fields[2] == "target!" then
			a.target = object_at(pos[2], name, "target")
		elseif fields[2] == "target?" then
			a.target = B.id(pos[2])
		elseif OBJECT_KINDS[name] then
			a.target = 0
		end
		return a
	end

	local function create(name, ...)
		local pos, options, callback = split(...)
		return finish(name, build(name, pos), options, callback)
	end

	local function run_all(list, options, callback)
		if type(list) ~= "table" then
			fail("RunAllOrdered({ action, action, ... } [, options] [, callback]) needs a list of actions")
		end
		local children = {}
		for i = 1, #list do
			local t = list[i]
			if type(t) ~= "table" or rawget(t, "__rynth_action") == nil then
				fail("RunAllOrdered: item %d isn't an action (make them with game.Actions...)", i)
			end
			local a = records[t]
			if a ~= nil and a.phase == "finished" then
				a = nil
			end
			if a ~= nil and a.owner ~= nil then
				fail("RunAllOrdered: item %d is already in another RunAllOrdered", i)
			end
			table.insert(children, { a = a, t = t })
		end
		local a = { t = {}, children = children, index = 1 }
		a.t.Actions = {}
		for i, c in ipairs(children) do
			a.t.Actions[i] = c.t
			if c.a ~= nil and c.a.phase == "queued" then
				c.a.owner = a
				for _, from in ipairs({ queue, immediate }) do
					local at = table.find(from, c.a)
					if at ~= nil then
						table.remove(from, at)
					end
				end
			end
		end
		return finish("RunAllOrdered", a, options, callback)
	end

	local actions = {}
	local fns = {
		RunAllOrdered = function(list, ...)
			local _, options, callback = split(...)
			return run_all(list, options, callback)
		end,
		ObjectApply = function(...)
			return create("ObjectUseOn", ...)
		end,
	}
	for name in pairs(kinds) do
		if fns[name] == nil then
			fns[name] = function(...)
				return create(name, ...)
			end
		end
	end
	B.methods(actions, fns)
	ctx.game.Actions = setmetatable(actions, B.meta({
		__tostring = function()
			return "game.Actions"
		end,
	}))

	-- An object's own.
	for name, kind in pairs({
		Use = "ObjectUse", UseOn = "ObjectUseOn", Give = "ObjectGive", Move = "ObjectMove", Drop = "ObjectDrop",
		Select = "ObjectSelect", Appraise = "ObjectAppraise", Wield = "ObjectWield", AddToSalvage = "SalvageAdd",
		AddToTrade = "TradeAdd", Inscribe = "Inscribe",
	}) do
		ctx.object_methods[name] = function(_, id)
			return function(...)
				return create(kind, id, ...)
			end
		end
	end
	ctx.object_methods.Salvage = function(_, id)
		return function(...)
			local _, options, callback = split(...)
			return run_all({ create("SalvageAdd", id), create("Salvage") }, options, callback)
		end
	end
	ctx.object_methods.Split = function(_, id)
		return function(...)
			local pos, options, callback = split(...)
			local a = build("ObjectSplit", { id, pos[2], pos[1], pos[3], n = 4 })
			return finish("ObjectSplit", a, options, callback)
		end
	end

	-- `await(action)`: until it has finished; answers it.
	function ctx.await(v)
		local a = type(v) == "table" and records[v] or nil
		if a == nil then
			if type(v) == "table" and rawget(v, "__rynth_action") ~= nil then
				return v
			end
			fail("await(action) needs an action (game.Actions...)")
		end
		rynth.wait(function()
			return a.phase == "finished"
		end)
		return v
	end

	-- The queue --------------------------------------------------------------------------------

	local function live(a)
		return a.phase ~= "finished" and a.owner == nil
	end
	local function waiting()
		local list = {}
		for _, a in ipairs(queue) do
			if live(a) then
				table.insert(list, a)
			end
		end
		table.sort(list, function(a, b)
			if a.priority ~= b.priority then
				return a.priority > b.priority
			end
			return a.id < b.id
		end)
		if running ~= nil and live(running) then
			table.insert(list, 1, running)
		end
		return list
	end
	local function beside()
		local list = {}
		for _, a in ipairs(immediate) do
			if live(a) then
				table.insert(list, a)
			end
		end
		return list
	end

	local function clean(list)
		for i = #list, 1, -1 do
			if not live(list[i]) then
				table.remove(list, i)
			end
		end
	end

	table.insert(ctx.polls, function()
		if running == nil and #queue == 0 and #immediate == 0 then
			return
		end
		local now = rynth.clock()
		for _, a in ipairs(beside()) do
			step(a, now)
		end
		clean(immediate)
		if running ~= nil and running.phase == "finished" then
			running = nil
		end
		if running == nil then
			clean(queue)
			local best = waiting()[1]
			if best ~= nil then
				table.remove(queue, table.find(queue, best))
				running = best
			end
		end
		if running ~= nil then
			step(running, now)
			if running.phase == "finished" then
				running = nil
			end
		end
	end)

	rynth.keep_alive(function()
		return #waiting() + #beside() > 0
	end)

	local function cancel_all(why, silent)
		local list = waiting()
		for _, a in ipairs(beside()) do
			table.insert(list, a)
		end
		for _, a in ipairs(list) do
			a.silent = silent
			complete(a, false, "Cancelled", why)
		end
		queue, immediate, running = {}, {}, nil
		return #list
	end
	function ctx.actions_logout()
		cancel_all("logged out")
		salvage = {}
		ctx.clear_carts()
	end
	table.insert(ctx.run.ends, function()
		cancel_all("the script stopped", true)
	end)

	local function tables(list)
		local out = {}
		for _, a in ipairs(list) do
			table.insert(out, a.t)
		end
		return B.list(out)
	end
	local function queued(v)
		local a = type(v) == "table" and records[v] or nil
		return a ~= nil and a.phase ~= "finished" and a or nil
	end
	local q = {}
	B.methods(q, {
		Contains = function(v)
			return queued(v) ~= nil
		end,
		Add = function(v)
			return queued(v) ~= nil
		end,
		Remove = function(v)
			local a = queued(v)
			if a == nil then
				return false
			end
			complete(a, false, "Cancelled", "removed from the queue")
			return true
		end,
		Clear = function()
			return cancel_all("the queue was cleared")
		end,
	})
	ctx.game.ActionQueue = setmetatable(q, B.meta({
		__index = function(_, key)
			if key == "Queue" then
				return tables(waiting())
			elseif key == "ImmediateQueue" then
				return tables(beside())
			elseif key == "Count" then
				return #waiting() + #beside()
			elseif key == "Current" then
				return running and running.t or nil
			elseif key == "IsBusy" then
				return running ~= nil
			end
			return nil
		end,
		__tostring = function()
			local n = #waiting() + #beside()
			if running ~= nil then
				return string.format("ActionQueue (%d action(s), running %s)", n, running.name)
			end
			return string.format("ActionQueue (%d action(s))", n)
		end,
	}))
end
