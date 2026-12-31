# Third-party code in the plugin host

The sample plugins and their own credits live with the Dereth project.

**Provenance: design.** The plugin interface is this client's own addition, not the original's.
Parts of it and its host follow or are ported from MIT-licensed plugins for the retail client;
their notices are below.

## VTClassic (loot profiles)

The loot profile reader and matcher (`dereth.loot`, in `core/plugin-host/src/loot.rs`) is ported
from VTClassic, the loot plugin for the retail client's Virindi Tank, under its MIT licence:

```text
This file is Copyright (c) 2009-2010 VirindiPlugins

Permission is hereby granted, free of charge, to any person obtaining a copy
  of this software and associated documentation files (the "Software"), to deal
  in the Software without restriction, including without limitation the rights
  to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
  copies of the Software, and to permit persons to whom the Software is
  furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
  all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
  IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
  FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
  AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
  LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
  OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
  THE SOFTWARE.
```

## UtilityBelt (the VTank route format)

`dereth.nav`'s reader of VTank `.nav` route files (`core/plugin-host/src/navfile.rs`) follows the
file layout as UtilityBelt's route reader reads it (UtilityBelt is MIT-licensed); the format is
described in [nav.md](nav.md). No code is copied.

## RynthSuite (RynthAi and RynthCore)

RynthSuite's author ports RynthAi into Pyreal. Pyreal's automation follows RynthAi's own code in
the route steering, the RynthAi looter (`core/automation/src/rynth_loot/`), AutoVendor, the spell
difficulty levels and the independent automation switches. RynthSort (`core/automation/src/rynth_sort/`,
`core/plugin-host/src/automation/rynth_sort/` and
`pyreal/client/crates/horizon/src/ui/panels/rynth_sort/`) is a port of
`RynthCore.Plugin.RynthSort`: its rules, layouts, commands, files and window. RynthOracle
(`pyreal/client/crates/rynth-oracle/` and `pyreal/client/crates/horizon/src/ui/panels/rynth_oracle/`)
is a port of `RynthCore.Plugin.RynthOracle`, itself based on Oracle of Dereth (below). RynthVision
(`pyreal/client/crates/horizon/src/rynth_vision/` and
`pyreal/client/crates/horizon/src/ui/panels/rynth_vision.rs`) is a port of
`RynthCore.Plugin.RynthVision`: its radar ring, terrain overlays, dungeon light, world markers and
commands, drawn in Pyreal's own style. The RynthSuite Settings window
(`pyreal/client/crates/horizon/src/ui/panels/rynth_settings/`) takes its rows, labels and tooltips
from RynthCore's `SettingsData.cs`, the dashboard redraws RynthAi's `InstrumentDashboard.cs`, and
the meta harness's conformance table comes from `ExpressionTests.cs`. The readers of RynthAi's
settings and monster files, of metas written as Metaf text (`.af`) and of RynthSuite's damage seed
(`core/plugin-host/src/automation/files/`) follow RynthSuite's source; the formats are described in
[../automation-files.md](../automation-files.md). The Meta window
(`pyreal/client/crates/horizon/src/ui/panels/meta_face/`) is a port of RynthCore's MetaFace, and
the meta readers, writer and commands (`core/plugin-host/src/automation/meta_edit/`,
`meta_cmds.rs`) and the Meta Manager (`meta_schedule/`) are ports of RynthAi's `AfFileParser`,
`MetFileParser`, `AfFileWriter` and `MetaScheduler`. The dungeon floor map, the dungeon hunt
(`core/navigation/src/dungeon/floor_map.rs`, `hunt.rs`), the walker's slide
(`core/plugin-host/src/nav/slide.rs`) and Attack Through Doors
(`core/plugin-host/src/automation/through_doors.rs`) are ports of RynthAi's `DungeonFloorMap`,
`DungeonHunt`, `NavigationEngine.Slide.cs` and its door handling. Find a Feature
(`pyreal/client/crates/horizon/src/ui/panels/find_feature/`) is a port of RynthAi's
`FeatureSearch.cs` and `FeatureSearchWindow.cs`, and its catalogue is the author's own feature list
(`pyreal/client/crates/horizon/features/rynth*.json`, which he gave to Pyreal), with Pyreal's
changes in `pyreal.json` beside it. RynthLua scripts ([../rynthlua.md](../rynthlua.md)) run on a
library over the plugin interface (`core/plugin-lua/src/rynthlua/`) that follows
`RynthCore.Plugin.RynthLua`: the names and shapes of its API, its enumerations, its starter and
example scripts (`pyreal/client/src/plugins/lua-examples/`, `core/plugin-lua/src/rynthlua/examples/`)
and the names the Lua window suggests, taken from its editor definitions. The Lua window is a port
of its own. Both are under the MIT licence:

```text
Copyright (c) 2025 tombohar (RynthSuite)
Copyright (c) 2026 Tom Bohar (RynthCore)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Oracle of Dereth

RynthOracle's quest, augmentation, society, title and exploration marker lists
(`pyreal/client/crates/rynth-oracle/data/`) and the rules that read them come from Oracle of Dereth
by Advis Eveldan (advis61), with changes by aunrela and porranlc, by way of RynthOracle, at
`ee618c6847b98b656a47ca87cc347441d206c547` (2.3.0). `legendary.csv` follows the
[Arwic John Route](https://docs.google.com/spreadsheets/d/1Tyvtw7a7YUlzA1JR0innO-8RNDLE0v3FB4GXhZn30g0)
sheet, which states no licence. Billobs of the Levistras Discord put the sheet together and wrote its
notes. Fenix ([ABGFenix Gaming](https://www.youtube.com/@Fenix_Gaming)) grouped it by area, shared it
and made the videos it links. The server quest packs (`quests.aelrynth.csv`,
`quests.conquest.csv`, `quests.levistras.csv`) are RynthServers', under the MIT licence above,
"Copyright (c) 2025 tombohar". Oracle of Dereth is under the same MIT licence terms:

```text
Copyright (c) 2024-2026 Advis Eveldan (GitHub: advis61) and contributors
```

## Players' files the tests read

The plugin host's tests read loot profiles and routes players published, unchanged
(`core/plugin-host/tests/fixtures/`):

| file | from | licence |
|---|---|---|
| `routes/TuskerAbode.nav`, `routes/RidgeCitadelNorth.nav`, `routes/EmpyreanGrotto.nav`, `routes/70eaters.nav`, `routes/110eaters_top.nav`, `routes/125eaters_top.nav`, `loot/mao-small.utl`, `loot/mao-newb.utl` | lino-ranta's vtank-routes and vtank-loot-profiles | BSD 2-Clause, below |
| `routes/DrudgeFortLap.nav`, `routes/MosswartCampLap.nav` | lacju's asherons-call-metas | MIT, below |

```text
BSD 2-Clause License

Copyright (c) 2017, lino-ranta
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this
  list of conditions and the following disclaimer.

* Redistributions in binary form must reproduce the above copyright notice,
  this list of conditions and the following disclaimer in the documentation
  and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

```text
MIT License

Copyright (c) 2023 FlyingRagnar

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## UtilityBelt's script API (UtilityBelt scripts)

The host's library for scripts written for UtilityBelt's scripting (`dereth.ubscript`, in
`core/plugin-lua/src/ubscript/`) matches the API of UtilityBelt.Scripting and of
UtilityBelt.Service's script modules (`utilitybelt.views`, `imgui`, `acclient`, `filesystem`,
`ubnet`, `http`), under their MIT licence: the names and shapes of its classes, members, events
and actions, the actions' types and default priorities, retries and timeouts. Its enumerations
(`ubscript/enums.lua`) are generated from those of UtilityBelt.Scripting and UtilityBelt.Common,
also MIT. The code is this library's own, written over the plugin interface; no code is
translated. The [description](ubscript.md) says what each part is here.

```text
MIT License

Copyright (c) 2022 utilitybelt

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

The ImGui flag values the `imgui` module gives (`ImGuiWindowFlags` and the rest) are Dear ImGui's,
under its MIT licence (Copyright (c) 2014-2024 Omar Cornut).

## VTank metas, meta views and expressions

`dereth.meta`'s import of VTank `.met` files (`core/plugin-host/src/metfile.rs`), its meta views
and `dereth.expr`'s expression language follow the formats as they appear in meta files players
publish; no program's code was read or copied. What is carried is described in
[automation.md](automation.md).

## The script engine

- **Luau** (MIT, Roblox Corporation), built from source by the `luau0-src` crate.
- **mlua** (MIT), the Rust bindings to the VM.

## Fonts

A RynthLua script's windows are lettered in Noto Sans (`core/plugin-lua/src/rynthlua/font/`) and the
Lua window's editor in Fira Code, both under the SIL Open Font License 1.1. Their licences are
beside the first (`NotoSans-OFL.txt`) and in `pyreal/client/crates/horizon/fonts/licences/`.

## UtilityBelt (AutoTrade)

AutoTrade (`core/plugin-host/src/automation/autotrade.rs` and its `autotrade/` folder) is ported
from UtilityBelt's AutoTrade tool (`UtilityBelt/Tools/AutoTrade.cs`, with the item-safety checks of
`UtilityBelt/Lib/Util.cs`) by way of RynthSuite's port of it: its behaviour, settings, commands,
profile folders and auto-accept lists. The source is
<https://gitlab.com/utilitybelt/utilitybelt.gitlab.io>, under the MIT licence (the repository's
README says so; it has no copyright line, so the notice names its contributors):

```text
MIT License

Copyright (c) the UtilityBelt contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
