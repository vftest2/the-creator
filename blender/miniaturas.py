"""Tira a foto (miniatura) de modelos 3D que não têm imagem, para o catálogo do Criador.

Uso: blender -b --factory-startup --python miniaturas.py -- lista.json
lista.json = [{"glb": "caminho/do/modelo.glb", "png": "caminho/da/foto.png"}, ...]
A foto é de 3/4 de frente (modelos com giro 0 olham para -Y), fundo transparente, 160 px.
"""
import json
import math
import sys

import bpy
from mathutils import Vector

LADO = 160


def motor_eevee():
    ids = [e.identifier for e in bpy.types.RenderSettings.bl_rna.properties["engine"].enum_items]
    for nome in ("BLENDER_EEVEE", "BLENDER_EEVEE_NEXT"):
        if nome in ids:
            return nome
    return "BLENDER_WORKBENCH"


def preparar_cena():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    cena = bpy.context.scene
    cena.render.engine = motor_eevee()
    if hasattr(cena, "eevee"):
        try:
            cena.eevee.taa_render_samples = 16
        except Exception:
            pass
    cena.render.resolution_x = LADO
    cena.render.resolution_y = LADO
    cena.render.resolution_percentage = 100
    cena.render.film_transparent = True
    cena.render.image_settings.file_format = "PNG"
    cena.render.image_settings.color_mode = "RGBA"
    try:
        cena.view_settings.view_transform = "Standard"
    except Exception:
        pass
    mundo = bpy.data.worlds.new("Mundo")
    mundo.use_nodes = True
    fundo = mundo.node_tree.nodes.get("Background")
    if fundo:
        fundo.inputs[0].default_value = (0.75, 0.78, 0.82, 1.0)
        fundo.inputs[1].default_value = 0.9
    cena.world = mundo
    sol = bpy.data.objects.new("Sol", bpy.data.lights.new("Sol", "SUN"))
    sol.data.energy = 3.0
    sol.rotation_euler = (math.radians(50), 0, math.radians(-30))
    cena.collection.objects.link(sol)
    return cena


def foto(item):
    cena = preparar_cena()
    bpy.ops.import_scene.gltf(filepath=item["glb"])
    # sem animação: a pose de descanso (o importador deixa uma ação ativa)
    for o in cena.objects:
        if o.animation_data:
            o.animation_data.action = None
        if o.type == "ARMATURE" and o.pose:
            for b in o.pose.bones:
                b.location = (0, 0, 0)
                b.rotation_quaternion = (1, 0, 0, 0)
                b.rotation_euler = (0, 0, 0)
                b.scale = (1, 1, 1)
    bpy.context.view_layer.update()
    deps = bpy.context.evaluated_depsgraph_get()
    pontos = []
    # personagem: enquadra pelos ossos (objetos soltos de mão, como um picolé, ou ajudantes não contam)
    for o in cena.objects:
        if o.type == "ARMATURE" and len(o.data.bones) > 5:
            for b in o.data.bones:
                pontos.append(o.matrix_world @ b.head_local)
                pontos.append(o.matrix_world @ b.tail_local)
    if pontos:
        mn = Vector((min(p.x for p in pontos), min(p.y for p in pontos), min(p.z for p in pontos)))
        mx = Vector((max(p.x for p in pontos), max(p.y for p in pontos), max(p.z for p in pontos)))
        folga = (mx - mn).length * 0.08
        pontos += [mn - Vector((folga, folga, folga)), mx + Vector((folga, folga, folga))]
    for o in cena.objects if not pontos else []:
        if o.type != "MESH" or o.hide_render:
            continue
        ob = o.evaluated_get(deps)
        pontos.extend(ob.matrix_world @ Vector(c) for c in ob.bound_box)
    if not pontos:
        return False
    mn = Vector((min(p.x for p in pontos), min(p.y for p in pontos), min(p.z for p in pontos)))
    mx = Vector((max(p.x for p in pontos), max(p.y for p in pontos), max(p.z for p in pontos)))
    centro = (mn + mx) / 2
    raio = max((mx - mn).length / 2, 0.01)

    cam = bpy.data.objects.new("Camera", bpy.data.cameras.new("Camera"))
    cena.collection.objects.link(cam)
    cena.camera = cam
    cam.data.type = "ORTHO"
    # de frente (-Y), um pouco de lado e de cima
    direcao = Vector((math.sin(math.radians(30)), -math.cos(math.radians(30)), 0.35)).normalized()
    cam.location = centro + direcao * raio * 4
    cam.rotation_euler = (-direcao).to_track_quat("-Z", "Y").to_euler()
    bpy.context.view_layer.update()
    inv = cam.matrix_world.inverted()
    loc = [inv @ p for p in pontos]
    largura = max(p.x for p in loc) - min(p.x for p in loc)
    altura = max(p.y for p in loc) - min(p.y for p in loc)
    meio = Vector(((max(p.x for p in loc) + min(p.x for p in loc)) / 2, (max(p.y for p in loc) + min(p.y for p in loc)) / 2, 0))
    cam.location = cam.matrix_world @ meio
    cam.data.ortho_scale = max(largura, altura) * 1.08
    cam.data.clip_end = raio * 20
    cena.render.filepath = item["png"]
    bpy.ops.render.render(write_still=True)
    return True


def main():
    lista = json.load(open(sys.argv[sys.argv.index("--") + 1], encoding="utf-8"))
    for item in lista:
        try:
            ok = foto(item)
            print("MINIATURA", "OK" if ok else "VAZIO", item["png"], flush=True)
        except Exception as e:  # um modelo ruim não para os outros
            print("MINIATURA ERRO", item["png"], e, flush=True)


main()
