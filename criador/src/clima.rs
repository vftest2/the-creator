//! Clima da cena: hora do dia e tempo (dia, madrugada, noite, calor, frio, nublado, chuva...).
//!
//! Um clima é só um conjunto de luzes: cor do céu, sol (cor, força, altura e de onde vem),
//! luz do ambiente, neblina e exposição. Fica guardado na cena em `mundo.clima`:
//! `{"nome": "noite"}` usa o clima pronto; qualquer campo a mais troca só aquele valor
//! (`{"nome": "noite", "neblina": 40}`). A ponte do Blender lê o mesmo campo.

use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use serde_json::{json, Map, Value};

use crate::cena::Cena;
use crate::config::{cor_hex, Config};
use crate::estado::Doc;

/// Marca o sol da janela.
#[derive(Component)]
pub struct Sol;

#[derive(Clone, Debug, PartialEq)]
pub struct Clima {
    pub nome: String,
    pub ceu: String,
    pub sol_cor: String,
    /// força do sol em lux (dia claro = 9000)
    pub sol_forca: f32,
    /// graus acima do horizonte
    pub sol_altura: f32,
    /// de onde o sol vem, em graus em volta do Z: 0 = da frente (-Y), 90 = da direita (+X)
    pub sol_direcao: f32,
    pub ambiente_cor: String,
    /// luz que vem de todo lado (dia = 600)
    pub ambiente: f32,
    /// até onde se enxerga, em metros (0 = sem neblina)
    pub neblina: f32,
    pub neblina_cor: String,
    /// em stops: +1 dobra a claridade da foto
    pub exposicao: f32,
    /// 0 = sem chuva, 1 = aguaceiro
    pub chuva: f32,
    /// 0 = seco, 1 = encharcado (chão brilhando)
    pub molhado: f32,
    /// 0 = parado, 1 = ventania: árvores e mato balançam, chuva e neve caem de lado
    pub vento: f32,
    /// de onde o vento vem, em graus em volta do Z (como o sol): 0 = da frente (-Y), 90 = da direita (+X)
    pub vento_direcao: f32,
    /// 0 = sem neve, 1 = nevasca (flocos caindo)
    pub neve: f32,
    /// 0 = sem neve no chão, 1 = tudo branco
    pub neve_chao: f32,
    /// 0 = sem poças, 1 = poça em quase todo lugar plano do chão
    pub pocas: f32,
    /// 0 = sem folhas, 1 = muita folha solta voando no vento
    pub folhas: f32,
}

struct Pronto {
    nome: &'static str,
    titulo: &'static str,
    quando: &'static str,
    ceu: &'static str,
    sol_cor: &'static str,
    sol_forca: f32,
    sol_altura: f32,
    sol_direcao: f32,
    ambiente_cor: &'static str,
    ambiente: f32,
    neblina: f32,
    neblina_cor: &'static str,
    exposicao: f32,
    chuva: f32,
    molhado: f32,
    vento: f32,
    vento_direcao: f32,
    neve: f32,
    neve_chao: f32,
    pocas: f32,
    folhas: f32,
}

#[rustfmt::skip]
const PRONTOS: &[Pronto] = &[
    Pronto { nome: "dia", titulo: "Dia", quando: "dia claro comum (o padrão)",
        ceu: "", sol_cor: "#fff4e0", sol_forca: 9000.0, sol_altura: 59.0, sol_direcao: 56.0, ambiente_cor: "#ffffff", ambiente: 600.0, neblina: 0.0, neblina_cor: "#c8d4e0", exposicao: 0.0, chuva: 0.0, molhado: 0.0, vento: 0.0, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "madrugada", titulo: "Madrugada", quando: "antes de clarear: quase escuro, azul fundo, névoa baixa",
        ceu: "#080d1c", sol_cor: "#8296e6", sol_forca: 500.0, sol_altura: 28.0, sol_direcao: -120.0, ambiente_cor: "#27356a", ambiente: 150.0, neblina: 140.0, neblina_cor: "#0a1022", exposicao: 1.6, chuva: 0.0, molhado: 0.0, vento: 0.0, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "amanhecer", titulo: "Amanhecer", quando: "o sol nascendo: céu rosado, luz baixa e quente, sombras compridas",
        ceu: "#f0b9a2", sol_cor: "#ffae6e", sol_forca: 4500.0, sol_altura: 8.0, sol_direcao: 100.0, ambiente_cor: "#ffd6c6", ambiente: 420.0, neblina: 320.0, neblina_cor: "#f3c6b4", exposicao: 0.3, chuva: 0.0, molhado: 0.0, vento: 0.0, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "manha", titulo: "Manhã", quando: "manhã fresca: luz limpa, sol ainda baixo",
        ceu: "#bcd6ea", sol_cor: "#ffeccb", sol_forca: 7500.0, sol_altura: 32.0, sol_direcao: 95.0, ambiente_cor: "#eef4ff", ambiente: 560.0, neblina: 0.0, neblina_cor: "#d4e2ee", exposicao: 0.0, chuva: 0.0, molhado: 0.0, vento: 0.0, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "verao", titulo: "Verão (quente)", quando: "meio-dia de calor: sol alto e forte, céu azul vivo, sombras curtas",
        ceu: "#86c0f2", sol_cor: "#fff6d6", sol_forca: 13000.0, sol_altura: 78.0, sol_direcao: 40.0, ambiente_cor: "#fff3d2", ambiente: 760.0, neblina: 0.0, neblina_cor: "#cfe4f6", exposicao: 0.0, chuva: 0.0, molhado: 0.0, vento: 0.0, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "calor_seco", titulo: "Calor seco", quando: "deserto, estiagem: ar amarelado e poeira no fundo",
        ceu: "#ead2a2", sol_cor: "#ffe2a6", sol_forca: 13500.0, sol_altura: 68.0, sol_direcao: 50.0, ambiente_cor: "#ffe6ba", ambiente: 700.0, neblina: 420.0, neblina_cor: "#ead2a2", exposicao: 0.0, chuva: 0.0, molhado: 0.0, vento: 0.0, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "tarde_dourada", titulo: "Tarde dourada", quando: "fim de tarde: luz dourada de lado",
        ceu: "#f1cb94", sol_cor: "#ffb65e", sol_forca: 6800.0, sol_altura: 16.0, sol_direcao: -95.0, ambiente_cor: "#ffdcae", ambiente: 470.0, neblina: 0.0, neblina_cor: "#f1cb94", exposicao: 0.1, chuva: 0.0, molhado: 0.0, vento: 0.0, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "por_do_sol", titulo: "Pôr do sol", quando: "sol no horizonte: céu laranja, tudo avermelhado",
        ceu: "#e98f66", sol_cor: "#ff8242", sol_forca: 3200.0, sol_altura: 4.0, sol_direcao: -100.0, ambiente_cor: "#c78e96", ambiente: 330.0, neblina: 380.0, neblina_cor: "#e9a27e", exposicao: 0.5, chuva: 0.0, molhado: 0.0, vento: 0.1, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "anoitecer", titulo: "Anoitecer", quando: "logo depois do pôr do sol: azul arroxeado, pouca luz",
        ceu: "#46558a", sol_cor: "#8c9ad8", sol_forca: 1100.0, sol_altura: 12.0, sol_direcao: -105.0, ambiente_cor: "#6674ae", ambiente: 260.0, neblina: 0.0, neblina_cor: "#46558a", exposicao: 1.0, chuva: 0.0, molhado: 0.0, vento: 0.0, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "noite", titulo: "Noite", quando: "noite fechada: escuro azulado, só o contorno das coisas",
        ceu: "#0b1326", sol_cor: "#9cb2ff", sol_forca: 650.0, sol_altura: 45.0, sol_direcao: 140.0, ambiente_cor: "#2b3c68", ambiente: 170.0, neblina: 260.0, neblina_cor: "#0c1428", exposicao: 1.4, chuva: 0.0, molhado: 0.0, vento: 0.0, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "luar", titulo: "Noite de lua cheia", quando: "noite clara: a lua desenha sombras",
        ceu: "#172340", sol_cor: "#cbd7ff", sol_forca: 1300.0, sol_altura: 55.0, sol_direcao: 150.0, ambiente_cor: "#364a76", ambiente: 200.0, neblina: 0.0, neblina_cor: "#172340", exposicao: 1.3, chuva: 0.0, molhado: 0.0, vento: 0.0, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "nublado", titulo: "Nublado", quando: "céu fechado: luz cinza e macia, quase sem sombra",
        ceu: "#b3bbc3", sol_cor: "#e0e5ea", sol_forca: 3200.0, sol_altura: 60.0, sol_direcao: 56.0, ambiente_cor: "#d3d9df", ambiente: 950.0, neblina: 450.0, neblina_cor: "#b3bbc3", exposicao: 0.0, chuva: 0.0, molhado: 0.0, vento: 0.25, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "frio", titulo: "Frio (inverno)", quando: "dia gelado: luz azulada, sol baixo e fraco, ar esbranquiçado",
        ceu: "#c9d9e9", sol_cor: "#dcebff", sol_forca: 6000.0, sol_altura: 24.0, sol_direcao: 70.0, ambiente_cor: "#c9dcf5", ambiente: 680.0, neblina: 340.0, neblina_cor: "#d9e5f1", exposicao: 0.0, chuva: 0.0, molhado: 0.0, vento: 0.3, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "neblina", titulo: "Neblina", quando: "cerração: some tudo a 60 m",
        ceu: "#c5c9cd", sol_cor: "#e6e8ea", sol_forca: 2600.0, sol_altura: 40.0, sol_direcao: 56.0, ambiente_cor: "#d9dcdf", ambiente: 850.0, neblina: 60.0, neblina_cor: "#c5c9cd", exposicao: 0.0, chuva: 0.0, molhado: 0.0, vento: 0.0, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "chuva", titulo: "Chuva", quando: "dia de chuva: escuro, cinza-azulado, fundo apagado",
        ceu: "#6c7885", sol_cor: "#b2bec9", sol_forca: 2200.0, sol_altura: 55.0, sol_direcao: 56.0, ambiente_cor: "#8d99a5", ambiente: 560.0, neblina: 130.0, neblina_cor: "#6c7885", exposicao: 0.2, chuva: 0.55, molhado: 0.8, vento: 0.35, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.3, folhas: 0.0 },
    Pronto { nome: "tempestade", titulo: "Tempestade", quando: "céu de chumbo, quase noite em pleno dia",
        ceu: "#39414e", sol_cor: "#9aa6b6", sol_forca: 1300.0, sol_altura: 50.0, sol_direcao: 56.0, ambiente_cor: "#5f6a7a", ambiente: 380.0, neblina: 110.0, neblina_cor: "#39414e", exposicao: 0.6, chuva: 1.0, molhado: 1.0, vento: 0.85, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.7, folhas: 0.6 },
    Pronto { nome: "chuva_forte", titulo: "Chuva forte", quando: "aguaceiro de dia: muita chuva, chão encharcado, fundo sumindo",
        ceu: "#566070", sol_cor: "#a8b4c2", sol_forca: 1700.0, sol_altura: 55.0, sol_direcao: 56.0, ambiente_cor: "#7c8896", ambiente: 470.0, neblina: 85.0, neblina_cor: "#566070", exposicao: 0.4, chuva: 1.0, molhado: 1.0, vento: 0.55, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.6, folhas: 0.2 },
    Pronto { nome: "noite_chuva", titulo: "Noite de chuva forte", quando: "noite fechada com aguaceiro: quase tudo escuro, só as luzes postas (posto, loja, farol) aparecem e riscam o asfalto molhado",
        ceu: "#070a12", sol_cor: "#8ea2e6", sol_forca: 260.0, sol_altura: 50.0, sol_direcao: 140.0, ambiente_cor: "#222c48", ambiente: 95.0, neblina: 90.0, neblina_cor: "#090d18", exposicao: 1.2, chuva: 1.0, molhado: 1.0, vento: 0.5, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.6, folhas: 0.15 },
    Pronto { nome: "noite_nevoa", titulo: "Noite com névoa", quando: "noite parada e úmida: névoa baixa, luzes com halo",
        ceu: "#0d1424", sol_cor: "#a6b8f4", sol_forca: 600.0, sol_altura: 40.0, sol_direcao: 140.0, ambiente_cor: "#2c3a60", ambiente: 170.0, neblina: 70.0, neblina_cor: "#141c30", exposicao: 1.4, chuva: 0.0, molhado: 0.35, vento: 0.0, vento_direcao: 45.0, neve: 0.0, neve_chao: 0.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "ventania", titulo: "Ventania", quando: "dia de vento forte: árvores e mato curvados para um lado, céu limpo e frio",
        ceu: "#9fb3c6", sol_cor: "#f2f0e6", sol_forca: 6500.0, sol_altura: 45.0, sol_direcao: 56.0, ambiente_cor: "#dfe6ee", ambiente: 700.0, neblina: 380.0, neblina_cor: "#b9c7d4", exposicao: 0.0, chuva: 0.0, molhado: 0.0, vento: 1.0, vento_direcao: 90.0, neve: 0.0, neve_chao: 0.0, pocas: 0.0, folhas: 0.7 },
    Pronto { nome: "neve", titulo: "Neve caindo", quando: "nevando de leve: flocos descendo devagar, chão e telhados brancos, luz clara e fria",
        ceu: "#d4dbe3", sol_cor: "#eef3ff", sol_forca: 3500.0, sol_altura: 30.0, sol_direcao: 70.0, ambiente_cor: "#e4ecf6", ambiente: 900.0, neblina: 220.0, neblina_cor: "#d4dbe3", exposicao: 0.0, chuva: 0.0, molhado: 0.0, vento: 0.15, vento_direcao: 45.0, neve: 0.55, neve_chao: 0.85, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "nevasca", titulo: "Nevasca", quando: "tempestade de neve: vento forte, flocos de lado, quase não se enxerga",
        ceu: "#aab3bd", sol_cor: "#dfe6f0", sol_forca: 1800.0, sol_altura: 35.0, sol_direcao: 70.0, ambiente_cor: "#c9d2dc", ambiente: 750.0, neblina: 70.0, neblina_cor: "#b9c2cc", exposicao: 0.3, chuva: 0.0, molhado: 0.0, vento: 0.9, vento_direcao: 60.0, neve: 1.0, neve_chao: 1.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "inverno", titulo: "Inverno (neve no chão)", quando: "depois da nevada: tudo branco, céu limpo, sol baixo e frio, sem nevar",
        ceu: "#b9d3ec", sol_cor: "#f4f8ff", sol_forca: 8000.0, sol_altura: 22.0, sol_direcao: 80.0, ambiente_cor: "#e2ecf8", ambiente: 760.0, neblina: 380.0, neblina_cor: "#d8e4f0", exposicao: -0.2, chuva: 0.0, molhado: 0.0, vento: 0.1, vento_direcao: 45.0, neve: 0.0, neve_chao: 1.0, pocas: 0.0, folhas: 0.0 },
    Pronto { nome: "noite_neve", titulo: "Noite de neve", quando: "noite nevando: flocos brilhando nas luzes postas, chão branco",
        ceu: "#0e1626", sol_cor: "#a9bcf2", sol_forca: 700.0, sol_altura: 45.0, sol_direcao: 140.0, ambiente_cor: "#3a4a72", ambiente: 220.0, neblina: 160.0, neblina_cor: "#18223a", exposicao: 1.3, chuva: 0.0, molhado: 0.0, vento: 0.25, vento_direcao: 45.0, neve: 0.5, neve_chao: 0.9, pocas: 0.0, folhas: 0.0 },
];

fn do_pronto(p: &Pronto, config: &Config) -> Clima {
    Clima {
        nome: p.nome.into(),
        // o "dia" usa a cor do céu das suas configurações
        ceu: if p.ceu.is_empty() { config.cor_ceu.clone() } else { p.ceu.into() },
        sol_cor: p.sol_cor.into(),
        sol_forca: p.sol_forca,
        sol_altura: p.sol_altura,
        sol_direcao: p.sol_direcao,
        ambiente_cor: p.ambiente_cor.into(),
        ambiente: p.ambiente,
        neblina: p.neblina,
        neblina_cor: p.neblina_cor.into(),
        exposicao: p.exposicao,
        chuva: p.chuva,
        molhado: p.molhado,
        vento: p.vento,
        vento_direcao: p.vento_direcao,
        neve: p.neve,
        neve_chao: p.neve_chao,
        pocas: p.pocas,
        folhas: p.folhas,
    }
}

fn sem_acento(t: &str) -> String {
    t.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' => 'u',
            'ç' => 'c',
            ' ' | '-' => '_',
            c => c,
        })
        .collect()
}

fn achar(nome: &str) -> Option<&'static Pronto> {
    let n = sem_acento(nome);
    let n = match n.as_str() {
        "quente" | "calor" | "meio_dia" => "verao",
        "gelado" => "frio",
        "nevando" | "nevada" | "nevar" | "flocos" => "neve",
        "tempestade_de_neve" | "blizzard" => "nevasca",
        "neve_no_chao" | "branco" => "inverno",
        "noite_de_neve" | "neve_noite" | "noite_nevando" => "noite_neve",
        "vento" | "ventoso" | "vendaval" | "vento_forte" => "ventania",
        "noturno" => "noite",
        "entardecer" | "por_do_sol" => "por_do_sol",
        "crepusculo" => "anoitecer",
        "lua" | "lua_cheia" => "luar",
        "aurora" | "nascer_do_sol" => "amanhecer",
        "deserto" | "seco" => "calor_seco",
        "tarde" | "dourada" => "tarde_dourada",
        "cerracao" | "nevoa" => "neblina",
        "aguaceiro" | "temporal" | "chuva_pesada" => "chuva_forte",
        "noite_chuvosa" | "chuva_noite" | "chuva_forte_noite" | "noite_de_chuva" => "noite_chuva",
        outro => outro,
    }
    .to_string();
    PRONTOS.iter().find(|p| p.nome == n).or_else(|| PRONTOS.iter().find(|p| sem_acento(p.titulo) == n))
}

/// O clima da cena: o pronto do nome guardado, com os valores trocados à mão por cima.
pub fn da_cena(cena: &Cena, config: &Config) -> Clima {
    let guardado = cena.mundo.extra.get("clima").and_then(|v| v.as_object());
    let nome = guardado.and_then(|g| g.get("nome")).and_then(|v| v.as_str()).unwrap_or("dia");
    let mut c = do_pronto(achar(nome).unwrap_or(&PRONTOS[0]), config);
    if let Some(g) = guardado {
        let num = |k: &str| g.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
        let txt = |k: &str| g.get(k).and_then(|v| v.as_str()).map(String::from);
        if let Some(v) = txt("ceu") { c.ceu = v }
        if let Some(v) = txt("sol_cor") { c.sol_cor = v }
        if let Some(v) = num("sol_forca") { c.sol_forca = v.max(0.0) }
        if let Some(v) = num("sol_altura") { c.sol_altura = v.clamp(1.0, 90.0) }
        if let Some(v) = num("sol_direcao") { c.sol_direcao = v }
        if let Some(v) = txt("ambiente_cor") { c.ambiente_cor = v }
        if let Some(v) = num("ambiente") { c.ambiente = v.max(0.0) }
        if let Some(v) = num("neblina") { c.neblina = v.max(0.0) }
        if let Some(v) = txt("neblina_cor") { c.neblina_cor = v }
        if let Some(v) = num("exposicao") { c.exposicao = v }
        if let Some(v) = num("chuva") { c.chuva = v.clamp(0.0, 1.0) }
        if let Some(v) = num("molhado") { c.molhado = v.clamp(0.0, 1.0) }
        if let Some(v) = num("vento") { c.vento = v.clamp(0.0, 1.5) }
        if let Some(v) = num("vento_direcao") { c.vento_direcao = v }
        if let Some(v) = num("neve") { c.neve = v.clamp(0.0, 1.0) }
        if let Some(v) = num("neve_chao") { c.neve_chao = v.clamp(0.0, 1.0) }
        if let Some(v) = num("pocas") { c.pocas = v.clamp(0.0, 1.0) }
        if let Some(v) = num("folhas") { c.folhas = v.clamp(0.0, 1.0) }
    }
    c
}

pub fn para_json(c: &Clima) -> Value {
    json!({
        "nome": c.nome, "ceu": c.ceu, "sol_cor": c.sol_cor, "sol_forca": c.sol_forca, "sol_altura": c.sol_altura,
        "sol_direcao": c.sol_direcao, "ambiente_cor": c.ambiente_cor, "ambiente": c.ambiente,
        "neblina": c.neblina, "neblina_cor": c.neblina_cor, "exposicao": c.exposicao, "chuva": c.chuva, "molhado": c.molhado,
        "vento": c.vento, "vento_direcao": c.vento_direcao, "neve": c.neve, "neve_chao": c.neve_chao, "pocas": c.pocas, "folhas": c.folhas,
    })
}

/// Troca o clima da cena. `ajustes` são os valores trocados à mão (podem vir vazios).
pub fn definir(cena: &mut Cena, nome: &str, ajustes: Map<String, Value>) -> Result<(), String> {
    let p = achar(nome).ok_or_else(|| format!("não conheço o clima '{nome}'; os prontos são: {}", PRONTOS.iter().map(|p| p.nome).collect::<Vec<_>>().join(", ")))?;
    let mut g = Map::new();
    g.insert("nome".into(), json!(p.nome));
    for (k, v) in ajustes {
        if CAMPOS.contains(&k.as_str()) {
            g.insert(k, v);
        }
    }
    if p.nome == "dia" && g.len() == 1 {
        cena.mundo.extra.remove("clima");
    } else {
        cena.mundo.extra.insert("clima".into(), Value::Object(g));
    }
    Ok(())
}

pub const CAMPOS: &[&str] = &["ceu", "sol_cor", "sol_forca", "sol_altura", "sol_direcao", "ambiente_cor", "ambiente", "neblina", "neblina_cor", "exposicao", "chuva", "molhado", "vento", "vento_direcao", "neve", "neve_chao", "pocas", "folhas"];

/// Para onde o vento sopra (eixos do Blender, x e y, comprimento 1). `vento_direcao` diz de onde ele vem.
pub fn rumo_do_vento(c: &Clima) -> [f32; 2] {
    let d = c.vento_direcao.to_radians();
    [-d.sin(), d.cos()]
}

/// Onde o sol fica (no Bevy), olhando para o centro.
fn lugar_do_sol(c: &Clima) -> Vec3 {
    let alt = c.sol_altura.to_radians();
    let dir = c.sol_direcao.to_radians();
    let blender = [dir.sin() * alt.cos(), -dir.cos() * alt.cos(), alt.sin()];
    crate::cena::blender_para_bevy(blender) * 80.0
}

/// Põe o sol e a neblina do clima na janela (céu, ambiente e exposição ficam em `efeitos`, junto dos efeitos do plano).
pub fn aplicar_clima(
    mut commands: Commands,
    doc: Res<Doc>,
    config: Res<Config>,
    mut ultimo: Local<Option<Clima>>,
    mut sois: Query<(&mut DirectionalLight, &mut Transform), With<Sol>>,
    cameras: Query<(Entity, Option<&DistanceFog>), With<Camera3d>>,
) {
    let c = da_cena(&doc.cena, &config);
    let mudou = ultimo.as_ref() != Some(&c);
    // câmeras novas (a da foto nasce depois) também precisam da neblina
    let falta_neblina = c.neblina > 0.0 && cameras.iter().any(|(_, f)| f.is_none());
    if !mudou && !falta_neblina {
        return;
    }
    for (mut luz, mut t) in &mut sois {
        luz.color = cor_hex(&c.sol_cor);
        luz.illuminance = c.sol_forca;
        *t = Transform::from_translation(lugar_do_sol(&c)).looking_at(Vec3::ZERO, Vec3::Y);
    }
    for (e, _) in &cameras {
        if c.neblina > 0.0 {
            let cor = cor_hex(&c.neblina_cor);
            commands.entity(e).insert(DistanceFog { color: cor, falloff: FogFalloff::from_visibility(c.neblina), ..default() });
        } else {
            commands.entity(e).remove::<DistanceFog>();
        }
    }
    *ultimo = Some(c);
}

// ---------------------------------------------------------------- MCP

pub fn ferramentas() -> Value {
    let num = |d: &str| json!({"type":"number","description":d});
    let nomes: Vec<&str> = PRONTOS.iter().map(|p| p.nome).collect();
    json!([
        {"name":"clima","description":"Clima da cena (hora do dia e tempo): troca céu, sol, luz do ambiente, neblina, chuva, chão molhado, vento, neve e exposição de uma vez. Sem argumentos, mostra o clima atual e a lista dos prontos com quando usar cada um. Com 'nome' troca; os outros campos ajustam só aquele valor por cima do pronto. Vale na janela, na foto e no Blender. Confira com `foto`.",
         "inputSchema":{"type":"object","properties":{
            "nome":{"type":"string","enum":nomes,"description":"clima pronto (aceita também: quente, inverno, noturno, crepúsculo, lua cheia, deserto...)"},
            "ceu":{"type":"string","description":"cor do céu, hex"},
            "sol_cor":{"type":"string","description":"cor do sol (ou da lua), hex"},
            "sol_forca":num("lux: dia claro 9000, verão 13000, noite 650"),
            "sol_altura":num("graus acima do horizonte: 5 = sombras compridas, 80 = a pino"),
            "sol_direcao":num("de onde vem, graus em volta do Z: 0 = da frente (-Y), 90 = da direita"),
            "ambiente_cor":{"type":"string","description":"cor da luz que vem de todo lado, hex"},
            "ambiente":num("força dessa luz: dia 600"),
            "neblina":num("até onde se enxerga, em metros (0 = sem neblina)"),
            "neblina_cor":{"type":"string"},
            "exposicao":num("stops: +1 dobra a claridade"),
            "chuva":num("0 a 1: riscos de chuva caindo (0.5 média, 1 aguaceiro)"),
            "molhado":num("0 a 1: chão e objetos molhados, mais escuros e brilhando (as luzes riscam o asfalto)"),
            "vento":num("0 a 1: árvores, palmeiras e mato balançam e se curvam; chuva e neve caem de lado (0.3 brisa, 1 ventania)"),
            "vento_direcao":num("de onde o vento vem, graus em volta do Z (como o sol): 0 = da frente (-Y), 90 = da direita (+X); as árvores se curvam para o lado oposto"),
            "neve":num("0 a 1: flocos de neve caindo (0.5 nevando, 1 nevasca)"),
            "neve_chao":num("0 a 1: neve no chão e no alto das coisas (1 = tudo branco)"),
            "pocas":num("0 a 1: poças de água nos lugares planos do chão (os respingos da chuva aparecem sozinhos com 'chuva')"),
            "folhas":num("0 a 1: folhas soltas voando na direção e na força do vento (0.6 tempestade)")}}}
    ])
}

pub fn executar(a: &Value, doc: &mut Doc, config: &Config, registro: &mut crate::estado::Registro) -> Result<Value, String> {
    let ajustes: Map<String, Value> = a.as_object().map(|o| o.iter().filter(|(k, _)| CAMPOS.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
    let nome = a.get("nome").and_then(|v| v.as_str()).map(String::from);
    if nome.is_some() || !ajustes.is_empty() {
        let atual = da_cena(&doc.cena, config);
        // só ajustes: ficam por cima do clima que já está (com os ajustes de antes)
        let (nome, mut todos) = match nome {
            Some(n) => (n, Map::new()),
            None => (
                atual.nome.clone(),
                doc.cena.mundo.extra.get("clima").and_then(|v| v.as_object()).cloned().unwrap_or_default(),
            ),
        };
        todos.remove("nome");
        todos.extend(ajustes);
        let mut erro = None;
        doc.editar(|c| {
            if let Err(e) = definir(c, &nome, todos) {
                erro = Some(e);
            }
        });
        if let Some(e) = erro {
            return Err(e);
        }
        registro.add(format!("IA trocou o clima para {}", da_cena(&doc.cena, config).nome));
    }
    if a.as_object().is_some_and(|o| !o.is_empty()) {
        return Ok(json!({"clima": para_json(&da_cena(&doc.cena, config))}));
    }
    Ok(json!({
        "clima": para_json(&da_cena(&doc.cena, config)),
        "prontos": PRONTOS.iter().map(|p| json!({"nome": p.nome, "titulo": p.titulo, "quando": p.quando})).collect::<Vec<_>>(),
    }))
}

// ---------------------------------------------------------------- interface

/// Caixinha de escolha na barra de cima.
pub fn escolher(ui: &mut bevy_egui::egui::Ui, doc: &mut Doc, config: &Config, registro: &mut crate::estado::Registro) {
    use bevy_egui::egui;
    let atual = da_cena(&doc.cena, config);
    let titulo = achar(&atual.nome).map(|p| p.titulo).unwrap_or("Dia");
    let mut novo = None;
    egui::ComboBox::from_id_salt("clima")
        .selected_text(format!("Clima: {titulo}"))
        .height(420.0)
        .show_ui(ui, |ui| {
            for p in PRONTOS {
                if ui.selectable_label(p.nome == atual.nome, p.titulo).on_hover_text(p.quando).clicked() {
                    novo = Some(p.nome);
                }
            }
        })
        .response
        .on_hover_text("hora do dia e tempo: troca céu, sol, luz e neblina (vale também no Blender)");
    if let Some(n) = novo {
        doc.editar(|c| {
            let _ = definir(c, n, Map::new());
        });
        registro.add(format!("Clima: {}", achar(n).map(|p| p.titulo).unwrap_or(n)));
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn clima_padrao_e_o_dia_das_configuracoes() {
        let config = Config::default();
        let c = da_cena(&Cena::default(), &config);
        assert_eq!(c.nome, "dia");
        assert_eq!(c.ceu, config.cor_ceu);
        assert_eq!(c.sol_forca, 9000.0);
    }

    #[test]
    fn ajuste_fica_por_cima_do_pronto_e_apelido_vale() {
        let config = Config::default();
        let mut cena = Cena::default();
        let mut aj = Map::new();
        aj.insert("neblina".into(), json!(40));
        aj.insert("coisa_estranha".into(), json!(1));
        definir(&mut cena, "Noturno", aj).unwrap();
        let c = da_cena(&cena, &config);
        assert_eq!(c.nome, "noite");
        assert_eq!(c.neblina, 40.0);
        assert!(cena.mundo.extra["clima"].get("coisa_estranha").is_none());
        // voltar ao dia sem ajustes limpa o campo
        definir(&mut cena, "dia", Map::new()).unwrap();
        assert!(!cena.mundo.extra.contains_key("clima"));
        assert!(definir(&mut cena, "marciano", Map::new()).is_err());
    }
}
