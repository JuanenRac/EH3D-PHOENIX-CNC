# EH3D-PHOENIX-CNC: status

## Current state

EH3D-PHOENIX-CNC works on a computer against simulated machines: a docking window and a command line that drive a controller behind a guard that fails closed, run a program with pause, stop and the emergency stop, resume it after a failure, check it with a long list of checks, draw and time it, import drawings and boards, and send it to the server. GRBL, grblHAL and Marlin have been tried against simulators of their dialects, on simulated cables that cut, spoil and silence the lines, from fixed seeds. Nothing has run on a real machine.

## Recent work

A jog that the controller refuses no longer leaves the guard believing a jog is in progress, so a Home or a Resume right after it is no longer a false stop. Two more wizards, the rectangular and the round pocket, join the drill array (all three off until the motion file switches them on), and a panel of the wizards shows the program they make and loads it only after a confirmation. All three make text only and none was cut on a machine; tried with simulators and host tests.

The window follows the position of the machine while a line waits for its `ok`, and a pause of GRBL or grblHAL can also stop the spindle and the coolant (an option, off by default). Both tried against the simulator only. Still to be done on a real machine: with the option on, run a program with the spindle on and the tool clear of the work, press Pause in the middle of a long move, check that the spindle and the coolant stop and the state says Door, press Start and check that the spindle reaches its speed again before the axes move; repeat pressing Start right after Pause, and with the option off check that the spindle keeps turning.

A pass over what prepares and drives a program. Probe and tool setter cycles run in millimetres whatever units were left; zero and touch-off write the work system in use; the height map refuses what it cannot correct and invents no position; a mirror and a transformation no longer change what they should not; a macro that starts the spindle asks; the recovery file stays until the machine stands still and a zero shifted by hand refuses a recovery; DXF, SVG and plotter drawings are read with their units, transformations and arcs or refused; the log, the resume refusals and the server and queue lines are in the eight languages; and the head of the path view fits a narrow panel. Decisions taken the cautious way: what cannot be corrected, measured or rebuilt is refused. All of it with simulators and host tests.

A safety pass over the link to the server, the queue and the starts in the middle of a program. The emergency stop of the window also goes to the machine of the server; a running program cannot be replaced; a stop or an alarm stops the queue, also between two runs; a restart says its way of moving; and a start is refused where an arc goes on unsaid, with `G93`, `G95` or `G43`. Decisions taken the cautious way: the emergency stop is sent to the server whenever a job is not known to be over (a latched machine needs an administrator to release it), and what cannot be written back is refused instead of guessed. All of it with simulators and a stand-in server. Board files with an error are refused, and so is a drill file whose format, zeros or units would be supposed (`pcb_allow_assumed_drill`, off), unless `pcb_drill_format` states what it leaves out (`ask`).

The window has a panel «Attachments» (the shared `eh3d-attachpanel`): the data sheets, manuals and other files of the project are listed, attached, linked to a part, extracted and removed after a question, and shown beside the list (`eh3d-project.md`). The panel itself is tested in EH3D-COMMON; it has not been tried on a screen by a person.

The menu File of the window opens, saves, imports, takes and extracts an `.eh3d` project and asks before it writes one that is not its own. The command `project` keeps the work in the branch `cnc/` of an `.eh3d` project (`eh3d-project.md`): the other branches keep their bytes, copies taken from them are told as out of date and imported files keep their original with a report. The window became a docking window of sixteen panels with four workspaces; the guard that fails closed is in the session and in the window; grblHAL, Marlin and Klipper (through Moonraker over HTTP) are driven like GRBL; the Gerber and Excellon files of a board are cut as isolation, profile and drill programs; and a record decides the engine of the scripts of the post-processors. The README files, this page and the register of requirements agree on what exists and what is missing; the register is the one that says it. It does not write over a project another program saved since it was read, and offers to read it again or to save under another name.

The editor colours the G-code, the window chooses among simulated controllers and `--part-probe` finds the centre and size of a simulated part (off by default). Simulators and host tests only.

## Capabilities

The official state of each capability is in `REQUIREMENTS.md`. The register has 238 requirements: 230 implemented, 2 prototype, 6 planned and 0 validated. By progress: 230 done, 2 partial, 0 pending and 6 blocked. This page never states a state that `REQUIREMENTS.md` does not.

## Open questions

* Which real machine is the first one: the GRBL machine of the workshop or another.
* Whether the engine of the scripts of the post-processors (Lua in a sandbox, in the build with the feature `scripts`, which the window brings) is wanted in the release of the window as it is built now, or only in a build that asks for it.
* How the 3D view should show the height of the cuts.

## What it needs from other repositories

* EH3D-COMMON: the controller interface and the simulated controller, the view, the docking frame, the server client and the project container. The workflows take its tag v0.4.9.
* EH3D-CORE-LIBS: the readers of Gerber and Excellon files. The workflows take its tag v0.1.9, which holds the notices of what the drill reader supposes.
* A real machine with GRBL, grblHAL, Marlin or Klipper, a probe, a tool setter and a changer, for the proofs that no simulator can give.

## Known technical debt and omitted tests

* 1730 tests (`#[test]` lines of `src/` and `tests/`; nine of them keep this register true); all of them run on a computer against simulated machines, with fixed seeds where chance is involved.
* No test has driven a real controller: the serial port is a build feature (`serial`) that the release packages include and it has never been opened on a machine.
* The look of the window has been seen on a computer by its pictures only; no operator has used it at a machine.
* The look-ahead and the time estimates are checked for consistency, never against the time a real machine takes.
