# EH3D-PHOENIX-CNC: not yet

Good ideas that are not in the current version. Writing them here keeps anybody from implementing them early or twice.

| Idea | Why not yet | Revisit when |
|---|---|---|
| A real machine as the first proof | No real machine has been connected; the proof needs a person at a machine with the emergency stop in reach | the owner has a machine ready for the first run |
| A post-processor of a real controller written as a script | The Lua engine of the scripts is built and sandboxed and has only run on a computer, off by default; no post-processor of a real controller has been written with it | a post-processor needs logic that the rules cannot express |
| The controller of HYDRA-UMC | The controller interface lists it, and the controller itself is not written on this side | the contract with HYDRA-UMC is accepted |
| One program that drills and routes with the engines of the two programs of the suite | The engines are separate libraries today and a merged flow needs a decision about the jobs | both engines are used by this program |
| A pendant or a hand wheel | It needs a real device and a decision about the protocol | a device is chosen |
| Closed-loop probing of a part (find the edges and the centre) | The probe works on the table and the tool setter on the length; a part probe needs the real probe first | the real probe has been run once |
| Cameras and live video on the machine | The camera belongs to the vision tool of the suite and to the node of the machine | the vision tool offers a stream |
| Choosing a real controller from the window | A real controller is named on the command line (`--grbl`, `--grblhal`, `--marlin`, `--klipper`); choosing it in the window needs the first run on a real machine | a real machine has been driven from the command line |
| Cloud storage of programs | Programs travel through files and the server; a cloud service needs a decision on privacy | the owner asks for it |
| A text editor with the colouring of the G-code | The editor has numbers, find and replace and notes; colouring needs a drawing layer that the window does not have | the window has a text layer with spans |
| Canned cycles in the autolevel | The expansion used for the path leaves out the reversal of the spindle in tapping, so it cannot be sent to a machine as it is | a program for the autolevel needs drilling cycles |
| `G87` and `G88` of LinuxCNC, the taper and the compound slide of its `G76` | LinuxCNC documents `G87` and `G88` as accepted with an undefined behaviour, so they are left as written and said; its public text does not give the geometry of the entry and exit taper (`L`, `E`) or of the compound slide angle `Q` | a published description of that geometry, or a controller to compare with |
| The macro calls of `G65` with their arguments, and the `IF`, `WHILE` and `GOTO` of the macro languages of other controllers | The numbered programs of `M98` follow the public documentation of LinuxCNC, which does not give these; a variable of a macro language can have no value at all, which this reader does not have | a public description that can be followed, or a controller to compare with |
