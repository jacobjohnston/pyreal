-- Keeps a pet essence charged: when it has no uses left, refills it
-- with an Encapsulated Spirit. Change the names to match your items.
local ESSENCE = "Imperial Wisp Essence"
local SPIRIT  = "Encapsulated Spirit"

while true do
  local essence = meta.wobjectfindininventorybyname(ESSENCE)
  if essence ~= 0 then
    local uses = meta.wobjectgetintprop(essence, 92)   -- 92 = uses left
    if uses < 1 then
      if meta.getitemcountininventorybyname(SPIRIT) > 0 then
        print("Refilling " .. ESSENCE)
        command("/ub usei " .. SPIRIT .. " on " .. ESSENCE)
        sleep(3000)
      else
        print("Out of " .. SPIRIT .. "; stopping.")
        stop()
      end
    end
  end
  sleep(5000)
end
