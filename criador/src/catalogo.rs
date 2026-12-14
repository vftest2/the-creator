//! O catálogo de compras do modo construção: os modelos Polyfork no disco e os seus modelos.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bevy::prelude::Resource;
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub id: String,
    pub titulo: String,
    /// building, prop, vehicle, character, terrain, animal, attachment, hand, ultra, meus
    pub tipo: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub triangulos: Option<u64>,
    pub arquivo: String,
    /// Arquivo original quando precisa (ou precisou) de conversão: FBX, OBJ, STL, USD, .blend, .bbmodel...
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<String>,
    /// Ainda não convertido para GLB (converte na primeira vez que for usado).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub converter: bool,
    /// Imagem do modelo (Polyfork), baixada só quando aparece na tela.
    #[serde(skip)]
    pub miniatura: Option<String>,
    /// É um boneco (vai na aba Personagens e pode ser corpo de ficha): os do Polyfork e as pessoas da Yala.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub personagem: bool,
    #[serde(skip)]
    busca: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Kit {
    pub id: String,
    pub titulo: String,
}

#[derive(Resource, Default)]
pub struct Catalogo {
    pub itens: Vec<Item>,
    pub kits: Vec<Kit>,
    por_id: HashMap<String, usize>,
    pub avisos: Vec<String>,
}

/// Abas na ordem em que aparecem, com o nome em português.
pub const ABAS: &[(&str, &str)] = &[
    ("", "Tudo"),
    ("building", "Prédios"),
    ("prop", "Objetos"),
    ("vehicle", "Veículos"),
    ("terrain", "Terreno"),
    ("character", "Personagens"),
    ("animal", "Animais"),
    ("attachment", "Acessórios"),
    ("hand", "Mãos"),
    ("ultra", "Detalhados"),
    ("meus", "Meus"),
    ("blender", "Do Blender"),
];

pub fn nome_aba(tipo: &str) -> &str {
    ABAS.iter().find(|(t, _)| *t == tipo).map(|(_, n)| *n).unwrap_or(tipo)
}

fn normaliza(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ã' | 'â' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'õ' | 'ô' => 'o',
            'ú' => 'u',
            'ç' => 'c',
            '-' | '_' => ' ',
            c => c,
        })
        .collect()
}

fn titulo_do_arquivo(stem: &str) -> String {
    // "park-bench-1a2b3c" → "Park bench"
    let partes: Vec<&str> = stem.split('-').collect();
    let mut fim = partes.len();
    while fim > 1 && partes[fim - 1].len() >= 6 && partes[fim - 1].chars().all(|c| c.is_ascii_hexdigit()) {
        fim -= 1;
    }
    let sem_hash = &partes[..fim];
    let mut t = sem_hash.join(" ");
    if let Some(p) = t.get_mut(0..1) {
        p.make_ascii_uppercase();
    }
    t
}

impl Catalogo {
    /// Catálogo completo segundo as configurações: Polyfork, os seus e o que veio do Blender.
    pub fn carregar_com(config: &crate::config::Config) -> Catalogo {
        let mut c = Catalogo::carregar(&config.pasta_polyfork, &config.catalogo_polyfork, &config.pastas_meus_modelos);
        let raiz = Path::new(&config.pasta_cache_blender);
        for arq in arquivos_3d_recursivo(raiz) {
            let stem = arq.file_stem().unwrap_or_default().to_string_lossy().to_string();
            // "m_P_calcada_1a2b3c" → "P calcada"; a pasta diz de qual arquivo e cena veio
            let limpo = stem.strip_prefix("m_").or_else(|| stem.strip_prefix("h_")).unwrap_or(&stem).to_string();
            let origem = arq
                .parent()
                .and_then(|p| p.strip_prefix(raiz).ok())
                .map(|p| p.display().to_string().replace('\\', "/"))
                .unwrap_or_default();
            let pessoa = stem.starts_with("h_") && !stem.contains("_anim_");
            c.adicionar(Item {
                id: format!("blender/{origem}/{stem}"),
                titulo: format!("{} ({})", titulo_do_arquivo(&limpo.replace('_', "-")), origem),
                tipo: "blender".into(),
                kit: None,
                triangulos: None,
                arquivo: arq.to_string_lossy().to_string(),
                original: None,
                converter: false,
                miniatura: None,
                personagem: pessoa,
                busca: String::new(),
            });
        }
        // os seus arquivos em outros formatos (pastas "meus" + importados avulsos)
        let mut outros: Vec<PathBuf> = vec![];
        for pasta in &config.pastas_meus_modelos {
            outros.extend(arquivos_recursivo(Path::new(pasta), |p| crate::conversao::precisa_converter(p)));
        }
        outros.extend(config.arquivos_importados.iter().map(PathBuf::from).filter(|p| p.exists()));
        for arq in outros {
            let stem = arq.file_stem().unwrap_or_default().to_string_lossy().to_string();
            let ext = arq.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let destino = crate::conversao::destino_convertido(config, &arq);
            let (arquivo, converter) = if crate::conversao::precisa_converter(&arq) {
                (destino.display().to_string(), !destino.exists())
            } else {
                (arq.display().to_string(), false)
            };
            let id = format!("arquivo:{}", arq.display());
            if c.por_id(&id).is_some() || c.itens.iter().any(|i| i.id == id) {
                continue;
            }
            c.adicionar(Item {
                id,
                titulo: format!("{} (.{ext})", titulo_do_arquivo(&stem)),
                tipo: "meus".into(),
                kit: None,
                triangulos: None,
                arquivo,
                original: Some(arq.display().to_string()),
                converter,
                miniatura: None,
                personagem: false,
                busca: String::new(),
            });
        }
        c.itens.sort_by(|a, b| a.titulo.to_lowercase().cmp(&b.titulo.to_lowercase()));
        c.por_id = c.itens.iter().enumerate().map(|(i, it)| (it.id.clone(), i)).collect();
        c
    }

    pub fn carregar(pasta_polyfork: &str, catalogo_json: &str, pastas_meus: &[String]) -> Catalogo {
        let mut cat = Catalogo::default();

        // 1) índice do Polyfork (nomes bonitos, kit, triângulos)
        let mut info: HashMap<String, Value> = HashMap::new();
        match std::fs::read_to_string(catalogo_json) {
            Ok(texto) => match serde_json::from_str::<Value>(&texto) {
                Ok(v) => {
                    if let Some(a) = v.get("assets").and_then(|a| a.as_array()) {
                        for item in a {
                            if let Some(id) = item.get("id").and_then(|i| i.as_str()) {
                                info.insert(id.to_string(), item.clone());
                            }
                        }
                    }
                    if let Some(k) = v.get("kits").and_then(|k| k.as_array()) {
                        for kit in k {
                            if let (Some(id), Some(t)) = (kit.get("id").and_then(|x| x.as_str()), kit.get("title").and_then(|x| x.as_str())) {
                                cat.kits.push(Kit { id: id.into(), titulo: t.into() });
                            }
                        }
                        cat.kits.sort_by(|a, b| a.titulo.cmp(&b.titulo));
                    }
                }
                Err(e) => cat.avisos.push(format!("catalog.json inválido: {e}")),
            },
            Err(_) => cat.avisos.push(format!("não achei o índice {catalogo_json} (os nomes virão do nome do arquivo)")),
        }

        // 2) os arquivos que existem de verdade no disco
        let raiz = Path::new(pasta_polyfork);
        match std::fs::read_dir(raiz) {
            Ok(tipos) => {
                for tipo in tipos.flatten() {
                    if !tipo.path().is_dir() {
                        continue;
                    }
                    let nome_tipo = tipo.file_name().to_string_lossy().to_string();
                    for arq in arquivos_3d(&tipo.path()) {
                        let stem = arq.file_stem().unwrap_or_default().to_string_lossy().to_string();
                        let i = info.get(&stem);
                        let titulo = i
                            .and_then(|v| v.get("title"))
                            .and_then(|t| t.as_str())
                            .map(String::from)
                            .unwrap_or_else(|| titulo_do_arquivo(&stem));
                        let kit = i.and_then(|v| v.get("kit")).and_then(|t| t.as_str()).map(String::from);
                        let triangulos = i.and_then(|v| v.get("triangles")).and_then(|t| t.as_u64());
                        let miniatura = i.and_then(|v| v.get("thumbnail")).and_then(|t| t.as_str()).map(String::from);
                        cat.adicionar(Item {
                            id: stem,
                            titulo,
                            tipo: nome_tipo.clone(),
                            kit,
                            triangulos,
                            arquivo: arq.to_string_lossy().to_string(),
                            original: None,
                            converter: false,
                            miniatura,
                            personagem: false,
                            busca: String::new(),
                        });
                    }
                }
            }
            Err(_) => cat.avisos.push(format!("não achei a pasta do Polyfork: {pasta_polyfork}")),
        }

        // 3) os seus modelos (os feitos pela IA são "nome--assinatura": só a versão mais nova aparece)
        for pasta in pastas_meus {
            let p = Path::new(pasta);
            if !p.exists() {
                let _ = std::fs::create_dir_all(p);
            }
            let mut mais_novo: HashMap<String, (std::time::SystemTime, PathBuf)> = HashMap::new();
            let mut avulsos = vec![];
            for arq in arquivos_3d_recursivo(p) {
                let stem = arq.file_stem().unwrap_or_default().to_string_lossy().to_string();
                match stem.split_once("--") {
                    Some((base, _)) => {
                        let quando = std::fs::metadata(&arq).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                        let chave = format!("{}|{base}", arq.parent().map(|d| d.display().to_string()).unwrap_or_default());
                        if mais_novo.get(&chave).is_none_or(|(q, _)| quando > *q) {
                            mais_novo.insert(chave, (quando, arq));
                        }
                    }
                    None => avulsos.push(arq),
                }
            }
            avulsos.extend(mais_novo.into_values().map(|(_, a)| a));
            for arq in avulsos {
                let stem = arq.file_stem().unwrap_or_default().to_string_lossy().to_string();
                let foto = arq.with_extension("png");
                cat.adicionar(Item {
                    id: format!("meus/{stem}"),
                    titulo: titulo_do_arquivo(stem.split("--").next().unwrap_or(&stem)),
                    tipo: "meus".into(),
                    kit: None,
                    triangulos: None,
                    arquivo: arq.to_string_lossy().to_string(),
                    original: None,
                    converter: false,
                    miniatura: foto.exists().then(|| foto.display().to_string()),
                    personagem: false,
                    busca: String::new(),
                });
            }
        }

        cat.itens.sort_by(|a, b| a.titulo.to_lowercase().cmp(&b.titulo.to_lowercase()));
        cat.por_id = cat.itens.iter().enumerate().map(|(i, it)| (it.id.clone(), i)).collect();
        cat
    }

    fn adicionar(&mut self, mut item: Item) {
        let kit_titulo = item
            .kit
            .as_ref()
            .and_then(|k| self.kits.iter().find(|x| &x.id == k))
            .map(|k| k.titulo.clone())
            .unwrap_or_default();
        if item.tipo == "character" {
            item.personagem = true;
        }
        let extra = if item.personagem { " personagem boneco" } else { "" };
        item.busca = normaliza(&format!("{} {} {} {}{extra}", item.titulo, item.id, item.tipo, kit_titulo));
        self.itens.push(item);
    }

    pub fn por_id(&self, id: &str) -> Option<&Item> {
        self.por_id.get(id).map(|&i| &self.itens[i])
    }

    /// Itens que batem com o texto (todas as palavras), o tipo e o kit.
    pub fn filtrar<'a>(&'a self, texto: &str, tipo: &str, kit: &str) -> Vec<&'a Item> {
        let palavras: Vec<String> = normaliza(texto).split_whitespace().map(String::from).collect();
        self.itens
            .iter()
            .filter(|it| tipo.is_empty() || it.tipo == tipo || (tipo == "character" && it.personagem))
            .filter(|it| kit.is_empty() || it.kit.as_deref() == Some(kit))
            .filter(|it| palavras.iter().all(|p| it.busca.contains(p.as_str())))
            .collect()
    }

    pub fn titulo_kit(&self, id: &str) -> Option<&str> {
        self.kits.iter().find(|k| k.id == id).map(|k| k.titulo.as_str())
    }
}

fn eh_3d(p: &Path) -> bool {
    matches!(
        p.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref(),
        Some("glb") | Some("gltf")
    )
}

fn arquivos_3d(pasta: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(pasta)
        .map(|it| it.flatten().map(|e| e.path()).filter(|p| p.is_file() && eh_3d(p)).collect())
        .unwrap_or_default()
}

fn arquivos_recursivo(pasta: &Path, filtro: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut saida = vec![];
    let mut pilha = vec![pasta.to_path_buf()];
    while let Some(p) = pilha.pop() {
        if let Ok(it) = std::fs::read_dir(&p) {
            for e in it.flatten() {
                let q = e.path();
                if q.is_dir() {
                    pilha.push(q);
                } else if filtro(&q) {
                    saida.push(q);
                }
            }
        }
    }
    saida
}

fn arquivos_3d_recursivo(pasta: &Path) -> Vec<PathBuf> {
    let mut saida = vec![];
    let mut pilha = vec![pasta.to_path_buf()];
    while let Some(p) = pilha.pop() {
        if let Ok(it) = std::fs::read_dir(&p) {
            for e in it.flatten() {
                let q = e.path();
                if q.is_dir() {
                    pilha.push(q);
                } else if eh_3d(&q) {
                    saida.push(q);
                }
            }
        }
    }
    saida
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn titulo_sem_hash() {
        assert_eq!(titulo_do_arquivo("park-bench-1a2b3c"), "Park bench");
        assert_eq!(titulo_do_arquivo("alpine-ibex-base"), "Alpine ibex base");
    }

    #[test]
    fn busca_sem_acento() {
        assert_eq!(normaliza("Banco-de-Ônibus"), "banco de onibus");
    }
}
