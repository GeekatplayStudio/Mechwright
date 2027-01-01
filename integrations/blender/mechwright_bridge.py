# Mechwright Bridge: send models between Blender and Mechwright Studio.
#
# Install: Edit > Preferences > Add-ons > Install from Disk, pick this file,
# and tick "Mechwright Bridge". The buttons are in the 3D view's side bar
# (press N), on the Mechwright tab, and in File > Import / Export.
#
# Copyright (c) Geekatplay Studio. MIT licence, for this add-on only.

bl_info = {
    "name": "Mechwright Bridge",
    "author": "Geekatplay Studio",
    "version": (1, 0, 0),
    "blender": (3, 6, 0),
    "location": "3D View > Sidebar > Mechwright",
    "description": "Send models to Mechwright Studio and bring them back, at their real size",
    "category": "Import-Export",
}

import http.client
import json
import os
import struct
import subprocess
import sys
import tempfile
import time

import bpy
from mathutils import Matrix

TOKEN_HEADER = "X-Geekatplay-Token"
WATCH_EVERY = 1.0


# ---- where things are ---------------------------------------------------

def _shared_dir():
    """The folder every Geekatplay app shares on this computer."""
    home = os.environ.get("MECHWRIGHT_HOME")
    if home:
        return home
    if sys.platform == "win32":
        base = os.environ.get("LOCALAPPDATA") or tempfile.gettempdir()
    elif sys.platform == "darwin":
        base = os.path.expanduser("~/Library/Application Support")
    else:
        base = os.environ.get("XDG_DATA_HOME") or os.path.expanduser("~/.local/share")
    return os.path.join(base, "Geekatplay")


def apps_dir():
    return os.path.join(_shared_dir(), "apps")


def exchange_dir():
    """Where Mechwright leaves models for Blender."""
    return os.path.join(_shared_dir(), "exchange", "blender")


def read_card():
    try:
        with open(os.path.join(apps_dir(), "mechwright.json"), encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def write_own_card():
    """Tell Mechwright where Blender is and that it is watching."""
    card = {
        "link": 1,
        "id": "blender",
        "name": "Blender",
        "version": bpy.app.version_string,
        "exe": bpy.app.binary_path,
        "pid": os.getpid(),
        "alive": int(time.time()),
    }
    try:
        os.makedirs(apps_dir(), exist_ok=True)
        path = os.path.join(apps_dir(), "blender.json")
        with open(path + ".tmp", "w", encoding="utf-8") as f:
            json.dump(card, f, indent=2)
        os.replace(path + ".tmp", path)
    except OSError:
        pass


# ---- talking to the Mechwright window -----------------------------------

class BridgeError(Exception):
    pass


def _request(method, path, body=None, timeout=25.0):
    """One request to the open Mechwright window. Returns its JSON answer."""
    inbox = read_card().get("inbox") or {}
    port, token = inbox.get("port"), inbox.get("token")
    if not port or not token:
        raise BridgeError("Mechwright Studio is not open.")
    headers = {TOKEN_HEADER: token}
    data = None
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        headers["Content-Type"] = "application/json"
    try:
        conn = http.client.HTTPConnection("127.0.0.1", int(port), timeout=timeout)
        conn.request(method, path, body=data, headers=headers)
        answer = json.loads(conn.getresponse().read().decode("utf-8"))
        conn.close()
    except (OSError, ValueError, http.client.HTTPException):
        raise BridgeError("Mechwright Studio is not open.")
    if not answer.get("ok"):
        raise BridgeError(answer.get("error") or "Mechwright Studio refused the request.")
    return answer


def window_open():
    try:
        _request("GET", "/ping", timeout=2.0)
        return True
    except BridgeError:
        return False


def start_mechwright(wait=25.0):
    """Start Mechwright Studio and wait until its window listens."""
    exe = read_card().get("exe")
    if not exe or not os.path.isfile(exe):
        raise BridgeError("Mechwright Studio was not found. Start it once, then try again.")
    subprocess.Popen([exe])
    until = time.time() + wait
    while time.time() < until:
        time.sleep(0.5)
        if window_open():
            return
    raise BridgeError("Mechwright Studio did not start in time.")


# ---- units ----------------------------------------------------------------

def mm_per_unit(scene, one_unit_is_mm=False):
    """How many millimetres one Blender unit of this scene is."""
    if one_unit_is_mm:
        return 1.0
    return scene.unit_settings.scale_length * 1000.0


# ---- Blender -> Mechwright ------------------------------------------------

def _safe(name):
    keep = "".join(c if c.isalnum() or c in "-_ ." else "_" for c in name).strip(" .")
    return keep or "part"


def write_stl(obj, depsgraph, path, scale):
    """Write one object, as it looks with its modifiers, as a binary STL
    in millimetres. Returns the number of triangles."""
    shown = obj.evaluated_get(depsgraph)
    mesh = shown.to_mesh()
    try:
        mesh.calc_loop_triangles()
        world = Matrix.Diagonal((scale, scale, scale, 1.0)) @ obj.matrix_world
        # A mirrored object has its faces turned inside out; turn them back.
        flip = obj.matrix_world.determinant() < 0.0
        points = [world @ v.co for v in mesh.vertices]
        tris = mesh.loop_triangles
        with open(path, "wb") as f:
            f.write(b"Mechwright Bridge".ljust(80, b" "))
            f.write(struct.pack("<I", len(tris)))
            for t in tris:
                a, b, c = (points[i] for i in t.vertices)
                if flip:
                    b, c = c, b
                n = (b - a).cross(c - a)
                if n.length > 0.0:
                    n.normalize()
                f.write(struct.pack("<12fH", n.x, n.y, n.z, a.x, a.y, a.z, b.x, b.y, b.z, c.x, c.y, c.z, 0))
        return len(tris)
    finally:
        shown.to_mesh_clear()


def send_objects(context, objects, one_unit_is_mm=False, start=True):
    """Hand mesh objects to Mechwright Studio, one part each. Returns how
    many were sent."""
    objects = [o for o in objects if o.type in {"MESH", "CURVE", "SURFACE", "FONT", "META"}]
    if not objects:
        raise BridgeError("Select at least one mesh object.")
    if not window_open():
        if not start:
            raise BridgeError("Mechwright Studio is not open.")
        start_mechwright()
    folder = tempfile.mkdtemp(prefix="mechwright-")
    depsgraph = context.evaluated_depsgraph_get()
    scale = mm_per_unit(context.scene, one_unit_is_mm)
    sent = 0
    for obj in objects:
        path = os.path.join(folder, _safe(obj.name) + ".stl")
        if write_stl(obj, depsgraph, path, scale) == 0:
            continue
        _request("POST", "/open", {"path": path, "source": "blender"})
        sent += 1
    if sent == 0:
        raise BridgeError("The selected objects have no faces.")
    return sent


# ---- Mechwright -> Blender ------------------------------------------------

def import_glb(context, path, one_unit_is_mm=False):
    """Bring in a GLB written by Mechwright at its real size in the units
    of the scene. Returns the new objects."""
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=path)
    new = [o for o in bpy.data.objects if o not in before]
    # The file is in metres; the scene may count in something else.
    k = 1000.0 if one_unit_is_mm else 1.0 / context.scene.unit_settings.scale_length
    if abs(k - 1.0) > 1e-9:
        for o in new:
            if o.parent is None:
                o.scale = [v * k for v in o.scale]
                o.location = [v * k for v in o.location]
    return new


def fetch_model(context, one_unit_is_mm=False):
    """Ask the open Mechwright window for its model (the selection there,
    or everything shown) and bring it in."""
    folder = tempfile.mkdtemp(prefix="mechwright-")
    path = os.path.join(folder, "model.glb")
    _request("POST", "/export", {"path": path})
    return import_glb(context, path, one_unit_is_mm)


def take_waiting(context, one_unit_is_mm=False):
    """Bring in what Mechwright left in the exchange folder. Returns the
    number of files taken."""
    folder = exchange_dir()
    try:
        names = sorted(n for n in os.listdir(folder) if n.lower().endswith(".glb"))
    except OSError:
        return 0
    taken = 0
    for name in names:
        path = os.path.join(folder, name)
        # A file still being written is left for the next look.
        if time.time() - os.path.getmtime(path) < 0.3:
            continue
        try:
            import_glb(context, path, one_unit_is_mm)
            taken += 1
        finally:
            try:
                os.remove(path)
            except OSError:
                pass
    return taken


# ---- the interface --------------------------------------------------------

def _settings(context):
    return context.window_manager.mechwright


class MechwrightSettings(bpy.types.PropertyGroup):
    one_unit_is_mm: bpy.props.BoolProperty(
        name="1 unit = 1 mm",
        description="Treat one Blender unit as one millimetre, whatever the scene's units say. "
        "Leave off to use the scene's units, so a 2 cm cube stays 2 cm",
        default=False,
    )
    receive: bpy.props.BoolProperty(
        name="Receive from Mechwright",
        description="Bring in models as soon as Mechwright's \"Send to Blender\" is used",
        default=True,
    )


class MECHWRIGHT_OT_send(bpy.types.Operator):
    bl_idname = "mechwright.send"
    bl_label = "Send Selected to Mechwright"
    bl_description = "Open the selected objects in Mechwright Studio as solid parts, with their modifiers applied"

    def execute(self, context):
        try:
            n = send_objects(context, context.selected_objects, _settings(context).one_unit_is_mm)
        except BridgeError as e:
            self.report({"ERROR"}, str(e))
            return {"CANCELLED"}
        self.report({"INFO"}, "Sent %d object(s) to Mechwright Studio." % n)
        return {"FINISHED"}


class MECHWRIGHT_OT_fetch(bpy.types.Operator):
    bl_idname = "mechwright.fetch"
    bl_label = "Get Model from Mechwright"
    bl_description = "Bring in what is selected in Mechwright Studio, or the whole model, in its colours"
    bl_options = {"REGISTER", "UNDO"}

    def execute(self, context):
        try:
            new = fetch_model(context, _settings(context).one_unit_is_mm)
        except BridgeError as e:
            self.report({"ERROR"}, str(e))
            return {"CANCELLED"}
        self.report({"INFO"}, "Brought in %d part(s) from Mechwright Studio." % len(new))
        return {"FINISHED"}


class MECHWRIGHT_PT_panel(bpy.types.Panel):
    bl_label = "Mechwright Studio"
    bl_idname = "MECHWRIGHT_PT_panel"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "Mechwright"

    def draw(self, context):
        layout = self.layout
        s = _settings(context)
        layout.operator("mechwright.send", icon="EXPORT")
        layout.operator("mechwright.fetch", icon="IMPORT")
        layout.prop(s, "receive")
        layout.prop(s, "one_unit_is_mm")


def _menu_export(self, context):
    self.layout.operator("mechwright.send", text="Mechwright Studio (selected)")


def _menu_import(self, context):
    self.layout.operator("mechwright.fetch", text="Mechwright Studio (open model)")


_last_card = 0.0


def _watch():
    """Runs about once a second while Blender is open."""
    global _last_card
    context = bpy.context
    wm = getattr(context, "window_manager", None)
    s = getattr(wm, "mechwright", None)
    if s is None or not s.receive:
        return WATCH_EVERY
    now = time.time()
    if now - _last_card > 3.0:
        _last_card = now
        write_own_card()
    try:
        take_waiting(context, s.one_unit_is_mm)
    except Exception as e:  # never let a bad file stop the watch
        print("Mechwright Bridge:", e)
    return WATCH_EVERY


_classes = (MechwrightSettings, MECHWRIGHT_OT_send, MECHWRIGHT_OT_fetch, MECHWRIGHT_PT_panel)


def register():
    for c in _classes:
        bpy.utils.register_class(c)
    bpy.types.WindowManager.mechwright = bpy.props.PointerProperty(type=MechwrightSettings)
    bpy.types.TOPBAR_MT_file_export.append(_menu_export)
    bpy.types.TOPBAR_MT_file_import.append(_menu_import)
    if not bpy.app.timers.is_registered(_watch):
        bpy.app.timers.register(_watch, first_interval=WATCH_EVERY, persistent=True)


def unregister():
    if bpy.app.timers.is_registered(_watch):
        bpy.app.timers.unregister(_watch)
    bpy.types.TOPBAR_MT_file_import.remove(_menu_import)
    bpy.types.TOPBAR_MT_file_export.remove(_menu_export)
    del bpy.types.WindowManager.mechwright
    for c in reversed(_classes):
        bpy.utils.unregister_class(c)


if __name__ == "__main__":
    register()
