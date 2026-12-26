# A plugin program. Mechwright Studio starts it in this folder and sets:
#   MECHWRIGHT_MODEL    the selection (or everything shown) as a mesh file,
#                       because plugin.json says "send": "stl"
#   MECHWRIGHT_PROJECT  a copy of the open project (.gpb)
#   MECHWRIGHT_OUT      a folder: every .stl, .obj, .3mf, .mws or .gpb file
#                       left here is taken into the open project afterwards
#   MECHWRIGHT_EXE      the Mechwright program, for `--call` and `--run`
# The last line printed is shown in the window.
import os
import struct

with open(os.environ["MECHWRIGHT_MODEL"], "rb") as f:
    f.seek(80)
    (count,) = struct.unpack("<I", f.read(4))
    lo, hi = [float("inf")] * 3, [float("-inf")] * 3
    for _ in range(count):
        values = struct.unpack("<12fH", f.read(50))
        for i in range(3, 12):
            lo[i % 3] = min(lo[i % 3], values[i])
            hi[i % 3] = max(hi[i % 3], values[i])

size = [hi[i] - lo[i] for i in range(3)]

# Leave a build script that draws the box the model fits in.
with open(os.path.join(os.environ["MECHWRIGHT_OUT"], "bounds.mws"), "w") as out:
    out.write(
        'add_box width=%.3f depth=%.3f height=%.3f position=[%.3f, %.3f, %.3f] name="bounds" color="#8090a0"\n'
        % (size[0], size[1], size[2], (lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, lo[2])
    )

print("The model is %.1f x %.1f x %.1f mm, %d triangles." % (size[0], size[1], size[2], count))
