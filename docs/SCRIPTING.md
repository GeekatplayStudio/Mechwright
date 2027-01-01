# Build scripts

A build script is a text file that makes a design by calling Mechwright's tools one after another. Run it and the design is rebuilt from nothing; change a number at the top and run it again for a variant. Scripts use the same tools as the [API](API.md), so anything an assistant or the command line can do, a script can do.

By convention scripts end in `.mws`.

## A first script

```
# A tray with a bolt through its floor.
wall = 2
tray = add_box width=60 depth=40 height=wall*10 wall=wall name="tray"
bolt = add_fastener size="M3" length=8 position=[0, 0, wall]
cut = cut_fastener_holes bolt=bolt.id
set_material ids=cut.cut material="petg"
```

## Running a script

| Where | How |
|---|---|
| In the window | File → Run build script…. It runs on top of the open project, as one undo step. |
| Command line | `mechwright --run tray.mws --out tray.gpb` builds on an empty project and saves it. Add `--project base.gpb` to build on an existing project instead. |
| Over MCP or `--call` | The `run_script` tool, with `path` or with the script as `text`. `fresh: true` starts from an empty project. |

A script either runs completely or changes nothing: if any line fails, the project is put back as it was and the error names the line.

## Recording a script

The MCP server and the command API keep a list of every call that changed the project since it was new or opened. `save_script` writes that list as a script. Replaying it on an empty project rebuilds the same design, with the same part ids.

Changes made by hand in the window are not recorded yet.

## The language

One statement per line.

| Form | Meaning |
|---|---|
| `# text` | A comment, to the end of the line |
| `name = value` | Keep a value under a name |
| `tool key=value key=value` | Call a tool |
| `name = tool key=value` | Call a tool and keep what it returned |
| a line ending in `\` | Continues on the next line |

Values:

| Kind | Examples |
|---|---|
| Numbers | `2`, `0.15`, `1e-3` |
| Text | `"petg"` |
| Yes, no, nothing | `true`, `false`, `null` |
| Lists | `[0, 0, wall]` |
| Objects | `{tool: "add_box", args: {width: 5}}` |
| Names | `wall`, `tray` |
| A field or item of a result | `tray.id`, `case.parts[0]`, `tray.size[2]` |
| Arithmetic | `wall*10`, `(a + b) / 2`, `-x` |
| Joining text or lists | `"leg " + 3`, `[1, 2] + [3]` |
| Functions | `sin cos tan asin acos atan` (degrees), `sqrt abs round floor ceil min max`, and the constant `pi` |

A name cannot be the name of a tool. There are no loops or conditions: a script is a straight list of steps, which is what makes it replay the same way every time.

## Named dimensions

Put the numbers a design depends on at the top and use them everywhere below:

```
ball = 8
clearance = 0.15
# … body, head and tail are made here …
neck = add_ball_joint ball_part=head.id socket_part=body.id center=[0, 0, 14] diameter=ball clearance=clearance
tail_joint = add_ball_joint ball_part=tail.id socket_part=neck.socket_part center=[0, -14, 8] direction=[0, -1, 0] diameter=ball clearance=clearance
```

Change `clearance` once and every joint follows on the next run.

## Things to know

- Tools that change a part by combining or cutting it give it a new id. Keep the result (`cut = …`) and use the id from it, as the examples do.
- `undo`, `redo`, checkpoints, `batch`, `run_script`, `new_project` and `open_project` cannot be used inside a script.
- Paths in a script (for `export` or `snapshot`) should be absolute.
