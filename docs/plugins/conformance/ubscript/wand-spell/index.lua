-- A wielded wand whose own spell takes no target, cast with no target named: a plain use of it.
local cast = await(game.Actions.CastEquippedWandSpell())
print("cast", cast.Success, cast.Error, cast.ErrorDetails)
