-- A script of a post-processor (post_scripts = on in the motion file; `script = post_renumber.lua` in the post-processor, a file in its folder).
-- It gets the lines of the program and a table with their count, and gives back the lines: here every line gets a new number, N10, N20...
-- The marks of a program (`%`) and the lines for the controller (`$`) are left alone, and so are the empty lines.
local lines = ...
local out = {}
local n = 10
for _, line in ipairs(lines) do
  local body = line:gsub("^N%d+%s*", "")
  if body == "" or body:sub(1, 1) == "%" or body:sub(1, 1) == "$" then
    out[#out + 1] = body
  else
    out[#out + 1] = string.format("N%d %s", n, body)
    n = n + 10
  end
end
return out
