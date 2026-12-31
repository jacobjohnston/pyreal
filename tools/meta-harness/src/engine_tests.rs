// ORACLE: RynthAi's meta manager and expression engine (`MetaManager.cs`, `ExpressionEngine.cs`): the
// arithmetic model here is written from its parser. The random runs only ask that nothing hangs,
// fails inside the engine or grows without end.

use pyreal_plugin_api::Value;

use crate::vm::{Runner, Vm};

fn script(source: &str) -> Vec<String> {
    let mut vm = Vm::new().expect("vm");
    vm.script(source).expect("the script runs")
}

/// A meta of `rules`, each `{ state, condition, action }` in the reader's shape, as `load_met` loads it.
fn meta(rules: &str, body: &str) -> Vec<String> {
    script(&format!(
        r#"
        local M, X = require("dereth.meta"), require("dereth.expr")
        local function rule(state, kind, data, act, act_data)
            return {{ state = state, condition = {{ kind = kind, data = data }},
                action = {{ kind = act, data = act_data }} }}
        end
        local m = M.load_met({{ rules = {{ {rules} }} }})
        {body}
        "#
    ))
}

#[test]
fn an_action_that_fails_leaves_the_ones_after_it_to_run() {
    let said = meta(
        r#"rule("Default", "always", nil, "multiple", {
            { kind = "expr", data = { e = "exec[`1+`]" } },
            { kind = "set_state", data = "Next" },
        }),
        rule("Next", "always", nil, "expr", { e = "exec[`(`]" }),
        rule("Next", "always", nil, "expr", { e = "setvar[after,1]" })"#,
        r#"m:check()
        print(m.state)
        m:check()
        print(m.vars.after)"#,
    );
    assert_eq!(said.len(), 4, "{said:?}");
    assert!(
        said[0].starts_with("Meta action failed in state Default (an expression ends early"),
        "{said:?}"
    );
    assert_eq!(said[1], "Next");
    assert!(
        said[2].starts_with("Meta action failed in state Next ("),
        "{said:?}"
    );
    assert_eq!(said[3], "1");
}

#[test]
fn a_states_name_ignores_case_and_an_empty_one_is_no_state() {
    let said = meta(
        r#"rule("Default", "always", nil, "set_state", "hunt"),
        rule("Hunt", "always", nil, "call_state", { st = "SUB", ret = "" }),
        rule("Sub", "expr", { e = "getvar[go]" }, "return_state"),
        rule("hunt", "expr", { e = "getvar[go]" }, "set_state", "")"#,
        r#"local names = {}
        for s in pairs(m.states) do table.insert(names, s) end
        table.sort(names)
        print(table.concat(names, " "), #m.states.Hunt)
        m:check()
        print(m.state)
        m:check()
        print(m.state, m.stack[1])
        X.eval("setvar[go,1]", m.env)
        m:check()
        print(m.state, #m.stack)
        print(X.str(X.eval("vtsetmetastate[default]", m.env)), m.state)"#,
    );
    assert_eq!(
        said,
        [
            "Default Hunt Sub\t2",
            "Hunt",
            "Sub\tHunt",
            "Hunt\t0",
            "True\tDefault"
        ]
    );
}

#[test]
fn a_meta_that_only_calls_keeps_so_many_calls() {
    let said = meta(
        r#"rule("Default", "always", nil, "call_state", { st = "Other", ret = "" }),
        rule("Other", "always", nil, "call_state", { st = "Default" })"#,
        r#"for _ = 1, 3000 do m:check() end
        print(m.state, #m.stack)"#,
    );
    assert_eq!(said, ["Default\t1024"]);
}

#[test]
fn a_pattern_that_doesnt_compile_is_listed_and_never_holds() {
    let said = meta(
        r#"rule("Default", "chat_match", "(?!no)x", "set_state", "Bad"),
        rule("Default", "chat_capture", { p = "(", c = "" }, "set_state", "Bad"),
        rule("Default", "monster_count_within", { n = "[", c = 0, r = 5 }, "set_state", "Bad"),
        rule("Default", "no", { { kind = "chat_match", data = "(" } }, "set_state", "Bad"),
        rule("Default", "chat_match", "^You", "set_state", "Good")"#,
        r#"for _, u in ipairs(m.unsupported) do print(string.sub(u, 1, 11)) end
        table.insert(m.chat, "You x")
        m:check()
        print(m.state)"#,
    );
    assert_eq!(said, ["the pattern", "the pattern", "the pattern", "Good"]);
}

#[test]
fn a_chat_expression_that_says_nothing_sends_nothing() {
    let mut vm = Vm::new().expect("vm");
    let said = vm
        .script(
            r#"
            local M = require("dereth.meta")
            local lines = {}
            local m = M.new({ states = { Default = {
                { M.always(), M.chat_expr("``") },
                { M.always(), M.chat("") },
                { M.always(), M.chat_expr("\\/t hi") },
            } }, engine = { command = function(line) table.insert(lines, line) return true end } })
            m:check()
            print(#lines, lines[1])
            "#,
        )
        .expect("runs");
    assert_eq!(said, ["1\t/t hi"]);
}

/// What each expression comes to, all in the same variables.
fn come_to(expressions: &[&str]) -> Vec<String> {
    let mut vm = Vm::new().expect("vm");
    let list: Vec<String> = expressions.iter().map(|e| format!("[==[{e}]==]")).collect();
    vm.script(&format!(
        r#"
        local X = require("dereth.expr")
        local env = X.env()
        for _, e in ipairs({{ {} }}) do print(X.str(X.eval(e, env))) end
        "#,
        list.join(", ")
    ))
    .expect("runs")
}

#[test]
fn only_the_chosen_branch_of_iif_runs() {
    let said = come_to(&[
        "iif[2>1, setvar[a,1], setvar[b,1]]",
        "testvar[b]",
        "iif[`some text`, 1, 2]",
        "iif[0, 1]",
        "iif[1, 0]",
    ]);
    assert_eq!(said, ["1", "False", "2", "", "0"]);
}

#[test]
fn text_and_unset_variables_count_as_rynthais_do() {
    let said = come_to(&[
        "`12`+1",
        "`Kills: `+$never",
        "getpvar[never]",
        "`id `+hexstr[26]",
        "hexstr[26]+1",
        "abc<5",
        "`9`<`10`",
    ]);
    assert_eq!(
        said,
        ["13", "Kills: 0", "0", "id 0x1A", "0x1A1", "True", "True"]
    );
}

#[test]
fn an_items_name_ignores_case() {
    let mut vm = Vm::new().expect("vm");
    vm.host.items = [(
        7,
        Value::map()
            .with("name", "Prismatic Taper")
            .with("stack", 80),
    )]
    .into();
    let said = vm
        .script(
            r#"
            local M = require("dereth.meta")
            print(M.item_count_ge("prismatic taper", 80)(), M.item_count_le("PRISMATIC TAPER", 79)())
            "#,
        )
        .expect("runs");
    assert_eq!(said, ["true\tfalse"]);
}

/// A character's game for the functions that read it: what it carries and wields, a pack, a chest, a
/// door and a creature near it, its skills, fellowship and spells.
fn a_game() -> Vm {
    let mut vm = Vm::new().expect("vm");
    let me = vm.host.world.player.get("id").as_i64().expect("an id");
    let item = |name: &str, class: i64, wcid: i64| {
        Value::map()
            .with("name", name)
            .with("class_id", class)
            .with("wcid", wcid)
    };
    let land = |v: Value, distance: f64| v.with("on_ground", true).with("distance", distance);
    let at = |v: Value, ns: f64, ew: f64| {
        v.with(
            "position",
            Value::map()
                .with("cell", 0xA9B4_001C_i64)
                .with("ns", ns)
                .with("ew", ew)
                .with("z", 48.0)
                .with("heading", 90.0),
        )
    };
    let carried = |v: Value| v.with("container", me);
    vm.host.items = [
        (10, carried(item("Lead Scarab", 12, 691)).with("stack", 30)),
        (11, carried(item("Iron Scarab", 12, 689)).with("stack", 12)),
        (
            12,
            item("Yumi", 9, 307).with("wielder", me).with("int:5", 980),
        ),
        (
            13,
            item("Small Belt Pouch", 10, 138)
                .with("container", me)
                .with("int:218103812", 12)
                .with("int:218103813", 0),
        ),
        (
            14,
            item("lead scarab", 12, 691)
                .with("container", 13)
                .with("stack", 8),
        ),
        (
            15,
            carried(item("Wand of Frost", 31, 2366))
                .with("spells", Value::List(vec![Value::Int(2136), Value::Int(1)]))
                .with("appraised", true)
                .with("appraised_at", 990.0)
                .with("float:29", 1.05)
                .with("bool:69", true)
                .with("string:16", "Cold to the touch."),
        ),
        (
            20,
            at(land(item("Drudge Skulker", 5, 7), 6.0), 42.45, 33.75)
                .with("monster", true)
                .with("health", Value::map().with("fraction", 0.5)),
        ),
        (
            21,
            at(land(item("Door", 26, 412), 9.0), 42.55, 33.65)
                .with("class", "Door")
                .with("open", true),
        ),
        (
            22,
            at(land(item("Door", 26, 412), 4.0), 42.35, 33.65).with("class", "Door"),
        ),
        (
            23,
            land(item("Chest", 10, 100), 3.0)
                .with("int:218103812", 24)
                .with("int:218103813", 0),
        ),
        (24, land(item("Pyreal", 7, 273), 3.0).with("container", 23)),
    ]
    .into();
    let named = |id: i64, name: &str, base: i64, current: i64| {
        Value::map()
            .with("id", id)
            .with("name", name)
            .with("base", base)
            .with("current", current)
    };
    let spell = |id: i64, name: &str, remaining: f64| {
        Value::map()
            .with("spell", id)
            .with("name", name)
            .with("remaining", remaining)
    };
    let member = |id: i64, name: &str| Value::map().with("id", id).with("name", name);
    let p = std::mem::take(&mut vm.host.world.player);
    vm.host.world.player = p
        .with("combat_mode", 4)
        .with("busy", false)
        .with("vitae", 0.95)
        .with("free_slots", 90)
        .with("int:218103813", 7)
        .with("float:44", 1.25)
        .with("bool:11", true)
        .with("int64:1", 123_456_789)
        .with("string:3", "the Adventurer")
        .with(
            "packs",
            Value::List(vec![
                Value::map()
                    .with("id", me)
                    .with("capacity", 102)
                    .with("used", 12),
                Value::map()
                    .with("id", 13)
                    .with("capacity", 12)
                    .with("used", 1),
            ]),
        )
        .with(
            "skills",
            Value::List(vec![
                named(47, "Missile Weapons", 200, 310).with("training", "specialized"),
                named(31, "Creature Enchantment", 100, 120).with("training", "trained"),
                named(32, "Item Enchantment", 10, 10).with("training", "untrained"),
            ]),
        )
        .with(
            "attributes",
            Value::List(vec![named(1, "Strength", 100, 140)]),
        )
        .with(
            "enchantments",
            Value::List(vec![
                spell(515, "Acid Protection Self I", 80.0),
                spell(2, "Strength Self I", 1800.0),
            ]),
        )
        .with(
            "spell:2",
            Value::map()
                .with("id", 2)
                .with("name", "Strength Self I")
                .with("known", true)
                .with("school", 4)
                .with("difficulty", 100),
        )
        .with(
            "fellowship",
            Value::map()
                .with("name", "Bold")
                .with("leader", me)
                .with("open", false)
                .with("locked", true)
                .with(
                    "members",
                    Value::List(vec![
                        member(me, "Test Toon"),
                        member(77, "Alba"),
                        member(5, "Zed"),
                    ]),
                ),
        )
        .with(
            "game_time",
            Value::map()
                .with("ticks", 1000.0)
                .with("year", 10)
                .with("month", 2)
                .with("day", 6)
                .with("hour", 3)
                .with("is_day", false)
                .with("minutes_until_day", 9.5)
                .with("minutes_until_night", 0),
        )
        .with(
            "session",
            Value::map()
                .with("world", "Frostfell")
                .with("portal_space", false),
        );
    vm
}

/// What each text answers over [`a_game`], as text.
fn read(vm: &mut Vm, texts: &[&str]) -> Vec<String> {
    let list: String = texts.iter().map(|t| format!("[===[{t}]===],")).collect();
    vm.script(&format!(
        r#"
        local X = require("dereth.expr")
        local env = X.env()
        for _, text in ipairs({{ {list} }}) do
            local ok, v = pcall(X.eval, text, env)
            print(ok and X.str(v) or "failed: " .. tostring(v))
        end
        "#
    ))
    .expect("runs")
}

fn each_reads(cases: &[(&str, &str)]) {
    let texts: Vec<&str> = cases.iter().map(|c| c.0).collect();
    let said = read(&mut a_game(), &texts);
    let wrong: Vec<String> = cases
        .iter()
        .zip(&said)
        .filter(|((_, want), got)| want != got)
        .map(|((text, want), got)| format!("{text} is {got}, not {want}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(cases.len(), said.len());
}

#[test]
fn an_items_or_spells_name_in_an_expression_ignores_case() {
    each_reads(&[
        ("getitemcountininventorybyname[LEAD scarab]", "38"),
        ("getinventorycountbyname[lead Scarab]", "38"),
        (
            "wobjectgetname[wobjectfindininventorybyname[iron scarab]]",
            "Iron Scarab",
        ),
        ("wobjectfindininventorybyname[Scarab]", "0"),
        // Part of a spell's name, as RynthAi's reference shows with `acid prot`.
        ("getspellexpirationbyname[acid prot]", "80"),
        ("getspellexpirationbyname[blade prot]", "0"),
        ("getspellexpiration[2]", "1800"),
    ]);
}

#[test]
fn the_weapon_in_hand_is_named_and_a_word_that_is_no_stance_starts_none() {
    each_reads(&[
        ("getequippedweapontype[]", "Missile"),
        ("getequippedweapontype[] == Wand", "False"),
        ("getcombatstate[]", "Missile"),
        ("setcombatstate[Peace]", "True"),
        ("setcombatstate[ MAGIC ]", "True"),
        ("setcombatstate[maigc]", "False"),
        ("setcombatstate[]", "False"),
    ]);
    let mut vm = a_game();
    vm.host.items.remove(&12);
    assert_eq!(read(&mut vm, &["getequippedweapontype[]"]), ["None"]);
}

#[test]
fn a_containers_slots_are_those_of_the_container_given() {
    each_reads(&[
        ("getfreeitemslots[]", "90"),
        ("getfreeitemslots[wobjectgetplayer[]]", "90"),
        (
            "getfreeitemslots[wobjectfindininventorybyname[small belt pouch]]",
            "11",
        ),
        ("getfreeitemslots[wobjectfindbyid[23]]", "23"),
        ("getfreeitemslots[wobjectgetopencontainer[]]", "-1"),
        ("getfreeitemslots[wobjectfindbyid[10]]", "-1"),
        ("getfreecontainerslots[]", "6"),
        ("getfreecontainerslots[wobjectfindbyid[23]]", "-1"),
        ("getcontaineritemcount[]", "12"),
        ("getcontaineritemcount[wobjectfindbyid[13]]", "1"),
        ("getcontaineritemcount[wobjectfindbyid[23]]", "1"),
        ("getcontaineritemcount[wobjectgetopencontainer[]]", "-1"),
    ]);
}

/// A fellowship of three is full only where the server's limit is three; 0 is no limit.
#[test]
fn a_fellowship_is_full_at_the_server_s_limit() {
    for (limit, full) in [(None, "False"), (Some(0), "False"), (Some(3), "True")] {
        let mut vm = a_game();
        let player = std::mem::take(&mut vm.host.world.player);
        let fellowship = player.get("fellowship").clone();
        vm.host.world.player = player.with("fellowship", fellowship.with("limit", limit));
        assert_eq!(read(&mut vm, &["getfellowshipisfull[]"]), [full]);
    }
}

#[test]
fn the_functions_that_read_the_game_answer_as_rynthais_do() {
    each_reads(&[
        ("getitemcountininventorybynamerx[scarab$]", "50"),
        ("getinventorycountbytemplatetype[691]", "38"),
        ("listcount[wobjectfindallinventory[]]", "6"),
        ("listcount[wobjectfindallinventorybyobjectclass[12]]", "3"),
        ("listcount[wobjectfindallinventorybytemplatetype[691]]", "2"),
        ("listcount[wobjectfindallinventorybynamerx[`^iron`]]", "1"),
        ("listcount[wobjectfindall[]]", "11"),
        ("listcount[wobjectfindallbyobjectclass[10]]", "2"),
        ("listcount[wobjectfindallbytemplatetype[412]]", "2"),
        ("listcount[wobjectfindallbynamerx[`scarab|door`]]", "5"),
        ("listcount[wobjectfindalllandscape[]]", "4"),
        ("listcount[wobjectfindalllandscapebyobjectclass[26]]", "2"),
        ("listcount[wobjectfindalllandscapebytemplatetype[412]]", "2"),
        ("listcount[wobjectfindalllandscapebynamerx[skulker]]", "1"),
        (
            "listcount[wobjectfindallbycontainer[wobjectfindbyid[23]]]",
            "1",
        ),
        ("wobjectgetid[wobjectfindnearestmonster[]]", "20"),
        ("wobjectgetid[wobjectfindnearestdoor[]]", "22"),
        ("wobjectgetid[wobjectfindnearestbyobjectclass[26]]", "22"),
        ("wobjectgetid[wobjectfindnearestbytemplatetype[7]]", "20"),
        (
            "wobjectgetid[wobjectfindininventorybytemplatetype[689]]",
            "11",
        ),
        ("wobjectgetid[wobjectfindininventorybynamerx[Frost$]]", "15"),
        ("wobjectgettemplatetype[wobjectfindbyid[20]]", "7"),
        ("wobjectgetobjectclass[wobjectfindbyid[20]]", "5"),
        ("wobjectgetobjclass[wobjectfindbyid[20]]", "5"),
        ("wobjectgetintprop[wobjectfindbyid[12],5]", "980"),
        ("wobjectgetdoubleprop[wobjectfindbyid[15],29]", "1.05"),
        ("wobjectgetboolprop[wobjectfindbyid[15],69]", "True"),
        (
            "wobjectgetstringprop[wobjectfindbyid[15],16]",
            "Cold to the touch.",
        ),
        (
            "wobjectgetstringprop[wobjectfindbyid[15],1]",
            "Wand of Frost",
        ),
        ("wobjectgethealth[wobjectfindbyid[20]]", "0.5"),
        ("wobjectgethealth[0]", "-1"),
        ("wobjectgetisdooropen[wobjectfindbyid[21]]", "True"),
        ("wobjectgetisdooropen[wobjectfindbyid[22]]", "False"),
        ("listcount[wobjectgetspellids[wobjectfindbyid[15]]]", "2"),
        (
            "listcontains[wobjectgetactivespellids[wobjectgetplayer[]],515]",
            "True",
        ),
        ("wobjecthasdata[wobjectfindbyid[15]]", "True"),
        ("wobjecthasdata[wobjectfindbyid[10]]", "False"),
        ("wobjectlastidtime[wobjectfindbyid[15]]", "990"),
        ("wobjectisvalid[wobjectfindbyid[15]]", "True"),
        ("wobjectisvalid[0]", "False"),
        ("getheading[wobjectfindbyid[20]]", "90"),
        ("getheadingto[wobjectfindbyid[20]]", "90"),
        ("getheadingto[wobjectfindbyid[22]]", "180"),
        ("getcharskill_traininglevel[47]", "3"),
        ("getcharskill_base[47]", "200"),
        ("getcharskill_buffed[47]", "310"),
        ("getcharattribute_base[1]", "100"),
        ("getcharattribute_buffed[1]", "140"),
        ("getcharvital_base[1]", "180"),
        ("getcharvital_buffedmax[1]", "200"),
        ("getchardoubleprop[44]", "1.25"),
        ("getcharboolprop[11]", "True"),
        ("getcharquadprop[1]", "123456789"),
        ("getcharstringprop[3]", "the Adventurer"),
        ("vitae[]", "5"),
        ("getbusystate[]", "0"),
        ("getisspellknown[2]", "True"),
        ("getisspellknown[3]", "False"),
        // 120 of Creature Enchantment over 100: 5 more is enough to buff, not 25 to hunt.
        ("getcancastspell_buff[2]", "True"),
        ("getcancastspell_hunt[2]", "False"),
        ("spellname[2]", "Strength Self I"),
        ("getfellowshipstatus[]", "True"),
        ("getfellowshipname[]", "Bold"),
        ("getfellowshipcount[]", "3"),
        (
            "getfellowshipleaderid[] == wobjectgetid[wobjectgetplayer[]]",
            "True",
        ),
        ("getfellowshipisleader[]", "True"),
        ("getfellowshipisopen[]", "False"),
        ("getfellowshiplocked[]", "True"),
        ("getfellowshipisfull[]", "False"),
        ("getfellowshipcanrecruit[]", "True"),
        ("getfellowname[0]", "Alba"),
        ("getfellowid[0]", "77"),
        ("getfellowname[9]", ""),
        ("listgetitem[getfellownames[],2]", "Zed"),
        ("listgetitem[getfellowids[],0]", "5"),
        ("getgameyear[]", "10"),
        ("getgamemonth[]", "2"),
        ("getgamemonthname[getgamemonth[]]", "Seedsow"),
        ("getmonthname[11]", "Wintersebb"),
        ("getgamemonthname[12]", ""),
        ("getgameday[]", "6"),
        ("getgamehour[]", "3"),
        ("getgamehourname[getgamehour[]]", "Foredawn-and-Half"),
        ("getgameticks[]", "1000"),
        ("getisday[]", "False"),
        ("getisnight[]", "True"),
        ("getminutesuntilnight[]", "0"),
        ("getworldname[]", "Frostfell"),
        ("isportaling[]", "False"),
        ("actiontrygiveitem[0,0]", "False"),
        ("actiontryequipanywand[]", "True"),
        ("testquestflag[blankaug]", "False"),
        ("getqueststatus[blankaug]", "1"),
        ("getquestktprogress[blankaug]", "0"),
        ("getquestktrequired[blankaug]", "0"),
    ]);
}

/// Which of `conditions` (each as the reader gives it, `kind, data`) hold in one check of a meta.
fn holding(vm: &mut Vm, before: &str, conditions: &[&str]) -> Vec<bool> {
    use std::fmt::Write as _;
    let mut rules = String::new();
    for c in conditions {
        let _ = write!(
            rules,
            r#"{{ state = "Default", condition = (function() local k, d = {c}
                return {{ kind = k, data = d }} end)(),
                action = {{ kind = "chat_expr", data = {{ e = "`held`" }} }} }},"#
        );
    }
    let said = vm
        .script(&format!(
            r#"
            local M = require("dereth.meta")
            local m = M.load_met({{ rules = {{ {rules} }} }})
            assert(#m.unsupported == 0, m.unsupported[1])
            {before}
            local held = {{}}
            for i, rule in ipairs(m.states.Default) do
                rule[2] = function() held[i] = true end
            end
            m:check()
            for i = 1, #m.states.Default do
                print(held[i] == true)
            end
            "#
        ))
        .expect("runs");
    said.iter().map(|l| l == "true").collect()
}

#[test]
fn each_condition_holds_at_its_own_edge() {
    let cases: &[(&str, bool)] = &[
        (r#""always""#, true),
        (r#""never""#, false),
        // With nothing in them: All holds, Any and Not do not.
        (r#""all", {}"#, true),
        (r#""any", {}"#, false),
        (r#""no", {}"#, false),
        (r#""no", { { kind = "any", data = {} } }"#, true),
        (r#""vital_value_le", { v = "health", n = 150 }"#, true),
        (r#""vital_value_le", { v = "health", n = 149 }"#, false),
        (r#""vital_value_le", { v = "mana", n = -1 }"#, false),
        (r#""vital_percent_ge", { v = "health", p = 75 }"#, true),
        (r#""vital_percent_ge", { v = "mana", p = 13 }"#, false),
        (r#""vitae_ge", 5"#, true),
        (r#""vitae_ge", 6"#, false),
        (r#""burden_ge", 10"#, true),
        (r#""burden_ge", 11"#, false),
        (r#""pack_slots_le", 90"#, true),
        (r#""pack_slots_le", 89"#, false),
        (r#""item_count_ge", { n = "Lead Scarab", c = 38 }"#, true),
        (r#""item_count_ge", { n = "Lead Scarab", c = 39 }"#, false),
        (r#""item_count_le", { n = "Lead Scarab", c = 37 }"#, false),
        (r#""item_count_le", { n = "Gold Scarab", c = 0 }"#, true),
        (r#""spell_time_ge", { sid = 515, sec = 80 }"#, true),
        (r#""spell_time_ge", { sid = 515, sec = 81 }"#, false),
        (r#""spell_time_le", { sid = 515, sec = 80 }"#, true),
        (r#""spell_time_le", { sid = 515, sec = 79 }"#, false),
        // A spell not on the character has no time left.
        (r#""spell_time_le", { sid = 9, sec = 0 }"#, true),
        (r#""spell_time_ge", { sid = 9, sec = 0 }"#, false),
        (
            r#""monster_count_within", { n = "skulker", c = 1, r = 6 }"#,
            true,
        ),
        (
            r#""monster_count_within", { n = "skulker", c = 1, r = 5.9 }"#,
            false,
        ),
        (
            r#""monster_count_within", { n = "banderling", c = 1, r = 60 }"#,
            false,
        ),
        (r#""no_monsters_within", { r = 5.9 }"#, true),
        (r#""no_monsters_within", { r = 6 }"#, false),
        (r#""landblock", 0xA9B40000"#, true),
        (r#""landblock", 0xA9B50000"#, false),
        (r#""landcell", 0xA9B4001C"#, true),
        (r#""landcell", 0xA9B4001D"#, false),
        (r#""vendor_open""#, true),
        (r#""vendor_closed""#, false),
        (r#""route_empty""#, true),
        (r#""need_to_buff""#, false),
        (r#""died""#, false),
        (r#""portal_entered""#, false),
        (r#""portal_exited""#, false),
        (r#""seconds_in_state_ge", 30"#, true),
        (r#""seconds_in_state_ge", 31"#, false),
        (r#""seconds_in_state_persist_ge", 30"#, true),
        (r#""no_kills_for", 0.5"#, true),
        (r#""no_kills_for", 1"#, false),
        (r#""chat_match", "^You (say|think)""#, true),
        (r#""chat_match", "^say""#, false),
        (
            r#""chat_capture", { p = "say, .(?<what>\\w+)", c = "2" }"#,
            true,
        ),
        (
            r#""chat_capture", { p = "say, .(?<what>\\w+)", c = "3;4" }"#,
            false,
        ),
        (r#""expr", { e = "getcharvital_current[1] == 150" }"#, true),
        (r#""expr", { e = "0" }"#, false),
    ];
    let mut vm = a_game();
    let p = std::mem::take(&mut vm.host.world.player);
    vm.host.world.player = p.with("vendor", Value::map().with("name", "Shopkeeper"));
    let texts: Vec<&str> = cases.iter().map(|c| c.0).collect();
    let held = holding(
        &mut vm,
        r#"m:restart_clock()
        m.since = m.since - 30
        m.since_persist = m.since
        m.kill_since = m.kill_since - 30
        m.chat = { "You say, \"hello\"" }
        m.chat_types = { 2 }"#,
        &texts,
    );
    assert_eq!(cases.len(), held.len());
    let wrong: Vec<_> = cases
        .iter()
        .zip(&held)
        .filter(|((_, want), got)| want != *got)
        .map(|((text, _), got)| format!("{text}: {got}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_actions_of_a_rule_do_what_they_name() {
    let said = meta(
        r#"rule("Default", "always", nil, "multiple", {
            { kind = "none" },
            { kind = "return_state" },
            { kind = "set_option", data = { o = "AttackDistance", v = "1+2" } },
            { kind = "set_option", data = { o = "Profile", v = "my loot.utl" } },
            { kind = "get_option", data = { o = "attackdistance", v = "read" } },
            { kind = "watchdog_set", data = { s = "Stuck", r = 5, t = 10 } },
            { kind = "create_view", data = { n = "a", x = "<view title='A'><control progid='x'/></view>" } },
            { kind = "create_view", data = { n = "b", x = "<view title='B'></view>" } },
        }),
        rule("Default", "expr", { e = "uiviewexists[a]" }, "multiple", {
            { kind = "watchdog_clear" },
            { kind = "destroy_view", data = { n = "a" } },
            { kind = "destroy_view", data = { n = "never made" } },
            { kind = "walk", data = { name = "", route = { kind = "once", points = {} } } },
            { kind = "call_state", data = { st = "Sub", ret = "" } },
        }),
        rule("Sub", "always", nil, "destroy_all_views"),
        rule("Sub", "always", nil, "return_state")"#,
        r#"assert(#m.unsupported == 0, m.unsupported[1])
        local rules = m.states.Default
        local clear = rules[2]
        m.states.Default = { rules[1] }
        m:check()
        print(m.state, m.options.attackdistance, m.options.profile, m.vars.read, m.watchdog.state, m.views.a ~= nil)
        m.states.Default, m.ran = { clear }, {}
        m:check()
        print(m.state, m.watchdog, m.views.a, m.walking)
        m:check()
        print(m.state, next(m.views), #m.stack)"#,
    );
    assert_eq!(
        said,
        [
            "Default\t3\tmy loot.utl\t3\tStuck\ttrue",
            "Sub\tnil\tnil\tfalse",
            "Default\tnil\t0"
        ]
    );
}

#[test]
fn a_date_is_written_in_the_format_given() {
    each_reads(&[
        ("getunixtime[]", "1775412541"),
        ("getdatetimeutc[`HH:mm`]", "18:09"),
        ("getdatetimeutc[`hh:mm:ss tt`]", "06:09:01 PM"),
        ("getdatetimeutc[`yyyy-MM-dd`]", "2026-04-05"),
        ("getdatetimeutc[`M/d/yy h:m:s t`]", "4/5/26 6:9:1 P"),
        (
            "getdatetimeutc[`dddd, MMMM d 'at' H\\\\h`]",
            "Sunday, April 5 at 18h",
        ),
        ("getdatetimeutc[HH] >= 18", "True"),
        ("getdatetimeutc[`%H.%M`]", "18.09"),
        ("getdatetimeutc[]", "2026-04-05 18:09:01"),
        ("strlen[getdatetimelocal[`HH:mm:ss`]]", "8"),
    ]);
}

#[test]
fn a_list_kept_for_the_character_is_a_list_again() {
    let mut vm = Vm::new().expect("vm");
    let run = |vm: &mut Vm, text: &str| {
        vm.script(&format!(
            r#"
            local M, X = require("dereth.meta"), require("dereth.expr")
            local m = M.new({{ states = {{ Default = {{}} }} }})
            for text in string.gmatch([==[{text}]==], "[^\n]+") do
                print(X.str(X.eval(text, m.env)))
            end
            "#
        ))
        .expect("runs")
    };
    assert_eq!(
        run(
            &mut vm,
            "setpvar[l, listcreate[a, 5, `x, [y]`]]\nlistadd[getpvar[l], b]\n\
             listcount[getpvar[l]]\n@l{1}+1\nlistpop[@L, 0]\nsetgvar[n, listcreate[listcreate[1,2],3]]\n\
             setpvar[t, `[not closed`]"
        ),
        ["[a,5,x, [y]]", "[a,5,x, [y],b]", "4", "6", "a", "[[1,2],3]", "[not closed"]
    );
    // Another meta, or the client started again.
    assert_eq!(
        run(
            &mut vm,
            "listcount[@l]\nlistgetitem[@l,1]\n@l{2}\nlistcount[&n{0}]\ngetpvar[t]\nlistclear[@l]\nlistcount[@l]"
        ),
        ["3", "x, [y]", "b", "2", "[not closed", "[]", "0"]
    );
}

#[test]
fn what_a_meta_put_off_does_not_run_for_the_next_character() {
    let choose = |text: &str| {
        Value::map()
            .with("kind", "choose")
            .with("name", "m.af")
            .with("text", text)
    };
    let text = "STATE: {Default} ~~ {\n\tIF:\tAlways\n\t\tDO:\tDoExpr {delayexec[500,`echo[late]`]}\n~~ }\n";
    for (clear, said) in [
        (Value::map().with("kind", "clear"), Vec::<String>::new()),
        (
            Value::map().with("kind", "clear").with("unloaded", true),
            vec!["late".to_owned()],
        ),
    ] {
        let mut r = Runner::new().expect("runner");
        r.poll(vec![choose(text)], false).expect("chosen");
        r.poll(Vec::new(), true).expect("turned on");
        let put_off = r.timers();
        r.poll(vec![clear], false).expect("cleared");
        r.host.console.clear();
        r.timer(put_off).expect("due");
        assert_eq!(r.host.console, said);
    }
}

#[test]
fn rules_edited_while_a_call_is_out_keep_the_state_it_returns_to() {
    let rules = |text: &str| {
        let metafile = pyreal_plugin_host::automation::metas::parse(text).expect("reads");
        Value::map().with("kind", "rules").with("meta", metafile)
    };
    let sub = "STATE: {Sub} ~~ {\n\tIF:\tExpr {getvar[go]}\n\t\tDO:\tReturn\n~~ }\n";
    let text = format!(
        "STATE: {{Default}} ~~ {{\n\tIF:\tAlways\n\t\tDO:\tCallState {{Sub}} {{Default}}\n~~ }}\n{sub}"
    );
    let mut r = Runner::new().expect("runner");
    let ask = Value::map()
        .with("kind", "choose")
        .with("name", "m.af")
        .with("text", text.as_str());
    r.poll(vec![ask], false).expect("chosen");
    r.poll(Vec::new(), true).expect("turned on");
    // The meta's own timer is the last one set.
    let timer = r.timers();
    let edited = sub.replace("getvar[go]", "1");
    r.poll(vec![rules(&edited)], true).expect("edited");
    r.timer(timer).expect("a check");
    for _ in 0..3 {
        r.poll(Vec::new(), true).expect("a poll");
    }
    let seen = r.host.published.clone().expect("published");
    assert_eq!(seen.get("state").as_str(), Some("Default"), "{seen:?}");
}

#[test]
fn rynthais_loot_words_in_a_metas_line_reach_the_automation() {
    let mut vm = Vm::new().expect("vm");
    let said = vm
        .script(
            r#"
            local B = require("dereth.botwords")
            for _, line in ipairs({ "/ra loot mode rares", "/ra loot why", "/RA Loot Today" }) do
                local out = "answered"
                B.run(line, { note = function(text) out = text end })
                print(out)
            end
            "#,
        )
        .expect("runs");
    assert_eq!(said, ["answered"; 3]);
    // An item to take waits for its corpse or chest to open, and is told once none has.
    for line in ["/ra loot Pyreal", "/mt loot why"] {
        let said = vm
            .script(&format!(
                r#"require("dereth.botwords").run("{line}", {{ note = function(text) print(text) end }})"#
            ))
            .expect("runs");
        assert!(said.is_empty(), "{line}: {said:?}");
        assert_eq!(
            vm.last_timer_after(9.0).expect("waits"),
            [format!(
                "{line}: no corpse or chest opened within 8 seconds."
            )]
        );
    }
}

// Random runs ------------------------------------------------------------------------------------

/// A small random source (splitmix64), the same from one run to the next.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n as u64).unwrap_or(0)
    }
    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }
}

/// The operators by how tightly they bind, loosest first (`ExpressionEngine.cs`, `Parser`).
const LEVELS: &[&[&str]] = &[
    &["||"],
    &["&&"],
    &["|"],
    &["^"],
    &["&"],
    &["==", "!="],
    &["<", "<=", ">", ">="],
    &["<<", ">>"],
    &["+", "-"],
    &["*", "/", "%"],
];

/// RynthAi's value of `a op b`; none past what a double and a 64-bit whole number both hold.
fn model(op: &str, a: f64, b: f64) -> Option<f64> {
    const WHOLE: f64 = 9_007_199_254_740_992.0;
    let bit = |f: fn(i64, i64) -> i64| {
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        (a.abs() < WHOLE && b.abs() < WHOLE)
            .then(|| f(a as i64, b as i64) as f64)
            .filter(|v| v.abs() < WHOLE)
    };
    let truth = |v: bool| Some(f64::from(u8::from(v)));
    match op {
        "||" => truth(a != 0.0 || b != 0.0),
        "&&" => truth(a != 0.0 && b != 0.0),
        "|" => bit(|a, b| a | b),
        "^" => bit(|a, b| a ^ b),
        "&" => bit(|a, b| a & b),
        "==" => truth(a == b),
        "!=" => truth(a != b),
        "<" => truth(a < b),
        "<=" => truth(a <= b),
        ">" => truth(a > b),
        ">=" => truth(a >= b),
        "<<" => bit(|a, b| a.wrapping_shl(u32::try_from(b & 63).unwrap_or(0))),
        ">>" => bit(|a, b| a >> (b & 63)),
        "+" => Some(a + b),
        "-" => Some(a - b),
        "*" => Some(a * b),
        "/" => Some(if b == 0.0 { 0.0 } else { a / b }),
        "%" => Some(if b == 0.0 { 0.0 } else { a % b }),
        _ => None,
    }
}

/// A random sum, its text (bracketed only where it must be, so the levels are put to the test) and
/// value, and the level it is at.
fn sum(rng: &mut Rng, depth: usize) -> Option<(String, f64, usize)> {
    if depth == 0 || rng.below(5) == 0 {
        let v = [0.0, 1.0, 2.0, 3.0, 5.5, 7.0, 10.0, 0.25, 63.0, 255.0][rng.below(10)];
        return Some(match rng.below(6) {
            0 => (format!("-{v}"), -v, LEVELS.len()),
            1 => (format!("~{v}"), -v.trunc() - 1.0, LEVELS.len()),
            _ => (format!("{v}"), v, LEVELS.len()),
        });
    }
    let level = rng.below(LEVELS.len());
    let op = rng.pick(LEVELS[level]);
    let (l, a, at) = sum(rng, depth - 1)?;
    let (r, b, bt) = sum(rng, depth - 1)?;
    let l = if at < level { format!("({l})") } else { l };
    let r = if bt <= level { format!("({r})") } else { r };
    let space = rng.pick(&["", " ", "  "]);
    Some((format!("{l}{space}{op}{space}{r}"), model(op, a, b)?, level))
}

#[test]
fn random_sums_come_out_as_rynthais_parser_reads_them() {
    let mut rng = Rng(0x5EED_0001);
    let mut cases = Vec::new();
    while cases.len() < 4000 {
        let depth = 1 + rng.below(4);
        if let Some((text, v, _)) = sum(&mut rng, depth) {
            cases.push((text, v));
        }
    }
    let mut vm = Vm::new().expect("vm");
    // Constants a chunk holds are limited, so the texts go as one string.
    let joined = cases
        .iter()
        .map(|(t, _)| t.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let said = vm
        .script(&format!(
            "local X = require('dereth.expr')\n\
             for t in string.gmatch([=[{joined}]=], '[^\\n]+') do\n\
             local v = X.eval(t)\n\
             if type(v) == 'boolean' then v = v and 1 or 0 end\n\
             print(string.format('%.17g', v))\n\
             end"
        ))
        .expect("runs");
    assert_eq!(said.len(), cases.len());
    let wrong: Vec<String> = cases
        .iter()
        .zip(&said)
        .filter(|((_, want), got)| {
            let got: f64 = got.parse().unwrap_or(f64::NAN);
            // NaN is wrong too.
            got.is_nan() || (got - want).abs() > want.abs() * 1e-12
        })
        .map(|((text, want), got)| format!("{text} is {want}, not {got}"))
        .collect();
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Text of the language's own pieces in no order.
fn garbage(rng: &mut Rng, functions: &[String]) -> String {
    const PIECES: &[&str] = &[
        "(",
        ")",
        "[",
        "]",
        "{",
        "}",
        ",",
        ";",
        ":",
        "`",
        "\\",
        "$",
        "@",
        "&",
        "#",
        "~",
        "!",
        "+",
        "-",
        "*",
        "/",
        "%",
        "=",
        "==",
        "&&",
        "||",
        "<<",
        ">>",
        "<",
        "|",
        "^",
        " ",
        "$a",
        "@b",
        "&c",
        "$a=",
        "0",
        "1",
        "-1",
        "1e308",
        "0x10",
        "9999999999999",
        ".5",
        "nan",
        "inf",
        "abc",
        "two words",
        "true",
        "\u{e9}",
        "listcreate[1,2,3]",
        "`$1+1`",
        "getvar[a]",
        "{0}",
        "{-1:}",
        "1/0",
    ];
    let mut out = String::new();
    for _ in 0..=rng.below(14) {
        if rng.below(5) == 0 {
            out.push_str(&functions[rng.below(functions.len())]);
            out.push('[');
        } else {
            out.push_str(rng.pick(PIECES));
        }
    }
    out
}

/// Every function's name.
fn functions(vm: &mut Vm) -> Vec<String> {
    let f = vm
        .run(Value::map().with("kind", "functions"))
        .expect("functions");
    f.get("names")
        .as_list()
        .expect("a list")
        .iter()
        .filter_map(|n| n.as_str().map(str::to_owned))
        .collect()
}

/// The lines among `texts` whose evaluation fails for a reason of the engine's own making, a slip
/// in its code rather than a refusal in words.
fn slips(vm: &mut Vm, texts: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for chunk in texts.chunks(500) {
        out.extend(
            vm.script(&format!(
                r#"local X = require("dereth.expr")
                local env = X.env()
                for t in string.gmatch([===============[{}]===============], "[^\n]+") do
                    local ok, v = pcall(X.eval, t, env)
                    local said = ok and X.str(v) or tostring(v)
                    if not ok and (string.find(said, "attempt to", 1, true) or string.find(said, "invalid", 1, true)
                        or string.find(said, "missing argument", 1, true) or string.find(said, "%[string")) then
                        print("SLIP " .. t .. "  ->  " .. said)
                    end
                end"#,
                chunk.join("\n")
            ))
            .expect("the engine stands")
            .into_iter()
            .filter(|l| l.starts_with("SLIP ")),
        );
    }
    out
}

#[test]
fn random_text_never_trips_the_expression_engine() {
    let mut vm = Vm::new().expect("vm");
    let names = functions(&mut vm);
    let mut rng = Rng(0x5EED_0002);
    let texts: Vec<String> = (0..5_000).map(|_| garbage(&mut rng, &names)).collect();
    let said = slips(&mut vm, &texts);
    assert!(
        said.is_empty(),
        "{} slips:\n{}",
        said.len(),
        said.join("\n")
    );
}

#[test]
fn every_function_takes_any_argument() {
    const ARGS: &[&str] = &[
        "",
        "0",
        "1",
        "-1",
        "2.5",
        "1e30",
        "-1e30",
        "1/0",
        "nan",
        "inf",
        "abc",
        "``",
        "`two words`",
        "`(`",
        "\u{e9}",
        "true",
        "getvar[none]",
        "listcreate[]",
        "listcreate[3,1,b]",
        "listcreate[listcreate[1],2]",
        "dictcreate[a,1]",
        "stopwatchcreate[]",
        "coordinateparse[1N,2E]",
        "wobjectgetplayer[]",
        "`$1`",
        "`1+`",
        "N2",
        "`0.00`",
        "health",
    ];
    let mut vm = Vm::new().expect("vm");
    let names = functions(&mut vm);
    let mut rng = Rng(0x5EED_0003);
    let mut texts = Vec::new();
    for name in &names {
        // A run of its own text with no end is another test's.
        for a in ARGS {
            texts.push(format!("{name}[{a}]"));
            for _ in 0..4 {
                let (b, c) = (rng.pick(ARGS), rng.pick(ARGS));
                texts.push(format!("{name}[{a},{b}]"));
                texts.push(format!("{name}[{a},{b},{c}]"));
            }
        }
    }
    let said = slips(&mut vm, &texts);
    assert!(
        said.is_empty(),
        "{} slips:\n{}",
        said.len(),
        said.join("\n")
    );
}

/// A random condition or action in the reader's shape, as a table's text.
fn part(rng: &mut Rng, depth: usize, action: bool) -> String {
    const STATES: &[&str] = &["Default", "default", "A", "B", "c", "C", "Gone", ""];
    const EXPRS: &[&str] = &[
        "setvar[n,getvar[n]+1]",
        "$n%2==0",
        "$n>3 && setvar[n,0]",
        "exec[`1+`]",
        "1/0",
        "$l=listcreate[1,2]",
        "vtsetmetastate[A]",
        "vtsetmetastate[b] || 1",
        "listadd[$l,$n]",
        "getregexmatch[`a`,`(`]",
        "1+",
        "nosuch[1]",
        "isportaling[]",
        "@k=@k+1",
        "$n",
    ];
    let state = |rng: &mut Rng| format!("{:?}", rng.pick(STATES));
    let expr = |rng: &mut Rng| format!("{{ e = {:?} }}", rng.pick(EXPRS));
    let many = |rng: &mut Rng| {
        let parts: Vec<String> = (0..rng.below(4))
            .map(|_| part(rng, depth - 1, action))
            .collect();
        format!("{{ {} }}", parts.join(", "))
    };
    let (kind, data) = if action {
        match rng.below(if depth == 0 { 9 } else { 12 }) {
            0 => ("none", "nil".to_owned()),
            1 | 2 => ("set_state", state(rng)),
            3 => {
                let (st, ret) = (state(rng), state(rng));
                ("call_state", format!("{{ st = {st}, ret = {ret} }}"))
            }
            4 => ("return_state", "nil".to_owned()),
            5 => ("expr", expr(rng)),
            6 => ("chat_expr", expr(rng)),
            7 => {
                let s = state(rng);
                ("watchdog_set", format!("{{ s = {s}, r = 5, t = 0.1 }}"))
            }
            8 => (
                "set_option",
                "{ o = \"EnableCombat\", v = \"$n\" }".to_owned(),
            ),
            _ => ("multiple", many(rng)),
        }
    } else {
        match rng.below(if depth == 0 { 6 } else { 10 }) {
            0 | 1 => ("always", "nil".to_owned()),
            2 => ("never", "nil".to_owned()),
            3 => ("seconds_in_state_ge", rng.below(3).to_string()),
            4 | 5 => ("expr", expr(rng)),
            6 | 7 => ("all", many(rng)),
            8 => ("any", many(rng)),
            _ => ("no", many(rng)),
        }
    };
    format!("{{ kind = {kind:?}, data = {data} }}")
}

#[test]
fn random_metas_neither_stop_nor_grow() {
    let mut rng = Rng(0x5EED_0004);
    let mut vm = Vm::new().expect("vm");
    for n in 0..100 {
        let rules: Vec<String> = (0..1 + rng.below(12))
            .map(|_| {
                let state = rng.pick(&["Default", "A", "a", "B", "C"]);
                let (c, a) = (part(&mut rng, 4, false), part(&mut rng, 3, true));
                format!("{{ state = {state:?}, condition = {c}, action = {a} }}")
            })
            .collect();
        let said = vm
            .script(&format!(
                r#"
                local M = require("dereth.meta")
                local entered, told = 0, 0
                local m = M.load_met({{ rules = {{ {} }} }}, {{ engine = {{
                    command = function() return true end,
                    set_option = function() end,
                    note = function() told = told + 1 end,
                }} }})
                m:on_state(function() entered = entered + 1 end)
                local worst = 0
                for i = 1, 200 do
                    local before = entered
                    m:check()
                    assert(m.states[m.state] ~= nil, "in no state: " .. tostring(m.state))
                    assert(#m.stack <= 1024, "calls")
                    worst = math.max(worst, entered - before)
                    if i % 50 == 0 then
                        m:stop()
                        m:start()
                    end
                end
                m:stop()
                -- One rule changes the state in a check, however many times its own parts do.
                assert(worst <= 64, "state changes in one check: " .. worst)
                assert(not m:running() and m.watchdog == nil)
                "#,
                rules.join(", ")
            ))
            .unwrap_or_else(|e| panic!("meta {n}: {e}\n{}", rules.join("\n")));
        assert!(said.len() <= 64, "meta {n}: {} lines", said.len());
        vm.host.clock += 1.0;
    }
}
