# Actions

**Provenance: design.** The plugin interface is this client's own addition, not the original's; every statement here is what a host must do, and the conformance suite pins it.

An action is a plugin asking the game to do something. Each becomes the requests the game's own
interface makes for the same gesture, so it passes the same checks and sends the same messages as
the player's click would; a plugin has no other way to send anything. The functions are listed in
[api.md](api.md#actions); who may call them, and when, in
[permissions.md](permissions.md#gestures-and-automation).

## The queue

Every action answers a promise at once and waits its turn. The host holds one queue for every
plugin, in the order the actions were asked for, and sends the next only when:

- nothing a plugin asked for is still outstanding;
- for an item action, the client is not busy with an item (the interface's own rule: one item
  request at a time);
- for a use or a cast, no use or cast is awaiting its acknowledgement;
- for a use or a cast after a cast the server refused once the character had said its words (its
  target went out of reach, or it can't be cast there), the server has ended that cast a second
  time, or two seconds have passed: the second end has no error, and would answer the next cast. A
  wielded caster's own spell has no words, so the wait follows any such refusal of it. Actions
  asked for behind the one that waits stay behind it, and the client's own automation goes past;
- for a use, a fifth of a second has passed since the last (the interface's own pace for uses);
- for an appraisal, the plugin has asked for fewer than five in the last second;
- for a recipe query, a second has passed since the plugin's last.

An appraisal does not wait for the others: the server answers one while the character is busy, so it
goes out on the frame it is asked for, past an attack, a use or a cast still waiting or in flight.
It waits only for its plugin's five a second, and for an appraisal of the same object already out.

Pyreal keeps one other action in flight at a time, whatever its kind: a selection or an answer waits
behind a use or a cast still awaiting its answer, as every other action does.

An action that waits more than 30 seconds for its turn fails as `busy`. A plugin may have at most
256 actions queued. Unloading a plugin drops its queued actions.

## How an action ends

Each action has a completion signal, read from what the client applied, and a timeout counted from
when it was sent. The promise settles with the first of them, in the frame in which the client
applied what settled it, after that frame's state events.

| failure | meaning |
|---|---|
| `timeout` | no answer within the action's time |
| `busy` | it waited more than 30 seconds for its turn |
| `refused (0x…)`, `refused (words)` | the server refused it: the number is the reason it gave, or, where the server answers in words, its own words (a friend add of a name no character has fails `refused (That character does not exist.)`, a cast at someone the spell can't be cast on `refused (This spell cannot be cast on …)`) |
| `failed (0x…)` | a use or a cast was acknowledged as failed, with the reason |
| `refused by the client` | the client's own checks stopped it: nothing was sent (a use while busy, an item already moving, a spell the character cannot cast). It may carry the check that stopped it in brackets, `refused by the client (why)`, so match the prefix |
| `vendor changed` | the shop the plugin meant to use closed, or another opened, before the action's turn |
| `vendor has a pending cart` | the player has items in a cart or a sale split under way; a plugin's order or close leaves them alone |
| `target_gone` | an attack's target stopped being the selection before the attack was answered: its swing was dropped, or canceled if it had gone out, and never lands on what is selected now ([automation](automation.md)) |
| `denied_by_world` | the world does not allow the action's automation domain without a gesture |
| `automation_running` | the client's own automation works in the action's domain, or moves the character, and the action had no gesture behind it ([automation](automation.md#the-control-lease-automation)) |
| `automation_paused` | the plugin holds an activity in the action's domain and the client's automation is paused; no gesture was behind it |
| `player_moving` | the plugin holds an activity in the action's domain, the player has the controls, and the action is a cast, attack or stance change with no gesture behind it (a movement: [navigation](nav.md)) |
| `unavailable` | the host has no way to carry it out, so nothing was sent: a host inside another program fails at once each action that program gives it no way to ask for. `unavailable (why)` is one the host cannot carry out just now, with the reason |

**Vendor orders.** From API 0.17, a plugin's order starts from empty carts, sends only the items it
was given, and clears only its own rows, a refusal included. A count is of every copy, for items
that do not stack too, and each such copy needs a slot of its own. The vendor can answer before the
pack or the purse shows it, so check for delivery before the next order.

**Which refusal is an action's.** A server refusal names no request: `Communication_WeenieError`
(`0x028A`) and its form with a string (`0x028B`) carry only a reason, and
`Character_ServerSaysAttemptFailed` (`0x00A0`) and `Trade_TradeFailure` (`0x0207`) only the object
they are about. So an action takes a refusal as its own by what it is about: one naming an object
settles only an action on that object (a buy or a sale also takes one naming the vendor or the
character, the server's refusal of a whole transaction, whose reason comes with its
acknowledgement), and one of something the character said (a tell to someone who is not there, a channel, a chat
emote, a message blocked by a squelch, a gag, the notice that someone told is away) settles no
action, whatever is outstanding when it arrives. Any other refusal settles the action outstanding.
Movements, pre-game operations and HTTPS requests are settled by their own signals.

| action | sends | settles when | timeout | domain |
|---|---|---|---|---|
| `act.select(id)` | nothing (a local selection) | the object is selected | 2 s | none |
| `act.clear_selection()` | nothing (nothing is selected, as the Escape key leaves it) | nothing is selected | 2 s | none |
| `act.close_container([id])` | the close of the open corpse or chest, as its window's close button sends it; with none open, or `id` naming another, it fails at the call | the corpse or chest is closed | 10 s | `loot` |
| `act.appraise(id)` | an appraisal request, without opening the examination window | the appraisal arrives; the value is the appraisal | 5 s | none |
| `act.confirm(question, yes)` | the answer to a question about the plugin's own act: a `craft.confirm` question about its combine, or a `game.confirm` question after its give or use; any other question fails as `not_yours`, one already answered or gone as `no_such_question` | the question is answered | 2 s | `craft` for a craft question; none after a give or use (the give or use took its own) |
| `craft.recipes(items)` | a query of what `items` (1 to 64 of the character's own; any other is refused at the call) make used on one another, to a world that offered recipe answers; to any other it fails as `no_recipes`. One plugin's queries go a second apart at most | the world answers: the value is a list of `{ item, target, recipe, skill, difficulty, chance, makes = { name, wcid, count }, fails = { item_lost, target_lost } }`, one for each ordered pair with a recipe, `chance` the character's now (0 to 1); a world that says it was asked too soon fails it as `too_soon`, and one that finds an item not the character's as `not_held` | 10 s | none (it reads, and changes nothing); needs the `craft.recipes` capability |
| `act.use(id)` | a use | the use is acknowledged; or, for an item the client moves itself (into the pack, onto the body), when it has moved | 10 s | `loot` for a container or corpse, `nav` otherwise |
| `act.use_on(item, target [, opts])` | one use-with-target request, as the interface for plugins sends it: `target` taken for the use (the player's selection left as it is), and an item the character wields used as a targeted use's second click, so it stays in hand and its own spell is cast; an item used on what it does not take sends nothing (`refused by the client`) | the use is acknowledged | 20 s (a healing kit used in a fighting stance takes some ten seconds) | `heal` for a healing kit, or a wielded item's spell with `purpose = "heal"`; a wielded item's spell `buff` on oneself or what one holds, on anyone else `support` when the spell helps (the spell table marks it beneficial) and `combat` when not; `craft` otherwise |
| `items.move(id [, container [, slot]])` | a put-in-container | the item is in the container, or the client's item request is answered | 20 s (the server walks to an item in the world and waits while the character is busy) | `loot` from an open corpse or chest, `craft` otherwise |
| `items.split(id, count [, container])` | a split into a container | the stack has shrunk | 10 s | as `items.move` |
| `items.merge(id, target [, count])` | a merge | the stack has shrunk or gone | 10 s | as `items.move` |
| `items.drop(id)` | a drop | the item is on the ground or gone | 10 s | `craft` |
| `items.give(id, target [, count])` | a give | the item has left, or its stack has shrunk | 10 s | `trade` |
| `items.wield(id [, opts])` | a wield where the item goes; armor and clothing are worn on all they cover. With `{ offhand = true }` (API 0.17), a one-handed melee weapon goes to the left hand, on worlds with dual wield | the player wields it, in the left hand when that was asked | 10 s | `combat` for a weapon, caster or ammunition; else `craft` |
| `items.unwield(id)` | a put-in-container to the main pack | as `items.move` | 10 s | as `items.wield` |
| `items.inscribe(id, text)` | an inscription | at once | 2 s | `craft` |
| `items.salvage(ids [, tool])` | the salvage of the items, with the pack's salvaging tool when none is named | every item has left the pack (salvaged into bags), or the use is acknowledged | 10 s | `craft` |
| `items.salvage{ ids = ids, panel = true }` | the items put in the open salvage panel, then its Salvage button (fails when no panel is open) | as `items.salvage` | 10 s | `craft` |
| `items.open_salvage([tool])` | a use of the salvaging tool (the pack's when none is named), which opens the salvage panel | the panel is open with that tool | 10 s | `craft` |
| `vendor.buy{ … }` | the items added to the buy list (a stackable one given first the stack size the vendor's list gives it when it shows the stock, so the count asked for is bought), then a buy of the list, and the order's own rows cleared | the vendor answers | 10 s | `vendor` |
| `vendor.sell(ids)` | the items added to the sell list, then a sale of the list, and the order's own rows cleared | the vendor answers | 10 s | `vendor` |
| `vendor.close()` | nothing (the window closes); only the shop that was open when it was asked, and only while its carts are empty | the vendor is closed | 2 s | `vendor` |
| `vendor.fill_components([max_price])` | nothing (the buy list is filled) | at once | 2 s | `vendor` |
| `trade.open(player)` | a use of the player, which opens a trade | the trade is open | 20 s | `trade` |
| `trade.add(id)` | an add to the trade | the item is on the player's side | 10 s | `trade` |
| `trade.accept()`, `decline()`, `reset()`, `close()` | the matching trade message | the trade shows it | 10 s | `trade` |
| `social.fellowship_create(name [, share_xp])` and the other fellowship actions | the matching fellowship message; a recruit or a leadership the client would not send fails `refused by the client`, naming the check that stopped it in brackets: `(not in a fellowship)` when the character is in none, a recruit of a target that is not a player the client knows `(not a player)`, a leadership of the character itself `(the character itself)`, or of one not in the character's fellowship `(not a member)` | the fellowship shows it | 10 s | `social` |
| `social.friend_add(name)`, `friend_remove(id)` | the matching friends message | the friends list shows it | 10 s | `social` |
| `social.answer(question, yes)` | the answer to a question put to the character (`social.question`: a fellowship invitation, an allegiance sworn to it, a Yes/No after the player's own give or use), as the player's click on the game's box sends it; the box closes. A question already answered, by the player or another plugin, or taken back fails as `no_such_question` | the question is answered | 2 s | `social` |
| `character.raise_skill(id)`, `raise_attribute(id)`, `raise_vital(id)` | a raise by one, at its experience cost | the level has risen | 10 s | only with a gesture |
| `character.set_shortcut(slot, id)` | the object put in shortcut slot `slot` (1 to 18) as the player dropping it there would, or with no `id` the slot's shortcut removed; an empty slot to empty fails at the call | the slot holds it, or nothing | 10 s | only with a gesture |
| `character.use_shortcut(slot)` | a use of what shortcut slot `slot` (1 to 18) holds, as `act.use` sends it; an empty slot fails at the call | as `act.use` | 10 s | as `act.use` |
| `bindings.capture()` | nothing: the host's prompt for a key | the player presses one (`{ key, token }`) or cancels (nil) | none | only with a gesture |
| `bindings.bind(target, token)` | nothing: the key given to the target, taken from whatever had it | the key map holds it; the value is what it was taken from | none | only with a gesture |
| `bindings.unbind(target, key)` | nothing: the key taken off the target | the key map no longer holds it | none | only with a gesture |
| `character.train_skill(id)` | the training of an untrained skill, at its price in skill credits; a skill trained already, or one the game doesn't let the player train, fails at the call | the skill is trained | 10 s | only with a gesture |
| `character.set_option(name, value)` | the option change (`name` in snake case: `view_combat_target`) | the option reads the value | 2 s | only with a gesture |
| `quests.abandon(id)` | the abandon of that contract, as the quest panel's Abandon button sends it; a contract the character does not hold fails as `refused by the client`, and on a world whose game has no contracts as `unavailable (this world has no contracts)`, nothing sent | the contract is gone from `quests.list` | 10 s | only with a gesture |
| `quests.refresh_flags()` | `@myquests`, and behind it a command no server has, whose answer ends the list: two of the plugin's chat lines ([the chat allowance](api.md#the-chat-allowance)); none when it joins a request already out, as a second ask does; a plugin without two left fails at the call | the answer's end, or the server not answering: the value is what `quests.flags()` then answers | 10 s, after which a server that answered nothing is taken as not sharing its flags | none |
| `combat.set_mode(mode)` | the combat toggle, when the mode differs | the character is in (or out of) a combat mode | 5 s | `combat` |
| `combat.attack(target [, opts])` | the target's selection, then the combat window's power, height and release | a swing ended or begun, or the attack sequence's end with no refusal ([automation](automation.md)) | 20 s | `combat` |
| `magic.cast(spell [, target])` | a selection of the target, then the cast | the cast is acknowledged | 10 s | `buff` on oneself or what one holds; on anyone else `support` when the spell helps (the spell table marks it beneficial: a buff, a protection) and `combat` when not; `heal` asked for as a heal. With no target a spell lands where the client casts it: on oneself for a self spell, else on the selection, else nowhere (`buff` when it helps, `combat` when not) |

A spell is cast in magic stance only, as the spell bar is only there in it: a cast asked for in
any other stance fails `not_in_magic_mode` and nothing is sent (a server lets such a cast end with
nothing cast). `fight.ready_magic()` ([automation](automation.md)) takes up a caster and enters
the stance.

A cast that ends well was cast: it may still have been resisted. A server that refuses one in words
acknowledges it as done all the same, so a line of the server's over the view before the character
says the spell's words, or at any time for a wielded caster's own spell, is its refusal.

A server's refusal of anything the player asked for fails the action outstanding at the time.
