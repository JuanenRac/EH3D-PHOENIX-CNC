-- A script of a post-processor that says at the top of the program which tools it takes, in the order they are first asked for (the T
-- words), so that they can be got ready before the start. Only a comment is added.
local lines = ...
local seen, list = {}, {}
for _, line in ipairs(lines) do
  local code = line:gsub("%([^)]*%)", ""):gsub(";.*", ""):upper()
  for t in code:gmatch("T%s*(%d+)") do
    local n = tonumber(t)
    if not seen[n] then
      seen[n] = true
      list[#list + 1] = "T" .. string.format("%d", n)
    end
  end
end
local out = {}
if #list > 0 then out[1] = "(tools: " .. table.concat(list, " ") .. ")" end
for _, line in ipairs(lines) do
  out[#out + 1] = line
end
return out
