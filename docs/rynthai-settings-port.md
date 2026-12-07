# RynthAi's Settings in Pyreal

Written by the `rynth_settings` window's audit from the tables the window draws from, so it matches the window: do not edit it by hand. A row is ported when it is bound to a Pyreal setting that the window reads and writes live. Every other row is drawn greyed with Not ported yet, and the sentence below says what Pyreal is missing.

133 of 353 settings are ported; 220 are not.

| Tab | Ported | Settings |
| --- | --- | --- |
| Interface | 9 | 74 |
| Game Client | 1 | 12 |
| Hotkeys | 0 | 2 |
| General | 13 | 22 |
| Recharge | 12 | 16 |
| Combat | 34 | 49 |
| Spell Combat | 12 | 24 |
| Ranges | 5 | 6 |
| Navigation | 6 | 43 |
| Buffing | 23 | 37 |
| Looting | 13 | 31 |
| Inventory | 4 | 20 |
| Vendoring | 0 | 9 |
| Diagnostics | 1 | 8 |

## Interface (9 of 74 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Look: RynthAi Dashboard Look | Choice of Modern (compact), Classic (retail), default Modern (compact) | no | Pyreal's RynthAi panel has one look, with no retail-style one. |
| Look: Theme | Choice of RynthCore, (presets and saved schemes), Custom, default RynthCore | yes | Pyreal Options: colour scheme. Pyreal's own colour schemes, kept on this PC. |
| Look: Save colours as | Text, default empty | no | Pyreal's colour schemes are fixed (Theme picks one). It has no colours of your own to set, save or delete. |
| Look: Saved scheme | Button "Delete it" | no | Pyreal's colour schemes are fixed (Theme picks one). It has no colours of your own to set, save or delete. |
| Look: Accent | Colour, default #5BD6C8 | no | Pyreal's colour schemes are fixed (Theme picks one). It has no colours of your own to set, save or delete. |
| Look: Highlight | Colour, default #E8B23C | no | Pyreal's colour schemes are fixed (Theme picks one). It has no colours of your own to set, save or delete. |
| Look: Background | Colour, default #101820 | no | Pyreal's colour schemes are fixed (Theme picks one). It has no colours of your own to set, save or delete. |
| Look: Title bars | Colour, default #1A2733 | no | Pyreal's colour schemes are fixed (Theme picks one). It has no colours of your own to set, save or delete. |
| Look: Buttons | Colour, default #22303D | no | Pyreal's colour schemes are fixed (Theme picks one). It has no colours of your own to set, save or delete. |
| Look: Borders | Colour, default #3A4B5C | no | Pyreal's colour schemes are fixed (Theme picks one). It has no colours of your own to set, save or delete. |
| Look: Text | Colour, default #D8E1E8 | no | Pyreal's colour schemes are fixed (Theme picks one). It has no colours of your own to set, save or delete. |
| Look: Muted text | Colour, default #8497A8 | no | Pyreal's colour schemes are fixed (Theme picks one). It has no colours of your own to set, save or delete. |
| Look: Reset Colours | Button "Use RynthCore's" | yes | sets the Horizon colour scheme. Puts back Pyreal's usual scheme, Horizon. |
| Text Size (in-game panels): All Panels | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | yes | Pyreal Options: Interface Scale. Pyreal's Interface Scale: the size of every window and the HUD together, in the steps the game window's size allows. |
| Text Size (in-game panels): Size Each Panel Separately | On/off, default off | no | Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own. |
| Text Size (in-game panels): RynthAi Dashboard | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | no | Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own. |
| Text Size (in-game panels): Meta | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | no | Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own. |
| Text Size (in-game panels): Damage | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | no | Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own. |
| Text Size (in-game panels): Settings | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | no | Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own. |
| Text Size (in-game panels): Monsters | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | no | Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own. |
| Text Size (in-game panels): Nav | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | no | Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own. |
| Text Size (in-game panels): Items | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | no | Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own. |
| Text Size (in-game panels): Lua | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | no | Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own. |
| Text Size (in-game panels): Radar | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | no | Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own. |
| Text Size (in-game panels): Chat Filters | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | no | Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own. |
| Text Size (in-game panels): RynthNav | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | no | Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own. |
| Text Size (in-game panels): Vision | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | no | Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own. |
| Text Size (in-game panels): Status | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | no | Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own. |
| Text Size (in-game panels): Log | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | no | Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own. |
| Text Size (in-game panels): Tracker | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | no | Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own. |
| RynthCore Toolbar: Toolbar | Choice of 100%, 110%, 120%, 130%, 140%, 150%, 160%, 170%, 180%, 190%, 250%, default 100% | no | Pyreal has no RynthCore icon bar to size or lay out. |
| RynthCore Toolbar: Toolbar Rows | Choice of 1, 2, 3, 4, 5, 6, default 1 | no | Pyreal has no RynthCore icon bar to size or lay out. |
| RynthCore Toolbar: Toolbar Icons Per Row | Choice of 30 choices, default No limit | no | Pyreal has no RynthCore icon bar to size or lay out. |
| Hide The Game's Own: Hide retail radar | On/off, default off | no | Pyreal draws its own interface and never the retail pieces, so there are none to hide. |
| Hide The Game's Own: Hide retail power bar | On/off, default off | no | Pyreal draws its own interface and never the retail pieces, so there are none to hide. |
| Hide The Game's Own: Hide retail vitals bar | On/off, default off | no | Pyreal draws its own interface and never the retail pieces, so there are none to hide. |
| Hide The Game's Own: Hide retail toolbar | On/off, default off | no | Pyreal draws its own interface and never the retail pieces, so there are none to hide. |
| Hide The Game's Own: Hide retail spell bar | On/off, default off | no | Pyreal draws its own interface and never the retail pieces, so there are none to hide. |
| Hide The Game's Own: Rynth loot window | On/off, default off | no | Pyreal's loot window is the only one it has, so there is nothing to turn off or cover. |
| Hide The Game's Own: Hide AC's loot window | On/off, default off | no | Pyreal's loot window is the only one it has, so there is nothing to turn off or cover. |
| Hide The Game's Own: AC's own bags | Button "Use AC's bags" | no | Pyreal has no retail inventory to switch to: its own is the only one. |
| Your Vitals: Show Target Stamina / Mana | On/off, default off | no | Pyreal's Target Info shows a target's health, with no stamina or mana bars to turn on. |
| Your Vitals: Lock your vitals plate | On/off, default on | yes | the HUD Layout window. Off opens Pyreal's HUD Layout window, where every HUD element can be moved. On saves the layout and closes it. |
| Your Vitals: Grey out what debuffs take | On/off, default off | no | Pyreal's vitals bars have no switch for greying the part a debuff takes. |
| Chat Windows: Minimal Mode: Every Chat Window | On/off, default off | no | Pyreal's chat windows have no minimal mode that hides their tabs and frame. |
| Chat Windows: Minimal Mode: Main Chat | On/off, default off | no | Pyreal's chat windows have no minimal mode that hides their tabs and frame. |
| Chat Windows: Minimal Mode: Chat 2 | On/off, default off | no | Pyreal's chat windows have no minimal mode that hides their tabs and frame. |
| Chat Windows: Minimal Mode: Chat 3 | On/off, default off | no | Pyreal's chat windows have no minimal mode that hides their tabs and frame. |
| Chat Windows: Minimal Mode: Chat 4 | On/off, default off | no | Pyreal's chat windows have no minimal mode that hides their tabs and frame. |
| Chat Windows: Minimal Mode: Chat 5 | On/off, default off | no | Pyreal's chat windows have no minimal mode that hides their tabs and frame. |
| Chat Windows: Minimal Mode: Chat 6 | On/off, default off | no | Pyreal's chat windows have no minimal mode that hides their tabs and frame. |
| Chat Windows: Minimal Mode: Chat 7 | On/off, default off | no | Pyreal's chat windows have no minimal mode that hides their tabs and frame. |
| In The Retail Toolbar's Place: Shortcut bar | On/off, default off | no | Pyreal's Hotbars, Main Menu and Target Info have sizes (bound here) and no switch to show or hide them. |
| In The Retail Toolbar's Place: Shortcut bar size | Choice of Text size, 30%, 50%, 70%, 85%, 100%, 125%, 150%, 200%, 250%, default Text size | yes | HUD Layout: the size of Hotbars. The size of Pyreal's Hotbars, as HUD Layout keeps it. Text size is Pyreal's usual size. Greyed choice 30%: Pyreal's HUD sizes run from 0.6 to 2 times its usual size. Greyed choice 50%: Pyreal's HUD sizes run from 0.6 to 2 times its usual size. Greyed choice 250%: Pyreal's HUD sizes run from 0.6 to 2 times its usual size. |
| In The Retail Toolbar's Place: Game panel buttons | On/off, default off | no | Pyreal's Hotbars, Main Menu and Target Info have sizes (bound here) and no switch to show or hide them. |
| In The Retail Toolbar's Place: Game panel buttons size | Choice of Text size, 30%, 50%, 70%, 85%, 100%, 125%, 150%, 200%, 250%, default Text size | yes | HUD Layout: the size of Main Menu. The size of Pyreal's Main Menu, as HUD Layout keeps it. Text size is Pyreal's usual size. Greyed choice 30%: Pyreal's HUD sizes run from 0.6 to 2 times its usual size. Greyed choice 50%: Pyreal's HUD sizes run from 0.6 to 2 times its usual size. Greyed choice 250%: Pyreal's HUD sizes run from 0.6 to 2 times its usual size. |
| In The Retail Toolbar's Place: Selection | On/off, default off | no | Pyreal's Hotbars, Main Menu and Target Info have sizes (bound here) and no switch to show or hide them. |
| In The Retail Toolbar's Place: Selection size | Choice of Text size, 30%, 50%, 70%, 85%, 100%, 125%, 150%, 200%, 250%, default Text size | yes | HUD Layout: the size of Target Info. The size of Pyreal's Target Info, as HUD Layout keeps it. Text size is Pyreal's usual size. Greyed choice 30%: Pyreal's HUD sizes run from 0.6 to 2 times its usual size. Greyed choice 50%: Pyreal's HUD sizes run from 0.6 to 2 times its usual size. Greyed choice 250%: Pyreal's HUD sizes run from 0.6 to 2 times its usual size. |
| In The Retail Toolbar's Place: Day/Night timer | On/off, default off | no | Pyreal has no day and night timer. |
| In The Retail Toolbar's Place: Day/Night timer size | Choice of Text size, 30%, 50%, 70%, 85%, 100%, 125%, 150%, 200%, 250%, default Text size | no | Pyreal has no day and night timer. |
| In The Retail Toolbar's Place: Spell bar | On/off, default off | no | Pyreal's spells are on its own HUD; it has no second spell bar window to turn on. |
| In The Retail Toolbar's Place: Shortcut bar 2 | On/off, default off | no | Pyreal's Hotbars are one HUD element; it has no extra shortcut bars to show or size. |
| In The Retail Toolbar's Place: Shortcut bar 2 size | Choice of Text size, 30%, 50%, 70%, 85%, 100%, 125%, 150%, 200%, 250%, default Text size | no | Pyreal's Hotbars are one HUD element; it has no extra shortcut bars to show or size. |
| In The Retail Toolbar's Place: Shortcut bar 3 | On/off, default off | no | Pyreal's Hotbars are one HUD element; it has no extra shortcut bars to show or size. |
| In The Retail Toolbar's Place: Shortcut bar 3 size | Choice of Text size, 30%, 50%, 70%, 85%, 100%, 125%, 150%, 200%, 250%, default Text size | no | Pyreal's Hotbars are one HUD element; it has no extra shortcut bars to show or size. |
| In The Retail Toolbar's Place: Shortcut bar 4 | On/off, default off | no | Pyreal's Hotbars are one HUD element; it has no extra shortcut bars to show or size. |
| In The Retail Toolbar's Place: Shortcut bar 4 size | Choice of Text size, 30%, 50%, 70%, 85%, 100%, 125%, 150%, 200%, 250%, default Text size | no | Pyreal's Hotbars are one HUD element; it has no extra shortcut bars to show or size. |
| Window Layout: Remember Open Windows and Positions | On/off, default on | no | Pyreal always remembers where its windows were; there is no switch to stop it. |
| Window Layout: Panel Layout Per Character | On/off, default on | no | Pyreal always keeps a HUD layout for each character; there is no switch to share one. |
| Window Layout: Layout for New Characters | Button "Use this character's" | no | Pyreal has no layout that new characters start from. Named layouts are saved and loaded under Loaded files. |
| Window Layout: Reset This Character's Layout | Button "Reset..." | yes | opens the HUD Layout window. Opens Pyreal's HUD Layout window: Default there puts the HUD back, then Save. |
| Window Layout: Pop-outs Return to Their Last Spot | On/off, default on | no | Pyreal's popped-out panels always return to their last spot; there is no switch. |
| Window Layout: Bring Windows Back | Button "Bring here" | yes | docks every popped-out panel. Docks every popped-out panel back into the game window. |
| Window Layout: Save Layout Now | Button "Save" | no | Pyreal saves its windows' places by itself, and HUD Layout has its own Save. |

## Game Client (1 of 12 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Game Window: Borderless Windowed | On/off, default off | no | Pyreal has Full Screen, a borderless window over the whole screen, under Pyreal Options. It has no borderless window of a smaller size. |
| Game Window: Remember Game Window Position | On/off, default off | no | Pyreal has no switch for keeping its window's place for each character. |
| Performance: Enable FPS Limit | On/off, default off | no | Pyreal has no frame rate to set: in the background it draws about ten frames a second by itself, or two with Slow Down in the Background (Pyreal Options). |
| Performance: Focused FPS | Whole number 10 to 240, default 60 | no | Pyreal has no frame rate to set: in the background it draws about ten frames a second by itself, or two with Slow Down in the Background (Pyreal Options). |
| Performance: Background FPS | Whole number 5 to 60, default 30 | no | Pyreal has no frame rate to set: in the background it draws about ten frames a second by itself, or two with Slow Down in the Background (Pyreal Options). |
| Performance: Video patch | Choice of Off, World when unfocused, World (keep AC's UI), All (session only), default Off | yes | the Low-Power Mode switch. Pyreal's Low-Power Mode in the background, kept for this character: a small card stands in for the world only while Auto-Buff or Keep Hunting While I Am Away runs. Greyed choice World (keep AC's UI): Pyreal saves drawing only while another window is active. Greyed choice All (session only): Pyreal saves drawing only while another window is active. |
| Performance: Frame cap while patched | Whole number 0 to 60, default 0 | no | Pyreal's Low-Power Mode draws a small card and has no frame cap to set. |
| Performance: Background Identify | Choice of All, Limited, Off, default Limited | no | Pyreal has one switch for this under Pyreal Options, assessing what is looted. It has no All, Limited and Off levels for what is identified in the background. |
| Disconnects And Updates: Close Client on Server Disconnect | On/off, default on | no | Pyreal has no switch to close itself when the server disconnects. |
| Disconnects And Updates: Hold reloads while in the world | On/off, default off | no | Pyreal has no RynthCore engine to reload, so no reload to hold. |
| Disconnects And Updates: Give up holding after (min) | Whole number 1 to 240, default 10 | no | Pyreal has no RynthCore engine to reload, so no reload to hold. |
| Server: Server | Server list | no | Pyreal picks its server on the connect screen; it has no server to force for a character. |

## Hotkeys (0 of 2 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Insert Key Releases the UI | On/off, default off | no | Pyreal has no Insert toggle that passes clicks through its windows. |
| Hotkeys | Hotkeys editor | no | Pyreal binds keys on its own Key Bindings page (Pyreal Options), which has Stop All Automation and Panic. RynthAi's list of actions is not in it. |

## General (13 of 22 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Starting Up: Start Macro On Login | On/off, default off | no | Pyreal turns back on the features that were on when the character left; it has no switch to start them at every login. |
| Starting Up: Patrol On Login | On/off, default off | yes | Where to Hunt: on login. One switch with Hunt On Login in Pyreal: ticking either ticks both. In a dungeon the hunt patrols its rooms. |
| Starting Up: Hunt On Login | On/off, default off | yes | Where to Hunt: on login. Where to Hunt's On Login: an area hunt with Auto-Combat starts at login. |
| Starting Up: Resume Meta After Reload | On/off, default on | no | Pyreal always brings a meta's switch back as it was; there is no setting to stop that. |
| Starting Up: Yield to VTank | On/off, default on | no | Pyreal has no VTank to yield to. |
| Between Fights: Peace Mode When Idle | On/off, default off | no | Pyreal's Auto-Combat has no setting to go to peace mode with nothing to fight. |
| Between Fights: Weapons Back After Heals | On/off, default off | no | Pyreal always puts the weapon back after healing with a caster from the pack; there is no switch for it. |
| Safety Stops: Escape Acid and Lava | On/off, default on | yes | Staying Safe (safe.escape_hazards). A hunt walks back out of lava and acid. |
| Safety Stops: Stop Macro On Death | On/off, default off | yes | Staying Safe: after a death is Stop. Staying Safe's After a death: Stop. Off picks "Rebuff, go back and take the corpse back". |
| Safety Stops: Leave Game On Death | Choice of Off, Log out, Exit the game, default Off | yes | Staying Safe (safe.leave_on_death). Log out sets Staying Safe's After a death to Stop and logs out after the minutes set there, one at the least. That log out follows other stops you didn't ask for too. Greyed choice Exit the game: Pyreal logs the character out; it has no choice to close the game. |
| Safety Stops: Stop Macro On No Components | On/off, default off | yes | Staying Safe (safe.components_stop). Keep Hunting's run stops when a spell component runs out. On in Pyreal until turned off. |
| Safety Stops: Show No Components Warning | On/off, default on | no | Pyreal warns on its HUD as components run low; it has no popup warning to switch. |
| Safety Stops: Recall When Low On Components | On/off, default off | yes | Keep Hunting's recalls (recall.low_components) |
| Safety Stops: Low Tapers At | Whole number 0 to 500, default 10 | yes | Keep Hunting's recalls (recall.low_tapers) |
| Safety Stops: Low Scarabs At | Whole number 0 to 50, default 2 | yes | Keep Hunting's recalls (recall.low_scarabs) |
| Safety Stops: Stop Macro When Pack Full | On/off, default off | yes | Staying Safe (safe.pack_full_stops). Stops the run when the packs are full and Auto-Sell is off or can't sell. Off, only looting stops. |
| On Death: Recall On Death | Choice of Off, Cast a recall spell, Use a recall item, default Off | yes | Keep Hunting's recalls (recall.after_death). The way back to the hunt after a death. |
| On Death: Recall Spell | Choice of Primary Portal Recall (48), default Primary Portal Recall (48) | yes | Keep Hunting's recalls (recall.spell) |
| On Death: Recall Item | Text, default empty | yes | Keep Hunting's recalls (recall.item). The item's name, or a part of it, as your packs show it. |
| Fellowship: Auto Fellowship Management | On/off, default off | no | Pyreal has no automatic fellowship management. |
| Fellowship: Open fellowship on create | On/off, default on | no | Pyreal has no automatic fellowship management. |
| Server Features: Vaulted Dungeons | On/off, default off | no | Pyreal has no vaulted dungeon feature. |

## Recharge (12 of 16 ported)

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
| Kits & Potions: Make Field Rations Below | Whole number 0 to 100, default 5 | no | Pyreal makes no field rations. |
| Kits & Potions: Use Kits In Magic Mode | On/off, default on | no | Auto-Heal has no switch for using kits in magic mode. |
| Kits & Potions: Peace Mode For Kits | On/off, default off | no | Auto-Heal has no switch to go to peace mode for a kit. |
| Kits & Potions: Emergency Heal At | Whole number 0 to 100, default 30 | yes | the dashboard's emergency-heal-at |
| Kits & Potions: Stamina To Health At | Whole number 0 to 100, default 30 | yes | the dashboard's stamina-to-health-at |
| Kits & Potions: Stamina To Health Min Stamina | Whole number 0 to 100, default 20 | yes | the dashboard's stamina-to-health-min-stamina |
| Kits & Potions: Kit Min Success % | Whole number 0 to 100, default 70 | yes | Auto-Heal (heal.min_chance). Pyreal has one number for every way of healing: a way surer than this later in the order is used before one under it, and the surest when none reaches it. Pyreal starts at 50. |
| Kits & Potions: Stamina Kit Min Success % | Whole number 0 to 100, default 70 | no | Pyreal has one success number for every way of healing, set by the kit success row, with none of its own for stamina kits. |

## Combat (34 of 49 ported)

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
| Targeting: Targeting | Choice of Lowest health, Closest, Farthest, Least turning, default Lowest health | yes | Auto-Combat (combat.ranking). Pyreal's ways of choosing among monsters of one priority; the last is its own. Greyed choice Farthest: Pyreal never picks a monster for being the farthest. Greyed choice Least turning: Pyreal never picks a monster by how far it must turn. |
| Targeting: Target Lock | On/off, default on | yes | Auto-Combat (combat.target_lock) |
| Targeting: Fight the monster I select | On/off, default off | yes | Auto-Combat (combat.selected_first). A monster of higher priority still comes first. |
| Targeting: Melee through walls | On/off, default on | no | Pyreal has no setting of its own for melee and sight; Enable Raycasting turns every sight check on or off. |
| Targeting: Debuff every monster in range before attacking | On/off, default off | yes | Auto-Combat (combat.debuff_all) |
| Targeting: Attempts Before Blacklist | Whole number 1 to 20, default 3 | yes | Auto-Combat (combat.tries). Attacks that do nothing before the monster is left alone for the time below. |
| Targeting: Blacklist Timeout (sec) | Whole number 5 to 120, default 30 | yes | Auto-Combat (combat.unreached_seconds) |
| Targeting: No Progress Timeout (sec) | Whole number 0 to 300, default 0 | yes | Auto-Combat (combat.give_up_seconds). 0 never gives up; any other value is ten seconds at the least. |
| Targeting: Cast Settle (ms) | Whole number 500 to 5000, default 1500 | yes | Auto-Combat (combat.attack_settle_ms). How long an attack is given to show its effect before it counts as doing nothing. |
| Weapon Swaps: Weakness Swap Min Gain % | Whole number 0 to 200, default 20 | yes | Auto-Combat (combat.swap_gain_percent) |
| Weapon Swaps: No Swap Under Target Health % | Whole number 0 to 100, default 25 | yes | Auto-Combat (combat.keep_weapon_under_percent) |
| Weapon Swaps: Wait After Target Switch (ms) | Whole number 0 to 3000, default 750 | no | Pyreal has no wait to set after it switches target. |
| Weapon Swaps: Prefer Dual Wield | On/off, default off | no | Pyreal has no preference for dual wielding; Off-hand Default says what the other hand holds. |
| Weapon Swaps: Off-hand Default | Choice of Auto, Shield, Weapon, None, default Auto | yes | Auto-Combat (combat.off_hand) |
| Line Of Sight: Enable Raycasting | On/off, default on | yes | Auto-Combat (combat.sight). Pyreal looks for anything between you and a monster. Off, every monster counts as in sight. |
| Line Of Sight: Show Line of Sight | On/off, default off | no | Pyreal draws no lines of sight, writes no log of them, and keeps an arc's clearance to itself. |
| Line Of Sight: Use Arcs for Missile LoS | On/off, default off | yes | Auto-Combat (combat.missile_arcs). On in Pyreal until turned off. |
| Line Of Sight: Bow | Number 10 to 60, default 25 | yes | Auto-Combat (combat.bow_speed) |
| Line Of Sight: Crossbow | Number 10 to 80, default 40 | yes | Auto-Combat (combat.crossbow_speed) |
| Line Of Sight: Atlatl | Number 10 to 60, default 22 | yes | Auto-Combat (combat.thrown_speed). Atlatls and every other thrown weapon. |
| Line Of Sight: Magic Arc | Number 10 to 60, default 40 | yes | Auto-Combat (combat.arc_speed) |
| Line Of Sight: Arc Clearance (m) | Number 0 to 3, default 0.5 | no | Pyreal draws no lines of sight, writes no log of them, and keeps an arc's clearance to itself. |
| Line Of Sight: LoS Debug Log | On/off, default off | no | Pyreal draws no lines of sight, writes no log of them, and keeps an arc's clearance to itself. |
| Hitting the Environment: Missile Response | Choice of Off, Move closer, New target, Move closer, then new target, default Off | no | Pyreal has no response of its own to missiles or spells hitting the environment. |
| Hitting the Environment: Magic Response | Choice of Off, Move closer, New target, Move closer, then new target, default Off | no | Pyreal has no response of its own to missiles or spells hitting the environment. |
| Hitting the Environment: Hits to trip | Whole number 1 to 10, default 2 | no | Pyreal has no response of its own to missiles or spells hitting the environment. |
| Hitting the Environment: Window (s) | Whole number 5 to 120, default 20 | no | Pyreal has no response of its own to missiles or spells hitting the environment. |
| Hitting the Environment: Move closer by (m) | Whole number 1 to 30, default 6 | no | Pyreal has no response of its own to missiles or spells hitting the environment. |
| Hitting the Environment: Closest (m) | Whole number 1 to 30, default 3 | no | Pyreal has no response of its own to missiles or spells hitting the environment. |
| Hitting the Environment: Skip target (s) | Whole number 5 to 300, default 30 | no | Pyreal has no response of its own to missiles or spells hitting the environment. |
| Missile Ammo Crafting: Enable Missile Crafting | On/off, default on | no | Pyreal does not craft missile ammunition. |
| Pull Away (Kite): Pull Distance (m) | Whole number 3 to 100, default 20 | yes | Auto-Combat (combat.kite_metres). Used by monsters whose rule says to pull away. |
| Pull Away (Kite): Tag Before Fleeing | On/off, default on | yes | Auto-Combat (combat.kite_tag_first) |
| Native Attack And Pets: Use Native Attack | On/off, default on | no | Pyreal has no switch for the game's own attack. |
| Native Attack And Pets: Summon Pets | On/off, default off | yes | Auto-Combat (combat.summon) |
| Native Attack And Pets: Pet Min Monsters | Whole number 1 to 20, default 1 | yes | Auto-Combat (combat.pet_monsters) |
| Native Attack And Pets: Pet Range | Whole number 1 to 50, default 5 | yes | Auto-Combat (combat.pet_range) |

## Spell Combat (12 of 24 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Attack Spell Shapes (Default monster): Use streaks | On/off, default off | yes | The monster rule for anything else (shape.streak). Whether the monster rule for anything else may cast this shape. With every shape ticked Pyreal picks among them all, preferring none by these ticks. |
| Attack Spell Shapes (Default monster): Use arcs | On/off, default off | yes | The monster rule for anything else (shape.arc). Whether the monster rule for anything else may cast this shape. With every shape ticked Pyreal picks among them all, preferring none by these ticks. |
| Attack Spell Shapes (Default monster): Use blasts | On/off, default off | yes | The monster rule for anything else (shape.blast). Whether the monster rule for anything else may cast this shape. With every shape ticked Pyreal picks among them all, preferring none by these ticks. |
| Attack Spell Shapes (Default monster): Use bolts | On/off, default on | yes | The monster rule for anything else (shape.bolt). Whether the monster rule for anything else may cast this shape. With every shape ticked Pyreal picks among them all, preferring none by these ticks. |
| Attack Spell Shapes (Default monster): Use rings when monsters crowd | On/off, default off | yes | The monster rule for anything else (shape.ring). Whether the monster rule for anything else may cast this shape. With every shape ticked Pyreal picks among them all, preferring none by these ticks. |
| Attack Spell Shapes (Default monster): Use walls when monsters line up | On/off, default off | yes | The monster rule for anything else (shape.wall). Whether the monster rule for anything else may cast this shape. With every shape ticked Pyreal picks among them all, preferring none by these ticks. |
| Attack Spell Shapes (Default monster): Per monster | Button "Open Monsters" | yes | opens the Monsters window. Opens Pyreal's Monsters window. |
| Casting: Attack Spell Delay (ms) | Whole number 0 to 5000, default 1500 | no | Pyreal has no attack spell delay, self or item dispels, or mana charge option to set. |
| Casting: Cast Dispel Self | On/off, default off | no | Pyreal has no attack spell delay, self or item dispels, or mana charge option to set. |
| Casting: Use Dispel Items | On/off, default off | no | Pyreal has no attack spell delay, self or item dispels, or mana charge option to set. |
| Casting: M. Charges When Off | On/off, default off | no | Pyreal has no attack spell delay, self or item dispels, or mana charge option to set. |
| Ring Spell Override: Min Ring Targets | Whole number 1 to 20, default 4 | yes | Auto-Combat (combat.ring_targets) |
| Blast Spell Override: Blast Range (yd) | Whole number 0 to 100, default 0 | yes | the dashboard's blast. RynthAi's combat "yards" are the game's metres, as Pyreal's are. |
| Blast Spell Override: Min Blast Targets | Whole number 1 to 20, default 3 | yes | Auto-Combat (combat.blast_targets) |
| Wall Spell Override: Wall Range (yd) | Whole number 0 to 100, default 0 | yes | Auto-Combat (combat.wall_range). RynthAi's combat "yards" are the game's metres, as Pyreal's are. |
| Wall Spell Override: Min Wall Targets | Whole number 1 to 20, default 3 | yes | Auto-Combat (combat.wall_targets) |
| Spell Difficulty (Min Buffed Skill): Level 1 | Whole number 1 to 500, default 35 | no | Pyreal picks spell levels by one margin of its own; it has no minimum skill for each level. |
| Spell Difficulty (Min Buffed Skill): Level 2 | Whole number 1 to 500, default 85 | no | Pyreal picks spell levels by one margin of its own; it has no minimum skill for each level. |
| Spell Difficulty (Min Buffed Skill): Level 3 | Whole number 1 to 500, default 135 | no | Pyreal picks spell levels by one margin of its own; it has no minimum skill for each level. |
| Spell Difficulty (Min Buffed Skill): Level 4 | Whole number 1 to 500, default 185 | no | Pyreal picks spell levels by one margin of its own; it has no minimum skill for each level. |
| Spell Difficulty (Min Buffed Skill): Level 5 | Whole number 1 to 500, default 235 | no | Pyreal picks spell levels by one margin of its own; it has no minimum skill for each level. |
| Spell Difficulty (Min Buffed Skill): Level 6 | Whole number 1 to 500, default 285 | no | Pyreal picks spell levels by one margin of its own; it has no minimum skill for each level. |
| Spell Difficulty (Min Buffed Skill): Level 7 | Whole number 1 to 500, default 335 | no | Pyreal picks spell levels by one margin of its own; it has no minimum skill for each level. |
| Spell Difficulty (Min Buffed Skill): Level 8 | Whole number 1 to 500, default 435 | no | Pyreal picks spell levels by one margin of its own; it has no minimum skill for each level. |

## Ranges (5 of 6 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Standard Ranges (Yards): Monster Range | Whole number 1 to 200, default 50 | yes | the dashboard's monster-range. RynthAi's combat "yards" are the game's metres, as Pyreal's are. |
| Standard Ranges (Yards): Ring Range | Whole number 1 to 50, default 5 | yes | the dashboard's ring-range. RynthAi's combat "yards" are the game's metres, as Pyreal's are. |
| Standard Ranges (Yards): Approach Range | Whole number 1 to 50, default 4 | no | Pyreal has no approach range (RynthAi's own engine leaves it unread). |
| Standard Ranges (Yards): Disengage Range | Whole number 0 to 200, default 0 | yes | Auto-Combat (combat.disengage). RynthAi's combat "yards" are the game's metres, as Pyreal's are. |
| Corpse Acquisition (Yards): Corpse Max (yd) | Number 0.5 to 50, default 10 | yes | the dashboard's corpse-range. Pyreal keeps whole metres: a yard here is 0.9144 of one. |
| Corpse Acquisition (Yards): Corpse Min (yd) | Number 0.5 to 20, default 2 | yes | Auto-Loot (loot.walk_within). Auto-Loot walks up to a corpse until it is this near, and never stops farther off than the corpse opens from. Kept in metres, half a metre at the least. |

## Navigation (6 of 43 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Boost Nav Priority | On/off, default off | no | Pyreal has no priority boost for navigation. |
| Nav point reach (yd) | Number 0.5 to 20, default 1.5 | yes | the dashboard's nav-reach. A tenth of a metre at the least, as the dashboard sets it. |
| Nav Marker Display: Breadcrumbs | On/off, default on | no | Route Overlay turns Pyreal's markers on and off. It has no setting for breadcrumbs, thickness, height, slope, passability, labels or a guide line. |
| Nav Marker Display: Route Overlay | On/off, default on | yes | Pyreal Options: Navigation Markers. Pyreal's Navigation Markers: all of its marks in the world. |
| Nav Marker Display: Ring Thickness | Number 1 to 16, default 6 | no | Route Overlay turns Pyreal's markers on and off. It has no setting for breadcrumbs, thickness, height, slope, passability, labels or a guide line. |
| Nav Marker Display: Line Thickness | Number 1 to 16, default 6 | no | Route Overlay turns Pyreal's markers on and off. It has no setting for breadcrumbs, thickness, height, slope, passability, labels or a guide line. |
| Nav Marker Display: Height Offset | Number -5 to 5, default 0.05 | no | Route Overlay turns Pyreal's markers on and off. It has no setting for breadcrumbs, thickness, height, slope, passability, labels or a guide line. |
| Nav Marker Display: Slope Sink | Number 0 to 8, default 1.5 | no | Route Overlay turns Pyreal's markers on and off. It has no setting for breadcrumbs, thickness, height, slope, passability, labels or a guide line. |
| Nav Marker Display: Show Terrain Passability | On/off, default on | no | Route Overlay turns Pyreal's markers on and off. It has no setting for breadcrumbs, thickness, height, slope, passability, labels or a guide line. |
| Nav Marker Display: Waypoint Labels | Choice of Off, Numbers, Numbers and names, default Numbers | no | Route Overlay turns Pyreal's markers on and off. It has no setting for breadcrumbs, thickness, height, slope, passability, labels or a guide line. |
| Nav Marker Display: Guide Line | On/off, default off | no | Route Overlay turns Pyreal's markers on and off. It has no setting for breadcrumbs, thickness, height, slope, passability, labels or a guide line. |
| Navmesh View: Show Navmesh | On/off, default off | no | Pyreal has no navmesh to draw. |
| Navmesh View: Green Floor | On/off, default off | no | Pyreal has no navmesh to draw. |
| Navmesh View: Red Walls | On/off, default off | no | Pyreal has no navmesh to draw. |
| Navmesh View: Mesh Radius | Whole number 10 to 150, default 60 | no | Pyreal has no navmesh to draw. |
| Navmesh View: Mesh Detail | Whole number 200 to 7000, default 3000 | no | Pyreal has no navmesh to draw. |
| Doors: Open Doors While Navigating | On/off, default off | no | Pyreal's hunts always open a door that stops them (levers, plates, keys, lockpicks); there is no switch, range or path-only choice. |
| Doors: Door Detection Range (yd) | Number 0.1 to 70, default 5 | no | Pyreal's hunts always open a door that stops them (levers, plates, keys, lockpicks); there is no switch, range or path-only choice. |
| Doors: Only Doors On My Path | On/off, default off | no | Pyreal's hunts always open a door that stops them (levers, plates, keys, lockpicks); there is no switch, range or path-only choice. |
| Doors: Auto-Unlock Doors | On/off, default off | no | Pyreal's hunts always open a door that stops them (levers, plates, keys, lockpicks); there is no switch, range or path-only choice. |
| Getting Back On Route: Go To Closest Waypoint | On/off, default on | no | Pyreal always rejoins a route at its nearest point after being moved away; there is no switch. |
| Dungeon Patrol: Coverage | Choice of Whole dungeon, Loops only, Everything, Sweep (by sight), default Whole dungeon | yes | Where to Hunt (hunt.coverage). Everything walks every room, round after round. Sweep stops only in rooms near enough to see the rest, by a distance of Pyreal's own. Greyed choice Whole dungeon: Pyreal skips no dead ends; Everything walks every room. Greyed choice Loops only: Pyreal has no patrol of the loops alone. |
| Dungeon Patrol: Sight Distance (yd) | Number 5 to 60, default 20 | no | Pyreal's patrol has no sight distance, dead end skipping, wall distance or room distance to set. |
| Dungeon Patrol: Skip Dead Ends Up To (cells) | Whole number 0 to 30, default 10 | no | Pyreal's patrol has no sight distance, dead end skipping, wall distance or room distance to set. |
| Dungeon Patrol: Avoid Lava/Acid Floors | On/off, default on | no | Pyreal's hunts walk round spots that hurt; there is no switch for it. |
| Dungeon Patrol: Distance From Walls (yd) | Number 0.5 to 2, default 1 | no | Pyreal's patrol has no sight distance, dead end skipping, wall distance or room distance to set. |
| Dungeon Patrol: Walk Into Rooms From (yd) | Number 3 to 40, default 10 | no | Pyreal's patrol has no sight distance, dead end skipping, wall distance or room distance to set. |
| Outdoor Hunt: Hunt Range (yd) | Number 10 to 2000, default 60 | yes | Where to Hunt: range. Where to Hunt's range, whole metres (RynthAi's yards are the game's metres). |
| Outdoor Hunt: Hunt Radius (yd) | Number 0 to 2000, default 0 | yes | Where to Hunt: radius. Where to Hunt's radius, whole metres; 0 is anywhere. |
| Outdoor Hunt: Go for | Choice of Nearest monster, Biggest pack, Most XP, default Nearest monster | yes | Where to Hunt: go for |
| Steering: Stop & Turn Angle | Number 1 to 90, default 20 | no | Pyreal steers by its own movement code, with no turn angles, dead zone, lookahead or turn rate to set. |
| Steering: Resume Run Angle | Number 1 to 45, default 10 | no | Pyreal steers by its own movement code, with no turn angles, dead zone, lookahead or turn rate to set. |
| Steering: Dead Zone | Number 0.5 to 20, default 4 | no | Pyreal steers by its own movement code, with no turn angles, dead zone, lookahead or turn rate to set. |
| Steering: Sweep Detect Mult | Number 0.5 to 10, default 2.5 | no | Pyreal steers by its own movement code, with no turn angles, dead zone, lookahead or turn rate to set. |
| Steering: Lookahead (yd) | Number 0 to 30, default 4 | no | Pyreal steers by its own movement code, with no turn angles, dead zone, lookahead or turn rate to set. |
| Steering: Turn Rate (deg/s) | Number 30 to 720, default 270 | no | Pyreal steers by its own movement code, with no turn angles, dead zone, lookahead or turn rate to set. |
| Steering: Post-Portal Delay (s) | Number 0 to 30, default 4 | no | Pyreal has no wait after a portal to set. |
| Tier 2 Tuning: Speed | Number 0.1 to 5, default 1 | no | Pyreal has no second movement tier (RynthAi's engine leaves these unread). |
| Tier 2 Tuning: Walk Within (yd) | Number 1 to 50, default 5 | no | Pyreal has no second movement tier (RynthAi's engine leaves these unread). |
| Tier 2 Tuning: Stop Distance (yd) | Number 0.1 to 10, default 0.5 | no | Pyreal has no second movement tier (RynthAi's engine leaves these unread). |
| Tier 2 Tuning: Reissue Timeout (ms) | Number 100 to 10000, default 2000 | no | Pyreal has no second movement tier (RynthAi's engine leaves these unread). |
| Tier 2 Tuning: Max Range (yd) | Number 50 to 2000, default 500 | no | Pyreal has no second movement tier (RynthAi's engine leaves these unread). |
| Tier 2 Tuning: Max Landblock Dist | Whole number 1 to 20, default 3 | no | Pyreal has no second movement tier (RynthAi's engine leaves these unread). |

## Buffing (23 of 37 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Enable Buffing | On/off, default on | yes | the Auto-Buff switch. Auto-Buff's switch. |
| Buff Profiles | Button "Spells..." | yes | opens the RynthAi window. Opens the RynthAi panel, whose Loaded files drawer picks the buff profile. |
| Rebuff When Idle | On/off, default off | yes | Auto-Buff (buff.rebuff_when_idle) |
| Rebuff With (seconds left) | Whole number 30 to 1800, default 300 | yes | Auto-Buff (buff.rebuff_minutes). Pyreal keeps whole minutes, so this steps by sixty seconds. |
| Also Refresh Under (seconds left) | Whole number 30 to 3600, default 1200 | yes | Auto-Buff (buff.refresh_minutes). Pyreal keeps whole minutes, so this steps by sixty seconds. |
| Idle Margin (minutes) | Whole number 0 to 60, default 2 | yes | Auto-Buff (buff.idle_margin_minutes) |
| Cast buffs even when an item gives them | On/off, default on | yes | Auto-Buff (buff.cast_over_item_buffs) |
| Recast dispelled buffs in a fight | On/off, default on | no | Auto-Buff casts what is missing by its own rules; there is no switch for dispelled buffs in a fight. |
| Skip buffs this character can't use | On/off, default on | no | Pyreal buffs only the items worn and the skills trained; there is no switch for it. |
| Use fellowship buffs in a fellowship | On/off, default off | no | Pyreal casts no fellowship buffs. |
| Buffs Left Out | Button "List in chat" | no | Pyreal has no list of the buffs it leaves out to print. |
| Buff Spell Interval (ms) | Whole number 100 to 1500, default 400 | no | Pyreal paces its casting itself, with no interval to set. |
| Use Buff Items | On/off, default on | no | Pyreal has no switch for buffing from items. |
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
| Buff Difficulty (Min Buffed Skill): Level 1 | Whole number 1 to 500, default 35 | no | Pyreal picks buff levels by one margin of its own; it has no minimum skill for each level. |
| Buff Difficulty (Min Buffed Skill): Level 2 | Whole number 1 to 500, default 85 | no | Pyreal picks buff levels by one margin of its own; it has no minimum skill for each level. |
| Buff Difficulty (Min Buffed Skill): Level 3 | Whole number 1 to 500, default 135 | no | Pyreal picks buff levels by one margin of its own; it has no minimum skill for each level. |
| Buff Difficulty (Min Buffed Skill): Level 4 | Whole number 1 to 500, default 185 | no | Pyreal picks buff levels by one margin of its own; it has no minimum skill for each level. |
| Buff Difficulty (Min Buffed Skill): Level 5 | Whole number 1 to 500, default 235 | no | Pyreal picks buff levels by one margin of its own; it has no minimum skill for each level. |
| Buff Difficulty (Min Buffed Skill): Level 6 | Whole number 1 to 500, default 285 | no | Pyreal picks buff levels by one margin of its own; it has no minimum skill for each level. |
| Buff Difficulty (Min Buffed Skill): Level 7 | Whole number 1 to 500, default 335 | no | Pyreal picks buff levels by one margin of its own; it has no minimum skill for each level. |
| Buff Difficulty (Min Buffed Skill): Level 8 | Whole number 1 to 500, default 435 | no | Pyreal picks buff levels by one margin of its own; it has no minimum skill for each level. |

## Looting (13 of 31 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Loot Profile | Choice of (the loot profiles), default (the loot profiles) | yes | Auto-Loot: profile. The first choice is Pyreal's Keep marks only, with no profile. |
| Enable Looting | On/off, default off | yes | the Auto-Loot switch. Auto-Loot's switch. |
| Boost Loot Priority | On/off, default off | yes | Auto-Loot (loot.boost) |
| Loot Mode | Choice of Profile, Rares and needed mana stones only, default Profile | no | Pyreal loots by a loot profile and the Keep marks, with no rares and mana stones mode. |
| Loot Only Rare Corpses | On/off, default off | no | Pyreal has no setting to loot rare corpses only. |
| Learn Unknown Spells | On/off, default on | yes | Auto-Loot (loot.learn_spells) |
| Pickup with macro off | On/off, default on | no | Pyreal loots only while Auto-Loot is on. |
| Leave the chest open | On/off, default off | no | Pyreal has no setting to leave a chest open. |
| Loot Nearby Chests | On/off, default off | yes | Auto-Loot: chests. Auto-Loot's Open and loot chests too. |
| Chest relock wait (s) | Whole number 5 to 600, default 125 | yes | Auto-Loot (loot.chest_reset_seconds). How long before a chest already looted is opened again. |
| Stop Looting When Pack Full | On/off, default on | no | Pyreal always stops looting when the packs are full; there is no switch. |
| Jump When Looting | On/off, default off | no | Pyreal does not jump when looting. |
| Jump Height | Whole number 1 to 100, default 10 | no | Pyreal does not jump when looting. |
| Loot Items On Ground | On/off, default off | no | Pyreal's Auto-Loot takes from corpses and chests only. |
| Loot By Name: Names | Text, default empty | no | Pyreal has no list of names to open or pick up. |
| Loot By Name: Radius (yd) | Number 3 to 200, default 30 | no | Pyreal has no list of names to open or pick up. |
| Corpse Ownership: Loot From | Choice of My Kills Only, Fellowship Kills, All Corpses, default My Kills Only | yes | Auto-Loot (loot.from) |
| Corpse Ownership: Recover My Corpse | On/off, default on | yes | Auto-Loot (loot.own_corpse) |
| Corpse Ownership: Travel Back To My Corpse | On/off, default off | yes | Staying Safe (safe.travel_back). On, Keep Hunting goes back for the corpse after a death. Off, it still goes back to hunt and leaves the corpse. |
| Corpse Ownership: Where Is My Corpse | Button "Say in chat" | yes | sets the map's waypoint on your corpse. Sets the map's waypoint on your last corpse and opens the map. |
| Corpse Ownership: Go To My Corpse | Button "Go" | no | Pyreal's Travel, which walks to a place, is held back in this version, so there is no walk to start or stop by hand. Where Is My Corpse marks it on the map, and Keep Hunting goes back for it after a death. |
| Corpse Ownership: Stop Going To My Corpse | Button "Stop" | no | Pyreal's Travel, which walks to a place, is held back in this version, so there is no walk to start or stop by hand. Where Is My Corpse marks it on the map, and Keep Hunting goes back for it after a death. |
| Loot Timers (ms): Optimized defaults | Button "Use optimized defaults" | no | Pyreal paces these steps itself, with no timer or preset to set. |
| Loot Timers (ms): Inter-Item Delay | Whole number 0 to 5000, default 50 | no | Pyreal paces these steps itself, with no timer or preset to set. |
| Loot Timers (ms): Content Settle | Whole number 0 to 5000, default 100 | no | Pyreal paces these steps itself, with no timer or preset to set. |
| Loot Timers (ms): Empty Corpse Wait | Whole number 0 to 5000, default 300 | yes | Auto-Loot (loot.empty_wait_ms). How long Auto-Loot waits for an opened corpse to show what it holds. |
| Loot Timers (ms): Closing Delay | Whole number 0 to 5000, default 200 | no | Pyreal paces these steps itself, with no timer or preset to set. |
| Loot Timers (ms): Assess Window | Whole number 0 to 5000, default 200 | yes | Auto-Loot (loot.assess_wait_ms). How long Auto-Loot waits for an item's appraisal. |
| Loot Timers (ms): Loot Retry Timeout | Whole number 0 to 10000, default 500 | no | Pyreal paces these steps itself, with no timer or preset to set. |
| Loot Timers (ms): Corpse Open Retry | Whole number 0 to 10000, default 1500 | yes | Auto-Loot (loot.open_retry_ms). How long before a corpse that would not open is tried again. |
| Loot Timers (ms): Corpse Timeout | Whole number 0 to 60000, default 12000 | no | Pyreal paces these steps itself, with no timer or preset to set. |

## Inventory (4 of 20 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| AC's Own Bags: AC's own bags | Button "Use AC's bags" | no | Pyreal has no retail bags to switch to. |
| Packs: Enable Autostack | On/off, default on | yes | Auto-Loot (loot.tidy). Auto-Loot's tidy: after looting it joins part stacks in the main pack and puts the pack in order. |
| Packs: Enable Autocram | On/off, default off | no | Pyreal moves items to side packs only by its loot sorting rules; it has no autocram. |
| Packs: Tidy Packs Now | Button "Stack and cram" | yes | tidies the main pack. Tidies the main pack: part stacks joined and the pack put in order; while loot sorting is on, items its rules name go to their side packs. |
| Packs: Floating HUDs | Button "Inventory HUDs..." | yes | turns on Item Counts and opens the inventory. Turns on Pyreal's Item Counts and opens the inventory: right-click an item and choose to count it on screen. |
| Aetheria: Unbox Aetheria When Idle | On/off, default off | no | Pyreal does not unbox Aetheria. |
| Aetheria: Unbox Aetheria Now | Button "Unbox" | no | Pyreal does not unbox Aetheria. |
| Salvage: Combine Salvage Bags | On/off, default on | yes | Auto-Loot: combine bags. Auto-Loot's Combine salvage bags of one material. |
| Salvage: Combine Bags During Salvage | On/off, default on | no | Pyreal always salvages without the panel, and has no setting to join bags during salvage. |
| Salvage: Salvage Without The Panel | On/off, default on | no | Pyreal always salvages without the panel, and has no setting to join bags during salvage. |
| Salvage Timers (ms), First / Fast: Open (First) | Whole number 0 to 5000, default 400 | no | Pyreal paces its salvaging itself, with no timers to set. |
| Salvage Timers (ms), First / Fast: Open (Fast) | Whole number 0 to 2000, default 50 | no | Pyreal paces its salvaging itself, with no timers to set. |
| Salvage Timers (ms), First / Fast: Add Item (First) | Whole number 0 to 5000, default 600 | no | Pyreal paces its salvaging itself, with no timers to set. |
| Salvage Timers (ms), First / Fast: Add Item (Fast) | Whole number 0 to 2000, default 50 | no | Pyreal paces its salvaging itself, with no timers to set. |
| Salvage Timers (ms), First / Fast: Salvage Click | Whole number 0 to 2000, default 50 | no | Pyreal paces its salvaging itself, with no timers to set. |
| Salvage Timers (ms), First / Fast: Result (First) | Whole number 0 to 5000, default 1000 | no | Pyreal paces its salvaging itself, with no timers to set. |
| Salvage Timers (ms), First / Fast: Result (Fast) | Whole number 0 to 2000, default 250 | no | Pyreal paces its salvaging itself, with no timers to set. |
| Giving And Trading: Give Interval (ms) | Whole number 50 to 2000, default 150 | no | Pyreal has no give interval to set. |
| Item Info: Describe Items When Selected | On/off, default on | no | Pyreal prints no line about an item as it is selected, so it has no options for one. |
| Item Info: Item Info Options | Button "Open..." | no | Pyreal prints no line about an item as it is selected, so it has no options for one. |

## Vendoring (0 of 9 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| AutoVendor: Enabled | On/off, default off | no | Pyreal's Auto-Sell makes a vendor trip when the packs fill. It has no AutoVendor that trades when you open a vendor. |
| AutoVendor: Test Mode (only print what it would do) | On/off, default on | no | Pyreal's Auto-Sell makes a vendor trip when the packs fill. It has no AutoVendor that trades when you open a vendor. |
| AutoVendor: Buy | On/off, default on | no | Pyreal's Auto-Sell makes a vendor trip when the packs fill. It has no AutoVendor that trades when you open a vendor. |
| AutoVendor: Sell | On/off, default on | no | Pyreal's Auto-Sell makes a vendor trip when the packs fill. It has no AutoVendor that trades when you open a vendor. |
| AutoVendor: Only Sell From Main Pack | On/off, default off | no | Pyreal's Auto-Sell makes a vendor trip when the packs fill. It has no AutoVendor that trades when you open a vendor. |
| AutoVendor: Show Merchant Info | On/off, default on | no | Pyreal's Auto-Sell makes a vendor trip when the packs fill. It has no AutoVendor that trades when you open a vendor. |
| AutoVendor: Think When Finished | On/off, default off | no | Pyreal's Auto-Sell makes a vendor trip when the packs fill. It has no AutoVendor that trades when you open a vendor. |
| /ub vendor open: Tries | Whole number 1 to 20, default 4 | no | Pyreal opens vendors on its trips itself, with no tries or wait to set. |
| /ub vendor open: Time Between Tries (ms) | Whole number 500 to 30000, default 5000 | no | Pyreal opens vendors on its trips itself, with no tries or wait to set. |

## Diagnostics (1 of 8 ported)

| Row | RynthAi type and default | Ported | Pyreal setting, or what is missing |
| --- | --- | --- | --- |
| Logging & Debugging: Debug to chat | On/off, default off | no | Pyreal has no switch to print debug lines to chat. |
| Logging & Debugging: Daily RynthAi log file | On/off, default on | no | Pyreal always writes its automation log, one file for each character; there is no daily file or switch. |
| Logging & Debugging: Log Folder | Button "Open" | yes | opens the automation log's folder. Opens the folder of the automation logs, one file for each character. |
| Logging & Debugging: Old Log Files | Button "Prune" | no | Pyreal keeps each log under a size by itself, so there is nothing to prune. |
| Trace Per Category: Categories | Trace categories | no | Pyreal has no trace levels for each category. |
| UI Frame Cost: Time the UI frame's parts | On/off, default on | no | Pyreal's performance panel shows frame times; it has no slow frame log or breakdown. |
| UI Frame Cost: Slow frame (ms) | Whole number 5 to 500, default 50 | no | Pyreal's performance panel shows frame times; it has no slow frame log or breakdown. |
| UI Frame Cost: Breakdown | Button "Print to chat" | no | Pyreal's performance panel shows frame times; it has no slow frame log or breakdown. |

## What to build next

Grouped by feature, the largest first. Each says what the rows need.

### Spell difficulty tiers (16 rows)

Pyreal picks spell levels by one margin of its own; it has no minimum skill for each level. Pyreal picks buff levels by one margin of its own; it has no minimum skill for each level.

Rows: Spell Combat: Level 1; Spell Combat: Level 2; Spell Combat: Level 3; Spell Combat: Level 4; Spell Combat: Level 5; Spell Combat: Level 6; Spell Combat: Level 7; Spell Combat: Level 8; Buffing: Level 1; Buffing: Level 2; Buffing: Level 3; Buffing: Level 4; and 4 more.

### Text size per panel (16 rows)

Pyreal has one Interface Scale for every window (All Panels sets it). No panel has a size of its own.

Rows: Interface: Size Each Panel Separately; Interface: RynthAi Dashboard; Interface: Meta; Interface: Damage; Interface: Settings; Interface: Monsters; Interface: Nav; Interface: Items; Interface: Lua; Interface: Radar; Interface: Chat Filters; Interface: RynthNav; and 4 more.

### Colours of your own (10 rows)

Pyreal's colour schemes are fixed (Theme picks one). It has no colours of your own to set, save or delete.

Rows: Interface: Save colours as; Interface: Saved scheme; Interface: Accent; Interface: Highlight; Interface: Background; Interface: Title bars; Interface: Buttons; Interface: Borders; Interface: Text; Interface: Muted text.

### Chat window minimal mode (8 rows)

Pyreal's chat windows have no minimal mode that hides their tabs and frame.

Rows: Interface: Minimal Mode: Every Chat Window; Interface: Minimal Mode: Main Chat; Interface: Minimal Mode: Chat 2; Interface: Minimal Mode: Chat 3; Interface: Minimal Mode: Chat 4; Interface: Minimal Mode: Chat 5; Interface: Minimal Mode: Chat 6; Interface: Minimal Mode: Chat 7.

### Nav marker details (8 rows)

Route Overlay turns Pyreal's markers on and off. It has no setting for breadcrumbs, thickness, height, slope, passability, labels or a guide line.

Rows: Navigation: Breadcrumbs; Navigation: Ring Thickness; Navigation: Line Thickness; Navigation: Height Offset; Navigation: Slope Sink; Navigation: Show Terrain Passability; Navigation: Waypoint Labels; Navigation: Guide Line.

### AutoVendor (7 rows)

Pyreal's Auto-Sell makes a vendor trip when the packs fill. It has no AutoVendor that trades when you open a vendor.

Rows: Vendoring: Enabled; Vendoring: Test Mode (only print what it would do); Vendoring: Buy; Vendoring: Sell; Vendoring: Only Sell From Main Pack; Vendoring: Show Merchant Info; Vendoring: Think When Finished.

### Environment hits (7 rows)

Pyreal has no response of its own to missiles or spells hitting the environment.

Rows: Combat: Missile Response; Combat: Magic Response; Combat: Hits to trip; Combat: Window (s); Combat: Move closer by (m); Combat: Closest (m); Combat: Skip target (s).

### Salvage timers (7 rows)

Pyreal paces its salvaging itself, with no timers to set.

Rows: Inventory: Open (First); Inventory: Open (Fast); Inventory: Add Item (First); Inventory: Add Item (Fast); Inventory: Salvage Click; Inventory: Result (First); Inventory: Result (Fast).

### Steering tuning (7 rows)

Pyreal steers by its own movement code, with no turn angles, dead zone, lookahead or turn rate to set. Pyreal has no wait after a portal to set.

Rows: Navigation: Stop & Turn Angle; Navigation: Resume Run Angle; Navigation: Dead Zone; Navigation: Sweep Detect Mult; Navigation: Lookahead (yd); Navigation: Turn Rate (deg/s); Navigation: Post-Portal Delay (s).

### Extra shortcut bars (6 rows)

Pyreal's Hotbars are one HUD element; it has no extra shortcut bars to show or size.

Rows: Interface: Shortcut bar 2; Interface: Shortcut bar 2 size; Interface: Shortcut bar 3; Interface: Shortcut bar 3 size; Interface: Shortcut bar 4; Interface: Shortcut bar 4 size.

### Loot timers (6 rows)

Pyreal paces these steps itself, with no timer or preset to set.

Rows: Looting: Optimized defaults; Looting: Inter-Item Delay; Looting: Content Settle; Looting: Closing Delay; Looting: Loot Retry Timeout; Looting: Corpse Timeout.

### Tier 2 movement (6 rows)

Pyreal has no second movement tier (RynthAi's engine leaves these unread).

Rows: Navigation: Speed; Navigation: Walk Within (yd); Navigation: Stop Distance (yd); Navigation: Reissue Timeout (ms); Navigation: Max Range (yd); Navigation: Max Landblock Dist.

### Dungeon patrol details (5 rows)

Pyreal's patrol has no sight distance, dead end skipping, wall distance or room distance to set. Pyreal's hunts walk round spots that hurt; there is no switch for it.

Rows: Navigation: Sight Distance (yd); Navigation: Skip Dead Ends Up To (cells); Navigation: Avoid Lava/Acid Floors; Navigation: Distance From Walls (yd); Navigation: Walk Into Rooms From (yd).

### Hiding retail pieces (5 rows)

Pyreal draws its own interface and never the retail pieces, so there are none to hide.

Rows: Interface: Hide retail radar; Interface: Hide retail power bar; Interface: Hide retail vitals bar; Interface: Hide retail toolbar; Interface: Hide retail spell bar.

### Navmesh view (5 rows)

Pyreal has no navmesh to draw.

Rows: Navigation: Show Navmesh; Navigation: Green Floor; Navigation: Red Walls; Navigation: Mesh Radius; Navigation: Mesh Detail.

### Window layout memory (5 rows)

Pyreal always remembers where its windows were; there is no switch to stop it. Pyreal always keeps a HUD layout for each character; there is no switch to share one. Pyreal has no layout that new characters start from. Named layouts are saved and loaded under Loaded files. Pyreal's popped-out panels always return to their last spot; there is no switch. Pyreal saves its windows' places by itself, and HUD Layout has its own Save.

Rows: Interface: Remember Open Windows and Positions; Interface: Panel Layout Per Character; Interface: Layout for New Characters; Interface: Pop-outs Return to Their Last Spot; Interface: Save Layout Now.

### Door options (4 rows)

Pyreal's hunts always open a door that stops them (levers, plates, keys, lockpicks); there is no switch, range or path-only choice.

Rows: Navigation: Open Doors While Navigating; Navigation: Door Detection Range (yd); Navigation: Only Doors On My Path; Navigation: Auto-Unlock Doors.

### Frame limits (4 rows)

Pyreal has no frame rate to set: in the background it draws about ten frames a second by itself, or two with Slow Down in the Background (Pyreal Options). Pyreal's Low-Power Mode draws a small card and has no frame cap to set.

Rows: Game Client: Enable FPS Limit; Game Client: Focused FPS; Game Client: Background FPS; Game Client: Frame cap while patched.

### Spell casting options (4 rows)

Pyreal has no attack spell delay, self or item dispels, or mana charge option to set.

Rows: Spell Combat: Attack Spell Delay (ms); Spell Combat: Cast Dispel Self; Spell Combat: Use Dispel Items; Spell Combat: M. Charges When Off.

### Buffing options (3 rows)

Auto-Buff casts what is missing by its own rules; there is no switch for dispelled buffs in a fight. Pyreal buffs only the items worn and the skills trained; there is no switch for it. Pyreal paces its casting itself, with no interval to set.

Rows: Buffing: Recast dispelled buffs in a fight; Buffing: Skip buffs this character can't use; Buffing: Buff Spell Interval (ms).

### Line of sight details (3 rows)

Pyreal draws no lines of sight, writes no log of them, and keeps an arc's clearance to itself.

Rows: Combat: Show Line of Sight; Combat: Arc Clearance (m); Combat: LoS Debug Log.

### Logging options (3 rows)

Pyreal has no switch to print debug lines to chat. Pyreal always writes its automation log, one file for each character; there is no daily file or switch. Pyreal keeps each log under a size by itself, so there is nothing to prune.

Rows: Diagnostics: Debug to chat; Diagnostics: Daily RynthAi log file; Diagnostics: Old Log Files.

### RynthCore toolbar (3 rows)

Pyreal has no RynthCore icon bar to size or lay out.

Rows: Interface: Toolbar; Interface: Toolbar Rows; Interface: Toolbar Icons Per Row.

### Showing HUD pieces (3 rows)

Pyreal's Hotbars, Main Menu and Target Info have sizes (bound here) and no switch to show or hide them.

Rows: Interface: Shortcut bar; Interface: Game panel buttons; Interface: Selection.

### UI frame cost log (3 rows)

Pyreal's performance panel shows frame times; it has no slow frame log or breakdown.

Rows: Diagnostics: Time the UI frame's parts; Diagnostics: Slow frame (ms); Diagnostics: Breakdown.

### AC's own bags (2 rows)

Pyreal has no retail inventory to switch to: its own is the only one. Pyreal has no retail bags to switch to.

Rows: Interface: AC's own bags; Inventory: AC's own bags.

### Aetheria unboxing (2 rows)

Pyreal does not unbox Aetheria.

Rows: Inventory: Unbox Aetheria When Idle; Inventory: Unbox Aetheria Now.

### Day and night timer (2 rows)

Pyreal has no day and night timer.

Rows: Interface: Day/Night timer; Interface: Day/Night timer size.

### Fellowship management (2 rows)

Pyreal has no automatic fellowship management.

Rows: General: Auto Fellowship Management; General: Open fellowship on create.

### Game window (2 rows)

Pyreal has Full Screen, a borderless window over the whole screen, under Pyreal Options. It has no borderless window of a smaller size. Pyreal has no switch for keeping its window's place for each character.

Rows: Game Client: Borderless Windowed; Game Client: Remember Game Window Position.

### Held reloads (2 rows)

Pyreal has no RynthCore engine to reload, so no reload to hold.

Rows: Game Client: Hold reloads while in the world; Game Client: Give up holding after (min).

### Item info (2 rows)

Pyreal prints no line about an item as it is selected, so it has no options for one.

Rows: Inventory: Describe Items When Selected; Inventory: Item Info Options.

### Jump when looting (2 rows)

Pyreal does not jump when looting.

Rows: Looting: Jump When Looting; Looting: Jump Height.

### Kit modes (2 rows)

Auto-Heal has no switch for using kits in magic mode. Auto-Heal has no switch to go to peace mode for a kit.

Rows: Recharge: Use Kits In Magic Mode; Recharge: Peace Mode For Kits.

### Login behaviour (2 rows)

Pyreal turns back on the features that were on when the character left; it has no switch to start them at every login. Pyreal always brings a meta's switch back as it was; there is no setting to stop that.

Rows: General: Start Macro On Login; General: Resume Meta After Reload.

### Loot by name (2 rows)

Pyreal has no list of names to open or pick up.

Rows: Looting: Names; Looting: Radius (yd).

### Loot modes (2 rows)

Pyreal loots by a loot profile and the Keep marks, with no rares and mana stones mode. Pyreal has no setting to loot rare corpses only.

Rows: Looting: Loot Mode; Looting: Loot Only Rare Corpses.

### Loot window choice (2 rows)

Pyreal's loot window is the only one it has, so there is nothing to turn off or cover.

Rows: Interface: Rynth loot window; Interface: Hide AC's loot window.

### Pickup with the bot off (2 rows)

Pyreal loots only while Auto-Loot is on. Pyreal has no setting to leave a chest open.

Rows: Looting: Pickup with macro off; Looting: Leave the chest open.

### Salvage options (2 rows)

Pyreal always salvages without the panel, and has no setting to join bags during salvage.

Rows: Inventory: Combine Bags During Salvage; Inventory: Salvage Without The Panel.

### Vendor open retries (2 rows)

Pyreal opens vendors on its trips itself, with no tries or wait to set.

Rows: Vendoring: Tries; Vendoring: Time Between Tries (ms).

### Walking to your corpse on demand (2 rows)

Pyreal's Travel, which walks to a place, is held back in this version, so there is no walk to start or stop by hand. Where Is My Corpse marks it on the map, and Keep Hunting goes back for it after a death.

Rows: Looting: Go To My Corpse; Looting: Stop Going To My Corpse.

### Weapon swap options (2 rows)

Pyreal has no wait to set after it switches target. Pyreal has no preference for dual wielding; Off-hand Default says what the other hand holds.

Rows: Combat: Wait After Target Switch (ms); Combat: Prefer Dual Wield.

### Approach range (1 rows)

Pyreal has no approach range (RynthAi's own engine leaves it unread).

Rows: Ranges: Approach Range.

### Autocram (1 rows)

Pyreal moves items to side packs only by its loot sorting rules; it has no autocram.

Rows: Inventory: Enable Autocram.

### Background identify (1 rows)

Pyreal has one switch for this under Pyreal Options, assessing what is looted. It has no All, Limited and Off levels for what is identified in the background.

Rows: Game Client: Background Identify.

### Buff items (1 rows)

Pyreal has no switch for buffing from items.

Rows: Buffing: Use Buff Items.

### Buffs left out (1 rows)

Pyreal has no list of the buffs it leaves out to print.

Rows: Buffing: Buffs Left Out.

### Component warning (1 rows)

Pyreal warns on its HUD as components run low; it has no popup warning to switch.

Rows: General: Show No Components Warning.

### Dashboard look (1 rows)

Pyreal's RynthAi panel has one look, with no retail-style one.

Rows: Interface: RynthAi Dashboard Look.

### Debuffed vitals (1 rows)

Pyreal's vitals bars have no switch for greying the part a debuff takes.

Rows: Interface: Grey out what debuffs take.

### Disconnect handling (1 rows)

Pyreal has no switch to close itself when the server disconnects.

Rows: Game Client: Close Client on Server Disconnect.

### Fellowship buffs (1 rows)

Pyreal casts no fellowship buffs.

Rows: Buffing: Use fellowship buffs in a fellowship.

### Field rations (1 rows)

Pyreal makes no field rations.

Rows: Recharge: Make Field Rations Below.

### Full pack (1 rows)

Pyreal always stops looting when the packs are full; there is no switch.

Rows: Looting: Stop Looting When Pack Full.

### Give interval (1 rows)

Pyreal has no give interval to set.

Rows: Inventory: Give Interval (ms).

### Ground items (1 rows)

Pyreal's Auto-Loot takes from corpses and chests only.

Rows: Looting: Loot Items On Ground.

### Hotkeys editor (1 rows)

Pyreal binds keys on its own Key Bindings page (Pyreal Options), which has Stop All Automation and Panic. RynthAi's list of actions is not in it.

Rows: Hotkeys: Hotkeys.

### Idle peace mode (1 rows)

Pyreal's Auto-Combat has no setting to go to peace mode with nothing to fight.

Rows: General: Peace Mode When Idle.

### Insert toggle (1 rows)

Pyreal has no Insert toggle that passes clicks through its windows.

Rows: Hotkeys: Insert Key Releases the UI.

### Melee through walls (1 rows)

Pyreal has no setting of its own for melee and sight; Enable Raycasting turns every sight check on or off.

Rows: Combat: Melee through walls.

### Missile ammo crafting (1 rows)

Pyreal does not craft missile ammunition.

Rows: Combat: Enable Missile Crafting.

### Native attack (1 rows)

Pyreal has no switch for the game's own attack.

Rows: Combat: Use Native Attack.

### Navigation priority (1 rows)

Pyreal has no priority boost for navigation.

Rows: Navigation: Boost Nav Priority.

### Rejoining a route (1 rows)

Pyreal always rejoins a route at its nearest point after being moved away; there is no switch.

Rows: Navigation: Go To Closest Waypoint.

### Server pick (1 rows)

Pyreal picks its server on the connect screen; it has no server to force for a character.

Rows: Game Client: Server.

### Spell bar window (1 rows)

Pyreal's spells are on its own HUD; it has no second spell bar window to turn on.

Rows: Interface: Spell bar.

### Stamina kit success (1 rows)

Pyreal has one success number for every way of healing, set by the kit success row, with none of its own for stamina kits.

Rows: Recharge: Stamina Kit Min Success %.

### Target stamina and mana (1 rows)

Pyreal's Target Info shows a target's health, with no stamina or mana bars to turn on.

Rows: Interface: Show Target Stamina / Mana.

### Trace categories (1 rows)

Pyreal has no trace levels for each category.

Rows: Diagnostics: Categories.

### VTank (1 rows)

Pyreal has no VTank to yield to.

Rows: General: Yield to VTank.

### Vaulted dungeons (1 rows)

Pyreal has no vaulted dungeon feature.

Rows: General: Vaulted Dungeons.

### Weapons after heals (1 rows)

Pyreal always puts the weapon back after healing with a caster from the pack; there is no switch for it.

Rows: General: Weapons Back After Heals.

