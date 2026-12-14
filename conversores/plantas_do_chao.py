"""Faz blender/plantas_do_chao.json: as plantas das áreas do chão (milho, trigo, girassol, flores), usadas pelo Criador
(miudezas.rs) e pela ponte do Blender. Rode de novo depois de mudar uma planta: python conversores/plantas_do_chao.py

Cada planta tem 6 variações de perto e 6 de longe (poucos triângulos). Um triângulo é [x,y,z, x,y,z, x,y,z, cor] em
milímetros (Z para cima, pé no zero) e o número da cor na lista da planta."""
import json, math, os, random

def faz():
    saida = {}

    class M:
        def __init__(s): s.t, s.c = [], []
        def cor(s, c):
            c = [round(v, 4) for v in c]
            if c not in s.c: s.c.append(c)
            return s.c.index(c)
        def tri(s, a, b, c, cor): s.t.append([int(round(v * 1000)) for p in (a, b, c) for v in p] + [s.cor(cor)])
        def quad(s, a, b, c, d, cor): s.tri(a, b, c, cor); s.tri(a, c, d, cor)

    def haste(m, h, r0, r1, cor, dx=0.0, dy=0.0):
        for lx, ly in ((1, 0), (0, 1)):
            m.quad((-lx * r0, -ly * r0, 0), (lx * r0, ly * r0, 0), (dx + lx * r1, dy + ly * r1, h), (dx - lx * r1, dy - ly * r1, h), cor)

    def folha(m, z, ang, comp, larg, sobe, cai, cor, partes=2, x0=0.0, y0=0.0, torce=0.0):
        """Folha comprida que sai da haste, sobe e cai em arco."""
        c, s = math.cos(ang), math.sin(ang)
        ct, st = math.cos(torce), math.sin(torce)
        p = lambda t, l: (x0 + c * comp * t - s * l * ct, y0 + s * comp * t + c * l * ct, z + comp * (sobe * t - cai * t * t) + l * st)
        meio = 0.45
        esc = tuple(v * 0.8 for v in cor)
        if partes == 1:
            m.tri(p(0, -larg), p(0, larg), p(1, 0), cor)
            return
        m.quad(p(0, -larg * 0.5), p(0, larg * 0.5), p(meio, larg), p(meio, -larg), esc)
        m.tri(p(meio, -larg), p(meio, larg), p(1, 0), cor)

    def fuso(m, base, topo, r, cor, lados=3):
        """Espiga: dois cones pelo meio."""
        mx = [(a * 0.6 + b * 0.4) for a, b in zip(base, topo)]
        an = [(mx[0] + math.cos(i * math.tau / lados) * r, mx[1] + math.sin(i * math.tau / lados) * r, mx[2]) for i in range(lados)]
        for i in range(lados):
            j = (i + 1) % lados
            m.tri(base, an[j], an[i], tuple(v * 0.8 for v in cor)); m.tri(an[i], an[j], topo, cor)

    def milho(m, r, longe, seco):
        verde, talo, espiga, pendao = ((0.30, 0.20, 0.06), (0.32, 0.23, 0.09), (0.36, 0.22, 0.05), (0.28, 0.19, 0.08)) if seco else ((0.075, 0.19, 0.022), (0.12, 0.22, 0.04), (0.17, 0.27, 0.05), (0.42, 0.30, 0.08))
        h = 1.9 + 0.2 * r.random()
        n = 6 if longe else 9
        if longe: m.quad((-0.03, 0, 0), (0.03, 0, 0), (0.02, 0, h), (-0.02, 0, h), talo)
        else: haste(m, h, 0.017, 0.009, talo)
        a0 = r.random() * math.tau
        for i in range(n):
            f = i / (n - 1)
            comp = (0.50 + 0.38 * math.sin(math.pi * (0.15 + 0.75 * f))) * (0.9 + 0.2 * r.random()) * (0.75 if seco else 1)
            claro = 0.8 + 0.5 * f
            folha(m, 0.18 + f * (h - 0.42), a0 + i * math.pi + (r.random() - 0.5) * 1.5, comp, 0.13 if longe else 0.062, 1.35 + 0.3 * f, (2.1 if seco else 1.45) - 0.45 * f + 0.25 * r.random(), tuple(v * claro for v in verde), 1 if longe else 2, torce=(0.75 if i % 2 else -0.75))
        if longe: m.tri((-0.05, 0, h), (0.05, 0, h), (0, 0, h + 0.25), pendao); return
        for k in range(1 + (r.random() < 0.5)):
            a, z = a0 + k * math.pi + 0.4, 0.85 + 0.22 * k
            fuso(m, (math.cos(a) * 0.015, math.sin(a) * 0.015, z), (math.cos(a) * 0.10, math.sin(a) * 0.10, z + 0.26), 0.035, espiga)
        for i in range(4):
            a = a0 + i * math.tau / 4
            m.tri((-math.sin(a) * 0.010, math.cos(a) * 0.010, h - 0.02), (math.sin(a) * 0.010, -math.cos(a) * 0.010, h - 0.02), (math.cos(a) * 0.10, math.sin(a) * 0.10, h + 0.22), pendao)

    def trigo(m, r, longe, _):
        ouro, palha = (0.52, 0.34, 0.085), (0.40, 0.29, 0.08)
        for i in range(5 if longe else 6):
            a, d = r.random() * math.tau, 0.11 * math.sqrt(r.random())
            x, y, h = math.cos(a) * d, math.sin(a) * d, 0.72 + 0.16 * r.random()
            dx, dy = x + (r.random() - 0.5) * 0.12, y + (r.random() - 0.5) * 0.12
            g = r.random() * math.pi; lx, ly = math.cos(g), math.sin(g)
            w = 0.014 if longe else 0.005
            m.tri((x - lx * w, y - ly * w, 0), (x + lx * w, y + ly * w, 0), (dx, dy, h), palha)
            e, q = (0.040, 0.19) if longe else (0.016, 0.15)
            tx, ty = dx + (dx - x) * 0.5, dy + (dy - y) * 0.5
            o = tuple(v * (0.85 + 0.3 * r.random()) for v in ouro)
            m.quad((dx, dy, h - 0.03), ((dx + tx) / 2 + lx * e, (dy + ty) / 2 + ly * e, h + q * 0.4), (tx, ty, h + q), ((dx + tx) / 2 - lx * e, (dy + ty) / 2 - ly * e, h + q * 0.4), o)

    def girassol(m, r, longe, _):
        verde, folhac, petala, miolo = (0.10, 0.19, 0.035), (0.07, 0.17, 0.025), (0.83, 0.42, 0.015), (0.075, 0.032, 0.010)
        h = 1.45 + 0.2 * r.random()
        if longe: m.quad((-0.025, 0, 0), (0.025, 0, 0), (0.02, 0, h), (-0.02, 0, h), verde)
        else: haste(m, h, 0.016, 0.012, verde)
        n = 3 if longe else 7
        for i in range(n):
            f = i / n
            folha(m, 0.2 + f * (h - 0.45), i * 2.4 + r.random(), 0.36 - 0.12 * f, 0.13 - 0.03 * f, 0.55, 0.85, tuple(v * (0.85 + 0.4 * f) for v in folhac), 1 if longe else 2)
        # a flor olha para a frente (-Y) e um pouco para cima
        inc = 0.35 + 0.2 * r.random(); c, s = math.cos(inc), math.sin(inc)
        p = lambda x, z, y=0.0: (x, -0.03 - y * c - z * 0 + z * s * 1.0, h + z * c + y * s)
        raio, np = 0.135, 7 if longe else 13
        for i in range(np):
            a, w = i * math.tau / np, math.pi / np * 1.05
            m.tri(p(math.cos(a - w) * raio * 0.9, math.sin(a - w) * raio * 0.9), p(math.cos(a + w) * raio * 0.9, math.sin(a + w) * raio * 0.9), p(math.cos(a) * raio * 1.95, math.sin(a) * raio * 1.95, 0.02), tuple(v * (0.85 + 0.25 * (i % 2)) for v in petala))
        nd = 5 if longe else 8
        for i in range(nd):
            a, b = i * math.tau / nd, (i + 1) * math.tau / nd
            m.tri(p(0, 0, 0.03), p(math.cos(a) * raio, math.sin(a) * raio, 0.012), p(math.cos(b) * raio, math.sin(b) * raio, 0.012), miolo)

    CORES = [(0.80, 0.78, 0.70), (0.85, 0.50, 0.02), (0.70, 0.11, 0.25), (0.28, 0.10, 0.52), (0.68, 0.035, 0.025), (0.12, 0.20, 0.70)]
    def flores(m, r, longe, _, v=0):
        verde, cor = (0.08, 0.18, 0.03), CORES[v % 6]
        for k in range(1 if longe else 2 + (r.random() < 0.5)):
            a, d = r.random() * math.tau, 0.07 * k
            x, y, h = math.cos(a) * d, math.sin(a) * d, 0.26 + 0.16 * r.random()
            g = r.random() * math.pi; lx, ly = math.cos(g) * 0.006, math.sin(g) * 0.006
            m.tri((x - lx, y - ly, 0), (x + lx, y + ly, 0), (x, y, h), verde)
            if not longe: folha(m, 0.02, a + 1.5, 0.14, 0.018, 1.1, 0.8, verde, 1, x, y)
            n, R = (4, 0.075) if longe else (5, 0.062)
            for i in range(n):
                b, w = g + i * math.tau / n, math.pi / n * 0.95
                m.tri((x, y, h), (x + math.cos(b - w) * R, y + math.sin(b - w) * R, h + 0.038), (x + math.cos(b + w) * R, y + math.sin(b + w) * R, h + 0.038), tuple(q * (0.85 + 0.2 * (i % 2)) for q in cor))
            if not longe: m.tri((x - 0.012, y - 0.007, h + 0.014), (x + 0.012, y - 0.007, h + 0.014), (x, y + 0.014, h + 0.014), (0.75, 0.40, 0.02) if v % 6 != 1 else (0.25, 0.09, 0.01))

    # fileira: metros entre fileiras e entre pés; solto: quanto sai do lugar certo (1 = espalhado); mole: quanto o vento dobra
    for nome, f, args in (("milho", milho, (0,)), ("milho_seco", milho, (1,)), ("trigo", trigo, (0,)), ("girassol", girassol, (0,)), ("flores", flores, (0,))):
        entre, pes, solto, mole, perto, vira = {"trigo": (0.26, 0.24, 0.7, 0.85, 24.0, 1), "girassol": (0.75, 0.5, 0.25, 0.22, 34.0, 0.08), "flores": (0.34, 0.34, 1.0, 0.7, 26.0, 1)}.get(nome, (0.75, 0.34, 0.25, 0.32, 34.0, 1))
        d = {"fileira": entre, "pe": pes, "solto": solto, "mole": mole, "perto": perto, "vira": vira, "cores": None, "de_perto": [], "de_longe": []}
        m = M()
        for longe in (0, 1):
            for v in range(6):
                m.t = []
                r = random.Random("%s%d" % (nome.split("_")[0], v))
                f(m, r, longe, *args, **({"v": v} if f is flores else {}))
                d["de_longe" if longe else "de_perto"].append(m.t)
        d["cores"] = m.c
        d["altura"] = max(t[i] for t in d["de_perto"][0] for i in (2, 5, 8)) / 1000
        saida[nome] = d
    return saida

if __name__ == "__main__":
    q = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "blender", "plantas_do_chao.json")
    s = faz()
    json.dump(s, open(q, "w", encoding="utf-8"), separators=(",", ":"))
    for k, v in s.items(): print(k, "altura", v["altura"], "perto", [len(t) for t in v["de_perto"]], "longe", [len(t) for t in v["de_longe"]], len(v["cores"]), "cores")
    print(os.path.getsize(q), "bytes")
