-- A script of a post-processor for Marlin, where the P of a G4 is in milliseconds and its S in seconds: a program that dwells with G4 P in
-- seconds (as GRBL and LinuxCNC read it) gets S instead, so that "G4 P2" waits two seconds and not two thousandths.
-- Do not use it on a program that already writes G4 P in milliseconds.
local lines = ...
local out = {}
for _, line in ipairs(lines) do
  local code, comment = line:match("^([^;(]*)(.*)$")
  local dwell = false
  for g in code:upper():gmatch("G%s*([%d.]+)") do
    if tonumber(g) == 4 then dwell = true end
  end
  if dwell then code = code:gsub("[Pp](%s*[%d.]+)", "S%1", 1) end
  out[#out + 1] = code .. comment
end
return out
