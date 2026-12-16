"""One frame of the Spacetime galaxy, built for Blender (Z-up) from the film's
camera key at 47 s. Run inside Blender via the MCP addon or `blender -b -P`.

Numbers mirror src/films/spacetime_benchmark.rs: four arms, wind 10.5, radius
2.7, camera (0.22, 3.18, 11.0) looking at (0, -2.62, 0), 32 mm.
"""

import math
import random

import bpy

OUT = "/home/autcir/.cache/bench-spacetime/blender/f47b.png"
RADIUS = 2.70
SEED = 47
CAM = (0.22, 3.18, 11.0)
LOOK = (0.0, -2.62, 0.0)
LENS = 32.0


def h(i, salt):
    v = math.sin(i * 12.9898 + salt * 78.233) * 43758.5453
    return v - math.floor(v)


def to_blender(p):
    x, y, z = p
    return (x, -z, y)


def clear():
    bpy.ops.wm.read_homefile(use_empty=True)


def camera():
    cam = bpy.data.cameras.new("cam")
    obj = bpy.data.objects.new("cam", cam)
    bpy.context.collection.objects.link(obj)
    obj.location = to_blender(CAM)
    cam.lens = LENS
    cam.sensor_width = 36.0
    cam.sensor_fit = "AUTO"
    target = bpy.data.objects.new("target", None)
    bpy.context.collection.objects.link(target)
    target.location = to_blender(LOOK)
    t = obj.constraints.new("TRACK_TO")
    t.target = target
    t.track_axis = "TRACK_NEGATIVE_Z"
    t.up_axis = "UP_Y"
    bpy.context.scene.camera = obj
    return obj


def grid():
    """Ground grid as thin quads: crisp lines without a shader network."""
    half = 60.0
    step = 0.8
    width = 0.010
    verts = []
    faces = []
    n = int(half / step)
    for k in range(-n, n + 1):
        c = k * step
        base = len(verts)
        for sx, sz in ((-half, c - width), (half, c - width), (half, c + width), (-half, c + width)):
            verts.append((sx, sz, 0.0))
        faces.append((base, base + 1, base + 2, base + 3))
        base = len(verts)
        for sz, sx in ((-half, c - width), (half, c - width), (half, c + width), (-half, c + width)):
            verts.append((sx, sz, 0.0))
        faces.append((base, base + 1, base + 2, base + 3))
    mesh = bpy.data.meshes.new("grid")
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    obj = bpy.data.objects.new("grid", mesh)
    bpy.context.collection.objects.link(obj)
    mat = bpy.data.materials.new("gridline")
    mat.use_nodes = True
    out = mat.node_tree.nodes["Material Output"]
    emit = mat.node_tree.nodes.new("ShaderNodeEmission")
    emit.inputs["Color"].default_value = (0.10, 0.16, 0.24, 1)
    emit.inputs["Strength"].default_value = 1.0
    mat.node_tree.links.new(emit.outputs["Emission"], out.inputs["Surface"])
    mesh.materials.append(mat)
    return obj


def galaxy_points():
    pts = []
    rnd = random.Random(SEED)
    for _ in range(20000):
        rr = RADIUS * (0.05 + 0.95 * math.sqrt(rnd.random()))
        a = rnd.random() * 2 * math.pi
        pts.append((math.cos(a) * rr, math.sin(a) * rr, (rnd.random() - 0.5) * 0.05, 0.12))
    for i in range(60000):
        rr = RADIUS * (0.10 + 0.90 * h(i, 1) ** 0.72)
        frac = rr / RADIUS
        arm = (i % 4) * (math.pi * 0.5)
        scatter = (h(i, 2) - 0.5) * (0.34 + 0.30 * (1.0 - frac))
        a = arm + 10.5 * frac + 0.30 + scatter
        pts.append((math.cos(a) * rr, math.sin(a) * rr, (h(i, 3) - 0.5) * 0.04, 0.90 if frac < 0.24 else 0.30))
    for i in range(12000):
        rr = RADIUS * 0.32 * math.sqrt(h(i, 4))
        a = h(i, 5) * 2 * math.pi
        pts.append((math.cos(a) * rr, math.sin(a) * rr, (h(i, 6) - 0.5) * 0.04, 1.0))
    return pts


def galaxy():
    cam = bpy.data.objects["cam"].location
    look = (0.0, 0.0, -2.62)
    fwd = [look[k] - cam[k] for k in range(3)]
    ln = math.sqrt(sum(c * c for c in fwd))
    fwd = [c / ln for c in fwd]
    up = [0.0, 0.0, 1.0]
    right = [fwd[1] * up[2] - fwd[2] * up[1], fwd[2] * up[0] - fwd[0] * up[2], fwd[0] * up[1] - fwd[1] * up[0]]
    rl = math.sqrt(sum(c * c for c in right))
    right = [c / rl for c in right]
    up2 = [right[1] * fwd[2] - right[2] * fwd[1], right[2] * fwd[0] - right[0] * fwd[2], right[0] * fwd[1] - right[1] * fwd[0]]

    pts = galaxy_points()
    verts = []
    faces = []
    heat = []
    for (x, y, z, k) in pts:
        p = to_blender((x, 0.0, y))
        p = (p[0], p[1], p[2] + z)
        s = 0.012
        base = len(verts)
        for du, dv in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
            verts.append((p[0] + (right[0] * du + up2[0] * dv) * s,
                          p[1] + (right[1] * du + up2[1] * dv) * s,
                          p[2] + (right[2] * du + up2[2] * dv) * s))
            heat.append(k)
        faces.append((base, base + 1, base + 2, base + 3))

    mesh = bpy.data.meshes.new("galaxy")
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    attr = mesh.attributes.new("heat", "FLOAT", "POINT")
    for i, k in enumerate(heat):
        attr.data[i].value = k
    obj = bpy.data.objects.new("galaxy", mesh)
    bpy.context.collection.objects.link(obj)

    mat = bpy.data.materials.new("dust")
    mat.use_nodes = True
    nt = mat.node_tree
    out = nt.nodes["Material Output"]
    emit = nt.nodes.new("ShaderNodeEmission")
    emit.inputs["Strength"].default_value = 9.0
    heatn = nt.nodes.new("ShaderNodeAttribute")
    heatn.attribute_name = "heat"
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.elements[0].position = 0.0
    ramp.color_ramp.elements[0].color = (0.28, 0.48, 1.0, 1)
    ramp.color_ramp.elements[1].position = 0.75
    ramp.color_ramp.elements[1].color = (1.0, 0.80, 0.52, 1)
    nt.links.new(heatn.outputs["Fac"], ramp.inputs["Fac"])
    nt.links.new(ramp.outputs["Color"], emit.inputs["Color"])
    nt.links.new(emit.outputs["Emission"], out.inputs["Surface"])
    mesh.materials.append(mat)
    return obj


def world():
    w = bpy.data.worlds.new("space")
    w.use_nodes = True
    bg = w.node_tree.nodes["Background"]
    bg.inputs["Color"].default_value = (0.004, 0.007, 0.014, 1)
    bg.inputs["Strength"].default_value = 1.0
    bpy.context.scene.world = w


def compositor():
    try:
        scene = bpy.context.scene
        tree = bpy.data.node_groups.new("comp", "CompositorNodeTree")
        tree.interface.new_socket("Image", in_out="OUTPUT", socket_type="NodeSocketColor")
        rl = tree.nodes.new("CompositorNodeRLayers")
        glare = tree.nodes.new("CompositorNodeGlare")
        glare.inputs["Type"].default_value = "Fog Glow"
        glare.inputs["Quality"].default_value = "High"
        glare.inputs["Threshold"].default_value = 0.9
        glare.inputs["Size"].default_value = 7
        out = tree.nodes.new("NodeGroupOutput")
        tree.links.new(rl.outputs["Image"], glare.inputs["Image"])
        tree.links.new(glare.outputs["Image"], out.inputs[0])
        scene.use_nodes = True
        scene.compositing_node_group = tree
    except Exception as e:
        print("compositor skipped:", e)


def render():
    scene = bpy.context.scene
    scene.render.engine = "BLENDER_EEVEE"
    scene.render.resolution_x = 360
    scene.render.resolution_y = 640
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGB"
    scene.render.filepath = OUT
    scene.eevee.taa_render_samples = 64
    scene.view_settings.view_transform = "AgX"
    try:
        scene.view_settings.look = "AgX - Medium High Contrast"
    except TypeError:
        pass
    bpy.ops.render.render(write_still=True)


def main():
    clear()
    camera()
    grid()
    galaxy()
    world()
    compositor()
    render()
    print("WROTE", OUT)


main()
