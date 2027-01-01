# Using Mechwright from an AI assistant or a script

Mechwright Studio can be driven without its window in two ways. Both run the same tools, listed in [API.md](API.md).

| Way | Command | Use it for |
|---|---|---|
| MCP server | `mechwright --mcp` | AI assistants that speak the Model Context Protocol |
| One-shot call | `mechwright --call TOOL '{json}'` | Scripts, batch files and other programs |

## MCP server

```
mechwright --mcp [project.gpb]
```

`mechwright mcp` is accepted as well, to match the other Geekatplay apps.

The server uses MCP's standard stdio transport: JSON-RPC 2.0, one message per line, on standard input and output. It opens no window and keeps one project in memory for as long as the client stays connected. If a project file is given, it is loaded first.

| Property | Value |
|---|---|
| Server name | `mechwright` |
| Protocol revisions | `2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05` (the client's choice is used when it is one of these) |
| Longest message | 4 MiB. A longer line is answered with an error and skipped; the session continues. |
| Tool annotations | `readOnlyHint`, `destructiveHint`, and `openWorldHint` on the tools that reach other programs |
| Capabilities | Tools. No resources or prompts. |
| Results | Each tool returns a JSON object, both as `structuredContent` and as text in `content`. |
| Errors | A tool that fails returns a normal result with `isError: true` and a sentence saying what to change. The project is left exactly as it was. An unknown tool or method is a JSON-RPC error. |

### Connecting an MCP client

Most MCP clients are set up with an `mcpServers` entry in their configuration file. Use the real path of the program (this is where the install script puts it on Windows):

```json
{
  "mcpServers": {
    "mechwright": {
      "command": "C:\\Users\\YOU\\AppData\\Local\\Programs\\Mechwright\\mechwright.exe",
      "args": ["--mcp"]
    }
  }
}
```

Clients that are set up from a command line take the same two things: the program path as the command, and `--mcp` as its argument.

### What a session looks like

A typical request, "make a 60 × 40 × 20 mm box with 2 mm walls and a hinged lid, check the lid opens, and export it", becomes:

| Step | Tool | Arguments |
|---|---|---|
| 1 | `add_extrusion` | `{"rect": [60, 40], "corner_radius": 6, "height": 20, "wall": 2, "name": "tray"}` |
| 2 | `add_box` | `{"width": 60, "depth": 40, "height": 2, "position": [0, 0, 20], "name": "lid"}` |
| 3 | `add_joint` | `{"part": 2, "kind": "hinge", "pivot": [0, 20, 20], "axis": [1, 0, 0], "min": -100, "max": 0}` |
| 4 | `check_fit` | `{"sweep_joint": 3}` |
| 5 | `ready_to_print` | `{"printer": [256, 256, 256]}` |
| 6 | `export` | `{"path": "D:/prints/box.3mf"}` |
| 7 | `save_project` | `{"path": "D:/prints/box.gpb"}` |

Every `add_*` and `update_part` call answers with the measured size and volume of what was built, so the assistant can confirm dimensions instead of assuming them.

`ready_to_print` runs every check in one call, moves the whole mechanism through its range, and lists only what is wrong, worst first, each with its place and a way to put it right. Pairs that are meant to touch are named in `ignore`.

`attach_spring` lets a spring push a joint, and `run_mechanism` then says whether the mechanism runs, how fast and for how long, with less and with more friction than expected, and where the energy goes. A spring drawn by hand is given by its `rate` and its `room`; what overlaps in that room is then listed under `springs` by `check_motion`, and is not a collision. With `went` and `took`, how far and how long a printed one really ran, it also says which friction explains that.

`add_test_print` adds pieces that show how stiff, strong or slippery a print of a material is, and `compare_test_print` sets what was measured on them, or on any spring, beside the calculation. Values the user keeps in the window (Settings, Printer) are used by all calculations here as well; `list_materials` marks such a material with `measured`.

`export_blender_script` writes the design as a Python script that builds the same parts again in Blender, with their joints.

To work in the project the user has open, call `work_in_window`: see [below](#in-the-users-window). To show a project of your own to the user, call `show_in_window`: it saves the project and asks the open Mechwright window to load it, or starts the application. To have the meshes checked for a particular printer, call `send_to_meshwright`.

### In the user's window

After `work_in_window` every tool reads and changes the project that is open in the Mechwright window, until `work_in_window` is called with `"on": false` or the client disconnects.

| | |
|---|---|
| What the user sees | Each call that changes something appears at once, as one step of Undo. The status bar shows that an assistant is at work, and the user can end it there. |
| What you see | The project as it is at each call, with everything the user did in between. `selection_in_window` tells which parts the user has selected, or selects parts to point them out. |
| When both change something | The change is calculated in this process. If the user has changed the project in the meantime, it is calculated again from the new state, a few times if need be. Nothing the user did is overwritten. |
| `undo`, `redo`, checkpoints | Work as long as the user has changed nothing since; after that they are empty, so that a step back never takes the user's work with it. |
| `save_project` | The window saves its project, to its own file or to `path`. |
| Not available | `open_project`, `new_project` and `save_script`. |
| Another project in front | If the user goes to another project, calls fail with a sentence that says so. Call `work_in_window` again to work in that one. |
| Your own project | Is put aside and is back afterwards, also when the window is closed. |

If no window is open, `work_in_window` starts the application. The user can switch this off in Settings → Other apps.

## One-shot calls

```
mechwright --call TOOL [JSON] [--project FILE.gpb] [--save]
mechwright --call TOOL [JSON] --window
```

| Part | Meaning |
|---|---|
| `TOOL` | A tool name from [API.md](API.md) |
| `JSON` | The tool's arguments as a JSON object. Omit for tools without arguments. |
| `--project FILE.gpb` | Load this project before running the tool |
| `--save` | Save the project back to that file afterwards |
| `--window` | Instead of `--project`: run the tool in the project that is open in the window |

The result is printed as JSON. On failure the reason is printed to standard error and the exit code is 1.

```
mechwright --call gear_info "{\"teeth\": 20, \"module\": 2, \"mate_teeth\": 40}"
mechwright --call list_parts --project samples/demo.gpb
mechwright --call export "{\"path\": \"D:/prints/demo.3mf\"}" --project samples/demo.gpb
```

## Working in bigger steps

| Tool | Use |
|---|---|
| `batch` | Many calls as one step: all happen or none. `"$0.id"` in an argument stands for the `id` in the first call's result. |
| `undo`, `redo`, `checkpoint`, `restore_checkpoint` | Take back a wrong step without rebuilding |
| `snapshot` | A picture of the model, optionally cut open. Over MCP it arrives as an image. |
| `save_script`, `run_script` | Write the session down as a build script, and replay one |

## Other options

| Command | Prints |
|---|---|
| `mechwright --run SCRIPT.mws [--project FILE.gpb] [--out FILE.gpb]` | Runs a [build script](SCRIPTING.md) and prints its result; saves to `--out`, or back to `--project` |
| `mechwright --tools` | Every tool with its JSON Schema, as JSON |
| `mechwright --api-docs` | The API reference as Markdown (this is how `docs/API.md` is produced) |
| `mechwright --slicers` | The slicers found on this computer |
| `mechwright --for SLICER OUT.3mf --project FILE.gpb [--program EXE]` | Writes a project for `bambu`, `creality`, `orca` or `prusa`, with your printer and filaments |
| `mechwright --bambu OUT.3mf --project FILE.gpb` | The same for Bambu Studio |
| `mechwright --licence [KEY]` | Shows the licence, or adds a commercial one; `--licence remove` takes it off |
| `mechwright --version` | The version number |
| `mechwright --help` | This list of options |

## Limits to know about

- The MCP server and the window are separate processes. Unless you work in the window (`work_in_window`), each has its own project: `show_in_window` hands the saved file to the window and does not keep the two in step afterwards.
- While the user holds the mouse button or has a file dialog open, the window does not answer. A call then waits up to 20 seconds and fails without changing anything.
- `show_in_window` and `send_to_meshwright` start or contact other programs on this computer. The window asks the user before replacing unsaved work.
- `export` and `save_project` write wherever the path says. Give absolute paths.
- `export` chooses the format from the extension: `.3mf`, `.stl`, `.obj`, `.glb`, `.ply` or `.step`. A path ending in `.zip` writes a pack with one file per part (`format` chooses the files inside); `separate: true` writes loose files instead; `ids` with one id exports one part. `split_parts` turns parts made of separate bodies into one part each and lays everything out on the plate.
- Fonts for `add_text` are the font files installed on the computer, named by file name (`arial`, `segoeui`). `list_fonts` shows them.
