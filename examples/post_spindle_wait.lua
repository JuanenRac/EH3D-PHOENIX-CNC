-- A script of a post-processor that waits for the spindle: after a line that starts it (M3 or M4) a dwell of SECONDS is put, unless the
-- next line is a dwell already. The P of the G4 is in seconds, as GRBL and LinuxCNC read it (Marlin reads milliseconds: change it to S).
local SECONDS = 3
local lines = ...
local out = {}
local function code_of(line)
  return (line:gsub("%([^)]*%)", ""):gsub(";.*", ""):upper())
end
local function has(line, letter, number)
  for v in code_of(line):gmatch(letter .. "%s*([%d.]+)") do
    if tonumber(v) == number then return true end
  end
  return false
end
for i, line in ipairs(lines) do
  out[#out + 1] = line
  if line:sub(1, 1) ~= "$" and (has(line, "M", 3) or has(line, "M", 4)) then
    local after = lines[i + 1]
    if not (after and has(after, "G", 4)) then
      out[#out + 1] = "G4 P" .. SECONDS
    end
  end
end
return out
