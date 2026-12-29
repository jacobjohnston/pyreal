-- `dereth.rynthlua.imgui`: `require("views")`'s huds and `ImGui`, whose calls draw in the hud whose
-- `OnRender` is running, and answer what the player did since the last time. `draw.lua` draws.

local _, _, _, rynth = ...
local B = require("dereth.rynthlua.base")
local E = require("dereth.rynthlua.enums")
local D = require("dereth.rynthlua.draw")
local fail, host = B.fail, B.host

local MAX_HUDS = 8
local MAX_OPS, MAX_BYTES, MAX_NEST, MAX_TEXT = 1500, 64 * 1024, 32, 4096
local MAX_COMBO, MAX_TITLE, MAX_ERROR = 512, 128, 1024
local STRIKES = 20
local PASS_MS, PASS_GAP = 5000, 15
local MAX_PICTURES = 1024
local NO_WAIT = "sleep/await can't be used in OnRender; use spawn"
local TOO_LONG = "OnRender ran too long; the last good frame stays"

-- `ImGuiWindowFlags`: those a hud keeps, those that say nothing here, and every one's name.
local HONOURED = 1 + 8 + 16 + 128 + 512
local QUIET = 65536 + 131072 + 32
local FLAG_NAMES = string.split(
	"NoTitleBar NoResize NoMove NoScrollbar NoScrollWithMouse NoCollapse AlwaysAutoResize "
		.. "NoBackground NoSavedSettings NoMouseInputs MenuBar HorizontalScrollbar NoFocusOnAppearing "
		.. "NoBringToFrontOnFocus AlwaysVerticalScrollbar AlwaysHorizontalScrollbar NoNavInputs NoNavFocus "
		.. "UnsavedDocument NoDocking",
	" "
)
-- `ImGuiCol`: those a script may change, as the error names them.
local STYLE = {
	{ "Text", 0 },
	{ "TextDisabled", 1 },
	{ "ChildBg", 3 },
	{ "Border", 5 },
	{ "FrameBg", 7 },
	{ "CheckMark", 18 },
	{ "SliderGrab", 19 },
	{ "Button", 21 },
	{ "ButtonHovered", 22 },
	{ "ButtonActive", 23 },
	{ "Header", 24 },
	{ "HeaderHovered", 25 },
	{ "PlotHistogram", 44 },
}

local function describe(v)
	if type(v) == "string" then
		return '"' .. (#v > 40 and string.sub(v, 1, 40) .. "..." or v) .. '"'
	elseif type(v) == "number" then
		return tostring(v)
	end
	return type(v)
end

local function text_of(v)
	return string.sub(B.str(v), 1, MAX_TEXT)
end

local function joined(...)
	local parts = table.pack(...)
	for i = 1, parts.n do
		parts[i] = tostring(parts[i])
	end
	return string.sub(table.concat(parts, "", 1, parts.n), 1, MAX_TEXT)
end

local function whole(v, fallback)
	local n = B.num(v, fallback)
	if n ~= n then
		return fallback
	end
	return (math.modf(math.max(-2147483648, math.min(2147483647, n))))
end

local function flags_of(v)
	local n = B.num(v, 0)
	if n ~= n or math.abs(n) == math.huge then
		return 0
	end
	return math.max(-2147483648, math.min(0xFFFFFFFF, (math.modf(n)))) % 0x100000000
end

local function byte(v)
	if not (v > 0) then
		return 0
	end
	return v >= 1 and 255 or math.floor(v * 255 + 0.5)
end

local function color(v)
	if type(v) == "number" then
		if v ~= v or math.abs(v) == math.huge then
			return 0
		end
		return math.floor(v) % 0x100000000
	end
	local c = type(v) == "table" and E.parts(v, 4)
	if not c then
		fail("a colour is a Vector4 (0..1) or a 0xAABBGGRR number, not %s", type(v))
	end
	return byte(c[1]) + byte(c[2]) * 0x100 + byte(c[3]) * 0x10000 + byte(c[4]) * 0x1000000
end

local function pair(v, fn, what)
	local c = type(v) == "table" and E.parts(v, 2)
	if not c then
		fail("ImGui.%s: %s must be a Vector2 or {x, y}, not %s", fn, what, type(v))
	end
	return c[1], c[2]
end

local function size_of(v, fn, default)
	if v == nil then
		return default or 0, default or 0
	end
	return pair(v, fn, "size")
end

local function finite(v)
	return (v ~= v or math.abs(v) == math.huge) and 0 or v
end

return function(ctx)
	local huds = {} -- in the order they were made
	local drawing = nil -- the hud whose pass is under way
	local listed, listed_key = true, nil

	local function say(text)
		rynth.say(text)
	end

	-- What the host is told of the huds -----------------------------------------------------------

	local function list_huds()
		listed = true
		local all, key = {}, {}
		for _, h in ipairs(huds) do
			local e = {
				id = h.w.id,
				name = h.name,
				title = h.title,
				shown = h.visible,
				bar = h.bar,
				error = h.error,
				frameless = h.w.frameless or nil,
				no_pop_out = h.no_pop_out or nil,
			}
			table.insert(all, e)
			for _, k in ipairs({ "id", "name", "title", "shown", "bar", "error", "frameless", "no_pop_out" }) do
				table.insert(key, tostring(e[k]))
			end
		end
		local now = table.concat(key, "\n")
		if now ~= listed_key then
			listed_key = now
			pcall(host, "rynth.huds", all)
		end
	end

	local function changed()
		listed = false
		D.touch()
	end

	-- Shown and hidden ------------------------------------------------------------------------------

	local function visible(h, on)
		if h.visible == on or h.gone then
			return
		end
		h.visible, h.w.shown = on, on
		if on then
			h.now, h.appearing, h.streak = true, true, 0
			D.raise(h.w)
		else
			D.drop_input(h.w)
		end
		changed()
		B.fire(on and h.on_show or h.on_hide, {})
	end

	-- The player's own choice, which the character's next session starts with.
	rynth.events["rynth.hud"] = function(e)
		for _, h in ipairs(huds) do
			if h.w.id == e.id then
				local on = e.show == true
				visible(h, on)
				list_huds()
				pcall(host, "store.set", "character", "rynth.hud." .. h.name, on)
			end
		end
		return nil
	end
	rynth.events["ui.immediate.input"] = function(e)
		D.input(e)
		return nil
	end
	rynth.events["ui.immediate.screen"] = function(e)
		D.set_screen(e)
		return nil
	end

	local function saved_place(h)
		local ok, text = pcall(host, "store.get", "global", "rynth.place." .. h.name)
		if not ok or type(text) ~= "string" then
			return
		end
		local x, y, w, high, folded = string.match(text, "^(%-?%d+) (%-?%d+) (%d+) (%d+) (%d)$")
		if x ~= nil then
			h.w.x, h.w.y, h.w.w, h.w.h = tonumber(x), tonumber(y), tonumber(w), tonumber(high)
			h.w.folded = folded == "1"
			h.placed = true
		end
	end

	-- A pass of a hud's handlers -----------------------------------------------------------------

	local function run_handlers(event)
		local list = B.handlers(event)
		for _, e in ipairs(table.clone(list)) do
			local over = e.mode == "once"
			if over then
				e.fn()
			else
				local answer = e.fn()
				over = e.mode == "until" and answer
			end
			local i = over and table.find(list, e)
			if i then
				table.remove(list, i)
			end
		end
	end

	local function failed(h, err)
		D.discard()
		if h.gone then
			return
		end
		if #err > MAX_ERROR then
			err = string.sub(err, 1, MAX_ERROR) .. "..."
		end
		if h.error ~= err then
			h.error, h.w.error = err, err
			changed()
		end
		h.streak += 1
		local now = rynth.clock()
		if now - h.told >= 5000 then
			h.told = now
			say(string.format("hud %s: %s", h.name, err))
		end
		if h.streak == STRIKES then
			say(string.format("hud %s stopped drawing after %d errors in a row; hide and show it (or restart the script) to try again", h.name, STRIKES))
			D.drop_input(h.w)
		end
	end

	-- The blocks a pass has open: the window itself, then each child and tree node inside it.
	local function open_block(kind, key)
		local p = drawing.pass
		local above = p.block
		if above ~= nil and p.depth >= MAX_NEST then
			fail("ImGui calls nested deeper than %d", MAX_NEST)
		end
		p.depth += 1
		p.block = { kind = kind, above = above, ids = { key }, base = 1, colors = {} }
	end

	local function restore_colors(b, n)
		for _ = 1, n do
			local c = table.remove(b.colors)
			D.set_color(c[1], c[2])
			drawing.pass.depth -= 1
		end
	end

	-- Leave the block; answers how many of its scopes were still open.
	local function close_block()
		local p = drawing.pass
		local b = p.block
		local left = #b.colors + #b.ids - 1
		restore_colors(b, #b.colors)
		p.depth -= #b.ids
		p.block = b.above
		return left
	end

	local function finished(h)
		local p = h.pass
		local left = 0
		while p.block ~= nil do
			local kind = p.block.kind
			left += close_block()
			if kind == "child" then
				left += 1
				D.end_child()
			elseif kind == "tree" then
				left += 1
				D.tree_pop()
			end
		end
		if left > 0 and not h.told_left then
			h.told_left = true
			say(string.format("hud %s left %d ImGui scope(s) open; they were closed", h.name, left))
		end
		local seen = D.finish()
		h.streak, h.appearing, h.passed = 0, false, true
		if h.error ~= nil then
			h.error, h.w.error = nil, nil
			changed()
		end
		for key, n in pairs(h.w.clicks) do
			if seen[key] == nil or n <= 0 then
				h.w.clicks[key] = nil
			else
				h.now = true
			end
		end
		for key in pairs(h.w.open) do
			if seen[key] == nil then
				h.w.open[key] = nil
			end
		end
		local size, pos = h.size, h.pos
		if size ~= nil then
			h.w.w = size[1] > 0 and size[1] or h.w.w
			h.w.h = size[2] > 0 and size[2] or h.w.h
		end
		if pos ~= nil then
			h.w.x, h.w.y = pos[1], pos[2]
		end
	end

	local function start_pass(h)
		h.now = false
		h.last = rynth.clock()
		local t
		t = rynth.start(function()
			rynth.wait(function()
				return drawing == nil
			end)
			if not h.visible or h.gone then
				return
			end
			drawing, h.began = h, rynth.clock()
			h.size, h.pos = nil, nil
			h.pass = { ops = 0, bytes = 0, depth = 0, seen = {} }
			t.no_wait = NO_WAIT
			open_block("window", "")
			D.begin(h.w)
			run_handlers(h.on_pre)
			run_handlers(h.on_render)
			finished(h)
		end, function(ok, err)
			h.thread = nil
			if drawing == h then
				drawing = nil
				if not ok then
					failed(h, err)
				end
			end
		end)
		t.quiet = true
		h.thread = t
	end

	table.insert(rynth.each_tick, function()
		local now = rynth.clock()
		if drawing ~= nil and (now - drawing.began > PASS_MS or drawing.gone) then
			local h = drawing
			rynth.abort(h.thread)
			h.thread, drawing = nil, nil
			failed(h, TOO_LONG)
		end
		for _, h in ipairs(huds) do
			if h.visible and h.thread == nil and h.streak < STRIKES and not (h.w.folded and not h.w.frameless) then
				if now - h.last >= (h.now and PASS_GAP or 1000 / h.rate) then
					start_pass(h)
				end
			end
		end
		-- The script's own code goes on after this, in a pass or out of it.
		D.on_body(drawing ~= nil)
	end)
	table.insert(rynth.tick_end, function()
		if not listed then
			list_huds()
		end
		D.compose()
	end)
	table.insert(ctx.run.ends, function()
		if #huds > 0 then
			D.clear()
			pcall(host, "rynth.huds", {})
		end
	end)

	-- Huds ---------------------------------------------------------------------------------------

	local views, Huds = {}, {}

	local function dispose(h)
		if h.gone then
			return
		end
		h.gone, h.visible, h.w.shown = true, false, false
		for _, e in ipairs({ h.on_render, h.on_pre, h.on_show, h.on_hide }) do
			table.clear(B.handlers(e))
		end
		table.remove(huds, table.find(huds, h))
		D.close(h.w)
		changed()
	end

	local function window_settings(h, flags)
		h.settings = flags
		local w = h.w
		w.frameless = bit32.btest(flags, 1)
		w.no_bar, w.no_wheel = bit32.btest(flags, 8), bit32.btest(flags, 16)
		w.no_back, w.through = bit32.btest(flags, 128), bit32.btest(flags, 512)
		h.now = true
		changed()
		local ignored = bit32.band(flags, bit32.bnot(HONOURED + QUIET))
		if ignored ~= 0 and not h.told_flags then
			h.told_flags = true
			local names = {}
			for bit = 0, 31 do
				if bit32.extract(ignored, bit) == 1 then
					table.insert(names, FLAG_NAMES[bit + 1] or "bit " .. bit)
				end
			end
			say(string.format(
				"hud %s: WindowSettings %s ignored (script windows honour NoTitleBar, NoScrollbar, NoScrollWithMouse, NoBackground and NoInputs)",
				h.name,
				table.concat(names, ", ")
			))
		end
	end

	local function default_size(h, x, y)
		h.default = { finite(x), finite(y) }
		if not h.placed then
			h.w.w = h.default[1] > 0 and h.default[1] or 320
			h.w.h = h.default[2] > 0 and h.default[2] or 240
			h.now = true
			D.touch()
		end
	end

	local GET = {
		Name = function(h)
			return h.name
		end,
		Title = function(h)
			return h.title
		end,
		Visible = function(h)
			return h.visible
		end,
		ShowInBar = function(h)
			return h.bar
		end,
		NoPopOut = function(h)
			return h.no_pop_out
		end,
		WindowSettings = function(h)
			return h.settings
		end,
		Chrome = function(h)
			return h.w.frameless and "none" or "standard"
		end,
		DefaultSize = function(h)
			return E.vec2(h.default[1], h.default[2])
		end,
		RefreshRate = function(h)
			return h.rate
		end,
		LastError = function(h)
			return h.error
		end,
		IsDisposed = function(h)
			return h.gone
		end,
	}
	local function read_only(name)
		return function()
			fail("hud.%s is read-only", name)
		end
	end
	local SET = {
		Name = read_only("Name"),
		LastError = read_only("LastError"),
		IsDisposed = read_only("IsDisposed"),
		Title = function(h, v)
			h.title = v == nil and h.name or string.sub(B.str(v), 1, MAX_TITLE)
			h.now = true
			changed()
		end,
		Visible = function(h, v)
			visible(h, v ~= nil and v ~= false)
		end,
		ShowInBar = function(h, v)
			h.bar = v ~= nil and v ~= false
			changed()
		end,
		NoPopOut = function(h, v)
			h.no_pop_out = v ~= nil and v ~= false
			changed()
		end,
		WindowSettings = function(h, v)
			local n = v == nil and 0 or type(v) ~= "string" and B.num(v, 0 / 0) or 0 / 0
			if n ~= n or n < 0 or n > 0xFFFFFFFF or n % 1 ~= 0 then
				fail("hud.WindowSettings must be ImGuiWindowFlags (a whole number), not %s", describe(v))
			end
			window_settings(h, n)
		end,
		Chrome = function(h, v)
			local chrome = type(v) == "string" and string.lower(B.trim(v)) or ""
			if chrome ~= "standard" and chrome ~= "none" then
				fail('hud.Chrome must be "standard" or "none", not %s', describe(v))
			end
			h.w.frameless = chrome == "none"
			h.now = true
			changed()
		end,
		DefaultSize = function(h, v)
			local c = v == nil and { 0, 0 } or type(v) == "table" and E.parts(v, 2)
			if not c then
				fail("hud.DefaultSize must be a Vector2 or {x, y}, not %s", describe(v))
			end
			default_size(h, c[1], c[2])
		end,
		RefreshRate = function(h, v)
			local n = v == nil and 20 or B.num(v, 0 / 0)
			if n ~= n then
				fail("hud.RefreshRate must be a number (1 to 60), not %s", describe(v))
			end
			h.rate = math.max(1, math.min(60, math.round(n)))
			h.last = -math.huge
		end,
	}

	local function free_id()
		local taken = {}
		for _, h in ipairs(huds) do
			taken[h.w.id] = true
		end
		local id = 1
		while taken[id] do
			id += 1
		end
		return id
	end

	local function create(name)
		name = B.trim(B.str(name))
		if name == "" then
			fail("CreateHud(name) needs a name")
		end
		for _, h in ipairs(huds) do
			if h.name == name then
				return h.object
			end
		end
		if #huds >= MAX_HUDS then
			fail("a script can have at most %d huds", MAX_HUDS)
		end
		local h = {
			name = name,
			title = string.sub(name, 1, MAX_TITLE),
			visible = false,
			gone = false,
			bar = true,
			no_pop_out = false,
			settings = 0,
			default = { 0, 0 },
			rate = 20,
			streak = 0,
			last = -math.huge,
			told = -math.huge,
		}
		h.w = D.window(free_id(), {
			pass = function()
				h.now = true
			end,
			place = function(w)
				h.placed = true
				local text = string.format("%d %d %d %d %d", math.round(w.x), math.round(w.y), math.round(w.w), math.round(w.h), w.folded and 1 or 0)
				pcall(host, "store.set", "global", "rynth.place." .. h.name, text)
			end,
		})
		local object = {}
		local key = "Hud:" .. name .. ":"
		object.OnRender = B.event(key .. "OnRender")
		object.OnPreRender = B.event(key .. "OnPreRender")
		object.OnShow = B.event(key .. "OnShow")
		object.OnHide = B.event(key .. "OnHide")
		h.on_render, h.on_pre, h.on_show, h.on_hide = object.OnRender, object.OnPreRender, object.OnShow, object.OnHide
		object.Dispose = function()
			dispose(h)
		end
		h.object = setmetatable(object, B.meta({
			__index = function(_, k)
				local f = GET[k]
				return f and f(h)
			end,
			__newindex = function(self, k, v)
				local f = SET[k]
				if f ~= nil then
					f(h, v)
				else
					rawset(self, k, v)
				end
			end,
			__tostring = function()
				return "Hud " .. h.name
			end,
		}))
		table.insert(huds, h)
		saved_place(h)
		local ok, shown = pcall(host, "store.get", "character", "rynth.hud." .. name)
		if ok and shown == true then
			h.visible, h.w.shown, h.now, h.appearing = true, true, true, true
		end
		changed()
		return h.object
	end

	-- Icons --------------------------------------------------------------------------------------

	local pictures = setmetatable({}, { __mode = "k" }) -- what each texture stands for
	local made, made_count = {}, 0
	local function nothing() end
	local picture_meta = B.meta({
		__index = function(self, k)
			local p = pictures[self]
			if k == "Kind" then
				return p.kind
			elseif k == "Id" then
				return p.id
			elseif k == "TexturePtr" then
				return self
			elseif k == "Dispose" or k == "Release" then
				return nothing
			elseif k == "Bitmap" or k == "Texture" then
				fail("texture.%s isn't available in RynthLua (the engine owns the texture); pass the texture to ImGui.Image", k)
			end
			return nil
		end,
		__newindex = function()
			fail("an icon texture is read-only")
		end,
		__tostring = function(self)
			local p = pictures[self]
			return string.format("IconTexture(%s 0x%08X)", p.kind, p.id)
		end,
	})

	local function is_id(v)
		return type(v) == "number" and v >= 0 and v <= 0xFFFFFFFF and v % 1 == 0
	end

	local function picture_maker(fn, kind, what, objects)
		return function(v)
			local id = v
			if objects and type(v) == "table" then
				id = v.Id
			end
			if not is_id(id) then
				fail("views.Huds.%s needs %s (a whole number 0 to 0xFFFFFFFF), not %s", fn, what, describe(v))
			end
			local key = kind .. id
			local t = made[key]
			if t == nil then
				if made_count >= MAX_PICTURES then
					made, made_count = {}, 0
				end
				t = setmetatable({}, picture_meta)
				pictures[t] = { kind = kind, id = id }
				made[key] = t
				made_count += 1
			end
			return t
		end
	end

	local function picture(v, fn)
		if is_id(v) then
			return "icon", v
		end
		local p = type(v) == "table" and pictures[v]
		if not p then
			fail("ImGui.%s: the texture must come from views.Huds.GetIconTexture / GetObjectIconTexture / GetSpellIconTexture, or be an icon id number, not %s", fn, describe(v))
		end
		return p.kind, p.id
	end

	B.methods(Huds, {
		CreateHud = create,
		GetIconTexture = picture_maker("GetIconTexture", "icon", "iconId", false),
		GetObjectIconTexture = picture_maker("GetObjectIconTexture", "object", "an object or object id", true),
		GetSpellIconTexture = picture_maker("GetSpellIconTexture", "spell", "a spell or spell id", true),
		CreateTexture = function()
			fail("views.Huds.CreateTexture(file) isn't supported: RynthLua windows draw AC icons only (GetIconTexture, GetObjectIconTexture, GetSpellIconTexture)")
		end,
	})
	views.Huds = Huds
	views.Available = true
	rynth.modules.views = function()
		return views
	end

	-- ImGui --------------------------------------------------------------------------------------

	local im = {}

	-- The pass of the hud whose code this is, one item further.
	local function recording(fn)
		if drawing == nil or drawing.pass == nil or rynth.current() ~= drawing.thread then
			fail("ImGui.%s: ImGui calls only work inside a hud's OnRender", fn)
		end
		return drawing.pass
	end

	local function op(fn, text)
		local p = recording(fn)
		p.ops += 1
		p.bytes += 16 + #(text or "")
		if p.ops > MAX_OPS then
			fail("hud %s drew more than %d items", drawing.name, MAX_OPS)
		elseif p.bytes > MAX_BYTES then
			fail("hud %s drew more than %d KB", drawing.name, MAX_BYTES / 1024)
		end
		return drawing.w, p
	end

	-- A widget's own key: the open scopes', and its label's part from `###` on.
	local function key_of(p, label)
		local b = p.block
		local at = string.find(label, "###", 1, true)
		local key = b.ids[#b.ids] .. "\1" .. (at and string.sub(label, at) or label)
		if p.seen[key] and not drawing.told_twice then
			drawing.told_twice = true
			say(string.format("two widgets share the ID '%s' in hud %s; add ##something to one label, or use PushID", label, drawing.name))
		end
		p.seen[key] = true
		return key
	end

	local function clicked(w, key)
		local n = w.clicks[key] or 0
		if n > 0 then
			w.clicks[key] = n - 1
			return true
		end
		return false
	end

	-- What the player set a widget to since the last pass, where it is of `kind`.
	local function set_to(w, key, kind)
		local v = w.values[key]
		if type(v) ~= kind then
			return nil
		end
		w.values[key] = nil
		return v
	end

	local function text_call(name, draw)
		return function(...)
			local text = joined(...)
			op(name, text)
			draw(text)
		end
	end

	local function number_call(name, whole_ones, draw)
		return function(label, v, ...)
			label = text_of(label)
			local w, p = op(name, label)
			local given = whole_ones and whole(v, 0) or B.num(v, 0)
			local key = key_of(p, label)
			local new = set_to(w, key, "number")
			if new ~= nil then
				given = new
			end
			-- What is drawn is a number that can be.
			draw(key, label, finite(given), ...)
			return new ~= nil, given
		end
	end

	local function format_of(v, default)
		local s = B.str(v)
		return s == "" and default or s
	end

	local function combo_items(items, count)
		local out = {}
		if type(items) == "table" then
			local n = #items
			if count ~= nil then
				n = math.min(n, math.max(0, whole(count, n)))
			end
			for i = 1, math.min(n, MAX_COMBO) do
				out[i] = text_of(items[i])
			end
		elseif type(items) == "string" then
			local from = 1
			while from <= #items and #out < MAX_COMBO do
				local to = string.find(items, "\0", from, true) or #items + 1
				if to == from then
					break
				end
				table.insert(out, string.sub(items, from, to - 1))
				from = to + 1
			end
		elseif items ~= nil then
			fail('ImGui.Combo: items must be a table of strings or a "\\0"-separated string, not %s', type(items))
		end
		return out
	end

	local function opened(w, key, flags)
		local open = w.open[key]
		if open == nil then
			return bit32.btest(flags, 32)
		end
		return open
	end

	-- Whether a `SetNextWindow` call of this condition says anything now.
	local function fires(h, cond)
		return cond == 0
			or bit32.btest(cond, 1)
			or (bit32.btest(cond, 8) and h.appearing == true)
			or (bit32.btest(cond, 2) and not h.passed)
	end

	local function first_use(cond)
		return bit32.btest(cond, 4) and not bit32.btest(cond, 1)
	end

	local function uv_of(fn, a, b)
		local x0, y0, x1, y1 = 0, 0, 1, 1
		if a ~= nil then
			x0, y0 = pair(a, fn, "uv0")
		end
		if b ~= nil then
			x1, y1 = pair(b, fn, "uv1")
		end
		return { x0, y0, x1, y1 }
	end

	local function tint_of(v, default)
		return v == nil and default or color(v)
	end

	local style = setmetatable({}, B.meta({
		__index = function(_, k)
			if k == "ItemSpacing" then
				return E.vec2(D.SPX, D.SPY)
			elseif k == "FramePadding" then
				return E.vec2(D.FPX, D.FPY)
			end
			fail("ImGui.GetStyle().%s isn't supported by RynthLua windows yet (ItemSpacing and FramePadding are)", tostring(k))
		end,
	}))

	B.methods(im, {
		Text = text_call("Text", D.text),
		TextWrapped = text_call("TextWrapped", D.text_wrapped),
		TextDisabled = text_call("TextDisabled", D.text_disabled),
		BulletText = text_call("BulletText", D.bullet),
		SeparatorText = text_call("SeparatorText", D.separator_text),
		TextColored = function(col, ...)
			local text = joined(...)
			op("TextColored", text)
			D.text(text, color(col))
		end,
		LabelText = function(label, ...)
			local text = joined(...)
			label = text_of(label)
			op("LabelText", label .. text)
			D.label_text(label, text)
		end,

		Separator = function()
			op("Separator")
			D.separator()
		end,
		NewLine = function()
			op("NewLine")
			D.new_line()
		end,
		Spacing = function()
			op("Spacing")
			D.spacing()
		end,
		SameLine = function(offset, spacing)
			op("SameLine")
			D.same_line(finite(B.num(offset, 0)), finite(B.num(spacing, -1)))
		end,
		Dummy = function(v)
			op("Dummy")
			D.dummy(size_of(v, "Dummy"))
		end,
		Indent = function(v)
			op("Indent")
			D.indent(finite(B.num(v, 0)))
		end,
		Unindent = function(v)
			op("Unindent")
			local by = finite(B.num(v, 0))
			D.indent(by == 0 and -21 or -by)
		end,

		Button = function(label, v)
			label = text_of(label)
			local w, p = op("Button", label)
			local x, y = size_of(v, "Button")
			local key = key_of(p, label)
			local hit = clicked(w, key)
			D.button(key, label, x, y, false)
			return hit
		end,
		SmallButton = function(label)
			label = text_of(label)
			local w, p = op("SmallButton", label)
			local key = key_of(p, label)
			local hit = clicked(w, key)
			D.button(key, label, 0, 0, true)
			return hit
		end,
		Checkbox = function(label, v)
			label = text_of(label)
			local w, p = op("Checkbox", label)
			local on = v ~= nil and v ~= false
			local key = key_of(p, label)
			local new = set_to(w, key, "boolean")
			if new ~= nil then
				on = new
			end
			D.checkbox(key, label, on)
			return new ~= nil, on
		end,
		SliderInt = number_call("SliderInt", true, function(key, label, v, low, high, fmt)
			D.slider(key, label, v, whole(low, 0), whole(high, 100), format_of(fmt, "%d"), true)
		end),
		SliderFloat = number_call("SliderFloat", false, function(key, label, v, low, high, fmt)
			D.slider(key, label, v, finite(B.num(low, 0)), finite(B.num(high, 1)), format_of(fmt, "%.3f"), false)
		end),
		InputInt = number_call("InputInt", true, function(key, label, v, step, fast, flags)
			D.input_number(key, label, v, whole(step, 1), whole(fast, 100), "%d", true, flags_of(flags))
		end),
		InputFloat = number_call("InputFloat", false, function(key, label, v, step, fast, fmt, flags)
			D.input_number(key, label, v, finite(B.num(step, 0)), finite(B.num(fast, 0)), format_of(fmt, "%.3f"), false, flags_of(flags))
		end),
		DragInt = number_call("DragInt", true, function(key, label, v, speed, low, high, fmt)
			D.drag(key, label, v, finite(B.num(speed, 1)), whole(low, 0), whole(high, 0), format_of(fmt, "%d"), true)
		end),
		DragFloat = number_call("DragFloat", false, function(key, label, v, speed, low, high, fmt)
			D.drag(key, label, v, finite(B.num(speed, 1)), finite(B.num(low, 0)), finite(B.num(high, 0)), format_of(fmt, "%.3f"), false)
		end),
		InputText = function(label, text, most, flags)
			label, text = text_of(label), text_of(text)
			local w, p = op("InputText", label .. text)
			most = math.max(1, math.min(MAX_TEXT, whole(most, 256)))
			flags = flags_of(flags)
			local key = key_of(p, label)
			local new = set_to(w, key, "table")
			local told = false
			if new ~= nil then
				text = new.text
				told = not bit32.btest(flags, 64) or new.submitted
			end
			D.input_text(key, label, text, most, flags)
			return told, text
		end,
		Combo = function(label, index, items, count)
			label = text_of(label)
			local list = combo_items(items, count)
			local w, p = op("Combo", label)
			for _, it in ipairs(list) do
				p.bytes += #it + 2
			end
			index = whole(index, 0)
			local key = key_of(p, label)
			local new = set_to(w, key, "number")
			if new ~= nil then
				index = new
			end
			D.combo(key, label, index, list)
			return new ~= nil, index
		end,
		Selectable = function(label, selected, _, v)
			label = text_of(label)
			local w, p = op("Selectable", label)
			local x, y = size_of(v, "Selectable")
			local on = selected ~= nil and selected ~= false
			local key = key_of(p, label)
			local hit = clicked(w, key)
			D.selectable(key, label, on, x, y)
			if hit then
				return true, not on
			end
			return false, on
		end,

		Image = function(texture, v, uv0, uv1, tint, border)
			op("Image")
			local kind, id = picture(texture, "Image")
			local x, y = size_of(v, "Image", 32)
			D.image(kind, id, x, y, uv_of("Image", uv0, uv1), tint_of(tint, 0xFFFFFFFF), tint_of(border, 0))
		end,
		ImageButton = function(name, texture, v, uv0, uv1, back, tint)
			name = text_of(name)
			local w, p = op("ImageButton", name)
			local kind, id = picture(texture, "ImageButton")
			local x, y = size_of(v, "ImageButton", 32)
			local uv = uv_of("ImageButton", uv0, uv1)
			local behind, over = tint_of(back, 0), tint_of(tint, 0xFFFFFFFF)
			local key = key_of(p, name)
			local hit = clicked(w, key)
			D.image_button(key, kind, id, x, y, uv, behind, over)
			return hit
		end,
		ProgressBar = function(fraction, v, overlay)
			local text = text_of(overlay)
			op("ProgressBar", text)
			local x, y = -1, 0
			if v ~= nil then
				x, y = pair(v, "ProgressBar", "size")
			end
			D.progress(B.num(fraction, 0), x, y, text)
		end,

		BeginChild = function(name, v, border, window_flags)
			name = text_of(name)
			local _, p = op("BeginChild", name)
			local x, y = size_of(v, "BeginChild")
			local lined = border == true or (type(border) ~= "boolean" and bit32.btest(flags_of(border), 1))
			local key = key_of(p, name)
			open_block("child", key)
			D.begin_child(key, x, y, lined, flags_of(window_flags))
			return true
		end,
		EndChild = function()
			local _, p = op("EndChild")
			local kind = p.block.kind
			if kind == "tree" then
				fail("ImGui.EndChild() inside an open TreeNode; call TreePop() first")
			elseif kind ~= "child" then
				fail("ImGui.EndChild() without a matching BeginChild()")
			end
			close_block()
			D.end_child()
		end,
		CollapsingHeader = function(label, flags)
			label = text_of(label)
			local w, p = op("CollapsingHeader", label)
			if type(flags) == "boolean" then
				fail("ImGui.CollapsingHeader(label, visible) isn't supported yet; use CollapsingHeader(label [, flags])")
			end
			local key = key_of(p, label)
			local open = opened(w, key, flags_of(flags))
			D.header(key, label, open)
			return open
		end,
		TreeNode = function(label, flags)
			label = text_of(label)
			flags = flags_of(flags)
			local w, p = op("TreeNode", label)
			if bit32.btest(flags, 8) then
				fail("ImGui.TreeNode: the NoTreePushOnOpen flag isn't supported yet (TreePop is always needed after an open node)")
			end
			local key = key_of(p, label)
			local open = opened(w, key, flags)
			if open then
				open_block("tree", key)
			end
			D.tree(key, label, open, flags)
			return open
		end,
		TreePop = function()
			local _, p = op("TreePop")
			local kind = p.block.kind
			if kind == "child" then
				fail("ImGui.TreePop() inside an open BeginChild(); call EndChild() first")
			elseif kind ~= "tree" then
				fail("ImGui.TreePop() without an open TreeNode")
			end
			close_block()
			D.tree_pop()
		end,

		PushID = function(v)
			local _, p = op("PushID")
			if type(v) ~= "number" and type(v) ~= "string" then
				fail("ImGui.PushID needs a string or a number, not %s", type(v))
			end
			if p.depth >= MAX_NEST then
				fail("ImGui calls nested deeper than %d", MAX_NEST)
			end
			p.depth += 1
			local ids = p.block.ids
			table.insert(ids, ids[#ids] .. (type(v) == "number" and "\1#" or "\1") .. text_of(v))
		end,
		PopID = function()
			local _, p = op("PopID")
			if #p.block.ids <= 1 then
				fail("ImGui.PopID() without a PushID() in this block")
			end
			table.remove(p.block.ids)
			p.depth -= 1
		end,
		PushStyleColor = function(which, col)
			local _, p = op("PushStyleColor")
			local n = type(which) ~= "string" and B.num(which, -1) or nil
			local id
			for _, s in ipairs(STYLE) do
				if s[2] == n or (type(which) == "string" and string.lower(which) == string.lower(s[1])) then
					id = s[2]
				end
			end
			if id == nil then
				local names = {}
				for i, s in ipairs(STYLE) do
					names[i] = s[1]
				end
				fail("ImGui.PushStyleColor: colour %s isn't supported; use ImGuiCol.%s", tostring(which), table.concat(names, ", "))
			end
			local v = color(col)
			if p.depth >= MAX_NEST then
				fail("ImGui calls nested deeper than %d", MAX_NEST)
			end
			p.depth += 1
			table.insert(p.block.colors, { id, (D.set_color(id, v)) })
		end,
		PopStyleColor = function(n)
			local _, p = op("PopStyleColor")
			n = whole(n, 1)
			if n > #p.block.colors then
				fail("ImGui.PopStyleColor(%d) pops more than were pushed (%d in this block)", n, #p.block.colors)
			end
			restore_colors(p.block, n)
		end,
		SetItemTooltip = function(...)
			local text = joined(...)
			op("SetItemTooltip", text)
			D.tooltip(text)
		end,

		SetNextWindowSize = function(v, cond)
			recording("SetNextWindowSize")
			local x, y = pair(v, "SetNextWindowSize", "size")
			cond = flags_of(cond)
			local h = drawing
			if first_use(cond) then
				if h.default[1] ~= finite(x) or h.default[2] ~= finite(y) then
					default_size(h, x, y)
				end
			elseif fires(h, cond) then
				h.size = { finite(x), finite(y) }
			end
		end,
		SetNextWindowPos = function(v, cond)
			recording("SetNextWindowPos")
			local x, y = pair(v, "SetNextWindowPos", "pos")
			cond = flags_of(cond)
			local h = drawing
			if first_use(cond) then
				if not h.placed and not h.stood then
					h.stood = true
					h.pos = { finite(x), finite(y) }
				end
			elseif fires(h, cond) then
				h.pos = { finite(x), finite(y) }
			end
		end,
		SetNextWindowSizeConstraints = function(low, high)
			recording("SetNextWindowSizeConstraints")
			local x, y = pair(low, "SetNextWindowSizeConstraints", "min")
			pair(high, "SetNextWindowSizeConstraints", "max")
			local s = D.screen
			drawing.w.min_w = math.max(80, math.min(finite(x), s.w))
			drawing.w.min_h = math.max(20, math.min(finite(y), s.h))
		end,
		GetWindowSize = function()
			recording("GetWindowSize")
			local _, _, w, h = D.placed(drawing.w)
			return E.vec2(w, h)
		end,
		GetWindowPos = function()
			recording("GetWindowPos")
			local x, y = D.placed(drawing.w)
			return E.vec2(x, y)
		end,
		GetContentRegionAvail = function()
			recording("GetContentRegionAvail")
			return E.vec2(drawing.w.avail[1], drawing.w.avail[2])
		end,

		GetTextLineHeight = D.line,
		GetTextLineHeightWithSpacing = function()
			return D.line() + D.SPY
		end,
		GetFrameHeight = function()
			return D.line() + 2 * D.FPY
		end,
		GetStyle = function()
			return style
		end,
		CalcTextSize = function(text, hide)
			text = text_of(text)
			if hide ~= nil and hide ~= false then
				text = D.shown_part(text)
			end
			local wide, count = 0, 0
			for _, l in ipairs(string.split(text, "\n")) do
				wide = math.max(wide, D.width(l))
				count += 1
			end
			if count > 1 and string.sub(text, -1) == "\n" then
				count -= 1
			end
			return E.vec2(math.ceil(wide), count * D.line())
		end,
		SetClipboardText = function(v)
			return (pcall(host, "ui.immediate.copy", B.str(v)))
		end,
		-- Only what the player pasted into this script's windows.
		GetClipboardText = function()
			return D.pasted or ""
		end,
	})
	im.ImGui = im
	ctx.imgui = setmetatable(im, B.meta({
		__index = function(_, k)
			fail("ImGui.%s isn't supported by RynthLua windows yet", tostring(k))
		end,
	}))
	rynth.modules.imgui = function()
		return ctx.imgui
	end
end
