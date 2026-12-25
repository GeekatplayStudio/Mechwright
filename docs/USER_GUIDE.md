# User guide

Mechwright Studio is for designing mechanical parts and containers for 3D printing. Everything is measured in millimetres, Z points up, and every part is a closed solid, so what you see is what the slicer gets.

## The window

| Area | What it is for |
|---|---|
| Menu bar | File, Edit, View, Add, Tools, Window, Help |
| Tool options bar (top) | Save, undo, redo, then the settings of the tool in use. While you pull a shape up, its live numbers appear here and can be typed. |
| Project tabs | One tab per open project, with a dot on tabs that have unsaved changes. The workspaces (saved window layouts) sit at the right end. |
| Toolbar (left) | One button per family of tools: selection, Measure, drawing, ready-made shapes, Text, Combine, Gear and Fasteners. A button with a corner mark holds several tools: click it again, or right-click it, to choose another. |
| Views (centre) | One view or four. Each view's name is a menu for switching between Perspective, Top, Front, Right, Bottom, Back and Left. |
| Side panel (right) | Parts, Properties, and Motion and fit. Each section can float as its own window with the arrow button in its heading. |
| Status bar (bottom) | A hint for the current tool, the pointer position, the grid step, collisions, and whether everything is print ready |

## Moving around

| Action | Result |
|---|---|
| Right-drag | Turn the view. In a flat view (Top, Front, …) it moves the view instead. |
| Middle-drag, or Shift + right-drag | Move the view |
| Wheel | Zoom toward the pointer |
| F | Zoom to fit the selection, or everything |
| Space | Switch between one view and four |

## Making parts

**Ready-made shapes.** Pick Box, Cylinder, Sphere, Oval, Cone, Pyramid or Prism, set the sizes in the options bar, and click on the plate.

**Drawn shapes.** Rectangle and Circle: drag out the base, release, then move the pointer up to set the height and click. Outline: click each corner, then click the first corner again or press Enter. Wall: click along a line and press Enter; the line becomes a wall of the thickness you set.

While drawing:

| Key | Effect |
|---|---|
| Shift | A square instead of a rectangle; 45° steps for outlines and walls |
| Alt (while pulling up) | Move sideways to set the wall thickness, making the part hollow |
| Ctrl | Ignore the grid for a moment |
| Backspace | Remove the last corner |
| Enter | Finish |
| Esc | Cancel |

At any point while pulling a shape up you can type exact numbers in the options bar. A typed height stays fixed until you finish.

**Hollow parts.** A wall thickness above 0 makes a part hollow. "Open top" turns it into a container. "Infill" adds a grid of ribs inside. Slicers normally add infill themselves, so leave it at 0 unless you want the ribs to be part of the model.

**Text.** Choose Text, type the words and pick a font in the options bar, then click on the plate.

## Editing parts

Select a part to see its measurements in Properties. Every number can be dragged or typed: position, rotation, the shape's own sizes, and the wall. The "Measured" section shows the real size, volume and triangle count of the built solid and whether it is print ready.

After you make a part, the Select tool takes over so you can move it straight away.

| Action | Result |
|---|---|
| Click | Select a part |
| Ctrl-click or Shift-click | Add a part to the selection, or take it out |
| Drag on empty space, or Shift-drag anywhere | Select with a rectangle. Dragged to the right it takes parts that are wholly inside; dragged to the left, everything it touches. Hold Ctrl to add to the selection. |
| Lasso tool (Q) | Draw a loop around the parts you want |
| Drag a selected part | Move it along the plate. Hold Alt to move it straight up and down. In a flat view it moves in the plane of that view. |
| Right-click | A ring of commands for what is selected and the tool in use. Click the centre, press Esc or click elsewhere to close it. |

**Object and Edit mode.** The switch in the options bar (or the Tab key) changes between working with whole parts and working on one part. In Edit mode the other parts fade to a ghost so the part you are working on stands out. Hold Alt and click another part to carry on with that one instead. Esc returns to Object mode.

The first part you select is the main one, shown in a stronger tint. With two or more parts selected, the Combine button on the toolbar offers:

| Command | Result |
|---|---|
| Join | One part made of all of them |
| Cut out | The other parts are removed from the first one you selected |
| Keep overlap | Only the material they share |
| Separate | Undoes any of the above; the original parts come back |

Combined parts keep their ingredients, so Separate always works, even after saving.

## Gears

Add → Gear opens the gear dialog. Choose the kind (spur, helical, herringbone, rack, worm, bevel), the module (tooth size) and the number of teeth.

For spur, helical and herringbone gears, tick "Add a second gear, meshed with the first". The dialog shows the ratio and the centre distance, and the two gears are placed at exactly that distance, each on its own hinge, linked. Press Play in "Motion and fit" to watch them turn.

Gears with few teeth get an automatic profile shift so the teeth are not undercut. The default backlash of 0.1 mm suits most printers.

## Editing points, edges and faces

Select a part and switch to Edit mode (Tab). The options bar now chooses what you work on: Points, Edges or Faces (keys 1, 2, 3).

| Action | Result |
|---|---|
| Click | Select the point, edge or face under the pointer |
| Ctrl-click or Shift-click | Add to the selection, or take out |
| Drag on empty space | Select with a rectangle; with the Lasso tool, with a loop |
| Drag a selected element | Move it. A single face moves straight in or out. Otherwise the move follows the plate; hold Alt for up and down. |
| Right-click | The ring of edit commands |

| Command | Works on | Result |
|---|---|---|
| Chamfer | Edges | A flat bevel of the size you set |
| Round | Edges | A rounded edge; the number beside it is how many flat strips make the round |
| Split | One edge | A new point in the middle, ready to drag |
| Select the whole run | Edges | Extends the selection along a rim or a chain of edges |
| Pull out / Push in | One face | Adds or removes material by the set distance. With a margin above 0, only the middle of the face moves: a boss or a pocket. |

On an inner corner, Chamfer and Round add material instead of removing it. Rounding inner corners is worth doing on any part that carries load: sharp inner corners are where printed parts crack.

A move that would turn the part inside out or make it cut through itself is simply not carried out; the part stays at the last good position.

The first edit turns the part into a free-form part. From then on its size is no longer typed in Properties; you reshape it here instead. Undo brings the original back.

## Boards, displays and sensors

The Devices button on the toolbar opens a library of electronics: Raspberry Pi and Pico, Arduino, ESP32 and ESP8266 boards, displays, sensors, switches, sockets and more. Search by name, or filter by family.

Each device records its outline, mounting holes, and the position and size of its connectors, buttons, lights and screens. It also says where the dimensions come from. Entries marked ≈ are approximate, usually because clones from different sellers differ: measure your own board before you print.

| Button | Result |
|---|---|
| Fit into selected | Select a hollow box you made. It gets mounting posts under the board's holes and openings in its walls for everything you ticked (connectors, buttons, lights, screens, card slots, sensor windows). With "Resize a plain box to fit" on, a plain box is first set to exactly the size the board needs. |
| Make a case | A new base and lid made for the device, laid out for printing, or assembled if you tick "Show assembled" |
| Board only | Just the board, to design around |

The board sits centred, with its long side along the box's X. Any warnings (a plug that will be hard to reach, a board that has to go in tilted) are listed in the dialog.

The board itself is a stand-in. It is left out when you export everything; hide or delete it if you no longer need it.

## Bolts, nuts and threads

The Fasteners button on the toolbar adds metric bolts, nuts, washers and standoffs from M1.6 to M12, with real threads that print and screw together. Choose the size, kind, head and length. If a part is selected, the bolt lands in the middle of its top face.

Move the bolt to where it belongs so that its shank passes through the parts it should hold. Then, in the bolt's Properties:

| Button | Result |
|---|---|
| Cut thread | Cuts a matching thread into every part the bolt passes through, so the printed bolt screws in |
| Cut clearance hole | Cuts a plain hole the bolt slides through, with a countersink for a countersunk head |

With other parts selected together with the bolt, only those are cut. The cut parts keep their ingredients, so Separate brings the uncut part back. Turn "Printable thread" off for a light stand-in while laying things out; turn it on before you export.

Threads below M3 are very fine. They print on a well-tuned printer with a small nozzle, but M3 and up are the safe choice.

## Materials and strength

In Properties, pick the material a part will be printed in. The list covers common filaments, resins and powder-bed nylons, with strength, stiffness and the temperature where each starts to soften.

"Strength estimate" answers a simple question: will this part carry this load? Choose how it is loaded (pulled, pressed, or bent as a beam), the force, the direction, and how it will be printed (wall thickness, infill, which way is up on the printer). Estimate shows the safety factor, the peak stress against the material's limit, how far the part bends, and its mass and material cost. If the part is too weak, it lists what would fix it: more infill, thicker walls, a thicker section, another orientation, or another material.

Directions are the part's own X, Y and Z, before any rotation.

This is an estimate from classical beam formulas on the part's real cross-sections. It is good for comparing options and for spotting parts that are clearly too weak. It is not a simulation: it does not see stress around holes and sharp corners, fatigue, or slow sagging under a constant load, and printed strength varies a lot between printers. Do not rely on it for anything where a failure could hurt someone.

## Motion and fit

Select a part and choose Tools → Add hinge or Add slider. In Properties you can set the axis, the pivot point, limits and the current position.

"Motion and fit" lists every joint with a slider. Play moves the chosen joint; limited joints swing back and forth. With "Check for collisions" on, any material two parts share is tinted red in the views and listed with its volume, while the parts move.

## Measuring

Choose Measure and click two points. The pointer picks up corners automatically. The label shows the distance and its X, Y and Z parts.

## Saving and exporting

Projects are saved as `.gpb` files. If parts are selected, only those are exported; otherwise every visible part is. To export a single part, select it first.

| Format | Good for | Notes |
|---|---|---|
| 3MF | Slicers | Recommended. Records millimetres, keeps parts separate, and carries each part's colour and material. |
| STL | Anything | One merged mesh, no units or names. |
| OBJ | Modelling programs | Keeps part names. Millimetres, Z up. |
| GLB | Viewers, the web, game engines | Keeps colours. Metres and Y up, as the format requires. |
| PLY | Scanning and mesh tools | One merged mesh. |

The File menu offers three ways to write them:

- **Export 3MF / Export STL / Export as**: all the parts in one file.

**Export for Bambu Studio** (File menu) writes a Bambu Studio project instead of a plain 3MF. It opens in Bambu Studio without the notice "The 3mf is not from Bambu Lab", with:

- the printer and print settings you last chose in Bambu Studio;
- one filament for each colour and material in the design, in the part's colour;
- the filament preset of the part's material for your printer: a part set to PETG gets a PETG filament, a part set to PLA a PLA one. A part with no material gets the first filament loaded in Bambu Studio.

Give each part its material in the Materials panel first. Bambu Studio must be installed and have been started once, because Mechwright asks Bambu Studio itself to write the project (this takes a few seconds, with no window). Resin and powder materials cannot go into a Bambu Studio project. From the command line: `mechwright --bambu OUT.3mf --project FILE.gpb`.

**Colours and materials in 3MF.** A 3MF holds the parts as one assembly, so a slicer keeps them where you put them. Each part is written in its colour, and parts with the same colour and material share one filament: Bambu Studio and Orca Slicer open the file with every part already on its filament number, in that order. The material you gave a part (Materials panel) is in the filament's name, for example "PETG #1E88E5". A slicer chooses the filament's type from the filaments loaded in it, not from a plain 3MF, so check that filament 1, 2, 3 and so on are the materials named, or use Export for Bambu Studio, which sets them. Give parts a material before exporting if you want it written.

Every file for printing is tidied as it is written: points closer than a millionth of a millimetre are merged and triangles with no area removed, so that programs which check meshes strictly do not report holes.
- **Export each part to its own file**: pick a folder; each part is written there as `project_01_name.ext`.
- **Export a pack (ZIP)**: the same files, together in one ZIP archive that is easy to send or upload.

### Laying parts out for printing

Tools → Split and lay out for printing prepares a model that prints in pieces. A part made of pieces that do not touch becomes one part per piece, and then all the parts (or the selected ones) are placed side by side on the plate, each resting on it, with a gap between them. One Undo takes it back.

A part that is split becomes a plain mesh: it loses its shape settings and its joint. Save the assembled project first if you want to keep it.

Several projects can be open at once, each in its own tab. Ctrl+T opens a new one, Ctrl+W closes the current one, Ctrl+Tab moves to the next. File → Open recent lists the projects you worked on last.

With "Save automatically" on (File menu), a project that already has a file is saved a few seconds after each change. Either way, every open tab is copied to a session folder as you work, and the next start brings back the same tabs, saved or not, along with the window's size and position.

**Workspaces** are saved window layouts: one view or four, and which panels are docked or floating. Design, Drafting and Assembly come ready-made. Right-click a workspace to rename or remove it, or save the current layout as a new one.

## Build scripts

A design can be kept as a build script: a text file of the steps that make it, with named dimensions at the top. File → Run build script… runs one on top of the open project; Undo takes the whole script back in one step. See [SCRIPTING.md](SCRIPTING.md) for the language and for recording a script from an assistant's work.

## Attached parts and ball joints

A part can be attached to another, so that it follows that part's joint and those of the parts above it: a foot follows its shin, the shin its thigh. Dragging a part also moves what is attached to it. Attached parts are not reported as colliding with each other. For now, attaching and ball joints are made through the API, an assistant or a script (`set_parent`, `add_ball_joint`), not from a menu.

## Working with other Geekatplay apps

**Check in Meshwright** (File menu, Ctrl+Shift+E) writes the design as 3MF and opens it in Meshwright Studio, where it can be checked against your printer, repaired and sent to a slicer. If Meshwright is already open, the model appears in that window. If Mechwright cannot find Meshwright, it asks once where the program is and remembers the answer. The 3MF copy is kept in the `handoff` folder next to the settings.

**Accept files from other apps** (Window menu, on by default) lets other Geekatplay apps and AI assistants on this computer ask the Mechwright window to open a project. If you have unsaved changes you are asked first. Web pages and other computers cannot reach it. Turn it off and Mechwright stops listening.

## Themes and languages

Window → Theme switches between the Geekatplay themes. Window → Language switches between English and Russian. Both are remembered.
