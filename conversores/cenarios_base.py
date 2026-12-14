"""Monta os cenários de base da biblioteca (planície, floresta, floresta com rua, bairro) pelo MCP do Criador.

É o próprio plano de ação de CENARIOS.md posto em prática: serve de exemplo para a IA e para refazer a biblioteca.
Uso (com o Criador aberto):  python cenarios_base.py [porta] [nome...]
  porta: 7878 (padrão). nome: pedaço do nome do cenário, para fazer só alguns.
Cada cenário é montado numa cena nova de rascunho e guardado na biblioteca (substitui o de mesmo nome).
"""
import json
import os
import sys
import tempfile
import time
import urllib.request

args = sys.argv[1:]
PORTA = int(args.pop(0)) if args and args[0].isdigit() else 7878
SO = [a.lower() for a in args]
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
        raise SystemExit("%s falhou: %s" % (ferramenta, texto[:400]))
    try:
        return json.loads(texto)
    except ValueError:
        return texto


def cena_nova(nome):
    arq = os.path.join(tempfile.gettempdir(), "criador-rascunho-%s.cena" % nome.lower().replace(" ", "-"))
    with open(arq, "w", encoding="utf-8") as f:
        json.dump({"formato": "criador-cena", "versao": 1, "nome": nome, "mundo": {"pecas": []}}, f)
    chamar("abrir", arquivo=arq)


def guardar(nome, categoria, descricao, alvo, distancia, angulo=28, altura=30, espera=8):
    chamar("camera", alvo=alvo, distancia=distancia, angulo=angulo, altura=altura)
    time.sleep(espera)  # os modelos terminam de carregar antes da foto
    chamar("guardar_cenario", nome=nome, categoria=categoria, descricao=descricao, substituir=True)
    time.sleep(2)
    print("guardado:", nome, flush=True)


def caixa(m):
    return {"min": [-m, -m], "max": [m, m]}


# ---------------------------------------------------------------- receitas

def planicie():
    cena_nova("Planície")
    chamar("criar_terreno", nome="Planície", tipo="planicie", tamanho=[200, 200], relevo=1.4, semente=4)
    time.sleep(3)
    chamar("espalhar", modelos=["grass-tuft-a40a08", {"modelo": "wildflower-68d3a1", "peso": 0.4}], area=caixa(96),
           quantidade=520, distancia=3, semente=1, colecao="Mato", escala=[0.9, 1.6])
    chamar("espalhar", modelos=["broadleaf-oak-997c22", "maple-tree-65fa12", {"modelo": "birch-tree-181b33", "peso": 0.5}],
           area=caixa(94), quantidade=22, distancia=16, semente=2, colecao="Árvores", afundar=0.1)
    chamar("espalhar", modelos=["medium-rock-e08405", "small-rock-db33a7", {"modelo": "round-bush-cd2ac0", "peso": 2}],
           area=caixa(94), quantidade=60, distancia=6, semente=3, longe_de_pecas=1.5, colecao="Pedras e arbustos")
    guardar("Planície", "Planícies", "Campo aberto de 200 × 200 m, quase plano, com mato, flores, poucas árvores e pedras. Base para fazenda, estrada, batalha, piquenique.",
            [0, 0, 0], 190)


def floresta():
    cena_nova("Floresta")
    chamar("criar_terreno", nome="Floresta", tipo="colinas", tamanho=[150, 150], relevo=8, semente=3,
           caminhos=[{"pontos": [[-75, -30], [-30, -12], [0, 5], [28, 0], [75, 22]], "largura": 2.6, "tipo": "terra"}],
           platos=[{"centro": [0, 5], "raio": 9}])
    time.sleep(3)
    trilha = {"caminho": [[-75, -30], [-30, -12], [0, 5], [28, 0], [75, 22]], "largura": 6}
    clareira = {"centro": [0, 5], "raio": 11}
    chamar("espalhar", modelos=[{"modelo": "tall-pine-tree-ab4108", "peso": 3}, {"modelo": "young-pine-0d7695", "peso": 2},
                                "birch-tree-181b33", "broadleaf-oak-997c22"],
           area=caixa(72), quantidade=640, distancia=3.1, semente=1, evitar=[trilha, clareira], afundar=0.1, colecao="Árvores")
    chamar("espalhar", modelos=["fern-plant-1559b8", "round-bush-cd2ac0", {"modelo": "toadstool-257a4a", "peso": 0.3}],
           area=caixa(72), quantidade=260, distancia=2, semente=2, evitar=[trilha], longe_de_pecas=0.8, colecao="Mato")
    chamar("espalhar", modelos=["medium-rock-e08405", "small-rock-db33a7", "fallen-log-1685fb", "tree-stump-ec3f48",
                                {"modelo": "large-boulder-a29b99", "peso": 0.3}],
           area=caixa(72), quantidade=110, distancia=4, semente=3, evitar=[trilha, clareira], longe_de_pecas=1.2, colecao="Pedras e troncos")
    guardar("Floresta", "Florestas", "Floresta fechada de pinheiros em colinas, 150 × 150 m, com trilha de terra e uma clareira plana no meio (0, 5) para a ação.",
            [0, 0, 2], 150, espera=14)


RUA = [[-75, -20], [-25, -8], [10, -14], [40, 5], [75, 0]]


def floresta_com_rua():
    cena_nova("Floresta com rua")
    chamar("criar_terreno", nome="Floresta com rua", tipo="colinas", tamanho=[150, 120], relevo=9, semente=7,
           caminhos=[{"pontos": RUA, "largura": 7, "tipo": "asfalto"}],
           platos=[{"centro": [14, -30], "raio": 12}])
    time.sleep(3)
    rua = {"caminho": RUA, "largura": 13}
    patio = {"centro": [14, -30], "raio": 14}
    chamar("espalhar", modelos=[{"modelo": "tall-pine-tree-ab4108", "peso": 3}, {"modelo": "young-pine-0d7695", "peso": 2}, "birch-tree-181b33",
                                {"modelo": "dead-tree-6795fa", "peso": 0.3}],
           area={"min": [-73, -58], "max": [73, 58]}, quantidade=470, distancia=3.2, semente=3, evitar=[rua, patio], afundar=0.1, colecao="Árvores")
    chamar("espalhar", modelos=["fern-plant-1559b8", "round-bush-cd2ac0", "medium-rock-e08405", "small-rock-db33a7"],
           area={"min": [-73, -58], "max": [73, 58]}, quantidade=200, distancia=2.4, semente=4, evitar=[{"caminho": RUA, "largura": 9}, patio],
           longe_de_pecas=0.8, colecao="Mato e pedras")
    chamar("fileira", modelos=["timber-utility-pole-a93693"], pontos=RUA, espacamento=24, lado=5.2, colecao="Rua")
    guardar("Floresta com rua", "Florestas", "Estrada de asfalto de 7 m cortando uma floresta de pinheiros (150 × 120 m), com postes e um pátio plano ao lado da pista (14, -30) para posto, casa ou parada.",
            [5, -5, 1], 135, espera=12)


def bairro():
    cena_nova("Bairro")
    principal = [[-80, 0], [80, 0]]
    travessa = [[0, 0], [0, 60]]
    chamar("criar_terreno", nome="Bairro", tipo="planicie", tamanho=[170, 130], relevo=0.5, semente=2,
           caminhos=[{"pontos": principal, "largura": 8, "tipo": "asfalto"}, {"pontos": travessa, "largura": 7, "tipo": "asfalto"}])
    time.sleep(3)
    casas = ["single-storey-ranch-house-3880ea", "two-storey-family-house-c63c4a", "split-level-house-40fe1a", "porch-front-cottage-620c29"]
    for trecho, semente in (([[-72, 0], [-14, 0]], 1), ([[16, 0], [72, 0]], 2)):
        chamar("fileira", modelos=casas, pontos=trecho, espacamento=19, lado=16, dos_dois_lados=True, olhar_para_a_linha=True,
               sortear=True, semente=semente, colecao="Casas")
    chamar("fileira", modelos=casas, pontos=[[0, 30], [0, 56]], espacamento=20, lado=16, dos_dois_lados=True, olhar_para_a_linha=True,
           sortear=True, semente=3, colecao="Casas")
    chamar("fileira", modelos=["cobra-head-street-light-3e25b8"], pontos=principal, espacamento=26, lado=5.2, colecao="Rua")
    chamar("fileira", modelos=["ornamental-front-yard-tree-c6781a", "broad-canopy-shade-tree-e7c4a2"], pontos=[[-76, 0], [76, 0]],
           espacamento=13, lado=7.5, dos_dois_lados=True, colecao="Árvores")
    chamar("fileira", modelos=["family-crossover-suv-42027f", "suburban-pickup-truck-d15ea2", "family-minivan-924de0"], pontos=[[-66, 0], [70, 0]],
           espacamento=31, lado=2.6, sortear=True, semente=5, colecao="Carros")
    chamar("espalhar", modelos=["trimmed-foundation-shrub-616ce0", "columnar-evergreen-shrub-35a00b", "curbside-mailbox-0e0736", "roll-out-wheelie-bin-3b540e"],
           area={"min": [-80, -12], "max": [80, 12]}, quantidade=40, distancia=5, semente=6,
           evitar=[{"caminho": principal, "largura": 9}, {"caminho": travessa, "largura": 9}], longe_de_pecas=2, colecao="Calçada")
    chamar("espalhar", modelos=["broad-canopy-shade-tree-e7c4a2", "broadleaf-oak-997c22", "maple-tree-65fa12"],
           area={"min": [-84, -64], "max": [84, 64]}, quantidade=60, distancia=9, semente=7,
           evitar=[{"min": [-82, -27], "max": [82, 27]}, {"min": [-27, 0], "max": [27, 64]}], colecao="Árvores", afundar=0.1)
    guardar("Bairro", "Cidades", "Rua de bairro com travessa: casas dos dois lados de frente para a rua, postes, árvores de calçada e carros. 170 × 130 m. Peças do kit Neighborhood Pathways.",
            [0, 8, 0], 150, altura=36, espera=12)


def cidade():
    # o lugar do kit de Nova York repetido em 2 × 2, girado, para dar uma cidade maior
    chamar("usar_cenario", nome="nyc-city", nome_da_cena="Cidade")
    info = [c for c in chamar("listar_cenarios")["cenarios"] if "nyc-city" in c["arquivo"].lower()][0]
    lx, ly = info["tamanho_m"]
    passo_x, passo_y = lx + 8, ly + 8
    centro = json.load(open(info["arquivo"], encoding="utf-8"))["cenario"]["centro"]
    for (i, j, giro) in ((1, 0, 180), (0, 1, 180), (1, 1, 0)):
        chamar("usar_cenario", nome=info["nome"], modo="juntar", x=centro[0] + i * passo_x, y=centro[1] + j * passo_y, giro=giro)
    guardar("Cidade", "Cidades", "Cidade de quatro quarteirões: o lugar do kit de Nova York repetido em 2 × 2 (dois deles girados). Prédios, ruas, táxis e gente.",
            [centro[0] + passo_x / 2, centro[1] + passo_y / 2, 0], max(lx, ly) * 2.4, altura=38, espera=25)


RECEITAS = [("planicie", planicie), ("floresta com rua", floresta_com_rua), ("floresta", floresta), ("bairro", bairro), ("cidade", cidade)]

if __name__ == "__main__":
    for nome, fazer in RECEITAS:
        if SO and nome not in SO:
            continue
        fazer()
    print("FIM")
