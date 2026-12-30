# Mechwright Studio

Engineering design for 3D printing: containers, brackets, gears, hinged assemblies. Every part is a closed solid measured in millimetres, so what you design is what prints.

Written in Rust. Windows is the main platform; the code is also meant to build on macOS and Linux.

![Mechwright Studio with the four engineering views](docs/images/manual/views.png)

| | |
| --- | --- |
| ![A six-colour wind-up robot designed in Mechwright](docs/images/klikko_top.png) | ![The same model from the front](docs/images/klikko_front.png) |

The model in the pictures is Klikko, a wind-up robot that prints in one piece with no supports: 27 parts, six colours, gears, cams, a spring and an escapement.

| | |
| --- | --- |
| ![Shapes drawn in the view, solid or hollow](docs/images/shapes.png) | ![The right-click ring with eight named commands round a part](docs/images/manual/ring.png) |
| Draw a shape in any view: drag the base, move up for the height, hold Alt for a hollow wall. | Right-click for the ring: eight commands with their names, each always in the same direction. |
| ![Text with bevel, rounding and bends](docs/images/text.png) | ![A four-bar linkage shown see-through while its bars are set in a form](docs/images/manual/mechanisms.png) |
| Text with a bevel, rounded corners, and a bend about each axis. | Mechanisms are set up in a form and seen in the view before they are added: linkages, cams, gears, hinges and more. |

![The toolbar floating, the options docked left and the panels along the bottom, with two stacked views](docs/images/manual/layout.png)

Every toolbar and panel can be docked to any side, floated, folded, hidden or moved to a window of its own.

## What it does

- A start screen that asks what you want to make: a box with a lid, a case for a board, gears that turn, or an empty plate. "Show me how" leads through the first part in four short steps, done by hand.
- A window you arrange yourself: toolbars and panels are dragged to any side, float, fold, hide or move to a window of their own; one to four views, each of which can have its own window on another screen.
- Blender both ways: an add-on sends selected objects to Mechwright as solid parts and brings models back in their colours, at real size.
- ComfyUI nodes: build a design from a script, turn a generated mesh into a printable solid, export it, or get a picture of it for image models.
- Plugins: a folder with a `plugin.json` adds commands made of build scripts or programs in any language.
- Drop a project, a mesh (STL, OBJ, 3MF), a build script or a KiCad board onto the window to open it.
- Hold Alt while dragging a part or a handle to pull a copy off it; in Edit shape, Alt on a face grows a new section. Rows of copies from typed step, turn and count.
- Every change can be typed: position, rotation and sizes in Properties, and move, turn and stretch for the selected points, edges and faces.
- A right-click ring of eight named commands that keep their directions, so they can be picked without looking.
- A Library window with gears, fasteners, boards, openings, hinges, mechanisms and springs, searched by name. Trays, stackable bins, jars, hooks, tool and battery holders, housings for gauges and displays and channels for light strips are ready to size, and hang on screws, keyholes or openGrid. Bearings, motors, servos, shafts, magnets and aluminium profiles stand in the design at their true size, cut their own seats and are counted as things to buy.
- Every command has one place in the menus, is found by name with Ctrl+K, and can be given any key. The view can be moved like in Blender, Fusion or Bambu Studio.
- A scale bar in every view, so the real size of what is on screen can be read at a glance.
- Mesh check: holes, edges shared by too many faces, faces without area and inside-out surfaces, reported in plain words for each part.
- Publishing package: one command writes a coloured 3MF, an STL per part, pictures from five sides and a listing text ready for MakerWorld, Printables, Cults3D, Thingiverse or Gumroad.
- Ready-made mechanisms: planetary gear sets, cams, ratchets, Geneva drives, print-in-place pin hinges, dovetail slides and screw bosses, each placed assembled with its joints.
- A Print button that says whether the design will print: watertight, nothing starting in mid-air, walls thick enough, moving parts with room, and a fit on your printer's plate. Each problem can be shown, fixed or accepted, with an estimate of weight and time.
- Open in slicer: Bambu Studio, OrcaSlicer, PrusaSlicer, Creality Print, Cura and others found on the computer. One Export window for every format, with a file per part or per colour, and Ctrl+E to do it again.
- Move and turn handles on the selection, and a command search (Ctrl+K) with a form for every command.
- Linkages that move as the real ones do: four-bar, crank and slider, followers riding on cams.
- Belt and chain drives with true tooth forms, the exact distance of the shafts and the belt to buy; cycloidal and strain-wave drives; gearboxes planned from speeds and torque.
- Springs that print, chosen by the force they must give or by their sizes, and snap hooks, clips and living hinges, each with a plain answer how often it will hold.
- Enclosure helpers: openings for USB, HDMI and other connectors, fan mounts, cable channels, board outlines from KiCad.
- Cutting a part in two for printing, drawing sheets as SVG, MP4 recordings.
- Import STL, OBJ and 3MF meshes, mended into closed solids where needed.
- Turntable and motion recordings as GIF, exploded views, pockets cut with a fit clearance.
- Copy, cut and paste between projects; hide, show and isolate parts; view keys.
- Everything works without a mouse, controls have names for screen readers, and the window can be enlarged to 200 %.
- Groups of parts that fold, hide, lock and move as one; things added together, such as a gear set, are a group from the start.
- Lock parts so they cannot be selected or moved by accident, and make parts see-through, one by one or all at once.
- An illustrated manual built into the program, with question marks that open it at the right section.
- Draw a rectangle, circle, outline or wall and pull it up into a solid; type exact sizes at the pointer while you draw. Sums and inches work in every number field: `40/2`, `1in`.
- Boxes, cylinders, cones, spheres, ovals, pyramids and prisms drawn straight in a view: base, then height, then Alt for a hollow wall. Optional modelled infill.
- Join, cut out and keep-overlap between parts, always reversible.
- Edit shape for points, edges and faces: move, turn and stretch them with handles, chamfer and round edges, push and pull faces.
- Metric bolts, nuts, washers and standoffs with printable threads, and matching threaded or clearance holes cut where a bolt sits.
- A library of electronics boards, displays and sensors (Raspberry Pi, Arduino, ESP32 and more): fit one into your box, or get a ready-made case with mounting posts and connector openings.
- A printing-materials table, and a strength check on the real shape: click the faces that are held and pushed, and see stress, bending and idle material in colour. Also a quick estimate by beam formulas.
- A tolerance stack for sizes that must leave a gap, and a parts list with weights, time and prices that saves as CSV.
- Raised text from any installed font, with bevel, rounded corners, weight and bends about each axis. Text is a part like any other.
- Spur, helical, herringbone, ring, rack, worm and bevel gears, with holes for round, D, hex, square and keyed shafts. Gear pairs are placed already meshed and linked.
- Fits by name: choose press, snug, sliding or loose, and the gap follows your printer, nozzle and material. After a change of printer or material the Print panel lists what no longer fits and adjusts it, and a small test plate measures your own printer.
- Anything new is dragged to its place and scaled at the pointer before it is added. Gears scale by their module, screws by the sizes that are sold, and shaft holes, walls and gaps stay.
- Match gears: click any number of loose gears in order, and teeth, positions and joints are made to fit the first. Gears that stand at an angle can become bevel, crossed helical or worm gears for just that angle, so they keep the direction you gave them. The load on the teeth of a train is worked out from the motor.
- Mount gears: a train gets printed pins or steel rods to turn on, with holes to match, and a frame or a board that holds them.
- Hinges and sliders, motion playback, and live collision detection that shows where parts overlap.
- One view or the four standard engineering views.
- Export to 3MF, STL, OBJ, GLB, PLY and STEP: everything in one file, one file per part, or a ZIP pack. 3MF carries each part's colour, material and filament number for Bambu Studio and Orca Slicer, and Export for Bambu Studio writes a ready project with your printer and a PLA, PETG or other filament for each part. A printability check runs on every part.
- Split a model into its pieces and lay them out on the print plate in one step.
- Control from AI assistants over MCP, and from scripts over the command line.
- Build scripts: keep a design as a text file of steps with named dimensions, and rebuild it with one command.
- For posable figures: ball joints made in one step, parts attached to parts, mirror and circular copies, rock and hull shapes.
- For assistants: pictures of the model with cutaways, undo and checkpoints, many steps in one all-or-nothing call.
- Several projects in tabs, saved window layouts, automatic saving, and the last session restored on start.
- Themes, English and Russian, floating panels, automatic recovery after a crash.

## Install

Download or clone this repository, then run the installer for your system from the project folder. It installs the tools needed to build the program, builds it, and installs it for your user account.

| System | Do this |
|---|---|
| Windows 10 or 11 | Double-click `install.bat` |
| macOS, Linux | Run `./install.sh` in a terminal |

What the installer sets up:

| | Windows | macOS and Linux |
|---|---|---|
| Rust (the compiler) | through winget | through rustup |
| C++ build tools | Microsoft Build Tools, through winget (large download) | Xcode command line tools on macOS; compiler and window-system packages on Linux (asks for your password) |
| The program | `%LOCALAPPDATA%\Programs\Mechwright\mechwright.exe`, with Start menu and desktop shortcuts | `~/.local/bin/mechwright`, with a menu entry on Linux |

Anything already installed is left as it is. The first build takes several minutes.

To remove the program: `install.bat -Uninstall` on Windows, `./install.sh --uninstall` elsewhere. Your projects and settings are kept.

### Build by hand

With Rust installed:

```
cargo run --release -p mechwright
cargo run --release -p mechwright -- samples/demo.gpb
```

The program is `target/release/mechwright` (`mechwright.exe` on Windows).

## Documentation

| Document | For |
|---|---|
| [docs/USER_GUIDE.md](docs/USER_GUIDE.md) | The user manual, with pictures. Also in the program: Help → User manual |
| [docs/MCP.md](docs/MCP.md) | Connecting an AI assistant or a script |
| [docs/SCRIPTING.md](docs/SCRIPTING.md) | Build scripts: the language, running and recording |
| [docs/PLUGINS.md](docs/PLUGINS.md) | Writing plugins that add commands to the Plugins menu |
| [docs/INTEGRATIONS.md](docs/INTEGRATIONS.md) | The Blender add-on and the ComfyUI nodes |
| [docs/API.md](docs/API.md) | Every tool and its arguments (generated from the program) |

## Good to know

- Gaps, spring forces and strengths are calculated estimates that have not yet been compared with printed parts. Print the fit test plate first, and do not rely on the strength check where a failure could hurt someone.
- STEP files describe curved surfaces as many small flat faces.
- A belt does not follow its wheels when they are moved, and a seat does not follow its component.

## Develop

```
cargo test --workspace
cargo run -p gp_kernel --example demo                 # rewrites samples/demo.gpb
cargo run -p mechwright -- --api-docs > docs/API.md   # after changing the API
```

A test fails if `docs/API.md` no longer matches the program, or if a translation is missing in any language.

## Licence

Copyright © 2026 Geekatplay Studio. Released under the [MIT License](LICENSE).

The bundled Inter typeface is © The Inter Project Authors, under the SIL Open Font License 1.1 ([crates/app/assets/fonts/OFL.txt](crates/app/assets/fonts/OFL.txt)).

The storage grids follow two open designs: openGrid by David D ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)) and Gridfinity by Zack Freedman (MIT). The list of proven designs holds facts and links only; the designs belong to their makers.
