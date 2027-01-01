# Plugins

A plugin adds commands to the Plugins menu of Mechwright Studio. It is a folder with a `plugin.json` file and whatever the commands need: build scripts, or programs in any language.

A complete example is in [`samples/plugins/hole-plate`](../samples/plugins/hole-plate).

## Installing

| How | What happens |
|---|---|
| Plugins → Install a plugin folder… | The folder you pick is copied into the plugins folder |
| Plugins → Open the plugins folder | Shows the folder, to add, change or delete plugins by hand |
| Plugins → Read the plugins again | Picks up plugins and changes without restarting |

The plugins folder is `plugins` next to the program's settings: `%APPDATA%\Geekatplay\Mechwright\plugins` on Windows. "Open the plugins folder" always shows the right place.

A plugin's program runs with your rights, like any program you start yourself. Install only plugins you trust.

## plugin.json

```json
{
  "name": "Hole plate",
  "version": "1.0",
  "author": "Your name",
  "description": "One line about what the plugin is for.",
  "commands": [
    {
      "title": "Add a mounting plate",
      "description": "Shown when the pointer rests on the command.",
      "script": "plate.mws"
    },
    {
      "title": "Report the size of the model",
      "run": ["python", "size.py"],
      "send": "stl"
    }
  ]
}
```

| Field | Meaning |
|---|---|
| `name` | Shown in the Plugins menu. Without it the folder's name is used. |
| `version`, `author`, `description` | Optional. The version and the description are shown in the menu. |
| `commands` | The menu entries. Each needs a `title` and either `script` or `run`. |

A plugin whose `plugin.json` cannot be read still appears in the menu, with the reason.

## Script commands

`"script": "plate.mws"` runs a [build script](SCRIPTING.md) from the plugin's folder on the open project, as one undo step. Scripts can call every tool in the [API](API.md). If a line fails, nothing is changed and the error names the line.

The file must be inside the plugin's folder.

## Program commands

`"run": ["python", "size.py"]` starts a program in the plugin's folder: the first item is the program, the rest its arguments. A program that ships in the plugin's folder is started from there; anything else is looked up on the PATH. The window stays usable while it runs. One plugin program runs at a time.

The program is told where things are through environment variables:

| Variable | What it holds |
|---|---|
| `MECHWRIGHT_PROJECT` | A copy of the open project as a `.gpb` file. Changing it does not change the open project. |
| `MECHWRIGHT_MODEL` | The selection, or everything shown, as a mesh file. Only set when the command has `"send"`: `stl`, `3mf`, `obj`, `glb`, `ply` or `step`. |
| `MECHWRIGHT_SELECTION` | The ids of the selected parts, separated by commas |
| `MECHWRIGHT_OUT` | An empty folder for results |
| `MECHWRIGHT_EXE` | The Mechwright program, for `--call` and `--run` |

When the program ends, every file it left in `MECHWRIGHT_OUT` is taken into the open project, in name order:

| File | What happens |
|---|---|
| `.step`, `.stp`, `.stl`, `.obj`, `.3mf` | Brought in as solid parts, mended if not closed |
| `.mws` | Run as a build script |
| `.kicad_pcb` | Brought in as a board outline |
| `.gpb` | Opened as a project (you are asked first if there are unsaved changes) |

The last line the program prints is shown in the window. If the program ends with an error code, nothing is taken in and the last line it wrote to the error stream is shown instead.

### Working on the project from a program

The quickest way to change the open project is to write a build script into `MECHWRIGHT_OUT`:

```python
import os
with open(os.path.join(os.environ["MECHWRIGHT_OUT"], "result.mws"), "w") as f:
    f.write('add_gear teeth=24 module=2 thickness=6 name="made by a plugin"\n')
```

To read the project, or to work on a copy without the window, run the program itself:

```
"%MECHWRIGHT_EXE%" --call list_parts {} --project "%MECHWRIGHT_PROJECT%"
```

`--call` prints the tool's result as JSON. See [MCP.md](MCP.md) and [API.md](API.md).
