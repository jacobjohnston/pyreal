-- Prints who and where you are, then counts down.
print("Hello, " .. me.name)
print(("Health %d / %d   Mana %d / %d"):format(me.health, me.maxhealth, me.mana, me.maxmana))
print("You are at " .. me.coords)

for i = 3, 1, -1 do
  print(i .. "...")
  sleep(1000)          -- sleep never freezes the game
end
chat("Hello from Lua!")  -- shows in your chat window only
