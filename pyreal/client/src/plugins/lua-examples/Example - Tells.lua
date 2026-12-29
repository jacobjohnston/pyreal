-- Runs in the background and logs every tell you get to the Lua console.
-- Scripts that only register events keep running until you press Stop.
on("chat", function(text, chatType)
  if text:find("tells you") then
    print(os.date("%H:%M") .. "  " .. text)
  end
end)
print("Listening for tells. Press Stop to end.")
