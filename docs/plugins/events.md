# Events

**Provenance: design.** The plugin interface is this client's own addition, not the original's; every statement here is what a host must do, and the conformance suite pins it.

A plugin hears events by name: `on(name, handler)` registers a handler, `off(name, handler)`
removes it. An event is named `domain.event` and its handler receives one table. Subscribing to a
name this version does not define is an error, so a misspelt name is caught at once.

## Order

Once per frame, at the host's one point in the frame, the host delivers the frame's events in this
order:

0. **Contexts**: `context.end` to each plugin no longer active, then `context.begin` to each
   plugin now active, in load order (see [Where a plugin runs](#where-a-plugin-runs)); then
   **messages**: to a plugin listening, each of the frame's messages as `messages.<name>`
   and `messages.any` ([the message stream](messages.md)), before the changes they made.
1. **Session**: `session.login_failed` (an entry the server refused), then `session.pregame` (the
   character list is up) or `session.disconnect`; then `session.logout`, then `session.login`,
   then `session.enter_world`; then `session.portal_enter` or `session.portal_exit`.
2. **Objects**: every `world.object_created`, then every `world.object_removed`, each in id order;
   then every `world.object_changed`, then every `world.object_moved`, each in id order.
3. **Selection**: `world.selection_changed`.
4. **Character**: `character.vital` (health, stamina, mana), `character.xp`,
   `character.luminance`, `character.death`, `character.fellowship`, then
   `character.enchantment_added` and `character.enchantment_removed`.
5. **Inventory**: `inventory.container_closed` then `inventory.container_opened`; the player's
   items added, moved and removed, each in id order; then `items.appraised`, in id order.
6. **Commerce**: `commerce.vendor_closed` then `commerce.vendor_opened`; then the trade's
   `commerce.trade_opened`, `commerce.trade_changed` or `commerce.trade_closed`.
7. **Combat**: the fights' events (`combat.attack`, `combat.damage`, `combat.evaded`,
   `combat.resisted`, `combat.landed`, `combat.health`, `combat.kill`) in the order of the
   messages behind them ([below](#combat-events)).
8. **Actions**: each move along's `nav.point_reached`, a journey's `nav.journey_planned`, `nav.journey_leg` and `nav.journey_learned`,
   in the order they happened, to the plugin whose journey it is; then `action.completed` and
   `action.failed`, each to the plugin whose action it was, after the state changes that settled
   it.
9. **Chat**: each `chat.line` in the order the lines arrived.
10. **Commands** the player typed, each to the plugin that claimed it.
11. **Policy**: `session.world_policy`, when the policy in force changed.
12. **Peers**: each `automation.lease_lost`, to the plugin that held the activity; then each
    `peers.message`, in the order it arrived, to the plugin of the id that sent it.
13. **Window input**: the `ui.*` events and the `map.clicked` events since the last frame, in the
    order the player acted.
14. **Timers** that came due, earliest first.

Within one event, handlers run in the order they were registered, and plugins in the order they
were loaded. The first frame after login sets the baseline: the values a character logs in with
are not changes.

## The events of 0.7

| event | the table's fields |
|---|---|
| `session.pregame` | `characters` (a list of `{ id, name }`), `world`, `account`: the character list is up, after connecting and after each log-off |
| `session.login` | `id` (the player's object id), `character` (the character's name) |
| `session.login_failed` | `code`, `reason`: the server refused an entry (see [pre-game](pregame.md)) |
| `session.enter_world` | `id` |
| `session.portal_enter` | none: the character entered portal space (a teleport, or the arrival in the world at login) |
| `session.portal_exit` | none: the character has been placed at the teleport's destination |
| `session.logout` | none |
| `session.disconnect` | none: the connection ended |
| `session.world_policy` | `published`, `rules` (each domain and `session` to its rule) |
| `world.object_created` | `id`, `name`, `class` (see [the Lua interface](api.md#objects)) |
| `world.object_changed` | `id`, `changed`: the keys whose value differs from the last frame's, in this order: `name`, `stack`, `value`, `burden`, `container`, `wielder`, `icon`, `slot`, `uses`, `flags` (the public description's flags), `appraisal` (a new appraisal arrived), `health` (a fellow's figures or a creature's appraisal). An object's first frame sets its baseline |
| `world.object_moved` | `id`, `position` (a place table), `moved`: metres from where it was last said to be. Said when an object with a place in the world is a metre or more from where the last one put it; its first place sets the baseline, and an object taken into a container is forgotten |
| `world.object_removed` | `id` |
| `world.selection_changed` | `id` (nil when nothing is selected), `previous` |
| `character.vital` | `vital` (`health`, `stamina` or `mana`), `current`, `max`, `previous` |
| `character.xp` | `total`, `unassigned`, `gained` (the change in `total`; 0 when only `unassigned` moved) |
| `character.luminance` | `earned`, `max`, `gained` |
| `character.death` | `deaths`: the character died (its count of deaths rose) |
| `character.enchantment_added` | `spell`, `name`, `remaining` (seconds; nil when it does not run out) |
| `character.enchantment_removed` | `spell`, `name` |
| `combat.attack` | `target`, `kind` (`melee`, `missile` or `magic`), `height` (`high`, `medium` or `low`; a swing or a shot), `power` (0 to 1; a swing's power or a shot's accuracy), `spell` (a cast's): the character attacked a monster or cast at it |
| `combat.damage` | `side` (`dealt`: the character's blow; `taken`: a blow at the character), `id` (the monster's object id; nil when no monster of that name is in sight), `name`, `amount`, `type` (`slash`, `pierce`, `bludgeon`, `cold`, `fire`, `acid`, `lightning`, `nether`, `drain` or `other`), `critical`, `share` (of the target's health, 0 to 1, where the server says), `location` (the body part, for a blow taken), `spell` (for a blow by magic) |
| `combat.evaded` | `side` (`dealt`: the monster evaded the character's blow; `taken`: the character evaded its), `id`, `name` |
| `combat.resisted` | `side` (`dealt`: the monster resisted the character's spell; `taken`: the character resisted its), `id`, `name` |
| `combat.landed` | `id`, `name`, `spell`: the character's spell (a debuff) landed on a monster |
| `combat.health` | `id`, `fraction` (0 to 1): a creature's health as the server answered |
| `combat.kill` | `id`, `name`, `own` (true when it was the character's kill): a creature died |
| `character.fellowship` | `change`: `joined`, `left`, or `changed` (a fellow came or went, or the leader or the name changed); `name`, `members` (their ids). A fellow's vitals are `world.object_changed` with `health`, and `game.player.fellowship` |
| `inventory.container_opened` | `id`: the corpse, chest or other container whose contents have arrived |
| `inventory.container_closed` | `id` |
| `inventory.item_added` | `id`, `container` (the player's id for the main pack and for what is worn) |
| `inventory.item_removed` | `id` |
| `inventory.item_moved` | `id`, `container`, `previous` |
| `items.appraised` | `id`: an appraisal arrived, whoever asked for it |
| `craft.confirm` | `question`, `item`, `target`, `chance`, `text`: the server asks whether to go on with a combine this plugin sent (`act.use_on`), as it does when the character's craft dialog option is on; `chance` is the one the server gives, 0 to 1 (nil when its text gives none). Only the plugin whose combine it is hears it, and answers it with `act.confirm`; one left unanswered for 10 seconds is answered No. A question about the player's own combine is the player's, and no plugin hears it |
| `game.confirm` | `question`, `type` (`yes_no`, or `augmentation` for using an augmentation), `after` (`give` or `use`), `object` (what the plugin gave to, or what it used), `text`: the server asks Yes or No after a give or a use this plugin sent (`items.give`, `act.use`, `act.use_on`), with nothing else given or used since. Only that plugin hears it, and answers it with `act.confirm`; one left unanswered for 10 seconds is answered No. A question after the player's own give or use is the player's, and no plugin hears it |
| `commerce.vendor_opened` | `id` (the vendor) |
| `commerce.vendor_closed` | `id` |
| `commerce.trade_opened` | `partner` |
| `commerce.trade_changed` | `partner`: an item was added or taken back, or either side accepted |
| `commerce.trade_closed` | none |
| `chat.line` | `line` (its place among this frame's lines, for `chat.hide`), `text`, `kind`, `type` (the line's type number, which `kind` names), `window`, `prefix` |
| `ui.clicked` | `window`, `id` |
| `ui.changed` | `window`, `id`, `value` |
| `ui.selected` | `window`, `id`, `rows` (the selected rows, from 1) |
| `ui.closed` | `window`: the player closed it, from its close box or the plugin bar |
| `ui.opened` | `window`: the player opened it from the plugin bar |
| `ui.resized` | `window`, `width`, `height`: the player let go of a resizable window's edge, corner or grip at this size, in character cells and lines, within the bounds the window declares |
| `ui.minimized` | `window`: the player rolled the window up to its title bar with its minimize button ([ui.md](ui.md#minimizing-a-window)) |
| `ui.restored` | `window`: the player showed a rolled up window whole again with its minimize button |
| `map.clicked` | `position` (`{ ns, ew }`: the place under the pointer, to a thousandth), `button` (`left`, `right` or `middle`), `modifiers` (`{ ctrl, shift, alt }`, each true while held): the player pressed the game's world map ([below](#clicks-on-the-map)) |
| `action.completed` | `id`, `action` (its name, `items.move`), `value` (an appraisal's table; nil for most) |
| `service.call` | `id`, `from` (the calling plugin), `service`, `args`, `gesture`: a call to a service this plugin offers ([services.md](services.md)); the Lua interface answers it with the offered function |
| `action.failed` | `id`, `action`, `reason` (see [actions](actions.md#how-an-action-ends)), and for a move along a shut door stopped `door` (`object`, `name`, `why`, `resist`: see [moving along a path](nav.md#moving-along-a-path)) |
| `nav.point_reached` | `id` (the move along's promise), `index` (of the point reached, from 1): a move along of this plugin's reached one of its points ([nav](nav.md#moving-along-a-path)) |
| `nav.journey_planned` | `id` (the journey's promise), `legs`, `seconds`, `reason` (why it was planned again, or nil): a journey of this plugin's was planned ([nav](nav.md#journeys)) |
| `nav.journey_leg` | `id`, `index` (from 1), `kind` (`walk`, `door`, `portal`, `recall` or `hand_back`), `to`, and by kind `path`, `object`, `name`, `class`, `from`, `source`, `recall`, `item`, `token`: a leg of the journey began |
| `nav.journey_learned` | `id`, `kind` (`portal`, `refusal` or `recall`), `name`, `to`, `reason`, `recall`: what a use on the journey taught |
| `automation.lease_lost` | `activity` (the feature's key), `reason`: an activity this plugin held through the [control lease](automation.md#the-control-lease-automation) ended without it letting go: the world's rules refused it, the player stopped everything or took the feature over |
| `peers.message` | `from` (the sending client's character), `channel`, `data`: a message from this plugin in another client on the machine |
| `plugin.loaded` | none: the plugin's entry file has run |
| `context.begin` | `context` (`world`, `pregame` or `chargen`), `previous` (the context before; nil for a plugin just loaded): the plugin is now active |
| `context.end` | `context` (the one it was active in), `next`: the plugin is no longer active, and has let go of the character |

A host that sees no plugin listening for an event does not compare what the event needs, so
subscribing late does not report what happened before.

`chat.line`'s `kind` is one of `default`, `all_channels`, `speech`, `tell`, `tell_sent`, `system`,
`combat`, `magic`, `channel`, `channel_sent`, `social`, `social_sent`, `emote`, `advancement`,
`abuse`, `help`, `appraisal`, `spellcasting`, `allegiance`, `fellowship`, `world_broadcast`,
`combat_enemy`, `combat_self`, `recall`, `craft`, `salvaging`, `error` (types 0 to 26, in that
order), or the line's type number when it has none of these names. Lines of kind `tell` and
`tell_sent` reach every plugin
listening, as any other line does.

## Combat events

The host reads the fights from the server's own combat messages: the character's attacks and
casts as they are sent, the hit, evade and damage notices, the killer's notice, a creature's death
motion, the answer to a health query, and the spell lines the server sends as Magic text. The
server names a monster only by its name, so the host tells which monster it meant by its object
id:

- A blow the character dealt goes to the monster attacked when it bears that name, else to the
  nearest monster of that name not yet named in the same swing, so a cleave or a splash that hits
  several monsters of one name names each once.
- A blow at the character goes to the nearest monster of that name.
- A kill is the killer's notice matched to a death motion by the name in the notice, a monster the
  character struck first. Each death is one `combat.kill`, so several monsters dying to one swing
  are several kills, each with its own `id`. A death no notice claims within 3 seconds is
  another's kill (`own` false).

`id` is nil when no monster of the name is in sight. The events need no permission. A host
reads the messages only while a plugin listens for a `combat.*` event (or its own automation
needs them), so a plugin that subscribes late does not hear the fights before.

## Clicks on the map

A host that offers `map.clicks` tells each plugin active here that listens for `map.clicked`, at
the next frame, when the player presses the game's world map: the place under the pointer, in the
map coordinates markers and movements take, with the button and the modifiers held.
`markers.arrow:set{ position = e.position }` points at the spot clicked, and a map marker at
`e.position` is drawn on the pixel pressed. On a host without `map.clicks`,
`on("map.clicked", …)` is an error: a plugin that can do without it asks `host.has("map.clicks")`
first.

- The press is told as well as, never instead of, what the map itself does with it.
- It is no gesture: the map is the game's surface, not the plugin's own, so it gives no
  activation ([permissions](permissions.md#gestures-and-automation)) and needs no permission.
  Every plugin listening hears it, as each hears the selection change.
- A press where the map shows no place in the world (its frame, its margin past the world's
  edge) is told to no one, nor is one on anything standing over the map.

The desktop client tells the presses on Horizon's map window, where the pad's A at the
map's cursor is a left press there. The conformance driver presses the map with a step's
`map_click`.

## Where a plugin runs

A plugin is active only in the parts of the session its manifest names in `contexts`
([manifest](manifest.md)): `world` (a character is in the world, portal space included; the default),
`pregame` (the login and character screens, entering the world, after a disconnection) and
`chargen` (the character creation screens). The session is in exactly one context at a time.

- A plugin becomes active at the first frame of one of its contexts (or the first frame after
  it loads in one) and hears `context.begin`; it stops being active at the first frame of a
  context it does not name and hears `context.end`.
- While it is not active it hears only the **lifecycle events** (`plugin.loaded`,
  `context.begin`, `context.end`, `session.pregame`, `session.login`, `session.login_failed`,
  `session.logout`, `session.disconnect`, `session.world_policy`) and the settling of its own
  actions (`action.completed`, `action.failed`). It hears no other event, its timers wait (a
  repeating timer fires once when it is active again, then keeps its period), its commands are
  answered by the host with a line saying it is not active here, and its windows, HUDs and
  markers are hidden; they come back as they were when it is active again.
- When it stops being active the host lets go of the character for it, as for a suspended
  plugin: its queued and running actions fail `stopped` (an attack of its is cancelled), and
  its movement and the run lock it set end. Its HTTPS requests and pre-game requests go on.
- `session.info().context` is the context the session is in.

Where a value depends on the game's data files (a vital's maximum, for example), a host without
them reports the event only when it can compute it.
