# RynthLua scripts

Pyreal runs the Lua scripts players write for RynthSuite's RynthLua plugin on Windows, as they are.
They are apart from Dereth's Lua plugins ([plugins/README.md](plugins/README.md)): a script has no
package or manifest, it is RynthLua's own API (`game`, `sleep`, `await`, `require("views")`,
`require("imgui")`, `require("ai")` and the rest), and it is run from the Lua window or `/lua`.

## Where scripts are

The `RynthLua` folder of the suite folder ([automation-files.md](automation-files.md)), laid out as
on Windows:

| Path | What it holds |
|---|---|
| `Scripts/Name.lua` | a script |
| `Scripts/Name/index.lua` | a script of several files, with a `script.json` if it has one |
| `Data/Name/` | what the script `Name` saves; the only folder it can read or write |

A script deleted in the Lua window is kept beside itself as `Name.lua.bak`.

## The Lua window

The Lua button of the RynthAi dashboard opens it. The Scripts tab lists the scripts, starts, stops
and restarts them, sets which start by themselves, and shows each one's console with a box to run
code in it. The Editor tab writes and saves them, with suggestions and One Dark colors.

`/lua` does the same from the chat line, and only when the player types it:

| Command | What it does |
|---|---|
| `/lua list` | the scripts, which are running and which start by themselves |
| `/lua start <script>`, `/lua restart <script>` | run one, or stop it and run it again |
| `/lua stop <script>`, `/lua stop all` | stop one, or every one |
| `/lua autostart <script> none\|global\|character` | whether it starts by itself |
| `/lua exec <code>`, `/lua execin <script> <code>` | run code alone, or in a running script |
| `/lua hud list`, `/lua hud show\|hide\|toggle <script>/<hud>` | the scripts' windows |
| `/lua <command> [args]` | a command a running script registered |

## What a script may do

Nothing runs until the player says so. The first time a script runs, and again when any of its
files has changed, Pyreal asks what it may do, with every box clear:

- Act for you: move, fight, cast and use items
- Talk to other players
- Give, drop, salvage, sell, buy or trade items
- Change your house, allegiance or fellowship
- Log out

Auto-Loot salvages what it takes, so switching it on, choosing its profile or starting a chest run
needs the box for items as well as the one for acting. So does Auto-Sell.

A script can always read what the client knows and draw its windows. What it asks without its tick is
refused, and its console says which tick it needed. Every operation is on a written list
(`core/plugin-host/src/scripts/rules.rs`); one the list does not name is refused. The world's policy
on automation, the pacing of actions and the questions about Keep items cover scripts as they cover
plugins.

No script can reach the network, other programs, the player's folders, the account's name, or the
clipboard beyond what the player pastes into it. There is no setting that turns the sandbox off.

## Limits

| What | Limit |
|---|---|
| All scripts' time in a frame | 4 ms, a script's turn 2 ms of it |
| Memory of one script | 64 MiB |
| Scripts running at once | 32 |
| One script's text | 4 MiB |
| A script's `Data` folder | 64 MiB |
| Its console | 400 lines |
| Its commands, its windows | 64 of each |

A script that works for longer than its turn goes on in the next frame. One that never gives its
turn back is stopped, and its console says so. When Pyreal closed while scripts were starting by
themselves, none starts by itself the next time, and a line in the chat says so.

## Its windows

A script draws in windows of its own, under a title bar Pyreal draws with the script's name and an X.
A window goes out of the game's window where Pyreal's own can ([UNDOCKED_WINDOWS.md](UNDOCKED_WINDOWS.md)),
unless the script set `NoPopOut`. Pyreal's questions are always above them.

## What differs from Windows

- Other Windows plugins and RynthCore's own commands do not exist here, so a line sent to one does
  nothing. `/vt`, `/ra`, `/mt` and `/ub` lines go to Pyreal's automation.
- `goto` reaches labels only as far as the end of the loop it is in, one function holds at most 200
  locals, and `_ENV` can't be replaced.
- String functions count bytes, `pairs` has an order of its own, and error texts are worded
  differently.
- `getvar` and `setvar` are each script's own, not shared with metas.
- `GoTo` walks with Pyreal's navigation and does not start the macro.
- Text is Noto Sans at 13 pixels, so it measures a little differently.
- A folded window does not call `OnRender`.
- The clipboard is only what the player pastes, `AccountName` is empty, and paths are shown inside
  the script's own folder.
- A script can't run `/lua` or set itself to autostart.
- An action waits its turn while another is under way, and lines of chat wait in a queue.
- `Eat` on a line the player typed must come before the handler waits.
- A trade's `OnCompleted` follows the server's "Trade Complete" line, or both sides accepting.

## In the code

The API is Lua over the plugin interface (`core/plugin-lua/src/rynthlua/`), the manager and its
rules are the host's (`core/plugin-host/src/scripts/`), and the Lua window is Horizon's
(`pyreal/client/crates/horizon/src/ui/panels/lua_window/`). The credits are in
[plugins/THIRD-PARTY.md](plugins/THIRD-PARTY.md).
