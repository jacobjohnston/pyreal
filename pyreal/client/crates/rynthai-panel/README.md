# pyreal-rynthai-panel

RynthAi's dashboard (RynthSuite `rc/2026.11.next` at `88a02e28`,
`Plugins/RynthCore.Plugin.RynthAi/Dashboard/InstrumentDashboard.cs`) drawn with the client's
widget kit, in the colours of the skin in use. Horizon opens it as the **RynthAi** window
(the Character menu's RynthSuite entry, after Inventory), an ordinary kit window that opens docked.

The panel reads a `View` and gives back `Request`s. Horizon's host
(`horizon/src/ui/panels/rynthai.rs`) fills the view from the run controller's view and the game,
and turns the requests into automation requests and Pyreal's own windows.

## Left out on purpose

- The health bar of the Mini Remote's target: the dashboard's own target bar shows it.
- RynthAi's No recharge for now, and the target's stamina and mana rows. Pyreal has Replenish
  Vitals, which is on while vitals are restored.
- RynthAi versions of the windows the launchers open: each opens Pyreal's own window.

## Controls with nothing behind them in Pyreal

Each is drawn, greyed, and its tooltip says "Not in Pyreal yet". Clicking it asks for nothing.

| Where | Control | Why |
|---|---|---|
| Launchers | Patrol (click) | Walks the dungeon's rooms as Roam an Area does, lap after lap, not along a route laid as RynthAi lays one. |
| Launchers | Camp | Backed: a click starts and stops Camp, and a right-click opens its window (`horizon/src/ui/panels/camp.rs`). |
| Options | Find a feature, Classic look | No search window and no tabbed RynthAi look. |
| Options | Fight selected monster first, Debuff monsters first | No such Auto-Combat switches. |
| Options | Active gear | Backed: it opens the Active Gear window. |
| Options | Dirty Fighting heights | Backed: it opens the Dirty Fighting window. |
| Options | Timed commands, Clear busy | Not in Pyreal. |
| Options | Command buttons | Backed: it opens the Command Buttons window. |
| Options, Launchers | Trade shop, Buffing, Rates | No such windows in Pyreal. |
| Options, Launchers | Meta | Backed: it opens the Meta window, RynthCore's Meta panel. |
| Character menu | Crafting, Global Inventory | No such windows. The Crafting window's Ammo part is on the Settings window's Combat tab. |
| Character menu | Character, Quests, Quest Timers, Fellowship | Backed: they open RynthOracle's windows (`horizon/src/ui/panels/rynth_oracle/`), as `/ro` does. The Char key opens it on the character. |
| Character menu | Pets | Backed: it opens the Items window at its Pets section, as `/ra pets` does. |
| Character menu | Item Count, Characters | Not mapped to a window yet. |
| Character menu | DreamWeave | Backed, on DreamWeave only: RynthSuite's DreamWeave server plugin as a window of its own (`horizon/src/ui/panels/dreamweave.rs`). On any other server the entry is not drawn. |
| Ranges | Monster range, Nav point reach, Ring range, Blast | No such settings in Automation. |
| Ranges | Corpse range | Backed: Auto-Loot's range (metres shown as yards). |
| Ranges | Approach range | Backed: Auto-Combat's Approach Range, kept for metas (RynthAi's combat yards are the game's metres). As in RynthAi, the fighting doesn't use it. |
| Loaded files | Profile, Layout rows | Backed: named profiles in `RynthSuite/<ServerName>/Character/Profiles/`, named layouts (HUD and panel) in `RynthSuite/<ServerName>/Layout/`, the one in use kept per character. Greyed only with no character in the world. |
| Loaded files | Loot mode star | No rares-only loot mode. |
| Loaded files | Save, New (Nav, Loot, Meta) | Routes are kept as recorded. A loot profile is made and saved in the Loot Editor and a meta in the Meta window, where every change saves on its own. Save As, Rename and Move to Deleted are backed. |
| Loaded files | Save, Save As, New, Rename, Move to Deleted (Buffs) | Buff profiles are entries of a list, not files. Open folder (the row's own folder under `RynthSuite/<ServerName>/`: `Nav`, `Loot`, `Meta`, `Buffs`, `Layout`, `Character/Profiles`) and Reload are backed for every row. |
| Patrol | Avoid lava/acid floors, distance from walls, hazard cells, recorded hazards | Pyreal learns a floor that hurts when it hurts, and its planner keeps its own distance from walls. |
| Mini Remote | Translate | Not in Pyreal. |
| My settings | Rows of the settings above | Greyed as in their own drawer. |

## Left out because Pyreal does it its own way

The Lua launcher, the Options menu's Pop out and the Mini Remote's item slots are not drawn. The
Dungeon Atlas stands in for ACMAPS Maps, on the Map launcher's right-click, in the Options menu and
under `/ra acmaps`: it draws every dungeon itself, so it has no folder, scan or placing.

## Where the panel and RynthAi differ

- **Ranges, Patrol and My settings rows.** RynthCore draws these from its Settings panel. Here
  they are the kit's own sliders, steppers and boxes, so they look like Pyreal's settings.
- **Activity line.** RynthAi names the activity holding the turn. Pyreal's view has no such
  field, so the host takes the first running feature in this order: Auto-Heal, Combat, Loot,
  Auto-Buff, route, roam, Follow, Auto-Sell. "Healing", "Restoring mana" and "Restoring stamina"
  come from Auto-Heal's own line.
- **RUN.** Pyreal's features run as soon as they are switched on, so RUN pauses and resumes the
  run. With nothing on it is greyed.
- **Keys.** Navigation is Auto-Combat's route (Follow a Route). Hunt is Roam an Area. Meta is the
  meta's switch. Sort is the Loot Sorting setting.
- **Right-clicks.** Combat opens the Monsters window, Navigation the Navigation window and
  Looting the Loot Editor and Meta the Meta window. Buffing has no window in Pyreal, so its
  right-click does nothing.
- **Nav and Loot priority looks.** The green-trail and gold-chest looks are never shown. Pyreal
  has no "boost priority" switches.
- **File lists.** The Nav, Loot and Meta lists (and the Mini Remote's Loot list) open on a search
  box, which has the keyboard, over the files in alphabetical order with "(none)" first. Typing
  cuts the list, Enter picks the first left, Escape closes it. RynthAi's lists have no search.
- **Meta window.** It is RynthCore's Meta panel with its List, Editor, Source and Schedule views
  and the Edit Meta Rule window, laid out and worded as RynthCore's. It is drawn in Pyreal's
  RynthSuite look, with the theme's colours, keys, boxes, lists, table rows and window frame in
  place of RynthCore's own palette and chrome. Refresh asks for nothing, as the host reads the folder again every
  second. The host keeps the file as it was in its `.bak` itself. Spell names come from the
  character's spellbook. The list's split and its folded rules are kept while Pyreal runs and
  not saved per character. Nothing in Pyreal opens the Edit Meta Rule window yet, as the Classic
  look's Meta tab that opens it in RynthCore isn't in Pyreal.
- **Popups.** An open list or menu is over everything of the panel. Under it, nothing lights,
  shows a tooltip, takes a click or scrolls, and while it is open only its own tooltips show.
- **Drawers at the screen's edge.** The dashboard never moves when a drawer opens. Against the
  screen's edge, the drawer reaches past it.
- **Force rebuff.** The key beside the feature keys and the Mini Remote's Rebuff and Full CFB
  all ask Auto-Buff to cast every buff again, item spells included, and a right-click cancels.
  It works while Buffing is on. Pyreal's rules on fights hold, so it waits as other buffs do.
- **Bars.** The vitals' and the target's bars are RynthAi's, in both views, each with its header
  button. A vital's label is its Replenish switch, and its right-click Replenish Vitals. A weapon
  swap held back doesn't turn the target's sword gold.
- **Side buttons.** RynthAi's start near the panel's top. Here each edge's stand centred down the
  panel, whatever it shows, and stay on the screen. Report is the last on the right, as in RynthAi.
- **Options menu.** In RynthAi's groups, each name in line with its hairline (RynthAi's is under
  it). Find a Feature stands first under WINDOWS, and Low-Power Background Mode under LOOK.
- **Recharge drawer.** RynthAi keeps these on its settings window's Recharge tab, with No
  recharge for now in its menu and two of them on Spell Combat. Here they are one drawer in two
  columns, its tab on the right edge, writing Auto-Heal's own settings. The menu's Disable recharging is never saved.
- **Heal, Re-stam and Infuse Others.** As RynthAi's Heal Others: a fellow or another of your own
  characters, in view within Heal Others Range (20 metres to start), is healed, revitalized or
  given mana with the Other spells under each line, and topped off to the Top Off To lines. Your
  own vitals come first. The switch starts on, since the lines start at 0.
- **Recovery Retry.** Pyreal casts at most once a second, so it runs from 1000 ms; RynthAi's 200
  to 1000 are 1000 here.
- **Pets.** RynthAi's Mini Remote Pets tab is the Items window's Pets section, beside the
  essences it lists, since Pyreal has no Mini Remote window of tabs. Its Combat options set the
  same summoning settings as the Monsters window's Summons. The server plugins' pet sections
  (charms, capture, logs) are not drawn.
- **Ammo.** RynthAi's Crafting window's Ammo part is under Missile Ammo Crafting on the Settings
  window's Combat tab. Ammo to Make, Make Ammo When Low with its two numbers, and the Make Ammo Now,
  Stop and Ammo Status buttons are there, and `/ra ammo show` opens it. What is carried and what
  the pack makes are said in chat by Ammo Status and `/ra ammo`, where RynthAi's tab draws them.
  The window's kits part is not in Pyreal.
- **Mini Remote's pet row.** It shows the pet out and the time it has left, or how long it has
  been out until its appraisal says, else the next combat essence and whether it is ready or
  empty. Its Pet key turns summoning on and off, as RynthAi's Pet toggle does. The pet's health
  bar is left out, as the target's is.
- **Pin list.** It shows a screenful of settings and scrolls to the rest.
- **Footer version.** It reads "Pyreal" and the client's version.
- **Window chrome.** None, as in RynthAi. The panel stands bare on its own ground, in the skin's
  colours, with its drawer tabs and drawers attached:
  - drag the header to move it, or lock it with the lock chip;
  - close it with the X, or with the Character menu's RynthSuite entry, which toggles it;
  - it stays on the screen, and where it was left is saved with its prefs.

  It is still an ordinary window of the interface. Where the host offers popped-out windows, the
  Pop Out chip on its header or the Options menu's Pop out puts it in a window of its own, which
  its header moves and the Dock chip in Pop Out's place or the menu's Dock brings back. To put the interface's
  standard frame and title bar round it instead, set `FRAMED` to `true` in
  `horizon/src/ui/panels/rynthai.rs`. Nothing else needs to change.
