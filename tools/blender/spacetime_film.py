"""The Spacetime film in Blender (Z-up), in seven segments over one timeline.

Run headless, one segment per process:
  blender -b -P tools/blender/spacetime_film.py -- --seg 1 --out seg1/frame_ --anim --samples 32
  blender -b -P tools/blender/spacetime_film.py -- --seg 6 --out x.png --frame 120

Segment lengths at 24 fps follow the native 30 fps timeline of
src/films/spacetime_benchmark.rs (2306 frames, 76.87 s), captions in
assets/spacetime-benchmark.ass: galaxy and disk, planets grow, collision,
orbits, Milky Way and dark matter, black hole, closing collapse. Stitch the
segment folders and burn the ASS in with ffmpeg.

The dust is real volumetric matter: a smoke domain baked from closed emitter
cubes along the arms, which Cycles reads with the scene sun and core point.
"""

import math
import os
import random
import sys

import bpy

RADIUS = 2.70
SEED = 47
CAM = (0.0, -8.4, 6.4)
LOOK = (0.0, 0.0, 0.30)
LENS = 30.0
FPS = 24
CLIP_FRAMES = 240
GALAXY_Z = 0.30

argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []


def arg(name, default):
    return argv[argv.index(name) + 1] if name in argv else default


OUT = arg("--out", "/home/autcir/.cache/bench-spacetime/blender/frame.png")
FRAME = int(arg("--frame", "0"))
WIDTH = int(arg("--width", "360"))
HEIGHT = int(arg("--height", "640"))
SAMPLES = int(arg("--samples", "48"))
RES = int(arg("--res", "80"))
ANIM = "--anim" in argv
SEG_FRAMES = {1: 252, 2: 389, 3: 149, 4: 218, 5: 372, 6: 281, 7: 184}
SEG = int(arg("--seg", "1"))
CLIP_FRAMES = SEG_FRAMES[SEG]


def h(i, salt):
    v = math.sin(i * 12.9898 + salt * 78.233) * 43758.5453
    return v - math.floor(v)


def linearize(obj):
    """Blender 5 keeps fcurves inside action layers; older builds expose them
    on the action. Walk both shapes so the clip has no ease in or out."""
    ad = obj.animation_data
    if not ad or not ad.action:
        return
    act = ad.action
    curves = list(getattr(act, "fcurves", []))
    if not curves:
        for layer in getattr(act, "layers", []):
            for strip in getattr(layer, "strips", []):
                for bag in getattr(strip, "channelbags", []):
                    curves += list(getattr(bag, "fcurves", []))
    for fc in curves:
        for kp in fc.keyframe_points:
            kp.interpolation = "LINEAR"


def clear():
    bpy.ops.wm.read_homefile(use_empty=True)


def camera():
    cam = bpy.data.cameras.new("cam")
    obj = bpy.data.objects.new("cam", cam)
    bpy.context.collection.objects.link(obj)
    obj.location = CAM
    cam.lens = LENS
    cam.sensor_width = 36.0
    cam.sensor_fit = "AUTO"
    target = bpy.data.objects.new("target", None)
    bpy.context.collection.objects.link(target)
    target.location = LOOK
    t = obj.constraints.new("TRACK_TO")
    t.target = target
    t.track_axis = "TRACK_NEGATIVE_Z"
    t.up_axis = "UP_Y"
    bpy.context.scene.camera = obj
    # A slow, honest dolly over the clip: the galaxy grows in frame while the
    # vanishing point holds, so nothing jumps between frames.
    obj.keyframe_insert("location", frame=1)
    obj.location = (CAM[0] + 0.12, CAM[1] + 0.60, CAM[2] - 0.22)
    obj.keyframe_insert("location", frame=CLIP_FRAMES)
    linearize(obj)
    return obj


def floor():
    """Near-black glossy floor: the galaxy reflects on it, the grid floats just
    above it. Cycles does the reflection, no mirror hack."""
    mesh = bpy.data.meshes.new("floor")
    s = 120.0
    mesh.from_pydata([(-s, -s, 0), (s, -s, 0), (s, s, 0), (-s, s, 0)], [], [(0, 1, 2, 3)])
    mesh.update()
    obj = bpy.data.objects.new("floor", mesh)
    bpy.context.collection.objects.link(obj)
    mat = bpy.data.materials.new("floor")
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes["Principled BSDF"]
    bsdf.inputs["Base Color"].default_value = (0.006, 0.009, 0.016, 1)
    bsdf.inputs["Roughness"].default_value = 0.24
    mesh.materials.append(mat)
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
            verts.append((sx, sz, 0.004))
        faces.append((base, base + 1, base + 2, base + 3))
        base = len(verts)
        for sz, sx in ((-half, c - width), (half, c - width), (half, c + width), (-half, c + width)):
            verts.append((sx, sz, 0.004))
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
    emit.inputs["Color"].default_value = (0.045, 0.085, 0.150, 1)
    emit.inputs["Strength"].default_value = 0.55
    mat.node_tree.links.new(emit.outputs["Emission"], out.inputs["Surface"])
    mesh.materials.append(mat)
    return obj


def galaxy_points():
    pts = []
    rnd = random.Random(SEED)
    for _ in range(20000):
        rr = RADIUS * (0.05 + 0.95 * math.sqrt(rnd.random()))
        a = rnd.random() * 2 * math.pi
        pts.append((math.cos(a) * rr, math.sin(a) * rr, (rnd.random() - 0.5) * 0.05, 0.10))
    for i in range(60000):
        rr = RADIUS * (0.10 + 0.90 * h(i, 1) ** 0.72)
        frac = rr / RADIUS
        arm = (i % 4) * (math.pi * 0.5)
        scatter = (h(i, 2) - 0.5) * (0.17 + 0.15 * (1.0 - frac))
        a = arm + 6.0 * frac + 0.30 + scatter
        pts.append((math.cos(a) * rr, math.sin(a) * rr, (h(i, 3) - 0.5) * 0.04, 0.30 + 0.25 * (1.0 - frac)))
    for i in range(12000):
        rr = RADIUS * 0.32 * math.sqrt(h(i, 4))
        a = h(i, 5) * 2 * math.pi
        pts.append((math.cos(a) * rr, math.sin(a) * rr, (h(i, 6) - 0.5) * 0.04, 0.9))
    return pts


def galaxy(rot_end=-0.26):
    cam = bpy.data.objects["cam"]
    fwd = [LOOK[k] - cam.location[k] for k in range(3)]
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
        p = (x, y, GALAXY_Z + z)
        s = 0.0062
        base = len(verts)
        # Hexagon discs, not squares: round grains survive bloom without alpha.
        for j in range(6):
            a = j * math.pi / 3.0
            du = math.cos(a)
            dv = math.sin(a)
            verts.append((p[0] + (right[0] * du + up2[0] * dv) * s,
                          p[1] + (right[1] * du + up2[1] * dv) * s,
                          p[2] + (right[2] * du + up2[2] * dv) * s))
            heat.append(k)
        faces.append((base, base + 1, base + 2, base + 3, base + 4, base + 5))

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
    emit.inputs["Strength"].default_value = 1.35
    heatn = nt.nodes.new("ShaderNodeAttribute")
    heatn.attribute_name = "heat"
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.elements[0].position = 0.0
    ramp.color_ramp.elements[0].color = (0.30, 0.44, 0.86, 1)
    ramp.color_ramp.elements[1].position = 0.42
    ramp.color_ramp.elements[1].color = (0.96, 0.86, 0.70, 1)
    e = ramp.color_ramp.elements.new(1.0)
    e.color = (1.0, 0.97, 0.90, 1)
    nt.links.new(heatn.outputs["Fac"], ramp.inputs["Fac"])
    nt.links.new(ramp.outputs["Color"], emit.inputs["Color"])
    nt.links.new(emit.outputs["Emission"], out.inputs["Surface"])
    mesh.materials.append(mat)

    obj.keyframe_insert("rotation_euler", frame=1)
    obj.rotation_euler = (0.0, 0.0, rot_end)
    obj.keyframe_insert("rotation_euler", frame=CLIP_FRAMES)
    linearize(obj)
    return obj


def smoke():
    """Real volumetric matter: the domain bakes density from a glowing emitter
    shaped like the galaxy. Volume data, not a shader, so Cycles sees it even
    with no lights in the scene."""
    scene = bpy.context.scene
    size = RADIUS * 1.35
    mesh = bpy.data.meshes.new("dust")
    d = size
    z0, z1 = -0.5, 0.5
    verts = [(-d, -d, z0), (d, -d, z0), (d, d, z0), (-d, d, z0),
             (-d, -d, z1), (d, -d, z1), (d, d, z1), (-d, d, z1)]
    faces = [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4),
             (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)]
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    domain = bpy.data.objects.new("dust", mesh)
    domain.location = (0.0, 0.0, GALAXY_Z)
    bpy.context.collection.objects.link(domain)
    domain.display_type = "WIRE"

    mod = domain.modifiers.new("smoke", "FLUID")
    mod.fluid_type = "DOMAIN"
    settings = mod.domain_settings
    settings.domain_type = "GAS"
    settings.resolution_max = RES
    settings.cache_frame_end = CLIP_FRAMES
    settings.cache_type = "MODULAR"
    settings.cache_directory = "/home/autcir/.cache/bench-spacetime/blender/fluidcache"
    settings.use_noise = True
    settings.alpha = 0.4
    settings.vorticity = 0.35
    settings.dissolve_speed = 8
    settings.timesteps_max = 2
    mat = bpy.data.materials.new("dustmat")
    mat.use_nodes = True
    nt = mat.node_tree
    out = nt.nodes["Material Output"]
    # Same trap as the nebula: a new material ships with a white Principled
    # surface. On the domain it draws a solid slab over the galaxy.
    for node in list(nt.nodes):
        if node.type == "BSDF_PRINCIPLED":
            nt.nodes.remove(node)
    attr = nt.nodes.new("ShaderNodeAttribute")
    attr.attribute_name = "density"
    scale = nt.nodes.new("ShaderNodeMath")
    scale.operation = "MULTIPLY"
    scale.inputs[1].default_value = 0.8
    nt.links.new(attr.outputs["Fac"], scale.inputs[0])
    tint = nt.nodes.new("ShaderNodeValToRGB")
    tint.color_ramp.elements[0].position = 0.0
    tint.color_ramp.elements[0].color = (0.02, 0.05, 0.12, 1)
    tint.color_ramp.elements[1].position = 1.0
    tint.color_ramp.elements[1].color = (0.10, 0.22, 0.36, 1)
    nt.links.new(attr.outputs["Fac"], tint.inputs["Fac"])
    scatter = nt.nodes.new("ShaderNodeVolumeScatter")
    scatter.inputs["Anisotropy"].default_value = 0.3
    nt.links.new(tint.outputs["Color"], scatter.inputs["Color"])
    nt.links.new(scale.outputs["Value"], scatter.inputs["Density"])
    glow = nt.nodes.new("ShaderNodeEmission")
    glow.inputs["Color"].default_value = (0.06, 0.14, 0.28, 1)
    glow.inputs["Strength"].default_value = 1.1
    nt.links.new(scale.outputs["Value"], glow.inputs["Strength"])
    add = nt.nodes.new("ShaderNodeAddShader")
    nt.links.new(scatter.outputs["Volume"], add.inputs[0])
    nt.links.new(glow.outputs["Emission"], add.inputs[1])
    nt.links.new(add.outputs["Shader"], out.inputs["Volume"])
    mesh.materials.append(mat)

    # Emitter: a ring following the arms, so the baked density reads as clouds
    # inside the galaxy instead of a flat fog.
    emesh = bpy.data.meshes.new("emitter")
    verts = []
    faces = []
    for i in range(300):
        # Emitter blobs follow the same arms as the star grains, so the baked
        # density clouds the arms instead of fogging the whole disc. Closed
        # cubes: a flat quad has no interior, and inflow smoke is born inside
        # the emitter volume, so quads bake an empty domain.
        rr = RADIUS * (0.12 + 0.84 * h(i, 9) ** 0.8)
        frac = rr / RADIUS
        arm = (i % 4) * (math.pi * 0.5)
        scatter = (h(i, 10) - 0.5) * (0.17 + 0.15 * (1.0 - frac))
        a = arm + 6.0 * frac + 0.30 + scatter
        cx, cy = math.cos(a) * rr, math.sin(a) * rr
        base = len(verts)
        r = 0.10 + 0.06 * h(i, 11)
        for sx, sy, sz in ((-r, -r, -r), (r, -r, -r), (r, r, -r), (-r, r, -r),
                           (-r, -r, r), (r, -r, r), (r, r, r), (-r, r, r)):
            verts.append((cx + sx, cy + sy, sz))
        faces += [(base + 0, base + 3, base + 2, base + 1),
                  (base + 4, base + 5, base + 6, base + 7),
                  (base + 0, base + 1, base + 5, base + 4),
                  (base + 1, base + 2, base + 6, base + 5),
                  (base + 2, base + 3, base + 7, base + 6),
                  (base + 3, base + 0, base + 4, base + 7)]
    emesh.from_pydata(verts, [], faces)
    emesh.update()
    emitter = bpy.data.objects.new("emitter", emesh)
    emitter.location = (0.0, 0.0, GALAXY_Z)
    # The flow mesh only feeds the bake. Rendered, its quads show as white
    # squares over the arms (that was the checkerboard in smoke5).
    emitter.hide_render = True
    bpy.context.collection.objects.link(emitter)
    emod = emitter.modifiers.new("smoke", "FLUID")
    emod.fluid_type = "FLOW"
    es = emod.flow_settings
    es.flow_type = "SMOKE"
    es.flow_behavior = "INFLOW"
    es.density = 1.0
    es.surface_distance = 2.6
    es.use_inflow = True
    return domain, emitter


def bake():
    """Write the cache before rendering: the domain needs the frames it shows."""
    scene = bpy.context.scene
    for ob in bpy.data.objects:
        ob.select_set(False)
    domain = bpy.data.objects["dust"]
    domain.select_set(True)
    bpy.context.view_layer.objects.active = domain
    print("domain:", domain.name, "mods:", [m.name for m in domain.modifiers])
    try:
        bpy.ops.fluid.bake_all()
        print("BAKED")
    except Exception as e:
        print("bake failed:", e)


def lights():
    """Scatter volume needs something to scatter: a sun from above and a soft
    point at the galaxy centre. The dust emission is the visible glow."""
    sun_data = bpy.data.lights.new("sun", "SUN")
    sun_data.energy = 2.5
    sun_data.angle = 0.4
    sun = bpy.data.objects.new("sun", sun_data)
    sun.rotation_euler = (0.5, 0.2, 0.0)
    bpy.context.collection.objects.link(sun)

    pt_data = bpy.data.lights.new("core", "POINT")
    pt_data.energy = 18.0
    pt_data.color = (0.62, 0.80, 1.0)
    pt = bpy.data.objects.new("core", pt_data)
    pt.location = (0.0, 0.0, GALAXY_Z + 0.6)
    bpy.context.collection.objects.link(pt)
    return sun, pt


def nebula():
    """Smooth volumetric dust: an ellipsoid of Principled Volume whose density
    and emission come from noise clouds, lit by the scene sun and core point.
    Analytic noise, so no voxel squares and no bake step."""
    mesh = bpy.data.meshes.new("nebula")
    seg, ring = 48, 24
    verts = []
    faces = []
    for j in range(ring + 1):
        phi = math.pi * j / ring
        for i in range(seg):
            th = 2 * math.pi * i / seg
            verts.append((math.sin(phi) * math.cos(th), math.sin(phi) * math.sin(th), math.cos(phi)))
    for j in range(ring):
        for i in range(seg):
            a = j * seg + i
            b = j * seg + (i + 1) % seg
            c = (j + 1) * seg + (i + 1) % seg
            d = (j + 1) * seg + i
            faces.append((a, b, c, d))
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    obj = bpy.data.objects.new("nebula", mesh)
    obj.location = (0.0, 0.0, GALAXY_Z)
    obj.scale = (4.4, 4.4, 0.60)
    bpy.context.collection.objects.link(obj)

    mat = bpy.data.materials.new("nebula")
    mat.use_nodes = True
    nt = mat.node_tree
    out = nt.nodes["Material Output"]
    # A new material ships with a white Principled surface wired to Output:
    # left there, it draws the ellipsoid as a solid disc over the galaxy.
    for node in list(nt.nodes):
        if node.type == "BSDF_PRINCIPLED":
            nt.nodes.remove(node)

    coord = nt.nodes.new("ShaderNodeTexCoord")
    noise = nt.nodes.new("ShaderNodeTexNoise")
    noise.noise_dimensions = "3D"
    noise.inputs["Scale"].default_value = 2.0
    noise.inputs["Detail"].default_value = 9.0
    noise.inputs["Roughness"].default_value = 0.62
    nt.links.new(coord.outputs["Object"], noise.inputs["Vector"])

    carve = nt.nodes.new("ShaderNodeValToRGB")
    carve.color_ramp.elements[0].position = 0.42
    carve.color_ramp.elements[0].color = (0, 0, 0, 1)
    carve.color_ramp.elements[1].position = 0.62
    carve.color_ramp.elements[1].color = (1, 1, 1, 1)
    nt.links.new(noise.outputs["Fac"], carve.inputs["Fac"])

    length = nt.nodes.new("ShaderNodeVectorMath")
    length.operation = "LENGTH"
    nt.links.new(coord.outputs["Object"], length.inputs[0])
    fall = nt.nodes.new("ShaderNodeMapRange")
    fall.inputs["From Min"].default_value = 0.45
    fall.inputs["From Max"].default_value = 1.0
    fall.inputs["To Min"].default_value = 1.0
    fall.inputs["To Max"].default_value = 0.0
    fall.clamp = True
    nt.links.new(length.outputs["Value"], fall.inputs["Value"])

    # Color to float: take the red channel explicitly, it is the carve ramp.
    red = nt.nodes.new("ShaderNodeSeparateColor")
    nt.links.new(carve.outputs["Color"], red.inputs[0])
    shape = nt.nodes.new("ShaderNodeMath")
    shape.operation = "MULTIPLY"
    nt.links.new(red.outputs["Red"], shape.inputs[0])
    nt.links.new(fall.outputs["Result"], shape.inputs[1])

    density = nt.nodes.new("ShaderNodeMath")
    density.operation = "MULTIPLY"
    density.inputs[1].default_value = 0.24
    nt.links.new(shape.outputs["Value"], density.inputs[0])

    tint = nt.nodes.new("ShaderNodeValToRGB")
    tint.color_ramp.elements[0].position = 0.0
    tint.color_ramp.elements[0].color = (0.06, 0.16, 0.30, 1)
    tint.color_ramp.elements[1].position = 0.85
    tint.color_ramp.elements[1].color = (0.18, 0.40, 0.58, 1)
    nt.links.new(carve.outputs["Color"], tint.inputs["Fac"])

    glow = nt.nodes.new("ShaderNodeMath")
    glow.operation = "MULTIPLY"
    glow.inputs[1].default_value = 3.2
    nt.links.new(shape.outputs["Value"], glow.inputs[0])

    vol = nt.nodes.new("ShaderNodeVolumePrincipled")
    vol.inputs["Absorption Color"].default_value = (0.0, 0.0, 0.0, 1)
    vol.inputs["Anisotropy"].default_value = 0.35
    nt.links.new(density.outputs["Value"], vol.inputs["Density"])
    nt.links.new(tint.outputs["Color"], vol.inputs["Color"])
    nt.links.new(tint.outputs["Color"], vol.inputs["Emission Color"])
    nt.links.new(glow.outputs["Value"], vol.inputs["Emission Strength"])
    nt.links.new(vol.outputs["Volume"], out.inputs["Volume"])
    mesh.materials.append(mat)

    obj.keyframe_insert("rotation_euler", frame=1)
    obj.rotation_euler = (0.0, 0.0, -0.26)
    obj.keyframe_insert("rotation_euler", frame=CLIP_FRAMES)
    linearize(obj)
    return obj



def make_camera(pos_from, pos_to, look, lens=30.0):
    cam = bpy.data.cameras.new("cam")
    obj = bpy.data.objects.new("cam", cam)
    bpy.context.collection.objects.link(obj)
    obj.location = pos_from
    cam.lens = lens
    cam.sensor_width = 36.0
    cam.sensor_fit = "AUTO"
    target = bpy.data.objects.new("target", None)
    bpy.context.collection.objects.link(target)
    target.location = look
    t = obj.constraints.new("TRACK_TO")
    t.target = target
    t.track_axis = "TRACK_NEGATIVE_Z"
    t.up_axis = "UP_Y"
    bpy.context.scene.camera = obj
    obj.keyframe_insert("location", frame=1)
    obj.location = pos_to
    obj.keyframe_insert("location", frame=CLIP_FRAMES)
    linearize(obj)
    return obj


def mat_emission(name, color, strength):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    out = mat.node_tree.nodes["Material Output"]
    emit = mat.node_tree.nodes.new("ShaderNodeEmission")
    emit.inputs["Color"].default_value = (*color, 1)
    emit.inputs["Strength"].default_value = strength
    mat.node_tree.links.new(emit.outputs["Emission"], out.inputs["Surface"])
    return mat


def mat_planet(name, color, emit=0.22, rough=0.55):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes["Principled BSDF"]
    bsdf.inputs["Base Color"].default_value = (*color, 1)
    bsdf.inputs["Roughness"].default_value = rough
    bsdf.inputs["Emission Color"].default_value = (*color, 1)
    bsdf.inputs["Emission Strength"].default_value = emit
    return mat


def sphere(name, radius, mat, seg=28, rings=20):
    verts = []
    faces = []
    for j in range(rings + 1):
        phi = math.pi * j / rings
        for i in range(seg):
            th = 2 * math.pi * i / seg
            verts.append((radius * math.sin(phi) * math.cos(th),
                          radius * math.sin(phi) * math.sin(th),
                          radius * math.cos(phi)))
    for j in range(rings):
        for i in range(seg):
            a = j * seg + i
            b = j * seg + (i + 1) % seg
            c = (j + 1) * seg + (i + 1) % seg
            d = (j + 1) * seg + i
            faces.append((a, b, c, d))
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    mesh.materials.append(mat)
    return obj


def move_keys(obj, a, fa, b, fb):
    obj.location = a
    obj.keyframe_insert("location", frame=fa)
    obj.location = b
    obj.keyframe_insert("location", frame=fb)
    linearize(obj)


def grow_keys(obj, fa, fb, scale_to=1.0):
    obj.scale = (0.001, 0.001, 0.001)
    obj.keyframe_insert("scale", frame=max(1, fa))
    obj.scale = (scale_to, scale_to, scale_to)
    obj.keyframe_insert("scale", frame=min(CLIP_FRAMES, fb))
    linearize(obj)


def hex_discs(name, pts, size, mat, cam_pos):
    """Round grains billboarded toward the camera, with a heat float attr."""
    look = (0.0, 0.0, GALAXY_Z)
    fwd = [look[k] - cam_pos[k] for k in range(3)]
    ln = math.sqrt(sum(c * c for c in fwd))
    fwd = [c / ln for c in fwd]
    up = [0.0, 0.0, 1.0]
    right = [fwd[1] * up[2] - fwd[2] * up[1], fwd[2] * up[0] - fwd[0] * up[2], fwd[0] * up[1] - fwd[1] * up[0]]
    rl = math.sqrt(sum(c * c for c in right))
    right = [c / rl for c in right]
    up2 = [right[1] * fwd[2] - right[2] * fwd[1], right[2] * fwd[0] - right[0] * fwd[2], right[0] * fwd[1] - right[1] * fwd[0]]
    verts = []
    faces = []
    heat = []
    for (x, y, z, k) in pts:
        p = (x, y, GALAXY_Z + z)
        base = len(verts)
        for j in range(6):
            a = j * math.pi / 3.0
            du = math.cos(a)
            dv = math.sin(a)
            verts.append((p[0] + (right[0] * du + up2[0] * dv) * size,
                          p[1] + (right[1] * du + up2[1] * dv) * size,
                          p[2] + (right[2] * du + up2[2] * dv) * size))
            heat.append(k)
        faces.append((base, base + 1, base + 2, base + 3, base + 4, base + 5))
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    attr = mesh.attributes.new("heat", "FLOAT", "POINT")
    for i, k in enumerate(heat):
        attr.data[i].value = k
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    mesh.materials.append(mat)
    return obj


def heat_material(name, strength, stops):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    out = nt.nodes["Material Output"]
    emit = nt.nodes.new("ShaderNodeEmission")
    emit.inputs["Strength"].default_value = strength
    heatn = nt.nodes.new("ShaderNodeAttribute")
    heatn.attribute_name = "heat"
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.elements[0].position = 0.0
    ramp.color_ramp.elements[0].color = (*stops[0], 1)
    ramp.color_ramp.elements[1].position = 0.5
    ramp.color_ramp.elements[1].color = (*stops[1], 1)
    e = ramp.color_ramp.elements.new(1.0)
    e.color = (*stops[2], 1)
    nt.links.new(heatn.outputs["Fac"], ramp.inputs["Fac"])
    nt.links.new(ramp.outputs["Color"], emit.inputs["Color"])
    nt.links.new(emit.outputs["Emission"], out.inputs["Surface"])
    return mat


def ribbon_arc(name, radius, width, a0, a1, z, mat, steps=64):
    verts = []
    faces = []
    r_in, r_out = radius - width / 2, radius + width / 2
    for i in range(steps + 1):
        a = a0 + (a1 - a0) * i / steps
        verts.append((math.cos(a) * r_in, math.sin(a) * r_in, z))
        verts.append((math.cos(a) * r_out, math.sin(a) * r_out, z))
    for i in range(steps):
        b = 2 * i
        faces.append((b, b + 1, b + 3, b + 2))
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    mesh.materials.append(mat)
    return obj


def starfield(name, count, radius, size, mat, seed=7):
    verts = []
    faces = []
    rnd = random.Random(seed)
    for _ in range(count):
        th = rnd.random() * 2 * math.pi
        zz = 0.08 + 0.92 * rnd.random()
        rr = math.sqrt(max(0.0, 1 - zz * zz)) * radius
        cx, cy, cz = math.cos(th) * rr, math.sin(th) * rr, zz * radius
        base = len(verts)
        s = size * (0.6 + rnd.random())
        for dx, dy, dz in ((s, 0, 0), (-s, 0, 0), (0, s, 0), (0, -s, 0), (0, 0, s), (0, 0, -s)):
            verts.append((cx + dx, cy + dy, cz + dz))
        faces += [(base, base + 2, base + 4), (base + 2, base + 1, base + 4),
                  (base + 1, base + 3, base + 4), (base + 3, base, base + 4),
                  (base + 2, base, base + 5), (base + 1, base + 2, base + 5),
                  (base + 3, base + 1, base + 5), (base, base + 3, base + 5)]
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    mesh.materials.append(mat)
    return obj


def world():
    w = bpy.data.worlds.new("space")
    w.use_nodes = True
    bg = w.node_tree.nodes["Background"]
    bg.inputs["Color"].default_value = (0.003, 0.006, 0.013, 1)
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
        glare.inputs["Threshold"].default_value = 1.0
        glare.inputs["Size"].default_value = 7
        if "Strength" in glare.inputs:
            glare.inputs["Strength"].default_value = 0.50
        out = tree.nodes.new("NodeGroupOutput")
        tree.links.new(rl.outputs["Image"], glare.inputs["Image"])
        tree.links.new(glare.outputs["Image"], out.inputs[0])
        scene.use_nodes = True
        scene.compositing_node_group = tree
    except Exception as e:
        print("compositor skipped:", e)


def render():
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    # GPU first (this machine has an RTX): a CPU render at full threads cooks
    # the laptop for hours. OPTIX, then CUDA, then CPU as last resort.
    gpu_ok = False
    try:
        prefs = bpy.context.preferences.addons["cycles"].preferences
        for kind in ("OPTIX", "CUDA"):
            try:
                prefs.compute_device_type = kind
                prefs.get_devices()
                hits = [d for d in prefs.devices if d.type == kind]
                if hits:
                    for d in prefs.devices:
                        d.use = d.type == kind
                    gpu_ok = True
                    print("cycles device:", kind, hits[0].name)
                    break
            except Exception as e:
                print(kind, "unavailable:", e)
    except Exception as e:
        print("GPU setup failed:", e)
    scene.cycles.device = "GPU" if gpu_ok else "CPU"
    scene.cycles.samples = SAMPLES
    scene.cycles.use_denoising = True
    scene.cycles.max_bounces = 4
    scene.cycles.volume_bounces = 1
    scene.cycles.volume_step_rate = 0.8
    scene.cycles.volume_max_steps = 512
    scene.render.resolution_x = WIDTH
    scene.render.resolution_y = HEIGHT
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGB"
    scene.render.fps = FPS
    scene.frame_start = 1
    scene.frame_end = CLIP_FRAMES
    scene.view_settings.view_transform = "AgX"
    scene.view_settings.look = "AgX - Medium High Contrast"
    scene.view_settings.exposure = -0.9
    scene.render.filepath = OUT
    if ANIM:
        bpy.ops.render.render(animation=True)
    else:
        scene.frame_set(max(1, FRAME))
        bpy.ops.render.render(write_still=True)



def torus(name, radius, tube, mat, seg=56, tseg=14):
    verts = []
    faces = []
    for j in range(seg):
        a = 2 * math.pi * j / seg
        for i in range(tseg):
            b = 2 * math.pi * i / tseg
            verts.append(((radius + tube * math.cos(b)) * math.cos(a),
                          (radius + tube * math.cos(b)) * math.sin(a),
                          tube * math.sin(b)))
    for j in range(seg):
        for i in range(tseg):
            a0 = j * tseg + i
            b0 = j * tseg + (i + 1) % tseg
            c0 = ((j + 1) % seg) * tseg + (i + 1) % tseg
            d0 = ((j + 1) % seg) * tseg + i
            faces.append((a0, b0, c0, d0))
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    mesh.materials.append(mat)
    return obj


def seg1():
    camera()
    sun = sphere("sun", 0.17, mat_emission("sunmat", (1.0, 0.82, 0.55), 7.0))
    sun.location = (0.0, 0.0, GALAXY_Z)
    grow_keys(sun, 8, 130)
    galaxy(rot_end=-0.5)
    smoke()


def seg2():
    make_camera((0.0, -8.4, 6.4), (0.0, -3.6, 10.8), (0.0, 0.0, GALAXY_Z), 30.0)
    galaxy(rot_end=-1.15)
    smoke()
    sun = sphere("sun", 0.19, mat_emission("sunmat", (1.0, 0.82, 0.55), 7.0))
    sun.location = (0.0, 0.0, GALAXY_Z)
    grow_keys(sun, 1, 80)
    planets = [
        ("jupiter", 1.95, 0.17, (0.75, 0.80, 0.90), 25),
        ("saturn", 2.35, 0.21, (0.85, 0.75, 0.55), 100),
        ("uranus", 2.60, 0.12, (0.55, 0.85, 0.90), 150),
        ("neptune", 2.82, 0.12, (0.30, 0.45, 0.95), 195),
        ("mars", 1.50, 0.09, (0.90, 0.45, 0.25), 235),
        ("venus", 1.12, 0.12, (0.90, 0.80, 0.60), 265),
        ("earth", 1.30, 0.13, (0.25, 0.45, 0.90), 290),
    ]
    for k, (name, orbit, size, color, f0) in enumerate(planets):
        a = 0.6 + k * 1.7
        loc = (math.cos(a) * orbit, math.sin(a) * orbit, GALAXY_Z + 0.04)
        pl = sphere(name, size, mat_planet(name + "mat", color, 0.3))
        pl.location = loc
        grow_keys(pl, f0, f0 + 45)
        if name == "saturn":
            ring = torus("saturnring", size * 1.7, 0.028,
                         mat_emission("ringmat", (0.85, 0.78, 0.60), 0.9))
            ring.location = loc
            ring.rotation_euler = (1.25, 0.0, 0.4)
            grow_keys(ring, f0, f0 + 45)


def seg3():
    make_camera((0.0, -8.4, 1.9), (0.2, -7.8, 1.6), (0.0, 0.0, 0.95), 34.0)
    earth = sphere("earth", 0.42, mat_planet("earthmat", (0.15, 0.35, 0.75), 0.3))
    move_keys(earth, (-2.5, 0.55, 1.05), 1, (-0.45, 0.02, 0.98), 105)
    theia = sphere("theia", 0.34, mat_planet("theiamat", (0.55, 0.55, 0.52), 0.25))
    move_keys(theia, (2.1, -0.55, 1.20), 1, (0.48, 0.06, 1.02), 105)
    tan = sphere("tanplanet", 0.30, mat_planet("tanmat", (0.72, 0.62, 0.42), 0.3))
    move_keys(tan, (2.05, -0.50, 0.95), 1, (2.20, -0.55, 0.98), CLIP_FRAMES)
    moon = sphere("moon", 0.13, mat_planet("moonmat", (0.75, 0.75, 0.72), 0.35))
    grow_keys(moon, 98, 108)
    move_keys(moon, (0.05, 0.05, 1.00), 100, (-1.5, 1.0, 1.45), CLIP_FRAMES)
    # Dotted approach paths, faint against the dark.
    dotmat = mat_emission("dotmat", (0.55, 0.65, 0.85), 0.7)
    for name, a, b in (("patha", (2.6, 1.6, 2.2), (0.55, 0.15, 1.05)),
                       ("pathb", (-2.9, -1.5, 2.1), (-0.55, 0.10, 1.05))):
        pts = []
        for i in range(18):
            t = i / 17.0
            pts.append((a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t,
                        a[2] + (b[2] - a[2]) * t - GALAXY_Z, 0.4))
        hex_discs(name, pts, 0.028, dotmat, (0.0, -8.4, 1.9))
    # Debris burst: small cubes in one mesh, origin at the impact point.
    verts = []
    faces = []
    for i in range(420):
        th = h(i, 31) * 2 * math.pi
        rr = 0.70 * h(i, 32) ** 0.7
        cx = math.cos(th) * rr
        cy = math.sin(th) * rr * 0.7
        cz = (h(i, 33) - 0.5) * 0.8
        r = 0.015 + 0.028 * h(i, 34)
        base = len(verts)
        for sx, sy, sz in ((-r, -r, -r), (r, -r, -r), (r, r, -r), (-r, r, -r),
                           (-r, -r, r), (r, -r, r), (r, r, r), (-r, r, r)):
            verts.append((cx + sx, cy + sy, cz + sz))
        faces += [(base + 0, base + 3, base + 2, base + 1),
                  (base + 4, base + 5, base + 6, base + 7),
                  (base + 0, base + 1, base + 5, base + 4),
                  (base + 1, base + 2, base + 6, base + 5),
                  (base + 2, base + 3, base + 7, base + 6),
                  (base + 3, base + 0, base + 4, base + 7)]
    mesh = bpy.data.meshes.new("debris")
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    debris = bpy.data.objects.new("debris", mesh)
    debris.location = (0.05, 0.05, 1.0)
    bpy.context.collection.objects.link(debris)
    mesh.materials.append(mat_planet("debrismat", (0.42, 0.47, 0.58), 0.55, 0.8))
    grow_keys(debris, 99, 135, 1.3)


def seg4():
    make_camera((0.0, -9.2, 4.4), (0.0, -8.0, 5.4), (0.0, 0.0, 0.3), 30.0)
    sun = sphere("sun", 0.34, mat_emission("sunmat", (1.0, 0.80, 0.50), 6.0))
    sun.location = (0.0, 0.0, GALAXY_Z)
    orbiters = [
        (0.9, 0.07, (0.80, 0.75, 0.70), 2.6, 0.4),
        (1.4, 0.12, (0.30, 0.50, 0.95), 1.9, 2.2),
        (1.9, 0.11, (0.90, 0.60, 0.35), 1.35, 4.0),
        (2.4, 0.16, (0.75, 0.80, 0.90), 0.95, 1.1),
        (2.9, 0.13, (0.55, 0.85, 0.90), 0.70, 5.2),
        (3.3, 0.12, (0.35, 0.50, 0.95), 0.55, 3.0),
    ]
    ringmat = mat_emission("orbitmat", (0.35, 0.50, 0.75), 0.8)
    for k, (orbit, size, color, speed, phase) in enumerate(orbiters):
        ribbon_arc(f"orbit{k}", orbit, 0.02, 0.0, 2 * math.pi, GALAXY_Z, ringmat, 96)
        empty = bpy.data.objects.new(f"rot{k}", None)
        empty.location = (0.0, 0.0, GALAXY_Z)
        bpy.context.collection.objects.link(empty)
        pl = sphere(f"orb{k}", size, mat_planet(f"orbmat{k}", color, 0.55))
        pl.parent = empty
        pl.location = (math.cos(phase) * orbit, math.sin(phase) * orbit, 0.0)
        empty.rotation_euler = (0.0, 0.0, 0.0)
        empty.keyframe_insert("rotation_euler", frame=1)
        empty.rotation_euler = (0.0, 0.0, -speed)
        empty.keyframe_insert("rotation_euler", frame=CLIP_FRAMES)
        linearize(empty)


def seg5():
    make_camera((0.0, -5.2, 9.6), (0.0, -4.4, 10.6), (0.0, 0.0, GALAXY_Z), 30.0)
    galaxy(rot_end=-0.42)
    smoke()
    arc = ribbon_arc("predicted", 3.05, 0.14, -0.4, 3.6, GALAXY_Z - 0.04,
                     mat_emission("goldmat", (0.95, 0.66, 0.28), 1.5), 72)
    arc.rotation_euler = (0.0, 0.0, 0.0)
    arc.keyframe_insert("rotation_euler", frame=1)
    arc.rotation_euler = (0.0, 0.0, 0.5)
    arc.keyframe_insert("rotation_euler", frame=CLIP_FRAMES)
    linearize(arc)
    sun = sphere("sun", 0.19, mat_emission("sunmat", (1.0, 0.82, 0.55), 7.0))
    sun.location = (0.0, 0.0, GALAXY_Z)


def seg6():
    make_camera((0.0, -8.6, 2.6), (0.0, -7.8, 3.0), (0.0, 0.0, -0.7), 32.0)
    # Funnel: a displaced plane, solid below and wireframe lines above it.
    n = 30
    half = 15.0
    verts = []
    faces = []
    for j in range(n + 1):
        for i in range(n + 1):
            x = -half + 2 * half * i / n
            y = -half + 2 * half * j / n
            verts.append((x, y, -3.0 * math.exp(-(x * x + y * y) / 1.7)))
    for j in range(n):
        for i in range(n):
            a = j * (n + 1) + i
            faces.append((a, a + 1, a + n + 2, a + n + 1))
    mesh = bpy.data.meshes.new("funnel")
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    solid = bpy.data.objects.new("funnel", mesh)
    bpy.context.collection.objects.link(solid)
    mesh.materials.append(mat_planet("funnelmat", (0.010, 0.020, 0.040), 0.0, 0.35))
    for poly in mesh.polygons:
        poly.use_smooth = True
    # Orthogonal grid lines draped over the funnel, like the reference sheet.
    def fz(x, y):
        return -3.0 * math.exp(-(x * x + y * y) / 1.7) + 0.015
    lverts = []
    lfaces = []
    step = 0.8
    w = 0.012
    k = -18
    while k <= 18:
        c = k * step
        for along in range(76):
            t0 = -15.0 + 0.4 * along
            t1 = t0 + 0.4
            b = len(lverts)
            lverts.append((c - w, t0, fz(c - w, t0)))
            lverts.append((c + w, t0, fz(c + w, t0)))
            lverts.append((c - w, t1, fz(c - w, t1)))
            lverts.append((c + w, t1, fz(c + w, t1)))
            lfaces.append((b, b + 1, b + 3, b + 2))
            b = len(lverts)
            lverts.append((t0, c - w, fz(t0, c - w)))
            lverts.append((t0, c + w, fz(t0, c + w)))
            lverts.append((t1, c - w, fz(t1, c - w)))
            lverts.append((t1, c + w, fz(t1, c + w)))
            lfaces.append((b, b + 1, b + 3, b + 2))
        k += 1
    lmesh = bpy.data.meshes.new("funnellines")
    lmesh.from_pydata(lverts, [], lfaces)
    lmesh.update()
    lines = bpy.data.objects.new("funnellines", lmesh)
    bpy.context.collection.objects.link(lines)
    lmesh.materials.append(mat_emission("funline", (0.10, 0.20, 0.38), 0.9))
    black = sphere("blackhole", 0.52, mat_planet("bhmat", (0.0, 0.0, 0.0), 0.0, 1.0))
    black.location = (0.0, 0.0, 0.05)
    photon = torus("photon", 0.66, 0.05, mat_emission("photonmat", (1.0, 0.98, 0.95), 4.0))
    photon.location = (0.0, 0.0, 0.05)
    photon.rotation_euler = (0.38, 0.0, 0.25)
    lensarc = torus("lensarc", 1.12, 0.07, mat_emission("lensmat", (0.80, 0.86, 1.0), 2.4))
    lensarc.location = (0.0, 0.0, 0.05)
    lensarc.scale = (1.0, 1.0, 0.55)
    lensarc.rotation_euler = (0.38, 0.0, 0.25)
    pts = []
    for i in range(620):
        t = i / 620.0
        th = 1.75 - 1.45 * t
        rr = 3.4 - 2.65 * t
        spread = 0.10 + 0.30 * (1 - t)
        x = math.cos(th) * rr + (h(i, 21) - 0.5) * spread
        y = 0.55 * (1 - t) + (h(i, 22) - 0.5) * spread
        z = math.sin(th) * rr + 0.05 + (h(i, 23) - 0.5) * spread
        pts.append((x, y, z - GALAXY_Z, 0.30 + 0.70 * t))
    stream = hex_discs("stream", pts, 0.035,
                       heat_material("streammat", 1.6, [(0.40, 0.50, 0.70), (0.80, 0.85, 0.95), (1.0, 1.0, 1.0)]),
                       (0.0, -8.6, 2.6))
    stream.rotation_euler = (0.0, 0.0, 0.0)
    stream.keyframe_insert("rotation_euler", frame=1)
    stream.rotation_euler = (0.0, -0.55, 0.0)
    stream.keyframe_insert("rotation_euler", frame=CLIP_FRAMES)
    linearize(stream)


def seg7():
    make_camera((0.0, -8.8, 4.6), (0.0, -8.2, 5.0), (0.0, 0.0, 0.25), 30.0)
    rnd = random.Random(SEED)
    pts = []
    for _ in range(26000):
        rr = RADIUS * math.sqrt(rnd.random())
        a = rnd.random() * 2 * math.pi
        heat = max(0.25, 1.0 - rr / (RADIUS * 1.15))
        pts.append((math.cos(a) * rr, math.sin(a) * rr, (rnd.random() - 0.5) * 0.03, heat))
    disc = hex_discs("closingdisc", pts, 0.014,
                     heat_material("closingmat", 1.9, [(0.30, 0.38, 0.55), (0.85, 0.88, 0.95), (1.0, 0.92, 0.78)]),
                     (0.0, -8.8, 4.6))
    disc.scale = (1.0, 1.0, 1.0)
    disc.keyframe_insert("scale", frame=1)
    disc.keyframe_insert("rotation_euler", frame=1)
    disc.scale = (0.62, 0.62, 0.5)
    disc.keyframe_insert("scale", frame=140)
    disc.rotation_euler = (0.0, 0.0, -0.3)
    disc.keyframe_insert("rotation_euler", frame=CLIP_FRAMES)
    disc.keyframe_insert("scale", frame=CLIP_FRAMES)
    linearize(disc)
    sun = sphere("newsun", 0.30, mat_emission("sunmat", (1.0, 0.85, 0.60), 7.0))
    sun.location = (0.0, 0.0, GALAXY_Z)
    grow_keys(sun, 120, CLIP_FRAMES)
    starfield("stars", 700, 34.0, 0.09, mat_emission("starmat", (0.9, 0.92, 1.0), 1.3))


SEGS = {1: seg1, 2: seg2, 3: seg3, 4: seg4, 5: seg5, 6: seg6, 7: seg7}


def main():
    clear()
    if SEG != 6:
        floor()
        if SEG != 3:
            grid()
    SEGS[SEG]()
    world()
    lights()
    compositor()
    if SEG in (1, 2, 5):
        bake()
    if "--no-render" not in argv:
        render()
    print("WROTE", OUT)


main()
