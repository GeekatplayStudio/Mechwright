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

## From an idea to a print

Five steps stand at the top of the window. Each puts what it needs in front. Nothing is locked, and you can go back and forth.

| Step | What you do there |
|---|---|
| **Build** | Draw parts, take them from the Library, join them with hinges and sliders |
| **Test** | See it move, find collisions and tight fits, ask "Does it run?" |
| **Materials** | Say what each part, or a single surface, is printed in |
| **Strength** | Push on a part and see where it bends and breaks |
| **Print** | Check it for your printer and open it in your slicer |

| | |
| --- | --- |
| ![Shapes drawn in the view, solid or hollow](docs/images/shapes.png) | ![A pipe along a curved path, with slices that change its size](docs/images/manual/path.png) |
| **Build.** Drag the base, move up for the height, hold Alt for a hollow wall. | **Paths.** Draw a curve and give it a shape: a pipe, a star, a wall. |
| ![The Library window with its groups](docs/images/manual/library.png) | ![A four-bar linkage shown see-through while its bars are set in a form](docs/images/manual/mechanisms.png) |
| **The Library.** Gears, bearings, hinges, boards, boxes and holders, ready to size. | **Forms.** See a mechanism in the view before you add it. |
| ![Surfaces of a box and a block painted in other filaments](docs/images/manual/surfaces.png) | ![A bracket coloured by how much of its strength is used](docs/images/manual/strength.png) |
| **Materials.** One filament for a part, another for its lid or its label. | **Strength.** Click what holds and what pushes, and see the weakest place. |
| ![The Print panel with its checks](docs/images/manual/print.png) | ![The right-click ring with eight named commands round a part](docs/images/manual/ring.png) |
| **Print.** Seven checks, each with a button to show or mend what is wrong. | **The ring.** Right-click for eight commands, always in the same direction. |

## What it does

### Build

- **Draw** boxes, cylinders, cones, spheres, ovals, pyramids, prisms, outlines and walls straight in the view, and type exact sizes at the pointer while you draw. Sums and inches work in every number field: `40/2`, `1in`.
- **Paths**: a line of corners and curves drawn with a pen, as in a drawing program, that becomes a pipe, a bar with 3 to 64 corners, a star or a wall. Solid or hollow, open or closed. Slices on the way make it wider, narrower, turned, shifted or another shape.
- **Outlines with rules** that hold: level, square, parallel, equal, smooth, mirrored, lengths, angles, radii and distances. A lid, a rim or a gasket can follow the outline of its box.
- **Text** from any installed font, with bevel, rounded corners, weight and bends about each axis.
- **Edit shape**: move, turn and stretch points, edges and faces with handles or by number; chamfer, round, push and pull, bridge, smooth.
- **Join, cut out, keep the overlap**, always reversible. Every hole and piece of a combined part can be changed, left out or taken out again later.
- **Variables and variants**: give a wall thickness a name, let any number of parts follow it, and keep one design in several sizes.
- **Copies**: rows and circles, linked copies that change together, mirrored parts, and Alt-drag to pull a copy off.
- **Change your mind later**: reopen the form something was made with, go back to any step in the list, or take back a single one. It is still there when the project is opened again.
- **Groups, locks and see-through parts** keep a large design in order.

### The Library

- **Gears** of nine kinds, among them helical, ring, rack, worm, bevel, spiral bevel and crown gears, with holes for round, D, hex, square, keyed and ribbed shafts. Match any number of loose gears with a click, lay a train out again, and build a support frame with pins that holds gears, pulleys and chain wheels where they stand.
- **Drives**: belts and chains with true tooth forms and the belt to buy; cycloidal and strain-wave drives; planetary gearboxes; gearboxes planned from speeds and torque.
- **Mechanisms** assembled with their joints: linkages, crank and slider, cams from a curve you draw, ratchets, Geneva drives, escapements.
- **Springs, snap fits and living hinges**, chosen by the force they must give, each with a plain answer how often it will hold.
- **Hinges and slides** that print in place.
- **Bolts, nuts and washers** with printable threads, and the matching holes cut where a bolt sits.
- **Components** at their true size: bearings, motors, servos, shafts, magnets, aluminium profiles. They cut their own seats and are counted as things to buy.
- **Boards, displays and sensors** (Raspberry Pi, Arduino, ESP32 and more): a case with posts and openings that the plugs fit through, caps for buttons, light pipes, cables and the room they need, and outlines from KiCad.
- **Containers**: boxes with lids, hinges, latches, seals and handles; trays, jars and bins; a drawer filled from edge to edge; Gridfinity and openGrid; a tray with pockets in the shape of your tools, traced from a photo.
- **Holders, hoses and pipes**: hooks, tool and battery holders, housings for gauges and displays, nozzles and adapters, barbed fittings, pipe clamps.
- **Proven designs**: links to things other people have really printed.

### Test

- Hinges, sliders, ball joints and motion along a curve, played in the view, with collisions shown where parts overlap. A part can turn and slide at once.
- **Fits by name**: press, snug, sliding or loose. The gap follows your printer, nozzle and material, and a small test plate measures your own printer.
- **Does it run?** works out whether a mechanism starts by its spring, its weight or a motor, how fast and how long it goes, and where the energy is lost.
- A tolerance stack for sizes in a row, heat from a motor or a lamp nearby, and the load on the teeth of a gear train.
- **Test prints**: small pieces to bend, break and slide. Type what you measured, and everything is calculated with your own values.

### Materials and strength

- A list of the filaments in the design. Click one to give it to the selected parts, or paint single surfaces with it. A change goes to everything made of it.
- A table of printing materials, and a form that recommends one for heat, sun, bending, food and cost.
- A strength check on the real shape: stress, bending and idle material in colour, and what to do about the weakest place.
- A parts list with weights, time, prices and what has to be bought, saved as CSV.

### Print and export

- **Checks** for watertight parts, a fit on the plate, collisions on the way, room between moving parts, places that start in mid-air, thin walls and unsuitable fits. Each can be shown, mended or accepted.
- **Slicers**: opens Bambu Studio, OrcaSlicer, PrusaSlicer, Creality Print, Cura and others found on the computer, and writes a whole project with your printer and a filament for each part.
- **Large parts** are split into numbered pieces with pins, clips, dovetails or magnets, and come with an assembly sheet.
- **Files**: 3MF, STL, OBJ, GLB, PLY and STEP, and a Python script for Blender. 3MF and GLB keep colours and painted surfaces. Everything in one file, or one for each part, colour or plate.
- **Import** of STEP files with names, colours and places, and of STL, OBJ and 3MF meshes, mended into closed solids where needed.
- **For publishing**: a folder with the files, pictures, moving pictures and a listing text; drawing sheets with sizes; turntables as GIF or MP4.

### With other programs

- **Blender** both ways, through an add-on that sends and fetches models at real size in their colours.
- **ComfyUI** nodes that build designs, mend generated meshes into printable solids, and give pictures for image models.
- **Assistants** over MCP, and scripts over the command line. An assistant can work in the window you have open, and each of its changes is one step of Undo.
- **Build scripts**: a design as a text file with named dimensions. **Plugins** add commands written in any language.

### The window

![The toolbar floating, the options docked left and the panels along the bottom, with two stacked views](docs/images/manual/layout.png)

- Every toolbar and panel can be dragged to any side, floated, folded, hidden or moved to a window of its own, on another screen too. One to four views.
- Every command has one place in the menus, is found by name with Ctrl+K, and can be given any key. The view can be moved as in Blender, Fusion or Bambu Studio.
- A start screen that asks what you want to make, tutorials that run in the program with arrows and a pointer that shows each step, and an illustrated manual with question marks that open it at the right section.
- Everything works without a mouse, controls have names for screen readers, and the window can be enlarged to 200 %.
- Several projects in tabs, automatic saving, recovery after a crash, themes, English and Russian.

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
