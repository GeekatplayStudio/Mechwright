# User manual

Mechwright Studio is for designing mechanical parts and containers for 3D printing. Everything is measured in millimetres, Z points up, and every part is a closed solid, so what you see is what the slicer gets.

This manual is built into the program. **Help → User manual** opens it in your browser, also without internet. The small question marks in the program open it at the right section: beside the tool's name, on every panel, and in the Library, Settings and Export windows.

## Where to begin

![The start screen with its four cards](images/manual/start.png)

A new, empty project begins with a question: **What do you want to make?**

| Card | What it does |
|---|---|
| Box with a lid | Opens the form of a [box and a lid that fits](#box-with-a-lid), already shown in the view. Type your sizes and press **Add box and lid**. |
| Case for a board | Opens the form of a [case around a circuit board](#a-case-for-a-circuit-board), with a Raspberry Pi 4 chosen. Choose your own board in the list. |
| Gears that turn | Opens the form of a [meshed pair](#gears). When you add the pair it turns at once; **Pause** in the Motion panel stops it. |
| Empty plate | Leaves you with the empty project. |

Under the cards are the projects you worked on last, **Open…**, and **Show me how to draw my first part**. A file can be dropped on the window as always.

The screen leaves as soon as you make something, pick a tool or open a file, and it does not come back in that project. A form that you close without adding anything brings you back to the cards.

- **Help → Start screen** shows it again. When the project in front is not empty, it comes in a new project.
- To never see it, untick "Start screen for an empty project" in Settings → General.
- A file opened by double click, from the command line or by dropping it opens as before, without the screen.

### Show me how

![The first step of Show me how: a card says what to do, a frame on the plate shows where](images/manual/guide.png)

**Help → Show me how** takes you through your first part in about a minute. You do every step yourself, in the real views. A small card says what to do next, and a frame marks what to use.

1. **Draw a box.** Click Shapes, then press on the plate, drag, and let go.
2. **Pull it up.** Move the pointer up.
3. **Type a height.** Type a number, for example 25.
4. **Make it hollow.** Hold Alt and move sideways for a wall of about 2 mm, then click.

The card follows what you do, so another way is fine too. A click instead of a drag places a box of the usual size; the card then asks for the height and for Hollow in [Properties](#the-properties-panel). Delete the box and it begins again.

- Esc, or the cross on the card, leaves at any step. What you have drawn stays.
- When a project is open, Show me how runs in a new project, so nothing of yours is touched.
- The last card says what comes next: the [Print button](#ready-to-print) checks the part, and Ctrl+S saves it.

### The first hint of a tool

The first time you pick a tool, one line at the pointer says how it is used. Once you have used the tool, its line is not shown again. **Show the first hints again** in Settings → General brings them all back.

## Quick start: your first part

A small open box, from nothing to a file for the slicer. [Show me how](#show-me-how) takes you through the first steps in the program itself.

1. Click **Shapes** on the left. The Box tool is ready.
2. In the view, press the left button and drag out the base. Let go.
3. Move the pointer up for the height. Hold Alt and move sideways for the wall. Click to finish.
4. In **Properties** on the right, type the exact Width, Depth and Height. (Next time, type them [while you draw](#exact-sizes-while-drawing).) Under Inside, choose Hollow and tick "Open top".
5. Look at the bottom right: "All parts watertight" means the slicer can read it.
6. Look at the **Print** button at the top right. When it says "Ready to print", every check has passed.
7. Press Ctrl+S to save the project, then click the Print button and **Open in** your slicer.

> **Made a mistake?** Ctrl+Z takes back the last step, and the one before it.

## The window

![The main window with its areas numbered](images/manual/window.png)

| | Area | What it is for |
|---|---|---|
| 1 | Menus | Every command. See [The menus](#the-menus). |
| 2 | Options bar | Undo and redo, the name of the tool in use, then the settings of that tool |
| 3 | Project tabs | One tab per open project. A dot means unsaved changes. |
| 4 | Find a command | Every command, theme and setting by name (Ctrl+K). See [Finding any command](#finding-any-command). |
| 5 | Toolbar | Seven tools, each with its name |
| 6 | View | Where you work. The buttons at its top left choose the direction and the number of views. |
| 7 | Parts | Every part in the project: select, rename, group, hide, lock or see through it |
| 8 | Properties | The exact numbers of what is selected. Motion and fit comes below it once something can move. |
| 9 | Status bar | What to do now, the grid step, and whether the parts are watertight |
| 10 | Print button | Whether the design will print. Click it for the [Print panel](#ready-to-print). |

### The toolbar

![The toolbar with the list of shapes open](images/manual/toolbar.png)

| Button | What it holds |
|---|---|
| Select | Select and move (V), Lasso select (Q) |
| Draw | Wall (L), Rectangle (R), Circle (C), Outline (P) |
| Shapes | Box (B), Cylinder (Y), Sphere (S), Oval, Cone, Pyramid, Prism |
| Text | Raised letters (T) |
| Library | Everything ready-made: gears, bolts, boards, hinges, mechanisms (G). See [The Library](#the-library). |
| Combine | Join, Cut out, Keep overlap, Separate |
| Measure | Distance between two points (M) |

A small triangle beside an icon means there are more tools behind it: click the button again, or right-click it. The button remembers the tool you used last. The names can be switched off in Settings → General.

### The options bar

The options bar starts with undo and redo and the name of the tool in use. After that it holds only what that tool can use: for a shape the usual sizes; while you draw, the live numbers; for Select, nothing. You can type the numbers there, or simply [at the pointer](#exact-sizes-while-drawing). What is done to parts you already have is in the [Modify menu](#modify-menu) and [the ring](#the-ring). Save is in the File menu (Ctrl+S).

In [Edit mode](#edit-mode-points-edges-and-faces) the name reads "Edit shape" and the bar chooses points, edges or faces.

A grey button cannot be used right now. Hold the pointer over it to read why, for example "Select two or more parts first."

### When the options do not fit

![The rest of the text options behind the button with three dots](images/manual/more.png)

In a narrow window, with large text or in a language with long words, the options that do not fit go behind the **…** button at the end of the bar. Click it for the rest; they work there as they do in the bar. Esc, or a click anywhere else, closes the list.

The same goes for a bar docked at the left or right: it runs down the side, and what is too much for its height is behind **…** at the bottom.

### The status bar

The left end says what to do next in one short sentence. Hold the pointer over it for more, such as which keys help.

![The grid menu open above the status bar](images/manual/grid.png)

**Grid** is what drawing and moving snap to. Click it to choose 0.1, 0.5, 1, 5 or 10 mm, type another step, or switch snapping off. Hold Ctrl to ignore the grid for a moment.

When the window is too narrow for everything, the place of the pointer is left out first, then the words beside the marks at the right. Hold the pointer over a mark to read what it says.

"All parts watertight" means every part is a closed solid that a slicer can read. It does not look at overhangs, thin walls or gaps; those are looked at by the [Print button](#ready-to-print).

### The Parts panel

![The Parts panel with some parts locked and some see-through](images/manual/parts.png)

Click a name to select the part. Ctrl-click adds it to the selection. The three switches before each name:

| Switch | Off | On (lit) |
|---|---|---|
| Eye | Shown | Hidden, and left out of exports |
| Padlock | Can be selected | Locked: cannot be selected or moved |
| Cube | Solid | See-through |

The **All parts** row at the top does the same for every part at once. See [Locking, hiding and seeing through](#locking-hiding-and-seeing-through).

### Working in the parts list

| Action | Result |
|---|---|
| Point at a row | The part lights up in the views, so you can see which one it is |
| Double-click a name, or press F2 | Type a new name in place. Enter keeps it, Esc gives the old one back. |
| Right-click a row | Selects the part and lists the commands of [the ring](#the-ring), with their keys |
| Click a warning mark | Opens the [Print panel](#the-print-panel) and shows what is wrong with that part |

A warning mark stands at the right of a part that will not print as it is. Hold the pointer over it to read why.

With more than ten parts a **Find a part** box appears above the list. Type a few letters and only the parts and groups with them in their name stay.

The list scrolls inside its own space, so Properties stays in sight below it, also in a small window.

### Groups

![A set of gears as one group in the Parts panel, with what its parts share in Properties](images/manual/groups.png)

Things that are added together arrive as one group: a pair of gears, a planetary set, a board with its case, a ready-made mechanism. The group has one row with the number of its parts, and its parts stand under it.

| Action | Result |
|---|---|
| Click the group's name | Selects all its parts |
| The arrow before it | Folds the group to one row, or opens it again |
| Its eye, padlock and cube | Hide, lock or see through all its parts at once |
| Double-click its name, or F2 with all of it selected | Renames the group |

To make a group of your own, select two or more parts and choose Modify → Group (Ctrl+G). Modify → Ungroup (Ctrl+Shift+G) takes the selected parts out of their group. A group whose last part is deleted goes with it.

A group only gathers parts in the list. Each part keeps its own shape, place and joints, and is still one part in exports. To make one solid of several parts, use [Join](#combining-parts).

Groups are saved with the project, and Undo takes them back. A copy of one part of a group stays in the group. Copying, pasting or duplicating a whole group makes a new group.

### The Properties panel

![The Properties panel of a hollow tray](images/manual/properties.png)

Shows the measurements of what is selected. Every number can be dragged sideways or clicked and typed; a typed number counts when you press Enter or leave the field. The sections always come in the same order:

| Section | Holds |
|---|---|
| Name and colour | The first line, always there |
| Size | The part's own sizes in one row: W, D and H for width, depth and height, ⌀ for a diameter. Under them what only this kind of part has: a corner radius, the words of a text, the teeth of a gear. |
| Inside | Solid or Hollow, the wall, an open top |
| Position | Where it stands, and under it how it is turned |
| Copies | A row of copies: the step, the turn of each, and how many |
| Joint | A hinge or slider of this part. See [Motion and fit](#motion-and-fit). |
| Material and strength | What it will be printed in, and the strength estimate |
| Measured | The real size, volume, estimated weight and triangle count, and whether it is watertight |

Click a section's name to close or open it. Copies, Material and strength, and Measured start closed; Joint opens by itself when the part has one. What you open or close stays that way the next time you start.

**More** inside a section holds the numbers that are seldom needed: the segments of a round part, the taper and twist of a drawn shape, the bevel, roundness and bending of a text, the infill of a hollow part.

A part without sizes of its own, such as a combined or a free-form part, shows its measured size instead.

### Several parts at once

With several parts selected, Properties shows what they share: the sizes every one of them has, Inside when all of them can be hollow, Position, Material. A field shows the number when it is the same in all of them, and a dash when it differs. Type into it and all of them get that number, as one step for Undo. A dash can only be typed into; dragging it does nothing, so the parts are not thrown together by accident. The same goes for the name and the colour.

Locked parts are never selected, so nothing typed here changes them.

### Arranging the window

![The toolbar floating, the options bar at the left and the panels along the bottom](images/manual/layout.png)

The toolbar, the tool options bar and the three panels (Parts, Properties, Motion and fit) are separate pieces. Each has a small handle of six dots. It shows when the pointer is over the piece, so the window stays calm the rest of the time. Drag the handle to [move the piece](#moving-a-piece-by-dragging), or click it for where the piece goes:

| Choice | Result |
|---|---|
| Dock left, right, top or bottom | The piece sits on that side of the window. The toolbar runs down a side or along the top or bottom. Panels on the same side share one strip; drag the strip's edge to make it wider or narrower. |
| Float over the views | A small window inside the app that can be dragged, resized and rolled up with the arrow in its title. Closing it puts the piece back where it was docked. |
| Own window | A separate window that can go to another screen. Closing it puts the piece back. |
| Fold / Unfold | A docked piece shrinks to its handle or its heading. The arrow in a panel's heading does the same. |
| Hide | The piece disappears. View → Panels → its name → Show brings it back. |

View → Panels lists every piece with the same choices. View → Layout → Usual arrangement puts everything back.

With the keyboard a handle is reached like any other button; Enter or the space bar opens its list.

### Moving a piece by dragging

![The Parts panel dragged to the left side, with the sides lit](images/manual/docking.png)

Drag a piece by its handle. The sides it can go to light up with an arrow, and the place it would go to now is marked more strongly and named beside the pointer. Let go to put it there.

| Let go | Result |
|---|---|
| Near an edge of the window | The piece docks on that side |
| On a strip of panels | The piece goes where the line shows: above, between or below the panels already there. This is also how panels on one side are put in another order. |
| Over the views | The piece floats at that place |
| Outside the window | Nothing changes |

Esc while dragging leaves everything as it was.

A floating piece is docked again by dragging its title to the very edge of the window, or onto the panels at a side. A piece in a window of its own is put back with its handle's list, or by closing that window.

![Four views of one project](images/manual/views.png)

**Views.** The buttons beside a view's name set how many views there are and where they go: one, two side by side, two stacked, three, or four. The last button gives that view a window of its own, for a second screen; closing that window puts the view back. The space bar still switches between one view and several. Click the name itself to change what the view looks from.

**Layouts.** View → Layout switches between saved arrangements of the window: Modelling, Four views, Moving parts, and your own. Each remembers its panels and views. "Save this layout as a new one" keeps the present arrangement; type its name in the same menu.

Choosing **Moving parts** also brings back the Motion and fit panel if it was hidden or folded.

### The view you work in

With several views on screen, one of them is the view you work in. It has a frame and its name is lit. Click in a view, or draw or drag in it, and it becomes that view.

Only the view you work in shows the size labels, the move and turn handles, the padlocks of locked parts and the scale. The parts, the grid, the axes and a measured line are in every view.

The buttons beside a view's name appear when the pointer is over that view; the name is always there. With the pointer elsewhere, on a touch screen or with a pen, they are on the view you work in: tap a view to get its buttons. With the keyboard, a view is reached like a button, and its buttons come after it. A view too narrow for all its buttons leaves the last ones out; the View menu has the same commands.

The first click in another view only selects or starts to draw there. It never grabs a handle that was not yet shown.

With one view on screen nothing is left out.

## The menus

Each command has one place. Everything can also be found by name with [Ctrl+K](#finding-any-command), which says where the command is, so you can find it there next time.

| Looking for | Menu |
|---|---|
| Opening, saving, exporting, settings | File |
| Undo, copy, select, hide, lock | Edit |
| How things are shown, panels | View |
| Something new | Add |
| Changing or combining parts | Modify |
| Checks, the plate, weight, the slicer | Print |

### File menu

![The File menu](images/manual/menu-file.png)

New, Open, Save and Import mesh; Export, and Export again (Ctrl+E); a folder of files for publishing or selling a model; sending to Blender or Meshwright; running a build script; and [Settings](#settings) (Ctrl+,). See [Saving and exporting](#saving-and-exporting).

### Edit menu

![The Edit menu](images/manual/menu-edit.png)

Undo and redo, copy and paste, duplicate and delete; Select the next part and Select the part before (Page Down, Page Up); Rename (F2), which lets you type a new name for the selected part in the [parts list](#working-in-the-parts-list); the Select, Lasso and Measure tools; hide and show, lock and unlock, see-through. **All parts** holds the commands for everything at once: Hide all, Lock all, Make all see-through, Make all solid again.

### View menu

![The View menu](images/manual/menu-view.png)

| Item | What it does |
|---|---|
| Look from | Turns the view to the front, back, right, left, above, below, or the corner (keys 1 to 6, and 0) |
| Kind of view | Perspective, or a flat view such as Top or Front |
| Number of views | One, two, three or four |
| Show grid, Show edges, Move and turn handles | What is drawn |
| Grid step | What drawing and moving snap to |
| Layout, Panels | See [Arranging the window](#arranging-the-window) |
| Next area of the window, Area before | F6 and Shift+F6: the keys go to the next part of the window. See [Without a mouse](#without-a-mouse) |
| Ring of commands | Shift+F10: [the ring](#the-ring) in the middle of the view |

### Add menu

![The Add menu](images/manual/menu-add.png)

Every drawing tool and shape, then everything in [the Library](#the-library), group by group. Shapes also has two that are typed rather than drawn: a shape around a list of points, and a rock.

### Modify menu

![The Modify menu](images/manual/menu-modify.png)

Everything that changes or combines the parts you have selected. A grey line says why when the pointer rests on it.

| Item | What it does |
|---|---|
| Edit shape (E) | Points, edges and faces of one part. See [Edit mode](#edit-mode-points-edges-and-faces). |
| Join, Cut out, Keep overlap, Separate | See [Combining parts](#combining-parts) |
| Group, Ungroup | Lists the selected parts under one name in the Parts panel, or takes them out again. See [Groups](#groups). |
| Mirror | Turns the selection into its mirror image, where it stands. It becomes a plain shape without sizes to type. For a mirrored pair, duplicate the part first. |
| Turn 90°, Drop to plate | A quarter turn about an axis; down until it rests on the plate |
| Copy in a row | As many copies as Properties → Copies says |
| Copy in a circle | Copies around an axis: legs, spokes, bolt circles |
| Snap together | Puts the first selected part on top of, under or beside the second |
| Cut by a plane | Cuts one part in two, to print it in pieces |
| Cut with clearance | Cuts room for the other selected parts out of the first, with space all round |
| Joint | Hinge, slider or ball joint; linking two joints; attaching parts to a part. See [Motion and fit](#motion-and-fit). |
| Check for collisions | Tints material that two parts share |

Items ending in "…" open a [form](#forms) at the right. What is selected is filled in already.

### Print menu

![The Print menu](images/manual/menu-print.png)

| Item | What it does |
|---|---|
| Check and print (Ctrl+P) | Opens the [Print panel](#ready-to-print) |
| Arrange on the plate | Lays the selected parts, or all of them, side by side on your printer's plate. Locked parts stay where they are. |
| Split and lay out | See [Laying parts out for printing](#laying-parts-out-for-printing) |
| Weight, time and parts list | Plastic and hours for each part and for all of them |
| Recommend a material | The best materials for heat, sun, bending and cost |
| Space for a fit | How much room to leave for a tight, sliding or loose fit |
| Gap between two parts | The smallest distance between the two selected parts |
| Open in slicer | Every slicer found on this computer |
| Drawing sheet, Record turntable | See [Pictures, drawings and imports](#pictures-drawings-and-imports) |

### Plugins and Help

Plugins holds the commands of installed [plugins](#plugins). Help holds this manual, the command search, [Show me how](#show-me-how), the [start screen](#where-to-begin), the mouse and keyboard list (F1), and the version.

### Finding any command

![The command search](images/manual/search.png)

Click **Find a command** at the top right, or press Ctrl+K. It finds every tool, menu item, theme, language and plugin command by name, and says which menu it is in. Type a few letters, choose with the arrow keys and press Enter.

- With nothing typed, it shows what you used lately.
- The key for a command is shown at the right.
- A grey command cannot run now; the line says why.
- Commands marked "Advanced" open the raw list of inputs of something the window does in a simpler way. They are for people who write scripts. Every one of them says "Advanced" in its title, and nothing in the menus opens them.

In Russian the commands have Russian names, and are found by their English names as well.

## Settings

![The Settings window](images/manual/settings.png)

File → Settings, or Ctrl+comma. Each change works at once.

| Page | What is on it |
|---|---|
| General | Language, theme, the size of the interface from 90 % to 200 %, names under the toolbar icons, the [start screen](#where-to-begin), the [first hints](#the-first-hint-of-a-tool) again |
| Drawing | Grid step, the usual wall of new parts, how many pieces a circle has |
| Printer | The plate, the nozzle, and the thinnest wall and smallest gap the Print checks accept |
| Mouse and keys | How the mouse moves the view, and the key of every command |
| Files | Saving automatically, and where settings and plugins are kept |
| Other apps | Whether other programs may send files here, and where Blender and Meshwright are |

### Changing a key

![The list of keys](images/manual/keys.png)

1. Open Settings → Mouse and keys and find the command by its name, or by the key it has.
2. Click its key. It says "Press a key…".
3. Press the new key, with Ctrl, Alt or Shift if you like. Esc leaves it as it was.

A key given to two commands turns red and names the other one. The button at the end of the line takes the key away or puts the usual one back. Enter, Tab and Esc always mean the same and cannot be given to anything else.

### Moving the view like another program

"Moves the view like" sets the mouse to what your hand is used to:

| | Turn the view | Move the view |
|---|---|---|
| Mechwright | Right-drag | Middle-drag, or Shift + right-drag |
| Blender | Middle-drag, or right-drag | Shift + middle-drag |
| Fusion | Shift + middle-drag, or right-drag | Middle-drag |
| Bambu Studio | Left-drag on empty space | Right-drag or middle-drag |

In the Bambu Studio style, Shift + left-drag selects with a rectangle. A right-click opens [the ring](#the-ring) in all four.

## Looking around

These are the usual mouse buttons; they can be changed to those of [another program](#moving-the-view-like-another-program).

| Action | Result |
|---|---|
| Right-drag | Turn the view. In a flat view (Top, Front, …) it moves the view instead. |
| Middle-drag, or Shift + right-drag | Move the view |
| Wheel | Zoom toward the pointer |
| F | Zoom to fit the selection, or everything |
| Space | Switch between one view and four |
| 1, 2, 3, 4, 5, 6 | Look from the front, back, right, left, top, bottom (with Whole parts on) |
| 0 | Look from the corner again |
| Alt + left-drag on empty space | Turn the view, for a mouse or pad without a right button. With Shift it moves the view. |

## Making parts

### Ready-made shapes

![Drawing a box: the base, the height, then the wall](images/manual/drawing.png)

Pick Box, Cylinder, Sphere, Oval, Cone, Pyramid or Prism, and draw in any view:

1. **Base.** Press the left button, drag, let go. The size is shown as you drag.
2. **Height.** Move the pointer up. Click to finish a solid part.
3. **Wall, if you want one.** Before that click, hold Alt and move sideways. The part becomes hollow with a wall of that thickness.

A plain click instead of a drag places the shape in the sizes shown in the options bar. A box and an oval are drawn from corner to corner, the others from the centre out.

In the top view and the free view you draw on the plate. In the front, back, left and right views you draw standing up, and the shape is pulled towards you: a cylinder drawn from the front lies along Y.

### Drawn shapes

- **Rectangle** and **Circle**: drag out the base, let go, move up for the height, and click.
- **Outline**: click each corner. Click the first corner again, or press Enter, to close it. Then move up for the height and click.
- **Wall**: click along a line and press Enter. Then move up for the height and click. The line becomes a wall of the thickness in the options bar.

### Keys while drawing

| Key | Effect |
|---|---|
| Shift | A square instead of a rectangle; 45° steps for outlines and walls |
| Alt (while pulling up) | Move sideways to set the wall thickness |
| Ctrl | Ignore the grid for a moment |
| Digits, Tab | [Type exact sizes](#exact-sizes-while-drawing) |
| Backspace | Remove the last corner |
| Enter | Go on, or finish. With a drawing tool and nothing begun: a shape of the usual size in the middle of the view, with its sizes ready to type |
| Esc | Cancel |

### Exact sizes while drawing

![A box being drawn, with its sizes at the pointer and 40/2 typed into the width](images/manual/typing.png)

While you draw, the sizes stand at the pointer and one of them is lit. Just type: the number goes into the lit size and the shape follows at once. There is nothing to click first.

A box of 40 × 30 × 20 mm, for example:

1. Choose Box, press the left button in a view and drag a little in the direction the box should go. Let go.
2. The height is lit. Type `20` and press Tab twice: past the wall, to the width.
3. Type `40`, press Tab, type `30` and press Enter.

You can also type `40`, Tab, `30` while the button is still down, then Enter, `20`, Enter.

| Key | Effect |
|---|---|
| Digits | Type into the lit size |
| Tab, Shift+Tab | The next size, the one before |
| Enter | Go on: from the base to the height, from the height to the finished part |
| Backspace | Remove what was typed; the pointer sets the size again |
| Esc | Clear what is being typed; again, stop drawing |

- A typed size has a padlock and stays as it is. The pointer goes on setting the others.
- The corner where you began stays in its place.
- Outlines and walls have a length and an angle for each line. Type them and press Enter to set the corner. Enter with nothing typed finishes the outline. 0° points along X, 90° along Y.
- A number that cannot be used turns red, and the line under it says what would work.
- The same live numbers are in the options bar.
- The digit keys turn the view only when nothing is being drawn.

### Sums and inches

Every number field in the program can be given a sum or another unit:

| Typed | Gives |
|---|---|
| `40/2` | 20 mm |
| `12+0.2` | 12.2 mm |
| `(40-2*1.2)/2` | 18.8 mm |
| `1in`, `1"` | 25.4 mm |
| `1 1/2in` | 38.1 mm |
| `2.5cm` | 25 mm |
| `12,5` | 12.5 mm: a comma is a decimal point |

mm, cm, m, in, ft and mil are understood. Without a unit a length is in millimetres. A field for something else, such as an angle or a count, takes sums but no lengths.

### Hollow parts

A wall thickness above 0 makes a part hollow. "Open top" turns it into a container. "Infill" adds ribs inside. Slicers normally add infill themselves, so leave it at 0 unless you want the ribs to be part of the model.

### Text

![A text part and its settings](images/manual/text.png)

Choose Text, type the words and pick a font in the options bar, then click where it goes. Text is a part like any other: move it, turn it, colour it, join it to a part or cut it out of one.

| Setting | What it does |
|---|---|
| Size | Height of the letters |
| Thickness | How far they stand up |
| Bevel | A slope along the front edges |
| Roundness | Rounds the corners |
| Weight | Thicker strokes; below 0, thinner |
| Bend X, Y, Z | X curls the line from bottom to top, Y wraps it as round a column, Z arches it like a rainbow |

## Working with parts

### Selecting and moving

After you make a part, the Select tool takes over, so you can move it straight away.

| Action | Result |
|---|---|
| Click | Select a part |
| Ctrl-click or Shift-click | Add a part to the selection, or take it out |
| Drag on empty space, or Shift-drag anywhere | Select with a rectangle. Dragged to the right it takes parts that are wholly inside; dragged to the left, everything it touches. |
| Lasso tool (Q) | Draw a loop around the parts you want |
| Drag a part | Move it along the plate. Press Shift while dragging to move it up and down. In a flat view it moves in the plane of that view. |
| Alt + drag a part, an arrow or a ring | Pull a copy off it. The copy stays selected, so doing it again makes the next one. |
| Ctrl+C, Ctrl+X, Ctrl+V | Copy, cut and paste, also into another project |
| Ctrl+D, Delete | Duplicate, delete |
| Page Down, Page Up | Select the next part, or the one before, in the order of the parts list |
| Arrow keys | Move the selection one step of the grid, as the view shows it. With Ctrl, a tenth of a step. In the Perspective view, Shift with up and down moves it straight up and down. |
| Right-click, or Shift+F10 | The ring of commands |

The size of what is selected is shown beside it. A size you are looking straight along is left out: seen from the top, only width and depth are shown. When the part fills the whole view there is no room for the labels; the sizes are in Properties.

### Move and turn handles

A selected part shows three arrows and up to three rings at its middle. Drag an arrow to move the selection along that axis; drag a ring to turn it about that axis. The amount is shown while you drag. Moves snap to the grid step and turns to 5°; hold Ctrl for free movement. Parts attached to the selection, and their joints, go with it. In a flat view only the two arrows and the ring that face you are shown. View → Move and turn handles switches them off.

### The ring

![The ring of commands around a part](images/manual/ring.png)

Right-click opens a ring of at most eight commands, each with its name. A command is always in the same direction, so after a while you can right-click, move that way and click without looking. A click anywhere in a direction is enough; it does not have to hit the icon.

| Direction | Nothing selected | One part | Two or more |
|---|---|---|---|
| Up | Select, or the tool in use | Edit shape | Join |
| Up right | Box | Duplicate | Duplicate |
| Right | Cylinder | Turn 90° | Cut out |
| Down right | Rectangle | Drop to plate | Drop to plate |
| Down | More… | More… | More… |
| Down left | Text | Delete | Delete |
| Left | Library | Hide | Keep overlap |
| Up left | Zoom to fit | Zoom to fit | Zoom to fit |

**More…** lists everything else that fits, with names and keys. In Edit shape the right side chooses points, edges or faces, and the left side holds what can be done to them. While you draw, the ring finishes, takes back a point or cancels. Click the centre, press Esc or click far away to close it.

### Locking, hiding and seeing through

![Two locked parts with padlocks, and two see-through parts](images/manual/lock.png)

**Lock** a part so that it cannot be selected or moved by accident:

- Select it. An open padlock appears beside it. Click the padlock and it closes.
- A locked part shows a closed padlock. **Click it again to unlock.**
- The padlock in the Parts panel does the same. Ctrl+L locks the selection, Ctrl+Shift+L unlocks everything.

Clicks go through a locked part to what is behind it, and rectangles, the lasso and Select all skip it. You can still measure it. It is still exported. Playing a joint still moves it, and commands from scripts and assistants can still change it.

**See-through** shows what is inside or behind a part. Use the cube in the Parts panel, or Edit → See-through on or off. A click takes the solid part inside first. Exports are not affected.

**Hide** takes a part out of the view and out of exports.

| Command | One or more parts | All parts |
|---|---|---|
| Hide | H, or the eye | Edit → All parts → Hide all, or the top eye |
| Show | The eye | Shift+H |
| Show only the selection | Alt+H | |
| Lock | Ctrl+L, or the padlock | Edit → All parts → Lock all, or the top padlock |
| Unlock | The padlock | Ctrl+Shift+L |
| See-through | The cube | Edit → All parts → Make all see-through, or the top cube |

All three are saved with the project, and Undo takes them back.

### Combining parts

![Two parts selected and the Combine list open](images/manual/combine.png)

The first part you select is the main one, shown in a stronger tint. Ctrl-click the others, then choose from Combine:

| Command | Result |
|---|---|
| Join (Ctrl+U) | One part made of all of them |
| Cut out (Ctrl+Shift+X) | The other parts are removed from the first one you selected |
| Keep overlap (Ctrl+I) | Only the material they share |
| Separate (Ctrl+Shift+U) | Takes a combined part apart again |

Combined parts keep their ingredients, so Separate always works, even after saving.

### Whole parts and Edit shape

E, the Tab key, or Modify → Edit shape changes between working with whole parts and reshaping one part. The options bar says which it is: in Edit mode it reads "Edit shape". In Edit mode the other parts fade so the one you are working on stands out. Hold Alt and click another part to carry on with that one. Esc goes back to whole parts.

## Edit mode: points, edges and faces

![A face selected in Edit mode, with its handles](images/manual/edit.png)

Select a part and choose Modify → **Edit shape** (E or Tab). The options bar now chooses what you work on: Points, Edges or Faces (keys 1, 2, 3).

| Action | Result |
|---|---|
| Click | Select the point, edge or face under the pointer |
| Ctrl-click or Shift-click | Add to the selection, or take out |
| Drag on empty space | Select with a rectangle; with the Lasso tool, with a loop |
| Drag a selected element | Move it. A single face moves straight in or out. Otherwise the move follows the plate; press Shift while dragging for up and down. |
| Alt + drag one face, or one of its arrows | Grow a new section out of the face, a copy of the face moved out with straight walls. The new end stays selected, so the next Alt-drag adds another section. |
| Drag an arrow, a ring or a square at the selection | Move the selected points, edges or faces along an axis, turn them about it, or stretch them along it. The square in the middle makes them bigger or smaller every way. Moves snap to the grid, turns to 5° and stretches to 0.05; hold Ctrl for free movement. |
| Right-click | The ring of edit commands, with the element kind and the tool in use lit |

| Command | Works on | Result |
|---|---|---|
| Chamfer | Edges | A flat bevel of the size you set |
| Round | Edges | A rounded edge; the number beside it is how many flat strips make the round |
| Split | One edge | A new point in the middle, ready to drag |
| Select the whole run | Edges | Extends the selection along a rim or a chain of edges |
| Pull out / Push in | One face | Adds or removes material by the set distance. With a margin above 0, only the middle of the face moves: a boss or a pocket. |

### Edit mode in Properties

In Edit mode the Properties panel is about the shape instead of the whole part. **Back to the whole part** at its top leaves Edit mode. Under it stand the part's name and what is picked, such as the length of an edge or the area of a face. Then come the commands of the table above with their numbers: Size and Segments for edges, Distance and Margin for a face. The options bar holds only Points, Edges and Faces.

**Typing an edit.** Below the commands are three rows of numbers: Move by, Turn by and Stretch by, each along X, Y and Z. Type the amounts and press Apply typed change; the selection moves, turns and stretches about its own middle. Pressing it again repeats the same step.

On an inner corner, Chamfer and Round add material instead of removing it. Rounding inner corners is worth doing on any part that carries load: sharp inner corners are where printed parts crack.

A move that would turn the part inside out or make it cut through itself is simply not carried out; the part stays at the last good position.

### The first edit makes a part free-form

![The message that a box has become free-form, with Undo](images/manual/free-form.png)

The first edit turns the part into a free-form part. From then on its size is no longer typed in Properties; you reshape it here instead. The app says so once, at the pointer, at the moment it happens: "This part is now free-form. Its width, depth and height can no longer be typed." **Undo** in the message brings the original back with its sizes; **Keep it** closes the message. It also goes away by itself after a few seconds or with your next change. Ctrl+Z does the same as its Undo button.

## Workflows

### A hole through a part

1. Make the part, for example a box.
2. Make a cylinder of the hole's size, taller than the box. Drag it to where the hole goes.
3. In Properties, set its Z below the box so that it sticks out at both ends.
4. Click the **box** first, then Ctrl-click the cylinder.
5. Combine → **Cut out**.

To move the hole later: Separate, move the cylinder, Cut out again.

### A case for a circuit board

1. Click **Library** → Boards and displays, search for the board and click it. Its form opens at the right.
2. Leave the form on **Make a case**, tick what needs openings and choose how the board is held. The case is shown see-through in the views while you choose.
3. Press the button at the bottom of the form. The base and the lid are laid out for printing.
4. Lock the board in the Parts panel, so it stays put while you change the case.

### Two parts screwed together

1. Stand the parts as they will be assembled.
2. Click **Library** → Fasteners → Bolt, choose the size and length, and add the bolt. Move it so its shank passes through both.
3. Select the bolt and the part it slides through; in Properties, under Size, press **Cut clearance hole**.
4. Select the bolt and the part it grips; press **Cut thread**.

### Working inside a crowded model

1. Make the outer part see-through with the cube in the Parts panel.
2. Lock what is finished. Clicks now reach only what is left.
3. Alt+H shows just the selection when even that is too much. Shift+H brings everything back.

### From a finished design to the slicer

1. Look at the Print button at the top right. Green "Ready to print" means every check has passed.
2. If it says "2 to fix", click it. Each problem has buttons to see it, to put it right, or to accept it.
3. Click **Open in Bambu Studio**, or whichever slicer you use.

The whole story is in [Ready to print](#ready-to-print).

## The Library

![The Library window](images/manual/library.png)

Everything ready-made is in one window. Open it with the **Library** button, the G key, or the Add menu.

1. Choose a group on the left, or type in the search. It searches all groups, in both languages, and the boards by name.
2. Click what you need. The window closes and a [form](#forms) opens at the right, with sizes that already work.
3. Change what you like and press the button at the bottom of the form, for example **Add cam**. **Library** at the top of the form brings you back.

| Group | What is in it |
|---|---|
| Gears | [Gear or meshed pair](#gears), rack, worm, bevel gear, planetary gears |
| Fasteners | [Bolt, nut, washer, standoff](#bolts-nuts-and-threads), screw post, heat-set insert post |
| Boards and displays | [The boards](#boards-displays-and-sensors), and board outlines from KiCad |
| Openings | [Connector openings and fan mounts](#electronics-and-enclosures) |
| Hinges and slides | Pin hinge, dovetail slide |
| Mechanisms | [Cam, ratchet, Geneva drive and more](#ready-made-mechanisms) |
| Springs and bars | Spring calculator, bar along a path |
| Containers | [Box with a lid](#box-with-a-lid) |

Openings are cut into a part you already have: select it before you open them.

### Box with a lid

Library → Containers → **Box with a lid**, or the first card of the [start screen](#where-to-begin). It adds two parts: an open box, and a lid with a rim that drops inside the walls. The lid lies beside the box with its rim up, so both print without supports.

| Field | What it is |
|---|---|
| Width, Depth, Height | The outside of the box, without the lid |
| Wall | The thickness of the walls, the floor and the lid |
| Rim of the lid (under More) | How far the rim reaches into the box |
| Gap around the rim (under More) | Between the rim and the walls. 0.2 mm fits snugly; give more for a lid that comes off easily |
| Lid on the box (under More) | Shows the lid in its place on the box. Leave it off for printing |

A wall too thick for the box, or a rim deeper than the box, is refused at its field with the largest number that works.

## Forms

![The form of Copy in a circle, with the copies shown see-through in the views](images/manual/form.png)

Everything from the Library, and every menu item ending in "…", is set up in a form in the right panel. All forms work the same way:

- **It opens ready to use.** The sizes already work and the selected parts are filled in. Often you only press the button.
- **You see it first.** The result stands see-through in the views and follows every number you change. Nothing in the project has changed yet.
- **One button does it.** It is named for what it does: Add cam, Cut in two, Copy. The Enter key does the same. Undo takes all of it back in one step.
- **Esc or ✕ closes the form** and leaves the project as it was.

| In a form | How to use it |
|---|---|
| A number | Drag it left or right, or click it and type |
| A part | Choose it from the list, or press the crosshair and click the part in a view |
| A place (X, Y, Z) | Type it, or press the crosshair and click the place in a view. On a wall, a connector opening and a fan mount also take the part and the way through it. |
| Automatic | The program works this number out. Tick the box to set it yourself. |
| More | Numbers that are rarely changed |
| The drawing | Names the sizes of a mechanism. Rest the pointer on a size below, and it lights up in the drawing. |
| Orange text under a value | Why it cannot work, and what would: "At most 9.5 mm, or too little is left around it". The button waits until it is put right. |

New parts are placed beside what is already there. **Where** moves them. You can turn the views and select other parts while a form is open, and you can [move, float or fold](#arranging-the-window) its panel like any other.

### Forms that answer a question

![Recommend a material, answered with a table](images/manual/answer.png)

Some forms change nothing. They answer, and the answer follows what you choose:

| Form | Where | It tells you |
|---|---|---|
| Recommend a material | Print menu | The best materials for heat, sun, bending, food and cost, best first |
| Weight, time and parts list | Print menu | Grams and hours for each part and for all |
| Space for a fit | Print menu | The space to leave for a press, snug, sliding or loose fit |
| Gap between two parts | Print menu | The smallest distance between them |
| Spring calculator | Library → Springs and bars | The force, the stiffness, and how far the spring can move before it breaks |

**Copy the table** puts a table on the clipboard, for a spreadsheet or a message.

## Gears

![The form of a gear](images/manual/gear.png)

Library → Gears. Choose the kind (spur, helical, herringbone, rack, worm, bevel), the module (tooth size) and the number of teeth. The pressure angle, the backlash and the fineness of the teeth are under More.

For spur, helical and herringbone gears, tick "Add a second gear, meshed with the first". The form shows the ratio and the centre distance, and the two gears are placed at exactly that distance, each on its own hinge, linked. Press Play in "Motion and fit" to watch them turn.

Gears with few teeth get an automatic profile shift so the teeth are not undercut. The default backlash of 0.1 mm suits most printers.

## Boards, displays and sensors

![The form of a board, with its case shown see-through](images/manual/boards.png)

Library → Boards and displays holds electronics: Raspberry Pi and Pico, Arduino, ESP32 and ESP8266 boards, displays, sensors, switches, sockets and more. Type a name in the search, or look through the list, and click the board. **Another board** in its form changes the choice.

Each device records its outline, mounting holes, and the position and size of its connectors, buttons, lights and screens. It also says where the dimensions come from. Entries marked ≈ are approximate, usually because clones from different sellers differ: measure your own board before you print. Open "Where these sizes come from" to read more.

At the top of the form, choose what to do with it:

| Choice | Result |
|---|---|
| Fit into selected | Select a hollow box you made. It gets mounting posts under the board's holes and openings in its walls for everything you ticked (connectors, buttons, lights, screens, card slots, sensor windows). With "Resize a plain box to fit" on, a plain box is first set to exactly the size the board needs. |
| Make a case | A new base and lid made for the device, laid out for printing, or assembled if you tick "Show assembled" |
| Board only | Just the board, to design around |

The board sits centred, with its long side along the box's X. Any warnings (a plug that will be hard to reach, a board that has to go in tilted) are listed under the button.

The board itself is a stand-in. It is left out when you export everything; hide or delete it if you no longer need it.

## Bolts, nuts and threads

![The form of a bolt](images/manual/bolts.png)

Library → Fasteners adds metric bolts, nuts, washers and standoffs from M1.6 to M12, with real threads that print and screw together. Choose the size, kind, head and length. If a part is selected, the bolt lands in the middle of its top face.

Move the bolt to where it belongs so that its shank passes through the parts it should hold. Then, in the bolt's Properties, under Size:

| Button | Result |
|---|---|
| Cut thread | Cuts a matching thread into every part the bolt passes through, so the printed bolt screws in |
| Cut clearance hole | Cuts a plain hole the bolt slides through, with a countersink for a countersunk head |

With other parts selected together with the bolt, only those are cut. Locked parts are not cut. The cut parts keep their ingredients, so Separate brings the uncut part back. Turn "Printable thread" off for a light stand-in while laying things out; turn it on before you export.

Threads below M3 are very fine. They print on a well-tuned printer with a small nozzle, but M3 and up are the safe choice.

## Motion and fit

Select a part and choose Modify → Joint → Hinge or Slider. In Properties you can set the axis, the pivot point, limits and the current position.

The **Motion and fit** panel comes below Properties with the first joint or link, and goes again when the last one is removed. To keep it in sight also when nothing moves yet, tick View → Panels → Motion and fit → Show even with no joints. A Motion and fit panel that floats or has a window of its own always stays.

"Motion and fit" lists every joint with a slider. Play moves the chosen joint; limited joints swing back and forth. With "Check for collisions" on, any material two parts share is tinted red in the views and listed with its volume, while the parts move.

### Ready-made mechanisms

![The form of a four-bar linkage, with the drawing that names its bars](images/manual/mechanisms.png)

Library → Mechanisms, and its neighbours Gears, Fasteners and Hinges and slides, place a mechanism with usual sizes, already assembled, each moving piece on its own joint:

| Mechanism | What you get |
|---|---|
| Planetary gears | Sun, planets and ring, meshed. Turning the sun turns everything else at the right rate. |
| Cam | A plate cam on a hinge: round and off-centre, smooth rise and fall, or slow rise with a sudden drop. |
| Ratchet and pawl | A toothed wheel that turns one way, and the pawl that stops it turning back. |
| Geneva drive | A driver whose every turn moves the wheel on by one slot and then holds it. |
| Pin hinge | Two leaves around a pin, printed already assembled, lying flat. |
| Dovetail slide | A rail and the block that slides along it. |
| Screw post, heat-set insert post | A round post with a hole for a screw that cuts its own thread, or for a brass insert that is melted in. |
| Anchor escapement | An escape wheel and the anchor that lets it on by one tooth per swing, as in a clock. The anchor rocks as the wheel turns. |
| Four-bar linkage | A ground bar, a crank, a coupler and a rocker with pin holes at the pivots. Turn the crank's joint and the other bars move as the real linkage does. The crank has to be able to go all the way round: the shortest bar and the longest together must be shorter than the other two. |
| Crank and slider | A crank, a connecting rod and a block that slides between two rails of a base, as in an engine or a pump. The block travels twice the crank length. |
| Cam follower | A flat-faced bar on a slider that rides on a cam. Select the cam first (any part with a hinge will do), then choose the direction the follower slides in. It moves exactly as the cam's outline pushes it. |

Each entry opens a [form](#forms) with the usual sizes filled in. The form also says how the mechanism will move: how far a rocker swings, how far a slider travels. The same commands (`add_planetary_gears`, `add_cam`, `add_ratchet`, `add_geneva`, `add_pin_hinge`, `add_dovetail`, `add_boss`, `add_escapement`, `add_four_bar`, `add_crank_slider`, `add_cam_follower`) work from an assistant or a build script. The spring calculator (Library → Springs and bars) works out a coil, spiral or leaf spring: its stiffness, the stress at a given movement, and how far it can go before the material gives.

**Links.** Under the joints, "Links" lists which joint follows which. Each link has four numbers: × how far the following joint moves per degree or millimetre of the leading one (negative for the other way, as between two gears), + an amount added, ~ a rocking motion on top, and n how many times it rocks per full turn of the leader. A link made by a linkage or a cam follower shows a wave mark: it also follows a worked-out motion that the numbers do not show. To make a link, choose the leading and the following joint, set the ratio and press Link joints. A joint can follow only one other.

### Electronics and enclosures

![A USB-C opening shown see-through in the wall of a box](images/manual/opening.png)

The first two are in Library → Openings, the bar in Springs and bars, the outline in Boards and displays, and the plane in the Modify menu:

- **Connector opening** cuts an opening for a USB-C, micro-USB, mini-USB, USB-A, HDMI, mini- or micro-HDMI, RJ45, SD, micro-SD, 3.5 mm audio or 5.5 mm barrel connector through a wall, with clearance round the plug. Press the crosshair beside Middle and click the wall: the part and the way through are set too.
- **Fan mount** cuts the air opening and four screw holes for a 25 to 140 mm fan, with a finger guard if you want one.
- **Bar along a path** makes a round bar along a list of points: a cable, a pipe or a handle. With "cut from" set it cuts a channel for the cable into a part instead.
- **Board outline from KiCad** reads the outline of a circuit board from a KiCad `.kicad_pcb` file (its Edge.Cuts layer) as a plate, holes included, to build a case around. Outlines drawn inside a footprint and files from KiCad 5 are read too; curves other than arcs are not.
- **Cut by a plane** cuts a part in two along a flat plane, to print a tall part as pieces.

For pockets that another part must fit into, Modify → Cut with clearance cuts the body with space left all round, and Print → Space for a fit lists how much space each kind of fit needs (press, snug, slide, loose, printed in place).

## Measuring

![A measured distance with its X, Y and Z parts](images/manual/measure.png)

Choose Measure and click two points. The pointer picks up corners automatically. The label shows the distance and its X, Y and Z parts.

## Materials and strength

In Properties, open **Material and strength** and pick the material a part will be printed in. With several parts selected, the material is set for all of them. The list covers common filaments, resins and powder-bed nylons, with strength, stiffness and the temperature where each starts to soften.

"Strength estimate" answers a simple question: will this part carry this load? Choose how it is loaded (pulled, pressed, or bent as a beam), the force, the direction, and how it will be printed (wall thickness, infill, which way is up on the printer). Estimate shows the safety factor, the peak stress against the material's limit, how far the part bends, and its mass and material cost. If the part is too weak, it lists what would fix it: more infill, thicker walls, a thicker section, another orientation, or another material.

Directions are the part's own X, Y and Z, before any rotation.

This is an estimate from classical beam formulas on the part's real cross-sections. It is good for comparing options and for spotting parts that are clearly too weak. It is not a simulation: it does not see stress around holes and sharp corners, fatigue, or slow sagging under a constant load, and printed strength varies a lot between printers. Do not rely on it for anything where a failure could hurt someone.

## Ready to print

The Print button at the right end of the menu bar always says how the design stands:

| It says | Colour | It means |
|---|---|---|
| Nothing to print | Grey | There are no parts, or all are hidden |
| Checking… | Grey, turning | The checks are still running |
| 2 to fix | Amber or red | That many problems were found. Red: the print would fail. |
| Ready to print | Green | **All** checks passed on the design exactly as it is now |

Any change takes the green away until the checks have run again. They start by themselves a few seconds after your last change, and at once when the Print panel is open. You can go on working meanwhile.

### The Print panel

Click the button, or press Ctrl+P. Click it again to close the panel. Like every panel it can be [moved, floated or folded](#arranging-the-window).

![The Print panel with three things to fix](images/manual/print.png)

**Printer** is the largest size your printer can build. Pick it from the list or type the three sizes below it. The plate in the views is drawn at that size. **Nozzle** decides how thin a wall and how narrow a gap can be printed. The app remembers both.

The panel then shows the estimated weight and time, the button that opens your slicer, and the five checks:

| Check | What it looks for | What you can do |
|---|---|---|
| Every part is watertight | Parts that are not closed solids | Leave the part out, or let the slicer mend it |
| Nothing starts in mid-air | Places that would begin printing with nothing under them | Put the part on the plate, or print with supports |
| Walls are at least 0.8 mm | Walls thinner than two lines of the nozzle | Make the wall thicker (for hollow parts), or print it anyway |
| Moving parts have room | Parts on a joint that touch, and any two parts so close that they would fuse | Move them apart, or let them join |
| Fits on the plate | Parts larger than the printer, or over the edge of the plate | Move to the middle, lay out side by side, or cut in two |

Every problem has a **Show** button. It selects the part, moves the view to it, and rings the places in red.

![Show has gone to the lid and ringed the place where it starts in mid-air](images/manual/print-show.png)

Accepted problems stay in the list, in grey, and no longer count. **Count it again** takes that back. If an accepted problem gets worse, for example a wall becomes thinner still, it counts again by itself. What you accept is kept until the project is closed.

Things to know:

- Hidden parts and stand-in boards are not printed, so they are not checked.
- Two parts that touch and do not move are taken for one piece in two colours. That is not a problem.
- A locked part is not moved or changed. Its buttons are grey until you unlock it.
- Steep overhangs are mentioned, but not counted: many print well enough.
- Weight and time come from the parts' volume, with 15 % infill. The slicer's own figures are better.

### Opening the slicer

**Open in …** writes everything that is shown to a file for the slicer and starts it. The arrow beside it lists the other slicers found on this computer; the one you use is offered first the next time. The same list is under File → Open in slicer.

Bambu Studio, OrcaSlicer, PrusaSlicer, Creality Print, UltiMaker Cura, QIDI Studio, Elegoo Slicer, Anycubic Slicer Next, SuperSlicer and Snapmaker Orca are found. Bambu Studio gets a [full project](#a-project-for-bambu-studio). The others get a 3MF with colours and filament numbers; they pick the filament type from what is loaded in them, so check it before printing. The file is a copy in the `handoff` folder next to the settings and is replaced the next time. To keep one, use Export. `mechwright --slicers` lists what was found.

## Saving and exporting

Projects are saved as `.gpb` files (Ctrl+S).

![The question before closing a project with unsaved changes](images/manual/save.png)

Closing a project with unsaved changes asks first. When you quit with several such projects, they are all listed; tick the ones to save.

### Exporting

File → Export… opens one window for every way of writing files.

![The Export window](images/manual/export.png)

1. **Format**: see the table below.
2. **Parts**: everything shown, or only what is selected. Hidden parts and stand-in boards are left out of "everything".
3. **Files**: one file, one for each part, or one for each colour. Several files go into a folder or into one ZIP archive.
4. Click **Export…** and choose the place.

**Ctrl+E** writes the same files again to the same place, without asking. Use it after each change while the slicer has the file open. The first time in a project, it opens the window.

One file for each colour is for printers with one nozzle. The files are all in the same position, so they line up in the slicer, and `colours.txt` says which is which and between which heights each colour is used.

| Format | Good for | Notes |
|---|---|---|
| 3MF | Slicers | Recommended. Records millimetres, keeps parts separate, and carries each part's colour and material. |
| STL | Anything | One merged mesh, no units or names. |
| OBJ | Modelling programs | Keeps part names. Millimetres, Z up. |
| GLB | Viewers, the web, game engines | Keeps colours. Metres and Y up, as the format requires. |
| PLY | Scanning and mesh tools | One merged mesh. |

### A project for Bambu Studio

The format "3MF for Bambu Studio" writes a Bambu Studio project instead of a plain 3MF. It opens in Bambu Studio without the notice "The 3mf is not from Bambu Lab", with:

- the printer and print settings you last chose in Bambu Studio;
- one filament for each colour and material in the design, in the part's colour;
- the filament preset of the part's material for your printer: a part set to PETG gets a PETG filament, a part set to PLA a PLA one. A part with no material gets the first filament loaded in Bambu Studio.

Give each part its material in the Materials panel first. Bambu Studio must be installed and have been started once, because Mechwright asks Bambu Studio itself to write the project (this takes a few seconds, with no window). Resin and powder materials cannot go into a Bambu Studio project. From the command line: `mechwright --bambu OUT.3mf --project FILE.gpb`.

**Colours and materials in 3MF.** A 3MF holds the parts as one assembly, so a slicer keeps them where you put them. Each part is written in its colour, and parts with the same colour and material share one filament: Bambu Studio and Orca Slicer open the file with every part already on its filament number, in that order. The material you gave a part (Materials panel) is in the filament's name, for example "PETG #1E88E5". A slicer chooses the filament's type from the filaments loaded in it, not from a plain 3MF, so check that filament 1, 2, 3 and so on are the materials named, or use the format for Bambu Studio, which sets them. Give parts a material before exporting if you want it written.

Every file for printing is tidied as it is written: points closer than a millionth of a millimetre are merged and triangles with no area removed, so that programs which check meshes strictly do not report holes.

### Pictures, drawings and imports

- **Record turntable GIF** and **Record turntable video (MP4)**: the model turning all the way round, for a listing or a message. The video needs ffmpeg installed.
- **Drawing sheet (SVG)**: an A4 drawing of the selection, or of everything: front, top and right views, a pictorial view, the overall sizes and a title block, at a standard scale. Hidden edges are dashed on simple models and left out on busy ones. The file opens in a browser or Inkscape and prints to scale.

**Import mesh** (File menu) brings in an STL, OBJ or 3MF made elsewhere, including Bambu Studio and Orca projects, as parts in the place the file gives them. A mesh that is not a closed solid is mended first: doubled points are merged, faces turned the same way and holes closed with flat patches. Imported parts are plain meshes: they can be moved, cut, joined and edited point by point, but have no sizes to type.

### Laying parts out for printing

Print → Split and lay out for printing prepares a model that prints in pieces. A part made of pieces that do not touch becomes one part per piece, and then all the parts (or the selected ones) are placed side by side on the plate, each resting on it, with a gap between them. Locked parts stay where they are. One Undo takes it back.

A part that is split becomes a plain mesh: it loses its shape settings and its joint. Save the assembled project first if you want to keep it.

### Several projects

Several projects can be open at once, each in its own tab. When there are many, the tabs get narrower, and then the arrow after the last one lists every open project. Ctrl+T opens a new one, Ctrl+W closes the current one, Ctrl+Tab moves to the next. File → Open recent lists the projects you worked on last. Files can also be dropped on the window: a project opens in its own tab; an STL, OBJ or 3MF model (Bambu Studio and Orca projects included) and a KiCad board are added to the open project; a build script is run.

With "Save automatically" on (Settings → Files), a project that already has a file is saved a few seconds after each change. Either way, every open tab is copied to a session folder as you work, and the next start brings back the same tabs, saved or not, along with the window's size and position.

## Build scripts

A design can be kept as a build script: a text file of the steps that make it, with named dimensions at the top. File → Run build script… runs one on top of the open project; Undo takes the whole script back in one step. See [SCRIPTING.md](SCRIPTING.md) for the language and for recording a script from an assistant's work.

## Attached parts and ball joints

A part can be attached to another, so that it follows that part's joint and those of the parts above it: a foot follows its shin, the shin its thigh. Dragging a part also moves what is attached to it. Attached parts are not reported as colliding with each other. Modify → Joint → Attach to a part does this for the selected parts; with several parts selected, the first stays and the others follow it. Choose None under Follow to let them go.

Modify → Joint → Ball joint adds a ball on a stem to the first selected part and cuts its socket into the second. The ball starts in the side of the socket's part that faces the other one, with a stem long enough to reach. The form says how far the joint will tilt and how firmly it snaps in.

## Working with other Geekatplay apps

**Check in Meshwright** (File → Send to, Ctrl+Shift+E) writes the design as 3MF and opens it in Meshwright Studio, where it can be checked against your printer, repaired and sent to a slicer. If Meshwright is already open, the model appears in that window. If Mechwright cannot find Meshwright, it asks once where the program is and remembers the answer. The 3MF copy is kept in the `handoff` folder next to the settings.

**Accept files from other apps** (Settings → Other apps, on by default) lets other Geekatplay apps, the Blender add-on, the ComfyUI nodes and AI assistants on this computer ask the Mechwright window to open a project, take in a mesh or a build script, or write out its model. If you have unsaved changes you are asked before a project is opened. Web pages and other computers cannot reach it. Turn it off and Mechwright stops listening.

## Blender and ComfyUI

**Send to Blender** (File → Send to) hands the selection, or the whole design, to Blender in its colours and at its real size. With the Mechwright Bridge add-on installed, an open Blender brings it in by itself; otherwise Blender is started with the model. The add-on also adds "Send Selected to Mechwright" and "Get Model from Mechwright" to Blender. The ComfyUI nodes build designs from scripts, turn generated meshes into printable solids and make pictures of a design for image models. Installing and using both is described in [INTEGRATIONS.md](INTEGRATIONS.md).

## Plugins

The Plugins menu lists the commands of every plugin installed. A plugin is a folder with a `plugin.json` file; its commands are build scripts or programs in any language. "Install a plugin folder…" copies one in, "Open the plugins folder" shows where they are, and "Read the plugins again" picks up changes. A plugin's program runs with your rights, like any program you start, so install only plugins you trust. Writing one is described in [PLUGINS.md](PLUGINS.md); `samples/plugins/hole-plate` is a small example.

## Without a mouse

![The Export window opened with the keys: the ring shows where they are](images/manual/no-mouse.png)

Everything can be done with the keyboard. The keys are always in one of two places: in a view, where letters choose tools and arrows move parts, or on one control, which then has a ring around it.

| Key | What it does |
|---|---|
| F6, Shift+F6 | To the next area of the window, or the one before: the view, the panels on its right, the status bar, the menus, the bar under them, the project tabs, the toolbar, and the view again. With several views open it stops in each. |
| Tab, Shift+Tab | On a control: the next control, or the one before. In a view Tab changes between whole parts and Edit shape, and while you draw it goes to the next size. On the [start screen](#where-to-begin) it goes through the cards. |
| Enter or Space | Presses the button, ticks the box or opens the list that has the ring |
| Arrow keys | Up and down in a menu or a list, left and right along a menu bar. In a view they move what is selected. |
| Esc | Closes what is on top: a list, a menu, a dialog. On a control it gives the keys back to the view. |

A dialog, the ring and the list of a toolbar button keep the keys while they are open: Tab goes round inside them. When they close, the keys go back to where they were. Opened with a key, they start on their first field.

While the ring is around a control, single letters and digits do nothing in the view, so typing a name never switches a tool. Commands with Ctrl, such as Ctrl+S and Ctrl+K, work everywhere.

### A part made with the keys alone

1. Press B for the Box tool, then Enter. A box of the usual size stands in the middle of the view, and its width is lit.
2. Type `40`, Tab, `30`, Tab, `20` and press Enter. The box is made and selected.
3. The arrow keys move it by one step of the grid. Page Down and Page Up go from part to part.
4. F6 goes to the Properties panel for its name, size and colour. Esc comes back to the view.
5. Ctrl+P opens the checks before printing. Ctrl+K, then `export` and Enter, opens the Export window.

The same works for every drawing tool. For an outline or a wall, Enter puts down the first corner; each next corner is typed as a length and an angle. Anything in the menus can also be found by name with Ctrl+K.

### With a screen reader

The window tells a screen reader what it shows: on Windows, Narrator and NVDA read it. Every button says its name, also those that show only an icon, and whether it is pressed, ticked or open. A number field is read with its name and unit: "Width, 40 mm". A grey menu item says why it cannot be used.

A view says its name, the tool in use and what is selected. Results are read out when they happen: the messages in the corner, the part that Page Down has selected, the new place of a part moved with the arrows, and the verdict of the Print checks.

### Large text

Settings → General → **Interface size** goes up to 200 %. Everything grows together: text, icons and buttons. When there is less room than a piece needs, it gives way instead of being cut off: the toolbar leaves out the names under its icons, the options bar puts what does not fit behind its last button, and panels, long menus and dialogs scroll. Ctrl with plus or minus changes the size from the keyboard.

If Windows is set to show no animations, the ring and the windows of the app appear at once, without moving.

## Themes and languages

Settings → General switches between the Geekatplay themes, and between English and Russian. Both take effect at once, also in windows that are already open, and are remembered. The colours of the axes, marks and handles change with the theme so that they can be read on a light and on a dark background. Text that comes from scripts and other programs, and some error messages, are in English.
