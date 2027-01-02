# User manual

Mechwright Studio is for designing mechanical parts and containers for 3D printing. Everything is measured in millimetres, Z points up, and every part is a closed solid, so what you see is what the slicer gets.

This manual is built into the program. **Help → User manual** opens it in your browser, also without internet. The small question marks in the program open it at the right section: beside the tool's name, on every panel, and in the Library, Settings and Export windows.

The sections follow the way from an idea to a print, like the [steps at the top of the window](#work-steps):

| You want to | Read |
|---|---|
| **Start** | [Where to begin](#where-to-begin), [Tutorials](#tutorials), [Your first part](#quick-start-your-first-part), [The window](#the-window), [The menus](#the-menus), [Looking around](#looking-around) |
| **Build** | [Making parts](#making-parts), [Working with parts](#working-with-parts), [Edit mode](#edit-mode-points-edges-and-faces), [Workflows](#workflows) |
| **Use something ready-made** | [The Library](#the-library), [Forms](#forms), [Gears](#gears), [Belts, chains and reducers](#belts-chains-and-reducers), [Mechanisms](#ready-made-mechanisms), [Springs](#springs), [Snap fits](#snap-fits-and-living-hinges), [Bolts](#bolts-nuts-and-threads), [Components](#components), [Structure](#structure), [Boards](#boards-displays-and-sensors), [Boxes, bins and holders](#boxes-bins-and-holders), [Hoses and pipes](#hoses-and-pipes) |
| **Test** | [Motion and fit](#motion-and-fit) |
| **Choose materials, check the strength** | [Materials and strength](#materials-and-strength) |
| **Print and export** | [Ready to print](#ready-to-print), [Saving and exporting](#saving-and-exporting) |
| **Work with other programs** | [Build scripts](#build-scripts), [Other Geekatplay apps and assistants](#working-with-other-geekatplay-apps), [Blender and ComfyUI](#blender-and-comfyui), [Plugins](#plugins) |
| **Set up the program** | [Settings](#settings), [Without a mouse](#without-a-mouse), [Updates, licence and support](#updates-licence-and-support) |

<!-- part: Start here -->

## Where to begin

![The start screen with its four cards](images/manual/start.png)

A new, empty project begins with a question: **What do you want to make?**

| Card | What it does |
|---|---|
| Box with a lid | Opens the form of a [box and a lid that fits](#box-with-a-lid), already shown in the view. Type your sizes and press **Add box and lid**. |
| Case for a board | Opens the form of a [case around a circuit board](#a-case-for-a-circuit-board), with a Raspberry Pi 4 chosen. Choose your own board in the list. |
| Gears that turn | Opens the form of a [meshed pair](#gears). When you add the pair it turns at once; **Pause** in the [Test step](#work-steps) stops it. |
| Empty plate | Leaves you with the empty project. |

Under the cards are the projects you worked on last, **Open…**, **Show me how to draw my first part**, and **All tutorials**. A file can be dropped on the window as always.

The screen leaves as soon as you make something, pick a tool or open a file, and it does not come back in that project. A form that you close without adding anything brings you back to the cards.

- **Help → Start screen** shows it again. When the project in front is not empty, it comes in a new project.
- To never see it, untick "Start screen for an empty project" in Settings → General.
- A file opened by double click, from the command line or by dropping it opens as before, without the screen.

### Tutorials

![A tutorial: the card with the step, an arrow on the field to change, and explanations at the others](images/manual/guide.png)

**Help → Tutorials…** lists lessons that run in the program itself. Each one takes a few minutes and builds something real in the views. The manual stays the place to look things up; the tutorials show the way from start to end.

A card says what is done in this step and why. The arrows point at what you need:

- A filled one says what to do: **Click here**, **Adjust here**, **Type here**, **Press here and drag**.
- A framed one explains what stands there, such as what the module of a gear is.

Each step can go two ways:

- **Do it yourself.** The tutorial waits. As soon as the step is done, it goes on. Another way to the same result is fine too.
- **Show me.** A pointer on the screen does it for you, with the clicks and keys to be seen, and goes on from step to step. **Pause** stops it, and so does moving your mouse or pressing a key. A step that was half done begins again.

| On the card | What it does |
|---|---|
| Back | One step back. The parts, the form and the view are as they were then. |
| Show me, Pause | Shows the steps from here on, or stops. |
| Next | Goes on. What you have not done in this step is done for you first. |
| Start again | The circle arrow at the top: back to the first step. |
| Leave | The cross at the top. What was made stays in its project. |

- A tutorial runs in a project of its own when the one in front has something in it. Nothing of yours is touched.
- While it runs, the grid and the options of the tools are set to what the lesson counts on. Yours come back when it ends.
- Tutorials you have finished have a tick in the list. You can go through them as often as you like.

![The list of tutorials](images/manual/tutorials.png)

| Tutorial | What you learn |
|---|---|
| Your first part | The window, drawing a box, exact sizes, Hollow, and changing a number later |
| Move, turn and size | The arrows, rings and cubes of a part, and the same as exact numbers in Properties |
| Copies and mirroring | Pulling off a copy with Alt, a [row of copies](#linked-copies), and mirroring |
| Cut a hole | A cylinder cut out of a block, and [changing the hole later](#changing-a-piece-of-a-combined-part) |
| Edges and faces | [Edit shape](#edit-mode-points-edges-and-faces): raising the middle of a face and rounding an edge |
| Draw a path, make a pipe | The pen with corners and curves, then a [round, hollow shape](#paths) for the path |
| Text on a part | Writing on a surface, selecting two parts, joining them, and when not to |
| Cut text into a part | Sinking letters to an exact depth, cutting them out, and changing the word later |
| Round and bend letters | The finer points of [Text](#text): rounded corners, a word bent to an arch, a sign that stands |
| A box with a lid | A ready-made [box](#box-with-a-lid) from the Library, and how its form changes it afterwards |
| A case for a board | Finding a Raspberry Pi and making a [case](#a-case-for-a-circuit-board) with all its openings |
| Screws and their holes | A [bolt](#bolts-nuts-and-threads) of the right size and length, and its hole cut into a block |
| A snap hook that does not break | What the warnings of a [snap fit](#snap-fits-and-living-hinges) say, and what makes them go |
| A spring you can print | A [coil spring](#springs): what makes it softer, and how hard it pushes |
| Gears and a frame to hold them | The Library and its forms, teeth and module, playing a motion, the [support frame](#a-support-frame-for-what-turns), and how to print it |
| Make two gears fit | Two gears with different teeth, [matched](#matching-gears) and linked in one go |
| A belt drive | Two wheels and a [belt](#belt-and-chain-drives), three times slower, with a frame |
| To and fro: crank and slider | Turning made into a movement to and fro |
| A cam and what rides on it | A cam, its follower, and how the two are joined |
| Find what collides | Playing a motion to find what is in its way, and moving it clear |
| Colours and materials | What each part is [made of](#materials), and one surface in another filament |
| Will it hold? | The [strength test](#strength): a shelf that breaks under 15 kg, made thicker until it holds |
| Will the teeth hold? | A motor on two gears, and what a stronger material or a smaller motor changes |
| How exact is your printer? | The [fit test piece](#the-fit-test-piece), and where its result is set |
| Will it print? | Three parts with a mistake each, found and put right in the [Print panel](#the-print-panel) |
| Too big for the printer | A long beam [split](#splitting-a-big-part) into pieces that slide together |
| To the slicer | Setting your printer, opening the slicer, and [files](#exporting) for other programs |

### The first hint of a tool

The first time you pick a tool, one line at the pointer says how it is used. Once you have used the tool, its line is not shown again. **Show the first hints again** in Settings → General brings them all back.

## Quick start: your first part

A small open box, from nothing to a file for the slicer. The [tutorial](#tutorials) “Your first part” takes you through the first steps in the program itself.

1. Click **Shapes** on the left. The Box tool is ready.
2. In the view, press the left button and drag out the base. Let go.
3. Move the pointer up for the height. Hold Alt and move sideways for the wall. Click to finish.
4. In **Properties** on the right, type the exact Width, Depth and Height. (Next time, type them [while you draw](#exact-sizes-while-drawing).) Under Inside, check that **Hollow** is chosen and **Open top** is ticked.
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
| 8 | Properties | The exact numbers of what is selected |
| 9 | Status bar | What to do now, the grid step, and whether the parts are watertight |
| 10 | Work steps | Build, Test, Materials, Strength and Print: from the idea to the printer. See [Work steps](#work-steps). The last one also says whether the design [will print](#ready-to-print). |
| 11 | Terminal | Everything the program has to say. See [The terminal](#the-terminal). |

### Work steps

![The five work steps at the top of the window, with Materials in use](images/manual/steps.png)

The way from an idea to a finished print stands at the top right of the window. A click on a step puts what it needs in front, at the side:

| Step | Key | What you do there |
|---|---|---|
| **Build** | Ctrl+1 | Draw, take things from [the Library](#the-library), change shapes and sizes. Every project starts here. |
| **Test** | Ctrl+2 | Press Play and watch it run, see what collides and what would print joined together, and try fits, heat and gears. See [Motion and fit](#motion-and-fit). |
| **Materials** | Ctrl+3 | Say what each part is made of, and in which colour. See [Materials](#materials). |
| **Strength** | Ctrl+4 | Hold a part, push it, and see whether it breaks. See [Strength](#strength). |
| **Print** | Ctrl+P | The checks for your printer, and the way to the slicer. Its words say how the design stands now. See [Ready to print](#ready-to-print). |

- No step has to be finished before the next. Go back and forth as you like: the view and the selection stay as they are.
- Nothing is locked. Every tool, key and menu works in every step, and the step goes along with what you do: take a drawing tool, and you are back at Build.
- In a narrow window the steps show only their signs. Point at one to read its name.
- The same list is in View → Work step.

### The toolbar

![The toolbar with the list of shapes open](images/manual/toolbar.png)

| Button | What it holds |
|---|---|
| Select | Select and move (V), Lasso select (Q) |
| Draw | Pen (P), Wall (L), Rectangle (R), Circle (C), Outline (O) |
| Shapes | Box (B), Cylinder (Y), Sphere (S), Oval, Cone, Pyramid, Prism |
| Text | Raised letters (T) |
| Library | Everything ready-made: gears, bolts, boards, hinges, mechanisms (G). See [The Library](#the-library). |
| Combine | Join, Cut out, Keep overlap, Separate |
| Measure | Distance between two points (M) |

A small triangle beside an icon means there are more tools behind it: click the button again, or right-click it. **Combine** shows them at the first click. The button remembers the tool you used last. The names can be switched off in Settings → General.

### The options bar

The options bar starts with undo and redo and the name of the tool in use. After that it holds only what that tool can use: for a shape the usual sizes; while you draw, the live numbers; for Select, nothing. You can type the numbers there, or simply [at the pointer](#exact-sizes-while-drawing). What is done to parts you already have is in the [Modify menu](#modify-menu) and [the ring](#the-ring). Save is in the File menu (Ctrl+S).

In [Edit mode](#edit-mode-points-edges-and-faces) the name reads "Edit shape" and the bar chooses points, edges or faces.

A grey button cannot be used right now. Hold the pointer over it to read why, for example "Select two or more parts first."

### When the options do not fit

![The rest of the text options behind the button with three dots](images/manual/more.png)

In a narrow window, with large text or in a language with long words, the options that do not fit go behind the **…** button at the end of the bar. Click it for the rest; they work there as they do in the bar. Esc, or a click anywhere else, closes the list.

The same goes for a bar docked at the left or right: it runs down the side, and what is too much for its height is behind **…** at the bottom.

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

### The Properties panel

![The Properties panel of a hollow tray](images/manual/properties.png)

Shows the measurements of what is selected. It is there in the Build and Test steps. In Materials, Strength and Print the panel of that step takes its place, unless Properties floats or has a window of its own. Every number can be dragged sideways or clicked and typed; a typed number counts when you press Enter or leave the field. The sections always come in the same order:

| Section | Holds |
|---|---|
| Name and colour | The first line, always there |
| Material | What it will be printed in. A click leads to [Materials](#materials). |
| Size | The part's own sizes in one row: W, D and H for width, depth and height, ⌀ for a diameter. Under them what only this kind of part has: a corner radius, the words of a text, the teeth of a gear. |
| Inside | Solid or Hollow, the wall, an open top |
| Position | Where it stands, and under it how it is turned |
| Scale and bend | Stretching, leaning, twisting and bending the whole part. See [Scale and bend](#scale-and-bend). |
| Copies | A row of copies: the step, the turn of each, how many, and whether they are [linked](#linked-copies) |
| Joint | A hinge or slider of this part. See [Motion and fit](#motion-and-fit). |
| Measured | The real size, volume, estimated weight and triangle count, and whether it is watertight |

Click a section's name to close or open it. Scale and bend, Copies and Measured start closed; Scale and bend and Joint open by themselves when there is something in them. A [path](#paths) also has a section **Slices**. What you open or close stays that way the next time you start. A closed section says beside its name what is inside: the size, "Hollow · Wall 2 mm", the kind of joint and its limits. **More**, here and in every form, names what it holds in the same way; point at the line to read all of it.

**More** inside a section holds the numbers that are seldom needed: the segments of a round part, the taper and twist of a drawn shape, the bevel, roundness and bending of a text, the infill of a hollow part.

A part without sizes of its own, such as a combined or a free-form part, shows its measured size instead.

### Several parts at once

With several parts selected, Properties shows what they share: the sizes every one of them has, Inside when all of them can be hollow, Position, Material, Scale and bend, Copies, and what they measure together. A field shows the number when it is the same in all of them, and a dash when it differs. Type into it and all of them get that number, as one step for Undo. A dash can only be typed into; dragging it does nothing, so the parts are not thrown together by accident. The same goes for the name and the colour.

Locked parts are never selected, so nothing typed here changes them.

### The status bar

The left end says what to do next in one short sentence. Hold the pointer over it for more, such as which keys help.

![The grid menu open above the status bar](images/manual/grid.png)

**Grid** is what drawing and moving snap to. Click it to choose 0.1, 0.5, 1, 5 or 10 mm, type another step, or switch snapping off. Hold Ctrl to ignore the grid for a moment.

When the window is too narrow for everything, the place of the pointer is left out first, then the words beside the marks at the right. Hold the pointer over a mark to read what it says.

"All parts watertight" means every part is a closed solid that a slicer can read. It does not look at overhangs, thin walls or gaps; those are looked at by the [Print button](#ready-to-print).

**Assistant** is there only while [an assistant works in your project](#working-together-with-an-assistant).

At the right are the place of the pointer, whether the parts are watertight, and the number of parts; point at the number to see of how many triangles they are made.

The last mark shows or hides [the terminal](#the-terminal). It turns red when problems have come while the terminal was hidden.

### The terminal

![The terminal under the views, with what was done and which parts run into each other](images/manual/terminal.png)

Every message is written here, one line each with its time, so the panels and bars stay still while you work: what you changed, which files were read and written, which parts overlap, what the checks before printing found, what failed and why.

| Button | What it does |
|---|---|
| Everything | All lines, also how things were done: commands with their values, how long parts took to build, what a plugin's program writes |
| Messages | What changed and what came of it, without those details |
| Problems | Only warnings and errors |
| Find in the text | Leaves only the lines with these words, for example the name of a part |
| Copy all | Puts every line that is shown on the clipboard, for a message or a note |
| Save as text… | Writes every line into a text file, also those that are not shown now. Good to send along when something went wrong. |
| Clear | Empties it |
| Pause scrolling | Holds the text still. New lines are still added below, and the button says how many. |

In a small window Copy all, Save as text, Clear and Pause scrolling are pictures beside the name of the panel, and the pointer over one says which it is.

**To read while more comes in,** scroll up a little: it stops following at once. Scroll back down to the last line, or press **Follow again**, and it follows again.

**To copy a part of it,** select the text with the mouse and press Ctrl+C, or right-click it.

**While something moves,** each pair of parts that run into each other is named once, with where the motion stood. When you press Pause, one line for each pair says how often they met, where first and where worst.

Ctrl+` shows and hides the terminal; so do View → Terminal and the mark at the right end of the status bar. It can be docked, floated, folded or given a window of its own [like any other panel](#arranging-the-window). While it is hidden or folded, short messages appear over the views for a few seconds instead. It keeps the last 3,000 lines and forgets them when the program closes.

### Arranging the window

![The toolbar floating, the options bar at the left and the panels along the bottom](images/manual/layout.png)

The toolbar, the tool options bar, the panels (Parts, Properties, and that of each [work step](#work-steps)) and the terminal are separate pieces. Each has a small handle of six dots. It shows when the pointer is over the piece, so the window stays calm the rest of the time. Drag the handle to [move the piece](#moving-a-piece-by-dragging), or click it for where the piece goes:

| Choice | Result |
|---|---|
| Dock left, right, top or bottom | The piece sits on that side of the window. The toolbar runs down a side or along the top or bottom. Panels on the same side share one strip; drag the strip's edge to make it wider or narrower. |
| Float over the views | A small window inside the app that can be dragged, resized and rolled up with the arrow in its title. Closing it puts the piece back where it was docked. |
| Own window | A separate window that can go to another screen. Closing it puts the piece back. |
| Fold / Unfold | A docked piece shrinks to its handle or its heading. The arrow in a panel's heading does the same. |
| Hide | The piece disappears. View → Panels → its name → Show brings it back. |

View → Panels lists every piece with the same choices. **Side panel** there puts all panels at the side away at once. View → Layout → Usual arrangement puts everything back, and **Remove this layout** takes the one in use off the list.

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

**Views.** The buttons beside a view's name set how many views there are and where they go: one, two side by side, two stacked, three, or four. The button with the arrow gives that view a window of its own, for a second screen; closing that window puts the view back. Shortcuts work there too, and in the windows of panels. The space bar still switches between one view and several. Click the name itself to change what the view looks from.

**Layouts.** View → Layout switches between saved arrangements of the window: Modelling, Four views, and your own. Each remembers its panels and views. "Save this layout as a new one" keeps the present arrangement; type its name in the same menu.

### The view you work in

With several views on screen, one of them is the view you work in. It has a frame and its name is lit. Click in a view, or draw or drag in it, and it becomes that view.

Only the view you work in shows the size labels, the move and turn handles, the padlocks of locked parts and the scale. The parts, the grid, the axes and a measured line are in every view.

The buttons beside a view's name appear when the pointer is over that view; the name is always there. With the pointer elsewhere, on a touch screen or with a pen, they are on the view you work in: tap a view to get its buttons. With the keyboard, a view is reached like a button, and its buttons come after it. A view too narrow for all its buttons leaves the last ones out; the View menu has the same commands.

The first click in another view only selects or starts to draw there. It never grabs a handle that was not yet shown.

With one view on screen nothing is left out.

### Several projects

Several projects can be open at once, each in its own tab. When there are many, the tabs get narrower, and then the arrow after the last one lists every open project. Ctrl+T opens a new one, Ctrl+W closes the current one, Ctrl+Tab moves to the next. File → Open recent lists the projects you worked on last. Files can also be dropped on the window: a project opens in its own tab; a STEP, STL, OBJ or 3MF model (Bambu Studio and Orca projects included) and a KiCad board are added to the open project; a build script is run.

With "Save automatically" on (Settings → Files), a project that already has a file is saved a few seconds after each change. Either way, every open tab is copied to a session folder as you work, and the next start brings back the same tabs, saved or not, along with the window's size and position.

## The menus

Each command has one place. Everything can also be found by name with [Ctrl+K](#finding-any-command), which says where the command is, so you can find it there next time.

| Looking for | Menu |
|---|---|
| Opening, saving, exporting, settings | File |
| Undo, copy, select, hide, lock | Edit |
| How things are shown, panels | View |
| Something new | Add |
| Changing, combining or cutting parts, joints, materials | Modify |
| Whether it fits, moves, runs and holds | Test |
| The plate, weight and cost, the slicer, drawings | Print |
| This manual, updates, the licence | Help |

### File menu

![The File menu](images/manual/menu-file.png)

New, Open, Save and [Import model](#bringing-in-a-model-from-another-program); Export, and Export again (Ctrl+E); a folder of files for publishing or selling a model; sending to Blender or Meshwright; running a build script; and [Settings](#settings) (Ctrl+,). See [Saving and exporting](#saving-and-exporting).

### Edit menu

![The Edit menu](images/manual/menu-edit.png)

Undo and redo; **Steps…**, [the list of everything you did](#the-list-of-steps); **Variables…**, [numbers with a name](#variables); cut, copy and paste, duplicate and delete; Duplicate linked and Make independent for [linked copies](#linked-copies); Select all (Ctrl+A), Select the next part and Select the part before (Page Down, Page Up); Rename (F2), which lets you type a new name for the selected part in the [parts list](#working-in-the-parts-list); the Select, Lasso and Measure tools; hide and show, **Show only the selection** (Alt+H), lock and unlock, see-through. **All parts** holds the commands for everything at once: Hide all, Lock all, Make all see-through, Make all solid again.

### View menu

![The View menu](images/manual/menu-view.png)

| Item | What it does |
|---|---|
| Work step, Back to building | See [Work steps](#work-steps) |
| Zoom to fit | Brings what is selected, or everything, into the view (F) |
| Look from | Turns the view to the front, back, right, left, above, below, or the corner (keys 1 to 6, and 0) |
| Kind of view | Perspective, or a flat view such as Top or Front |
| Number of views | One, two, three or four |
| Pull the parts apart, Open lids and latches | See [Looking inside](#looking-inside) |
| Show grid, Show edges, Show numbers of bins and pieces, Move and turn handles | What is drawn |
| Compare the size with | A coin, a battery or a bank card beside the parts. See [How large is it?](#how-large-is-it) |
| Grid step | What drawing and moving snap to |
| Layout, Panels | See [Arranging the window](#arranging-the-window) |
| Terminal | Shows or hides [the terminal](#the-terminal) (Ctrl+`), copies all of it, saves it as text, or clears it |
| Next area of the window, Area before | F6 and Shift+F6: the keys go to the next part of the window. See [Without a mouse](#without-a-mouse) |
| Ring of commands | Shift+F10: [the ring](#the-ring) in the middle of the view |

### Add menu

![The Add menu](images/manual/menu-add.png)

Every drawing tool, shape and text; then the Library and the [proven designs](#proven-designs), and everything in [the Library](#the-library), group by group. Shapes also has two that are typed rather than drawn: a shape around a list of points, and a rock.

### Modify menu

![The Modify menu](images/manual/menu-modify.png)

Everything that changes or combines the parts you have selected. A grey line says why when the pointer rests on it.

| Item | What it does |
|---|---|
| Edit shape (E) | Points, edges and faces of one part. See [Edit mode](#edit-mode-points-edges-and-faces). |
| Change how it was made | Opens the form the part was made with, with its numbers. See [Changing what a form made](#changing-what-a-form-made). |
| Edit outline | Corners, lines, sizes and rules of a part you have drawn. See [Outlines with rules](#outlines-with-rules). |
| Path | The shape of a path, its slices, closed or open, a path from an outline. See [Paths](#paths). |
| Lid that follows | A lid, bottom, gasket or rim with the outline of another part. See [A lid that follows its box](#a-lid-that-follows-its-box). |
| Join, Cut out, Keep overlap, Separate | See [Combining parts](#combining-parts) |
| Cut and split ▸ | **Cut with clearance**: Cuts room for the other selected parts out of the first, with space all round<br>**Cut a seat for a component**: Cuts the pocket, opening and screw holes a bought part needs. See [Seats for components](#seats-for-components).<br>**Cut by a plane**: Cuts one part in two, to print it in pieces<br>**Split for the printer**: Splits a part that is too large into pieces that fit, with joints between them. See [Splitting a big part](#splitting-a-big-part).<br>**Put together, or lay out**: Moves the pieces of a split part, a lid, a clamp or a case for a board between where they belong and where they print |
| Group, Ungroup | Lists the selected parts under one name in the Parts panel, or takes them out again. See [Groups](#groups). |
| Copies ▸ | **Copy in a row**: As many copies as Properties → Copies says<br>**Copy in a circle**: Copies around an axis: legs, spokes, bolt circles |
| Mirror | Turns the selection into its mirror image, where it stands. It becomes a plain shape without sizes to type. For a mirrored pair, duplicate the part first. |
| Turn 90° | A quarter turn about an axis |
| Move one step | Left, right, up or down by one step of the grid |
| Drop to plate | Down until it rests on the plate |
| Snap together | Puts the first selected part on top of, under or beside the second |
| Joint | Hinge, slider or ball joint; linking two joints, or [moving one along a curve](#move-along-a-curve); removing a link; attaching parts to a part; [a spring that pushes](#does-it-run). See [Motion and fit](#motion-and-fit). |
| Gears ▸ | **Match gears**: Makes the selected gears fit the first one. See [Matching gears](#matching-gears).<br>**Lay out train again**: Keeps the driving and the driven gear as they are and gives the gears between better teeth and places. See [Laying a train out again](#laying-a-train-out-again).<br>**Build support frame**: Gives gears, pulleys and everything else that turns a pin, and joins the pins. See [A support frame for what turns](#a-support-frame-for-what-turns). |
| Materials (Ctrl+3) | What the parts are made of. See [Materials](#materials). |
| Recommend a material | The best materials for heat, sun, bending and cost |

Items ending in "…" open a [form](#forms) at the right. What is selected is filled in already.

### Test menu

![The Test menu](images/manual/menu-test.png)

| Item | What it does |
|---|---|
| Fit and motion (Ctrl+2) | Opens the [Test step](#motion-and-fit) |
| Check for collisions | Tints material that two parts share |
| Does it run? | Whether a mechanism runs by its spring, its weight or a motor, how fast and for how long. See [Does it run?](#does-it-run) |
| Space for a fit | How much room to leave for a tight, sliding or loose fit |
| Gap between two parts | The smallest distance between the two selected parts |
| Will it add up | Whether sizes in a row always leave a gap. See [Tolerance stack](#tolerance-stack). |
| Near something hot | Which printed parts a motor, lamp or chip may soften. See [Near something hot](#near-something-hot). |
| Check strength (Ctrl+4) | Whether a part holds, where it bends and where it would break. See [Strength](#strength). |
| Load on gears | What a motor does to the teeth of a train. See [Will the teeth hold?](#will-the-teeth-hold) |
| Compare with a test print | What a [test print](#test-prints) or a spring really did, beside what was calculated, and your own values for a material |

### Print menu

![The Print menu](images/manual/menu-print.png)

| Item | What it does |
|---|---|
| Check and print (Ctrl+P) | Opens the [Print panel](#ready-to-print) |
| Clear the marks in the views | Takes away the marks that **Show** has put on the parts |
| Arrange on the plate | Lays the selected parts, or all of them, side by side on your printer's plate, or on [several plates](#more-than-one-plate) when one is not enough. Locked parts stay where they are. |
| Split and lay out | See [Laying parts out for printing](#laying-parts-out-for-printing) |
| Weight, time and parts list | Plastic, hours and [cost](#what-it-costs) for each part and for all of them, and [what to buy](#what-to-buy) |
| Open in slicer | Every slicer found on this computer |
| Assembly sheet | A page to print that shows [how the pieces go together](#the-assembly-sheet) |
| Drawing sheet, Record turntable | See [Pictures and drawings](#pictures-and-drawings) |

### Plugins and Help

Plugins holds the commands of installed [plugins](#plugins). Help holds this manual, the command search, the [tutorials](#tutorials), the [start screen](#where-to-begin), the mouse and keyboard list (F1), [Check for updates](#new-versions), your [licence](#licence), and the version.

### Finding any command

![The command search](images/manual/search.png)

Click **Find a command** at the top right, or press Ctrl+K. It finds every tool, menu item, theme, language and plugin command by name, and says which menu it is in. Type a few letters, choose with the arrow keys and press Enter.

- With nothing typed, it shows what you used lately.
- The key for a command is shown at the right.
- A grey command cannot run now; the line says why.
- Commands marked "Advanced" open the raw list of inputs of something the window does in a simpler way. They are for people who write scripts. Every one of them says "Advanced" in its title, and nothing in the menus opens them.

In Russian the commands have Russian names, and are found by their English names as well.

## Looking around

These are the usual mouse buttons; they can be changed to those of [another program](#moving-the-view-like-another-program).

| Action | Result |
|---|---|
| Right-drag | Turn the view. In a flat view (Top, Front, …) it moves the view instead. |
| Middle-drag, or Shift + right-drag | Move the view |
| Wheel | Zoom toward the pointer |
| F | Zoom to fit the selection, or everything |
| Space | Switch between one view and several |
| 1, 2, 3, 4, 5, 6 | Look from the front, back, right, left, top, bottom. In Edit shape 1, 2 and 3 choose points, edges and faces instead |
| 0 | Look from the corner again |
| Alt + left-drag on empty space | Turn the view, for a mouse or pad without a right button. With Shift it moves the view. |

### Looking inside

![A planetary gearbox pulled apart in the view, with the slider at the top](images/manual/apart.png)

Two buttons at the top of a view, beside those for the number of views, show what is hidden. Both are also in the View menu.

**Pull the parts apart** draws the parts away from each other in the order they come off: what is inside comes out at the top, bolts leave before the lid they hold, and gears in mesh stay at one height. The slider beside the button sets how far; a number can be typed too. Things that do not touch each other are pulled apart each for itself.

Only the picture changes. The project, the files you export and the check for collisions know nothing of it, so parts cannot be dragged while they are apart; you can still select them, hide them and change their colour. A drawing tool, Edit shape or a form puts them back by itself. Press the button again to put them back.

**Open lids and latches** is there when the project has something that opens, such as a [case](#cases-that-close) that was added with its joints. Latches open first, then the lid; shutting goes the other way. With something selected, only that opens.

To make a door or a lid of your own open with this button, give it a hinge or a slider, turn on **Limits**, and turn on **A lid, door or latch** in Properties. It is shut at 0 and open at the limit farthest from 0.

### How large is it?

![A gearbox with a 1 euro coin beside it](images/manual/beside.png)

On the screen everything looks the same size. View → **Compare the size with** puts something you know beside the parts, in its real size: a 1 euro coin, a US quarter, an AA battery or a bank card. It moves aside when the parts grow. It is only drawn: it cannot be selected, is not in the project, and is never printed or exported. **Nothing** takes it away.

### Measuring

![A measured distance with its X, Y and Z parts](images/manual/measure.png)

Choose Measure and click two points. The pointer picks up corners automatically. The label shows the distance and its X, Y and Z parts.

<!-- part: Build -->

## Making parts

### Ready-made shapes

![Drawing a box: the base, the height, then the wall](images/manual/drawing.png)

Pick Box, Cylinder, Sphere, Oval, Cone, Pyramid or Prism, and draw in any view:

1. **Base.** Press the left button, drag, let go. The size is shown as you drag.
2. **Height.** Move the pointer up. Click to finish a solid part. A sphere has no height of its own: for it, this step is left out.
3. **Wall, if you want one.** Before that click, hold Alt and move sideways. The part becomes hollow with a wall of that thickness.

A plain click instead of a drag places the shape in the sizes shown in the options bar. A box and an oval are drawn from corner to corner, the others from the centre out.

In the Perspective, Top and Bottom views you draw on the plate. In the front, back, left and right views you draw standing up, and the shape is pulled towards you: a cylinder drawn from the front lies along Y.

### Drawn shapes

- **Rectangle** and **Circle**: drag out the base, let go, move up for the height, and click.
- **Outline**: click each corner. Click the first corner again, or press Enter, to close it. Then move up for the height and click.
- **Wall**: click along a line and press Enter. Then move up for the height and click. The line becomes a wall of the thickness in the options bar. Point at the first corner again to close the wall into a ring.
- **Pen**: a line of corners and curves that becomes a pipe, a bar or a wall: [Paths](#paths).

Walls and outlines can bend as well: press and drag where you would click.

The corners and lines can be changed later: [Outlines with rules](#outlines-with-rules).

### Keys while drawing

| Key | Effect |
|---|---|
| Shift | Equal sides for a rectangle, a box or an oval; 45° steps for outlines, walls and paths |
| Alt (while pulling up) | Move sideways to set the wall thickness |
| Ctrl | Ignore the grid for a moment |
| Digits, Tab | [Type exact sizes](#exact-sizes-while-drawing) |
| Backspace | Remove what was typed, or else the last corner |
| Drag a corner that is there | It moves |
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

Choose Text, type the words and pick a font in the options bar, then click where it goes. On the plate it lies flat; on a part it stands out from the surface you click, and on a wall it is the right way up. Text is a part like any other: move it, turn it, colour it, join it to a part or cut it out of one.

| Setting | What it does |
|---|---|
| Size | Height of the letters |
| Thickness | How far they stand up |
| Bevel | A slope along the front edges |
| Roundness | Rounds the corners |
| Weight | Thicker strokes; below 0, thinner |
| Bend X, Y, Z | X curls the line from bottom to top, Y wraps it as round a column, Z arches it like a rainbow |

### Outlines with rules

![The window Edit outline with a bracket: line 1 is chosen, 60 mm long and kept, and the rules are listed](images/manual/outline.png)

An outline, a rectangle or a wall you have drawn stays a drawing: select the part and press **Edit outline…** in Properties, or choose it in the Modify menu. Drag a corner or a line, or click it and type its size. The part changes along with it, and each change is one step of Undo.

Rules say what must stay as it is. Draw roughly, then say "this line is level", "these two are equally long", "this one is 60 mm". Whatever you change afterwards, every rule still holds and the rest gives way as little as it can.

| Choose | You can set |
|---|---|
| Nothing, or anything | **Round hole** and **Cutout** put an opening where there is room |
| A line | Its length. By how much it is **bent**, and then its radius. **Level** (along X) or **Upright** (along Y). **New corner** puts a corner in its middle. |
| Two lines | The angle between them. **Parallel**, **Square** (90°) or **Equal length**. **Smooth**, for neighbours of which one is bent. |
| A round hole | Its place and its diameter. **Hold here**, **Upright middle** and **Level middle** as for a corner. **Remove hole** fills it again. |
| A corner | Its place, the radius it is rounded with, the angle of its two lines. **Hold here** keeps it where it is. **Remove corner** makes one line of two. **Upright middle** and **Level middle** keep it on the middle line of what is mirrored. |
| Two corners or holes | The distance between them. For two holes, one diameter for both. **Mirror left–right** or **Mirror up–down**. |
| A corner or hole and a line | The distance to the line, straight across |

- Click chooses; Ctrl or Shift with a click adds a second line or corner. The numbers of all lines and corners stand beside the drawing and can be chosen there too, also with the keys.
- **Keep** makes a rule of a size. Typing a number turns it on by itself; without it the size may change when something else does.
- Beside each line stand its number, its length and the signs of its rules. A bright length is kept, a grey one is free.
- The list at the bottom holds all rules. Click one to see what it is about; the cross removes it.
- A size can follow a [variable](#variables): type its name, or a sum with it, instead of a number.
- "2 sizes still free" says how much is left open. "Every size is set" means nothing can change by itself any more. An outline does not have to be fully set.
- What cannot be, such as a rule against another rule or an outline that crosses itself, is refused with the reason, and nothing changes.
- Dragging goes by the grid. Hold Ctrl to ignore it.
- A wall can be closed to a loop with **Closed loop**. Its thickness is in Properties.

**Arcs.** Click a line and drag the ring in its middle: the line becomes an arc that follows the pointer. It goes by steps of 5°, so that a half circle and a straight line are easy to meet; hold Ctrl for any angle. By number: type into **Bent by**, where 0° is straight, 180° half a circle and less than 0 bends inward, or type the radius once the line is bent. What the window says about the length, direction or angle of an arc is about the straight way between its two ends. A corner beside an arc cannot be rounded.

**Smooth.** Choose an arc and the line next to it and press **Smooth**: they run into each other without a corner. A slot is a rectangle whose two short sides are bent and smooth at all four corners. Two arcs can run into each other too.

**Holes and cutouts.** **Round hole** puts a hole where there is room. Drag it to its place, pull the ring at its side for another diameter, or type both. Alt-drag pulls off a copy. The middle of a hole takes the same rules as a corner: choose a hole and Ctrl-click an edge, and type how far it is to stay from it. When the plate grows later, the hole goes along with its edge. **Cutout** puts a right-angled opening; its lines and corners are changed, rounded and bent like those outside, and their numbers count on. A hole may reach over an edge and make a notch; a cutout has to be inside. Walls have no holes here: cut a second part out of them instead, see [Combining parts](#combining-parts).

![A front plate with a window and four screw holes: hole 1 is chosen, and its middle stays 7 mm from two edges](images/manual/outline-holes.png)

**Mirror.** Choose two corners and press **Mirror left–right**: from now on one does what the other does, on the other side of a middle line that is drawn dashed. All corners that mirror the same way share that line; the first two say where it is. For arcs on both sides add **Equal radius**.

![A hanger whose sides mirror each other: line 4 is an arc with a radius of 14 mm, and the dashed middle line goes through it](images/manual/outline-arcs.png)

A bracket, for example:

1. Draw an L with Outline, six clicks, and pull it up. Press **Edit outline…**.
2. Click each line in turn and press Level or Upright.
3. Click the long line at the bottom and type `60`. Click the long line at the side and type `45`.
4. Click the end of one leg, Ctrl-click the end of the other, and press **Equal length**. Both legs are now as wide as each other.
5. Click the end of a leg again and type `12`. Both legs become 12 mm wide; 60 and 45 stay.
6. Click the inner corner and type a rounding of `6`.

Rules work for outlines of up to 200 corners. Circles, letters and the outlines of imported parts have no corners to edit here; for those there is [Edit mode](#edit-mode-points-edges-and-faces).

### A lid that follows its box

![The form Lid that follows: a rim 1.6 mm wide is set into an open case, 2.2 mm inside its outline](images/manual/follow-lid.png)

A lid fits only as long as the box stays as it is. Let it follow the box, and it changes along with it.

1. Select the box and choose **Modify → Lid that follows…**. It can be a box, a cylinder, or anything you drew and pulled straight up.
2. Give the **Thickness**, and say where it lies: on top, inside, underneath, or at the same height.
3. **Outside it by** is the gap to the outline of the box, the same all round: 0 is flush, 1 stands out by 1 mm, -2.2 lies 2.2 mm inside.
4. Press **Add plate**.

Change the box now: pull a corner, type another length, bend a side, add a corner. The lid does the same in the same step, and Undo takes both back.

For a lid with a rim that goes into the box, add two: a plate on top, and then a second one **Inside** with **Only a rim** ticked. With walls of 2 mm, -2.2 leaves 0.2 mm of room. Join the plate and the rim; both still follow.

- **Only a rim** makes a wall along the outline instead of a full plate: the lip of a lid, or a gasket. **Outside it by** is then its outer edge.
- **Its holes too**, under More, makes the same screw holes in the lid, in the same places. **Its cutouts too** does this for openings, and **Gap** leaves room between the two outlines.
- The lid can be moved and turned, to print it beside the box, say. It goes on following. Only its outline does; its thickness and height are its own.
- A copy of both follows the copy of the box. A copy of the lid alone follows nothing.
- When the box gets too small for the rim, the rim stays as it was and a message says so. It follows again once there is room.
- When the box is deleted, or its points are changed in Edit shape, the lid stays as it is and no longer follows.

**In Edit outline.** Open the outline of a part you have drawn and choose the other part at **With the outline of**. Its outline appears dashed under yours.

![The outline of a rim inside the dashed outline of its case, which it follows 2.2 mm inside](images/manual/outline-other.png)

- **Follow it all round** gives this part the outline of the other one. Holes and cutouts of its own stay, and can have rules about the edges that follow. **Let go** ends it.
- For only one side, click a line of yours and Ctrl-click a line of the other outline. Type the distance at **Outside it by**, and it is kept. For a corner or a hole, Ctrl-click the other corner or hole and press **Stays over it**.
- What follows cannot be dragged here. Change the other part, or let go.
- Both parts must lie flat in the same direction. Which one is moved to where afterwards does not matter: what counts is how they stood when they were tied.

### Paths

A path is a line with corners and curves that you draw with the pen and then give a shape: a pipe, a bar with any number of corners, a star, a wall. It stays a path. Its points, curves and shape can be changed at any time.

![A curved pipe with three slices, its points and handles, and its shape in Properties](images/manual/path.png)

**Draw it**

1. Press **P**, or choose **Pen** under Draw.
2. Click for a corner. Press and drag for a curve: two handles come out of the point, and the line bends along them.
3. To correct something, take hold of it again. Drag a point to move it, drag the end of a handle to bend the line another way.
4. Press Enter, or double-click, to finish. The path stays open.

To close it, point at the first point. A small card asks **Close the loop?** Choose **Yes, close it** or **No, leave it open**. Move away and the card goes, and you go on drawing. A click on the first point itself also closes it.

![The card at the first point of a path](images/manual/path-close.png)

| While drawing | Effect |
|---|---|
| Shift | The line, or the handle, in steps of 45° |
| Alt while dragging a handle | Only this side bends; the other keeps its direction |
| Alt-click on a point | A corner becomes a curve, a curve a corner |
| Backspace | The last point goes |
| Digits, Tab | [Length and angle](#exact-sizes-while-drawing) of the line to the next point |
| Ctrl | Ignore the grid for a moment |
| Esc | Cancel |

Walls and outlines can be curved in the same way: press and drag where the line should bend. What has a curve becomes a path with a wall on it or filled inside. What has only corners stays what it was, with its [rules](#outlines-with-rules).

**Give it a shape**

A new path is only a line. It is not printed and not exported until it has a shape. Choose one in Properties, or right-click the path and choose **Apply shape**:

| Shape | What it makes |
|---|---|
| Round | A bar, or a pipe when it is hollow |
| Square | A bar with a width and a height |
| Polygon | A bar with 3 to 64 corners |
| Star | A bar with 3 to 32 points; **Inner corners** sets how deep they are cut |
| Wall on the path | A wall standing on the line |
| Filled loop | What a closed path runs around, pulled up |
| Only a line | The path alone, which is not printed |
| Outline of the other part | The outline of a part you have drawn: select it together with the path |

- **Hollow** makes a pipe of any of them. Set the wall, and tick **Open ends** to leave them open.
- **Corner** rounds the corners of the shape.
- **Turned by** turns it around the path.
- In a bend tighter than the shape is wide, the inside is filled. It prints without a gap.

**Change the shape on the way**

A slice is a place on the path where the shape has its own size, turn, position or form.

1. Right-click and choose **Add slice**, or press the button under **Slices** in Properties.
2. Click on the path. A ring stands there, selected.
3. Drag the squares beside the ring: one for the width, one for the height, one for both.
4. Drag the ring to push it along the path. Drag the dot in its middle to put the shape beside the path.

Between slices the shape goes over from one to the next, also from a circle to a star. **Soft between slices** decides whether it swells softly or goes in straight lines. The ends keep the size of the whole path unless you put a slice there: type 0 or 100 for **Where**.

Every slice can also be typed: where it is, width, height, turn, position and shape.

**Change the path later**

Select it and press **E**. Its points open, not its faces.

| In Edit mode | Effect |
|---|---|
| Drag a point or the end of a handle | It moves; in the Perspective view along the plane of the path |
| Ctrl-click or Shift-click, Ctrl+A | More points at once, or all of them |
| Shift and drag | Straight up or down in the Perspective view, for a path that leaves the plate |
| Click on the line | A new point there. Press and drag moves it at once |
| Ctrl-click beside an open path | Goes on with the path from its end |
| Alt-click on a point | Corner or curve |
| Drag over empty space | Selects several points |
| Arrow keys | Move the selected points by a grid step, or the slice along |
| Delete | Removes the selected points or the slice |
| Esc | Lets go of what is selected, then leaves Edit mode |

The position of a selected point can be typed in Properties. **Closed loop** closes the path or opens it again.

**Modify → Path** holds all the shapes, **Add slice**, **Corner or curve** and **Closed path**, and two more commands. **Path from outline** makes a path along the edge of a part you have drawn, for a rim or a seal. **Make free-form** turns the path into points, edges and faces; the path itself is gone then, and Undo brings it back.

### Bars along a path

![The form of a bar along a path: a drawn L goes round the outline of a drawn lid](images/manual/path-bar.png)

Library → Springs and bars → **Bar along a path…** carries a cross-section along a path: handles, pipes, rails, frames, an edge round a lid, a seal and the groove it lies in.

**The path** goes through the points in the list, or follows something you drew. Draw an outline and pull it up, or draw a wall, then choose it under **Along the outline of**. The bar goes round the outline, or along the line of the wall. It lies at the underside of that part. Another height is set under More, in **Above its underside**.

**The cross-section** is round, rectangular, oval, or an outline of your own. For that, draw the outline lying flat and choose it under **Outline**. Looking along the path, the bar looks like your drawing seen from above. Round an outline the path runs counter-clockwise, so the right side of the drawing comes to lie outside. **Turned about the path**, under More, turns it.

The quickest way: click the part to go round, Ctrl-click the part with the cross-section, and open the form. Both are filled in.

**Bends** rounds the corners of the path. With 0 they are mitred like a picture frame, and a round bar through points has balls at its corners. A bend must be wider than half the bar. The form says so when it is not, and how wide the bends can be at most.

**Cut a channel in**, under More, cuts the bar out of a part instead of adding it. For a seal in a groove, make the groove first, a little wider than the seal, and then the seal with the same path.

The bar does not follow the drawn parts when you change them later: make it again.

## Working with parts

### Selecting and moving

After you make a part, the Select tool takes over, so you can move it straight away. A path drawn with the pen shows its points instead; press Esc to move it as a whole.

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
| Ctrl+Shift+D | Duplicate as a [linked copy](#linked-copies) |
| Page Down, Page Up | Select the next part, or the one before, in the order of the parts list |
| Arrow keys | Move the selection one step of the grid, as the view shows it. With Ctrl, a tenth of a step. In the Perspective view, Shift with up and down moves it straight up and down. |
| Right-click, or Shift+F10 | The ring of commands |

What is selected has a thick line around it, which is also drawn where other parts hide it. The size is shown beside it. A size you are looking straight along is left out: seen from the top, only width and depth are shown. When the part fills the whole view there is no room for the labels; the sizes are in Properties.

### Move and turn handles

A selected part shows three arrows, up to three rings and small cubes around its middle:

| Handle | What dragging it does |
|---|---|
| Arrow | Moves the selection along that axis |
| Ring | Turns it about that axis |
| Cube on a side | Pulls that side out or in. The opposite side stays where it is. |
| White cube in the middle | Scales everything alike. The selection keeps standing where it stands. |

The amount is shown while you drag. Moves and pulled sides snap to the grid step and turns to 5°; hold Ctrl for free movement. Where a part has sizes of its own, a cube changes those: a box stays a box, and its walls keep their thickness. Other parts are stretched, and [Scale and bend](#scale-and-bend) shows by how much. Parts attached to the selection, and their joints, go with it.

Some parts are never stretched, because they would no longer fit:

| Part | What its cubes do |
|---|---|
| Gear | The middle cube makes its teeth larger or smaller: the module changes, the number of teeth and the shaft hole stay. It stops where the hole would leave too little around it. The cube on its shaft makes it wider. Select gears that run together all at once, so that they still fit. |
| Screw, nut, washer, spacer | The middle cube goes to the next size that is sold, as M4 × 16 to M5 × 20. |
| Spring, hole, board and other bought parts | The middle cube is grey. Set the size in Properties. |

In a flat view only the two arrows and the ring that face you are shown. View → Move and turn handles switches them off.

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

**More…** lists everything else that fits, with names and keys. In Edit shape the right side chooses points, edges or faces, and the left side holds what can be done to them. For a [path](#paths) the ring has its own commands: Apply shape, and while its points are shown also Add slice, Corner or curve, and Closed path. While you draw, the ring finishes, takes back a point or cancels. Click the centre, press Esc or click far away to close it.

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

### Linked copies

![Four linked legs; the mark at the right of each name selects them all](images/manual/linked.png)

Four legs, eight clips, a row of brackets: make one, and the rest as linked copies. They share one shape. A size you change, a hole you cut, a bend or an edit of the points in one of them happens to all of them at once, and one Undo takes it back.

Edit → **Duplicate linked** (Ctrl+Shift+D) makes one. For a row, tick **Linked** in Properties → Copies before you press Copy in a row; Modify → Copies → Copy in a circle has the same box. A copy of a linked part is linked too, also one pulled off with Alt.

Each copy keeps its own place, turn, name, colour and material. When a side of one is pulled, the others grow at the same side of their own, however they are turned.

In the parts list a linked part has an equals sign at the right. Click it to select the whole set. **Make independent**, in the Edit menu and in Properties → Copies, lets a part go its own way. A part that is mirrored or cut in two becomes independent by itself. Pasted parts and belts are never linked.

In a script, `duplicate_parts` and `circular_copy` take `linked=true`, and `unlink_parts` lets go.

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

For pockets that another part must fit into, Modify → Cut and split → Cut with clearance cuts the body with space left all round, and Test → Space for a fit lists how much space each kind of fit needs (press, snug, sliding, loose, printed together) with your nozzle, layer height and material. Give it the diameter of a bought shaft or bolt and it answers with the hole to draw. [Fits](#fits) tells how the app keeps these gaps right for you.

### Changing a piece of a combined part

![A plate with three holes: the front one, a copy of the right one, is chosen in Properties; its cylinder shows in the view with arrows, rings and cubes on it, and its size and place can be typed](images/manual/pieces.png)

A hole that turned out too small does not have to be cut again. Select the part: under **Made of … pieces** in Properties stand all the pieces it was combined from, with their names and sizes. Pieces that were combined themselves have theirs listed under them.

Click a piece. It appears in the view, also where it only takes something away, and its numbers stand below the list:

| Number or button | What it does |
|---|---|
| The sizes | Diameter, height, width and so on, as the piece was drawn |
| Place in the part, Rotation | Where the piece is, counted from the part's own zero point. Moving the whole part does not change it. |
| Edit outline… | For a drawn piece: its [corners, lines and rules](#outlines-with-rules) |
| Copy | Puts a second piece like it beside it, which does the same: another hole, say |
| Leave out | Builds the part without this piece, but keeps it, so you can bring it back or compare |
| Take out | Makes the piece a part of its own again, where it is. The others stay combined. |

The piece can also be moved by hand. While it is chosen, the arrows, rings and cubes in the view sit on it and not on the whole part. Only when the whole part was scaled or bent they stay on that; type the numbers of the piece then.

- **Drag an arrow or a ring** to move or turn the piece. It goes in steps of the grid, or of 5 degrees; hold Ctrl to go freely.
- **Drag a cube** to change its size. A cube on a side pulls that side and the opposite one stays; a round piece stays round and gets a larger diameter. The cube in the middle makes the piece larger or smaller around its middle, so a hole stays where it is. Where a cube is missing or grey, type the size in Properties: text, walls and outlines with rules have no cubes for their width.
- **Hold Alt** while you drag to pull off a copy. The piece stays where it is.
- **The arrow keys** move it one step of the grid, with Ctrl a tenth of a step.

Dragging the part itself still moves the whole part. When a size or a place follows [a variable](#variables) and you drag it, it stops following, and a message says so.

The part is built anew at once, with the other pieces as they were. Each change is one step of Undo. Click the piece again to put it away: the arrows and rings go back to the whole part.

The piece the others were cut out of cannot be left out, copied or taken out: without it nothing would be left to cut. A part whose edges you have rounded or whose faces you have moved in [Edit shape](#edit-mode-points-edges-and-faces) is one free-form piece from then on. To change a piece of it, go back to the step before in [the list of steps](#the-list-of-steps).

### Scale and bend

![A box twisted and made narrower at its top, and a box bent in an arc](images/manual/scale-bend.png)

The section **Scale and bend** in Properties changes a finished shape as a whole, by numbers. Gears, screws, springs, holes and bought parts cannot be scaled or bent this way.

| Row | What it does |
|---|---|
| Scale | The size along X, Y and Z in percent, or all three together |
| Tilt | Leans the part over: its top slides sideways, its layers stay level |
| Twist | Turns one end against the other, about any axis |
| Bend | Curves the part upwards in an arc to one side or to the front |
| Taper | The size of the top against the bottom. 100 % is straight, 50 % half as wide. |
| Squeeze or bulge | Below 0 the middle gets a waist, above 0 it bulges |

The part keeps its own sizes, and every row can be changed again later. The button at the end of the section takes everything away. A bend so tight that the part would fold into itself is refused. Holes in a bent part bend with it, so cut a hole for a screw after bending.

### The list of steps

![The window Steps with what was done so far; the later steps are grey](images/manual/steps.png)

Edit → **Steps…** lists everything done in the project, in words: what was added, moved, resized, cut. The step you are at is lit.

- **Click a step** to go back to how things were after it. The later steps turn grey and stay in the list, and clicking one of them goes forward again. They are dropped when you change something, as with Undo.
- **The arrow beside a step** takes back only that one and keeps everything after it: the move you regret five steps later, say, without losing the five steps. That is a new step itself, so Undo brings it back.
- A step cannot be taken back alone when later steps changed the same thing, or need what it made. A message says so, and nothing changes.

The last 200 steps are kept, and they are still there when you save a project, close it and open it again, also after the file was moved or renamed. They lie in the program's own folder on this computer and not in the project file, so nobody you give the file to sees what you tried and gave up. On another computer, or after another program changed the file, the list starts anew. Steps are kept for the 60 projects you used last. To keep none, clear **Keep the steps of projects** under Settings → Files; that deletes those kept so far.

If the program was ended without saving, the steps up to the last time it was saved come back, and everything after that is one step.

### Variables

![The window Variables with four named numbers and three variants; in Properties the sizes of the front wall follow them](images/manual/variables.png)

A wall thickness, the diameter of a shaft or the width of a box is often needed in several parts. Give it a name once, and change it in one place later.

1. Choose Edit → **Variables…**, type a name and a value in the last row, such as `wall` and `2.4`, and press Enter.
2. Select a part, or several. Click a size in Properties, type the name instead of a number, and press Enter. Sums work too: `wall*2`, `width - 2*wall`.
3. Change the value in the window. Every size that follows it changes at once, in all parts, as one step of Undo.

A field that follows something shows `=` before its number, in the accent colour. Point at it to read what it follows, or click it to change that.

| What can follow | Where |
|---|---|
| Width, depth, height, diameter, length, corner radius, number of sides, and the numbers under More | Size |
| The module, the number of teeth, the shaft hole and the thickness of a gear | Size |
| The length of a screw, the height of a nut, the size and the thickness of a text | Size |
| The wall of a hollow part | Inside |
| X, Y and Z, and the rotation | Position |
| Every number of Scale and bend | Scale and bend |
| The length, angle or distance that is set for lines and corners, holes, rounded corners | [Edit outline…](#outlines-with-rules) |
| The numbers of a form, for all parts it made | [Change how it was made…](#changing-what-a-form-made) |
| The same for one piece of a [combined part](#changing-a-piece-of-a-combined-part) | Made of … pieces |

In the window:

- **Value** takes a number, a unit (`1in`) or a sum with other variables. What a sum comes to stands beside it.
- **Used by** says how many sizes follow. Point at it for the list, click it to select those parts.
- Type over a **name** to rename the variable. Everything that uses it is renamed with it.
- The bin deletes a variable. What followed it keeps the size it has.
- **Variants** keep all values under a name: [one design in several sizes](#one-design-in-several-sizes).

A name starts with a letter and has letters, digits and `_`; letters of any language will do. Units such as `mm` or `in` cannot be names. Small and capital letters are the same.

**What ends it.** Type a plain number into the field, and the size follows nothing any more. The same happens when you change it in another way: pull a handle, move the part by hand, lay the parts out on the plate. A message says so, and Undo brings it back. A copy of a part follows with its sizes too, and stands where you put it.

**What cannot be.** When a new value would make a size zero or less, or a part could not be built with it, nothing changes, and a message says which part and which size it was.

**Good to know.**

- **Gears that run together** are fitted again when a name changes their teeth or their size: the second gear moves to the new distance, and the speed ratio is worked out anew. Both need the same module, so let both follow the same name.
- **Numbers of teeth and sides** are whole. What a sum comes to is rounded.
- **Scale and bend** counts as its fields show it: in percent and in degrees. A name worth 120 makes a part 120 % as wide.
- **In an outline** the rule list shows what a number follows, such as `= wide*2`. When several numbers of one outline change, they change together.

In the fields of a form a name works too, and what the form makes [follows it](#changing-what-a-form-made). Forms that change or copy parts you already have take the value the name has now, and do not change later.

### One design in several sizes

A box in small, medium and large, a bracket for three widths of shelf: that is one design with other values for its [variables](#variables). Each set of values is kept as a **variant**, in the lower part of the window Variables.

1. Let the sizes that differ follow variables.
2. Give the variables the values of the first size, type a name such as `small` below the list of variants, and press **Keep these values**.
3. Do the same for the other sizes.

| Do this | What happens |
|---|---|
| Choose a variant in the list | Its variables get their values back, and everything that follows them changes, as one step of Undo. Point at a name in the open list to read its values. |
| Change a variable afterwards | The list shows **Other values**: no variant fits them. Press **Replace its values** to keep them under the name that stands in the field. |
| The bin | Forgets the variant that is chosen. The parts stay as they are. |
| **Export all…** | Writes the design once for each variant into a folder, such as `shelf-small.3mf` and `shelf-large.3mf`, in the format you exported last. The project itself stays as it is. |

A variant holds what was typed, so a sum such as `width/2` stays a sum. It does not hold places, colours or which parts are hidden: those are the same in all variants. A variable you make later is left alone by variants from before; keep their values again to add it. When a variant cannot be built any more, because the design has changed since, nothing changes and a message says which part is the reason.

### Whole parts and Edit shape

E, the Tab key, or Modify → Edit shape changes between working with whole parts and reshaping one part. The options bar says which it is: in Edit mode it reads "Edit shape". In Edit mode the other parts fade so the one you are working on stands out. Hold Alt and click another part to carry on with that one. Esc lets go of what is selected; pressed again, it goes back to whole parts.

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
| Drag an arrow, a ring or a cube at the selection | Move the selected points, edges or faces along an axis, turn them about it, or stretch them along it. The cube in the middle makes them bigger or smaller every way. Moves snap to the grid, turns to 5° and stretches to 0.05; hold Ctrl for free movement. |
| Right-click | The ring of edit commands, with the element kind and the tool in use lit |

| Command | Works on | Result |
|---|---|---|
| Chamfer | Edges | A flat bevel of the size you set |
| Round | Edges | A rounded edge; the number beside it is how many flat strips make the round |
| Split | One edge | A new point in the middle, ready to drag |
| Select the whole run | Edges | Extends the selection along a rim or a chain of edges |
| Pull out / Push in | One face | Adds or removes material by the set distance. With a margin above 0, only the middle of the face moves: a boss or a pocket. |
| Cut around | One edge | Lines all around the part, across the edge. **Lines** sets how many, evenly spaced. |
| Inner outline | One face | Draws the outline once more, the margin inside it. The middle is a face of its own then. |
| Bridge | Two faces | Joins them by walls: a tunnel through the part, or an arm between two sides that face each other |
| Merge | Points, edges, a face | Brings the selection together in one point at its middle |
| Remove (Delete) | Points, lines, faces | Takes the selection away and closes the part |
| Smooth | The whole part | Makes it round. At the foot of the panel, with its steps. |

### Edit mode in Properties

In Edit mode the Properties panel is about the shape instead of the whole part. **Back to the whole part** at its top leaves Edit mode. Under it stand the part's name and what is picked, such as the length of an edge or the area of a face. Then come **Mirror** and the commands of the table above with their numbers: Size, Segments and Lines for edges, Distance and Margin for a face. Points, Edges and Faces are chosen in the options bar. Ctrl+A picks all of them.

**Typing an edit.** Below the commands are three rows of numbers: Move by, Turn by and Stretch by, each along X, Y and Z. Type the amounts and press Apply typed change; the selection moves, turns and stretches about its own middle. Pressing it again repeats the same step.

On an inner corner, Chamfer and Round add material instead of removing it. Rounding inner corners is worth doing on any part that carries load: sharp inner corners are where printed parts crack.

A move that would turn the part inside out or make it cut through itself is simply not carried out; the part stays at the last good position.

### Lines, both halves and smoothing

![A box with three lines around it, made wider in the middle with both halves alike, and the same part smoothed](images/manual/edit-lines.png)

A flat wall has nothing in its middle to take hold of. Draw **lines** on it first. They change nothing by themselves, but each can then be moved, turned or stretched like an edge, and the strips between them are faces to pull or push.

To make a vase from a box:

1. Select the box, press E and choose Edges. Click one upright edge, set **Lines** to 3 and press **Cut around**. The new lines are selected.
2. Pull the cube in the middle of the handles outwards, or type 1.25 under Stretch by, X and Y. The middle gets wider.
3. Click the four edges it stands on, holding Ctrl. Set **Steps** to 3 and press **Smooth**. The part gets round, and the selected edges keep its foot flat.

**Where a line runs.** Between faces with four sides it goes from side to side, so it follows a taper. On other parts it is where a level cut, square to the edge, would come out, through holes as well.

**Mirror.** Choose X, Y or Z, and the other half of the part does the same as the one you work on. The plane between the halves is drawn in the view. What lies across the middle moves only as both halves can. When the two halves differ where you work, nothing moves and a message says so.

**What Remove does.**

- All faces of a hole: the hole is filled. All faces of a boss: it comes off, and the face below is whole again.
- A point: its corner is cut off.
- A line: it goes. Edges at which the part bends cannot be removed, since the part needs them; merge their points or remove a face.

Delete does the same in Edit mode. It never deletes the whole part there.

**A tunnel.** Select a face, set the margin and press **Inner outline**. Do the same on the other side of the part. Select the two inner faces and press **Bridge**.

**Smoothing** draws the corners in, so the part gets a little smaller. Lines close to an edge hold the surface near it. Do it last: afterwards there are many small faces, and the lines are gone.

Lines stay in the project file, and through Chamfer, Round, Pull out and Push in. Combining the part with another one removes them.

### The first edit makes a part free-form

![The message that a box has become free-form, with Undo](images/manual/free-form.png)

The first edit turns the part into a free-form part. From then on its size is no longer typed in Properties; you reshape it here instead. The app says so once, near the pointer or beside the panel, at the moment it happens: "This part is now free-form. Its width, depth and height can no longer be typed." **Undo** in the message brings the original back with its sizes; **Keep it** closes the message. It also goes away by itself after a few seconds or with your next change. Ctrl+Z does the same as its Undo button.

## Workflows

### A hole through a part

1. Make the part, for example a box.
2. Make a cylinder of the hole's size, taller than the box. Drag it to where the hole goes.
3. In Properties, set its Z below the box so that it sticks out at both ends.
4. Click the **box** first, then Ctrl-click the cylinder.
5. Combine → **Cut out**.

To move or resize the hole later, click the cylinder under **Made of 2 pieces** in Properties: see [Changing a piece of a combined part](#changing-a-piece-of-a-combined-part).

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

<!-- part: The Library -->

## The Library

![The Library window](images/manual/library.png)

Everything ready-made is in one window. Open it with the **Library** button, the G key, or the Add menu.

Each thing has a picture of what its form makes before you change anything. Rest the pointer on it: the picture comes up large, with a line about what it is for.

1. Choose a group on the left, or type in the search. It searches all groups, in both languages, and finds boards and bought parts by what people call them: `608`, `skate bearing`, `nema 17`, `bearing 8 mm`. Each of them, and each [proven design](#proven-designs) it finds, has its picture in the list.
2. Click what you need. The window closes and a [form](#forms) opens at the right, with sizes that already work.
3. Change what you like and press the button at the bottom of the form, for example **Add cam**. **Library** at the top of the form brings you back.

| Group | What is in it |
|---|---|
| Gears | [Gear or pair](#gears), ring gear, rack, worm, worm wheel, bevel gears with straight or [leaning teeth](#gears-around-a-corner), crown gear, [double gear](#two-or-three-wheels-in-one-piece), planetary gears |
| Belts and reducers | [Belt and chain drives, cycloidal and strain-wave reducers, gearbox](#belts-chains-and-reducers), [closed planetary gearbox](#planetary-gearbox) |
| Mechanisms | [Cam, ratchet, Geneva drive and more](#ready-made-mechanisms) |
| Springs and bars | [Eight springs by their sizes, and a spring for a job](#springs), bar along a path |
| Hinges and slides | Pin hinge, dovetail slide, [snap hook, snap clip and living hinge](#snap-fits-and-living-hinges) |
| Fasteners | [Bolt, nut, washer, standoff](#bolts-nuts-and-threads), screw post, heat-set insert post |
| Components | [Bought parts](#components): bearings, motors, servos, shafts, magnets, profiles. [Printed parts for them](#printed-parts-for-shafts-and-belts): pulleys, knobs, couplers, shafts, a hand crank and more |
| Structure | [Beam, profile bracket, gusset, truss plate, and hollowing out a plate](#structure) |
| Boards and displays | [The boards](#boards-displays-and-sensors), board outlines from KiCad, and [cables between boards](#cables-between-boards) |
| Openings | [Connector openings and fan mounts](#electronics-and-enclosures) |
| Containers | [Box with a lid](#box-with-a-lid), and [trays, bins, jars, boxes and cups](#containers) |
| Hooks and holders | [For tools, cables, lamps, batteries, gauges, displays and devices](#hooks-and-holders) |
| Storage grids | [Boards, snaps and bins for openGrid and Gridfinity](#storage-grids) |
| Hoses and nozzles | [Nozzles, adapters, a branch, a quick coupling, and rings to find the fit](#nozzles-and-adapters); [barbed fittings](#barbed-fittings) for soft hoses |
| Test pieces | [A plate that measures how your printer fits parts](#the-fit-test-piece), [two small blocks](#splitting-a-big-part) that try a joint, and [three pieces](#test-prints) that show how stiff, strong and slippery your prints are |

Openings are cut into a part you already have: select it before you open them. Hollowing out a plate works the same way.

Under the groups stands **Proven designs**: things other people have really printed. See [Proven designs](#proven-designs).

### Proven designs

![The cards of proven designs, here without the pictures from the makers' pages: a mechanism of each is drawn instead](images/manual/proven.png)

Before you build a clock, a car or a gearbox it helps to see one that works. **Proven designs**, in the Library and in the Add menu, shows designs that somebody has printed: clocks, watches and tourbillons, cars, engines, robots, tools, containers and more. Each has a card with its picture, its name and its maker. Click a card for the large picture and all that is known; **All designs** goes back. An entry says what proves it:

- **Printed by others**: somebody other than its maker has printed it and reported how it went.
- **Shown working by its maker**: only the maker has shown it.

Designs without such a proof are not in the list. Choose a kind or a mechanism, or tick **Only those printed by somebody else than the maker**. **Open its page** and **Proof of printing** open in your browser. **Make such a part here** leads to the forms for the mechanisms it uses. The forms of gears, springs and mechanisms link back to the designs that use them.

**Pictures from the makers' pages** shows the picture that a design has on the page of its maker, or on the page that reports about it. It is loaded from there when its card comes into sight, and kept on your computer, so it is asked for only once. Under the large picture stands where it comes from. Nothing about you or your project is sent along; as with every page you open, that site sees the address of your internet connection. Clear the tick and nothing is loaded. Without the internet, without the tick, and for designs whose page gives no picture, the card shows our drawing of a mechanism in the design, and says so.

The list holds facts and links, no files. The designs belong to their makers: look at the licence on their page before you use their files. Where the licence is not known the entry says so. Pages can move or change after the list was made.

## Forms

![The form of Copy in a circle, with the copies shown see-through in the views](images/manual/form.png)

Everything from the Library, and most menu items ending in "…", is set up in a form in the right panel. All forms work the same way:

- **It opens ready to use.** The sizes already work and the selected parts are filled in. Often you only press the button.
- **You see it first.** The result stands see-through in the views and follows every number you change. Nothing in the project has changed yet.
- **One button does it.** It is named for what it does: Add cam, Cut in two, Copy. The Enter key does the same. Undo takes all of it back in one step.
- **Esc or ✕ closes the form** and leaves the project as it was.

| In a form | How to use it |
|---|---|
| A number | Drag it left or right, or click it and type |
| A part | Choose it from the list, or press the crosshair and click the part in a view |
| A place (X, Y, Z) | Type it, or press the crosshair and click the place in a view. On a wall, a connector opening, a fan mount and a bought component also take the part and the way into it. |
| Automatic | The program works this number out. Tick the box to set it yourself. |
| More | Numbers that are rarely changed |
| The drawing | Names the sizes of a mechanism. Rest the pointer on a size below, and it lights up in the drawing. |
| An orange bar beside a value | This value cannot work. Why, and what would, stands above the button: "At most 9.5 mm, or too little is left around it". The button waits until it is put right. |

New parts are placed beside what is already there, and on the plate as long as they fit on it. **Where** moves them, or [drag them in the view](#placing-and-scaling-something-new). You can turn the views and select other parts while a form is open, and you can [move, float or fold](#arranging-the-window) its panel like any other.

### Placing and scaling something new

What a form is about to make can be handled in the views before it is added.

![A new pair of gears in the view, with its frame, its cube and its size at the pointer](images/manual/place-new.png)

| Do this | What happens |
|---|---|
| Drag it | It moves over the floor, by steps of the grid. In a view from the side it moves up and down too. Ctrl lets it go anywhere. |
| Hold Shift and turn the wheel over it | It gets larger or smaller, by 5% a notch |
| Drag the cube at its corner | The same, as far as you drag |
| Type **Size, times** in the form | The same, as a number. 1 is the size it had at first. |

The size stands at the pointer. It is the numbers in the form that change, so you see what you get: a gear gets a larger module and keeps its number of teeth and its shaft hole, a screw goes to a size that is sold. Walls, gaps, and holes for shafts stay as they are. Things with one size, such as a board or a Gridfinity bin that is counted in units, can only be moved.

### Changing what a form made

![The form of a box with a sliding lid, opened again for a box in the project; its new height is shown in the view](images/manual/remake.png)

What a form has made can be changed in the same form later: a box gets a third compartment, a bracket another screw, a hinge more room.

1. Select one of the parts and press **Change how it was made…** in Properties → Size, or choose it in the Modify menu.
2. The form opens with the numbers the parts were made with. Change what you like. The views show the parts as they will be.
3. Press **Change**. All parts that were made together are made again, as one step of Undo.

The parts stay where you have put them, each for itself. They keep their names, colours, materials, joints and groups. Openings for connectors, pockets and seats that were cut into them afterwards are cut again at the same place. When the new numbers need fewer parts, those left over are taken out; when they need more, those are added.

| The form says | What it means |
|---|---|
| Nobody gave these, so the usual ones are shown | A script made the parts and left these numbers out |
| Changed by hand since it was made | You have given this part another shape, in Edit mode for example. Made again, it loses that. Tick **Make it again anyway** if that is fine. |

**With variables.** Type a name or a sum into a field of the form, and the parts follow it from then on: change `width` in the window [Variables](#variables), and the box and its lid are made again. A part that was changed by hand does not go along. A message says so.

**What cannot be changed this way.** The button is missing for parts that were drawn, imported or pasted, for parts that were made from other parts in the project (a belt on your shafts, the follower of your cam, a component let into a wall), and for parts in projects from before this button existed. Parts that you have joined with others or cut something out of keep the button: what the form made is changed inside the combined part.

### Forms that answer a question

![Recommend a material, answered with a table](images/manual/answer.png)

Some forms change nothing. They answer, and the answer follows what you choose:

| Form | Where | It tells you |
|---|---|---|
| Recommend a material | Modify menu | The best materials for heat, sun, bending, food and cost, best first |
| Weight, time and parts list | Print menu | Grams, hours and cost for each part and for all, and what to buy |
| Belt length | Library → Components | Which belt to buy for two pulleys, and where the shafts then stand |
| Space for a fit | Test menu | The space to leave for a press, snug, sliding or loose fit |
| Will it add up | Test menu | The gap that is left when each size is a little off |
| Gap between two parts | Test menu | The smallest distance between them |
| Near something hot | Test menu | Which printed parts stand too close to something hot for their material |
| Does it run? | Test menu | Whether a mechanism runs, how fast and [for how long](#does-it-run) |
| Compare with a test print | Test menu | How stiff, strong or slippery [your prints](#test-prints) are, against the usual values |

**Copy the table** puts a table on the clipboard, for a spreadsheet or a message.

## Gears

![The form of a gear with the kinds as pictures](images/manual/gear-kinds.png)

Library → Gears. One form makes every kind; the pictures at its top choose which. Then set the module (tooth size) and the number of teeth.

| Kind | What it is for |
|---|---|
| Spur | Straight teeth, shafts side by side. The easiest to print and the first choice for most things. |
| Helical | Leaning teeth run quieter, and push their shaft sideways |
| Herringbone | Leaning in both directions: quiet, and it stays centred by itself |
| Ring | Teeth on the inside, for a small gear that turns within it, the same way round |
| Rack | A straight row of teeth, to turn a rotation into a push |
| Bevel | For two shafts that meet at an angle, most often 90°. It fits one mating gear only. |
| Worm | A screw that turns a wheel slowly and with force. With one start the wheel cannot turn it back. |
| Worm wheel | The wheel for a worm, with hollow teeth |
| Crown | Teeth on the face of a disc. A plain spur gear lies across it and drives it [round the corner](#gears-around-a-corner). |

For spur, helical and herringbone gears, tick "Add a second gear, meshed with the first". The form shows the ratio and the centre distance, and the two gears are placed at exactly that distance, each on its own hinge, linked. Press Play in "Motion and fit" to watch them turn.

Gears with few teeth get an automatic profile shift so the teeth are not undercut. A new gear starts with the backlash your printer and material need for teeth that turn with little play. The list **Fit of the teeth** gives them another [fit](#fits).

**The shaft.** Beside the size of the shaft hole choose its shape: round, D with one flat, two flats, hex, square, with a key, or with six ribs (a splined shaft). For hex and square type the size from flat to flat. A shaft that is not round gets room to go in by hand; **Fit on the shaft** makes it tighter or looser. A round hole stays as wide as you type it until you choose a fit.

**More** holds the hub (a collar for a longer grip, with a hole for a set screw), holes or spokes in the body of the wheel, the pressure angle, the backlash and the fineness of the teeth.

### Gears around a corner

![A crown gear with the small gear that drives it](images/manual/crown-gear.png)

Three kinds of teeth lead a motion round a corner. "Add a second gear, meshed with the first" makes both gears at once, each on its hinge and linked.

| Kind | When to take it |
|---|---|
| Bevel | Any angle between the shafts, and it carries the most. Both gears are cut for each other and for this angle. |
| Bevel with leaning teeth | Library → **Spiral bevel gears**, or the **Spiral angle** under More of any bevel gear. The teeth come into contact little by little, so they run quieter. The two gears lean opposite ways. |
| Crown | The small gear is a plain spur gear. It may shift a little along its shaft without harm, so the place of the motor need not be exact. |

![A pair of bevel gears with leaning teeth](images/manual/spiral-bevel.png)

A crown gear is made for one number of teeth of its small gear: type it as **Teeth of the mating gear**. Its teeth are cut by rolling that gear round the disc, so the two fit over their whole width. Towards the middle the teeth lose their foot, and towards the outside they come to a point; they end before either. That is why they are narrow when the two gears are nearly the same size. Three times as many teeth as the small gear, or more, gives good wide ones. When the disc is too thin or has too few teeth, the form names the number that works.

Spur gears you already have can be given a crown gear, and the other way round: put the spur gear across it and use [Match gears](#matching-gears). The small gear needs straight teeth.

### Two or three wheels in one piece

![A double gear, a ribbed shaft that fits it, and a hand crank](images/manual/double-gear.png)

Library → Gears → **Double gear** makes two spur wheels of different size in one piece, or three when you give the third some teeth. It is the middle shaft of a train that gears down in steps: a small gear drives the large wheel, and the small wheel beside it drives the next one.

The wheels share one shaft hole. Each can have its own module and width under More. The smaller of two neighbours is a little longer, so that the gear that runs with it does not rub on the larger one; **Free beside each wheel** sets how much. With the largest wheel lowest it prints without supports, and the form warns when a wheel hangs over a smaller one.

For wheels that already stand on one shaft, see what [Match gears](#matching-gears) does with a gear above another.

### Matching gears

Gears you made one by one, with different teeth, can be made to fit each other. Put them roughly where they belong, almost touching. Click the one that must not change, hold Ctrl and click the others in the order the motion goes through them. Then choose Modify → Gears → Match gears, or **Match gears** in Properties.

![Five gears in the form Match gears, each with its number](images/manual/gear-match.png)

The form lists the gears in that order, and each shows its number in the view. The first is the main gear and stays as it is, unless you [ask for other teeth](#gears-at-an-angle). Under every other one stands what it will be: its new teeth, how far it moves, and how fast and which way it turns. The view shows the result see-through. Nothing changes until you press **Match gears**, and one undo takes it all back.

- While the form is open, Ctrl and a click add another gear. The star makes a gear the main one, the cross leaves it out.
- A gear keeps about its size. For two gears you can tick **Ratio** and type how many turns of the first make one turn of the second.
- Where a gear stands says how it is to run:

| It stands | It becomes |
|---|---|
| Beside the gear before it | Its mate, with the same teeth |
| Inside a ring | A gear that runs in the ring |
| Above or below another, on the same axis | A second gear on that shaft: both turn together and keep their own teeth |
| Across a worm | Its worm wheel |
| At the corner of a bevel gear | The other gear of the corner |
| Across the face of a crown gear | Its small spur gear |
| Along a rack | A gear that rolls on it, or a rack that it pushes |

![A worm and the gear at its side, about to become its wheel](images/manual/gear-worm.png)

A gear that cannot be matched is left out, and the form says why. It also says when two gears that are not neighbours in the list touch and would stop each other.

Every gear gets a hinge on its axis, a rack a slider, and they are linked: press Play in the [Test step](#work-steps) to watch the train turn. A rack has no end stops of its own: set limits on its joint, or let [Build support frame](#a-support-frame-for-what-turns) build posts that stop it.

### Gears at an angle

Straight teeth only run on parallel shafts. When you turn a gear and match it, a question comes up that says which gears cannot run and why, and offers teeth that suit how they stand. The best choice for these gears is ticked already: one that leaves every gear pointing the way you turned it. That goes for a lean of a few degrees as well.

![Three gears, the first one tilted, and the question what to do](images/manual/gear-change.png)

| Choice | When it suits |
|---|---|
| Bevel gears | The two shafts meet, at any angle. The gears are cut for just this angle. |
| Crossed helical gears | The shafts pass each other, at any angle. The slanted teeth touch in one point only: for light loads. |
| Worm and worm wheel | The shafts are square to each other. Slow and strong: the smaller gear becomes the worm, and only the worm can drive. |
| Turn it level | The angle was not meant: the gear stands parallel again and gets the teeth of its neighbour. |

A gear is only turned when no other teeth would do, or when you choose **Turn it level**. The form then says by how many degrees.

Click a choice and the views show it. **Change and match** does it, for the main gear too when it needs other teeth, and one undo takes it back. **Leave as they are** changes nothing. **Change the teeth…** in the form brings the question back. A main gear that already runs with another one keeps its teeth, so fewer choices are offered then.

### A support frame for what turns

Matched gears and belt drives turn on the screen, but in your hand they would fall apart. **Build support frame** joins them where they stand: every part that turns gets a pin, and a frame holds the pins at the right distance.

![The form Build support frame, with the frame shown see-through under four gears](images/manual/gear-mount.png)

1. Put the parts where they belong. Gears are [matched](#matching-gears) first, so that they stand at the right distance; a belt or chain drive stands right from the start.
2. Select them and press **Build support frame** in Properties, or choose it in Modify → Gears. One part is enough: it stands for everything that runs with it. Select more to hold several trains and drives with one frame.
3. Choose the **Pins**, look at the result in the views, and press **Build support frame**. One undo takes it all back.

It works with gears of every kind, double gears, belt pulleys, chain wheels, idlers, and every other printed part with a hinge of its own that can turn all the way round. A belt or chain may be selected too; it stays on its wheels. A wheel without a hole gets one. The line of the hinge must go through the part, and a shaft gets no pin, since it is one itself.

![A belt drive on its frame, the caps on the pins above the pulleys](images/manual/belt-frame.png)

| What the parts look like | What is built |
|---|---|
| They lie flat | A frame under them: a pin through every gear, and bars that join the pins |
| They stand against a plate or a wall | Select that part together with them, or choose it under **On a board**. The pins grow out of it, and it becomes a plain mesh. |
| A shaft lies across, as with a worm or a bevel gear | The frame gets posts that hold that shaft |
| A ring, with teeth on the inside | Three round posts about its rim. It lies on their shelves and turns between them. |
| A rack | Two round posts behind its back. It slides along them, and its gear keeps it against them. Two more posts stop it at the ends of its way. |

**Pins** decides the sizes:

- **Printed**: the pin is a little thinner than the hole in the gear, by the room your printer and material need for parts that turn. A pin under 4 mm is made thicker, with a wider hole, where the gear has room.
- **Steel rods**: round rods of a standard size, pressed into the frame. The holes in the gears are made to match, and the rods stand in the parts list with their length, as things to buy.

Every gear runs on a small shoulder, so it does not rub on the frame. **Caps on pins and posts** keeps it from coming off; caps are pushed on. Gears high above each other on one pin get a ring between them. Under **More** you can set the thickness of the pins, the room round pins and posts and the thickness of the bars, and put the frame on the other side.

![The frame with two of the four gears hidden](images/manual/gear-frame.png)

The form says how thick each pin and how wide each hole will be, and names what would be in the way in a full turn. When the gears stand on the plate they are lifted so that the frame fits under them; when they touch the board they are moved away from it by a millimetre at most.

![Left: a planetary set whose ring turns between three posts. Right: a rack that slides along two posts behind its back, with a post at each end of its way](images/manual/gear-outside.png)

**A rack** must be matched with its gear first. The form says how far it can slide each way before it leaves one of its posts; a longer rack slides farther. A post at each end of its way stops it, and its joint and the gear that drives it get the same limits. Clear **End stops for a rack** to leave the posts out. On a board they stand only where the board reaches. A ring or a rack is held only when it lies flat on the frame or the board.

**Planets that a carrier takes round** get their pins on the carrier. Give the carrier a joint about the middle, attach the planets to it, then choose it under **On a board**. Pins and caps go round with it.

Some gears are left out, and the form says why: a gear with a flat in its hole or a set screw belongs on the shaft of a motor, and a gear beside a board that turns needs its pin somewhere else. Two gears on one pin turn each other only when they are fixed together.

To print it, save the project, then use [Split and lay out for printing](#laying-parts-out-for-printing): the frame, the gears and the caps come to lie side by side. Steel rods are not printed and stay where they were; hide them if they are in the way. Try one gear on one pin, or a ring on its posts, before you print a large train.

### Laying a train out again

Matching fits each gear to the one before it, where it stands. **Lay out train again** works from the two ends instead: the gear that drives and the gear that is driven stay exactly as they are, and only the gears between are changed.

![The form Lay out train again, with the new places of the gears between shown see-through](images/manual/gear-train-again.png)

1. Click the driving gear, then the gears between with Ctrl, and the driven gear last.
2. Press **Lay out train again** in Properties, or choose it in Modify → Gears.
3. Look at the see-through gears in the view and at the table: teeth before and after, and how far each gear moves.
4. Press **Lay out again**.

What stays: the place of both end gears, the direction of their shafts, their teeth, how many turns the driven gear makes for one turn of the driver, and which way it turns. The driven gear only turns about its own shaft until its teeth meet the gaps.

What changes: the gears between get the same number of teeth as each other, as few of them are used as do the work, and they stand on the straightest line that fits without touching each other. Gears that are not needed stay where they were, without links; the answer says how many. Tick **Use every gear** under More to keep all of them in the train.

| Field | What it does |
|---|---|
| Driven gear turns | **Any** keeps the way it turns now; for gears that are not linked yet it takes whichever needs fewer gears. An odd number of gears between turns it the same way as the driver, an even number against it. |
| Turns per turn of the driver | Empty keeps the rate there is now. |

Some things cannot be had, and the form says which:

- Gears between never change the rate: that is set by the teeth of the two ends. Another rate needs two gears on one shaft, which is possible when the driven gear stands a gear's width higher or lower than the driver. Then choose at least two gears between.
- Helical and herringbone teeth fix the direction: two ends that lean the same way can only turn the same way.
- It works on parallel shafts with spur, helical and herringbone gears. For a worm, bevel gears, a ring or a rack use **Match gears**.

### When a gear in a train is changed

Select a gear and Properties says what it runs with and how fast. Another module, number of teeth or kind breaks the mesh, and Properties says so at once. **Match again** opens the form with the whole train in its order and the change kept where it can be.

![A changed gear says that it no longer fits, with the button Match again](images/manual/gear-again.png)

### Will the teeth hold?

Test → Load on gears works out what a motor does to a train. Choose the gear on the motor, its turns per minute and its torque.

![Speed, torque, force on the teeth and safety of five gears](images/manual/gear-load.png)

The answer lists the speed, the torque, the force on the teeth and the safety of every gear, and names the weakest. Below 1 the teeth break. From 2 the train is fine for occasional use, from 4 for hours of work.

It is an estimate, made on the safe side where it could be:

- Teeth are reckoned as short beams, with one pair carrying the whole load at the tips.
- The gears are solid and printed lying flat. A worm bends across its layers and gets less strength.
- The strength is that of the fresh plastic at room temperature. PLA softens near 55 °C, and plastic under a steady load gives way slowly.
- Wear, knocks and the bearings are not counted. Where the motion splits, each branch is reckoned as if it carried everything.

## Belts, chains and reducers

Library → Belts and reducers has six drives. Each opens a [form](#forms), is put together with every wheel on its own joint, and turns when you press Play in the Test step.

### Belt and chain drives

![A belt drive being put on two rods: the form says which belt to buy](images/manual/drives.png)

A **belt drive** makes two pulleys with the true tooth form of the belt: GT2 (2 mm teeth, for motion that must be exact), HTD 5M (5 mm teeth, for more force), or a V groove for a round belt that slips when overloaded. A **chain drive** makes two sprockets for ANSI 25 or 35 roller chain. The belt or chain itself is something to buy. It is shown so that you can design around it, but it is left out of prints, exports and weights. To hold the wheels in print, select the drive and press [Build support frame](#a-support-frame-for-what-turns). When you press Play in the Test step it runs along with its wheels: every link and tooth stays in its gap. A round belt shows where its ends are welded together, so that you can see it run. The motion check tells you when a belt or chain runs into another part; that it reaches into its own wheels is not counted.

Belts and chains come only in whole teeth and links, a chain in an even number. So you say about how far apart the shafts should be, and the form answers with the exact distance and what to buy: "closed GT2 belt with 90 teeth (180 mm), 6 mm wide". It also says how many teeth hold on the smaller wheel, and warns when that is too few: 6 teeth for a belt, 120° for a chain. Move the shafts apart or use more teeth.

**On shafts that are there.** Select the parts that are the shafts, the driving one first, and open the form. Cylinders and any parts with a hinge will do, as long as they point the same way. The wheels go on them, with holes that suit, and the shafts turn together from then on. "Move the second shaft" puts it, with what is attached to it, where the belt fits exactly. If the shafts must stay where they are, switch that off and tick **Idler** under More: one more wheel that presses on the slack side takes up what is left. Three shafts or more can share one belt; they always need the idler.

**Changing it later.** Move a wheel or its shaft, and when you let go the belt is led round the wheels again. A message says which belt to buy now. Select the belt or one of its wheels to see all of them in Properties:

![Properties of a belt: the teeth of each wheel, the distance it fits at, and the button that moves the wheel there](images/manual/belt-properties.png)

- Type another number of **teeth** (for a round belt, another diameter). The wheel is made again where it stands, and the joints turn at the new ratio.
- **Move the wheel until the belt fits** puts the wheel, with its shaft, at the nearest distance that suits a whole belt. With an idler, move the idler instead.
- **Goes along with its wheels** can be switched off, to keep the belt as it is.

When the wheels are no longer parallel or in line, or one is in the way of another, the belt stays where it was and Properties says why. Belts from older versions do not know their wheels; make the drive again to use this.

Leave a way to tighten the belt in your design, such as slots for the motor's screws. A chain should hang through by 1 to 2 % of the distance between the shafts.

The teeth of a GT2 pulley are only half a millimetre thick at the tip, so the Print panel warns about thin walls. That is how the belt is made. Print them with a 0.4 mm nozzle or finer and slowly, or take HTD 5M, whose teeth are thicker.

**Belt to print**, under More, also makes the toothed belt as a loop for TPU. It has no cord inside, so it stretches: good for light loads and trying things out.

### Cycloidal reducer and strain-wave drive

![A cycloidal reducer and a strain-wave drive with their upper parts see-through](images/manual/reducers.png)

A **cycloidal reducer** turns fast into slow and strong in one flat step. An eccentric shaft presses lobed discs round inside a ring of pins, and pins through holes in the discs turn the output, the other way. Choose the reduction (5 to 60) and the diameter; pins, lobes and eccentric follow. Two discs balance each other; one is flatter, but shakes at speed. The answer tells how much the output can turn freely: that is the play, added up. Grease the pins.

A **strain-wave drive** has an oval plug that bends a thin toothed cup into a ring with two teeth more. It is a demonstration. The bending is shown as a ring would bend, and the teeth keep clear of each other all the way round, but the force it can carry and how long the cup lasts are not worked out. The plug rubs in the cup; a real drive has a ball bearing there.

Put together, these parts cannot be printed. Switch off **Put together** to get every part beside the other on the plate, the right side down and the cup round.

### Gearbox from speeds

![The gearbox form with its three plans](images/manual/gearbox.png)

Give the speed of the motor, the speed you want and the torque at the end. Three plans are worked out: with the fewest gears, the smallest, and the one closest to the wanted speed. For each you see the teeth of every pair, the module (m), the size and how much of the power arrives. Choose one under **Build**.

The teeth are sized with the Lewis formula for bending, at a third of the material's strength. The power that arrives is an estimate for greased printed gears, 96 % for each pair. Wear, heat and shocks are not in it. Shafts, bearings and the case are yours to add.

### Planetary gearbox

![The gearbox closed, and its parts as they print](images/manual/planetary-gearbox.png)

Library → Belts and reducers → **Planetary gearbox** is a planetary gear set in a closed round housing. The shaft of the motor goes into the sun from below. The planets roll in the teeth of the housing and carry the output round, slower and the same way, and its shaft comes out through the cover.

One turn of the output takes 2 × (sun + planet) ÷ sun turns of the motor: 12 and 18 teeth make 5. The answer says how many turns it is, how large the housing becomes, and which screws to buy.

1. Set the teeth of the sun and the planets. The form says when they cannot be spaced evenly and names a number that works.
2. Measure the shaft of your motor. Its shape is under More, as is the shape of the output shaft.
3. Look at it put together, and press Play in the Test step: everything turns at its own rate.
4. Switch off **Put together** to get every part beside the other on the plate, the way up that prints without supports.

To build it, grease the teeth and the pins. Put the sun in first, then the planets on the pins of the carrier, then the cover, and screw it down with M3 screws. They cut their own thread in the housing. **Pins** under More changes the printed pins of the planets to steel rods that you buy and cut to length; those last longer.

The housing has no holes for mounting yet, since every motor has others. Add a plate or lugs of your own and join them to the housing. How much force the gearbox can carry is not worked out here; [Will the teeth hold?](#will-the-teeth-hold) checks gears with the same teeth.

The same drives work from a build script: `add_belt_drive`, `add_chain_drive`, `add_cycloidal_drive`, `add_strain_wave_drive`, `add_gearbox` and `add_planetary_gearbox`. `change_belt` gives a wheel another size or moves it until the belt fits, and `set_following` switches off what goes along.

## Ready-made mechanisms

![The form of a four-bar linkage, with the drawing that names its bars](images/manual/mechanisms.png)

Library → Mechanisms, and the groups Gears, Fasteners and Hinges and slides, place a mechanism with usual sizes, already assembled, each moving piece on its own joint:

| Mechanism | What you get |
|---|---|
| Planetary gears | Sun, planets and ring, meshed. Turning the sun turns everything else at the right rate. |
| Cam | A plate cam on a hinge: round and off-centre, smooth rise and fall, or slow rise with a sudden drop. |
| Ratchet and pawl | A toothed wheel that turns one way, and the pawl that stops it turning back. Turn the wheel's joint anticlockwise and the pawl climbs each tooth and drops in behind it. Turning it clockwise shows the same motion backwards; the printed wheel stops at the pawl. |
| Geneva drive | A driver whose every turn moves the wheel on by one slot and then holds it. Turn the driver's joint and the wheel goes on and stops as the real one does. |
| Pin hinge | Two leaves around a pin, printed already assembled, lying flat. |
| Dovetail slide | A rail and the block that slides along it. |
| Screw post, heat-set insert post | A round post with a hole for a screw that cuts its own thread, or for a brass insert that is melted in. |
| Anchor escapement | An escape wheel and the anchor that lets it on by one tooth per swing, as in a clock. The anchor rocks as the wheel turns. |
| Four-bar linkage | A ground bar, a crank, a coupler and a rocker with pin holes at the pivots. Turn the crank's joint and the other bars move as the real linkage does. With a hole for a pen it also draws curves. See [Four-bar linkages](#four-bar-linkages). |
| Crank and slider | A crank, a connecting rod and a block that slides between two rails of a base, as in an engine or a pump. The block travels twice the crank length. |
| Cam from a curve | A cam shaped by the motion you want, with its follower. See [Cam from a curve](#cam-from-a-curve). |
| Cam follower | A bar on a slider that rides on a cam, with a flat face or with a roller on a pin. A roller rubs less and also goes into hollows; the form warns when the cam pushes it so far sideways that it can jam. Select the cam first (any part with a hinge will do), then choose the direction the follower slides in. It moves exactly as the cam's outline pushes it. |

Each entry opens a [form](#forms) with the usual sizes filled in. The form also says how the mechanism will move: how far a rocker swings, how far a slider travels. The same commands (`add_planetary_gears`, `add_cam`, `add_curve_cam`, `add_ratchet`, `add_geneva`, `add_pin_hinge`, `add_dovetail`, `add_boss`, `add_escapement`, `add_four_bar`, `add_crank_slider`, `add_cam_follower`) work from an assistant or a build script. Springs have [a section of their own](#springs).

### Four-bar linkages

The form draws the bars to scale while you change them. The crank has to be able to go all the way round, and the form says which lengths allow it:

- **One crank.** The crank is the shortest bar, and the rocker swings back and forth.
- **Two cranks.** The base is the shortest bar. Then both go all the way round, the second one faster and slower in turn.

In both cases the shortest bar and the longest together have to be shorter than the other two.

**Hole for a pen** gives the coupler a third hole. Say how far it lies along the coupler, from the crank's pin, and how far beside it; it may lie beyond the ends. Whatever is put there, a pen, a foot, a gripper, is led along the curve that the drawing shows, and the form tells how wide and how high that curve is. With crank 20, coupler 50, rocker 50, base 40 and the hole at 100 along and 0 beside, a good part of the curve is a straight line.

**The frame.** Often the bars would run into the pivots, and with two cranks they always would. Then a frame holds the crank from below and the other bar from above, joined by a column that stands outside the reach of the bars. The upper arm is a part of its own: put it on last, with two pins or bolts through the column.

In a script, `add_four_bar` takes `pen`, `point_along` and `point_out`, and returns the curve as `path`.

**Links.** In the [Test step](#motion-and-fit), "Links" lists which joint follows which. Each link has four numbers: × how far the following joint moves per degree or millimetre of the leading one (negative for the other way, as between two gears), + an amount added, ~ a rocking motion on top, and n how many times it rocks per full turn of the leader. A link made by a linkage or a cam follower shows a wave mark: it also follows a worked-out motion that the numbers do not show. To make a link, choose the leading and the following joint, set the ratio and press Link joints. A joint can follow only one other.

### Cam from a curve

![The form Cam from a curve, and the cam it makes: up, wait, down, wait](images/manual/curve-cam.png)

Library → Mechanisms → **Cam from a curve** works the other way round from the plain Cam: you say how the follower should move, and the outline is worked out from that.

1. **Height over one turn**: each line is an angle of the cam and how high the follower stands there, in millimetres. The same height twice makes it wait. The lowest height is at the **Base radius**.
2. **Between the points**: resting at each point is the gentlest. Moving evenly starts and stops with a knock, and only a roller can follow it.
3. **Rides on it**: a **roller** on a pin runs easily and also follows hollow outlines. A **flat face** is one part less, needs no pin, and is made as wide as the cam needs. It rubs, so grease it.
4. Look at the answer. **Steepest push** is how far from straight ahead the cam pushes a roller. Above 30° the follower can jam in its guide, and the form names a base radius that keeps it below.
5. Press **Add cam**, then Play in the Test step.

The program rides round the finished outline and compares it with your curve. A cam that would be off by more than 0.05 mm is not made; the form says which base radius would do.

Switch off **Put together** to get the parts beside each other as they print, the bar with its pin up. The follower needs a guide and something that presses it against the cam, such as a [spring](#springs). Both are yours to add, and so is a plate or washer under the roller if it could drop off its pin. How fast the cam may turn before the follower lifts off is not worked out.

## Springs

![Nine springs on one plate](images/manual/springs.png)

Library → Springs and bars. There are two ways in.

**Spring for a job** when you know what it must do. Choose the kind, the material, the force it has to give, how far it moves then, and the room there is. The program chooses the wire, the turns and the diameter that strain the material least, and says what it chose. When nothing fits it says what would: a longer or wider room, less movement, or spring steel instead of plastic.

**A spring by its sizes** when you have one in mind. The answer below the fields follows every number.

![A spring for a job: the force and the room go in, the sizes come out](images/manual/spring-form.png)

| Spring | What it is good for | How it prints |
|---|---|---|
| Coil spring, pushed | Pushes back along its length. A flat ring at each end to stand on; another diameter at the top makes a cone | Standing, with supports between the turns |
| Coil spring, pulled | Pulls back, with a hook at each end | Standing, with supports under the hooks |
| Torsion spring | Turns back, with two straight legs, as in a clothes peg | Standing, with supports under the leg |
| Clock spring | Turns back over a long way. A strip around a hub with a square hole, and an eye outside | Flat, without supports |
| Leaf spring | A strip held at one end, or a bow that is pushed in the middle | On its side, without supports |
| Disc spring | A large force over a very short way (a Belleville washer) | Flat, with supports under the cone |
| Wave spring | Little height. Wavy rings joined at their crests | Flat, with supports under the waves |
| Zigzag spring | Pushed or pulled. The best one to print | Flat, without supports |

**What the answer says**

- **Gives … at …**: the force at the movement in the form. For a spring that is turned it is a turning force in N·mm: 100 N·mm is 10 N at the end of a lever of 10 mm.
- **How often it holds**: many times, now and then, or once or a few times.
- **It is closed after …**, or **Stop it after …** when it would break or stay bent before its turns touch. In that case give it a stop.
- **It bends out sideways**: a long thin coil needs a pin inside or a tube around it.
- **Stiffness**, how much of the strength is used, the height when closed, and for a torsion spring the thickest pin it still turns on.

**Moves by** is a question, not a size: the shape stays the same. To see a pushed coil in its place, set **Drawn pushed to** under More, and set it back to Automatic before you print. A spring that [pushes a joint](#does-it-run) is drawn wound or pushed together as the joint moves, and is printed free whatever the view shows.

**Printed or bought.** The list of materials ends with spring steel and stainless spring wire. Springs of these are for designing around: they are drawn and counted like a board, and left out of the print and of the files for it. Printed wire and strips have to be at least two lines of your nozzle wide.

**Changing one later.** Select the spring: its sizes are in Properties, with the same answer. A number that goes too far stops at the last one that works, and the reason stands below.

**How far to trust it.** The formulas are those of the engineering handbooks (Shigley, DIN 2092 for discs, Smalley for waves) for an even material. A printed part is not even: expect the real force to be a third more or less, and try one before you print ten. Two things matter more than any number:

- **Plastic gives way.** Kept pressed for days, a printed spring loses force and stays shorter. Where a spring is always under load, use metal.
- **Layers.** A coil is twisted, which pulls on the bond between its layers. The answer reckons with that. The flat ones, zigzag, leaf and clock, bend along their layers and last longer.

The commands are `design_spring`, `add_coil_spring`, `add_pull_spring`, `add_torsion_spring`, `add_clock_spring`, `add_leaf_spring`, `add_disc_spring`, `add_wave_spring` and `add_zigzag_spring`.

## Snap fits and living hinges

![The form of a snap hook, with the edge it grips](images/manual/snap-hook.png)

Library → Hinges and slides. All three print without supports. The form says how far the material is stretched when they are used, how much it takes once, and how often it will hold.

- **Snap hook**: an arm on a small block. Join the block to your part with Combine. A **Holding slope** of 90° does not come off by pulling; at 45° it does. A longer arm, or a thinner one, is strained less. **Edge it grips, too** (under More) adds the other side as a second part, with a gap that follows the [kind of fit](#fits).
- **Snap clip**: snaps over a round bar, a pipe or a cable. A narrower mouth holds tighter and strains it more.
- **Living hinge**: two leaves and a thin strip, in one piece. Print it flat, with the lines of the thin strip running across the fold, and fold it a few times while it is new. It lasts in polypropylene and in flexible plastics. In PLA it breaks after a few folds.

Print hooks and clips lying on their side, as they are added. Standing up, the layers would part when the arm bends.

The forces to push in and to pull off are rough: they depend on how the plastics slide on each other. The commands are `add_snap_hook`, `add_snap_clip` and `add_living_hinge`.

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

## Components

![A 608 bearing going into the front of a housing, with its seat](images/manual/components.png)

Library → Components holds parts you buy: they stand in the design at their true size, so that you can build around them. In the list of a form, rest the pointer on a part to see it. They are not printed, not exported for printing and not weighed; the parts list names them as [things to buy](#what-to-buy).

| Component | Sizes |
|---|---|
| Ball bearing | 623 to 626, 608, 688, MR105, MR115, 6000 to 6002, 6200 to 6202, and six with a flange |
| Linear bearing | LM3UU to LM12UU |
| Stepper motor | NEMA 14, 17 and 23, in the usual lengths |
| Gear motor | N20, and the yellow TT motor of toy cars |
| Servo | SG90, MG90S, MG996R |
| Smooth shaft | 3 to 12 mm round, and 3, 5 and 6.35 mm with a flat; any length |
| Lead screw and nut | T8, 2 mm pitch, 8 mm per turn; any length. The thread is not drawn |
| Magnet | Discs from 5 to 20 mm, and four blocks |
| Aluminium profile | 2020, 2040, 3030, 4040; any length |

**To put one into a part:** open its form and click the wall it goes into. It lands there facing the right way, and its seat is cut in the same step. When the part is selected first, the component goes into the middle of its top. With nothing to click, it stands on the plate.

Select a component later and [Properties](#the-properties-panel) shows its sizes, where they come from, and the length of a shaft, screw or profile to change.

**How far to trust the sizes.** Bearings, most motors, shafts and profiles follow the maker's drawing or the standard. The body of a servo follows the maker's table, but no maker says how far apart its screw holes are; that is measured off drawings. The TT motor and some motor lengths are not from the maker either, and copies from different factories differ by several tenths of a millimetre, servos by up to one. The form and Properties say so. Measure the one you have before you print a seat for it.

The load rating of a bearing is the maker's figure for the bearing alone. The plastic around it gives way much sooner. A magnet holds what is written only against thick steel, touching it; a layer of plastic in between takes most of it away.

### Seats for components

A seat is everything a component needs in the part that holds it:

| Component | What is cut |
|---|---|
| Ball bearing | A pocket for the outer ring, and a smaller opening behind it, so that the bearing rests on a shoulder and the inner ring turns freely |
| Linear bearing | A bore as long as the bearing, and a smaller opening behind it. **Slit to clamp it**, in Modify → Cut and split → Cut a seat for a component, opens the housing on one side |
| Stepper motor | An opening for the round boss, and the four screw holes |
| Gear motor, servo | The opening for the body or its shaft, and the screw holes |
| Shaft, lead screw, magnet, profile | A hole or a pocket of its outline |
| Lead screw nut | The hole for the nut and its screw holes |
| Nut from Fasteners | A six-sided trap |

The space all round follows the [fit](#fits) in the form (under More), your printer and the material of the part. A ball bearing starts with a press fit; a linear bearing, a magnet and a nut with a snug one; motors, shafts and the rest with a sliding one. A press fit still shows a small gap, because printed holes come out smaller than drawn.

For a component that is already in place, move it where it belongs, select it and the part, and choose Modify → Cut and split → **Cut a seat for a component**, or press the same button in Properties. Only the walls that meet the component are cut. If a seat breaks out at the side of the part, [Print](#the-print-panel) marks the thin wall that is left.

**The seat goes along with its component.** Move the bearing or the motor inside the part, by hand or by number, and its seat is cut again where it stands now, in the same step for Undo. Move the part alone, or both together, and the seat stays as it is in the part. It also stays when you take the component out to look at it, and when the part was cut or reshaped after the seat was made; a message says so. To leave a seat where it is, select the component and switch off **Its seat goes along with it** in Properties. This works for seats cut with this version; older ones have to be cut once more.

### Printed parts for shafts and belts

| Part | Good to know |
|---|---|
| Belt pulley | For a toothed GT2 belt, a V-belt or a round belt, with a set screw in its hub. **Room in the grooves** (under More) lets the belt sit down into printed teeth. For two pulleys that turn together, take a [belt drive](#belt-and-chain-drives) instead; what is said there about thin teeth is true here too |
| Belt length | Type the teeth of both pulleys and the distance between the shafts. It answers with the belt to buy, and how far apart the shafts must be for that belt |
| Knob | Holds a nut pressed in from below, or sits on a shaft. No grips makes it round |
| Shaft collar | Closed with a slit and a screw, or held by a set screw |
| Shaft coupler | Joins two shafts, also of different thickness. The one that bends has slits; it takes up a small error between the shafts, not a large force |
| Hub with a flange | Holds a wheel or an arm with a ring of screws |
| Shaft to print | With six ribs, hexagonal, square, with one or two flats, or round. It has the plain size you type; give the hole the same size and shape, and the hole has the room. Printed lying it is much stronger, because the layers run along it. It then lies on a flat side, so a round or ribbed shaft is cut a little flat there |
| Hand crank | An arm for a shaft of any shape, and a knob that turns on a post. One M3 screw goes down the middle of the post: it holds the knob, and keeps the post from breaking off. The form says how long the screw is |
| Foot, handle, cable clip | Held with metric screws of the size you choose |

Give the shaft as you bought it, in millimetres. The hole is made larger by the fit. The shape of the shaft is under More: round, with one or two flats, hexagonal, square, with a key or with six ribs. The set screw presses on the flat.

### What to buy

![The parts list, with the bought parts in a table of their own](images/manual/to-buy.png)

Print → **Weight, time and parts list** keeps two tables: what you print, with its weight, and what you buy, counted by kind and size. Equal parts share a row: "Pipe clamp × 4" gives the size of one, and the weight and cost of all four. In the saved table each colour has its own row. Boards, belts, chains and metal springs are in it as well.

So is what goes into the printed parts and is not drawn as a part of its own: the magnets of a [case](#cases-that-close), a hose coupling or a [split model](#splitting-a-big-part), the bolts, nuts and washers of a [clamp](#pipe-clamps) for two pipes, the screws of a crank or a closed gearbox, steel pins cut to length. Set screws are listed for the hub of a gear, a pulley, a collar, a coupler or a knob, in the longest usual length that does not stand out. A [case for a board](#a-case-for-a-circuit-board) brings the screws for the posts and the lid, with a length that holds well and does not touch the end of its hole, or bolts and nuts when the posts are made for them. All of it belongs to the part it goes into: with a second clamp there are twice as many bolts, and with the clamp hidden there are none. Wood screws that hold something on a wall are not counted, as their length depends on the wall.

**Copy the table** copies both tables. The [assembly sheet](#the-assembly-sheet) lists the same things.

## Structure

![An I-beam with the load it carries](images/manual/beam.png)

Library → Structure holds shapes that are stiff for little plastic.

**Beam** has the sections I, L, T and U, round tube, box and solid. Type the length and the load, and the answer says whether it holds, how much it could carry, how far it bends, and the numbers of its section for your own sums: area, second moments and weight per metre. The load stands in the middle of a beam that rests on both ends; under More it can hang on the free end of a beam held at the other, and the material can be changed.

The answer is a rule-of-thumb check, not a proof. It counts a beam printed solid and lying down. It leaves out the weight of the beam itself, screw holes, knocks, warmth, and the slow sagging of plastic under a load that stays for weeks. Where someone could be hurt, test the printed part with far more than it will carry.

![A gusset between two faces of a bracket](images/manual/gusset.png)

| Shape | What it does |
|---|---|
| Profile bracket | A corner for two aluminium profiles of the same size, with holes for the screws that fit their slots |
| Gusset or rib | Stiffens an inner corner. Click one face of the corner, then the other. Several can stand in a row; under More the edge can be curved |
| Truss plate | A flat frame filled with triangles |
| Hollow out a plate | Cuts triangles (isogrid) or hexagons into a flat plate. The edges, the holes and everything that stands on the plate keep their material. The answer says how much lighter it is |

## Boards, displays and sensors

![The form of a board, with its case shown see-through](images/manual/boards.png)

Library → Boards and displays holds electronics: Raspberry Pi and Pico, Arduino, ESP32 and ESP8266 boards, displays, sensors, switches, sockets and more. Type a name in the search, or look through the list, and click the board. Each has its picture, drawn from its real sizes; rest the pointer on it to see it large. **Another board** in its form changes the choice.

Each device records its outline, mounting holes, and the position and size of its connectors, buttons, lights and screens. It also says where the dimensions come from. Entries marked ≈ are approximate, usually because clones from different sellers differ: measure your own board before you print. Open "Where these sizes come from" to read more.

At the top of the form, choose what to do with it:

| Choice | Result |
|---|---|
| Fit into selected | Select a hollow box you made. It gets mounting posts under the board's holes and openings in its walls for everything you ticked (connectors, buttons, lights, screens, card slots, sensor windows). With "Resize a plain box to fit" on, a plain box is first set to exactly the size the board needs. |
| Make a case | A new base and lid made for the device, laid out for printing, or assembled if you tick "Show assembled" |
| Board only | Just the board, to design around |

The board sits centred, with its long side along the box's X. Any warnings (a plug that will be hard to reach, a board that has to go in tilted) are listed under the button.

The board itself is a stand-in. It is left out when you export everything; hide or delete it if you no longer need it.

### Electronics and enclosures

![A USB-C opening shown see-through in the wall of a box](images/manual/opening.png)

The first two are in Library → Openings, the bar in Springs and bars, the outline in Boards and displays, and the plane in Modify → Cut and split:

- **Connector opening** cuts an opening for a USB-C, micro-USB, mini-USB, USB-A, HDMI, mini- or micro-HDMI, RJ45, SD, micro-SD, 3.5 mm audio or 5.5 mm barrel connector through a wall, with clearance round the plug. Press the crosshair beside Middle and click the wall: the part and the way through are set too.
- **Fan mount** cuts the air opening and four screw holes for a 25 to 140 mm fan, with a finger guard if you want one.
- **Bar along a path** makes a pipe, a handle, a rail or a seal, or cuts a channel: see [Bars along a path](#bars-along-a-path).
- **Board outline from KiCad** reads the outline of a circuit board from a KiCad `.kicad_pcb` file (its Edge.Cuts layer) as a plate, holes included, to build a case around. Outlines drawn inside a footprint and files from KiCad 5 are read too, and so are curves and polygons with rounded corners. Round edges stay within 0.02 mm.
- **Cut by a plane** cuts a part in two along a flat plane, to print a tall part as pieces.

### Caps for buttons and light pipes

![A case for an ESP32 board laid out to print: the base, the lid with three round holes, two button caps and a light pipe](images/manual/caps.png)

Without them a case has a plain opening over every button and lamp that points up: a button is then pressed with something thin, and a lamp is seen only from straight above. Tick **Caps for buttons, light pipes for lamps** in **Make a case** and the lid gets round holes, with a loose part for each:

- A **button cap** stands on the button and comes 1 mm out of the lid. It has 0.25 mm of room all round and moves with the button.
- A **light pipe** starts just above the lamp and ends level with the lid. Print it in a clear material, with every layer solid. It fits closely; a drop of glue holds it if it is loose.

Both have a collar that keeps them under the lid. To put the case together, turn the lid over, drop them into their holes, and lower the base with the board onto it. They print standing, as they are laid out, without supports; give small ones a brim.

Where neighbours are too close, as with two lamps 2 mm apart, the opening stays plain, and a line under the button says which and why. Buttons that are pressed from the side keep their opening in the wall. Nothing of this has been test-printed yet: print the lid and one cap first.

### Room for plugs

![A board in a case whose openings are as small as the connectors: what keeps each plug out is listed in Properties, and the see-through room for the plugs turns red where the wall is in the way](images/manual/plugs.png)

The metal end of a plug goes through a small opening, but the plastic body behind it does not. Then the wall holds the plug out by its own thickness, and the contacts may not meet. So **Make a case** and **Fit into selected** cut openings as large as the plug wherever the wall would do that, and make a low case as high as the plug needs. To have openings as small as the connectors, open **More** in the form and clear **Openings as large as the plugs**.

For a case you draw yourself, select the board. Its Properties say under **Room for plugs** what is in the way:

| It says | What to do |
|---|---|
| No opening, or one that is too small | **Cut openings for plugs** |
| Keeps the plug some millimetres out | The same, or make the wall thinner. Up to 1 mm is not reported: a plug still makes contact |
| Keeps fingers from the card | The same: the opening gets wide enough for two fingertips |
| Stands in front of it, where the cable goes | Move the part. Cutting makes a way through it |
| Leaves little above the pins | Only matters if you plug jumper leads onto the pins. Raise the lid or cut a window yourself |
| Is metal and that near it weakens the radio | Keep bearings, shafts, magnets and motors 10 mm away from the antenna. Plastic does not matter |

**Right-angled plugs** need less room in front of the case and more beside the connector. Choose under **Plugs** where the cable leaves them: up, down, left or right, as you look at the connector from outside with the top of the board up. The check, the openings and the room that is shown then follow that plug. The cases from the library are made for straight plugs: make the case assembled, select the board and cut the openings again. A wall close to the connector then gets a wide opening, because the plug and its cable lie inside the wall.

**Cut openings for plugs** cuts all of them at once, with 0.5 mm of room around each plug. Parts that are locked or not printed stay as they are. The openings are [pieces of the part](#changing-a-piece-of-a-combined-part): you can make one larger, move it or take it out.

**Show the room for plugs** adds a see-through part that goes with the board and is never printed or put on the shopping list. Build around it. With **Check for collisions** on, whatever reaches into it turns red.

The USB-C size is that of its standard. The other plugs have usual sizes, rounded up, and cables differ: measure yours if it is a thick one.

### Cables between boards

![The form of a cable, and the cable it will lay: from a board in a case round a wall to a second board](images/manual/cables.png)

To see where a cable will run and how long it has to be, click one board, Ctrl-click the other, and open Library → Boards and displays → **Cable…**. The cable is shown before you add it. It goes round everything that is visible and leaves each plug straight before it bends.

- **Begins at** and **Ends at** list the connectors of all boards. With the target button beside the list you can also click a connector in the view, or any other spot where the cable is fixed.
- **Plugs** says whether the plug is straight or right-angled, as in [Room for plugs](#room-for-plugs).
- **May go through**: if the only way is through a wall, the form names the part in the way. Select that part in the view, click **Take the selected**, and it gets a hole where the cable passes. Only printed parts that are not locked can be cut.
- Under **More**: the **Tightest bend** (4 times the thickness unless you enter your own; the maker of the cable may ask for more), the **Room around it**, and the colour.

The form shows the length from connector to connector, and the shortest cable to buy. Take a longer one if you want to open the case without unplugging it. Where there is too little room for the bend, the form and Properties say so: make room there, or use a thinner cable.

A cable is never printed. It is on the list of what to buy, and the collision check sees it. It does not follow when you move a board: select the cable and click **Lay again** in Properties. **Change…** opens the form with its ends and sizes. The plugs themselves are not drawn.

<!-- part: Containers and the house -->

## Boxes, bins and holders

Things for the house and the workshop, ready to size: boxes that close, bins that fill a drawer, and holders for what hangs on the wall. All of them are in [the Library](#the-library).

### Box with a lid

Library → Containers → **Box with a lid**, or the first card of the [start screen](#where-to-begin). It adds two parts: an open box, and a lid with a rim that drops inside the walls. The lid lies beside the box with its rim up, so both print without supports.

| Field | What it is |
|---|---|
| Width, Depth, Height | The outside of the box, without the lid |
| Wall | The thickness of the walls, the floor and the lid |
| Gap around the rim | Between the rim and the walls. Choose a [kind of fit](#fits), or type the number; give more for a lid that comes off easily |
| Rim of the lid (under More) | How far the rim reaches into the box |
| Lid on the box (under More) | Shows the lid in its place on the box. Leave it off for printing |

A wall too thick for the box, or a rim deeper than the box, is refused at its field with the largest number that works.

### Containers

![Six containers: a tray, two bins, a jar with its lid, a round sorter and a cup](images/manual/containers.png)

| Thing | What it is for |
|---|---|
| Tray with compartments | An open tray, divided into columns and rows |
| [Tray from a photo](#pockets-from-a-photo) | A pocket for each of your tools, in the shape of the tool |
| Stackable bin | Its foot stands in the top of the same bin below |
| Wall bin | A low front to reach in, and a back that hangs |
| Box with a sliding lid | The lid runs in two grooves |
| Jar with a screw lid | Round, with a coarse thread that prints without supports |
| Round sorter | Slices around the middle |
| Round or hexagonal cup | Round or with six sides |

For the wall bin, **Held by** decides how it hangs: not at all, by screws through its back, on screw heads (keyholes), or on an [openGrid](#storage-grids) board. The tray and the stackable bin can have a tab for a label, and they and the wall bin a slope at the front to sweep small things out. The gap around a lid or foot follows the [fits](#fits) of your printer.

### Cases that close

![An open case with three compartments, a handle and two lever latches](images/manual/case.png)

Library → Containers → **Case that closes** makes a box and a lid that stay together. A rim on the lid fits into the box, so the walls cannot slide apart.

| Choice | What you get |
|---|---|
| Lever latch | A lever and a hook. The lever goes past its dead point and pulls the lid down, so it stays shut by itself. |
| Snap latch | One bowed piece that clicks over a pin. The form tells how far it stretches. |
| Magnets | Disc magnets in the box and in the lid: in the two front corners with a hinge, in all four without one. Glue them in, and check which side attracts before you do. |
| Nothing | The rim alone holds the lid in place. |

![The form of a case, and its pieces laid out the way they print](images/manual/case-form.png)

1. Set the size. **Height, closed** is the whole case, and **Height of the lid** is the part of it that opens.
2. Choose what holds it shut, and a **Carrying handle** if you want one.
3. Under **More** are compartments with walls that lift out, a seal, holes for a padlock, steel rods in place of printed pins, and the number of latches.
4. The form shows the room inside and what you have to buy.
5. Press **Add case**. The pieces lie apart, each the way it prints best, without supports.

To see it move first, turn on **Put together, with joints** under More. Then the lid, latches and handle turn in the view, the button [Open lids and latches](#looking-inside) opens the case, and [Ready to print](#ready-to-print) finds nothing in the way but the latch as it springs over. Add it again with this off to print it.

Print the pieces, push the pins through the hinge, the latches and the handle, and lay the seal in the groove. Print latches and pins in PETG or another tough material: PLA gets loose under a steady pull. The seal is made for dust and splashes, not for water under pressure. Print a small case first to try the [fit](#fits) of pins and rim on your printer.

### Drawers

![Seven bins in a drawer, and the form with the drawer seen from above](images/manual/drawer.png)

Library → Containers → **Bins for a drawer** fills a drawer with loose bins that stand side by side, from edge to edge.

1. Measure the drawer **inside**, at its narrowest place, and type width, depth and the height of the bins.
2. Say how many bins stand side by side and front to back. All are equal at first.
3. Change them in the picture of the drawer, which shows it from above with its front at the bottom:
   - **Drag a wall** to make the bins on one side larger and on the other smaller. It moves in whole millimetres and jumps into line with other walls. Hold Ctrl for the places between.
   - **Click a bin** to choose it. Its width and depth can be typed below the picture.
   - The two buttons beside **Join** halve the chosen bin: two side by side, or one behind the other.
   - Click a bin and then others with Ctrl, and press **Join**. Bins that make a rectangle together become one.
   - **All equal** begins again.
4. Press **Add bins**.

The drawer stays full whatever you change. If you type another size of the drawer later, your bins grow or shrink with it. A new number of bins side by side or front to back makes all of them equal again. The form names bins that are too large for your printer: halve them.

Under **More** are a tab for a label, a slope to sweep small things out, the gap around each bin, and the wall. The bins appear as they stand in the drawer. To print them, choose Modify → Cut and split → [Put together, or lay out](#put-together-or-lay-out): they lie apart then, and the same command brings them back. Drawers are deep: print them in several goes if they do not all fit on the plate.

**A Gridfinity base for a drawer.** Library → Storage grids → **Base for a drawer** covers the floor with cells of 42 mm for [Gridfinity bins](#storage-grids). It fills what is left over at the edges with plain strips, so that nothing slides, and makes plates that your printer has room for. The strips are equal on both sides, or all at the right and the back.

![A base of four plates for a drawer of 400 by 300 mm](images/manual/drawer-base.png)

For assistants and build scripts the commands are `add_drawer_bins` and `add_drawer_base`.

### Numbers on bins and pieces

![Twelve bins of a drawer, each with its number, and the same names in the Parts panel](images/manual/numbers.png)

[Bins for a drawer](#drawers) and the pieces of a [split part](#splitting-a-big-part) carry a number in the view: "Bin 7" in the list is the one with a 7 on it. The number of what is selected is lit. View → **Show numbers of bins and pieces** turns them off.

### Pockets from a photo

![A photo of four tools on a sheet of paper, and the tray with their pockets](images/manual/traced-tray.png)

Library → Containers → **Tray from a photo** makes a tray in which each tool has a pocket of its own shape. The outlines come from a photo, and a sheet of paper in it gives the scale.

**Take the photo**

1. Lay a sheet of white paper, A4 or Letter, on a table that is darker than the paper. For large tools take A3 or Tabloid.
2. Lay the tools on it the way they should lie in the tray, with about a centimetre between them. Keep them off the edges of the paper.
3. Stand where your light comes from several sides, a window on a cloudy day for example, without flash. Hard shadows are taken for a part of the tool.
4. Hold the camera high and level above the middle of the sheet, and zoom in. All four corners must be in the picture.

**Make the tray**

1. Choose the photo, or drop it on the window. JPEG, PNG and WebP can be read. Photos in the HEIC format of an iPhone have to be saved as JPEG first.
2. Choose the **Sheet of paper**. The photo shows its four corners and an outline around each tool, and the view shows the tray.
3. Put right what was found wrongly:
   - **A corner beside the paper**: drag it. A small window shows the place enlarged. With the keyboard, choose the corner with Tab and move it with the arrow keys. **Find the sheet** looks for it again.
   - **Something that should have no pocket**: click it. Click again to take it back.
   - **A part of a tool is missing**, as happens with bright metal: raise the **Sensitivity**.
   - **A shadow has become a part of the tool**: lower it, or take the photo again in softer light.
4. Compare the sizes in the form with one tool that you measure. Then set the **Room round each tool** and the **Depth of the pockets**. Half the thickness of a tool is a good depth.
5. Press **Add tray**.

Under **More** are the places for fingers, the floor, what stays around the pockets, and the width and depth of the whole tray, to fill a drawer for example. **What is made** can also be loose shapes instead of a tray. Place them in any part, and [cut them out](#combining-parts) of it.

Thick tools come out larger than they are, because their upper edge is nearer to the camera than the paper. A tool 20 mm thick looks about 2 % larger from one metre away, and 7 % larger from 30 cm. If a pocket is too roomy, take the photo from farther away.

This has been tried with painted test photos and with photos of single tools, and no tray has been printed yet. Before you print a large one, print the outlines of it: set the depth of the pockets and the floor to 1 mm, and lay the tools in.

For assistants and build scripts the command is `add_traced_tray`.

### Hooks and holders

![A hook, pegs, a tool rack, a bit holder, a ring, a cradle, a housing and a light channel](images/manual/holders.png)

| Thing | What it holds |
|---|---|
| Hook | Bags, cables, headphones. It prints on its side, so that the load does not pull its layers apart. |
| Pegs or fork | Tools with a head, rolls, headphones |
| Tool rack | Screwdrivers and pliers in a row of holes, open at the front if you like |
| Bit holder | Hexagon bits in rows of pockets |
| Battery holder | AA, AAA, C, D or 18650 cells |
| Ring for a bottle or lamp | A bottle, can, torch or lamp |
| [Pipe clamp](#pipe-clamps) | Pipes on a wall, or two pipes to each other |
| Clip for a tube or handle | Springs open and holds a round thing |
| Cradle for electronics | A phone, a remote control or a power supply, with an opening for its cable |
| Cable comb | Cables side by side |
| Housing for a round gauge | A thermometer or hygrometer that is pushed in from the front |
| Housing for a display | A small panel display. Boards with known sizes are better served by [a case](#boards-displays-and-sensors). |
| Holder for a roll | Wire, tape or ribbon |
| LED strip channel | A stick-on light strip, flat or in a corner, with a cover that slides in and spreads the light. Print the cover white or clear. |

Measure what goes in and type that size: the space around it is added by the form. Hooks, pegs, racks, rings, clips, cradles and holders for bits and batteries hang on screws, on keyholes or on [openGrid](#storage-grids). Printed holders creep under a steady load, and more so when they are warm. Try a heavy load on a test print first.

### Storage grids

![An openGrid board with four snaps, and a Gridfinity base plate with two bins](images/manual/storage-grids.png)

Two open systems are built in, by the sizes their makers have published. Parts from here fit parts of the same system made by others.

| System | Pieces here |
|---|---|
| openGrid, for walls and the undersides of tables, 28 mm tiles | Board, full or lite. Snap with a head, which clicks into a tile. Anything held by **openGrid** slides onto such a head. |
| Gridfinity, for drawers and tables, 42 mm cells | Base plate, with or without magnets. Bin in steps of 7 mm height, with compartments, a tab for a label and a slope inside. |

To hang a holder on openGrid: print a board, press a snap with a head into the tiles behind the holder, and slide the holder down onto the heads.

openGrid is a design by David D, licensed CC BY 4.0. Gridfinity is a design by Zack Freedman, under the MIT licence. Name them when you share what you make with it.

The containers, holders and grid pieces are worked out from their sizes and checked as closed solids. They have not been test-printed for this version: print one bin, one snap or one clip first, before you print twenty.

## Hoses and pipes

Connections for a hose you have measured, and clamps for pipes. They are in [the Library](#the-library) under Hoses and nozzles, and Hooks and holders.

### Nozzles and adapters

![A flat nozzle, a branch and the two halves of a coupling](images/manual/hoses.png)

Library → **Hoses and nozzles** makes parts for round hoses: of a vacuum cleaner, a dust collector, a pump or a fan.

| Thing | What it is |
|---|---|
| Nozzle or adapter | One end fits the hose. The other is round, oval, a flat slot, or fits a second hose. |
| Hose branch | Joins one hose to two. |
| Quick coupling with magnets | Two halves, one for each hose. Magnets pull them together, and a ring keeps them in line. |
| [Barbed fitting](#barbed-fittings) | For soft hoses: ridges that the hose is pushed over. |
| Test rings for a hose | Six short rings with more and more room, to find the one that fits. |

Hoses of the same name differ by a millimetre, so begin with the hose you have:

1. Choose whether the part goes over the hose or into it. Measure the outside of the hose for the first, the inside for the second.
2. Add the **test rings** and print them. Each has 0.1 mm more room per side than the one before, and one notch more.
3. Take the ring that goes on firmly by hand. The form tells the number that belongs to its notches.
4. Open the nozzle, the branch or the coupling, and type that number at **Room around the hose** under More.
5. Choose the mouth and its size. The sizes are those of the opening inside.

![The form of a nozzle, with the size of its openings](images/manual/nozzle-form.png)

The wall has the same thickness all the way, and the inside has no steps for dust to catch on, apart from the one that stops the hose. The form shows how large the openings are. If the mouth is narrower than the hose, the air gets faster there, but less of it comes through: good for a crevice, not for moving a lot of dust.

**Bent by** leans the mouth to one side. Up to about 30° the nozzle still prints without supports, but a wide mouth makes it long. If it needs supports, the form says so. Everything else here prints standing, as it is added, without supports.

Under More, **Stays on by** offers a slight taper, which jams the hose as you push it on, and for a nozzle over the hose a hole for an M3 screw. **Length from hose to mouth** is as short as prints well until you type a longer one.

For the coupling the form lists the magnets to buy. Before you glue them in, check that those of the two halves attract each other. The magnets hold the coupling against its own weight and a light pull; for a heavy hose take more or larger ones.

### Barbed fittings

![Four barbed fittings: a joiner, a branch, one with a pipe thread and a plug](images/manual/barbs.png)

Library → Hoses and nozzles → **Barbed fitting** is for soft hoses: silicone, PVC, garden hose, drip lines. You push the hose over the ridges, and they keep it from slipping off.

1. Measure the **inside** of the hose and type it at **Inside of the hose**. The smallest hose is about 6 mm inside with the usual wall.
2. Choose the **Other end**: a second hose of any size, two more hoses, a pipe thread, or closed.
3. Print one and try it. If it is too hard to push on, lower **Ridges stand out by** under More; if the hose slips, raise it, or take more ridges.

| Other end | What you get |
|---|---|
| A second hose | A joiner. It can lead to another size, and **Bent by** makes a corner of it; beyond about 30° that needs supports. |
| Two more hoses | A branch. The three hoses may all be different. |
| A pipe thread | A straight thread, G 1/8 to G 1, or the American garden hose thread, with a hexagon for a spanner. It seals with a flat washer on the face of the hexagon, not in the thread. |
| Closed | A plug. |

The form shows how wide the narrowest place is. It is always narrower than the hose, because the wall goes inside.

The fitting stands on its tip, which is small: turn on a brim in the slicer. Print it with thick walls and slowly, so that it is tight and does not break between the layers. Warm water makes the hose soft enough to push on. Put a hose clamp behind the ridges. On an end that leans, the undersides of the ridges can come out a little rough.

These fittings are worked out from their sizes and have not been tried under pressure. Use them for drains, drip lines, pumps of an aquarium and air, not on the mains, and not for drinking water.

### Pipe clamps

![A clamp for three pipes laid out to print, and a closed one that joins two pipes crosswise](images/manual/clamps.png)

Library → Hooks and holders → **Pipe clamp** makes halves that screws close around a pipe, a tube or a bar.

1. Measure the outside of the pipe and type it at **Outside of the pipe**.
2. Choose what the clamp does:
   - **Holds pipes on a wall**: a base and a cap, for up to eight pipes side by side. The screws go through both, into the wall.
   - **Joins two pipes**: four halves on four bolts. The second pipe can have another size, and runs beside the first or across it.
3. Choose the screw. The form shows how much a screw has to go through, and for two pipes it lists the bolts, nuts and washers to buy.
4. Press **Add clamp**. The halves lie flat, as they print. Modify → Cut and split → [Put together, or lay out](#put-together-or-lay-out) closes the clamp, and lays it out again.

The halves do not meet: **Gap to close** under More is what the screws have to squeeze the pipe with. Tighten all of them in turn, a little each time, until the pipe no longer slips. For a smooth pipe, or one that hums, put a strip of rubber around it and type its thickness at **Rubber around the pipe**.

The clamps are worked out from their sizes and have not been load-tested. Do not hang anything from them that could hurt someone if it fell, and use PETG or ASA near warm pipes: PLA goes soft at about 55 °C.

<!-- part: Test -->

## Motion and fit

Select a part and choose Modify → Joint → **Add hinge** or **Add slider**. In Properties you can set the axis, the pivot point, limits and the current position.

Then go to **Test** at the top of the window, or press Ctrl+2. Its panel has, one under the other:

![The Test step: play, what the checks found, and what else to try](images/manual/test.png)

- **What moves.** Play, a switch for collisions, and a slider for every joint.
- **What the checks found.** Whether parts run into each other anywhere on their way, whether parts that move would print joined together, and whether the [fits](#fits) suit your printer. These are the same checks that the Print step counts; here each can be shown, mended or accepted as well.
- **Links.** With two joints or more: which joint follows which, and how fast.
- **Try more.** Space for a fit, gaps, tolerances, heat, the load on gears, and [does it run?](#does-it-run)

To keep the panel in sight also in the other steps, tick View → Panels → Motion and fit → Show in every step. One that floats or has a window of its own always stays.

**A part that moves in two ways.** A key turns and is then pushed in; a drawer slides and its handle turns with it. Give the part its first joint, then press **Add hinge** or **Add slider** under it in Properties. The joints are numbered, each has its own axis, limits and position, and each can follow a link of its own. The later ones carry the earlier ones along.

**Play** at the top moves the chosen joint; limited joints swing back and forth. It stays in its place while things move, so it is easy to stop at the right moment. Below it, every joint has a slider.

With **Check for collisions** on, any material two parts share is tinted red in the views, and the mark beside the switch turns from a green tick to a red sign. Which parts they are, where they meet and by how much is written in [the terminal](#the-terminal).

### Move along a curve

![The form Move along a curve: up, wait, down, wait](images/manual/curve.png)

Some parts have to wait, rise twice in a turn, or fall more slowly than they rise. Modify → Joint → Move along a curve… makes one joint follow another in any such way, as a cam would:

1. **When this turns**: the joint that leads. It has to be a hinge.
2. **This follows**: the joint that is moved.
3. **Motion over one turn**: each line is an angle of the first joint and where the second one stands there. The same value twice makes it wait. The drawing shows the whole turn as you type, and the last point leads back to the first.
4. **Between the points**: rest at each point, as at the top and the foot of a cam; pass smoothly; or move evenly.
5. Press **Link**, then Play in the Test step to watch it.

This curve describes the movement only, for any two joints. To get the cam that makes such a movement, use the next form.

### Attached parts and ball joints

A part can be attached to another, so that it follows that part's joint and those of the parts above it: a foot follows its shin, the shin its thigh. Dragging a part also moves what is attached to it. Attached parts are not reported as colliding with each other. Modify → Joint → Attach to a part does this for the selected parts; with several parts selected, the first stays and the others follow it. Choose None under Follow to let them go.

Modify → Joint → Ball joint adds a ball on a stem to the first selected part and cuts its socket into the second. The ball starts in the side of the socket's part that faces the other one, with a stem long enough to reach. The form says how far the joint will tilt and how firmly it snaps in.

### Does it run?

![A gear with a wound clock spring while the run is shown, and the line of its speed](images/manual/run.png)

A mechanism can turn freely on the screen and still stand still on the table, because friction eats what the spring gives. This check lets it go and tells you before you print.

**First let a spring push it.** Select the part that turns or slides, and in Properties → Joint press **Let a spring push it…** (also under Modify → Joint).

![The form that lets a spring push a joint](images/manual/run-spring.png)

- **Spring**: a spring from the [Library](#springs), standing where it belongs. A clock or torsion spring has to lie on the axis of the hinge; a coil has to point along the slider. From then on the spring is drawn wound or pushed together as the joint moves. The end it is made from stays with the part it is attached to: the bottom of a coil, the hub of a clock spring, the block of a leaf.
- **None**, for a spring you drew yourself or buy: type its **stiffness** instead. Tick **Unwinds forwards** when the spring is let go as the joint counts up. **Its room**, under More, says where the drawn spring is around the axis, so that [Print](#ready-to-print) does not call its turns a collision.
- **Wound already**: how far the spring is wound while the joint stands at 0.

The spring is then listed under the joint with how far it is wound now and how hard it pushes. The pencil changes it, the bin takes it off.

**Then ask.** Test → **Does it run?…**, or the button of that name in Properties and in the Test step. The answer comes by itself and follows what you change:

| Field | What it means |
|---|---|
| What moves first | The joint that all others follow. The one with the spring is chosen already. |
| Wound at the start | Automatic is as far as the spring was made for |
| Steady push | A motor or a hand, as well as the spring or instead of it: N·mm on a hinge, N on a slider |
| Friction | Automatic is what you [measured](#test-prints) for the material, or 0.3 for dry plastic. About 0.15 with grease |
| Wheels | Wheels that roll on the table and carry everything. Select them and press the button. Their diameter is measured. |
| Under More | Which way is down when it is used, where the joint is stopped, how long to look, and [what a real one did](#compare-with-a-real-one) |

**What the answer says**

- **Whether it runs and for how long**, and the same with less and with more friction than you expect. When the two are far apart, print a test of the bearings first.
- **The line of its speed**. Rest the pointer on it for the numbers. A line that falls slowly is a clockwork that holds its pace; waves are a wheel that swings to and fro on its spring.
- **Show it running** moves the parts in the views as fast as they will really go, then puts them back. Very short runs are shown slower, and it says so. Pause in the Test step stops it too.
- **At its hardest point the push is … times what it needs.** Below 1.5 a little dirt or a tight hole stops it.
- **The push goes into**: teeth, bearings, cams, the knocks of an anchor, rolling. The top line is where a change helps most.
- **Part by part**: how fast each part gets, and what its bearing costs.

**What it counts and what it does not.** All visible parts are weighed, with walls and infill as they are usually printed. The friction in the teeth, bearings, cams and wheels is added up, and the size of each bearing is measured on the parts. A bearing that is not found is said, and a pin of 6 mm is taken for it. An anchor gives nothing back when it knocks. Crooked shafts, air, stiff plastic and springs that got weak are not counted. The formulas are checked against motions with known answers, but not yet against printed mechanisms: take the times as about right, and the comparison of two designs as the better part of the answer.

#### Compare with a real one

Printed it? Wind it as far as the form says, let it go, and measure how far it goes and for how long. Type both under **More**: **A real one went** (mm on the table when it has wheels, else turns, or mm of a slider) and **A real one ran for**.

The app looks for the friction that explains the distance. Then it uses the time as a check: when the time fits as well, the calculation describes your mechanism. When it does not, something else is at work, and it says so. The distance matters more than the time. A clockwork with an anchor keeps nearly the same pace whatever its friction is, but goes less far.

**Use this for … from now on** keeps the friction for that material.

For assistants and build scripts the commands are `attach_spring`, `detach_spring` and `run_mechanism`.

### Fits

A fit is how tightly one thing sits in another: a lid in its box, a pin in its hinge, a bolt in its hole, a tooth between two teeth. The gap it needs depends on the printer and on the material, so you choose the fit by name and the app works out the number.

| Fit | What it is for | Gap on each side* |
|---|---|---|
| Press | Pushed in with force, stays | 0.05 mm |
| Snug | Goes in by hand, does not rattle; gear teeth | 0.10 mm |
| Sliding | Moves freely with little play | 0.20 mm |
| Loose | Drops in, with visible play | 0.30 mm |
| Printed together | Two parts printed one inside the other that must come free | 0.30 mm |

\* With a 0.4 mm nozzle, 0.2 mm layers and PLA. A wider nozzle, a thicker layer, or PETG, ABS and nylon need more. These numbers are good starting points, not promises: printers differ. The [test piece](#the-fit-test-piece) tells you about yours.

**While you design.** Every form that asks for a gap has a list of fits with the number beside it. Choose a fit and the number follows the printer set in the Print panel. Type a number and the list says **Own number**: the app keeps exactly that.

![A form with a kind of fit and its number](images/manual/fit-form.png)

**Afterwards.** The design remembers which fit each place has. Select a part and Properties lists its **Fits**, where you can choose another or type a number. For the hole of a gear, type the diameter of the shaft you have: the hole is then drawn that much larger, with a little extra for small holes, which always come out too small.

**Another printer or material.** Changing the printer, nozzle, layer or material never changes your parts. It runs the checks again, and **Fits suit this printer and material** lists every gap that should be different. **Show** goes to the part. **Adjust** sets the gap, and one Ctrl+Z takes it back. A number you typed is marked as yours and is never changed by **Adjust** for all of them, only by its own button.

![The Print panel after changing to a wider nozzle: gaps that are now too small, each with Adjust](images/manual/fits.png)

What the app cannot adjust, and says so:

- A part that you changed after it was made, for example in Edit mode. Making it anew would undo your changes.
- Imported parts and other plain solids. Nobody wrote down what gaps they have, so the check counts them as not known instead of calling them good.
- Cases, ratchets and cams made from the Library. Make them again with another number.

**Shrinkage.** ABS, nylon and polypropylene get clearly smaller as they cool. The design keeps its true sizes. When such a material is used, the Print panel says by how much to scale up in the slicer. Do it in one place only: many slicers already correct it in the settings of the filament.

### The fit test piece

Half an hour of printing tells you more than any table. Library → Test pieces → Fit test piece adds a plate with pins standing in holes, slots along the edge, and a loose tongue. The gaps go from 0.10 to 0.50 mm. The number beside each is its gap in hundredths of a millimetre: 25 means 0.25 mm on each side.

![The fit test piece](images/manual/fit-test.png)

1. Set nozzle, layer height and material in the Print panel to what you will use.
2. Print all three parts as they lie, without supports. The checks warn that the narrowest pins may fuse. That is what the piece is for: press **They may join**.
3. Turn each pin by its flat head with your fingers. Those with the smallest gaps will be stuck; break none by force.
4. Slide the tongue into the slots, from 50 downwards, until it no longer moves freely.
5. Find the smallest number where both the pin turns and the tongue slides.
6. In Settings → Printer, under **Your printer**, press that number at **Smallest that moves**.

![Your own correction in Settings, Printer](images/manual/fit-settings.png)

The app works out your **Own correction** from it and adds it to every fit from then on. It is minus for a printer that is more exact than most. You can also type it. Print the piece again when you change to a material that behaves differently: there is one correction, not one for each material.

The holes are a little wider at the very bottom, so that a first layer pressed wide does not hold the pins. If your own parts stick only at the first layer, cure that in the slicer (elephant foot compensation) and not with a larger gap everywhere.

### Tolerance stack

![Sizes that follow each other, and the gap that is left at worst](images/manual/stack.png)

A gear, a bearing and a washer sit between two walls. Each comes out a little too large or too small. Is there always a gap left? Test → Will it add up… tells you.

Give each size a line. **Room** makes the space; everything that goes into it **Fills** it. The two smaller numbers say how much larger and how much smaller that size can come out. Until you type them, they are what your nozzle usually manages, half the width of a line and a little more for sizes over 100 mm. That is an estimate from common practice: measure a few of your own prints and type what you find. For bought parts, type what the maker says.

The crosshair measures a size in the views: click one face, then the other. The two must be parallel.

- **At worst** is the gap when every size is off the wrong way. If that is above 0, it always fits.
- **As a rule** is the gap for about 997 of 1000 sets, if the sizes are off independently of each other. When more sets than that miss the gap you want, the answer says about how many in a thousand. A printer is often off the same way every time, so do not lean on it too much for parts from one machine.

The answer also names the size that adds most to the uncertainty. That is the one worth printing more exactly, or measuring.

### Near something hot

![A motor at 80 °C, and the two parts beside it that would get soft](images/manual/heat.png)

PLA gets soft at about 55 °C, PETG at about 75 °C. A motor, a lamp, a heat sink or a power chip can be hotter than that. Test → Near something hot… finds the printed parts that stand too close.

1. **Gets hot**: choose the part, or click it with the crosshair.
2. For a board from the library, **Which of it** takes one component instead of the whole board. For a chip that is not in the list, tick **Only this place** and click it on the board.
3. **How hot**: the hottest its surface gets. Measure it, or look in its data sheet.
4. **Keep away**: how far parts that do not stand this temperature have to stay. With 0, only what touches it is found.

The table lists every printed part within that distance, with its material, the temperature at which this material starts to give way, and what that means here. "Close to its limit" is less than 15 °C of room: under steady load plastic gives way slowly before it gets soft. Below it are materials that would hold. Parts without a material of their own count as the one under More.

This compares a distance and a material, nothing else. It does not work out how warm the air gets: in a closed case that can be more than you think, so leave openings above whatever is hot.

### Test prints

![The test strip, and what it measured beside what was calculated](images/manual/test-prints.png)

Springs, strength and [Does it run?](#does-it-run) are calculated with usual values for each material. Yours can differ by a third, from the brand, the temperature and the dampness of the roll. Three small prints replace those guesses with your own numbers. They need a ruler and a kitchen or luggage scale. The pieces are in Library → Test pieces:

| Piece | What you do | What it tells |
|---|---|---|
| **Bend test strip** | Hold the pad on a table so that the strip stands out over the edge. Hang a weight in the hole and measure how far the end goes down. | How stiff the material is, for springs and for what sags |
| **Break test bars** | Hold the foot, hook a luggage scale in the hole, and pull slowly to the side the bar is thin, until it breaks. One bar is printed lying, one standing. | How strong it is along the layers and between them |
| **Slide test** | Lay the rail on its wide side and the block on it with a coin on top. Raise one end slowly while you tap the table, until the block slides. | The friction |

![The three test pieces](images/manual/test-pieces.png)

**Print them** with 100 % infill, as they lie, without supports, in the material and with the settings you use. With less infill they come out softer and weaker than the material is. Wear glasses for the break test: pieces can fly.

**Then compare.** Test → **Compare with a test print…**

1. Choose the **test** and the **material**. The answer says which weight to take and what to expect.
2. Tick the field of what you measured and type it. For the strip that is the *difference* with and without the weight. For the bars it is the most the scale showed.
3. Under **More**, type the **real thickness** if you have calipers. A tenth of a millimetre on a 3 mm strip changes the stiffness by 10 %, so this helps most.
4. The table shows calculated and measured side by side, and how far off the result can be. Within that it says **As calculated**, and there is nothing to change.
5. Otherwise press **Use this for … from now on**.

From then on every calculation on this computer uses your value: springs, stress and sag, teeth, and whether a mechanism runs. Assistants and build scripts use it too. Settings → Printer lists what you measured under **Measured by you**, with the usual value beside it and a bin to go back. Your projects are not changed.

Something far from the calculation cannot be kept. The usual reasons are grams mixed up with ounces, a piece that was not printed solid, or a strip bent so far that it hangs. Soft materials such as TPU get a shorter strip, and no break test, because they bend round without breaking.

**Any printed spring** can be compared as well. Select it, open the same form, and type the weight and how far it moved. For a clock or torsion spring, also type how far from its axis the weight pulls.

What this does not cover: heat, years under load, and other settings of the slicer. Print the pieces again when you change the material's brand or its temperature.

For assistants and build scripts the commands are `add_test_print` and `compare_test_print`. They calculate only. Keeping a value is left to you, in the window.

<!-- part: Materials and strength -->

## Materials and strength

### Materials

![The Materials step: filaments, and the selected gear](images/manual/materials.png)

Choose **Materials** at the top, or press Ctrl+3. The list shows what the design is made of. Each row is a **filament**: a colour and a material, as on the spool, with what is made of it.

1. Select one part or several, in the view or in the Parts list.
2. Click a row. The selected parts are made of it from now on.

**New filament** adds a row in a colour that is not there yet. Selected parts get it at once; without a selection it waits in the list.

Below the list stands the filament that is lit, with its colour and material. **A change there goes to everything made of it**: to print all black parts in white, click the black row and pick another colour. Painted surfaces of that filament change too. Ctrl+Z takes it back.

Under that is what the material can do: the pull at which it breaks, its stiffness, and the heat at which it softens. The list covers common filaments, resins and powder-bed nylons. A part without a choice says "(as set)": it is taken to be what the Print step says is in the printer.

#### Single surfaces in another filament

![A box and a block with painted surfaces; the top of the block is lit before the click](images/manual/surfaces.png)

For a label, a soft grip or a coloured lid on one part:

1. Choose **Surfaces** above the list.
2. Click a filament, or make a **New filament**.
3. Point at a surface in the view. It lights up in that colour, all of it up to its edges. Click to paint it, and go on with the next.
4. Press Esc when done, or choose **Whole parts**.

**As the part**, the first row, takes the paint off again. A locked part must be unlocked first.

The paint stays on its surface when the part is moved, turned or changed. If a change takes the surface away, a line under the list says so, and **Forget it** clears it.

Painted surfaces go into 3MF files, slicer projects, GLB and Blender. STL, OBJ, PLY and STEP have no place for them, and the Export window says so. **Strength** takes the whole part to be of its own material.

#### Which material?

**Recommend a material…** asks what the part has to stand, sun, heat, bending or food, and names the best ones first.

Colours and materials go into 3MF files and slicer projects, so each part comes out of its own spool. Bought parts are not printed and have no filament.

### Strength

![A bracket held at its back and pushed at its end, coloured by how much of its strength is used](images/manual/strength.png)

Choose **Strength** at the top, press Ctrl+4, or use Test → Check strength. It answers one question: does this part hold? It calculates on the real shape, so it works for brackets, hooks and housings as well as for plain bars.

1. Choose the part. The selected one is filled in.
2. **Held**: press the crosshair and click the faces that cannot move, where the part is screwed, glued or clamped. Click a face again to let it go, and press Esc when done. The button beside it chooses the outermost face on one side without a click in the view.
3. **Load**: a force in newtons (10 N is about the weight of 1 kg), a pressure, or the part's own weight.
4. **Pushed**: click the faces the load lies on. The force is shared by all of them and goes straight into the face, unless you choose a **Direction**.
5. **Load lasts**: a short while, for weeks, or over and over. Plastic takes much less of a load that stays or keeps coming back. See [How long and how warm](#how-long-and-how-warm).
6. **Material** is the part's own, or the one in the Print panel. **Gets as warm as** is the warmest the part will ever be. Under More are the walls, the infill, and which way is up on the printer.
7. Press **Check**. A second or two is usual. A longer one shows how far it is and can be cancelled, and you can go on working meanwhile.

The answer says how many times this load the part takes (two or more counts as strong enough), how far it bends, and whether the plastic or the bond between its layers gives way first. It says what to do about it: turn the part on the printer, make it thicker at the weakest place, or fill it more. **Show** changes the colours in the views:

| Show | The colours |
|---|---|
| Load | How much of the strength is used, from blue to red. The ring marks the weakest place. |
| Bending | How far each place moves. The shape is drawn bent, many times larger than it really is; the legend says how many. |
| Idle | Blue where the plastic carries next to nothing. That is where a part can be made lighter. The app never takes material away by itself. |

![The same bracket with its bending drawn larger](images/manual/strength-bend.png)

#### How long and how warm

| Load lasts | Counted | For |
|---|---|---|
| A short while | All of the strength | A load that comes once or now and then, for minutes |
| For weeks | Half of it | Shelves, hooks, clamps. Plastic creeps under a steady load. Half is a rule of thumb, not a measured number. |
| Over and over | A tenth of it | Springs, levers, wheels, up to millions of times. Small cracks grow. Tests with printed PLA found about a tenth left after two million loads; other plastics kept between 7 and 25 %. |

With **Gets as warm as** the card compares your temperature with the one at which the material gets soft. Within 15 °C of it you are warned. Above it the card says that the part does not hold, whatever the other numbers say. A closed car in the sun reaches 60 to 80 °C, which is too much for PLA. The warning comes at once, without a new check. The numbers themselves stay those of a room: plastic gets weaker and softer long before it gives way, so leave a larger margin when it is warm.

#### In another material

![The answer for a load that stays for weeks at 50 °C, and the list of other materials that would hold](images/manual/strength-others.png)

Open **In another material** under the answer to see the same part under the same load in the other materials printed the same way: how many times the load it takes, how far it bends and what it weighs. What holds comes first, the cheapest at the top, and then the rest, the strongest first. Materials that get soft at your temperature are left out. Point at a name for its full name and the price of the plastic. Click it to check the part with it; the part keeps its own material until you change that under [Materials](#materials-and-strength).

When you change the part or the load, the colours go and the old numbers stay, marked as old, so that you can compare. The faces are found again on the changed part: press **Check again**. If the part no longer has one of them, the card says which.

Things to know:

- It is an estimate for comparing designs. Compared with textbook formulas for beams and bars it bends within about 1.5 % of them, and the stress away from the ends is within 1 %. In a wall that is modelled at an angle the bricks make steps; with usual detail the stress shown there is within about 6 %. Where fewer than four bricks lie across such a wall it can be 10 to 20 % too low: choose fine detail. At the edge of a small hole it is about 6 % too low. A print differs more than that from its neighbour: count on a margin.
- **Sharp inner corners** are weaker than shown. The real peak there grows the sharper the corner is, and the small bricks of the calculation cannot show it. Round them.
- Right at the edge of a held face the stress depends on how the part is really fastened. It is left out of the weakest place, and the card says so.
- Narrow gaps, such as between a gear and its axle printed in one piece, are often finer than the bricks. The part is then worked out a second time with those gaps wide open, and the card shows the worse numbers and says so. When the answer is still in doubt or close to the limit, it is worked out once more with the smallest bricks. That can take half a minute.
- **Looks strong enough, but this cannot be relied on** appears when even that does not settle it, because the bricks are too large for the shape. It names the reason: narrow gaps, whose two sides the bricks join into one; a thin wall or arm that carries load; or an answer that still changes with the size of the bricks. Choose fine detail under More. If that does not help, check the arm of a clip as a part of its own, or use the quick estimate.
- Pieces that hang together with nothing that is held are left out, and the card says how many.
- It does not know knocks, wear, sunlight or damp. Long and repeated loads are counted with the rough shares above, and heat only as a warning. It does not see thin parts buckle.

Do not rely on it for anything where a failure could hurt someone.

**Quick estimate**, at the top of the card, uses beam formulas instead of faces. It is instant, and right for long, plain parts: choose how the part is loaded (pulled, pressed, or bent as a beam), the force and the direction. It also says when a pressed bar would buckle, and by how much more infill, thicker walls or another material would help. Directions are the part's own X, Y and Z, before any rotation.

### What it costs

Print → Weight, time and parts list also adds up the price: the plastic, the electricity and what has to be bought. Materials start with typical prices in US dollars. Open **Prices** under More to type your own price for a kilogram, another currency, the price of a kilowatt hour, and what bought parts cost. What has no price is named and not counted. The app remembers your prices.

**Save as table…** writes the whole list as a CSV file that spreadsheets open. What has no price stands in the last row. With the app in Russian, numbers are written with a comma and semicolons separate the columns, as spreadsheets set to Russian expect.

<!-- part: Print and export -->

## Ready to print

The last of the steps at the top, **Print**, always says how the design stands:

| It says | Colour | It means |
|---|---|---|
| Nothing to print | Grey | There are no parts, or all are hidden |
| Print · checking… | Grey, turning | The checks are still running |
| Print · 2 to fix | Amber or red | That many problems were found. Red: the print would fail. |
| Ready to print | Green | **All** checks passed on the design exactly as it is now |

Any change takes the green away until the checks have run again. They start by themselves a few seconds after your last change, and at once when the Print panel is open. You can go on working meanwhile.

### The Print panel

Click the step, or press Ctrl+P. Like every panel it can be [moved, floated or folded](#arranging-the-window).

![The Print panel with two things to fix](images/manual/print.png)

**Printer** is the largest size your printer can build. Pick it from the list or type the three sizes below it. The plate in the views is drawn at that size. **Nozzle** decides how thin a wall and how narrow a gap can be printed. **Material** and **Layer** decide, with the nozzle, how much room the [fits](#fits) in the design need; a part that has a material of its own keeps it. **Purge tower** keeps a corner free when parts in several colours are [laid out](#more-than-one-plate). The app remembers all of them.

The panel then shows the estimated weight and time, the button that opens your slicer, **Export…** for [every other file](#exporting), and the seven checks. What would spoil the print stands first, then what would keep the thing from working:

| Check | What it looks for | What you can do |
|---|---|---|
| Every part is watertight | Parts that are not closed solids | Leave the part out, or let the slicer mend it |
| Fits on the plate | Parts larger than the printer, or over the edge of the plate | Move to the middle, lay out side by side, or [split it](#splitting-a-big-part) |
| Nothing collides when it moves | Parts that run into each other anywhere on the way of a joint, with everything linked to it moving along | Go to that position and look, or say that they are meant to touch |
| Moving parts have room | Parts on a joint that touch, and any two parts so close that they would fuse | Move them apart, or let them join |
| Nothing starts in mid-air | Places that would begin printing with nothing under them | Put the part on the plate, or print with supports |
| Walls are at least 0.8 mm | Walls thinner than two lines of the nozzle | Make the wall thicker (for hollow parts), or print it anyway |
| Fits suit this printer and material | [Fits](#fits) with too little or too much room for the printer, layer and material chosen above | Adjust them, or keep them as they are |

Every problem has a **Show** button. It selects the part, moves the view to it, and rings the places in red.

![Show has gone to the lid and ringed the place where it starts in mid-air](images/manual/print-show.png)

**Move it there**, at a collision, turns the joint to where it is worst. What the two parts share is red.

![Move it there has turned the arm into the stop](images/manual/print-motion.png)

Accepted problems stay in the list, in grey, and no longer count. **Count it again** takes that back. If an accepted problem gets worse, for example a wall becomes thinner still, it counts again by itself. What you accept is kept until the project is closed.

Things to know:

- Every joint that does not follow another is moved through its limits, one after the other. A hinge without limits makes one full turn; a slider without limits stays where it is, because nothing says how far it may go. Give it limits to have it checked.
- A latch, a stop pin or a clutch is in the way on purpose. If another joint can clear it for the whole way, it is not listed.
- Parts are taken as stiff. A spring that bends in reality is reported as a collision: choose **They are meant to touch**.
- Bumps on a wavy underside that join the rest within two layers are not counted as starting in mid-air. A slanted edge does not count as a thin wall.
- Two gears that mesh are close enough to fuse if you print them where they stand. "Print them apart" says so. Printed apart and put together afterwards they are right: choose **I print them apart**. Large teeth, from about module 2.5 with a 0.4 mm nozzle, can also be given enough play to come off the plate already meshed: **Print in place: more backlash**.
- Hidden parts and stand-in boards are not printed, so they are not checked.
- Two parts that touch and do not move are taken for one piece in two colours. That is not a problem.
- A locked part is not moved or changed. Its buttons are grey until you unlock it.
- Steep overhangs are mentioned, but not counted: many print well enough.
- Two materials that need different temperatures, such as PLA and PETG, are mentioned when they stand on the same plate. Put them on [separate plates](#more-than-one-plate), unless they are meant to be printed together.
- Weight and time come from the parts' volume, with 15 % infill. The slicer's own figures are better.

### Laying parts out for printing

Print → Split and lay out for printing prepares a model that prints in pieces. A part made of pieces that do not touch becomes one part per piece, and then all the parts (or the selected ones) are placed side by side on the plate, each resting on it, with a gap between them. Locked parts stay where they are. One Undo takes it back.

A part that is split becomes a plain mesh: it loses its shape settings and its joint. Save the assembled project first if you want to keep it.

#### More than one plate

![Gears on two plates side by side, each with its name](images/manual/plates.png)

What finds no room on the plate goes onto the next one. The plates stand in a row, each with its number at the front left corner, and on each the parts lie in the middle. This happens with Print → **Arrange on the plate**, with **Split and lay out for printing**, and when the pieces of a [split part](#splitting-a-big-part) are laid out. The printer's size is the one in the [Print panel](#ready-to-print).

- **Move a part to another plate** by dragging it there. It belongs to the plate its middle is over.
- **Ready to print** looks at each plate for itself: a part that stands over the edge of any of them is named.
- **Open in** Bambu Studio, Creality Print, OrcaSlicer or PrusaSlicer, and the [project](#a-project-for-your-slicer) for one of them in the Export window, make one project with the same plates. Other slicers take one plate a file: each plate gets its own, the first is opened, and the message says where the others are.
- **Export** has **One file for each plate** for the other formats.

Arranging all the parts again takes as many plates as they need then, so with fewer parts, or a larger printer, they come back to one. To arrange everything, have nothing selected and nothing locked. Selected parts that are arranged alone are laid beside the others and take no new plate.

**How they are laid out.** Parts stand in rows, and equal ones beside each other. Only when it saves a plate are they packed closer, and some of them are then given a quarter turn.

**Room for the purge tower.** At each change of filament a slicer prints a bit of a small tower to clean the nozzle. When the parts have more than one colour or material, the back left corner of each plate is kept free for it: 53 mm wide for up to three filaments, and about 60 mm for four and 70 mm for six, because the tower grows with them. New parts are given different colours, so this is so for most designs: if you print them in one filament, or your slicer prints without a tower, clear **Leave room for it** in the Print panel, and the parts may use that corner too. If you have changed the size of the tower in your slicer, check there that it still fits.

### Splitting a big part

![A large arch split into four pieces with loose pins, laid out to print](images/manual/split.png)

A part that is larger than your printer is printed in pieces and joined afterwards. Select it and choose Modify → Cut and split → **Split for the printer…**. The button **Split it** in [Ready to print](#the-print-panel) opens the same form.

1. **Room of the printer** is filled in from your printer.
2. Choose what goes **across the cut**.
3. The view shows the pieces as they will be printed. Press **Split**. If they do not all fit on the plate at once, print them one after the other.

![The form, and the pieces it will make](images/manual/split-form.png)

| Across the cut | How it holds | Good for |
|---|---|---|
| Loose pins | Printed pins in holes on both sides. They line the pieces up; glue holds them. | Almost everything |
| Fixed pegs | Pegs that are part of the lower piece. Level cuts only. | Tall things |
| Snap clips | Loose clips that snap into both sides. They hold without glue, and do not come out again easily. | Thick parts |
| Dovetail | A tongue that slides in from above. Upright cuts only. | Long, flat things |
| Magnets | Disc magnets you buy. Glue them in, and check which side attracts first. | What comes apart often |
| Nothing | Flat faces, for glue | Small faces |

Each cut is moved to where there is material for the joints. Where a wall is too thin for the joint you chose, that place gets small pins, and the form says so. It also names the pieces between which nothing fits, and what you have to buy.

Every piece has a **number** engraved on a face that is hidden later. If a face has no room for it, the piece stays without one; its name in the Parts panel has the number too.

Under **More** you choose how many pieces and joints there are, and can leave the pieces in place in the design. A split part becomes plain pieces without sizes to type, and one Undo brings it back.

**Try the joint first.** Library → Test pieces → **Joint test** makes two small blocks with the same joint. Print them, and change the **gap at the joint** if they go together too tightly or too loosely.

#### Put together, or lay out

The pieces know two places: where they lie to be printed, and where they belong. Modify → Cut and split → **Put together, or lay out** changes between the two. With one piece selected it moves all of its group, with nothing selected everything that has two places. Pieces of a part that is on a joint stay where they are, and move with it.

The same command closes other things that print in parts: a [box with its lid](#box-with-a-lid), a jar or box with a lid from [Containers](#containers), a case for a board while no board is in it, a [pipe clamp](#pipe-clamps), the bins of a drawer. If you move or turn such a thing as a whole, its other place goes along. Move only the lid, and it still finds the way back to its box.

#### The assembly sheet

![A page with the arch pulled apart, its pieces numbered, and a list](images/manual/sheet.png)

Print → **Assembly sheet…** writes a page with a picture of the parts pulled apart, a number on each, and a list with how many there are and how large. Bought parts have a list of their own. It shows what is selected, or everything, in the language of the window, and opens in your browser, where you can print it. Pieces that are laid out are shown where they belong. It works for any design, not only for split parts.

For assistants and build scripts the commands are `split_model`, `put_together`, `assembly_sheet` and `add_join_test`.

### Opening the slicer

**Open in …** writes everything that is shown to a file for the slicer and starts it. The arrow beside it lists the other slicers found on this computer; the one you use is offered first the next time. The same list is under Print → Open in slicer.

Bambu Studio, OrcaSlicer, PrusaSlicer, Creality Print, UltiMaker Cura, QIDI Studio, Elegoo Slicer, Anycubic Slicer Next, SuperSlicer and Snapmaker Orca are found. Bambu Studio, Creality Print, OrcaSlicer and PrusaSlicer get a [full project](#a-project-for-your-slicer) with your printer and filaments. If that is not possible, the design is opened with its colours only, and the message says why. The others get a 3MF with colours and filament numbers; they pick the filament type from what is loaded in them, so check it before printing. The file is a copy in the `handoff` folder next to the settings and is replaced the next time. To keep one, use Export. `mechwright --slicers` lists what was found.

## Saving and exporting

Projects are saved as `.gpb` files (Ctrl+S).

![The question before closing a project with unsaved changes](images/manual/save.png)

Closing a project with unsaved changes asks first. When you quit with several such projects, they are all listed; tick the ones to save.

### Exporting

File → Export… opens one window for every way of writing files.

![The Export window](images/manual/export.png)

1. **Format**: see the table below.
2. **Parts**: everything shown, or only what is selected. Hidden parts and stand-in boards are left out of "everything".
3. **Files**: one file, one for each part, one for each colour, or one for each [plate](#more-than-one-plate). Several files go into a folder or into one ZIP archive.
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
| STEP | Other CAD programs | Solids with names and colours, in millimetres, one assembly. Flat faces are exact and in one piece, with their holes. Holes, shafts, cones, balls and rounded edges are truly round, also in cut and joined parts. See [below](#round-surfaces-in-step-files). A gear or a thread makes a large file. |
| Python script for Blender | Blender, to keep working on the design there | Builds the same parts again. See [below](#a-script-for-blender). |

### A project for your slicer

The formats "Project for Bambu Studio", "Project for Creality Print", "Project for OrcaSlicer" and "Project for PrusaSlicer" write a whole project instead of a plain 3MF. Each is listed when that program is found on this computer. The project holds:

- the printer and print settings you last chose in that slicer;
- one filament for each colour and material in the design, in the part's colour;
- the filament preset of the part's material for your printer: a part set to PETG gets a PETG filament, a part set to PLA a PLA one. A part with no material gets the first filament loaded in the slicer;
- the parts where you put them on the plate, and every [plate](#more-than-one-plate) of the design. Parts of a single plate that do not stand on the plate as it is drawn are put in its middle;
- a purge tower when a plate has more than one filament. It is put where it fits on the plate as large as the slicer will make it: in a corner if one is free, else in a gap between the parts. If there is no room anywhere, Mechwright says on which plate, and the slicer may refuse that plate until you move parts aside.

Before you export:

1. Start the slicer once and choose your printer, print settings and filament in it. Mechwright reads that choice and changes nothing in the slicer.
2. Give each part its material in the Materials panel.
3. In File → Export… choose the project for your slicer and click **Export…**.

Look at the sliced preview before you print, as with any project.

| Slicer | Good to know |
|---|---|
| Bambu Studio | Bambu Studio itself writes the project. This takes a few seconds and opens no window. |
| Creality Print | The printer, settings and filaments come from Creality Print. Open the file in Creality Print; OrcaSlicer does not know all of its filament names. |
| OrcaSlicer | PLA and PETG on one plate are refused by OrcaSlicer when it slices, because their temperatures are too far apart. Put them on separate plates. |
| PrusaSlicer | Up to nine plates. On a printer that holds one filament, parts of one material become one filament, whatever their colours, and a design with two materials is not written: export each material for itself. |

Resin and powder materials cannot go into these projects.

From the command line: `mechwright --for bambu OUT.3mf --project FILE.gpb`, with `bambu`, `creality`, `orca` or `prusa`. Add `--program EXE` if the slicer is in an unusual place.

**Colours and materials in 3MF.** A 3MF holds the parts as one assembly, so a slicer keeps them where you put them. Each part is written in its colour, and parts with the same colour and material share one filament: Bambu Studio and Orca Slicer open the file with every part already on its filament number, in that order. The material you gave a part (Materials panel) is in the filament's name, for example "PETG #1E88E5". A slicer chooses the filament's type from the filaments loaded in it, not from a plain 3MF, so check that filament 1, 2, 3 and so on are the materials named, or use the project for your slicer, which sets them. Give parts a material before exporting if you want it written.

Every file for printing is tidied as it is written: what cutting and joining leaves behind (points a hair apart, triangles without area, films without thickness) is removed. Parts that touch are kept a hair apart in formats that would melt them together. 3MF, STL and OBJ files are then read back before they are saved. If a part would not come back closed, the app says so and writes nothing.

### Round surfaces in STEP files

Another CAD program can only measure a hole, put a screw in it or round its edge when it knows that it is a hole. So a STEP file says what is round:

- holes, shafts, pins and countersinks are cylinders and cones, also where they cross each other or are cut at an angle;
- balls and hollows made with a sphere are spheres;
- rounded edges are parts of cylinders and rings.

A round surface that goes all the way round is written in two halves, as most CAD programs do it.

These stay the narrow flat faces you see in the view:

- threads, the sides of gear teeth, springs, and shapes that change from one outline into another;
- cylinders with fewer than 16 sides, because a hexagon is meant to be a hexagon;
- a round surface that only just touches another face, where it is not clear what was meant.

A round hole is drawn here with its corners on the circle, so its flat sides stand a little inside of it. The STEP file has the full circle, in the diameter you gave.

### A script for Blender

The format "Python script for Blender" writes the design as a program that builds the same parts again in Blender. No add-on is needed. It was tested on Blender 5.0 to 5.3; it is made for 3.6 and later, but older ones than 5.0 were not tried.

1. In Blender, open the **Scripting** tab.
2. Click **Open** and choose the file.
3. Press **Run Script**, the triangle.

Mechwright writes the file in the background, and a message says when it is ready.

The parts appear with their names, colours, groups and places, at their real size. Hidden parts come too, hidden, and so do motors, boards and other things you buy.

- **How parts are made.** A part made from sizes is made from the same sizes in the script, one short function for each part, so you can read it and change a number. Threads, springs, boards, and parts that were edited point by point, bent or imported come as their exact surface.
- **The same as here.** The script compares every part with the volume, the surface and the size it has in Mechwright, and uses the exact surface where Blender came to something else. What it found, with the names of those parts, is in the text "Report" in the Scripting tab.
- **Joints and links.** Each joint is an arrow in the collection Joints. Click it, then press R, Z, Z to turn a hinge or G, Z, Z to slide a slider, and everything that is linked to it follows. The empty named after the design moves all of it. Springs do not bend with a joint, and links that run in a circle are left out. With `ANIMATE = True` at the top of the script, the motion plays with the space bar.
- **Running it again** replaces what it made before, where you put it, and leaves everything else in the scene alone.

The settings are at the top of the file, each with a line that explains it. Set `CHECK` to False before you change a size, because the check would put the original surface back.

To only look at the design in Blender, [Send to Blender](#blender-and-comfyui) is quicker.

### Pictures and drawings

- **Record turntable GIF** and **Record turntable video (MP4)**: the model turning all the way round, for a listing or a message. The video needs ffmpeg installed.
- **Drawing sheet (SVG)**: an A4 drawing of the selection, or of everything, described below.

#### Drawing sheet

![A drawing sheet of a motor plate: three views, a pictorial view, positions in blue and a list of the holes](images/manual/drawing-sheet.png)

Select what to draw, or nothing to draw everything, then Print → **Drawing sheet (SVG)…**. The sheet is in the language of the program. It opens in a browser or Inkscape and prints to scale; in the print window choose 100 %, not "fit to page".

| On the sheet | What it says |
|---|---|
| Views | Front, top over it, right beside it, and a pictorial view. Hidden edges are dashed on simple models and left out on busy ones |
| Arrows | The overall sizes |
| Blue numbers in a row | Where the middle of each hole is and where each step begins, all measured from the lower left corner of that view. So you can set a caliper once and read on, and no mistake adds up |
| Red letters | Each letter in a view is a row in the list at the lower right |
| Holes and roundings | How many, the diameter, and **through** or the depth. A hole in steps is one row: "Ø5.5 through, Ø10 × 4 deep". **Countersink** gives the widest diameter. **Outside** is a round post or hub. **R** is a rounded corner |

What it leaves out:

- Sizes of features are given for one to four parts. With more, the sheet has only the overall sizes: draw the parts one at a time.
- At most twelve kinds of holes and roundings are listed, and steps that would be one line on the paper share a number. When something had no room, a line under the list says how many.
- Threads, holes at an angle, and curved shapes that are not round are drawn but not measured.
- Of many equal small holes close together, only some carry the letter. The list counts them all.

### Files for publishing or selling

![The form with name, author and tags beside three gears; More is open](images/manual/publish.png)

File → **Files for publishing or selling…** writes everything a model page needs into one folder. Choose the folder, give the model a name, a sentence about it and some tags, and press **Write the files**. Under **More** are the description, advice for printing and the licence, and whether the moving pictures and the drawing are written.

| In the folder | What it is |
|---|---|
| `LISTING.md` | The text, ready to paste into MakerWorld, Printables, Cults3D, Thingiverse or Gumroad: title, description, size, filament and time to print, every part with its size and weight, and your tags |
| **You also need**, in that text | Screws, bearings, magnets, boards and other bought things, with how many of each |
| `files` | The whole model as a 3MF with its colours, and one STL for each part |
| `files/drawing.svg` | A [drawing](#drawing-sheet) with sizes. With more than four parts it has the sizes over all only |
| `images` | Pictures from five sides, and with the parts pulled apart when there are several. `01_iso.png` makes a good cover |
| `images/turntable.gif` | The model turning all the way round |
| `images/at_work.gif` | The model at work, when it has joints: the one that moves the most others goes through its whole way |
| `listing.json` | The same facts for scripts |

Hidden parts are left out. What is bought is listed, but it is not among the files to print, and only the moving pictures show it. The text is in English, which these sites ask for. Weight and time are estimates with 15 % infill: put in the figures of your slicer, and add a photo of a real print.

### Bringing in a model from another program

![A model from a STEP file: a base, a knob and four screws, with their names and colours in the parts list](images/manual/import-step.png)

File → **Import model** brings a file in as parts, in the place the file gives them. You can also drop the file on the window.

| File | From | What you get |
|---|---|---|
| STEP (.step, .stp) | Fusion, SolidWorks, FreeCAD, Inventor and other CAD programs, and the download pages of many makers of parts | Every solid of the assembly as a part, with its name and colour, all in one group. The unit is read from the file |
| STL | Any 3D program, download sites | One part. STL has no unit: millimetres are assumed |
| OBJ | 3D programs | One part for each object |
| 3MF | Slicers, including Bambu Studio and Orca projects | One part for each object |

If you can choose, take STEP. Its round surfaces are described exactly, and they are drawn here with flat pieces no further than 0.02 mm from the true surface. An STL is as coarse as the other program made it.

Good to know:

- **Imported parts have no sizes to type.** They can be moved, scaled, cut, joined and edited point by point. To change a hole, fill it and cut a new one.
- **A mesh with faults is mended.** Doubled points are merged, faces turned the same way, and holes closed: flat ones with a flat patch of their own form, others with as little surface as possible. What was there before the hole is not guessed. The message says how many parts that was.
- **Triangles instead of faces.** Some programs write a part as triangles into the STEP file (AP242, "tessellated"). It comes in just as round or flat as it was written. When the file holds the true faces too, those are taken.
- **What is no solid is left out.** Some STEP files hold loose surfaces without thickness. The message names them. Join them into a solid in the program they come from.
- **A face that cannot be read is closed flat.** The message says so when it happens. Look the part over before you print it.
- **Parts that fit exactly seem to overlap a little.** In a CAD file a bolt often has just the size of its hole. Printed like that it will not go in: give the hole [the gap your printer needs](#fits).

<!-- part: Other programs -->

## Build scripts

A design can be kept as a build script: a text file of the steps that make it, with named dimensions at the top. File → Run build script… runs one on top of the open project; Undo takes the whole script back in one step. See [SCRIPTING.md](SCRIPTING.md) for the language and for recording a script from an assistant's work.

## Working with other Geekatplay apps

**Check in Meshwright** (File → Send to, Ctrl+Shift+E) writes the design as 3MF and opens it in Meshwright Studio, where it can be checked against your printer, repaired and sent to a slicer. If Meshwright is already open, the model appears in that window. If Mechwright cannot find Meshwright, it asks once where the program is and remembers the answer. The 3MF copy is kept in the `handoff` folder next to the settings.

**Accept files from other apps** (Settings → Other apps, on by default) lets other Geekatplay apps, the Blender add-on, the ComfyUI nodes and AI assistants on this computer ask the Mechwright window to open a project, take in a mesh or a build script, or write out its model. If you have unsaved changes you are asked before a project is opened. Web pages and other computers cannot reach it. Turn it off and Mechwright stops listening.

### Working together with an assistant

An AI assistant that is connected to Mechwright can work in the project you have open, while you go on working in it yourself. Ask it to, for example: "Work in my Mechwright window and make the selected part 5 mm taller." How to connect one is described in [MCP.md](MCP.md).

![The status bar while an assistant works in the project, with the menu that ends it](images/manual/assistant.png)

- You see each change as it is made. Each is one step of Undo, and [the terminal](#the-terminal) lists them.
- The assistant sees what you do as well, and which parts you have selected.
- If you change something while it is still calculating, your work stays and it calculates again with what is there now. It never changes anything while you hold the mouse button.
- It stays in the project it began in. When you go to another project, it has to wait or ask you.
- **Assistant** in the status bar shows that one is at work, which program it is and how many changes it has made. Click it and choose **End its work here** to stop it. What it has done stays; Undo takes it back.

The assistant cannot open or close your projects. It can save the project when you ask it to. To keep assistants out altogether, switch off **Let assistants work in the open project** in Settings → Other apps.

## Blender and ComfyUI

**Send to Blender** (File → Send to) hands the selection, or the whole design, to Blender in its colours and at its real size. With the Mechwright Bridge add-on installed, an open Blender brings it in by itself; otherwise Blender is started with the model. The add-on also adds "Send Selected to Mechwright" and "Get Model from Mechwright" to Blender. The ComfyUI nodes build designs from scripts, turn generated meshes into printable solids and make pictures of a design for image models. To get the design as a script that builds it again in Blender, with its sizes and joints, use [File → Export](#a-script-for-blender). Installing and using both is described in [INTEGRATIONS.md](INTEGRATIONS.md).

## Plugins

The Plugins menu lists the commands of every plugin installed. A plugin is a folder with a `plugin.json` file; its commands are build scripts or programs in any language. "Install a plugin folder…" copies one in, "Open the plugins folder" shows where they are, and "Read the plugins again" picks up changes. A plugin's program runs with your rights, like any program you start, so install only plugins you trust. Writing one is described in [PLUGINS.md](PLUGINS.md); `samples/plugins/hole-plate` is a small example.

<!-- part: The program -->

## Settings

![The Settings window](images/manual/settings.png)

File → Settings, or Ctrl+comma. Each change works at once.

| Page | What is on it |
|---|---|
| General | Language, theme, the size of the interface from 90 % to 200 %, names under the toolbar icons, the [start screen](#where-to-begin), the [first hints](#the-first-hint-of-a-tool) again, looking for [new versions](#new-versions) |
| Drawing | Grid step, the usual wall of new parts, how many pieces a circle has |
| Printer | The plate, the nozzle, the material, the layer height, and whether to leave room for a purge tower, the thinnest wall and smallest gap the Print checks accept, [your own correction of the fits](#the-fit-test-piece), and [what you measured on test prints](#test-prints) |
| Mouse and keys | How the mouse moves the view, and the key of every command |
| Files | Saving automatically, whether [the steps of a project](#the-list-of-steps) are kept, and where settings and plugins are kept |
| Other apps | Whether other programs may send files here, whether [assistants may work in the open project](#working-together-with-an-assistant), and where Blender and Meshwright are |

The language goes for everything in the window: menus, forms, units, reasons why something cannot be done, and the names new parts get. Parts that are there already keep their names. Scripts, the API and assistants always speak English, so that a script works in every language.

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

### Themes and languages

Settings → General switches between the Geekatplay themes, and between English and Russian. Both take effect at once, also in windows that are already open, and are remembered. The colours of the axes, marks and handles change with the theme so that they can be read on a light and on a dark background. Text that comes from scripts and other programs, and some error messages, are in English.

## Without a mouse

![The Export window opened with the keys: the ring shows where they are](images/manual/no-mouse.png)

Everything can be done with the keyboard. The keys are always in one of two places: in a view, where letters choose tools and arrows move parts, or on one control, which then has a ring around it.

| Key | What it does |
|---|---|
| F6, Shift+F6 | To the next area of the window, or the one before: the view, the panels on its right, the terminal, the status bar, the menus, the bar under them, the project tabs, the toolbar, and the view again. With several views open it stops in each. |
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

The window tells a screen reader what it shows; on Windows it does so through the interface that Narrator and NVDA read from. The areas of the window have names, such as Menu bar, Tools, Views, Parts and Properties, so that you can go from one to the next. Every button says its name, also those that show only an icon, and whether it is pressed, ticked or open. A number field is read with its name and unit: "Width, 40 mm". Where several things look alike, each says what it belongs to: "Sun gear, Hide", "Position, X", "Sun gear, Hinge" for the slider of a joint. A grey menu item says why it cannot be used.

A view says its name, the tool in use and what is selected. Results are read out when they happen: the messages, the part that Page Down has selected, the new place of a part moved with the arrows, and the verdict of the Print checks.

### Large text

Settings → General → **Interface size** goes up to 200 %. Everything grows together: text, icons and buttons. When there is less room than a piece needs, it gives way instead of being cut off: the toolbar leaves out the names under its icons, the options bar puts what does not fit behind its last button, and panels, long menus and dialogs scroll. The button of a form or of the Export window stays in sight below what scrolls. Ctrl with plus or minus changes the size from the keyboard.

If Windows is set to show no animations, the ring and the windows of the app appear at once, without moving.

## Updates, licence and support

How the program stays up to date, when you need a licence, and how to say thank you.

### New versions

![The question about a new version](images/manual/update.png)

Once a day, when it starts, the program asks GitHub whether a newer version has been released. Help → **Check for updates** asks at once. When there is one, a window says so and asks what to do:

- **Update** takes the new program from the project's releases and puts it in place of this one. It starts the next time you open the program; until then the old one is kept beside it. Projects and settings are not touched.
- **Later** asks again another day.
- **Skip this version** stays quiet until the version after it.

Nothing is taken or changed without your click, and nothing about you or your projects is sent. When a release has no ready program for your system, the button opens its page instead. To turn the daily question off, untick **Look for a new version when the program starts** in Settings → General. Without a connection the program simply starts as usual.

### Licence

![The licence window with a commercial licence and the files made under it](images/manual/licence.png)

Mechwright Studio is free for personal, noncommercial use, and for schools, charities, public research and government. You need a **commercial licence** if you sell what you designed with it, if you design for customers or for the company you work for, or if you use the program or a part of it in a business. Nothing in the program is locked without one. The full terms are in COMMERCIAL-LICENSE.md and LICENSE, which lie beside the program.

To add a licence:

1. Choose Help → **Licence**, and press **Buy a licence**. The shop on Gumroad opens in your browser. Take as many seats as people will work with the program.
2. The receipt that comes by e-mail holds the key: four groups of eight letters and digits.
3. Paste it at **Licence key** and press **Add licence**. This needs the internet once.

**Check now** asks at once whether it holds, and **Remove from this computer** takes it off.

You can add the key on every computer those people work on. After five times for each person it is refused, and the seller can set the count back.

With a licence in place:

- Its number, which is the number of your order, is written into every project you save and every model you export. The key itself never is.
- The window lists these files under **Made under this licence**, with the day each was written last. **Save the list** makes a table of it for your records. The list stays on your computer.
- About every two weeks the program asks Gumroad whether the licence still holds. Without the internet it stays as it is. It ends when the payment was returned or a membership has run out.

A design that you made for yourself and now want to sell: add the licence, open the design, then save and export it again. The new files carry the number.

Without a licence, exported models say "for personal, noncommercial use" in a note that slicers ignore. It changes nothing in the shape.

Without the window: `mechwright --licence KEY` adds a key, `mechwright --licence` shows the licence, and `mechwright --licence remove` takes it off the computer.

### Buy me a coffee

![The cup at the bottom of the window asks whether you would like to buy Vlad a coffee](images/manual/coffee.png)

Mechwright Studio is made by Vladimir Chopine of Geekatplay Studio, and you can support it with a coffee. It is a gift, not a commercial licence. The program offers it in three places:

- On the **card at the start**. Click anywhere or press Enter to go on; **Buy me a coffee** opens the page in your browser.
- By the **cup** that walks along the bottom of the window when a file is opened, imported, exported or sent to a slicer. Click it and it stops and asks; click the balloon to open the page, or anywhere else to send it on its way. By itself it goes on after seven seconds. When your computer is set to show less movement, it stands in the corner for a moment instead.
- In Help → **About**.

With a commercial licence in place none of this appears. It comes back when the licence is removed or has ended.
