-- A script of a post-processor for a controller with no tool changer: every M6 becomes a stop for a change by hand.
-- The spindle is stopped (M5) and the program waits (M0) with the number of the tool in a comment. Nothing is moved: the program has to
-- leave the tool high enough before the change, and it has to start the spindle again after it, as after any M6.
local lines = ...
local out = {}
local tool = nil
for _, line in ipairs(lines) do
  local code = line:gsub("%([^)]*%)", ""):gsub(";.*", ""):upper()
  local word = code:match("T%s*(%d+)")
  if word then tool = tonumber(word) end
  local change = false
  for m in code:gmatch("M%s*(%d+)") do
    if tonumber(m) == 6 then change = true end
  end
  if change then
    -- what else the line said stays, after the stop
    local rest = line:gsub("[Mm]%s*0*6", "", 1):gsub("[Tt]%s*%d+", "", 1)
    out[#out + 1] = "M5"
    if tool then
      out[#out + 1] = string.format("M0 (change to tool %d, set its length, then resume)", tool)
    else
      out[#out + 1] = "M0 (change the tool, set its length, then resume)"
    end
    if rest:match("%S") then out[#out + 1] = rest:match("^%s*(.-)%s*$") end
  else
    out[#out + 1] = line
  end
end
return out
