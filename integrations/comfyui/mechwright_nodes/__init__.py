# Mechwright Studio nodes for ComfyUI.
#
# Install: copy the folder "mechwright_nodes" into ComfyUI/custom_nodes and
# restart ComfyUI. The nodes are under "Mechwright" in the node menu.
#
# The nodes run the Mechwright Studio program that is installed on this
# computer. Start Mechwright Studio once so it can be found, or set the
# MECHWRIGHT_EXE environment variable to the path of the program.
#
# Copyright (c) Geekatplay Studio. MIT licence, for these nodes only.

import http.client
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import uuid

TOKEN_HEADER = "X-Geekatplay-Token"
MESH_FORMATS = ["stl", "3mf", "obj", "glb", "ply"]
VIEWS = ["iso", "front", "back", "left", "right", "top", "bottom", "custom"]

EXAMPLE_SCRIPT = """# A small tray. Change the numbers and queue again.
wall = 2
tray = add_box width=60 depth=40 height=20 wall=wall name="tray"
"""


# ---- finding and running the program ---------------------------------------

def _shared_dir():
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


def read_card():
    try:
        with open(os.path.join(_shared_dir(), "apps", "mechwright.json"), encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def find_exe():
    """The Mechwright Studio program: MECHWRIGHT_EXE, the place it last
    ran from, or `mechwright` on the PATH."""
    for candidate in (os.environ.get("MECHWRIGHT_EXE"), read_card().get("exe"), shutil.which("mechwright")):
        if candidate and os.path.isfile(candidate):
            return candidate
    raise RuntimeError(
        "Mechwright Studio was not found. Start it once, or set MECHWRIGHT_EXE to the path of the program."
    )


def run(args, timeout=600):
    """Run the program without a window and return what it printed."""
    flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
    done = subprocess.run([find_exe(), *args], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=timeout, creationflags=flags)
    if done.returncode != 0:
        raise RuntimeError((done.stderr or done.stdout or "Mechwright Studio failed.").strip())
    return done.stdout


def call(tool, arguments, project=None, save=False):
    """Run one tool of the Mechwright API. Returns its JSON result."""
    args = ["--call", tool, json.dumps(arguments)]
    if project:
        args += ["--project", project]
        if save:
            args.append("--save")
    out = run(args)
    try:
        return json.loads(out)
    except ValueError:
        return {"text": out.strip()}


# ---- files -----------------------------------------------------------------

def output_dir():
    """ComfyUI's output folder, in a "mechwright" folder of its own."""
    try:
        import folder_paths  # part of ComfyUI

        base = folder_paths.get_output_directory()
    except Exception:
        base = tempfile.gettempdir()
    path = os.path.join(base, "mechwright")
    os.makedirs(path, exist_ok=True)
    return path


def fresh(prefix, ext):
    safe = "".join(c if c.isalnum() or c in "-_" else "_" for c in (prefix or "mechwright")) or "mechwright"
    return os.path.join(output_dir(), "%s_%s.%s" % (safe, uuid.uuid4().hex[:8], ext))


def need_file(path, what):
    path = (path or "").strip().strip('"')
    if not path or not os.path.isfile(path):
        raise RuntimeError("%s: there is no file at %r." % (what, path))
    return os.path.abspath(path)


def new_project(prefix, base=None):
    """A project file for a node to change: a copy of `base`, or empty."""
    path = fresh(prefix, "gpb")
    if base and base.strip():
        shutil.copyfile(need_file(base, "Project"), path)
    else:
        empty = fresh("empty", "mws")
        with open(empty, "w", encoding="utf-8") as f:
            f.write("# empty\n")
        try:
            run(["--run", empty, "--out", path])
        finally:
            os.remove(empty)
    return path


# ---- the open window ---------------------------------------------------------

def window_request(method, path, body=None, timeout=25.0):
    inbox = read_card().get("inbox") or {}
    port, token = inbox.get("port"), inbox.get("token")
    if not port or not token:
        raise RuntimeError("Mechwright Studio is not open.")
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
        raise RuntimeError("Mechwright Studio is not open.")
    if not answer.get("ok"):
        raise RuntimeError(answer.get("error") or "Mechwright Studio refused the request.")
    return answer


def window_open():
    try:
        window_request("GET", "/ping", timeout=2.0)
        return True
    except RuntimeError:
        return False


def show_in_window(path):
    """Open a file in the Mechwright window, starting it if need be."""
    if window_open():
        window_request("POST", "/open", {"path": path, "source": "comfyui"})
        return "Sent to the open Mechwright Studio window."
    subprocess.Popen([find_exe(), path])
    return "Started Mechwright Studio with the file."


# ---- pictures ----------------------------------------------------------------

def load_image(path):
    """A PNG as a ComfyUI image: a 1 x height x width x 3 tensor, 0 to 1."""
    import numpy as np
    import torch
    from PIL import Image

    with Image.open(path) as im:
        pixels = np.asarray(im.convert("RGB"), dtype=np.float32) / 255.0
    return torch.from_numpy(pixels)[None,]


# ---- nodes -------------------------------------------------------------------

PATH_IN = ("STRING", {"forceInput": True})
OPTIONAL_PATH = ("STRING", {"default": "", "tooltip": "A .gpb project to build on. Leave empty to start from nothing."})


class MechwrightBuild:
    """Run a build script and get a project."""

    @classmethod
    def INPUT_TYPES(cls):
        return {
            "required": {"script": ("STRING", {"multiline": True, "default": EXAMPLE_SCRIPT})},
            "optional": {"project": OPTIONAL_PATH},
        }

    RETURN_TYPES = ("STRING", "STRING")
    RETURN_NAMES = ("project", "parts")
    FUNCTION = "build"
    CATEGORY = "Mechwright"
    DESCRIPTION = "Builds a design from a Mechwright build script (.mws). Gives the project file and a list of its parts."

    def build(self, script, project=""):
        out = fresh("build", "gpb")
        source = fresh("build", "mws")
        with open(source, "w", encoding="utf-8") as f:
            f.write(script)
        args = ["--run", source, "--out", out]
        if project and project.strip():
            args += ["--project", need_file(project, "Project")]
        try:
            run(args)
        finally:
            os.remove(source)
        return (out, json.dumps(call("list_parts", {}, out), indent=1))


class MechwrightTool:
    """Run any one tool of the Mechwright API on a project."""

    @classmethod
    def INPUT_TYPES(cls):
        return {
            "required": {
                "tool": ("STRING", {"default": "add_gear"}),
                "arguments": ("STRING", {"multiline": True, "default": '{"teeth": 20, "module": 2, "thickness": 6}'}),
            },
            "optional": {"project": OPTIONAL_PATH},
        }

    RETURN_TYPES = ("STRING", "STRING")
    RETURN_NAMES = ("project", "result")
    FUNCTION = "tool"
    CATEGORY = "Mechwright"
    DESCRIPTION = "Calls one Mechwright tool (see docs/API.md) with JSON arguments. The project given is not changed: the result is a new project file."

    def tool(self, tool, arguments, project=""):
        try:
            parsed = json.loads(arguments) if arguments.strip() else {}
        except ValueError as e:
            raise RuntimeError("The arguments are not valid JSON: %s" % e)
        out = new_project(tool, project)
        result = call(tool.strip(), parsed, out, save=True)
        return (out, json.dumps(result, indent=1))


class MechwrightImportMesh:
    """Turn a mesh file (for example from a 3D generator node) into a part."""

    @classmethod
    def INPUT_TYPES(cls):
        return {
            "required": {
                "mesh_path": ("STRING", {"default": "", "tooltip": "An .stl, .obj or .3mf file."}),
                "scale": ("FLOAT", {"default": 1.0, "min": 0.0001, "max": 100000.0, "step": 0.01, "tooltip": "Multiplies every size. 1000 for a file in metres, 25.4 for inches."}),
                "repair": ("BOOLEAN", {"default": True, "tooltip": "Close holes and fix faces so the mesh is a printable solid."}),
            },
            "optional": {"project": OPTIONAL_PATH},
        }

    RETURN_TYPES = ("STRING", "STRING")
    RETURN_NAMES = ("project", "report")
    FUNCTION = "bring_in"
    CATEGORY = "Mechwright"
    DESCRIPTION = "Brings a mesh into a Mechwright project as solid parts in millimetres, mended if it is not closed."

    def bring_in(self, mesh_path, scale, repair, project=""):
        mesh = need_file(mesh_path, "Mesh")
        out = new_project("import", project)
        result = call("import_mesh", {"path": mesh, "scale": scale, "repair": repair}, out, save=True)
        return (out, json.dumps(result, indent=1))


class MechwrightExport:
    """Write a project as a mesh file."""

    @classmethod
    def INPUT_TYPES(cls):
        return {
            "required": {
                "project": PATH_IN,
                "format": (MESH_FORMATS, {"default": "stl"}),
                "filename_prefix": ("STRING", {"default": "mechwright"}),
            }
        }

    RETURN_TYPES = ("STRING",)
    RETURN_NAMES = ("mesh_path",)
    FUNCTION = "export"
    CATEGORY = "Mechwright"
    OUTPUT_NODE = True
    DESCRIPTION = "Writes the parts of a project to ComfyUI's output folder: 3MF for slicers, STL for anything, GLB with colours for viewers."

    def export(self, project, format, filename_prefix):
        path = fresh(filename_prefix, format)
        call("export", {"path": path}, need_file(project, "Project"))
        return {"ui": {"text": [path]}, "result": (path,)}


class MechwrightSnapshot:
    """A picture of a project, as an image for other nodes."""

    @classmethod
    def INPUT_TYPES(cls):
        return {
            "required": {
                "project": PATH_IN,
                "view": (VIEWS, {"default": "iso"}),
                "azimuth": ("FLOAT", {"default": 35.0, "min": -360.0, "max": 360.0, "step": 1.0, "tooltip": "Used with the custom view: turn around the vertical axis, degrees."}),
                "elevation": ("FLOAT", {"default": 25.0, "min": -90.0, "max": 90.0, "step": 1.0, "tooltip": "Used with the custom view: height of the eye, degrees."}),
                "width": ("INT", {"default": 768, "min": 64, "max": 1024, "step": 8}),
                "height": ("INT", {"default": 768, "min": 64, "max": 1024, "step": 8}),
            }
        }

    RETURN_TYPES = ("IMAGE",)
    FUNCTION = "picture"
    CATEGORY = "Mechwright"
    DESCRIPTION = "Draws the project in its colours. Use it as a guide picture for image models, or to check a build."

    def picture(self, project, view, azimuth, elevation, width, height):
        path = fresh("snapshot", "png")
        arguments = {"path": path, "width": width, "height": height}
        if view == "custom":
            arguments.update({"azimuth": azimuth, "elevation": elevation})
        else:
            arguments["view"] = view
        call("snapshot", arguments, need_file(project, "Project"))
        return (load_image(path),)


class MechwrightShow:
    """Open a project or a mesh in the Mechwright Studio window."""

    @classmethod
    def INPUT_TYPES(cls):
        return {"required": {"path": PATH_IN}}

    RETURN_TYPES = ()
    FUNCTION = "show"
    CATEGORY = "Mechwright"
    OUTPUT_NODE = True
    DESCRIPTION = "Hands a project (.gpb) or a mesh (.stl, .obj, .3mf) to Mechwright Studio: the open window, or a new one."

    def show(self, path):
        return {"ui": {"text": [show_in_window(need_file(path, "File"))]}}


class MechwrightFromWindow:
    """The model that is open in Mechwright Studio right now."""

    @classmethod
    def INPUT_TYPES(cls):
        return {"required": {"format": (MESH_FORMATS, {"default": "stl"})}}

    RETURN_TYPES = ("STRING", "STRING")
    RETURN_NAMES = ("mesh_path", "project")
    FUNCTION = "fetch"
    CATEGORY = "Mechwright"
    DESCRIPTION = "Takes what is selected in the open Mechwright window, or the whole model, as a mesh file and as a project."

    @classmethod
    def IS_CHANGED(cls, **_):
        # The window may have changed since the last run.
        return time.time()

    def fetch(self, format):
        path = fresh("window", format)
        window_request("POST", "/export", {"path": path})
        # A project of the same parts, for the nodes that take one.
        solid = path if format in ("stl", "obj", "3mf") else fresh("window", "3mf")
        if solid != path:
            window_request("POST", "/export", {"path": solid})
        project = new_project("window")
        call("import_mesh", {"path": solid}, project, save=True)
        return (path, project)


NODE_CLASS_MAPPINGS = {
    "MechwrightBuild": MechwrightBuild,
    "MechwrightTool": MechwrightTool,
    "MechwrightImportMesh": MechwrightImportMesh,
    "MechwrightExport": MechwrightExport,
    "MechwrightSnapshot": MechwrightSnapshot,
    "MechwrightShow": MechwrightShow,
    "MechwrightFromWindow": MechwrightFromWindow,
}

NODE_DISPLAY_NAME_MAPPINGS = {
    "MechwrightBuild": "Mechwright: Build from Script",
    "MechwrightTool": "Mechwright: Run Tool",
    "MechwrightImportMesh": "Mechwright: Mesh to Solid Part",
    "MechwrightExport": "Mechwright: Export Mesh",
    "MechwrightSnapshot": "Mechwright: Picture",
    "MechwrightShow": "Mechwright: Show in Window",
    "MechwrightFromWindow": "Mechwright: Model from Window",
}

__all__ = ["NODE_CLASS_MAPPINGS", "NODE_DISPLAY_NAME_MAPPINGS"]
