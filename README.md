# Mechwright Studio

Engineering design for 3D printing: containers, brackets, gears, hinged assemblies. Every part is a closed solid measured in millimetres, so what you design is what prints.

**Free for personal, noncommercial use.** If you sell what you design with it, or use it in a business, you need a [commercial licence](COMMERCIAL-LICENSE.md). If it helps you, you can [buy me a coffee](https://geekatplay.gumroad.com/coffee).

Written in Rust. For Windows, Mac and Linux; Windows is where it is used and tested most.

![Mechwright Studio with the four engineering views](docs/images/manual/views.png)

## Install

| Your computer | What to do |
|---|---|
| **Windows** 10, 11 | **[Download Mechwright-Setup.exe](https://github.com/GeekatplayStudio/Mechwright/releases/latest/download/Mechwright-Setup.exe)**, open it, click Next, then Finish. |
| **Mac** | Open Terminal, paste the line below, press Enter. |
| **Linux** | Open a terminal, paste the line below, press Enter. |

```
curl -fsSL https://raw.githubusercontent.com/GeekatplayStudio/Mechwright/main/install.sh | bash
```

That is all: the program is then on your desktop or in your list of applications. If Windows shows "Windows protected your PC", click **More info**, then **Run anyway**.

**[Every step with a picture, and what to do when something goes wrong →](docs/INSTALL.md)**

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
- Five steps at the top of the window: Build, Test, Materials, Strength and Print. Each puts what it needs in front; nothing is locked, and you can go back and forth.
- A window you arrange yourself: toolbars and panels are dragged to any side, float, fold, hide or move to a window of their own; one to four views, each of which can have its own window on another screen.
- Blender both ways: an add-on sends selected objects to Mechwright as solid parts and brings models back in their colours, at real size. A design can also be exported as a Python script that builds the same parts again in Blender, with their sizes, groups and working joints.
- A terminal under the views with every message, warning and detail of what the program does, to search, filter, pause and copy. The panels stay still.
- ComfyUI nodes: build a design from a script, turn a generated mesh into a printable solid, export it, or get a picture of it for image models.
- Plugins: a folder with a `plugin.json` adds commands made of build scripts or programs in any language.
- Drop a project, a model (STEP, STL, OBJ, 3MF), a build script or a KiCad board onto the window to open it.
- Hold Alt while dragging a part or a handle to pull a copy off it; in Edit shape, Alt on a face grows a new section. Rows of copies from typed step, turn and count.
- Every change can be typed: position, rotation and sizes in Properties, and move, turn and stretch for the selected points, edges and faces.
- A right-click ring of eight named commands that keep their directions, so they can be picked without looking.
- A Library window with gears, fasteners, boards, openings, hinges, mechanisms and springs, searched by name, each with a picture of what you get. Trays, stackable bins, jars, hooks, tool and battery holders, housings for gauges and displays and channels for light strips are ready to size, and hang on screws, keyholes or openGrid. Nozzles, adapters and branches fit a hose you have measured. Barbed fittings join soft hoses to each other or to a pipe thread, and pipe clamps hold pipes on a wall or to each other. A drawer is filled with bins from edge to edge: drag the walls between them, join bins or halve them, or cover its floor with a Gridfinity base cut to your printer. A photo of your tools on a sheet of paper becomes a tray with a pocket in the shape of each. Cases close with a hinged lid, latches or magnets, and can have a handle, a seal and holes for a padlock. Bearings, motors, servos, shafts, magnets and aluminium profiles stand in the design at their true size, cut their own seats and are counted as things to buy.
- Every command has one place in the menus, is found by name with Ctrl+K, and can be given any key. The view can be moved like in Blender, Fusion or Bambu Studio.
- A scale bar in every view, so the real size of what is on screen can be read at a glance.
- Mesh check: holes, edges shared by too many faces, faces without area and inside-out surfaces, reported in plain words for each part.
- Publishing package: one command writes a coloured 3MF, an STL per part, pictures from five sides, moving pictures, a drawing with sizes and a listing text with weights and what has to be bought, ready for MakerWorld, Printables, Cults3D, Thingiverse or Gumroad.
- Gears of nine kinds, among them crown gears and spiral bevels for turning a corner, double gears in one piece, ribbed shafts with holes that fit them, a hand crank, and a planetary gearbox in a closed housing.
- Ready-made mechanisms: planetary gear sets, cams, ratchets, Geneva drives, print-in-place pin hinges, dovetail slides and screw bosses, each placed assembled with its joints.
- A Print button that says whether the design will print: watertight, nothing starting in mid-air, walls thick enough, moving parts with room, nothing colliding on its way, and a fit on your printer's plate. Each problem can be shown, fixed or accepted, with an estimate of weight and time.
- Open in slicer: Bambu Studio, OrcaSlicer, PrusaSlicer, Creality Print, Cura and others found on the computer. One Export window for every format, with a file per part or per colour, and Ctrl+E to do it again.
- Move and turn handles on the selection, and a command search (Ctrl+K) with a form for every command.
- "Does it run?": attach the spring to its joint and the program works out whether the mechanism starts, how fast it goes and for how long, where the energy is lost, and shows the run in the views at its real speed.
- Test prints: small pieces to bend, break and slide with a ruler and a kitchen scale. Type what you measured, and springs, strength and "Does it run?" are calculated with your own material values instead of the usual ones.
- Linkages that move as the real ones do: four-bar, crank and slider, followers riding on cams.
- Belt and chain drives with true tooth forms, the exact distance of the shafts and the belt to buy; cycloidal and strain-wave drives; gearboxes planned from speeds and torque.
- Springs that print, chosen by the force they must give or by their sizes, and snap hooks, clips and living hinges, each with a plain answer how often it will hold.
- Enclosure helpers: caps for the buttons of a board and light pipes for its lamps, openings for USB, HDMI and other connectors, fan mounts, cable channels, board outlines from KiCad.
- Splitting a part that is too large for the printer into numbered pieces, with pins, pegs, snap clips, dovetails or magnets across the cuts, a small test piece of the joint, and an assembly sheet to print.
- Drawing sheets as SVG with the size, depth and place of every hole, MP4 recordings.
- Import STEP files from other CAD programs, with the names, colours and places of an assembly, and STL, OBJ and 3MF meshes, mended into closed solids where needed.
- Numbers on the bins of a drawer and on the pieces of a split part, the same in the view and in the list.
- A coin, a battery or a bank card beside the parts to show how large they are.
- Looking inside: the parts pulled apart in the view with a slider, and lids and latches that open with one button.
- Turntable and motion recordings as GIF, exploded views, pockets cut with a fit clearance.
- Copy, cut and paste between projects; hide, show and isolate parts; view keys.
- Everything works without a mouse, controls have names for screen readers, and the window can be enlarged to 200 %.
- Groups of parts that fold, hide, lock and move as one; things added together, such as a gear set, are a group from the start.
- Lock parts so they cannot be selected or moved by accident, and make parts see-through, one by one or all at once.
- An illustrated manual built into the program, with question marks that open it at the right section.
- Draw a rectangle, circle, outline or wall and pull it up into a solid; type exact sizes at the pointer while you draw. Change corners and lines later, with rules that hold: level, square, parallel, equal, smooth, mirrored, lengths, angles, radii and distances. Lines can be bent into arcs, and holes keep their distance to the edges. Sums and inches work in every number field: `40/2`, `1in`.
- Paths: draw a line of corners and curves with a pen, as in a drawing program, and give it a shape: a pipe, a bar with 3 to 64 corners, a star, a wall. Solid or hollow, open or closed. Slices on the way make it wider, narrower, turned, shifted or another shape, and everything stays changeable.
- Variables: give a wall thickness or a shaft diameter a name, let sizes in any number of parts follow it, also as sums such as `wall*2`, and change them all in one place.
- Variants: one design in several sizes, such as small, medium and large. Switch between them, or export all of them at once.
- Change what a form made, later and in the same form: a box gets another compartment, a hinge more room. The parts stay where they are and keep their names, colours and joints, and the numbers can follow variables.
- Linked copies: parts that share one shape, so that a change of one is a change of all.
- Change your mind later: every hole and piece of a combined part keeps its sizes and place, and can be changed, left out or taken out again. A list of steps goes back to any of them, or takes back a single one and keeps what came after. It is still there when the project is opened again.
- Boxes, cylinders, cones, spheres, ovals, pyramids and prisms drawn straight in a view: base, then height, then Alt for a hollow wall. Optional modelled infill.
- Join, cut out and keep-overlap between parts, always reversible.
- Edit shape for points, edges and faces: move, turn and stretch them with handles, chamfer and round edges, push and pull faces.
- Metric bolts, nuts, washers and standoffs with printable threads, and matching threaded or clearance holes cut where a bolt sits.
- A library of electronics boards, displays and sensors (Raspberry Pi, Arduino, ESP32 and more): fit one into your box, or get a ready-made case with mounting posts and openings that the plugs fit through. Select a board to see what keeps a plug, a card or a lead out, and cut the openings with one click.
- Cables between boards: see the way a cable takes round everything in the case, how long it has to be, and where it would bend too tightly.
- A printing-materials table, and a strength check on the real shape: click the faces that are held and pushed, and see stress, bending and idle material in colour. Also a quick estimate by beam formulas.
- A tolerance stack for sizes that must leave a gap, and a parts list with weights, time and prices that saves as CSV.
- Raised text from any installed font, with bevel, rounded corners, weight and bends about each axis. Text is a part like any other.
- Spur, helical, herringbone, ring, rack, worm and bevel gears, with holes for round, D, hex, square and keyed shafts. Gear pairs are placed already meshed and linked.
- Fits by name: choose press, snug, sliding or loose, and the gap follows your printer, nozzle and material. After a change of printer or material the Print panel lists what no longer fits and adjusts it, and a small test plate measures your own printer.
- Anything new is dragged to its place and scaled at the pointer before it is added. Gears scale by their module, screws by the sizes that are sold, and shaft holes, walls and gaps stay.
- Match gears: click any number of loose gears in order, and teeth, positions and joints are made to fit the first. Gears that stand at an angle can become bevel, crossed helical or worm gears for just that angle, so they keep the direction you gave them. The load on the teeth of a train is worked out from the motor.
- Lay a train out again: the driving and the driven gear stay as they are, with their rate and direction, and the gears between get better teeth and places.
- Mount gears: a train gets printed pins or steel rods to turn on, with holes to match, and a frame or a board that holds them. Rings turn between three posts, racks slide along two, and planets can have their pins on a carrier.
- Parts that turn and slide at once, and motion along a curve you draw, with waits and several rises in a turn, as from a cam.
- Bars of any cross-section along a path or round a drawn outline: handles, rails, pipes, seals and the grooves for them.
- Hinges and sliders, motion playback, and live collision detection that shows where parts overlap.
- One view or the four standard engineering views.
- Export to 3MF, STL, OBJ, GLB, PLY and STEP: everything in one file, one file per part, or a ZIP pack. 3MF carries each part's colour, material and filament number, and single surfaces painted in another filament, for Bambu Studio and Orca Slicer, and a project for Bambu Studio, Creality Print, OrcaSlicer or PrusaSlicer comes with your printer and a PLA, PETG or other filament for each part. For Blender the design can be written as a Python script. A printability check runs on every part.
- Split a model into its pieces and lay them out on the print plate in one step.
- Control from AI assistants over MCP, and from scripts over the command line. An assistant can work in the window you have open, together with you: each of its changes is one step of Undo.
- Build scripts: keep a design as a text file of steps with named dimensions, and rebuild it with one command.
- For posable figures: ball joints made in one step, parts attached to parts, mirror and circular copies, rock and hull shapes.
- For assistants: pictures of the model with cutaways, undo and checkpoints, many steps in one all-or-nothing call.
- Several projects in tabs, saved window layouts, automatic saving, and the last session restored on start.
- Themes, English and Russian, floating panels, automatic recovery after a crash.

## Documentation

| Document | For |
|---|---|
| [docs/INSTALL.md](docs/INSTALL.md) | Installing, updating and removing, step by step |
| [docs/USER_GUIDE.md](docs/USER_GUIDE.md) | The user manual, with pictures. Also in the program: Help → User manual |
| [docs/MCP.md](docs/MCP.md) | Connecting an AI assistant or a script |
| [docs/SCRIPTING.md](docs/SCRIPTING.md) | Build scripts: the language, running and recording |
| [docs/PLUGINS.md](docs/PLUGINS.md) | Writing plugins that add commands to the Plugins menu |
| [docs/INTEGRATIONS.md](docs/INTEGRATIONS.md) | The Blender add-on, designs as scripts for Blender, and the ComfyUI nodes |
| [docs/API.md](docs/API.md) | Every tool and its arguments (generated from the program) |

## Good to know

- Gaps, spring forces and strengths are calculated estimates that have not yet been compared with printed parts. Print the fit test plate first, and do not rely on the strength check where a failure could hurt someone.
- STEP files have true cylinders, cones, balls and rounded edges; threads, the sides of gear teeth and free shapes are many small flat faces there. Parts imported from STEP become finely faceted parts without sizes to type.

## Develop

```
cargo test --workspace
cargo run -p gp_kernel --example demo                 # rewrites samples/demo.gpb
cargo run -p mechwright -- --api-docs > docs/API.md   # after changing the API
```

A test fails if `docs/API.md` no longer matches the program, or if a translation is missing in any language.

## Licence

Copyright © 2026 Geekatplay Studio.

- **Personal and other noncommercial use is free**, under the [PolyForm Noncommercial License 1.0.0](LICENSE). Schools, charities, public research and government are included.
- **Commercial use needs a [commercial licence](COMMERCIAL-LICENSE.md)**: selling what you designed with Mechwright Studio, working for customers or a company, or using the program or a part of it in a business. Help → **Licence** in the program takes the key, writes the number of the licence into what you make and keeps a list of it.

The add-on for Blender and the nodes for ComfyUI are under the [MIT License](integrations/LICENSE). The libraries in the program, and their licences, are in [THIRD-PARTY.txt](THIRD-PARTY.txt).

The bundled Inter typeface is © The Inter Project Authors, under the SIL Open Font License 1.1 ([crates/app/assets/fonts/OFL.txt](crates/app/assets/fonts/OFL.txt)).

The storage grids follow two open designs: openGrid by David D ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)) and Gridfinity by Zack Freedman (MIT). The list of proven designs holds facts and links only; the designs belong to their makers.
