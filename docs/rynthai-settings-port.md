# RynthAi's Settings in Pyreal

Written by the `rynth_settings` window's audit from the tables the window draws from, so it matches the window: do not edit it by hand. A row is ported when it is bound to a Pyreal setting that the window reads and writes live. Every other row is drawn greyed with Not ported yet, and the sentence below says what Pyreal is missing. Stable releases, built without the `rynth-unported` feature, leave those rows and the counts out (RELEASING.md).

303 of 303 settings are ported; 0 are not.

| Tab | Ported | Settings |
| --- | --- | --- |
| Interface | 15 | 15 |
| Game Client | 1 | 1 |
| Hotkeys | 1 | 1 |
| General | 23 | 23 |
| Recharge | 16 | 16 |
| Combat | 60 | 60 |
| Spell Combat | 23 | 23 |
| Ranges | 7 | 7 |
| Navigation | 43 | 43 |
| Buffing | 38 | 38 |
| Looting | 42 | 42 |
| Inventory | 16 | 16 |
| Vendoring | 15 | 15 |
| Diagnostics | 3 | 3 |

## Interface (15 of 15 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Look: Theme | Choice of RynthCore, (presets and saved schemes), Custom, default RynthCore | yes | RynthSuite's Theme. Pyreal's Theme takes its colors from Pyreal's color scheme. Custom draws RynthSuite in the colors below. Kept on this PC. |
| Look: Accent | Color, default #5BD6C8 | yes | RynthSuite's Custom color: accent. Type a color as #RRGGBB. Used while the Theme is Custom, and kept on this PC. |
| Look: Highlight | Color, default #E8B23C | yes | RynthSuite's Custom color: highlight. Type a color as #RRGGBB. Used while the Theme is Custom, and kept on this PC. |
| Look: Background | Color, default #101820 | yes | RynthSuite's Custom color: background. Type a color as #RRGGBB. Used while the Theme is Custom, and kept on this PC. |
| Look: Title bars | Color, default #1A2733 | yes | RynthSuite's Custom color: title bars. Type a color as #RRGGBB. Used while the Theme is Custom, and kept on this PC. |
| Look: Buttons | Color, default #22303D | yes | RynthSuite's Custom color: buttons. Type a color as #RRGGBB. Used while the Theme is Custom, and kept on this PC. |
| Look: Borders | Color, default #3A4B5C | yes | RynthSuite's Custom color: borders. Type a color as #RRGGBB. Used while the Theme is Custom, and kept on this PC. |
| Look: Text | Color, default #D8E1E8 | yes | RynthSuite's Custom color: text. Type a color as #RRGGBB. Used while the Theme is Custom, and kept on this PC. |
| Look: Muted text | Color, default #8497A8 | yes | RynthSuite's Custom color: muted text. Type a color as #RRGGBB. Used while the Theme is Custom, and kept on this PC. |
| Look: Reset Colors | Button "Use RynthCore's" | yes | sets the Custom colors to the color scheme's. Sets the Custom colors to the ones Pyreal's color scheme gives. |
| Text Size (in-game panels): All Panels | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | yes | Pyreal Options: Interface Scale. Pyreal's Interface Scale: the size of every window and the HUD together, in the steps the game window's size allows. |
| Your Vitals: Lock your vitals plate | On/off, default on | yes | the HUD Layout window. Off opens Pyreal's HUD Layout window, where every HUD element can be moved. On saves the layout and closes it. |
| Window Layout: Remember Open Windows and Positions | On/off, default on | yes | the Settings window's Interface page: Remember Open Windows and Positions. Kept on this PC. Popped-out windows and the RynthAi dashboard keep their own places. |
| Window Layout: Reset This Character's Layout | Button "Reset..." | yes | opens the HUD Layout window. Opens Pyreal's HUD Layout window: Default there puts the HUD back, then Save. |
| Window Layout: Bring Windows Back | Button "Bring here" | yes | docks every popped-out panel. Docks every popped-out panel back into the game window. |

## Game Client (1 of 1 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Performance: Low-Power Background Mode | On/off, default off | yes | the Low-Power Mode switch. The card stays until you press its Leave Low-Power Mode button. |

## Hotkeys (1 of 1 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Hotkeys | Hotkeys editor | yes | Pyreal's own hotkeys. Kept in hotkeys.txt in Pyreal's settings folder for every character on this PC, in RynthCore's own format, so a copy of RynthCore's file works here. The actions Pyreal can't do are kept in the file and never fire, and RynthCore's one-touch heal keys on F6, F7 and F8 are not added. |

## General (23 of 23 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Starting Up: Patrol On Login | On/off, default off | yes | Where to Hunt: patrol on login. As in RynthAi, one or the other with Hunt On Login: ticking it clears Hunt On Login. |
| Starting Up: Hunt On Login | On/off, default off | yes | Where to Hunt: on login. An area hunt with Auto-Combat starts at login. As in RynthAi, it doesn't start in a dungeon, and ticking it clears Patrol On Login. |
| Between Fights: Peace Mode When Idle | On/off, default off | yes | Auto-Combat (combat.peace_when_idle). With Auto-Combat on, peace mode two seconds after the last fight. On until turned off. |
| Between Fights: Weapons Back After Heals | On/off, default off | yes | Auto-Heal (heal.weapons_back). Auto-Heal's: the weapons held last in a melee or missile stance go back after its own heal, restam or remana spell, a second on, with nothing to fight. It gives up after 15 seconds. |
| Between Fights: Keep Hunting After Death | On/off, default off | yes | the Keep Hunting While I Am Away switch. Pyreal's Keep Hunting While I Am Away, for any hunt: after a death it waits for the respawn and the buffs, takes the corpse back and goes back to where the hunt began. |
| Safety Stops: Escape Acid and Lava | On/off, default on | yes | Staying Safe (safe.escape_hazards). A hunt walks back out of lava and acid. |
| Safety Stops: Stop Macro On Death | On/off, default off | yes | Staying Safe: after a death is Stop. Off, after a death the run rebuffs, goes back and takes the corpse back. |
| Safety Stops: Leave Game On Death | Choice of Off, Log out, Exit the game, default Off | yes | Staying Safe (safe.leave_on_death). Log out also ticks Stop Macro On Death and logs out at least a minute after the stop. Exit the game does the same and then closes the game. That log out follows other stops you didn't ask for too. |
| Safety Stops: Stop Macro On No Components | On/off, default off | yes | Staying Safe (safe.components_stop). Stops automation after 3 refusals for missing components within a minute, or when a component carried at the start runs out. Off until turned on. |
| Safety Stops: Recall When Low On Components | On/off, default off | yes | Keep Hunting's recalls (recall.low_components) |
| Safety Stops: Low Tapers At | Whole number 0 to 500, default 10 | yes | Keep Hunting's recalls (recall.low_tapers) |
| Safety Stops: Low Scarabs At | Whole number 0 to 50, default 2 | yes | Keep Hunting's recalls (recall.low_scarabs) |
| Safety Stops: Stop Macro When Pack Full | On/off, default off | yes | Staying Safe (safe.pack_full_stops). Stops the run when the packs are full and Auto-Sell is off or can't sell. Off, only looting stops. |
| On Death: Recall On Death | Choice of Off, Cast a recall spell, Use a recall item, default Off | yes | Keep Hunting's recalls (recall.after_death). The way back to the hunt after a death. |
| On Death: Recall Spell | Choice of Primary Portal Recall (48), default Primary Portal Recall (48) | yes | Keep Hunting's recalls (recall.spell) |
| On Death: Recall Item | Text, default empty | yes | Keep Hunting's recalls (recall.item). The item's name, or a part of it, as your packs show it. |
| Fellowship: Auto Fellowship Management | On/off, default off | yes | Fellowship management (fellow.manage). Only the setting below uses it. No one is invited or dismissed. Off until turned on. |
| Fellowship: Open fellowship on create | On/off, default on | yes | Fellowship management (fellow.open_on_create). A fellowship a meta creates is opened once you lead it. |
| Chat Messages: Show Loot Pickups | On/off, default off | yes | The engine (chat.loot_pickups). Off by default in Pyreal, whose chat had none of these lines. |
| Chat Messages: Show Loot Rule | On/off, default off | yes | The engine (chat.loot_rule). Shown only with Show Loot Details on too, as RynthAi has it. Off by default in Pyreal. |
| Chat Messages: Show Loot Details | On/off, default off | yes | The engine (chat.loot_details). Off by default in Pyreal. |
| Chat Messages: Show Casting | On/off, default off | yes | The engine (chat.casting). Auto-Buff's buffs and Auto-Combat's debuffs. |
| Chat Messages: Show Progress Notes | On/off, default off | yes | The engine (chat.progress). Off by default in Pyreal. |

## Recharge (16 of 16 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| In Combat with a Target within Monster Range: Heal At | Whole number 0 to 100, default 60 | yes | the dashboard's heal-at |
| In Combat with a Target within Monster Range: Re-stam At | Whole number 0 to 100, default 30 | yes | the dashboard's restam-at |
| In Combat with a Target within Monster Range: Re-stam To | Whole number 0 to 100, default 0 | yes | the dashboard's restam-to |
| In Combat with a Target within Monster Range: Get Mana At | Whole number 0 to 100, default 40 | yes | the dashboard's get-mana-at |
| Idle Top-Off with No Targets in Range: Top HP | Whole number 0 to 100, default 95 | yes | the dashboard's top-hp |
| Idle Top-Off with No Targets in Range: Top Stam | Whole number 0 to 100, default 95 | yes | the dashboard's top-stam |
| Idle Top-Off with No Targets in Range: Top Mana | Whole number 0 to 100, default 95 | yes | the dashboard's top-mana |
| Kits & Potions: Use Potions | On/off, default on | yes | Auto-Heal (heal.use_potions). Off, Auto-Heal drinks no potion for any vital. |
| Kits & Potions: Make Field Rations Below | Whole number 0 to 100, default 5 | yes | Auto-Buff (buff.make_rations_below). Auto-Buff cooks them with the Cooking Pot, as RynthAi, while Auto-Buff is on and out of a fight. |
| Kits & Potions: Use Kits In Magic Mode | On/off, default on | yes | Auto-Heal (heal.kits_in_magic). Off, in the magic stance the next way of healing goes. |
| Kits & Potions: Peace Mode For Kits | On/off, default off | yes | Auto-Heal (heal.peace_for_kits). As in RynthAi, the stance stays while combat holds it because no heal is landing. |
| Kits & Potions: Emergency Heal At | Whole number 0 to 100, default 30 | yes | the dashboard's emergency-heal-at |
| Kits & Potions: Stamina To Health At | Whole number 0 to 100, default 30 | yes | the dashboard's stamina-to-health-at |
| Kits & Potions: Stamina To Health Min Stamina | Whole number 0 to 100, default 20 | yes | the dashboard's stamina-to-health-min-stamina |
| Kits & Potions: Kit Min Success % | Whole number 0 to 100, default 70 | yes | Auto-Heal (heal.min_chance). As in RynthAi, a healing kit is used only when its chance to work reaches this. Stamina kits have their own line. |
| Kits & Potions: Stamina Kit Min Success % | Whole number 0 to 100, default 70 | yes | Auto-Heal (heal.stamina_kit_min_chance). As in RynthAi, a stamina kit whose chance to work is under this is never used. |

## Combat (60 of 60 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Attack Power & Height: Use Recklessness | On/off, default off | yes | Auto-Combat (combat.recklessness) |
| Attack Power & Height: Melee Auto Power | On/off, default on | yes | Auto-Combat (combat.melee_auto) |
| Attack Power & Height: Melee Power % | Whole number 0 to 100, default -1 | yes | Auto-Combat (combat.melee_power) |
| Attack Power & Height: Melee Attack Height | Choice of Low, Medium, High, default Medium | yes | Auto-Combat (combat.melee_height) |
| Attack Power & Height: Missile Auto Power | On/off, default on | yes | Auto-Combat (combat.missile_auto) |
| Attack Power & Height: Missile Power % | Whole number 0 to 100, default -1 | yes | Auto-Combat (combat.missile_power) |
| Attack Power & Height: Missile Attack Height | Choice of Low, Medium, High, default Medium | yes | Auto-Combat (combat.missile_height) |
| Attack Power & Height: Dirty Fighting rotation | On/off, default off | yes | Auto-Combat (combat.dirty_fighting) |
| Attack Power & Height: Effect order | Choice of 15 choices, default High, Medium, Low | yes | Auto-Combat (combat.dirty_order) |
| Attack Power & Height: Then attack | Choice of Attack Height setting, Low, Medium, High, default Attack Height setting | yes | Auto-Combat (combat.dirty_then) |
| Variable Power (monster rules): Variable Min % | Whole number 0 to 100, default 50 | yes | Auto-Combat (combat.varied_min) |
| Variable Power (monster rules): Variable Max % | Whole number 0 to 100, default 100 | yes | Auto-Combat (combat.varied_max) |
| Targeting: Targeting | Choice of Lowest health, Closest, Farthest, Least turning, default Lowest health | yes | Auto-Combat (combat.ranking). The ways of choosing among monsters of one priority. The last is Pyreal's own. |
| Targeting: Target Lock | On/off, default on | yes | Auto-Combat (combat.target_lock) |
| Targeting: Fight selected monster first | On/off, default off | yes | Auto-Combat (combat.selected_first). It is fought ahead of every priority, out to the disengage range. |
| Targeting: Melee through walls | On/off, default on | yes | Auto-Combat (combat.melee_through_walls) |
| Targeting: No melee on monsters in lava or acid | On/off, default on | yes | Auto-Combat (combat.melee_off_hazards). Pyreal's own. |
| Targeting: Debuff every monster in range before attacking | On/off, default off | yes | Auto-Combat (combat.debuff_all) |
| Targeting: Attempts Before Blacklist | Whole number 1 to 20, default 3 | yes | Auto-Combat (combat.tries). Attacks that do nothing before the monster is left alone for the time below. |
| Targeting: Blacklist Timeout (sec) | Whole number 5 to 120, default 30 | yes | Auto-Combat (combat.unreached_seconds) |
| Targeting: No Progress Timeout (sec) | Whole number 0 to 300, default 0 | yes | Auto-Combat (combat.give_up_seconds). 0 never gives up; any other value is ten seconds at the least. |
| Targeting: Cast Settle (ms) | Whole number 500 to 5000, default 1500 | yes | Auto-Combat (combat.attack_settle_ms). How long an attack is given to show its effect before it counts as doing nothing. |
| Weapon Swaps: Weakness Swap Min Gain % | Whole number 0 to 200, default 20 | yes | Auto-Combat (combat.swap_gain_percent) |
| Weapon Swaps: Slayer Must Match Element | On/off, default off | yes | Auto-Combat (combat.slayer_element) |
| Weapon Swaps: No Swap Under Target Health % | Whole number 0 to 100, default 25 | yes | Auto-Combat (combat.keep_weapon_under_percent) |
| Weapon Swaps: Wait After Target Switch (ms) | Whole number 0 to 3000, default 750 | yes | Auto-Combat (combat.switch_wait_ms). The attack waits with the swap. |
| Weapon Swaps: Off-hand Default | Choice of Auto, Shield, Weapon, None, default Auto | yes | Auto-Combat (combat.off_hand) |
| Line Of Sight: Enable Raycasting | On/off, default on | yes | Auto-Combat (combat.sight). Pyreal looks for anything between you and a monster. Off, every monster counts as in sight. |
| Line Of Sight: Show Line of Sight | On/off, default off | yes | the line of sight drawn to the combat target. Pyreal paints a line to the combat target on the ground, green when clear and red when blocked. Lines to Other Monsters draws the others'. |
| Line Of Sight: Lines to Other Monsters | On/off, default off | yes | the lines of sight drawn to the other monsters |
| Line Of Sight: Use Arcs for Missile LoS | On/off, default off | yes | Auto-Combat (combat.missile_arcs). On in Pyreal until turned off. |
| Line Of Sight: Bow | Number 10 to 60, default 25 | yes | Auto-Combat (combat.bow_speed) |
| Line Of Sight: Crossbow | Number 10 to 80, default 40 | yes | Auto-Combat (combat.crossbow_speed) |
| Line Of Sight: Atlatl | Number 10 to 60, default 22 | yes | Auto-Combat (combat.thrown_speed). Atlatls and every other thrown weapon. |
| Line Of Sight: Magic Arc | Number 10 to 60, default 40 | yes | Auto-Combat (combat.arc_speed) |
| Line Of Sight: Arrow Arc Height | Number 0 to 3, default 0.5 | yes | Auto-Combat (combat.arrow_arc_height). RynthAi's Arc Clearance. Short shots that hardly rise are judged by the straight line. |
| Line Of Sight: Arrow Arc Length | Number 0 to 200, default 0 | yes | Auto-Combat (combat.arrow_arc_length). Pyreal's own. |
| Line Of Sight: Spell Arc Height | Number 0 to 3, default 0 | yes | Auto-Combat (combat.spell_arc_height). Pyreal's own. |
| Line Of Sight: Spell Arc Length | Number 0 to 200, default 0 | yes | Auto-Combat (combat.spell_arc_length). Pyreal's own. |
| Line Of Sight: LoS Debug Log | On/off, default off | yes | Auto-Combat (combat.los_log). Each monster a missile or an arc spell can't reach is written to the Raycast category's trace and the character's log, with what stands in the way, once each time that changes. |
| Hitting the Environment: Missile Response | Choice of Off, Move closer, New target, Move closer, then new target, default Off | yes | Auto-Combat (combat.env_missile). Off leaves Pyreal's own rule: a monster that no arrow, bolt or spell reaches in three tries is left for 30 seconds. |
| Hitting the Environment: Magic Response | Choice of Off, Move closer, New target, Move closer, then new target, default Off | yes | Auto-Combat (combat.env_magic). The server says nothing of a spell that stops at a wall, so a spell that brings no hit, resist or evade counts as one. |
| Hitting the Environment: Hits to trip | Whole number 1 to 10, default 2 | yes | Auto-Combat (combat.env_hits) |
| Hitting the Environment: Window (s) | Whole number 5 to 120, default 20 | yes | Auto-Combat (combat.env_window) |
| Hitting the Environment: Move closer by (m) | Whole number 1 to 30, default 6 | yes | Auto-Combat (combat.env_step) |
| Hitting the Environment: Closest (m) | Whole number 1 to 30, default 3 | yes | Auto-Combat (combat.env_closest) |
| Hitting the Environment: Skip target (s) | Whole number 5 to 300, default 30 | yes | Auto-Combat (combat.env_skip) |
| Missile Ammo Crafting: Enable Missile Crafting | On/off, default on | yes | Auto-Combat (combat.missile_crafting). When the launcher in hand has nothing to shoot, it makes ammunition from the bundles carried. |
| Missile Ammo Crafting: Ammo to Make | Choice of 49 choices, default Highest available | yes | Auto-Combat (combat.ammo_kind) |
| Missile Ammo Crafting: Make Ammo When Low | On/off, default off | yes | Auto-Combat (combat.make_ammo_when_low) |
| Missile Ammo Crafting: When Fewer Than | Whole number 1 to 5000, default 100 | yes | Auto-Combat (combat.make_ammo_below) |
| Missile Ammo Crafting: Make Up To | Whole number 1 to 10000, default 500 | yes | Auto-Combat (combat.make_ammo_up_to) |
| Missile Ammo Crafting: Make Ammo Now | Button "Make Now" | yes | sends Auto-Combat a command. Auto-Combat says in chat whether it starts. |
| Missile Ammo Crafting: Stop Making Ammo | Button "Stop" | yes | sends Auto-Combat a command |
| Missile Ammo Crafting: Ammo Status | Button "Say It" | yes | sends Auto-Combat a command |
| Pull Away (Kite): Pull Distance (m) | Whole number 3 to 100, default 20 | yes | Auto-Combat (combat.kite_metres). Used by monsters whose rule says to pull away. |
| Pull Away (Kite): Tag Before Fleeing | On/off, default on | yes | Auto-Combat (combat.kite_tag_first) |
| Pets: Summon Pets | On/off, default off | yes | Auto-Combat (combat.summon) |
| Pets: Pet Min Monsters | Whole number 1 to 20, default 1 | yes | Auto-Combat (combat.pet_monsters) |
| Pets: Pet Range | Whole number 1 to 50, default 5 | yes | Auto-Combat (combat.pet_range) |

## Spell Combat (23 of 23 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Attack Spell Shapes (Default monster): Use streaks | On/off, default off | yes | The monster rule for anything else (shape.streak). Whether the monster rule for anything else may cast this shape. War and Void Magic try rings, walls and, with Blast Range set, blasts first, then arcs, streaks, blasts and bolts. |
| Attack Spell Shapes (Default monster): Use arcs | On/off, default off | yes | The monster rule for anything else (shape.arc). Whether the monster rule for anything else may cast this shape. War and Void Magic try rings, walls and, with Blast Range set, blasts first, then arcs, streaks, blasts and bolts. |
| Attack Spell Shapes (Default monster): Use blasts | On/off, default off | yes | The monster rule for anything else (shape.blast). Whether the monster rule for anything else may cast this shape. War and Void Magic try rings, walls and, with Blast Range set, blasts first, then arcs, streaks, blasts and bolts. |
| Attack Spell Shapes (Default monster): Use bolts | On/off, default on | yes | The monster rule for anything else (shape.bolt). Whether the monster rule for anything else may cast this shape. War and Void Magic try rings, walls and, with Blast Range set, blasts first, then arcs, streaks, blasts and bolts. |
| Attack Spell Shapes (Default monster): Use rings when monsters crowd | On/off, default off | yes | The monster rule for anything else (shape.ring). Whether the monster rule for anything else may cast this shape. War and Void Magic try rings, walls and, with Blast Range set, blasts first, then arcs, streaks, blasts and bolts. |
| Attack Spell Shapes (Default monster): Use walls when monsters line up | On/off, default off | yes | The monster rule for anything else (shape.wall). Whether the monster rule for anything else may cast this shape. War and Void Magic try rings, walls and, with Blast Range set, blasts first, then arcs, streaks, blasts and bolts. |
| Attack Spell Shapes (Default monster): Per monster | Button "Open Monsters" | yes | opens the Monsters window. Opens Pyreal's Monsters window. |
| Casting: Attack Spell Delay (ms) | Whole number 0 to 5000, default 1500 | yes | Auto-Combat (combat.spell_delay_ms). Debuff casts are spaced by it too. A new target waits a third of a second at the most. |
| Casting: Cast Dispel Self | On/off, default off | yes | Auto-Heal (heal.cast_dispel_self). Auto-Heal casts it, after its own vitals and before others'. RynthAi only saves it for metas; this is VTank's rule. |
| Casting: Use Dispel Items | On/off, default off | yes | Auto-Heal (heal.use_dispel_items). Auto-Heal uses them, after Cast Dispel Self. RynthAi only saves it for metas; this is VTank's rule. |
| Ring Spell Override: Min Ring Targets | Whole number 1 to 20, default 4 | yes | Auto-Combat (combat.ring_targets) |
| Blast Spell Override: Blast Range (m) | Whole number 0 to 100, default 0 | yes | the dashboard's blast. RynthAi's combat "yards" are the game's metres, as Pyreal's are. |
| Blast Spell Override: Min Blast Targets | Whole number 1 to 20, default 3 | yes | Auto-Combat (combat.blast_targets) |
| Wall Spell Override: Wall Range (m) | Whole number 0 to 100, default 0 | yes | Auto-Combat (combat.wall_range). RynthAi's combat "yards" are the game's metres, as Pyreal's are. |
| Wall Spell Override: Min Wall Targets | Whole number 1 to 20, default 3 | yes | Auto-Combat (combat.wall_targets) |
| Spell Difficulty (Min Buffed Skill): Level 1 | Whole number 1 to 500, default 35 | yes | Auto-Combat (combat.level_1). Level I is always cast, whatever its number. |
| Spell Difficulty (Min Buffed Skill): Level 2 | Whole number 1 to 500, default 85 | yes | Auto-Combat (combat.level_2) |
| Spell Difficulty (Min Buffed Skill): Level 3 | Whole number 1 to 500, default 135 | yes | Auto-Combat (combat.level_3) |
| Spell Difficulty (Min Buffed Skill): Level 4 | Whole number 1 to 500, default 185 | yes | Auto-Combat (combat.level_4) |
| Spell Difficulty (Min Buffed Skill): Level 5 | Whole number 1 to 500, default 235 | yes | Auto-Combat (combat.level_5) |
| Spell Difficulty (Min Buffed Skill): Level 6 | Whole number 1 to 500, default 285 | yes | Auto-Combat (combat.level_6) |
| Spell Difficulty (Min Buffed Skill): Level 7 | Whole number 1 to 500, default 335 | yes | Auto-Combat (combat.level_7) |
| Spell Difficulty (Min Buffed Skill): Level 8 | Whole number 1 to 500, default 435 | yes | Auto-Combat (combat.level_8) |

## Ranges (7 of 7 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Standard Ranges (Meters): Monster Range | Whole number 1 to 200, default 50 | yes | the dashboard's monster-range. RynthAi's combat "yards" are the game's metres, as Pyreal's are. |
| Standard Ranges (Meters): Ring Range | Whole number 1 to 50, default 5 | yes | the dashboard's ring-range. RynthAi's combat "yards" are the game's metres, as Pyreal's are. |
| Standard Ranges (Meters): Approach Range | Whole number 1 to 50, default 2 | yes | the dashboard's approach-range. RynthAi's combat "yards" are the game's metres, as Pyreal's are. |
| Standard Ranges (Meters): Disengage Range | Whole number 0 to 200, default 0 | yes | Auto-Combat (combat.disengage). RynthAi's combat "yards" are the game's metres, as Pyreal's are. |
| Corpse Acquisition (Yards): Corpse Max (yd) | Number 0.5 to 50, default 10 | yes | the dashboard's corpse-range. Kept in yards, as RynthAi does. |
| Corpse Acquisition (Yards): Corpse Min (yd) | Number 0.5 to 20, default 2 | yes | The Rynth looter (rynth.range_min_yards). How near the looter walks to a corpse, never farther than Corpse Max. |
| Corpse Acquisition (Yards): Walk to Corpse Min before opening | On/off, default on | yes | The Rynth looter (rynth.walk_to_corpse_min). On by default in Pyreal, whose walk steers round known traps. Off, it goes straight to the server's walk. |

## Navigation (43 of 43 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Boost Nav Priority | On/off, default off | yes | Where to Hunt: boost nav priority |
| Nav point reach (m) | Number 0.5 to 20, default 1.5 | yes | the dashboard's nav-reach. A tenth of a metre at the least, as the dashboard sets it. |
| Nav Marker Display: Breadcrumbs | On/off, default on | yes | the breadcrumb trail switch. The one switch for the trail: on, it is kept and drawn on the ground and on the Navigation window's map. How far apart the breadcrumbs are laid and how many are kept are under Route Recording. |
| Nav Marker Display: Ring Thickness | Number 1 to 16, default 6 | yes | the navigation marks' ring thickness |
| Nav Marker Display: Line Thickness | Number 1 to 16, default 6 | yes | the navigation marks' line thickness |
| Nav Marker Display: Show Terrain Passability | Choice of Off, Subtle, Visible, default Visible | yes | the land colored where it can't be crossed. Steep ground in red and water that stops a character in blue, judged on the original land as the server judges it. It starts off in Pyreal. RynthAi's own setting is on or off, and Pyreal adds Subtle. |
| Nav Marker Display: Waypoint Labels | Choice of Off, Numbers, Numbers and names, default Numbers | yes | the navigation marks' labels. Numbers at first. Names give the kind of thing done at a point, such as portal or jump. Off hides every label, the next points' too. |
| Nav Marker Display: Guide Line | On/off, default off | yes | the navigation marks' guide line. Off at first. Pyreal draws it as a trail like the one between the route's points, to the next point however far it is when both ends are outdoors, laid on the land there. |
| Route Recording: Record Portals | On/off, default on | yes | Route recording (routes.record_portals) |
| Route Recording: Wait After A Portal Step | Whole number 0 to 30000, default 1500 | yes | Route recording (routes.portal_pause_ms) |
| Route Recording: Record Spacing | Number 1 to 50, default 5 | yes | the route recorder's spacing. RynthAi's Record Spacing, from its Nav panel. |
| Route Recording: Breadcrumb Spacing | Number 0.5 to 50, default 3 | yes | Route recording (routes.breadcrumb_spacing) |
| Route Recording: Breadcrumbs Kept | Whole number 20 to 2000, default 400 | yes | Route recording (routes.breadcrumbs_most) |
| Navmesh View: Show Navmesh | On/off, default off | yes | the land colored where it can and can't be crossed. Pyreal colors the land itself. It judges each piece as the server does, and leaves buildings, trees and dungeons out. |
| Navmesh View: Green Floor | On/off, default off | yes | that coloring's walkable ground |
| Navmesh View: Red Walls | On/off, default off | yes | that coloring's ground that can't be crossed. Pyreal colors the steep ground and the water itself, with a stronger edge where it meets walkable ground. |
| Navmesh View: Mesh Radius | Whole number 10 to 150, default 60 | yes | that coloring's reach |
| Navmesh View: Mesh Detail | Whole number 200 to 7000, default 3000 | yes | that coloring's most triangles. The nearest triangles of the land are kept first. Pyreal draws them on the ground itself, so there is no buffer to share. |
| Doors: Open Doors While Navigating | On/off, default off | yes | Where to Hunt: open doors. Off, Pyreal still opens a door a walk is stopped at. |
| Doors: Door Detection Range (yd) | Number 0.1 to 70, default 5 | yes | Where to Hunt: door range |
| Doors: Only Doors On My Path | On/off, default off | yes | Where to Hunt: only doors on my path |
| Doors: Auto-Unlock Doors | On/off, default off | yes | Where to Hunt: unlock doors. The keys carried are tried, then a lockpick. On unless turned off. |
| Doors: Attack Through Doors | On/off, default on | yes | Where to Hunt (hunt.attack_through_doors). A locked door gets no key or lockpick from it. Those are tried when a route's walk fails at the door. |
| Getting Back On Route: Go To Closest Waypoint | On/off, default on | yes | Where to Hunt: go to closest waypoint. A route started again still begins as Pyreal begins one. |
| Dungeon Patrol: Coverage | Choice of Whole dungeon, Loops only, Everything, Sweep (by sight), default Whole dungeon | yes | Where to Hunt (hunt.coverage). Dead ends are counted over Pyreal's rooms. Once through, then stop is Pyreal's own. |
| Dungeon Patrol: Sight Distance (m) | Number 5 to 60, default 20 | yes | Where to Hunt: sight distance |
| Dungeon Patrol: Skip Dead Ends Up To (cells) | Whole number 0 to 30, default 10 | yes | Where to Hunt: skip dead ends |
| Dungeon Patrol: Patrol Follows Monsters | On/off, default on | yes | Where to Hunt (hunt.follows_monsters). It runs the dungeon hunt's rounds (/ra dunhunt rounds) under the name Dungeon Patrol. Explore chosen under Coverage still explores. |
| Dungeon Patrol: Avoid Lava/Acid Floors | On/off, default on | yes | Where to Hunt (hunt.avoid_floors). The floor pictures are listed in HazardTextures.txt in Pyreal's RynthSuite folder, as RynthAi lists them. /ra hazard learnhere adds one. |
| Dungeon Patrol: Traverse Known Traps | On/off, default off | yes | Where to Hunt (hunt.traverse_traps) |
| Dungeon Patrol: Distance From Walls (m) | Number 0.5 to 4, default 2.5 | yes | Where to Hunt (hunt.wall_metres). Kept in metres. |
| Dungeon Patrol: Walk Into Rooms From (m) | Number 3 to 40, default 10 | yes | Where to Hunt: walk into rooms from. A room this big across is never skipped as a dead end. |
| Outdoor Hunt: Hunt Range (m) | Number 10 to 2000, default 60 | yes | Where to Hunt: range. Whole meters (RynthAi's yards are the game's meters). |
| Outdoor Hunt: Hunt Radius (m) | Number 0 to 2000, default 0 | yes | Where to Hunt: radius. Whole meters; 0 is anywhere. |
| Outdoor Hunt: Go for | Choice of Nearest monster, Biggest pack, Most XP, default Nearest monster | yes | Where to Hunt: go for |
| Monster Locations: Track Monster Locations | On/off, default on | yes | the places the Journal's Spawns tab notes. Pyreal's Journal Spawns tab, kept for each character and on by default: where each monster was seen, which its map shows as spawn regions. /ra mobwhere answers from it. |
| Steering: Stop & Turn Angle | Number 1 to 90, default 20 | yes | Where to Hunt: stop and turn angle |
| Steering: Resume Run Angle | Number 1 to 45, default 10 | yes | Where to Hunt: resume run angle |
| Steering: Dead Zone | Number 0.5 to 20, default 4 | yes | Where to Hunt: dead zone |
| Steering: Sweep Detect Mult | Number 0.5 to 10, default 2.5 | yes | Where to Hunt: sweep detect |
| Steering: Lookahead (m) | Number 0 to 30, default 4 | yes | Where to Hunt: lookahead |
| Steering: Turn Rate (deg/s) | Number 30 to 720, default 270 | yes | Where to Hunt: turn rate |
| Steering: Post-Portal Delay (s) | Number 0 to 30, default 4 | yes | Where to Hunt: post-portal delay. A route stands this long after a teleport, its own portal and recall points included. |

## Buffing (38 of 38 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Enable Buffing | On/off, default on | yes | the Auto-Buff switch. Auto-Buff's switch. |
| Buff Profiles | Button "Spells..." | yes | opens the RynthAi window. Opens the RynthAi panel, whose Loaded files drawer picks the buff profile. |
| Rebuff When Idle | On/off, default off | yes | Auto-Buff (buff.rebuff_when_idle) |
| Rebuff With (seconds left) | Whole number 30 to 1800, default 300 | yes | Auto-Buff (buff.rebuff_minutes). Pyreal keeps whole minutes, so this steps by sixty seconds. |
| Also Refresh Under (seconds left) | Whole number 30 to 3600, default 1200 | yes | Auto-Buff (buff.refresh_minutes). Pyreal keeps whole minutes, so this steps by sixty seconds. |
| Idle Margin (minutes) | Whole number 0 to 60, default 2 | yes | Auto-Buff (buff.idle_margin_minutes) |
| Cast buffs even when an item gives them | On/off, default on | yes | Auto-Buff (buff.cast_over_item_buffs) |
| Recast dispelled buffs in a fight | On/off, default on | yes | Auto-Buff (buff.recast_dispelled). While your health is under Heal At, buffs wait for the fight to end. |
| Skip buffs this character can't use | On/off, default on | yes | Auto-Buff (buff.skip_unusable). For the built-in buff list. A custom buff profile is cast as written. |
| Use fellowship buffs in a fellowship | On/off, default off | yes | Auto-Buff (buff.fellowship). Off until turned on, since the buffs land on other players. |
| Buffs Left Out | Button "List in chat" | yes | lists the left out buffs in chat |
| Buff Spell Interval (ms) | Whole number 100 to 1500, default 400 | yes | Auto-Buff (buff.cast_interval_ms) |
| Use Buff Items | On/off, default on | yes | Auto-Buff (buff.use_items). Off until turned on. Items are used only while Auto-Buff is on and out of a fight. |
| Buff with the best melee-defense wand | On/off, default off | yes | Auto-Buff (buff.wand_defense). A caster whose melee defense isn't known until it is looked at counts as none. |
| Protections (untick to skip): Armor | On/off, default on | yes | Auto-Buff (buff.cast.armor). Unticked, Auto-Buff never casts it. |
| Protections (untick to skip): Fire Protection | On/off, default on | yes | Auto-Buff (buff.cast.fire_protection). Unticked, Auto-Buff never casts it. |
| Protections (untick to skip): Cold Protection | On/off, default on | yes | Auto-Buff (buff.cast.cold_protection). Unticked, Auto-Buff never casts it. |
| Protections (untick to skip): Acid Protection | On/off, default on | yes | Auto-Buff (buff.cast.acid_protection). Unticked, Auto-Buff never casts it. |
| Protections (untick to skip): Lightning Protection | On/off, default on | yes | Auto-Buff (buff.cast.lightning_protection). Unticked, Auto-Buff never casts it. |
| Protections (untick to skip): Blade Protection | On/off, default on | yes | Auto-Buff (buff.cast.blade_protection). Unticked, Auto-Buff never casts it. |
| Protections (untick to skip): Piercing Protection | On/off, default on | yes | Auto-Buff (buff.cast.piercing_protection). Unticked, Auto-Buff never casts it. |
| Protections (untick to skip): Bludgeoning Protection | On/off, default on | yes | Auto-Buff (buff.cast.bludgeoning_protection). Unticked, Auto-Buff never casts it. |
| Banes (untick to skip): Impenetrability | On/off, default on | yes | Auto-Buff (buff.cast.impenetrability). Unticked, Auto-Buff never casts it. |
| Banes (untick to skip): Flame Bane | On/off, default on | yes | Auto-Buff (buff.cast.flame_bane). Unticked, Auto-Buff never casts it. |
| Banes (untick to skip): Frost Bane | On/off, default on | yes | Auto-Buff (buff.cast.frost_bane). Unticked, Auto-Buff never casts it. |
| Banes (untick to skip): Acid Bane | On/off, default on | yes | Auto-Buff (buff.cast.acid_bane). Unticked, Auto-Buff never casts it. |
| Banes (untick to skip): Lightning Bane | On/off, default on | yes | Auto-Buff (buff.cast.lightning_bane). Unticked, Auto-Buff never casts it. |
| Banes (untick to skip): Blade Bane | On/off, default on | yes | Auto-Buff (buff.cast.blade_bane). Unticked, Auto-Buff never casts it. |
| Banes (untick to skip): Piercing Bane | On/off, default on | yes | Auto-Buff (buff.cast.piercing_bane). Unticked, Auto-Buff never casts it. |
| Banes (untick to skip): Bludgeoning Bane | On/off, default on | yes | Auto-Buff (buff.cast.bludgeoning_bane). Unticked, Auto-Buff never casts it. |
| Buff Difficulty (Min Buffed Skill): Level 1 | Whole number 1 to 500, default 35 | yes | Auto-Buff (buff.level_1). Level I is always cast, whatever its number. |
| Buff Difficulty (Min Buffed Skill): Level 2 | Whole number 1 to 500, default 85 | yes | Auto-Buff (buff.level_2) |
| Buff Difficulty (Min Buffed Skill): Level 3 | Whole number 1 to 500, default 135 | yes | Auto-Buff (buff.level_3) |
| Buff Difficulty (Min Buffed Skill): Level 4 | Whole number 1 to 500, default 185 | yes | Auto-Buff (buff.level_4) |
| Buff Difficulty (Min Buffed Skill): Level 5 | Whole number 1 to 500, default 235 | yes | Auto-Buff (buff.level_5) |
| Buff Difficulty (Min Buffed Skill): Level 6 | Whole number 1 to 500, default 285 | yes | Auto-Buff (buff.level_6) |
| Buff Difficulty (Min Buffed Skill): Level 7 | Whole number 1 to 500, default 335 | yes | Auto-Buff (buff.level_7) |
| Buff Difficulty (Min Buffed Skill): Level 8 | Whole number 1 to 500, default 435 | yes | Auto-Buff (buff.level_8) |

## Looting (42 of 42 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Loot Profile | Choice of (the loot profiles), default (the loot profiles) | yes | Auto-Loot: profile. The first choice is Pyreal's Keep marks only, with no profile. |
| Enable Looting | On/off, default off | yes | the Auto-Loot switch. Auto-Loot's switch. |
| Boost Loot Priority | On/off, default off | yes | The Rynth looter (rynth.boost) |
| Loot Mode | Choice of Profile, Rares and needed mana stones only, default Profile | yes | The Rynth looter (rynth.loot_mode) |
| Loot Only Rare Corpses | On/off, default off | yes | The Rynth looter (rynth.only_rare_corpses) |
| Learn Unknown Spells | On/off, default on | yes | The Rynth looter (rynth.read_unknown_scrolls) |
| Pickup with macro off | On/off, default on | yes | The Rynth looter (rynth.pickup_chests). Off until turned on. It only takes, by the looter's rules, from a chest you open while Looting is off. |
| Leave the chest open | On/off, default off | yes | The Rynth looter (rynth.pickup_leave_open) |
| Loot Nearby Chests | On/off, default off | yes | The Rynth looter (rynth.nearby_chests). Pyreal goes to a chest only while no corpse is waiting. A chest whose way set off a trap is left for as long as it is there, and one lying where a floor hurt you is not gone to. |
| Chest relock wait (s) | Whole number 5 to 600, default 125 | yes | The Rynth looter (rynth.chest_relock_seconds). The wait of the chest looter with keys. |
| Stop Looting When Pack Full | On/off, default on | yes | The Rynth looter (rynth.stop_when_pack_full) |
| Jump When Looting | On/off, default off | yes | The Rynth looter (rynth.jump_loot). Each item from a corpse is taken in a small jump, which a server with jump looting allowed lets skip the bend-down. It never jumps in a fight, for a chest, or with stamina or health low. |
| Loot Items On Ground | On/off, default off | yes | The Rynth looter (rynth.ground_loot) |
| Looter: Peace Before Opening | On/off, default on | yes | The Rynth looter (rynth.peace_before_open) |
| Looter: Drain Into Mana Stones | On/off, default on | yes | The Rynth looter (rynth.mana_tapping). As in RynthAi, while it is on every corpse item waits for its appraisal, which carries its mana. Pyreal takes an item to drain only from a corpse you or a fellow killed, or a chest, and never anything you have worn or wielded. |
| Looter: Drain Mana At Least | Whole number 0 to 1000000, default 2500 | yes | The Rynth looter (rynth.mana_tap_min) |
| Looter: Mana Stones To Keep | Whole number 0 to 999, default 5 | yes | The Rynth looter (rynth.mana_stones_keep) |
| Looter: Drain With Macro Off | On/off, default on | yes | The Rynth looter (rynth.mana_tap_macro_off). RynthAi's Mana tap with macro off. Its refill of worn gear is Pyreal's Recharge Items. |
| Looter: Loot Items Marked Keep | On/off, default off | yes | The Rynth looter (rynth.loot_like_kept) |
| Looter: Why Not Looted | Button "Why Not Looted?" | yes | sends the Rynth looter a command |
| Looter: Stack Now | Button "Stack Now" | yes | sends the Rynth looter a command |
| Looter: Cram Now | Button "Cram Now" | yes | sends the Rynth looter a command |
| Looter: Research | Button "Open" | yes | opens the Spellbook's Research tab |
| Chest Looter With Keys: Chest | Button "Use as Chest" | yes | sends the Rynth looter a command |
| Chest Looter With Keys: Key | Button "Use as Key" | yes | sends the Rynth looter a command |
| Chest Looter With Keys: Start | Button "Start" | yes | sends the Rynth looter a command |
| Chest Looter With Keys: Stop | Button "Stop" | yes | sends the Rynth looter a command |
| Loot By Name: Names | Text, default empty | yes | The Rynth looter (rynth.loot_names) |
| Loot By Name: Radius (yd) | Number 3 to 200, default 30 | yes | The Rynth looter (rynth.loot_name_radius_yards) |
| Corpse Ownership: Loot From | Choice of My Kills Only, Fellowship Kills, All Corpses, default My Kills Only | yes | The Rynth looter (rynth.loot_from) |
| Corpse Ownership: Recover My Corpse | On/off, default on | yes | The Rynth looter (rynth.own_corpse) |
| Corpse Ownership: Travel Back To My Corpse | On/off, default off | yes | Staying Safe (safe.travel_back). On, Keep Hunting goes back for the corpse after a death. Off, it still goes back to hunt and leaves the corpse. |
| Corpse Ownership: Where Is My Corpse | Button "Say in chat" | yes | sets the map's waypoint on your corpse. Sets the map's waypoint on your last corpse and opens the map. |
| Corpse Ownership: Go To My Corpse | Button "Go" | yes | walks to your corpse. Only a corpse outdoors. Navigate plans the way there and walks it once. |
| Corpse Ownership: Stop Going To My Corpse | Button "Stop" | yes | stops the walk to your corpse |
| Loot Timers (ms): Optimized defaults | Button "Use optimized defaults" | yes | sets the Rynth looter's loot timers to their defaults. Sets the six loot timers the Rynth looter reads to RynthAi's defaults. |
| Loot Timers (ms): Content Settle | Whole number 0 to 5000, default 100 | yes | The Rynth looter (rynth.content_settle_ms) |
| Loot Timers (ms): Empty Corpse Wait | Whole number 0 to 5000, default 300 | yes | The Rynth looter (rynth.empty_corpse_ms) |
| Loot Timers (ms): Assess Window | Whole number 0 to 5000, default 200 | yes | The Rynth looter (rynth.assess_window_ms) |
| Loot Timers (ms): Loot Retry Timeout | Whole number 0 to 10000, default 500 | yes | The Rynth looter (rynth.retry_timeout_ms) |
| Loot Timers (ms): Corpse Open Retry | Whole number 0 to 10000, default 1500 | yes | The Rynth looter (rynth.open_retry_ms) |
| Loot Timers (ms): Corpse Timeout | Whole number 0 to 60000, default 12000 | yes | The Rynth looter (rynth.corpse_timeout_ms) |

## Inventory (16 of 16 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Packs: Enable Autostack | On/off, default on | yes | The Rynth looter (rynth.auto_stack). The looter joins part stacks. |
| Packs: Enable Autocram | On/off, default off | yes | The Rynth looter (rynth.auto_cram) |
| Packs: Tidy Packs Now | Button "Stack and cram" | yes | tidies the main pack. Tidies the main pack: part stacks joined and the pack put in order; while loot sorting is on, items its rules name go to their side packs. |
| Packs: Item Counts on Screen | Button "Inventory HUDs..." | yes | turns on Item Counts and opens the inventory. Turns on Pyreal's Item Counts and opens the inventory: right-click an item and choose to count it on screen. |
| Aetheria: Unbox Aetheria When Idle | On/off, default off | yes | The Rynth looter (rynth.unbox_aetheria) |
| Aetheria: Unbox Aetheria Now | Button "Unbox" | yes | the Rynth looter unboxes Aetheria. Auto-Loot must be on. |
| Salvage: Combine Salvage Bags | On/off, default on | yes | Auto-Loot: combine bags |
| Salvage: Combine Bags During Salvage | On/off, default on | yes | The Rynth looter (rynth.combine_during_salvage) |
| Salvage: Salvage Without The Panel | On/off, default on | yes | The Rynth looter (rynth.salvage_without_panel). Off: Pyreal's own salvage panel opens and each batch, one material at a time, goes through it. |
| Salvage: Loot Salvage Without A UST | On/off, default off | yes | The Rynth looter (rynth.loot_salvage_without_ust) |
| Salvage What You Carry: Salvage Carried Items | On/off, default off | yes | The Rynth looter (rynth.salvage_carried) |
| Salvage What You Carry: Only From Main Pack | On/off, default off | yes | The Rynth looter (rynth.salvage_main_only) |
| Salvage What You Carry: List What Would Go | Button "List" | yes | sends the Rynth looter a command |
| Salvage What You Carry: Salvage Them Now | Button "Salvage" | yes | sends the Rynth looter a command |
| Salvage What You Carry: Salvage Status | Button "Say in chat" | yes | sends the Rynth looter a command |
| Giving And Trading: Give Interval (ms) | Whole number 50 to 2000, default 150 | yes | AutoTrade (trade.give_interval_ms). The least time between two items a meta gives. Plugins give as fast as the server takes them. |

## Vendoring (15 of 15 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| AutoVendor: Enabled | On/off, default off | yes | AutoVendor (vendor.enabled). Pyreal's profiles are in its RynthSuite folder, in <server>\AutoVendor\<character>, <server>\AutoVendor, AutoVendor\<server> and AutoVendor. A RynthAi AutoVendor folder copied there whole is read. Auto-Sell keeps its own switch and trips. |
| AutoVendor: Test Mode | On/off, default on | yes | AutoVendor (vendor.test_mode). Nothing is sent while this is on: no trade, no appraisal and no think tell. |
| AutoVendor: Buy | On/off, default on | yes | AutoVendor (vendor.buy) |
| AutoVendor: Sell | On/off, default on | yes | AutoVendor (vendor.sell). What Auto-Sell would never sell is never sold here either: worn, attuned, retained, tinkered, imbued, inscribed, rare, Keep-marked, never appraised, worth nothing, packs and foci. |
| AutoVendor: Only Sell From Main Pack | On/off, default off | yes | AutoVendor (vendor.main_pack_only) |
| AutoVendor: Show Merchant Info | On/off, default on | yes | AutoVendor (vendor.merchant_info) |
| AutoVendor: Think When Finished | On/off, default off | yes | AutoVendor (vendor.think) |
| /ub vendor open: Tries | Whole number 1 to 20, default 4 | yes | AutoVendor (vendor.tries). How many times /ub vendor open uses a vendor that has not opened. |
| /ub vendor open: Time Between Tries (ms) | Whole number 500 to 30000, default 5000 | yes | AutoVendor (vendor.tries_ms). How long /ub vendor open waits between tries. |
| AutoTrade: Enabled | On/off, default off | yes | AutoTrade (trade.enabled) |
| AutoTrade: Test Mode | On/off, default off | yes | AutoTrade (trade.test_mode) |
| AutoTrade: Only Trade From Main Pack | On/off, default off | yes | AutoTrade (trade.only_main_pack) |
| AutoTrade: Auto Accept After Adding | On/off, default off | yes | AutoTrade (trade.auto_accept) |
| AutoTrade: Think When Finished | On/off, default off | yes | AutoTrade (trade.think) |
| AutoTrade: Auto-accept trades from | Text, default empty | yes | AutoTrade (trade.accept_from) |

## Diagnostics (3 of 3 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Logging & Debugging: Debug to chat | On/off, default off | yes | Diagnostics (diag.debug_to_chat). The lines of the categories ticked below also go to the chat, each with its category in brackets. Kept for each character. |
| Logging & Debugging: Log Folder | Button "Open" | yes | opens the automation log's folder. Opens the folder of the automation logs, one file for each character. |
| Trace Per Category: Categories | Trace categories | yes | Diagnostics (diag.trace). Each ticked category writes its lines to Trace, in the automation log folder, one file for each category and day for each character. A category set to Info also writes them to the character's log, which LoS Debug Log does for Raycast. |

## Left out on purpose

These RynthAi rows are not drawn or counted.

| Row | Why |
| --- | --- |
| Interface: RynthAi Dashboard Look | Pyreal keeps one dashboard look. Its Settings window and dashboard reach everything the Classic look's tabs hold. |
| Interface: Shortcut bar size | Pyreal scales its interface elements itself, so RynthSuite's size choices for the retail toolbar's place have nothing to size. |
| Interface: Game panel buttons size | Pyreal scales its interface elements itself, so RynthSuite's size choices for the retail toolbar's place have nothing to size. |
| Interface: Selection size | Pyreal scales its interface elements itself, so RynthSuite's size choices for the retail toolbar's place have nothing to size. |
| General: Vaulted Dungeons | Vaulted Dungeons is a switch of RynthILT, a plugin for one server's own feature. |
| Looting: Jump Height | RynthAi's Jump When Looting uses a small jump of one height, so the setting does nothing there either. |

## What to build next

Grouped by feature, the largest first. Each says what the rows need.

