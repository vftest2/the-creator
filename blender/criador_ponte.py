"""Criador de Cena 3D — ponte com o Blender.

Funciona de dois jeitos:

1. Add-on (para a Yala, dentro do Blender): Editar > Preferências > Add-ons > Instalar do disco > este arquivo.
   Aparece na barra lateral da Vista 3D (tecla N), aba "Criador": Importar .cena / Exportar para .cena.

2. Linha de comando (o Criador usa este jeito, sem abrir janela):
   blender -b [base.blend] [--scene CENA] --python criador_ponte.py -- <comando> [opções]

   listar                                   lista as cenas do arquivo
   exportar --saida X.cena --cache PASTA     manda a cena ativa para o Criador (um GLB por modelo, sem repetir)
   importar --cena X.cena --saida Y.blend    monta o .cena numa cena do Blender e salva num arquivo NOVO
            [--cena-destino NOME] [--previa P.png --camera x,y,z,ax,ay,az --lente 35]

Regras de segurança:
- nunca salva por cima do arquivo de entrada (só com --sobrescrever);
- objetos da Yala apagados no Criador são escondidos na coleção "Criador_Removidos", nunca apagados.

Eixos: os mesmos do Blender (metros, Z para cima, giro em graus XYZ). O .cena já vem assim.
"""

bl_info = {
    "name": "Criador de Cena 3D",
    "author": "Criador de Cena 3D",
    "version": (0, 2, 0),
    "blender": (4, 2, 0),
    "location": "Vista 3D > Barra lateral (N) > Criador",
    "description": "Ponte entre o Criador de Cena 3D (.cena) e o Blender",
    "category": "Import-Export",
}

import hashlib
import json
import math
import os
import re
import sys
import time

import bpy
from mathutils import Euler, Matrix, Quaternion, Vector

PREFIXO = "CRIADOR>"
VERSAO_PONTE = "0.2.0"
TIPOS_COM_FORMA = {"MESH", "CURVE", "SURFACE", "META", "FONT"}


def avisar(**k):
    print(PREFIXO + json.dumps(k, ensure_ascii=False), flush=True)


def r3(v):
    v = round(float(v), 3)
    return 0.0 if v == 0 else v


def nome_arquivo(s, limite=60):
    s = re.sub(r"[^A-Za-z0-9_.-]+", "_", s).strip("_") or "x"
    return s[:limite]


# ============================================================ BLENDER → CRIADOR (exportar)

def visivel(o, vl):
    try:
        return o.visible_get(view_layer=vl)
    except Exception:
        return not o.hide_get()


def tem_forma_visivel(o, vl):
    if o.type in TIPOS_COM_FORMA and visivel(o, vl):
        return True
    return any(c.type in TIPOS_COM_FORMA and visivel(c, vl) for c in o.children_recursive)


def escala_uniforme(s, tol=1e-4):
    return abs(s.x - s.y) < tol * max(1.0, abs(s.x)) and abs(s.x - s.z) < tol * max(1.0, abs(s.x)) and s.x > 0


def chave_do_objeto(raiz, vl):
    """Mesma chave = mesmo modelo: exporta um GLB só para todas as cópias."""
    _, _, esc = raiz.matrix_world.decompose()
    sufixo = "" if escala_uniforme(esc) else "_s%.3f_%.3f_%.3f" % tuple(esc)
    if raiz.type == "MESH" and not raiz.children:
        return "m_" + raiz.data.name + sufixo
    partes = []
    for o in [raiz] + list(raiz.children_recursive):
        if o.type in TIPOS_COM_FORMA and not visivel(o, vl):
            continue
        partes.append("%s:%s" % (o.type, o.data.name if o.data else o.name))
    h = hashlib.sha1("|".join(sorted(partes)).encode()).hexdigest()[:10]
    return "h_" + raiz.name.split(".")[0] + "_" + h + sufixo


def so_volume(o):
    """Objeto cujo material é só volume (névoa, fumaça): no glTF viraria um bloco sólido, então fica de fora."""
    mats = [s.material for s in o.material_slots if s.material]
    if o.type != "MESH" or not mats:
        return False
    for m in mats:
        if not m.use_nodes or m.node_tree is None:
            return False
        saidas = [n for n in m.node_tree.nodes if n.type == "OUTPUT_MATERIAL"]
        if not saidas:
            return False
        # entradas por posição (0 = Superfície, 1 = Volume): os nomes mudam com o idioma do Blender
        if saidas[0].inputs[0].is_linked or not saidas[0].inputs[1].is_linked:
            return False
    return True


def camada_de_cor_real(me):
    """Índice da camada de cor por vértice que tem cor de verdade (não toda igual), ou None."""
    for i, ca in enumerate(me.color_attributes):
        vistas = set()
        try:
            for k, d in enumerate(ca.data):
                vistas.add(tuple(round(c, 2) for c in d.color))
                if len(vistas) > 1 or k > 5000:
                    break
        except Exception:
            continue
        if len(vistas) > 1:
            return i
    return None


def desligar_animacao(o):
    """Tira a influência da animação do objeto (a ação e o NLA) e devolve como era, para religar depois."""
    ad = o.animation_data
    if ad is None:
        return None
    antes = (ad.action_influence, [(t, t.mute) for t in ad.nla_tracks])
    ad.action_influence = 0.0
    for t, _ in antes[1]:
        t.mute = True
    return antes


def religar_animacao(o, antes):
    if antes is None or o.animation_data is None:
        return
    o.animation_data.action_influence = antes[0]
    for t, m in antes[1]:
        t.mute = m


# ------------------------------------------------------------ animação da multidão (para tocar no Criador)

def _curvas(acao):
    """F-curves de uma ação (Blender 5 guarda em camadas/faixas/canais)."""
    if acao is None:
        return []
    if hasattr(acao, "layers") and len(acao.layers):
        return [fc for l in acao.layers for st in l.strips for cb in st.channelbags for fc in cb.fcurves]
    return list(getattr(acao, "fcurves", []))


def _faixas_ligadas(o):
    ad = o.animation_data
    if ad is None:
        return []
    return [t for t in ad.nla_tracks if not t.mute and len(t.strips)]


def animacao_da_raiz(raiz, sc):
    """O que anda nesta peça: o trajeto da raiz (quadros-chave de posição/giro) e as faixas NLA do esqueleto.
    None se nada anda."""
    fps = sc.render.fps / max(sc.render.fps_base, 1e-6)
    info = {"fps": round(fps, 3), "quadro": sc.frame_current, "trajeto": None, "faixas": []}
    ad = raiz.animation_data
    curvas = _curvas(ad.action) if ad and ad.action else []
    loc = {fc.array_index: fc for fc in curvas if fc.data_path == "location"}
    rz = next((fc for fc in curvas if fc.data_path == "rotation_euler" and fc.array_index == 2), None)
    if loc or rz:
        a0, a1 = ad.action.frame_range[0], ad.action.frame_range[1]
        f0, f1 = int(min(sc.frame_start, a0)), int(max(sc.frame_end, a1))
        f0, f1 = f0 - 30, min(f1 + 30, f0 + 5000)  # um pouco antes e depois: o plano pode passar do intervalo
        pos, giro = [], []
        base_loc = raiz.location.copy()
        base_rot = raiz.rotation_euler.z
        for f in range(f0, f1 + 1):
            pos.append([r3(loc[i].evaluate(f)) if i in loc else r3(base_loc[i]) for i in range(3)])
            giro.append(r3(math.degrees(rz.evaluate(f) if rz else base_rot)))
        info["trajeto"] = {"inicio": f0, "pos": pos, "giro": giro if rz else None}
    # faixas do esqueleto (ou de qualquer filho animado): uma animação no GLB por faixa
    ordem = 0
    for o in [raiz] + list(raiz.children_recursive):
        if o is raiz:
            continue
        for t in _faixas_ligadas(o):
            ini = min(s.frame_start for s in t.strips)
            fim = max(s.frame_end for s in t.strips)
            info["faixas"].append({"nome": t.name, "inicio": r3(ini), "fim": r3(fim), "ordem": ordem})
            ordem += 1
        if o.animation_data and o.animation_data.action and not _faixas_ligadas(o):
            a = o.animation_data.action
            info["faixas"].append({"nome": "Acao", "inicio": r3(a.frame_range[0]), "fim": r3(a.frame_range[1]), "ordem": ordem})
            ordem += 1
    if info["trajeto"] is None and not info["faixas"]:
        return None
    return info


BASICAS = ("Run", "Walk", "Idle")


def assinatura_anim(raiz):
    """Muda quando a animação muda: o GLB animado só é exportado de novo nesse caso (é a parte demorada)."""
    partes = ["v2"]  # v2: as faixas Run/Walk/Idle também vão para o GLB
    for o in [raiz] + list(raiz.children_recursive):
        ad = o.animation_data
        if ad is None:
            continue
        for t in ad.nla_tracks:
            if t.mute and t.name not in BASICAS:
                continue
            for s in t.strips:
                partes.append("%s|%s|%s|%.2f|%.2f|%.3f|%.3f" % (o.name, t.name, s.action.name if s.action else "",
                                                                s.frame_start, s.frame_end, s.scale, s.repeat))
        if ad.action:
            partes.append("%s|acao|%s|%d" % (o.name, ad.action.name, len(_curvas(ad.action))))
    return hashlib.sha1("\n".join(partes).encode()).hexdigest()[:10]


def exportar_glb(raiz, objs, caminho, matriz_raiz, vl, animado=False):
    """Exporta uma CÓPIA temporária (a raiz sem animação, no centro): o original nunca é mexido.
    Pessoas que andam no Blender têm a posição da raiz animada; exportando o original, a animação
    puxaria a raiz para onde ela está no quadro e o modelo sairia deslocado."""
    sc = bpy.context.scene
    tmp = bpy.data.collections.new("_criador_exportando")
    sc.collection.children.link(tmp)
    copias = {}
    for o in objs:
        c = o.copy()
        copias[o] = c
        tmp.objects.link(c)
    for o, c in copias.items():
        if o.parent in copias:
            c.parent = copias[o.parent]
            c.matrix_parent_inverse = o.matrix_parent_inverse.copy()
        for m in getattr(c, "modifiers", []):
            if m.type == "ARMATURE" and m.object in copias:
                m.object = copias[m.object]
    if animado:
        # vão as faixas ligadas e, das mudas do importador, só Run/Walk/Idle (o Criador usa para a multidão correr)
        for o, c in copias.items():
            ad = c.animation_data
            if ad is None:
                continue
            ligadas = {t.name for t in ad.nla_tracks if not t.mute}
            for t in list(ad.nla_tracks):
                if t.mute and t.name in BASICAS and t.name not in ligadas:
                    t.mute = False
                elif t.mute:
                    ad.nla_tracks.remove(t)
            if ad.action and not len(ad.nla_tracks):
                t = ad.nla_tracks.new()
                t.name = "Acao"
                st = t.strips.new(ad.action.name, int(ad.action.frame_range[0]), ad.action)
                _ligar_slot(st, ad.action)
                ad.action = None
    rc = copias[raiz]
    rc.animation_data_clear()
    rc.parent = None
    vl.update()
    try:
        _exportar_selecao(rc, list(copias.values()), caminho, matriz_raiz, vl, animado)
    finally:
        for c in copias.values():
            bpy.data.objects.remove(c, do_unlink=True)
        bpy.data.collections.remove(tmp)


def _exportar_selecao(raiz, objs, caminho, matriz_raiz, vl, animado=False):
    salvo = raiz.matrix_world.copy()
    anim = desligar_animacao(raiz)
    raiz.matrix_world = matriz_raiz
    # Alguns modelos têm uma camada de cor branca na frente da camada com as cores de verdade:
    # marca a camada com cor como ativa só durante a exportação (e volta depois).
    cores_antes = []
    for o in objs:
        if o.type == "MESH" and len(o.data.color_attributes) > 1:
            i = camada_de_cor_real(o.data)
            if i is not None:
                ca = o.data.color_attributes
                cores_antes.append((o.data, ca.active_color_index, ca.render_color_index))
                ca.active_color_index = i
                ca.render_color_index = i
    for o in vl.objects:
        if o.select_get(view_layer=vl):
            o.select_set(False, view_layer=vl)
    for o in objs:
        try:
            o.select_set(True, view_layer=vl)
        except RuntimeError:
            pass
    try:
        bpy.ops.export_scene.gltf(
            filepath=caminho,
            export_format="GLB",
            use_selection=True,
            # sem isto o exportador junta as outras cenas do arquivo (Avenida, Vagão...) em cada GLB
            use_active_scene=True,
            export_apply=True,
            export_vertex_color="ACTIVE",
            export_all_vertex_colors=False,
            export_animations=animado,
            export_animation_mode="NLA_TRACKS",
            export_frame_step=2,
            export_cameras=False,
            export_lights=False,
            export_extras=False,
            export_yup=True,
        )
    finally:
        religar_animacao(raiz, anim)
        raiz.matrix_world = salvo
        for me, ativa, render in cores_antes:
            me.color_attributes.active_color_index = ativa
            me.color_attributes.render_color_index = render
        for o in objs:
            try:
                o.select_set(False, view_layer=vl)
            except RuntimeError:
                pass


def transformacao(o, assar_escala):
    loc, rot, esc = o.matrix_world.decompose()
    g = rot.to_euler("XYZ")
    giro = [r3(math.degrees(a)) for a in g]
    if assar_escala:
        return [r3(v) for v in loc], giro, 1.0, [r3(v) for v in esc]
    return [r3(v) for v in loc], giro, r3(esc.x), None


def dados_do_blender(sc):
    vl = sc.view_layers[0]
    cams, luzes = [], []
    for o in sc.objects:
        loc, rot, _ = o.matrix_world.decompose()
        giro = [r3(math.degrees(a)) for a in rot.to_euler("XYZ")]
        animado = bool(o.animation_data and o.animation_data.action)
        if o.type == "CAMERA":
            cams.append({"nome": o.name, "pos": [r3(v) for v in loc], "giro": giro, "lente": r3(o.data.lens),
                         "ativa": sc.camera == o, "animada": animado})
        elif o.type == "LIGHT":
            luzes.append({"nome": o.name, "tipo": o.data.type, "pos": [r3(v) for v in loc], "giro": giro,
                          "energia": r3(o.data.energy), "cor": [r3(c) for c in o.data.color], "animada": animado})

    def arvore(lc):
        return {"nome": lc.name, "excluida": lc.exclude, "objetos": len(lc.collection.objects),
                "filhas": [arvore(x) for x in lc.children]}

    esqueletos = {}
    for o in sc.objects:
        if o.type == "ARMATURE":
            ossos = [b.name for b in o.data.bones]
            chave = "%d ossos" % len(ossos)
            if chave not in esqueletos:
                esqueletos[chave] = {"exemplo": o.name, "ossos": ossos, "quantos": 0}
            esqueletos[chave]["quantos"] += 1

    return {
        "arquivo": bpy.data.filepath,
        "cena": sc.name,
        "cenas": [s.name for s in bpy.data.scenes],
        "colecoes": arvore(vl.layer_collection),
        "cameras": cams,
        "luzes": luzes,
        "mundo": sc.world.name if sc.world else None,
        "render": {"motor": sc.render.engine, "largura": sc.render.resolution_x, "altura": sc.render.resolution_y,
                   "fps": sc.render.fps, "quadro_inicio": sc.frame_start, "quadro_fim": sc.frame_end},
        "acoes": sorted(a.name for a in bpy.data.actions)[:300],
        "esqueletos": list(esqueletos.values()),
        "exportado_em": time.strftime("%Y-%m-%d %H:%M:%S"),
        "ponte": VERSAO_PONTE,
    }


def exportar(sc, saida, cache):
    """Gera um .cena com todas as peças visíveis de `sc` e os GLBs (um por modelo) em `cache`."""
    # O exportador glTF confere a seleção na camada de visão ATIVA (context.view_layer), não na primeira.
    vl = bpy.context.view_layer if bpy.context.scene == sc else sc.view_layers[0]
    # posições como estão no quadro atual (com a animação avaliada)
    sc.frame_set(sc.frame_current)
    os.makedirs(cache, exist_ok=True)
    raizes = [o for o in sc.objects if o.parent is None and o.type in TIPOS_COM_FORMA | {"EMPTY", "ARMATURE"}
              and tem_forma_visivel(o, vl)]
    volumes = [o.name for o in raizes if not o.children and so_volume(o)]
    raizes = [o for o in raizes if o.name not in volumes]
    avisar(etapa="exportar", total=len(raizes), cena=sc.name)

    feitos = {}  # chave -> caminho do GLB
    pecas = []
    for i, raiz in enumerate(sorted(raizes, key=lambda o: o.name)):
        chave = chave_do_objeto(raiz, vl)
        anim = animacao_da_raiz(raiz, sc)
        com_faixas = bool(anim and anim["faixas"])
        if com_faixas:
            # cada pessoa animada tem o seu GLB (as faixas são dela)
            chave = chave + "_anim_" + assinatura_anim(raiz)
        _, _, esc = raiz.matrix_world.decompose()
        assar = not escala_uniforme(esc)
        if chave not in feitos:
            arq = os.path.join(cache, nome_arquivo(chave) + "_" + hashlib.sha1(chave.encode()).hexdigest()[:6] + ".glb")
            objs = [raiz] + [o for o in raiz.children_recursive
                             if o.type == "ARMATURE" or (o.type in TIPOS_COM_FORMA and visivel(o, vl)) or o.type == "EMPTY"]
            matriz = Matrix.Diagonal(esc).to_4x4() if assar else Matrix.Identity(4)
            if com_faixas and os.path.exists(arq):
                feitos[chave] = arq  # a animação não mudou: aproveita (é a parte demorada)
                objs = None
            # sem animação, sempre exporta de novo: se a Yala mudou o modelo no Blender, o Criador recebe a versão nova
            try:
                if objs is not None:
                    exportar_glb(raiz, objs, arq, matriz, vl, animado=com_faixas)
            except Exception as e:  # um modelo com problema não derruba a exportação inteira
                avisar(aviso="não consegui exportar %s: %s" % (raiz.name, e))
                continue
            feitos[chave] = arq
        pos, giro, escala, escala_xyz = transformacao(raiz, assar)
        cols = [c.name for c in raiz.users_collection]
        peca = {
            "id": "b%d" % (len(pecas) + 1),
            "nome": raiz.name,
            "modelo": "blender:" + chave,
            "arquivo": feitos[chave],
            "pos": pos,
            "giro": giro,
            "escala": escala,
            "blender": {"objeto": raiz.name, "tipo": raiz.type,
                        "dados": raiz.data.name if (raiz.type == "MESH" and not raiz.children) else None,
                        "animado": anim is not None},
        }
        if anim is not None:
            peca["blender"]["anim"] = anim
        if escala_xyz:
            peca["blender"]["escala_xyz"] = escala_xyz
        if cols and cols[0] != sc.collection.name:
            peca["colecao"] = cols[0]
        pecas.append(peca)
        if i % 25 == 0:
            avisar(etapa="exportar", feitos=i + 1, total=len(raizes), modelos=len(feitos))

    cena = {
        "formato": "criador-cena",
        "versao": 1,
        "nome": "%s — %s" % (os.path.splitext(os.path.basename(bpy.data.filepath))[0] or "Blender", sc.name),
        "unidades": "metro",
        "eixos": "Blender: X direita, Y fundo, Z para cima; giro em graus",
        "notas": "",
        "mundo": {"pecas": pecas},
        "elenco": [],
        "planos": [],
        "blender": dados_do_blender(sc),
    }
    # névoa e outros volumes: ficam no Blender, mas a lista vai junto para ninguém estranhar a ausência
    cena["blender"]["volumes_fora"] = volumes
    # para a volta saber o que foi apagado no Criador (e esconder, nunca apagar)
    cena["blender"]["objetos_exportados"] = [p["blender"]["objeto"] for p in pecas]
    os.makedirs(os.path.dirname(os.path.abspath(saida)), exist_ok=True)
    with open(saida, "w", encoding="utf-8") as f:
        json.dump(cena, f, ensure_ascii=False, indent=1)
    avisar(fim="exportar", cena=saida, pecas=len(pecas), modelos=len(feitos), cache=cache)
    return cena


# ============================================================ CRIADOR → BLENDER (importar)

def colecao(nome, pai):
    c = bpy.data.collections.get(nome)
    if c is None:
        c = bpy.data.collections.new(nome)
    if pai is not None and c.name not in pai.children:
        pai.children.link(c)
    return c


def colecao_do_modelo(arquivo, modelo):
    """Importa o GLB uma vez só, numa coleção fora da cena; as peças são instâncias dela."""
    # uma coleção por ARQUIVO (não por modelo): a van gerada com outros botões, ou dois arquivos seus
    # com o começo do caminho igual, não podem cair na mesma coleção
    base = os.path.splitext(os.path.basename(arquivo))[0]
    nome = "CM_%s_%s" % (nome_arquivo(base, 40), hashlib.sha1(arquivo.encode("utf-8")).hexdigest()[:8])
    c = bpy.data.collections.get(nome)
    if c is not None and c.get("criador_arquivo") == arquivo and len(c.objects):
        return c
    if c is None:
        c = bpy.data.collections.new(nome)
    for o in list(c.objects):
        bpy.data.objects.remove(o, do_unlink=True)
    c["criador_arquivo"] = arquivo
    c["criador_modelo"] = modelo
    if not os.path.exists(arquivo):
        raise FileNotFoundError(arquivo)
    antes = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=arquivo)
    novos = [o for o in bpy.data.objects if o not in antes]
    for o in novos:
        for u in list(o.users_collection):
            u.objects.unlink(o)
        c.objects.link(o)
        if o.name.startswith(("Esfera", "Icosphere")):
            o.hide_render = True
            o.hide_viewport = True
    return c


# ------------------------------------------------------------ personagens

# Espaço do personagem (o do glTF): X = lado esquerdo do personagem, Y = cima, Z = frente.
# No Blender isso vira (X, -Z, Y): é a mesma troca que o importador glTF faz.
C_PERSONAGEM = Matrix(((1, 0, 0), (0, 0, -1), (0, 1, 0)))
POSES_PADRAO = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "poses.json")


def carregar_poses(caminho=None):
    for c in [caminho, POSES_PADRAO]:
        if c and os.path.exists(c):
            with open(c, encoding="utf-8") as f:
                return json.load(f)
    return {"repouso": {}, "poses": {}}


def poses_perto(cena):
    """Procura o poses.json do Criador: na pasta da cena, na pasta acima dela, ou o caminho padrão."""
    pasta = os.path.dirname(os.path.abspath(cena))
    for c in (os.path.join(pasta, "poses.json"), os.path.join(os.path.dirname(pasta), "poses.json")):
        if os.path.exists(c):
            return carregar_poses(c)
    return carregar_poses()


def resolver_pose(bib, pose):
    """Mesma regra do Criador: repouso → pose da biblioteca → ajustes da peça."""
    rot = dict(bib.get("repouso", {}))
    loc = {}
    if pose:
        b = bib.get("poses", {}).get(pose.get("nome") or "", {})
        rot.update(b.get("ossos", {}))
        loc.update(b.get("loc", {}))
        rot.update(pose.get("ossos", {}))
        loc.update(pose.get("loc", {}))
    return rot, loc


def quat_char(g):
    return Euler([math.radians(a) for a in g], "XYZ").to_quaternion()


def eixos_personagem_na_armadura(arm, raiz):
    """Matriz 3x3 que leva vetores do espaço do personagem para o espaço da armadura."""
    a = arm.matrix_world.to_3x3().normalized()
    r = raiz.matrix_world.to_3x3().normalized()
    return a.inverted() @ r @ C_PERSONAGEM


def posar_armadura(arm, raiz, rot, loc, cabeca=1.0):
    """Aplica a pose (graus nos eixos do personagem) nos ossos, em quatérnio (o Euler é ignorado pelas ações)."""
    c = eixos_personagem_na_armadura(arm, raiz)
    ci = c.inverted()
    for pb in arm.pose.bones:
        rb = pb.bone.matrix_local.to_3x3().normalized()
        rbi = rb.inverted()
        pb.rotation_mode = "QUATERNION"
        q = quat_char(rot[pb.name]) if pb.name in rot else None
        if q is not None:
            q_arm = (c @ q.to_matrix() @ ci)
            pb.rotation_quaternion = (rbi @ q_arm @ rb).to_quaternion()
        else:
            pb.rotation_quaternion = (1, 0, 0, 0)
        if pb.name in loc:
            pb.location = rbi @ (c @ Vector(loc[pb.name]))
        else:
            pb.location = (0, 0, 0)
        pb.scale = (cabeca,) * 3 if (pb.name == "Head" and abs(cabeca - 1) > 1e-4) else (1, 1, 1)


def armadura_de(raiz):
    for o in [raiz] + list(raiz.children_recursive):
        if o.type == "ARMATURE":
            return o
    return None


def hexc(c):
    return "#%02x%02x%02x" % tuple(int(round(max(0, min(1, x)) * 255)) for x in c[:3])


def recolorir_malha(me, mapa):
    if not mapa or not me.color_attributes:
        return 0
    n = 0
    for ca in me.color_attributes:
        for d in ca.data:
            h = hexc(d.color_srgb)
            if h in mapa:
                novo = mapa[h]
                d.color_srgb = (int(novo[1:3], 16) / 255, int(novo[3:5], 16) / 255, int(novo[5:7], 16) / 255, d.color_srgb[3])
                n += 1
    return n


def biblioteca_ficha(ficha):
    """Corpo importado uma vez por ficha, já com as cores trocadas, fora da cena."""
    nome = "CF_" + nome_arquivo(ficha["id"], 50)
    assinatura = json.dumps({k: ficha.get(k) for k in ("arquivo", "cores")}, sort_keys=True)
    c = bpy.data.collections.get(nome)
    if c is not None and c.get("criador_assinatura") == assinatura:
        return c
    if c is not None:  # a ficha mudou: refaz
        for o in list(c.objects):
            bpy.data.objects.remove(o, do_unlink=True)
    else:
        c = bpy.data.collections.new(nome)
    c["criador_assinatura"] = assinatura
    antes = set(bpy.data.objects)
    acoes_antes = set(bpy.data.actions)
    bpy.ops.import_scene.gltf(filepath=ficha["arquivo"])
    novos = [o for o in bpy.data.objects if o not in antes]
    # cada importação cria "Walk", "Walk.001"...: guarda qual ação é desta ficha
    c["criador_acoes"] = json.dumps({a.name.split(".")[0]: a.name for a in bpy.data.actions if a not in acoes_antes})
    mapa = {k.lower(): v.lower() for k, v in (ficha.get("cores") or {}).items()}
    for o in novos:
        for u in list(o.users_collection):
            u.objects.unlink(o)
        c.objects.link(o)
        if o.type == "MESH":
            if mapa:
                o.data = o.data.copy()
                recolorir_malha(o.data, mapa)
        if o.name.startswith(("Esfera", "Icosphere")):
            o.hide_render = o.hide_viewport = True
    return c


def montar_ator(p, ficha, destino, bib, sc):
    """Cópia de verdade do corpo (pode ser animada), na pose, com roupa escondida e acessórios presos aos ossos."""
    lib = biblioteca_ficha(ficha)
    origem = list(lib.objects)
    copia = {}
    for o in origem:
        n = o.copy()
        n["criador_ator"] = p["id"]
        n["criador_criado"] = True
        copia[o] = n
        destino.objects.link(n)
    for o, n in copia.items():
        if o.parent in copia:
            n.parent = copia[o.parent]
            n.matrix_parent_inverse = o.matrix_parent_inverse.copy()
        for m in getattr(n, "modifiers", []):
            if m.type == "ARMATURE" and m.object in copia:
                m.object = copia[m.object]
    raizes = [n for o, n in copia.items() if o.parent is None]
    raiz = next((r for r in raizes if r.type == "EMPTY"), raizes[0])
    raiz.name = p["nome"]
    raiz["criador_id"] = p["id"]
    raiz["criador_modelo"] = p["modelo"]
    raiz["criador_ficha"] = ficha["id"]
    q = dict(p)
    q["escala"] = p.get("escala", 1.0) * ficha.get("altura", 1.0)
    raiz.matrix_world = matriz_da_peca(q)
    # roupa escondida
    for prefixo in ficha.get("ocultar") or []:
        for n in copia.values():
            if n.name.split(".")[0] == prefixo or n.name.split(".")[0] == prefixo + "-mesh":
                for x in [n] + list(n.children_recursive):
                    x.hide_viewport = x.hide_render = True
    bpy.context.view_layer.update()
    arm = armadura_de(raiz)
    if arm is not None:
        # O importador glTF deixa a animação "Idle" ativa, e ela passaria por cima da pose no render.
        # As ações continuam no arquivo (Idle, Walk, Run) para animar depois.
        if arm.animation_data:
            arm.animation_data.action = None
            for t in list(arm.animation_data.nla_tracks):
                arm.animation_data.nla_tracks.remove(t)
        rot, loc = resolver_pose(bib, p.get("pose"))
        posar_armadura(arm, raiz, rot, loc, ficha.get("cabeca", 1.0))
        rosto = rosto_de(raiz)
        if rosto is not None:
            if rosto.data.shape_keys.animation_data:
                rosto.data.shape_keys.animation_data_clear()
            por_rosto(rosto, pesos_rosto(rosto_no_tempo(None, p, 0.0), [k.name for k in rosto.data.shape_keys.key_blocks][1:]))
        sc.view_layers[0].update()
        bpy.context.view_layer.update()
        for a in ficha.get("acessorios") or []:
            prender_acessorio(a, arm, raiz, destino, p["id"])
    return raiz


def prender_acessorio(a, arm, raiz, destino, pid):
    pb = arm.pose.bones.get(a["osso"])
    if pb is None:
        return
    cm = colecao_do_modelo(a["arquivo"], a["modelo"])
    e = bpy.data.objects.new("%s (%s)" % (a["nome"], a["osso"]), None)
    e.instance_type = "COLLECTION"
    e.instance_collection = cm
    e.empty_display_size = 0.05
    e["criador_ator"] = pid
    e["criador_criado"] = True
    destino.objects.link(e)
    c = eixos_personagem_na_armadura(arm, raiz)
    rb = pb.bone.matrix_local.to_3x3().normalized()
    # quadro do osso alinhado aos eixos do personagem, já com a pose (igual ao nó do osso no Criador)
    quadro = pb.matrix @ (rb.inverted() @ c).to_4x4()
    tacc = Matrix.LocRotScale(Vector(a.get("pos", (0, 0, 0))), Euler([math.radians(v) for v in a.get("giro", (0, 0, 0))], "XYZ"),
                              Vector((a.get("escala", 1.0),) * 3))
    mundo = arm.matrix_world @ quadro @ tacc @ C_PERSONAGEM.inverted().to_4x4()
    e.parent = arm
    e.parent_type = "BONE"
    e.parent_bone = a["osso"]
    bpy.context.view_layer.update()
    e.matrix_world = mundo


def matriz_da_peca(p):
    esc = p.get("escala", 1.0)
    xyz = (p.get("blender") or {}).get("escala_xyz")
    s = Vector(xyz) * esc if xyz else Vector((esc, esc, esc))
    # esticada no Criador (alça "Inteiro"), nos eixos da própria peça
    e = p.get("esticar") or [1.0, 1.0, 1.0]
    s = Vector((s.x * e[0], s.y * e[1], s.z * e[2]))
    g = p.get("giro", [0, 0, 0])
    return Matrix.LocRotScale(Vector(p["pos"]), Euler([math.radians(a) for a in g], "XYZ"), s)


_CHAVES_DE_ARQUIVO = ("arquivo", "corpo_original", "audio")


def _expandir_caminhos(v, raizes):
    """Troca `{pasta}/resto` pelo caminho completo, em todos os campos de arquivo da cena (ver portatil.rs)."""
    if isinstance(v, dict):
        for k, x in v.items():
            if k in _CHAVES_DE_ARQUIVO and isinstance(x, str) and x.startswith("{") and "}" in x:
                nome, resto = x[1:].split("}", 1)
                pasta = raizes.get(nome)
                if pasta:
                    v[k] = os.path.normpath(os.path.join(pasta, *[p for p in resto.replace("\\", "/").split("/") if p]))
            else:
                _expandir_caminhos(x, raizes)
    elif isinstance(v, list):
        for x in v:
            _expandir_caminhos(x, raizes)


def _raizes_do_projeto(projeto):
    """As pastas conhecidas (as mesmas do Criador, portatil.rs): do config.json do projeto, com padrões ao lado."""
    r = {"projeto": projeto, "meus-modelos": os.path.join(projeto, "meus-modelos"),
         "personagens": os.path.join(projeto, "personagens-prontos"), "cenarios": os.path.join(projeto, "cenarios"),
         "cache-blender": os.path.join(projeto, "cache-blender"), "cache-conversoes": os.path.join(projeto, "cache-conversoes"),
         "cenas": os.path.join(projeto, "cenas"), "render": os.path.join(projeto, "saida-render")}
    for arq in (os.path.join(projeto, "criador", "config.json"), os.path.join(projeto, "config.json")):
        try:
            with open(arq, encoding="utf-8") as f:
                c = json.load(f)
        except (OSError, ValueError):
            continue
        for i, p in enumerate(c.get("pastas_meus_modelos") or []):
            r["meus-modelos" if i == 0 else "meus-modelos-%d" % (i + 1)] = p
        for nome, chave in (("polyfork", "pasta_polyfork"), ("kits", "pasta_kits"), ("personagens", "pasta_personagens_prontos"),
                            ("cache-blender", "pasta_cache_blender"), ("cache-conversoes", "pasta_cache_conversoes"),
                            ("cenarios", "pasta_cenarios"), ("cenas", "pasta_cenas"), ("render", "pasta_render")):
            if c.get(chave):
                r[nome] = c[chave]
        break
    return r


def ler_cena(caminho):
    """Lê um .cena. Os caminhos podem vir como `{meus-modelos}/x.glb` (cena portátil): a pasta de cada nome vem do
    config.json deste projeto (o do Criador); `{cena}` é a pasta do próprio arquivo."""
    with open(caminho, encoding="utf-8") as f:
        cj = json.load(f)
    cj.pop("raizes", None)
    raizes = _raizes_do_projeto(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    raizes["cena"] = os.path.dirname(os.path.abspath(caminho))
    _expandir_caminhos(cj, raizes)
    return cj


def importar(cena_json, sc, bib=None, com_planos=True):
    """Monta as peças do .cena na cena `sc`. Devolve um resumo."""
    bib = bib or carregar_poses()
    pecas = cena_json.get("mundo", {}).get("pecas", [])
    fichas = {f["id"]: f for f in cena_json.get("elenco", [])}
    col_criador = colecao("Criador", sc.collection)
    resumo = {"atualizadas": 0, "criadas": 0, "instancias": 0, "personagens": 0, "posados": 0, "escondidas": 0, "erros": []}
    atores = {}
    ids = set()
    por_id = {o.get("criador_id"): o for o in sc.objects if o.get("criador_id")}

    for i, p in enumerate(pecas):
        pid = p["id"]
        ids.add(pid)
        mb = p.get("blender") or {}
        m = matriz_da_peca(p)
        destino = colecao(p["colecao"], sc.collection) if p.get("colecao") else col_criador

        # 0) personagem de ficha: monta de novo (pose, cores, roupa e acessórios sempre atualizados)
        ficha = fichas.get(p.get("ficha") or "")
        if ficha is not None:
            for o in list(sc.objects):
                if o.get("criador_ator") == pid or (o.get("criador_id") == pid and o.get("criador_criado")):
                    bpy.data.objects.remove(o, do_unlink=True)
            por_id.pop(pid, None)
            try:
                r_ator = montar_ator(p, ficha, colecao(p.get("colecao") or ("Elenco_" + ficha["nome"]), sc.collection), bib, sc)
                atores[pid] = (r_ator, armadura_de(r_ator))
                resumo["personagens"] += 1
            except Exception as e:
                resumo["erros"].append("%s (%s): %s" % (p["nome"], pid, e))
            continue

        # 1) objeto que já é desta peça (marcado) ou o objeto original da Yala
        o = por_id.get(pid)
        if o is None and mb.get("objeto"):
            cand = bpy.data.objects.get(mb["objeto"])
            if cand is not None and sc.objects.get(cand.name) is not None:
                o = cand
        if o is not None and (o.instance_type != "COLLECTION" or o.get("criador_modelo") == p["modelo"]):
            o.matrix_world = m
            o["criador_id"] = pid
            o.name = p["nome"] if o.get("criador_criado") else o.name
            resumo["atualizadas"] += 1
            # personagem da Yala posado no Criador: a pose vai para a armadura dela
            if p.get("pose"):
                arm = armadura_de(o)
                if arm is not None:
                    bpy.context.view_layer.update()
                    rot, loc = resolver_pose(bib, p["pose"])
                    posar_armadura(arm, o, rot, loc)
                    resumo["posados"] += 1
                    # a animação da Yala não é apagada: se houver, ela manda no render (avisa)
                    ad = arm.animation_data
                    if ad and (ad.action or len(ad.nla_tracks)):
                        resumo["erros"].append("%s tem animação no Blender: a pose do Criador só aparece onde a animação não mexe" % o.name)
            continue
        if o is not None:  # instância com outro modelo: troca abaixo
            bpy.data.objects.remove(o, do_unlink=True)

        # 2) mesmo mesh da Yala ainda existe no arquivo: cópia ligada, com os materiais dela
        if mb.get("dados") and bpy.data.meshes.get(mb["dados"]) is not None:
            o = bpy.data.objects.new(p["nome"], bpy.data.meshes[mb["dados"]])
            destino.objects.link(o)
            o.matrix_world = m
            o["criador_id"] = pid
            o["criador_criado"] = True
            o["criador_modelo"] = p["modelo"]
            resumo["criadas"] += 1
            continue

        # 3) modelo do catálogo (ou GLB de cache): instância de coleção
        try:
            cm = colecao_do_modelo(p["arquivo"], p["modelo"])
        except Exception as e:
            resumo["erros"].append("%s (%s): %s" % (p["nome"], pid, e))
            continue
        o = bpy.data.objects.new(p["nome"], None)
        o.instance_type = "COLLECTION"
        o.instance_collection = cm
        o.empty_display_size = 0.3
        destino.objects.link(o)
        o.matrix_world = m
        o["criador_id"] = pid
        o["criador_criado"] = True
        o["criador_modelo"] = p["modelo"]
        resumo["instancias"] += 1
        if i % 25 == 0:
            avisar(etapa="importar", feitos=i + 1, total=len(pecas))

    # peças que sumiram do .cena
    for o in list(sc.objects):
        if o.get("criador_ator") and o.get("criador_ator") not in ids:
            bpy.data.objects.remove(o, do_unlink=True)
    # objetos da Yala que vieram para o Criador e foram apagados lá: marca para esconder abaixo
    mb_cena = cena_json.get("blender") or {}
    if mb_cena.get("cena") == sc.name:
        presentes = {(p.get("blender") or {}).get("objeto") for p in pecas}
        for nome in mb_cena.get("objetos_exportados", []):
            o = sc.objects.get(nome)
            if o is not None and nome not in presentes and not o.get("criador_id"):
                o["criador_id"] = "apagado:" + nome
    # grupos do Criador (como no Figma) ficam marcados em cada objeto
    grupos = {p["id"]: p.get("grupo") for p in pecas}
    for o in sc.objects:
        cid = o.get("criador_id")
        if cid in grupos:
            if grupos[cid]:
                o["criador_grupo"] = grupos[cid]
            elif "criador_grupo" in o:
                del o["criador_grupo"]
    removidos = None
    for o in list(sc.objects):
        cid = o.get("criador_id")
        if cid and cid not in ids:
            if o.get("criador_criado"):
                bpy.data.objects.remove(o, do_unlink=True)
            else:
                if removidos is None:
                    removidos = colecao("Criador_Removidos", sc.collection)
                # a peça inteira: esconder só a raiz deixava o corpo (esqueleto e malhas, que são filhos) no render
                for x in [o] + list(o.children_recursive):
                    if removidos.objects.get(x.name) is None:
                        for u in list(x.users_collection):
                            u.objects.unlink(x)
                        removidos.objects.link(x)
                    x.hide_viewport = True
                    x.hide_render = True
                resumo["escondidas"] += 1
    if removidos is not None:
        lc = sc.view_layers[0].layer_collection.children.get(removidos.name)
        if lc:
            lc.exclude = True

    sc["criador_cena"] = cena_json.get("nome", "")
    try:
        resumo["ambiente"] = montar_ambiente(cena_json, sc)
    except Exception:
        import traceback
        resumo["erros"].append("ambiente: %s" % traceback.format_exc()[-600:])
    try:
        resumo["planos"] = montar_planos(cena_json, sc, bib, atores) if com_planos else []
    except Exception as e:
        import traceback
        resumo["erros"].append("planos: %s" % traceback.format_exc()[-600:])
        resumo["planos"] = []
    try:
        miudezas = montar_miudezas(sc, cena_json, clima_da_cena(cena_json), float(cena_json.get("fps", 30)) or 30.0)
        if isinstance(resumo.get("ambiente"), dict):
            resumo["ambiente"]["coisas_no_chao"] = miudezas
    except Exception:
        import traceback
        resumo["erros"].append("coisas no chão: %s" % traceback.format_exc()[-600:])
    try:
        if "criador_chuva" in sc:
            fps_cena = float(cena_json.get("fps", 30)) or 30.0
            c_cena = clima_da_cena(cena_json)
            riscos = montar_chuva(sc, float(sc["criador_chuva"]), fps_cena, c_cena)
            flocos = montar_neve(sc, c_cena, fps_cena)
            tempestade = montar_tempestade(sc, cena_json, c_cena, fps_cena)
            if isinstance(resumo.get("ambiente"), dict):
                resumo["ambiente"]["tempestade"] = tempestade
                resumo["ambiente"]["chuva"] = riscos
                resumo["ambiente"]["neve"] = flocos
    except Exception:
        import traceback
        resumo["erros"].append("chuva: %s" % traceback.format_exc()[-600:])
    return resumo


# ------------------------------------------------------------ planos (a mesma conta do Criador)

PASSO = {"Walk": 1.4, "Run": 2.6}


def _suave(x):
    x = max(0.0, min(1.0, x))
    return x * x * (3 - 2 * x)


def camera_no_tempo(pl, t):
    """Posição e alvo (Blender) no segundo t — igual ao `camera_no_tempo` do Criador."""
    ch = sorted(pl.get("camera", {}).get("chaves", []), key=lambda c: c["t"])
    if not ch:
        return None
    if t <= ch[0]["t"]:
        pos, alvo = ch[0]["pos"], ch[0]["alvo"]
    elif t >= ch[-1]["t"]:
        pos, alvo = ch[-1]["pos"], ch[-1]["alvo"]
    else:
        i = next(k for k in range(len(ch) - 1) if ch[k]["t"] <= t <= ch[k + 1]["t"])
        a, b = ch[i], ch[i + 1]
        k = _suave((t - a["t"]) / max(b["t"] - a["t"], 1e-4))
        pos = [a["pos"][j] + (b["pos"][j] - a["pos"][j]) * k for j in range(3)]
        alvo = [a["alvo"][j] + (b["alvo"][j] - a["alvo"][j]) * k for j in range(3)]
    alvo = Vector(alvo)
    tremor = pl.get("camera", {}).get("tremor", 0.0)
    if tremor > 0:
        s = tremor * 0.06
        # mesmos senos do Criador, com os eixos convertidos (x, y_bevy, z_bevy) → (x, -z, y)
        bx = math.sin(t * 1.7) * 0.6 + math.sin(t * 4.3 + 1.0) * 0.4
        by = math.sin(t * 2.1 + 2.0) * 0.6 + math.sin(t * 5.2) * 0.3
        bz = math.sin(t * 1.3 + 4.0) * 0.5
        alvo += Vector((bx, -bz, by)) * s
    return Vector(pos), alvo


def _comprimento(tr):
    return sum((Vector(tr[i + 1]) - Vector(tr[i])).length for i in range(len(tr) - 1))


def _giro_olhando(d):
    if abs(d.x) < 1e-6 and abs(d.y) < 1e-6:
        return None
    return math.degrees(math.atan2(d.x, -d.y)) % 360


def _ponto_na_trilha(tr, s):
    resto = s
    for i in range(len(tr) - 1):
        a, b = Vector(tr[i]), Vector(tr[i + 1])
        l = (b - a).length
        if resto <= l or l == 0:
            k = resto / l if l > 0 else 0
            return a + (b - a) * max(0, min(1, k)), _giro_olhando(b - a)
        resto -= l
    a, b = Vector(tr[-2]), Vector(tr[-1])
    return b, _giro_olhando(b - a)


def _altura_na_trilha(tr, alturas, s):
    if len(alturas) != len(tr) or len(tr) < 2:
        return None
    resto = s
    for i in range(len(tr) - 1):
        l = (Vector(tr[i + 1]) - Vector(tr[i])).length
        if resto <= l or l == 0:
            k = max(0.0, min(1.0, resto / l)) if l > 0 else 0.0
            return alturas[i] + (alturas[i + 1] - alturas[i]) * k
        resto -= l
    return alturas[-1]


PASSO_CHAO = 1.0
PASSO_RODAS, SOBRA_RODAS = 0.5, 3.0


def chao_no_metro(z, s):
    """Igual a `chao_no_metro` do Criador: altura do terreno no metro s da trilha."""
    if not z or len(z) < 2:
        return None
    k = max(0.0, min(float(len(z) - 1), s / PASSO_CHAO))
    i = min(int(math.floor(k)), len(z) - 2)
    f = k - i
    return z[i] + (z[i + 1] - z[i]) * f


def chao_da_roda(v, s):
    """Altura do chão medida debaixo das rodas de um lado no metro s da curva."""
    k = max(0.0, min(float(len(v) - 1), (s + SOBRA_RODAS) / PASSO_RODAS))
    i = min(int(math.floor(k)), len(v) - 2)
    return v[i] + (v[i + 1] - v[i]) * (k - i)


def apoio_do_carro(ch, s):
    """Igual a `direcao::apoio_do_carro`: como o carro se apoia nas quatro rodas com o meio dele no metro s da curva.
    (altura, graus no X, graus no Y, torção) ou None."""
    ch = ch or {}
    esq, dir_, me, mb = ch.get("esq") or [], ch.get("dir") or [], ch.get("meio_eixo", 0.0), ch.get("meia_bitola", 0.0)
    if len(esq) < 2 or len(dir_) != len(esq) or me <= 0 or mb <= 0:
        return None

    em = chao_da_roda
    fe, fd, te, td = em(esq, s + me), em(dir_, s + me), em(esq, s - me), em(dir_, s - me)
    return ((fe + fd + te + td) / 4.0, -math.degrees(math.atan((fe + fd - te - td) / (4.0 * me))),
            -math.degrees(math.atan((fe + te - fd - td) / (4.0 * mb))), max(-0.15, min(0.15, (fe - fd - te + td) / 4.0)))


def _acao_valendo(pl, p, t):
    acoes = [a for a in pl.get("acoes", []) if a["peca"] == p["id"]]
    if not acoes:
        return None
    return next((x for x in reversed(acoes) if x.get("de", 0) <= t), acoes[0])


def _carro_na_acao(pl, p, t):
    """(ação, condução, pose) do veículo no segundo t, ou None (como o ramo de veículo de `movimento_da_acao`)."""
    a = _acao_valendo(pl, p, t)
    if a is None or len(a.get("trilha") or []) < 2 or not eh_veiculo(p.get("modelo", ""), p.get("nome", "")):
        return None
    c = conducao_da_acao(pl, a)
    if c is None:
        return None
    de = a.get("de", 0.0)
    local = max(0.0, min(c.duracao, t - de))
    return a, c, _no_rumo_da_acao(c.pose(local), a)


def apoio_ator(pl, p, t):
    """O apoio do veículo no chão medido (ver `apoio_do_carro`) no segundo t do plano, ou None."""
    r = _carro_na_acao(pl, p, t)
    if r is None or r[0].get("alturas"):
        return None
    ap = apoio_do_carro(r[0].get("chao"), r[2]["distancia"])
    # de ré o carro está virado ao contrário na mesma rua
    return (ap[0], -ap[1], -ap[2], ap[3]) if ap and r[0].get("re") else ap


def sorte(chave):
    """Igual ao `sorte` do Criador (FNV-1a): número de 0 a 1, sempre o mesmo para a mesma chave."""
    h = 2166136261
    for b in chave.encode("utf-8"):
        h ^= b
        h = (h * 16777619) & 0xFFFFFFFF
    return h / 4294967296.0


def _arred(x):
    return int(math.floor(x + 0.5))


def valor_nas_chaves(chaves, t):
    ch = sorted(chaves or [], key=lambda c: c[0])
    if not ch:
        return None
    if t <= ch[0][0]:
        return ch[0][1]
    if t >= ch[-1][0]:
        return ch[-1][1]
    for a, b in zip(ch, ch[1:]):
        if a[0] <= t <= b[0]:
            return a[1] + (b[1] - a[1]) * (t - a[0]) / max(b[0] - a[0], 1e-5)
    return ch[-1][1]


def eh_multidao(p):
    return bool(((p.get("blender") or {}).get("anim") or {}).get("faixas"))


def estado_multidao(pl, p, t):
    """Igual ao `estado_multidao` do Criador: (pos, giro, (animação, segundos dentro dela))."""
    m = (pl.get("efeitos") or {}).get("multidao")
    if m is None or not eh_multidao(p):
        return None
    g = math.radians(m.get("giro", 90.0))
    dx, dy = math.sin(g), -math.cos(g)
    lx, ly = -dy, dx
    dist = m.get("distancia", [10.0, 16.0])
    d = dist[0] + (dist[1] - dist[0]) * sorte(p["id"] + ":d")
    l = (sorte(p["id"] + ":l") * 2 - 1) * m.get("espalhar", 1.0)
    k = max(0.0, min(1.0, t / max(m.get("segundos", 6.0), 0.1)))
    x = p["pos"][0] + dx * d * k + lx * l * k
    y = p["pos"][1] + dy * d * k + ly * l * k
    fase = sorte(p["id"] + ":f") * 20.0 / 30.0
    return [x, y, p["pos"][2]], m.get("giro", 90.0), (m.get("animacao", "Run"), fase)


def estado_ator(pl, p, t):
    """Igual ao `estado_ator` do Criador: (pos, giro_z, (animação, metros ou segundos) ou None, pose) ou None."""
    acoes = [a for a in pl.get("acoes", []) if a["peca"] == p["id"]]
    if not acoes:
        return None
    a = next((x for x in reversed(acoes) if x.get("de", 0) <= t), acoes[0])
    de = a.get("de", 0.0)
    dur = max((a.get("ate") if a.get("ate") is not None else pl["segundos"]) - de, 0.01)
    local = max(0.0, min(dur, t - de))
    dentro = de <= t <= de + dur
    pos, giro, anim = list(p["pos"]), p.get("giro", [0, 0, 0])[2], None
    tr = a.get("trilha") or []
    carro = _carro_na_acao(pl, p, t) if len(tr) >= 2 else None
    if carro is not None:
        # veículo: dirige pela trilha como no Crucible (curva suave, acelera e freia), igual ao Criador
        _, c, pose = carro
        l = _comprimento(tr)
        s = pose["distancia"] * l / max(c.comprimento, 1e-9)
        z = _altura_na_trilha(tr, a.get("alturas") or [], s)
        if z is None and not a.get("alturas"):
            apoio = apoio_do_carro(a.get("chao"), pose["distancia"])
            z = apoio[0] if apoio else None
        pos = [pose["pos"][0], pose["pos"][1], p["pos"][2] if z is None else z]
        giro = pose["giro"]
        nome = a.get("animacao") or "Walk"
        if dentro and t < de + dur:
            anim = (nome, local if nome == "Idle" else s)
    elif len(tr) >= 2:
        l = _comprimento(tr)
        s = l * local / dur
        xy, g = _ponto_na_trilha(tr, s)
        z = _altura_na_trilha(tr, a.get("alturas") or [], s)
        if z is None and not a.get("alturas"):
            # chão medido pelo Criador embaixo da trilha (o carro e as pessoas colados no terreno)
            z = chao_no_metro((a.get("chao") or {}).get("z") or [], s)
        pos = [xy.x, xy.y, p["pos"][2] if z is None else z]
        giro = g if g is not None else giro
        nome = a.get("animacao") or "Walk"
        if dentro and t < de + dur:
            anim = (nome, local if nome == "Idle" else s)
    elif a.get("animacao") and dentro:
        anim = (a["animacao"], local)
    return pos, giro, anim, a.get("pose")


PARES_KIT = {"Walk": "MV_Caminhada", "Run": "MV_Corrida", "Idle": "MV_Idle", "Caminhada": "Walk", "MV_Caminhada": "Walk",
             "Corrida": "Run", "MV_Corrida": "Run"}


def nomes_do_clipe(nome):
    """Igual ao `clipe` do Criador: o nome, MV_ + nome, ou o par do kit."""
    return [n for n in (nome, "MV_" + nome, PARES_KIT.get(nome)) if n]


def _acao_da_ficha(ficha_id, nome):
    c = bpy.data.collections.get("CF_" + nome_arquivo(ficha_id, 50))
    mapa = json.loads(c.get("criador_acoes", "{}")) if c else {}
    for n in nomes_do_clipe(nome):
        a = bpy.data.actions.get(mapa.get(n, n))
        if a is not None:
            return a
    return None


KITS = None          # pasta dos kits do THEIR RETURN (rosto, movimentos, júlia), vem do Criador
_BIBLIOTECA_MV = None
_EXPRESSOES = None


def _movimentos_do_kit():
    global _BIBLIOTECA_MV
    if _BIBLIOTECA_MV is None:
        _BIBLIOTECA_MV = {}
        if KITS:
            try:
                _BIBLIOTECA_MV = _kits(KITS)[2].BIBLIOTECA
            except Exception as e:
                avisar(aviso="não carreguei os movimentos do kit: %s" % e)
    return _BIBLIOTECA_MV


def repete(nome_acao):
    """Movimento do kit que não repete (Pular, Sentar...) fica parado no último quadro, como no Criador."""
    m = _movimentos_do_kit().get(nome_acao.split(".")[0].replace("MV_", "", 1))
    return True if m is None else bool(m.get("loop"))


# ------------------------------------------------------------ expressões (mesma conta do atuacao.rs do Criador)

TRANSICAO_ROSTO = 10.0 / 30.0


def expressoes():
    global _EXPRESSOES
    if _EXPRESSOES is None:
        _EXPRESSOES = {}
        if KITS:
            try:
                with open(os.path.join(KITS, "rosto", "expressoes.json"), encoding="utf-8") as f:
                    _EXPRESSOES = json.load(f).get("expressoes", {})
            except Exception as e:
                avisar(aviso="não li as expressões: %s" % e)
    return _EXPRESSOES


def _expressao(codigo):
    ex = expressoes()
    c = (codigo or "").strip()
    e = next((v for k, v in ex.items() if k.lower() == c.lower()), None)
    return e or next((v for v in ex.values() if v.get("nome", "").lower() == c.lower()), None)


def pesos_rosto(mistura, nomes):
    soma = {n: 0.0 for n in nomes}
    for codigo, peso in mistura:
        e = _expressao(codigo)
        if e is None or peso <= 0:
            continue
        v = {}
        for k, x in e.get("valores", {}).items():
            if k not in soma:
                for lado in ("_E", "_D"):
                    if k + lado in soma:
                        v.setdefault(k + lado, x)
        for k, x in e.get("valores", {}).items():
            if k in soma:
                v[k] = x
        for k, x in v.items():
            soma[k] += x * peso
    return {k: max(0.0, min(1.0, x)) for k, x in soma.items()}


def rosto_no_tempo(pl, p, t):
    pose = p.get("pose") or {}
    base = (pose["expressao"], pose.get("intensidade") or 1.0) if pose.get("expressao") else None
    acoes = [a for a in (pl or {}).get("acoes", []) if a["peca"] == p["id"]]
    if not acoes:
        return [base] if base else []
    exprs, atual = [], base
    for a in acoes:
        ap = a.get("pose") or {}
        if ap.get("expressao"):
            atual = (ap["expressao"], ap.get("intensidade") or 1.0)
        exprs.append(atual)
    i = max((k for k, a in enumerate(acoes) if a.get("de", 0.0) <= t), default=0)
    cur = exprs[i]
    if i == 0 or exprs[i - 1] == cur:
        return [cur] if cur else []
    k = _suave((t - acoes[i].get("de", 0.0)) / TRANSICAO_ROSTO)
    v = []
    if exprs[i - 1]:
        v.append((exprs[i - 1][0], exprs[i - 1][1] * (1 - k)))
    if cur:
        v.append((cur[0], cur[1] * k))
    return v


def mistura_da_boca(pl, pid, t):
    """A boca da fala no segundo t do plano, igual ao `fala.rs` do Criador: [(código do kit, peso)]."""
    v = 0.0
    for f in (pl or {}).get("falas") or []:
        if f.get("peca") != pid:
            continue
        curva = f.get("curva") or []
        x = (t - float(f.get("de", 0.0))) * float(f.get("qps", 30.0))
        if x < 0 or not curva:
            continue
        i = int(math.floor(x))
        if i >= len(curva):
            continue
        a = float(curva[i])
        b = float(curva[i + 1]) if i + 1 < len(curva) else 0.0
        v = max(v, (a + (b - a) * (x - i)) * float(f.get("forca", 1.0)))
    v = max(0.0, min(1.0, v))
    if v <= 0:
        return []
    s = sorte("%d:%s:%s:boca" % (int(math.floor(t / 0.2)), pid, pl.get("id", "")))
    larga, redonda = (0.45, 0.0) if s < 0.25 else ((0.0, 0.45) if s < 0.5 else (0.0, 0.0))
    m = [("V4", v * (1.0 - larga - redonda) * 0.95)]
    if larga:
        m.append(("V3", v * larga))
    if redonda:
        m.append(("V5", v * redonda))
    return m


def rosto_de(raiz):
    """A malha do rosto do kit (tem os controles Boca_*), se o personagem foi preparado."""
    for o in [raiz] + list(raiz.children_recursive):
        if o.type == "MESH" and o.data.shape_keys and "Boca_Abrir" in o.data.shape_keys.key_blocks:
            return o
    return None


def por_rosto(rosto, valores, quadro=None):
    kb = rosto.data.shape_keys.key_blocks
    for n, v in valores.items():
        if n in kb:
            kb[n].value = v
            if quadro is not None:
                kb[n].keyframe_insert("value", frame=quadro)


def animar_rosto(rosto, pl, p, f0, f1, fps):
    """Grava o rosto do plano: chave no começo e em cada quadro em que muda (transições), parado no resto."""
    kb = rosto.data.shape_keys.key_blocks
    nomes = [k.name for k in kb][1:]
    antes = None
    for f in range(f0, f1 + 1):
        t = (f - f0) / fps
        # a expressão do plano mais a boca da fala (abre e fecha no ritmo do som)
        v = pesos_rosto(list(rosto_no_tempo(pl, p, t)) + mistura_da_boca(pl, p["id"], t), nomes)
        if antes is None:
            por_rosto(rosto, v, f)
        else:
            mudou = {n: x for n, x in v.items() if abs(x - antes[n]) > 1e-4}
            if mudou:
                por_rosto(rosto, {n: antes[n] for n in mudou}, f - 1)
                por_rosto(rosto, mudou, f)
        antes = v


def _ligar_slot(strip, acao):
    if hasattr(strip, "action_slot") and getattr(acao, "slots", None) and len(acao.slots) and strip.action_slot is None:
        strip.action_slot = acao.slots[0]


def montar_planos(cj, sc, bib, atores):
    """Cada plano vira um trecho da linha do tempo: câmera própria (marcador troca de câmera), personagens
    andando nas trilhas (faixas NLA de Walk/Run no ritmo do passo) e pose por cima quando pedido."""
    planos = cj.get("planos") or []
    if not planos:
        return []
    fps = float(cj.get("fps", 30))
    sc.render.fps = int(round(fps))
    sc.render.resolution_x, sc.render.resolution_y = 1080, 1920
    for m in list(sc.timeline_markers):
        if m.name.startswith("Criador_"):
            sc.timeline_markers.remove(m)
    pecas = {p["id"]: p for p in cj.get("mundo", {}).get("pecas", [])}
    fichas = {f["id"]: f for f in cj.get("elenco", [])}
    # quem anda em algum plano: limpa animações velhas do Criador
    ativos = {a["peca"] for pl in planos for a in pl.get("acoes", []) if a["peca"] in atores}
    for pid in ativos:
        raiz, arm = atores[pid]
        raiz.animation_data_clear()
        if arm and arm.animation_data:
            for t in list(arm.animation_data.nla_tracks):
                if t.name.startswith("Criador"):
                    arm.animation_data.nla_tracks.remove(t)
    # gente da Yala (multidão) que algum plano mexe: raiz e esqueleto, e limpa as faixas velhas do Criador
    objetos = {}

    def objeto_da_peca(pid):
        if pid not in objetos:
            nome = ((pecas.get(pid) or {}).get("blender") or {}).get("objeto")
            o = bpy.data.objects.get(nome) if nome else None
            if o is None:
                # peça posta no Criador (carro do catálogo): o objeto marcado com o id dela
                o = next((x for x in sc.objects if x.get("criador_id") == pid and not x.get("criador_ator")), None)
            objetos[pid] = None if o is None else (o, next((c for c in [o] + list(o.children_recursive) if c.type == "ARMATURE"), None))
        return objetos[pid]

    giros = {}  # giro de repouso de cada peça que algum plano mexe
    partes = {}  # rodas e carroceria de cada carro, achadas (e limpas) uma vez só
    usados = set()
    for pl in planos:
        usados |= {a["peca"] for a in pl.get("acoes", []) if a["peca"] not in atores}
        if (pl.get("efeitos") or {}).get("multidao"):
            usados |= {pid for pid, p in pecas.items() if eh_multidao(p) and pid not in atores}
    for pid in usados:
        r = objeto_da_peca(pid)
        if r and r[1] is not None and r[1].animation_data:
            for t in list(r[1].animation_data.nla_tracks):
                if t.name.startswith("Criador"):
                    r[1].animation_data.nla_tracks.remove(t)
    trechos = []
    inicio = 1
    for pl in planos:
        n = max(1, int(round(pl["segundos"] * fps)))
        f0, f1 = inicio, inicio + n - 1
        pl["_f0"] = f0
        # câmera
        nome_cam = "Cam_Plano_" + pl["id"]
        cam = bpy.data.objects.get(nome_cam)
        if cam is None or cam.type != "CAMERA":
            cam = bpy.data.objects.new(nome_cam, bpy.data.cameras.new(nome_cam))
            colecao("Criador_Cameras", sc.collection).objects.link(cam)
        cam.data.lens = pl.get("camera", {}).get("lente", 35.0)
        cam.data.sensor_fit = "AUTO"
        cam.data.sensor_width = 36.0
        cam.animation_data_clear()
        cam.rotation_mode = "XYZ"
        seguida = pecas.get((pl.get("camera") or {}).get("seguir") or "")
        for f in range(f0, f1 + 1):
            ca = camera_no_tempo(pl, (f - f0) / fps)
            if ca is None:
                break
            pos, alvo = ca
            if seguida is not None:
                # câmera presa na peça (carro): as chaves são em volta dela, como `camera_na_cena` no Criador
                e = estado_ator(pl, seguida, (f - f0) / fps)
                ppos, g = (e[0], e[1]) if e else (seguida["pos"], seguida.get("giro", [0, 0, 0])[2])
                base = Vector(ppos)
                if (pl.get("camera") or {}).get("girar_junto"):
                    r = Matrix.Rotation(math.radians(g), 3, "Z")
                    pos, alvo = base + r @ pos, base + r @ alvo
                else:
                    pos, alvo = base + pos, base + alvo
            cam.location = pos
            cam.rotation_euler = (alvo - pos).to_track_quat("-Z", "Y").to_euler()
            cam.keyframe_insert("location", frame=f)
            cam.keyframe_insert("rotation_euler", frame=f)
        # foco (profundidade de campo)
        foco = pl.get("camera", {}).get("foco") or []
        if cam.data.animation_data:
            cam.data.animation_data_clear()
        cam.data.dof.use_dof = bool(foco)
        if foco:
            cam.data.dof.aperture_fstop = pl["camera"].get("abertura") or 2.8
            for f in range(f0, f1 + 1):
                cam.data.dof.focus_distance = max(0.05, valor_nas_chaves(foco, (f - f0) / fps))
                cam.data.dof.keyframe_insert("focus_distance", frame=f)
        mk = sc.timeline_markers.new("Criador_" + pl["id"], frame=f0)
        mk.camera = cam
        # personagens
        for pid in ativos:
            raiz, arm = atores[pid]
            p = pecas.get(pid)
            if p is None:
                continue
            anim_ativa = None
            for f in range(f0, f1 + 1):
                e = estado_ator(pl, p, (f - f0) / fps)
                if e is None:
                    pos, giro = p["pos"], p.get("giro", [0, 0, 0])[2]
                    anim = None
                else:
                    pos, giro, anim, _ = e
                raiz.location = pos
                raiz.rotation_mode = "XYZ"
                raiz.rotation_euler = (0, 0, math.radians(giro))
                raiz.keyframe_insert("location", frame=f)
                raiz.keyframe_insert("rotation_euler", frame=f)
                # fecha a faixa quando a animação acaba, troca (Surpreso → Com_Medo) ou o plano termina
                trocou = anim_ativa is not None and anim and anim[0] != anim_ativa[0] and f < f1
                if anim_ativa is not None and (not anim or anim[0] != anim_ativa[0] or f == f1):
                    fim = min(f + int(round(MISTURA_CORPO * fps)), f1) if trocou else f
                    _faixa_anim(arm, p, fichas, pl, anim_ativa[0], anim_ativa[1], fim, fps, entrada=anim_ativa[2])
                    anim_ativa = None
                if anim and anim_ativa is None and f < f1:
                    anim_ativa = (anim[0], f, int(round(MISTURA_CORPO * fps)) if trocou else 0)
            # pose por cima durante o plano (ex.: mão dada andando)
            _poses_por_trecho(arm, raiz, bib, p, pl, f0, f1, fps)
        # gente da Yala com ação neste plano (ex.: quem olha os braços no 004, quem esbarra no 005)
        for pid in sorted({a["peca"] for a in pl.get("acoes", []) if a["peca"] not in atores}):
            p, r = pecas.get(pid), objeto_da_peca(pid)
            if p is None or r is None:
                continue
            raiz, arm = r
            if pid not in partes:
                partes[pid] = _partes_do_carro(raiz, p) if arm is None else ([], [])
            rodas, corpo = partes[pid]
            est = {}
            for f in range(f0, f1 + 1):
                tt = (f - f0) / fps
                e = estado_ator(pl, p, tt)
                pos, giro = (list(e[0]), e[1]) if e else (list(p["pos"]), p.get("giro", [0, 0, 0])[2])
                ap = apoio_ator(pl, p, tt)
                est[f] = (pos, giro, ap[1] if ap else 0.0, ap[2] if ap else 0.0)
            _sobrepor_raiz(raiz, f0, f1, est, giros.setdefault(pid, raiz.rotation_euler.copy()))
            _mexer_carro(pl, p, rodas, corpo, f0, f1, fps)
            anim_ativa = None
            for f in range(f0, f1 + 1):
                e = estado_ator(pl, p, (f - f0) / fps)
                anim = e[2] if e else None
                trocou = anim_ativa is not None and anim and anim[0] != anim_ativa[0] and f < f1
                if anim_ativa is not None and arm is not None and (not anim or anim[0] != anim_ativa[0] or f == f1):
                    fim = min(f + int(round(MISTURA_CORPO * fps)), f1) if trocou else f
                    _faixa_anim(arm, p, fichas, pl, anim_ativa[0], anim_ativa[1], fim, fps,
                                acao=_acao_no_esqueleto(arm, anim_ativa[0]), entrada=anim_ativa[2])
                    anim_ativa = None
                if anim and anim_ativa is None and f < f1:
                    anim_ativa = (anim[0], f, int(round(MISTURA_CORPO * fps)) if trocou else 0)
            _poses_por_trecho(arm, raiz, bib, p, pl, f0, f1, fps)
        # multidão correndo
        mu = (pl.get("efeitos") or {}).get("multidao")
        if mu:
            com_acao = {a["peca"] for a in pl.get("acoes", [])}
            for pid, p in pecas.items():
                if pid in com_acao or pid in atores or not eh_multidao(p):
                    continue
                r = objeto_da_peca(pid)
                if r is None:
                    continue
                raiz, arm = r
                est = {}
                for f in range(f0, f1 + 1):
                    pos, giro, _ = estado_multidao(pl, p, (f - f0) / fps)
                    est[f] = (pos, giro)
                _sobrepor_raiz(raiz, f0, f1, est, giros.setdefault(pid, raiz.rotation_euler.copy()))
                nome = mu.get("animacao", "Run")
                acao = _acao_no_esqueleto(arm, nome) if arm is not None else None
                if acao is not None:
                    _faixa_ciclo(arm, acao, nome, f0, f1, sorte(pid + ":f") * 20.0 / 30.0 * fps)
        for pid, (raiz, arm) in atores.items():
            p = pecas.get(pid)
            rosto = rosto_de(raiz) if p is not None else None
            if rosto is not None:
                animar_rosto(rosto, pl, p, f0, f1, fps)
        trechos.append({"plano": pl["id"], "inicio": f0, "fim": f1, "camera": nome_cam})
        inicio = f1 + 1
    montar_efeitos(sc, [(pl, t["inicio"], t["fim"]) for pl, t in zip(planos, trechos)], fps)
    # borrão de movimento: o maior pedido pelos planos (o fundo borra com a câmera seguindo o carro)
    borrao = max([float((pl.get("efeitos") or {}).get("borrao") or 0.0) for pl in planos] or [0.0])
    try:
        sc.render.use_motion_blur = borrao > 0
        if borrao > 0:
            sc.render.motion_blur_shutter = max(0.05, borrao * 0.5)
    except Exception:
        pass
    sc.frame_start, sc.frame_end = 1, inicio - 1
    sc.frame_set(1)
    return trechos


def _partes_do_carro(o, p):
    """As rodas e a carroceria de um carro posto no Criador: transforma a instância em objetos de verdade (uma vez) para
    cada roda poder girar sozinha e só a carroceria balançar na suspensão. Devolve (rodas, carroceria)."""
    if not eh_veiculo(p.get("modelo", ""), p.get("nome", "")) and not o.get("criador_real"):
        return [], []
    vl = bpy.context.view_layer
    if o.instance_type == "COLLECTION" and o.instance_collection is not None:
        if not any(eh_roda(x.name) for x in o.instance_collection.all_objects):
            return [], []
        for x in vl.objects:
            x.select_set(False)
        o.select_set(True)
        vl.objects.active = o
        bpy.ops.object.duplicates_make_real(use_base_parent=True, use_hierarchy=True)
        o.instance_type = "NONE"
        o["criador_real"] = True
    # tudo no repouso antes de medir (a cena pode estar no meio de uma importação anterior)
    for x in o.children_recursive:
        if "criador_repouso" in x:
            x.animation_data_clear()
            x.matrix_basis = Matrix([list(x["criador_repouso"][i * 4:i * 4 + 4]) for i in range(4)])
    vl.update()
    achadas, corpo, pilha = [], [], list(o.children)
    while pilha:
        x = pilha.pop()
        if eh_roda(x.name):
            achadas.append(x)
        elif any(eh_roda(y.name) for y in x.children_recursive):
            pilha += list(x.children)
        else:
            corpo.append(x)
    if not achadas:
        return [], []
    inversa = o.matrix_world.inverted()
    escala = max(o.matrix_world.to_scale().z, 1e-3)
    # no espaço do modelo: X para a esquerda, a frente é -Y
    locais = [inversa @ x.matrix_world.translation for x in achadas]
    meio = sum(-l.y for l in locais) / len(locais)
    eixo = sum(l.z for l in locais) / len(locais)

    def media(frente):
        ys = [-l.y for l in locais if (-l.y > meio + 0.05) == frente]
        return sum(ys) / len(ys) if ys else meio

    entre_eixos = max((media(True) - media(False)) * escala, 0.5)

    def repouso(x):
        if "criador_repouso" not in x:
            x["criador_repouso"] = [v for linha in x.matrix_basis for v in linha]
        # do espaço da parte para o do carro, sem contar o movimento dela
        return inversa @ (x.matrix_world @ x.matrix_basis.inverted())

    rodas = [{"o": x, "base": x.matrix_basis.copy(), "pai": repouso(x), "raio": max(0.12, min(1.5, l.z * escala)), "escala": escala,
              "esquerda": l.x * escala, "frente": -l.y > meio + 0.05, "entre_eixos": entre_eixos} for x, l in zip(achadas, locais)]
    corpo = [{"o": x, "base": x.matrix_basis.copy(), "pai": repouso(x), "pivo": Vector((0.0, -meio, eixo))} for x in corpo]
    return rodas, corpo


def _mexer_carro(pl, p, rodas, corpo, f0, f1, fps):
    """Rodas girando, virando e acompanhando o chão torcido; carroceria balançando por cima delas (igual a
    `vento::girar_rodas`). As rodas não balançam: ficam no chão."""
    if not rodas:
        return
    pid = p["id"]

    def gravar(r, m, f):
        x = r["o"]
        x.rotation_mode = "QUATERNION"
        loc, rot, esc = m.decompose()
        # o mesmo giro tem dois jeitos de escrever: fica o que está perto do quadro anterior
        if r.get("antes") is not None and r["antes"].dot(rot) < 0:
            rot.negate()
        r["antes"] = rot.copy()
        x.location, x.rotation_quaternion, x.scale = loc, rot, esc
        x.keyframe_insert("location", frame=f)
        x.keyframe_insert("rotation_quaternion", frame=f)

    # antes do plano, tudo no repouso (a não ser que o plano de antes também mexa este carro)
    for r in rodas + corpo:
        r["antes"] = None
        if f0 > 0 and r.get("ate") != f0 - 1:
            gravar(r, r["base"], f0 - 1)
    for f in range(f0, f1 + 1):
        tt = (f - f0) / fps
        pc = pose_carro(pl, p, tt)
        ap = apoio_ator(pl, p, tt)
        torcao = ap[3] if ap else 0.0
        for r in rodas:
            if pc is not None:
                pose, anda = pc
                # a roda de dentro da curva anda menos; as da frente viram com o volante
                gira = (anda - r["esquerda"] * pose["virou"]) / r["raio"]
                volante = max(-ESTERCO_MAX, min(ESTERCO_MAX, math.atan(r["entre_eixos"] * pose["curva"]))) if r["frente"] else 0.0
            else:
                gira, volante = distancia_andada(pl, pid, tt) / r["raio"], 0.0
            sobe = torcao if r["frente"] == (r["esquerda"] > 0) else -torcao
            m = r["pai"].inverted() @ Matrix.Translation((0, 0, sobe / r["escala"])) @ r["pai"] @ r["base"]
            gravar(r, m @ Matrix.Rotation(volante, 4, "Z") @ Matrix.Rotation(gira, 4, "X"), f)
        pose = pc[0] if pc else {"arfagem": 0.0, "rolagem": 0.0, "vel": velocidade(pl, pid, tt)}
        sobe = Vector((0, 0, sacolejo(pid, tt, pose["vel"])))
        for c in corpo:
            b = (Matrix.Translation(c["pivo"] + sobe) @ Matrix.Rotation(-pose["rolagem"], 4, "Y")
                 @ Matrix.Rotation(-pose["arfagem"], 4, "X") @ Matrix.Translation(-c["pivo"]))
            gravar(c, c["pai"].inverted() @ b @ c["pai"] @ c["base"], f)
    for r in rodas + corpo:
        gravar(r, r["base"], f1 + 1)
        r["ate"] = f1


def _poses_por_trecho(arm, raiz, bib, p, pl, f0, f1, fps):
    """Cada ação vale do seu começo até a próxima começar (a primeira vale desde o início), como no Criador."""
    if arm is None:
        return
    acoes = [a for a in pl.get("acoes", []) if a["peca"] == p["id"]]
    for i, a in enumerate(acoes):
        if not (a.get("pose") or p.get("pose")):
            continue
        ini = f0 if i == 0 else f0 + _arred(a.get("de", 0.0) * fps)
        fim = f0 + _arred(acoes[i + 1].get("de", 0.0) * fps) - 1 if i + 1 < len(acoes) else f1
        if fim >= ini:
            _faixa_pose(arm, raiz, bib, [p.get("pose"), a.get("pose")], ini, fim, p["id"], pl["id"])


def _acao_no_esqueleto(arm, nome):
    """Run/Walk/Idle de uma pessoa da Yala: estão nas faixas (mudas) que o importador do glTF deixou."""
    ad = arm.animation_data
    if ad:
        for t in ad.nla_tracks:
            if t.name == nome and len(t.strips) and t.strips[0].action:
                return t.strips[0].action
        for t in ad.nla_tracks:
            for s in t.strips:
                if s.action and s.action.name.split(".")[0] == nome:
                    return s.action
    return bpy.data.actions.get(nome)


def _sobrepor_raiz(raiz, f0, f1, est, base):
    """Troca a posição da raiz só nos quadros f0..f1 (o resto da animação da Yala fica como estava).
    est: {quadro: (pos, giro_z) ou (pos, giro_z, inclinação em graus no X[, rolagem em graus no Y])}. base: o giro de repouso
    da peça (lido uma vez: no segundo plano a raiz ainda está inclinada do plano de antes)."""
    ad = raiz.animation_data or raiz.animation_data_create()
    rot = "rotation_quaternion" if raiz.rotation_mode == "QUATERNION" else "rotation_euler"
    caminhos = {"location": 3, rot: 4 if rot == "rotation_quaternion" else 3}
    guardar = {}
    curvas = {(fc.data_path, fc.array_index): fc for fc in _curvas(ad.action)} if ad.action else {}
    for cam, n in caminhos.items():
        for i in range(n):
            fc = curvas.get((cam, i))
            if fc is not None:
                guardar[(cam, i)] = (fc.evaluate(f0 - 1), fc.evaluate(f1 + 1))
                while True:
                    k = next((k for k in fc.keyframe_points if f0 - 0.5 <= k.co.x <= f1 + 0.5), None)
                    if k is None:
                        break
                    fc.keyframe_points.remove(k)
            else:
                v = getattr(raiz, cam)[i]
                guardar[(cam, i)] = (v, v)
    for f in range(f0, f1 + 1):
        pos, giro = est[f][0], est[f][1]
        incl = math.radians(est[f][2]) if len(est[f]) > 2 else 0.0
        rol = math.radians(est[f][3]) if len(est[f]) > 3 else 0.0
        raiz.location = pos
        raiz.keyframe_insert("location", frame=f)
        if rot == "rotation_quaternion":
            raiz.rotation_quaternion = Euler((incl, rol, math.radians(giro))).to_quaternion()
        else:
            raiz.rotation_euler = (base.x + incl, base.y + rol, math.radians(giro))
        raiz.keyframe_insert(rot, frame=f)
    for fc in _curvas(ad.action):
        v = guardar.get((fc.data_path, fc.array_index))
        if v is None:
            continue
        # segura o valor de antes e de depois do trecho: os outros planos não mudam
        if f0 - 1 >= 0:
            fc.keyframe_points.insert(f0 - 1, v[0])
        fc.keyframe_points.insert(f1 + 1, v[1])
        for k in fc.keyframe_points:
            if f0 - 1.5 <= k.co.x <= f1 + 1.5:
                k.interpolation = "LINEAR"


def _faixa_ciclo(arm, acao, nome, f0, f1, fase_q):
    """Animação em ciclo de f0 a f1 começando `fase_q` quadros dentro dela (igual ao Criador: (t + fase) % duração)."""
    for pb in arm.pose.bones:
        if not pb.name.startswith("Face"):
            pb.rotation_mode = "QUATERNION"
    ad = arm.animation_data or arm.animation_data_create()
    a0, a1 = acao.frame_range[0], acao.frame_range[1]
    dur = max(a1 - a0, 1.0)
    ph = fase_q % dur
    fim = f1 + 1
    t = ad.nla_tracks.new()
    t.name = "Criador_" + nome
    s1 = t.strips.new(nome, int(f0), acao)
    _ligar_slot(s1, acao)
    if ph > 1e-3:
        s1.action_frame_start = a0 + ph
    s1.blend_type = "REPLACE"
    s1.extrapolation = "NOTHING"
    if s1.frame_end > fim:
        s1.action_frame_end = s1.action_frame_start + (fim - f0)
    elif s1.frame_end < fim:
        ini2 = int(math.ceil(s1.frame_end - 1e-4))
        if ini2 < fim:
            s2 = t.strips.new(nome + "_2", ini2, acao)
            _ligar_slot(s2, acao)
            s2.repeat = max(0.1, (fim - ini2) / dur)
            s2.blend_type = "REPLACE"
            s2.extrapolation = "NOTHING"


FUMACA_SOBE = 70.0 / 30.0
FUMACA_SOME = 10.0 / 30.0


def bolinhas_do_plano(pl, fps):
    """Igual a `bolinhas_do_plano` do Criador."""
    v = []
    for k, f in enumerate((pl.get("efeitos") or {}).get("fumaca") or []):
        n = max(1, int(f.get("bolinhas", 14)))
        q0, q1 = _arred(f.get("de", 0.0) * fps), _arred(f["ate"] * fps)
        passo = max(1, (q1 - q0) // n)
        for i in range(n):
            ch = "%s:%d:%d" % (pl["id"], k, i)
            v.append({"origem": f["origem"], "sai": (q0 + i * passo) / fps,
                      "desvio": (sorte(ch + ":x") * 0.6 - 0.3, sorte(ch + ":y") * 0.6 - 0.3),
                      "altura": f.get("altura", 3.0), "escala": 2.0 + 1.5 * sorte(ch + ":s"),
                      "cor": f.get("cor", "#8a8a8a")})
    return v


def _cor_hex(h):
    h = h.lstrip("#")
    srgb = [int(h[i:i + 2], 16) / 255 for i in (0, 2, 4)]
    return [c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in srgb]


def _ceu_mix(w):
    """O nó que mistura o céu com branco (o 'Branco' da Yala, ou um novo entre o céu e o fundo)."""
    if w is None or w.node_tree is None:
        return None, None
    N, L = w.node_tree.nodes, w.node_tree.links
    bg = next((n for n in N if n.type == "BACKGROUND"), None)
    if bg is None:
        return None, None
    mix = next((n for n in N if n.type == "MIX" and n.name in ("Branco", "Criador_Branco")), None)
    if mix is None:
        mix = N.new("ShaderNodeMix")
        mix.name = "Criador_Branco"
        mix.data_type = "RGBA"

        def sock(col, ident):
            return next(s for s in col if s.identifier == ident)

        sock(mix.inputs, "B_Color").default_value = (1, 1, 1, 1)
        entrada = bg.inputs["Color"]
        if entrada.is_linked:
            L.new(entrada.links[0].from_socket, sock(mix.inputs, "A_Color"))
        else:
            sock(mix.inputs, "A_Color").default_value = tuple(entrada.default_value)
        L.new(sock(mix.outputs, "Result_Color"), entrada)
    return mix, bg


def montar_efeitos(sc, planos, fps):
    """Céu, exposição e fumaça de cada plano, nos quadros dele. planos: [(plano, f0, f1)]."""
    def ef(pl, k):
        return (pl.get("efeitos") or {}).get(k)

    if any(ef(pl, "ceu") for pl, _, _ in planos):
        w = sc.world
        mix, bg = _ceu_mix(w)
        if mix is not None:
            if w.node_tree.animation_data:
                w.node_tree.animation_data_clear()
            if "criador_forca" not in w:
                w["criador_forca"] = bg.inputs["Strength"].default_value
            base = w["criador_forca"]
            fac = next(s for s in mix.inputs if s.identifier == "Factor_Float")
            forca = bg.inputs["Strength"]
            for pl, f0, f1 in planos:
                ch = ef(pl, "ceu") or [[0.0, 0.0]]
                for f in range(f0, f1 + 1):
                    v = max(0.0, min(1.0, valor_nas_chaves(ch, (f - f0) / fps)))
                    fac.default_value = v
                    fac.keyframe_insert("default_value", frame=f)
                    forca.default_value = base * (1.0 + 2.5 * v)
                    forca.keyframe_insert("default_value", frame=f)
    if any(ef(pl, "exposicao") for pl, _, _ in planos):
        if sc.animation_data:
            sc.animation_data_clear()
        for pl, f0, f1 in planos:
            ch = ef(pl, "exposicao") or [[0.0, 0.0]]
            for f in range(f0, f1 + 1):
                sc.view_settings.exposure = float(sc.get("criador_exposicao_base", 0.0)) + valor_nas_chaves(ch, (f - f0) / fps)
                sc.keyframe_insert("view_settings.exposure", frame=f)
    # fumaça
    col = bpy.data.collections.get("Criador_Efeitos")
    if col is not None:
        for o in list(col.objects):
            bpy.data.objects.remove(o, do_unlink=True)
    if not any(ef(pl, "fumaca") for pl, _, _ in planos):
        return
    if col is None:
        col = colecao("Criador_Efeitos", sc.collection)
    import bmesh
    malhas = {}
    for pl, f0, f1 in planos:
        for b in bolinhas_do_plano(pl, fps):
            cor = b["cor"]
            if cor not in malhas:
                m = bpy.data.materials.get("Criador_Fumaca_" + cor) or bpy.data.materials.new("Criador_Fumaca_" + cor)
                m.use_nodes = True
                pr = next((n for n in m.node_tree.nodes if n.type == "BSDF_PRINCIPLED"), None)
                if pr is not None:
                    pr.inputs["Base Color"].default_value = (*_cor_hex(cor), 1.0)
                    pr.inputs["Alpha"].default_value = 0.7
                    pr.inputs["Roughness"].default_value = 1.0
                me = bpy.data.meshes.new("Criador_Fumaca_" + cor)
                bm = bmesh.new()
                bmesh.ops.create_icosphere(bm, subdivisions=1, radius=0.12)
                bm.to_mesh(me)
                bm.free()
                me.materials.append(m)
                malhas[cor] = me
            o = bpy.data.objects.new("Criador_Fumaca_" + pl["id"], malhas[cor])
            col.objects.link(o)
            x, y, z = b["origem"]
            fs = f0 + b["sai"] * fps
            o.location = (x, y, z)
            o.scale = (0.01,) * 3
            o.keyframe_insert("location", frame=fs)
            o.keyframe_insert("scale", frame=fs)
            o.location = (x + b["desvio"][0], y + b["desvio"][1], z + b["altura"])
            o.scale = (b["escala"],) * 3
            o.keyframe_insert("location", frame=fs + FUMACA_SOBE * fps)
            o.keyframe_insert("scale", frame=fs + FUMACA_SOBE * fps)
            o.scale = (0.01,) * 3
            o.keyframe_insert("scale", frame=fs + (FUMACA_SOBE + FUMACA_SOME) * fps)
            # só aparece no próprio plano
            for f, esc in ((f0 - 1, True), (f0, False), (f1 + 1, True)):
                if f >= 0:
                    o.hide_render = esc
                    o.keyframe_insert("hide_render", frame=f)


MISTURA_CORPO = 10.0 / 30.0   # igual ao MISTURA_CORPO do Criador (direcao.rs)


def _faixa_anim(arm, p, fichas, pl, nome, fa, fb, fps, acao=None, entrada=0):
    if arm is None:
        return
    if acao is None and p.get("ficha"):
        acao = _acao_da_ficha(p["ficha"], nome)
    if acao is None:
        return
    for pb in arm.pose.bones:
        if not pb.name.startswith("Face"):
            pb.rotation_mode = "QUATERNION"
    ad = arm.animation_data or arm.animation_data_create()
    ad.action = None
    t = ad.nla_tracks.new()
    t.name = "Criador_" + nome
    s = t.strips.new(nome, int(fa), acao)
    _ligar_slot(s, acao)
    dur = max(acao.frame_range[1] - acao.frame_range[0], 1)
    quadros = max(fb - fa, 1)
    # a ação que está valendo no começo da faixa
    acoes = [x for x in pl.get("acoes", []) if x["peca"] == p["id"]]
    t0 = (fa - pl.get("_f0", fa)) / fps
    a = next((x for x in reversed(acoes) if x.get("de", 0) <= t0 + 1e-4), acoes[0] if acoes else {})
    tr = a.get("trilha") or []
    if nome in PASSO and len(tr) >= 2:
        de = a.get("de", 0.0)
        segs = max((a.get("ate") if a.get("ate") is not None else pl["segundos"]) - de, 0.01)
        vel = _comprimento(tr) / segs
        altura = (fichas.get(p.get("ficha"), {}).get("altura", 1.0)) * p.get("escala", 1.0)
        ciclo = PASSO[nome] * altura / max(vel, 0.05) * fps  # quadros por ciclo de passo
        s.scale = ciclo / dur
    s.blend_type = "REPLACE"
    s.extrapolation = "NOTHING"
    if repete(acao.name):
        s.repeat = max(1.0, quadros / (dur * s.scale))
    elif fb > s.frame_end + 0.5:
        # não repete: segura o último quadro até o fim da faixa
        s2 = t.strips.new(nome + "_fim", int(math.ceil(s.frame_end - 1e-4)), acao)
        _ligar_slot(s2, acao)
        a1 = acao.frame_range[1]
        s2.action_frame_start, s2.action_frame_end = a1 - 1, a1
        s2.scale = max(1.0, fb - s2.frame_start)
        s2.blend_type = "REPLACE"
        s2.extrapolation = "NOTHING"
    if entrada > 0:
        # troca suave: a faixa nova entra aos poucos (influência de 0 a 1, em linha reta, igual ao peso no Criador)
        # por cima da anterior, que continua tocando por baixo
        s.use_auto_blend = False
        s.blend_in = min(entrada, max(s.frame_end - s.frame_start - 1, 0))


def _faixa_pose(arm, raiz, bib, poses, f0, f1, pid, plid):
    """Faixa NLA acima da caminhada só com os ossos citados na pose (o resto continua animado)."""
    rot, loc = {}, {}
    for pose in poses:
        if not pose:
            continue
        b = bib.get("poses", {}).get(pose.get("nome") or "", {})
        rot.update(b.get("ossos", {}))
        loc.update(b.get("loc", {}))
        rot.update(pose.get("ossos", {}))
        loc.update(pose.get("loc", {}))
    if not rot and not loc:
        return
    ad = arm.animation_data or arm.animation_data_create()
    acao_antes = ad.action
    acao = bpy.data.actions.new("Criador_Pose_%s_%s_%d" % (pid, plid, f0))
    ad.action = acao
    c = eixos_personagem_na_armadura(arm, raiz)
    ci = c.inverted()
    for nome, g in rot.items():
        pb = arm.pose.bones.get(nome)
        if pb is None:
            continue
        rb = pb.bone.matrix_local.to_3x3().normalized()
        pb.rotation_mode = "QUATERNION"
        pb.rotation_quaternion = (rb.inverted() @ (c @ quat_char(g).to_matrix() @ ci) @ rb).to_quaternion()
        pb.keyframe_insert("rotation_quaternion", frame=f0)
    for nome, v in loc.items():
        pb = arm.pose.bones.get(nome)
        if pb is None:
            continue
        pb.location = pb.bone.matrix_local.to_3x3().normalized().inverted() @ (c @ Vector(v))
        pb.keyframe_insert("location", frame=f0)
    ad.action = acao_antes
    t = ad.nla_tracks.new()
    t.name = "Criador_Pose"
    s = t.strips.new(acao.name, int(f0), acao)
    _ligar_slot(s, acao)
    s.frame_end = f1 + 1
    s.blend_type = "REPLACE"
    s.extrapolation = "NOTHING"


def renderizar_planos(sc, trechos, pasta, escala=50):
    """Começo, meio e fim de cada plano, pela câmera do plano, em 9:16."""
    os.makedirs(pasta, exist_ok=True)
    antes = (sc.camera, sc.render.resolution_percentage, sc.render.filepath, sc.render.image_settings.file_format)
    saidas = []
    try:
        sc.render.resolution_percentage = escala
        sc.render.image_settings.file_format = "PNG"
        for tr in trechos:
            cam = bpy.data.objects.get(tr["camera"])
            for nome, f in (("inicio", tr["inicio"]), ("meio", (tr["inicio"] + tr["fim"]) // 2), ("fim", tr["fim"])):
                sc.frame_set(f)
                sc.camera = cam
                caminho = os.path.join(pasta, "%s_%s_q%04d.png" % (tr["plano"], nome, f))
                sc.render.filepath = caminho
                bpy.ops.render.render(write_still=True, scene=sc.name)
                saidas.append({"plano": tr["plano"], "momento": nome, "quadro": f, "arquivo": caminho})
                avisar(etapa="render", feitos=len(saidas), total=3 * len(trechos))
    finally:
        sc.camera, sc.render.resolution_percentage, sc.render.filepath, sc.render.image_settings.file_format = antes
    return saidas


# ------------------------------------------------------------ converter qualquer 3D para GLB

FORMATOS = {
    ".fbx": "fbx", ".obj": "obj", ".ply": "ply", ".stl": "stl", ".abc": "abc",
    ".usd": "usd", ".usda": "usd", ".usdc": "usd", ".usdz": "usd",
    ".gltf": "gltf", ".glb": "gltf", ".bbmodel": "bbmodel", ".blend": "blend",
    ".skp": "skp",
}


def _importar_arquivo(entrada):
    tipo = FORMATOS.get(os.path.splitext(entrada)[1].lower())
    if tipo == "fbx":
        if hasattr(bpy.ops.wm, "fbx_import"):
            bpy.ops.wm.fbx_import(filepath=entrada)
        else:
            bpy.ops.import_scene.fbx(filepath=entrada)
    elif tipo == "obj":
        bpy.ops.wm.obj_import(filepath=entrada)
    elif tipo == "ply":
        bpy.ops.wm.ply_import(filepath=entrada)
    elif tipo == "stl":
        bpy.ops.wm.stl_import(filepath=entrada)
    elif tipo == "abc":
        bpy.ops.wm.alembic_import(filepath=entrada)
    elif tipo == "usd":
        bpy.ops.wm.usd_import(filepath=entrada)
    elif tipo == "gltf":
        bpy.ops.import_scene.gltf(filepath=entrada)
    elif tipo == "bbmodel":
        construir_bbmodel(entrada)
    elif tipo == "skp":
        # SketchUp: o Blender não lê sozinho; quem lê é a extensão "OpenSKP Import/Export" (extensions.blender.org)
        if not hasattr(bpy.ops.import_scene, "openskp"):
            try:
                import addon_utils
                for m in addon_utils.modules():
                    if "openskp" in m.__name__.lower():
                        addon_utils.enable(m.__name__, default_set=False)
            except Exception:
                pass
        if not hasattr(bpy.ops.import_scene, "openskp"):
            raise RuntimeError("para abrir arquivo do SketchUp (.skp) falta instalar no Blender a extensão "
                               "'OpenSKP Import/Export' (Editar > Preferências > Obter Extensões)")
        bpy.ops.import_scene.openskp(filepath=entrada)
        # a extensão traz componentes e grupos como "instâncias" (um vazio que aponta para a malha guardada à parte):
        # vira tudo malha de verdade, senão o GLB sai vazio
        sc = bpy.context.scene
        for _ in range(8):
            inst = [o for o in sc.objects if o.instance_type == "COLLECTION" and o.instance_collection]
            if not inst:
                break
            for o in bpy.context.view_layer.objects:
                o.select_set(False)
            for o in inst:
                o.select_set(True)
            bpy.context.view_layer.objects.active = inst[0]
            bpy.ops.object.duplicates_make_real(use_base_parent=False, use_hierarchy=False)
            for o in inst:
                bpy.data.objects.remove(o)
    else:
        raise RuntimeError("formato não suportado: %s" % entrada)


def converter(entrada, saida):
    """Abre/importa um arquivo 3D e grava tudo o que aparece como um GLB só."""
    sc = bpy.context.scene
    if FORMATOS.get(os.path.splitext(entrada)[1].lower()) != "blend":
        bpy.ops.wm.read_homefile(use_empty=True)
        sc = bpy.context.scene
        _importar_arquivo(entrada)
    vl = bpy.context.view_layer
    objs = [o for o in sc.objects if o.type in TIPOS_COM_FORMA | {"EMPTY", "ARMATURE"} and visivel(o, vl)
            and not (o.type == "MESH" and so_volume(o))]
    if not any(o.type in TIPOS_COM_FORMA for o in objs):
        raise RuntimeError("nada visível para converter em %s" % entrada)
    for o in vl.objects:
        o.select_set(False)
    for o in objs:
        o.select_set(True)
    os.makedirs(os.path.dirname(os.path.abspath(saida)), exist_ok=True)
    # cores por vértice sempre (FBX, PLY e Polyfork guardam a cor assim, mesmo sem o material usar)
    for o in objs:
        if o.type == "MESH" and len(o.data.color_attributes) > 1:
            i = camada_de_cor_real(o.data)
            if i is not None:
                o.data.color_attributes.active_color_index = i
                o.data.color_attributes.render_color_index = i
    bpy.ops.export_scene.gltf(filepath=saida, export_format="GLB", use_selection=True, use_active_scene=True,
                              export_apply=True, export_animations=True, export_cameras=False, export_lights=False,
                              export_vertex_color="ACTIVE", export_all_vertex_colors=False, export_yup=True)
    # tamanho total, para quem converte saber se veio em milímetros ou em metros
    lo, hi = Vector((1e9,) * 3), Vector((-1e9,) * 3)
    for o in objs:
        if o.type in TIPOS_COM_FORMA:
            for c in o.bound_box:
                w = o.matrix_world @ Vector(c)
                lo = Vector(map(min, lo, w))
                hi = Vector(map(max, hi, w))
    tam = [r3(v) for v in (hi - lo)]
    dica = None
    if max(tam) > 200:
        dica = "maior que 200 m: talvez esteja em milímetros (use escala 0.001) ou centímetros (0.01)"
    elif max(tam) < 0.02:
        dica = "menor que 2 cm: talvez precise de escala maior"
    avisar(fim="converter", saida=saida, objetos=len(objs), tamanho_m=tam, dica=dica)


# ------------------------------------------------------------ Blockbench (.bbmodel)

def _bb_para_blender(v):
    """Blockbench: 16 unidades = 1 m, Y para cima, Z para a frente → Blender (x, -z, y)."""
    return Vector((v[0] / 16.0, -v[2] / 16.0, v[1] / 16.0))


def _bb_rotacao(rot, origem):
    """Giro de um cubo ou grupo do Blockbench (graus, ordem ZYX como no three.js) em volta da origem."""
    rx, ry, rz = [math.radians(a) for a in (rot or (0, 0, 0))]
    m = (Matrix.Rotation(rz, 4, "Z") @ Matrix.Rotation(ry, 4, "Y") @ Matrix.Rotation(rx, 4, "X"))
    o = Vector(origem or (0, 0, 0))
    return Matrix.Translation(o) @ m @ Matrix.Translation(-o)


def construir_bbmodel(caminho):
    import base64
    import tempfile
    with open(caminho, encoding="utf-8") as f:
        d = json.load(f)
    res = d.get("resolution") or {"width": 16, "height": 16}
    # texturas (vêm dentro do arquivo, em base64) → materiais com pixel nítido
    mats = []
    for i, t in enumerate(d.get("textures") or []):
        mat = bpy.data.materials.new(t.get("name") or "textura%d" % i)
        mat.use_nodes = True
        bsdf = next(n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
        fonte = t.get("source") or ""
        if fonte.startswith("data:image"):
            dados = base64.b64decode(fonte.split(",", 1)[1])
            tmp = os.path.join(tempfile.gettempdir(), "criador_bb_%d.png" % i)
            with open(tmp, "wb") as g:
                g.write(dados)
            img = bpy.data.images.load(tmp)
            img.pack()
            tex = mat.node_tree.nodes.new("ShaderNodeTexImage")
            tex.image = img
            tex.interpolation = "Closest"
            mat.node_tree.links.new(tex.outputs["Color"], bsdf.inputs[0])
            mat.node_tree.links.new(tex.outputs["Alpha"], bsdf.inputs["Alpha"])
        mats.append((mat, t.get("uv_width") or res["width"], t.get("uv_height") or res["height"]))
    # transformação de grupo de cada elemento (grupos aninhados no "outliner")
    grupo_de = {}

    def descer(no, acima):
        if isinstance(no, str):
            grupo_de[no] = acima
            return
        m = acima @ _bb_rotacao(no.get("rotation"), no.get("origin"))
        for filho in no.get("children") or []:
            descer(filho, m)

    for no in d.get("outliner") or []:
        descer(no, Matrix.Identity(4))

    verts, faces, uvs, mat_idx = [], [], [], []
    CANTOS = {  # canto de cima à esquerda, de baixo à esquerda, de baixo à direita, de cima à direita (visto de fora)
        "north": ((1, 1, 0), (1, 0, 0), (0, 0, 0), (0, 1, 0)),
        "south": ((0, 1, 1), (0, 0, 1), (1, 0, 1), (1, 1, 1)),
        "east": ((1, 1, 1), (1, 0, 1), (1, 0, 0), (1, 1, 0)),
        "west": ((0, 1, 0), (0, 0, 0), (0, 0, 1), (0, 1, 1)),
        "up": ((0, 1, 0), (0, 1, 1), (1, 1, 1), (1, 1, 0)),
        "down": ((0, 0, 1), (0, 0, 0), (1, 0, 0), (1, 0, 1)),
    }
    for el in d.get("elements") or []:
        if el.get("visibility") is False:
            continue
        m = grupo_de.get(el.get("uuid"), Matrix.Identity(4)) @ _bb_rotacao(el.get("rotation"), el.get("origin"))
        tipo = el.get("type", "cube")
        if tipo == "cube":
            inf = el.get("inflate", 0.0)
            a = [el["from"][k] - inf for k in range(3)]
            b = [el["to"][k] + inf for k in range(3)]
            for lado, cantos in CANTOS.items():
                fc = (el.get("faces") or {}).get(lado)
                if not fc or fc.get("texture") is None:
                    continue
                ti = fc["texture"] if isinstance(fc["texture"], int) else 0
                _, uw, uh = mats[ti] if ti < len(mats) else (None, res["width"], res["height"])
                u1, v1, u2, v2 = fc.get("uv", (0, 0, uw, uh))
                quatro = [(u1, v1), (u1, v2), (u2, v2), (u2, v1)]
                giro = int(fc.get("rotation", 0)) // 90 % 4
                quatro = quatro[-giro:] + quatro[:-giro] if giro else quatro
                base = len(verts)
                for c in cantos:
                    p = [b[k] if c[k] else a[k] for k in range(3)]
                    verts.append(_bb_para_blender(m @ Vector(p)))
                faces.append((base, base + 1, base + 2, base + 3))
                uvs.append([(u / uw, 1 - v / uh) for u, v in quatro])
                mat_idx.append(ti)
        elif tipo == "mesh":
            vs = el.get("vertices") or {}
            o = Vector(el.get("origin") or (0, 0, 0))
            for fc in (el.get("faces") or {}).values():
                ks = fc.get("vertices") or []
                if len(ks) < 3:
                    continue
                ti = fc.get("texture") if isinstance(fc.get("texture"), int) else 0
                _, uw, uh = mats[ti] if ti < len(mats) else (None, res["width"], res["height"])
                base = len(verts)
                for k in ks:
                    verts.append(_bb_para_blender(m @ (Vector(vs[k]) + o)))
                faces.append(tuple(range(base, base + len(ks))))
                uvs.append([((fc.get("uv") or {}).get(k, (0, 0))[0] / uw, 1 - (fc.get("uv") or {}).get(k, (0, 0))[1] / uh) for k in ks])
                mat_idx.append(ti)
    if not faces:
        raise RuntimeError("o .bbmodel não tem cubos ou malhas visíveis")
    me = bpy.data.meshes.new(d.get("name") or os.path.splitext(os.path.basename(caminho))[0])
    me.from_pydata([tuple(v) for v in verts], [], faces)
    camada = me.uv_layers.new(name="UV")
    for poly, quatro in zip(me.polygons, uvs):
        for li, uv in zip(poly.loop_indices, quatro):
            camada.data[li].uv = uv
    for mat, _, _ in mats:
        me.materials.append(mat)
    for poly, ti in zip(me.polygons, mat_idx):
        poly.material_index = min(ti, max(len(mats) - 1, 0))
    me.update()
    o = bpy.data.objects.new(me.name, me)
    bpy.context.scene.collection.objects.link(o)
    return o


# ---------------------------------------------------------------- clima, luzes, chuva e névoa
# Os mesmos números de `clima.rs` e `ambiente.rs` do Criador.

CLIMAS = {
    # nome: (céu, cor do sol, força lux, altura, direção, cor ambiente, ambiente, neblina m, cor neblina, exposição, chuva, molhado,
    #        vento, de onde o vento vem, neve caindo, neve no chão, poças, folhas voando)
    "dia": (None, "#fff4e0", 9000, 59, 56, "#ffffff", 600, 0, "#c8d4e0", 0.0, 0.0, 0.0, 0.0, 45, 0.0, 0.0, 0.0, 0.0),
    "madrugada": ("#080d1c", "#8296e6", 500, 28, -120, "#27356a", 150, 140, "#0a1022", 1.6, 0.0, 0.0, 0.0, 45, 0.0, 0.0, 0.0, 0.0),
    "amanhecer": ("#f0b9a2", "#ffae6e", 4500, 8, 100, "#ffd6c6", 420, 320, "#f3c6b4", 0.3, 0.0, 0.0, 0.0, 45, 0.0, 0.0, 0.0, 0.0),
    "manha": ("#bcd6ea", "#ffeccb", 7500, 32, 95, "#eef4ff", 560, 0, "#d4e2ee", 0.0, 0.0, 0.0, 0.0, 45, 0.0, 0.0, 0.0, 0.0),
    "verao": ("#86c0f2", "#fff6d6", 13000, 78, 40, "#fff3d2", 760, 0, "#cfe4f6", 0.0, 0.0, 0.0, 0.0, 45, 0.0, 0.0, 0.0, 0.0),
    "calor_seco": ("#ead2a2", "#ffe2a6", 13500, 68, 50, "#ffe6ba", 700, 420, "#ead2a2", 0.0, 0.0, 0.0, 0.0, 45, 0.0, 0.0, 0.0, 0.0),
    "tarde_dourada": ("#f1cb94", "#ffb65e", 6800, 16, -95, "#ffdcae", 470, 0, "#f1cb94", 0.1, 0.0, 0.0, 0.0, 45, 0.0, 0.0, 0.0, 0.0),
    "por_do_sol": ("#e98f66", "#ff8242", 3200, 4, -100, "#c78e96", 330, 380, "#e9a27e", 0.5, 0.0, 0.0, 0.1, 45, 0.0, 0.0, 0.0, 0.0),
    "anoitecer": ("#46558a", "#8c9ad8", 1100, 12, -105, "#6674ae", 260, 0, "#46558a", 1.0, 0.0, 0.0, 0.0, 45, 0.0, 0.0, 0.0, 0.0),
    "noite": ("#0b1326", "#9cb2ff", 650, 45, 140, "#2b3c68", 170, 260, "#0c1428", 1.4, 0.0, 0.0, 0.0, 45, 0.0, 0.0, 0.0, 0.0),
    "luar": ("#172340", "#cbd7ff", 1300, 55, 150, "#364a76", 200, 0, "#172340", 1.3, 0.0, 0.0, 0.0, 45, 0.0, 0.0, 0.0, 0.0),
    "nublado": ("#b3bbc3", "#e0e5ea", 3200, 60, 56, "#d3d9df", 950, 450, "#b3bbc3", 0.0, 0.0, 0.0, 0.25, 45, 0.0, 0.0, 0.0, 0.0),
    "frio": ("#c9d9e9", "#dcebff", 6000, 24, 70, "#c9dcf5", 680, 340, "#d9e5f1", 0.0, 0.0, 0.0, 0.3, 45, 0.0, 0.0, 0.0, 0.0),
    "neblina": ("#c5c9cd", "#e6e8ea", 2600, 40, 56, "#d9dcdf", 850, 60, "#c5c9cd", 0.0, 0.0, 0.0, 0.0, 45, 0.0, 0.0, 0.0, 0.0),
    "chuva": ("#6c7885", "#b2bec9", 2200, 55, 56, "#8d99a5", 560, 130, "#6c7885", 0.2, 0.55, 0.8, 0.35, 45, 0.0, 0.0, 0.3, 0.0),
    "tempestade": ("#39414e", "#9aa6b6", 1300, 50, 56, "#5f6a7a", 380, 110, "#39414e", 0.6, 1.0, 1.0, 0.85, 45, 0.0, 0.0, 0.7, 0.6),
    "chuva_forte": ("#566070", "#a8b4c2", 1700, 55, 56, "#7c8896", 470, 85, "#566070", 0.4, 1.0, 1.0, 0.55, 45, 0.0, 0.0, 0.6, 0.2),
    "noite_chuva": ("#070a12", "#8ea2e6", 260, 50, 140, "#222c48", 95, 90, "#090d18", 1.2, 1.0, 1.0, 0.5, 45, 0.0, 0.0, 0.6, 0.15),
    "noite_nevoa": ("#0d1424", "#a6b8f4", 600, 40, 140, "#2c3a60", 170, 70, "#141c30", 1.4, 0.0, 0.35, 0.0, 45, 0.0, 0.0, 0.0, 0.0),
    "ventania": ("#9fb3c6", "#f2f0e6", 6500, 45, 56, "#dfe6ee", 700, 380, "#b9c7d4", 0.0, 0.0, 0.0, 1.0, 90, 0.0, 0.0, 0.0, 0.7),
    "neve": ("#d4dbe3", "#eef3ff", 3500, 30, 70, "#e4ecf6", 900, 220, "#d4dbe3", 0.0, 0.0, 0.0, 0.15, 45, 0.55, 0.85, 0.0, 0.0),
    "nevasca": ("#aab3bd", "#dfe6f0", 1800, 35, 70, "#c9d2dc", 750, 70, "#b9c2cc", 0.3, 0.0, 0.0, 0.9, 60, 1.0, 1.0, 0.0, 0.0),
    "inverno": ("#b9d3ec", "#f4f8ff", 8000, 22, 80, "#e2ecf8", 760, 380, "#d8e4f0", -0.2, 0.0, 0.0, 0.1, 45, 0.0, 1.0, 0.0, 0.0),
    "noite_neve": ("#0e1626", "#a9bcf2", 700, 45, 140, "#3a4a72", 220, 160, "#18223a", 1.3, 0.0, 0.0, 0.25, 45, 0.5, 0.9, 0.0, 0.0),
}
CAMPOS_CLIMA = ("ceu", "sol_cor", "sol_forca", "sol_altura", "sol_direcao", "ambiente_cor", "ambiente", "neblina", "neblina_cor", "exposicao", "chuva", "molhado",
                "vento", "vento_direcao", "neve", "neve_chao", "pocas", "folhas")
NEVE_LADO, NEVE_ALTURA, NEVE_VELOCIDADE, NEVE_FLOCOS = 40.0, 14.0, 1.3, 5000.0


def rumo_do_vento(c):
    """Para onde o vento sopra (x, y), igual ao `rumo_do_vento` do Criador; vento_direcao diz de onde ele vem."""
    d = math.radians(float((c or {}).get("vento_direcao", 45.0)))
    return (-math.sin(d), math.cos(d))


def flexibilidade(modelo, nome):
    """Igual a `vento::flexibilidade` do Criador: quanto a peça balança no vento, ou None se não é planta."""
    m = ("%s %s" % (modelo, nome)).lower()
    tem = lambda ps: any(p in m for p in ps)
    if tem(("terreno", "terrain", "street", "stump", "log", "house", "trunk", "fallen", "sign", "lamp", "lantern", "cut-tree", "lumber", "toco", "tronco", "casa", "carved", "statue", "planter-box", "fence")):
        return None
    if tem(("grass", "reed", "wheat", "fern", "flower", "tuft", "weed", "capim", "mato", "trigo", "flor", "samambaia", "crop", "corn")):
        return 1.8
    if tem(("bush", "shrub", "hedge", "arbusto", "plant", "planta", "bamboo", "bambu")):
        return 1.35
    if tem(("palm", "palmeira", "coconut", "coqueiro")):
        return 1.2
    if tem(("tree", "pine", "birch", "oak", "willow", "maple", "spruce", "fir", "cypress", "cedar", "poplar", "arvore", "árvore", "pinheiro", "conifer", "sapling", "canopy")):
        return 1.0
    return None


def eh_roda(nome):
    n = nome.lower().split(".")[0]
    return n.startswith(("wheel", "tyre", "tire", "roda", "pneu"))


def eh_veiculo(modelo, nome):
    """Igual a `vento::eh_veiculo` do Criador."""
    m = ("%s %s" % (modelo, nome)).lower()
    tem = lambda ps: any(p in m for p in ps)
    return tem(("car", "truck", "van", "bus", "taxi", "pickup", "sedan", "jeep", "ambulance", "suv", "motorcycle", "scooter", "tractor", "lorry",
                "hatchback", "coupe", "wagon", "carro", "caminh", "onibus", "ônibus", "moto", "trator", "viatura")) and not tem(
        ("cart", "carpet", "card", "scar", "carton", "caravan-park", "cargo-net", "carousel", "vanity", "bush", "busk", "lift-car", "diner-car"))


def distancia_andada(pl, pid, t):
    """Igual a `vento::distancia_andada`: metros andados até t (as rodas giram por isto)."""
    s = 0.0
    for a in pl.get("acoes", []):
        tr = a.get("trilha") or []
        if a["peca"] != pid or len(tr) < 2:
            continue
        de = a.get("de", 0.0)
        dur = max((a.get("ate") if a.get("ate") is not None else pl["segundos"]) - de, 0.01)
        s += _comprimento(tr) * max(0.0, min(1.0, (t - de) / dur))
    return s


def velocidade(pl, pid, t):
    d = 0.05
    a = max(t - d, 0.0)
    return (distancia_andada(pl, pid, t + d) - distancia_andada(pl, pid, a)) / (t + d - a)


def sacolejo(pid, t, vel):
    if vel <= 0.05:
        return 0.0
    ph = sorte("%s:sacolejo" % pid) * math.tau
    forca = min(vel / 8.0, 1.0) * 0.014
    return forca * (0.6 * math.sin(math.tau * 1.6 * t + ph) + 0.4 * math.sin(math.tau * 3.7 * t + 2 * ph))


# ------------------------------------------------------------ carro dirigindo (igual a `conducao.rs` do Criador)
# As contas vêm do addon de veículos do Crucible (codepawl/crucible, src/vehicle.js, licença MIT, © codepawl):
# trilha em spline Catmull-Rom centrípeta reamostrada a cada 10 cm, perfil de velocidade com aceleração, frenagem e
# limite lateral, suspensão (arfagem e rolagem) por mola e amortecedor a 240 Hz, esterço pela curvatura.

CONDUCAO_ESPACO = 0.1
CONDUCAO_MAX_AMOSTRAS = 20000.0
CONDUCAO_VEL_MINIMA = 0.5
CONDUCAO_ACELERACAO, CONDUCAO_FRENAGEM, CONDUCAO_LATERAL, CONDUCAO_MINIMO_NA_CURVA = 2.5, 3.0, 4.5, 0.75
CONDUCAO_PASSO = 1.0 / 240.0
CONDUCAO_ANGULO_MAX = 0.035
CONDUCAO_GANHO_ROLAGEM, CONDUCAO_GANHO_ARFAGEM = 0.007, 0.006
CONDUCAO_MOLA_HZ, CONDUCAO_AMORTECIMENTO = 1.6, 0.6
ESTERCO_MAX = math.radians(35.0)


def _dist2(a, b):
    return math.hypot(b[0] - a[0], b[1] - a[1])


def _centripeto(p, t, tempo):
    def mistura(a, b, ta, tb):
        v = tb - ta
        return ((tb - tempo) / v * a[0] + (tempo - ta) / v * b[0], (tb - tempo) / v * a[1] + (tempo - ta) / v * b[1])
    a1 = mistura(p[0], p[1], t[0], t[1])
    a2 = mistura(p[1], p[2], t[1], t[2])
    a3 = mistura(p[2], p[3], t[2], t[3])
    return mistura(mistura(a1, a2, t[0], t[2]), mistura(a2, a3, t[1], t[3]), t[1], t[2])


def _spline(pontos):
    if len(pontos) == 2:
        return list(pontos)
    ref = lambda d, f: (2 * d[0] - f[0], 2 * d[1] - f[1])
    p = [ref(pontos[0], pontos[1])] + list(pontos) + [ref(pontos[-1], pontos[-2])]
    linha = [pontos[0]]
    for seg in range(1, len(p) - 2):
        c = p[seg - 1:seg + 3]
        t = [0.0]
        for i in range(1, 4):
            t.append(t[i - 1] + math.sqrt(_dist2(c[i - 1], c[i])))
        quantos = int(max(8.0, min(2000.0, math.ceil(_dist2(c[1], c[2]) / 0.05))))
        for passo in range(1, quantos + 1):
            linha.append(_centripeto(c, t, t[1] + (t[2] - t[1]) * passo / quantos))
    return linha


def _interpolar(v, espaco, d):
    p = max(0.0, min(float(len(v) - 1), d / espaco))
    i = min(int(math.floor(p)), len(v) - 2)
    f = p - i
    return v[i] + (v[i + 1] - v[i]) * f


class Conducao:
    """A condução de uma ação (trilha + duração): pose do carro em qualquer segundo. Igual ao `Conducao` do Criador."""

    def __init__(self, trilha, duracao, entra_andando, sai_andando):
        pts = []
        for q in trilha:
            q = (float(q[0]), float(q[1]))
            if not pts or _dist2(pts[-1], q) > 1e-6:
                pts.append(q)
        if len(pts) < 2:
            raise ValueError("trilha curta")
        self.duracao = max(float(duracao), 0.05)
        linha = _spline(pts)
        acum = [0.0]
        for i in range(1, len(linha)):
            acum.append(acum[i - 1] + _dist2(linha[i - 1], linha[i]))
        total = acum[-1]
        if total < 1e-6:
            raise ValueError("trilha sem comprimento")
        intervalos = max(2, int(math.ceil(total / max(CONDUCAO_ESPACO, total / CONDUCAO_MAX_AMOSTRAS))))
        esp = total / intervalos
        pos, seg = [], 0
        for i in range(intervalos + 1):
            d = i * esp
            while seg < len(linha) - 2 and acum[seg + 1] < d:
                seg += 1
            vao = acum[seg + 1] - acum[seg]
            f = max(0.0, min(1.0, (d - acum[seg]) / vao)) if vao > 0 else 0.0
            pos.append((linha[seg][0] + (linha[seg + 1][0] - linha[seg][0]) * f, linha[seg][1] + (linha[seg + 1][1] - linha[seg][1]) * f))
        self.pontos, self.comprimento, self.espaco = pos, total, esp
        rumos = []
        for i in range(len(pos)):
            a, b = pos[max(0, i - 1)], pos[min(len(pos) - 1, i + 1)]
            dx, dy = b[0] - a[0], b[1] - a[1]
            h = math.atan2(dx, -dy) if math.hypot(dx, dy) > 1e-9 else (rumos[-1] if rumos else 0.0)
            if rumos:
                h += round((rumos[-1] - h) / math.tau) * math.tau
            rumos.append(h)
        self.rumos = rumos
        brutas = []
        for i in range(len(rumos)):
            a, b = max(0, i - 1), min(len(rumos) - 1, i + 1)
            brutas.append((rumos[b] - rumos[a]) / (max(b - a, 1) * esp))
        self.curvas = [sum(brutas[max(0, i - 5):min(len(brutas) - 1, i + 5) + 1]) / (min(len(brutas) - 1, i + 5) - max(0, i - 5) + 1)
                       for i in range(len(brutas))]
        cruzeiro = total / self.duracao
        vels, tempos = self._perfil(cruzeiro, entra_andando, sai_andando)
        for _ in range(12):
            cruzeiro = max(0.05, min(300.0, cruzeiro * tempos[-1] / self.duracao))
            vels, tempos = self._perfil(cruzeiro, entra_andando, sai_andando)
        escala = self.duracao / max(tempos[-1], 1e-9)
        self.tempos = [t * escala for t in tempos]
        self.vels = [v / escala for v in vels]
        self._suspensao()

    def _perfil(self, cruzeiro, entra, sai):
        n, esp = len(self.curvas), self.espaco
        q = [min(cruzeiro * cruzeiro, max(CONDUCAO_LATERAL / max(abs(k), 1e-9), CONDUCAO_VEL_MINIMA ** 2, (CONDUCAO_MINIMO_NA_CURVA * cruzeiro) ** 2)) for k in self.curvas]
        if not entra:
            q[0] = 0.0
        for i in range(1, n):
            q[i] = min(q[i], q[i - 1] + 2 * CONDUCAO_ACELERACAO * esp)
        if not sai:
            q[-1] = 0.0
        for i in range(n - 2, -1, -1):
            q[i] = min(q[i], q[i + 1] + 2 * CONDUCAO_FRENAGEM * esp)
        v = [math.sqrt(x) for x in q]
        t = [0.0] * n
        for i in range(1, n):
            t[i] = t[i - 1] + esp / max((v[i - 1] + v[i]) / 2, 1e-6)
        return v, t

    def _intervalo(self, t):
        a, b = 0, len(self.tempos) - 1
        while b - a > 1:
            m = (a + b) // 2
            if self.tempos[m] <= t:
                a = m
            else:
                b = m
        return a

    def distancia(self, t):
        if t <= 0:
            return 0.0
        if t >= self.duracao:
            return self.comprimento
        i = self._intervalo(t)
        e = t - self.tempos[i]
        acel = (self.vels[i + 1] ** 2 - self.vels[i] ** 2) / (2 * self.espaco)
        return min(i * self.espaco + self.vels[i] * e + 0.5 * acel * e * e, self.comprimento)

    def vel(self, t):
        if t <= 0:
            return self.vels[0]
        if t >= self.duracao:
            return self.vels[-1]
        i = self._intervalo(t)
        e = t - self.tempos[i]
        acel = (self.vels[i + 1] ** 2 - self.vels[i] ** 2) / (2 * self.espaco)
        return max(self.vels[i] + acel * e, 0.0)

    def _suspensao(self):
        passos = int(math.ceil(self.duracao / CONDUCAO_PASSO)) + 2
        omega = math.tau * CONDUCAO_MOLA_HZ
        amort = 2 * CONDUCAO_AMORTECIMENTO * omega
        p = r = vp = vr = 0.0
        self.arfagens, self.rolagens = [], []
        for k in range(passos):
            t = k * CONDUCAO_PASSO
            v = self.vel(t)
            longitudinal = (self.vel(t + CONDUCAO_PASSO) - self.vel(t - CONDUCAO_PASSO)) / (2 * CONDUCAO_PASSO)
            alvo_p = max(-CONDUCAO_ANGULO_MAX, min(CONDUCAO_ANGULO_MAX, CONDUCAO_GANHO_ARFAGEM * longitudinal))
            curva = _interpolar(self.curvas, self.espaco, self.distancia(t))
            alvo_r = max(-CONDUCAO_ANGULO_MAX, min(CONDUCAO_ANGULO_MAX, CONDUCAO_GANHO_ROLAGEM * v * v * curva))
            vp += (omega * omega * (alvo_p - p) - amort * vp) * CONDUCAO_PASSO
            vr += (omega * omega * (alvo_r - r) - amort * vr) * CONDUCAO_PASSO
            p += vp * CONDUCAO_PASSO
            r += vr * CONDUCAO_PASSO
            self.arfagens.append(p)
            self.rolagens.append(r)

    def no_caminho(self, s):
        """Ponto e rumo (rad) da curva no metro s; antes do começo e depois do fim, segue reto."""
        d = max(0.0, min(self.comprimento, s))
        i = min(int(math.floor(d / self.espaco)), len(self.pontos) - 2)
        f = min(d / self.espaco, float(len(self.pontos) - 1)) - i
        a, b = self.pontos[i], self.pontos[i + 1]
        rumo, sobra = _interpolar(self.rumos, self.espaco, d), s - d
        return (a[0] + (b[0] - a[0]) * f + math.sin(rumo) * sobra, a[1] + (b[1] - a[1]) * f - math.cos(rumo) * sobra), rumo

    def pose(self, t):
        """{pos, giro (graus), distancia, vel, curva, virou, arfagem, rolagem}, como o `PoseCarro` do Criador."""
        d = self.distancia(t)
        x = _interpolar([p[0] for p in self.pontos], self.espaco, d)
        y = _interpolar([p[1] for p in self.pontos], self.espaco, d)
        rumo = _interpolar(self.rumos, self.espaco, d)
        k = max(0.0, min((len(self.arfagens) - 1) * CONDUCAO_PASSO, t)) / CONDUCAO_PASSO
        i = min(int(math.floor(k)), len(self.arfagens) - 2)
        f = k - i
        return {"pos": (x, y), "giro": math.degrees(rumo), "distancia": d, "vel": self.vel(t),
                "curva": _interpolar(self.curvas, self.espaco, d), "virou": rumo - self.rumos[0],
                "arfagem": self.arfagens[i] + (self.arfagens[i + 1] - self.arfagens[i]) * f,
                "rolagem": self.rolagens[i] + (self.rolagens[i + 1] - self.rolagens[i]) * f}


_CONDUCOES = {}


def conducao_da_acao(pl, a):
    tr = a.get("trilha") or []
    if len(tr) < 2:
        return None
    de = a.get("de", 0.0)
    dur = max((a.get("ate") if a.get("ate") is not None else pl["segundos"]) - de, 0.01)
    entra = de <= 1e-3
    sai = a.get("ate") is None or a["ate"] >= pl["segundos"] - 1e-3
    chave = json.dumps([tr, dur, entra, sai])
    if chave not in _CONDUCOES:
        if len(_CONDUCOES) > 200:
            _CONDUCOES.clear()
        try:
            _CONDUCOES[chave] = Conducao(tr, dur, entra, sai)
        except ValueError:
            _CONDUCOES[chave] = None
    return _CONDUCOES[chave]


def pose_carro(pl, p, t):
    """Igual a `conducao::pose_no_plano`: (pose, metros andados desde o começo do plano) ou None."""
    if not eh_veiculo(p.get("modelo", ""), p.get("nome", "")):
        return None
    acoes = [(i, a) for i, a in enumerate(pl.get("acoes", [])) if a["peca"] == p["id"]]
    if not acoes:
        return None
    k = next((j for j in range(len(acoes) - 1, -1, -1) if acoes[j][1].get("de", 0) <= t), 0)
    i, a = acoes[k]
    c = conducao_da_acao(pl, a)
    if c is None:
        return None
    pose = _no_rumo_da_acao(c.pose(t - a.get("de", 0.0)), a)
    sinal = lambda x: -1.0 if x.get("re") else 1.0  # de ré, as rodas giram para trás
    antes = 0.0
    for _, x in acoes[:k]:
        cx = conducao_da_acao(pl, x)
        if cx is not None:
            antes += sinal(x) * cx.comprimento
    return pose, antes + sinal(a) * pose["distancia"]


def _no_rumo_da_acao(pose, a):
    """De ré: a mesma curva com o carro virado ao contrário (igual a `conducao::no_rumo_da_acao`)."""
    if a.get("re"):
        pose = dict(pose, giro=pose["giro"] + 180.0, curva=-pose["curva"], arfagem=-pose["arfagem"], rolagem=-pose["rolagem"])
    return pose


def sinais_do_carro(pl, p, t):
    """Igual a `conducao::sinais`: (luz de freio, luz de ré), de 0 a 1."""
    a = _acao_valendo(pl, p, t)
    c = conducao_da_acao(pl, a) if a is not None and eh_veiculo(p.get("modelo", ""), p.get("nome", "")) else None
    if c is None:
        return 0.0, 0.0
    l = t - a.get("de", 0.0)
    acel = (c.vel(l + 0.05) - c.vel(l - 0.05)) / 0.1
    freio = 1.0 if c.vel(l) < 0.05 else max(0.0, min(1.0, -acel - 0.5))
    re = any(x["peca"] == p["id"] and x.get("re") and len(x.get("trilha") or []) >= 2 and x.get("de", 0.0) - 0.5 <= t
             <= (x["ate"] if x.get("ate") is not None else pl["segundos"]) for x in pl.get("acoes", []))
    return freio, float(re)


def _tirar_vento_do_material(m):
    """Desfaz o vento posto por `_vento_no_material`."""
    N = m.node_tree.nodes
    for n in [n for n in N if n.name.startswith("Criador_Vento")]:
        N.remove(n)
    if "criador_desloc_antes" in m:
        try:
            m.displacement_method = m["criador_desloc_antes"]
        except Exception:
            pass
        del m["criador_desloc_antes"]
    if m.node_tree.animation_data:
        for d in list(m.node_tree.animation_data.drivers):
            if "Criador_Vento" in d.data_path:
                m.node_tree.animation_data.drivers.remove(d)


def _vento_no_material(m, vento, rumo, fps):
    """O vento das plantas do Criador (`dobrar` em vento.wesl) em nós: o tronco enverga a partir do pé, os galhos
    balançam e as pontas tremem. O pé, a altura e a flexibilidade de cada planta vêm da peça (`criador_pe` e
    `criador_planta`), então o material serve a todas as cópias e cada uma tem o seu tempo."""
    _tirar_vento_do_material(m)
    N, L = m.node_tree.nodes, m.node_tree.links
    saida = next((n for n in N if n.type == "OUTPUT_MATERIAL" and n.is_active_output), None) or next((n for n in N if n.type == "OUTPUT_MATERIAL"), None)
    if saida is None or saida.inputs["Displacement"].is_linked:
        return False
    cont = [0]

    def no(tipo, **kw):
        n = N.new(tipo)
        cont[0] += 1
        n.name = "Criador_Vento_%d" % cont[0]
        n.label = "vento"
        n.location = (-2600 + 150 * (cont[0] % 14), -900 - 60 * (cont[0] // 14))
        for k, v in kw.items():
            setattr(n, k, v)
        return n

    def ligar(x, entrada):
        if isinstance(x, (int, float)):
            entrada.default_value = float(x)
        else:
            L.new(x, entrada)

    def conta(op, *xs):
        n = no("ShaderNodeMath", operation=op)
        for x, e in zip(xs, n.inputs):
            ligar(x, e)
        return n.outputs[0]

    def soma(*xs):
        r = xs[0]
        for x in xs[1:]:
            r = conta("ADD", r, x)
        return r

    def vezes(*xs):
        r = xs[0]
        for x in xs[1:]:
            r = conta("MULTIPLY", r, x)
        return r

    menos = lambda a, b: conta("SUBTRACT", a, b)
    seno = lambda a: conta("SINE", a)
    menor = lambda a, b: conta("MINIMUM", a, b)

    def eixos(saida_vetor):
        s = no("ShaderNodeSeparateXYZ")
        L.new(saida_vetor, s.inputs[0])
        return s.outputs["X"], s.outputs["Y"], s.outputs["Z"]

    px, py, pz = eixos(no("ShaderNodeNewGeometry").outputs["Position"])
    ex, ey, ez = eixos(no("ShaderNodeAttribute", attribute_type="INSTANCER", attribute_name="criador_pe").outputs["Vector"])
    h, flex, _ = eixos(no("ShaderNodeAttribute", attribute_type="INSTANCER", attribute_name="criador_planta").outputs["Vector"])
    tempo = no("ShaderNodeValue")
    tempo.name = "Criador_Vento_Tempo"
    dr = tempo.outputs[0].driver_add("default_value").driver
    dr.type = "SCRIPTED"
    dr.use_self = False
    dr.expression = "(frame-1)/%.6f" % fps
    T = tempo.outputs[0]
    rx, ry = float(rumo[0]), float(rumo[1])
    h = conta("MAXIMUM", h, 0.1)
    dx, dy, dz = menos(px, ex), menos(py, ey), menos(pz, ez)
    y = conta("MAXIMUM", dz, 0.0)
    k = menor(conta("DIVIDE", y, h), 1.0)
    r = conta("SQRT", soma(vezes(dx, dx), vezes(dy, dy)))
    f = vezes(flex, float(vento))
    fase = soma(vezes(ex, 1.93), vezes(ey, 2.71))
    frente = menos(vezes(T, 0.95), vezes(soma(vezes(ex, rx), vezes(ey, ry)), 0.11))
    g = soma(0.5, vezes(0.5, seno(soma(frente, vezes(0.9, seno(soma(vezes(frente, 0.47), 1.3)))))))
    wt = vezes(T, 6.2832, menor(conta("DIVIDE", 1.15, conta("SQRT", h)), 1.5))
    angulo = menor(vezes(f, soma(0.08, vezes(0.22, g), vezes(soma(0.08, vezes(0.13, g)), seno(soma(wt, fase))),
                                 vezes(0.03, seno(soma(vezes(1.9, wt), vezes(1.7, fase)))))), 1.1)
    a = vezes(angulo, k)
    a2 = vezes(a, a)
    u = soma(vezes(dx, rx), vezes(dy, ry))
    s, c = seno(a), conta("COSINE", a)
    anda_u = soma(vezes(y, a, 0.5, menos(1.0, conta("DIVIDE", a2, 12.0))), vezes(u, menos(c, 1.0)))
    encolhe = vezes(y, conta("DIVIDE", a2, 6.0), menos(1.0, conta("DIVIDE", a2, 20.0)))
    anda_z = menos(vezes(encolhe, -1.0), vezes(u, s))
    de_lado = vezes(f, 0.0225, seno(soma(vezes(0.83, wt), vezes(2.3, fase))), y, k)
    lado = soma(conta("DIVIDE", soma(vezes(2.0, dx), vezes(1.4, dy)), vezes(0.35, h)), vezes(1.5, k), fase)
    galho = vezes(f, soma(0.35, vezes(0.65, g)), 0.1, menor(r, vezes(0.5, h)), k)
    sobe = vezes(galho, seno(soma(vezes(2.4, wt), lado)))
    varre = vezes(galho, soma(0.5, vezes(0.5, seno(soma(vezes(2.7, wt), lado, 1.0)))))
    ponta = vezes(f, soma(0.3, vezes(0.7, g)), 0.012, menor(r, 1.5), k)
    treme = vezes(ponta, seno(soma(vezes(T, 19.0), vezes(dx, 5.1), vezes(dy, 4.3), vezes(dz, 3.7))))
    ao_longo = soma(anda_u, varre)
    # no Criador o lado é (-rumo_z, rumo_x) com z = -y: aqui vira (ry, -rx)
    cruzado = soma(de_lado, treme)
    junta = no("ShaderNodeCombineXYZ")
    L.new(soma(vezes(ao_longo, rx), vezes(cruzado, ry)), junta.inputs["X"])
    L.new(menos(vezes(ao_longo, ry), vezes(cruzado, rx)), junta.inputs["Y"])
    L.new(soma(anda_z, sobe, vezes(treme, 0.6)), junta.inputs["Z"])
    vd = no("ShaderNodeVectorDisplacement")
    vd.space = "WORLD"
    vd.inputs["Midlevel"].default_value = 0.0
    vd.inputs["Scale"].default_value = 1.0
    L.new(junta.outputs[0], vd.inputs["Vector"])
    L.new(vd.outputs[0], saida.inputs["Displacement"])
    if "criador_desloc_antes" not in m:
        m["criador_desloc_antes"] = m.displacement_method
    m.displacement_method = "DISPLACEMENT"
    return True


def _malhas_da_peca(o):
    if o.instance_type == "COLLECTION" and o.instance_collection is not None:
        return [x for x in o.instance_collection.all_objects if x.type == "MESH"]
    return [x for x in [o] + list(o.children_recursive) if x.type == "MESH"]


def montar_vento(sc, pecas, c, fps):
    """Árvores, palmeiras e mato no vento: o material de cada planta entorta os pontos dela (o pé preso no chão),
    a mesma conta do Criador (`vento.wesl`, do Crucible). Sem vento, desfaz."""
    vento = float((c or {}).get("vento", 0.0))
    rumo = rumo_do_vento(c)
    # tira o vento de antes: os drivers que giravam a peça inteira (versão antiga) e os nós dos materiais
    for o in sc.objects:
        if o.get("criador_vento"):
            for i in (0, 1):
                try:
                    o.driver_remove("rotation_euler", i)
                except Exception:
                    pass
            if o.get("criador_vento_base") is not None:
                o.rotation_euler = tuple(o["criador_vento_base"])
            del o["criador_vento"]
    for m in bpy.data.materials:
        if m.node_tree is not None and m.get("criador_vento"):
            _tirar_vento_do_material(m)
            del m["criador_vento"]
    if vento <= 0:
        return 0
    por_id = {o.get("criador_id"): o for o in sc.objects if o.get("criador_id")}
    feitos = set()
    n = 0
    for p in pecas:
        o = por_id.get(p["id"])
        if o is None:
            continue
        v = p.get("vento")
        flex = float(v) if isinstance(v, (int, float)) and not isinstance(v, bool) else flexibilidade(p.get("modelo", ""), p.get("nome", ""))
        if flex is None:
            continue
        if v is False:
            flex = 0.0  # esta fica parada, mesmo que outras cópias do modelo balancem
        malhas = _malhas_da_peca(o)
        if not malhas:
            continue
        # no espaço do modelo: a coleção da peça repetida, ou a própria peça quando ela é objeto de verdade
        repetida = o.instance_type == "COLLECTION" and o.instance_collection is not None
        mp = matriz_da_peca(p)
        no_modelo = (lambda x: x.matrix_world) if repetida else (lambda x: mp.inverted() @ x.matrix_world)
        zs = [(no_modelo(x) @ Vector(b)).z for x in malhas for b in x.bound_box]
        altura = (max(zs) - min(0.0, min(zs))) * mp.to_scale().z
        # quem carrega os dados é a peça; objeto que não é cópia lê os dele mesmo
        for x in ([o] if repetida else malhas):
            x["criador_pe"] = [float(e) for e in mp.translation]
            x["criador_planta"] = [float(altura), float(flex), 0.0]
        for x in malhas:
            for m in x.data.materials:
                if m is None or m.node_tree is None or m.name in feitos:
                    continue
                feitos.add(m.name)
                if _vento_no_material(m, vento, rumo, fps):
                    m["criador_vento"] = True
                    n += 1
    return n


def nevar_materiais(quanto):
    """Neve no alto das coisas: o lado de cima de cada superfície (normal para cima) vai ficando branco."""
    n = 0
    for m in bpy.data.materials:
        if m.name.startswith("Criador_") or m.node_tree is None:
            continue
        N, L = m.node_tree.nodes, m.node_tree.links
        bsdf = next((x for x in N if x.type == "BSDF_PRINCIPLED"), None)
        if bsdf is None:
            continue
        q = N.get("Criador_Neve_Quanto")
        if q is None:
            if quanto <= 0:
                continue
            entrada = bsdf.inputs["Base Color"]
            mix = N.new("ShaderNodeMix")
            mix.data_type = "RGBA"
            mix.name = "Criador_Neve_Mix"
            ent = {s.identifier: s for s in mix.inputs}
            if entrada.is_linked:
                L.new(entrada.links[0].from_socket, ent["A_Color"])
            else:
                ent["A_Color"].default_value = entrada.default_value
            ent["B_Color"].default_value = (0.93, 0.95, 0.99, 1)
            geo = N.new("ShaderNodeNewGeometry")
            sep = N.new("ShaderNodeSeparateXYZ")
            L.new(geo.outputs["Normal"], sep.inputs[0])
            faixa = N.new("ShaderNodeMapRange")
            faixa.inputs["From Min"].default_value = 0.45
            faixa.inputs["From Max"].default_value = 0.8
            L.new(sep.outputs["Z"], faixa.inputs["Value"])
            q = N.new("ShaderNodeValue")
            q.name = "Criador_Neve_Quanto"
            vezes = N.new("ShaderNodeMath")
            vezes.operation = "MULTIPLY"
            L.new(faixa.outputs["Result"], vezes.inputs[0])
            L.new(q.outputs[0], vezes.inputs[1])
            L.new(vezes.outputs[0], ent["Factor_Float"])
            L.new(next(s for s in mix.outputs if s.identifier == "Result_Color"), entrada)
        q.outputs[0].default_value = quanto
        n += 1
    return n


def _queda_no_vento(c, queda, sopro_max):
    """Direção da queda (chuva ou neve) com o vento, como `queda_no_vento` do Criador: (rotação, direção, velocidade)."""
    rumo = rumo_do_vento(c)
    sopro = sopro_max * float((c or {}).get("vento", 0.0))
    v = Vector((rumo[0] * sopro, rumo[1] * sopro, -queda))
    d = v.normalized()
    return Vector((0, 0, -1)).rotation_difference(d), d, max(v.length, 0.01)


def _caixa_caindo(o, rot, d, vel, altura, fps, meio):
    """A caixa (chuva ou neve) cai na direção d e recomeça a cada 'altura' (duas cópias empilhadas escondem o salto)."""
    o.rotation_mode = "QUATERNION"
    o.rotation_quaternion = rot
    ini = meio - rot @ Vector((0, 0, altura * 0.55))
    quadros = altura / vel * fps
    o.location = ini
    o.keyframe_insert("location", frame=0)
    o.location = ini + d * altura
    o.keyframe_insert("location", frame=quadros)
    try:
        for fc in _curvas_de(o):
            if fc.data_path == "location":
                for k in fc.keyframe_points:
                    k.interpolation = "LINEAR"
                fc.modifiers.new("CYCLES")
    except Exception:
        pass


def _area_das_cameras(sc):
    """Onde ficam as câmeras (e o caminho delas), para a chuva e a neve cobrirem tudo o que aparece."""
    cams = []
    for o in sc.objects:
        if o.type != "CAMERA":
            continue
        cams.append(o.matrix_world.translation.copy())
        if o.parent is None:
            eixos = {}
            for fc in _curvas_de(o):
                if fc.data_path == "location":
                    eixos[fc.array_index] = [k.co[1] for k in fc.keyframe_points]
            if len(eixos) == 3 and len(set(len(v) for v in eixos.values())) == 1:
                cams += [Vector((x, y, z)) for x, y, z in zip(eixos[0], eixos[1], eixos[2])]
    if not cams:
        ps = [o.matrix_world.translation for o in sc.objects if o.get("criador_id")] or [Vector((0, 0, 0))]
        cams = [sum(ps, Vector((0, 0, 0))) / len(ps)]
    lo = Vector((min(c.x for c in cams), min(c.y for c in cams), min(c.z for c in cams)))
    hi = Vector((max(c.x for c in cams), max(c.y for c in cams), max(c.z for c in cams)))
    return lo, hi


def _material_neve():
    m = bpy.data.materials.get("Criador_Neve")
    if m is None:
        m = bpy.data.materials.new("Criador_Neve")
        m.use_nodes = True
        bsdf = next((n for n in m.node_tree.nodes if n.type == "BSDF_PRINCIPLED"), None)
        if bsdf is not None:
            bsdf.inputs["Base Color"].default_value = (0.96, 0.97, 1.0, 1)
            bsdf.inputs["Alpha"].default_value = 0.9
            for nome, valor in (("Emission Color", (0.96, 0.97, 1.0, 1)), ("Emission Strength", 0.35), ("Roughness", 0.9)):
                if nome in bsdf.inputs:
                    bsdf.inputs[nome].default_value = valor
        for attr, valor in (("blend_method", "BLEND"), ("surface_render_method", "BLENDED")):
            try:
                setattr(m, attr, valor)
            except Exception:
                pass
    return m


def montar_neve(sc, c, fps):
    """Flocos de neve caindo devagar (e de lado com o vento), na área das câmeras. Sorteio igual ao do Criador."""
    col = _limpar_colecao("Criador_Neve")
    forca = float((c or {}).get("neve", 0.0))
    if forca <= 0:
        return 0
    if col is None:
        col = colecao("Criador_Neve", sc.collection)
    lo, hi = _area_das_cameras(sc)
    lado_x = min(hi.x - lo.x + NEVE_LADO, 160.0)
    lado_y = min(hi.y - lo.y + NEVE_LADO, 160.0)
    n = min(int(min(forca, 1.0) * NEVE_FLOCOS * (lado_x * lado_y) / (NEVE_LADO * NEVE_LADO)), 30000)
    verts, faces = [], []
    for i in range(n):
        x = (sorte("x%d:neve" % i) - 0.5) * lado_x
        y = (sorte("y%d:neve" % i) - 0.5) * lado_y
        z = sorte("z%d:neve" % i) * NEVE_ALTURA
        s = 0.025 + 0.035 * sorte("t%d:neve" % i)
        for copia in (0, 1):
            zb = z + copia * NEVE_ALTURA
            for ax in ((1, 0), (0, 1)):
                k = len(verts)
                verts += [(x - ax[0] * s, y - ax[1] * s, zb - s), (x + ax[0] * s, y + ax[1] * s, zb - s),
                          (x + ax[0] * s, y + ax[1] * s, zb + s), (x - ax[0] * s, y - ax[1] * s, zb + s)]
                faces.append((k, k + 1, k + 2, k + 3))
    me = bpy.data.meshes.new("Criador_Neve")
    me.from_pydata(verts, [], faces)
    me.materials.append(_material_neve())
    o = bpy.data.objects.new("Criador_Neve", me)
    col.objects.link(o)
    o.visible_shadow = False
    rot, d, vel = _queda_no_vento(c, NEVE_VELOCIDADE, 3.2)
    centro = (lo + hi) / 2
    _caixa_caindo(o, rot, d, vel, NEVE_ALTURA, fps, Vector((centro.x, centro.y, max(lo.z, -2.0 + NEVE_ALTURA * 0.55))))
    return n

CHUVA_LADO, CHUVA_ALTURA, CHUVA_VELOCIDADE, CHUVA_RISCOS = 44.0, 18.0, 11.0, 2600.0


def clima_da_cena(cj):
    """O clima guardado em mundo.clima (pronto + ajustes), ou None se a cena não mexe no clima."""
    g = (cj.get("mundo") or {}).get("clima")
    if not isinstance(g, dict):
        return None
    base = CLIMAS.get(g.get("nome", "dia"), CLIMAS["dia"])
    c = dict(zip(CAMPOS_CLIMA, base))
    c["ceu"] = c["ceu"] or "#a9c4dc"
    for k in CAMPOS_CLIMA:
        if k in g:
            c[k] = g[k]
    c["nome"] = g.get("nome", "dia")
    return c


def _limpar_colecao(nome):
    col = bpy.data.collections.get(nome)
    if col is not None:
        for o in list(col.objects):
            bpy.data.objects.remove(o, do_unlink=True)
    return col


def _material_chuva():
    m = bpy.data.materials.get("Criador_Chuva")
    if m is None:
        m = bpy.data.materials.new("Criador_Chuva")
        m.use_nodes = True
        bsdf = next((n for n in m.node_tree.nodes if n.type == "BSDF_PRINCIPLED"), None)
        if bsdf is not None:
            bsdf.inputs["Base Color"].default_value = (0.82, 0.88, 0.96, 1)
            bsdf.inputs["Alpha"].default_value = 0.34
            for nome, valor in (("Emission Color", (0.82, 0.88, 0.96, 1)), ("Emission Strength", 0.25), ("Roughness", 0.3)):
                if nome in bsdf.inputs:
                    bsdf.inputs[nome].default_value = valor
        for attr, valor in (("blend_method", "BLEND"), ("surface_render_method", "BLENDED")):
            try:
                setattr(m, attr, valor)
            except Exception:
                pass
    return m


def _lugares_das_cameras(sc):
    """Todos os lugares por onde as câmeras passam (as chaves de posição). Sem câmera, o meio das peças."""
    cams = []
    for o in sc.objects:
        if o.type != "CAMERA":
            continue
        cams.append(o.matrix_world.translation.copy())
        if o.parent is None:
            eixos = {}
            for fc in _curvas_de(o):
                if fc.data_path == "location":
                    eixos[fc.array_index] = [k.co[1] for k in fc.keyframe_points]
            if len(eixos) == 3 and len(set(len(v) for v in eixos.values())) == 1:
                cams += [Vector((x, y, z)) for x, y, z in zip(eixos[0], eixos[1], eixos[2])]
    if not cams:
        ps = [o.matrix_world.translation for o in sc.objects if o.get("criador_id")] or [Vector((0, 0, 0))]
        cams = [sum(ps, Vector((0, 0, 0))) / len(ps)]
    return cams


# ------------------------------------------------------------ tempestade: respingos, poças e folhas (igual a tempestade.rs)

RESPINGO_LADO, RESPINGO_DURA, POCA_LADO, FOLHA_LADO, FOLHA_ALTURA, FOLHAS = 0.44, 0.42, 4.5, 24.0, 7.0, 320.0
FOLHA_CORES = ((0.28, 0.42, 0.18), (0.45, 0.47, 0.20), (0.72, 0.55, 0.20), (0.46, 0.29, 0.15))


class _Contas:
    """Ajudante para montar contas em nós de material."""

    def __init__(self, m):
        self.N, self.L = m.node_tree.nodes, m.node_tree.links
        self.k = 0

    def no(self, tipo, **kw):
        n = self.N.new(tipo)
        self.k += 1
        n.location = (-2400 + 160 * (self.k % 12), -700 - 70 * (self.k // 12))
        for k, v in kw.items():
            setattr(n, k, v)
        return n

    def conta(self, op, *xs):
        n = self.no("ShaderNodeMath", operation=op)
        for x, e in zip(xs, n.inputs):
            if isinstance(x, (int, float)):
                e.default_value = float(x)
            else:
                self.L.new(x, e)
        return n.outputs[0]

    def soma(self, *xs):
        r = xs[0]
        for x in xs[1:]:
            r = self.conta("ADD", r, x)
        return r

    def vezes(self, *xs):
        r = xs[0]
        for x in xs[1:]:
            r = self.conta("MULTIPLY", r, x)
        return r

    def seno(self, x):
        return self.conta("SINE", x)

    def entre(self, x, a, b):
        return self.conta("MINIMUM", self.conta("MAXIMUM", x, a), b)

    def atributo(self, nome):
        """Os três números de um atributo da malha."""
        s = self.no("ShaderNodeSeparateXYZ")
        self.L.new(self.no("ShaderNodeAttribute", attribute_name=nome).outputs["Vector"], s.inputs[0])
        return s.outputs["X"], s.outputs["Y"], s.outputs["Z"]

    def tempo(self, fps):
        n = self.no("ShaderNodeValue")
        d = n.outputs[0].driver_add("default_value").driver
        d.type, d.use_self, d.expression = "SCRIPTED", False, "(frame-1)/%.6f" % fps
        return n.outputs[0]

    def deslocar(self, saida, x, y, z):
        j = self.no("ShaderNodeCombineXYZ")
        for v, e in zip((x, y, z), j.inputs):
            self.L.new(v, e)
        vd = self.no("ShaderNodeVectorDisplacement", space="WORLD")
        vd.inputs["Midlevel"].default_value, vd.inputs["Scale"].default_value = 0.0, 1.0
        self.L.new(j.outputs[0], vd.inputs["Vector"])
        self.L.new(vd.outputs[0], saida.inputs["Displacement"])


def _material_novo(nome, transparente):
    """Material começado do zero (a conta depende do clima e do fps): (material, BSDF, saída)."""
    velho = bpy.data.materials.get(nome)
    if velho is not None:
        bpy.data.materials.remove(velho)
    m = bpy.data.materials.new(nome)
    m.use_nodes = True
    if transparente:
        m.surface_render_method = "BLENDED"
        m.use_backface_culling = False
    return m, next(n for n in m.node_tree.nodes if n.type == "BSDF_PRINCIPLED"), next(n for n in m.node_tree.nodes if n.type == "OUTPUT_MATERIAL")


def _malha_com_dados(nome, verts, faces, mat, col, **dados):
    """Objeto com uma malha e atributos de três números por ponto."""
    me = bpy.data.meshes.new(nome)
    me.from_pydata(verts, [], faces)
    for k, vs in dados.items():
        at = me.attributes.new(k, "FLOAT_VECTOR", "POINT")
        at.data.foreach_set("vector", [x for v in vs for x in v])
    me.materials.append(mat)
    o = bpy.data.objects.new(nome, me)
    o.visible_shadow = False
    col.objects.link(o)
    return o


AGUA_RITMO, AGUA_DURA, AGUA_RISCO = 40.0, 0.9, 0.011


def agua_das_rodas(nome, a, c, z_da_peca, n, molhado, na_poca):
    """Igual a `tempestade::agua_das_rodas`: a água que as quatro rodas jogam no instante n/40 s da ação. Lista de
    (nasce, vida, lugar, velocidade, peso, tamanho, cresce, alfa)."""
    nasce = n / AGUA_RITMO
    v = c.vel(nasce)
    if v < 1.5:
        return []
    s = v * nasce if n < 0 else c.distancia(nasce)
    (mx, my), rumo = c.no_caminho(s)
    fx, fy, ex, ey = math.sin(rumo), -math.cos(rumo), math.cos(rumo), math.sin(rumo)
    ch = a.get("chao") or {}
    medido = not a.get("alturas") and apoio_do_carro(ch, 0.0) is not None
    me, mb = (ch["meio_eixo"], ch["meia_bitola"]) if medido else (1.3, 0.75)
    forca = max(0.35, min(1.4, v / 9.0))
    gotas = []
    for w, (i, j) in enumerate(((1, 1), (1, -1), (-1, 1), (-1, -1))):
        x, y = mx + fx * i * me + ex * j * mb, my + fy * i * me + ey * j * mb
        z = chao_da_roda(ch["esq"] if j > 0 else ch["dir"], s + i * me) if medido else z_da_peca
        poca = na_poca(x, y)
        for q in range(30 if poca else 2 if molhado > 0.4 and v > 4.0 else 0):
            r = lambda k: sorte("%s%s:%d:%d:%d:agua" % (k, nome, n, w, q))
            if poca and q < 26:
                sobe = (1.0 + 3.4 * r("z")) * forca
                g = (v * (0.05 + 0.35 * r("t")), (0.8 + 3.4 * r("l")) * forca, sobe, 9.8, 0.004 + 0.011 * r("r"), 0.0, 0.8, 2.0 * sobe / 9.8, 0.0)
            elif poca:
                g = (v * (0.05 + 0.25 * r("t")), (0.6 + 1.2 * r("l")) * forca, (0.5 + 0.9 * r("z")) * forca, 2.2, 0.12 + 0.10 * r("r"), 0.45, 0.22, 0.75, 0.0)
            elif q == 0:
                g = (v * (0.3 + 0.25 * r("t")), -0.1 + 0.5 * r("l"), 0.35 + 0.6 * r("z"), 1.0, 0.07 + 0.06 * r("r"), 0.45,
                     0.11 * min((v - 4.0) / 6.0, 1.0) * molhado, 0.6, 0.25)
            else:
                sobe = 0.6 + 1.5 * r("z")
                g = (v * (0.4 + 0.3 * r("t")), -0.2 + 0.7 * r("l"), sobe, 9.8, 0.003 + 0.004 * r("r"), 0.0, 0.5 * molhado, 2.0 * sobe / 9.8, 0.25)
            vf, vl, vz, peso, tam, cresce, alfa, vida, atras = g
            gotas.append((nasce, min(vida, AGUA_DURA), (x - fx * atras, y - fy * atras, z + 0.02), (fx * vf + ex * j * vl, fy * vf + ey * j * vl, vz), peso, tam, cresce, alfa))
    return gotas


def _montar_agua_das_rodas(cj, molhado, pocas, col, fps):
    """Toda a água jogada pelas rodas no vídeo: um quadradinho por gota, parado onde ela nasce; o material leva cada um no
    tempo dele. Ele já nasce virado para onde a câmera do plano vai estar no meio da vida dele (o material não sabe virar)."""
    def na_poca(x, y):
        for px, py, borda in pocas:
            qx, qy = x - px, y - py
            if abs(qx) > 2.5 or abs(qy) > 2.5:
                continue
            dentro = False
            for (ax, ay), (bx, by) in zip(borda, borda[1:] + borda[:1]):
                if (ay > qy) != (by > qy) and qx < (bx - ax) * (qy - ay) / (by - ay) + ax:
                    dentro = not dentro
            if dentro:
                return True
        return False

    pecas = {p["id"]: p for p in (cj.get("mundo") or {}).get("pecas") or []}
    vs, fs, canto, tempo, vel, jeito, corte, vira, olha = [], [], [], [], [], [], [], [], []
    quadro = 0
    for pl in cj.get("planos") or []:
        inicio = quadro / fps
        quadro += max(1, int(round(pl["segundos"] * fps)))
        cam = bpy.data.objects.get("Cam_Plano_" + pl["id"])
        curvas = {fc.array_index: fc for fc in _curvas_de(cam) if fc.data_path == "rotation_euler"} if cam is not None else {}
        lados = {}

        def lado_da_camera(f):
            if f not in lados:
                e = cam.rotation_euler if cam is not None else Euler((math.pi / 2, 0, 0))
                g = Euler([curvas[i].evaluate(f) if i in curvas else e[i] for i in range(3)]).to_matrix()
                lados[f] = (g @ Vector((1, 0, 0)), g @ Vector((0, 1, 0)))
            return lados[f]

        for k, a in enumerate(pl.get("acoes", [])):
            p = pecas.get(a["peca"])
            if p is None or not eh_veiculo(p.get("modelo", ""), p.get("nome", "")):
                continue
            c = conducao_da_acao(pl, a)
            if c is None:
                continue
            de = a.get("de", 0.0)
            primeiro = -int(AGUA_DURA * AGUA_RITMO) if de <= 1e-3 else 0
            for n in range(primeiro, int(math.floor(min(c.duracao, pl["segundos"] - de) * AGUA_RITMO)) + 1):
                for nasce, vida, lugar, v, peso, tam, cresce, alfa in agua_das_rodas("%s:%s:%d" % (p["id"], pl["id"], k), a, c, p["pos"][2], n, molhado, na_poca):
                    # só aparece dentro do plano em que a roda passou
                    t0 = inicio + de + nasce
                    if t0 + vida <= inicio:
                        continue
                    i = len(vs)
                    direita, cima = lado_da_camera(int(round((t0 + vida / 2) * fps)) + 1)
                    for q in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
                        vira.append(tuple(direita * q[0] + cima * q[1]))
                        olha.append(tuple(cima.cross(direita)))
                        corte.append((quadro / fps, 0.0, 0.0))
                        vs.append(lugar)
                        canto.append((q[0], q[1], alfa))
                        tempo.append((t0, vida, inicio))
                        vel.append(v)
                        jeito.append((peso, tam, cresce))
                    fs.append((i, i + 1, i + 2, i + 3))
    if not fs:
        return 0
    m, bsdf, saida = _material_novo("Criador_Agua_das_Rodas", True)
    K = _Contas(m)
    T = K.tempo(fps)
    u, v, alfa = K.atributo("canto")
    nasce, vida, abre = K.atributo("tempo")
    fecha = K.atributo("corte")[0]
    vx, vy, vz = K.atributo("vel")
    peso, tam, cresce = K.atributo("jeito")
    idade = K.conta("SUBTRACT", T, nasce)
    vivo = K.vezes(K.conta("GREATER_THAN", idade, -0.0005), K.conta("LESS_THAN", idade, vida), K.conta("GREATER_THAN", T, K.conta("SUBTRACT", abre, 0.0005)),
                   K.conta("LESS_THAN", T, K.conta("SUBTRACT", fecha, 0.0005)))
    raio = K.vezes(K.soma(tam, K.vezes(cresce, idade)), vivo)
    rx, ry, rz = K.atributo("vira")
    nevoa = K.conta("GREATER_THAN", cresce, 0.0)
    gota = K.conta("SUBTRACT", 1.0, nevoa)
    # a névoa é um tufo virado para a câmera; a gota, um risco na direção em que voa
    agora = K.no("ShaderNodeCombineXYZ")
    for x, e in zip((vx, vy, K.conta("SUBTRACT", vz, K.vezes(peso, idade))), agora.inputs):
        K.L.new(x, e)

    def vetor(op, *xs):
        n = K.no("ShaderNodeVectorMath", operation=op)
        for x, e in zip(xs, n.inputs):
            K.L.new(x, e)
        return n

    def partes(x):
        s = K.no("ShaderNodeSeparateXYZ")
        K.L.new(x, s.inputs[0])
        return s.outputs["X"], s.outputs["Y"], s.outputs["Z"]

    ao_longo = partes(vetor("NORMALIZE", agora.outputs[0]).outputs["Vector"])
    de_lado = partes(vetor("NORMALIZE", vetor("CROSS_PRODUCT", agora.outputs[0], K.no("ShaderNodeAttribute", attribute_name="olha").outputs["Vector"]).outputs["Vector"]).outputs["Vector"])
    comprido = K.vezes(u, gota, vivo, K.soma(raio, K.vezes(vetor("LENGTH", agora.outputs[0]).outputs["Value"], AGUA_RISCO)))
    largo = K.vezes(v, gota, raio)
    anda = K.vezes(idade, vivo)
    voo = (K.vezes(vx, anda), K.vezes(vy, anda), K.soma(K.vezes(vz, anda), K.vezes(-0.5, peso, anda, anda)))
    K.deslocar(saida, *[K.soma(o, K.vezes(n, raio, nevoa), K.vezes(a, comprido), K.vezes(b, largo)) for o, n, a, b in zip(voo, (rx, ry, rz), ao_longo, de_lado)])
    un = K.conta("DIVIDE", idade, vida)
    resto = K.conta("SUBTRACT", 1.0, un)
    some = K.soma(K.vezes(nevoa, K.conta("MINIMUM", K.conta("DIVIDE", un, 0.15), 1.0), resto),
                  K.vezes(gota, K.conta("SUBTRACT", 1.0, K.vezes(un, un))))
    borda = K.conta("MAXIMUM", K.conta("SUBTRACT", 1.0, K.soma(K.vezes(u, u), K.vezes(v, v))), 0.0)
    redondo = K.entre(K.vezes(1.3, borda, borda), 0.0, 1.0)
    perto = K.entre(K.conta("DIVIDE", K.conta("SUBTRACT", K.no("ShaderNodeCameraData").outputs["View Distance"], 0.5), 0.7), 0.0, 1.0)
    K.L.new(K.entre(K.vezes(alfa, some, redondo, vivo, perto), 0.0, 1.0), bsdf.inputs["Alpha"])
    bsdf.inputs["Base Color"].default_value = (0.42, 0.55, 0.75, 1)
    bsdf.inputs["Roughness"].default_value = 0.5
    # a luz bate como numa superfície virada para cima (o quadradinho nasce sem tamanho e não tem lado)
    cima = K.no("ShaderNodeCombineXYZ")
    cima.inputs[2].default_value = 1.0
    K.L.new(cima.outputs[0], bsdf.inputs["Normal"])
    m.displacement_method = "DISPLACEMENT"
    _malha_com_dados("Criador_Agua_das_Rodas", vs, fs, m, col, canto=canto, tempo=tempo, corte=corte, vel=vel, jeito=jeito, vira=vira, olha=olha)
    return len(fs)


def _chao_de_chuva(sc, cj):
    """Duas superfícies para jogar raios de cima: (onde a chuva bate, o que é chão), como em `tempestade.rs`. A chuva bate em
    tudo menos planta, gente e carro andando; chão é terreno ou peça baixa e larga (rua, calçada)."""
    from mathutils.bvhtree import BVHTree
    andam = {a["peca"] for pl in cj.get("planos") or [] for a in pl.get("acoes", []) if len(a.get("trilha") or []) >= 2}
    por_id = {o.get("criador_id"): o for o in sc.objects if o.get("criador_id")}
    tudo, chao = ([], []), ([], [])
    for p in (cj.get("mundo") or {}).get("pecas") or []:
        o = por_id.get(p["id"])
        if o is None or p.get("ficha") or p["id"] in andam or p.get("oculta") or flexibilidade(p.get("modelo", ""), p.get("nome", "")) is not None:
            continue
        repetida = o.instance_type == "COLLECTION" and o.instance_collection is not None
        if not repetida and (armadura_de(o) is not None):
            continue
        base = matriz_da_peca(p)
        vs, fs = [], []
        for x in _malhas_da_peca(o):
            m = base @ x.matrix_world if repetida else x.matrix_world
            k = len(vs)
            vs += [m @ v.co for v in x.data.vertices]
            fs += [[k + i for i in f.vertices] for f in x.data.polygons]
        if not fs:
            continue
        lado = [max(v[i] for v in vs) - min(v[i] for v in vs) for i in range(3)]
        e_chao = p.get("colecao") == "Terreno" or "terrain" in p.get("modelo", "") or "terreno" in p.get("modelo", "") or "terreno" in p or (lado[2] < 0.35 and min(lado[0], lado[1]) > 2.5)
        for alvo in [tudo] + ([chao] if e_chao else []):
            k = len(alvo[0])
            alvo[0].extend(vs)
            alvo[1].extend([[k + i for i in f] for f in fs])
    fazer = lambda a: BVHTree.FromPolygons(a[0], a[1]) if a[1] else None
    tudo, chao = fazer(tudo), fazer(chao)

    def cai(bvh, x, y):
        if bvh is None:
            return None
        h = bvh.ray_cast(Vector((x, y, 500.0)), Vector((0, 0, -1)))
        return None if h[0] is None else (h[0], h[1] if h[1].z >= 0 else -h[1])

    return (lambda x, y: cai(tudo, x, y)), (lambda x, y: cai(chao, x, y))


def _celulas_perto(cams, lado, raio, maximo):
    """Células do chão a até `raio` metros de algum lugar da câmera (as mais perto primeiro)."""
    n = int(math.ceil(raio / lado))
    vistas = {}
    for c in {(int(math.floor(c.x / lado)), int(math.floor(c.y / lado))) for c in cams}:
        for i in range(-n, n + 1):
            for j in range(-n, n + 1):
                d = i * i + j * j
                if d <= n * n:
                    k = (c[0] + i, c[1] + j)
                    if d < vistas.get(k, 1e9):
                        vistas[k] = d
    return sorted(vistas, key=lambda k: (vistas[k], k))[:maximo]


def montar_tempestade(sc, cj, c, fps):
    """Respingos da chuva, poças e folhas voando, nos mesmos lugares e instantes do Criador (`tempestade.rs`). O movimento é
    conta no material (o tempo vem do quadro), então não há uma chave de animação por gota."""
    col = _limpar_colecao("Criador_Tempestade")
    c = c or {}
    chuva, pocas, folhas = (max(0.0, min(1.0, float(c.get(k, 0.0)))) for k in ("chuva", "pocas", "folhas"))
    molhado = max(0.0, min(1.0, float(c.get("molhado", 0.0))))
    feito = {"respingos": 0, "pocas": 0, "folhas": 0, "agua_das_rodas": 0}
    if chuva <= 0 and pocas <= 0 and folhas <= 0 and molhado <= 0.4:
        return feito
    if col is None:
        col = colecao("Criador_Tempestade", sc.collection)
    cams = _lugares_das_cameras(sc)
    bate, chao = _chao_de_chuva(sc, cj)
    agua = (0.70, 0.79, 0.93, 1)

    # -------------------------------------------- respingos: anel no chão e quatro gotinhas pulando
    if chuva > 0:
        av, af, a1, a2 = [], [], [], []
        gv, gf, g1, g2, g3 = [], [], [], [], []
        for cx, cy in _celulas_perto(cams, RESPINGO_LADO, 20.0, 26000):
            nome = "%d:%d:respingo" % (cx, cy + 1)
            s = lambda k: sorte(k + nome)
            fase = s("f")
            if fase * 7.0 % 1.0 > chuva:
                continue
            h = bate((cx + s("x")) * RESPINGO_LADO, (cy + s("y")) * RESPINGO_LADO)
            if h is None or h[1].z <= 0.6:
                continue
            periodo, tam = 2.2 + 1.6 * s("p"), 0.08 + 0.10 * s("t")
            gira = Vector((0, 0, 1)).rotation_difference(h[1])
            p = h[0] + h[1] * 0.012
            k = len(av)
            for x, y in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
                av.append(p + gira @ Vector((x * tam, y * tam, 0)))
                a1.append((x, y, 0.0))
                a2.append((fase, periodo, 0.0))
            af.append((k, k + 1, k + 2, k + 3))
            for n in range(4):
                a = (fase * 9.0 + n * 0.25) * math.tau
                for lx, ly in ((0.005, 0.0), (0.0, 0.005)):
                    k = len(gv)
                    for u, z in ((-1, -0.012), (1, -0.012), (1, 0.012), (-1, 0.012)):
                        gv.append(p + Vector((lx * u + 0.02 * math.cos(a), ly * u - 0.02 * math.sin(a), z)))
                        g1.append((math.cos(a) * tam * 0.7, -math.sin(a) * tam * 0.7, 4.0 * (0.05 + tam * 0.9) * (0.7 + 0.3 * (n % 2))))
                        g2.append((fase, periodo, 0.0))
                    gf.append((k, k + 1, k + 2, k + 3))
            feito["respingos"] += 1

        def idade_de(K, T):
            f, per, _ = K.atributo("ritmo")
            return K.conta("DIVIDE", K.conta("FLOORED_MODULO", K.soma(T, K.vezes(f, per)), per), RESPINGO_DURA)

        if af:
            m, bsdf, saida = _material_novo("Criador_Respingo", True)
            K = _Contas(m)
            i = idade_de(K, K.tempo(fps))
            u, v, _ = K.atributo("canto")
            # o quadrado tem o tamanho do anel aberto; o anel cresce dentro dele
            r = K.conta("SQRT", K.soma(K.vezes(u, u), K.vezes(v, v)))
            cresce = K.soma(0.15, K.vezes(0.85, i))
            d = K.conta("DIVIDE", K.conta("SUBTRACT", K.conta("DIVIDE", r, cresce), 0.8), 0.16)
            anel = K.entre(K.conta("SUBTRACT", 1.0, K.vezes(d, d)), 0.0, 1.0)
            some = K.conta("POWER", K.entre(K.conta("SUBTRACT", 1.0, i), 0.0, 1.0), 1.4)
            K.L.new(K.vezes(anel, some, 0.6), bsdf.inputs["Alpha"])
            bsdf.inputs["Base Color"].default_value = agua
            bsdf.inputs["Roughness"].default_value = 0.5
            _malha_com_dados("Criador_Respingos", av, af, m, col, canto=a1, ritmo=a2)
            m, bsdf, saida = _material_novo("Criador_Gotinha", True)
            K = _Contas(m)
            i = idade_de(K, K.tempo(fps))
            vivo = K.conta("LESS_THAN", i, 1.0)
            x, y, z = K.atributo("pula")
            K.deslocar(saida, K.vezes(x, i, vivo), K.vezes(y, i, vivo), K.vezes(z, i, K.conta("SUBTRACT", 1.0, i), vivo))
            K.L.new(K.vezes(vivo, 0.7, K.conta("SUBTRACT", 1.0, K.vezes(i, i))), bsdf.inputs["Alpha"])
            bsdf.inputs["Base Color"].default_value = agua
            m.displacement_method = "DISPLACEMENT"
            _malha_com_dados("Criador_Gotinhas", gv, gf, m, col, pula=g1, ritmo=g2)

    # -------------------------------------------- poças nos lugares planos, sem nada em cima
    achadas = []
    if pocas > 0:
        vs, fs, alfa = [], [], []
        for cx, cy in _celulas_perto(cams, POCA_LADO, 34.0, 4000):
            nome = "%d:%d" % (cx, cy + 1)
            s = lambda k: sorte("%s%s:poca" % (k, nome))
            if s("q") >= pocas * 0.75:
                continue
            x, y, raio = (cx + s("x")) * POCA_LADO, (cy + s("y")) * POCA_LADO, 0.5 + 1.1 * s("r")
            f1, f2, gira, estica = s("f") * 6.2832, s("g") * 6.2832, s("h") * 3.1416, 0.6 + 0.4 * s("e")
            borda = []
            for i in range(24):
                a = i / 24.0 * math.tau
                r = raio * (1.0 + 0.22 * math.sin(2 * a + f1) + 0.13 * math.sin(3 * a + f2))
                bx, by = r * math.cos(a), r * math.sin(a) * estica
                borda.append((bx * math.cos(gira) - by * math.sin(gira), bx * math.sin(gira) + by * math.cos(gira)))
            zs = []
            for qx, qy in [(0.0, 0.0)] + borda[::3]:
                h, topo = chao(x + qx, y + qy), bate(x + qx, y + qy)
                if h is None or topo is None or topo[0].z > h[0].z + 0.05:
                    zs = None
                    break
                zs.append(h[0].z)
                if max(zs) - min(zs) > 0.06:
                    zs = None
                    break
            if not zs:
                continue
            z = sum(zs) / len(zs) + 0.01
            k = len(vs)
            vs.append((x, y, z))
            alfa.append((0.82, 0, 0))
            for f, al in ((0.86, 0.8), (1.0, 0.0)):
                vs += [(x + bx * f, y + by * f, z) for bx, by in borda]
                alfa += [(al, 0, 0)] * 24
            for a in range(24):
                b = (a + 1) % 24
                fs += [(k, k + 1 + a, k + 1 + b), (k + 1 + a, k + 25 + a, k + 25 + b, k + 1 + b)]
            feito["pocas"] += 1
            achadas.append((x, y, borda))
        if fs:
            m, bsdf, _ = _material_novo("Criador_Poca", True)
            K = _Contas(m)
            K.L.new(K.atributo("agua")[0], bsdf.inputs["Alpha"])
            bsdf.inputs["Base Color"].default_value = (0.035, 0.045, 0.055, 1)
            bsdf.inputs["Roughness"].default_value = 0.05
            bsdf.inputs["Specular IOR Level"].default_value = 0.9
            _malha_com_dados("Criador_Pocas", vs, fs, m, col, agua=alfa)

    feito["agua_das_rodas"] = _montar_agua_das_rodas(cj, molhado, achadas, col, fps)

    # -------------------------------------------- folhas: ladrilhos de 24 m repetidos por onde a câmera passa
    quantas = int(FOLHAS * folhas)
    if quantas > 0:
        vento, rumo = float(c.get("vento", 0.0)), rumo_do_vento(c)
        ladrilhos = _celulas_perto(cams, FOLHA_LADO, 12.0, 60)
        vs, fs, centro, canto, eixo, d1, d2, cor = [], [], [], [], [], [], [], []
        for lx, ly in ladrilhos:
            h = chao((lx + 0.5) * FOLHA_LADO, (ly + 0.5) * FOLHA_LADO)
            base = Vector((lx * FOLHA_LADO, ly * FOLHA_LADO, h[0].z if h else 0.0))
            for i in range(quantas):
                s = lambda k: sorte("%s%d:folha" % (k, i))
                p0 = Vector((s("x") * FOLHA_LADO, s("y") * FOLHA_LADO, s("z") * FOLHA_ALTURA))
                tam = 0.09 + 0.08 * s("t")
                e = Vector((s("a") - 0.5, s("b") - 0.5, s("c") - 0.5)).normalized()
                cs = [((v + 0.055) / 1.055) ** 2.4 for v in FOLHA_CORES[int(sorte("k%d:folha" % i) * 4.0) % 4]]
                k = len(vs)
                for q in ((-tam, 0, 0), (0, -0.45 * tam, 0), (tam, 0, 0), (0, 0.45 * tam, 0)):
                    vs.append(base + p0)
                    centro.append(tuple(p0))
                    canto.append(q)
                    eixo.append(tuple(e))
                    d1.append(((0.6 + 9.0 * vento) * (0.7 + 0.6 * s("v")), s("f") * 6.2832, 1.1 + 1.3 * s("w")))
                    d2.append((0.35 + 0.5 * s("q"), 3.0 + 6.0 * s("r"), 0.0))
                    cor.append(cs)
                fs.append((k, k + 1, k + 2, k + 3))
        m, bsdf, saida = _material_novo("Criador_Folha", False)
        K = _Contas(m)
        T = K.tempo(fps)
        x0, y0, z0 = K.atributo("centro")
        vel, fase, w = K.atributo("ritmo")
        queda, gira, _ = K.atributo("giro")
        lado = K.vezes(0.9, K.seno(K.soma(K.vezes(w, T), fase)))
        x = K.conta("FLOORED_MODULO", K.soma(x0, K.vezes(vel, T, rumo[0]), K.vezes(lado, rumo[1])), FOLHA_LADO)
        y = K.conta("FLOORED_MODULO", K.soma(y0, K.vezes(vel, T, rumo[1]), K.vezes(lado, -rumo[0])), FOLHA_LADO)
        z = K.conta("FLOORED_MODULO", K.soma(z0, K.vezes(queda, T, -1.0), K.vezes(0.5, K.seno(K.soma(K.vezes(0.8, w, T), K.vezes(1.7, fase))))), FOLHA_ALTURA)
        some = K.entre(K.conta("DIVIDE", K.conta("MINIMUM", z, K.conta("SUBTRACT", FOLHA_ALTURA, z)), 0.5), 0.0, 1.0)
        vr = K.no("ShaderNodeVectorRotate", rotation_type="AXIS_ANGLE")
        K.L.new(K.no("ShaderNodeAttribute", attribute_name="canto").outputs["Vector"], vr.inputs["Vector"])
        K.L.new(K.no("ShaderNodeAttribute", attribute_name="eixo").outputs["Vector"], vr.inputs["Axis"])
        K.L.new(K.soma(fase, K.vezes(gira, T)), vr.inputs["Angle"])
        sep = K.no("ShaderNodeSeparateXYZ")
        K.L.new(vr.outputs[0], sep.inputs[0])
        K.deslocar(saida, *[K.soma(K.conta("SUBTRACT", a, b), K.vezes(q, some)) for a, b, q in ((x, x0, sep.outputs["X"]), (y, y0, sep.outputs["Y"]), (z, z0, sep.outputs["Z"]))])
        K.L.new(K.no("ShaderNodeAttribute", attribute_name="cor_da_folha").outputs["Vector"], bsdf.inputs["Base Color"])
        bsdf.inputs["Roughness"].default_value = 0.8
        # colada na câmera, some (viraria um losango enorme no quadro)
        K.L.new(K.entre(K.conta("DIVIDE", K.conta("SUBTRACT", K.no("ShaderNodeCameraData").outputs["View Distance"], 1.0), 0.8), 0.0, 1.0), bsdf.inputs["Alpha"])
        m.displacement_method = "DISPLACEMENT"
        _malha_com_dados("Criador_Folhas", vs, fs, m, col, centro=centro, canto=canto, eixo=eixo, ritmo=d1, giro=d2, cor_da_folha=cor)
        feito["folhas"] = quantas * len(ladrilhos)
    return feito


# ------------------------------------------------------------ coisas pequenas no chão (igual a miudezas.rs)

MIUDEZA_LADRILHO, MIUDEZA_RAIO, MIUDEZA_CAPIM, MIUDEZA_PEDRA, MIUDEZA_FOLHA = 6.0, 42.0, 0.4, 0.75, 0.6
MIUDEZA_CORES = ((0.045, 0.10, 0.02), (0.17, 0.16, 0.03), (0.36, 0.19, 0.03), (0.14, 0.055, 0.015))


def _solo(c):
    """Que chão é este, pela cor: "grama", "terra", "pedra" ou None (água, neve)."""
    r, g, b = c
    mx = max(c)
    if (mx - min(c)) / max(mx, 1e-4) < 0.25:
        return None if mx > 0.5 else "pedra"
    if b >= g:
        return None
    return "grama" if g >= r else "terra"


def _mancha(x, y):
    return 0.5 + 0.5 * math.sin(0.31 * x + 1.7 * math.sin(0.17 * y)) * math.cos(0.27 * y + 1.3 * math.sin(0.21 * x + 2.0))


class _RegrasDoChao:
    """Quanto de cada coisa em cada lugar: as áreas desenhadas e, fora delas, o geral (igual a `Regras` em miudezas.rs)."""

    def __init__(self, geral, areas, sobra):
        self.geral, self.sobra = geral, sobra
        self.areas = [a for a in areas if len(a.get("pontos") or []) >= 3]
        self.caixas = [(min(p[0] for p in a["pontos"]), min(p[1] for p in a["pontos"]), max(p[0] for p in a["pontos"]), max(p[1] for p in a["pontos"])) for a in self.areas]

    def da_area(self, a):
        return a.get("capim", 0.0), a.get("pedras", 0.0) * 4.0, a.get("folhas", 0.0) * 1.5

    def dona(self, x, y):
        for k in range(len(self.areas) - 1, -1, -1):
            c = self.caixas[k]
            if not (c[0] <= x <= c[2] and c[1] <= y <= c[3]):
                continue
            p, dentro = self.areas[k]["pontos"], False
            for a, b in zip(p, p[1:] + p[:1]):
                if (a[1] > y) != (b[1] > y) and x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0]:
                    dentro = not dentro
            if dentro:
                return k
        return None

    def em(self, x, y):
        k = self.dona(x, y)
        q, altura = (self.geral, 1.0) if k is None else (self.da_area(self.areas[k]), self.areas[k].get("altura", 1.0))
        return [v * self.sobra for v in q], altura, k is not None

    def toca(self, k, x0, y0, x1, y1):
        c = self.caixas[k]
        return c[0] < x1 and c[2] > x0 and c[1] < y1 and c[3] > y0

    def maximo(self, x0, y0, x1, y1):
        q = list(self.geral)
        for k, a in enumerate(self.areas):
            if self.toca(k, x0, y0, x1, y1):
                q = [max(v, w) for v, w in zip(q, self.da_area(a))]
        return q


def _ladrilho_de_miudezas(em, lx, ly, regras, m):
    """Junta em `m` (listas pos, nor, cor, alto) o que há num ladrilho. `em(x, y)` dá (altura, inclinação, cor) do terreno
    ou None. Devolve quantos (capins, pedras, folhas)."""
    feitos = [0, 0, 0]
    capim, pedras, folhas = regras.maximo(lx * MIUDEZA_LADRILHO, ly * MIUDEZA_LADRILHO, (lx + 1) * MIUDEZA_LADRILHO, (ly + 1) * MIUDEZA_LADRILHO)

    def tri(p, n, cor, alto=(0.0, 0.0, 0.0)):
        if n is None:
            n = (p[1] - p[0]).cross(p[2] - p[0]).normalized()
        for i in range(3):
            m["pos"].append(p[i])
            m["nor"].append(n)
            m["cor"].append(cor[i])
            m["alto"].append(alto[i])

    def celulas(lado, oque, quanto):
        n = int(round(MIUDEZA_LADRILHO / lado))
        for k in range(int(math.ceil(quanto)) * n * n):
            camada, k = k // (n * n), k % (n * n)
            cx, cy = lx * n + k % n, ly * n + k // n
            nome = "%s%d:%d:%s" % ("%dcamada" % (camada * 7919) if camada else "", cx, cy, oque)
            s = lambda k, nome=nome: sorte(k + nome)
            yield s, cx * lado + s("x") * lado, cy * lado + s("y") * lado, camada

    def na_beira(x, y, aqui):
        for dx, dy in ((0.6, 0.0), (-0.6, 0.0), (0.0, 0.6), (0.0, -0.6)):
            v = em(x + dx, y + dy)
            if v is not None and _solo(v[2]) not in (None, aqui):
                return True
        return False

    for s, x, y, camada in celulas(MIUDEZA_CAPIM, "capim", capim):
        sq = s("q")
        aqui, alt, area = regras.em(x, y)
        quanto = min(aqui[0] - camada, 1.0)
        if sq >= quanto:
            continue
        v = em(x, y)
        if v is None:
            continue
        z, n, c = v
        cheio = 0.6 + 0.4 * _mancha(x, y) if area else _mancha(x, y)
        if sq >= quanto * ({"grama": 0.95, "terra": 0.95} if area else {"grama": 0.25 + 0.75 * cheio, "terra": 0.10}).get(_solo(c), 0.0) or n.z < 0.6:
            continue
        feitos[0] += 1
        seco, claro = s("s") * s("s") * 0.7, 0.75 + 0.4 * s("c")
        pe = (c[0] * 0.42, c[1] * 0.55, c[2] * 0.5)
        ponta = (c[0] * (0.72 + seco) * claro, c[1] * (1.02 + 0.2 * seco) * claro, c[2] * 0.85 * claro)
        altura = (0.12 + 0.20 * s("a")) * (0.6 + 0.7 * cheio) * alt
        fios, gira, sf = 5 + int(s("n") * 4.0), s("g"), int(s("f") * 1e6)
        for i in range(fios):
            ang = (i / fios + gira) * math.tau
            f = sorte("%d%d" % (i, sf))
            dx, dy = math.cos(ang), math.sin(ang)
            h = altura * (0.65 + 0.6 * f)
            longe, abre, larg = 0.015 + 0.05 * f, h * (0.2 + 0.45 * f), 0.013 + 0.012 * f
            b, lado = Vector((x + dx * longe, y + dy * longe, z - 0.01)), Vector((-dy * larg, dx * larg, 0.0))
            tri((b - lado, b + lado, b + Vector((dx * abre, dy * abre, h))), n, (pe, pe, ponta), (0.0, 0.0, h))

    for s, x, y, camada in celulas(MIUDEZA_PEDRA, "pedra", pedras):
        sq = s("q")
        aqui, alt, area = regras.em(x, y)
        quanto = min(aqui[1] - camada, 1.0)
        if sq >= quanto:
            continue
        v = em(x, y)
        if v is None or _solo(v[2]) is None or v[1].z < 0.6:
            continue
        z, n, c = v
        tipo = _solo(c)
        beira = na_beira(x, y, tipo)
        if sq >= quanto * (0.9 if area else 1.0 if beira else {"grama": 0.2, "terra": 0.7, "pedra": 0.04}[tipo]):
            continue
        feitos[1] += 1
        t = s("t")
        tam = 0.02 + 0.03 * t if tipo == "pedra" else 0.03 + 0.11 * t * t * (1.0 if beira else t)
        claro = 0.55 + 0.6 * s("c")
        cor = tuple(a * claro * 0.75 + b * 0.25 for a, b in zip((0.24, 0.22, 0.19), c))
        gira, alto = s("g") * math.tau, tam * (0.5 + 0.4 * s("h"))
        base = Vector((x, y, z))
        raios = [0.75 + 0.5 * sorte("%d%d" % (i, int(t * 1e6))) for i in range(5)]
        anel = lambda k, zz: [base + Vector((math.cos(gira + i * math.tau / 5) * tam * k * raios[i], math.sin(gira + i * math.tau / 5) * tam * k * raios[i], zz)) for i in range(5)]
        a, b = anel(1.0, -0.01), anel(0.8, alto * 0.65)
        topo = base + Vector((math.cos(gira) * tam * 0.15, math.sin(gira) * tam * 0.15, alto))
        for i in range(5):
            j = (i + 1) % 5
            for p in ((a[i], a[j], b[j]), (a[i], b[j], b[i]), (b[i], b[j], topo)):
                tri(p, None, (cor,) * 3)

    for s, x, y, camada in celulas(MIUDEZA_FOLHA, "caida", folhas):
        sq = s("q")
        aqui, alt, area = regras.em(x, y)
        quanto = min(aqui[2] - camada, 1.0)
        if sq >= quanto:
            continue
        v = em(x, y)
        if v is None or _solo(v[2]) is None or v[1].z < 0.6:
            continue
        z, n, c = v
        tipo = _solo(c)
        if sq >= quanto * (0.9 if area else 0.75 if na_beira(x, y, tipo) else 0.10 if tipo == "pedra" else 0.2 + 0.5 * _mancha(y + 40.0, x)):
            continue
        feitos[2] += 1
        tam, a, claro = 0.055 + 0.045 * s("t"), s("g") * math.tau, 0.65 + 0.5 * s("c")
        cor = tuple(v * claro for v in MIUDEZA_CORES[int(s("k") * 4.0) % 4])

        def ponto(comprido, largo, sobe):
            dx, dy = math.cos(a) * comprido - math.sin(a) * largo, math.sin(a) * comprido + math.cos(a) * largo
            return Vector((x + dx, y + dy, z - (n.x * dx + n.y * dy) / n.z + sobe))

        curva = tam * (0.1 + 0.5 * s("v"))
        p0, p1 = ponto(-tam, 0.0, 0.008), ponto(tam, 0.0, 0.008 + curva * 0.5)
        tri((p0, ponto(0.0, -tam * 0.45, 0.01 + curva * 0.6), p1), n, (cor,) * 3)
        tri((p0, p1, ponto(0.0, tam * 0.45, 0.01 + curva * 0.4)), n, (tuple(v * 0.8 for v in cor),) * 3)
    return feitos


CAMPO_LADRILHO, CAMPO_RAIO = 12.0, 130.0


def plantas_do_chao():
    """As plantas das áreas (o mesmo arquivo que o Criador usa), ou {} se ele não está junto da ponte."""
    q = os.path.join(os.path.dirname(os.path.abspath(__file__)), "plantas_do_chao.json")
    try:
        with open(q, encoding="utf-8") as f:
            return json.load(f)
    except OSError:
        return {}


def _pes_da_plantacao(em, lx, ly, regras, plantas, longe):
    """Os pés de um ladrilho grande: [(planta, variação, x, y, z, giro, escala, claro)] (igual a `miudezas::plantacao`)."""
    L, pes = CAMPO_LADRILHO, []
    x0, y0, x1, y1 = lx * L, ly * L, (lx + 1) * L, (ly + 1) * L
    for k, area in enumerate(regras.areas):
        tipo = area.get("planta")
        if tipo not in plantas or not regras.toca(k, x0, y0, x1, y1):
            continue
        p = plantas[tipo]
        graus = math.radians(area.get("fileiras", 0.0))
        sen, cos = math.sin(graus), math.cos(graus)
        cantos = [(x * cos + y * sen, y * cos - x * sen) for x, y in ((x0, y0), (x1, y0), (x1, y1), (x0, y1))]
        faixa = lambda vs, l: range(int(math.floor(min(vs) / l)) - 1, int(math.floor(max(vs) / l)) + 2)
        for j in faixa([c[1] for c in cantos], p["fileira"]):
            for i in faixa([c[0] for c in cantos], p["pe"]):
                if longe and p["fileira"] < 0.5 and (i + j) % 2 != 0:
                    continue
                nome = "%d:%d:%s" % (i, j, tipo)
                s = lambda q: sorte(q + nome)
                u = (i + 0.5 + (s("x") - 0.5) * p["solto"]) * p["pe"]
                v = (j + 0.5 + (s("y") - 0.5) * p["solto"]) * p["fileira"]
                x, y = u * cos - v * sen, u * sen + v * cos
                if x < x0 or y < y0 or x >= x1 or y >= y1 or s("q") >= area.get("cheio", 0.95) or regras.dona(x, y) != k:
                    continue
                h = em(x, y)
                if h is None or _solo(h[2]) not in ("grama", "terra") or h[1].z < 0.6:
                    continue
                gira = s("g") * math.tau if p["vira"] >= 1.0 else graus + (s("g") - 0.5) * p["vira"] * math.tau
                pes.append((tipo, int(s("v") * 6.0) % 6, x, y, h[0], gira, area.get("altura_planta", 1.0) * (0.85 + 0.3 * s("a")), 0.8 + 0.35 * s("c")))
    return pes


def _malha_da_plantacao(nome, pes, plantas, longe, mat, col):
    """Um objeto com todos os pés (contas em lote: são milhões de pontos)."""
    import numpy as np
    grupos = {}
    for p in pes:
        grupos.setdefault((p[0], p[1]), []).append(p[2:])
    pos, nor, cor, pe = [], [], [], []
    for (tipo, var), lista in grupos.items():
        d = plantas[tipo]
        tris = np.array(d["de_longe" if longe else "de_perto"][var], dtype=np.float32)
        pts = tris[:, :9].reshape(-1, 3) * 0.001
        cores = np.repeat(np.array(d["cores"], dtype=np.float32)[tris[:, 9].astype(int)], 3, axis=0)
        a = np.array(lista, dtype=np.float64)
        sg, cg, esc = np.sin(a[:, 3])[:, None], np.cos(a[:, 3])[:, None], a[:, 4][:, None]
        dx, dy = (pts[None, :, 0] * cg - pts[None, :, 1] * sg), (pts[None, :, 0] * sg + pts[None, :, 1] * cg)
        z = pts[None, :, 2] * esc
        pos.append(np.stack([a[:, 0][:, None] + dx * esc, a[:, 1][:, None] + dy * esc, a[:, 2][:, None] - 0.02 + z], axis=-1).reshape(-1, 3))
        n = np.stack([dx * 0.9, dy * 0.9, np.full_like(dx, 0.8)], axis=-1).reshape(-1, 3)
        nor.append(n / np.linalg.norm(n, axis=1)[:, None])
        cor.append((cores[None] * a[:, 5][:, None, None]).reshape(-1, 3))
        mole = d["mole"] * np.clip(z / (d["altura"] * esc), 0.0, 1.0)
        pe.append(np.stack([np.maximum(z, 0.0), mole], axis=-1).reshape(-1, 2))
    pos, nor, cor, pe = (np.concatenate(v).astype(np.float32) for v in (pos, nor, cor, pe))
    n = len(pos)
    me = bpy.data.meshes.new(nome)
    me.vertices.add(n)
    me.vertices.foreach_set("co", pos.ravel())
    me.loops.add(n)
    me.loops.foreach_set("vertex_index", np.arange(n, dtype=np.int32))
    me.polygons.add(n // 3)
    me.polygons.foreach_set("loop_start", np.arange(0, n, 3, dtype=np.int32))
    me.update(calc_edges=True)
    for k, v in (("cor_da_coisa", cor), ("lado_da_luz", nor), ("pe", np.column_stack([pos[:, :2], pe[:, 0]])), ("mole", np.column_stack([pe[:, 1], np.zeros((n, 2))]))):
        me.attributes.new(k, "FLOAT_VECTOR", "POINT").data.foreach_set("vector", v.astype(np.float32).ravel())
    me.materials.append(mat)
    o = bpy.data.objects.new(nome, me)
    o.visible_shadow = not longe
    col.objects.link(o)
    return n // 3


def montar_miudezas(sc, cj, c, fps):
    """Capim, pedrinhas e folhas caídas (`mundo.coisas_no_chao`), nos mesmos lugares do Criador, em volta das câmeras."""
    from mathutils.bvhtree import BVHTree
    col = _limpar_colecao("Criador_Coisas_no_Chao")
    mundo, c = cj.get("mundo") or {}, c or {}
    sobra = 1.0 - max(0.0, min(1.0, float(c.get("neve_chao", 0.0))))  # a neve cobre o que é pequeno
    quanto = [max(0.0, min(1.0, float((mundo.get("coisas_no_chao") or {}).get(k, 0.0)))) for k in ("capim", "pedras", "folhas")]
    regras = _RegrasDoChao(quanto, mundo.get("areas_do_chao") or [], sobra)
    feito = {"capim": 0, "pedras": 0, "folhas": 0}
    miudas = any(quanto) or any(any(regras.da_area(a)) for a in regras.areas)
    plantas = plantas_do_chao() if any(a.get("planta") for a in regras.areas) else {}
    if not miudas and not plantas:
        return feito
    # o terreno com a cor de cada triângulo (do arquivo: a neve e a chuva mudam o material, não isto)
    vs, fs, cores = [], [], []
    for p in mundo.get("pecas") or []:
        if p.get("oculta") or not (p.get("colecao") == "Terreno" or "terrain" in p.get("modelo", "") or "terreno" in p.get("modelo", "") or "terreno" in p):
            continue
        m = matriz_da_peca(p)
        for t, cs in _triangulos_do_glb(p["arquivo"]):
            k = len(vs)
            vs += [m @ Vector((v.x, -v.z, v.y)) for v in t]
            fs.append((k, k + 1, k + 2))
            cores.append(tuple(sum(q[i] for q in cs) / 3.0 for i in range(3)))
    if not fs:
        return feito
    chao = BVHTree.FromPolygons(vs, fs)
    bate, _ = _chao_de_chuva(sc, cj)

    def em(x, y):
        h = chao.ray_cast(Vector((x, y, 500.0)), Vector((0, 0, -1)))
        if h[0] is None:
            return None
        topo = bate(x, y)
        if topo is not None and topo[0].z > h[0].z + 0.05:
            return None
        return h[0].z, (h[1] if h[1].z >= 0 else -h[1]), cores[h[2]]

    cams = {(round(q.x), round(q.y)) for q in _lugares_das_cameras(sc)}

    def perto_das_cameras(L, raio):
        n, perto = int(math.ceil(raio / L)), {}
        for x, y in cams:
            for i in range(-n, n + 1):
                for j in range(-n, n + 1):
                    l = (int(math.floor(x / L)) + i, int(math.floor(y / L)) + j)
                    d = math.hypot((l[0] + 0.5) * L - x, (l[1] + 0.5) * L - y)
                    if d < raio and d < perto.get(l, 1e9):
                        perto[l] = d
        return perto

    dados = {"pos": [], "nor": [], "cor": [], "alto": []}
    if miudas:
        perto = perto_das_cameras(MIUDEZA_LADRILHO, MIUDEZA_RAIO + MIUDEZA_LADRILHO)
        for l in sorted(perto, key=lambda l: (perto[l], l))[:500]:
            for k, v in zip(feito, _ladrilho_de_miudezas(em, l[0], l[1], regras, dados)):
                feito[k] += v
    pes = ([], [])
    if plantas:
        # perto de alguma câmera, com todos os detalhes; de longe, com poucos triângulos
        detalhe = max([plantas[a["planta"]]["perto"] for a in regras.areas if a.get("planta") in plantas] or [0.0])
        for l, d in sorted(perto_das_cameras(CAMPO_LADRILHO, CAMPO_RAIO).items()):
            pes[d >= detalhe].extend(_pes_da_plantacao(em, l[0], l[1], regras, plantas, d >= detalhe))
        feito["plantas"] = len(pes[0]) + len(pes[1])
    if not dados["pos"] and not any(pes):
        return feito
    if col is None:
        col = colecao("Criador_Coisas_no_Chao", sc.collection)
    m, bsdf, saida = _material_novo("Criador_Coisas_no_Chao", False)
    K = _Contas(m)
    K.L.new(K.no("ShaderNodeAttribute", attribute_name="cor_da_coisa").outputs["Vector"], bsdf.inputs["Base Color"])
    # a luz bate no capim como no chão embaixo dele (fio por fio, ele ficaria todo manchado)
    K.L.new(K.no("ShaderNodeAttribute", attribute_name="lado_da_luz").outputs["Vector"], bsdf.inputs["Normal"])
    bsdf.inputs["Roughness"].default_value = 0.9
    bsdf.inputs["Specular IOR Level"].default_value = 0.2
    vento = float(c.get("vento", 0.0))
    if vento > 0 and (feito["capim"] or any(pes)):
        # o mesmo balanço de `deitar` em vento.wesl (lá o z do chão é o -y daqui)
        rumo, T = rumo_do_vento(c), K.tempo(fps)
        x, y, alto = K.atributo("pe")
        frente = K.conta("SUBTRACT", K.vezes(T, 0.95), K.vezes(0.11, K.soma(K.vezes(x, rumo[0]), K.vezes(y, rumo[1]))))
        g = K.soma(0.5, K.vezes(0.5, K.seno(K.soma(frente, K.vezes(0.9, K.seno(K.soma(K.vezes(frente, 0.47), 1.3)))))))
        a = K.vezes(vento, K.atributo("mole")[0], K.soma(0.2, K.vezes(0.5, g), K.vezes(K.soma(0.12, K.vezes(0.2, g)), K.seno(K.soma(K.vezes(6.5, T), K.vezes(x, 1.93), K.vezes(y, 2.71))))))
        d = K.vezes(alto, K.seno(a))
        K.deslocar(saida, K.vezes(d, rumo[0]), K.vezes(d, rumo[1]), K.vezes(alto, K.conta("SUBTRACT", K.conta("COSINE", a), 1.0)))
        m.displacement_method = "DISPLACEMENT"
    for lista, longe in zip(pes, (False, True)):
        if lista:
            _malha_da_plantacao("Criador_Plantacao" + ("_Longe" if longe else ""), lista, plantas, longe, m, col)
    if not dados["pos"]:
        return feito
    _malha_com_dados("Criador_Coisas_no_Chao", dados["pos"], [(i, i + 1, i + 2) for i in range(0, len(dados["pos"]), 3)], m, col,
                     cor_da_coisa=dados["cor"], lado_da_luz=dados["nor"], pe=[(p.x, p.y, h) for p, h in zip(dados["pos"], dados["alto"])], mole=[(1.0, 0.0, 0.0)] * len(dados["pos"]))
    return feito


def montar_chuva(sc, forca, fps, c=None):
    col = _limpar_colecao("Criador_Chuva")
    if forca <= 0:
        return 0
    if col is None:
        col = colecao("Criador_Chuva", sc.collection)
    # uma caixa de chuva só, que cobre todas as câmeras (no Criador ela anda com a câmera)
    cams = _lugares_das_cameras(sc)
    lo = Vector((min(c.x for c in cams), min(c.y for c in cams), min(c.z for c in cams)))
    hi = Vector((max(c.x for c in cams), max(c.y for c in cams), max(c.z for c in cams)))
    lado_x = min(hi.x - lo.x + CHUVA_LADO, 160.0)
    lado_y = min(hi.y - lo.y + CHUVA_LADO, 160.0)
    n = int(min(forca, 1.0) * CHUVA_RISCOS * (lado_x * lado_y) / (CHUVA_LADO * CHUVA_LADO))
    n = min(n, 14000)
    verts, faces = [], []
    larg = 0.011
    for i in range(n):
        x = (sorte("x%d:chuva" % i) - 0.5) * lado_x
        y = (sorte("y%d:chuva" % i) - 0.5) * lado_y
        z = sorte("z%d:chuva" % i) * CHUVA_ALTURA
        comp = 0.35 + 0.5 * sorte("c%d:chuva" % i)
        for copia in (0, 1):
            zb = z + copia * CHUVA_ALTURA
            for dx, dy in ((larg, 0.0), (0.0, larg)):
                k = len(verts)
                verts += [(x - dx, y - dy, zb), (x + dx, y + dy, zb), (x + dx, y + dy, zb + comp), (x - dx, y - dy, zb + comp)]
                faces.append((k, k + 1, k + 2, k + 3))
    me = bpy.data.meshes.new("Criador_Chuva")
    me.from_pydata(verts, [], faces)
    me.materials.append(_material_chuva())
    o = bpy.data.objects.new("Criador_Chuva", me)
    col.objects.link(o)
    o.visible_shadow = False
    centro = (lo + hi) / 2
    # desce uma altura e recomeça (as duas cópias empilhadas escondem o salto); com vento, de lado
    rot, d, vel = _queda_no_vento(c, CHUVA_VELOCIDADE, 9.0)
    _caixa_caindo(o, rot, d, vel, CHUVA_ALTURA, fps, Vector((centro.x, centro.y, max(lo.z, -2.0 + CHUVA_ALTURA * 0.55))))
    return n


def _curvas_de(o):
    """As curvas de animação do objeto (ações em camadas do Blender 4.4+ ou as antigas)."""
    ad = o.animation_data
    if ad is None or ad.action is None:
        return []
    acao = ad.action
    if hasattr(acao, "layers") and len(acao.layers):
        curvas = []
        for camada in acao.layers:
            for faixa in camada.strips:
                for cb in getattr(faixa, "channelbags", []):
                    curvas += list(cb.fcurves)
        return curvas
    return list(getattr(acao, "fcurves", []))


def montar_luzes(sc, luzes):
    col = _limpar_colecao("Criador_Luzes")
    if not luzes:
        return 0
    if col is None:
        col = colecao("Criador_Luzes", sc.collection)
    n = 0
    for l in luzes:
        if l.get("ligada") is False:
            continue
        foco = l.get("tipo") == "foco"
        d = bpy.data.lights.new("Criador_" + l.get("id", "luz"), "SPOT" if foco else "POINT")
        d.color = _cor_hex(l.get("cor", "#ffffff"))
        d.energy = float(l.get("forca", 800))
        d.shadow_soft_size = 0.05
        try:
            d.use_shadow = bool(l.get("sombra", True))
            d.use_custom_distance = True
            d.cutoff_distance = float(l.get("alcance", 15))
        except Exception:
            pass
        o = bpy.data.objects.new("Criador_Luz_%s" % (l.get("nome") or l.get("id", "")), d)
        o["criador_luz"] = l.get("id", "")
        o.location = l.get("pos", [0, 0, 3])
        if foco:
            d.spot_size = math.radians(max(1.0, min(float(l.get("angulo", 45)), 176.0)))
            d.spot_blend = 0.3
            alvo = Vector(l.get("alvo", [o.location[0], o.location[1], 0])) - Vector(o.location)
            if alvo.length > 1e-6:
                o.rotation_euler = alvo.to_track_quat("-Z", "Y").to_euler()
        col.objects.link(o)
        n += 1
    return n


def _material_brilho(cor):
    """Material que emite luz, para a bolinha da lâmpada."""
    nome = "Criador_Brilho_%02x%02x%02x" % tuple(int(max(0.0, min(1.0, c)) * 255) for c in cor)
    m = bpy.data.materials.get(nome)
    if m is None:
        m = bpy.data.materials.new(nome)
        m.use_nodes = True
        N, L = m.node_tree.nodes, m.node_tree.links
        for n in list(N):
            if n.type != "OUTPUT_MATERIAL":
                N.remove(n)
        saida = next(n for n in N if n.type == "OUTPUT_MATERIAL")
        e = N.new("ShaderNodeEmission")
        e.inputs["Color"].default_value = (cor[0] * 0.5 + 0.5, cor[1] * 0.5 + 0.5, cor[2] * 0.5 + 0.5, 1)
        e.inputs["Strength"].default_value = 12.0
        L.new(e.outputs[0], saida.inputs["Surface"])
    return m


def _bolinha(raio):
    """Malha de bolinha (uma por tamanho), para a lâmpada acesa."""
    nome = "Criador_Bolinha_%d" % int(round(raio * 1000))
    me = bpy.data.meshes.get(nome)
    if me is None:
        import bmesh
        bm = bmesh.new()
        bmesh.ops.create_icosphere(bm, subdivisions=2, radius=raio)
        me = bpy.data.meshes.new(nome)
        bm.to_mesh(me)
        bm.free()
    return me


def _objeto_da_peca(sc, p):
    """O objeto do Blender que é a peça (o que os planos mexem): o marcado com o id dela, ou o original da Yala."""
    o = next((x for x in sc.objects if x.get("criador_id") == p["id"] and not x.get("criador_ator")), None)
    if o is None:
        nome = (p.get("blender") or {}).get("objeto")
        o = bpy.data.objects.get(nome) if nome else None
    return o


def _prender_na_peca(filho, pai, m_parada):
    """Prende a luz (ou a bolinha) na peça sem tirar do lugar: anda, gira e inclina junto quando o plano mexe a peça.
    `m_parada` é a matriz da peça parada (a de matriz_da_peca), onde a luz foi calculada."""
    if pai is None:
        return
    base = filho.matrix_basis.copy()
    filho.parent = pai
    filho.matrix_parent_inverse = m_parada.inverted()
    filho.matrix_basis = base


def montar_luzes_das_pecas(sc, pecas, fps):
    """As luzes presas nas peças (`peca.luz`, feitas por "Acender" no Criador): luz, bolinha acesa e fogo que treme."""
    col = _limpar_colecao("Criador_Luzes_das_Pecas")
    com_luz = [p for p in pecas if isinstance(p.get("luz"), dict) and p["luz"].get("ligada", True)]
    if not com_luz:
        return 0
    if col is None:
        col = colecao("Criador_Luzes_das_Pecas", sc.collection)
    n = 0
    for p in com_luz:
        l = p["luz"]
        m = matriz_da_peca(p)
        giro = m.to_3x3().normalized()
        escala = max(m.to_scale())
        pai = _objeto_da_peca(sc, p)
        cor = _cor_hex(l.get("cor", "#ffffff"))
        direcao = l.get("direcao", "todos")
        for k, ponto in enumerate(l.get("pontos") or []):
            lugar = m @ Vector(ponto)
            d = bpy.data.lights.new("Criador_Luz_%s_%d" % (p["id"], k), "POINT" if direcao == "todos" else "SPOT")
            d.color = cor
            d.energy = float(l.get("forca", 800))
            d.shadow_soft_size = 0.05
            try:
                d.use_shadow = bool(l.get("sombra", True))
                d.use_custom_distance = True
                d.cutoff_distance = float(l.get("alcance", 15))
            except Exception:
                pass
            o = bpy.data.objects.new("Criador_Luz_%s_%d" % (p.get("nome", p["id"]), k), d)
            o["criador_luz"] = p["id"]
            o.location = lugar
            if direcao != "todos":
                d.spot_size = math.radians(max(1.0, min(float(l.get("angulo", 60)), 176.0)))
                d.spot_blend = 0.3
                # para baixo, ou para a frente da peça (a frente olha para -Y), um pouco para baixo
                rumo = Vector((0, 0, -1)) if direcao == "baixo" else (giro @ Vector((0, -1, -0.12)))
                o.rotation_euler = rumo.to_track_quat("-Z", "Y").to_euler()
            col.objects.link(o)
            _prender_na_peca(o, pai, m)
            if l.get("pisca") == "fogo":
                # treme: ruído na força da luz
                d.keyframe_insert("energy", frame=sc.frame_start)
                try:
                    for fc in _curvas_de(d):
                        if fc.data_path == "energy":
                            r = fc.modifiers.new("NOISE")
                            r.scale = max(fps / 9.0, 1.0)
                            r.strength = d.energy * 0.35
                            r.phase = sorte("%s:%d:fogo" % (p["id"], k)) * 50.0
                except Exception:
                    pass
            raio = float(l.get("bolinha", 0.09)) * escala
            if raio > 0:
                b = bpy.data.objects.new("Criador_Brilho_%s_%d" % (p["id"], k), _bolinha(raio))
                b.location = lugar
                b.visible_shadow = False
                if not b.data.materials:
                    b.data.materials.append(_material_brilho(cor))
                else:
                    b.data.materials[0] = _material_brilho(cor)
                b["criador_luz"] = p["id"]
                col.objects.link(b)
                _prender_na_peca(b, pai, m)
            n += 1
    return n


def _material_nevoa(cor, densidade):
    m = bpy.data.materials.new("Criador_Nevoa")
    m.use_nodes = True
    N, L = m.node_tree.nodes, m.node_tree.links
    for n in list(N):
        if n.type != "OUTPUT_MATERIAL":
            N.remove(n)
    saida = next(n for n in N if n.type == "OUTPUT_MATERIAL")
    vol = N.new("ShaderNodeVolumePrincipled")
    vol.inputs["Color"].default_value = (*_cor_hex(cor), 1)
    # mais fechada embaixo, sumindo para cima
    coord = N.new("ShaderNodeTexCoord")
    sep = N.new("ShaderNodeSeparateXYZ")
    rampa = N.new("ShaderNodeMapRange")
    rampa.inputs["From Min"].default_value = 0.0
    rampa.inputs["From Max"].default_value = 1.0
    rampa.inputs["To Min"].default_value = densidade
    rampa.inputs["To Max"].default_value = densidade * 0.1
    L.new(coord.outputs["Generated"], sep.inputs[0])
    L.new(sep.outputs["Z"], rampa.inputs["Value"])
    L.new(rampa.outputs["Result"], vol.inputs["Density"])
    L.new(vol.outputs["Volume"], saida.inputs["Volume"])
    return m


def montar_nevoas(sc, nevoas):
    col = _limpar_colecao("Criador_Nevoa")
    for m in [m for m in bpy.data.materials if m.name.startswith("Criador_Nevoa") and m.users == 0]:
        bpy.data.materials.remove(m)
    if not nevoas:
        return 0
    if col is None:
        col = colecao("Criador_Nevoa", sc.collection)
    for nv in nevoas:
        c = nv.get("centro", [0, 0, 0])
        t = nv.get("tamanho", [40, 40])
        if not isinstance(t, (list, tuple)):
            t = [t, t]
        h = max(float(nv.get("altura", 3)), 0.1)
        x, y = float(t[0]) / 2, float(t[1]) / 2
        verts = [(-x, -y, 0), (x, -y, 0), (x, y, 0), (-x, y, 0), (-x, -y, h), (x, -y, h), (x, y, h), (-x, y, h)]
        faces = [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)]
        me = bpy.data.meshes.new("Criador_Nevoa")
        me.from_pydata(verts, [], faces)
        me.materials.append(_material_nevoa(nv.get("cor", "#dfe6ec"), max(0.0, min(float(nv.get("densidade", 0.4)), 1.0)) * 0.09))
        o = bpy.data.objects.new("Criador_Nevoa_%s" % nv.get("id", ""), me)
        o.location = c
        o.display_type = "WIRE"
        o.visible_shadow = False
        col.objects.link(o)
    return len(nevoas)


def molhar_materiais(quanto):
    """Chão e objetos molhados: menos ásperos e um pouco mais escuros. Guarda o valor de antes para poder voltar."""
    n = 0
    for m in bpy.data.materials:
        if m.name.startswith("Criador_") or m.node_tree is None:
            continue
        bsdf = next((x for x in m.node_tree.nodes if x.type == "BSDF_PRINCIPLED"), None)
        if bsdf is None:
            continue
        r = bsdf.inputs["Roughness"]
        if "criador_aspero" not in m:
            if quanto <= 0 or r.is_linked:
                continue
            m["criador_aspero"] = r.default_value
            cor = bsdf.inputs["Base Color"]
            if not cor.is_linked:
                m["criador_cor"] = list(cor.default_value)
        r.default_value = max(float(m["criador_aspero"]) * (1.0 - 0.82 * quanto), 0.06)
        if "criador_cor" in m:
            c = list(m["criador_cor"])
            k = 1.0 - 0.3 * quanto
            bsdf.inputs["Base Color"].default_value = (c[0] * k, c[1] * k, c[2] * k, c[3])
        n += 1
    return n


def montar_neblina(sc, visao, cor):
    """Ar esbranquiçado até `visao` metros: uma caixa de volume que cobre a cena inteira (0 = sem neblina)."""
    col = _limpar_colecao("Criador_Neblina")
    for m in [m for m in bpy.data.materials if m.name.startswith("Criador_Neblina") and m.users == 0]:
        bpy.data.materials.remove(m)
    if visao <= 0:
        return
    if col is None:
        col = colecao("Criador_Neblina", sc.collection)
    ps = [o.matrix_world.translation for o in sc.objects if o.get("criador_id") or o.type == "CAMERA"] or [Vector((0, 0, 0))]
    lo = Vector((min(p.x for p in ps), min(p.y for p in ps), min(p.z for p in ps)))
    hi = Vector((max(p.x for p in ps), max(p.y for p in ps), max(p.z for p in ps)))
    folga = min(max(visao * 2.0, 150.0), 1500.0)
    x, y = (hi.x - lo.x) / 2 + folga, (hi.y - lo.y) / 2 + folga
    z0, z1 = lo.z - 30.0, hi.z + 150.0
    verts = [(-x, -y, z0), (x, -y, z0), (x, y, z0), (-x, y, z0), (-x, -y, z1), (x, -y, z1), (x, y, z1), (-x, y, z1)]
    faces = [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)]
    me = bpy.data.meshes.new("Criador_Neblina")
    me.from_pydata(verts, [], faces)
    m = bpy.data.materials.new("Criador_Neblina")
    m.use_nodes = True
    N, L = m.node_tree.nodes, m.node_tree.links
    for n in list(N):
        if n.type != "OUTPUT_MATERIAL":
            N.remove(n)
    saida = next(n for n in N if n.type == "OUTPUT_MATERIAL")
    ar = N.new("ShaderNodeVolumeScatter")
    # a cor do ar é clara (quem escurece é a pouca luz da cena)
    cn = _cor_hex(cor)
    mais = max(max(cn), 1e-3)
    ar.inputs["Color"].default_value = (cn[0] / mais * 0.9, cn[1] / mais * 0.9, cn[2] / mais * 0.9, 1)
    ar.inputs["Density"].default_value = 2.0 / visao
    L.new(ar.outputs[0], saida.inputs["Volume"])
    me.materials.append(m)
    o = bpy.data.objects.new("Criador_Neblina", me)
    o.location = ((lo.x + hi.x) / 2, (lo.y + hi.y) / 2, 0)
    o.display_type = "BOUNDS"
    o.visible_shadow = False
    o.hide_select = True
    col.objects.link(o)
    try:
        sc.eevee.volumetric_end = max(100.0, visao * 2.0)
    except Exception:
        pass


# ------------------------------------------------------------ luzes de trás do carro: freio, ré e lanterna (igual a lanternas.rs)

LANTERNA_PALAVRAS = {"car", "truck", "van", "bus", "taxi", "pickup", "sedan", "jeep", "ambulance", "suv", "lorry", "hatchback", "coupe", "minivan",
                     "convertible", "limousine", "hearse", "carro", "caminhao", "caminhão", "caminhonete", "onibus", "ônibus", "viatura"}
LANTERNA_FORA = {"jet", "railbus", "goods", "guard", "rail", "train", "tram", "cable", "hand", "mine", "helicopter", "air", "trailer", "hover", "toy", "bumper", "freight", "walker"}
LANTERNA_FRACA, LANTERNA_FORCA = 0.25, (6.0, 8.0)


def _triangulos_do_glb(caminho):
    """Triângulos do modelo no espaço dele (eixos do glTF), com a cor de cada ponto: [((x,y,z),)*3, (cor,)*3]."""
    import struct
    with open(caminho, "rb") as f:
        b = f.read()
    if b[:4] != b"glTF":
        return []
    n = struct.unpack("<I", b[12:16])[0]
    j, dados = json.loads(b[20:20 + n]), b[20 + n + 8:]

    def ler(i):
        a = j["accessors"][i]
        v = j["bufferViews"][a["bufferView"]]
        c = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}[a["type"]]
        t = {5126: "f", 5121: "B", 5123: "H", 5125: "I", 5120: "b", 5122: "h"}[a["componentType"]]
        o, passo = v.get("byteOffset", 0) + a.get("byteOffset", 0), v.get("byteStride") or struct.calcsize(t) * c
        k = {"B": 255.0, "H": 65535.0}.get(t, 1.0) if a.get("normalized") else 1
        le = struct.Struct("<%d%s" % (c, t))
        return [le.unpack_from(dados, o + q * passo) if k == 1 else tuple(x / k for x in le.unpack_from(dados, o + q * passo)) for q in range(a["count"])]

    saida = []

    def andar(i, pai):
        x = j["nodes"][i]
        if "matrix" in x:
            q = x["matrix"]
            m = Matrix([[q[c * 4 + r] for c in range(4)] for r in range(4)])
        else:
            r = x.get("rotation", [0, 0, 0, 1])
            m = Matrix.LocRotScale(Vector(x.get("translation", (0, 0, 0))), Quaternion((r[3], r[0], r[1], r[2])), Vector(x.get("scale", (1, 1, 1))))
        m = pai @ m
        for pr in j["meshes"][x["mesh"]]["primitives"] if "mesh" in x else []:
            if pr.get("mode", 4) != 4:
                continue
            ps = [m @ Vector(v) for v in ler(pr["attributes"]["POSITION"])]
            mat = j["materials"][pr["material"]] if "material" in pr else {}
            bc = (mat.get("pbrMetallicRoughness") or {}).get("baseColorFactor", (1, 1, 1, 1))
            cs = ler(pr["attributes"]["COLOR_0"]) if "COLOR_0" in pr["attributes"] else [(1, 1, 1)] * len(ps)
            cs = [tuple(c[k] * bc[k] for k in range(3)) for c in cs]
            idx = [v[0] for v in ler(pr["indices"])] if "indices" in pr else list(range(len(ps)))
            for t in range(0, len(idx) - 2, 3):
                q = idx[t:t + 3]
                saida.append((tuple(ps[k] for k in q), tuple(cs[k] for k in q)))
        for f in x.get("children", []):
            andar(f, m)

    for r in j["scenes"][j.get("scene", 0)]["nodes"]:
        andar(r, Matrix.Identity(4))
    return saida


def lanternas_do_modelo(caminho, modelo, nome):
    """As luzes de trás: {"vermelha": [triângulos], "re": [triângulos], "pontos": de onde sai cada clarão}, no espaço do modelo (eixos do glTF, a
    traseira é -Z), ou None. Pinta as lanternas que o modelo já tem (a cor vermelha que só existe na traseira); carro sem
    lanterna pintada ganha duas, encostadas na lataria."""
    palavras = set(re.split(r"[\W\d_]+", ("%s %s" % (modelo, nome)).lower()))
    tris = [] if palavras & LANTERNA_FORA else _triangulos_do_glb(caminho)
    if not tris:
        return None
    pts = [p for t in tris for p in t[0]]
    mn, mx = [min(p[i] for p in pts) for i in range(3)], [max(p[i] for p in pts) for i in range(3)]
    fundo = mn[2] + 0.15 * (mx[2] - mn[2])
    teto = mn[1] + 0.7 * (mx[1] - mn[1])  # bandeirinha e luz de cima não são lanterna
    grupos = {}
    for t, cs in tris:
        for p, (r, g, b) in zip(t, cs):
            # vermelho, ou vermelho desbotado (o âmbar do pisca tem muito mais verde que azul)
            if r > 0.12 and (max(g, b) < 0.4 * r or (g < 0.6 * r and b < 0.65 * r and g < 1.3 * b)):
                grupos.setdefault(tuple(int(math.floor(x * 48 + 0.5)) for x in (r, g, b)), []).append(p)

    def pequena(ps):
        """Cabe numa lanterna de cada lado (as faixas da ambulância não cabem)."""
        for s in (1, -1):
            l = [p for p in ps if p[0] * s > 0.02]
            if l and (max(p[0] for p in l) - min(p[0] for p in l)) * (max(p[1] for p in l) - min(p[1] for p in l)) > 0.25:
                return False
        return True

    lado_de = lambda ts, s: [p for t in ts for p in t if p.x * s > 0.02]
    vermelha = []
    # primeiro a cor que só existe na traseira; depois a que também aparece noutro lugar (friso, emblema)
    for parte in (0.8, 0.3) if palavras & LANTERNA_PALAVRAS else (0.8,):
        boas = {k for k, ps in grupos.items() if sum(p[2] < fundo for p in ps) >= parte * len(ps) and pequena([p for p in ps if p[2] < fundo])}
        vermelha = [t for t, cs in tris if all(tuple(int(math.floor(x * 48 + 0.5)) for x in c) in boas and p[2] < fundo and p[1] < teto for p, c in zip(t, cs))]
        if min(len(lado_de(vermelha, s)) for s in (1, -1)) >= 3:
            break

    def traseira(x, y):
        """z da lataria vista de trás no ponto (x, y)."""
        melhor = None
        for (a, b, c), _ in tris:
            d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y)
            if abs(d) < 1e-9:
                continue
            u = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / d
            v = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / d
            if u < 0 or v < 0 or u + v > 1:
                continue
            z = u * a.z + v * b.z + (1 - u - v) * c.z
            if melhor is None or z < melhor:
                melhor = z
        return melhor

    def placa(x0, x1, y0, y1, folga, z_padrao=None):
        """Retângulo encostado na lataria, virado para trás."""
        zs = [traseira(x, y) for x, y in ((x0, y0), (x1, y0), (x1, y1), (x0, y1))]
        if z_padrao is not None:
            zs = [min(z_padrao, z) if z is not None else z_padrao for z in zs]
        if None in zs or max(zs) - min(zs) > 0.25 or max(zs) > fundo:
            return []
        q = [Vector((x, y, z - folga)) for (x, y), z in zip(((x0, y0), (x1, y0), (x1, y1), (x0, y1)), zs)]
        return [(q[0], q[2], q[1]), (q[0], q[3], q[2])]

    lados = [lado_de(vermelha, s) for s in (1, -1)]
    caixas = []
    if all(len(l) >= 3 for l in lados):
        caixas = [[(min(p[i] for p in l), max(p[i] for p in l)) for i in range(3)] for l in lados]
        # um tiquinho para fora, para não brigar com a lanterna apagada que está embaixo
        fora = []
        for a, b, c in vermelha:
            n = (b - a).cross(c - a)
            if n.length > 1e-12:
                n = n.normalized() * 0.009
                fora.append((a + n, b + n, c + n))
        vermelha = fora
    else:
        if not palavras & LANTERNA_PALAVRAS:
            return None
        larg, alt = mx[0] - mn[0], mx[1] - mn[1]
        meio = (mn[0] + mx[0]) / 2
        vermelha = []
        for k in (0.42, 0.36, 0.48, 0.30):
            y = mn[1] + min(k * alt, k * 2.4)
            placas = [placa(*sorted((meio + s * 0.30 * larg, meio + s * 0.40 * larg)), y - 0.05, y + 0.05, 0.012) for s in (1, -1)]
            if all(placas):
                vermelha = placas[0] + placas[1]
                caixas = [[(min(p[i] for t in q for p in t), max(p[i] for t in q for p in t)) for i in range(3)] for q in placas]
                break
        if not vermelha:
            return None
    branca = []
    for (x0, x1), (y0, y1), (z0, _) in caixas:
        # a luz de ré ocupa a parte de dentro da lanterna
        l = max(0.05, min(0.14, 0.35 * (x1 - x0)))
        a, b = (x0, x0 + l) if x0 + x1 > 0 else (x1 - l, x1)
        y, h = (y0 + y1) / 2, max(0.025, min(0.06, 0.3 * (y1 - y0)))
        branca += placa(a, b, y - h, y + h, 0.02, z0 + 0.1)
    pontos = [Vector(((x0 + x1) / 2, (y0 + y1) / 2, z0 - 0.2)) for (x0, x1), (y0, y1), (z0, _) in caixas]
    return {"vermelha": vermelha, "re": branca, "pontos": pontos}


def _material_luz_de_tras(qual):
    """Emissão com a força no alfa da cor do objeto (0 = transparente): cada carro acende sozinho, quadro a quadro."""
    nome = "Criador_Luz_de_Tras_%d" % qual
    m = bpy.data.materials.get(nome)
    if m is not None:
        return m
    m = bpy.data.materials.new(nome)
    m.use_nodes = True
    m.use_backface_culling = False
    K = _Contas(m)
    for n in [n for n in K.N if n.type != "OUTPUT_MATERIAL"]:
        K.N.remove(n)
    saida = next(n for n in K.N if n.type == "OUTPUT_MATERIAL")
    s = K.no("ShaderNodeObjectInfo").outputs["Alpha"]
    e = K.no("ShaderNodeEmission")
    e.inputs["Color"].default_value = ((1.0, 0.008, 0.004, 1), (0.9, 0.95, 1.0, 1))[qual]
    K.L.new(K.soma(0.3, K.vezes((1.5, 2.6)[qual], K.conta("POWER", s, 1.5))), e.inputs["Strength"])
    mix = K.no("ShaderNodeMixShader")
    K.L.new(K.conta("GREATER_THAN", s, 0.01), mix.inputs[0])
    K.L.new(K.no("ShaderNodeBsdfTransparent").outputs[0], mix.inputs[1])
    K.L.new(e.outputs[0], mix.inputs[2])
    K.L.new(mix.outputs[0], saida.inputs["Surface"])
    return m


def montar_lanternas(sc, cj, fps):
    """Luzes de trás dos veículos (lanterna com os faróis ligados, freio e ré), como `lanternas::acender` no Criador. São
    filhas da peça: se o carro anda num plano, `_partes_do_carro` as balança junto com a carroceria."""
    col = _limpar_colecao("Criador_Lanternas")
    planos = cj.get("planos") or []
    n = 0
    for p in (cj.get("mundo") or {}).get("pecas") or []:
        if p.get("oculta") or not eh_veiculo(p.get("modelo", ""), p.get("nome", "")):
            continue
        luz = p.get("luz") if isinstance(p.get("luz"), dict) else {}
        base = LANTERNA_FRACA if luz.get("como") == "farol" and luz.get("ligada", True) else 0.0
        # a força em cada quadro do vídeo
        forcas, anda = [], False
        for pl in planos:
            conta = any(a["peca"] == p["id"] and len(a.get("trilha") or []) >= 2 for a in pl.get("acoes", []))
            anda = anda or conta
            for f in range(max(1, int(round(pl["segundos"] * fps)))):
                s = sinais_do_carro(pl, p, f / fps) if conta else (0.0, 0.0)
                forcas.append((max(s[0], base), s[1]))
        if not anda:
            forcas = [(base, 0.0)]
        if not any(a or b for a, b in forcas):
            continue
        try:
            l = lanternas_do_modelo(p["arquivo"], p.get("modelo", ""), p.get("nome", ""))
        except Exception as e:
            print("lanternas de %s: %s" % (p.get("nome"), e))
            l = None
        if l is None:
            continue
        if col is None:
            col = colecao("Criador_Lanternas", sc.collection)
        m, pai = matriz_da_peca(p), _objeto_da_peca(sc, p)
        para_blender = lambda v: Vector((v.x, -v.z, v.y))
        for qual, tris in enumerate((l["vermelha"], l["re"])):
            if not tris or not any(f[qual] for f in forcas):
                continue
            me = bpy.data.meshes.new("Criador_Luz_de_Tras")
            me.from_pydata([para_blender(v) for t in tris for v in t], [], [(i, i + 1, i + 2) for i in range(0, 3 * len(tris), 3)])
            me.materials.append(_material_luz_de_tras(qual))
            placa = bpy.data.objects.new("Criador_%s_%s" % (("Freio", "Re")[qual], p["id"]), me)
            placa.visible_shadow = False
            placa.matrix_basis = m
            d = bpy.data.lights.new(placa.name + "_luz", "POINT")
            d.color = ((1.0, 0.0137, 0.0048), (0.89, 0.93, 1.0))[qual]
            d.shadow_soft_size = 0.1
            d.use_shadow = False
            d.use_custom_distance, d.cutoff_distance = True, 7.0
            claroes = [bpy.data.objects.new(d.name, d) for _ in l["pontos"]]
            for o, q in zip(claroes, l["pontos"]):
                o.matrix_basis = m @ Matrix.Translation(para_blender(q))
            for o in [placa] + claroes:
                o["criador_luz"] = p["id"]
                col.objects.link(o)
                _prender_na_peca(o, pai, m)
            vs = [f[qual] for f in forcas]
            for i, v in enumerate(vs):
                placa.color = (1, 1, 1, v)
                d.energy = LANTERNA_FORCA[qual] * v
                # só os quadros em que a força muda
                if len(vs) > 1 and (i in (0, len(vs) - 1) or vs[i - 1] != v or vs[i + 1] != v):
                    placa.keyframe_insert("color", frame=i + 1)
                    d.keyframe_insert("energy", frame=i + 1)
        n += 1
    return n


def montar_ambiente(cj, sc):
    """Clima (céu, sol, neblina, exposição, chuva, molhado), luzes postas e caixas de névoa."""
    mundo = cj.get("mundo") or {}
    resumo = {"luzes": montar_luzes(sc, mundo.get("luzes") or []), "nevoas": montar_nevoas(sc, mundo.get("nevoas") or []),
              "luzes_das_pecas": montar_luzes_das_pecas(sc, mundo.get("pecas") or [], float(cj.get("fps", 30)) or 30.0)}
    resumo["lanternas"] = montar_lanternas(sc, cj, float(cj.get("fps", 30)) or 30.0)
    c = clima_da_cena(cj)
    if c is None:
        # a cena não mexe no clima: desfaz o que um clima anterior tenha posto
        if sc.get("criador_clima"):
            sol = bpy.data.objects.get("Criador_Sol_Clima")
            if sol is not None:
                bpy.data.objects.remove(sol, do_unlink=True)
            for o in sc.objects:
                if o.get("criador_escondido_pelo_clima"):
                    o.hide_render = False
                    o.hide_viewport = False
                    del o["criador_escondido_pelo_clima"]
            antes = bpy.data.worlds.get(sc.get("criador_mundo_antes", ""))
            if antes is not None:
                sc.world = antes
            sc["criador_exposicao_base"] = 0.0
            sc.view_settings.exposure = 0.0
            molhar_materiais(0.0)
            nevar_materiais(0.0)
            montar_vento(sc, mundo.get("pecas") or [], None, float(cj.get("fps", 30)) or 30.0)
            montar_neblina(sc, 0.0, "#ffffff")
            sc["criador_chuva"] = 0.0
            del sc["criador_clima"]
        return resumo
    sc["criador_clima"] = c["nome"]
    # sol do clima; os outros sóis da cena (os da Yala) ficam escondidos enquanto houver clima
    for o in sc.objects:
        if o.type == "LIGHT" and o.data.type == "SUN" and o.name != "Criador_Sol_Clima" and not o.hide_render:
            o.hide_render = True
            o.hide_viewport = True
            o["criador_escondido_pelo_clima"] = True
    sol = bpy.data.objects.get("Criador_Sol_Clima")
    if sol is None:
        sol = bpy.data.objects.new("Criador_Sol_Clima", bpy.data.lights.new("Criador_Sol_Clima", "SUN"))
        sc.collection.objects.link(sol)
    elif sol.name not in sc.objects:
        sc.collection.objects.link(sol)
    sol.data.color = _cor_hex(c["sol_cor"])
    # 9000 lux no Criador = força 3,5 no Blender (o sol de sempre da ponte)
    sol.data.energy = float(c["sol_forca"]) / 9000.0 * 3.5
    sol.data.angle = math.radians(2.0)
    alt, dire = math.radians(float(c["sol_altura"])), math.radians(float(c["sol_direcao"]))
    lugar = Vector((math.sin(dire) * math.cos(alt), -math.cos(dire) * math.cos(alt), math.sin(alt)))
    sol.location = lugar * 80.0
    sol.rotation_euler = (-lugar).to_track_quat("-Z", "Y").to_euler()
    # céu: um mundo próprio (o da cena fica guardado para voltar)
    w = bpy.data.worlds.get("Criador_Clima")
    if w is None:
        w = bpy.data.worlds.new("Criador_Clima")
    w.use_nodes = True
    if sc.world is not None and sc.world.name != "Criador_Clima":
        sc["criador_mundo_antes"] = sc.world.name
    sc.world = w
    N, L = w.node_tree.nodes, w.node_tree.links
    bg = next((n for n in N if n.type == "BACKGROUND" and n.name != "Criador_Ambiente"), None)
    saida = next((n for n in N if n.type == "OUTPUT_WORLD"), None)
    if bg is not None and saida is not None:
        # a câmera vê a cor do céu; a cena é iluminada pela luz do ambiente (cor e força próprias, como no Criador).
        # Com um nó só, céu escuro (chuva forte, noite) deixava a cena inteira preta.
        entrada = bg.inputs["Color"]
        mix = next((n for n in N if n.type == "MIX" and n.name == "Criador_Branco"), None)
        cor = (*_cor_hex(c["ceu"]), 1)
        if mix is not None:
            next(s for s in mix.inputs if s.identifier == "A_Color").default_value = cor
        else:
            entrada.default_value = cor
        bg.inputs["Strength"].default_value = 1.0
        w["criador_forca"] = 1.0
        amb = N.get("Criador_Ambiente")
        if amb is None:
            amb = N.new("ShaderNodeBackground")
            amb.name = "Criador_Ambiente"
            caminho = N.new("ShaderNodeLightPath")
            junta = N.new("ShaderNodeMixShader")
            junta.name = "Criador_Ceu_ou_Luz"
            L.new(caminho.outputs["Is Camera Ray"], junta.inputs[0])
            L.new(amb.outputs[0], junta.inputs[1])
            L.new(bg.outputs[0], junta.inputs[2])
            L.new(junta.outputs[0], saida.inputs["Surface"])
        amb.inputs["Color"].default_value = (*_cor_hex(c["ambiente_cor"]), 1)
        # luz do ambiente 600 no Criador = força 0,8 de luz branca no Blender
        amb.inputs["Strength"].default_value = float(c["ambiente"]) / 600.0 * 0.8
    # neblina ao longe: uma caixa grande de ar em volta da cena (volume no "mundo" deixava o render preto)
    vol = next((n for n in N if n.type == "VOLUME_SCATTER"), None)
    if vol is not None:
        N.remove(vol)
    montar_neblina(sc, float(c["neblina"]), c["neblina_cor"])
    sc["criador_exposicao_base"] = float(c["exposicao"])
    sc.view_settings.exposure = float(c["exposicao"])
    resumo["molhados"] = molhar_materiais(max(0.0, min(float(c["molhado"]), 1.0)))
    resumo["nevados"] = nevar_materiais(max(0.0, min(float(c.get("neve_chao", 0.0)), 1.0)))
    resumo["vento"] = montar_vento(sc, mundo.get("pecas") or [], c, float(cj.get("fps", 30)) or 30.0)
    if float(c["molhado"]) > 0.3:
        try:
            sc.eevee.use_raytracing = True
        except Exception:
            pass
    # a chuva é montada depois dos planos (precisa saber onde ficam as câmeras)
    sc["criador_chuva"] = float(c["chuva"])
    resumo["clima"] = c["nome"]
    return resumo


def luz_basica(sc):
    # as luzes postas no Criador (poste, loja, farol) não contam: sem sol nenhum, a cena ganha o básico
    if any(o.type == "LIGHT" and not o.get("criador_luz") for o in sc.objects):
        return
    sol = bpy.data.lights.new("Criador_Sol", "SUN")
    sol.energy = 3.0
    o = bpy.data.objects.new("Criador_Sol", sol)
    o.rotation_euler = (math.radians(50), 0, math.radians(30))
    sc.collection.objects.link(o)
    if sc.world is None:
        w = bpy.data.worlds.new("Criador_Ceu")
        w.color = (0.55, 0.65, 0.75)
        if w.node_tree is None:
            try:
                w.use_nodes = True
            except Exception:
                pass
        if w.node_tree is not None:
            for n in w.node_tree.nodes:
                if n.type == "BACKGROUND":
                    n.inputs[0].default_value = (0.55, 0.65, 0.75, 1.0)
                    n.inputs[1].default_value = 1.0
        sc.world = w


def renderizar_previa(sc, caminho, camera, lente):
    """Foto rápida do mesmo ângulo da janela do Criador, para comparar."""
    x, y, z, ax, ay, az = camera
    dados = bpy.data.cameras.new("Criador_Previa")
    dados.lens = lente
    cam = bpy.data.objects.new("Criador_Previa", dados)
    sc.collection.objects.link(cam)
    chuva = bpy.data.objects.get("Criador_Chuva")
    if chuva is not None and not any(o.type == "CAMERA" and o is not cam for o in sc.objects):
        chuva.location.x, chuva.location.y = x, y
    cam.location = (x, y, z)
    direcao = Vector((ax - x, ay - y, az - z))
    cam.rotation_euler = direcao.to_track_quat("-Z", "Y").to_euler()
    antes = (sc.camera, sc.render.resolution_x, sc.render.resolution_y, sc.render.resolution_percentage,
             sc.render.filepath, sc.render.image_settings.file_format)
    try:
        sc.camera = cam
        sc.render.resolution_x, sc.render.resolution_y, sc.render.resolution_percentage = 960, 540, 100
        sc.render.image_settings.file_format = "PNG"
        sc.render.filepath = caminho
        bpy.ops.render.render(write_still=True, scene=sc.name)
    finally:
        (sc.camera, sc.render.resolution_x, sc.render.resolution_y, sc.render.resolution_percentage,
         sc.render.filepath, sc.render.image_settings.file_format) = antes
        bpy.data.objects.remove(cam, do_unlink=True)
        bpy.data.cameras.remove(dados)


# ============================================================ modelar com a sand3d (programa → GLB)

UNIDADES = {"mm": 0.001, "cm": 0.01, "m": 1.0}


def _erro_do_programa(programa):
    """Mensagem curta: a linha do programa onde deu erro e o que a sand3d disse."""
    import traceback
    tipo, valor, tb = sys.exc_info()
    linhas = [f for f in traceback.extract_tb(tb) if os.path.abspath(f.filename) == os.path.abspath(programa)]
    onde = ("linha %d: %s\n" % (linhas[-1].lineno, (linhas[-1].line or "").strip())) if linhas else ""
    return "%s%s: %s" % (onde, tipo.__name__, valor)


def _foto_do_modelo(caminho, lado=512):
    """Foto 3/4 de frente (o modelo olha para -Y), com o modelo inteiro no quadro."""
    sc = bpy.context.scene
    objs = [o for o in sc.objects if o.type == "MESH" and o.visible_get()]
    if not objs:
        return None
    pts = [o.matrix_world @ Vector(c) for o in objs for c in o.bound_box]
    lo = Vector((min(p.x for p in pts), min(p.y for p in pts), min(p.z for p in pts)))
    hi = Vector((max(p.x for p in pts), max(p.y for p in pts), max(p.z for p in pts)))
    centro, raio = (lo + hi) / 2, max((hi - lo).length / 2, 1e-6)
    dados = bpy.data.cameras.new("Criador_Foto")
    dados.lens = 50
    dados.clip_start, dados.clip_end = raio * 0.01, raio * 100
    cam = bpy.data.objects.new("Criador_Foto", dados)
    sc.collection.objects.link(cam)
    direcao = Vector((0.55, -1.0, 0.6)).normalized()
    # distância para caber: meio ângulo da lente de 50 mm em sensor de 36 mm ≈ 19,8°
    cam.location = centro + direcao * (raio / math.sin(math.radians(19.0)))
    cam.rotation_euler = (centro - cam.location).to_track_quat("-Z", "Y").to_euler()
    sol = bpy.data.objects.new("Criador_Sol", bpy.data.lights.new("Criador_Sol", "SUN"))
    sol.data.energy = 3.5
    sol.rotation_euler = (math.radians(50), 0, math.radians(30))
    sc.collection.objects.link(sol)
    if sc.world is None:
        sc.world = bpy.data.worlds.new("Criador_Ceu")
    sc.world.use_nodes = True
    bg = next((n for n in sc.world.node_tree.nodes if n.type == "BACKGROUND"), None)
    if bg is not None:
        bg.inputs["Color"].default_value = (0.62, 0.68, 0.75, 1)
        bg.inputs["Strength"].default_value = 0.9
    for motor in ("BLENDER_EEVEE", "BLENDER_EEVEE_NEXT", "BLENDER_WORKBENCH"):
        try:
            sc.render.engine = motor
            break
        except TypeError:
            continue
    sc.camera = cam
    sc.render.resolution_x = sc.render.resolution_y = lado
    sc.render.resolution_percentage = 100
    sc.render.image_settings.file_format = "PNG"
    sc.render.filepath = caminho
    bpy.ops.render.render(write_still=True)
    return caminho


def modelar(programa, saida, imagem=None, chamar=None):
    """Roda um programa sand3d e exporta o resultado em GLB (metros), com foto e medidas."""
    pasta = os.path.join(os.path.dirname(os.path.abspath(__file__)), "vendor")
    if pasta not in sys.path:
        sys.path.insert(0, pasta)
    import sand3d as s3d
    s3d.empty_scene()
    with open(programa, encoding="utf-8") as f:
        fonte = f.read()
    ns = {"__name__": "__criador__", "__file__": programa, "s3d": s3d}
    try:
        exec(compile(fonte, programa, "exec"), ns)
        if chamar:
            raiz = eval(compile(chamar, programa + " (chamar)", "eval"), ns)
        elif ns.get("resultado") is not None:
            raiz = ns["resultado"]
        else:
            import inspect
            funcoes = [v for v in ns.values() if inspect.isfunction(v) and v.__module__ == "__criador__"
                       and v.__code__.co_filename == programa
                       and all(p.default is not p.empty or p.kind in (p.VAR_POSITIONAL, p.VAR_KEYWORD)
                               for p in inspect.signature(v).parameters.values())]
            if not funcoes:
                raise RuntimeError("o programa não tem função sem parâmetros obrigatórios para chamar; "
                                   "defina 'resultado = ...' ou mande 'chamar'")
            principal_fn = max(funcoes, key=lambda fn: fn.__code__.co_firstlineno)
            raiz = principal_fn()
        if raiz is None:
            raise RuntimeError("a função não devolveu nada (falta 'return')")
        os.makedirs(os.path.dirname(os.path.abspath(saida)), exist_ok=True)
        s3d.export(raiz, saida)
    except Exception:
        raise RuntimeError(_erro_do_programa(programa)) from None
    unidade = s3d.units() or "mm"
    fator = UNIDADES.get(unidade, 0.001)
    sc = bpy.context.scene
    malhas = [o for o in sc.objects if o.type == "MESH"]
    tri = 0
    dg = bpy.context.evaluated_depsgraph_get()
    for o in malhas:
        me = o.evaluated_get(dg).to_mesh()
        me.calc_loop_triangles()
        tri += len(me.loop_triangles)
        o.evaluated_get(dg).to_mesh_clear()
    pts = [o.matrix_world @ Vector(c) for o in malhas for c in o.bound_box]
    tamanho = [r3((max(p[i] for p in pts) - min(p[i] for p in pts)) * fator) for i in range(3)] if pts else [0, 0, 0]
    foto = None
    if imagem:
        try:
            foto = _foto_do_modelo(imagem)
        except Exception as e:
            avisar(aviso="não consegui tirar a foto: %s" % e)
    avisar(fim="modelar", saida=saida, imagem=foto, unidade=unidade, tamanho_m=tamanho, triangulos=tri,
           partes=sorted(o.name for o in malhas)[:80], sand3d=s3d.__version__)


# ============================================================ rosto e movimentos (kits do THEIR RETURN)

def _kits(pasta):
    """Põe os kits de rosto, de movimentos e da Júlia no caminho do Python e devolve (rosto_kit, movimentos_kit, movimentos)."""
    for sub in ("rosto", "movimentos", "julia"):
        p = os.path.join(pasta, sub)
        if os.path.isdir(p) and p not in sys.path:
            sys.path.insert(0, p)
    import rosto_kit
    import movimentos_kit
    import movimentos
    try:
        import movimentos_julia  # noqa: F401  (os 18 da Júlia entram na mesma biblioteca)
    except ImportError:
        pass
    return rosto_kit, movimentos_kit, movimentos


def lista_de_movimentos(movimentos):
    """O que o Criador precisa saber de cada movimento: grupo, duração em segundos, se repete e a expressão que combina."""
    base = 24.0
    return [{"nome": n, "acao": "MV_" + n, "grupo": m.get("grupo", ""), "segundos": round(m["quadros"] / base, 3),
             "loop": bool(m.get("loop")), "expressao": m.get("expressao", ""), "nota": m.get("nota", "")}
            for n, m in movimentos.BIBLIOTECA.items()]


def preparar_personagem(entrada, saida, kits, lista=None, objeto=None):
    """Instala o rosto (51 controles) e os movimentos (MV_...) num personagem e exporta um GLB com tudo.
    entrada: um .glb/.gltf (importado aqui) ou o .blend aberto (ex.: julia.blend, que já tem rosto e movimentos)."""
    rk, mk, movimentos = _kits(kits)
    sc = bpy.context.scene
    if entrada.lower().endswith((".glb", ".gltf")):
        for o in list(bpy.data.objects):
            bpy.data.objects.remove(o)
        bpy.ops.import_scene.gltf(filepath=entrada)
    arms = [o for o in sc.objects if o.type == "ARMATURE"]
    arm = bpy.data.objects.get(objeto) if objeto else None
    if arm is None:
        arm = next((a for a in arms if any(x.name.startswith("MV_") for x in bpy.data.actions)), None) or (arms[0] if arms else None)
    if arm is None:
        raise RuntimeError("o arquivo não tem esqueleto")
    raiz = arm
    while raiz.parent is not None:
        raiz = raiz.parent
    # as ações que já vieram (Idle/Walk/Run do Polyfork) ficam guardadas; a pose volta ao descanso
    for a in bpy.data.actions:
        a.use_fake_user = True
    if arm.animation_data:
        arm.animation_data.action = None
        for t in list(arm.animation_data.nla_tracks):
            arm.animation_data.nla_tracks.remove(t)
    for pb in arm.pose.bones:
        pb.rotation_mode = "QUATERNION"
        pb.rotation_quaternion = (1, 0, 0, 0)
        pb.location = (0, 0, 0)
        pb.scale = (1, 1, 1)
    bpy.context.view_layer.update()
    tem_rosto = any(o.type == "MESH" and o.data.shape_keys and "Boca_Abrir" in o.data.shape_keys.key_blocks
                    for o in arm.children_recursive)
    if not tem_rosto:
        avisar(etapa="instalando o rosto", total=51)
        rk.instalar(arm)
    tem_mv = sum(1 for a in bpy.data.actions if a.name.startswith("MV_"))
    if tem_mv < len(movimentos.BIBLIOTECA):
        avisar(etapa="criando os movimentos", total=len(movimentos.BIBLIOTECA))
        sc.render.fps, sc.render.fps_base = 24, 1.0   # a biblioteca é a 24 qps; o GLB guarda segundos
        mk.criar_acoes(arm)
    if arm.animation_data:
        arm.animation_data.action = None
    # exporta o personagem: a raiz e o que está pendurado nela e aparece
    vl = bpy.context.view_layer
    for o in vl.objects:
        o.select_set(False)
    objs = [raiz] + [o for o in raiz.children_recursive if o.visible_get() or o.type in ("ARMATURE", "EMPTY")]
    for o in objs:
        try:
            o.select_set(True)
        except RuntimeError:
            pass
    # só a Máscara que esconde as pecinhas do rosto antigo é aplicada (export_apply estragava o esqueleto no Criador)
    for o in objs:
        for md in [m for m in getattr(o, "modifiers", []) if m.type == "MASK"]:
            try:
                with bpy.context.temp_override(object=o, active_object=o):
                    bpy.ops.object.modifier_apply(modifier=md.name)
            except RuntimeError as e:
                avisar(aviso="não apliquei a máscara de %s: %s" % (o.name, e))
    vl.objects.active = arm
    os.makedirs(os.path.dirname(os.path.abspath(saida)), exist_ok=True)
    avisar(etapa="exportando")
    bpy.ops.export_scene.gltf(
        filepath=saida, export_format="GLB", use_selection=True, use_active_scene=True,
        export_apply=False,
        export_animations=True, export_animation_mode="ACTIONS", export_morph=True,
        export_morph_animation=False, export_yup=True, export_cameras=False, export_lights=False,
        # controles do rosto sem "sparse": o leitor de glTF do Criador recusa acessores sem dados
        export_try_sparse_sk=False, export_try_omit_sparse_sk=False)
    if lista:
        with open(lista, "w", encoding="utf-8") as f:
            json.dump({"movimentos": lista_de_movimentos(movimentos)}, f, ensure_ascii=False, indent=1)
    rosto = next((o for o in arm.children_recursive if o.type == "MESH" and o.data.shape_keys
                  and "Boca_Abrir" in o.data.shape_keys.key_blocks), None)
    avisar(fim="preparar", saida=saida, movimentos=sum(1 for a in bpy.data.actions if a.name.startswith("MV_")),
           acoes=len(bpy.data.actions), rosto=rosto.name if rosto else None,
           controles=len(rosto.data.shape_keys.key_blocks) - 1 if rosto else 0)


# ============================================================ linha de comando

def opcoes(argv):
    out, chave = {"_": []}, None
    for a in argv:
        if a.startswith("--"):
            chave = a[2:]
            out[chave] = True
        elif chave:
            out[chave] = a
            chave = None
        else:
            out["_"].append(a)
    return out


def principal(argv):
    op = opcoes(argv)
    cmd = op["_"][0] if op["_"] else "listar"
    try:
        if cmd == "listar":
            avisar(fim="listar", arquivo=bpy.data.filepath, ativa=bpy.context.scene.name,
                   cenas=[{"nome": s.name, "objetos": len(s.objects),
                           "cameras": [o.name for o in s.objects if o.type == "CAMERA"]} for s in bpy.data.scenes])
        elif cmd == "exportar":
            exportar(bpy.context.scene, op["saida"], op["cache"])
        elif cmd == "preparar":
            preparar_personagem(op.get("entrada") if isinstance(op.get("entrada"), str) else bpy.data.filepath, op["saida"],
                                op["kits"], op.get("lista") if isinstance(op.get("lista"), str) else None,
                                op.get("objeto") if isinstance(op.get("objeto"), str) else None)
        elif cmd == "modelar":
            modelar(op["programa"], op["saida"], op.get("imagem") if isinstance(op.get("imagem"), str) else None,
                    op.get("chamar") if isinstance(op.get("chamar"), str) else None)
        elif cmd == "converter":
            converter(op.get("entrada") if isinstance(op.get("entrada"), str) else bpy.data.filepath, op["saida"])
        elif cmd == "importar":
            entrada = bpy.data.filepath
            saida = os.path.abspath(op["saida"])
            if entrada and os.path.abspath(entrada) == saida and not op.get("sobrescrever"):
                raise RuntimeError("a saída é o próprio arquivo de entrada; escolha outro nome (o original nunca é sobrescrito)")
            if not entrada:
                bpy.ops.wm.read_homefile(use_empty=True)
            cj = ler_cena(op["cena"])
            nome_dest = op.get("cena-destino") if isinstance(op.get("cena-destino"), str) else None
            if nome_dest:
                sc = bpy.data.scenes.get(nome_dest) or bpy.data.scenes.new(nome_dest)
            else:
                sc = bpy.context.scene
            global KITS
            KITS = op.get("kits") if isinstance(op.get("kits"), str) else None
            resumo = importar(cj, sc, carregar_poses(op.get("poses") if isinstance(op.get("poses"), str) else None))
            luz_basica(sc)
            quadros = []
            if op.get("renderizar") == "planos" and resumo.get("planos"):
                quadros = renderizar_planos(sc, resumo["planos"], os.path.splitext(saida)[0] + "-planos")
            resumo["quadros"] = quadros
            previa = None
            if isinstance(op.get("previa"), str):
                cam = [float(v) for v in op["camera"].split(",")]
                renderizar_previa(sc, op["previa"], cam, float(op.get("lente", 35)))
                previa = op["previa"]
            os.makedirs(os.path.dirname(saida), exist_ok=True)
            bpy.ops.wm.save_as_mainfile(filepath=saida, copy=True)
            avisar(fim="importar", saida=saida, cena=sc.name, previa=previa, **resumo)
        else:
            raise RuntimeError("comando desconhecido: %s" % cmd)
    except Exception as e:
        import traceback
        avisar(erro=str(e), detalhe=traceback.format_exc()[-1500:])
        sys.exit(1)


# ============================================================ add-on (dentro do Blender)

# ============================================================ ao vivo com o Criador
#
# A cada 0,25 s: manda ao Criador o que foi mexido aqui e pergunta o que mudou lá.
# Cada lado lembra o último estado de cada peça e só manda o que mudou de verdade; o que o Blender
# acabou de mexer não é puxado de volta pelo Criador por 1 s (sem cabo de guerra durante o arraste).

import urllib.request


class _Vivo:
    ativo = False
    endereco = "http://127.0.0.1:7878"
    rev = 0
    cena = None
    poses = None
    ultimo = {}       # id -> (pos, giro, escala) que os dois lados já conhecem
    pendentes = {}    # id -> (pos, giro, escala) mexidos aqui, ainda não mandados
    enviado_em = {}   # id -> hora em que o Blender mandou
    erro = None
    enviadas = 0
    recebidas = 0


def _http(caminho, dados=None, espera=0.6):
    url = _Vivo.endereco.rstrip("/") + caminho
    corpo = json.dumps(dados).encode("utf-8") if dados is not None else None
    req = urllib.request.Request(url, data=corpo, headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=espera) as r:
        return json.loads(r.read().decode("utf-8"))


def _estado_do_objeto(o, p, fichas):
    """Posição, giro e escala de um objeto, nos termos da peça do Criador."""
    loc, rot, esc = o.matrix_world.decompose()
    giro = [r3(math.degrees(a)) for a in rot.to_euler("XYZ")]
    s = esc.x
    xyz = (p.get("blender") or {}).get("escala_xyz")
    if xyz:
        s = esc.x / (xyz[0] or 1.0)
    s = s / ((p.get("esticar") or [1.0])[0] or 1.0)
    f = fichas.get(p.get("ficha") or "")
    if f:
        s = s / (f.get("altura") or 1.0)
    return ([r3(v) for v in loc], giro, r3(s))


def _estado_da_peca(p):
    return ([r3(v) for v in p["pos"]], [r3(v) for v in p.get("giro", [0, 0, 0])], r3(p.get("escala", 1.0)))


def _diferente(a, b):
    if a is None or b is None:
        return True
    (pa, ga, ea), (pb, gb, eb) = a, b
    if any(abs(x - y) > 0.002 for x, y in zip(pa, pb)):
        return True
    if any(abs(((x - y) + 180) % 360 - 180) > 0.1 for x, y in zip(ga, gb)):
        return True
    return abs(ea - eb) > 1e-3


def _sem_lugar(p):
    return {k: v for k, v in p.items() if k not in ("pos", "giro", "escala")}


def vivo_aplicar(sc, cj):
    """Aplica a cena do Criador: se só mudaram lugares, mexe só nesses objetos; senão monta tudo de novo."""
    antes = _Vivo.cena
    novas = {p["id"]: p for p in cj.get("mundo", {}).get("pecas", [])}
    fichas = {f["id"]: f for f in cj.get("elenco", [])}
    velhas = {p["id"]: p for p in (antes or {}).get("mundo", {}).get("pecas", [])}
    so_lugar = (
        antes is not None
        and set(novas) == set(velhas)
        and cj.get("elenco") == antes.get("elenco")
        and all(_sem_lugar(novas[i]) == _sem_lugar(velhas[i]) for i in novas)
    )
    agora = time.time()
    if so_lugar:
        objs = {o.get("criador_id"): o for o in sc.objects if o.get("criador_id")}
        for pid, p in novas.items():
            est = _estado_da_peca(p)
            if not _diferente(est, _estado_da_peca(velhas[pid])):
                continue
            if agora - _Vivo.enviado_em.get(pid, 0) < 1.0:
                continue  # o Blender acabou de mexer nesta: não puxa de volta
            o = objs.get(pid)
            if o is None:
                continue
            q = dict(p)
            f = fichas.get(p.get("ficha") or "")
            if f:
                q["escala"] = p.get("escala", 1.0) * f.get("altura", 1.0)
            o.matrix_world = matriz_da_peca(q)
            _Vivo.ultimo[pid] = est
            _Vivo.recebidas += 1
    else:
        importar(cj, sc, _Vivo.poses, com_planos=False)
        for pid, p in novas.items():
            _Vivo.ultimo[pid] = _estado_da_peca(p)
        _Vivo.recebidas += 1
    _Vivo.cena = cj


def _vivo_vigia(scene, depsgraph):
    """Percebe objetos do Criador mexidos aqui (arrastar, girar, mudar escala)."""
    if not _Vivo.ativo or _Vivo.cena is None:
        return
    pecas = {p["id"]: p for p in _Vivo.cena.get("mundo", {}).get("pecas", [])}
    fichas = {f["id"]: f for f in _Vivo.cena.get("elenco", [])}
    for u in depsgraph.updates:
        if not u.is_updated_transform or not isinstance(u.id, bpy.types.Object):
            continue
        o = u.id.original
        pid = o.get("criador_id")
        if not pid or pid not in pecas:
            continue
        est = _estado_do_objeto(o, pecas[pid], fichas)
        if _diferente(est, _Vivo.ultimo.get(pid)):
            _Vivo.pendentes[pid] = est


def vivo_tique(sc=None):
    """Um passo da ligação: manda o que foi mexido aqui e aplica o que mudou no Criador."""
    sc = sc or bpy.context.scene
    try:
        if _Vivo.pendentes:
            lista = [{"id": k, "pos": v[0], "giro": v[1], "escala": v[2]} for k, v in _Vivo.pendentes.items()]
            _http("/vivo/mudou", {"mudancas": lista, "cena_blender": sc.name})
            agora = time.time()
            for k, v in _Vivo.pendentes.items():
                _Vivo.ultimo[k] = v
                _Vivo.enviado_em[k] = agora
                # a cópia local passa a ter o valor novo (assim a resposta do Criador não parece mudança)
                for p in (_Vivo.cena or {}).get("mundo", {}).get("pecas", []):
                    if p["id"] == k:
                        p["pos"], p["giro"], p["escala"] = list(v[0]), list(v[1]), v[2]
            _Vivo.enviadas += len(lista)
            _Vivo.pendentes.clear()
        r = _http("/vivo/cena?rev=%d" % _Vivo.rev)
        if not r.get("igual") and r.get("cena") is not None:
            if _Vivo.poses is None:
                _Vivo.poses = carregar_poses(r.get("arquivo_poses"))
                global KITS
                KITS = r.get("pasta_kits") or KITS
            vivo_aplicar(sc, r["cena"])
            _Vivo.rev = r.get("rev", 0)
        _Vivo.erro = None
    except Exception as e:
        _Vivo.erro = str(e)[:160]
    return 0.25


def _vivo_timer():
    if not _Vivo.ativo:
        return None
    return vivo_tique()


def vivo_ligar(endereco=None):
    _Vivo.ativo = True
    if endereco:
        _Vivo.endereco = endereco
    _Vivo.rev, _Vivo.cena, _Vivo.poses = 0, None, None
    _Vivo.ultimo, _Vivo.pendentes, _Vivo.enviado_em = {}, {}, {}
    if _vivo_vigia not in bpy.app.handlers.depsgraph_update_post:
        bpy.app.handlers.depsgraph_update_post.append(_vivo_vigia)
    if not bpy.app.timers.is_registered(_vivo_timer):
        bpy.app.timers.register(_vivo_timer, first_interval=0.1)


def vivo_desligar():
    _Vivo.ativo = False
    if _vivo_vigia in bpy.app.handlers.depsgraph_update_post:
        bpy.app.handlers.depsgraph_update_post.remove(_vivo_vigia)
    if bpy.app.timers.is_registered(_vivo_timer):
        bpy.app.timers.unregister(_vivo_timer)


class CRIADOR_OT_ao_vivo(bpy.types.Operator):
    """Liga/desliga: o que mexer no Criador aparece aqui, e o que mexer aqui aparece no Criador"""
    bl_idname = "criador.ao_vivo"
    bl_label = "Ao vivo com o Criador"

    def execute(self, context):
        if _Vivo.ativo:
            vivo_desligar()
            self.report({"INFO"}, "Criador: ao vivo desligado")
        else:
            vivo_ligar(context.window_manager.criador_endereco)
            self.report({"INFO"}, "Criador: ao vivo ligado em " + _Vivo.endereco)
        return {"FINISHED"}


class CRIADOR_OT_importar(bpy.types.Operator):
    """Monta as peças de um arquivo .cena nesta cena (objetos seus só mudam de lugar; nada é apagado)"""
    bl_idname = "criador.importar_cena"
    bl_label = "Importar .cena"
    bl_options = {"REGISTER", "UNDO"}
    filepath: bpy.props.StringProperty(subtype="FILE_PATH")
    filter_glob: bpy.props.StringProperty(default="*.cena;*.json", options={"HIDDEN"})

    def invoke(self, context, event):
        context.window_manager.fileselect_add(self)
        return {"RUNNING_MODAL"}

    def execute(self, context):
        cj = ler_cena(self.filepath)
        r = importar(cj, context.scene, poses_perto(self.filepath))
        context.scene["criador_arquivo"] = self.filepath
        self.report({"INFO"}, "Criador: %(atualizadas)d atualizadas, %(criadas)d criadas, %(instancias)d do catálogo, "
                              "%(escondidas)d escondidas" % r)
        for e in r["erros"][:5]:
            self.report({"WARNING"}, e)
        return {"FINISHED"}


class CRIADOR_OT_reimportar(bpy.types.Operator):
    """Lê de novo o último .cena importado nesta cena (depois de mexer no Criador)"""
    bl_idname = "criador.reimportar_cena"
    bl_label = "Atualizar do Criador"
    bl_options = {"REGISTER", "UNDO"}

    @classmethod
    def poll(cls, context):
        return bool(context.scene.get("criador_arquivo"))

    def execute(self, context):
        caminho = context.scene["criador_arquivo"]
        cj = ler_cena(caminho)
        r = importar(cj, context.scene, poses_perto(caminho))
        self.report({"INFO"}, "Criador: %(atualizadas)d atualizadas, %(criadas)d criadas, %(instancias)d do catálogo" % r)
        return {"FINISHED"}


class CRIADOR_OT_exportar(bpy.types.Operator):
    """Manda esta cena para o Criador (.cena + modelos GLB numa pasta ao lado)"""
    bl_idname = "criador.exportar_cena"
    bl_label = "Exportar para .cena"
    filepath: bpy.props.StringProperty(subtype="FILE_PATH")
    filter_glob: bpy.props.StringProperty(default="*.cena", options={"HIDDEN"})

    def invoke(self, context, event):
        base = os.path.splitext(bpy.path.basename(bpy.data.filepath) or "blender")[0]
        self.filepath = os.path.join(os.path.dirname(bpy.data.filepath) or os.path.expanduser("~"),
                                     "%s-%s.cena" % (base, context.scene.name))
        context.window_manager.fileselect_add(self)
        return {"RUNNING_MODAL"}

    def execute(self, context):
        caminho = self.filepath if self.filepath.endswith(".cena") else self.filepath + ".cena"
        cache = os.path.splitext(caminho)[0] + "-modelos"
        cj = exportar(context.scene, caminho, cache)
        self.report({"INFO"}, "Criador: %d peças exportadas para %s" % (len(cj["mundo"]["pecas"]), caminho))
        return {"FINISHED"}


class CRIADOR_PT_painel(bpy.types.Panel):
    bl_label = "Criador de Cena 3D"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "Criador"

    def draw(self, context):
        col = self.layout.column(align=True)
        col.operator(CRIADOR_OT_importar.bl_idname, icon="IMPORT")
        col.operator(CRIADOR_OT_reimportar.bl_idname, icon="FILE_REFRESH")
        col.separator()
        col.operator(CRIADOR_OT_exportar.bl_idname, icon="EXPORT")
        caixa = self.layout.box()
        caixa.label(text="Ao vivo", icon="LINKED")
        caixa.prop(context.window_manager, "criador_endereco", text="")
        caixa.operator(CRIADOR_OT_ao_vivo.bl_idname, text="Desligar ao vivo" if _Vivo.ativo else "Ao vivo com o Criador",
                       icon="PAUSE" if _Vivo.ativo else "PLAY", depress=_Vivo.ativo)
        if _Vivo.ativo:
            if _Vivo.erro:
                caixa.label(text="Sem Criador: " + _Vivo.erro[:40], icon="ERROR")
            else:
                caixa.label(text="Ligado · %d recebidas · %d mandadas" % (_Vivo.recebidas, _Vivo.enviadas), icon="CHECKMARK")
        arq = context.scene.get("criador_arquivo")
        if arq:
            self.layout.label(text=os.path.basename(arq), icon="FILE")


CLASSES = (CRIADOR_OT_importar, CRIADOR_OT_reimportar, CRIADOR_OT_exportar, CRIADOR_OT_ao_vivo, CRIADOR_PT_painel)


def register():
    bpy.types.WindowManager.criador_endereco = bpy.props.StringProperty(
        name="Endereço do Criador", default="http://127.0.0.1:7878",
        description="O Criador de Cena aberto neste computador (a porta do MCP)")
    for c in CLASSES:
        bpy.utils.register_class(c)


def unregister():
    vivo_desligar()
    for c in reversed(CLASSES):
        bpy.utils.unregister_class(c)
    del bpy.types.WindowManager.criador_endereco


if __name__ == "__main__":
    if "--" in sys.argv:
        principal(sys.argv[sys.argv.index("--") + 1:])
    else:
        register()
