"""Transforma a cena montada de um kit do Polyfork (kit-<id>.glb) num cenário do Criador.

Cada kit do Polyfork é um LUGAR: o site entrega a cena inteira num GLB só
(https://polyfork.dev/dl/kit-<id>.glb, CC BY 4.0). Dentro dele, cada filho do nó
"kit-composition" é uma peça do catálogo com o lugar, o giro e o tamanho. Este programa:

  1. lê esse GLB e monta um arquivo .cena com as MESMAS peças do catálogo, soltas
     (dá para mover, apagar e trocar cada uma no Criador);
  2. tira o terreno de dentro do GLB e guarda como modelo próprio (meus-modelos/terrenos),
     porque o terreno da cena montada tem os platôs das casas e o do catálogo não;
  3. baixa as peças do kit que ainda não estão na pasta do Polyfork.

Uso:
  python kits_prontos.py baixar            baixa as cenas montadas que faltam (cache-kits)
  python kits_prontos.py converter [kit]   faz os .cena (todos, ou só um kit)
  python kits_prontos.py cores [kit]       refaz as peças com a cor e a estação da cena original (depois de converter)
  python kits_prontos.py listar            mostra o que há

Não precisa de nada além do Python e do curl (o site recusa o urllib).
"""
import json
import math
import os
import re
import struct
import subprocess
import sys
import time

AQUI = os.path.dirname(os.path.abspath(__file__))
RAIZ = os.path.dirname(AQUI)
CONFIG = json.load(open(os.path.join(RAIZ, "criador", "config.json"), encoding="utf-8"))
PASTA_POLYFORK = CONFIG["pasta_polyfork"]
CATALOGO = CONFIG["catalogo_polyfork"]
PASTA_KITS = os.path.join(RAIZ, "cache-kits")
PASTA_CENARIOS = CONFIG.get("pasta_cenarios") or os.path.join(RAIZ, "cenarios")
PASTA_TERRENOS = os.path.join(CONFIG["pastas_meus_modelos"][0], "terrenos")
PASTA_PROPRIOS = os.path.join(CONFIG["pastas_meus_modelos"][0], "kits")
SITE = "https://polyfork.dev"
AGENTE = "Mozilla/5.0"


# ---------------------------------------------------------------- GLB

def ler_glb(caminho):
    with open(caminho, "rb") as f:
        magica, _versao, _total = struct.unpack("<4sII", f.read(12))
        if magica != b"glTF":
            raise SystemExit("%s não é um GLB" % caminho)
        tam, _tipo = struct.unpack("<II", f.read(8))
        doc = json.loads(f.read(tam))
        cab = f.read(8)
        bin_ = b""
        if len(cab) == 8:
            tam_bin, _ = struct.unpack("<II", cab)
            bin_ = f.read(tam_bin)
    return doc, bin_


def escrever_glb(caminho, doc, bin_):
    texto = json.dumps(doc, separators=(",", ":")).encode("utf-8")
    texto += b" " * (-len(texto) % 4)
    bin_ += b"\0" * (-len(bin_) % 4)
    total = 12 + 8 + len(texto) + 8 + len(bin_)
    with open(caminho, "wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, total))
        f.write(struct.pack("<II", len(texto), 0x4E4F534A))
        f.write(texto)
        f.write(struct.pack("<II", len(bin_), 0x004E4942))
        f.write(bin_)


def extrair_subarvore(doc, bin_, raiz, destino):
    """Grava só o nó `raiz` (e os filhos) num GLB novo, levando apenas os dados usados."""
    nos, malhas, acessores, vistas, materiais = [], [], [], [], []

    def mapa(lista, i):
        if i not in lista:
            lista.append(i)
        return lista.index(i)

    def visitar(i):
        mapa(nos, i)
        for f in doc["nodes"][i].get("children", []):
            visitar(f)

    visitar(raiz)
    for i in nos:
        n = doc["nodes"][i]
        if "skin" in n:
            raise ValueError("nó com esqueleto não dá para extrair assim")
        if "mesh" in n:
            mapa(malhas, n["mesh"])
    for m in malhas:
        for p in doc["meshes"][m]["primitives"]:
            for a in p["attributes"].values():
                mapa(acessores, a)
            if "indices" in p:
                mapa(acessores, p["indices"])
            if "material" in p:
                mapa(materiais, p["material"])
            if p.get("targets"):
                raise ValueError("malha com formas (morph) não dá para extrair assim")
    for m in materiais:
        if "Texture" in json.dumps(doc["materials"][m]) or '"index"' in json.dumps(doc["materials"][m]):
            raise ValueError("material com imagem não dá para extrair assim")
    for a in acessores:
        if "sparse" in doc["accessors"][a]:
            raise ValueError("acessor esparso")
        mapa(vistas, doc["accessors"][a]["bufferView"])

    novo_bin = bytearray()
    novas_vistas = []
    for v in vistas:
        bv = dict(doc["bufferViews"][v])
        ini = bv.get("byteOffset", 0)
        novo_bin += b"\0" * (-len(novo_bin) % 4)
        bv["byteOffset"] = len(novo_bin)
        bv["buffer"] = 0
        novo_bin += bin_[ini:ini + bv["byteLength"]]
        novas_vistas.append(bv)

    novos_acessores = []
    for a in acessores:
        ac = dict(doc["accessors"][a])
        ac["bufferView"] = vistas.index(ac["bufferView"])
        novos_acessores.append(ac)
    novas_malhas = []
    for m in malhas:
        mm = json.loads(json.dumps(doc["meshes"][m]))
        for p in mm["primitives"]:
            p["attributes"] = {k: acessores.index(a) for k, a in p["attributes"].items()}
            if "indices" in p:
                p["indices"] = acessores.index(p["indices"])
            if "material" in p:
                p["material"] = materiais.index(p["material"])
        novas_malhas.append(mm)
    novos_nos = []
    for i in nos:
        n = {k: v for k, v in doc["nodes"][i].items() if k != "extras"}
        if "children" in n:
            n["children"] = [nos.index(f) for f in n["children"]]
        if "mesh" in n:
            n["mesh"] = malhas.index(n["mesh"])
        novos_nos.append(n)
    novo = {
        "asset": {"version": "2.0", "generator": "Criador de Cena 3D (kits_prontos.py)",
                  "copyright": doc.get("asset", {}).get("copyright", "Polyfork, CC BY 4.0")},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": novos_nos,
        "meshes": novas_malhas,
        "accessors": novos_acessores,
        "bufferViews": novas_vistas,
        "buffers": [{"byteLength": len(novo_bin) + (-len(novo_bin) % 4)}],
    }
    if materiais:
        novo["materials"] = [doc["materials"][m] for m in materiais]
    os.makedirs(os.path.dirname(destino), exist_ok=True)
    escrever_glb(destino, novo, bytes(novo_bin))


# ---------------------------------------------------------------- contas

def matriz_do_no(n):
    """Matriz 4x4 (linhas) do nó, venha como `matrix` ou como translation/rotation/scale."""
    if "matrix" in n:
        m = n["matrix"]  # o glTF guarda por colunas
        return [[m[c * 4 + l] for c in range(4)] for l in range(4)]
    t = n.get("translation", [0, 0, 0])
    x, y, z, w = n.get("rotation", [0, 0, 0, 1])
    s = n.get("scale", [1, 1, 1])
    r = [[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
         [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
         [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]]
    return [[r[l][0] * s[0], r[l][1] * s[1], r[l][2] * s[2], t[l]] for l in range(3)] + [[0, 0, 0, 1]]


def mult(a, b):
    return [[sum(a[l][k] * b[k][c] for k in range(len(b))) for c in range(len(b[0]))] for l in range(len(a))]


def para_criador(m):
    """Matriz do glTF (Y para cima) → pos, giro (graus, Euler XYZ do Blender), escala e esticar do Criador."""
    pos = [m[0][3], -m[2][3], m[1][3]]
    cols = [[m[l][c] for l in range(3)] for c in range(3)]
    esc = [math.sqrt(sum(v * v for v in col)) or 1.0 for col in cols]
    r = [[m[l][c] / esc[c] for c in range(3)] for l in range(3)]
    det = (r[0][0] * (r[1][1] * r[2][2] - r[1][2] * r[2][1])
           - r[0][1] * (r[1][0] * r[2][2] - r[1][2] * r[2][0])
           + r[0][2] * (r[1][0] * r[2][1] - r[1][1] * r[2][0]))
    # C leva os eixos do Blender para os do glTF/Bevy; a rotação no Blender é Cᵀ·R·C
    c = [[1, 0, 0], [0, 0, 1], [0, -1, 0]]
    ct = [[c[j][i] for j in range(3)] for i in range(3)]
    rb = mult(mult(ct, r), c)
    # rb = Rz(gz)·Ry(gy)·Rx(gx)
    gy = math.asin(max(-1.0, min(1.0, -rb[2][0])))
    if abs(rb[2][0]) < 0.99999:
        gx = math.atan2(rb[2][1], rb[2][2])
        gz = math.atan2(rb[1][0], rb[0][0])
    else:
        gx = 0.0
        gz = math.atan2(-rb[0][1], rb[1][1])
    giro = [round(math.degrees(v), 3) + 0.0 for v in (gx, gy, gz)]
    escala = (esc[0] * esc[1] * esc[2]) ** (1 / 3)
    # esticar fica nos eixos da peça no Blender: X = X do glTF, Y = Z do glTF, Z = Y do glTF
    esticar = [esc[0] / escala, esc[2] / escala, esc[1] / escala]
    if all(abs(e - 1) < 0.002 for e in esticar):
        esticar = [1.0, 1.0, 1.0]
    return ([round(v, 3) + 0.0 for v in pos], giro, round(escala, 4),
            [round(e, 4) for e in esticar], det < 0)


OSSOS_DO_CORPO = ("Hips", "Spine", "Spine1", "Spine2", "Neck", "Head", "LeftShoulder", "LeftArm", "LeftForeArm", "LeftHand",
                  "RightShoulder", "RightArm", "RightForeArm", "RightHand", "LeftUpLeg", "LeftLeg", "LeftFoot", "LeftToeBase",
                  "RightUpLeg", "RightLeg", "RightFoot", "RightToeBase")


def _giro_em_graus(m):
    """Rotação (3x3, sem escala) → graus [x, y, z] na ordem das poses do Criador (R = Rz·Ry·Rx)."""
    gy = math.asin(max(-1.0, min(1.0, -m[2][0])))
    if abs(m[2][0]) < 0.99999:
        gx = math.atan2(m[2][1], m[2][2])
        gz = math.atan2(m[1][0], m[0][0])
    else:
        gx = 0.0
        gz = math.atan2(-m[0][1], m[1][1])
    return [round(math.degrees(v), 2) + 0.0 for v in (gx, gy, gz)]


def _ossos_de(doc, raiz):
    """nome do osso → matriz local, para os ossos do corpo debaixo do nó `raiz`."""
    achados = {}

    def visitar(i):
        n = doc["nodes"][i]
        if n.get("name") in OSSOS_DO_CORPO and n["name"] not in achados:
            achados[n["name"]] = matriz_do_no(n)
        for f in n.get("children", []):
            visitar(f)

    visitar(raiz)
    return achados


_REPOUSO = {}


def pose_do_kit(doc, no, glb_do_catalogo):
    """A pose em que a pessoa está na cena montada, no formato do Criador ({ossos: graus, loc: metros}).

    Os ossos do Polyfork não têm giro no repouso, então o giro local de cada osso na cena já é a pose.
    O quadril só ganha deslocamento quando a pessoa está sentada ou agachada (mais de 8 cm do repouso).
    """
    posados = _ossos_de(doc, no)
    if "Hips" not in posados:
        return None
    ossos = {}
    for nome, m in posados.items():
        cols = [[m[l][c] for l in range(3)] for c in range(3)]
        esc = [math.sqrt(sum(v * v for v in col)) or 1.0 for col in cols]
        g = _giro_em_graus([[m[l][c] / esc[c] for c in range(3)] for l in range(3)])
        if any(abs(v) > 0.3 for v in g):
            ossos[nome] = g
    if not ossos:
        return None
    pose = {"ossos": ossos}
    if glb_do_catalogo not in _REPOUSO:
        try:
            d, _ = ler_glb(glb_do_catalogo)
            _REPOUSO[glb_do_catalogo] = _ossos_de(d, d["scenes"][d.get("scene", 0)]["nodes"][0])
        except Exception:
            _REPOUSO[glb_do_catalogo] = {}
    repouso = _REPOUSO[glb_do_catalogo].get("Hips")
    if repouso is not None:
        delta = [posados["Hips"][l][3] - repouso[l][3] for l in range(3)]
        if max(abs(v) for v in delta) > 0.08:
            pose["loc"] = {"Hips": [round(v, 3) + 0.0 for v in delta]}
    return pose


# ---------------------------------------------------------------- catálogo

def curl(url, destino=None):
    cmd = ["curl", "-s", "-L", "-A", AGENTE, "-w", "%{http_code}"]
    cmd += ["-o", destino or os.devnull, url]
    r = subprocess.run(cmd, capture_output=True, text=True)
    return r.stdout.strip()


def catalogo():
    cat = json.load(open(CATALOGO, encoding="utf-8"))
    return cat


def arquivos_do_polyfork():
    achados = {}
    for pasta, _, arqs in os.walk(PASTA_POLYFORK):
        for a in arqs:
            if a.lower().endswith(".glb"):
                achados[a[:-4]] = os.path.join(pasta, a)
    return achados


def guia_do_kit(kit):
    """Peças do kit segundo o site (chave → id e tipo). Baixa uma vez."""
    arq = os.path.join(PASTA_KITS, kit + ".json")
    if not os.path.exists(arq) or os.path.getsize(arq) < 100:
        curl("%s/api/kits/%s" % (SITE, kit), arq)
    try:
        return json.load(open(arq, encoding="utf-8"))
    except Exception:
        return {}


def titulo_bonito(texto):
    return texto.replace("&amp;", "&").strip()


# ---------------------------------------------------------------- comandos

def baixar():
    os.makedirs(PASTA_KITS, exist_ok=True)
    for k in catalogo()["kits"]:
        arq = os.path.join(PASTA_KITS, k["id"] + ".glb")
        if os.path.exists(arq) and os.path.getsize(arq) > 1000:
            continue
        cod = curl("%s/dl/kit-%s.glb" % (SITE, k["id"]), arq)
        if cod != "200":
            os.path.exists(arq) and os.remove(arq)
            print("%s: sem cena montada no site (%s)" % (k["id"], cod))
        else:
            print("%s: %.1f MB" % (k["id"], os.path.getsize(arq) / 1e6))
        guia_do_kit(k["id"])
        time.sleep(1)


def converter_kit(kit, titulo, arquivos, baixar_faltando=True):
    fonte = os.path.join(PASTA_KITS, kit + ".glb")
    if not os.path.exists(fonte):
        return None
    doc, bin_ = ler_glb(fonte)
    raiz = doc["nodes"][doc["scenes"][doc.get("scene", 0)]["nodes"][0]]
    base = matriz_do_no(raiz)
    guia = guia_do_kit(kit)
    por_chave = {p.get("key"): p for p in guia.get("parts", []) if p.get("key")}
    slug = re.sub(r"-[0-9a-f]{6}$", "", kit)
    slug = re.sub(r"-kit$", "", slug)

    pecas, faltam, avisos, proprios = [], {}, [], {}
    n_terreno = 0
    for i in raiz.get("children", []):
        no = doc["nodes"][i]
        chave = no.get("name", "")
        m = mult(base, matriz_do_no(no))
        extras = no.get("extras", {})
        ilha = chave not in por_chave and (chave.endswith("-terrain") or chave.startswith("island"))
        if "terrain" in extras or ilha:
            n_terreno += 1
            stem = "terreno-%s%s" % (slug, "" if n_terreno == 1 else "-%d" % n_terreno)
            destino = os.path.join(PASTA_TERRENOS, stem + ".glb")
            # o terreno vai inteiro, com o lugar dele, para o modelo: a peça fica no zero
            copia = dict(doc)
            copia["nodes"] = list(doc["nodes"])
            copia["nodes"][i] = dict(no)
            copia["nodes"][i].pop("translation", None)
            copia["nodes"][i].pop("rotation", None)
            copia["nodes"][i].pop("scale", None)
            copia["nodes"][i]["matrix"] = [m[l][c] for c in range(4) for l in range(4)]
            extrair_subarvore(copia, bin_, i, destino)
            pecas.append({
                "nome": "Terreno", "modelo": "meus/" + stem, "arquivo": destino,
                "pos": [0.0, 0.0, 0.0], "giro": [0.0, 0.0, 0.0], "escala": 1.0,
                "colecao": "Terreno", "terreno": True,
            })
            continue
        parte = por_chave.get(chave)
        ident = parte["id"] if parte else None
        if ident is None:
            # sem guia: procura pelo nome do arquivo
            cand = [a for a in arquivos if re.sub(r"-[0-9a-f]{6}$", "", a) == chave]
            ident = cand[0] if len(cand) == 1 else None
        if ident is None:
            # peça que só existe dentro da cena montada (mato, pedras, árvores de enfeite): vira modelo próprio,
            # um por jeito de fazer (cor, tamanho...), no máximo 6 jeitos por peça
            jeito = json.dumps(extras.get("params", {}), sort_keys=True)
            jeitos = proprios.setdefault(chave, {})
            if jeito not in jeitos and len(jeitos) >= 6:
                jeito = sorted(jeitos)[len(jeitos) % 6 - 1]
            if jeito not in jeitos:
                stem = "%s-%s%s" % (slug, chave, "" if not jeitos else "-%d" % (len(jeitos) + 1))
                destino = os.path.join(PASTA_PROPRIOS, slug, stem + ".glb")
                copia = dict(doc)
                copia["nodes"] = list(doc["nodes"])
                limpo = {k: v for k, v in no.items() if k not in ("matrix", "translation", "rotation", "scale")}
                copia["nodes"][i] = limpo
                try:
                    extrair_subarvore(copia, bin_, i, destino)
                    jeitos[jeito] = (stem, destino)
                except ValueError as e:
                    jeitos[jeito] = None
                    avisos.append("%s ficou de fora (%s)" % (chave, e))
            if jeitos[jeito] is None:
                faltam[chave] = faltam.get(chave, 0) + 1
                continue
            stem, destino = jeitos[jeito]
            pos, giro, escala, esticar, _ = para_criador(m)
            p = {"nome": chave.replace("-", " ").capitalize(), "modelo": "meus/" + stem, "arquivo": destino,
                 "pos": pos, "giro": giro, "escala": escala, "colecao": "Natureza e enfeites"}
            if esticar != [1.0, 1.0, 1.0]:
                p["esticar"] = esticar
            pecas.append(p)
            continue
        if ident not in arquivos:
            if not baixar_faltando:
                faltam[chave] = faltam.get(chave, 0) + 1
                continue
            classe = (parte or {}).get("class", "prop")
            destino = os.path.join(PASTA_POLYFORK, classe, ident + ".glb")
            os.makedirs(os.path.dirname(destino), exist_ok=True)
            cod = curl("%s/cdn/%s.glb" % (SITE, ident), destino)
            time.sleep(0.5)
            if cod != "200" or os.path.getsize(destino) < 500:
                os.path.exists(destino) and os.remove(destino)
                faltam[chave] = faltam.get(chave, 0) + 1
                continue
            arquivos[ident] = destino
            avisos.append("baixei a peça nova %s" % ident)
        pos, giro, escala, esticar, espelhada = para_criador(m)
        if espelhada:
            avisos.append("%s está espelhada na cena original (aqui fica sem espelhar)" % chave)
        p = {
            "nome": titulo_bonito((parte or {}).get("title", chave)),
            "modelo": ident, "arquivo": arquivos[ident],
            "pos": pos, "giro": giro, "escala": escala,
            "colecao": {"building": "Construções", "character": "Pessoas", "animal": "Animais",
                        "vehicle": "Veículos"}.get((parte or {}).get("class", ""), "Objetos"),
        }
        if esticar != [1.0, 1.0, 1.0]:
            p["esticar"] = esticar
        if (parte or {}).get("class") == "character":
            # a pose em que a pessoa está na cena do kit (sentada, pescando, carregando algo);
            # se não der para ler, braços abaixados (a pose "neutro" da biblioteca), nunca em T
            p["pose"] = pose_do_kit(doc, i, arquivos[ident]) or {"nome": "neutro"}
        botoes = extras.get("params")
        if botoes:
            # como a peça foi feita na cena original (cor, estação...): fica anotado para aplicar_botoes
            p["botoes_originais"] = botoes
        pecas.append(p)

    # terreno primeiro; depois por tipo, para a lista ficar fácil de ler
    ordem = {"Terreno": 0, "Construções": 1, "Veículos": 2, "Objetos": 3, "Natureza e enfeites": 4, "Animais": 5, "Pessoas": 6}
    pecas.sort(key=lambda p: (ordem.get(p["colecao"], 9), p["nome"]))
    for n, p in enumerate(pecas, 1):
        p["id"] = "p%d" % n
        p = pecas[n - 1] = {"id": p.pop("id"), **p}

    xs = [p["pos"][0] for p in pecas if not p.get("terreno")] or [0]
    ys = [p["pos"][1] for p in pecas if not p.get("terreno")] or [0]
    zs = [p["pos"][2] for p in pecas if not p.get("terreno")] or [0]
    centro = [round((min(xs) + max(xs)) / 2, 1), round((min(ys) + max(ys)) / 2, 1), round(sorted(zs)[len(zs) // 2], 1)]
    tamanho = [round(max(xs) - min(xs), 1), round(max(ys) - min(ys), 1)]
    for p in pecas:
        p.pop("terreno", None)

    notas = "Cenário pronto do kit %s do Polyfork: %d peças soltas no lugar da cena original" % (titulo, len(pecas))
    if n_terreno:
        notas += ", sobre o terreno do kit"
    notas += ". Modelos Polyfork (https://polyfork.dev/kit/%s), CC BY 4.0." % kit
    cena = {
        "formato": "criador-cena", "versao": 1, "nome": titulo,
        "unidades": "metro", "eixos": "Blender: X direita, Y fundo, Z para cima; giro em graus",
        "notas": notas,
        "mundo": {"pecas": pecas, "chao": n_terreno == 0},
        "cenario": {
            "categoria": "Kits Polyfork", "kit": kit, "descricao": notas,
            "centro": centro, "tamanho": tamanho, "tem_terreno": n_terreno > 0,
            "fonte": "%s/kit/%s" % (SITE, kit), "licenca": "CC BY 4.0 (Polyfork)",
        },
    }
    os.makedirs(PASTA_CENARIOS, exist_ok=True)
    destino = os.path.join(PASTA_CENARIOS, slug + ".cena")
    with open(destino, "w", encoding="utf-8") as f:
        json.dump(cena, f, ensure_ascii=False, indent=1)
    return {"kit": kit, "arquivo": destino, "pecas": len(pecas), "terrenos": n_terreno,
            "faltam": faltam, "avisos": sorted(set(avisos)), "tamanho": tamanho}


def converter(so=None):
    arquivos = arquivos_do_polyfork()
    resumo = []
    for k in catalogo()["kits"]:
        if so and so not in k["id"]:
            continue
        r = converter_kit(k["id"], titulo_bonito(k["title"]), arquivos)
        if r is None:
            continue
        resumo.append(r)
        print("%-40s %4d peças  terreno %d  %s x %s m%s" % (
            r["kit"], r["pecas"], r["terrenos"], r["tamanho"][0], r["tamanho"][1],
            ("  FALTAM " + json.dumps(r["faltam"], ensure_ascii=False)) if r["faltam"] else ""), flush=True)
        for a in r["avisos"]:
            print("     " + a)
    with open(os.path.join(PASTA_CENARIOS, "kits-convertidos.json"), "w", encoding="utf-8") as f:
        json.dump(resumo, f, ensure_ascii=False, indent=1)
    return resumo


# ---------------------------------------------------------------- cores e estações

MAX_JEITOS = 6          # variações guardadas por modelo (as mais usadas); as outras usam a mais parecida
PASTA_JS = os.path.join(AQUI, "cache")
PASTA_VARIANTES = os.path.join(PASTA_JS, "variantes")


def cores(so=None):
    """Refaz cada peça dos cenários dos kits com a cor, a estação e o formato da cena original.

    Cada peça guarda em `botoes_originais` como foi feita no kit. O modelo em JS do Polyfork é baixado
    (https://polyfork.dev/cdn/<id>.mjs) e o Node gera um GLB por variação, sem rede e só com acesso ao cache
    (as mesmas travas de `aplicar_botoes` no Criador). Pessoas ficam com o modelo do catálogo (têm esqueleto e poses).
    """
    import collections
    import hashlib
    os.makedirs(PASTA_VARIANTES, exist_ok=True)
    cenas = {}
    conta = collections.defaultdict(collections.Counter)
    for arq in sorted(os.listdir(PASTA_CENARIOS)):
        if not arq.endswith(".cena") or (so and so not in arq):
            continue
        cena = json.load(open(os.path.join(PASTA_CENARIOS, arq), encoding="utf-8"))
        if (cena.get("cenario") or {}).get("categoria") != "Kits Polyfork":
            continue
        cenas[arq] = cena
        for p in cena["mundo"]["pecas"]:
            b = p.get("botoes_originais")
            if b and p.get("colecao") != "Pessoas" and re.fullmatch(r"[a-z0-9-]+", p["modelo"]):
                conta[p["modelo"]][json.dumps(b, sort_keys=True)] += 1
    # as variações mais usadas de cada modelo
    guardadas = {m: [j for j, _ in c.most_common(MAX_JEITOS)] for m, c in conta.items()}

    def parecida(modelo, jeito):
        if jeito in guardadas[modelo]:
            return jeito
        quero = json.loads(jeito)
        # a guardada com mais botões iguais (a cor conta em dobro)
        def nota(g):
            tem = json.loads(g)
            return sum((2 if k == "colorway" else 1) for k, v in quero.items() if tem.get(k) == v)
        return max(guardadas[modelo], key=nota)

    def saida_de(modelo, jeito):
        return os.path.join(PASTA_VARIANTES, "%s-k%s.glb" % (modelo, hashlib.sha1(jeito.encode("utf-8")).hexdigest()[:12]))

    # 1) os modelos em JS
    faltam = [m for m in guardadas if not os.path.exists(os.path.join(PASTA_JS, m + ".mjs"))]
    print("%d modelos, %d variações a guardar; baixando %d modelos em JS..." % (len(guardadas), sum(len(v) for v in guardadas.values()), len(faltam)), flush=True)
    for n, m in enumerate(faltam, 1):
        destino = os.path.join(PASTA_JS, m + ".mjs")
        cod = curl("%s/cdn/%s.mjs" % (SITE, m), destino)
        if cod != "200" or os.path.getsize(destino) < 200:
            os.path.exists(destino) and os.remove(destino)
        time.sleep(0.15)
        if n % 100 == 0:
            print("   %d de %d" % (n, len(faltam)), flush=True)
    # 2) gerar as variações que faltam, num processo só do Node
    lote = []
    for m, jeitos in guardadas.items():
        modulo = os.path.join(PASTA_JS, m + ".mjs")
        if not os.path.exists(modulo):
            continue
        for j in jeitos:
            if not os.path.exists(saida_de(m, j)):
                lote.append({"modulo": modulo, "saida": saida_de(m, j), "botoes": json.loads(j)})
    if lote:
        lista = os.path.join(PASTA_JS, "lote-kits.json")
        json.dump(lote, open(lista, "w", encoding="utf-8"))
        print("gerando %d variações..." % len(lote), flush=True)
        cmd = [CONFIG.get("node_exe", "node"), "--permission", "--allow-fs-read=" + AQUI, "--allow-fs-write=" + PASTA_JS,
               os.path.join(AQUI, "polyfork.mjs"), "lote", lista]
        r = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace")
        linhas = [l for l in r.stdout.splitlines() if l.startswith("CRIADOR>")]
        erros = [l for l in linhas if '"erro"' in l]
        print("   " + (linhas[-1] if linhas else r.stderr[-400:]), flush=True)
        for l in erros[:5]:
            print("   " + l[:200])
    # 3) apontar as peças para a variação
    total = 0
    for arq, cena in cenas.items():
        n = 0
        for p in cena["mundo"]["pecas"]:
            b = p.get("botoes_originais")
            if not b or p["modelo"] not in guardadas:
                continue
            j = parecida(p["modelo"], json.dumps(b, sort_keys=True))
            glb = saida_de(p["modelo"], j)
            if os.path.exists(glb) and os.path.getsize(glb) > 500:
                p["arquivo"] = glb
                p["botoes"] = json.loads(j)
                n += 1
        with open(os.path.join(PASTA_CENARIOS, arq), "w", encoding="utf-8") as f:
            json.dump(cena, f, ensure_ascii=False, indent=1)
        total += n
        print("%-40s %4d peças com a cor do kit" % (arq, n), flush=True)
    return total


def listar():
    for k in catalogo()["kits"]:
        tem = os.path.exists(os.path.join(PASTA_KITS, k["id"] + ".glb"))
        print("%-42s %-34s %s" % (k["id"], titulo_bonito(k["title"]), "cena montada baixada" if tem else "-"))


if __name__ == "__main__":
    cmd = sys.argv[1] if len(sys.argv) > 1 else "listar"
    if cmd == "baixar":
        baixar()
    elif cmd == "converter":
        converter(sys.argv[2] if len(sys.argv) > 2 else None)
    elif cmd == "cores":
        cores(sys.argv[2] if len(sys.argv) > 2 else None)
    else:
        listar()
