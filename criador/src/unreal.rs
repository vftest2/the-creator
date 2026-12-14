//! Ponte para a Unreal Engine: exporta a cena num pacote que o script `unreal/importar_criador.py` monta como nível.
//!
//! O pacote (pasta `exportar-unreal/<cena>/`) tem:
//! - `cena.json`: tudo em centímetros e nos eixos da Unreal (X frente, Y direita, Z cima);
//! - `modelos/`: os GLB das peças (um por arquivo);
//! - `terreno/`: o mapa de altura de 16 bits de cada terreno (para o Landscape), com a escala certa no json,
//!   e o GLB do terreno (com as cores e a água), que serve se o Landscape não for usado.
//!
//! Eixos: o .cena usa os do Blender (X direita, Y fundo, Z cima, metros). Unreal = (x·100, −y·100, z·100) cm.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::cena::Cena;
use crate::config::Config;
use crate::estado::Doc;

/// Blender (m) → Unreal (cm).
pub fn para_unreal(p: [f32; 3]) -> [f64; 3] {
    [(p[0] as f64) * 100.0, -(p[1] as f64) * 100.0, (p[2] as f64) * 100.0]
}

fn r(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Lado do Landscape (pontos): os tamanhos que a Unreal recomenda.
fn lado_landscape(metros: f32) -> u32 {
    match metros {
        m if m <= 260.0 => 253,
        m if m <= 600.0 => 505,
        m if m <= 1100.0 => 1009,
        _ => 2017,
    }
}

fn copiar(origem: &str, pasta: &Path) -> Result<String, String> {
    let nome = Path::new(origem).file_name().ok_or_else(|| format!("arquivo sem nome: {origem}"))?.to_string_lossy().to_string();
    let destino = pasta.join(&nome);
    if !destino.exists() {
        std::fs::copy(origem, &destino).map_err(|e| format!("não consegui copiar {origem}: {e}"))?;
    }
    Ok(format!("modelos/{nome}"))
}

/// Pasta do pacote desta cena.
pub fn pasta_do_pacote(config: &Config, doc: &Doc) -> PathBuf {
    let raiz = Path::new(&config.pasta_cenas).parent().map(Path::to_path_buf).unwrap_or_default();
    let nome = doc.caminho.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "cena".into());
    raiz.join("exportar-unreal").join(nome)
}

/// Exporta a cena para a Unreal. Devolve um resumo.
pub fn exportar(cena: &Cena, pasta: &Path) -> Result<Value, String> {
    let modelos = pasta.join("modelos");
    let terrenos_dir = pasta.join("terreno");
    std::fs::create_dir_all(&modelos).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&terrenos_dir).map_err(|e| e.to_string())?;

    // ---------------- terrenos (os feitos pelo Criador: mapa de altura para o Landscape)
    let mut terrenos = vec![];
    for p in cena.mundo.pecas.iter().filter(|p| crate::esculpir::esculpivel(p)) {
        let (_, pedido, g) = crate::esculpir::carregar(p)?;
        let esc = p.escala.max(1e-3);
        let (lx, ly) = (g.nx as f32 * g.dx * esc, g.ny as f32 * g.dy * esc);
        let lado = lado_landscape(lx.max(ly));
        let (mn, mx) = g.h.iter().fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
        let faixa = (mx - mn).max(1.0) * esc;
        // Unreal: altura (cm) = (valor − 32768) · escalaZ / 128  →  65535 valores cobrem 512·escalaZ cm
        let escala_z = (faixa as f64 * 100.0 / 512.0 * 1.02).max(1.0);
        let meio = ((mn + mx) * 0.5 * esc + p.pos[2]) as f64 * 100.0;
        let mut dados = vec![0u16; (lado * lado) as usize];
        for j in 0..lado {
            for i in 0..lado {
                // linha 0 = fundo (+Y do Blender = −Y da Unreal, que é onde o Landscape começa)
                let x = g.x0 + (i as f32 / (lado - 1) as f32) * g.nx as f32 * g.dx;
                let y = g.y0 + g.ny as f32 * g.dy - (j as f32 / (lado - 1) as f32) * g.ny as f32 * g.dy;
                let h_cm = ((g.amostra(x, y) * esc + p.pos[2]) as f64) * 100.0;
                let v = 32768.0 + (h_cm - meio) * 128.0 / escala_z;
                dados[(j * lado + i) as usize] = v.round().clamp(0.0, 65535.0) as u16;
            }
        }
        let png = terrenos_dir.join(format!("{}-altura.png", p.id));
        image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::from_raw(lado, lado, dados)
            .ok_or("mapa de altura com tamanho errado")?
            .save(&png)
            .map_err(|e| format!("não consegui gravar o mapa de altura: {e}"))?;
        let glb = copiar(&p.arquivo, &modelos)?;
        // canto do Landscape: X menor e Y menor da Unreal = (x0, y do fundo) do Blender
        let canto = para_unreal([p.pos[0] + g.x0 * esc, p.pos[1] + (g.y0 + g.ny as f32 * g.dy) * esc, 0.0]);
        let escala_xy = (lx.max(ly) as f64) * 100.0 / (lado - 1) as f64;
        terrenos.push(json!({
            "id": p.id, "nome": p.nome, "glb": glb,
            "mapa_de_altura": format!("terreno/{}-altura.png", p.id),
            "landscape": {"lado": lado, "posicao": [r(canto[0]), r(canto[1]), r(meio)], "escala": [r(escala_xy), r(escala_xy), r(escala_z)]},
            "posicao": para_unreal(p.pos).map(r), "giro_z": -p.giro[2], "escala": esc,
            "tamanho_m": [lx, ly], "altura_m": [mn * esc + p.pos[2], mx * esc + p.pos[2]],
            "agua": pedido.agua.map(|a| a * esc + p.pos[2]),
        }));
    }

    // ---------------- peças
    let mut pecas = vec![];
    let mut personagens = vec![];
    for p in cena.mundo.pecas.iter().filter(|p| !crate::esculpir::esculpivel(p)) {
        if p.ficha.is_some() {
            personagens.push(json!({"id": p.id, "nome": p.nome}));
            continue;
        }
        let ext = Path::new(&p.arquivo).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ext != "glb" && ext != "gltf" {
            continue;
        }
        let glb = copiar(&p.arquivo, &modelos)?;
        // escala nos eixos da peça: Bevy (x, cima, frente) → Unreal (x, y, z)
        let e = cena.escala_vec(p);
        pecas.push(json!({
            "id": p.id, "nome": p.nome, "modelo": p.modelo, "glb": glb,
            "posicao": para_unreal(p.pos).map(r),
            // Unreal: giro em Z ao contrário (Y invertido); X e Y do Blender viram roll e pitch
            "giro": {"roll": r(p.giro[0] as f64), "pitch": r(-p.giro[1] as f64), "yaw": r(-p.giro[2] as f64)},
            "escala": [r(e.x as f64), r(e.z as f64), r(e.y as f64)],
            "colecao": p.colecao, "terreno": crate::cenarios::eh_terreno(p),
            "fisica": p.extra.get("fisica").cloned().unwrap_or(Value::Null),
        }));
    }

    // ---------------- câmeras dos planos
    let mut cameras = vec![];
    for pl in &cena.planos {
        let chaves: Vec<Value> = pl.camera.chaves.iter().map(|k| json!({"t": k.t, "pos": para_unreal(k.pos).map(r), "alvo": para_unreal(k.alvo).map(r)})).collect();
        if chaves.is_empty() {
            continue;
        }
        cameras.push(json!({"plano": pl.id, "titulo": pl.titulo, "segundos": pl.segundos, "lente_mm": pl.camera.lente, "chaves": chaves}));
    }

    let resumo = json!({
        "formato": "criador-para-unreal", "versao": 1, "unidades": "cm", "eixos": "unreal (X frente, Y direita, Z cima)",
        "cena": cena.nome, "fps": cena.fps,
        "terrenos": terrenos, "pecas": pecas, "cameras": cameras,
        "personagens_ainda_nao": personagens,
    });
    std::fs::write(pasta.join("cena.json"), serde_json::to_string_pretty(&resumo).unwrap_or_default()).map_err(|e| e.to_string())?;
    Ok(json!({
        "pasta": pasta.display().to_string(),
        "terrenos": resumo["terrenos"].as_array().map(|a| a.len()), "pecas": resumo["pecas"].as_array().map(|a| a.len()),
        "cameras": resumo["cameras"].as_array().map(|a| a.len()), "personagens_ainda_nao": resumo["personagens_ainda_nao"].as_array().map(|a| a.len()),
    }))
}
