//! An art pack's manifest: which retail objects the pack has models for, the files of each
//! model's levels of detail and the distances they are drawn to, and who made each model, with
//! what, under which license.
//!
//! A pack is a folder: `manifest.toml` at its top, beside the glTF 2.0 models it names. Every
//! file is named by a path relative to the folder, with `/` between its parts and nothing that
//! climbs out of the folder, so the manifest says nothing about where the folder is. That is what
//! lets a pack be packed into one data file: each file the manifest names becomes a record keyed
//! by its path, and the manifest itself one more, read through the same paths.
//!
//! ```toml
//! [pack]
//! name = "Remastered"
//! format = 1
//!
//! [[model]]
//! id = "0x02000258"          # a setup (0x02...) or a graphics object (0x01...)
//! foliage = true             # its cut-out materials are growth: two-sided, lit through
//! wind = 1.0                 # how much the wind moves it, 0 to 2; 1 for growth, otherwise 0
//! trunk = true               # growth (a tree, a giant mushroom, a cactus): the player meets its drawn trunk
//! far = false                # no picture for far land: low growth, drawn near the player alone
//! fingerprint = "model 0123456789abcdef"  # the retail object it was made for (see below)
//! draws_on = "matching"      # matching, any or none: which records it is drawn on
//! author = "..."
//! tool = "..."
//! license = "..."
//!
//! [[model.lod]]
//! file = "tree/lod0.gltf"
//! distance = 40.0            # drawn out to this many metres from the eye
//!
//! [[model.lod]]
//! file = "tree/lod1.gltf"    # the last level is drawn at any distance unless it names one
//!
//! [[model.lod]]
//! file = "tree/far.gltf"     # pictures of the model seen from round it (see `views`)
//! views = 16
//! columns = 8
//! ```
//!
//! A level that names `shadows_only = true` is drawn into the sun's shadows alone, where they ask
//! for a coarser level than the view draws, and never into the view, which goes from the level
//! before it straight to the level after it; its distance, which it may leave out, is not read.
//! The first and the last level are always drawn into the view.
//!
//! A level that names `views` is pictures of the model, not its shape: its glTF holds an upright
//! quad across the model's axis (its first axis across, its height up), which is turned to face
//! the eye about the model's upright axis. Its base colour picture holds `views` pictures of the
//! model laid in tiles, `columns` to a row (all in one row when it names none), left to right
//! and then down; view `k` is the model seen level from 360 k / `views` degrees round its axis,
//! from its first axis toward its second, looking at the axis. Its normal picture holds, for each
//! view, the model's own normal in its colour (each part -1..1 as 0..1) and, in its alpha, how
//! far the surface stands along the view from the plane through the axis (0.5 on the plane, 0
//! and 1 half the quad's width nearer and farther).
//!
//! A model's or a body's glTF material glows in its own colour by the largest part of its
//! `emissiveFactor`, held to 1. With an `emissiveTexture` it glows only where that picture says, by
//! its brightest of red, green and blue (white fully, black not at all), past white so it blooms,
//! as a `[[material]]`'s `glow_map` does; there a material naming no factor glows fully.
//!
//! A model's or a body's glTF material may be a mirror (`extras.mirror`): `"tinted"` shows what
//! stands round it in its base colour (gold), `"plain"` colourless at its base colour's brightness
//! (silver, chrome). It is all metal and spreads no light of its own; its roughness (the factor, or
//! the green of its metallic-roughness picture) blurs what it shows, and one naming no
//! `roughnessFactor` is a perfect mirror. Readers that know no mirrors draw it as its metal.
//!
//! ```json
//! {"name": "gold", "pbrMetallicRoughness": {"baseColorFactor": [1.0, 0.78, 0.34, 1.0],
//!  "roughnessFactor": 0.05}, "extras": {"mirror": "tinted"}}
//! ```
//!
//! A model's or a body's glTF material may be a pane onto a room standing deep behind it
//! (`extras.vista`): a flat, upright, one-sided face whose picture covers it once, through which
//! the eye sees round the room's corners as it moves. It takes no triangles of its own and nothing
//! of it stands out behind the pane. Places are metres in the pane's frame: across it, up, and in
//! behind it.
//!
//! - `pane`: the left, foot, width and height of the part the material's picture covers.
//! - `picture` and `normal`: textures (as glTF's own references) its `tiles` are parts of, up to
//!   8, each a `rect` (left, top, width, height in parts of the picture) and the `size` it covers,
//!   repeated mirrored.
//! - `room`: `width`, `depth`, `floor`, `ceiling`, and the `eaves` its walls slope in from to a
//!   flat `ridge`; `walls` and `ground` name their tiles, `walls_tint` and `ground_tint` (0 to 2)
//!   colour them.
//! - `solids`, up to 24: a block `at` the middle of its foot, its `size`, its top `taper` of its
//!   foot (0 a point), `turn` degrees about, its `tile` and `tint`; `"crystal": true` makes it cut
//!   crystal glowing in its tint.
//! - `lights`, up to 4: `at`, `colour`, `soft` (square metres its falloff is softened by), `beat`
//!   (how far it swells), `air` (how much of it the dusty air shows), `shadows` and `shaft` (it
//!   falls straight down).
//! - `ambient` and `brightness`.
//!
//! It is lit by its own lights alone. The material's own `baseColorTexture` and `emissiveFactor`
//! are the room as a flat picture, which readers that know no vistas, and mirrors, draw.
//!
//! ```json
//! {"name": "hall", "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}},
//!  "emissiveFactor": [1, 1, 1], "extras": {"vista": {"pane": [-0.5, 0, 1, 2],
//!  "picture": {"index": 1}, "tiles": [{"size": [1.3, 1.3]}],
//!  "room": {"width": 3, "depth": 6, "ceiling": 3},
//!  "lights": [{"at": [0, 2.5, 3], "colour": [2, 1.8, 1.4], "shadows": true}]}}}
//! ```
//!
//! A pack may also lay the ground: a material for each retail terrain type it covers, drawn in
//! place of that type's ground picture wherever retail lays it, through retail's own blend
//! masks. A type the pack names no material for keeps retail's picture.
//!
//! ```toml
//! [[terrain]]
//! ground = [1, 9]            # the retail terrain types (0 to 31) it is drawn for, or "road"
//! base_color = "ground/grass_albedo.png"
//! normal = "ground/grass_normal.png"         # tangent space: red east, green north
//! height = "ground/grass_height.png"         # red; where layers meet, the higher one shows
//! roughness = "ground/grass_roughness.png"   # red
//! occlusion = "ground/grass_occlusion.png"   # red
//! size = 4.0                 # metres one repeat of the pictures covers
//! fingerprint = "picture 128x128 0123456789abcdef"  # the retail picture it stands in for
//! detail = "ground/grain.png"                # a fine grain over the ground close by
//! detail_size = 1.0          # metres one repeat of the detail covers; 1 unless named
//! detail_strength = 1.0      # how far the detail moves the ground's colour; 1 unless named
//! pebbles = true             # whether the presentation's pebbles lie on these grounds
//! author = "..."
//! tool = "..."
//! license = "..."
//! ```
//!
//! Only `base_color`, `size` and the credit are required. The pictures of every material are
//! square and repeat seamlessly, seen from straight above with north up.
//!
//! The detail picture is a grain multiplied over the ground near the eye at twice its value in
//! display values, so mid-gray (128) leaves the ground as it is. It fades out over the first few
//! tens of metres. `detail_strength` scales how far it moves the ground: 0 not at all, more than
//! 1 further. `pebbles = false` keeps the pebbles and stones off the grounds it names, and off the
//! road's edges for the road. The keys match Dereth's, so a pack made for either reads in both.
//!
//! A `[[steep]]` material, with the same keys but `pebbles` (refused there), is laid on the steep slopes of the
//! terrain types it names, in place of the scree and rock the presentation lays on steep ground
//! of a type with none: an obsidian cliff, a sandstone face. A type may have one of each kind.
//!
//! A pack may also draw a picture of its own in place of a retail picture, wherever a retail
//! object or room is drawn with it: buildings, statics, rooms, dungeon pieces and what the
//! server places alike. Each such material names the retail pictures (texture records, `0x05...`)
//! it stands for. The retail surface's coordinates, its flags (cut out, translucent, additive,
//! luminous) and its collision are kept, so the picture keeps the retail one's layout: a model's
//! coordinates point into it as they point into the retail picture. A model of the pack's own
//! is drawn in place of the whole object, so where the pack has one, its materials do not reach.
//!
//! ```toml
//! [[material]]
//! texture = "0x0500287C"     # the retail picture, or a list of them
//! base_color = "materials/0x0500287C_albedo.png"   # with the retail picture's alpha
//! normal = "materials/0x0500287C_normal.png"       # tangent space: red along the picture's
//!                                                  # width, green up it
//! roughness = "materials/0x0500287C_roughness.png" # red
//! occlusion = "materials/0x0500287C_occlusion.png" # red
//! height = "materials/0x0500287C_height.png"       # red; white is the surface, black its deepest
//! normal_scale = 1.0         # how strongly the normal picture bends the normal
//! keep_retail_picture = true # draw the player's own retail picture, not base_color
//! damp = 0.8                 # 0 to 1: how wet it looks in a room, darker and catching the light
//! damp_map = "materials/0x0500287C_damp.png"       # red: white as wet as damp says, black dry
//! damp_floors = true         # wet on floors too, not only on walls
//! slime = true               # a film lies on it in a room where it is damp, in pools and runs
//! ice = true                 # glacier ice: deep blue, opaque, with light bent through it
//! rounds = true              # a wall whose outside corners Natural Edges rounds, with a height
//! void_depth = 0.3           # metres below the surface its picture's near layer lies; its far
//!                            # layers lie at no distance at all, as the sky does
//! void_drift = 0.01          # repeats a second the void's layers drift, each its own way
//! void_tile = 3.0            # metres one repeat of the void's picture covers; 3 unless named
//! void_rect = [0, 0, 1, 0.9] # the part of the picture that opens onto the void, in parts of it
//!                            # (left, top, width, height); the rest stays on the surface
//! sheen = 0.6                # 0 to 1: how strongly it shines as silk or satin does, in soft bands
//!                            # along the picture's height that sweep across its folds
//! grit = "grit/stone.png"    # a small picture of fine surface many materials share: its bend
//!                            # in red and green, its speckle in blue, its roughness in alpha
//! grit_repeat = [4, 3]       # how often the grit repeats across one repeat of the retail
//!                            # picture, along its width and up it; [1, 1] unless named
//! metal = true               # a metal: its colour is what it mirrors
//! brighten = 4.5             # how many times brighter than its picture its colour is drawn
//! metal_map = "materials/0x05002620_metal.png"     # red: white metal, black not; a metal
//!                            # (brightened) only where it says, without `metal`
//! gloss = 0.8                # 0 to 1: how smooth it is where no roughness picture says
//! mirror = "tinted"          # a mirror of what stands round it: "tinted" in its own colour (gold),
//!                            # "plain" colourless (silver, chrome); a metal, `brighten` as for
//!                            # `metal`; its roughness (picture or `gloss`) blurs what it shows,
//!                            # and with neither it is a perfect mirror
//! clear = 0.5                # 0 to 1: clear as ice or a gem in its picture's own colour, this
//!                            # much of the world behind it seen through it, bent
//! refraction = 1.31          # how strongly a clear material bends light (its index, 1 to 3)
//! clear_map = "materials/0x050026DB_clear.png"     # red: white as clear as `clear` says, black
//!                            # not clear (a bottle's cork, a flask's band); green: of what is not
//!                            # clear, white a metal (a foil, a gold band); with `clear`
//! glow_map = "materials/0x05002355_glow.png"      # red: how brightly each texel glows in its
//!                            # own colour, white fully and black not at all, past white so it
//!                            # blooms by day and night (runes, embers); the rest stays lit as it
//!                            # is; `glow` beside it scales a full texel (1 unnamed, at most 4)
//! wet = 0.8                  # 0 to 1: a film of water lies on it, darker and as smooth as a puddle
//! palettes = ["0x04000BA1"]  # drawn only where the picture is drawn in one of these palettes:
//!                            # one picture several creatures wear, told apart by palette
//! laid_palettes = ["0x04000BEF"] # drawn where an object's look lays one of these over the
//!                            # picture (a creature's palette template), not where the picture
//!                            # shows it as its own; before the picture's other materials there
//!                            # (a base_color with either key is painted in those palettes' colours,
//!                            # and is drawn on the dyed picture; one without leaves the dye's)
//! author = "..."
//! tool = "..."
//! license = "..."
//! ```
//!
//! Only `texture`, `base_color` and the credit are required. A material that names
//! `keep_retail_picture = true` keeps drawing the retail picture, in whichever form the player's
//! files hold it, and adds only what its other pictures say of the surface: its relief, its grit
//! and how damp it is. Its `base_color` is then a flat colour for a reader that draws no relief,
//! and is neither read nor drawn here. The keys after `occlusion` are all optional, and a reader
//! of this format that does not know them draws the material without them.
//!
//! A surface with no picture, drawn in one solid colour, takes a `[[solid]]` material: the same
//! keys as a material's but for `texture` and `keep_retail_picture`, laid along the world's three
//! axes, as the surface has no picture coordinates, and grown with the object's scale. Its `base_color` is a grain that multiplies
//! the surface's own colour, so the colour stays the player's. A reader that does not know
//! `[[solid]]` draws those surfaces as they are.
//!
//! ```toml
//! [[solid]]
//! surface = ["0x080006F7", "0x08000203"] # the untextured surfaces, one or a list
//! colour = "0xFF320000"      # their solid colour (ARGB): laid only on a surface of this colour
//! size = 0.5                 # metres one repeat covers on the object at its own size (scale 1)
//! base_color = "materials/solid/stone_colour.png"  # grey, multiplying the surface's colour
//! normal = "materials/solid/stone_normal.png"
//! roughness = "materials/solid/stone_roughness.png"
//! occlusion = "materials/solid/stone_occlusion.png"
//! author = "..."
//! tool = "..."
//! license = "..."
//! ```
//!
//! A pack may also plant ground cover: plants retail never places, scattered over the terrain
//! types each kind grows on. They are pictures alone: nothing collides with them. A kind's levels
//! are a model's, and its last names how far from the eye the plant is drawn at all.
//!
//! ```toml
//! [[ground_cover]]
//! ground = [1, 9]            # the retail terrain types (0 to 31) it grows on
//! density = 0.5              # plants a square metre
//! scale = [0.8, 1.3]         # the smallest and the largest it is scaled by; 1 unless named
//! steepest = 40.0            # the steepest slope it grows on, degrees; 40 unless named
//! foliage = true             # as a model's; true unless named
//! author = "..."
//! tool = "..."
//! license = "..."
//!
//! [[ground_cover.lod]]
//! file = "grass/lod0.gltf"
//! distance = 30.0
//!
//! [[ground_cover.lod]]
//! file = "grass/lod1.gltf"
//! distance = 70.0
//! ```
//!
//! A `[[cover]]` table, as Dereth's packs write it, is read as a `[[ground_cover]]` one with
//! Dereth's meaning: its `density` in plants per 100 square metres, its `max_slope` (0.6 unless
//! named, 0 for level ground alone) in metres of rise a metre across, `scale` a pair alone, and
//! `foliage` off unless named. It names no `id`. Its `category`, `fingerprint` and `draws_on` are
//! read past: a cover names terrain types, not a retail record.
//!
//! A pack may also give a retail object a light of its own, in place of whatever light and
//! sprites of light retail gives it. It shines day and night, lights what is around it, casts
//! shadows as soft as it is large, and the air about it glows, so it holds its own by day as it
//! does at night. An object's light stands where retail's light or sprite of light stood.
//!
//! ```toml
//! [[light]]
//! object = "0x0200069D"      # the retail object: a setup (0x02...) or a graphics object (0x01...)
//! where = "outdoors"         # where it is placed: outdoors, indoors or both; both unless named
//! offset = [0.0, 0.0, 0.0]   # metres from where retail's light stood, east, north and up
//! kelvin = 1900              # its colour temperature: 1500 is a deep flame, 6500 daylight
//! colour = [1.0, 0.1, 0.1]   # or its own colour, linear red, green and blue from 0 to 1, in
//!                            # place of its temperature's (readers before 0.4.1 take the kelvin)
//! brightness = 800           # lumens: a candle is about 12, a torch about 800
//! size = 0.3                 # metres across the light: how soft its shadows are
//! reach = 12.0               # metres its light reaches
//! shadows = true             # whether it casts shadows; true unless named
//! flicker = "flame"          # flame, embers or steady; steady unless named
//! haze = 0.6                 # how brightly the air about it glows, 0 to 4; 0 for none
//! presence = 1.0             # 0 to 1: how much of its glow it keeps against the daylight
//! gather = 6.0               # metres: the object's lights this near each other are one light,
//!                            # at their middle and as large as they stand apart; 0 unless named
//! author = "..."
//! tool = "..."
//! license = "..."
//! ```
//!
//! Only `object`, `kelvin`, `brightness`, `reach` and the credit are required. An object has one
//! `[[light]]` in each place. Several lights for one object, each written as `[[light]]` is (a
//! tree's coloured bulbs), go under `[variant]` as `[[variant.light]]`: Pyreal 0.4.1 on draws them
//! in place of the object's `[[light]]`, and readers before it draw the `[[light]]` alone.
//!
//! A pack may let the wind move a retail object it draws no model for (`[[sway]]`): retail's own
//! parts sway as a pack model's growth does, outdoors alone. A `[[model]]` drawn for the object
//! sways by its own `wind` instead.
//!
//! ```toml
//! [[sway]]
//! object = "0x02000A37"      # the retail object: a setup (0x02...) or a graphics object (0x01...)
//! wind = 1.0                 # how much the wind moves it, above 0 to 2, as a model's `wind`
//! ```
//!
//! A pack may draw one of retail's moons again as a ball of its own. Its pictures cover the whole
//! ball, longitude by latitude: longitude 0, the face turned to Dereth, at the middle of the
//! picture's width, north at its top. The sky lights it from the sun as in open space, and its
//! lights picture burns where its night falls.
//!
//! ```toml
//! [[moon]]
//! object = "0x01001F6A"      # the retail moon's graphics object
//! surface = "sky/albarel_surface.png"  # its colour, and its height in alpha
//! lights = "sky/albarel_lights.png"    # what burns on its night side; none unless named
//! clouds = "sky/albarel_clouds.png"    # a layer of cloud over the ground, its cover in alpha;
//!                                      # none unless named
//! author = "..."
//! tool = "..."
//! license = "..."
//! ```
//!
//! A pack may carry a place's waterfalls modelled ahead of time: where the water of each fall
//! goes, worked out on retail's land. Where one stands (and the land is the land it was made on)
//! it is drawn in place of retail's waterfall effects there, and the ground under it is drawn
//! as retail has it. The file names the landblocks it stands for.
//!
//! ```toml
//! [[fall]]
//! file = "falls/ithaenc.fall"  # the modelled falls, as `engine-view --bake-falls` writes them
//! author = "..."
//! tool = "..."
//! license = "..."
//! ```
//!
//! **A pack may draw a body in place of a setup's parts** (`[[skin]]`): one skinned glTF 2.0
//! mesh, drawn for every object built on the setup, standing where the object stands. Joints
//! named `part_00`, `part_01` ... (or carrying `extras.part`) name the setup's parts it is drawn
//! in place of, by their place in the setup: those draw nothing, and any other part draws as it
//! is. Every other joint is a bone of the body's own skeleton. The object's collision, selection
//! and everything the server sees are its parts'.
//!
//! ```toml
//! [[skin]]
//! setup = "0x02000001"       # the setup whose objects it is drawn for
//! file = "human/body.gltf"
//! palettes = ["0x04001A2B"]  # drawn for objects whose look lays one of these; any unless named
//! clips = { idle = "Idle", walk = "Walk", run = "Run", melee_med = "Swing", die = "Death" }
//! author = "..."
//! tool = "..."
//! license = "..."
//! ```
//!
//! A `[[skin]]` may name the fingerprint of the setup record it was made for (`fingerprint`,
//! `draws_on`), as a `[[model]]` does, and is then drawn only on a world whose record of the
//! setup matches; one that names none is drawn on every world. A setup may have several bodies:
//! of those drawn on the world, the ones naming a fingerprint come first, and among them the
//! first whose `palettes` the object's look lays, else one that names none. A body's `clips` name a glTF animation for each motion slot it
//! fills ([`CLIP_SLOTS`]), the same slots for every creature. A slot the body leaves empty plays
//! another's (a run the walk, a side step the walk, a stance's idle the peace idle, an attack the
//! medium one, a sleep the dead pose). With no clip for what the object does, the joints that
//! name parts follow the parts as the game animates them. A turn or a side step is to the right,
//! and one to the left plays it backwards. A clip may carry `extras.stride`, the metres one round
//! of a walk, run or side step carries the body, so its feet hold, and `extras.hit`, the seconds
//! from an attack's start to its blow, which lands when the object's own attack does. A key
//! `"0x03000044"` names a clip for that retail animation, as older packs did.
//!
//! A body's glTF material may draw its primitive with the setup's own retail surface
//! (`extras.retail_surface`, its place on the part `extras.retail_part`, else part 0), so the body
//! keeps the object's colour or picture, made of what the material's extras say (`clear`,
//! `refraction`, `gloss`, `glow`, and `solid` for a part drawn opaque behind a clear one). Such a
//! body goes under `[variant]` (`[[variant.skin]]`), read after the `[[skin]]` tables: readers
//! that draw no retail surfaces on bodies don't read it and draw the setup's own parts.
//!
//! A body may be drawn only for some weenies' objects (`weenies`, class ids), ahead of the
//! setup's other bodies, and may be soft (`jiggle`, [`Jiggle`]): it wobbles and settles as its
//! object steps, turns, leaps and lands. The main `[[skin]]` tables hold at most one body naming
//! no palettes for a setup, as readers that know no variants (Dereth) require: a body for some
//! weenies, or for another era's record, goes under `[variant]`.
//!
//! ```toml
//! [[variant.skin]]
//! setup = "0x02000C77"
//! weenies = [80084]
//! file = "knath/jelly.gltf"
//! jiggle = { stiffness = 350, damping = 6, lean = 0.25, twist = 0.6 }
//! ```
//!
//! A creature may keep its own parts and be drawn made of something else (`[[variant.matter]]`):
//! its setup, the weenies it is for (`weenies`, none for every object on the setup), and what its
//! surfaces are made of, in a body material's words (`clear`, `refraction`, `gloss`, `glow`,
//! `sparkle`, `sugar`), and a `colour` (`"#RRGGBB"`) it is drawn in instead of its pictures. Its own
//! translucency is what the matter stands for, so it is drawn whole.
//!
//! ```toml
//! [[variant.matter]]
//! setup = "0x02000925"
//! weenies = [80082]
//! clear = 0.5
//! gloss = 0.85
//! colour = "#c81020"
//! ```
//!
//! A pack may keep some objects as they are (`[keep]`), whatever bodies it has for their setups:
//! the weenies it lists by class id, and with `launchers = true` any object that has held a bow,
//! crossbow, sling or atlatl.
//!
//! ```toml
//! [keep]
//! weenies = [7, 237, 19196]
//! launchers = true
//! ```
//!
//! **Ambiences.** A `[[variant.ambience]]` gives a stretch of land a look of its own: its sky,
//! clouds, fog and light, a mist on the ground, a grade over the picture, and the colour its
//! lamps and candles glow. It holds on whole landblocks, or, naming setups (`around`), within
//! `reach` metres of each place its landblocks put one, or of the one polygon through the
//! outermost of them (`outline`, the longest side it keeps, metres); it fades in over the `edge`
//! metres past that, so walking in darkens the land gradually. It may stand in for retail emitters (`replaces`), which are then not drawn while the
//! pack is. Every part is optional; a colour is `"#RRGGBB"`, and mid grey (`"#808080"`) keeps the
//! brightness of what it tints. Its clouds stand in for the weather's, rain or shine: one low sheet
//! of their colour, as dark as `cover`, its sky's horizon colour in its hollows, turning about the
//! middle of its land (the Graveyard's about the glow under its citadel).
//!
//! ```toml
//! [[variant.ambience]]
//! name = "The Graveyard"
//! blocks = ["0x482E", "0x482F"]
//! around = ["0x020016AD", "0x020016AE"]
//! reach = 30
//! outline = 60
//! edge = 40
//! replaces = ["0x32000923"]
//! sky = { zenith = "#0a0708", horizon = "#3a0c0a", swirl = 0.5 }
//! clouds = { cover = 0.85, colour = "#2a1414" }
//! fog = { colour = "#2a0c0a", reach = 260 }
//! light = { dim = 0.5, colour = "#ffb8a8" }
//! mist = { density = 0.04, height = 5, colour = "#5a1a16" }
//! grade = { saturation = 0.6, colour = "#ffd8d0", stops = -0.3 }
//! glow = { colour = "#ff9a50", strength = 0.8 }
//! ```
//!
//! An ambience may light the rooms on its land by their own lamps (`rooms`), wherever the eye
//! stands in it, sealed rooms included: their flat light (`ambient`, in retail's scale; 0.52
//! elsewhere), the share of their lamps' light kept between the lamps (`between`; 1 elsewhere),
//! how far a lamp lights at its whole before it dims (`core`, metres; no limit elsewhere), how
//! much deeper their flames flicker (`flicker`; 1 elsewhere), how far their light sways
//! (`sway`, metres; none elsewhere) and how much their steady lamps flicker, a share of a
//! flame's (`lamps`, 0 to 1; none elsewhere and by default). A part left out takes the lamp-lit
//! value below.
//!
//! ```toml
//! rooms = { ambient = 0.25, between = 0.4, core = 1.5, flicker = 2.5, sway = 0.03, lamps = 0 }
//! ```
//!
//! Readers that predate ambiences don't read `[variant]` and draw the land as the region does.
//!
//! **Rooms remade.** A `[[variant.cell]]` draws a model of its own in one dungeon or building cell
//! in place of the cell's polygons that show the pictures it names (`hide`), such as a vault
//! where the room's flat ceiling was. It is drawn only while the cell is built from the
//! environment and cell shape it names (`environment`, `shape`) and holds one of those pictures,
//! so another era's cell of the same id is drawn as its files hold it. With `hide = []` the model
//! is added to the room, hiding nothing, wherever the environment and shape match. The model is
//! for the eye alone: the cell's own walls still stop the player, and its lamps light the model
//! wherever it rises above them. Its levels are a `[[model]]`'s, in the cell's own frame. Its
//! `statics` are retail objects the room holds besides its own, placed as its statics are (a
//! torch with its flame and light), each at a place in the cell's frame and a turn in degrees.
//!
//! ```toml
//! [[variant.cell]]
//! cell = "0x00070143"
//! environment = "0x0D0000CA"
//! shape = 0
//! hide = ["0x05002EAC"]
//! statics = [{ id = "0x020001E5", at = [2.0, -1.42, 1.5], turn = 180 }]
//! author = "..."
//! tool = "..."
//! license = "CC0-1.0"
//! [[variant.cell.lod]]
//! file = "cells/0007/0143.gltf"
//! ```
//!
//! Readers that predate it don't read `[variant]` and draw the cell as its files hold it.
//!
//! **Which era's record an entry is for.** A `[[model]]` or `[[material]]` may name the
//! fingerprint of the retail record it was made from ([`crate::fingerprint`]); a material for
//! several pictures names a list, one for each. The client draws an entry only on a record whose
//! fingerprint matches, so one id may have an entry for each era's record of it, and a record no
//! entry matches draws as the world's files hold it. An entry with no fingerprint is drawn on any
//! record. `draws_on = "any"` draws an entry on any record whatever its fingerprint, and
//! `draws_on = "none"` on none. Where several entries are for one id, the first that is drawn on
//! the record draws it, so one that names no fingerprint may follow those that do, for every other
//! record, and none may follow it or another of the same fingerprint. A `[[terrain]]` or
//! `[[steep]]` material's fingerprint is that of the picture the world's region lays its ground
//! with, and the same rules hold for each ground it names.
//!
//! **Variants.** A `[[model]]` or `[[material]]` for an id another entry of its kind already has
//! goes under `[variant]`, as `[[variant.model]]` (with its `[[variant.model.lod]]`) or
//! `[[variant.material]]`, so a reader that knows no fingerprints (the Dereth client) finds each
//! id once. The variants are read after the main entries of their kind, as if listed after them,
//! by the same rules. A pack with no `[variant]` lists every entry in the main tables.
//!
//! **Looks.** A `[[variant.look]]` (with its `[[variant.look.lod]]`), written as a `[[model]]` is,
//! is another look for the objects an entry of its id and fingerprint draws. Each object is drawn
//! as one of the looks, the same one every time: a server's object by its id, a static by where it
//! stands. A reader that knows no looks (Dereth, and Pyreal before them) draws the entry.
//!
//! **Dated stand-ins.** A `[[variant.dated]]` (with its `[[variant.dated.lod]]`), written as a
//! `[[model]]` is, stands in for the one object of its id placed in landblock `block` within
//! `within` metres (2 unless named) of `at` (block metres east and north), on the days from `from`
//! to `until`, both drawn, by the computer's own clock (the span running over the new year where
//! `until` comes first). A day is `"MM-DD"`, or a month's nth weekday and days after it:
//! `"11-thu-4+1"`, the day after the fourth Thursday of November (`mon` to `sun`, 1 to 5, `+` or
//! `-` days, which may cross into the next or last month); on other days, and everywhere else, the object is drawn
//! as it would be. It needs no other entry of its id. A reader that knows none (Dereth, and Pyreal
//! before them) draws the object as usual all year.
//!
//! ```toml
//! [[variant.dated]]
//! id = "0x020012FB"
//! block = "0x72D2"
//! at = [76.32, 188.14]
//! from = "11-thu-4+1"       # the day after Thanksgiving
//! until = "12-30"
//!
//! [[variant.dated.light]]    # its own lights, as [[light]] is written, for that object alone
//! offset = [0.0, 0.0, 12.0]
//! kelvin = 2400
//! brightness = 3000
//! reach = 30.0
//! ```
//!
//! **Bare-land looks.** A `[[variant.bare]]` (with its `[[variant.bare.lod]]`), written as a
//! `[[model]]` is, is drawn in place of its id's entry for a static or a scenery object standing
//! on land that is neither snow nor ice (a snowy tree's look away from the snow). A reader that
//! knows none (Dereth, and Pyreal before them) draws the entry everywhere.
//!
//! **Local stand-ins.** A `[[variant.local]]` (with its `[[variant.local.lod]]`), written as a
//! `[[model]]` is, is drawn in place of its id's entry, or the files' own object, for a static
//! (a cell's, a landblock's or its scenery) placed in one of its `blocks`, as `0xXXYY`; elsewhere
//! the object is drawn as it would be. It needs no other entry of its id. A reader that knows none
//! (Dereth, and Pyreal before them) draws the object as usual everywhere.
//!
//! ```toml
//! [[variant.local]]
//! id = "0x02000183"
//! blocks = ["0x0007"]       # the Town Network's bookcases alone
//! ```
//!
//! **Local materials.** A `[[variant.local_material]]`, written as a `[[material]]` is, is drawn
//! on its pictures in the rooms (dungeon and building cells) of its `blocks`, as `0xXXYY`, in
//! place of their `[[material]]`; elsewhere, and on objects, the pictures are drawn as they would
//! be. It names no palettes, and may share a picture with a `[[material]]`, but not with another
//! local material for one of its landblocks. A reader that knows none (Dereth, and Pyreal before
//! them) draws the pictures as usual everywhere.
//!
//! ```toml
//! [[variant.local_material]]
//! texture = "0x050026F9"
//! blocks = ["0x8A02"]       # the Facility Hub's walls alone
//! base_color = "local/hub_wall.png"
//! ```
//!
//! **Least scale.** A `[[model]]` or look may name `least_scale`: a server's object it draws is
//! drawn at that scale where the server gives it a smaller one (a treasure pile the server sets
//! at 0.4, drawn at 0.8). Its own levels, distances and shape stay as they are.
//!
//! **Which entry draws an object.** Only entries drawn on the world's record of the id count
//! (their `fingerprint` and `draws_on`, above), each kind in the order it is read, main tables
//! first:
//!
//! 1. a static or scenery object's dated stand-in for its place and the day, the first;
//! 2. else a static's local stand-in for its landblock, the first;
//! 3. else, for one standing on land that is neither snow nor ice, its bare-land look, the first;
//! 4. else the id's first `[[model]]` or `[[variant.model]]`, or one of its looks.
//!
//! A setup's body comes from its bodies for the object's weenie, and where none of those is drawn
//! on the record, from its bodies for no weenie. Of either set, those naming a fingerprint come
//! first, and of them the first whose `palettes` the object's look lays, else the first naming
//! none.
//!
//! A pack laid over another (the player's pack over the base) is read first: its model for an id
//! and record replaces the other's, and its body for a setup, record and weenies the other's for
//! the same. Its dated and local stand-ins, bare-land looks and local materials go ahead of the
//! other's, which stay.
//!
//! This module reads the manifest only. The models and their pictures are read by whatever
//! draws them.

use std::collections::{HashMap, HashSet};

use pyreal_primitives::DataId;

pub use crate::fingerprint::Fingerprint;

/// The manifest format this module reads.
pub const FORMAT: i64 = 1;

/// The manifest's file name at the top of a pack's folder.
pub const MANIFEST_FILE: &str = "manifest.toml";

/// The number the first kind of ground cover's model is known by, the kinds after it counting up:
/// it stands for no retail object, and no retail object's id reaches it.
pub const GROUND_COVER_IDS: u32 = 0xC000_0000;

/// The number the first remade cell's model is known by ([`ManifestCell::model`]), the cells after
/// it counting up: it stands for no retail object, and no retail object's id reaches it.
pub const CELL_MODEL_IDS: u32 = 0xC800_0000;

/// A pack's manifest.
#[derive(Debug, Clone, PartialEq)]
pub struct ArtPackManifest {
    /// The pack's name.
    pub name: String,
    /// Its models, in the order the manifest lists them.
    pub models: Vec<ManifestModel>,
    /// Its ground materials, in the order the manifest lists them.
    pub grounds: Vec<ManifestGround>,
    /// Its materials for retail pictures, in the order the manifest lists them.
    pub materials: Vec<ManifestMaterial>,
    /// The kinds of plant it lays over the land. Each kind's model is among [`Self::models`], after
    /// the models for retail objects, under the id the kind names.
    pub ground_cover: Vec<ManifestGroundCover>,
    /// The lights it gives retail objects, in the order the manifest lists them.
    pub lights: Vec<ManifestLight>,
    /// The retail objects the wind moves, in the order the manifest lists them.
    pub sways: Vec<ManifestSway>,
    /// The moons it draws again, in the order the manifest lists them.
    pub moons: Vec<ManifestMoon>,
    /// The waterfalls it carries modelled ahead of time, in the order the manifest lists them.
    pub falls: Vec<ManifestFall>,
    /// The bodies it draws in place of setups' parts, in the order the manifest lists them.
    pub skins: Vec<ManifestSkin>,
    /// The stretches of land it gives a look of their own, in the order the manifest lists them.
    pub ambiences: Vec<ManifestAmbience>,
    /// The creatures drawn with their own parts made of something else, in the manifest's order.
    pub matters: Vec<ManifestMatter>,
    /// The cells it draws a model of its own in, in the manifest's order. Each one's model is
    /// among [`Self::models`] under [`ManifestCell::model`].
    pub cells: Vec<ManifestCell>,
    /// The weenies (class ids) whose objects keep their own parts (`[keep]`).
    pub keep: Vec<u32>,
    /// Whether an object that has held a launcher keeps its own parts.
    pub keep_launchers: bool,
}

/// The motion slots a body's clips fill ([`ManifestSkin::clips`]): a stance's idle (peace,
/// melee, missile, magic); walking, walking backwards, running, a side step and a turn; attacks
/// high, medium and low, a special, a missile, a cast and the warning before one; a hit and a
/// heavy hit; dying, dead and asleep; a change of stance; an emote and a cheer; falling and a jump.
pub const CLIP_SLOTS: [&str; 26] = [
    "idle",
    "idle_melee",
    "idle_missile",
    "idle_magic",
    "walk",
    "walk_back",
    "run",
    "side_step",
    "turn",
    "melee_high",
    "melee_med",
    "melee_low",
    "special",
    "missile",
    "cast",
    "telegraph",
    "hit",
    "hit_heavy",
    "die",
    "dead",
    "sleep",
    "stance",
    "emote",
    "cheer",
    "fall",
    "jump",
];

/// One body a pack draws in place of a setup's parts.
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestSkin {
    /// The setup (`0x02...`) whose objects it is drawn for.
    pub setup: DataId,
    /// The glTF 2.0 file, relative to the pack's folder.
    pub file: String,
    /// The palettes (`0x04...`) an object's look must lay one of; none for the setup's others.
    pub palettes: Vec<DataId>,
    /// Each slot ([`CLIP_SLOTS`]) and the glTF animation it plays.
    pub clips: Vec<(String, String)>,
    /// Clips named by the retail animation (`0x03...`) they are played for.
    pub by_animation: Vec<(DataId, String)>,
    /// The weenies (class ids) whose objects alone it is drawn for, ahead of the setup's other
    /// bodies; none for every object built on the setup.
    pub weenies: Vec<u32>,
    /// How it gives as its object moves ([`Jiggle`]); none for a body that holds its shape.
    pub jiggle: Option<Jiggle>,
    /// The fingerprint of the setup record it was made for, where it names one.
    pub fingerprint: Option<Fingerprint>,
    /// Which records it is drawn on.
    pub draws_on: DrawsOn,
    /// Who made it, with what, and under which license.
    pub credit: Credit,
}

/// How a soft body gives as its object moves (`jiggle` on a body): a spring follows where the
/// top of the part its first part joint names would be, and how far it lags shows as a lean, a
/// squash that keeps its volume and a twist, more toward the top. Lengths are the part's own units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Jiggle {
    /// How hard the spring pulls back, per second squared.
    pub stiffness: f32,
    /// How fast it settles, per second.
    pub damping: f32,
    /// The farthest the top leans; it squashes or stretches up to six tenths of that.
    pub lean: f32,
    /// The farthest the top twists, radians.
    pub twist: f32,
}

impl Default for Jiggle {
    fn default() -> Self {
        Self {
            stiffness: 350.0,
            damping: 6.0,
            lean: 0.25,
            twist: 0.6,
        }
    }
}

/// A creature drawn with its own parts made of something else (`[[variant.matter]]`): each word
/// as on a body's material, `None` where it leaves the surface as it is.
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestMatter {
    /// The setup (`0x02...`) whose objects it is for.
    pub setup: DataId,
    /// The weenies (class ids) whose objects alone it is for; none for every object on the setup.
    pub weenies: Vec<u32>,
    /// `clear`, `refraction`, `gloss` and `glow`.
    pub clear: Option<f32>,
    pub refraction: Option<f32>,
    pub gloss: Option<f32>,
    pub glow: Option<f32>,
    /// `sparkle` and `sugar`.
    pub sparkle: Option<f32>,
    pub sugar: Option<f32>,
    /// The colour it is drawn in instead of its pictures (`colour`), linear.
    pub colour: Option<[f32; 3]>,
    /// Who made it, with what, and under which license.
    pub credit: Credit,
}

/// A place's waterfalls a pack carries modelled ahead of time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestFall {
    /// The modelled falls' file.
    pub file: String,
    /// Who made it, with what, under which license.
    pub credit: Credit,
}

/// A cell a pack draws a model of its own in (`[[variant.cell]]`), in place of the cell's polygons
/// that show some pictures.
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestCell {
    /// The cell, `0xXXYY0100` and up.
    pub cell: DataId,
    /// The environment (`0x0D...`) the cell must be built from.
    pub environment: DataId,
    /// The cell shape within it, by its place in the environment's list.
    pub shape: u16,
    /// The pictures (`0x05...`) whose polygons in the cell are not drawn; none adds the model alone.
    pub hide: Vec<DataId>,
    /// The id its model is known by among the pack's models (from [`CELL_MODEL_IDS`]).
    pub model: DataId,
    /// Retail objects the room holds besides its own, placed as its statics are (`statics`).
    pub statics: Vec<CellStatic>,
}

/// A retail object a remade cell holds besides its own statics.
#[derive(Debug, Clone, PartialEq)]
pub struct CellStatic {
    /// The setup or graphics object.
    pub id: DataId,
    /// Where it stands in the cell's frame, metres (`at`).
    pub at: [f32; 3],
    /// Its turn about the upright, radians (`turn`, degrees in the manifest).
    pub turn: f32,
}

/// A stretch of land a pack gives a look of its own (`[[variant.ambience]]`).
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestAmbience {
    /// What it is called.
    pub name: String,
    /// The landblocks it covers, as `0xXXYY`; with [`Self::around`], those it looks in.
    pub blocks: Vec<u16>,
    /// The setups it holds round where its landblocks place them; none, and it holds on the
    /// whole of them.
    pub around: Vec<DataId>,
    /// Metres round each of those it holds wholly.
    pub reach: f32,
    /// With places, the longest side, metres, of the one polygon through the outermost of them it
    /// holds inside; nought holds round each place alone.
    pub outline: f32,
    /// Metres past its shape over which it fades in.
    pub edge: f32,
    /// The retail emitters it stands in for.
    pub replaces: Vec<DataId>,
    /// Its look.
    pub look: AmbienceLook,
    /// Who made it, with what, under which license.
    pub credit: Credit,
}

/// How an ambience draws its land. Colours are linear; a part left out changes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AmbienceLook {
    /// The sky overhead and at the horizon, against mid grey, and how much it swirls (0 to 1).
    pub sky: Option<AmbienceSky>,
    /// How much of the sky the clouds cover (0 to 1), and their colour.
    pub clouds: Option<(f32, [f32; 3])>,
    /// The fog's colour and the metres it is whole at.
    pub fog: Option<([f32; 3], f32)>,
    /// How much of the sun's and sky's light it takes away (0 to 1), and the colour of what is
    /// left.
    pub light: Option<(f32, [f32; 3])>,
    /// A mist lying on the ground: its density per metre, its height in metres and its colour.
    pub mist: Option<(f32, f32, [f32; 3])>,
    /// The picture's saturation (1 as it is), its colour and its exposure in stops.
    pub grade: Option<(f32, [f32; 3], f32)>,
    /// The colour lamps and candles light with, at their own brightness, and their flames burn;
    /// and how bright they are against it (1 as they are).
    pub glow: Option<([f32; 3], f32)>,
    /// How the rooms on its land are lit; none, as everywhere else.
    pub rooms: Option<RoomLight>,
}

/// Rooms lit by their own lamps (an ambience's `rooms`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoomLight {
    /// A sealed room's flat light, in retail's scale (0.52 elsewhere).
    pub ambient: f32,
    /// The share of its lamps' light kept between them (1 elsewhere).
    pub between: f32,
    /// Metres a lamp lights at its whole, dimming past it (no limit elsewhere).
    pub core: f32,
    /// How much deeper its flames flicker (1 elsewhere).
    pub flicker: f32,
    /// Metres its flames' light and shadows sway (none elsewhere).
    pub sway: f32,
    /// How much its steady lamps flicker, a share of a flame's (none elsewhere).
    pub lamps: f32,
}

impl RoomLight {
    /// Rooms lit by their lamps, dark in the corners far from them.
    pub const LAMP_LIT: Self = Self {
        ambient: 0.25,
        between: 0.4,
        core: 1.5,
        flicker: 2.5,
        sway: 0.03,
        lamps: 0.0,
    };
}

/// An ambience's sky.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AmbienceSky {
    pub zenith: [f32; 3],
    pub horizon: [f32; 3],
    pub swirl: f32,
}

/// A retail moon a pack draws again as a ball.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestMoon {
    /// The retail moon's graphics object.
    pub object: DataId,
    /// Its colour, and its height in alpha, over the whole ball longitude by latitude.
    pub surface: String,
    /// What burns on its night side, laid as the surface is.
    pub lights: Option<String>,
    /// A layer of cloud over the ground, its cover in alpha, laid as the surface is.
    pub clouds: Option<String>,
    /// Who made it, with what, under which license.
    pub credit: Credit,
}

/// Where a pack's light is given to its object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightPlace {
    /// Where the object stands outdoors.
    Outdoors,
    /// Where it stands in a building's or a dungeon's rooms.
    Indoors,
    /// Wherever it stands.
    Both,
}

impl LightPlace {
    /// Whether an object standing outdoors (`outdoors`) or in a room is given the light.
    #[must_use]
    pub fn takes(self, outdoors: bool) -> bool {
        match self {
            Self::Outdoors => outdoors,
            Self::Indoors => !outdoors,
            Self::Both => true,
        }
    }
}

/// How a pack's light moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightFlicker {
    /// As a flame does.
    Flame,
    /// As a bed of embers breathes.
    Embers,
    /// Not at all.
    Steady,
}

/// A light a pack gives a retail object.
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestLight {
    /// The retail object.
    pub object: DataId,
    /// Where it is given.
    pub place: LightPlace,
    /// Metres from where retail's light stood: east, north and up.
    pub offset: [f32; 3],
    /// Its colour temperature, kelvin.
    pub kelvin: f32,
    /// Its own colour, linear red, green and blue (`colour`), in place of its temperature's.
    pub colour: Option<[f32; 3]>,
    /// Lumens.
    pub brightness: f32,
    /// Metres across.
    pub size: f32,
    /// Metres its light reaches.
    pub reach: f32,
    /// Whether it casts shadows.
    pub shadows: bool,
    /// How it moves.
    pub flicker: LightFlicker,
    /// How brightly the air about it glows.
    pub haze: f32,
    /// How much of its glow it keeps against the daylight.
    pub presence: f32,
    /// Metres: the object's lights this near each other are one light; 0 for none.
    pub gather: f32,
    /// One of several for its object (`[[variant.light]]`), drawn in place of its `[[light]]`.
    pub several: bool,
    /// Who made it, with what, and under which license.
    pub credit: Credit,
}

/// A retail object the wind moves, drawn with its own parts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ManifestSway {
    /// The retail object.
    pub object: DataId,
    /// How much the wind moves it, as [`ManifestModel::wind`].
    pub wind: f32,
}

/// One kind of plant a pack lays over the land.
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestGroundCover {
    /// The number its model is known by, from [`GROUND_COVER_IDS`].
    pub id: DataId,
    /// The retail terrain types it grows on, each 0 to 31.
    pub grounds: Vec<u8>,
    /// How many plants a square metre.
    pub density: f32,
    /// The smallest and the largest it is scaled by.
    pub scale: (f32, f32),
    /// The steepest slope it grows on, degrees.
    pub steepest: f32,
}

/// One material drawn in place of retail pictures: the pictures it stands for and its own.
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestMaterial {
    /// The retail pictures (texture records, `0x05...`) it is drawn in place of.
    pub textures: Vec<DataId>,
    /// The base color picture, with the retail picture's alpha.
    pub base_color: String,
    /// The tangent-space normal picture: red along the picture's width, green up it.
    pub normal: Option<String>,
    /// The roughness picture, in its red.
    pub roughness: Option<String>,
    /// The ambient occlusion picture, in its red.
    pub occlusion: Option<String>,
    /// The height picture, in its red: white is the surface, black its deepest.
    pub height: Option<String>,
    /// How strongly the normal picture bends the normal.
    pub normal_scale: f32,
    /// Whether the retail picture is drawn in place of [`Self::base_color`], which is then only
    /// a flat colour for a reader that draws no relief.
    pub keep_retail_picture: bool,
    /// How wet it looks in a room, from 0 to 1.
    pub damp: f32,
    /// A picture of where it is wet, in its red: white as wet as [`Self::damp`] says, black dry.
    pub damp_map: Option<String>,
    /// A picture of where it is a metal, in its red: white metal, black not. A material that names
    /// one is a metal ([`Matter::metal`]) only where the picture says.
    pub metal_map: Option<String>,
    /// A picture of where a clear material ([`Matter::clear`]) is clear, in its red: white as clear as
    /// it says, black not clear at all; and in its green, where what is not clear is a metal.
    pub clear_map: Option<String>,
    /// A picture of where it glows, in its red: white glows fully in its own colour, past white,
    /// and black not at all. [`Matter::glow`] beside it scales a full texel's glow.
    pub glow_map: Option<String>,
    /// Whether it is wet on floors too, not only on walls.
    pub damp_floors: bool,
    /// Whether a film of slime lies on it where it is damp.
    pub slime: bool,
    /// Whether it is glacier ice: deep blue, opaque, with light bent through it.
    pub ice: bool,
    /// Whether it is a wall whose outside corners Natural Edges rounds.
    pub rounds: bool,
    /// A void: its picture seen in layers far below the surface.
    pub void: Option<Void>,
    /// How strongly it shines as silk or satin does, from 0 to 1.
    pub sheen: f32,
    /// A small picture of fine surface many materials may share, laid over its own: its bend in
    /// red and green, its speckle in blue and its roughness in alpha, each about a half.
    pub grit: Option<String>,
    /// How many times the grit repeats across one repeat of the retail picture, along its width
    /// and up it.
    pub grit_repeat: [f32; 2],
    /// What it is made of beyond its pictures.
    pub matter: Matter,
    /// The fingerprint of the retail picture each of [`Self::textures`] was made from, where it
    /// names one.
    pub fingerprints: Vec<Option<Fingerprint>>,
    /// Which records it is drawn on.
    pub draws_on: DrawsOn,
    /// The palettes (`0x04...`) it is drawn in alone; any, where it names none.
    pub palettes: Vec<DataId>,
    /// The palettes it is drawn in where an object's look lays them over the picture, ahead of
    /// the picture's other materials: a creature that wears its picture's own palette.
    pub laid_palettes: Vec<DataId>,
    /// For a `[[solid]]` entry: the untextured surfaces it is laid on, in place of [`Self::textures`].
    pub solid: Option<Solid>,
    /// The landblocks whose rooms it is drawn in alone, as `0xXXYY`
    /// (`[[variant.local_material]]`); none for everywhere.
    pub blocks: Vec<u16>,
    /// Who made it, with what, and under which license.
    pub credit: Credit,
}

/// Where a `[[solid]]` material is laid: untextured surfaces, which have no picture to stand for.
#[derive(Debug, Clone, PartialEq)]
pub struct Solid {
    /// The surface records (`0x08...`) it is laid on.
    pub surfaces: Vec<DataId>,
    /// The solid colour (ARGB) a surface must have for it to be laid there: what tells one era's
    /// surface from another's under the same id.
    pub colour: u32,
    /// How many metres one repeat of its pictures covers on the object at its own size, laid along
    /// the world's three axes.
    pub size: f32,
}

/// A material that opens onto a void: its picture seen in layers below a smooth surface, shifting
/// as the eye moves and drifting slowly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Void {
    /// How far below the surface its near layer lies, metres (`void_depth`); its far layers lie at
    /// no distance at all.
    pub depth: f32,
    /// How many repeats a second its layers drift, each its own way (`void_drift`).
    pub drift: f32,
    /// How many metres one repeat of its picture covers, laid along the world's axes (`void_tile`).
    pub tile: f32,
    /// The part of the picture that opens onto it, in parts of the picture: left, top, width,
    /// height (`void_rect`); the rest stays on the surface.
    pub rect: [f32; 4],
}

/// What a material is made of beyond its pictures: a metal, how smooth, or clear as ice or a gem.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Matter {
    /// A metal, its picture brightened this many times to its colour.
    pub metal: Option<f32>,
    /// How smooth it is where no roughness picture says, 0 to 1.
    pub gloss: Option<f32>,
    /// Clear in its picture's own colour, this share of the world behind seen through it.
    pub clear: Option<f32>,
    /// How strongly a clear material bends light: its index of refraction.
    pub refraction: f32,
    /// How much of a film of water lies on it, 0 to 1.
    pub wet: Option<f32>,
    /// How brightly it glows in its own colour, by day and night: lamp glass, a fire's picture.
    pub glow: Option<f32>,
    /// How brightly it glows from dusk to dawn alone, in a lamp's warm colour: a lit window.
    pub night_glow: Option<f32>,
    /// The retail terrain type (0 to 31) a model's surface in it is drawn as: its water types
    /// (16 to 20) as water.
    pub ground: Option<u8>,
    /// A mirror of what stands round it.
    pub mirror: Option<Mirror>,
}

/// A mirror (`mirror`): a metal showing what stands round it, blurred by its roughness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mirror {
    /// In its own colour (`"tinted"`: gold).
    Tinted,
    /// Colourless (`"plain"`: silver, chrome).
    Plain,
}

/// A mirror's roughness where nothing says: a perfect mirror.
pub const MIRROR_ROUGHNESS: f32 = 0.02;

impl Mirror {
    /// The mirror a `mirror` word names: `"tinted"` or `"plain"`.
    ///
    /// # Errors
    /// Another word.
    pub fn of(word: &str) -> Result<Self, String> {
        match word.trim() {
            "tinted" => Ok(Self::Tinted),
            "plain" => Ok(Self::Plain),
            w => Err(format!("mirror {w:?} is not \"tinted\" or \"plain\"")),
        }
    }
}

impl Matter {
    /// Whether it says nothing beyond its pictures.
    #[must_use]
    pub fn is_plain(&self) -> bool {
        self.metal.is_none()
            && self.gloss.is_none()
            && self.clear.is_none()
            && self.wet.is_none()
            && self.glow.is_none()
            && self.night_glow.is_none()
            && self.ground.is_none()
            && self.mirror.is_none()
    }
}

/// Which retail records an entry is drawn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DrawsOn {
    /// Those whose fingerprint matches its own; any, where it names none.
    #[default]
    Matching,
    /// Any record of its id.
    Any,
    /// None: the entry is not drawn.
    Nothing,
}

impl DrawsOn {
    /// Whether an entry made from a record of fingerprint `made_from` is drawn on a record of
    /// fingerprint `record`; a record whose fingerprint is not known is drawn on as any.
    #[must_use]
    pub fn draws(self, made_from: Option<&Fingerprint>, record: Option<&Fingerprint>) -> bool {
        match (self, made_from, record) {
            (Self::Nothing, _, _) => false,
            (Self::Matching, Some(a), Some(b)) => a.matches(b),
            _ => true,
        }
    }
}

/// A retail ground a pack's material is drawn for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ground {
    /// A terrain type, 0 to 31.
    Type(u8),
    /// The road laid over the terrain.
    Road,
}

/// One ground material: the retail grounds it is drawn for, its pictures and how large a repeat
/// of them is.
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestGround {
    /// The retail grounds it is drawn for.
    pub grounds: Vec<Ground>,
    /// The base colour picture.
    pub base_color: String,
    /// The tangent-space normal picture, red toward east and green toward north.
    pub normal: Option<String>,
    /// The height picture, in its red: where two grounds meet, the higher shows through.
    pub height: Option<String>,
    /// The roughness picture, in its red.
    pub roughness: Option<String>,
    /// The ambient occlusion picture, in its red.
    pub occlusion: Option<String>,
    /// How many metres one repeat of the pictures covers.
    pub size: f32,
    /// How strongly the normal picture bends the normal.
    pub normal_scale: f32,
    /// Laid on the steep slopes of its grounds rather than on their flat ground: a `[[steep]]`
    /// table's.
    pub steep: bool,
    /// The fingerprint of the retail picture its grounds are laid with in the world it was made
    /// for, where it names one: it is drawn only where the world's region matches.
    pub fingerprint: Option<Fingerprint>,
    /// A grain picture multiplied over it near the eye, in its red.
    pub detail: Option<String>,
    /// How many metres one repeat of the detail covers.
    pub detail_size: f32,
    /// How far the detail moves its colour: 0 not at all, 1 as the picture is made.
    pub detail_strength: f32,
    /// Whether the presentation's pebbles lie on its grounds.
    pub pebbles: bool,
    /// Who made it, with what, and under which license.
    pub credit: Credit,
}

/// One model: the retail object it is drawn in place of, its levels of detail, how it is lit
/// and who made it.
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestModel {
    /// The retail object: a setup (`0x02...`) or a graphics object (`0x01...`).
    pub id: DataId,
    /// The levels of detail, nearest first.
    pub lods: Vec<ManifestLod>,
    /// Cut-out growth: the model's cut-out materials (needles, leaves, grass) are drawn from both
    /// sides and lit through from behind as well as from the front. Its other materials (a
    /// trunk) are ordinary surfaces.
    pub foliage: bool,
    /// How much the wind moves it: 0 not at all, 1 as much as growth of its height moves.
    pub wind: f32,
    /// Whether it is growth whose drawn trunk the player meets as well as the object's own
    /// collision (`trunk`): a tree, a giant mushroom or a cactus. False unless named.
    pub trunk: bool,
    /// Whether it has a picture drawn on far land (`far`): false for low growth, drawn near the
    /// player alone. True unless named.
    pub far: bool,
    /// The fingerprint of the retail object it was made for, where it names one.
    pub fingerprint: Option<Fingerprint>,
    /// Which records it is drawn on.
    pub draws_on: DrawsOn,
    /// Another look for the objects an earlier entry of its id draws (`[[variant.look]]`): each
    /// object is drawn as one of the looks.
    pub alike: bool,
    /// The least scale a server's object is drawn at in this model (`least_scale`), whatever
    /// smaller scale the server gives it; 0 where it names none.
    pub least_scale: f32,
    /// The one placed object and the days it stands in for it (`[[variant.dated]]`).
    pub dated: Option<Dated>,
    /// Drawn in place of its id's entry on land without snow (`[[variant.bare]]`).
    pub bare: bool,
    /// The landblocks whose statics it stands in for, as `0xXXYY` (`[[variant.local]]`); none for
    /// any other entry.
    pub blocks: Vec<u16>,
    /// A dated stand-in's own lights (`[[variant.dated.light]]`), for that one object alone.
    pub lights: Vec<ManifestLight>,
    /// Who made it, with what, and under which license.
    pub credit: Credit,
}

/// Where and when a `[[variant.dated]]` model stands in for one placed object.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dated {
    /// The landblock it stands in, as `0xXXYY`.
    pub block: u16,
    /// Where in the block, metres east and north of its south-west corner.
    pub at: [f32; 2],
    /// How near `at` the object stands, metres.
    pub within: f32,
    /// The first and last days drawn.
    pub from: Day,
    pub until: Day,
}

/// A day of the year: a date, or a month's nth weekday and days after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Day {
    /// Month and day.
    Date(u8, u8),
    /// The `nth` (1 to 5) `weekday` (0 Monday to 6 Sunday) of `month`, and `after` days after it.
    Weekday {
        month: u8,
        weekday: u8,
        nth: u8,
        after: i8,
    },
}

impl Day {
    /// Its month and day in `year`.
    #[must_use]
    pub fn in_year(self, year: i32) -> (u8, u8) {
        match self {
            Self::Date(m, d) => (m, d),
            Self::Weekday {
                month,
                weekday,
                nth,
                after,
            } => {
                let first = days_from_civil(year, month, 1);
                // 1970-01-01, day 0, was a Thursday (3).
                let lead = (i64::from(weekday) - (first + 3)).rem_euclid(7);
                let (_, m, d) =
                    civil_from_days(first + lead + 7 * (i64::from(nth) - 1) + i64::from(after));
                (m, d)
            }
        }
    }
}

/// Days from 1970-01-01 to `year`-`month`-`day` (Howard Hinnant's days_from_civil).
fn days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The year, month and day `days` after 1970-01-01 (Howard Hinnant's civil_from_days).
#[must_use]
pub fn civil_from_days(days: i64) -> (i32, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // a day 1 to 31, a month 1 to 12
    (
        i32::try_from(year).unwrap_or(i32::MAX),
        month as u8,
        day as u8,
    )
}

impl Dated {
    /// Whether it is drawn on `year`-`month`-`day`; a span whose `until` comes first runs over the
    /// new year.
    #[must_use]
    pub fn on(&self, year: i32, month: u8, day: u8) -> bool {
        let d = (month, day);
        let (from, until) = (self.from.in_year(year), self.until.in_year(year));
        if from <= until {
            from <= d && d <= until
        } else {
            d >= from || d <= until
        }
    }

    /// Whether an object placed `local` (block metres) in landblock `block` is the one it stands for.
    #[must_use]
    pub fn stands_for(&self, block: u16, local: [f32; 2]) -> bool {
        let (dx, dy) = (local[0] - self.at[0], local[1] - self.at[1]);
        block == self.block && dx * dx + dy * dy <= self.within * self.within
    }
}

/// One level of detail.
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestLod {
    /// The glTF 2.0 file, relative to the pack's folder.
    pub file: String,
    /// How far from the eye it is drawn, metres; `None` for the last level drawn at any
    /// distance.
    pub distance: Option<f32>,
    /// For a level that is pictures of the model seen from round it, how they are laid out.
    pub views: Option<Views>,
    /// Drawn into the sun's shadows alone, never into the view.
    pub shadows_only: bool,
}

/// How a level made of pictures of its model lays them out: how many views round the model, and
/// how many tiles to a row of its pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Views {
    /// The views, evenly round the model's upright axis.
    pub count: u32,
    /// The tiles to a row.
    pub columns: u32,
}

/// Who made a model, with what, and under which license.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Credit {
    /// The author.
    pub author: String,
    /// The tool or pipeline it was made with.
    pub tool: String,
    /// The license it is shared under.
    pub license: String,
}

/// Why a manifest was refused, as a sentence.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("art pack manifest: {0}")]
pub struct ManifestError(pub String);

fn fail<T>(why: impl Into<String>) -> Result<T, ManifestError> {
    Err(ManifestError(why.into()))
}

impl ArtPackManifest {
    /// The manifest in `text`.
    ///
    /// # Errors
    /// [`ManifestError`] when the text is not TOML, its format is not [`FORMAT`], or a model is
    /// incomplete or contradicts another: an id that is not a setup or a graphics object, an id
    /// listed twice, no level of detail, a file path that is absolute or climbs out of the pack,
    /// distances that do not grow, a level before the last with no distance, or a credit left
    /// out; or a ground material is: a ground that is not a terrain type or the road, a ground
    /// two materials claim, no base color, or a size that is not a positive number; or a
    /// material for retail pictures is: a picture that is not a texture record, a picture two
    /// materials claim, no base color, a picture path outside the pack, or a damp, a grit repeat
    /// or a switch out of range; or a kind of ground cover is: a ground that is not a terrain
    /// type, a density, scale or slope out of range, or a last level with no distance or pictures
    /// for a level.
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let table: toml::Table = match text.parse() {
            Ok(t) => t,
            Err(e) => return fail(format!("not TOML: {e}")),
        };
        let Some(pack) = table.get("pack").and_then(toml::Value::as_table) else {
            return fail("no [pack] table");
        };
        match pack.get("format").and_then(toml::Value::as_integer) {
            Some(FORMAT) => {}
            Some(f) => return fail(format!("format {f}, and this client reads format {FORMAT}")),
            None => return fail("the [pack] table names no format"),
        }
        let name = pack
            .get("name")
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let empty = Vec::new();
        let listed = with_variants(&table, "model")?;
        // Each entry is checked against the earlier entries of its own id, found through these.
        let mut model_at: HashMap<DataId, Vec<usize>> = HashMap::new();
        let mut models: Vec<ManifestModel> = Vec::with_capacity(listed.len());
        for (at, m) in listed {
            let model = model(m).map_err(|e| ManifestError(format!("{at}: {}", e.0)))?;
            let same = model_at.entry(model.id).or_default();
            if same.iter().any(|&k| {
                let o = &models[k];
                o.fingerprint.is_none() || o.fingerprint == model.fingerprint
            }) {
                return fail(format!("{:#010X} is listed twice", model.id.0));
            }
            same.push(models.len());
            models.push(model);
        }
        // Other looks for the objects an entry draws, each after an entry of its id and record.
        let looks = match table.get("variant").and_then(|v| v.get("look")) {
            None => &empty,
            Some(toml::Value::Array(a)) => a,
            Some(_) => return fail("`variant.look` is not a list of [[variant.look]] tables"),
        };
        for (i, t) in looks.iter().enumerate() {
            let Some(t) = t.as_table() else {
                return fail(format!("variant look {} is not a table", i + 1));
            };
            let mut look =
                model(t).map_err(|e| ManifestError(format!("variant look {}: {}", i + 1, e.0)))?;
            let same = model_at.entry(look.id).or_default();
            if !same
                .iter()
                .any(|&k| !models[k].alike && models[k].fingerprint == look.fingerprint)
            {
                return fail(format!(
                    "variant look {}: {:#010X} has no entry for its record to be a look of",
                    i + 1,
                    look.id.0
                ));
            }
            look.alike = true;
            same.push(models.len());
            models.push(look);
        }
        // Dated stand-ins, each for one placed object on some days; they need no other entry.
        let dates = match table.get("variant").and_then(|v| v.get("dated")) {
            None => &empty,
            Some(toml::Value::Array(a)) => a,
            Some(_) => return fail("`variant.dated` is not a list of [[variant.dated]] tables"),
        };
        for (i, t) in dates.iter().enumerate() {
            let Some(t) = t.as_table() else {
                return fail(format!("variant dated {} is not a table", i + 1));
            };
            models.push(
                dated(t).map_err(|e| ManifestError(format!("variant dated {}: {}", i + 1, e.0)))?,
            );
        }
        // Bare-land looks, each drawn for its id's placed objects away from the snow.
        let bares = match table.get("variant").and_then(|v| v.get("bare")) {
            None => &empty,
            Some(toml::Value::Array(a)) => a,
            Some(_) => return fail("`variant.bare` is not a list of [[variant.bare]] tables"),
        };
        for (i, t) in bares.iter().enumerate() {
            let Some(t) = t.as_table() else {
                return fail(format!("variant bare {} is not a table", i + 1));
            };
            let mut m =
                model(t).map_err(|e| ManifestError(format!("variant bare {}: {}", i + 1, e.0)))?;
            m.bare = true;
            models.push(m);
        }
        // Local stand-ins, each for its id's statics in some landblocks; they need no other entry.
        let locals = match table.get("variant").and_then(|v| v.get("local")) {
            None => &empty,
            Some(toml::Value::Array(a)) => a,
            Some(_) => return fail("`variant.local` is not a list of [[variant.local]] tables"),
        };
        for (i, t) in locals.iter().enumerate() {
            let Some(t) = t.as_table() else {
                return fail(format!("variant local {} is not a table", i + 1));
            };
            let mut m =
                model(t).map_err(|e| ManifestError(format!("variant local {}: {}", i + 1, e.0)))?;
            m.blocks = landblocks(t)
                .map_err(|e| ManifestError(format!("variant local {}: {}", i + 1, e.0)))?;
            models.push(m);
        }
        let mut ground_at: HashMap<(bool, Ground), Vec<usize>> = HashMap::new();
        let mut grounds: Vec<ManifestGround> = Vec::new();
        for (kind, steep) in [("terrain", false), ("steep", true)] {
            let listed = match table.get(kind) {
                None => &empty,
                Some(toml::Value::Array(a)) => a,
                Some(_) => return fail(format!("`{kind}` is not a list of [[{kind}]] tables")),
            };
            for (i, g) in listed.iter().enumerate() {
                let Some(g) = g.as_table() else {
                    return fail(format!("{kind} {} is not a table", i + 1));
                };
                let mut ground =
                    ground(g).map_err(|e| ManifestError(format!("{kind} {}: {}", i + 1, e.0)))?;
                ground.steep = steep;
                if steep && g.contains_key("pebbles") {
                    return fail(format!(
                        "{kind} {}: pebbles is named on the [[terrain]] material of its grounds",
                        i + 1
                    ));
                }
                for k in &ground.grounds {
                    let same = ground_at.get(&(steep, *k)).map_or(&[][..], Vec::as_slice);
                    if same.iter().any(|&j| {
                        let o = &grounds[j];
                        o.fingerprint.is_none() || o.fingerprint == ground.fingerprint
                    }) {
                        return fail(format!("{kind} {}: {k:?} has a material already", i + 1));
                    }
                }
                for k in &ground.grounds {
                    let same = ground_at.entry((steep, *k)).or_default();
                    if same.last() != Some(&grounds.len()) {
                        same.push(grounds.len());
                    }
                }
                grounds.push(ground);
            }
        }
        let listed = with_variants(&table, "material")?;
        let mut material_at: HashMap<DataId, Vec<usize>> = HashMap::new();
        let mut materials: Vec<ManifestMaterial> = Vec::with_capacity(listed.len());
        for (at, m) in listed {
            let material = material(m).map_err(|e| ManifestError(format!("{at}: {}", e.0)))?;
            for (t, print) in material.textures.iter().zip(&material.fingerprints) {
                let same = material_at.get(t).map_or(&[][..], Vec::as_slice);
                let names =
                    |m: &ManifestMaterial| !m.palettes.is_empty() || !m.laid_palettes.is_empty();
                if same.iter().map(|&j| &materials[j]).any(|o| {
                    let apart = names(o)
                        && names(&material)
                        && !o.palettes.iter().any(|p| material.palettes.contains(p))
                        && !o
                            .laid_palettes
                            .iter()
                            .any(|p| material.laid_palettes.contains(p));
                    !apart
                        && o.textures
                            .iter()
                            .zip(&o.fingerprints)
                            .any(|(u, p)| u == t && (p.is_none() || p == print))
                }) {
                    return fail(format!("{at}: {:#010X} has a material already", t.0));
                }
            }
            for t in &material.textures {
                let same = material_at.entry(*t).or_default();
                if same.last() != Some(&materials.len()) {
                    same.push(materials.len());
                }
            }
            materials.push(material);
        }
        let listed = match table.get("solid") {
            None => &empty,
            Some(toml::Value::Array(a)) => a,
            Some(_) => return fail("`solid` is not a list of [[solid]] tables"),
        };
        let mut solid_at: HashSet<(DataId, u32)> = HashSet::new();
        for (i, m) in listed.iter().enumerate() {
            let Some(m) = m.as_table() else {
                return fail(format!("solid {} is not a table", i + 1));
            };
            let material =
                solid(m).map_err(|e| ManifestError(format!("solid {}: {}", i + 1, e.0)))?;
            if let Some(sd) = &material.solid {
                for s in &sd.surfaces {
                    if !solid_at.insert((*s, sd.colour)) {
                        return fail(format!(
                            "solid {}: {:#010X} has a material already",
                            i + 1,
                            s.0
                        ));
                    }
                }
            }
            materials.push(material);
        }
        // Local materials, each for its pictures in some landblocks' rooms; after the solids, so
        // every other material keeps its place.
        let listed = match table.get("variant").and_then(|v| v.get("local_material")) {
            None => &empty,
            Some(toml::Value::Array(a)) => a,
            Some(_) => {
                return fail(
                    "`variant.local_material` is not a list of [[variant.local_material]] tables",
                );
            }
        };
        let first_local = materials.len();
        for (i, m) in listed.iter().enumerate() {
            let at = format!("variant local material {}", i + 1);
            let Some(m) = m.as_table() else {
                return fail(format!("{at} is not a table"));
            };
            let mut material = material(m).map_err(|e| ManifestError(format!("{at}: {}", e.0)))?;
            material.blocks = landblocks(m).map_err(|e| ManifestError(format!("{at}: {}", e.0)))?;
            if !material.palettes.is_empty() || !material.laid_palettes.is_empty() {
                return fail(format!("{at}: names palettes; rooms lay none"));
            }
            for (t, print) in material.textures.iter().zip(&material.fingerprints) {
                if materials[first_local..].iter().any(|o| {
                    o.blocks.iter().any(|b| material.blocks.contains(b))
                        && o.textures
                            .iter()
                            .zip(&o.fingerprints)
                            .any(|(u, p)| u == t && (p.is_none() || p == print))
                }) {
                    return fail(format!("{at}: {:#010X} has a local material already", t.0));
                }
            }
            materials.push(material);
        }
        let listed = match table.get("ground_cover") {
            None => &empty,
            Some(toml::Value::Array(a)) => a,
            Some(_) => return fail("`ground_cover` is not a list of [[ground_cover]] tables"),
        };
        let mut ground_cover: Vec<ManifestGroundCover> = Vec::with_capacity(listed.len());
        for (i, c) in listed.iter().enumerate() {
            let Some(c) = c.as_table() else {
                return fail(format!("ground cover {} is not a table", i + 1));
            };
            let id = DataId(GROUND_COVER_IDS + u32::try_from(i).unwrap_or(u32::MAX >> 2));
            let (kind, model) = kind_of_cover(c, id)
                .map_err(|e| ManifestError(format!("ground cover {}: {}", i + 1, e.0)))?;
            ground_cover.push(kind);
            models.push(model);
        }
        let listed = match table.get("cover") {
            None => &empty,
            Some(toml::Value::Array(a)) => a,
            Some(_) => return fail("`cover` is not a list of [[cover]] tables"),
        };
        for (i, c) in listed.iter().enumerate() {
            let Some(c) = c.as_table() else {
                return fail(format!("cover {} is not a table", i + 1));
            };
            let n = ground_cover.len();
            let id = DataId(GROUND_COVER_IDS + u32::try_from(n).unwrap_or(u32::MAX >> 2));
            let (kind, model) = cover_as_ground_cover(c)
                .and_then(|c| kind_of_cover(&c, id))
                .map_err(|e| ManifestError(format!("cover {}: {}", i + 1, e.0)))?;
            ground_cover.push(kind);
            models.push(model);
        }
        let listed = match table.get("light") {
            None => &empty,
            Some(toml::Value::Array(a)) => a,
            Some(_) => return fail("`light` is not a list of [[light]] tables"),
        };
        let mut light_at: HashMap<DataId, Vec<usize>> = HashMap::new();
        let mut lights: Vec<ManifestLight> = Vec::with_capacity(listed.len());
        for (i, l) in listed.iter().enumerate() {
            let Some(l) = l.as_table() else {
                return fail(format!("light {} is not a table", i + 1));
            };
            let light = light(l).map_err(|e| ManifestError(format!("light {}: {}", i + 1, e.0)))?;
            let same = light_at.entry(light.object).or_default();
            if same.iter().map(|&j| &lights[j]).any(|o| {
                o.place.takes(true) && light.place.takes(true)
                    || o.place.takes(false) && light.place.takes(false)
            }) {
                return fail(format!(
                    "light {}: {:#010X} has a light there already",
                    i + 1,
                    light.object.0
                ));
            }
            same.push(lights.len());
            lights.push(light);
        }
        // Several lights for one object, read by Pyreal 0.4.1 on and drawn in place of its [[light]].
        let more = match table.get("variant").and_then(|v| v.get("light")) {
            None => &empty,
            Some(toml::Value::Array(a)) => a,
            Some(_) => return fail("`variant.light` is not a list of [[variant.light]] tables"),
        };
        for (i, l) in more.iter().enumerate() {
            let Some(l) = l.as_table() else {
                return fail(format!("variant light {} is not a table", i + 1));
            };
            let mut light =
                light(l).map_err(|e| ManifestError(format!("variant light {}: {}", i + 1, e.0)))?;
            light.several = true;
            lights.push(light);
        }
        let listed = match table.get("sway") {
            None => &empty,
            Some(toml::Value::Array(a)) => a,
            Some(_) => return fail("`sway` is not a list of [[sway]] tables"),
        };
        let mut sways: Vec<ManifestSway> = Vec::with_capacity(listed.len());
        for (i, w) in listed.iter().enumerate() {
            let Some(w) = w.as_table() else {
                return fail(format!("sway {} is not a table", i + 1));
            };
            let one = sway(w).map_err(|e| ManifestError(format!("sway {}: {}", i + 1, e.0)))?;
            if sways.iter().any(|o| o.object == one.object) {
                return fail(format!(
                    "sway {}: {:#010X} is listed twice",
                    i + 1,
                    one.object.0
                ));
            }
            sways.push(one);
        }
        let listed = match table.get("moon") {
            None => &empty,
            Some(toml::Value::Array(a)) => a,
            Some(_) => return fail("`moon` is not a list of [[moon]] tables"),
        };
        let mut moon_ids: HashSet<DataId> = HashSet::new();
        let mut moons: Vec<ManifestMoon> = Vec::with_capacity(listed.len());
        for (i, m) in listed.iter().enumerate() {
            let Some(m) = m.as_table() else {
                return fail(format!("moon {} is not a table", i + 1));
            };
            let moon = moon(m).map_err(|e| ManifestError(format!("moon {}: {}", i + 1, e.0)))?;
            if !moon_ids.insert(moon.object) {
                return fail(format!(
                    "moon {}: {:#010X} is listed twice",
                    i + 1,
                    moon.object.0
                ));
            }
            moons.push(moon);
        }
        let listed = match table.get("fall") {
            None => &empty,
            Some(toml::Value::Array(a)) => a,
            Some(_) => return fail("`fall` is not a list of [[fall]] tables"),
        };
        let mut falls: Vec<ManifestFall> = Vec::with_capacity(listed.len());
        for (i, f) in listed.iter().enumerate() {
            let Some(f) = f.as_table() else {
                return fail(format!("fall {} is not a table", i + 1));
            };
            let one = fall(f).map_err(|e| ManifestError(format!("fall {}: {}", i + 1, e.0)))?;
            if falls.iter().any(|o| o.file == one.file) {
                return fail(format!("fall {}: {} is listed twice", i + 1, one.file));
            }
            falls.push(one);
        }
        let listed = with_variants(&table, "skin")?;
        let mut skins: Vec<ManifestSkin> = Vec::with_capacity(listed.len());
        // The main tables hold one body for any look of a setup, as readers that know no variants
        // (Dereth) require; a variant may add one for other weenies or another record.
        for (called, k) in listed {
            let one = skin(k).map_err(|e| ManifestError(format!("{called}: {}", e.0)))?;
            // The main tables come first, so a main table's are all main.
            let in_main = !called.starts_with("variant");
            if skins.iter().any(|o| {
                o.setup == one.setup
                    && o.palettes.is_empty()
                    && one.palettes.is_empty()
                    && (in_main || (o.weenies == one.weenies && o.fingerprint == one.fingerprint))
            }) {
                return fail(format!(
                    "{called}: {:#010X} has a skin already",
                    one.setup.0
                ));
            }
            skins.push(one);
        }
        let mut ambiences: Vec<ManifestAmbience> = Vec::new();
        for (called, a) in with_variants(&table, "ambience")? {
            let one = ambience(a).map_err(|e| ManifestError(format!("{called}: {}", e.0)))?;
            if ambiences.iter().any(|o| o.name == one.name) {
                return fail(format!("{called}: {} is listed twice", one.name));
            }
            ambiences.push(one);
        }
        let mut matters: Vec<ManifestMatter> = Vec::new();
        for (called, t) in with_variants(&table, "matter")? {
            let one = matter(t).map_err(|e| ManifestError(format!("{called}: {}", e.0)))?;
            if matters
                .iter()
                .any(|o| o.setup == one.setup && o.weenies == one.weenies)
            {
                return fail(format!(
                    "{called}: {:#010X} has a matter already",
                    one.setup.0
                ));
            }
            matters.push(one);
        }
        let mut cells: Vec<ManifestCell> = Vec::new();
        for (called, t) in with_variants(&table, "cell")? {
            let model = DataId(CELL_MODEL_IDS + u32::try_from(cells.len()).unwrap_or(0xFF_FFFF));
            let one = cell(t, model).map_err(|e| ManifestError(format!("{called}: {}", e.0)))?;
            if cells.iter().any(|o| {
                o.cell == one.cell && o.environment == one.environment && o.shape == one.shape
            }) {
                return fail(format!("{called}: {:#010X} is remade already", one.cell.0));
            }
            let shape = model_known_as(t, model, false)
                .map_err(|e| ManifestError(format!("{called}: {}", e.0)))?;
            models.push(shape);
            cells.push(one);
        }
        let (keep, keep_launchers) = match table.get("keep") {
            None => (Vec::new(), false),
            Some(toml::Value::Table(k)) => keep(k)?,
            Some(_) => return fail("`keep` is not a [keep] table"),
        };
        Ok(Self {
            name,
            models,
            grounds,
            materials,
            ground_cover,
            lights,
            sways,
            moons,
            falls,
            skins,
            ambiences,
            matters,
            cells,
            keep,
            keep_launchers,
        })
    }

    /// How much the wind moves retail object `object` drawn with its own parts, if the pack says.
    #[must_use]
    pub fn sway(&self, object: DataId) -> Option<f32> {
        self.sways
            .iter()
            .find(|w| w.object == object)
            .map(|w| w.wind)
    }

    /// The body drawn for an object of weenie `wcid` (0: unknown) built on `setup`, whose
    /// record's fingerprint is `record`, and whose look lays `palettes`: chosen from the setup's
    /// bodies for its weenie, and where none of those is drawn, from those for no weenie. Of a
    /// set, those drawn on the record, naming a fingerprint first, and in each the first naming
    /// one of the palettes, else one naming none.
    #[must_use]
    pub fn skin_for(
        &self,
        setup: DataId,
        record: Option<&Fingerprint>,
        palettes: &[DataId],
        wcid: u32,
    ) -> Option<&ManifestSkin> {
        let pick = |of: &dyn Fn(&ManifestSkin) -> bool| {
            let drawn = |k: &&ManifestSkin| {
                k.setup == setup && of(k) && k.draws_on.draws(k.fingerprint.as_ref(), record)
            };
            [true, false].into_iter().find_map(|printed| {
                let mut rows = self
                    .skins
                    .iter()
                    .filter(drawn)
                    .filter(move |k| k.fingerprint.is_some() == printed);
                rows.clone()
                    .find(|k| k.palettes.iter().any(|p| palettes.contains(p)))
                    .or_else(|| rows.find(|k| k.palettes.is_empty()))
            })
        };
        pick(&|k| wcid != 0 && k.weenies.contains(&wcid))
            .or_else(|| pick(&|k| k.weenies.is_empty()))
    }

    /// The light the pack gives `object` standing outdoors (`outdoors`) or in a room, if any.
    #[must_use]
    pub fn light(&self, object: DataId, outdoors: bool) -> Option<&ManifestLight> {
        self.lights
            .iter()
            .find(|l| l.object == object && l.place.takes(outdoors))
    }

    /// The material drawn in place of the retail picture `texture`, if the pack has one.
    #[must_use]
    pub fn material(&self, texture: DataId) -> Option<&ManifestMaterial> {
        self.materials
            .iter()
            .find(|m| m.blocks.is_empty() && m.textures.contains(&texture))
    }

    /// The material drawn for `ground`, if the pack has one.
    #[must_use]
    pub fn ground(&self, ground: Ground) -> Option<&ManifestGround> {
        self.grounds
            .iter()
            .find(|g| !g.steep && g.grounds.contains(&ground))
    }

    /// The material laid on `ground`'s steep slopes, if the pack has one.
    #[must_use]
    pub fn steep_ground(&self, ground: Ground) -> Option<&ManifestGround> {
        self.grounds
            .iter()
            .find(|g| g.steep && g.grounds.contains(&ground))
    }

    /// The model drawn in place of `id`, if the pack has one.
    #[must_use]
    pub fn model(&self, id: DataId) -> Option<&ManifestModel> {
        self.models.iter().find(|m| m.id == id)
    }
}

/// The `[[kind]]` tables, then the `[[variant.kind]]` tables, each with what it is called in a
/// refusal (`model 3`, `variant model 1`).
fn with_variants<'t>(
    table: &'t toml::Table,
    kind: &str,
) -> Result<Vec<(String, &'t toml::Table)>, ManifestError> {
    let variants = match table.get("variant") {
        None => None,
        Some(toml::Value::Table(v)) => v.get(kind),
        Some(_) => return fail("`variant` is not a [variant] table"),
    };
    let mut out = Vec::new();
    for (key, called, listed) in [
        (kind.to_owned(), kind.to_owned(), table.get(kind)),
        (
            format!("variant.{kind}"),
            format!("variant {kind}"),
            variants,
        ),
    ] {
        let listed = match listed {
            None => continue,
            Some(toml::Value::Array(a)) => a,
            Some(_) => return fail(format!("`{key}` is not a list of [[{key}]] tables")),
        };
        for (i, t) in listed.iter().enumerate() {
            let Some(t) = t.as_table() else {
                return fail(format!("{called} {} is not a table", i + 1));
            };
            out.push((format!("{called} {}", i + 1), t));
        }
    }
    Ok(out)
}

/// The id in `raw`: `0x` and eight hex digits, of a setup or a graphics object.
fn object_id(raw: &str) -> Result<DataId, ManifestError> {
    let digits = raw
        .trim()
        .strip_prefix("0x")
        .or_else(|| raw.trim().strip_prefix("0X"));
    let Some(id) = digits.and_then(|d| u32::from_str_radix(d, 16).ok()) else {
        return fail(format!("id {raw:?} is not 0x and hex digits"));
    };
    match id >> 24 {
        0x01 | 0x02 => Ok(DataId(id)),
        _ => fail(format!(
            "id {id:#010X} is neither a setup (0x02...) nor a graphics object (0x01...)"
        )),
    }
}

/// Whether `path` names a file inside the pack: relative, `/` between its parts, and no part
/// empty, `.` or `..`.
fn inside_the_pack(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.contains(':')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn text<'t>(t: &'t toml::Table, key: &str) -> Result<&'t str, ManifestError> {
    match t.get(key).and_then(toml::Value::as_str).map(str::trim) {
        Some(v) if !v.is_empty() => Ok(v),
        _ => fail(format!("no {key}")),
    }
}

/// The grounds `v` names: a terrain type, `"road"`, or a list of them.
fn grounds_of(v: Option<&toml::Value>) -> Result<Vec<Ground>, ManifestError> {
    let one = |v: &toml::Value| -> Result<Ground, ManifestError> {
        match v {
            toml::Value::Integer(t) => match u8::try_from(*t) {
                Ok(t) if t < 32 => Ok(Ground::Type(t)),
                _ => fail(format!("ground {t} is not a terrain type from 0 to 31")),
            },
            toml::Value::String(s) if s.trim().eq_ignore_ascii_case("road") => Ok(Ground::Road),
            other => fail(format!(
                "ground {other} is neither a terrain type nor \"road\""
            )),
        }
    };
    let grounds = match v {
        None => return fail("no ground"),
        Some(toml::Value::Array(a)) => a.iter().map(one).collect::<Result<Vec<_>, _>>()?,
        Some(v) => vec![one(v)?],
    };
    if grounds.is_empty() {
        return fail("no ground");
    }
    Ok(grounds)
}

fn ground(t: &toml::Table) -> Result<ManifestGround, ManifestError> {
    let grounds = grounds_of(t.get("ground"))?;
    let picture = |key: &str| -> Result<Option<String>, ManifestError> {
        match t.get(key) {
            None => Ok(None),
            Some(v) => match v.as_str().map(str::trim) {
                Some(p) if inside_the_pack(p) => Ok(Some(p.to_owned())),
                _ => fail(format!("{key} is not a path inside the pack")),
            },
        }
    };
    let Some(base_color) = picture("base_color")? else {
        return fail("no base_color");
    };
    let number = |key: &str| -> Result<Option<f32>, ManifestError> {
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        // Metres and strengths, well inside both types' range.
        match t.get(key) {
            None => Ok(None),
            Some(toml::Value::Float(f)) => Ok(Some(*f as f32)),
            Some(toml::Value::Integer(i)) => Ok(Some(*i as f32)),
            Some(_) => fail(format!("{key} is not a number")),
        }
    };
    let size = match number("size")? {
        Some(s) if s.is_finite() && s > 0.0 => s,
        Some(s) => return fail(format!("size {s} is not a positive number")),
        None => return fail("no size"),
    };
    let normal_scale = match number("normal_scale")? {
        Some(s) if s.is_finite() && s >= 0.0 => s,
        Some(s) => return fail(format!("normal_scale {s} is not a number from 0")),
        None => 1.0,
    };
    let detail_size = match number("detail_size")? {
        Some(s) if s.is_finite() && s > 0.0 => s,
        Some(s) => return fail(format!("detail_size {s} is not a positive number")),
        None => 1.0,
    };
    let detail_strength = match number("detail_strength")? {
        Some(s) if s.is_finite() && s >= 0.0 => s,
        Some(s) => return fail(format!("detail_strength {s} is not a number from 0")),
        None => 1.0,
    };
    Ok(ManifestGround {
        grounds,
        base_color,
        normal: picture("normal")?,
        height: picture("height")?,
        roughness: picture("roughness")?,
        occlusion: picture("occlusion")?,
        size,
        normal_scale,
        steep: false,
        fingerprint: fingerprints_of(t.get("fingerprint"), 1)?.remove(0),
        detail: picture("detail")?,
        detail_size,
        detail_strength,
        pebbles: flag(t, "pebbles", true)?,
        credit: Credit {
            author: text(t, "author")?.to_owned(),
            tool: text(t, "tool")?.to_owned(),
            license: text(t, "license")?.to_owned(),
        },
    })
}

/// The retail pictures `v` names: a texture record id (`0x05...`), or a list of them.
fn textures_of(v: Option<&toml::Value>) -> Result<Vec<DataId>, ManifestError> {
    let one = |v: &toml::Value| -> Result<DataId, ManifestError> {
        let Some(raw) = v.as_str() else {
            return fail(format!("texture {v} is not 0x and hex digits"));
        };
        let digits = raw
            .trim()
            .strip_prefix("0x")
            .or_else(|| raw.trim().strip_prefix("0X"));
        match digits.and_then(|d| u32::from_str_radix(d, 16).ok()) {
            Some(id) if id >> 24 == 0x05 => Ok(DataId(id)),
            Some(id) => fail(format!(
                "texture {id:#010X} is not a texture record (0x05...)"
            )),
            None => fail(format!("texture {raw:?} is not 0x and hex digits")),
        }
    };
    let textures = match v {
        None => return fail("no texture"),
        Some(toml::Value::Array(a)) => a.iter().map(one).collect::<Result<Vec<_>, _>>()?,
        Some(v) => vec![one(v)?],
    };
    if textures.is_empty() {
        return fail("no texture");
    }
    Ok(textures)
}

/// The fingerprints `v` names for `count` records: one text, or a list of one for each.
fn fingerprints_of(
    v: Option<&toml::Value>,
    count: usize,
) -> Result<Vec<Option<Fingerprint>>, ManifestError> {
    let one = |v: &toml::Value| -> Result<Fingerprint, ManifestError> {
        v.as_str()
            .and_then(Fingerprint::parse)
            .map_or_else(|| fail(format!("fingerprint {v} is not one")), Ok)
    };
    match v {
        None => Ok(vec![None; count]),
        Some(toml::Value::Array(a)) if a.len() == count => {
            a.iter().map(|v| one(v).map(Some)).collect()
        }
        Some(toml::Value::Array(_)) => fail(format!("fingerprint does not name {count}")),
        Some(v) if count == 1 => Ok(vec![Some(one(v)?)]),
        Some(_) => fail(format!("fingerprint does not name {count}")),
    }
}

/// The palettes `v` names: palette records (`0x04...`), one or a list.
fn palettes_of(v: Option<&toml::Value>) -> Result<Vec<DataId>, ManifestError> {
    let one = |v: &toml::Value| -> Result<DataId, ManifestError> {
        let id = v
            .as_str()
            .and_then(|s| s.trim().strip_prefix("0x"))
            .and_then(|d| u32::from_str_radix(d, 16).ok());
        match id {
            Some(id) if id >> 24 == 0x04 => Ok(DataId(id)),
            _ => fail(format!("palette {v} is not a palette record (0x04...)")),
        }
    };
    match v {
        None => Ok(Vec::new()),
        Some(toml::Value::Array(a)) => a.iter().map(one).collect(),
        Some(v) => Ok(vec![one(v)?]),
    }
}

/// The records an entry is drawn on, as its `draws_on` says.
fn draws_on(t: &toml::Table) -> Result<DrawsOn, ManifestError> {
    match t.get("draws_on").map(|v| v.as_str()) {
        None | Some(Some("matching")) => Ok(DrawsOn::Matching),
        Some(Some("any")) => Ok(DrawsOn::Any),
        Some(Some("none")) => Ok(DrawsOn::Nothing),
        Some(_) => fail("draws_on is not matching, any or none"),
    }
}

fn material(t: &toml::Table) -> Result<ManifestMaterial, ManifestError> {
    material_with(t, textures_of(t.get("texture"))?, None)
}

/// A `[[solid]]` entry: a material laid on untextured surfaces of one colour.
fn solid(t: &toml::Table) -> Result<ManifestMaterial, ManifestError> {
    if t.contains_key("texture") || t.contains_key("keep_retail_picture") {
        return fail("names a picture; a solid is laid on untextured surfaces");
    }
    let one = |v: &toml::Value| -> Result<DataId, ManifestError> {
        match v
            .as_str()
            .and_then(|r| u32::from_str_radix(r.trim().trim_start_matches("0x"), 16).ok())
        {
            Some(id) if id >> 24 == 0x08 => Ok(DataId(id)),
            _ => fail(format!("surface {v} is not a surface record (0x08...)")),
        }
    };
    let surfaces = match t.get("surface") {
        None => return fail("no surface"),
        Some(toml::Value::Array(a)) => a.iter().map(one).collect::<Result<Vec<_>, _>>()?,
        Some(v) => vec![one(v)?],
    };
    if surfaces.is_empty() {
        return fail("no surface");
    }
    let colour = match t.get("colour").and_then(toml::Value::as_str).map(str::trim) {
        Some(c) => match u32::from_str_radix(c.trim_start_matches("0x"), 16) {
            Ok(c) => c,
            Err(_) => return fail(format!("color {c:?} is not 0x and eight hex digits")),
        },
        None => return fail("no color"),
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    // Metres, well inside both types' range.
    let size = match t.get("size") {
        Some(toml::Value::Float(f)) if *f >= 0.05 && *f <= 100.0 => *f as f32,
        Some(toml::Value::Integer(i)) if (1..=100).contains(i) => *i as f32,
        _ => return fail("size is not a number of meters from 0.05 to 100"),
    };
    material_with(
        t,
        Vec::new(),
        Some(Solid {
            surfaces,
            colour,
            size,
        }),
    )
}

/// A material entry's pictures, matter and credit, for `textures` or a `solid`.
fn material_with(
    t: &toml::Table,
    textures: Vec<DataId>,
    solid: Option<Solid>,
) -> Result<ManifestMaterial, ManifestError> {
    let picture = |key: &str| -> Result<Option<String>, ManifestError> {
        match t.get(key) {
            None => Ok(None),
            Some(v) => match v.as_str().map(str::trim) {
                Some(p) if inside_the_pack(p) => Ok(Some(p.to_owned())),
                _ => fail(format!("{key} is not a path inside the pack")),
            },
        }
    };
    let Some(base_color) = picture("base_color")? else {
        return fail("no base_color");
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    // A strength, well inside both types' range.
    let normal_scale = match t.get("normal_scale") {
        None => 1.0,
        Some(toml::Value::Float(f)) if f.is_finite() && *f >= 0.0 => *f as f32,
        Some(toml::Value::Integer(i)) if *i >= 0 => *i as f32,
        Some(v) => return fail(format!("normal_scale {v} is not a number from 0")),
    };
    let flag = |key: &str| match t.get(key) {
        None => Ok(false),
        Some(toml::Value::Boolean(b)) => Ok(*b),
        Some(v) => fail(format!("{key} {v} is not true or false")),
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    // A share, well inside both types' range.
    let damp = match t.get("damp") {
        None => 0.0,
        Some(toml::Value::Float(f)) if (0.0..=1.0).contains(f) => *f as f32,
        Some(toml::Value::Integer(i)) if (0..=1).contains(i) => *i as f32,
        Some(v) => return fail(format!("damp {v} is not a number from 0 to 1")),
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    // A share, well inside both types' range.
    let sheen = match t.get("sheen") {
        None => 0.0,
        Some(toml::Value::Float(f)) if (0.0..=1.0).contains(f) => *f as f32,
        Some(toml::Value::Integer(i)) if (0..=1).contains(i) => *i as f32,
        Some(v) => return fail(format!("sheen {v} is not a number from 0 to 1")),
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    // A count of repeats, well inside both types' range.
    let part = |v: &toml::Value| {
        match v {
            toml::Value::Float(f) if *f > 0.0 => Some(*f as f32),
            toml::Value::Integer(i) if *i > 0 => Some(*i as f32),
            _ => None,
        }
        // Finite once narrowed: a manifest's 1e300 is an `f32` infinity.
        .filter(|f| f.is_finite())
    };
    let grit_repeat = match t.get("grit_repeat") {
        None => [1.0, 1.0],
        Some(toml::Value::Array(a)) if a.len() == 2 => match (part(&a[0]), part(&a[1])) {
            (Some(u), Some(v)) => [u, v],
            _ => return fail("grit_repeat is not two numbers above 0"),
        },
        Some(_) => return fail("grit_repeat is not two numbers above 0"),
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    // A share or an index, well inside both types' range.
    let number = |key: &str, lo: f64, hi: f64| match t.get(key) {
        None => Ok(None),
        Some(toml::Value::Float(f)) if (lo..=hi).contains(f) => Ok(Some(*f as f32)),
        Some(toml::Value::Integer(i)) if (lo..=hi).contains(&(*i as f64)) => Ok(Some(*i as f32)),
        Some(v) => fail(format!("{key} {v} is not a number from {lo} to {hi}")),
    };
    let fingerprints = fingerprints_of(t.get("fingerprint"), textures.len())?;
    let draws_on = draws_on(t)?;
    let palettes = palettes_of(t.get("palettes"))?;
    let laid_palettes = palettes_of(t.get("laid_palettes"))?;
    let mirror = match t.get("mirror") {
        None => None,
        Some(toml::Value::String(w)) => Some(Mirror::of(w).or_else(fail)?),
        Some(v) => return fail(format!("mirror {v} is not \"tinted\" or \"plain\"")),
    };
    let matter = Matter {
        metal: (flag("metal")? || t.contains_key("metal_map") || mirror.is_some())
            .then_some(number("brighten", 0.1, 20.0)?.unwrap_or(1.0)),
        gloss: number("gloss", 0.0, 1.0)?,
        clear: number("clear", 0.0, 1.0)?,
        refraction: number("refraction", 1.0, 3.0)?.unwrap_or(1.31),
        wet: number("wet", 0.0, 1.0)?,
        glow: number("glow", 0.0, 8.0)?,
        night_glow: number("night_glow", 0.0, 8.0)?,
        ground: match t.get("ground") {
            None => None,
            Some(toml::Value::Integer(g)) if (0..32).contains(g) => u8::try_from(*g).ok(),
            Some(v) => return fail(format!("ground {v} is not a terrain type from 0 to 31")),
        },
        mirror,
    };
    Ok(ManifestMaterial {
        textures,
        base_color,
        normal: picture("normal")?,
        roughness: picture("roughness")?,
        occlusion: picture("occlusion")?,
        height: picture("height")?,
        normal_scale,
        keep_retail_picture: flag("keep_retail_picture")?,
        damp,
        damp_map: picture("damp_map")?,
        metal_map: picture("metal_map")?,
        clear_map: picture("clear_map")?,
        glow_map: picture("glow_map")?,
        damp_floors: flag("damp_floors")?,
        slime: flag("slime")?,
        ice: flag("ice")?,
        rounds: flag("rounds")?,
        void: number("void_depth", 0.05, 50.0)?
            .map(|depth| {
                Ok::<_, ManifestError>(Void {
                    depth,
                    drift: number("void_drift", 0.0, 1.0)?.unwrap_or(0.0),
                    tile: number("void_tile", 0.1, 100.0)?.unwrap_or(3.0),
                    rect: void_rect(t.get("void_rect"))?,
                })
            })
            .transpose()?,
        sheen,
        grit: picture("grit")?,
        grit_repeat,
        matter,
        fingerprints,
        draws_on,
        palettes,
        laid_palettes,
        solid,
        blocks: Vec::new(),
        credit: Credit {
            author: text(t, "author")?.to_owned(),
            tool: text(t, "tool")?.to_owned(),
            license: text(t, "license")?.to_owned(),
        },
    })
}

/// A void's `void_rect`: left, top, width and height within the picture, the whole of it unless
/// named.
#[allow(clippy::cast_possible_truncation)]
fn void_rect(v: Option<&toml::Value>) -> Result<[f32; 4], ManifestError> {
    let bad = || fail("void_rect is not [left, top, width, height] within the picture");
    let Some(v) = v else {
        return Ok([0.0, 0.0, 1.0, 1.0]);
    };
    let Some(a) = v.as_array().filter(|a| a.len() == 4) else {
        return bad();
    };
    let mut r = [0.0f32; 4];
    for (o, v) in r.iter_mut().zip(a) {
        *o = match v {
            toml::Value::Float(f) => *f as f32,
            toml::Value::Integer(i) => *i as f32,
            _ => return bad(),
        };
    }
    let [x, y, w, h] = r;
    if x < 0.0 || y < 0.0 || w <= 0.0 || h <= 0.0 || x + w > 1.0 + 1e-4 || y + h > 1.0 + 1e-4 {
        return bad();
    }
    Ok(r)
}

/// A light a pack gives a retail object.
fn light(t: &toml::Table) -> Result<ManifestLight, ManifestError> {
    let object = object_id(t.get("object").and_then(toml::Value::as_str).unwrap_or(""))?;
    let place = match t.get("where").map(|v| v.as_str()) {
        None => LightPlace::Both,
        Some(Some("outdoors")) => LightPlace::Outdoors,
        Some(Some("indoors")) => LightPlace::Indoors,
        Some(Some("both")) => LightPlace::Both,
        Some(_) => return fail("where is not outdoors, indoors or both"),
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    // Metres, lumens and kelvin from a manifest, well inside both types' range.
    let part = |v: &toml::Value| {
        match v {
            toml::Value::Float(f) => Some(*f as f32),
            toml::Value::Integer(i) => Some(*i as f32),
            _ => None,
        }
        // Finite once narrowed: a manifest's 1e300 is an `f32` infinity.
        .filter(|f| f.is_finite())
    };
    let offset = match t.get("offset") {
        None => [0.0; 3],
        Some(toml::Value::Array(a)) if a.len() == 3 => {
            match (part(&a[0]), part(&a[1]), part(&a[2])) {
                (Some(x), Some(y), Some(z)) => [x, y, z],
                _ => return fail("offset is not three numbers"),
            }
        }
        Some(_) => return fail("offset is not three numbers"),
    };
    let within = |key: &str, lo: f32, hi: f32, otherwise: Option<f32>| match t.get(key) {
        None => otherwise.map_or_else(|| fail(format!("no {key}")), Ok),
        Some(v) => match part(v) {
            Some(v) if (lo..=hi).contains(&v) => Ok(v),
            Some(v) => fail(format!("{key} {v} is not from {lo} to {hi}")),
            None => fail(format!("{key} is not a number")),
        },
    };
    let shadows = match t.get("shadows") {
        None => true,
        Some(v) => match v.as_bool() {
            Some(b) => b,
            None => return fail("shadows is not true or false"),
        },
    };
    let flicker = match t.get("flicker").map(|v| v.as_str()) {
        None | Some(Some("steady")) => LightFlicker::Steady,
        Some(Some("flame")) => LightFlicker::Flame,
        Some(Some("embers")) => LightFlicker::Embers,
        Some(_) => return fail("flicker is not flame, embers or steady"),
    };
    let colour = match t.get("colour") {
        None => None,
        Some(toml::Value::Array(a)) if a.len() == 3 => {
            match (part(&a[0]), part(&a[1]), part(&a[2])) {
                (Some(r), Some(g), Some(b))
                    if [r, g, b].iter().all(|c| (0.0..=1.0).contains(c))
                        && r.max(g).max(b) > 0.0 =>
                {
                    Some([r, g, b])
                }
                _ => return fail("color is not three numbers from 0 to 1, one above 0"),
            }
        }
        Some(_) => return fail("color is not three numbers from 0 to 1, one above 0"),
    };
    Ok(ManifestLight {
        object,
        place,
        offset,
        kelvin: within("kelvin", 1000.0, 12000.0, None)?,
        colour,
        brightness: within("brightness", 0.1, 100_000.0, None)?,
        size: within("size", 0.0, 2.0, Some(0.1))?,
        reach: within("reach", 0.5, 60.0, None)?,
        shadows,
        flicker,
        haze: within("haze", 0.0, 4.0, Some(0.0))?,
        presence: within("presence", 0.0, 1.0, Some(0.0))?,
        gather: within("gather", 0.0, 30.0, Some(0.0))?,
        several: false,
        credit: Credit {
            author: text(t, "author")?.to_owned(),
            tool: text(t, "tool")?.to_owned(),
            license: text(t, "license")?.to_owned(),
        },
    })
}

/// A retail object the wind moves.
fn sway(t: &toml::Table) -> Result<ManifestSway, ManifestError> {
    let object = object_id(t.get("object").and_then(toml::Value::as_str).unwrap_or(""))?;
    let Some(wind) = number(t, "wind")? else {
        return fail("no wind");
    };
    if !(wind > 0.0 && wind <= 2.0) {
        return fail(format!("wind {wind} is not above 0 to 2"));
    }
    Ok(ManifestSway { object, wind })
}

/// A place's waterfalls modelled ahead of time.
fn fall(t: &toml::Table) -> Result<ManifestFall, ManifestError> {
    let file = match t.get("file").and_then(toml::Value::as_str).map(str::trim) {
        Some(p) if inside_the_pack(p) => p.to_owned(),
        _ => return fail("file is not a path inside the pack"),
    };
    Ok(ManifestFall {
        file,
        credit: Credit {
            author: text(t, "author")?.to_owned(),
            tool: text(t, "tool")?.to_owned(),
            license: text(t, "license")?.to_owned(),
        },
    })
}

/// A retail moon a pack draws again.
fn moon(t: &toml::Table) -> Result<ManifestMoon, ManifestError> {
    let object = object_id(t.get("object").and_then(toml::Value::as_str).unwrap_or(""))?;
    if object.0 >> 24 != 0x01 {
        return fail(format!("{:#010X} is not a graphics object", object.0));
    }
    let picture = |key: &str| -> Result<Option<String>, ManifestError> {
        match t.get(key) {
            None => Ok(None),
            Some(v) => match v.as_str().map(str::trim) {
                Some(p) if inside_the_pack(p) => Ok(Some(p.to_owned())),
                _ => fail(format!("{key} is not a path inside the pack")),
            },
        }
    };
    let Some(surface) = picture("surface")? else {
        return fail("no surface");
    };
    Ok(ManifestMoon {
        object,
        surface,
        lights: picture("lights")?,
        clouds: picture("clouds")?,
        credit: Credit {
            author: text(t, "author")?.to_owned(),
            tool: text(t, "tool")?.to_owned(),
            license: text(t, "license")?.to_owned(),
        },
    })
}

/// A row's `weenies`: class ids, none where it names none.
fn weenies_of(t: &toml::Table) -> Result<Vec<u32>, ManifestError> {
    match t.get("weenies") {
        None => Ok(Vec::new()),
        Some(toml::Value::Array(a)) => {
            let mut out = Vec::with_capacity(a.len());
            for v in a {
                match v.as_integer().and_then(|i| u32::try_from(i).ok()) {
                    Some(w) if w > 0 => out.push(w),
                    _ => return fail(format!("weenies: {v} is not a weenie's class id")),
                }
            }
            Ok(out)
        }
        Some(_) => fail("`weenies` is not a list of class ids"),
    }
}

/// A `[[variant.matter]]` table: each word a number from 0 up.
fn matter(t: &toml::Table) -> Result<ManifestMatter, ManifestError> {
    let setup = object_id(t.get("setup").and_then(toml::Value::as_str).unwrap_or(""))?;
    if setup.0 >> 24 != 0x02 {
        return fail(format!("{:#010X} is not a setup (0x02...)", setup.0));
    }
    let word = |key: &str| match number(t, key)? {
        Some(v) if !v.is_finite() || v < 0.0 => fail(format!("{key} {v} is under 0")),
        v => Ok(v),
    };
    Ok(ManifestMatter {
        setup,
        weenies: weenies_of(t)?,
        clear: word("clear")?,
        refraction: word("refraction")?,
        gloss: word("gloss")?,
        glow: word("glow")?,
        sparkle: word("sparkle")?,
        sugar: word("sugar")?,
        colour: colour(t, "colour")?,
        credit: Credit {
            author: text(t, "author")?.to_owned(),
            tool: text(t, "tool")?.to_owned(),
            license: text(t, "license")?.to_owned(),
        },
    })
}

/// A `[[skin]]` table.
fn skin(t: &toml::Table) -> Result<ManifestSkin, ManifestError> {
    let setup = object_id(t.get("setup").and_then(toml::Value::as_str).unwrap_or(""))?;
    if setup.0 >> 24 != 0x02 {
        return fail(format!("{:#010X} is not a setup (0x02...)", setup.0));
    }
    let file = text(t, "file")?;
    if !inside_the_pack(file) {
        return fail(format!("file {file:?} is not a path inside the pack"));
    }
    let hex = |v: &str| {
        let d = v.trim().strip_prefix("0x")?;
        u32::from_str_radix(d, 16).ok()
    };
    let palettes = match t.get("palettes") {
        None => Vec::new(),
        Some(toml::Value::Array(a)) => {
            let mut out = Vec::with_capacity(a.len());
            for v in a {
                match v.as_str().and_then(hex) {
                    Some(id) if id >> 24 == 0x04 => out.push(DataId(id)),
                    _ => return fail(format!("palette {v} is not a palette (0x04...)")),
                }
            }
            out
        }
        Some(_) => return fail("`palettes` is not a list of palette ids"),
    };
    let (mut clips, mut by_animation) = (Vec::new(), Vec::new());
    match t.get("clips") {
        None => {}
        Some(toml::Value::Table(c)) => {
            for (k, v) in c {
                let Some(name) = v.as_str() else {
                    return fail(format!("clip {k} = {v} is not an animation's name"));
                };
                if k.trim().starts_with("0x") {
                    match hex(k) {
                        Some(id) if id >> 24 == 0x03 => {
                            by_animation.push((DataId(id), name.to_owned()));
                        }
                        _ => return fail(format!("{k} is not an animation (0x03...)")),
                    }
                } else if CLIP_SLOTS.contains(&k.as_str()) {
                    clips.push((k.clone(), name.to_owned()));
                } else {
                    return fail(format!("clip {k} is not a slot"));
                }
            }
        }
        Some(_) => return fail("`clips` is not a table of slots and animation names"),
    }
    let jiggle = match t.get("jiggle") {
        None => None,
        Some(toml::Value::Table(j)) => {
            let d = Jiggle::default();
            let at_least = |key: &str, v: Option<f32>, low: f32, or: f32| match v {
                Some(v) if v.is_finite() && v >= low => Ok(v),
                Some(v) => fail(format!("jiggle: {key} {v} is under {low}")),
                None => Ok(or),
            };
            Some(Jiggle {
                stiffness: at_least("stiffness", number(j, "stiffness")?, 1.0, d.stiffness)?,
                damping: at_least("damping", number(j, "damping")?, 0.0, d.damping)?,
                lean: at_least("lean", number(j, "lean")?, 0.0, d.lean)?,
                twist: at_least("twist", number(j, "twist")?, 0.0, d.twist)?,
            })
        }
        Some(_) => return fail("`jiggle` is not a table"),
    };
    let weenies = weenies_of(t)?;
    Ok(ManifestSkin {
        setup,
        file: file.to_owned(),
        palettes,
        clips,
        by_animation,
        weenies,
        jiggle,
        fingerprint: fingerprints_of(t.get("fingerprint"), 1)?.remove(0),
        draws_on: draws_on(t)?,
        credit: Credit {
            author: text(t, "author")?.to_owned(),
            tool: text(t, "tool")?.to_owned(),
            license: text(t, "license")?.to_owned(),
        },
    })
}

/// A `[[variant.cell]]` table, but for its levels; its model known by `model`.
fn cell(t: &toml::Table, model: DataId) -> Result<ManifestCell, ManifestError> {
    let hex = |key: &str, class: u32, what: &str| -> Result<u32, ManifestError> {
        let raw = text(t, key)?;
        raw.strip_prefix("0x")
            .and_then(|d| u32::from_str_radix(d, 16).ok())
            .filter(|v| class == 0 || v >> 24 == class)
            .ok_or_else(|| ManifestError(format!("{key} {raw:?} is not {what}")))
    };
    let cell = hex("cell", 0, "a cell as 0xXXYYCCCC")?;
    if cell & 0xFFFF < 0x100 || cell & 0xFFFF >= 0xFFFE {
        return fail(format!(
            "cell {cell:#010X} is not a dungeon or building cell"
        ));
    }
    let environment = hex("environment", 0x0D, "an environment (0x0D...)")?;
    let shape = match t.get("shape") {
        Some(toml::Value::Integer(i)) => u16::try_from(*i).ok(),
        _ => None,
    }
    .ok_or_else(|| ManifestError("shape is not a cell shape's number".into()))?;
    let hide = match t.get("hide") {
        Some(toml::Value::Array(a)) => a
            .iter()
            .map(|v| {
                v.as_str()
                    .and_then(|e| u32::from_str_radix(e.trim_start_matches("0x"), 16).ok())
                    .filter(|e| e >> 24 == 0x05)
                    .map(DataId)
                    .ok_or_else(|| ManifestError(format!("{v} is not a picture (0x05...)")))
            })
            .collect::<Result<Vec<DataId>, ManifestError>>()?,
        _ => return fail("hide is not a list of pictures"),
    };
    let statics = match t.get("statics") {
        None => Vec::new(),
        Some(toml::Value::Array(a)) => a
            .iter()
            .map(|v| {
                let bad = || ManifestError(format!("{v} is not an object placed in the cell"));
                let o = v.as_table().ok_or_else(bad)?;
                let id = o
                    .get("id")
                    .and_then(toml::Value::as_str)
                    .and_then(|e| u32::from_str_radix(e.trim_start_matches("0x"), 16).ok())
                    .filter(|e| matches!(e >> 24, 0x01 | 0x02))
                    .ok_or_else(bad)?;
                // A small number from a manifest, well inside both types' range.
                #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
                let num = |v: &toml::Value| match v {
                    toml::Value::Float(f) => Some(*f as f32),
                    toml::Value::Integer(i) => Some(*i as f32),
                    _ => None,
                };
                let at: Vec<f32> = match o.get("at") {
                    Some(toml::Value::Array(p)) => p.iter().filter_map(num).collect(),
                    _ => Vec::new(),
                };
                let at: [f32; 3] = at.try_into().map_err(|_| bad())?;
                let turn = o.get("turn").map_or(Some(0.0), num).ok_or_else(bad)?;
                Ok(CellStatic {
                    id: DataId(id),
                    at,
                    turn: turn.to_radians(),
                })
            })
            .collect::<Result<Vec<CellStatic>, ManifestError>>()?,
        Some(_) => return fail("statics is not a list of objects"),
    };
    Ok(ManifestCell {
        cell: DataId(cell),
        environment: DataId(environment),
        shape,
        hide,
        model,
        statics,
    })
}

/// A table's `blocks`: one or more landblocks as `0xXXYY`.
fn landblocks(t: &toml::Table) -> Result<Vec<u16>, ManifestError> {
    match t.get("blocks") {
        Some(toml::Value::Array(a)) if !a.is_empty() => a
            .iter()
            .map(|v| {
                v.as_str()
                    .and_then(|b| u16::from_str_radix(b.trim_start_matches("0x"), 16).ok())
                    .ok_or_else(|| ManifestError(format!("{v} is not a landblock as 0xXXYY")))
            })
            .collect(),
        _ => fail("blocks is not a list of landblocks"),
    }
}

/// A `[[variant.ambience]]` table.
fn ambience(t: &toml::Table) -> Result<ManifestAmbience, ManifestError> {
    let name = text(t, "name")?.to_owned();
    let blocks = landblocks(t)?;
    let replaces = match t.get("replaces") {
        None => Vec::new(),
        Some(toml::Value::Array(a)) => a
            .iter()
            .map(|v| {
                v.as_str()
                    .and_then(|e| u32::from_str_radix(e.trim_start_matches("0x"), 16).ok())
                    .filter(|e| e >> 24 == 0x32)
                    .map(DataId)
                    .ok_or_else(|| ManifestError(format!("{v} is not an emitter (0x32...)")))
            })
            .collect::<Result<Vec<DataId>, ManifestError>>()?,
        Some(_) => return fail("replaces is not a list of emitters"),
    };
    let around = match t.get("around") {
        None => Vec::new(),
        Some(toml::Value::Array(a)) => a
            .iter()
            .map(|v| object_id(v.as_str().unwrap_or("")))
            .collect::<Result<Vec<DataId>, ManifestError>>()?,
        Some(_) => return fail("around is not a list of setups"),
    };
    let reach = ranged(t, "reach", 0.0, 500.0)?.unwrap_or(0.0);
    let outline = ranged(t, "outline", 0.0, 5000.0)?.unwrap_or(0.0);
    let edge = ranged(t, "edge", 0.0, 1000.0)?.unwrap_or(0.0);
    let part = |key: &str| -> Result<Option<&toml::Table>, ManifestError> {
        match t.get(key) {
            None => Ok(None),
            Some(toml::Value::Table(p)) => Ok(Some(p)),
            Some(_) => fail(format!("{key} is not a table")),
        }
    };
    let grey = [MID_GREY; 3];
    let look = AmbienceLook {
        sky: part("sky")?
            .map(|p| -> Result<AmbienceSky, ManifestError> {
                Ok(AmbienceSky {
                    zenith: colour(p, "zenith")?.unwrap_or(grey),
                    horizon: colour(p, "horizon")?.unwrap_or(grey),
                    swirl: ranged(p, "swirl", 0.0, 1.0)?.unwrap_or(0.0),
                })
            })
            .transpose()?,
        clouds: part("clouds")?
            .map(|p| -> Result<_, ManifestError> {
                Ok((
                    ranged(p, "cover", 0.0, 1.0)?.unwrap_or(0.0),
                    colour(p, "colour")?.unwrap_or(grey),
                ))
            })
            .transpose()?,
        fog: part("fog")?
            .map(|p| -> Result<_, ManifestError> {
                Ok((
                    colour(p, "colour")?.unwrap_or(grey),
                    ranged(p, "reach", 10.0, 10_000.0)?.unwrap_or(0.0),
                ))
            })
            .transpose()?,
        light: part("light")?
            .map(|p| -> Result<_, ManifestError> {
                Ok((
                    ranged(p, "dim", 0.0, 1.0)?.unwrap_or(0.0),
                    colour(p, "colour")?.unwrap_or([1.0; 3]),
                ))
            })
            .transpose()?,
        mist: part("mist")?
            .map(|p| -> Result<_, ManifestError> {
                Ok((
                    ranged(p, "density", 0.0, 1.0)?.unwrap_or(0.0),
                    ranged(p, "height", 0.1, 200.0)?.unwrap_or(4.0),
                    colour(p, "colour")?.unwrap_or(grey),
                ))
            })
            .transpose()?,
        glow: part("glow")?
            .map(|p| -> Result<_, ManifestError> {
                Ok((
                    colour(p, "colour")?.unwrap_or([1.0; 3]),
                    ranged(p, "strength", 0.0, 4.0)?.unwrap_or(1.0),
                ))
            })
            .transpose()?,
        grade: part("grade")?
            .map(|p| -> Result<_, ManifestError> {
                Ok((
                    ranged(p, "saturation", 0.0, 2.0)?.unwrap_or(1.0),
                    colour(p, "colour")?.unwrap_or([1.0; 3]),
                    ranged(p, "stops", -4.0, 4.0)?.unwrap_or(0.0),
                ))
            })
            .transpose()?,
        rooms: part("rooms")?
            .map(|p| -> Result<_, ManifestError> {
                let lit = RoomLight::LAMP_LIT;
                Ok(RoomLight {
                    ambient: ranged(p, "ambient", 0.0, 1.0)?.unwrap_or(lit.ambient),
                    between: ranged(p, "between", 0.0, 1.0)?.unwrap_or(lit.between),
                    core: ranged(p, "core", 0.25, 20.0)?.unwrap_or(lit.core),
                    flicker: ranged(p, "flicker", 0.0, 4.0)?.unwrap_or(lit.flicker),
                    sway: ranged(p, "sway", 0.0, 0.2)?.unwrap_or(lit.sway),
                    lamps: ranged(p, "lamps", 0.0, 1.0)?.unwrap_or(lit.lamps),
                })
            })
            .transpose()?,
    };
    Ok(ManifestAmbience {
        name,
        blocks,
        around,
        reach,
        outline,
        edge,
        replaces,
        look,
        credit: Credit {
            author: text(t, "author")?.to_owned(),
            tool: text(t, "tool")?.to_owned(),
            license: text(t, "license")?.to_owned(),
        },
    })
}

/// Mid grey's linear value: an ambience colour of it keeps what it tints as bright as it was.
pub const MID_GREY: f32 = 0.2158605;

/// The number at `key` within `lo..=hi`, if there is one.
fn ranged(t: &toml::Table, key: &str, lo: f32, hi: f32) -> Result<Option<f32>, ManifestError> {
    match number(t, key)? {
        Some(v) if (lo..=hi).contains(&v) => Ok(Some(v)),
        Some(v) => fail(format!("{key} {v} is not from {lo} to {hi}")),
        None => Ok(None),
    }
}

/// The colour `"#RRGGBB"` at `key`, linear, if there is one.
fn colour(t: &toml::Table, key: &str) -> Result<Option<[f32; 3]>, ManifestError> {
    let Some(v) = t.get(key) else {
        return Ok(None);
    };
    let hex = v
        .as_str()
        .and_then(|h| h.strip_prefix('#'))
        .filter(|h| h.len() == 6)
        .and_then(|h| u32::from_str_radix(h, 16).ok());
    let Some(hex) = hex else {
        return fail(format!("{key} is not a color as \"#RRGGBB\""));
    };
    let channel = |shift: u32| {
        let c = f32::from(u8::try_from((hex >> shift) & 0xFF).unwrap_or(0)) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            pyreal_primitives::num::math::powf((c + 0.055) / 1.055, 2.4)
        }
    };
    Ok(Some([channel(16), channel(8), channel(0)]))
}

/// The `[keep]` table: the weenies listed, and whether launchers' holders keep their parts.
fn keep(t: &toml::Table) -> Result<(Vec<u32>, bool), ManifestError> {
    let launchers = match t.get("launchers") {
        None => false,
        Some(toml::Value::Boolean(b)) => *b,
        Some(_) => return fail("keep: `launchers` is not true or false"),
    };
    let weenies = match t.get("weenies") {
        None => Vec::new(),
        Some(toml::Value::Array(a)) => {
            let mut out = Vec::with_capacity(a.len());
            for v in a {
                match v.as_integer().and_then(|i| u32::try_from(i).ok()) {
                    Some(id) if id > 0 => out.push(id),
                    _ => return fail(format!("keep: {v} is not a weenie's class id")),
                }
            }
            out
        }
        Some(_) => return fail("keep: `weenies` is not a list of class ids"),
    };
    Ok((weenies, launchers))
}

/// The number at `key`, whole or not.
fn number(t: &toml::Table, key: &str) -> Result<Option<f32>, ManifestError> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    // A small number from a manifest, well inside both types' range.
    match t.get(key) {
        None => Ok(None),
        Some(toml::Value::Float(f)) => Ok(Some(*f as f32)),
        Some(toml::Value::Integer(i)) => Ok(Some(*i as f32)),
        Some(_) => fail(format!("{key} is not a number")),
    }
}

/// One kind of ground cover and its model, known by `id`.
fn kind_of_cover(
    t: &toml::Table,
    id: DataId,
) -> Result<(ManifestGroundCover, ManifestModel), ManifestError> {
    let grounds = grounds_of(t.get("ground"))?
        .into_iter()
        .map(|g| match g {
            Ground::Type(t) => Ok(t),
            Ground::Road => fail("nothing grows on the road"),
        })
        .collect::<Result<Vec<u8>, ManifestError>>()?;
    let Some(density) = number(t, "density")? else {
        return fail("no density");
    };
    if !(density > 0.0 && density <= 16.0) {
        return fail(format!("density {density} is not above 0 and at most 16"));
    }
    let scale = match t.get("scale") {
        None => (1.0, 1.0),
        Some(toml::Value::Array(a)) => {
            let at = |k: usize| {
                #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
                // A small number from a manifest, well inside both types' range.
                a.get(k).and_then(|v| {
                    v.as_float()
                        .map(|f| f as f32)
                        .or_else(|| v.as_integer().map(|i| i as f32))
                })
            };
            match (a.len(), at(0), at(1)) {
                (2, Some(lo), Some(hi)) => (lo, hi),
                _ => return fail("scale is not two numbers"),
            }
        }
        Some(_) => match number(t, "scale")? {
            Some(s) => (s, s),
            None => return fail("scale is not a number"),
        },
    };
    if !(scale.0 > 0.0 && scale.0 <= scale.1 && scale.1.is_finite()) {
        return fail(format!("scale {scale:?} does not grow from above 0"));
    }
    let steepest = number(t, "steepest")?.unwrap_or(40.0);
    if !(steepest > 0.0 && steepest <= 90.0) {
        return fail(format!("steepest {steepest} is not above 0 and at most 90"));
    }
    let foliage = flag(t, "foliage", true)?;
    let model = model_known_as(t, id, foliage)?;
    if model.lods.iter().any(|l| l.views.is_some()) {
        return fail("a level is pictures of the model, which ground cover does not draw");
    }
    if model
        .lods
        .iter()
        .rfind(|l| !l.shadows_only)
        .is_none_or(|l| l.distance.is_none())
    {
        return fail("its last level names no distance, and it is drawn near the eye alone");
    }
    Ok((
        ManifestGroundCover {
            id,
            grounds,
            density,
            scale,
            steepest,
        },
        model,
    ))
}

/// A Dereth `[[cover]]` table as a `[[ground_cover]]` one: its density from plants per 100 square
/// metres to a square metre, and its `max_slope` (rise a metre across) to `steepest` (degrees).
fn cover_as_ground_cover(t: &toml::Table) -> Result<toml::Table, ManifestError> {
    if t.contains_key("id") {
        return fail("a cover is no retail object's, and names no id");
    }
    if t.get("scale").is_some_and(|v| !v.is_array()) {
        return fail("scale is not two positive numbers, the least first");
    }
    let mut out = t.clone();
    // A cover names terrain types, not a retail record: these mean nothing on it.
    for key in ["category", "fingerprint", "draws_on"] {
        out.remove(key);
    }
    if let Some(d) = number(t, "density")? {
        out.insert("density".into(), toml::Value::Float(f64::from(d) / 100.0));
    }
    let rise = number(t, "max_slope")?.unwrap_or(0.6);
    if !(rise.is_finite() && rise >= 0.0) {
        return fail(format!("max_slope {rise} is not a number from 0"));
    }
    out.remove("max_slope");
    // Level ground alone, where it is 0.
    let degrees = pyreal_primitives::num::math::atan(f64::from(rise)).to_degrees();
    out.insert("steepest".into(), toml::Value::Float(degrees.max(0.01)));
    out.insert(
        "foliage".into(),
        toml::Value::Boolean(flag(t, "foliage", false)?),
    );
    Ok(out)
}

/// The true or false at `key`, `otherwise` where there is none.
fn flag(t: &toml::Table, key: &str, otherwise: bool) -> Result<bool, ManifestError> {
    match t.get(key) {
        None => Ok(otherwise),
        Some(v) => match v.as_bool() {
            Some(b) => Ok(b),
            None => fail(format!("{key} is not true or false")),
        },
    }
}

fn model(t: &toml::Table) -> Result<ManifestModel, ManifestError> {
    let id = object_id(t.get("id").and_then(toml::Value::as_str).unwrap_or(""))?;
    let foliage = flag(t, "foliage", false)?;
    model_known_as(t, id, foliage)
}

/// The model a table describes, its levels and its credit, known by `id`.
fn model_known_as(
    t: &toml::Table,
    id: DataId,
    foliage: bool,
) -> Result<ManifestModel, ManifestError> {
    let credit = Credit {
        author: text(t, "author")?.to_owned(),
        tool: text(t, "tool")?.to_owned(),
        license: text(t, "license")?.to_owned(),
    };
    let Some(levels) = t.get("lod").and_then(toml::Value::as_array) else {
        return fail("no [[model.lod]] level of detail");
    };
    if levels.is_empty() {
        return fail("no [[model.lod]] level of detail");
    }
    let mut lods: Vec<ManifestLod> = Vec::with_capacity(levels.len());
    for (k, l) in levels.iter().enumerate() {
        let Some(l) = l.as_table() else {
            return fail(format!("level {k} is not a table"));
        };
        let file = text(l, "file")?;
        if !inside_the_pack(file) {
            return fail(format!(
                "level {k}'s file {file:?} is not a path inside the pack"
            ));
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        // A distance in metres, well inside both types' range.
        let distance = match l.get("distance") {
            None => None,
            Some(toml::Value::Float(f)) => Some(*f as f32),
            Some(toml::Value::Integer(i)) => Some(*i as f32),
            Some(_) => return fail(format!("level {k}'s distance is not a number")),
        };
        let shadows_only = match l.get("shadows_only") {
            None => false,
            Some(v) => match v.as_bool() {
                Some(b) => b,
                None => return fail(format!("level {k}'s shadows_only is not true or false")),
            },
        };
        if shadows_only && (k == 0 || k + 1 == levels.len()) {
            return fail(format!(
                "level {k} is for the shadows only, and the first and the last level are drawn"
            ));
        }
        // A level for the shadows alone has no distance of its own in the view.
        let distance = distance.filter(|_| !shadows_only);
        if let Some(d) = distance {
            if !(d.is_finite() && d > 0.0) {
                return fail(format!("level {k}'s distance {d} is not a positive number"));
            }
            if let Some(before) = lods
                .iter()
                .rev()
                .find(|p| !p.shadows_only)
                .and_then(|p| p.distance)
            {
                if d <= before {
                    return fail(format!(
                        "level {k}'s distance {d} does not reach past the level before it"
                    ));
                }
            }
        }
        if !shadows_only
            && lods
                .iter()
                .rev()
                .find(|p| !p.shadows_only)
                .is_some_and(|p| p.distance.is_none())
        {
            return fail(format!(
                "a level before level {k} names no distance, and only the last level may leave \
                 it out"
            ));
        }
        let count = |key: &str| -> Result<Option<u32>, ManifestError> {
            match l.get(key) {
                None => Ok(None),
                Some(v) => match v.as_integer().and_then(|n| u32::try_from(n).ok()) {
                    Some(n) if n >= 1 => Ok(Some(n)),
                    _ => fail(format!("level {k}'s {key} is not a whole number from 1")),
                },
            }
        };
        let views = match (count("views")?, count("columns")?) {
            (None, None) => None,
            (None, Some(_)) => return fail(format!("level {k} names columns and no views")),
            (Some(count), columns) => {
                if count < 2 {
                    return fail(format!("level {k} names fewer than two views"));
                }
                Some(Views {
                    count,
                    columns: columns.unwrap_or(count).min(count),
                })
            }
        };
        lods.push(ManifestLod {
            file: file.to_owned(),
            distance,
            views,
            shadows_only,
        });
    }
    let wind = number(t, "wind")?.unwrap_or(if foliage { 1.0 } else { 0.0 });
    if !(0.0..=2.0).contains(&wind) {
        return fail(format!("wind {wind} is not from 0 to 2"));
    }
    let least_scale = number(t, "least_scale")?.unwrap_or(0.0);
    if !(0.0..=10.0).contains(&least_scale) {
        return fail(format!("least_scale {least_scale} is not from 0 to 10"));
    }
    Ok(ManifestModel {
        id,
        lods,
        foliage,
        wind,
        trunk: flag(t, "trunk", false)?,
        far: flag(t, "far", true)?,
        fingerprint: fingerprints_of(t.get("fingerprint"), 1)?.remove(0),
        draws_on: draws_on(t)?,
        alike: false,
        least_scale,
        dated: None,
        bare: false,
        blocks: Vec::new(),
        lights: Vec::new(),
        credit,
    })
}

/// A day of the year: `"MM-DD"`, or `"MM-ddd-N"` with `+K` or `-K` days (`"11-thu-4+1"`).
fn day_of(t: &toml::Table, key: &str) -> Result<Day, ManifestError> {
    let raw = text(t, key)?;
    let bad = || {
        ManifestError(format!(
            "{key} {raw:?} is not a day as \"MM-DD\" or \"MM-thu-4+1\""
        ))
    };
    let (m, rest) = raw.split_once('-').ok_or_else(bad)?;
    let month = m
        .parse::<u8>()
        .ok()
        .filter(|m| (1..=12).contains(m))
        .ok_or_else(bad)?;
    if let Ok(d) = rest.parse::<u8>() {
        return if (1..=31).contains(&d) {
            Ok(Day::Date(month, d))
        } else {
            Err(bad())
        };
    }
    let (name, rest) = rest.split_once('-').ok_or_else(bad)?;
    let weekday = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
        .iter()
        .position(|w| *w == name)
        .and_then(|w| u8::try_from(w).ok())
        .ok_or_else(bad)?;
    let (n, after) = match rest.find(['+', '-']) {
        Some(at) => (
            &rest[..at],
            rest[at..]
                .trim_start_matches('+')
                .parse::<i8>()
                .map_err(|_| bad())?,
        ),
        None => (rest, 0),
    };
    let nth = n
        .parse::<u8>()
        .ok()
        .filter(|n| (1..=5).contains(n))
        .ok_or_else(bad)?;
    if !(-31..=31).contains(&after) {
        return Err(bad());
    }
    Ok(Day::Weekday {
        month,
        weekday,
        nth,
        after,
    })
}

/// A `[[variant.dated]]` table: a model, and where and when it stands in.
fn dated(t: &toml::Table) -> Result<ManifestModel, ManifestError> {
    let mut m = model(t)?;
    let block = t
        .get("block")
        .and_then(toml::Value::as_str)
        .and_then(|b| u16::from_str_radix(b.trim_start_matches("0x"), 16).ok())
        .ok_or_else(|| ManifestError("block is not a landblock as 0xXXYY".to_owned()))?;
    let at = match t
        .get("at")
        .and_then(toml::Value::as_array)
        .map(Vec::as_slice)
    {
        Some([x, y]) => {
            let n = |v: &toml::Value| v.as_float().or_else(|| v.as_integer().map(|i| i as f64));
            match (n(x), n(y)) {
                #[allow(clippy::cast_possible_truncation)] // block metres, 0 to 192
                (Some(x), Some(y)) if (0.0..=192.0).contains(&x) && (0.0..=192.0).contains(&y) => {
                    [x as f32, y as f32]
                }
                _ => return fail("at is not two block meters from 0 to 192"),
            }
        }
        _ => return fail("at is not two block meters from 0 to 192"),
    };
    let within = number(t, "within")?.unwrap_or(2.0);
    if !(0.01..=50.0).contains(&within) {
        return fail(format!("within {within} is not from 0.01 to 50"));
    }
    m.dated = Some(Dated {
        block,
        at,
        within,
        from: day_of(t, "from")?,
        until: day_of(t, "until")?,
    });
    // Its lights, written as [[light]] tables are, their object its own.
    if let Some(list) = t.get("light") {
        let Some(list) = list.as_array() else {
            return fail("light is not a list of [[variant.dated.light]] tables");
        };
        for (i, l) in list.iter().enumerate() {
            let Some(l) = l.as_table() else {
                return fail(format!("light {} is not a table", i + 1));
            };
            let mut l = l.clone();
            l.insert(
                "object".to_owned(),
                toml::Value::String(format!("{:#010X}", m.id.0)),
            );
            m.lights
                .push(light(&l).map_err(|e| ManifestError(format!("light {}: {}", i + 1, e.0)))?);
        }
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PILOT: &str = r#"
[pack]
name = "Pilot"
format = 1

[[model]]
id = "0x02000258"
foliage = true
author = "Someone"
tool = "A generator"
license = "CC0-1.0"

[[model.lod]]
file = "tree/lod0.gltf"
distance = 40.0

[[model.lod]]
file = "tree/lod1.gltf"
distance = 120

[[model.lod]]
file = "tree/lod2.gltf"

[[model]]
id = "0x01000A7E"
author = "Someone"
tool = "A generator"
license = "CC0-1.0"

[[model.lod]]
file = "rock.gltf"
"#;

    const COVER: &str = r#"
[pack]
name = "Meadow"
format = 1

[[model]]
id = "0x02000258"
author = "Someone"
tool = "A generator"
license = "CC0-1.0"

[[model.lod]]
file = "tree.gltf"

[[ground_cover]]
ground = [1, 9]
density = 0.5
scale = [0.8, 1.3]
steepest = 30
author = "Someone"
tool = "A generator"
license = "CC0-1.0"

[[ground_cover.lod]]
file = "grass/lod0.gltf"
distance = 30.0

[[ground_cover.lod]]
file = "grass/lod1.gltf"
distance = 70.0

[[ground_cover]]
ground = 3
density = 1
author = "Someone"
tool = "A generator"
license = "CC0-1.0"

[[ground_cover.lod]]
file = "fern.gltf"
distance = 40.0
"#;

    #[test]
    fn ground_cover_lists_its_kinds_and_each_kinds_model_follows_the_models_for_retail_objects() {
        let m = ArtPackManifest::parse(COVER).expect("reads");
        assert_eq!(m.ground_cover.len(), 2);
        let grass = &m.ground_cover[0];
        assert_eq!(grass.id, DataId(GROUND_COVER_IDS));
        assert_eq!(grass.grounds, [1, 9]);
        assert_eq!(grass.density, 0.5);
        assert_eq!(grass.scale, (0.8, 1.3));
        assert_eq!(grass.steepest, 30.0);
        let fern = &m.ground_cover[1];
        assert_eq!(fern.id, DataId(GROUND_COVER_IDS + 1));
        assert_eq!(fern.grounds, [3]);
        assert_eq!(fern.scale, (1.0, 1.0), "no scale named");
        assert_eq!(fern.steepest, 40.0, "no slope named");
        assert_eq!(m.models.len(), 3);
        assert_eq!(m.models[0].id, DataId(0x0200_0258));
        assert_eq!(m.models[1].id, grass.id);
        assert_eq!(m.models[2].id, fern.id);
        assert!(
            !m.models[0].foliage,
            "a model's foliage is off unless named"
        );
        assert!(m.models[1].foliage, "a plant's is on unless named");
        assert_eq!(m.models[1].lods[1].distance, Some(70.0));
    }

    #[test]
    fn a_model_is_moved_by_the_wind_as_it_asks_and_growth_is_moved_unless_it_says_otherwise() {
        let m = ArtPackManifest::parse(COVER).expect("reads");
        assert_eq!(m.models[0].wind, 0.0, "not growth");
        assert_eq!(m.models[1].wind, 1.0, "growth");
        let still = COVER.replacen("id = \"0x02000258\"", "id = \"0x02000258\"\nwind = 0.5", 1);
        assert_eq!(
            ArtPackManifest::parse(&still).expect("reads").models[0].wind,
            0.5
        );
        let wild = COVER.replacen("id = \"0x02000258\"", "id = \"0x02000258\"\nwind = 3", 1);
        assert!(ArtPackManifest::parse(&wild).is_err());
    }

    #[test]
    fn a_model_has_a_far_picture_unless_it_says_otherwise() {
        let m = ArtPackManifest::parse(COVER).expect("reads");
        assert!(m.models[0].far);
        let low = COVER.replacen("id = \"0x02000258\"", "id = \"0x02000258\"\nfar = false", 1);
        assert!(!ArtPackManifest::parse(&low).expect("reads").models[0].far);
        let bad = COVER.replacen("id = \"0x02000258\"", "id = \"0x02000258\"\nfar = 0", 1);
        assert!(ArtPackManifest::parse(&bad).is_err());
    }

    #[test]
    fn a_model_has_a_drawn_trunk_only_when_it_says_it_is_growth() {
        let m = ArtPackManifest::parse(COVER).expect("reads");
        assert!(!m.models[0].trunk);
        let tree = COVER.replacen(
            "id = \"0x02000258\"",
            "id = \"0x02000258\"\ntrunk = true",
            1,
        );
        assert!(ArtPackManifest::parse(&tree).expect("reads").models[0].trunk);
        let bad = COVER.replacen("id = \"0x02000258\"", "id = \"0x02000258\"\ntrunk = 0", 1);
        assert!(ArtPackManifest::parse(&bad).is_err());
    }

    #[test]
    fn ground_cover_that_cannot_be_drawn_is_refused_and_says_why() {
        for (from, to, why) in [
            ("ground = [1, 9]", r#"ground = ["road"]"#, "road"),
            ("ground = [1, 9]", "ground = [32]", "terrain type"),
            ("density = 0.5", "density = 0", "density"),
            ("density = 0.5", "density = 17", "density"),
            (
                "density = 0.5
",
                "",
                "no density",
            ),
            ("scale = [0.8, 1.3]", "scale = [1.3, 0.8]", "scale"),
            ("scale = [0.8, 1.3]", "scale = [1.3]", "scale"),
            ("steepest = 30", "steepest = 91", "steepest"),
            (
                "distance = 70.0
",
                "",
                "no distance",
            ),
            (
                "distance = 70.0",
                "distance = 70.0
views = 8",
                "pictures",
            ),
        ] {
            let text = COVER.replacen(from, to, 1);
            assert_ne!(text, COVER, "{from}");
            let e = ArtPackManifest::parse(&text).expect_err(why);
            assert!(
                e.0.contains("ground cover 1") && e.0.contains(why),
                "{why}: {e}"
            );
        }
    }

    /// A Dereth `[[cover]]` reads as ground cover in Pyreal's units, after the pack's own kinds.
    #[test]
    fn a_dereth_cover_table_reads_as_ground_cover_in_its_own_units() {
        let text = format!(
            "{COVER}
[[cover]]
ground = [5]
density = 4.0
max_slope = 1.0
category = \"plant\"
author = \"Someone\"
tool = \"A generator\"
license = \"CC0-1.0\"

[[cover.lod]]
file = \"cover/lupins.gltf\"
distance = 40.0
"
        );
        let m = ArtPackManifest::parse(&text).expect("reads");
        assert_eq!(m.ground_cover.len(), 3);
        let lupins = &m.ground_cover[2];
        assert_eq!(lupins.id, DataId(GROUND_COVER_IDS + 2));
        assert_eq!(lupins.grounds, [5]);
        assert!((lupins.density - 0.04).abs() < 1e-6, "4 per 100 m2");
        assert!(
            (lupins.steepest - 45.0).abs() < 1e-3,
            "a rise of 1 is 45 degrees"
        );
        assert_eq!(m.models.last().map(|m| m.id), Some(lupins.id));
        let plain = text.replacen("max_slope = 1.0\n", "", 1);
        let lupins = &ArtPackManifest::parse(&plain).expect("reads").ground_cover[2];
        assert!(
            (lupins.steepest - pyreal_primitives::num::math::atanf(0.6).to_degrees()).abs() < 1e-3
        );
        assert!(
            !m.models.last().is_some_and(|m| m.foliage),
            "foliage off unless named"
        );
        let printed = text.replacen(
            "category = \"plant\"",
            "fingerprint = \"model 0123456789abcdef\"\ndraws_on = \"none\"",
            1,
        );
        assert_eq!(
            ArtPackManifest::parse(&printed)
                .expect("read past")
                .ground_cover
                .len(),
            3
        );
        let level = text.replacen("max_slope = 1.0", "max_slope = 0", 1);
        let lupins = &ArtPackManifest::parse(&level)
            .expect("level ground")
            .ground_cover[2];
        assert!(lupins.steepest > 0.0 && lupins.steepest < 0.1);
        for (from, to, why) in [
            ("max_slope = 1.0", "max_slope = -1", "max_slope"),
            (
                "density = 4.0",
                "density = 4.0\nid = \"0x02000001\"",
                "names no id",
            ),
            ("density = 4.0", "density = 4.0\nscale = 2", "scale"),
        ] {
            let bad = text.replacen(from, to, 1);
            let e = ArtPackManifest::parse(&bad).expect_err(why);
            assert!(e.0.contains("cover 1") && e.0.contains(why), "{e}");
        }
    }

    /// A ground's detail grain and its pebbles switch, with their defaults.
    #[test]
    fn a_ground_names_its_detail_grain_and_whether_pebbles_lie_on_it() {
        let m = ArtPackManifest::parse(GROUND).expect("reads");
        let grass = m.ground(Ground::Type(9)).expect("type 9's");
        assert_eq!(grass.detail, None);
        assert!((grass.detail_size - 1.0).abs() < 1e-6);
        assert!((grass.detail_strength - 1.0).abs() < 1e-6);
        assert!(grass.pebbles);
        let text = GROUND.replacen(
            "size = 4\n",
            "size = 4\ndetail = \"ground/grain.png\"\ndetail_size = 0.5\ndetail_strength = 1.5\npebbles = false\n",
            1,
        );
        let m = ArtPackManifest::parse(&text).expect("reads");
        let grass = m.ground(Ground::Type(9)).expect("type 9's");
        assert_eq!(grass.detail.as_deref(), Some("ground/grain.png"));
        assert!((grass.detail_size - 0.5).abs() < 1e-6);
        assert!((grass.detail_strength - 1.5).abs() < 1e-6);
        assert!(!grass.pebbles);
        let strong = GROUND.replacen("size = 4\n", "size = 4\ndetail_strength = 9\n", 1);
        assert!(ArtPackManifest::parse(&strong).is_ok(), "no upper bound");
        let steep = format!(
            "{GROUND}\n[[steep]]\nground = [1]\nbase_color = \"a.png\"\nsize = 4\npebbles = false\n\
             author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n"
        );
        let e = ArtPackManifest::parse(&steep).expect_err("pebbles on a steep");
        assert!(e.0.contains("steep 1") && e.0.contains("pebbles"), "{e}");
        for (to, why) in [
            ("detail = \"../grain.png\"", "inside the pack"),
            ("detail_size = 0", "detail_size"),
            ("detail_strength = -1", "detail_strength"),
            ("pebbles = 1", "pebbles"),
        ] {
            let text = GROUND.replacen("size = 4\n", &format!("size = 4\n{to}\n"), 1);
            let e = ArtPackManifest::parse(&text).expect_err(why);
            assert!(e.0.contains(why), "{why}: {e}");
        }
    }

    #[test]
    fn a_manifest_lists_each_model_with_its_levels_its_lighting_and_its_credit() {
        let m = ArtPackManifest::parse(PILOT).expect("the pilot manifest reads");
        assert_eq!(m.name, "Pilot");
        assert_eq!(m.models.len(), 2);
        let tree = m.model(DataId(0x0200_0258)).expect("the tree");
        assert!(tree.foliage);
        assert_eq!(
            tree.lods
                .iter()
                .map(|l| (l.file.as_str(), l.distance))
                .collect::<Vec<_>>(),
            [
                ("tree/lod0.gltf", Some(40.0)),
                ("tree/lod1.gltf", Some(120.0)),
                ("tree/lod2.gltf", None),
            ]
        );
        assert_eq!(tree.credit.license, "CC0-1.0");
        let rock = m
            .model(DataId(0x0100_0A7E))
            .expect("a graphics object's model");
        assert!(!rock.foliage, "foliage is off unless the manifest says so");
        assert_eq!(rock.lods.len(), 1);
        assert!(m.model(DataId(0x0200_0001)).is_none());
        assert!(tree.lods.iter().all(|l| l.views.is_none()));
    }

    #[test]
    fn a_level_of_pictures_round_the_model_names_its_views_and_their_rows() {
        let far = PILOT.replacen(
            "file = \"tree/lod2.gltf\"",
            "file = \"tree/far.gltf\"\nviews = 16\ncolumns = 8",
            1,
        );
        let m = ArtPackManifest::parse(&far).expect("reads");
        let tree = m.model(DataId(0x0200_0258)).expect("the tree");
        assert_eq!(
            tree.lods[2].views,
            Some(Views {
                count: 16,
                columns: 8
            })
        );
        // All in one row when it names no columns.
        let one_row = PILOT.replacen(
            "file = \"tree/lod2.gltf\"",
            "file = \"tree/far.gltf\"\nviews = 12",
            1,
        );
        let m = ArtPackManifest::parse(&one_row).expect("reads");
        assert_eq!(
            m.model(DataId(0x0200_0258)).expect("the tree").lods[2].views,
            Some(Views {
                count: 12,
                columns: 12
            })
        );
        for bad in [
            "views = 1",
            "views = 0",
            "views = \"many\"",
            "columns = 4",
            "shadows_only = true",
        ] {
            let text = PILOT.replacen(
                "file = \"tree/lod2.gltf\"",
                &format!("file = \"tree/far.gltf\"\n{bad}"),
                1,
            );
            assert!(ArtPackManifest::parse(&text).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_manifest_that_contradicts_itself_or_leaves_something_out_is_refused() {
        let with = |from: &str, to: &str| {
            assert!(PILOT.contains(from), "{from}");
            ArtPackManifest::parse(&PILOT.replacen(from, to, 1))
        };
        for (from, to) in [
            ("format = 1", "format = 2"),
            ("format = 1", ""),
            ("[pack]", "[box]"),
            ("0x02000258", "0x08000258"),
            ("0x02000258", "02000258"),
            ("0x01000A7E", "0x02000258"),
            ("tree/lod0.gltf", "/tree/lod0.gltf"),
            ("tree/lod0.gltf", "../tree/lod0.gltf"),
            ("tree/lod0.gltf", "C:/tree/lod0.gltf"),
            ("tree/lod0.gltf", "tree\\\\lod0.gltf"),
            ("distance = 120", "distance = 30"),
            ("distance = 120", "distance = -5"),
            ("distance = 40.0", ""),
            ("foliage = true", "foliage = \"yes\""),
            ("license = \"CC0-1.0\"", "license = \"\""),
            ("author = \"Someone\"", ""),
        ] {
            assert!(with(from, to).is_err(), "{from} -> {to}");
        }
        assert!(ArtPackManifest::parse("not toml at all [").is_err());
        let bare = "[pack]\nformat = 1\n[[model]]\nid = \"0x02000001\"\nauthor = \"a\"\n\
                    tool = \"t\"\nlicense = \"l\"\n";
        assert!(
            ArtPackManifest::parse(bare).is_err(),
            "a model with no level of detail"
        );
    }

    /// Each entry is checked for a duplicate among the entries of its own id only, so a manifest of
    /// tens of thousands of materials opens in about the time its text takes to read.
    #[test]
    fn a_manifest_of_many_materials_is_checked_in_linear_time() {
        let mut text = String::from("[pack]\nformat = 1\n");
        for k in 0..60_000u32 {
            text.push_str(&format!(
                "[[material]]\ntexture = \"{:#010X}\"\nbase_color = \"m.png\"\nauthor = \"a\"\ntool = \"t\"\nlicense = \"l\"\n",
                0x0500_0000 + k
            ));
        }
        let t = std::time::Instant::now();
        let read = toml::from_str::<toml::Table>(&text).expect("toml");
        let toml_alone = t.elapsed();
        drop(read);
        let t = std::time::Instant::now();
        let m = ArtPackManifest::parse(&text).expect("reads");
        let all = t.elapsed();
        assert_eq!(m.materials.len(), 60_000);
        assert!(
            all < toml_alone * 4 + std::time::Duration::from_millis(500),
            "{all:?} against {toml_alone:?}"
        );
    }

    #[test]
    fn a_level_for_the_shadows_alone_is_kept_out_of_the_views_distances() {
        let shadows = PILOT.replacen(
            "file = \"tree/lod1.gltf\"\ndistance = 120",
            "file = \"tree/lod1.gltf\"\nshadows_only = true",
            1,
        );
        let m = ArtPackManifest::parse(&shadows).expect("reads");
        let tree = m.model(DataId(0x0200_0258)).expect("the tree");
        assert_eq!(
            tree.lods
                .iter()
                .map(|l| (l.distance, l.shadows_only))
                .collect::<Vec<_>>(),
            [(Some(40.0), false), (None, true), (None, false)]
        );
        // Its distance, when it names one, is not read, and the next level is measured against
        // the one before it.
        let named = PILOT.replacen(
            "file = \"tree/lod1.gltf\"\ndistance = 120",
            "file = \"tree/lod1.gltf\"\ndistance = 10\nshadows_only = true",
            1,
        );
        assert_eq!(
            ArtPackManifest::parse(&named).expect("reads").models[0].lods[1].distance,
            None
        );
        let first = PILOT.replacen("distance = 40.0", "distance = 40.0\nshadows_only = true", 1);
        assert!(ArtPackManifest::parse(&first).is_err(), "the first level");
    }

    #[test]
    fn a_manifest_with_no_models_is_an_empty_pack() {
        let m = ArtPackManifest::parse("[pack]\nformat = 1\n").expect("reads");
        assert!(m.models.is_empty());
        assert_eq!(m.name, "");
    }

    const GROUND: &str = r#"
[pack]
name = "Ground"
format = 1

[[terrain]]
ground = [1, 9]
base_color = "ground/grass_albedo.png"
normal = "ground/grass_normal.png"
height = "ground/grass_height.png"
size = 4
author = "a"
tool = "t"
license = "CC0-1.0"

[[terrain]]
ground = "road"
base_color = "ground/road_albedo.png"
size = 8.5
normal_scale = 0.5
author = "a"
tool = "t"
license = "CC0-1.0"
"#;

    #[test]
    fn a_manifest_lays_a_ground_material_for_each_terrain_type_it_names_and_the_road() {
        let m = ArtPackManifest::parse(GROUND).expect("the ground manifest reads");
        assert!(m.models.is_empty());
        assert_eq!(m.grounds.len(), 2);
        let grass = m.ground(Ground::Type(9)).expect("type 9's material");
        assert_eq!(grass.grounds, [Ground::Type(1), Ground::Type(9)]);
        assert_eq!(grass.normal.as_deref(), Some("ground/grass_normal.png"));
        assert_eq!(grass.roughness, None);
        assert!((grass.size - 4.0).abs() < 1e-6);
        assert!(
            (grass.normal_scale - 1.0).abs() < 1e-6,
            "a full bend unless named"
        );
        let road = m.ground(Ground::Road).expect("the road's material");
        assert!((road.size - 8.5).abs() < 1e-6);
        assert!((road.normal_scale - 0.5).abs() < 1e-6);
        assert!(
            m.ground(Ground::Type(3)).is_none(),
            "an unnamed type keeps retail's"
        );
        for (from, to, why) in [
            ("ground = [1, 9]", "ground = [1, 32]", "not a terrain type"),
            (
                "ground = [1, 9]",
                "ground = [1, \"river\"]",
                "neither a terrain type",
            ),
            (
                "ground = \"road\"",
                "ground = [9]",
                "has a material already",
            ),
            ("size = 4\n", "size = 0\n", "not a positive number"),
            ("size = 4\n", "", "no size"),
            (
                "base_color = \"ground/grass_albedo.png\"",
                "",
                "no base_color",
            ),
            (
                "normal = \"ground/grass_normal.png\"",
                "normal = \"../x.png\"",
                "inside the pack",
            ),
            (
                "license = \"CC0-1.0\"\n\n[[terrain]]",
                "\n[[terrain]]",
                "no license",
            ),
        ] {
            let text = GROUND.replacen(from, to, 1);
            assert_ne!(text, GROUND, "{from}");
            let e = ArtPackManifest::parse(&text).expect_err(why);
            assert!(e.0.contains(why), "{why}: {}", e.0);
        }
    }

    const MATERIALS: &str = r#"
[pack]
name = "Materials"
format = 1

[[material]]
texture = "0x0500287C"
base_color = "materials/wall_albedo.png"
normal = "materials/wall_normal.png"
roughness = "materials/wall_roughness.png"
author = "a"
tool = "t"
license = "CC0-1.0"

[[material]]
texture = ["0x05002752", "0x0500274E"]
base_color = "materials/floor_albedo.png"
normal_scale = 0.5
author = "a"
tool = "t"
license = "CC0-1.0"
"#;

    #[test]
    fn a_steep_material_is_laid_on_its_grounds_steep_slopes_and_not_on_their_flat_ground() {
        let text = format!(
            "{GROUND}\n[[steep]]\nground = [9, 13]\n\
             base_color = \"ground/scrub_steep_albedo.png\"\nsize = 8\n\
             author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n"
        );
        let m = ArtPackManifest::parse(&text).expect("the manifest reads");
        assert_eq!(m.grounds.len(), 3);
        let flat = m.ground(Ground::Type(9)).expect("type 9's material");
        assert!(!flat.steep);
        assert_eq!(flat.base_color, "ground/grass_albedo.png");
        let steep = m
            .steep_ground(Ground::Type(9))
            .expect("type 9's steep material");
        assert!(steep.steep);
        assert_eq!(steep.base_color, "ground/scrub_steep_albedo.png");
        assert!(m.steep_ground(Ground::Type(13)).is_some());
        assert!(
            m.ground(Ground::Type(13)).is_none(),
            "a type with a steep material alone keeps retail's flat ground"
        );
        assert!(m.steep_ground(Ground::Type(1)).is_none());
        let bad = text.replace("ground = [9, 13]", "ground = [9, 40]");
        assert!(ArtPackManifest::parse(&bad).is_err());
        let twice = format!(
            "{text}
[[steep]]
ground = 13
base_color = \"b.png\"
size = 8
author = \"a\"
tool = \"t\"
license = \"CC0-1.0\"
"
        );
        assert!(
            ArtPackManifest::parse(&twice).is_err(),
            "one steep material a type"
        );
    }

    /// A ground may have a material for each era's picture of it, told apart by fingerprint; one
    /// that names none stands for every other picture and nothing may follow it.
    #[test]
    fn a_ground_may_have_a_material_for_each_eras_picture() {
        const HEAD: &str = "[pack]\nformat = 1\n";
        let entry = |print: &str| {
            format!(
                "[[terrain]]\nground = 1\nbase_color = \"g.png\"\nsize = 4\n{print}\
                 author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n"
            )
        };
        let old = "fingerprint = \"picture 128x128 00000000ffffffff\"\n";
        let eor = "fingerprint = \"picture 512x512 ffffffff00000000\"\n";
        let m = ArtPackManifest::parse(&(HEAD.to_owned() + &entry(old) + &entry(eor) + &entry("")))
            .expect("one for each era, then one for any other");
        assert_eq!(m.grounds.len(), 3);
        assert_eq!(
            m.grounds[0].fingerprint,
            Fingerprint::parse("picture 128x128 00000000ffffffff")
        );
        assert!(m.grounds[2].fingerprint.is_none());
        for twice in [entry(old) + &entry(old), entry("") + &entry(old)] {
            let e = ArtPackManifest::parse(&(HEAD.to_owned() + &twice))
                .expect_err("the same picture twice");
            assert!(e.0.contains("has a material already"), "{}", e.0);
        }
    }

    /// An entry for an id another of its kind has may go under `[variant]`, which a reader that
    /// knows no fingerprints skips: it is read after the main entries, by the same rules.
    #[test]
    fn an_eras_variant_is_read_after_the_main_entries_of_its_kind() {
        const HEAD: &str = "[pack]\nformat = 1\n";
        const CREDIT: &str = "author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n";
        let model = |table: &str, print: &str| {
            format!(
                "[[{table}]]\nid = \"0x02000001\"\n{print}{CREDIT}\
                 [[{table}.lod]]\nfile = \"m.gltf\"\n"
            )
        };
        let material = |table: &str, print: &str| {
            format!(
                "[[{table}]]\ntexture = \"0x05000001\"\n{print}base_color = \"m.png\"\n{CREDIT}"
            )
        };
        let (first, other) = (
            "fingerprint = \"model 00000000000000aa\"\n",
            "fingerprint = \"model 00000000000000bb\"\n",
        );
        let (first_picture, other_picture) = (
            "fingerprint = \"picture 512x512 ffffffff00000000\"\n",
            "fingerprint = \"picture 128x128 00000000ffffffff\"\n",
        );
        // Listed first, the variants still follow the main entries.
        let moved = HEAD.to_owned()
            + &model("variant.model", other)
            + &material("variant.material", other_picture)
            + &model("model", first)
            + &material("material", first_picture);
        let m = ArtPackManifest::parse(&moved).expect("each id once in the main tables");
        let flat = HEAD.to_owned()
            + &model("model", first)
            + &model("model", other)
            + &material("material", first_picture)
            + &material("material", other_picture);
        let f = ArtPackManifest::parse(&flat).expect("the layout with no variants");
        assert_eq!(m.models.len(), 2);
        assert_eq!(m.models, f.models);
        assert_eq!(m.materials, f.materials);
        for (text, why) in [
            (
                HEAD.to_owned() + &model("model", first) + &model("variant.model", first),
                "listed twice",
            ),
            (
                HEAD.to_owned() + &model("model", "") + &model("variant.model", other),
                "listed twice",
            ),
            (
                HEAD.to_owned()
                    + &material("material", other_picture)
                    + &material("variant.material", other_picture),
                "has a material already",
            ),
            ("variant = 1\n".to_owned() + HEAD, "not a [variant] table"),
        ] {
            let e = ArtPackManifest::parse(&text).expect_err("a variant the main tables rule out");
            assert!(e.0.contains(why), "{}", e.0);
        }
    }

    /// Another look of an entry goes under [[variant.look]], after an entry of its id and record.
    #[test]
    fn another_look_of_an_entry_follows_it_under_variant() {
        const HEAD: &str = "[pack]\nformat = 1\n";
        let model = |table: &str, print: &str| {
            format!(
                "[[{table}]]\nid = \"0x02000001\"\nfingerprint = \"model 00000000000000{print}\"\n\
                 author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n\
                 [[{table}.lod]]\nfile = \"m.gltf\"\n"
            )
        };
        let text = HEAD.to_owned()
            + &model("variant.look", "aa")
            + &model("model", "aa")
            + &model("variant.look", "aa");
        let m = ArtPackManifest::parse(&text).expect("two looks of the first");
        let looks: Vec<bool> = m.models.iter().map(|m| m.alike).collect();
        assert_eq!(looks, [false, true, true]);
        for text in [
            HEAD.to_owned() + &model("variant.look", "aa"),
            HEAD.to_owned() + &model("model", "aa") + &model("variant.look", "bb"),
        ] {
            let e = ArtPackManifest::parse(&text).expect_err("a look with no entry");
            assert!(e.0.contains("no entry for its record"), "{}", e.0);
        }
    }

    /// A bare-land look is a model of its own beside its id's entry.
    #[test]
    fn a_bare_land_look_is_read_apart_from_its_entry() {
        let m = ArtPackManifest::parse(
            "[pack]\nformat = 1\n[[model]]\nid = \"0x02000BC9\"\nauthor = \"a\"\ntool = \"t\"\n\
             license = \"CC0-1.0\"\n[[model.lod]]\nfile = \"a.gltf\"\n[[variant.bare]]\n\
             id = \"0x02000BC9\"\nauthor = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n\
             [[variant.bare.lod]]\nfile = \"b.gltf\"\n",
        )
        .expect("a bare-land look");
        assert_eq!(
            m.models
                .iter()
                .map(|m| (m.id.0, m.bare, m.lods[0].file.as_str()))
                .collect::<Vec<_>>(),
            vec![
                (0x0200_0BC9, false, "a.gltf"),
                (0x0200_0BC9, true, "b.gltf")
            ]
        );
    }

    /// A local stand-in names its landblocks, needs no other entry of its id, and is refused
    /// without them.
    #[test]
    fn a_local_stand_in_is_read_with_its_landblocks() {
        let local = |blocks: &str| {
            ArtPackManifest::parse(&format!(
                "[pack]\nformat = 1\n[[variant.local]]\nid = \"0x02000183\"\n{blocks}\
                 author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n\
                 [[variant.local.lod]]\nfile = \"m.gltf\"\n"
            ))
        };
        let m = local("blocks = [\"0x0007\", \"0x8A04\"]\n").expect("a local stand-in");
        assert_eq!(
            (
                m.models[0].id.0,
                m.models[0].blocks.clone(),
                m.models[0].bare
            ),
            (0x0200_0183, vec![0x0007, 0x8A04], false)
        );
        assert!(local("").is_err());
        assert!(local("blocks = []\n").is_err());
        assert!(local("blocks = [\"Town\"]\n").is_err());
    }

    /// A local material names its landblocks, follows every other material, may share a picture
    /// with a global one, and is refused beside another for its picture in one of its landblocks.
    #[test]
    fn a_local_material_is_read_with_its_landblocks() {
        let table = |kind: &str, extra: &str| {
            format!(
                "[[{kind}]]\ntexture = \"0x050026F9\"\n{extra}base_color = \"m.png\"\n\
                 author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n"
            )
        };
        let local = |extra: &str| table("variant.local_material", extra);
        let hub = "blocks = [\"0x8A02\"]\n";
        let text = "[pack]\nformat = 1\n".to_owned()
            + &local(hub)
            + &table("material", "")
            + &local("blocks = [\"0x0007\", \"0x8A04\"]\n");
        let m = ArtPackManifest::parse(&text).expect("a global material and two local ones");
        assert_eq!(
            m.materials
                .iter()
                .map(|m| m.blocks.clone())
                .collect::<Vec<_>>(),
            [vec![], vec![0x8A02], vec![0x0007, 0x8A04]]
        );
        assert!(m
            .material(DataId(0x0500_26F9))
            .is_some_and(|m| m.blocks.is_empty()));
        let only = ArtPackManifest::parse(&("[pack]\nformat = 1\n".to_owned() + &local(hub)))
            .expect("a local material alone");
        assert!(only.material(DataId(0x0500_26F9)).is_none());
        for (text, why) in [
            (local(""), "blocks"),
            (local("blocks = []\n"), "blocks"),
            (local("blocks = [\"Hub\"]\n"), "landblock"),
            (
                local(&format!("{hub}palettes = \"0x04000BA3\"\n")),
                "palettes",
            ),
            (
                local(hub) + &local("blocks = [\"0x0007\", \"0x8A02\"]\n"),
                "local material already",
            ),
            (
                local(hub)
                    + &local(&format!(
                        "{hub}fingerprint = \"picture 64x64 ffffffff00000000\"\n"
                    )),
                "local material already",
            ),
        ] {
            let e = ArtPackManifest::parse(&("[pack]\nformat = 1\n".to_owned() + &text))
                .expect_err(&text);
            assert!(e.0.contains(why), "{}", e.0);
        }
        let eras = "[pack]\nformat = 1\n".to_owned()
            + &local(&format!(
                "{hub}fingerprint = \"picture 64x64 ffffffff00000000\"\n"
            ))
            + &local(&format!(
                "{hub}fingerprint = \"picture 128x128 00000000ffffffff\"\n"
            ))
            + &local("blocks = [\"0x0007\"]\n");
        assert!(
            ArtPackManifest::parse(&eras).is_ok(),
            "one for each era, and elsewhere"
        );
    }

    /// A dated stand-in names its block, its place, how near and its days, and needs no other
    /// entry of its id; a span may run over the new year.
    #[test]
    fn a_dated_stand_in_is_read_with_its_place_and_days() {
        let dated = |extra: &str| {
            format!(
                "[pack]\nformat = 1\n[[variant.dated]]\nid = \"0x020012FB\"\n{extra}\
                 author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n\
                 [[variant.dated.lod]]\nfile = \"m.gltf\"\n"
            )
        };
        let m = ArtPackManifest::parse(&dated(
            "block = \"0x72D2\"\nat = [76.32, 188.14]\nfrom = \"12-01\"\nuntil = \"12-30\"\n",
        ))
        .expect("a dated stand-in");
        let d = m.models[0].dated.expect("dated");
        assert_eq!(
            (d.block, d.within, d.from, d.until),
            (0x72D2, 2.0, Day::Date(12, 1), Day::Date(12, 30))
        );
        assert!(
            d.on(2026, 12, 1) && d.on(2026, 12, 30) && !d.on(2026, 12, 31) && !d.on(2026, 11, 30)
        );
        assert!(d.stands_for(0x72D2, [77.0, 189.0]) && !d.stands_for(0x72D2, [80.0, 188.0]));
        assert!(!d.stands_for(0x72D3, [76.32, 188.14]));
        let lit = ArtPackManifest::parse(&format!(
            "{}[[variant.dated.light]]\nkelvin = 2400\nbrightness = 900\nreach = 20.0\n\
             author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n",
            dated("block = \"0x72D2\"\nat = [1, 1]\nfrom = \"12-01\"\nuntil = \"12-30\"\n")
        ))
        .expect("a lit stand-in");
        assert_eq!(lit.models[0].lights.len(), 1);
        assert_eq!(lit.models[0].lights[0].object, DataId(0x0200_12FB));
        assert!(
            lit.lights.is_empty(),
            "its lights are its own, not every spruce's"
        );
        let over = ArtPackManifest::parse(&dated(
            "block = \"0x72D2\"\nat = [1, 1]\nwithin = 0.5\nfrom = \"12-20\"\nuntil = \"01-05\"\n",
        ))
        .expect("over the new year");
        let d = over.models[0].dated.expect("dated");
        assert!(d.on(2026, 12, 31) && d.on(2027, 1, 5) && !d.on(2027, 1, 6) && !d.on(2026, 6, 1));
        // The day after Thanksgiving, the fourth Thursday of November, falls on the 23rd to the 29th.
        let friday = ArtPackManifest::parse(&dated(
            "block = \"0x72D2\"\nat = [1, 1]\nfrom = \"11-thu-4+1\"\nuntil = \"12-30\"\n",
        ))
        .expect("from the day after Thanksgiving");
        let d = friday.models[0].dated.expect("dated");
        assert_eq!(
            d.from,
            Day::Weekday {
                month: 11,
                weekday: 3,
                nth: 4,
                after: 1
            }
        );
        for (year, day) in [
            (2024, 29),
            (2025, 28),
            (2026, 27),
            (2027, 26),
            (2028, 24),
            (2029, 23),
        ] {
            assert_eq!(d.from.in_year(year), (11, day), "{year}");
            assert!(d.on(year, 11, day) && !d.on(year, 11, day - 1), "{year}");
        }
        let across = Day::Weekday {
            month: 1,
            weekday: 0,
            nth: 1,
            after: -4,
        };
        assert_eq!(
            across.in_year(2027),
            (12, 31),
            "four days before the first Monday of 2027"
        );
        for (extra, says) in [
            (
                "at = [1, 1]\nfrom = \"12-01\"\nuntil = \"12-30\"\n",
                "block",
            ),
            (
                "block = \"0x72D2\"\nat = [1, 900]\nfrom = \"12-01\"\nuntil = \"12-30\"\n",
                "at",
            ),
            (
                "block = \"0x72D2\"\nat = [1, 1]\nfrom = \"13-01\"\nuntil = \"12-30\"\n",
                "from",
            ),
            (
                "block = \"0x72D2\"\nat = [1, 1]\nfrom = \"11-thursday-4\"\nuntil = \"12-30\"\n",
                "from",
            ),
            (
                "block = \"0x72D2\"\nat = [1, 1]\nfrom = \"11-thu-6\"\nuntil = \"12-30\"\n",
                "from",
            ),
            (
                "block = \"0x72D2\"\nat = [1, 1]\nfrom = \"12-01\"\n",
                "until",
            ),
        ] {
            let e = ArtPackManifest::parse(&dated(extra)).expect_err(says);
            assert!(e.0.contains(says), "{}", e.0);
        }
    }

    /// A model may name the least scale a server's object is drawn at.
    #[test]
    fn a_model_names_the_least_scale_it_is_drawn_at() {
        let model = |extra: &str| {
            format!(
                "[pack]\nformat = 1\n[[model]]\nid = \"0x02000001\"\n{extra}\
                 author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n\
                 [[model.lod]]\nfile = \"m.gltf\"\n"
            )
        };
        let least =
            |extra: &str| ArtPackManifest::parse(&model(extra)).map(|m| m.models[0].least_scale);
        assert_eq!(least("least_scale = 0.8\n").expect("0.8"), 0.8);
        assert_eq!(least("").expect("none"), 0.0);
        let e = least("least_scale = 11\n").expect_err("too large");
        assert!(e.0.contains("least_scale"), "{}", e.0);
    }

    #[test]
    fn a_manifest_names_a_material_for_each_retail_picture_it_stands_for() {
        let m = ArtPackManifest::parse(MATERIALS).expect("the materials manifest reads");
        assert!(m.models.is_empty() && m.grounds.is_empty());
        assert_eq!(m.materials.len(), 2);
        let wall = m
            .material(DataId(0x0500_287C))
            .expect("the wall's material");
        assert_eq!(wall.base_color, "materials/wall_albedo.png");
        assert_eq!(wall.normal.as_deref(), Some("materials/wall_normal.png"));
        assert_eq!(wall.occlusion, None);
        assert!(
            (wall.normal_scale - 1.0).abs() < 1e-6,
            "a full bend unless named"
        );
        let floor = m
            .material(DataId(0x0500_274E))
            .expect("the floor's material");
        assert_eq!(floor.textures, [DataId(0x0500_2752), DataId(0x0500_274E)]);
        assert!((floor.normal_scale - 0.5).abs() < 1e-6);
        assert!(
            m.material(DataId(0x0500_1CB4)).is_none(),
            "an unnamed picture keeps retail's"
        );
        for (from, to, why) in [
            ("\"0x0500287C\"", "\"0x0800287C\"", "not a texture record"),
            ("\"0x0500287C\"", "\"0500287C\"", "not 0x and hex digits"),
            ("\"0x0500287C\"", "[]", "no texture"),
            (
                "\"0x0500274E\"]",
                "\"0x0500287C\"]",
                "has a material already",
            ),
            (
                "base_color = \"materials/wall_albedo.png\"",
                "",
                "no base_color",
            ),
            (
                "normal = \"materials/wall_normal.png\"",
                "normal = \"/x.png\"",
                "inside the pack",
            ),
            (
                "normal_scale = 0.5",
                "normal_scale = -1",
                "not a number from 0",
            ),
            ("author = \"a\"", "", "no author"),
        ] {
            let text = MATERIALS.replacen(from, to, 1);
            assert_ne!(text, MATERIALS, "{from}");
            let e = ArtPackManifest::parse(&text).expect_err(why);
            assert!(e.0.contains(why), "{why}: {}", e.0);
        }
    }

    /// A material for a retail picture, its base color named and the given `lines` after it.
    fn wall_with(lines: &str) -> String {
        format!(
            "[pack]\nname = \"x\"\nformat = 1\n[[material]]\ntexture = \"0x05000001\"\n\
             base_color = \"b.png\"\nnormal = \"n.png\"\n{lines}\nauthor = \"a\"\ntool = \"t\"\n\
             license = \"CC0-1.0\"\n"
        )
    }

    #[test]
    fn a_solid_material_is_laid_on_untextured_surfaces_of_its_colour() {
        let solid = |lines: &str| {
            format!(
                "[pack]\nname = \"x\"\nformat = 1\n[[solid]]\n{lines}\nbase_color = \"b.png\"\n\
                 author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n"
            )
        };
        let pack = ArtPackManifest::parse(&solid(
            "surface = [\"0x080006F7\", \"0x08000203\"]\ncolour = \"0xFF320000\"\nsize = 0.5",
        ))
        .expect("reads");
        let m = &pack.materials[0];
        assert!(m.textures.is_empty());
        let sd = m.solid.as_ref().expect("a solid");
        assert_eq!(sd.surfaces, [DataId(0x0800_06F7), DataId(0x0800_0203)]);
        assert_eq!((sd.colour, sd.size), (0xFF32_0000, 0.5));
        // A solid names surfaces and a colour, never a picture, and one surface and colour once.
        for bad in [
            "colour = \"0xFF320000\"\nsize = 0.5",
            "surface = \"0x05000001\"\ncolour = \"0xFF320000\"\nsize = 0.5",
            "surface = \"0x080006F7\"\nsize = 0.5",
            "surface = \"0x080006F7\"\ncolour = \"0xFF320000\"",
            "surface = \"0x080006F7\"\ncolour = \"0xFF320000\"\nsize = 0.5\ntexture = \"0x05000001\"",
        ] {
            assert!(ArtPackManifest::parse(&solid(bad)).is_err(), "{bad}");
        }
        let twice = solid("surface = \"0x080006F7\"\ncolour = \"0xFF320000\"\nsize = 0.5");
        let twice = format!("{twice}{}", &twice[twice.find("[[solid]]").unwrap_or(0)..]);
        assert!(ArtPackManifest::parse(&twice).is_err());
    }

    #[test]
    fn a_material_may_shine_as_silk_does() {
        let sheen = |lines: &str| {
            let pack = ArtPackManifest::parse(&wall_with(lines)).expect("reads");
            pack.material(DataId(0x0500_0001)).expect("named").sheen
        };
        assert!((sheen("sheen = 0.6") - 0.6).abs() < 1e-6);
        assert!((sheen("sheen = 1") - 1.0).abs() < 1e-6);
        assert!(sheen("").abs() < 1e-6, "none unless named");
        for bad in ["sheen = 1.5", "sheen = -0.1", "sheen = true"] {
            let e = ArtPackManifest::parse(&wall_with(bad)).expect_err(bad);
            assert!(e.0.contains("sheen"), "{bad}: {}", e.0);
        }
    }

    #[test]
    fn a_material_may_name_the_ground_a_models_surface_is() {
        let ground = |lines: &str| {
            let pack = ArtPackManifest::parse(&wall_with(lines)).expect("reads");
            pack.material(DataId(0x0500_0001))
                .expect("named")
                .matter
                .ground
        };
        assert_eq!(ground("ground = 17"), Some(17));
        assert_eq!(ground("ground = 0"), Some(0));
        assert_eq!(ground(""), None);
        for bad in ["ground = 32", "ground = -1", "ground = \"lake\""] {
            let e = ArtPackManifest::parse(&wall_with(bad)).expect_err(bad);
            assert!(e.0.contains("ground"), "{bad}: {}", e.0);
        }
    }

    #[test]
    fn a_material_may_glow_always_or_by_night_alone() {
        let matter = |lines: &str| {
            let pack = ArtPackManifest::parse(&wall_with(lines)).expect("reads");
            pack.material(DataId(0x0500_0001)).expect("named").matter
        };
        let lamp = matter("glow = 1.5");
        assert_eq!((lamp.glow, lamp.night_glow), (Some(1.5), None));
        assert!(!lamp.is_plain());
        let window = matter("night_glow = 2");
        assert_eq!((window.glow, window.night_glow), (None, Some(2.0)));
        assert!(!window.is_plain());
        assert!(matter("").is_plain(), "none unless named");
        for bad in ["glow = 9", "night_glow = -1", "night_glow = true"] {
            let e = ArtPackManifest::parse(&wall_with(bad)).expect_err(bad);
            assert!(e.0.contains("glow"), "{bad}: {}", e.0);
        }
    }

    #[test]
    fn a_material_may_keep_the_retail_picture_and_its_base_color_is_only_a_fallback() {
        let pack = ArtPackManifest::parse(&wall_with(
            "keep_retail_picture = true\nheight = \"h.png\"\ndamp = 0.8",
        ))
        .expect("reads");
        let m = pack.material(DataId(0x0500_0001)).expect("named");
        assert!(m.keep_retail_picture);
        assert_eq!(
            m.base_color, "b.png",
            "still named, for a reader without relief"
        );
        assert_eq!(m.height.as_deref(), Some("h.png"));
        assert!((m.damp - 0.8).abs() < 1e-6);
        let plain = ArtPackManifest::parse(&wall_with("")).expect("reads");
        let m = plain.material(DataId(0x0500_0001)).expect("named");
        assert!(!m.keep_retail_picture && m.height.is_none() && m.damp == 0.0);
        assert!(!m.slime && !m.ice && !m.rounds);
        // The base color is required all the same.
        let bare = wall_with("keep_retail_picture = true").replace("base_color = \"b.png\"\n", "");
        let e = ArtPackManifest::parse(&bare).expect_err("no base_color");
        assert!(e.0.contains("no base_color"), "{}", e.0);
        for bad in [
            "keep_retail_picture = 1",
            "damp = 2",
            "slime = \"yes\"",
            "ice = 0",
            "rounds = 1",
            "height = \"../h.png\"",
        ] {
            assert!(ArtPackManifest::parse(&wall_with(bad)).is_err(), "{bad}");
        }
        let film = ArtPackManifest::parse(&wall_with("slime = true\nice = true\nrounds = true"))
            .expect("reads");
        let m = film.material(DataId(0x0500_0001)).expect("named");
        assert!(m.slime && m.ice && m.rounds);
    }

    #[test]
    fn a_material_may_say_where_it_is_wet_and_be_wet_on_floors() {
        let pack = ArtPackManifest::parse(&wall_with("damp_map = \"w.png\"\ndamp_floors = true"))
            .expect("reads");
        let m = pack.material(DataId(0x0500_0001)).expect("named");
        assert_eq!(
            (m.damp_map.as_deref(), m.damp_floors),
            (Some("w.png"), true)
        );
        let plain = ArtPackManifest::parse(&wall_with("")).expect("reads");
        let m = plain.material(DataId(0x0500_0001)).expect("named");
        assert_eq!((m.damp_map.as_deref(), m.damp_floors), (None, false));
        assert!(ArtPackManifest::parse(&wall_with("damp_floors = 1")).is_err());
        assert!(ArtPackManifest::parse(&wall_with("damp_map = \"../w.png\"")).is_err());
    }

    #[test]
    fn a_clear_map_names_where_a_clear_material_is_clear() {
        let pack = ArtPackManifest::parse(&wall_with("clear = 0.6\nclear_map = \"c.png\""))
            .expect("reads");
        let m = pack.material(DataId(0x0500_0001)).expect("named");
        assert_eq!(
            (m.clear_map.as_deref(), m.matter.clear),
            (Some("c.png"), Some(0.6))
        );
        let plain = ArtPackManifest::parse(&wall_with("clear = 0.6")).expect("reads");
        let m = plain.material(DataId(0x0500_0001)).expect("named");
        assert_eq!(m.clear_map, None);
        assert!(ArtPackManifest::parse(&wall_with("clear_map = \"../c.png\"")).is_err());
    }

    #[test]
    fn a_glow_map_names_where_a_material_glows_and_glow_scales_it() {
        let glows = |line: &str| {
            ArtPackManifest::parse(&wall_with(line)).map(|p| {
                let m = p.material(DataId(0x0500_0001)).expect("named");
                (m.glow_map.clone(), m.matter.glow)
            })
        };
        let map = Some("g.png".to_owned());
        assert_eq!(
            glows("glow_map = \"g.png\"\nglow = 2").expect("reads"),
            (map.clone(), Some(2.0))
        );
        assert_eq!(glows("glow_map = \"g.png\"").expect("reads"), (map, None));
        assert_eq!(glows("glow = 2").expect("reads"), (None, Some(2.0)));
        assert!(glows("glow_map = \"../g.png\"").is_err());
        assert!(glows("glow_map = 1").is_err());
    }

    #[test]
    fn a_void_names_how_deep_its_picture_lies_and_how_fast_it_drifts() {
        let void = |line: &str| {
            ArtPackManifest::parse(&wall_with(line))
                .map(|p| p.material(DataId(0x0500_0001)).expect("named").void)
        };
        assert_eq!(
            void("void_depth = 15\nvoid_drift = 0.01\nvoid_tile = 2\nvoid_rect = [0, 0.2, 1, 0.8]")
                .expect("reads"),
            Some(Void {
                depth: 15.0,
                drift: 0.01,
                tile: 2.0,
                rect: [0.0, 0.2, 1.0, 0.8]
            })
        );
        assert_eq!(
            void("void_depth = 2.5").expect("reads"),
            Some(Void {
                depth: 2.5,
                drift: 0.0,
                tile: 3.0,
                rect: [0.0, 0.0, 1.0, 1.0]
            })
        );
        assert_eq!(void("").expect("reads"), None);
        // A drift alone says nothing.
        assert_eq!(void("void_drift = 0.01").expect("reads"), None);
        assert!(void("void_depth = 0").is_err());
        assert!(void("void_depth = 5\nvoid_drift = 2").is_err());
        assert!(void("void_depth = 5\nvoid_tile = 0").is_err());
        assert!(void("void_depth = 5\nvoid_rect = [0, 0.5, 1, 0.6]").is_err());
        assert!(void("void_depth = 5\nvoid_rect = [0, 0, 1]").is_err());
    }

    #[test]
    fn a_mirror_names_its_colour_and_is_a_metal() {
        let mirror = |line: &str| {
            ArtPackManifest::parse(&wall_with(line)).map(|p| {
                let m = p.material(DataId(0x0500_0001)).expect("named");
                (m.matter.mirror, m.matter.metal)
            })
        };
        assert_eq!(
            mirror("mirror = \"tinted\"").expect("reads"),
            (Some(Mirror::Tinted), Some(1.0))
        );
        assert_eq!(
            mirror("mirror = \"plain\"\nbrighten = 2").expect("reads"),
            (Some(Mirror::Plain), Some(2.0))
        );
        assert_eq!(mirror("gloss = 0.5").expect("reads"), (None, None));
        assert!(mirror("mirror = \"gold\"").is_err());
        assert!(mirror("mirror = true").is_err());
    }

    #[test]
    fn a_metal_map_makes_a_metal_where_it_says() {
        let pack = ArtPackManifest::parse(&wall_with("metal_map = \"m.png\"\nbrighten = 3"))
            .expect("reads");
        let m = pack.material(DataId(0x0500_0001)).expect("named");
        assert_eq!(
            (m.metal_map.as_deref(), m.matter.metal),
            (Some("m.png"), Some(3.0))
        );
        let plain = ArtPackManifest::parse(&wall_with("brighten = 3")).expect("reads");
        let m = plain.material(DataId(0x0500_0001)).expect("named");
        assert_eq!((m.metal_map.as_deref(), m.matter.metal), (None, None));
        assert!(ArtPackManifest::parse(&wall_with("metal_map = \"../m.png\"")).is_err());
    }

    #[test]
    fn a_material_may_name_a_grit_and_how_often_it_repeats() {
        let pack = ArtPackManifest::parse(&wall_with("grit = \"g.png\"\ngrit_repeat = [3, 4.5]"))
            .expect("reads");
        let m = pack.material(DataId(0x0500_0001)).expect("named");
        assert_eq!(m.grit.as_deref(), Some("g.png"));
        assert_eq!(m.grit_repeat, [3.0, 4.5]);
        let plain = ArtPackManifest::parse(&wall_with("")).expect("reads");
        let m = plain.material(DataId(0x0500_0001)).expect("named");
        assert_eq!((m.grit.as_deref(), m.grit_repeat), (None, [1.0, 1.0]));
        assert!(ArtPackManifest::parse(&wall_with("grit_repeat = [0, 1]")).is_err());
        assert!(ArtPackManifest::parse(&wall_with("grit_repeat = [1]")).is_err());
        assert!(ArtPackManifest::parse(&wall_with("grit = \"../g.png\"")).is_err());
    }

    const LIGHTS: &str = r#"
[pack]
name = "Lamps"
format = 1

[[light]]
object = "0x0200069D"
where = "outdoors"
kelvin = 1600
brightness = 800
reach = 12
flicker = "flame"
haze = 0.8
presence = 1
author = "Someone"
tool = "By hand"
license = "CC0-1.0"

[[light]]
object = "0x0200069D"
where = "indoors"
kelvin = 2700
brightness = 40
reach = 4.5
author = "Someone"
tool = "By hand"
license = "CC0-1.0"
"#;

    #[test]
    fn a_light_is_given_to_its_object_where_it_stands() {
        let m = ArtPackManifest::parse(LIGHTS).expect("reads");
        let outside = m.light(DataId(0x0200_069D), true).expect("outdoors");
        assert_eq!(outside.flicker, LightFlicker::Flame);
        assert!((outside.reach - 12.0).abs() < 1e-6 && outside.shadows);
        let inside = m.light(DataId(0x0200_069D), false).expect("indoors");
        assert!((inside.kelvin - 2700.0).abs() < 1e-6);
        assert_eq!(inside.flicker, LightFlicker::Steady);
        assert!((inside.size - 0.1).abs() < 1e-6 && inside.haze == 0.0 && inside.gather == 0.0);
        assert!(m.light(DataId(0x0200_069E), true).is_none());
    }

    #[test]
    fn a_light_that_says_too_little_or_claims_a_place_twice_is_refused() {
        let twice = LIGHTS.replace("where = \"indoors\"", "where = \"both\"");
        assert!(ArtPackManifest::parse(&twice).is_err());
        let cold = LIGHTS.replace("kelvin = 1600", "kelvin = 300");
        assert!(ArtPackManifest::parse(&cold).is_err());
        let dark = LIGHTS.replace("brightness = 800\n", "");
        assert!(ArtPackManifest::parse(&dark).is_err());
        let odd = LIGHTS.replace("flicker = \"flame\"", "flicker = \"strobe\"");
        assert!(ArtPackManifest::parse(&odd).is_err());
        let grey = LIGHTS.replace("kelvin = 2700", "kelvin = 2700\ncolour = [0, 0, 0]");
        assert!(ArtPackManifest::parse(&grey).is_err());
    }

    /// Several coloured lights for one object go under [variant], beside its one [[light]].
    #[test]
    fn several_coloured_lights_for_an_object_go_under_variant() {
        let bulb = |colour: &str| {
            format!(
                "\n[[variant.light]]\nobject = \"0x0200069D\"\noffset = [0.3, 0, 1]\nkelvin = 3000\n\
                 colour = {colour}\nbrightness = 20\nreach = 2.0\nauthor = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n"
            )
        };
        let text = LIGHTS.to_owned() + &bulb("[1, 0.1, 0.1]") + &bulb("[0.1, 1, 0.2]");
        let m = ArtPackManifest::parse(&text).expect("two coloured lights beside the [[light]]s");
        let several: Vec<_> = m.lights.iter().filter(|l| l.several).collect();
        assert_eq!(several.len(), 2);
        assert_eq!(several[0].colour, Some([1.0, 0.1, 0.1]));
        assert!(m
            .lights
            .iter()
            .filter(|l| !l.several)
            .all(|l| l.colour.is_none()));
    }

    const SWAYS: &str = r#"
[pack]
name = "Flowers"
format = 1

[[sway]]
object = "0x02000A37"
wind = 0.8

[[sway]]
object = "0x02000B2F"
wind = 1
"#;

    #[test]
    fn a_retail_object_is_given_the_wind_with_no_model() {
        let m = ArtPackManifest::parse(SWAYS).expect("reads");
        assert!(m.models.is_empty());
        assert_eq!(m.sway(DataId(0x0200_0A37)), Some(0.8));
        assert_eq!(m.sway(DataId(0x0200_0B2F)), Some(1.0));
        assert_eq!(m.sway(DataId(0x0200_0B2E)), None);
        let twice = SWAYS.replace("0x02000B2F", "0x02000A37");
        assert!(ArtPackManifest::parse(&twice).is_err());
        for wind in ["wind = 0", "wind = 2.5", "wind = \"lots\"", ""] {
            assert!(ArtPackManifest::parse(&SWAYS.replace("wind = 0.8", wind)).is_err());
        }
    }

    /// A number finite in the manifest but past `f32`'s range is refused, not read as infinity.
    #[test]
    fn a_number_too_large_for_a_float_is_refused() {
        let far = LIGHTS.replace(
            "where = \"indoors\"",
            "where = \"indoors\"\noffset = [1e300, 0, 0]",
        );
        assert!(ArtPackManifest::parse(&far).is_err());
        assert!(
            ArtPackManifest::parse(&wall_with("grit = \"g.png\"\ngrit_repeat = [1e300, 1]"))
                .is_err()
        );
    }

    const MOONS: &str = r#"
[pack]
name = "Moons"
format = 1

[[moon]]
object = "0x01001F6A"
surface = "sky/albarel_surface.png"
lights = "sky/albarel_lights.png"
clouds = "sky/albarel_clouds.png"
author = "Someone"
tool = "By hand"
license = "CC0-1.0"

[[moon]]
object = "0x01001F67"
surface = "sky/rezarel_surface.png"
author = "Someone"
tool = "By hand"
license = "CC0-1.0"
"#;

    #[test]
    fn a_moon_names_its_ball_pictures_and_refuses_what_is_not_one() {
        let m = ArtPackManifest::parse(MOONS).expect("reads");
        assert_eq!(m.moons.len(), 2);
        assert_eq!(m.moons[0].object, DataId(0x0100_1F6A));
        assert_eq!(m.moons[0].lights.as_deref(), Some("sky/albarel_lights.png"));
        assert!(m.moons[1].lights.is_none(), "no lights unless named");
        assert_eq!(m.moons[0].clouds.as_deref(), Some("sky/albarel_clouds.png"));
        assert!(m.moons[1].clouds.is_none(), "no clouds unless named");
        for (from, to, why) in [
            ("\"0x01001F67\"", "\"0x02001F67\"", "not a graphics object"),
            ("\"0x01001F67\"", "\"0x01001F6A\"", "listed twice"),
            ("surface = \"sky/rezarel_surface.png\"\n", "", "no surface"),
            (
                "\"sky/albarel_lights.png\"",
                "\"../x.png\"",
                "inside the pack",
            ),
        ] {
            let e = ArtPackManifest::parse(&MOONS.replacen(from, to, 1)).expect_err(why);
            assert!(e.0.contains(why), "{why}: {}", e.0);
        }
    }

    /// A pack of two materials for one picture, the lines after each `texture`.
    fn two_walls(first: &str, second: &str) -> String {
        let wall = |lines: &str| {
            format!(
                "[[material]]\ntexture = \"0x05000001\"\n{lines}\nbase_color = \"b.png\"\n\
                 author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n"
            )
        };
        format!(
            "[pack]\nname = \"x\"\nformat = 1\n{}{}",
            wall(first),
            wall(second)
        )
    }

    #[test]
    fn a_picture_may_have_a_material_for_each_era_told_apart_by_fingerprint() {
        let eor = "fingerprint = \"picture 128x128 00000000ffffffff\"";
        let old = "fingerprint = \"picture 64x64 ffffffff00000000\"";
        let m = ArtPackManifest::parse(&two_walls(eor, old)).expect("reads");
        assert_eq!(m.materials.len(), 2);
        assert_eq!(
            m.materials[1].fingerprints,
            [Fingerprint::parse("picture 64x64 ffffffff00000000")]
        );
        // One naming none after one that names one draws on every other record; before it, it
        // would leave the second never drawn.
        assert!(ArtPackManifest::parse(&two_walls(eor, "")).is_ok());
        for (first, second) in [(eor, eor), ("", old)] {
            let e = ArtPackManifest::parse(&two_walls(first, second)).expect_err(first);
            assert!(e.0.contains("has a material already"), "{}", e.0);
        }
    }

    #[test]
    fn an_entry_names_which_records_it_draws_on() {
        let on = |lines: &str| {
            ArtPackManifest::parse(&wall_with(lines))
                .map(|m| m.materials[0].draws_on)
                .map_err(|e| e.0)
        };
        assert_eq!(on(""), Ok(DrawsOn::Matching));
        assert_eq!(on("draws_on = \"any\""), Ok(DrawsOn::Any));
        assert_eq!(on("draws_on = \"none\""), Ok(DrawsOn::Nothing));
        assert!(on("draws_on = \"some\"").is_err());
        assert!(on("fingerprint = \"picture 64\"").is_err());
        assert!(
            on("fingerprint = [\"model 0123456789abcdef\", \"model 0123456789abcdef\"]").is_err()
        );

        let made = Fingerprint::Model(1);
        assert!(DrawsOn::Matching.draws(Some(&made), Some(&made)));
        assert!(!DrawsOn::Matching.draws(Some(&made), Some(&Fingerprint::Model(2))));
        assert!(
            DrawsOn::Matching.draws(None, Some(&made)),
            "one naming none draws on any"
        );
        assert!(
            DrawsOn::Matching.draws(Some(&made), None),
            "an unknown record is drawn on"
        );
        assert!(DrawsOn::Any.draws(Some(&made), Some(&Fingerprint::Model(2))));
        assert!(!DrawsOn::Nothing.draws(None, None));
    }

    #[test]
    fn one_picture_may_have_a_material_for_each_palette_it_is_drawn_in() {
        let copper = "palettes = [\"0x04000BA1\", \"0x04000B9F\"]";
        let ice = "palettes = \"0x04000BA3\"";
        let m = ArtPackManifest::parse(&two_walls(copper, ice)).expect("reads");
        assert_eq!(
            m.materials[0].palettes,
            [DataId(0x0400_0BA1), DataId(0x0400_0B9F)]
        );
        assert_eq!(m.materials[1].palettes, [DataId(0x0400_0BA3)]);
        for (first, second) in [(copper, copper), ("", ice), (copper, "")] {
            let e = ArtPackManifest::parse(&two_walls(first, second)).expect_err(first);
            assert!(e.0.contains("has a material already"), "{}", e.0);
        }
        assert!(ArtPackManifest::parse(&wall_with("palettes = \"0x05000001\"")).is_err());
    }

    /// A material laid where a look lays the picture's own palette stands beside the one for that
    /// palette as the picture's own; two laid for one palette do not.
    #[test]
    fn a_palette_a_look_lays_is_apart_from_the_pictures_own() {
        let own = "palettes = \"0x04000BEF\"";
        let laid = "palettes = \"0x04000BF3\"\nlaid_palettes = \"0x04000BEF\"";
        let m = ArtPackManifest::parse(&two_walls(own, laid)).expect("reads");
        assert_eq!(m.materials[1].laid_palettes, [DataId(0x0400_0BEF)]);
        assert!(m.materials[0].laid_palettes.is_empty());
        let only_laid = "laid_palettes = \"0x04000BEF\"";
        assert!(ArtPackManifest::parse(&two_walls(own, only_laid)).is_ok());
        let e = ArtPackManifest::parse(&two_walls(laid, only_laid)).expect_err("two laid");
        assert!(e.0.contains("has a material already"), "{}", e.0);
    }

    /// A `[[skin]]` names its setup, file, palettes and clips; a setup has one body naming no
    /// palettes, and an object's palettes pick among its bodies.
    #[test]
    fn a_skin_names_its_setup_file_palettes_and_clips() {
        let row = |extra: &str| {
            format!(
                "\n[[skin]]\nsetup = \"0x02000001\"\nfile = \"human/body.gltf\"\n{extra}\n\
                 author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n"
            )
        };
        let text = format!(
            "{PILOT}{}{}",
            row("palettes = [\"0x04001A2B\"]\nclips = { idle = \"Idle\", run = \"Run\", \"0x03000044\" = \"Old\" }"),
            row("")
        );
        let m = ArtPackManifest::parse(&text).expect("reads");
        assert_eq!(m.skins.len(), 2);
        let red = &m.skins[0];
        assert_eq!(red.palettes, [DataId(0x0400_1A2B)]);
        assert!(red.clips.contains(&("run".to_owned(), "Run".to_owned())));
        assert_eq!(red.by_animation, [(DataId(0x0300_0044), "Old".to_owned())]);
        let human = DataId(0x0200_0001);
        assert!(std::ptr::eq(
            m.skin_for(human, None, &[DataId(0x0400_1A2B)], 0).unwrap(),
            red
        ));
        assert!(std::ptr::eq(
            m.skin_for(human, None, &[], 0).unwrap(),
            &m.skins[1]
        ));
        assert!(m.skin_for(DataId(0x0200_0002), None, &[], 0).is_none());
        for bad in [
            row("clips = { swim = \"Swim\" }"),
            row("palettes = [\"0x02000001\"]"),
            format!("{}{}", row(""), row("")),
            row("").replace("0x02000001", "0x01000001"),
            row("").replace("human/body.gltf", "../body.gltf"),
        ] {
            assert!(
                ArtPackManifest::parse(&format!("{PILOT}{bad}")).is_err(),
                "{bad}"
            );
        }
    }

    /// A body under `[variant]` is read after the `[[skin]]` tables, and two for one setup and
    /// record are refused wherever they are listed.
    #[test]
    fn a_body_under_variant_is_read_after_the_bodies() {
        let row = |table: &str, setup: &str| {
            format!(
                "\n[[{table}]]\nsetup = \"{setup}\"\nfile = \"knath/crystal.gltf\"\n\
                 author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n"
            )
        };
        let text = format!(
            "{PILOT}{}{}",
            row("variant.skin", "0x020004AF"),
            row("skin", "0x02000001")
        );
        let m = ArtPackManifest::parse(&text).expect("reads");
        assert_eq!(m.skins.len(), 2);
        assert_eq!(
            m.skins[0].setup,
            DataId(0x0200_0001),
            "the main table first"
        );
        assert_eq!(m.skins[1].setup, DataId(0x0200_04AF));
        let twice = format!(
            "{PILOT}{}{}",
            row("skin", "0x020004AF"),
            row("variant.skin", "0x020004AF")
        );
        assert!(ArtPackManifest::parse(&twice).is_err());
    }

    /// A remade cell names its cell, shape and the pictures it hides (none to add its model alone),
    /// and its model joins the pack's models under a number of its own; a second entry for the
    /// same cell and shape, a picture that is not one, or a cell that is outdoors is refused.
    #[test]
    fn a_remade_cell_reads_its_cell_shape_pictures_and_model() {
        let cell = |cell: &str, hide: &str| {
            format!(
                "\n[[variant.cell]]\ncell = \"{cell}\"\nenvironment = \"0x0D0000CA\"\nshape = 2\n\
                 hide = [{hide}]\nauthor = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n\
                 [[variant.cell.lod]]\nfile = \"cells/vault.gltf\"\n"
            )
        };
        let text = format!("{PILOT}{}", cell("0x00070143", "\"0x05002EAC\""));
        let m = ArtPackManifest::parse(&text).expect("reads");
        let c = &m.cells[0];
        assert_eq!(
            (c.cell, c.environment, c.shape, c.hide.clone(), c.model),
            (
                DataId(0x0007_0143),
                DataId(0x0D00_00CA),
                2,
                vec![DataId(0x0500_2EAC)],
                DataId(CELL_MODEL_IDS)
            )
        );
        let model = m.model(c.model).expect("its model");
        assert_eq!(model.lods[0].file, "cells/vault.gltf");
        let added = ArtPackManifest::parse(&format!("{PILOT}{}", cell("0x00070144", "")))
            .expect("an empty hide reads");
        assert!(added.cells[0].hide.is_empty());
        assert!(added.cells[0].statics.is_empty());
        let torch = cell("0x00070145", "").replace(
            "hide = []\n",
            "hide = []\nstatics = [{ id = \"0x020001E5\", at = [2.0, -1.5, 1], turn = 180 }]\n",
        );
        let lit = ArtPackManifest::parse(&format!("{PILOT}{torch}")).expect("statics read");
        let s = &lit.cells[0].statics[0];
        assert_eq!((s.id, s.at), (DataId(0x0200_01E5), [2.0, -1.5, 1.0]));
        assert!((s.turn - std::f32::consts::PI).abs() < 1e-5);
        let wrong = torch.replace("0x020001E5", "0x0500001E");
        assert!(ArtPackManifest::parse(&format!("{PILOT}{wrong}")).is_err());
        for bad in [
            format!(
                "{PILOT}{}{}",
                cell("0x00070143", "\"0x05002EAC\""),
                cell("0x00070143", "\"0x05002EAB\"")
            ),
            format!("{PILOT}{}", cell("0x00070143", "\"0x0800016F\"")),
            format!("{PILOT}{}", cell("0x00070012", "\"0x05002EAC\"")),
        ] {
            assert!(ArtPackManifest::parse(&bad).is_err(), "{bad}");
        }
    }

    /// An ambience names its landblocks, edge, the emitters it stands in for and its look; a part
    /// it leaves out is `None`, and a colour reads as linear.
    #[test]
    fn an_ambience_reads_its_blocks_edge_and_look() {
        let text = format!(
            "{PILOT}\n[[variant.ambience]]\nname = \"Gloom\"\nblocks = [\"0x482E\", \"0x482F\"]\n\
             around = [\"0x020016AD\"]\nreach = 30\noutline = 60\nedge = 96\nreplaces = [\"0x32000923\"]\n\
             sky = {{ zenith = \"#000000\", horizon = \"#ffffff\", swirl = 0.5 }}\n\
             grade = {{ saturation = 0.6 }}\nglow = {{ colour = \"#ffffff\", strength = 0.5 }}\nauthor = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n"
        );
        let m = ArtPackManifest::parse(&text).expect("reads");
        let a = &m.ambiences[0];
        assert_eq!(a.name, "Gloom");
        assert_eq!(a.blocks, vec![0x482E, 0x482F]);
        assert_eq!(a.edge, 96.0);
        assert_eq!(
            (a.around.clone(), a.reach, a.outline),
            (vec![DataId(0x0200_16AD)], 30.0, 60.0)
        );
        assert_eq!(a.replaces, vec![DataId(0x3200_0923)]);
        let sky = a.look.sky.expect("a sky");
        assert_eq!(
            (sky.zenith, sky.horizon, sky.swirl),
            ([0.0; 3], [1.0; 3], 0.5)
        );
        assert_eq!(a.look.grade, Some((0.6, [1.0; 3], 0.0)));
        assert_eq!(a.look.glow, Some(([1.0; 3], 0.5)));
        assert_eq!((a.look.fog, a.look.mist, a.look.clouds), (None, None, None));
        assert_eq!(a.look.rooms, None);
    }

    /// An ambience's rooms read the values it gives and take the lamp-lit ones for the rest;
    /// one out of range is refused.
    #[test]
    fn an_ambience_reads_its_rooms() {
        let with = |rooms: &str| {
            format!(
                "{PILOT}\n[[variant.ambience]]\nname = \"Lamps\"\nblocks = [\"0x482E\"]\n{rooms}\n\
                 author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n"
            )
        };
        let m = ArtPackManifest::parse(&with("rooms = { ambient = 0.4, core = 3, lamps = 0.3 }"))
            .expect("reads");
        assert_eq!(
            m.ambiences[0].look.rooms,
            Some(RoomLight {
                ambient: 0.4,
                core: 3.0,
                lamps: 0.3,
                ..RoomLight::LAMP_LIT
            })
        );
        let m = ArtPackManifest::parse(&with("rooms = {}")).expect("reads");
        assert_eq!(m.ambiences[0].look.rooms, Some(RoomLight::LAMP_LIT));
        for bad in [
            "rooms = { core = 0 }",
            "rooms = { between = 2 }",
            "rooms = { lamps = 2 }",
            "rooms = 1",
        ] {
            assert!(ArtPackManifest::parse(&with(bad)).is_err(), "{bad}");
        }
    }

    /// An ambience is refused for a colour, a landblock or a number it cannot read, or a name
    /// another has.
    #[test]
    fn an_ambience_is_refused_for_what_it_cannot_read() {
        let one = |blocks: &str, extra: &str| {
            format!(
                "\n[[variant.ambience]]\nname = \"Gloom\"\nblocks = [{blocks}]\n{extra}\n\
                 author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n"
            )
        };
        let block = "\"0x482E\"";
        for (blocks, extra) in [
            (block, "fog = { colour = \"red\" }"),
            ("\"Graveyard\"", ""),
            ("", ""),
            (block, "edge = -4"),
            (block, "light = { dim = 2 }"),
            (block, "glow = { strength = 5 }"),
            (block, "around = [\"0x32000923\"]"),
            (block, "replaces = [\"0x020016D3\"]"),
        ] {
            let text = format!("{PILOT}{}", one(blocks, extra));
            assert!(ArtPackManifest::parse(&text).is_err(), "{blocks} {extra}");
        }
        assert!(ArtPackManifest::parse(&format!("{PILOT}{}", one(block, ""))).is_ok());
        let twice = format!("{PILOT}{}{}", one(block, ""), one(block, ""));
        assert!(ArtPackManifest::parse(&twice).is_err());
    }

    /// A body may name the weenies it is drawn for and how it jiggles, each jiggle setting it
    /// leaves out at its default; one for a weenie does not clash with the setup's own body.
    #[test]
    fn a_body_names_its_weenies_and_jiggle() {
        let row = |extra: &str| {
            format!(
                "\n[[variant.skin]]\nsetup = \"0x02000C77\"\nfile = \"k.gltf\"\n{extra}\n\
                 author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n"
            )
        };
        let text = format!(
            "{PILOT}{}{}",
            row(""),
            row("weenies = [80084]\njiggle = { stiffness = 200, lean = 0.3 }")
        );
        let m = ArtPackManifest::parse(&text).expect("reads");
        assert_eq!(m.skins[1].weenies, [80084]);
        let j = m.skins[1].jiggle.expect("jiggles");
        assert_eq!(
            (j.stiffness, j.lean, j.damping),
            (200.0, 0.3, Jiggle::default().damping)
        );
        assert_eq!((m.skins[0].jiggle, m.skins[0].weenies.len()), (None, 0));
        for bad in [
            row("weenies = [0]"),
            row("weenies = 80084"),
            row("jiggle = { stiffness = 0 }"),
            row("jiggle = 3"),
        ] {
            assert!(
                ArtPackManifest::parse(&format!("{PILOT}{bad}")).is_err(),
                "{bad}"
            );
        }
    }

    /// A matter names its setup, its weenies and its words; one setup and weenies twice, or a
    /// word under 0, is refused.
    #[test]
    fn a_matter_names_its_setup_weenies_and_words() {
        let row = |setup: &str, extra: &str| {
            format!(
                "\n[[variant.matter]]\nsetup = \"{setup}\"\n{extra}\n\
                 author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n"
            )
        };
        let text = format!(
            "{PILOT}{}{}",
            row(
                "0x02000925",
                "weenies = [80082]\nclear = 0.5\ngloss = 1\nsugar = 0.4\ncolour = \"#ff0000\""
            ),
            row("0x02000925", "")
        );
        let m = ArtPackManifest::parse(&text).expect("reads");
        let g = &m.matters[0];
        assert_eq!(
            (g.setup, g.weenies.as_slice()),
            (DataId(0x0200_0925), &[80082][..])
        );
        assert_eq!(
            (g.clear, g.gloss, g.sugar, g.glow),
            (Some(0.5), Some(1.0), Some(0.4), None)
        );
        assert_eq!(g.colour, Some([1.0, 0.0, 0.0]), "linear");
        assert!(m.matters[1].weenies.is_empty() && m.matters[1].colour.is_none());
        for bad in [
            format!("{}{}", row("0x02000925", ""), row("0x02000925", "")),
            row("0x02000925", "clear = -1"),
            row("0x02000925", "colour = \"red\""),
            row("0x01000925", ""),
        ] {
            assert!(
                ArtPackManifest::parse(&format!("{PILOT}{bad}")).is_err(),
                "{bad}"
            );
        }
    }

    /// `[keep]` lists weenies by class id, and whether a launcher's holder keeps its parts.
    #[test]
    fn keep_lists_weenies_and_launchers() {
        let m = ArtPackManifest::parse(&format!(
            "{PILOT}\n[keep]\nweenies = [7, 237]\nlaunchers = true\n"
        ))
        .expect("reads");
        assert_eq!(m.keep, [7, 237]);
        assert!(m.keep_launchers);
        let plain = ArtPackManifest::parse(PILOT).expect("reads");
        assert!(plain.keep.is_empty() && !plain.keep_launchers && plain.skins.is_empty());
        for bad in [
            "[keep]\nweenies = [0]",
            "[keep]\nweenies = [\"7\"]",
            "[[keep]]\nweenies = [7]",
            "[keep]\nlaunchers = 1",
        ] {
            assert!(
                ArtPackManifest::parse(&format!("{PILOT}\n{bad}\n")).is_err(),
                "{bad}"
            );
        }
    }

    /// A body naming a fingerprint draws only on the world whose setup record matches, before
    /// one naming none; two bodies for one setup with other fingerprints both read, under
    /// `[variant]`, and the main tables hold one body a setup as Dereth requires. A weenie's body
    /// comes first, and where it isn't drawn on the record the setup's body for no weenie does.
    #[test]
    fn a_skin_draws_on_the_world_its_fingerprint_names() {
        let table = |kind: &str, file: &str, extra: &str| {
            format!(
                "\n[[{kind}]]\nsetup = \"0x02000001\"\nfile = \"{file}\"\n{extra}\n\
                 author = \"a\"\ntool = \"t\"\nlicense = \"CC0-1.0\"\n"
            )
        };
        let row = |file: &str, extra: &str| table("skin", file, extra);
        let variant = |file: &str, extra: &str| table("variant.skin", file, extra);
        let eor = "model 0123456789abcdef";
        let old = "model fedcba9876543210";
        let text = format!(
            "{PILOT}{}{}{}",
            row("any.gltf", ""),
            variant("eor.gltf", &format!("fingerprint = \"{eor}\"")),
            variant("old.gltf", &format!("fingerprint = \"{old}\""))
        );
        let m = ArtPackManifest::parse(&text).expect("reads");
        let print = |p: &str| Fingerprint::parse(p);
        let file = |m: &ArtPackManifest, record: Option<Fingerprint>, wcid: u32| {
            m.skin_for(DataId(0x0200_0001), record.as_ref(), &[], wcid)
                .map(|k| k.file.clone())
        };
        assert_eq!(file(&m, print(eor), 0).as_deref(), Some("eor.gltf"));
        assert_eq!(file(&m, print(old), 0).as_deref(), Some("old.gltf"));
        assert_eq!(
            file(&m, print("model 1111111111111111"), 0).as_deref(),
            Some("any.gltf")
        );
        let none = text.replace(
            &row("any.gltf", ""),
            &row("any.gltf", "draws_on = \"none\""),
        );
        let m = ArtPackManifest::parse(&none).expect("reads");
        assert_eq!(file(&m, print("model 1111111111111111"), 0), None);
        let twice = format!("{PILOT}{}{}", row("a.gltf", ""), row("b.gltf", ""));
        let e = ArtPackManifest::parse(&twice).expect_err("one plain body a setup");
        assert!(e.0.contains("has a skin already"), "{}", e.0);
        let weenie = format!(
            "{PILOT}{}{}",
            row("a.gltf", ""),
            row("b.gltf", "weenies = [7]")
        );
        let e = ArtPackManifest::parse(&weenie).expect_err("a weenie's body goes under [variant]");
        assert!(e.0.contains("has a skin already"), "{}", e.0);
        let weenie = format!(
            "{PILOT}{}{}",
            row("a.gltf", ""),
            variant("b.gltf", &format!("weenies = [7]\nfingerprint = \"{eor}\""))
        );
        let m = ArtPackManifest::parse(&weenie).expect("reads");
        assert_eq!(file(&m, print(eor), 7).as_deref(), Some("b.gltf"));
        assert_eq!(file(&m, print(old), 7).as_deref(), Some("a.gltf"));
        assert_eq!(file(&m, print(eor), 8).as_deref(), Some("a.gltf"));
    }
}
