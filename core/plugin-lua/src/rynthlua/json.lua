-- `dereth.rynthlua.json`: JSON as RynthLua's `json` module reads and writes it.

local B = require("dereth.rynthlua.base")

local J = {}
local MAX_DEPTH = 200
local WHOLE = 9007199254740992

J.null = setmetatable({ __rynth_jsonnull = true }, B.meta({
	__tostring = function()
		return "null"
	end,
}))

function J.is_null(v)
	return type(v) == "table" and rawget(v, "__rynth_jsonnull") == true
end

local SHORT = { ['"'] = '\\"', ["\\"] = "\\\\", ["\b"] = "\\b", ["\f"] = "\\f", ["\n"] = "\\n", ["\r"] = "\\r", ["\t"] = "\\t" }

local function quoted(s)
	return '"' .. string.gsub(s, '[%z\1-\31"\\\127]', function(c)
		return SHORT[c] or string.format("\\u%04X", string.byte(c))
	end) .. '"'
end

local function bad(what, path, text)
	local at = ""
	if #path > 0 then
		local from = math.max(1, #path - 7)
		at = table.concat(path, "", from)
		at = from == 1 and string.gsub(at, "^%.+", "") or "..." .. at
		at = " (at " .. at .. ")"
	end
	B.fail("%s: %s%s", what, text, at)
end

local function number(v)
	if math.floor(v) == v and math.abs(v) <= WHOLE then
		return string.format("%.0f", v == 0 and 0 or v)
	end
	return string.gsub(string.format("%.17g", v), "^.*$", function(long)
		local short = tostring(v)
		return tonumber(short) == v and short or long
	end)
end

function J.encode(value, pretty, what)
	what = what or "json.encode"
	local out, path, over = {}, {}, {}
	local function put(s)
		table.insert(out, s)
	end
	local function line()
		if pretty then
			put("\n" .. string.rep("  ", #path))
		end
	end
	local write

	local function body(t, open, close, each)
		local first = true
		put(open)
		each(function(key, step, v)
			if not first then
				put(",")
			end
			first = false
			table.insert(path, step)
			line()
			if key ~= nil then
				put(quoted(key) .. (pretty and ": " or ":"))
			end
			write(v)
			table.remove(path)
		end)
		if not first then
			line()
		end
		put(close)
		over[t] = nil
	end

	function write(v)
		local ty = type(v)
		if v == nil then
			put("null")
		elseif ty == "boolean" then
			put(v and "true" or "false")
		elseif ty == "number" then
			if v ~= v then
				bad(what, path, "can't encode nan (JSON has no such number)")
			elseif v == math.huge or v == -math.huge then
				bad(what, path, "can't encode an infinite number (JSON has no such number)")
			end
			put((number(v)))
		elseif ty == "string" then
			put(quoted(v))
		elseif ty ~= "table" then
			bad(what, path, "can't encode a " .. (ty == "thread" and "coroutine" or ty))
		elseif J.is_null(v) then
			put("null")
		elseif B.enum(v) ~= nil then
			put((number((select(2, B.enum(v))))))
		elseif rawget(v, "__rynth_object") == true and type(rawget(v, "Id")) == "number" then
			put((number(rawget(v, "Id"))))
		else
			if #path >= MAX_DEPTH then
				bad(what, path, string.format("tables nested more than %d deep", MAX_DEPTH))
			elseif over[v] then
				bad(what, path, "the table contains itself (a cycle can't be written as JSON)")
			end
			over[v] = true
			local count, max, array = 0, 0, true
			for k in next, v do
				count += 1
				if type(k) == "number" and k >= 1 and math.floor(k) == k then
					max = math.max(max, k)
				else
					array = false
				end
			end
			if array and max == count then
				body(v, "[", "]", function(each)
					for i = 1, count do
						each(nil, "[" .. i .. "]", rawget(v, i))
					end
				end)
			else
				body(v, "{", "}", function(each)
					for k, item in next, v do
						if type(k) == "string" then
							each(k, "." .. k, item)
						elseif type(k) == "number" then
							local key = number(k)
							each(key, "[" .. key .. "]", item)
						else
							bad(what, path, string.format("can't encode a table key that is a %s (JSON keys are text)", type(k)))
						end
					end
				end)
			end
		end
	end
	write(value)
	return table.concat(out)
end

local ESCAPES = { ['"'] = '"', ["\\"] = "\\", ["/"] = "/", b = "\b", f = "\f", n = "\n", r = "\r", t = "\t" }

-- `text`'s value; a `null` in it is `null` (nil: left out).
function J.decode(text, what, null)
	what = what or "json.decode"
	local at, depth = 1, 0
	local function wrong(why)
		local line = select(2, string.gsub(string.sub(text, 1, at - 1), "\n", "")) + 1
		B.fail("%s: not valid JSON: %s (line %d)", what, why, line)
	end
	local function skip()
		while true do
			at = string.find(text, "[^ \t\r\n]", at) or #text + 1
			local two = string.sub(text, at, at + 1)
			if two == "//" then
				at = string.find(text, "\n", at, true) or #text + 1
			elseif two == "/*" then
				local _, last = string.find(text, "*/", at + 2, true)
				if last == nil then
					wrong("a comment that does not end")
				end
				at = last + 1
			else
				return string.sub(text, at, at)
			end
		end
	end
	local function hex()
		local n = tonumber(string.match(text, "^%x%x%x%x", at) or "", 16)
		if n == nil then
			wrong("a bad \\u escape")
		end
		at += 4
		return n
	end
	local function str()
		at += 1
		local parts = {}
		while true do
			local stop = string.find(text, '["\\%c]', at)
			if stop == nil then
				wrong("a text that does not end")
			end
			table.insert(parts, string.sub(text, at, stop - 1))
			local c = string.sub(text, stop, stop)
			at = stop + 1
			if c == '"' then
				return table.concat(parts)
			elseif c ~= "\\" then
				if c == "\127" then
					table.insert(parts, c)
				else
					wrong("a control character inside a text")
				end
			else
				local e = string.sub(text, at, at)
				at += 1
				if e == "u" then
					local n = hex()
					if n >= 0xD800 and n <= 0xDBFF and string.sub(text, at, at + 1) == "\\u" then
						at += 2
						local low = hex()
						if low >= 0xDC00 and low <= 0xDFFF then
							n = 0x10000 + (n - 0xD800) * 0x400 + low - 0xDC00
						end
					end
					if n >= 0xD800 and n <= 0xDFFF then
						wrong("half a character in a \\u escape")
					end
					table.insert(parts, utf8.char(n))
				elseif ESCAPES[e] ~= nil then
					table.insert(parts, ESCAPES[e])
				else
					wrong("a bad escape in a text")
				end
			end
		end
	end
	local value
	local function items(close, each)
		depth += 1
		if depth > MAX_DEPTH then
			wrong(string.format("nested more than %d deep", MAX_DEPTH))
		end
		at += 1
		if skip() ~= close then
			while true do
				each()
				local c = skip()
				if c == "," then
					at += 1
					if skip() == close then
						break
					end
				elseif c == close then
					break
				else
					wrong(string.format("expected ',' or '%s'", close))
				end
			end
		end
		at += 1
		depth -= 1
	end
	function value()
		local c = skip()
		if c == "{" then
			local t = {}
			items("}", function()
				if skip() ~= '"' then
					wrong("expected a key in quotes")
				end
				local k = str()
				if skip() ~= ":" then
					wrong("expected ':' after a key")
				end
				at += 1
				t[k] = value()
			end)
			return t
		elseif c == "[" then
			local t, n = {}, 0
			items("]", function()
				n += 1
				t[n] = value()
			end)
			return t
		elseif c == '"' then
			return str()
		end
		local num = string.match(text, "^%-?%d+%.?%d*[eE]?[-+]?%d*", at)
		if num ~= nil then
			if string.match(num, "^%-?0%d") or string.match(num, "%.$") or string.match(num, "%.[eE]") or tonumber(num) == nil then
				wrong("a bad number")
			end
			at += #num
			return tonumber(num)
		end
		local word = string.match(text, "^%a+", at)
		at += #(word or "")
		if word == "true" then
			return true
		elseif word == "false" then
			return false
		elseif word == "null" then
			return null
		end
		wrong(c == "" and "the text ends too soon" or string.format("'%s' begins no value", c))
		return nil
	end
	local v = value()
	if skip() ~= "" then
		wrong("more text after the value")
	end
	return v
end

return J
