# Map places

The map window's places: right for each world's era, with more kinds for administrators, and
supplied by the world's own server where it can.

## Where they come from

- **Built in.** `pyreal/client/crates/horizon/pieces/` holds one list per era:
  `map-places-launch.tsv`, `map-places-infiltration.tsv` and `map-places-eor.tsv`, written by
  Empyrean's `--write-places` from the three local worlds (their `place` lines left out). A world
  of unknown era takes End of Retail's. Their `town` marks are the places the era's own in-game
  map drew as towns or settlements: 26
  at launch, 47 in February 2005 and 50 at the end of retail, at the wiki's spots. Each era's map is
  the picture `0x0600127D` in that era's `portal.dat`. Their `landmark` marks are exactly what
  those maps marked only with a dot or a cross, named, plus the islands the map names on
  rollover: 62 at launch, 62 in February 2005 and 74 at the end of retail. The end of retail's
  follow the wiki's key to that map (`Points of Interest Map`); the older maps' marks were matched
  to places by spot. Three marks are left out, unnamed: 39.2S 46.6E (1999), and 41.7S 81.6E
  (1999 and 2005). A regenerated list keeps them, since the generator names towns from portals
  and shops. Tests in `map.rs` pin all three lists.
- **From the world.** Pyreal reads the world's status document, at its status address (the
  `world-status` switch the front door passes, or `status_url` in `worlds.json`) or, for a world on
  this machine, at its game port plus 100. The status names the documents the server publishes:
  `"places"` and `"portals"`, each a path on the same address, or `null`. Pyreal asks for the places
  as version 2 (`/places?version=2`), and for the portal table when `--nav-published` names none.
  A document answering `503` is asked again, up to ten times three seconds apart
  (`pyreal_client_runtime::published`). They are read once per session, when the session begins,
  and are not cached on disk. The built-in list for the era shows until the world's own arrives,
  and stays when it never does.

## The document

Both are Empyrean's place store (`pyreal_navigation::PlaceStore`), tab-separated:

```
dereth-places-store	2
world	<world name>
place	<kind>	published	<wcid>	<name>	<at>	0	0	-	<to or ->
mark	<kind>	<name>	<at>	<detail or ->[	<to>]
sending	published	<spell>	<name>	<to>
```

- `place` lines are what the world puts down: its lifestones, portals, vendors and people that
  cannot be attacked, each where it stands, dungeons included. Version 1 has only these.
- `mark` lines are the world's map, as its server works it out: towns, landmarks, houses, dungeon
  entrances with what each dungeon holds, portals, drops, meeting halls, apartments, vendors,
  people, collectors, bindstones, spawn areas and camps. Version 2 adds them. A mark stands where
  the thing does, in its room and at its height, and a drop where its portal sends; a portal's
  mark also says where the portal sends (`to`). A server from before that wrote every mark out of
  doors at height 0, and wrote no `to`.
- `sending` lines, in either version, are the spells that send whoever they are cast on to one
  place, a recall gem's among them. The map does not draw them: a journey takes a recall spell or
  gem the character has never used to where they say (`Travel::set_published_places`).
- A position is `0xCELL x y z`, and in a mark its rotation (`w x y z`) follows when it is not
  the identity. A detail is sentences joined by an escaped line feed. A line of a
  kind Pyreal does not know is passed over, and so are fields past those it knows.

How the map uses it (`drawn_places` in `pyreal/client/crates/horizon/src/ui/panels/map.rs`):

- With marks, the marks, and the era's built-in towns: a world's town within 2 of a built-in town
  takes the built-in name, and a built-in town the world has no town near is added. The world's
  other towns and marks stay as they are.
- With places only, the world's lifestones, vendors, people and portals take the place of the
  built-in ones. What stands in a dungeon is left out (a room in a landblock with nothing
  outdoors). A portal into a dungeon in another landblock is that dungeon's entrance, and a portal
  across the land marks where it leads. A built-in place of a matching kind at the same spot gives
  its kind (a collector, a meeting hall) and its detail. Every other kind comes from the built-in
  list.
- With neither, the built-in list.

## Who sees what

Players see towns, and houses as they zoom in (`PlaceKind::players_see`), and from the start the
landmarks the era's own map drew (`Place::on_era_map`). With a world's own marks, the era's
built-in landmarks are drawn too, and a world's landmark within 1.0 of one gives way to it; the
world's other landmarks are found like any other place.

Every other place joins a player's map once they come across it (`pyreal_horizon::ui::discovery`):
within the outdoor radar's 75 metres of it, or for a spawn area on entering its landblock; not in
a dungeon or a portal's swirl. Finding a landmark, dungeon, portal, life stone or bind stone is
told in chat. The finds are kept per character and world in the settings folder,
`horizon-places-found-<address>_<name>.txt` (a line a find: kind, place, name), and explore mode
keeps one per era. A character with Share Discovered Places ticked (Character page; a `share=1`
line in its file) also writes its finds into the world's pool,
`horizon-places-found-shared-<address>.txt`, and sees the pool's, whatever the account. A kept
find matches a place of its kind within 0.02, so a list regenerated with the same spots keeps
them.

A character with the administrator flag sees every place, and picks which kinds with the Places
button. It still keeps finds, and is told of none.
