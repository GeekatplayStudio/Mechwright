# ---- Tools: from here on nothing needs to be changed ---------------------
#
# A mesh is a pair (points, faces) in millimetres while it is being made:
# points are (x, y, z), faces are tuples of point numbers, counter-clockwise
# seen from outside.

TAG = "mechwright_design"


def box(width, depth, height):
    """A box standing on Z = 0, its middle on the Z axis."""
    x, y = width / 2.0, depth / 2.0
    return extrude([[(x, y), (-x, y), (-x, -y), (x, -y)]], height)


def round_outline(radius_x, radius_y, corners, turned=0.0):
    steps = (turned + 2.0 * math.pi * i / corners for i in range(corners))
    return [(radius_x * math.cos(a), radius_y * math.sin(a)) for a in steps]


def cylinder(radius, height, sides):
    """A cylinder standing on Z = 0, as many flat sides as Mechwright gives it."""
    return extrude([round_outline(radius, radius, sides)], height)


def cone(radius, top_radius, height, sides):
    """A cone. `top_radius` 0 makes a point."""
    return extrude([round_outline(radius, radius, sides)], height, top=top_radius / radius)


def pyramid(sides, radius, height, top=0.0):
    """A pyramid or prism on a regular outline, one side of it along X.
    `radius` is from the middle to a corner, `top` the size of its top."""
    turned = math.pi / 2.0 - math.pi / sides
    return extrude([round_outline(radius, radius, sides, turned)], height, top=top)


def extrude(outlines, height, top=1.0, twist=0.0):
    """Outlines pulled up from Z = 0. The outer ones run counter-clockwise,
    holes clockwise. `top` is the size of the top, `twist` its turn in degrees."""
    levels = max(math.ceil(abs(twist) / 6.0), 2) + 1 if abs(twist) > 1e-9 else 1
    flat = [p for line in outlines for p in line]
    count = len(flat)
    points = [(x, y, 0.0) for x, y in flat]
    faces = []
    for level in range(1, levels + 1):
        part = level / levels
        if level == levels and top == 0.0:
            break
        size = 1.0 + (top - 1.0) * part
        turn = math.radians(twist * part)
        c, s = size * math.cos(turn), size * math.sin(turn)
        points += [(c * x - s * y, s * x + c * y, height * part) for x, y in flat]
    first = 0
    for line, corners in enumerate(outlines):
        for level in range(1, levels + 1):
            low = (level - 1) * count + first
            for i in range(len(corners)):
                a, b = low + i - 1 if i else low + len(corners) - 1, low + i
                if level == levels and top == 0.0:
                    faces.append((a, b, levels * count + line))
                elif twist:
                    faces.append((b + count, a + count, b))
                    faces.append((a + count, a, b))
                else:
                    faces.append((a, b, b + count, a + count))
        if top == 0.0:
            points.append((0.0, 0.0, height))
        first += len(corners)
    caps = _fill(outlines)
    faces += [tuple(reversed(f)) for f in caps]
    if top != 0.0:
        faces += [tuple(i + levels * count for i in f) for f in caps]
    return points, faces


def _fill(outlines):
    """Faces, counter-clockwise, that fill outlines which may have holes."""
    if len(outlines) == 1:
        return [tuple(range(len(outlines[0])))]
    points = [p for line in outlines for p in line]
    edges, first = [], 0
    for line in outlines:
        edges += [(first + i - 1 if i else first + len(line) - 1, first + i) for i in range(len(line))]
        first += len(line)
    # Triangles over everything, none of them across an outline.
    found, _, triangles, origin, _, _ = delaunay_2d_cdt([Vector(p) for p in points], edges, [], 0, 0.0)
    if len(found) != len(points):
        raise ValueError("outlines cross or touch")
    faces = []
    for a, b, c in triangles:
        a, b, c = origin[a][0], origin[b][0], origin[c][0]
        (ax, ay), (bx, by), (cx, cy) = points[a], points[b], points[c]
        faces.append((a, b, c) if (bx - ax) * (cy - ay) > (by - ay) * (cx - ax) else (a, c, b))
    # The inside is on the left of an outline; from there it goes on to
    # every triangle that can be reached without crossing one.
    beside = {(f[i - 1], f[i]): n for n, f in enumerate(faces) for i in range(3)}
    outline = set(edges)
    waiting = [beside[e] for e in edges]
    inside = set(waiting)
    while waiting:
        face = faces[waiting.pop()]
        for i in range(3):
            edge = face[i - 1], face[i]
            other = beside.get((edge[1], edge[0]))
            if edge not in outline and other is not None and other not in inside:
                inside.add(other)
                waiting.append(other)
    return [faces[n] for n in sorted(inside)]


def ellipsoid(radius_x, radius_y, radius_z, sides):
    """A ball, or a stretched one, resting on Z = 0. Each eighth of it is a
    triangle divided into even steps and pushed out to the surface."""
    n = (sides + 3) // 4
    points, faces, known = [], [], {}

    def point(x, y, z):
        if (x, y, z) not in known:
            v = [math.sin(math.pi / 2.0 * c / n) for c in (x, y, z)]
            far = math.sqrt(sum(c * c for c in v))
            known[(x, y, z)] = len(points)
            points.append((radius_x * v[0] / far, radius_y * v[1] / far, radius_z * v[2] / far + radius_z))
        return known[(x, y, z)]

    for sx, sy, sz in itertools.product((1, -1), repeat=3):
        for i in range(n):
            for j in range(n - i):
                def at(a, b):
                    return point(sx * a, sy * b, sz * (n - a - b))
                new = [(at(i, j), at(i + 1, j), at(i, j + 1))]
                if i + j < n - 1:
                    new.append((at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)))
                faces += new if sx * sy * sz > 0 else [tuple(reversed(f)) for f in new]
    return points, faces


def sphere(radius, sides):
    return ellipsoid(radius, radius, radius, sides)


def surface(points, faces):
    """A shape that is no simple form, point by point."""
    return points, faces


def packed(name):
    """A large surface kept in SURFACES: 32-bit numbers, packed."""
    data = zlib.decompress(base64.b85decode("".join(SURFACES[name].split())))
    count, triangles = struct.unpack_from("<II", data)
    numbers = struct.unpack_from("<%df" % (count * 3), data, 8)
    corners = struct.unpack_from("<%dI" % (triangles * 3), data, 8 + count * 12)
    points = list(zip(numbers[0::3], numbers[1::3], numbers[2::3]))
    return points, list(zip(corners[0::3], corners[1::3], corners[2::3]))


def place(mesh, at=(0.0, 0.0, 0.0), turn=(0.0, 0.0, 0.0)):
    """Turned about X, then Y, then Z, in degrees, and then moved."""
    points, faces = mesh
    (cx, sx), (cy, sy), (cz, sz) = ((math.cos(math.radians(a)), math.sin(math.radians(a))) for a in turn)
    rows = (
        (cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx, at[0]),
        (sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx, at[1]),
        (-sy, cy * sx, cy * cx, at[2]),
    )
    return [tuple(r[0] * x + r[1] * y + r[2] * z + r[3] for r in rows) for x, y, z in points], faces


def cut(body, *cutters):
    """The body without the room the others take."""
    return _combine("DIFFERENCE", body, cutters)


def join(first, *others):
    """All of them as one solid."""
    return _combine("UNION", first, others)


def keep(first, *others):
    """Only the room that all of them share."""
    return _combine("INTERSECT", first, others)


# Blender's own cutters, best first.
_SOLVERS = [s for s in ("MANIFOLD", "EXACT") if s in bpy.types.BooleanModifier.bl_rna.properties["solver"].enum_items.keys()]
_solver = _SOLVERS[0]


def _combine(kind, first, others):
    if not others:
        return first
    # A scene of its own: nothing of the user's is touched or worked out.
    scene = bpy.data.scenes.new("Mechwright workbench")
    made = []
    try:
        for mesh in (first, *others):
            data = bpy.data.meshes.new("Mechwright workbench")
            data.from_pydata(mesh[0], [], mesh[1])
            made.append(bpy.data.objects.new(data.name, data))
            scene.collection.objects.link(made[-1])
        for other in made[1:]:
            step = made[0].modifiers.new("", "BOOLEAN")
            step.operation, step.object, step.solver = kind, other, _solver
        layer = scene.view_layers[0]
        layer.update()
        shown = made[0].evaluated_get(layer.depsgraph)
        result = shown.to_mesh()
        points = [tuple(v.co) for v in result.vertices]
        faces = [tuple(p.vertices) for p in result.polygons]
        shown.to_mesh_clear()
        return points, faces
    finally:
        for thing in made:
            data = thing.data
            bpy.data.objects.remove(thing)
            bpy.data.meshes.remove(data)
        bpy.data.scenes.remove(scene)


def measure(mesh):
    """Volume, area, lowest and highest corner, and whether it is closed."""
    points, faces = mesh
    volume = area = 0.0
    edges = set()
    double = False
    for face in faces:
        ax, ay, az = points[face[0]]
        nx = ny = nz = 0.0
        for b, c in zip(face[1:], face[2:]):
            ux, uy, uz = points[b][0] - ax, points[b][1] - ay, points[b][2] - az
            vx, vy, vz = points[c][0] - ax, points[c][1] - ay, points[c][2] - az
            nx += uy * vz - uz * vy
            ny += uz * vx - ux * vz
            nz += ux * vy - uy * vx
        volume += (ax * nx + ay * ny + az * nz) / 6.0
        area += math.sqrt(nx * nx + ny * ny + nz * nz) / 2.0
        for edge in zip(face, face[1:] + face[:1]):
            double |= edge in edges
            edges.add(edge)
    closed = bool(faces) and not double and all((b, a) in edges for a, b in edges)
    low = tuple(min(p[i] for p in points) for i in range(3)) if points else (0.0,) * 3
    high = tuple(max(p[i] for p in points) for i in range(3)) if points else (0.0,) * 3
    return volume, area, low, high, closed


def difference(mesh, part):
    """What is wrong with a rebuilt part, or nothing."""
    volume, area, low, high, closed = measure(mesh)
    if not closed:
        return "its surface is not closed"
    if abs(volume - part["volume"]) > 1e-4 * part["area"] + 1e-6:
        return "its volume is %.4f mm3 instead of %.4f" % (volume, part["volume"])
    # More surface with the same volume: thin skins were left somewhere.
    if area > 1.001 * part["area"] + 1e-3:
        return "its surface is %.4f mm2 instead of %.4f" % (area, part["area"])
    if max(abs(a - b) for a, b in zip(low + high, part["low"] + part["high"])) > 2e-3:
        return "its size is not the same"
    return ""


def _made(number, part, notes):
    """The mesh of a part, checked, and how it was made."""
    global _solver
    exact = "part_%d" % number if "part_%d" % number in SURFACES else None
    if BUILD == "surface" and exact:
        return packed(exact), "surface"
    how = "surface" if part.get("is_surface") else "steps"
    wrong = ""
    for _solver in _SOLVERS if exact else _SOLVERS[:1]:
        try:
            mesh = part["make"]()
            wrong = difference(mesh, part) if CHECK else ""
        except Exception as e:
            if not exact:
                raise
            wrong = str(e)
        if not wrong:
            return mesh, how
    if exact:
        notes.append("%s: rebuilt from its steps, %s. Its exact surface is used." % (part["name"], wrong))
        return packed(exact), "fallback"
    notes.append("%s: %s." % (part["name"], wrong))
    return mesh, how


# ---- Into the scene

def _clear():
    """Take away what this script made before, and nothing else. Says where
    the design stood."""
    stood = next((o.matrix_world.copy() for o in bpy.data.objects if o.get(TAG) == TITLE and o.get("mechwright_root")), None)
    for thing in [o for o in bpy.data.objects if o.get(TAG) == TITLE]:
        data = thing.data
        bpy.data.objects.remove(thing)
        if data is not None and data.users == 0:
            bpy.data.meshes.remove(data)
    for material in [m for m in bpy.data.materials if m.get(TAG) == TITLE and m.users == 0]:
        bpy.data.materials.remove(material)
    # A collection that now holds something of the user's stays.
    for group in [c for c in bpy.data.collections if c.get(TAG) == TITLE and not c.all_objects]:
        bpy.data.collections.remove(group)
    return stood


def _collection(name, inside):
    for child in inside.children:
        if child.get(TAG) == TITLE and child.get("mechwright_name") == name:
            return child
    group = bpy.data.collections.new(name)
    group[TAG], group["mechwright_name"] = TITLE, name
    inside.children.link(group)
    return group


def _linear(c):
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def _material(part, made):
    key = (part["color"], part.get("material", ""), part.get("see_through", False))
    if key not in made:
        color = [_linear(int(part["color"][i:i + 2], 16) / 255.0) for i in (1, 3, 5)] + [0.3 if key[2] else 1.0]
        material = bpy.data.materials.new(" ".join(filter(None, (key[1].upper(), key[0]))))
        material[TAG] = TITLE
        material.diffuse_color = color
        if material.node_tree is None:
            material.use_nodes = True
        for node in material.node_tree.nodes:
            if node.type == "BSDF_PRINCIPLED":
                node.inputs["Base Color"].default_value = color[:3] + [1.0]
                node.inputs["Alpha"].default_value = color[3]
                node.inputs["Roughness"].default_value = 0.5
        if key[2]:
            if hasattr(material, "surface_render_method"):
                material.surface_render_method = "BLENDED"
            else:
                material.blend_method = "BLEND"
        made[key] = material
    return made[key]


def _paint(mesh, points, faces, part, materials, notes):
    """Gives the painted surfaces of a part a material of their own. Each is
    known by a point on it, and goes as far as no edge is sharper than 28
    degrees."""
    normals, beside = [p.normal.copy() for p in mesh.polygons], {}
    for i, face in enumerate(faces):
        for a, b in zip(face, face[1:] + face[:1]):
            beside.setdefault((min(a, b), max(a, b)), []).append(i)
    tree, flat = BVHTree.FromPolygons(points, faces), math.cos(math.radians(28.0))
    for spot in part["painted"]:
        looks = Vector(spot["looks"])
        near = [(far, i) for _, _, i, far in tree.find_nearest_range(Vector(spot["on"]), 0.05) if normals[i].dot(looks) > 0.94]
        if not near:
            notes.append("%s: a painted surface was not found, it has the colour of the part." % part["name"])
            continue
        material = _material({**part, **spot}, materials)
        slot = mesh.materials.find(material.name)
        if slot < 0:
            slot = len(mesh.materials)
            mesh.materials.append(material)
        first = min(near)[1]
        face, todo = {first}, [first]
        while todo:
            i = todo.pop()
            mesh.polygons[i].material_index = slot
            for a, b in zip(faces[i], faces[i][1:] + faces[i][:1]):
                for other in beside[min(a, b), max(a, b)]:
                    # One without an area looks no way: it goes along.
                    if other not in face and (normals[other].length < 0.5 or normals[i].length < 0.5 or normals[i].dot(normals[other]) > flat):
                        face.add(other)
                        todo.append(other)


def _rest(joint, k):
    """Where a joint is before it moves: its own Z is the axis."""
    x, y, z = joint["axis"]
    turn = Euler((math.atan2(-y, z), math.asin(max(-1.0, min(1.0, x))), 0.0), "ZYX")
    return Matrix.Translation(Vector(joint["at"]) * k) @ turn.to_matrix().to_4x4()


def _way(joint, k):
    """The one number of an arrow that moves, and what a degree or a
    millimetre is in it."""
    return ("rotation_euler", math.radians(1.0)) if joint["kind"] == "hinge" else ("location", k)


def _add_joints(root, where, k, size):
    """An arrow for every joint. Its place and its axis are in how it hangs
    on the one before, so all that is left to it is its own Z."""
    arrows, rest = {}, {}
    for number, joint in JOINTS.items():
        arrow = bpy.data.objects.new(joint["name"], None)
        arrow[TAG], arrow["mechwright_joint"] = TITLE, number
        arrow.empty_display_type = "SINGLE_ARROW"
        arrow.empty_display_size = size
        hinge = joint["kind"] == "hinge"
        arrow.lock_location = (True, True, hinge)
        arrow.lock_rotation = (True, True, not hinge)
        arrow.lock_scale = (True, True, True)
        where.objects.link(arrow)
        path, one = _way(joint, k)
        getattr(arrow, path)[2] = joint["value"] * one
        if joint.get("limits"):
            stop = arrow.constraints.new("LIMIT_ROTATION" if hinge else "LIMIT_LOCATION")
            stop.owner_space = "LOCAL"
            stop.use_transform_limit = True
            if hinge:
                stop.use_limit_z = True
            else:
                stop.use_min_z = stop.use_max_z = True
            stop.min_z, stop.max_z = (v * one for v in joint["limits"])
        arrows[number], rest[number] = arrow, _rest(joint, k)
    for number, joint in JOINTS.items():
        by = joint.get("carried_by")
        arrows[number].parent = arrows[by] if by else root
        arrows[number].matrix_parent_inverse = rest[by].inverted() @ rest[number] if by else rest[number]
    # A joint cannot lead the one that carries it: Blender would go round in
    # circles. Then a dial that hangs on nothing leads both.
    dials = dict(arrows)
    for link in LINKS:
        at = link["driver"]
        while at and at != link["driven"]:
            at = JOINTS[at].get("carried_by")
        if at and dials[link["driver"]] is arrows[link["driver"]]:
            number = link["driver"]
            dial = arrows[number].copy()
            dial.name = JOINTS[number]["name"] + " (dial)"
            dial["mechwright_dial"] = number
            dial.parent = root
            dial.matrix_parent_inverse = rest[number]
            where.objects.link(dial)
            dials[number] = dial
            path, _ = _way(JOINTS[number], k)
            _follow(arrows[number], path, dial, path).driver.expression = "v"
    for link in LINKS:
        _add_link(link, dials, k)
    return arrows, rest, dials


def _follow(thing, path, leader, read):
    """Let the Z of one arrow be worked out from that of another, as `v`."""
    # A limit holds a joint that is driven only on paper: so it is here.
    for stop in list(thing.constraints):
        thing.constraints.remove(stop)
    curve = thing.driver_add(path, 2)
    curve.driver.type = "SCRIPTED"
    value = curve.driver.variables.new()
    value.name, value.type = "v", "SINGLE_PROP"
    value.targets[0].id = leader
    value.targets[0].data_path = read + "[2]"
    return curve


def _add_link(link, dials, k):
    """Let one joint follow another."""
    leader, follower = JOINTS[link["driver"]], JOINTS[link["driven"]]
    (read, one), (path, out) = _way(leader, k), _way(follower, k)
    curve = _follow(dials[link["driven"]], path, dials[link["driver"]], read)
    driver = curve.driver
    offset, ratio = link.get("offset", 0.0), link["ratio"]
    swing, cycles, phase = link.get("swing", 0.0), link.get("cycles", 0.0), link.get("phase", 0.0)
    if not link.get("curve"):
        text = "%.10g+%.10g*v" % (offset * out, ratio * out / one)
        if swing:
            text += "+%.10g*sin(%.10g*v+%.10g)" % (swing * out, math.radians(cycles) / one, math.radians(phase))
        driver.expression = text
        return
    # Motion that is no formula: the curve of the driver itself, drawn over
    # one turn and going on from where it is after each.
    # In degrees or millimetres: Blender takes keys closer than 0.01 for one.
    driver.expression = "%.12g*v" % (1.0 / one)
    for modifier in list(curve.modifiers):
        curve.modifiers.remove(modifier)
    while curve.keyframe_points:
        curve.keyframe_points.remove(curve.keyframe_points[0])
    steps = link["curve"]
    fine = max(1, math.ceil(720 / len(steps))) if swing else 1
    count = len(steps) * fine
    curve.keyframe_points.add(count + 1)
    for i, point in enumerate(curve.keyframe_points):
        at = 360.0 * i / count
        a, b, part = steps[i // fine % len(steps)], steps[(i // fine + 1) % len(steps)], i % fine / fine
        point.co = at, (offset + ratio * at + swing * math.sin(math.radians(cycles * at + phase)) + a + (b - a) * part) * out
        point.interpolation = "LINEAR"
    again = curve.modifiers.new("CYCLES")
    again.mode_before = again.mode_after = "REPEAT_OFFSET"
    curve.update()


def _animate(arrow, joint, k):
    """One turn, or there and back, again and again."""
    limits = joint.get("limits")
    path, one = _way(joint, k)
    last = 1 + ANIMATE_FRAMES
    if limits:
        keys = [(1, limits[0]), ((1 + last) / 2.0, limits[1]), (last, limits[0])]
    else:
        keys = [(1, joint["value"]), (last, joint["value"] + (360.0 if joint["kind"] == "hinge" else 20.0))]
    for frame, value in keys:
        getattr(arrow, path)[2] = value * one
        arrow.keyframe_insert(path, index=2, frame=frame)
    getattr(arrow, path)[2] = joint["value"] * one
    action = arrow.animation_data.action
    if hasattr(action, "fcurves"):
        curves = action.fcurves
    else:
        curves = action.layers[0].strips[0].channelbag(arrow.animation_data.action_slot).fcurves
    for curve in curves:
        for point in curve.keyframe_points:
            point.interpolation = "LINEAR"
        # A wheel goes on from where it is: those it drives never jump back.
        again = curve.modifiers.new("CYCLES")
        again.mode_before = again.mode_after = "REPEAT" if limits or joint["kind"] == "slider" else "REPEAT_OFFSET"


def build():
    started = time.perf_counter()
    scene = bpy.context.scene
    # Blender units for one millimetre.
    k = 1.0 if ONE_UNIT_IS_MM else 0.001 / scene.unit_settings.scale_length
    stood = _clear()
    top = _collection(TITLE, scene.collection)
    low = [min(p["low"][i] for p in PARTS.values()) for i in range(3)]
    high = [max(p["high"][i] for p in PARTS.values()) for i in range(3)]
    size = max(5.0, 0.15 * max(b - a for a, b in zip(low, high))) * k
    # Everything hangs on this: move, turn or scale it to do so with all.
    root = bpy.data.objects.new(TITLE, None)
    root[TAG], root["mechwright_root"] = TITLE, True
    root.empty_display_size = size
    top.objects.link(root)
    if stood:
        root.matrix_world = stood
    arrows, rest, dials = _add_joints(root, _collection("Joints", top), k, size) if JOINTS else ({}, {}, {})
    notes, count, materials = [], {"steps": 0, "surface": 0, "fallback": 0}, {}
    for number, part in PARTS.items():
        (points, faces), how = _made(number, part, notes)
        count[how] += 1
        mesh = bpy.data.meshes.new(part["name"])
        mesh.from_pydata([(x * k, y * k, z * k) for x, y, z in points], [], faces)
        mesh.materials.append(_material(part, materials))
        mesh.update()
        if part.get("painted"):
            _paint(mesh, points, faces, part, materials, notes)
        thing = bpy.data.objects.new(part["name"], mesh)
        thing[TAG], thing["mechwright_part"] = TITLE, number
        (_collection(part["group"], top) if part.get("group") else top).objects.link(thing)
        thing.location = Vector(part["at"]) * k
        thing.rotation_euler = [math.radians(a) for a in part["turn"]]
        by = part.get("moves_with")
        thing.parent = arrows[by] if by else root
        if by:
            thing.matrix_parent_inverse = rest[by].inverted()
        if part.get("hidden"):
            thing.hide_render = True
            thing.hide_set(True)
    if ANIMATE and DRIVES:
        _animate(dials[DRIVES], JOINTS[DRIVES], k)
    bpy.context.view_layer.update()
    lines = [
        "%s: %d parts, %d joints, %.1f seconds." % (TITLE, len(PARTS), len(JOINTS), time.perf_counter() - started),
        "Rebuilt from their steps: %d. Brought in as a surface: %d." % (count["steps"], count["surface"]),
    ]
    if count["fallback"]:
        lines.append("Steps gave something else, exact surface used instead: %d." % count["fallback"])
    lines.append("Every part was compared with its volume, surface and size in Mechwright Studio." if CHECK else "Not compared with Mechwright Studio: CHECK is off.")
    lines += notes
    print("\n".join(lines))
    # Also in the Scripting tab, for those without a console.
    name = "Report: " + TITLE
    text = next((t for t in bpy.data.texts if t.get(TAG) == TITLE), None) or bpy.data.texts.new(name)
    text[TAG] = TITLE
    text.clear()
    text.write("\n".join(lines) + "\n")
