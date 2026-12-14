//! Suas configurações. Ficam em `config.json` ao lado do programa; edite à vontade.
//! Na primeira vez o arquivo é criado com os valores padrão.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[derive(bevy::prelude::Resource)]
#[serde(default)]
pub struct Config {
    /// Pasta com os modelos Polyfork organizados por tipo (building, prop, character...).
    pub pasta_polyfork: String,
    /// Índice do Polyfork (catalog.json), para nomes, kits e triângulos.
    pub catalogo_polyfork: String,
    /// Pastas com os seus modelos (GLB/glTF). Aparecem na aba "Meus".
    pub pastas_meus_modelos: Vec<String>,
    /// Onde as cenas são salvas.
    pub pasta_cenas: String,
    /// Cena aberta ao iniciar (vazia = a última usada).
    pub cena_inicial: String,
    /// Tamanho da grade em metros.
    pub grade: f32,
    /// Quanto a tecla R gira, em graus.
    pub giro_tecla_r: f32,
    /// Porta do servidor MCP (só no seu computador, 127.0.0.1).
    pub porta_mcp: u16,
    /// Largura máxima da foto que a IA recebe (menor = mais rápido).
    pub foto_largura_max: u32,
    /// Biblioteca de poses dos personagens (edite e acrescente as suas).
    pub arquivo_poses: String,
    /// O programa do Blender.
    pub blender_exe: String,
    /// O add-on/ponte em Python que o Criador roda dentro do Blender.
    pub script_ponte: String,
    /// Onde ficam os .blend que o Criador gera (o arquivo original nunca é sobrescrito).
    pub pasta_blender_saida: String,
    /// Modelos (GLB) que vieram do Blender. Aparecem na aba "Do Blender".
    pub pasta_cache_blender: String,
    /// Pasta dos conversores (node_modules com o three, polyfork.mjs, porteiro.mjs e o cache dos modelos JS).
    pub pasta_conversores: String,
    /// O Node.js (para os modelos JS do Polyfork).
    pub node_exe: String,
    /// Onde ficam os GLB convertidos de FBX, OBJ, STL, USD, .blend, .bbmodel...
    pub pasta_cache_conversoes: String,
    /// Miniaturas do catálogo (baixadas do Polyfork só quando aparecem).
    pub pasta_miniaturas: String,
    /// Arquivos 3D avulsos que você importou (aparecem na aba "Meus").
    pub arquivos_importados: Vec<String>,
    /// Salva sozinho a cada poucos segundos quando algo muda (você e a IA mexem no mesmo arquivo).
    pub salvar_sozinho: bool,
    /// Cor do céu (hex).
    pub cor_ceu: String,
    /// Cor do chão (hex).
    pub cor_chao: String,
    /// Kits de rosto e movimentos do THEIR RETURN (pastas rosto/, movimentos/, julia/).
    pub pasta_kits: String,
    /// Personagens com rosto e movimentos instalados (GLB) e a lista de movimentos.
    pub pasta_personagens_prontos: String,
    /// Biblioteca de cenários prontos (.cena + foto): os lugares dos kits e os que você guardar.
    pub pasta_cenarios: String,
    /// O ffmpeg: lê o som das falas que não for WAV simples (mp3, m4a...) e grava os vídeos dos planos.
    pub ffmpeg_exe: String,
    /// Onde o Criador grava os vídeos dos planos (uma pasta por cena).
    pub pasta_render: String,
    /// Luz e sombra caprichadas (sombra de contato, cantos escurecidos, luz do céu, brilho). false = imagem de antes, mais leve.
    pub imagem_caprichada: bool,
    /// A janela fica sem os efeitos pesados (cantos, contato, bordas, brilho); a foto e o vídeo continuam com tudo.
    pub janela_leve: bool,
}

/// A pasta do projeto: onde ficam `blender/`, `conversores/`, `cenarios/`... Vem de `CRIADOR_RAIZ`, se existir;
/// senão é a pasta de cima quando o programa roda de dentro de `criador/` (o `cargo run`), ou a pasta atual.
pub fn raiz() -> PathBuf {
    if let Ok(r) = std::env::var("CRIADOR_RAIZ") {
        if !r.trim().is_empty() {
            return PathBuf::from(r);
        }
    }
    let aqui = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    match aqui.parent() {
        Some(cima) if cima.join("blender").join("criador_ponte.py").exists() => cima.to_path_buf(),
        _ => aqui,
    }
}

impl Default for Config {
    fn default() -> Self {
        let raiz = raiz();
        let em = |partes: &[&str]| -> String {
            let mut p = raiz.clone();
            for parte in partes {
                p.push(parte);
            }
            p.to_string_lossy().into_owned()
        };
        // sem o pacote completo do Polyfork em modelos/, vale o pacote de demonstração que vem junto (demo/)
        let completo = raiz.join("modelos").join("polyfork").is_dir();
        Config {
            pasta_polyfork: if completo { em(&["modelos", "polyfork"]) } else { em(&["demo", "modelos"]) },
            catalogo_polyfork: if completo { em(&["modelos", "polyfork-catalog", "catalog.json"]) } else { em(&["demo", "catalog.json"]) },
            pastas_meus_modelos: vec![em(&["meus-modelos"])],
            pasta_cenas: em(&["cenas"]),
            cena_inicial: String::new(),
            grade: 0.5,
            giro_tecla_r: 45.0,
            porta_mcp: 7878,
            foto_largura_max: 1280,
            salvar_sozinho: true,
            pasta_conversores: em(&["conversores"]),
            node_exe: "node".into(),
            pasta_cache_conversoes: em(&["cache-conversoes"]),
            arquivos_importados: vec![],
            pasta_miniaturas: em(&["cache-miniaturas"]),
            arquivo_poses: em(&["poses.json"]),
            blender_exe: "blender".into(),
            script_ponte: em(&["blender", "criador_ponte.py"]),
            pasta_blender_saida: em(&["saida-blender"]),
            pasta_cache_blender: em(&["cache-blender"]),
            cor_ceu: "#a9c4dc".into(),
            cor_chao: "#8f9a86".into(),
            pasta_kits: em(&["kits"]),
            pasta_personagens_prontos: em(&["personagens-prontos"]),
            pasta_cenarios: em(&["cenarios"]),
            ffmpeg_exe: "ffmpeg".into(),
            imagem_caprichada: true,
            janela_leve: false,
            pasta_render: em(&["saida-render"]),
        }
    }
}

pub fn caminho_config() -> PathBuf {
    PathBuf::from("config.json")
}

impl Config {
    pub fn carregar() -> Config {
        let caminho = caminho_config();
        match std::fs::read_to_string(&caminho) {
            Ok(texto) => match serde_json::from_str::<Config>(&texto) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("config.json com erro ({e}); usando o padrão sem sobrescrever o arquivo.");
                    Config::default()
                }
            },
            Err(_) => {
                let c = Config::default();
                let _ = c.salvar();
                c
            }
        }
    }

    pub fn salvar(&self) -> Result<(), String> {
        let texto = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(caminho_config(), texto).map_err(|e| e.to_string())
    }
}

pub fn cor_hex(hex: &str) -> bevy::color::Color {
    bevy::color::Srgba::hex(hex.trim_start_matches('#'))
        .map(bevy::color::Color::from)
        .unwrap_or(bevy::color::Color::srgb(0.5, 0.5, 0.5))
}
