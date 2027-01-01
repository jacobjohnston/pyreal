# Tools

The workspace's programs include `xtask/`, `art/`, `engine-view/`, `gpu-probe/`, `meta-harness/`
and `weakness-tables/`. They
are crates like any other, but they are things people run, so each has its own section. Every
check and runner is Rust, reached through `cargo xtask`. A few scripts sit beside them:
`screenshots/capture.py`, which draws the screenshot library, `report_library.py`, which
draws the report library's places, `setting-costs/sweep.py`, which times each graphics setting
against all of them at their top, and `frame-cost/frame_cost.py`, which shows what share of the
frame each feature takes at a report line's place. The plugin tools live with the Dereth project
(<https://github.com/jacobjohnston/dereth>).
`sweep-timings/` holds the recorded per-test times the sweep deals shards by.

## `xtask`: the task runner

`cargo xtask <task>` runs the checks this workspace holds itself to, each from one command: the CI
tiers (`ci prepush|tier0|smoke|tier1|tier2`), the tests
(`test`, in the `test-release` profile), the lints clippy cannot express (`lint`, `comment-lint`,
`tier-targets`, `seams`, `crate-docs`, `fmt-check`, `doc`), the source rules (`licence` and `output-hygiene`, both also in `ci tier0`), the repository-wide
checks (`line-endings --tree`, `skip-claims --tree`) and the per-track acceptance gates
(`gate <track>`, `gates`). `cargo xtask` with no task prints the full list. Its source is
`xtask/`; each check's module opens with the rule it enforces.

`cargo xtask sweep` runs test targets one at a time, or one tier binary sharded across
single-threaded processes (`--shard-binary <crate>:<tier>`), with a verdict that cannot read as
silence: a target that emits no result line, a binary that runs no test and a shard that dies are
each a failure, never a skip. It holds the known-red table and fails on a stale entry.
`PYREAL_TEST_SHARDS=N` or `--shards N` sets the process count, `--serial` forces one process,
and the shard logs and per-test timings go under `sweep/` in cargo's target directory. `cargo
xtask sweep --help` lists the rest.

## `pyreal-art`: the art survey and art packs

Surveys every model the world is built from, over your own dats: the scenery the client grows on
every landblock (placed as the client places it), each landblock's statics and buildings, the
environment pieces of every building interior and dungeon cell and the statics inside them, the
player bodies and the clothing tables' part swaps, and what the server spawns, from a table
Empyrean's importer writes (`empyrean-import spawns`, in the Dereth fork). For each model it records where it is used and how often, its size,
triangles, parts, textures and collision, and draws a 128-pixel picture of it on the CPU; it ranks
the models by how much of each use they cover.

```text
cargo run --profile test-release -p pyreal-art -- survey --dat-dir <dats> --out <folder> --spawns <folder>/spawns.tsv
```

`--dat-dir` defaults to `PYREAL_TEST_DAT_DIR` and `--out` to `target/art-survey`; `--landblocks
XXYY,...` surveys only those, `--threads` sets the thread count and `--no-thumbnails` skips the
pictures. It writes only into the output folder: `models.tsv` (one row per model), `uses.tsv` (one
row per model and use), `summary.md` (the headline numbers and the rankings), `report.html` (a
sortable, filterable page that needs only the files beside it) and `thumbs/`. A `tags.tsv` there
(`id<TAB>tags`, or `--tags <file>`) fills the report's tags column. `pictures.tsv` has a row for
every retail picture: where it is drawn (dungeon, room or outdoors), which way it faces (wall,
floor, slope or ceiling), its area, and how large one repeat of it is; `--pixels` also writes the
pictures themselves to `pictures/`. The pictures and tables describe your retail data: keep them
to yourself.

`pyreal-art mesh <id>` writes the triangles a retail setup or graphics object draws to standard
output as JSON, by group: its surface, whether it is two-sided, and each corner's position, normal
and picture coordinates. `--dat-dir` defaults to `PYREAL_TEST_DAT_DIR`.

```text
cargo run --profile test-release -p pyreal-art -- mesh 0x0200069D > mesh.json
```

`pyreal-art pack` packs an art pack's folder into one file the client opens as it opens the
folder (`PYREAL_ART_PACK` takes either), but without
decoding or compressing a picture: it holds the manifest, every model and buffer, and every
picture already made as the client makes it. The same folder always gives the same bytes.

```text
cargo run --release -p pyreal-art -- pack <folder> [--out <file>]
cargo run --release -p pyreal-art -- pack <folder> --check
```

`pyreal-art open <pack>` opens a pack as the client opens it and says what it holds, how many
megabytes of pictures it keeps in memory, and how long it took.

`--out` defaults to `<folder>.dat` beside the folder. `--check` packs the folder again in memory
and says whether the file is what it packs into now, and which records are not. What the pack
cannot read or make is listed and left out, as the client leaves it out of the folder. One file
holds up to 2 GB.

## `engine-view`: drawing a place with the engine

Draws a place with the engine, headless to a PNG or in a window with a free camera, and reports
each pass's GPU time and what was drawn. The place is a landblock and a block-local position, or a
report line's camera; it can place objects and dressed characters, play scripts, and turn each of
the engine's additions off. `src/main.rs` opens with the full list of flags.

```text
cargo run --profile test-release -p pyreal-engine-view -- --dat-dir <dats> --report "<report line>" --out place.png
cargo run --profile test-release -p pyreal-engine-view -- --dat-dir <dats> --block 0xA9B4 --at 96,96 --window
```

## `screenshots/capture.py`: the screenshot library

Draws the README's and the site's pictures from `docs/screenshots/shots.json`: each shot at 3840 by
2160 as retail (engine-view on the data files alone, every Pyreal addition off) and as Pyreal on its
Ultra preset, and both side by side. It then rewrites the README's pictures and the table in
`docs/screenshots/README.md`. engine-view stages a shot's creatures and characters, each with its
own stance, motion, heading, dress, walk and scripts. The script's header says what it needs, and
`docs/screenshots/README.md` describes a shot's entry.

```text
tools/screenshots/capture.py [SLUG...] [--docs] [--draft DIR [--size WxH]]
tools/screenshots/capture.py add <slug> "<report line>"
```

## `ui-icons/gold_icons.py`: the interface's gold icons

Draws icons for Horizon's own art in the look of its painted gold menu icons, and packs them into
`pyreal/client/crates/horizon/pieces/` (all three atlases and the manifest) as `icon.<name>`. The
gold gradient is taken from the menu icons themselves, and a slight, fine grain is added on top.
`--preview <file>` shows them beside the menu icons, `--only` makes some of them, and `--no-pack`
leaves the atlases alone. A new icon is a shape function added to the script.

```text
python3 -I tools/ui-icons/gold_icons.py [--only coins,stamp] [--preview FILE] [--no-pack]
```

## `ui-icons/quest_marks.py`: the medallions over quest givers

Draws the medallions over DreamWeave's quest givers and their lights with the gold icons' recipe,
and packs them into the same atlases as `quest.<name>`. `--preview <file>` shows them side by side,
and `--no-pack` leaves the atlases alone.

```text
python3 -I tools/ui-icons/quest_marks.py [--preview FILE] [--no-pack]
```

## `pyreal-gpu-probe`: what the GPU layer can do here

Asks the high-performance adapter for a device with every feature and limit it offers, and for
each thing the renderer's design depends on (bindless textures, multi-draw indirect, ray
queries, mesh shaders, timestamps, large buffers, immediates, subgroups, texture formats, 64-bit
atomics) says whether it is there and runs a small workload that checks its own result and is
timed. The table goes to the standard output; `--json` writes the same rows, the timings, and
the adapter's whole feature list and limits.

```text
cargo run --release -p pyreal-gpu-probe -- [--json <path>]
WGPU_BACKEND=vulkan cargo run --release -p pyreal-gpu-probe
WGPU_VALIDATION_INDIRECT_CALL=0 cargo run --release -p pyreal-gpu-probe
```

Run it in release: a debug build turns on wgpu's validation, which skews the timings.

## `meta-harness`: what Pyreal can't do with a folder of metas

Loads every meta (`.af` or `.met`) in a folder through Pyreal's own reader, meta runner
(`pyreal.metas_runner`) and expression engine (`dereth.expr`), over a host of its own, and reports
what the metas ask that Pyreal cannot do: metas that do not read or load, parts the reader reads
otherwise than they are written, expression functions the engine lacks, expressions that do not
compile, command words (`/vt`, `/mt`, `/ub`) and option names nothing answers, chat patterns that
do not compile, and views shown only in part. It ranks each by how many metas it blocks. It also
runs `meta-harness/conformance.tsv`, a table of expressions and what RynthSuite's expression engine
gives for each, against Pyreal's engine with a made-up character; the rows where the two differ by
design are marked as known differences for the developer to decide. It needs no game, window
or platform call.

```text
cargo run --profile test-release -p pyreal-meta-harness -- --metas <folder> [--out <folder>] [--report <file.md>]
cargo run --profile test-release -p pyreal-meta-harness -- --no-conformance --metas <folder>
cargo run --profile test-release -p pyreal-meta-harness
```

`--out` defaults to `target/meta-harness`, where it writes `report.md` (the headline, the ranked
blockers and the conformance table), `metas.tsv` (one row per meta), `findings.tsv` (one row per
meta and finding) and `conformance.tsv`; `--report` writes the page somewhere else too. With no
`--metas` it runs only the conformance table. Every answer is Pyreal's code's, so what Pyreal gains
drops out of the report without a change to the harness. The metas are other people's: keep them,
and the report that names them, out of the repository. Its tests use small metas written for them.

## `weakness-tables`: the weakness tables Auto-Combat ships

Reads a world database in ACE's SQL form (a dump, the Launch world base's projection, and patch
files with their `DELETE` and `INSERT` rows, read in the order given) and writes the table of what
each damage type does to each creature that `pyreal-automation` reads
(`core/automation/src/weakness.rs`): a blow's share through the creature's resistance and the
armour of the body parts a blow lands on, the armour it always wears included, and a spell's
share through its resistance alone.

```text
cargo run --release -p pyreal-weakness-tables -- --sql <dump.sql> [--sql <patch.sql>...] \
    --era <launch|infiltration|eor> --world <name> --source <where the data came from> \
    [--made YYYY-MM-DD] [--server <empyrean|ace>] --out <table.tsv>
```

`--server` picks whose rules worn armour follows, Empyrean's by default; they differ only in a
worn piece with no nether armour value, which counts 1 against nether on Empyrean and 0 on ACE.

Pyreal's own tables (`core/automation/src/weakness/tables/`) come from the databases the local
worlds load, and each names its source. A world's operator can run it over the world's own
database and patches, publish the file at an `https://` address, and name it as
`weakness_table` in the world's list entry; the creature data in it is the world's.
`PYREAL_TEST_WORLD_DB` and `PYREAL_TEST_LAUNCH_WORLD_BASE` let the ignored test check the
shipped tables against the databases.

## `portal-lists`: the portal lists travel ships

`portal-lists/` writes `core/navigation/data/portals-<server>.tsv`, every portal a kind of server
places or spawns, with what it asks and what it is (hidden, spawned, in or into a dungeon with
monsters). It runs Dereth's own portal table code (`dereth-world-places`, the code Empyrean's
`/portals` runs) over a world pack, so it is not in this workspace: it builds against a Dereth
checkout beside this one (`<folder>/pyreal` and `<folder>/dereth`).

```text
cargo run --release --manifest-path tools/portal-lists/Cargo.toml -- <world.pack> <out.tsv> <source line>
```

The packs: Empyrean's era layers (`empyrean-import fetch --world dereth-eor|dereth-infiltration|dereth-launch --latest --pack`),
ACE's end of retail (`empyrean-import fetch --world patches --pack`, which gives the same list as
Empyrean's), and the AC1999 server's world (`empyrean-import ac1999 --revision <commit> --source
<AC1999 checkout> --target source --allow-incomplete`).

## `sender-lists`: the people who send a character on when talked to

`sender-lists/` writes `core/navigation/data/senders-<era>.tsv`, the people (and the statues and
vines used like one) that send a character somewhere when talked to, with what they ask first.
Navigate and the journeys go by them on every world, beside its portals. Like `turn-in-lists` it
reads the released Empyrean worlds only and builds against a Dereth checkout beside this one. The
launch worlds have nobody of the kind.

```text
cargo run --release --manifest-path tools/sender-lists/Cargo.toml -- <folder of world packs> core/navigation/data
```

It lists only those a plain talk is all there is to: they send to one place, and take, give and
change nothing. It prints who is left out and why, and what counts is said at the top of its
`src/main.rs`.

## `turn-in-lists`: who takes which item for a reward, and what is used in crafting

`turn-in-lists/` writes `pyreal/client/crates/horizon/pieces/turn-ins-<era>.tsv`, every item a
person in that era's world takes for a reward and who takes it, which item tooltips show as
"Give this to a Collector for a reward.", and `takers-<era>.tsv`, where those people stand, which
makes their names links in the examine window. It reads the released Empyrean worlds only, never a
server's database. Like `portal-lists` it builds against a Dereth checkout beside this one. One
command writes them for all three eras, and the crafting lists below:

```text
cargo run --release --manifest-path tools/turn-in-lists/Cargo.toml -- <folder of world packs> pyreal/client/crates/horizon/pieces
```

The folder is where Empyrean keeps the worlds it has fetched
(`~/Library/Caches/Empyrean/world-database` on a Mac); `empyrean-import fetch --world
dereth-eor|dereth-infiltration|dereth-launch --latest --pack` fetches one. A newer release has a new
file name: put it in `WORLDS` in `src/main.rs`. What counts as a turn-in is said at the top of that
file.

`turn-in-lists/names.tsv` settles the names. A person's own name takes no article, and a name whose
last word is a `role` there takes "a" or "an". To correct one, add an `article` line, or a `leave`
line to keep someone out, and write the lists again. A `guide` line names a gift that is no reward,
such as the guide books the Society Agents give to anyone who shows them a letter.

It also writes `crafting-<era>.tsv` beside them: the type of crafting each item is used in by that
era's recipes, such as cooking, which tooltips tell as a rumor. Which recipes count is said at the
top of `turn-in-lists/src/crafting.rs`. The words of the rumors are in
`pyreal/client/crates/horizon/src/ui/item_notes/crafting.rs`.

## `dungeon-lists/build.py`: what stands in each dungeon

`dungeon-lists/build.py` writes `pyreal/client/crates/horizon/pieces/dungeons-<era>.tsv`, what the
dungeon maps mark: each dungeon's name and entrance, its ways in and out, doors and what opens
them, levers, chests, traps, bosses, people and creatures. It reads an ACE world database, v0.9.296
for the end of retail and 16PY v0.8.8 for February 2005, and the community wiki's export for the
dungeons' names. The rules that pick a mark and write its note are in the script:

```text
python3 tools/dungeon-lists/build.py <world.sql> pyreal/client/crates/horizon/pieces/dungeons-eor.tsv --wiki <pages.jsonl>
```

## `lua-names`: the names the Lua window suggests

Reads RynthLua's editor definitions (`rynthlua.d.lua` in RynthSuite) and writes the list the Lua
window's editor suggests from, `pyreal/client/crates/horizon/src/ui/panels/lua_window/names.tsv`.

## `code-font`: the editor's font

Draws Horizon's `Code` family from Fira Code: a page of glyphs and its rows of `fonts.json`. It
needs macOS.
