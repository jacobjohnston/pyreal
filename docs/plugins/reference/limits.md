# Limits

**Provenance: design.** Generated from the plugin interface's own code, so it cannot drift from it. Do not edit it: `PYREAL_TEST_GOLDEN=1 cargo test -p pyreal-testkit --test cpu plugins::the_plugin_reference` rewrites it.

The numbers the host holds every plugin to, from the host's own constants. Each is described where it applies: the sandbox in the [README](../README.md#how-a-plugin-runs), actions in [actions.md](../actions.md), the rate ceilings in [permissions.md](../permissions.md#rate-ceilings).

## The VM

| limit | value | what it bounds |
|---|---|---|
| memory | 64 MiB | the most memory one plugin's VM may hold (the host's default) |
| time budget | 4 ms | how long one entry (loading, or delivering one event) should take: time past it is carried into the plugin's share of later frames (the host's default) |
| stop | 100 ms | where an entry is stopped, or its budget where that is longer (the host's default) |
| compiled work | 100000 units per ms | a compiled plugin's budget, counted in instructions run, function entries and loop iterations, the same on every host |

## Packages

| limit | value | what it bounds |
|---|---|---|
| files | 2000 | the most files one package may hold |
| size | 64 MiB | the most bytes one package may hold, unpacked |
| file types | `.lua`, `.luau`, `.toml`, `.json`, `.xml`, `.txt`, `.md`, `.png`, `.ttf`, `.otf`, `.utl`, `.nav`, `.met`, `.sig`, `.wasm`, `.wav` | the only file extensions a package may hold |

## Output, tasks and stores

| limit | value | what it bounds |
|---|---|---|
| printed lines | 50 a frame | local chat lines one plugin may print in one frame (`chat.print`, `print` and its tasks' errors) |
| printed line length | 4096 characters | the longest local line `chat.print` shows, its line breaks kept; the rest is cut |
| printed lines kept | 200 lines | the lines of what a plugin printed (and its errors) the host keeps |
| log lines | 1000 lines and 256 KiB a minute | the most one plugin adds to the client's log; one line then says how many were left out |
| log line length | 16 KiB | the most one line of a plugin's takes in the client's log; the rest is cut |
| commands | 64 | the most commands one plugin may have at once |
| command help | 1024 characters | the most of one command's help the host keeps; the rest is cut |
| data file | 4 MiB | the most one file saved in the data folder may hold |
| data files | 1000 | the most files a data folder may hold |
| data folder | 256 MiB | the most a data folder's files may take together, the player's own files in it counted |
| timer period | 50 ms | the shortest period of a repeating timer |
| store | 16 MiB | the most one store scope may hold, as JSON |
| patterns | 256 | regular expressions one plugin keeps compiled; the oldest is dropped past it |
| pattern size | 1 MiB | the compiled size of one regular expression (`text.match`, a loot profile's pattern); a larger one does not compile, and a loot profile holding one does not load |
| patterns held | 16 MiB | the compiled size of the patterns one plugin keeps, the oldest dropped past it, and of one loot profile's patterns together (each counted once), past which the profile does not load |

## Actions

| limit | value | what it bounds |
|---|---|---|
| activation | 30 s | how long a player's gesture makes the plugin's actions interactive |
| queue wait | 30 s | the longest an action waits for its turn before it fails as `busy` |
| queued | 256 | the most actions one plugin may have queued |
| appraisals | 5 a second | the most appraisals one plugin may ask for |
| file requests | 1 | the file requests one plugin may have waiting for the player |
| after a refusal | 30 s | how long a plugin's next file request waits after the player refuses one, doubling with each refusal |
| refusals | 5 | the refusals in a session after which a plugin is asked for no more files until it is reloaded |

## Sight and routes

| limit | value | what it bounds |
|---|---|---|
| lines of sight | 128 a frame | the most lines of sight one plugin may test, `nav.sight` and `nav.sights` together; past them a target answers busy |
| targets | 64 | the most targets one `nav.sights` call may look at |
| near | 50 m | the farthest from its target `nav.path`'s `near` may ask a route to end |
| straight walk | 48 m, 4 lines of sight | the longest straight walk `nav.walkable` looks along, and what one costs of the frame's lines of sight |
| place to stand | 2 m, at most 10 m | how far from a place `nav.stand` looks for one to stand, unless asked otherwise, and at most |
| ray | 0.05 m to 0.5 m | the radius of the sphere `nav.ray` sweeps |
| shot | 100 m, 200 m/s | the farthest a shot `nav.shot` looks along the ground, and its fastest launch |
| shot's parts | about 2.5 m, 6 to 24 | the parts a shot's flight is swept in, each a line of sight of the frame's budget |
| rooms | 1 | the `nav.rooms` a plugin may wait on at once |
| known places | 100 a page, at most 250 | the entries `nav.known_places` and `nav.known_portals` answer an ask that narrows nothing, unless its `limit` says, and the most any ask of them answers |

## UI and markers

| limit | value | what it bounds |
|---|---|---|
| nodes | 2000 | the most nodes one window may hold |
| depth | 16 | the deepest a window's tree may be |
| list rows | 10000 | the most rows one list may hold |
| text | 4096 characters | the most one text may hold: a property, an entry of a list, a cell, a drawing's words |
| window text | 64 KiB | the most text one window may hold, all its nodes' together |
| canvas commands | 1000 | the most draw commands one canvas may hold |
| picture | 1024 by 1024 pixels | the largest picture kept, from the package or fetched |
| pictures | 32 MiB | the most one plugin's pictures may take, decoded |
| markers | 256 | the most markers one plugin may keep |
| map points | 4096 | the most points one map marker or path may hold, listed or packed |

## Movement and the session

| limit | value | what it bounds |
|---|---|---|
| turn | 15° | how far off the target's bearing a move to may be and still turn as it runs; beyond it, it stops and turns in place |
| turn again | 2 s | how long a turn is given to finish before it is asked for again (at once, when it stands still short of its heading) |
| player first | 3 s | after the player moves the character, how long a movement no gesture asked for is refused (`player_moving`) |
| stuck | 6 s | without coming half a metre closer, a move fails as `stuck` |
| slowest pace | 2 m/s | a move slower than this fails as `timeout` |
| lost | 3 s | a followed object out of sight this long fails the follow as `lost` |
| line of sight | 250 m | the longest line `nav.sight` looks along; a longer one answers nil |
| plans waiting | 16 | plans and walking routes (`nav.plan`, `nav.path`) one plugin may wait on at once |
| face | 5 s | how long a face may take |
| entry | 60 s | how long entering the world may take |
| log-off | 30 s | how long a log-off may take |

## Other clients and the network

| limit | value | what it bounds |
|---|---|---|
| peer message | 64 KiB | the most one message's data may take, as JSON |
| peer sends | 20 a second | the most messages one plugin may send |
| quiet peer | 60 s | how long another client may be silent before it no longer counts against a world's `peers_local` |
| requests | 4 | the most HTTPS requests one plugin may have outstanding |
| answer | 8 MiB | the most bytes an HTTPS answer's body may hold |
