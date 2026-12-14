"""Monta por receita os kits do Polyfork que ainda não têm cena montada no site.

Para os kits com cena montada, use kits_prontos.py (fica igual à foto). Aqui a arrumação é automática:
  - construções em roda, de frente para o meio;
  - veículos, objetos, bichos e pessoas arrumados dentro (e, se não couber, em volta), sem encostar um no outro;
  - se o kit tem terreno próprio, ele entra e as peças assentam num trecho plano dele.
É um ponto de partida com todas as peças do kit na cena, para arrumar à mão ou com a IA.

Uso:  python kits_por_receita.py [porta] [kit...]
  porta: a do Criador aberto (só é usado para medir a altura do terreno dos kits que têm terreno; padrão 7878).
Quando o site publicar a cena de um desses kits, `kits_prontos.py baixar` e `converter` trocam o cenário pelo original.
"""
import json
import math
import os
import re
import sys
import tempfile
import time
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import kits_prontos as kp

args = sys.argv[1:]
PORTA = int(args.pop(0)) if args and args[0].isdigit() else 7878
SO = args
URL = "http://127.0.0.1:%d/mcp" % PORTA
_n = 0


def chamar(ferramenta, **a):
    global _n
    _n += 1
    corpo = json.dumps({"jsonrpc": "2.0", "id": _n, "method": "tools/call", "params": {"name": ferramenta, "arguments": a}}).encode()
    req = urllib.request.Request(URL, data=corpo, headers={"Content-Type": "application/json", "Accept": "application/json, text/event-stream"})
    with urllib.request.urlopen(req, timeout=120) as r:
        res = json.loads(r.read())["result"]
    texto = " ".join(x.get("text", "") for x in res["content"] if x.get("type") == "text")
    if res.get("isError"):
        raise RuntimeError("%s falhou: %s" % (ferramenta, texto[:300]))
    try:
        return json.loads(texto)
    except ValueError:
        return texto


def giro_para(de, para):
    """Giro (graus em volta do Z) que vira a frente da peça (que olha para -Y) de `de` para `para`."""
    dx, dy = para[0] - de[0], para[1] - de[1]
    if abs(dx) + abs(dy) < 1e-6:
        return 0.0
    return round(math.degrees(math.atan2(dx, -dy)), 1)


def arrumar(partes, chave):
    """Devolve [(parte, x, y, giro)] em volta do ponto (0, 0)."""
    def raio(p):
        t = p["size_m"]
        return max(t["x"], t["z"]) / 2

    por_tipo = {}
    for p in partes:
        por_tipo.setdefault(p["class"], []).append(p)
    postos = []       # (x, y, raio)
    saida = []

    # 1) construções em roda, de frente para o meio
    casas = sorted(por_tipo.get("building", []), key=lambda p: -raio(p))
    largura = sum(2 * raio(p) + 3.0 for p in casas)
    roda = max(largura / (2 * math.pi), 9.0) if casas else 0.0
    fundo = max((raio(p) for p in casas), default=0.0)
    ang = 0.0
    for p in casas:
        fatia = (2 * raio(p) + 3.0) / max(largura, 1e-6) * 2 * math.pi
        a = ang + fatia / 2
        ang += fatia
        x, y = roda * math.sin(a), -roda * math.cos(a)
        postos.append((x, y, raio(p)))
        saida.append((p, x, y, giro_para((x, y), (0, 0))))
    dentro = (roda - fundo - 1.5) if casas else 1e9

    # 2) o resto em espiral (como as sementes do girassol): primeiro o que é grande
    def cabe(x, y, r):
        return all((x - a) ** 2 + (y - b) ** 2 >= (r + c + 0.35) ** 2 for a, b, c in postos)

    def por_em_espiral(p, passo):
        r = raio(p) if p["class"] not in ("character", "animal") else max(raio(p), 0.45)
        for k in range(1, 40000):
            d = passo * math.sqrt(k)
            a = k * math.radians(137.508)
            x, y = d * math.sin(a), d * math.cos(a)
            # dentro da roda de casas, ou então fora dela
            if casas and dentro - r < d < roda + fundo + r + 1.5:
                continue
            if cabe(x, y, r):
                postos.append((x, y, r))
                return x, y
        return None

    ordem = (sorted(por_tipo.get("vehicle", []), key=lambda p: -raio(p))
             + sorted(por_tipo.get("prop", []) + por_tipo.get("ultra", []) + por_tipo.get("attachment", []) + por_tipo.get("hand", []), key=lambda p: -raio(p))
             + sorted(por_tipo.get("animal", []), key=lambda p: -raio(p))
             + por_tipo.get("character", []))
    for p in ordem:
        lugar = por_em_espiral(p, 0.55)
        if lugar is None:
            continue
        x, y = lugar
        s = kp_sorte("%s:%s" % (chave, p["id"]))
        if p["class"] in ("character", "animal"):
            giro = giro_para((x, y), (0, 0)) + (s - 0.5) * 120
        else:
            giro = int(s * 4) * 90.0
        saida.append((p, x, y, round(giro, 1)))
    return saida


def kp_sorte(chave):
    h = 2166136261
    for b in chave.encode("utf-8"):
        h ^= b
        h = (h * 16777619) & 0xFFFFFFFF
    return h / 4294967296.0


def trecho_plano(terreno_modelo, terreno_arquivo, raio_da_cena):
    """Abre só o terreno no Criador e acha o meio do trecho mais plano que cabe a cena. Devolve (cx, cy) ou None."""
    arq = os.path.join(tempfile.gettempdir(), "criador-receita-terreno.cena")
    with open(arq, "w", encoding="utf-8") as f:
        json.dump({"formato": "criador-cena", "versao": 1, "nome": "terreno", "mundo": {"chao": False, "pecas": [
            {"id": "p1", "nome": "Terreno", "modelo": terreno_modelo, "arquivo": terreno_arquivo, "pos": [0, 0, 0], "giro": [0, 0, 0], "escala": 1.0, "colecao": "Terreno"}]}}, f)
    chamar("abrir", arquivo=arq)
    time.sleep(5)
    passo = 4.0
    mapa = chamar("altura_do_chao", min=[-120, -120], max=[120, 120], passo=passo)
    passo = mapa["passo"]
    pontos = {}
    for linha in mapa["linhas"]:
        for i, z in enumerate(linha["z"]):
            if z is not None:
                pontos[(round(mapa["x_de"] + i * passo, 2), linha["y"])] = z
    if not pontos:
        return None, {}
    zs = sorted(pontos.values())
    agua = zs[int(len(zs) * 0.12)]          # o mais baixo costuma ser água ou fundo
    alcance = min(raio_da_cena, 30.0)
    melhor = None
    for (x, y), z in pontos.items():
        if z <= agua + 0.2:
            continue
        perto = [v for (a, b), v in pontos.items() if (a - x) ** 2 + (b - y) ** 2 <= alcance ** 2]
        cheio = len(perto) / max(1.0, math.pi * alcance ** 2 / passo ** 2)
        if cheio < 0.8:
            continue                         # perto da borda do terreno
        media = sum(perto) / len(perto)
        desvio = math.sqrt(sum((v - media) ** 2 for v in perto) / len(perto))
        nota = desvio + 0.3 * sum(1 for v in perto if v <= agua + 0.2) / len(perto) * 10
        if melhor is None or nota < melhor[0]:
            melhor = (nota, x, y)
    return (melhor[1], melhor[2]) if melhor else None, pontos


def montar(kit, titulo, arquivos):
    guia = kp.guia_do_kit(kit)
    partes = [p for p in guia.get("parts", []) if p.get("size_m")]
    if not partes:
        return None
    slug = re.sub(r"-kit$", "", re.sub(r"-[0-9a-f]{6}$", "", kit))
    # baixa as peças que ainda não estão na pasta do Polyfork
    for p in partes:
        if p["id"] not in arquivos:
            destino = os.path.join(kp.PASTA_POLYFORK, p.get("class", "prop"), p["id"] + ".glb")
            os.makedirs(os.path.dirname(destino), exist_ok=True)
            cod = kp.curl("%s/cdn/%s.glb" % (kp.SITE, p["id"]), destino)
            time.sleep(0.3)
            if cod == "200" and os.path.getsize(destino) > 500:
                arquivos[p["id"]] = destino
            elif os.path.exists(destino):
                os.remove(destino)
    partes = [p for p in partes if p["id"] in arquivos]
    terrenos = [p for p in partes if p["class"] == "terrain"]
    pecas_do_kit = [p for p in partes if p["class"] != "terrain"]
    arrumadas = arrumar(pecas_do_kit, kit)
    alcance = max((math.hypot(x, y) for _, x, y, _ in arrumadas), default=10.0) + 3.0

    pecas, centro, alturas = [], (0.0, 0.0), {}
    if terrenos:
        t = terrenos[0]
        pecas.append({"nome": "Terreno", "modelo": t["id"], "arquivo": arquivos[t["id"]], "pos": [0.0, 0.0, 0.0], "giro": [0.0, 0.0, 0.0],
                      "escala": 1.0, "colecao": "Terreno"})
        try:
            achado, _ = trecho_plano(t["id"], arquivos[t["id"]], alcance)
            if achado:
                centro = achado
            lugares = [[round(centro[0] + x, 2), round(centro[1] + y, 2)] for _, x, y, _ in arrumadas]
            for i in range(0, len(lugares), 200):
                for r in chamar("altura_do_chao", pontos=lugares[i:i + 200])["pontos"]:
                    alturas[(r["x"], r["y"])] = (r.get("z"), r.get("inclinacao", 0))
        except Exception as e:
            print("   sem medir o terreno (%s): as peças ficam na altura 0" % str(e)[:120])
    nomes = {"building": "Construções", "character": "Pessoas", "animal": "Animais", "vehicle": "Veículos"}
    fora = 0
    for p, x, y, giro in arrumadas:
        px, py = round(centro[0] + x, 2), round(centro[1] + y, 2)
        z = 0.0
        if terrenos and alturas:
            a = alturas.get((px, py)) or min(alturas.items(), key=lambda kv: (kv[0][0] - px) ** 2 + (kv[0][1] - py) ** 2)[1]
            if a[0] is None:
                fora += 1
                continue
            z = a[0]
        peca = {"nome": kp.titulo_bonito(p.get("title", p["id"])), "modelo": p["id"], "arquivo": arquivos[p["id"]],
                "pos": [px, py, round(z, 3)], "giro": [0.0, 0.0, giro], "escala": 1.0, "colecao": nomes.get(p["class"], "Objetos")}
        if p["class"] == "character":
            peca["pose"] = {"nome": "neutro"}
        pecas.append(peca)
    for n, p in enumerate(pecas, 1):
        pecas[n - 1] = {"id": "p%d" % n, **p}
    lado = round(alcance * 2, 1)
    notas = ("Cenário do kit %s do Polyfork montado por receita (o site ainda não tem a cena montada deste kit): "
             "as %d peças do kit arrumadas automaticamente, construções em roda e o resto no meio. "
             "Ponto de partida para arrumar. Modelos Polyfork (https://polyfork.dev/kit/%s), CC BY 4.0." % (titulo, len(pecas), kit))
    cena = {
        "formato": "criador-cena", "versao": 1, "nome": titulo, "unidades": "metro",
        "eixos": "Blender: X direita, Y fundo, Z para cima; giro em graus", "notas": notas,
        "mundo": {"pecas": pecas, "chao": not terrenos},
        "cenario": {"categoria": "Kits Polyfork (por receita)", "kit": kit, "descricao": notas, "receita": True,
                    "centro": [round(centro[0], 1), round(centro[1], 1), round(sorted(p["pos"][2] for p in pecas)[len(pecas) // 2], 1)],
                    "tamanho": [lado, lado], "tem_terreno": bool(terrenos),
                    "fonte": "%s/kit/%s" % (kp.SITE, kit), "licenca": "CC BY 4.0 (Polyfork)"},
    }
    destino = os.path.join(kp.PASTA_CENARIOS, slug + ".cena")
    with open(destino, "w", encoding="utf-8") as f:
        json.dump(cena, f, ensure_ascii=False, indent=1)
    return {"kit": kit, "pecas": len(pecas), "lado": lado, "terreno": bool(terrenos), "fora_do_terreno": fora}


if __name__ == "__main__":
    arquivos = kp.arquivos_do_polyfork()
    for k in kp.catalogo()["kits"]:
        if os.path.exists(os.path.join(kp.PASTA_KITS, k["id"] + ".glb")):
            continue                # este tem cena montada: é com o kits_prontos.py
        if SO and not any(s in k["id"] for s in SO):
            continue
        r = montar(k["id"], kp.titulo_bonito(k["title"]), arquivos)
        print("%-40s %s" % (k["id"], r), flush=True)
    print("FIM")
