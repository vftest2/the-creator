# Monta na Unreal (5.9) uma cena exportada pelo Criador de Cena 3D (aba Unreal → "Mandar para a Unreal").
#
# Roda DENTRO do editor da Unreal pelo MCP dela (ferramenta execute_python), porque usa `call_tool` para importar
# os modelos. Antes de rodar, defina PASTA (a pasta do pacote, com o cena.json). Exemplo, pela IA:
#   PASTA = r"C:\caminho\do\criador\exportar-unreal\minha-cena"
#   + o conteúdo deste arquivo
#
# O que faz:
#   - importa cada GLB de modelos/ uma vez (em /Game/Criador/<cena>/Modelos), juntando as partes numa malha só;
#   - cria um nível novo /Game/Criador/<cena>/<cena> e põe cada peça no lugar (pastas do Organizador = coleções);
#   - cada terreno vira um Landscape de verdade (mapa de altura 16 bits), com o mar como um plano de água;
#   - cada plano com câmera vira uma CineCamera no primeiro ponto, olhando para o alvo, com a lente certa.
# Tudo em cm e nos eixos da Unreal (o Criador já converteu).

import json
import math
import os

try:
    PASTA  # noqa: F821  (definida antes deste texto)
except NameError:
    PASTA = None


def _nome_asset(texto):
    s = "".join(c if c.isalnum() else "_" for c in texto)
    return ("M_" + s)[:60]


def _olhar(de, para):
    """Rotator que olha de `de` para `para` (Unreal: X frente, Z cima)."""
    dx, dy, dz = para[0] - de[0], para[1] - de[1], para[2] - de[2]
    yaw = math.degrees(math.atan2(dy, dx))
    pitch = math.degrees(math.atan2(dz, math.hypot(dx, dy)))
    return unreal.Rotator(roll=0.0, pitch=pitch, yaw=yaw)


async def montar(pasta):
    with open(os.path.join(pasta, "cena.json"), encoding="utf-8") as f:
        c = json.load(f)
    nome = "".join(ch if ch.isalnum() else "_" for ch in os.path.basename(os.path.normpath(pasta))) or "Cena"
    raiz = f"/Game/Criador/{nome}"
    relatorio = {"modelos": 0, "pecas": 0, "terrenos": 0, "cameras": 0, "erros": []}

    # ---------------- nível novo (não mexe em outro)
    await call_tool("EditorToolset.LevelToolset.CreateLevel", levelPath=f"{raiz}/{nome}")
    await asyncio.sleep(0)

    # ---------------- modelos: um import por arquivo
    malhas = {}
    arquivos = sorted({p["glb"] for p in c["pecas"]})
    for rel in arquivos:
        arq = os.path.join(pasta, rel)
        try:
            r = await call_tool(
                "EditorToolset.StaticMeshToolset.ImportFile",
                folderPath=f"{raiz}/Modelos",
                assetName=_nome_asset(os.path.splitext(os.path.basename(rel))[0]),
                sourceFile=arq,
                bCombineMeshes=True,
                bReplaceExisting=True,
                bSave=True,
            )
            sm = [x["refPath"] for x in r if "StaticMesh" in x["refPath"] or x["refPath"].count(".") == 1]
            alvo = None
            for ref in [x["refPath"] for x in r]:
                obj = unreal.load_asset(ref)
                if isinstance(obj, unreal.StaticMesh):
                    alvo = obj.get_path_name()
                    break
            if alvo:
                malhas[rel] = alvo
                relatorio["modelos"] += 1
            else:
                relatorio["erros"].append(f"{rel}: a importação não deu StaticMesh")
        except Exception as e:  # segue com os outros
            relatorio["erros"].append(f"{rel}: {e}")
        await asyncio.sleep(0)

    # ---------------- peças
    for p in c["pecas"]:
        sm = malhas.get(p["glb"])
        if not sm:
            continue
        g, s, pos = p["giro"], p["escala"], p["posicao"]
        try:
            ator = await call_tool(
                "EditorToolset.LevelToolset.AddToSceneFromAsset",
                assetPath=sm,
                name=f'{p["nome"]} ({p["id"]})',
                xform={
                    "translation": {"x": pos[0], "y": pos[1], "z": pos[2]},
                    "rotation": {"pitch": g["pitch"], "yaw": g["yaw"], "roll": g["roll"]},
                    "scale3D": {"x": s[0], "y": s[1], "z": s[2]},
                },
            )
            await call_tool("EditorToolset.LevelToolset.SetActorFolder", actor=ator, folderPath=p.get("colecao") or "Peças")
            relatorio["pecas"] += 1
        except Exception as e:
            relatorio["erros"].append(f'{p["id"]}: {e}')
        await asyncio.sleep(0)

    # ---------------- terrenos → Landscape
    les = unreal.get_editor_subsystem(unreal.LandscapeEditorSubsystem)
    for t in c["terrenos"]:
        L = t["landscape"]
        n = (L["lado"] - 1) // 63
        try:
            land = les.create_landscape(
                unreal.Vector(*L["posicao"]),
                unreal.Rotator(0.0, 0.0, 0.0),
                unreal.Vector(*L["escala"]),
                unreal.IntPoint(n, n),
                1,
                63,
            )
            camada = None
            for nome_camada in ("Layer", "Base", "Default"):
                try:
                    les.import_heightmap_from_file(land, nome_camada, os.path.join(pasta, t["mapa_de_altura"]))
                    camada = nome_camada
                    break
                except Exception:
                    continue
            if camada is None:
                raise RuntimeError("não achei a camada de edição do Landscape para pôr o mapa de altura")
            land.set_actor_label(t["nome"])
            land.set_folder_path("Terreno")
            relatorio["terrenos"] += 1
            # mar: um plano de água do tamanho do terreno
            if t.get("agua") is not None:
                lado_cm = (L["lado"] - 1) * L["escala"][0]
                plano = unreal.EditorAssetLibrary.load_asset("/Engine/BasicShapes/Plane")
                eas = unreal.get_editor_subsystem(unreal.EditorActorSubsystem)
                centro = unreal.Vector(L["posicao"][0] + lado_cm / 2, L["posicao"][1] + lado_cm / 2, t["agua"] * 100.0)
                agua = eas.spawn_actor_from_object(plano, centro, unreal.Rotator(0, 0, 0))
                agua.set_actor_scale3d(unreal.Vector(lado_cm / 100.0, lado_cm / 100.0, 1.0))
                agua.set_actor_label(f'Mar ({t["nome"]})')
                agua.set_folder_path("Terreno")
        except Exception as e:
            relatorio["erros"].append(f'terreno {t["id"]}: {e}')
        await asyncio.sleep(0)

    # ---------------- câmeras dos planos
    eas = unreal.get_editor_subsystem(unreal.EditorActorSubsystem)
    for cam in c["cameras"]:
        k = cam["chaves"][0]
        try:
            ator = eas.spawn_actor_from_class(unreal.CineCameraActor, unreal.Vector(*k["pos"]), _olhar(k["pos"], k["alvo"]))
            ator.set_actor_label(f'Plano {cam["plano"]} - {cam["titulo"]}')
            ator.set_folder_path("Câmeras")
            comp = ator.get_cine_camera_component()
            comp.set_editor_property("current_focal_length", float(cam["lente_mm"]))
            relatorio["cameras"] += 1
        except Exception as e:
            relatorio["erros"].append(f'câmera {cam["plano"]}: {e}')

    await call_tool("EditorToolset.LevelToolset.SaveCurrentLevel")
    return relatorio


if PASTA:
    resultado = await montar(PASTA)  # noqa: F704 (o execute_python aceita await no topo)
    resultado
