# Threat model - EH3D-PHOENIX-CNC

This note says what the program protects, what it does not trust, where input enters, what stops a mistake and what is left open. It is written from the code and the scope of the repository. The program has run only against simulators (`simulator` and `host-test` evidence); nothing was tried on a real controller, spindle or machine.

## What is protected

* The person at the machine and the machine itself: a program that runs outside the travel, through a keep-out box, plunges at rapid speed, cuts with the spindle off, or goes beyond the feed and speed of the material.
* The controller: the lines that address the controller itself (those that start with `$`) are not sent from a program unless the settings allow it.
* The jobs: a program that was left in the middle resumes only after the operator answers, and only when it is the same program (its SHA-256 is saved) and the work zero was not shifted by hand.
* The secrets of the person: the token of the EH3D server.

## What is not trusted

* Every G-code program, whoever wrote it. It is checked before it starts and judged line by line while it runs.
* Every input file: drawings (HPGL, DXF, SVG), Gerber and Excellon files, tool tables, material libraries, macros, post-processors, profiles, height maps and recovery files. They are read with size limits and with errors that name the line.
* The scripts of a post-processor (Lua): code that somebody else wrote.
* The answers of the controller and of the server: a silent link, a position that is not a number or that jumps, or a lost answer is a fault, not a success.

## Entry points

1. **G-code programs and the lint** (`progcheck`, `lint`, `cycles`, `cutcomp`, `wcs`, `guard`): travel, keep-out boxes, rapids below the surface, cuts with the spindle off, feed and speed limits, canned cycles, compensation, work systems and tool length offsets. Analyses are exercised with random programs from a fixed seed (`src/fuzz.rs`), including the mistakes: a number with no word, a huge number, a comment that never closes and text of other alphabets.
2. **The controller link** (`src/link.rs`, `src/guard.rs`). The simulator is the default. A serial port (GRBL, grblHAL, Marlin; the build feature `serial`, which the release packages include) or Klipper through Moonraker over HTTP is opened only when the person names the port or the address, on the command line or in the window (there a choice alone opens nothing: a warning has to be accepted and Connect pressed). The guard between the program and the controller fails closed: a controller that falls silent while it may be moving is stopped and refused until the operator resets it; an order that moves is never sent a second time; only a read may be tried again; a target of the jog that is not renewed in time leaves the machine still; one move order at a time. Every option of the guard is a switch of the motion file with the safe way as the default.
3. **The post-processors.** The rules (header, footer, words to replace or drop) are declarative and always available, with limits (a file of at most 16 KiB, 128 rules, 10 million lines). Scripts are off by default (`post_scripts = off`), exist only in a build with the feature `scripts`, run in a sandbox that loads only `string`, `table` and `math`, with no files, no system, no `load`, no `pcall`, a limit of steps, a limit of memory, limits on pattern work and limits on lines and bytes of output. A script that is bytecode, a link, a path out of its folder, not UTF-8 or too big is refused, and a failure of any kind leaves the program as it was. The engine is a C library (Lua 5.4, vendored by the `mlua` crate), so its code runs in the process; that is the price of the choice, recorded in the decision note.
4. **The EH3D server.** A program can be sent as a job and the stop and jog routes of a machine on the server are used. The token is kept out of the output and, with the other programs of the suite, in the keychain of the system by the common client.
5. **Recovery files** (`src/recovery.rs`): they say which program, which line and which job; a changed program or a shifted zero is not resumed.
6. **Files written:** only what the person asks for or the program's own settings and recovery files; a file that exists is never written over by accident.

## Controls that stand

* Fail closed on every doubt; the safe state is stopped.
* Everything that moves or fires a machine is behind an explicit choice (a named port or address) or a switch that is off by default.
* Exit codes: `1` a check that did not pass, `2` a wrong use, `3` warnings only.
* Tests for each rule, with a fixed seed where input is random.

## What is left open

* **Not independently reviewed.** The safety review that was run on the suite looked at the server, the nodes and the laser program; the code of this program (the analyses, the readers, the guard and the window) was not in its scope and no independent review of it exists.
* **Lua in the process.** The sandbox removes the dangerous parts of the language and counts work, but the interpreter is C code in the process. The scripts are off by default for that reason; the switch and the limits are not yet reachable from the Studio of the server.
* **The three systems.** The test that the same lines come out on the three systems has only run on the system of the build; macOS is not in the matrix of the tests of the engine.
* **The real machine.** A script, the guard and the stop have only been tried on a computer against simulators; the timing of a real controller and a real spindle is not tested.
* **The readers of formats** (Gerber, Excellon, HPGL, DXF) are shared libraries of the suite; hostile files are covered by their tests, but the corpus is small, and a very large or deliberately deep file can still make the program slow or use a lot of memory.

## Not a boundary

The program is an operator tool on the computer of the operator. It does not protect against someone who already has the account of the operator, the motion file or the port of the controller. The protection is against a wrong program, a wrong number, a silent link and a script that misbehaves.
