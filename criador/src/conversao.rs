//! Abrir qualquer 3D: FBX, OBJ, PLY, STL, USD, Alembic, .blend e .bbmodel (Blockbench) viram GLB pelo Blender;
//! os modelos JS do Polyfork viram GLB pelo Node (com os botões que o modelo oferece).
//!
//! O Node roda com permissões fechadas: só lê a pasta dos conversores, só grava no cache dela,
//! não abre outros programas, e um "porteiro" recusa os módulos de rede.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use serde_json::{json, Value};

use crate::catalogo::Catalogo;
use crate::config::Config;
use crate::estado::{Doc, EstadoModo, Modo, Registro};
use crate::mcp::Resposta;
use crate::ponte::{lancar_passos, Passo, Tarefas, Tipo};

pub const FORMATOS: [&str; 13] = ["fbx", "obj", "ply", "stl", "abc", "usd", "usda", "usdc", "usdz", "blend", "bbmodel", "gltf", "skp"];

fn extensao(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Formatos que o Criador abre convertendo (GLB/glTF abre direto).
pub fn precisa_converter(p: &Path) -> bool {
    let e = extensao(p);
    e != "glb" && e != "gltf" && FORMATOS.contains(&e.as_str())
}


fn assinatura(partes: &[&str]) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for p in partes {
        p.hash(&mut h);
    }
    format!("{:012x}", h.finish() & 0xffff_ffff_ffff)
}

/// Onde fica o GLB convertido de um arquivo (muda se o arquivo mudar: data e tamanho entram na conta).
pub fn destino_convertido(config: &Config, original: &Path) -> PathBuf {
    let meta = std::fs::metadata(original).ok();
    let quando = meta.as_ref().and_then(|m| m.modified().ok()).map(|t| format!("{t:?}")).unwrap_or_default();
    let tamanho = meta.map(|m| m.len().to_string()).unwrap_or_default();
    let stem = original.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "modelo".into());
    let limpo: String = stem.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    Path::new(&config.pasta_cache_conversoes).join(format!(
        "{}-{}-{}.glb",
        limpo,
        extensao(original),
        assinatura(&[&original.display().to_string(), &quando, &tamanho])
    ))
}

/// Converte um arquivo para GLB pelo Blender (em segundo plano). `contexto` diz o que fazer no fim.
pub fn converter(tarefas: &Tarefas, config: &Config, original: &str, contexto: Value, responder: Option<Sender<Resposta>>) -> Result<u32, String> {
    let p = Path::new(original);
    if !p.exists() {
        return Err(format!("o arquivo não existe: {original}"));
    }
    if !precisa_converter(p) {
        return Err(format!("{original} já abre direto (GLB/glTF) ou não é um formato conhecido ({})", FORMATOS.join(", ")));
    }
    let destino = destino_convertido(config, p);
    let mut args: Vec<String> = vec!["-b".into()];
    if extensao(p) == "blend" {
        args.push(original.into());
        args.extend(["--python".into(), config.script_ponte.clone(), "--".into(), "converter".into()]);
    } else {
        args.extend(["--python".into(), config.script_ponte.clone(), "--".into(), "converter".into(), "--entrada".into(), original.into()]);
    }
    args.extend(["--saida".into(), destino.display().to_string()]);
    let mut ctx = contexto;
    ctx["original"] = json!(original);
    let passo = Passo { exe: config.blender_exe.clone(), args, nome: "Blender".into(), exige_fim: true };
    Ok(lancar_passos(tarefas, Tipo::Converter, format!("converter {}", nome_de(original)), vec![passo], false, ctx, responder))
}

fn nome_de(p: &str) -> String {
    Path::new(p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string())
}

// ============================================================ modelar com a sand3d (a IA escreve, o Blender faz)

/// Pasta dos modelos feitos pela IA (dentro da 1ª pasta "meus modelos", para aparecer no catálogo).
pub fn pasta_criados(config: &Config) -> PathBuf {
    let base = config.pastas_meus_modelos.first().cloned().unwrap_or_else(|| "meus-modelos".into());
    Path::new(&base).join("criados-com-ia")
}

/// "Banca de Jornal!" → "banca-de-jornal"
pub fn nome_do_modelo(nome: &str) -> String {
    let mut s = String::new();
    for c in nome.trim().to_lowercase().chars() {
        let c = match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
    }
    let s = s.trim_end_matches('-').chars().take(60).collect::<String>();
    if s.is_empty() { "modelo".into() } else { s }
}

/// Roda o programa no Blender (em segundo plano): GLB em metros, foto e medidas.
/// Cada versão é um arquivo "nome--assinatura" (as antigas ficam no disco; o catálogo mostra a mais nova).
pub fn modelar(tarefas: &Tarefas, config: &Config, nome: &str, programa: &str, chamar: Option<&str>, atualizar_pecas: bool, responder: Option<Sender<Resposta>>) -> Result<u32, String> {
    if programa.trim().is_empty() {
        return Err("falta o programa".into());
    }
    let base = nome_do_modelo(nome);
    let pasta = pasta_criados(config);
    std::fs::create_dir_all(&pasta).map_err(|e| format!("não consegui criar {}: {e}", pasta.display()))?;
    let stem = format!("{base}--{}", assinatura(&[programa, chamar.unwrap_or("")]));
    let py = pasta.join(format!("{stem}.py"));
    let glb = pasta.join(format!("{stem}.glb"));
    let png = pasta.join(format!("{stem}.png"));
    std::fs::write(&py, programa).map_err(|e| e.to_string())?;
    let mut args: Vec<String> = vec![
        "-b".into(),
        "--factory-startup".into(),
        "--python".into(),
        config.script_ponte.clone(),
        "--".into(),
        "modelar".into(),
        "--programa".into(),
        py.display().to_string(),
        "--saida".into(),
        glb.display().to_string(),
        "--imagem".into(),
        png.display().to_string(),
    ];
    if let Some(c) = chamar.filter(|c| !c.trim().is_empty()) {
        args.extend(["--chamar".into(), c.to_string()]);
    }
    let ctx = json!({"nome": nome, "base": base, "stem": stem, "programa": py.display().to_string(),
                     "glb": glb.display().to_string(), "png": png.display().to_string(), "atualizar_pecas": atualizar_pecas});
    let passo = Passo { exe: config.blender_exe.clone(), args, nome: "Blender (sand3d)".into(), exige_fim: true };
    Ok(lancar_passos(tarefas, Tipo::Modelar, format!("modelar {nome}"), vec![passo], false, ctx, responder))
}

// ============================================================ modelos JS do Polyfork

fn id_valido(id: &str) -> bool {
    !id.is_empty() && id.len() < 120 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn pasta_js(config: &Config) -> PathBuf {
    Path::new(&config.pasta_conversores).join("cache")
}

fn passos_js(config: &Config, modelo: &str, comando: &[String]) -> Result<Vec<Passo>, String> {
    if !id_valido(modelo) {
        return Err(format!("'{modelo}' não é um modelo do Polyfork"));
    }
    let cache = pasta_js(config);
    std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
    let modulo = cache.join(format!("{modelo}.mjs"));
    let mut passos = vec![];
    if !modulo.exists() {
        // só do CDN do Polyfork (o endereço é montado aqui, nunca vem de fora)
        passos.push(Passo {
            exe: "curl".into(),
            args: vec![
                "-fsSL".into(),
                "--max-time".into(),
                "40".into(),
                "-o".into(),
                modulo.display().to_string(),
                format!("https://polyfork.dev/cdn/{modelo}.mjs"),
            ],
            nome: "baixar o modelo JS".into(),
            exige_fim: false,
        });
    }
    let conv = Path::new(&config.pasta_conversores);
    let mut args = vec![
        "--permission".into(),
        format!("--allow-fs-read={}", conv.display()),
        format!("--allow-fs-write={}", cache.display()),
        conv.join("polyfork.mjs").display().to_string(),
    ];
    args.push(comando[0].clone());
    args.push(modulo.display().to_string());
    args.extend(comando[1..].iter().cloned());
    passos.push(Passo { exe: config.node_exe.clone(), args, nome: "Node".into(), exige_fim: true });
    Ok(passos)
}

/// Lê os botões (params) de um modelo JS do Polyfork.
pub fn botoes_info(tarefas: &Tarefas, config: &Config, modelo: &str, responder: Option<Sender<Resposta>>) -> Result<u32, String> {
    let passos = passos_js(config, modelo, &["info".into()])?;
    Ok(lancar_passos(tarefas, Tipo::BotoesInfo, format!("botões de {modelo}"), passos, false, json!({"modelo": modelo}), responder))
}

/// Gera o GLB do modelo JS com os botões escolhidos; `peca` recebe o modelo no fim.
pub fn botoes_gerar(tarefas: &Tarefas, config: &Config, modelo: &str, botoes: &Value, peca: Option<&str>, responder: Option<Sender<Resposta>>) -> Result<u32, String> {
    let texto = serde_json::to_string(botoes).map_err(|e| e.to_string())?;
    let saida = pasta_js(config).join("variantes").join(format!("{modelo}-{}.glb", assinatura(&[&texto])));
    let _ = std::fs::create_dir_all(saida.parent().unwrap());
    let contexto = json!({"modelo": modelo, "botoes": botoes, "peca": peca, "saida": saida.display().to_string()});
    let passos = passos_js(config, modelo, &["gerar".into(), saida.display().to_string(), texto])?;
    Ok(lancar_passos(tarefas, Tipo::BotoesGerar, format!("gerar {modelo}"), passos, false, contexto, responder))
}

/// Botões já lidos (modelo → params e presets).
#[derive(Resource, Default)]
pub struct CacheBotoes(pub HashMap<String, Value>);

#[derive(SystemParam)]
pub struct AcompanharExtra<'w> {
    pub botoes: ResMut<'w, CacheBotoes>,
    pub atuacao: ResMut<'w, crate::atuacao::Atuacao>,
}

/// O que fazer quando uma conversão termina.
#[allow(clippy::too_many_arguments)]
pub fn terminou(
    tipo: Tipo,
    r: &Value,
    ctx: &Value,
    responder: Option<Sender<Resposta>>,
    doc: &mut Doc,
    registro: &mut Registro,
    catalogo: &mut Catalogo,
    config: &Config,
    modo: &mut EstadoModo,
    extra: &mut AcompanharExtra,
) {
    match tipo {
        Tipo::Converter => {
            let saida = r["saida"].as_str().unwrap_or("").to_string();
            registro.add(format!("Convertido: {} → {}", ctx["original"].as_str().unwrap_or(""), saida));
            *catalogo = Catalogo::carregar_com(config);
            let original = ctx["original"].as_str().unwrap_or("");
            let id = format!("arquivo:{original}");
            if ctx["colocar"].as_bool().unwrap_or(false) && Path::new(&saida).exists() {
                modo.0 = Modo::Colocar { item_id: id.clone(), arquivo: saida.clone(), giro: 0.0 };
            }
            if let Some(tx) = responder {
                let mut v = r.clone();
                v["id_no_catalogo"] = json!(if catalogo.por_id(&id).is_some() { Some(id) } else { None });
                let _ = tx.send(Resposta::json(v));
            }
        }
        Tipo::Preparar => {
            let ficha = ctx["ficha"].as_str().unwrap_or("").to_string();
            let saida = ctx["saida"].as_str().unwrap_or("").to_string();
            let original = ctx["original"].as_str().unwrap_or("").to_string();
            let mut pecas = vec![];
            doc.editar(|c| pecas = crate::atuacao::usar_preparado(c, &ficha, &original, &saida));
            *extra.atuacao = crate::atuacao::Atuacao::carregar(config);
            registro.add(format!("{ficha}: rosto e {} movimentos instalados", r["movimentos"]));
            if let Some(tx) = responder {
                let _ = tx.send(Resposta::json(json!({
                    "ficha": ficha, "arquivo": saida, "pecas_atualizadas": pecas,
                    "movimentos": r["movimentos"], "controles_do_rosto": r["controles"],
                    "proximo_passo": "use 'expressao' e 'ver_movimento' numa peça desta ficha, ou 'acao' com animacao/expressao nos planos",
                })));
            }
        }
        Tipo::Modelar => {
            *catalogo = Catalogo::carregar_com(config);
            let stem = ctx["stem"].as_str().unwrap_or("");
            let base = ctx["base"].as_str().unwrap_or("");
            let id = format!("meus/{stem}");
            let glb = ctx["glb"].as_str().unwrap_or("").to_string();
            // as peças que usavam uma versão antiga deste modelo passam para a nova
            let mut trocadas = vec![];
            if ctx["atualizar_pecas"].as_bool().unwrap_or(true) {
                let antigo = format!("meus/{base}--");
                let ids: Vec<String> = doc.cena.mundo.pecas.iter().filter(|p| p.modelo.starts_with(&antigo) && p.modelo != id).map(|p| p.id.clone()).collect();
                if !ids.is_empty() {
                    doc.editar(|c| {
                        for p in c.mundo.pecas.iter_mut().filter(|p| ids.contains(&p.id)) {
                            p.modelo = id.clone();
                            p.arquivo = glb.clone();
                        }
                    });
                    trocadas = ids;
                }
            }
            registro.add(format!("Modelo feito com a sand3d: {} ({})", ctx["nome"].as_str().unwrap_or(""), id));
            if let Some(tx) = responder {
                let mut info = json!({
                    "id_no_catalogo": if catalogo.por_id(&id).is_some() { Some(id.clone()) } else { None },
                    "tamanho_m": r["tamanho_m"], "triangulos": r["triangulos"], "unidade_do_programa": r["unidade"],
                    "partes": r["partes"], "arquivo": glb, "programa": ctx["programa"],
                    "proximo_passo": "use 'por' com o id_no_catalogo para colocar na cena",
                });
                if !trocadas.is_empty() {
                    info["pecas_atualizadas"] = json!(trocadas);
                }
                let mut resp = Resposta::json(info);
                if let Some(img) = r["imagem"].as_str().and_then(|p| std::fs::read(p).ok()) {
                    use base64::Engine;
                    resp.conteudo.push(crate::mcp::Conteudo::Imagem { png_base64: base64::engine::general_purpose::STANDARD.encode(img) });
                }
                let _ = tx.send(resp);
            }
        }
        Tipo::BotoesInfo => {
            let modelo = ctx["modelo"].as_str().unwrap_or("").to_string();
            let info = json!({"params": r["params"], "presets": r["presets"], "partes": r["partes"]});
            extra.botoes.0.insert(modelo.clone(), info.clone());
            registro.add(format!("Botões de {modelo}: {}", r["params"].as_object().map(|o| o.len()).unwrap_or(0)));
            if let Some(tx) = responder {
                let _ = tx.send(Resposta::json(info));
            }
        }
        Tipo::BotoesGerar => {
            let saida = ctx["saida"].as_str().unwrap_or("").to_string();
            if let Some(pid) = ctx["peca"].as_str() {
                let botoes = ctx["botoes"].clone();
                let pid = pid.to_string();
                doc.editar(|c| {
                    if let Some(p) = c.peca_mut(&pid) {
                        p.arquivo = saida.clone();
                        p.extra.insert("botoes".into(), botoes);
                    }
                });
                registro.add(format!("Modelo de {pid} gerado com os botões escolhidos"));
            }
            if let Some(tx) = responder {
                let mut v = r.clone();
                v["saida"] = json!(saida);
                let _ = tx.send(Resposta::json(v));
            }
        }
        _ => {}
    }
}
