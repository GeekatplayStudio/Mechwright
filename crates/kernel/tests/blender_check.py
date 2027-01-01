# Runs the scripts written by tests/blender.rs inside Blender and compares
# every part with what the kernel says it is, wherever the joints stand.
import json
import os
import runpy
import sys

import bpy

folder, names = sys.argv[sys.argv.index("--") + 1], sys.argv[sys.argv.index("--") + 2:]
if not names:
    sys.exit("No designs were named, so nothing was compared.")
wrong = 0


def bad(text):
    global wrong
    wrong += 1
    if wrong < 60:
        print("  WRONG", text)


for name in names:
    print("==", name, flush=True)
    path = os.path.join(folder, name + ".py")
    others = len(bpy.data.objects)
    made = runpy.run_path(path)
    count = len(bpy.data.objects), len(bpy.data.meshes), len(bpy.data.materials), len(bpy.data.collections), len(bpy.data.scenes)
    if len(names) < 30:
        # Once more: it replaces its own work and nothing else.
        made = runpy.run_path(path)
        again = len(bpy.data.objects), len(bpy.data.meshes), len(bpy.data.materials), len(bpy.data.collections), len(bpy.data.scenes)
        if again != count:
            bad("a second run leaves %s instead of %s" % (again, count))
    k = 0.001 / bpy.context.scene.unit_settings.scale_length
    mine = [o for o in bpy.data.objects if o.get("mechwright_design") == made["TITLE"]]
    parts = {str(o["mechwright_part"]): o for o in mine if "mechwright_part" in o}
    joints = {str(o["mechwright_joint"]): o for o in mine if "mechwright_joint" in o and "mechwright_dial" not in o}
    dials = {**joints, **{str(o["mechwright_dial"]): o for o in mine if "mechwright_dial" in o}}
    way = {n: made["_way"](made["JOINTS"][int(n)], k) for n in joints}
    for state in json.load(open(os.path.join(folder, name + ".json"), encoding="utf-8")):
        for number, value in state["set"].items():
            if number in joints:
                getattr(dials[number], way[number][0])[2] = value * way[number][1]
        bpy.context.view_layer.update()
        graph = bpy.context.evaluated_depsgraph_get()
        for number, value in state["joints"].items():
            if number in joints:
                got = getattr(joints[number].evaluated_get(graph), way[number][0])[2] / way[number][1]
                if abs(got - value) > 1e-3 + 1e-5 * abs(value):
                    bad("%s: %s stands at %s, not %s" % (name, joints[number].name, got, value))
        for number, want in state["parts"].items():
            thing = parts.get(number)
            if thing is None:
                bad("%s: part %s is missing" % (name, number))
                continue
            world = thing.evaluated_get(graph).matrix_world
            points = [world @ v.co / k for v in thing.data.vertices]
            low = [min(p[i] for p in points) for i in range(3)]
            high = [max(p[i] for p in points) for i in range(3)]
            off = max(abs(a - b) for a, b in zip(low + high, want["low"] + want["high"]))
            if off > 0.006:
                bad("%s: %s is off by %.4f mm" % (name, thing.name, off))
            if thing.get("seen"):
                continue
            thing["seen"] = True
            local = [tuple(c / k for c in v.co) for v in thing.data.vertices], [tuple(p.vertices) for p in thing.data.polygons]
            volume, area, _, _, closed = made["measure"](local)
            if not closed:
                bad("%s: %s is not closed" % (name, thing.name))
            if abs(volume - want["volume"]) > 1e-3 * want["area"]:
                bad("%s: %s has %.3f mm3, not %.3f" % (name, thing.name, volume, want["volume"]))
            if area > 1.002 * want["area"] or area < 0.9 * want["area"]:
                bad("%s: %s has %.3f mm2, not %.3f" % (name, thing.name, area, want["area"]))
            got = {}
            for face in thing.data.polygons:
                if face.material_index:
                    color = thing.data.materials[face.material_index].name.split("#")[1][:6]
                    got["#" + color] = got.get("#" + color, 0.0) + face.area / k / k
            if set(got) != set(want["painted"]) or any(abs(got[c] - want["painted"][c]) > 0.01 * want["painted"][c] for c in got):
                bad("%s: %s is painted %s, not %s" % (name, thing.name, got, want["painted"]))
print("ALL THE SAME" if wrong == 0 else "%d WRONG" % wrong)
sys.stdout.flush()
