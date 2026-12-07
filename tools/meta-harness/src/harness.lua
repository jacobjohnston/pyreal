-- The meta harness's own script, run in a Luau VM over the harness's host (`vm.rs`). It takes one
-- job from `store.world.harness_job` and leaves its answer in `store.world.harness_result`; every
-- answer comes from Pyreal's own libraries (`dereth.meta`, `dereth.expr`), never from a copy here.

local metalib = require("dereth.meta")
local X = require("dereth.expr")

local job = store.world.harness_job
local out = {}

if job.kind == "functions" then
	-- The expression functions the engine has, eager and lazy.
	local names = {}
	for k in pairs(X.functions) do
		table.insert(names, k)
	end
	for k in pairs(X.lazy_functions) do
		table.insert(names, k)
	end
	table.sort(names)
	out.names = names
elseif job.kind == "compile" then
	-- Each expression compiled as the meta's load compiles it: "" when it compiles, else why not.
	local errors = {}
	for i, e in ipairs(job.exprs or {}) do
		local ok, err = pcall(X.compile, e)
		errors[i] = ok and "" or tostring(err)
	end
	out.errors = errors
elseif job.kind == "chat" then
	-- Each line as a meta's Chat action sends it, with the engine the runner gives its meta. The
	-- host notes, by `harness_line`, what each line reached.
	local errors = {}
	for i, line in ipairs(job.lines or {}) do
		store.world.harness_line = i
		local ok, err = pcall(metalib.chat(line), { meta = { engine = automation.engine() } })
		errors[i] = ok and "" or tostring(err)
	end
	store.world.harness_line = 0
	out.errors = errors
elseif job.kind == "views" then
	-- Each view's markup read and laid out as the meta's CreateView does: why it does not read, or
	-- the kinds of control it shows only as a label naming the kind.
	local views = {}
	for i, xml in ipairs(job.views or {}) do
		local r = { lossy = {} }
		local ok, view = pcall(metalib.parse_view, xml)
		if not ok then
			r.error = tostring(view)
		else
			local ok2, tree = pcall(metalib.view_tree, "harness", view)
			if not ok2 then
				r.error = tostring(tree)
			else
				local by_id = {}
				local function walk(node)
					if type(node) ~= "table" then
						return
					end
					if type(node.id) == "string" then
						by_id[node.id] = node
					end
					for _, child in ipairs(node) do
						walk(child)
					end
					for _, child in ipairs(node.children or {}) do
						walk(child)
					end
				end
				walk(tree)
				for _, c in ipairs(view.controls) do
					local node = by_id[c.node or ""]
					local label = "[" .. tostring(c.type) .. "] "
					if node ~= nil and node.kind == "label" and type(node.text) == "string"
						and string.sub(node.text, 1, #label) == label then
						table.insert(r.lossy, c.type)
					end
				end
			end
		end
		views[i] = r
	end
	out.views = views
elseif job.kind == "eval" then
	-- Each case in an environment of its own: its setup expressions run first, then the case.
	-- The value's text is what a ChatExpr would say (`expr.str`), with its Lua type.
	local results = {}
	for i, c in ipairs(job.cases or {}) do
		local env = X.env()
		local r = {}
		for _, s in ipairs(c.setup or {}) do
			local ok, err = pcall(X.eval, s, env)
			if not ok and r.setup_error == nil then
				r.setup_error = tostring(err)
			end
		end
		local ok, v = pcall(X.eval, c.expr, env)
		r.ok = ok
		if ok then
			r.text = X.str(v)
			r.type = type(v)
		else
			r.text = tostring(v)
			r.type = "error"
		end
		results[i] = r
	end
	out.results = results
end

store.world.harness_result = out
