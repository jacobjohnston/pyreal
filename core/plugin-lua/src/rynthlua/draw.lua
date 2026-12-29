-- `dereth.rynthlua.draw`: a script's windows: where they stand, what the player's hand does to
-- them, and the widgets `imgui.lua` draws in them, over the host's `ui.immediate`.
--
-- A widget is drawn during a pass of the script's `OnRender`, and what the player does to it is
-- found on the last good pass's widgets and answered at the next one, as RynthLua's own do.
-- The host paints each window's title strip and its close button.

local _, _, _, rynth = ...
local B = require("dereth.rynthlua.base")
local paint, host = rynth.paint, B.host

local D = { order = {}, screen = { w = 1280, h = 720, scale = 1 } }

-- Sizes in the window's own pixels.
local STRIP = 22
local PAD, SPX, SPY, FPX, FPY, STEP = 8, 8, 4, 4, 3, 21
local BAR, GRAB = 10, 12
local LINE = paint.scale(1)
local PAGE = 1
local MAX_ICONS = 256
local DOUBLE_MS, TIP_MS = 400, 400
local COMBO_ROWS = 10
D.PAD, D.SPX, D.SPY, D.FPX, D.FPY = PAD, SPX, SPY, FPX, FPY

-- `0xRRGGBB` and an alpha as the painter's `0xAABBGGRR`.
local function rgb(v, a)
	local r, g, b = bit32.extract(v, 16, 8), bit32.extract(v, 8, 8), bit32.extract(v, 0, 8)
	return (a or 255) * 0x1000000 + b * 0x10000 + g * 0x100 + r
end

local BACK, EDGE = rgb(0x21252B, 245), rgb(0x3E4451)
local HOT, HELD, BAD = rgb(0x454C5B), rgb(0x4F5666), rgb(0xE06C75)
-- By `ImGuiCol`, those a script may replace.
local COLORS = {
	[0] = rgb(0xD7DAE0), -- Text
	[1] = rgb(0x7F848E), -- TextDisabled
	[3] = 0, -- ChildBg
	[5] = EDGE, -- Border
	[7] = rgb(0x2F343E), -- FrameBg
	[18] = rgb(0x61AFEF), -- CheckMark
	[19] = rgb(0x528BCC), -- SliderGrab
	[21] = rgb(0x3A404C), -- Button
	[22] = rgb(0x4A5262), -- ButtonHovered
	[23] = rgb(0x5A6478), -- ButtonActive
	[24] = rgb(0x363C48), -- Header
	[25] = rgb(0x434A59), -- HeaderHovered
	[44] = rgb(0x4B7FB5), -- PlotHistogram
}

local P = nil -- the pass being drawn
local dirty = true -- something shown has changed
local focus = nil -- the frame's window that has the player's keys

function D.touch()
	dirty = true
end

local function now()
	return rynth.clock()
end

local function clamp(v, low, high)
	return math.max(low, math.min(high, v))
end

-- A size of a script's: a number that is one, and no wider than any screen.
local function size(v)
	return v ~= v and 0 or clamp(v, -100000, 100000)
end

function D.shown_part(label)
	local at = string.find(label, "##", 1, true)
	return at and string.sub(label, 1, at - 1) or label
end

local width = paint.width
D.width = width

function D.line()
	return LINE
end

-- Pictures of the game's -------------------------------------------------------------------------

local icons, icon_count, next_texture = {}, 0, PAGE

-- The texture of a game icon, nil while there is none to draw.
local function icon(kind, id)
	local key = kind .. ":" .. id
	local e = icons[key]
	if e == nil then
		if icon_count >= MAX_ICONS then
			local oldest
			for k, v in pairs(icons) do
				if oldest == nil or v.used < icons[oldest].used then
					oldest = k
				end
			end
			pcall(host, "ui.immediate.release", icons[oldest].texture)
			icons[oldest] = nil
			icon_count -= 1
		end
		next_texture += 1
		e = { texture = next_texture, again = 0 }
		icons[key] = e
		icon_count += 1
	end
	e.used = now()
	if not e.ready and e.used >= e.again then
		local ok, made = pcall(host, "ui.immediate.icon", e.texture, kind, id)
		e.ready = ok and made == true
		e.again = e.used + (ok and 500 or 60000)
	end
	return e.ready and e.texture or nil
end

-- Windows ----------------------------------------------------------------------------------------

-- A window: `id` is its hud's, `on` what it tells of: `pass(w)` that it wants drawing again soon,
-- `place(w)` that the player moved it.
function D.window(id, on)
	local n = (id - 1) % 8
	local w = {
		id = id,
		on = on,
		x = 60 + n * 28,
		y = 60 + n * 28,
		w = 320,
		h = 240,
		min_w = 80,
		min_h = 60,
		items = {},
		scroll = {},
		tall = {},
		clicks = {},
		values = {},
		open = {},
		avail = { 0, 0 },
	}
	table.insert(D.order, w)
	return w
end

function D.close(w)
	paint.forget(w.id)
	local i = table.find(D.order, w)
	if i ~= nil then
		table.remove(D.order, i)
	end
	dirty = true
end

local function raise(w)
	if D.order[#D.order] ~= w then
		table.remove(D.order, table.find(D.order, w))
		table.insert(D.order, w)
		dirty = true
	end
end
D.raise = raise

-- What the player was doing in a window is over.
function D.drop_input(w)
	w.clicks, w.values = {}, {}
	w.active, w.edit, w.popup, w.hover, w.tip = nil, nil, nil, nil, nil
	dirty = true
end

local function top_of(w)
	return w.frameless and 0 or STRIP
end

local function again(w)
	dirty = true
	w.on.pass(w)
end

-- Where a window is drawn: some of it always within reach.
local function placed(w)
	local s = D.screen
	local wide = clamp(w.w, w.min_w, math.max(w.min_w, s.w))
	local high = clamp(w.h, w.min_h + top_of(w), math.max(w.min_h, s.h))
	local x = clamp(w.x, 40 - wide, math.max(0, s.w - 40))
	local y = clamp(w.y, 0, math.max(0, s.h - STRIP))
	if w.folded and not w.frameless then
		high = STRIP
	end
	return x, y, wide, high
end
D.placed = placed

-- A pass -----------------------------------------------------------------------------------------

local function color(i)
	return P.colors[i] or COLORS[i]
end

local function clip_to(R)
	paint.clip(R.c1, R.c2, R.c3, R.c4)
end

-- The first `bytes` of a text that fit in `wide`.
local function fitting(text, wide)
	if width(text) <= wide then
		return text
	end
	local n = paint.fit(text, math.max(0, wide))
	return string.sub(text, 1, n)
end

local function add_item(kind, key, x, y, wide, high, data)
	local R = P.R
	local it = data or {}
	it.kind, it.key = kind, key
	it.x, it.y, it.w, it.h = x, y, wide, high
	it.c1, it.c2, it.c3, it.c4 = R.c1, R.c2, R.c3, R.c4
	table.insert(P.items, it)
	P.last = it
	return P.w.hover == key and key ~= nil, P.w.active ~= nil and P.w.active.key == key and key ~= nil
end

-- A part that lays out from its own top left: the window's inside, or a child's.
local function region(key, x, y, wide, high, pad, opts)
	local w, above = P.w, P.R
	local inner = high - 2 * pad
	local tall = w.tall[key] or 0
	local bar = not opts.no_bar and tall > inner + 0.5
	local most = math.max(0, tall - inner)
	local at = clamp(w.scroll[key] or 0, 0, most)
	local R = {
		key = key,
		l = x + pad,
		t = y + pad - at,
		r = x + wide - pad - (bar and BAR or 0),
		b = y + high - pad,
		indent = 0,
		lh = 0,
		base = 0,
		above = above,
		box = { x, y, wide, high },
		bar = bar,
		most = most,
		at = at,
		inner = inner,
		c1 = math.max(x, above and above.c1 or x),
		c2 = math.max(y, above and above.c2 or y),
		c3 = math.min(x + wide, above and above.c3 or x + wide),
		c4 = math.min(y + high, above and above.c4 or y + high),
	}
	R.x, R.y, R.px, R.py = R.l, R.t, R.l, R.t
	R.plh, R.pbase, R.mx, R.my = 0, 0, R.l, R.t
	if most > 0 and not opts.no_wheel then
		table.insert(P.rolls, { key = key, x = x, y = y, w = wide, h = high, most = most })
	end
	P.R = R
	clip_to(R)
	return R
end

local function end_region()
	local R = P.R
	local w = P.w
	w.tall[R.key] = R.my - R.t
	P.regions[R.key] = true
	if R.bar then
		local x, y, wide, high = unpack(R.box)
		local long = clamp(high * R.inner / math.max(1, R.inner + R.most), 16, high)
		local top = y + (high - long) * (R.most > 0 and R.at / R.most or 0)
		local hot, held = add_item("roll", "\2" .. R.key, x + wide - BAR, y, BAR, high, {
			roll = R.key,
			most = R.most,
			track = high - long,
			at = R.at,
		})
		paint.rect(x + wide - BAR + 2, top + 1, BAR - 4, long - 2, held and HELD or hot and HOT or EDGE)
	end
	P.R = R.above
	if P.R ~= nil then
		clip_to(P.R)
	end
end

function D.begin(w)
	local _, _, wide, high = placed(w)
	P = {
		w = w,
		wide = wide,
		high = high,
		items = {},
		rolls = {},
		regions = {},
		colors = {},
	}
	paint.begin()
	paint.on_body(true)
	local top = top_of(w)
	local R = region("", 0, top, wide, high - top, PAD, w)
	P.avail = { R.r - R.l, R.b - (top + PAD) }
	w.pass = P
end

-- The script's code goes on, or something else does.
function D.on_body(on)
	paint.on_body(on and P ~= nil)
end

function D.finish()
	local w = P.w
	while P.R ~= nil do
		end_region()
	end
	paint.on_body(false)
	paint.keep(w.id)
	w.items, w.rolls, w.avail = P.items, P.rolls, P.avail
	w.drawn = true
	local seen = {}
	for _, it in ipairs(P.items) do
		if it.key ~= nil then
			seen[it.key] = it
		end
	end
	for _, held in ipairs({ "active", "edit", "popup" }) do
		local v = w[held]
		if v ~= nil and v.key ~= nil and seen[v.key] == nil then
			w[held] = nil
		end
	end
	if w.popup ~= nil then
		w.popup.item = seen[w.popup.key]
	end
	if w.edit ~= nil then
		w.edit.it = seen[w.edit.key]
	end
	for key in pairs(w.tall) do
		if not P.regions[key] then
			w.tall[key], w.scroll[key] = nil, nil
		end
	end
	P, w.pass = nil, nil
	w.values = {}
	dirty = true
	return seen
end

function D.discard()
	if P ~= nil then
		P.w.pass = nil
	end
	paint.on_body(false)
	paint.keep(nil)
	P = nil
	dirty = true
end

-- Layout -----------------------------------------------------------------------------------------

-- Room for a widget at the cursor; `base` is how far below its top its text is.
local function place(wide, high, base)
	local R = P.R
	local down = 0
	if base ~= nil then
		down = math.max(0, R.base - base)
		R.base = math.max(R.base, base)
	end
	local x, y = R.x, R.y + down
	R.lh = math.max(R.lh, high + down)
	R.px, R.py, R.plh, R.pbase = x + wide, R.y, R.lh, R.base
	R.mx, R.my = math.max(R.mx, x + wide), math.max(R.my, R.y + R.lh)
	R.x, R.y = R.l + R.indent, R.y + R.lh + SPY
	R.lh, R.base = 0, 0
	P.last = { x = x, y = y, w = wide, h = high, c1 = R.c1, c2 = R.c2, c3 = R.c3, c4 = R.c4 }
	return x, y
end

function D.same_line(offset, spacing)
	local R = P.R
	if offset ~= 0 then
		R.x = R.box[1] + size(offset) + math.max(0, size(spacing))
	else
		R.x = R.px + (spacing < 0 and SPX or size(spacing))
	end
	R.y, R.lh, R.base = R.py, R.plh, R.pbase
end

function D.new_line()
	place(0, P.R.lh > 0 and 0 or LINE)
end

function D.spacing()
	place(0, 0)
end

function D.dummy(w, h)
	place(math.max(0, size(w)), math.max(0, size(h)))
end

function D.indent(by)
	local R = P.R
	R.indent = clamp(R.indent + (by == 0 and STEP or size(by)), -10000, 10000)
	R.x = R.l + R.indent
end

function D.separator()
	local R = P.R
	local x, y = place(math.max(0, R.r - R.x), 1)
	paint.rect(x, y, R.r - x, 1, color(5))
end

function D.region_left()
	return P.R.r - P.R.x, P.R.b - P.R.y
end

-- A size as ImGui reads one: 0 is the widget's own, below 0 is up to so far from the edge.
local function sized(v, own, room)
	v = size(v)
	if v == 0 then
		return own
	elseif v < 0 then
		return math.max(4, room + v)
	end
	return v
end

local function field_width()
	local R = P.R
	return math.max(40, math.floor((R.box[3] - (R.bar and BAR or 0)) * 0.65))
end

-- Text -------------------------------------------------------------------------------------------

local function lines_of(text)
	if string.find(text, "\n", 1, true) == nil then
		return { text }
	end
	return string.split((string.gsub(text, "\r", "")), "\n")
end

local function wrapped(text, wide)
	wide = math.max(20, wide)
	local out = {}
	for _, line in ipairs(lines_of(text)) do
		while width(line) > wide do
			local n = math.max(1, (paint.fit(line, wide)))
			local cut = n
			-- At a space where there is one, else in the middle of the word.
			if string.sub(line, n + 1, n + 1) ~= " " then
				while cut > 0 and string.sub(line, cut, cut) ~= " " do
					cut -= 1
				end
				if cut == 0 then
					cut = n
				end
			end
			table.insert(out, (string.gsub(string.sub(line, 1, cut), " +$", "")))
			line = string.gsub(string.sub(line, cut + 1), "^ +", "")
			if #out > 500 then
				return out
			end
		end
		table.insert(out, line)
	end
	return out
end

local function lines(all, col, x_off)
	local wide = 0
	for _, l in ipairs(all) do
		wide = math.max(wide, width(l))
	end
	local x, y = place(wide + x_off, #all * LINE, 0)
	for i, l in ipairs(all) do
		paint.text(x + x_off, y + (i - 1) * LINE, l, col)
	end
	return x, y
end

function D.text(text, col)
	lines(lines_of(text), col or color(0), 0)
end

function D.text_disabled(text)
	lines(lines_of(text), color(1), 0)
end

function D.text_wrapped(text)
	lines(wrapped(text, P.R.r - P.R.x), color(0), 0)
end

function D.bullet(text)
	local off = LINE + 2
	local x, y = lines(lines_of(text), color(0), off)
	paint.rect(x + LINE / 2 - 2, y + LINE / 2 - 2, 4, 4, color(0))
end

function D.separator_text(text)
	local R = P.R
	local room = math.max(0, R.r - R.x)
	local x, y = place(room, LINE + 2 * FPY, FPY)
	local mid = y + FPY + LINE / 2
	if text == "" then
		paint.rect(x, mid, room, 1, color(5))
		return
	end
	local wide = width(text)
	paint.rect(x, mid, 16, 1, color(5))
	paint.text(x + 16 + SPX, y + FPY, text, color(0))
	local from = x + 16 + 2 * SPX + wide
	paint.rect(from, mid, math.max(0, x + room - from), 1, color(5))
end

-- A label after a field that is `wide`.
local function label_after(x, y, wide, label)
	if label ~= "" then
		paint.text(x + wide + FPX, y + FPY, label, color(0))
	end
end

local function field(label, high)
	local wide = field_width()
	label = D.shown_part(label)
	local all = wide + (label ~= "" and FPX + width(label) or 0)
	local x, y = place(all, high or LINE + 2 * FPY, FPY)
	label_after(x, y, wide, label)
	return x, y, wide
end

function D.label_text(label, text)
	local x, y, wide = field(label)
	paint.text(x + FPX, y + FPY, fitting(text, wide - 2 * FPX), color(0))
end

-- Buttons ----------------------------------------------------------------------------------------

local function face(hot, held)
	return color(held and 23 or hot and 22 or 21)
end

function D.button(key, label, w, h, small)
	label = D.shown_part(label)
	local fpy = small and 0 or FPY
	local room, down = D.region_left()
	local wide = sized(w, width(label) + 2 * FPX, room)
	local high = sized(h, LINE + 2 * fpy, down)
	local x, y = place(wide, high, fpy)
	local hot, held = add_item("button", key, x, y, wide, high)
	paint.rect(x, y, wide, high, face(hot, held))
	local text = fitting(label, wide)
	paint.text(x + math.max(0, (wide - width(text)) / 2), y + (high - LINE) / 2, text, color(0))
end

function D.checkbox(key, label, on)
	label = D.shown_part(label)
	local box = LINE + 2 * FPY
	local x, y = place(box + (label ~= "" and FPX + width(label) or 0), box, FPY)
	local hot, held = add_item("check", key, x, y, P.last.w, box, { value = on })
	paint.rect(x, y, box, box, held and HELD or hot and HOT or color(7))
	paint.border(x, y, box, box, color(5))
	if on then
		local s = box / 20
		local c = color(18)
		paint.poly({ x + 4 * s, y + 10 * s, x + 6 * s, y + 8 * s, x + 9 * s, y + 11 * s, x + 9 * s, y + 15 * s }, c)
		paint.poly({ x + 9 * s, y + 11 * s, x + 15 * s, y + 5 * s, x + 17 * s, y + 7 * s, x + 9 * s, y + 15 * s }, c)
	end
	if label ~= "" then
		paint.text(x + box + FPX, y + FPY, label, color(0))
	end
end

function D.selectable(key, label, on, w, h)
	label = D.shown_part(label)
	local room, down = D.region_left()
	local wide = sized(w, math.max(width(label), room), room)
	local high = sized(h, LINE, down)
	local x, y = place(wide, high, 0)
	local hot, held = add_item("button", key, x, y - SPY / 2, wide, high + SPY)
	if hot or held or on then
		paint.rect(x, y - SPY / 2, wide, high + SPY, color((hot or held) and 25 or 24))
	end
	paint.text(x, y, fitting(label, wide), color(0))
end

-- The arrow of what opens and shuts.
local function arrow(x, y, open)
	local s = LINE
	local c = color(0)
	if open then
		paint.poly({ x + 0.2 * s, y + 0.35 * s, x + 0.8 * s, y + 0.35 * s, x + 0.5 * s, y + 0.75 * s }, c)
	else
		paint.poly({ x + 0.32 * s, y + 0.2 * s, x + 0.72 * s, y + 0.5 * s, x + 0.32 * s, y + 0.8 * s }, c)
	end
end

function D.header(key, label, open)
	local room = math.max(20, P.R.r - P.R.x)
	local high = LINE + 2 * FPY
	local x, y = place(room, high, FPY)
	local hot, held = add_item("fold", key, x, y, room, high, { open = open })
	paint.rect(x, y, room, high, color((hot or held) and 25 or 24))
	arrow(x + FPX, y + FPY, open)
	paint.text(x + FPX + LINE + 2, y + FPY, fitting(D.shown_part(label), room - LINE - 8), color(0))
end

function D.tree(key, label, open, flags)
	label = D.shown_part(label)
	local wide = LINE + 2 + width(label)
	local x, y = place(wide, LINE, 0)
	local room = math.max(wide, P.R.r - x)
	local hot, held = add_item("fold", key, x, y, room, LINE, { open = open })
	if hot or held or bit32.btest(flags, 1) then
		paint.rect(x, y, room, LINE, color((hot or held) and 25 or 24))
	end
	if bit32.btest(flags, 512) then
		paint.rect(x + LINE / 2 - 2, y + LINE / 2 - 2, 4, 4, color(0))
	elseif not bit32.btest(flags, 256) then
		arrow(x, y, open)
	end
	paint.text(x + LINE + 2, y, label, color(0))
	if open then
		D.indent(0)
	end
end

function D.tree_pop()
	D.indent(-STEP)
end

-- Numbers ----------------------------------------------------------------------------------------

local function shown_number(fmt, v)
	local ok, s = pcall(string.format, fmt, v)
	return ok and string.sub(s, 1, 64) or tostring(v)
end

-- A number as its format rounds it, as ImGui does.
local function rounded(fmt, v)
	local places = string.match(fmt, "%%[%-+ #0]*%d*%.(%d)f")
	if places == nil then
		return v
	end
	return tonumber(string.format("%." .. places .. "f", v)) or v
end

-- The box a number or a text is typed in, drawn at `x, y`.
local function edit_box(key, x, y, wide, shown, it)
	local w = P.w
	local high = LINE + 2 * FPY
	local hot = add_item(it.kind, key, x, y, wide, high, it)
	local e = w.edit
	local mine = e ~= nil and e.key == key
	paint.rect(x, y, wide, high, hot and not mine and HOT or color(7))
	paint.border(x, y, wide, high, mine and color(19) or color(5))
	local text = mine and e.text or shown
	if it.secret then
		text = string.rep("*", utf8.len(text) or #text)
	end
	if not mine then
		paint.text(x + FPX, y + FPY, fitting(text, wide - 2 * FPX), color(0))
		return
	end
	local function to(byte)
		if it.secret then
			return width(string.rep("*", utf8.len(e.text, 1, byte) or byte))
		end
		return width(string.sub(e.text, 1, byte))
	end
	local caret = to(e.caret)
	local room = wide - 2 * FPX - 1
	e.off = clamp(e.off or 0, math.max(0, caret - room), caret)
	local R = P.R
	paint.clip(math.max(R.c1, x + 1), math.max(R.c2, y), math.min(R.c3, x + wide - 1), math.min(R.c4, y + high))
	local left = x + FPX - e.off
	if e.anchor ~= e.caret then
		local a, b = to(math.min(e.anchor, e.caret)), to(math.max(e.anchor, e.caret))
		paint.rect(left + a, y + 2, b - a, high - 4, rgb(0x3E5C86))
	end
	paint.text(left, y + FPY, text, color(0))
	paint.rect(left + caret, y + 2, 1, high - 4, color(0))
	clip_to(R)
end

function D.slider(key, label, v, low, high, fmt, whole)
	local x, y, wide = field(label)
	local e = P.w.edit
	if e ~= nil and e.key == key then
		edit_box(key, x, y, wide, "", { kind = "number", whole = whole, low = low, high = high, value = v, fmt = fmt })
		return
	end
	local tall = LINE + 2 * FPY
	local hot, held = add_item("slider", key, x, y, wide, tall, {
		value = v,
		low = low,
		high = high,
		fmt = fmt,
		whole = whole,
	})
	paint.rect(x, y, wide, tall, held and HELD or hot and HOT or color(7))
	local t = high > low and clamp((v - low) / (high - low), 0, 1) or 0
	paint.rect(x + 2 + t * (wide - 4 - GRAB), y + 2, GRAB, tall - 4, color(19))
	local text = fitting(shown_number(fmt, v), wide)
	paint.text(x + (wide - width(text)) / 2, y + FPY, text, color(0))
end

function D.drag(key, label, v, speed, low, high, fmt, whole)
	local x, y, wide = field(label)
	local it = { value = v, speed = speed, low = low, high = high, fmt = fmt, whole = whole, bounded = low < high }
	local e = P.w.edit
	if e ~= nil and e.key == key then
		it.kind = "number"
		edit_box(key, x, y, wide, "", it)
		return
	end
	local tall = LINE + 2 * FPY
	local hot, held = add_item("drag", key, x, y, wide, tall, it)
	paint.rect(x, y, wide, tall, held and HELD or hot and HOT or color(7))
	local text = fitting(shown_number(fmt, v), wide)
	paint.text(x + (wide - width(text)) / 2, y + FPY, text, color(0))
end

function D.input_number(key, label, v, step, fast, fmt, whole, flags)
	local x, y, wide = field(label)
	local box = LINE + 2 * FPY
	local typed = step > 0 and math.max(20, wide - 2 * (box + 2)) or wide
	if step > 0 then
		for i, sign in ipairs({ "-", "+" }) do
			local bx = x + typed + 2 + (i - 1) * (box + 2)
			local hot, held = add_item("step", key .. "\2" .. sign, bx, y, box, box, {
				of = key,
				value = v,
				by = sign == "+" and step or -step,
				fast = sign == "+" and fast or -fast,
				whole = whole,
			})
			paint.rect(bx, y, box, box, face(hot, held))
			paint.text(bx + (box - width(sign)) / 2, y + FPY, sign, color(0))
		end
	end
	edit_box(key, x, y, typed, shown_number(fmt, v), {
		kind = "number",
		value = v,
		fmt = fmt,
		whole = whole,
		locked = bit32.btest(flags, 512),
	})
end

function D.input_text(key, label, text, most, flags)
	local x, y, wide = field(label)
	edit_box(key, x, y, wide, text, {
		kind = "input",
		value = text,
		most = most,
		flags = flags,
		secret = bit32.btest(flags, 1024),
		locked = bit32.btest(flags, 512),
	})
end

function D.combo(key, label, index, items)
	local x, y, wide = field(label)
	local high = LINE + 2 * FPY
	local hot, held = add_item("combo", key, x, y, wide, high, { items = items, value = index })
	paint.rect(x, y, wide, high, (hot or held) and HOT or color(7))
	paint.border(x, y, wide, high, color(5))
	paint.rect(x + wide - high, y, high, high, face(hot, held))
	arrow(x + wide - high + (high - LINE) / 2, y + FPY, true)
	paint.text(x + FPX, y + FPY, fitting(items[index + 1] or "", wide - high - 2 * FPX), color(0))
end

-- Pictures and bars ------------------------------------------------------------------------------

-- An icon, or an empty frame of its size while there is none to draw.
local function picture(kind, id, x, y, w, h, uv, tint)
	local texture = icon(kind, id)
	if texture ~= nil then
		paint.image(texture, { x, y, w, h }, uv, tint)
	else
		paint.border(x + 1, y + 1, w - 2, h - 2, color(5))
	end
end

function D.image(kind, id, w, h, uv, tint, edge)
	w, h = math.max(0, size(w)), math.max(0, size(h))
	local x, y = place(w, h)
	picture(kind, id, x, y, w, h, uv, tint)
	if edge > 0 then
		paint.border(x, y, w, h, edge)
	end
end

function D.image_button(key, kind, id, w, h, uv, back, tint)
	w, h = math.max(0, size(w)), math.max(0, size(h))
	local x, y = place(w + 2 * FPX, h + 2 * FPY)
	local hot, held = add_item("button", key, x, y, w + 2 * FPX, h + 2 * FPY)
	paint.rect(x, y, w + 2 * FPX, h + 2 * FPY, face(hot, held))
	paint.rect(x + FPX, y + FPY, w, h, back)
	picture(kind, id, x + FPX, y + FPY, w, h, uv, tint)
end

function D.progress(fraction, w, h, text)
	local room, down = D.region_left()
	fraction = clamp(fraction ~= fraction and 0 or fraction, 0, 1)
	local wide = w == -1 and math.max(4, room) or sized(w, field_width(), room)
	local high = sized(h, LINE + 2 * FPY, down)
	local x, y = place(wide, high, FPY)
	paint.rect(x, y, wide, high, color(7))
	paint.rect(x, y, wide * fraction, high, color(44))
	if text == "" then
		text = string.format("%.0f%%", fraction * 100)
	end
	text = fitting(text, wide)
	paint.text(x + (wide - width(text)) / 2, y + (high - LINE) / 2, text, color(0))
end

-- Children, colors, tooltips -----------------------------------------------------------------------

function D.begin_child(key, w, h, border, flags)
	local room, down = D.region_left()
	local wide = sized(w, math.max(4, room), room)
	local high = sized(h, math.max(4, down), down)
	local x, y = place(wide, high)
	local back = color(3)
	paint.rect(x, y, wide, high, back)
	if border then
		paint.border(x, y, wide, high, color(5))
	end
	region(key, x, y, wide, high, border and PAD or 0, {
		no_bar = bit32.btest(flags, 8),
		no_wheel = bit32.btest(flags, 16),
	})
end

function D.end_child()
	local R = P.R
	end_region()
	local x, y, wide, high = unpack(R.box)
	P.last = { x = x, y = y, w = wide, h = high, c1 = P.R.c1, c2 = P.R.c2, c3 = P.R.c3, c4 = P.R.c4 }
end

-- The color of `i` until it is set back; answers the one before.
function D.set_color(i, v)
	local before = P.colors[i]
	P.colors[i] = v
	return before
end

function D.tooltip(text)
	local it = P.last
	if it == nil or text == "" then
		return
	end
	if it.key == nil then
		local last = it
		it = { kind = "tip", c1 = last.c1, c2 = last.c2, c3 = last.c3, c4 = last.c4 }
		it.x, it.y, it.w, it.h = last.x, last.y, last.w, last.h
		table.insert(P.items, it)
	end
	it.tip = text
end

-- The player's hand ------------------------------------------------------------------------------

local mouse = { x = -1, y = -1 }

local function inside(it, x, y)
	return x >= it.x and y >= it.y and x < it.x + it.w and y < it.y + it.h
		and (it.c1 == nil or (x >= it.c1 and y >= it.c2 and x < it.c3 and y < it.c4))
end

-- The widget at a point of the window's, and what a tooltip there says.
local function under(w, x, y)
	local hit, tip
	for i = #w.items, 1, -1 do
		local it = w.items[i]
		if inside(it, x, y) then
			tip = tip or it.tip
			if it.key ~= nil then
				return it, tip
			end
		end
	end
	return hit, tip
end

-- The part of the window's frame at a point: its strip, or an edge that sizes it.
local function frame_part(w, x, y, wide, high)
	if not w.frameless and y < STRIP then
		return "strip"
	end
	if w.folded then
		return nil
	end
	local right, low = x >= wide - 5, y >= high - 5
	if (right and y >= high - 14) or (low and x >= wide - 14) then
		return "corner"
	end
	return right and "right" or low and "low" or nil
end

local CURSORS = { corner = "resize-nwse", right = "resize-ew", low = "resize-ns" }

local function whole_of(it, v)
	if it.whole then
		return v >= 0 and math.floor(v + 0.5) or math.ceil(v - 0.5)
	end
	return it.fmt and rounded(it.fmt, v) or v
end

local function give(w, key, v)
	w.values[key] = v
	again(w)
end

local function end_edit(w)
	if w.edit ~= nil then
		w.edit = nil
		again(w)
	end
end

-- Letters, by where each begins.
local function before(text, at)
	if at <= 0 then
		return 0
	end
	repeat
		at -= 1
		local b = string.byte(text, at + 1)
	until at <= 0 or b < 128 or b >= 192
	return at
end

local function after(text, at)
	if at >= #text then
		return #text
	end
	repeat
		at += 1
		local b = string.byte(text, at + 1)
	until at >= #text or b < 128 or b >= 192
	return at
end

local function word_before(text, at)
	while at > 0 and string.sub(text, at, at) == " " do
		at -= 1
	end
	while at > 0 and string.sub(text, at, at) ~= " " do
		at -= 1
	end
	return at
end

local function word_after(text, at)
	while at < #text and string.sub(text, at + 1, at + 1) ~= " " do
		at += 1
	end
	while at < #text and string.sub(text, at + 1, at + 1) == " " do
		at += 1
	end
	return at
end

local function start_edit(w, it, text, all)
	w.edit = {
		key = it.key,
		text = text,
		first = text,
		first_value = it.value,
		caret = #text,
		anchor = all and 0 or #text,
		number = it.kind ~= "input",
		it = it,
	}
	again(w)
end

local function told_edit(w, submitted)
	local e = w.edit
	if e.number then
		local v = tonumber(e.text)
		if v ~= nil and v == v and math.abs(v) < math.huge then
			local it = e.it
			if it.whole then
				v = clamp(math.modf(v), -2147483648, 2147483647)
			end
			w.values[e.key] = v
		end
	else
		w.values[e.key] = { text = e.text, submitted = submitted }
	end
	again(w)
end

-- `text` in place of what is selected.
local function type_in(w, text)
	local e = w.edit
	if e.it.locked then
		return
	end
	text = string.gsub(text, "%c", "")
	local flags = e.it.flags or 0
	if e.number then
		text = string.gsub(text, "[^%d%.%-+eE]", "")
	elseif bit32.btest(flags, 1) then
		text = string.gsub(text, "[^%d%.%-+*/]", "")
	elseif bit32.btest(flags, 2) then
		text = string.gsub(text, "%X", "")
	end
	if bit32.btest(flags, 8) then
		text = string.upper(text)
	end
	if bit32.btest(flags, 16) then
		text = string.gsub(text, "%s", "")
	end
	local a, b = math.min(e.anchor, e.caret), math.max(e.anchor, e.caret)
	local room = math.max(0, (e.it.most or 64) - (#e.text - (b - a)))
	if #text > room then
		text = string.sub(text, 1, before(text, room + 1))
	end
	if text == "" and a == b then
		return
	end
	e.text = string.sub(e.text, 1, a) .. text .. string.sub(e.text, b + 1)
	e.caret = a + #text
	e.anchor = e.caret
	told_edit(w, false)
end

local function caret_at(w, x)
	local e, it = w.edit, w.edit.it
	local want = x - it.x - FPX + (e.off or 0)
	local text = it.secret and string.rep("*", utf8.len(e.text) or #e.text) or e.text
	local n, wide = paint.fit(text, math.max(0, want))
	local more = after(text, n)
	if more > n and width(string.sub(text, 1, more)) - want < want - wide then
		n = more
	end
	if it.secret then
		return (utf8.offset(e.text, n + 1) or #e.text + 1) - 1
	end
	return n
end

local function key_in_edit(w, e)
	local ed = w.edit
	local key, word, shift = e.key, e.ctrl or e.alt, e.shift
	local function go(at)
		ed.caret = at
		if not shift then
			ed.anchor = at
		end
		again(w)
	end
	local picked = ed.anchor ~= ed.caret
	if key == "left" then
		if picked and not shift then
			go(math.min(ed.anchor, ed.caret))
		else
			go(word and word_before(ed.text, ed.caret) or before(ed.text, ed.caret))
		end
	elseif key == "right" then
		if picked and not shift then
			go(math.max(ed.anchor, ed.caret))
		else
			go(word and word_after(ed.text, ed.caret) or after(ed.text, ed.caret))
		end
	elseif key == "home" or key == "up" then
		go(0)
	elseif key == "end" or key == "down" then
		go(#ed.text)
	elseif key == "backspace" or key == "delete" then
		if ed.it.locked then
			return
		end
		if not picked then
			if key == "delete" then
				ed.anchor = word and word_after(ed.text, ed.caret) or after(ed.text, ed.caret)
			else
				ed.anchor = word and word_before(ed.text, ed.caret) or before(ed.text, ed.caret)
			end
		end
		type_in(w, "")
	elseif key == "enter" or key == "keypad_enter" then
		told_edit(w, true)
		end_edit(w)
	elseif key == "tab" then
		end_edit(w)
	elseif key == "escape" then
		if ed.text ~= ed.first then
			ed.text = ed.first
			if ed.number then
				w.values[ed.key] = ed.first_value
			else
				w.values[ed.key] = { text = ed.first, submitted = false }
			end
		end
		end_edit(w)
	elseif e.ctrl and key == "a" then
		ed.anchor, ed.caret = 0, #ed.text
		again(w)
	elseif e.ctrl and (key == "c" or key == "x") and picked and not ed.it.secret then
		local a, b = math.min(ed.anchor, ed.caret), math.max(ed.anchor, ed.caret)
		pcall(host, "ui.immediate.copy", string.sub(ed.text, a + 1, b))
		if key == "x" then
			type_in(w, "")
		end
	end
end

local function slide(w, it, x)
	local t = clamp((x - it.x - 2 - GRAB / 2) / math.max(1, it.w - 4 - GRAB), 0, 1)
	local v = whole_of(it, it.low + (it.high - it.low) * t)
	if v ~= w.active.value then
		w.active.value = v
		give(w, it.key, v)
	end
end

local function pressed(w, e)
	local _, _, wide, high = placed(w)
	local x, y = e.wx, e.wy
	raise(w)
	local popup = w.popup
	if popup ~= nil then
		w.popup = nil
		again(w)
	end
	local it = under(w, x, y)
	if w.edit ~= nil and (it == nil or it.key ~= w.edit.key) then
		end_edit(w)
	end
	local part = frame_part(w, x, y, wide, high)
	if part == "corner" or (part ~= nil and it == nil) then
		if part == "strip" then
			local t = now()
			if w.struck ~= nil and t - w.struck < DOUBLE_MS then
				w.struck = nil
				w.folded = not w.folded
				w.on.place(w)
				again(w)
				return
			end
			w.struck = t
			w.active = { kind = "move", x = e.x - w.x, y = e.y - w.y }
		else
			w.active = { kind = "size", part = part, x = e.x - wide, y = e.y - high }
		end
		return
	end
	if it == nil then
		if w.frameless then
			w.active = { kind = "move", x = e.x - w.x, y = e.y - w.y }
		end
		return
	end
	w.active = { kind = it.kind, key = it.key, x = x, y = y, value = it.value, it = it }
	local t = now()
	local double = w.last_press ~= nil and w.last_press.key == it.key and t - w.last_press.at < DOUBLE_MS
	w.last_press = { key = it.key, at = t }
	if it.kind == "slider" or it.kind == "drag" then
		if e.ctrl or (it.kind == "drag" and double) then
			w.active = nil
			start_edit(w, it, it.whole and string.format("%d", it.value) or tostring(it.value), true)
		elseif it.kind == "slider" then
			slide(w, it, x)
		else
			w.active.acc = it.value
		end
	elseif it.kind == "input" or it.kind == "number" then
		if w.edit == nil then
			local text = it.value
			if it.kind == "number" then
				text = it.whole and string.format("%d", it.value) or tostring(it.value)
			end
			start_edit(w, it, text, it.kind == "number" or bit32.btest(it.flags or 0, 4096))
		else
			w.edit.it = it
			if double then
				w.edit.anchor, w.edit.caret = 0, #w.edit.text
				w.active = nil
			else
				w.edit.caret = caret_at(w, x)
				w.edit.anchor = w.edit.caret
			end
		end
	elseif it.kind == "combo" then
		if popup == nil or popup.key ~= it.key then
			w.popup = { key = it.key, item = it, at = clamp(it.value - 2, 0, math.max(0, #it.items - COMBO_ROWS)) }
		end
	elseif it.kind == "roll" then
		w.active.from = it.at
	end
	again(w)
end

local function dragged(w, e)
	local a = w.active
	if a.kind == "move" then
		w.x, w.y = e.x - a.x, e.y - a.y
		w.x, w.y = placed(w)
		w.moved = true
		dirty = true
	elseif a.kind == "size" then
		local s = D.screen
		if a.part ~= "low" then
			w.w = clamp(e.x - a.x, w.min_w, s.w)
		end
		if a.part ~= "right" then
			w.h = clamp(e.y - a.y, w.min_h + top_of(w), s.h)
		end
		w.moved = true
		again(w)
	elseif a.kind == "slider" then
		slide(w, a.it, e.wx)
	elseif a.kind == "drag" then
		local it = a.it
		a.acc += (e.wx - a.x) * it.speed
		a.x = e.wx
		if it.bounded then
			a.acc = clamp(a.acc, it.low, it.high)
		end
		local v = whole_of(it, a.acc)
		if v ~= a.value then
			a.value = v
			give(w, it.key, v)
		end
	elseif a.kind == "roll" then
		local it = a.it
		w.scroll[it.roll] = clamp(a.from + (e.wy - a.y) * it.most / math.max(1, it.track), 0, it.most)
		again(w)
	elseif (a.kind == "input" or a.kind == "number") and w.edit ~= nil then
		w.edit.caret = caret_at(w, e.wx)
		again(w)
	end
end

local function let_go(w, e)
	local a = w.active
	w.active = nil
	if w.moved then
		w.moved = nil
		w.on.place(w)
	end
	if a == nil or a.key == nil then
		return
	end
	again(w)
	local it = under(w, e.wx, e.wy)
	if it == nil or it.key ~= a.key then
		return
	end
	if a.kind == "button" then
		w.clicks[a.key] = math.min((w.clicks[a.key] or 0) + 1, 32)
	elseif a.kind == "check" then
		w.values[a.key] = not it.value
	elseif a.kind == "fold" then
		w.open[a.key] = not it.open
	elseif a.kind == "step" then
		local by = e.ctrl and it.fast ~= 0 and it.fast or it.by
		w.values[it.of] = it.value + by
	end
end

-- The list a combo drops: where it stands on the screen.
local function popup_place(w)
	local it = w.popup.item
	local x, y = placed(w)
	local s = D.screen
	local row = LINE + SPY
	local rows = math.min(#it.items, COMBO_ROWS, math.max(1, math.floor(s.h / 3 / row)))
	local wide, high = it.w, math.max(1, rows) * row + 2
	local px, py = x + it.x, y + it.y + it.h
	if py + high > s.h then
		py = math.max(0, y + it.y - high)
	end
	return px, py, wide, high, rows, row
end

local function popup_input(w, e)
	local p = w.popup
	if p == nil or p.item == nil then
		return
	end
	local x, y, wide, _, rows, row = popup_place(w)
	local items = p.item.items
	if e.kind == "wheel" then
		p.at = clamp(p.at - math.sign(e.wheel or 0) * 3, 0, math.max(0, #items - rows))
	elseif e.kind == "left" then
		p.hot = nil
	elseif e.x ~= nil then
		local i = p.at + math.floor((e.y - y - 1) / row)
		local on = e.x >= x and e.x < x + wide and i >= p.at and i < math.min(#items, p.at + rows)
		p.hot = on and i or nil
		if e.kind == "up" and e.button == "left" and on then
			w.popup = nil
			if i ~= p.item.value then
				w.values[p.key] = i
			end
			again(w)
		end
	elseif e.kind == "key" and e.key == "escape" then
		w.popup = nil
	end
	dirty = true
end

local function find(id)
	for _, w in ipairs(D.order) do
		if w.id == id then
			return w
		end
	end
	return nil
end

function D.input(e)
	local id = e.window
	if type(id) ~= "number" then
		return
	end
	if e.kind == "focus" then
		focus = id
	elseif e.kind == "blur" and focus == id then
		focus = nil
	end
	local w = find(id)
	if w == nil then
		w = id >= 1000 and find(math.floor(id / 1000)) or nil
		if w ~= nil and id % 1000 == 1 then
			popup_input(w, e)
		end
		return
	end
	local x, y = placed(w)
	if type(e.x) == "number" and type(e.y) == "number" then
		mouse.x, mouse.y = e.x, e.y
		e.wx, e.wy = e.x - x, e.y - y
	end
	local kind = e.kind
	if kind == "move" and e.wx then
		if w.active ~= nil then
			dragged(w, e)
		else
			local it, tip = under(w, e.wx, e.wy)
			local _, _, wide, high = placed(w)
			local part = frame_part(w, e.wx, e.wy, wide, high)
			w.part = (it == nil or part == "corner") and part or nil
			local key = it and it.key
			if key ~= w.hover then
				w.hover = key
				again(w)
			end
			if tip ~= w.tip then
				w.tip, w.tip_at, w.tip_shown = tip, now() + TIP_MS, nil
			end
			w.hand = it and it.kind
			dirty = true
		end
	elseif kind == "left" then
		w.part, w.tip, w.hand = nil, nil, nil
		if w.hover ~= nil then
			w.hover = nil
			again(w)
		end
	elseif kind == "down" and e.button == "left" and e.wx then
		w.tip = nil
		pressed(w, e)
	elseif kind == "up" and e.button == "left" and e.wx then
		let_go(w, e)
	elseif kind == "wheel" and e.wx then
		for i = #(w.rolls or {}), 1, -1 do
			local r = w.rolls[i]
			if inside(r, e.wx, e.wy) then
				w.scroll[r.key] = clamp((w.scroll[r.key] or 0) - (tonumber(e.wheel) or 0) * 3 * LINE, 0, r.most)
				w.popup = nil
				again(w)
				break
			end
		end
	elseif kind == "key" and e.down ~= false then
		if w.edit ~= nil then
			key_in_edit(w, e)
		elseif e.key == "escape" and w.popup ~= nil then
			w.popup = nil
			again(w)
		end
	elseif (kind == "text" or kind == "paste") and w.edit ~= nil then
		if kind == "paste" then
			D.pasted = B.str(e.text)
		end
		type_in(w, B.str(e.text))
	elseif kind == "paste" then
		D.pasted = B.str(e.text)
	end
end

function D.set_screen(e)
	local s = D.screen
	s.w, s.h, s.scale = tonumber(e.width) or s.w, tonumber(e.height) or s.h, tonumber(e.scale) or 1
	LINE = paint.scale(s.scale)
	for _, w in ipairs(D.order) do
		again(w)
	end
end

-- The frame ----------------------------------------------------------------------------------------

local sent_page = false

local function note(text, x, y, wide, most)
	local rows = wrapped(text, wide - 2 * FPX)
	local n = math.min(#rows, most)
	paint.rect(x, y, wide, n * LINE + 2 * FPY, rgb(0x3B2327, 245))
	paint.border(x, y, wide, n * LINE + 2 * FPY, BAD)
	for i = 1, n do
		paint.text(x + FPX, y + FPY + (i - 1) * LINE, rows[i], rgb(0xF0A8AE))
	end
end

local function cursor_of(w)
	local a = w.active
	if a ~= nil and a.kind == "size" then
		return CURSORS[a.part]
	elseif a ~= nil and a.kind == "move" then
		return "move"
	elseif w.part ~= nil and CURSORS[w.part] ~= nil then
		return CURSORS[w.part]
	elseif w.hand == "input" or w.hand == "number" then
		return "text"
	end
	return "arrow"
end

-- Give the host the windows as they now are, if they are not as it has them.
function D.compose()
	local t = now()
	for _, w in ipairs(D.order) do
		if focus ~= w.id then
			if w.edit ~= nil then
				end_edit(w)
			end
			if w.popup ~= nil and focus ~= w.id * 1000 + 1 then
				w.popup = nil
				dirty = true
			end
		end
		if w.tip ~= nil and not w.tip_shown and t >= w.tip_at then
			dirty = true
		end
	end
	if not dirty then
		return
	end
	dirty = false
	local all, key = {}, {}
	local function window(v)
		table.insert(all, v)
		local c = v.captures
		table.insert(key, string.format("%d %s %s %s %s", v.id, table.concat(v.rect, ","), tostring(c.pointer), tostring(c.keyboard), v.cursor))
		paint.window()
		local r = v.rect
		paint.clip(r[1], r[2], r[1] + r[3], r[2] + r[4])
	end
	paint.clear()
	for _, w in ipairs(D.order) do
		if w.shown then
			local x, y, wide, high = placed(w)
			local busy = w.edit ~= nil
			window({
				id = w.id,
				rect = { x, y, wide, high },
				captures = { pointer = not w.through, keyboard = busy or w.popup ~= nil, text = busy },
				cursor = cursor_of(w),
				text_rect = busy and { x + w.edit.it.x, y + w.edit.it.y, w.edit.it.w, w.edit.it.h } or nil,
			})
			if not (w.folded and not w.frameless) then
				local top = y + top_of(w)
				if not w.no_back then
					paint.rect(x, top, wide, y + high - top, BACK)
					paint.border(x, top, wide, y + high - top, EDGE)
				end
				paint.clip(x, top, x + wide, y + high)
				paint.body(w.id, x, y)
				if w.error ~= nil then
					note(w.error, x + 4, top + 4, wide - 8, 8)
				end
				if not w.through and (not w.frameless or w.part ~= nil) then
					paint.poly({ x + wide - 2, y + high - 12, x + wide - 2, y + high - 2, x + wide - 12, y + high - 2 }, w.part == "corner" and HELD or EDGE)
				end
				local p = w.popup
				if p ~= nil and p.item ~= nil then
					local px, py, pw, ph, rows, row = popup_place(w)
					window({
						id = w.id * 1000 + 1,
						rect = { px, py, pw, ph },
						captures = { pointer = true, keyboard = true, text = false },
						cursor = "arrow",
					})
					paint.rect(px, py, pw, ph, rgb(0x21252B))
					paint.border(px, py, pw, ph, EDGE)
					for i = p.at, math.min(#p.item.items, p.at + rows) - 1 do
						local ry = py + 1 + (i - p.at) * row
						if i == p.hot or i == p.item.value then
							paint.rect(px + 1, ry, pw - 2, row, COLORS[i == p.hot and 25 or 24])
						end
						paint.text(px + FPX, ry + SPY / 2, fitting(p.item.items[i + 1], pw - 2 * FPX), COLORS[0])
					end
				elseif w.tip ~= nil and t >= w.tip_at and w.active == nil then
					w.tip_shown = true
					local s = D.screen
					local rows = wrapped(w.tip, math.min(320, s.w / 3))
					rows = { unpack(rows, 1, math.min(#rows, math.max(1, math.floor(s.h / 4 / LINE)))) }
					local tw = 0
					for _, l in ipairs(rows) do
						tw = math.max(tw, width(l))
					end
					tw += 2 * PAD
					local th = #rows * LINE + 2 * FPY
					local tx = clamp(mouse.x + 14, 0, math.max(0, s.w - tw))
					local ty = mouse.y + 18
					if ty + th > s.h then
						ty = math.max(0, mouse.y - th - 4)
					end
					window({
						id = w.id * 1000 + 2,
						rect = { tx, ty, tw, th },
						captures = { pointer = false, keyboard = false, text = false },
						cursor = "arrow",
					})
					paint.rect(tx, ty, tw, th, rgb(0x2C313A))
					paint.border(tx, ty, tw, th, EDGE)
					for i, l in ipairs(rows) do
						paint.text(tx + PAD, ty + FPY + (i - 1) * LINE, l, COLORS[0])
					end
				end
			end
		end
		if w.tip == nil then
			w.tip_shown = nil
		end
	end
	local data, lists = paint.finish(table.concat(key, ";"))
	D.on_body(true)
	if data == nil then
		return
	end
	if not sent_page then
		if #all == 0 then
			return
		end
		local pw, ph, pixels = paint.page()
		if not pcall(host, "ui.immediate.texture", PAGE, pw, ph, nil, pixels) then
			return
		end
		sent_page = true
	end
	for i, v in ipairs(all) do
		v.lists = { lists[i] }
	end
	pcall(host, "ui.immediate.frame", { windows = all }, data)
end

-- Take every window away.
function D.clear()
	D.order = {}
	pcall(host, "ui.immediate.frame", { windows = {} }, buffer.create(0))
end

return D
