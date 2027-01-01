# RynthAi's Settings in Pyreal

Written by the `rynth_settings` window's audit from the tables the window draws from, so it matches the window: do not edit it by hand. A row is ported when it is bound to a Pyreal setting that the window reads and writes live. Every other row is drawn greyed with Not ported yet, and the sentence below says what Pyreal is missing. Stable releases, built without the `rynth-unported` feature, leave those rows and the counts out (RELEASING.md).

437 of 437 settings are ported; 0 are not.

| Tab | Ported | Settings |
| --- | --- | --- |
| Interface | 22 | 22 |
| Game Client | 1 | 1 |
| Hotkeys | 1 | 1 |
| General | 45 | 45 |
| Recharge | 25 | 25 |
| Combat | 66 | 66 |
| Spell Combat | 30 | 30 |
| Ranges | 7 | 7 |
| Navigation | 46 | 46 |
| Buffing | 47 | 47 |
| Looting | 43 | 43 |
| Inventory | 16 | 16 |
| Vendoring | 15 | 15 |
| Crafting | 5 | 5 |
| Sorting | 6 | 6 |
| Item Order | 4 | 4 |
| Records | 2 | 2 |
| Translation | 8 | 8 |
| Languages | 3 | 3 |
| Channels | 3 | 3 |
| Service | 7 | 7 |
| Quests | 5 | 5 |
| Timers | 3 | 3 |
| Guide | 4 | 4 |
| Ask | 5 | 5 |
| About | 0 | 0 |
| Terrain | 5 | 5 |
| Light | 4 | 4 |
| Markers | 3 | 3 |
| Combat Text | 3 | 3 |
| Diagnostics | 3 | 3 |

## Interface (22 of 22 ported)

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
| Text Size (in-game panels): Interface Text Size | Choice of 75%, 90%, 100%, 110%, 125%, 150%, 175%, 200%, default 100% | yes | Pyreal Options: Interface Scale. Pyreal's Interface Scale: the size of every window and the HUD together, in the steps the game window's size allows. |
| Your Vitals: Lock your vitals plate | On/off, default on | yes | the HUD Layout window. Off opens Pyreal's HUD Layout window, where every HUD element can be moved. On saves the layout and closes it. |
| Day/Night Timer: Show the Day/Night Timer | On/off, default off | yes | the Day/Night timer on the HUD. Drag the timer to move it. Ctrl and the mouse wheel change its size, and a right-click hides it. Each character keeps its own place for it. |
| Day/Night Timer: Dark Box Behind the Timer | On/off, default off | yes | the Day/Night timer's dark box |
| RynthCore Bar: Show the RynthCore Bar | On/off, default off | yes | the RynthCore bar on the HUD. Drag the bar by its grip to move it. The arrow beside the grip folds it. Each character keeps its own place for it. |
| RynthCore Bar: Bar Size | Choice of 60%, 70%, 80%, 90%, 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 200%, default 100% | yes | the bar's size in the HUD layout. Kept with the bar's place in the HUD layout. |
| RynthCore Bar: Bar Layout | Choice of Horizontal, Vertical, default Horizontal | yes | the bar's direction |
| RynthCore Bar: Bar Rows | Choice of 1, 2, 3, 4, 5, 6, default 1 | yes | the bar's rows |
| RynthCore Bar: Icons Per Row | Choice of 30 choices, default No limit | yes | the most icons in a row of the bar |
| Window Layout: Remember Window Layout | On/off, default on | yes | the Settings window's Interface page: Remember Window Layout. Kept on this PC. Popped-out windows and the RynthAi dashboard keep their own places. |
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

## General (45 of 45 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Starting Up: Start Macro On Login | On/off, default off | yes | Staying Safe (safe.start_on_login). When disabled, Pyreal preserves your feature settings and pauses the macro at login until you select Start. After a safety stop, the macro remains paused at the next login even if this setting is enabled. |
| Starting Up: Patrol On Login | On/off, default off | yes | Where to Hunt: patrol on login. As in RynthAi, one or the other with Hunt On Login: ticking it clears Hunt On Login. |
| Starting Up: Hunt On Login | On/off, default off | yes | Where to Hunt: on login. At login, start Auto-Combat and Outdoor Hunt outdoors or Dungeon Patrol in a dungeon. Enabling this option clears Patrol On Login. |
| Between Fights: Peace Mode When Idle | On/off, default off | yes | Auto-Combat (combat.peace_when_idle). With Auto-Combat enabled, switch to peace mode two seconds after combat ends. On by default. |
| Between Fights: Weapons Back After Heals | On/off, default off | yes | Auto-Heal (heal.weapons_back). After Auto-Heal casts a spell to restore health, stamina or mana, wait one second before re-equipping the last melee or missile weapons if no targets are available. Stop trying after 15 seconds. Kits and potions do not trigger this action. |
| Between Fights: Keep Hunting After Death | On/off, default off | yes | the Keep Hunting While I Am Away switch. Keep Hunting While I Am Away applies to all hunts. After death, the macro waits for respawn and rebuffing, then returns to where the hunt left off or the start of the hunt. Travel Back To My Corpse controls whether it recovers items first. |
| Safety Stops: Escape Acid and Lava | On/off, default on | yes | Staying Safe (safe.escape_hazards). Move out of lava and acid during Auto-Combat, route hunts and area hunts. |
| Safety Stops: Stop Macro On Death | On/off, default off | yes | Staying Safe: after a death is Stop. Enabling Stop Macro On Death disables Travel Back To My Corpse. When Stop Macro On Death is off, Travel Back To My Corpse and Keep Hunting After Death determine how the macro resumes. |
| Safety Stops: Stop Macro After Deaths | Whole number 0 to 50, default 0 | yes | Staying Safe (safe.stop_after_deaths) |
| Safety Stops: Stop Macro After Hours | Whole number 0 to 168, default 0 | yes | Staying Safe (safe.stop_after_hours) |
| Safety Stops: Leave Game On Death | Choice of Off, Log out, Exit the game, default Off | yes | Staying Safe (safe.leave_on_death). Log out enables Stop Macro On Death and waits at least a minute after the macro stops before logging out. Exit the game also closes the client. Both apply to other automatic stops. |
| Safety Stops: Stop Macro On No Components | On/off, default off | yes | Staying Safe (safe.components_stop). Stop automation after three missing component errors in one minute or when you run out of a component you started with. Off by default. |
| Safety Stops: Recall When Out Of Components | Choice of 6 choices, default No recall | yes | Keep Hunting's recalls (recall.after_no_components) |
| Safety Stops: Show No Components Warning | On/off, default on | yes | The engine (chat.components_warning). Pyreal counts your components before it casts, so the window also shows when a spell is skipped. It closes on OK or after 30 seconds. |
| Safety Stops: Recall When Low On Components | On/off, default off | yes | Keep Hunting's recalls (recall.low_components) |
| Safety Stops: Low Tapers At | Whole number 0 to 500, default 10 | yes | Keep Hunting's recalls (recall.low_tapers) |
| Safety Stops: Low Scarabs At | Whole number 0 to 50, default 2 | yes | Keep Hunting's recalls (recall.low_scarabs) |
| Safety Stops: Recall By | Choice of 6 choices, default @lifestone command | yes | Keep Hunting's recalls (recall.after_low_components) |
| Safety Stops: Stop Macro When Pack Full | On/off, default off | yes | Staying Safe (safe.pack_full_stops). Stop the macro when your packs are full and Auto-Sell is off or cannot sell. When disabled, only looting stops. |
| Safety Stops: Recall When Pack Full | Choice of 6 choices, default No recall | yes | Keep Hunting's recalls (recall.after_pack_full) |
| Safety Stops: Stop Macro When Encumbered | On/off, default off | yes | Keep Hunting's recalls (recall.stop_encumbered) |
| Safety Stops: Encumbered At (%) | Whole number 10 to 300, default 100 | yes | Keep Hunting's recalls (recall.encumbered_at) |
| Safety Stops: Recall When Encumbered | Choice of 6 choices, default No recall | yes | Keep Hunting's recalls (recall.after_encumbered) |
| Safety Stops: Stop Macro When Low On Healing Kits | On/off, default off | yes | Keep Hunting's recalls (recall.stop_low_kits) |
| Safety Stops: Low Kits At | Whole number 0 to 1000, default 2 | yes | Keep Hunting's recalls (recall.low_kits) |
| Safety Stops: Recall When Low On Kits | Choice of 6 choices, default No recall | yes | Keep Hunting's recalls (recall.after_low_kits) |
| Safety Stops: Stop Macro When Low On Ammunition | On/off, default off | yes | Keep Hunting's recalls (recall.stop_low_ammo) |
| Safety Stops: Low Ammunition At | Whole number 0 to 5000, default 50 | yes | Keep Hunting's recalls (recall.low_ammo) |
| Safety Stops: Recall When Low On Ammunition | Choice of 6 choices, default No recall | yes | Keep Hunting's recalls (recall.after_low_ammo) |
| Safety Stops: Stop Macro At High Vitae | On/off, default off | yes | Keep Hunting's recalls (recall.stop_vitae) |
| Safety Stops: High Vitae At (%) | Whole number 1 to 40, default 10 | yes | Keep Hunting's recalls (recall.vitae_at) |
| Safety Stops: Recall At High Vitae | Choice of 6 choices, default No recall | yes | Keep Hunting's recalls (recall.after_vitae) |
| Safety Stops: Stop Macro When The Route Ends | On/off, default off | yes | Keep Hunting's recalls (recall.stop_route_end) |
| Safety Stops: Recall When The Route Ends | Choice of 6 choices, default No recall | yes | Keep Hunting's recalls (recall.after_route_end) |
| Safety Stops: Recall After Other Stops | Choice of 6 choices, default No recall | yes | Keep Hunting's recalls (recall.after_other_stops) |
| On Death: Recall On Death | Choice of Off, Cast a recall spell, Use a recall item, default Off | yes | Keep Hunting's recalls (recall.after_death). Return method after death. |
| On Death: Recall Spell | Choice of 4 choices, default Primary Portal Recall (48) | yes | Keep Hunting's recalls (recall.spell) |
| On Death: Recall Item | Text, default empty | yes | Keep Hunting's recalls (recall.item). Enter all or part of the item's name as it appears in your pack. |
| Fellowship: Auto Fellowship Management | On/off, default off | yes | Fellowship management (fellow.manage). Only affects the setting below. Does not invite or dismiss anyone. Off by default. |
| Fellowship: Open fellowship on create | On/off, default on | yes | Fellowship management (fellow.open_on_create). Open a fellowship created by a meta once you become leader. |
| Chat Messages: Show Loot Pickups | On/off, default off | yes | The engine (chat.loot_pickups). Off by default. |
| Chat Messages: Show Loot Rule | On/off, default off | yes | The engine (chat.loot_rule). Requires Show Loot Details. Off by default. |
| Chat Messages: Show Loot Details | On/off, default off | yes | The engine (chat.loot_details). Off by default. |
| Chat Messages: Show Casting | On/off, default off | yes | The engine (chat.casting). Buffs from Auto-Buff and debuffs from Auto-Combat, with a line for each debuff resisted, fizzled or out of range. |
| Chat Messages: Show Progress Notes | On/off, default off | yes | The engine (chat.progress). Off by default. |

## Recharge (25 of 25 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| In Combat with a Target within Monster Range: Heal At | Whole number 0 to 100, default 60 | yes | the dashboard's heal-at |
| In Combat with a Target within Monster Range: Re-stam At | Whole number 0 to 100, default 30 | yes | the dashboard's restam-at |
| In Combat with a Target within Monster Range: Re-stam To | Whole number 0 to 100, default 0 | yes | the dashboard's restam-to |
| In Combat with a Target within Monster Range: Get Mana At | Whole number 0 to 100, default 40 | yes | the dashboard's get-mana-at |
| Idle Top-Off with No Targets in Range: Top HP | Whole number 0 to 100, default 95 | yes | the dashboard's top-hp |
| Idle Top-Off with No Targets in Range: Top Stam | Whole number 0 to 100, default 95 | yes | the dashboard's top-stam |
| Idle Top-Off with No Targets in Range: Top Mana | Whole number 0 to 100, default 95 | yes | the dashboard's top-mana |
| Kits & Potions: Use Potions | On/off, default on | yes | Auto-Heal (heal.use_potions). When off, Auto-Heal never uses potions. |
| Kits & Potions: Make Field Rations Below | Whole number 0 to 100, default 5 | yes | Auto-Buff (buff.make_rations_below). Auto-Buff cooks them with the Cooking Pot outside combat. |
| Kits & Potions: Use Kits In Magic Mode | On/off, default on | yes | Auto-Heal (heal.kits_in_magic). When off, try the next healing method in magic mode. |
| Kits & Potions: Peace Mode For Kits | On/off, default off | yes | Auto-Heal (heal.peace_for_kits). As in RynthAi, the stance stays while combat holds it because no heal is landing. |
| Kits & Potions: Emergency Heal At | Whole number 0 to 100, default 30 | yes | the dashboard's emergency-heal-at |
| Kits & Potions: Stamina To Health At | Whole number 0 to 100, default 30 | yes | the dashboard's stamina-to-health-at |
| Kits & Potions: Stamina To Health Min Stamina | Whole number 0 to 100, default 20 | yes | the dashboard's stamina-to-health-min-stamina |
| Kits & Potions: Kit Min Success % | Whole number 0 to 100, default 70 | yes | Auto-Heal (heal.min_chance). Stamina kits use a separate threshold. |
| Kits & Potions: Stamina Kit Min Success % | Whole number 0 to 100, default 70 | yes | Auto-Heal (heal.stamina_kit_min_chance). Skip stamina kits with a success chance below this threshold. |
| Heal Others (%): Heal Others | On/off, default on | yes | Auto-Heal (heal.heal_others). Heal Others also applies to your characters on other local clients. Disabled by default. |
| Heal Others (%): Heal Others At | Whole number 0 to 100, default 50 | yes | the dashboard's heal-others |
| Heal Others (%): Re-stam Others At | Whole number 0 to 100, default 10 | yes | the dashboard's restam-others |
| Heal Others (%): Infuse Others At | Whole number 0 to 100, default 10 | yes | the dashboard's infuse-others |
| Heal Others (%): Minimum Mana for Infusion (%) | Whole number 0 to 100, default 50 | yes | Auto-Heal (heal.infuse_own_mana_above) |
| Heal Others (%): Heal Others Range (m) | Whole number 1 to 200, default 30 | yes | Auto-Heal (heal.others_range) |
| Heal Others (%): Heal Others Top Off To | Whole number 0 to 100, default 0 | yes | Auto-Heal (heal.health_others_to). Top Off stops after 30 seconds without a cast or when a cast fails to restore the vital. |
| Heal Others (%): Re-stam Others Top Off To | Whole number 0 to 100, default 0 | yes | Auto-Heal (heal.stamina_others_to) |
| Heal Others (%): Infuse Others Top Off To | Whole number 0 to 100, default 0 | yes | Auto-Heal (heal.mana_others_to) |

## Combat (66 of 66 ported)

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
| Targeting: Targeting | Choice of Lowest health, Closest, Farthest, Least turning, default Lowest health | yes | Auto-Combat (combat.ranking). Choose between monsters with equal priority. The last option is unique to Pyreal. |
| Targeting: Target Lock | On/off, default on | yes | Auto-Combat (combat.target_lock) |
| Targeting: Fight selected monster first | On/off, default off | yes | Auto-Combat (combat.selected_first). Prioritize this target over all others up to disengage range. |
| Targeting: Melee through walls | On/off, default on | yes | Auto-Combat (combat.melee_through_walls) |
| Targeting: No melee on monsters in lava or acid | On/off, default on | yes | Auto-Combat (combat.melee_off_hazards). Pyreal only. |
| Targeting: Debuff every monster in range before attacking | On/off, default off | yes | Auto-Combat (combat.debuff_all) |
| Targeting: Debuffs only (no attack spells) | On/off, default off | yes | Auto-Combat (combat.debuffs_only) |
| Targeting: Vulned monsters first | On/off, default off | yes | Auto-Combat (combat.vulned_first) |
| Targeting: Attempts Before Blacklist | Whole number 1 to 20, default 3 | yes | Auto-Combat (combat.tries). Number of ineffective attacks before ignoring the monster for the duration below. |
| Targeting: Blacklist Timeout (sec) | Whole number 5 to 120, default 30 | yes | Auto-Combat (combat.unreached_seconds) |
| Targeting: No Progress Timeout (sec) | Whole number 0 to 300, default 0 | yes | Auto-Combat (combat.give_up_seconds). Set to 0 to keep trying indefinitely. The minimum timeout is 10 seconds. |
| Targeting: Cast Settle (ms) | Whole number 500 to 5000, default 1500 | yes | Auto-Combat (combat.attack_settle_ms). How long to wait before counting an attack as ineffective. |
| Weapon Swaps: Fast Weapon Swap | On/off, default on | yes | Auto-Combat (combat.fast_swap). Applies to Auto-Combat when switching to or from a casting weapon, between two melee weapons, or between two launchers that use the same ammunition. Each step waits for the previous server response. Auto-Buff and Auto-Heal use the standard weapon swap. |
| Weapon Swaps: Weapon Swaps Per Minute | Whole number 0 to 30, default 4 | yes | Auto-Combat (combat.swaps_per_minute) |
| Weapon Swaps: Weakness Swap Min Gain % | Whole number 0 to 200, default 20 | yes | Auto-Combat (combat.swap_gain_percent) |
| Weapon Swaps: Slayer Must Match Element | On/off, default off | yes | Auto-Combat (combat.slayer_element) |
| Weapon Swaps: No Swap Under Target Health % | Whole number 0 to 100, default 25 | yes | Auto-Combat (combat.keep_weapon_under_percent) |
| Weapon Swaps: Wait After Target Switch (ms) | Whole number 0 to 3000, default 750 | yes | Auto-Combat (combat.switch_wait_ms). Wait for the swap before attacking. |
| Weapon Swaps: Off-hand Default | Choice of Auto, Shield, Weapon, None, default Auto | yes | Auto-Combat (combat.off_hand) |
| Debuff While Armed: Swap to a Casting Weapon for Debuffs | On/off, default on | yes | Auto-Combat (combat.debuff_swap). Auto-Combat uses its debuff casting weapon. Debuff-only rules equip it regardless of this setting. |
| Debuff While Armed: Skip Swaps Under Attack | On/off, default on | yes | Auto-Combat (combat.debuff_swap_unhit) |
| Line Of Sight: Enable Raycasting | On/off, default on | yes | Auto-Combat (combat.sight). Check line of sight to monsters. When off, treat all monsters as visible. |
| Line Of Sight: Show Line of Sight | On/off, default off | yes | the line of sight drawn to the combat target. Draw a line on the ground to your target. Green means clear, red means blocked. Enable Lines to Other Monsters to see more targets. |
| Line Of Sight: Lines to Other Monsters | On/off, default off | yes | the lines of sight drawn to the other monsters |
| Line Of Sight: Use Arcs for Missile LoS | On/off, default off | yes | Auto-Combat (combat.missile_arcs). On by default. |
| Line Of Sight: Bow | Number 10 to 60, default 25 | yes | Auto-Combat (combat.bow_speed) |
| Line Of Sight: Crossbow | Number 10 to 80, default 40 | yes | Auto-Combat (combat.crossbow_speed) |
| Line Of Sight: Atlatl | Number 10 to 60, default 22 | yes | Auto-Combat (combat.thrown_speed). Includes atlatls and other thrown weapons. |
| Line Of Sight: Magic Arc | Number 10 to 60, default 40 | yes | Auto-Combat (combat.arc_speed) |
| Line Of Sight: Arrow Arc Height | Number 0 to 3, default 0.5 | yes | Auto-Combat (combat.arrow_arc_height). Matches RynthAi's Arc Clearance. Use a straight line for short shots with minimal arc. |
| Line Of Sight: Arrow Arc Length | Number 0 to 200, default 0 | yes | Auto-Combat (combat.arrow_arc_length). Pyreal only. |
| Line Of Sight: Spell Arc Height | Number 0 to 3, default 0 | yes | Auto-Combat (combat.spell_arc_height). Pyreal only. |
| Line Of Sight: Spell Arc Length | Number 0 to 200, default 0 | yes | Auto-Combat (combat.spell_arc_length). Pyreal only. |
| Line Of Sight: LoS Debug Log | On/off, default off | yes | Auto-Combat (combat.los_log). Log what is blocking a missile or arc spell in the Raycast trace and character log. Record each monster again only when the obstruction changes. |
| Hitting the Environment: Missile Response | Choice of Off, Move closer, New target, Move closer, then new target, default Off | yes | Auto-Combat (combat.env_missile). When disabled, Pyreal uses Attempts Before Blacklist and Blacklist Timeout for unreachable targets. By default, three failed shots or spells cause the macro to skip the monster for 30 seconds. |
| Hitting the Environment: Magic Response | Choice of Off, Move closer, New target, Move closer, then new target, default Off | yes | Auto-Combat (combat.env_magic). The server does not report spells that hit walls. Count any cast without a hit, resist or evade as blocked. |
| Hitting the Environment: Hits to trip | Whole number 1 to 10, default 2 | yes | Auto-Combat (combat.env_hits) |
| Hitting the Environment: Window (s) | Whole number 5 to 120, default 20 | yes | Auto-Combat (combat.env_window) |
| Hitting the Environment: Move closer by (m) | Whole number 1 to 30, default 6 | yes | Auto-Combat (combat.env_step) |
| Hitting the Environment: Closest (m) | Whole number 1 to 30, default 3 | yes | Auto-Combat (combat.env_closest) |
| Hitting the Environment: Skip target (s) | Whole number 5 to 300, default 30 | yes | Auto-Combat (combat.env_skip) |
| Missile Ammo Crafting: Enable Missile Crafting | On/off, default on | yes | Auto-Combat (combat.missile_crafting). When your equipped weapon runs out of ammunition, craft more from bundles in your packs. |
| Missile Ammo Crafting: Ammo to Make | Choice of 49 choices, default Highest available | yes | Auto-Combat (combat.ammo_kind) |
| Missile Ammo Crafting: Make Ammo When Low | On/off, default off | yes | Auto-Combat (combat.make_ammo_when_low) |
| Missile Ammo Crafting: When Fewer Than | Whole number 1 to 5000, default 100 | yes | Auto-Combat (combat.make_ammo_below) |
| Missile Ammo Crafting: Make Up To | Whole number 1 to 10000, default 500 | yes | Auto-Combat (combat.make_ammo_up_to) |
| Missile Ammo Crafting: Make Ammo Now | Button "Make Now" | yes | sends Auto-Combat a command. Report in chat whether Auto-Combat started crafting ammunition. |
| Missile Ammo Crafting: Stop Making Ammo | Button "Stop" | yes | sends Auto-Combat a command |
| Missile Ammo Crafting: Ammo Status | Button "Say It" | yes | sends Auto-Combat a command |
| Pull Away (Kite): Pull Distance (m) | Whole number 3 to 100, default 20 | yes | Auto-Combat (combat.kite_metres). Applies to monsters whose rules call for backing away. |
| Pull Away (Kite): Tag Before Fleeing | On/off, default on | yes | Auto-Combat (combat.kite_tag_first) |
| Pets: Summon Pets | On/off, default off | yes | Auto-Combat (combat.summon) |
| Pets: Pet Min Monsters | Whole number 1 to 20, default 1 | yes | Auto-Combat (combat.pet_monsters) |
| Pets: Pet Range | Whole number 1 to 50, default 5 | yes | Auto-Combat (combat.pet_range) |

## Spell Combat (30 of 30 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Attack Spell Shapes (Default monster): Use streaks | On/off, default off | yes | The monster rule for anything else (shape.streak). Allow this spell shape in the default monster rule. New characters use bolts only. Older saved rules may also have rings and walls enabled. War Magic and Void Magic prioritize rings, walls and blasts with Blast Range set, then try arcs, streaks, blasts and bolts. |
| Attack Spell Shapes (Default monster): Use arcs | On/off, default off | yes | The monster rule for anything else (shape.arc). Allow this spell shape in the default monster rule. New characters use bolts only. Older saved rules may also have rings and walls enabled. War Magic and Void Magic prioritize rings, walls and blasts with Blast Range set, then try arcs, streaks, blasts and bolts. |
| Attack Spell Shapes (Default monster): Use blasts | On/off, default off | yes | The monster rule for anything else (shape.blast). Allow this spell shape in the default monster rule. New characters use bolts only. Older saved rules may also have rings and walls enabled. War Magic and Void Magic prioritize rings, walls and blasts with Blast Range set, then try arcs, streaks, blasts and bolts. |
| Attack Spell Shapes (Default monster): Use bolts | On/off, default on | yes | The monster rule for anything else (shape.bolt). Allow this spell shape in the default monster rule. New characters use bolts only. Older saved rules may also have rings and walls enabled. War Magic and Void Magic prioritize rings, walls and blasts with Blast Range set, then try arcs, streaks, blasts and bolts. |
| Attack Spell Shapes (Default monster): Use rings when monsters crowd | On/off, default off | yes | The monster rule for anything else (shape.ring). Allow this spell shape in the default monster rule. New characters use bolts only. Older saved rules may also have rings and walls enabled. War Magic and Void Magic prioritize rings, walls and blasts with Blast Range set, then try arcs, streaks, blasts and bolts. |
| Attack Spell Shapes (Default monster): Use walls when monsters line up | On/off, default off | yes | The monster rule for anything else (shape.wall). Allow this spell shape in the default monster rule. New characters use bolts only. Older saved rules may also have rings and walls enabled. War Magic and Void Magic prioritize rings, walls and blasts with Blast Range set, then try arcs, streaks, blasts and bolts. |
| Attack Spell Shapes (Default monster): Per monster | Button "Open Monsters" | yes | opens the Monsters window. Open the Monsters window. |
| Void Magic Debuffs (Default monster): Corrosion | On/off, default off | yes | The monster rule for anything else (debuff.corrosion). The same switch as Debuffs in the DEFAULT row of the Monsters window. Requires Void Magic training, the spell and its components, and a caster. |
| Void Magic Debuffs (Default monster): Corruption | On/off, default off | yes | The monster rule for anything else (debuff.corruption). The same switch as Debuffs in the DEFAULT row of the Monsters window. Requires Void Magic training, the spell and its components, and a caster. |
| Void Magic Debuffs (Default monster): Destructive Curse | On/off, default off | yes | The monster rule for anything else (debuff.destructive). The same switch as Debuffs in the DEFAULT row of the Monsters window. Requires Void Magic training, the spell and its components, and a caster. |
| Void Magic Debuffs (Default monster): Weakening Curse | On/off, default off | yes | The monster rule for anything else (debuff.weaken). The same switch as Debuffs in the DEFAULT row of the Monsters window. Requires Void Magic training, the spell and its components, and a caster. |
| Void Magic Debuffs (Default monster): Festering Curse | On/off, default off | yes | The monster rule for anything else (debuff.festering). The same switch as Debuffs in the DEFAULT row of the Monsters window. Requires Void Magic training, the spell and its components, and a caster. |
| Void Magic Debuffs (Default monster): Imperil, vulnerabilities and others | Button "Open Monsters" | yes | opens the Monsters window |
| Casting: Attack Spell Delay (ms) | Whole number 0 to 5000, default 1500 | yes | Auto-Combat (combat.spell_delay_ms). This interval also applies to debuffs. The maximum delay for the first spell against a new target is 300 ms. |
| Casting: Stuck Cast Break (ms) | Whole number 0 to 20000, default 8000 | yes | Auto-Buff (buff.stuck_cast_break_ms). Applies to healing, buffing and attack spells. Ring spells allow extra time because they take longer to cast. |
| Casting: Cast Dispel Self | On/off, default off | yes | Auto-Heal (heal.cast_dispel_self). Auto-Heal casts this after restoring your vitals and before healing others. |
| Casting: Use Dispel Items | On/off, default off | yes | Auto-Heal (heal.use_dispel_items). Auto-Heal uses these after Cast Dispel Self. |
| Ring Spell Override: Min Ring Targets | Whole number 1 to 20, default 4 | yes | Auto-Combat (combat.ring_targets) |
| Blast Spell Override: Blast Range (m) | Whole number 0 to 100, default 0 | yes | the dashboard's blast. RynthAi's combat "yards" are the game's meters, as Pyreal's are. |
| Blast Spell Override: Min Blast Targets | Whole number 1 to 20, default 3 | yes | Auto-Combat (combat.blast_targets) |
| Wall Spell Override: Wall Range (m) | Whole number 0 to 100, default 0 | yes | Auto-Combat (combat.wall_range). RynthAi's combat "yards" are the game's meters, as Pyreal's are. |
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
| Standard Ranges (Meters): Monster Range | Whole number 1 to 200, default 50 | yes | the dashboard's monster-range. RynthAi's combat "yards" are the game's meters, as Pyreal's are. |
| Standard Ranges (Meters): Ring Range | Whole number 1 to 50, default 5 | yes | the dashboard's ring-range. RynthAi's combat "yards" are the game's meters, as Pyreal's are. |
| Standard Ranges (Meters): Approach Range | Whole number 1 to 50, default 4 | yes | the dashboard's approach-range. RynthAi's combat "yards" are the game's meters, as Pyreal's are. |
| Standard Ranges (Meters): Disengage Range | Whole number 0 to 200, default 0 | yes | Auto-Combat (combat.disengage). RynthAi's combat "yards" are the game's meters, as Pyreal's are. |
| Corpse Acquisition (Yards): Corpse Max (yd) | Number 0.5 to 50, default 10 | yes | the dashboard's corpse-range. Stored in yards for RynthAi compatibility. |
| Corpse Acquisition (Yards): Corpse Min (yd) | Number 0.5 to 20, default 2 | yes | The Rynth looter (rynth.range_min_yards). How close to get before looting a corpse. Capped at Corpse Max. |
| Corpse Acquisition (Yards): Walk to Corpse Min before opening | On/off, default on | yes | The Rynth looter (rynth.walk_to_corpse_min). Before opening a corpse, move within Corpse Min. Pyreal avoids known traps on the way. When disabled, the server handles movement after the open request. Enabled by default. |

## Navigation (46 of 46 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Boost Nav Priority | On/off, default off | yes | Where to Hunt: boost nav priority |
| Nav point reach (m) | Number 0.5 to 20, default 1.5 | yes | the dashboard's nav-reach. The minimum distance is 0.5 meters. Adjust in increments of 0.1 meters. |
| Follow Through Portals | On/off, default on | yes | Where to Hunt (hunt.follow_portals). In Pyreal, you can disable portal use while following. RynthAi follows the leader through portals automatically. |
| Assist The Leader | On/off, default off | yes | The engine (follow.assist). Pyreal only. |
| Nav Marker Display: Breadcrumbs | On/off, default on | yes | the breadcrumb trail switch. The one switch for the trail: on, it is kept and drawn on the ground and on the Navigation window's map. How far apart the breadcrumbs are laid and how many are kept are under Route Recording. |
| Nav Marker Display: Ring Thickness | Number 1 to 16, default 6 | yes | the navigation marks' ring thickness |
| Nav Marker Display: Line Thickness | Number 1 to 16, default 6 | yes | the navigation marks' line thickness |
| Nav Marker Display: Waypoint Labels | Choice of Off, Numbers, Numbers and names, default Numbers | yes | the navigation marks' labels. Numbers at first. Names give the kind of thing done at a point, such as portal or jump. Off hides every label, the next points' too. |
| Nav Marker Display: Guide Line | On/off, default off | yes | the navigation marks' guide line. Draw a ground trail to the next route point. When both endpoints are outdoors, the trail extends to the point at any distance and follows the path around obstacles. Disabled by default. |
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
| Doors: Open Doors While Navigating | On/off, default off | yes | Where to Hunt: open doors. When off, Pyreal still opens doors blocking your path. |
| Doors: Door Detection Range (yd) | Number 0.1 to 70, default 5 | yes | Where to Hunt: door range |
| Doors: Only Doors On My Path | On/off, default off | yes | Where to Hunt: only doors on my path |
| Doors: Auto-Unlock Doors | On/off, default off | yes | Where to Hunt: unlock doors. During navigation, patrols and hunts, try up to four keys from your packs and three lockpicks before looking for a path around a locked door. |
| Doors: Attack Through Doors | On/off, default on | yes | Where to Hunt (hunt.attack_through_doors). Attack Through Doors does not use keys or lockpicks. Enable Auto-Unlock Doors to use them while navigating. |
| Use When Passing: Objects | Text, default empty | yes | Where to Hunt (hunt.use_names) |
| Use When Passing: Activation Range (yd) | Number 1 to 20, default 5 | yes | Where to Hunt (hunt.use_reach) |
| Getting Back On Route: Go To Closest Waypoint | On/off, default on | yes | Where to Hunt: go to closest waypoint. A route started again still begins as Pyreal begins one. |
| Dungeon Patrol: Coverage | Choice of Whole dungeon, Loops only, Everything, Sweep (by sight), default Whole dungeon | yes | Where to Hunt (hunt.coverage). Dead ends are counted over Pyreal's rooms. Once through, then stop is Pyreal's own. |
| Dungeon Patrol: Sight Distance (m) | Number 5 to 60, default 20 | yes | Where to Hunt: sight distance |
| Dungeon Patrol: Skip Dead Ends Up To (cells) | Whole number 0 to 30, default 10 | yes | Where to Hunt: skip dead ends |
| Dungeon Patrol: Patrol Follows Monsters | On/off, default on | yes | Where to Hunt (hunt.follows_monsters). It runs the dungeon hunt's rounds (/ra dunhunt rounds) under the name Dungeon Patrol. Explore chosen under Coverage still explores. |
| Dungeon Patrol: Avoid Lava/Acid Floors | On/off, default on | yes | Where to Hunt (hunt.avoid_floors). The floor pictures are listed in HazardTextures.txt in Pyreal's RynthSuite folder, as RynthAi lists them. /ra hazard learnhere adds one. |
| Dungeon Patrol: Traverse Known Traps | On/off, default off | yes | Where to Hunt (hunt.traverse_traps) |
| Dungeon Patrol: Distance From Walls (m) | Number 0.5 to 4, default 2.5 | yes | Where to Hunt (hunt.wall_metres). Kept in meters. |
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
| Steering: Post-Portal Delay (s) | Number 0 to 30, default 4 | yes | Where to Hunt: post-portal delay. Pause the route for this long after teleporting, including portals and recalls on the route. |

## Buffing (47 of 47 ported)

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
| Use Buff Items | On/off, default on | yes | Auto-Buff (buff.use_items). Auto-Buff uses these items only when enabled and outside combat. |
| Buff with the best melee-defense wand | On/off, default off | yes | Auto-Buff (buff.wand_defense). A caster whose melee defense isn't known until it is looked at counts as none. |
| Protections (untick to skip): Armor | On/off, default on | yes | Auto-Buff (buff.cast.armor). When unchecked, Auto-Buff skips this spell. |
| Protections (untick to skip): Fire Protection | On/off, default on | yes | Auto-Buff (buff.cast.fire_protection). When unchecked, Auto-Buff skips this spell. |
| Protections (untick to skip): Cold Protection | On/off, default on | yes | Auto-Buff (buff.cast.cold_protection). When unchecked, Auto-Buff skips this spell. |
| Protections (untick to skip): Acid Protection | On/off, default on | yes | Auto-Buff (buff.cast.acid_protection). When unchecked, Auto-Buff skips this spell. |
| Protections (untick to skip): Lightning Protection | On/off, default on | yes | Auto-Buff (buff.cast.lightning_protection). When unchecked, Auto-Buff skips this spell. |
| Protections (untick to skip): Blade Protection | On/off, default on | yes | Auto-Buff (buff.cast.blade_protection). When unchecked, Auto-Buff skips this spell. |
| Protections (untick to skip): Piercing Protection | On/off, default on | yes | Auto-Buff (buff.cast.piercing_protection). When unchecked, Auto-Buff skips this spell. |
| Protections (untick to skip): Bludgeoning Protection | On/off, default on | yes | Auto-Buff (buff.cast.bludgeoning_protection). When unchecked, Auto-Buff skips this spell. |
| Banes (untick to skip): Impenetrability | On/off, default on | yes | Auto-Buff (buff.cast.impenetrability). When unchecked, Auto-Buff skips this spell. |
| Banes (untick to skip): Flame Bane | On/off, default on | yes | Auto-Buff (buff.cast.flame_bane). When unchecked, Auto-Buff skips this spell. |
| Banes (untick to skip): Frost Bane | On/off, default on | yes | Auto-Buff (buff.cast.frost_bane). When unchecked, Auto-Buff skips this spell. |
| Banes (untick to skip): Acid Bane | On/off, default on | yes | Auto-Buff (buff.cast.acid_bane). When unchecked, Auto-Buff skips this spell. |
| Banes (untick to skip): Lightning Bane | On/off, default on | yes | Auto-Buff (buff.cast.lightning_bane). When unchecked, Auto-Buff skips this spell. |
| Banes (untick to skip): Blade Bane | On/off, default on | yes | Auto-Buff (buff.cast.blade_bane). When unchecked, Auto-Buff skips this spell. |
| Banes (untick to skip): Piercing Bane | On/off, default on | yes | Auto-Buff (buff.cast.piercing_bane). When unchecked, Auto-Buff skips this spell. |
| Banes (untick to skip): Bludgeoning Bane | On/off, default on | yes | Auto-Buff (buff.cast.bludgeoning_bane). When unchecked, Auto-Buff skips this spell. |
| Buff Difficulty (Min Buffed Skill): Level 1 | Whole number 1 to 500, default 35 | yes | Auto-Buff (buff.level_1). Level I is always cast, whatever its number. |
| Buff Difficulty (Min Buffed Skill): Level 2 | Whole number 1 to 500, default 85 | yes | Auto-Buff (buff.level_2) |
| Buff Difficulty (Min Buffed Skill): Level 3 | Whole number 1 to 500, default 135 | yes | Auto-Buff (buff.level_3) |
| Buff Difficulty (Min Buffed Skill): Level 4 | Whole number 1 to 500, default 185 | yes | Auto-Buff (buff.level_4) |
| Buff Difficulty (Min Buffed Skill): Level 5 | Whole number 1 to 500, default 235 | yes | Auto-Buff (buff.level_5) |
| Buff Difficulty (Min Buffed Skill): Level 6 | Whole number 1 to 500, default 285 | yes | Auto-Buff (buff.level_6) |
| Buff Difficulty (Min Buffed Skill): Level 7 | Whole number 1 to 500, default 335 | yes | Auto-Buff (buff.level_7) |
| Buff Difficulty (Min Buffed Skill): Level 8 | Whole number 1 to 500, default 435 | yes | Auto-Buff (buff.level_8) |
| Buff Bot: Accept buff requests by tell | On/off, default off | yes | Buff Bot (buffbot.enabled). Buff Bot and Trade Shop each send at most one reply every 1.2 seconds. Server restrictions may apply. |
| Buff Bot: Keyword | Text, default buffs | yes | Buff Bot (buffbot.keyword) |
| Buff Bot: Range | Number 2 to 60, default 20 | yes | Buff Bot (buffbot.range) |
| Buff Bot: Queue Limit | Whole number 1 to 50, default 10 | yes | Buff Bot (buffbot.max_queue) |
| Buff Bot: Allow Requests From Anyone | On/off, default on | yes | Buff Bot (buffbot.anyone) |
| Buff Bot: My Fellowship | On/off, default on | yes | Buff Bot (buffbot.fellowship) |
| Buff Bot: My Allegiance | On/off, default off | yes | Buff Bot (buffbot.allegiance) |
| Buff Bot: Allowed Characters | Text, default empty | yes | Buff Bot (buffbot.allow) |
| Buff Bot: Buffs to Cast | Text, default empty | yes | Buff Bot (buffbot.buffs). Cast the highest level of each spell your character knows. |

## Looting (43 of 43 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Loot Profile | Choice of (the loot profiles), default (the loot profiles) | yes | Auto-Loot: profile. The first choice is Pyreal's Keep marks only, with no profile. |
| Enable Looting | On/off, default off | yes | the Auto-Loot switch. Auto-Loot's switch. |
| Boost Loot Priority | On/off, default off | yes | The Rynth looter (rynth.boost) |
| Loot Mode | Choice of Profile, Rares and needed mana stones only, default Profile | yes | The Rynth looter (rynth.loot_mode) |
| Loot Only Rare Corpses | On/off, default off | yes | The Rynth looter (rynth.only_rare_corpses) |
| Learn Unknown Spells | On/off, default on | yes | The Rynth looter (rynth.read_unknown_scrolls) |
| Pickup with macro off | On/off, default on | yes | The Rynth looter (rynth.pickup_chests). Applies only to chests you open while Looting is off. The looter follows your loot rules. |
| Leave the chest open | On/off, default on | yes | The Rynth looter (rynth.pickup_leave_open) |
| Loot Nearby Chests | On/off, default off | yes | The Rynth looter (rynth.nearby_chests). Loot corpses before chests. Skip chests on floor tiles that previously caused damage. If approaching a chest triggers a trap, ignore that chest until it disappears. |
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
| Looter: Mark Sell Loot As Junk | On/off, default off | yes | The Rynth looter (rynth.mark_sell_junk) |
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
| Corpse Ownership: Travel Back To My Corpse | On/off, default off | yes | Staying Safe (safe.travel_back). Travel Back To My Corpse works independently of Keep Hunting After Death. If Keep Hunting After Death is off, other enabled features resume at the corpse. |
| Corpse Ownership: Where Is My Corpse | Button "Say in chat" | yes | sets a waypoint at the recorded outdoor corpse location and opens the map. Open the map and set a waypoint at your last recorded outdoor corpse location. |
| Corpse Ownership: Go To My Corpse | Button "Go" | yes | requests a route to the recorded outdoor corpse location and starts travel when the route is ready. Navigate plans and follows a single route to the recorded corpse location. Available only for outdoor deaths. |
| Corpse Ownership: Stop Travel to My Corpse | Button "Stop" | yes | cancels pending travel to your corpse or stops the trip in progress, turning off Nav without interrupting other RynthSuite features |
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
| Packs: Enable Autostack | On/off, default on | yes | The Rynth looter (rynth.auto_stack). Auto Stack combines partial stacks while the macro is running, even when Auto-Loot is off. Stacking pauses while a corpse is open. |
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
| Giving And Trading: Give Interval (ms) | Whole number 0 to 2000, default 0 | yes | AutoTrade (trade.give_interval_ms). The least time between two items a meta gives. Plugins give as fast as the server takes them. |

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

## Crafting (5 of 5 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Auto-Confirm Crafting: Auto-Confirm Crafting | On/off, default off | yes | Auto-Confirm Crafting (/ra autoconfirm) |
| Auto-Confirm Crafting: Lowest Chance (%) | Whole number 50 to 100, default 100 | yes | Auto-Confirm Crafting: the lowest chance (/ra autoconfirm) |
| Make Kits When Low: Make Kits When Low | On/off, default off | yes | Make Kits When Low (/ra kits auto) |
| Make Kits When Low: When Fewer Than | Whole number 1 to 50, default 2 | yes | Make Kits When Low: when fewer than (/ra kits auto below) |
| Make Kits When Low: Make Up To | Whole number 1 to 100, default 5 | yes | Make Kits When Low: make up to (/ra kits auto upto) |

## Sorting (6 of 6 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Auto-Sort: Auto-Sort | On/off, default off | yes | RynthSort: Auto-sort |
| Auto-Sort: Sort During Fights | On/off, default off | yes | RynthSort: moves while Auto-Combat fights |
| Timing: Wait Before New Loot Moves (sec) | Whole number 0 to 30, default 5 | yes | RynthSort: the wait before new loot moves |
| Timing: Leave Items I Use Alone For (min) | Whole number 0 to 30, default 3 | yes | RynthSort: how long an item the player used is left alone |
| Timing: Pause Between Moves (ms) | Whole number 100 to 3000, default 300 | yes | RynthSort: Auto-sort's pause between moves |
| Tidy Pack: Use RynthSort for Tidy Pack | On/off, default off | yes | the Settings window's Interface page: Use RynthSort for Tidy Pack |

## Item Order (4 of 4 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Inside Packs: Put Items in Order Inside Packs | On/off, default on | yes | RynthSort: items in order inside each pack |
| Inside Packs: Group by Kind First | On/off, default off | yes | RynthSort: by kind before name |
| Main Pack: Keep Handy Items at the Front | On/off, default off | yes | RynthSort: handy items at the main pack's front |
| Main Pack: Handy List | Button "Edit List" | yes | opens RynthSort at its handy list |

## Records (2 of 2 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Inventory Records: Mark Records Stale After (days) | Whole number 1 to 365, default 7 | yes | Global Inventory: the days until a record is stale |
| Storage: Storage Container Words | Text, default storage, vault, bank, locker, stash | yes | Global Inventory: the words that name a storage container |

## Translation (8 of 8 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Chat Translate: Translate Chat | On/off, default off | yes | Chat Translate: its switch |
| Chat Translate: Incoming | On/off, default on | yes | Chat Translate: incoming messages |
| Chat Translate: Outgoing | On/off, default off | yes | Chat Translate: outgoing messages |
| Messages: Skip My Own Messages | On/off, default on | yes | Chat Translate: the player's own messages |
| Messages: Show Translations in Chat | On/off, default on | yes | Chat Translate: translations in chat |
| Messages: Show My Original Message After Sending | On/off, default on | yes | Chat Translate: the original of what was sent |
| Messages: Send the Original if Translation Fails | On/off, default on | yes | Chat Translate: what is sent after a failure |
| Messages: Translation Bypass Prefix | Text, default \ | yes | Chat Translate: the bypass prefix |

## Languages (3 of 3 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Incoming: Receive Language | Choice of 29 choices, default English | yes | Chat Translate: the receive language |
| Incoming: Incoming Source Language | Choice of 30 choices, default Auto-detect | yes | Chat Translate: the incoming language |
| Outgoing: Default Send Language | Choice of 29 choices, default Spanish | yes | Chat Translate: the send language at login |

## Channels (3 of 3 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Channels: Listen On | Any of Local, Tell, Fellowship, Allegiance, Patron, Vassals, Covassals, Monarch, General, Trade, LFG, Roleplay, Society, Olthoi | yes | Chat Translate: the channels listened to |
| Channels: Send On | Any of Local, Tell, Fellowship, Allegiance, Patron, Vassals, Covassals, Monarch, General, Trade, LFG, Roleplay, Society, Olthoi | yes | Chat Translate: the channels sent on |
| Channels: Default Channels | Button "Restore" | yes | sets Chat Translate's channels to the public ones |

## Service (7 of 7 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Translation Service: Service | Choice of Google Cloud Translation, DeepL, LibreTranslate, default Google Cloud Translation | yes | Chat Translate: the service |
| Translation Service: API Key | Hidden text, default empty | yes | Chat Translate: the API key, in the computer's secret store |
| Translation Service: Saved Key | Button "Clear" | yes | removes Chat Translate's saved API key |
| Translation Service: Address | Text, default empty | yes | Chat Translate: the service's address |
| Translation Service: Minimum Request Interval (ms) | Whole number 250 to 10000, default 750 | yes | Chat Translate: the least time between requests |
| Test: Test Message | Text, default empty | yes | Chat Translate: the test message, for this session |
| Test: Translate the Test Message | Button "Test" | yes | translates the test message |

## Quests (5 of 5 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Quest List: Check Daily for a Newer List | On/off, default off | yes | RynthOracle: the quest list's daily check |
| Quest List: Newer List | Button "Check Now" | yes | checks GitHub for a newer quest list |
| Quest List: Bundled List | Button "Go Back" | yes | removes the downloaded quest list |
| This Server: Quest Files | Button "Read Again" | yes | reads RynthOracle's quest files again |
| Reading Your Quests: Hide Replies to Oracle's Requests | On/off, default off | yes | RynthOracle: its replies in chat |

## Timers (3 of 3 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Quest Timers: Say When a Quest Timer Is Up | On/off, default off | yes | RynthOracle: the timers' lines in chat |
| Quest Timers: All the Quests You Hold | On/off, default off | yes | RynthOracle: which quests those lines are for |
| Void Timers: Show the Void Window at Login | On/off, default off | yes | RynthOracle: the Void window at login |

## Guide (4 of 4 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| AC Community Wiki: Wiki Feed | On/off, default off | yes | RynthOracle: the wiki feed |
| AC Community Wiki: Read Daily at Login | On/off, default off | yes | RynthOracle: the wiki feed's daily read |
| AC Community Wiki: Edited Pages | Button "Read Now" | yes | reads the wiki pages edited since the last read |
| Guide List: Hide Done Quests | On/off, default off | yes | RynthOracle: the Guide tab's Hide done |

## Ask (5 of 5 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| AI Answers: Ask an AI | On/off, default off | yes | RynthOracle: AI answers |
| AI Answers: Base URL | Text, default https://openrouter.ai/api/v1 | yes | RynthOracle: the AI provider's address |
| AI Answers: Model | Text, default openrouter/auto | yes | RynthOracle: the AI provider's model |
| AI Answers: API Key | Hidden text, default empty | yes | RynthOracle: the API key, in the computer's secret store |
| AI Answers: Saved Key | Button "Clear" | yes | removes the saved API key |

## About (0 of 0 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |

## Terrain (5 of 5 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Ground Overlays: Unclimbable Slopes | On/off, default off | yes | RynthVision: ground too steep to climb, colored. Judged on the original land as the server judges it. |
| Ground Overlays: Impassable Water | On/off, default off | yes | RynthVision: water that stops a character, colored. Judged on the original land as the server judges it. |
| Ground Overlays: Traps And Hazard Floors | On/off, default off | yes | Pyreal's own: traps and hazard floors, colored. Pyreal only. |
| Ground Overlays: Radar Rings | On/off, default off | yes | RynthVision: the radar's rings on the ground round the character. At the distances of Pyreal's Radar Rings, two of them. RynthVision has one ring at a range of its own, and starts with it on. |
| Ground Overlays: Overlay Look | Choice of Subtle, Visible, default Visible | yes | how strongly the overlays are drawn. Pyreal only. |

## Light (4 of 4 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Dungeon Light: Dungeon Light | On/off, default off | yes | RynthVision: the dungeon light |
| Dungeon Light: Light Strength (%) | Whole number 0 to 100, default 40 | yes | RynthVision: the light's strength |
| Dungeon Light: Light Color | Choice of White, Torch, Moon, default White | yes | RynthVision: the light's color |
| Dungeon Light: Where It Lights | Choice of Dungeons, Indoors, Everywhere, default Dungeons | yes | RynthVision: where the light works |

## Markers (3 of 3 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| World Markers: Show Markers | On/off, default on | yes | RynthVision: markers drawn in the world |
| World Markers: Marker Range | Whole number 20 to 500, default 150 | yes | RynthVision: how far off markers are seen |
| World Markers: Your Markers | Button "Open" | yes | opens RynthVision at its markers |

## Combat Text (3 of 3 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Gains Over Your Character: Experience | On/off, default on | yes | RynthVision: experience gained, over the character. Pyreal draws it as it draws damage. |
| Gains Over Your Character: Luminance | On/off, default on | yes | RynthVision: luminance gained, over the character. Pyreal draws it as it draws damage. |
| Gains Over Your Character: Radiance | On/off, default on | yes | RynthVision: Radiance gained, over the character. Pyreal draws it as it draws damage. |

## Diagnostics (3 of 3 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Logging & Debugging: Debug to chat | On/off, default off | yes | Diagnostics (diag.debug_to_chat). The lines of the categories checked below also go to the chat, each with its category in brackets. Kept for each character. |
| Logging & Debugging: Log Folder | Button "Open" | yes | opens the automation log's folder. Opens the folder of the automation logs, one file for each character. |
| Trace Per Category: Categories | Trace categories | yes | Diagnostics (diag.trace). Each checked category writes its lines to Trace, in the automation log folder, one file for each category and day for each character. A category set to Info also writes them to the character's log, which LoS Debug Log does for Raycast. |

## Left out on purpose

These RynthAi rows are not drawn or counted.

| Row | Why |
| --- | --- |
| Interface: RynthAi Dashboard Look | Pyreal keeps one dashboard look. Its Settings window and dashboard reach everything the Classic look's tabs hold. |
| Interface: All Panels | Interface Text Size sets Pyreal's Interface Scale. RynthCore applies All Panels scaling on top of it. |
| Interface: Shortcut bar size | Pyreal scales its interface elements itself, so RynthSuite's size choices for the retail toolbar's place have nothing to size. |
| Interface: Game panel buttons size | Pyreal scales its interface elements itself, so RynthSuite's size choices for the retail toolbar's place have nothing to size. |
| Interface: Selection size | Pyreal scales its interface elements itself, so RynthSuite's size choices for the retail toolbar's place have nothing to size. |
| General: Vaulted Dungeons | Vaulted Dungeons is a switch of RynthILT, a plugin for one server's own feature. |
| Looting: Jump Height | RynthAi's Jump When Looting uses a small jump of one height, so the setting does nothing there either. |

## What to build next

Grouped by feature, the largest first. Each says what the rows need.

