# A world's plugin policy

**Provenance: design.** The plugin interface is this client's own addition, not the original's; every statement here is what a host must do, and the conformance suite pins it.

A world says which kinds of plugin automation it allows in a small document, which the client
honors, tells the player (`/plugin policy`), and which
plugins read (`policy.info()`, and the `session.world_policy` event when it changes). The client cannot enforce anything against a modified client; the server keeps
real enforcement. The policy is what an unmodified client respects and tells the player.

```toml
policy_version = 1
world = "Example World"

[automation]              # per domain: "allow" | "interactive-only" | "deny"
loot = "allow"
buff = "allow"
heal = "interactive-only"
combat = "deny"
nav = "interactive-only"
vendor = "allow"
craft = "allow"
trade = "interactive-only"
social = "deny"
support = "allow"         # beneficial spells cast on other characters: a buffbot
session = "allow"         # a plugin choosing a character, logging in and out
default = "deny"          # a domain the document does not name (deny when absent)

[features]                # the client's own features: "allow" | "deny"
sense = "deny"
default = "allow"         # a feature the document does not name (allow when absent)

[limits]
peers_local = 3           # other clients on the machine a plugin may hear from (0 = none)
pk_automation = false     # automation while the character is a player killer
read_parity = false       # plugins see only what the radar shows

[notes]
text = "Unattended macroing is not allowed; see our rules page."
url = "https://example.org/rules"
```

`support` is beneficial spells cast on another character (a buffbot's buffs, a helper's
protections), apart from `combat`, so a world that forbids unattended fighting can still allow a
buffbot; a heal asked for as one is `heal` (the domains: [permissions.md](permissions.md#gestures-and-automation)).

`allow` lets an action in the domain run with or without a gesture, `interactive-only` only with a
live gesture (see [permissions](permissions.md#gestures-and-automation)), `deny` never; a refused
action's promise fails with `denied_by_world`. A line a plugin sends that runs a recall is
`nav`, and one that runs an allegiance, squelch or friends command `social`, under the same rules
([permissions](permissions.md#gestures-and-automation)). Keys a later version adds are ignored; a
known key of the wrong kind, or an unknown rule, refuses the document, and the client then applies
the policy of a world that publishes none and says why. The host enforces `pk_automation` and
`read_parity` as [automation.md](automation.md) says.

**The client's own features.** The same document says which of the client's own features the
world allows, apart from any plugin. `[features]` names each by its key, `allow` or `deny`, and
`default` covers the ones it leaves out. A feature the world denies is switched off and greyed in
Settings with the world's note, and `/plugin policy` lists it. A document with no `[features]`
table, or none that names `default`, leaves every feature on: a world that wrote only plugin rules
said nothing about the client's. A key the client does not have is kept and ignored. A feature
that acts for the player without a click (sorting loot, walking to a place) also needs its
automation domain.

| key | feature |
|---|---|
| `chat_windows` | Extra chat windows beyond the main one |
| `chat_rules` | Rules that route, colour or hide chat lines by their text |
| `chat_settings` | Chat text size, timestamps and mention highlights |
| `quiet_replies` | The client asking the game and keeping the answer out of chat |
| `multi_select` | Selecting many items to drop, give or move at once |
| `pack_filters` | Filtering packs by item attributes |
| `item_counts` | Counts of chosen items on screen |
| `auto_sort` | Sorting new loot into packs by rules (also `loot`) |
| `tidy_pack` | Joining a pack's part stacks and putting it in order in one click |
| `enlightenment_calculator` | The enlightenment calculator |
| `titles` | The titles window |
| `quest_timers` | Quest timers beyond the game's own |
| `tracker` | Experience, luminance and kills per hour |
| `monsters` | The Journal's Spawns tab: damage, kills and loot by monster, and where each was seen |
| `radar_rings` | Range rings on the radar |
| `radar_styles` | Marker styles on the radar |
| `landscape_radar` | The landscape drawn on the radar |
| `sense` | Finding an object by name beyond the radar |
| `dungeon_map` | The map of the dungeon you are in |
| `nameplates` | Health bars over monsters |
| `travel` | Planning a trip by portals and recalls |
| `walk_to` | Walking to a place on its own (also `nav`) |
| `reconnect` | Signing in again by itself after a lost connection |

**Automation features.** A `[bots]` table says which of the client's automation features the
world allows, each `allow`, `attended` (only while the player is at the keyboard) or `deny`. A
feature runs only where its own key allows it and every `[automation]` domain it acts in allows it
too: a domain that is `deny` refuses the feature, and one that is `interactive-only` makes it
attended. The domains still gate every single action. A document with `[bots]` and no
`[automation]` table allows every domain, so its `[bots]` rules alone decide; one with an
`[automation]` table denies the domains it leaves out, as always. `session` stays denied unless
`[automation]` names it. The keys:

| key | feature | domains it acts in |
|---|---|---|
| `self_buff` | Auto-Buff | buff |
| `vitals` | Auto-Heal | heal, buff |
| `loot` | Auto-Loot | loot, craft |
| `vendor_trip` | Auto-Sell: walking to a vendor and selling | vendor, nav |
| `follow` | Follow and Assist | nav, support |
| `macros` | Commands repeated on a timer | each command's own |
| `multi_client` | More than one character at once on this machine | none |
| `combat` | Auto-Combat while the player is there | combat, heal, buff, nav |
| `combat_route` | Hunting a route: following a route file's points (also `combat`) | nav |
| `combat_roam` | Hunting an area: roaming outdoors round a middle, or patrolling a dungeon's rooms (also `combat`) | nav |
| `combat_unattended` | Keep Hunting While I Am Away (also `combat`) | nav, buff, loot |
| `shop` | RynthSuite's Trade Shop: answering buyers' tells and selling them items | trade, social |
| `shop_advertise` | The Trade Shop's adverts on a chat channel (also `shop`) | social |
| `buff_bot` | RynthSuite's buff bot: buffing players who ask by tell | support, social |

`default` covers a feature the table does not name (`allow` when absent). `attended_minutes`
(10 when absent) is how long `attended` lasts after the player's last key, click or camera move;
`max_session_hours` (0, no limit, when absent) stops automation after that long.
`advertise_minutes` (0 when absent) is the least time between two adverts in local chat, for a
client that advertises; Pyreal's Trade Shop waits at least that long, and never less than 5 minutes.
`shop` and `buff_bot` answer other players, so `attended` keeps them to the keyboard however the
player has them set. A world that
publishes no `[bots]` table allows every feature its domains allow. `[limits] pk_automation` and
`max_session_hours` apply to every feature but `multi_client`.

`combat_unattended` runs while nobody is at the keyboard, so it needs `combat` not denied and its
own rule allowed: its own `attended`, or a domain it acts in that is `interactive-only`, refuses
it. With `combat = "attended"`, Auto-Combat goes on while the player is away only where the world
writes `combat_unattended = "allow"` (or a `default` of `allow`); a world that keeps `combat` to
the keyboard and names no rule for `combat_unattended` does not allow it.

Keys a later version adds are kept
when they read as a rule and ignored otherwise; a known key with another value refuses the
document. Low-Power Mode, the log, the reports and the windows do nothing in the world and are not
in the table.

A world that limits automation, in a document small enough for the status ping (640 bytes without
its comments):

```toml
policy_version = 1

[automation]
default = "allow"

[bots]                       # each: "allow" | "attended" | "deny"
self_buff = "allow"
vitals = "allow"
loot = "allow"
vendor_trip = "attended"
follow = "attended"
macros = "allow"
multi_client = "allow"
combat = "attended"
combat_route = "attended"
combat_roam = "attended"
combat_unattended = "deny"
default = "attended"         # a bot feature the table doesn't name
attended_minutes = 10        # how long "attended" lasts after the player's last input
max_session_hours = 0        # 0 = no limit

[notes]
text = "Bots are fine while you are at the keyboard. No overnight hunting."
url = "https://example.org/rules"
```

The client asks one gate before a feature starts, before each of its actions, and again when the
policy, the attended timer or the character's player killer status changes. The answer is Allowed,
Attended only or Not allowed, with the rule behind it and where that rule came from. A plugin
acting for a feature passes the same gate. A feature the gate allows reads as Unknown when no rule
the world published covers it: the `[bots]` table names neither the feature
nor a `default`, and the world has no `[automation]` table or the feature acts in no domain
(`macros`, `multi_client`). It works as Allowed. The Dereth client reads only `[automation]`, `[limits]`
and `[notes]`, so a document with `[bots]` opens there unchanged.

**What the world is told.** A world that answers the Py extensions handshake with
`automation_status` is told which of these features run, by their keys, and whether the player is
at the keyboard (input within `attended_minutes`), when that changes and at most once every 10
seconds ([12-admin-and-misc.md](../networking/messages/12-admin-and-misc.md),
`Py_AutomationStatus`). No other world is told. It is the client's own word, for a world to log or limit by.

**Where it comes from.** The first of these that has a policy wins, and the client keeps which one
it was and when it read it:

1. The world's own server, in its status ping
   ([06-status-ping.md](../networking/06-status-ping.md), reply format 2).
2. The world's entry in the world list (`plugins.policy` or `plugin_policy`), which a list may hold
   an old copy of.
3. A line `Client rules: https://example.org/pyreal-policy.toml` in one of the server's own
   messages (its welcome text) among the first 40 chat lines. A server speaking the retail
   protocol has no other way to publish one. Players' speech, tells and channels never count.
4. Pyreal's list of known servers' rules (`core/plugin-host/src/known_servers.toml`): each row
   names the server's addresses, where its rule was read and the day it was checked. A row with
   no policy only names the server, for the features made for it (the DreamWeave window),
   and gives no rule.
5. None: everything is allowed (below).

The first two give the document inline or as an `https://` URL. The launcher hands the client what
the status ping or the entry gave (`--plugin-policy <file or URL>`, and
`--plugin-policy-source server` when it was the status ping).

DreamWeave also has a switch of its own, which its owners can turn off for everyone. While
RynthSuite is enabled the client asks once in the world (`0x44570016`), and the server answers
then and whenever its setting changes (`0x44570017`). While it says automation is not allowed, a
policy that denies every domain, `session` and every automation feature but `multi_client` is in
force, read as the server's own. What the sources above gave comes back when the server allows
automation again. No answer means allowed (`core/plugin-host/src/server_switch.rs`).

**A world that publishes none** allows everything: every domain and `session` `allow`, with or
without a gesture, automation while a player killer too, no cap on peers, every client
feature and every automation feature. Every automation feature reads as Unknown there. A world that wants less publishes a policy.
