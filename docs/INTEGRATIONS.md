# Blender and ComfyUI

Mechwright Studio exchanges models with Blender in both directions and can be used as nodes in ComfyUI. Both pieces are in the `integrations` folder.

Both talk to the open Mechwright window on this computer only. For that, Settings → Other apps → **Accept files from other apps** must be on (it is by default), and Mechwright Studio must have been started at least once so it can be found.

## Blender

### Installing the add-on

1. In Blender: Edit → Preferences → Add-ons → Install from Disk.
2. Pick `integrations/blender/mechwright_bridge.py`.
3. Tick "Mechwright Bridge".

It works in Blender 3.6 and later. The buttons are in the 3D view's side bar (press N), on the Mechwright tab, and in File → Import and File → Export.

### From Blender to Mechwright

Select one or more objects and press **Send Selected to Mechwright**. Each object arrives as a solid part with the object's name, as it looks with its modifiers applied. Meshes that are not closed are mended on the way in. If Mechwright is not open, it is started.

### From Mechwright to Blender

| From | How |
|---|---|
| Mechwright | File → Send to → Send to Blender. An open Blender with the add-on brings the model in within a second. Without the add-on, or with Blender closed, Blender is started with the model. |
| Blender | Press **Get Model from Mechwright**. |

Either way you get what is selected in Mechwright, or the whole design if nothing is selected: one object per part, each with a material in the part's colour.

Untick "Receive from Mechwright" in the add-on's panel to stop Blender bringing models in by itself.

### As a script

File → Export → **Python script for Blender** writes a `.py` file that builds the design again in Blender: parts from their measurements where they have any, all others as their exact surface, with names, colours, groups, joints and links. It needs no add-on and no Mechwright on the computer that runs it. Open it on the Scripting tab and press Run Script, or start Blender with it:

```
blender --python design.py
```

Settings at the top of the file:

| Setting | What it does |
|---|---|
| `ONE_UNIT_IS_MM` | True: one Blender unit is one millimetre. False: real size in the scene's units. |
| `BUILD` | `"steps"` cuts and joins parts again in Blender. `"surface"` brings in the finished surface of those parts. |
| `CHECK` | Compares every part with its volume, surface and size in Mechwright, and uses the exact surface where they differ. Set it to False when you change sizes. |
| `ANIMATE`, `ANIMATE_FRAMES` | Lets the driving joint run, one turn in so many frames. |

Other programs get the same file with the command `export_blender_script` ([API.md](API.md)).

### Sizes

Mechwright works in millimetres. The add-on converts through the scene's units, so a 20 mm cube is 20 mm on both sides whatever the scene's unit scale is. In a default Blender scene that is 0.02 units.

If you model in Blender with one unit meaning one millimetre and have not changed the scene's units, tick **1 unit = 1 mm**.

## ComfyUI

### Installing the nodes

Copy the folder `integrations/comfyui/mechwright_nodes` into `ComfyUI/custom_nodes` and restart ComfyUI. The nodes are under "Mechwright" in the node menu.

The nodes run the Mechwright program installed on the computer. If it is not found, set the `MECHWRIGHT_EXE` environment variable to the path of the program before starting ComfyUI.

### The nodes

Projects and meshes travel between nodes as file paths (text), so they connect to any node that gives or takes a path.

| Node | Takes | Gives |
|---|---|---|
| Build from Script | A [build script](SCRIPTING.md), optionally a project to build on | A project, and the list of its parts |
| Run Tool | The name of any [API tool](API.md) and its arguments as JSON, optionally a project | A new project, and the tool's result |
| Mesh to Solid Part | The path of an `.stl`, `.obj` or `.3mf` file, a scale, whether to mend it | A project with the mesh as closed solid parts in millimetres |
| Export Mesh | A project and a format (STL, 3MF, OBJ, GLB, PLY) | The path of the file, in ComfyUI's `output/mechwright` folder |
| Picture | A project, a view, a size | An image of the design in its colours |
| Show in Window | A project or a mesh | Opens it in the Mechwright window, starting it if need be |
| Model from Window | A format | What is selected in the open window, or the whole design, as a mesh file and as a project |

A node never changes the project it was given: it writes a new one. Files are kept in `output/mechwright`.

### What they are for

| Chain | Result |
|---|---|
| A 3D generator node → Mesh to Solid Part → Export Mesh (3MF) | A generated mesh, mended and ready for a slicer. Set the scale: generators usually work in units of about 1, so 100 gives a model about 100 mm. |
| Build from Script → Picture → an image model with a depth or outline guide | Pictures that follow the exact shape of a designed part |
| Model from Window → Picture | The same, from what you have open |
| Mesh to Solid Part → Run Tool (`check_overhangs`, `check_walls`) | A printability report on a generated mesh |
| Build from Script → Show in Window | A design made in a workflow, opened for editing by hand |

## How they talk to the window

The open window listens on this computer only, on a port and with a key that change each time it starts. Both are written to a small file that only programs running as you can read. Web pages are refused. The requests are:

| Request | Does |
|---|---|
| `POST /open` with `{"path": ...}` | Opens a `.gpb` project, or takes an `.step`, `.stp`, `.stl`, `.obj`, `.3mf`, `.mws` or `.kicad_pcb` file into the open project |
| `POST /export` with `{"path": ...}` | Writes the selection, or the whole design, to a `.3mf`, `.stl`, `.obj`, `.glb`, `.ply` or `.step` file |
| `GET /ping` | Says whether a window is listening |

The add-on and the nodes are short Python files and show how to use these from your own tools.
