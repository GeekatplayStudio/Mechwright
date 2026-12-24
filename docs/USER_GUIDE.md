# User guide

Mechwright Studio is for designing mechanical parts and containers for 3D printing. Everything is measured in millimetres, Z points up, and every part is a closed solid, so what you see is what the slicer gets.

## The window

| Area | What it is for |
|---|---|
| Menu bar | File, Edit, View, Add, Tools, Window, Help |
| Tool options bar (top) | Save, undo, redo, then the settings of the tool in use. While you pull a shape up, its live numbers appear here and can be typed. |
| Toolbar (left) | Select, Measure, the drawing tools, the ready-made shapes, Text and Gear |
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

Drag a selected part to move it along the plate. Hold Shift to move it straight up and down. In a flat view it moves in the plane of that view.

Shift-click adds to the selection. With two or more parts selected:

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

## Motion and fit

Select a part and choose Tools → Add hinge or Add slider. In Properties you can set the axis, the pivot point, limits and the current position.

"Motion and fit" lists every joint with a slider. Play moves the chosen joint; limited joints swing back and forth. With "Check for collisions" on, any material two parts share is tinted red in the views and listed with its volume, while the parts move.

## Measuring

Choose Measure and click two points. The pointer picks up corners automatically. The label shows the distance and its X, Y and Z parts.

## Saving and exporting

Projects are saved as `.gpb` files. File → Export writes 3MF (recommended: it records millimetres and keeps parts separate) or STL. If parts are selected, only those are exported.

Your work is copied to a recovery file a couple of seconds after each change. If the program ends unexpectedly, the next start brings the work back.

## Working with other Geekatplay apps

**Check in Meshwright** (File menu, Ctrl+Shift+E) writes the design as 3MF and opens it in Meshwright Studio, where it can be checked against your printer, repaired and sent to a slicer. If Meshwright is already open, the model appears in that window. If Mechwright cannot find Meshwright, it asks once where the program is and remembers the answer. The 3MF copy is kept in the `handoff` folder next to the settings.

**Accept files from other apps** (Window menu, on by default) lets other Geekatplay apps and AI assistants on this computer ask the Mechwright window to open a project. If you have unsaved changes you are asked first. Web pages and other computers cannot reach it. Turn it off and Mechwright stops listening.

## Themes and languages

Window → Theme switches between the Geekatplay themes. Window → Language switches between English and Russian. Both are remembered.
