"""Frames of the Spacetime galaxy, built for Blender (Z-up).

Run headless:
  blender -b -P tools/blender/spacetime_frame.py -- --out FILE [--frame N]
  blender -b -P tools/blender/spacetime_frame.py -- --out frames/ --anim --samples 48

The galaxy mirrors src/films/spacetime_benchmark.rs: four arms, wind 10.5,
radius 2.7. The dust is real volumetric matter: a smoke domain baked from a
glowing emitter, which Cycles reads without scene lights (plain volume shaders
render black headless, so they are not used).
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


def galaxy():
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
    obj.rotation_euler = (0.0, 0.0, -0.26)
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
    scene.cycles.device = "CPU"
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


def main():
    clear()
    camera()
    floor()
    grid()
    if "--no-galaxy" not in argv:
        galaxy()
    world()
    lights()
    use_smoke = "--nebula" not in argv and "--no-smoke" not in argv
    if use_smoke:
        smoke()
    elif "--nebula" in argv:
        nebula()
    compositor()
    if use_smoke:
        bake()
    if "--no-render" not in argv:
        render()
    print("WROTE", OUT)


main()
