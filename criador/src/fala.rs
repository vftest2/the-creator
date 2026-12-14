//! Boca mexendo no ritmo da fala.
//!
//! Não é sincronia letra por letra: o Criador ouve o arquivo de som da fala, mede o volume 30 vezes por segundo
//! e abre a boca quando a voz sobe e fecha quando ela cai. A curva fica guardada no plano
//! (`plano.falas = [{peca, audio, de, forca, qps, curva}]`), então a janela, a foto e o Blender mexem a boca igual,
//! sem precisar ler o som de novo.
//!
//! A boca usa as formas de fala do kit de rosto (V4 "Aberta", com um pouco de V3 e V5 para variar) por cima da
//! expressão do personagem. Só vale para personagem com rosto instalado ("Instalar rosto e movimentos").

use std::path::Path;
use std::process::Command;

use serde_json::{json, Value};

use crate::cena::{sorte, Plano};

/// Medidas por segundo da curva guardada.
pub const QPS: f32 = 30.0;
/// Abaixo disso (em relação à voz cheia) é silêncio: respiração e chiado não abrem a boca.
const PORTAO: f32 = 0.14;

/// Amostras de −1 a 1, um canal, e a taxa. WAV comum é lido direto; o resto passa pelo ffmpeg.
fn ler_som(arquivo: &Path, ffmpeg: &str) -> Result<(Vec<f32>, u32), String> {
    let bytes = std::fs::read(arquivo).map_err(|e| format!("não consegui ler {}: {e}", arquivo.display()))?;
    if let Some(r) = ler_wav(&bytes) {
        return Ok(r);
    }
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-i"]).arg(arquivo).args(["-ac", "1", "-ar", "16000", "-f", "s16le", "-"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // sem janela preta
    }
    let saida = cmd.output().map_err(|e| format!("este som não é WAV simples e não consegui chamar o ffmpeg ({ffmpeg}): {e}"))?;
    if !saida.status.success() || saida.stdout.len() < 200 {
        return Err(format!("o ffmpeg não leu {}: {}", arquivo.display(), String::from_utf8_lossy(&saida.stderr).trim()));
    }
    let amostras = saida.stdout.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
    Ok((amostras, 16000))
}

/// WAV PCM de 16, 24 ou 32 bits (inteiro) ou 32 bits (decimal), qualquer número de canais.
fn ler_wav(b: &[u8]) -> Option<(Vec<f32>, u32)> {
    if b.len() < 44 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return None;
    }
    let u16_em = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let u32_em = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let (mut formato, mut canais, mut taxa, mut bits) = (0u16, 0usize, 0u32, 0usize);
    let mut i = 12;
    while i + 8 <= b.len() {
        let tam = u32_em(i + 4) as usize;
        let corpo = i + 8;
        match &b[i..i + 4] {
            b"fmt " if corpo + 16 <= b.len() => {
                formato = u16_em(corpo);
                canais = u16_em(corpo + 2) as usize;
                taxa = u32_em(corpo + 4);
                bits = u16_em(corpo + 14) as usize;
                // "extensível": o formato de verdade vem mais adiante
                if formato == 0xFFFE && tam >= 26 && corpo + 26 <= b.len() {
                    formato = u16_em(corpo + 24);
                }
            }
            b"data" => {
                if canais == 0 || taxa == 0 {
                    return None;
                }
                let fim = (corpo + tam).min(b.len());
                let passo = bits / 8 * canais;
                if passo == 0 {
                    return None;
                }
                let um = |p: &[u8]| -> Option<f32> {
                    Some(match (formato, bits) {
                        (1, 16) => i16::from_le_bytes([p[0], p[1]]) as f32 / 32768.0,
                        (1, 24) => (i32::from_le_bytes([0, p[0], p[1], p[2]]) >> 8) as f32 / 8_388_608.0,
                        (1, 32) => i32::from_le_bytes([p[0], p[1], p[2], p[3]]) as f32 / 2_147_483_648.0,
                        (3, 32) => f32::from_le_bytes([p[0], p[1], p[2], p[3]]),
                        _ => return None,
                    })
                };
                let mut v = Vec::with_capacity((fim - corpo) / passo);
                for quadro in b[corpo..fim].chunks_exact(passo) {
                    let mut soma = 0.0;
                    for c in 0..canais {
                        soma += um(&quadro[c * bits / 8..])?;
                    }
                    v.push(soma / canais as f32);
                }
                return Some((v, taxa));
            }
            _ => {}
        }
        i = corpo + tam + (tam & 1);
    }
    None
}

/// A curva da boca (0 fechada a 1 aberta), `QPS` valores por segundo, a partir das amostras do som.
pub fn curva_das_amostras(amostras: &[f32], taxa: u32) -> Vec<f32> {
    if amostras.is_empty() || taxa == 0 {
        return vec![];
    }
    let passo = (taxa as f32 / QPS).max(1.0);
    let n = ((amostras.len() as f32 / passo).round() as usize).max(1);
    // volume (raiz da média dos quadrados) numa janela de dois passos, para não tremer
    let mut vol = Vec::with_capacity(n);
    for k in 0..n {
        let a = ((k as f32 - 0.5) * passo).max(0.0) as usize;
        let b = (((k as f32 + 1.5) * passo) as usize).min(amostras.len());
        let soma: f32 = amostras[a..b].iter().map(|x| x * x).sum();
        vol.push((soma / (b - a).max(1) as f32).sqrt());
    }
    // "voz cheia" = o volume que só os 10% mais fortes passam (um estalo isolado não manda na escala)
    let mut ordenado: Vec<f32> = vol.iter().copied().filter(|v| *v > 1e-4).collect();
    if ordenado.is_empty() {
        return vec![0.0; n];
    }
    ordenado.sort_by(|a, b| a.total_cmp(b));
    let cheia = ordenado[((ordenado.len() as f32 * 0.9) as usize).min(ordenado.len() - 1)].max(1e-4);
    let mut curva: Vec<f32> = vol.iter().map(|v| (((v / cheia) - PORTAO) / (1.0 - PORTAO)).clamp(0.0, 1.0).powf(0.8)).collect();
    // a boca fecha um pouco mais devagar do que abre
    for k in 1..curva.len() {
        curva[k] = curva[k].max(curva[k - 1] * 0.5);
        if curva[k] < 0.04 {
            curva[k] = 0.0;
        }
    }
    curva.iter().map(|v| (v * 100.0).round() / 100.0).collect()
}

/// Quantos segundos o arquivo de som tem.
pub fn duracao_do_som(arquivo: &Path, ffmpeg: &str) -> Result<f32, String> {
    let (amostras, taxa) = ler_som(arquivo, ffmpeg)?;
    Ok(amostras.len() as f32 / taxa.max(1) as f32)
}

pub fn curva_do_arquivo(arquivo: &Path, ffmpeg: &str) -> Result<Vec<f32>, String> {
    let (amostras, taxa) = ler_som(arquivo, ffmpeg)?;
    let curva = curva_das_amostras(&amostras, taxa);
    if curva.iter().all(|v| *v == 0.0) {
        return Err(format!("{} parece estar em silêncio", arquivo.display()));
    }
    Ok(curva)
}

pub fn falas(plano: &Plano) -> Vec<Value> {
    plano.extra.get("falas").and_then(|v| v.as_array()).cloned().unwrap_or_default()
}

/// Quanto a boca da peça está aberta (0 a 1) no segundo `t` do plano.
pub fn boca_no_tempo(plano: &Plano, peca: &str, t: f32) -> f32 {
    let mut maior = 0.0f32;
    for f in falas(plano) {
        if f.get("peca").and_then(|v| v.as_str()) != Some(peca) {
            continue;
        }
        let de = f.get("de").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        let qps = f.get("qps").and_then(|v| v.as_f64()).unwrap_or(QPS as f64) as f32;
        let forca = f.get("forca").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
        let Some(curva) = f.get("curva").and_then(|v| v.as_array()) else { continue };
        let x = (t - de) * qps;
        if x < 0.0 || curva.is_empty() {
            continue;
        }
        let i = x.floor() as usize;
        if i >= curva.len() {
            continue;
        }
        let a = curva[i].as_f64().unwrap_or(0.0) as f32;
        let b = curva.get(i + 1).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        maior = maior.max((a + (b - a) * (x - i as f32)) * forca);
    }
    maior.clamp(0.0, 1.0)
}

/// As formas de boca da fala para somar à expressão: [(código do kit, peso)].
/// A cada 0,2 s a forma muda um pouco (mais aberta, mais larga ou mais redonda), para não parecer um boneco de mola.
pub fn mistura_da_boca(plano: &Plano, peca: &str, t: f32) -> Vec<(String, f32)> {
    let v = boca_no_tempo(plano, peca, t);
    if v <= 0.0 {
        return vec![];
    }
    let bloco = (t / 0.2).floor() as i64;
    let s = sorte(&format!("{bloco}:{peca}:{}:boca", plano.id));
    let (larga, redonda) = if s < 0.25 { (0.45, 0.0) } else if s < 0.5 { (0.0, 0.45) } else { (0.0, 0.0) };
    let mut m = vec![("V4".to_string(), v * (1.0 - larga - redonda) * 0.95)];
    if larga > 0.0 {
        m.push(("V3".to_string(), v * larga));
    }
    if redonda > 0.0 {
        m.push(("V5".to_string(), v * redonda));
    }
    m
}

/// Resumo de uma fala para mostrar (sem a curva inteira).
pub fn resumo(f: &Value) -> Value {
    let curva: Vec<f32> = f.get("curva").and_then(|v| v.as_array()).map(|c| c.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect()).unwrap_or_default();
    let qps = f.get("qps").and_then(|v| v.as_f64()).unwrap_or(QPS as f64) as f32;
    let de = f.get("de").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let falando = curva.iter().filter(|v| **v > 0.0).count() as f32 / qps;
    let r2 = |v: f32| (v as f64 * 100.0).round() / 100.0;
    json!({
        "peca": f.get("peca"), "audio": f.get("audio"), "de": r2(de), "ate": r2(de + curva.len() as f32 / qps),
        "segundos_de_som": r2(curva.len() as f32 / qps), "segundos_com_voz": r2(falando), "forca": f.get("forca").and_then(|v| v.as_f64()).unwrap_or(1.0),
    })
}

/// Põe (ou troca) a fala de uma peça no plano. Uma peça pode ter várias falas no plano, uma por arquivo de som.
pub fn definir(plano: &mut Plano, peca: &str, audio: &str, de: f32, forca: f32, curva: Vec<f32>) -> Value {
    let mut lista = falas(plano);
    lista.retain(|f| !(f.get("peca").and_then(|v| v.as_str()) == Some(peca) && f.get("audio").and_then(|v| v.as_str()) == Some(audio)));
    let nova = json!({"peca": peca, "audio": audio, "de": de, "forca": forca, "qps": QPS, "curva": curva});
    let r = resumo(&nova);
    lista.push(nova);
    lista.sort_by(|a, b| a.get("de").and_then(|v| v.as_f64()).unwrap_or(0.0).total_cmp(&b.get("de").and_then(|v| v.as_f64()).unwrap_or(0.0)));
    plano.extra.insert("falas".into(), Value::Array(lista));
    r
}

/// Tira as falas da peça no plano (todas, ou só a do arquivo de som). Devolve quantas tirou.
pub fn apagar(plano: &mut Plano, peca: &str, audio: Option<&str>) -> usize {
    let mut lista = falas(plano);
    let antes = lista.len();
    lista.retain(|f| !(f.get("peca").and_then(|v| v.as_str()) == Some(peca) && audio.is_none_or(|a| f.get("audio").and_then(|v| v.as_str()) == Some(a))));
    let tirou = antes - lista.len();
    if lista.is_empty() {
        plano.extra.remove("falas");
    } else {
        plano.extra.insert("falas".into(), Value::Array(lista));
    }
    tirou
}

pub fn executar(a: &Value, ctx: &mut crate::mcp::Contexto) -> Result<Value, String> {
    let texto = |k: &str| a.get(k).and_then(|v| v.as_str());
    let id_plano = texto("plano").ok_or("falta 'plano'")?.to_string();
    let plano = ctx.doc.cena.plano(&id_plano).ok_or_else(|| format!("não existe o plano '{id_plano}'"))?;
    let Some(peca) = texto("peca").map(String::from) else {
        return Ok(json!({"plano": id_plano, "falas": falas(plano).iter().map(resumo).collect::<Vec<_>>()}));
    };
    let p = ctx.doc.cena.peca(&peca).ok_or_else(|| format!("não existe peça '{peca}'"))?;
    let nome = p.nome.clone();
    let com_rosto = p.ficha.as_deref().and_then(|f| ctx.doc.cena.ficha(f)).is_some_and(crate::atuacao::esta_preparado);
    if a.get("apagar").and_then(|v| v.as_bool()) == Some(true) {
        let audio = texto("audio").map(String::from);
        let mut tirou = 0;
        ctx.doc.editar(|c| {
            if let Some(pl) = c.plano_mut(&id_plano) {
                tirou = apagar(pl, &peca, audio.as_deref());
            }
        });
        ctx.registro.add(format!("IA tirou {tirou} fala(s) de {nome} no plano {id_plano}"));
        return Ok(json!({"apagadas": tirou}));
    }
    let audio = texto("audio").ok_or("falta 'audio' (o arquivo de som da fala)")?.to_string();
    let de = a.get("de").and_then(|v| v.as_f64()).unwrap_or(0.0).max(0.0) as f32;
    let forca = a.get("forca").and_then(|v| v.as_f64()).unwrap_or(1.0).clamp(0.0, 2.0) as f32;
    let curva = curva_do_arquivo(Path::new(&audio), &ctx.config.ffmpeg_exe)?;
    let segundos_do_plano = plano.segundos;
    let mut r = Value::Null;
    ctx.doc.editar(|c| {
        if let Some(pl) = c.plano_mut(&id_plano) {
            r = definir(pl, &peca, &audio, de, forca, curva);
        }
    });
    ctx.registro.add(format!("IA pôs a fala de {nome} no plano {id_plano}"));
    let mut avisos = vec![];
    if !com_rosto {
        avisos.push("este personagem ainda não tem o rosto instalado: a boca só mexe depois de preparar_personagem".to_string());
    }
    if r["ate"].as_f64().unwrap_or(0.0) as f32 > segundos_do_plano + 0.05 {
        avisos.push(format!("o som termina em {:.2} s, depois do fim do plano ({:.2} s): aumente o plano ou comece o som antes", r["ate"].as_f64().unwrap_or(0.0), segundos_do_plano));
    }
    if !avisos.is_empty() {
        r["avisos"] = json!(avisos);
    }
    Ok(r)
}

pub fn ferramentas() -> Value {
    let num = |d: &str| json!({"type":"number","description":d});
    json!([
        {"name":"fala","description":"Boca mexendo no ritmo da fala (abre e fecha com o volume da voz; não é sincronia letra por letra). Dê o plano, a peça do personagem e o arquivo de som daquela fala: o Criador mede o som e guarda a curva da boca no plano; a janela, a foto e o Blender mexem a boca igual. Só com 'plano' lista as falas dele. apagar=true tira. O personagem precisa ter o rosto instalado (preparar_personagem). A expressão do rosto continua valendo por cima. Confira com ver_plano no meio da fala.",
         "inputSchema":{"type":"object","required":["plano"],"properties":{
            "plano":{"type":"string","description":"id do plano, ex.: '005'"},
            "peca":{"type":"string","description":"id da peça do personagem que fala"},
            "audio":{"type":"string","description":"caminho do arquivo de som só com a voz dessa fala (wav, mp3, m4a...)"},
            "de":num("segundo do plano em que o som começa (padrão 0)"),
            "forca":num("quanto a boca abre: 1 normal, 0.6 fala baixa, 1.3 gritando"),
            "apagar":{"type":"boolean","description":"tira as falas da peça no plano (só a do 'audio', se vier)"}}}}
    ])
}

#[cfg(test)]
mod testes {
    use super::*;

    fn som_de_teste() -> (Vec<f32>, u32) {
        // 1 s: silêncio, voz forte, silêncio, voz fraca
        let taxa = 16000;
        let mut v = vec![];
        for i in 0..taxa {
            let t = i as f32 / taxa as f32;
            let amp = if (0.2..0.5).contains(&t) { 0.6 } else if (0.7..0.9).contains(&t) { 0.3 } else { 0.002 };
            v.push(amp * (t * 220.0 * std::f32::consts::TAU).sin());
        }
        (v, taxa as u32)
    }

    #[test]
    fn boca_abre_com_a_voz_e_fecha_no_silencio() {
        let (v, taxa) = som_de_teste();
        let c = curva_das_amostras(&v, taxa);
        assert_eq!(c.len(), 30);
        assert_eq!(c[2], 0.0, "silêncio do começo");
        assert!(c[10] > 0.8, "voz forte abre bastante: {}", c[10]);
        assert!(c[24] > 0.2 && c[24] < c[10], "voz fraca abre menos: {}", c[24]);
        assert_eq!(c[19], 0.0, "entre as duas a boca fecha: {:?}", &c[15..21]);
    }

    #[test]
    fn wav_de_16_bits_dois_canais() {
        let (v, taxa) = som_de_teste();
        let mut b = vec![];
        let dados: Vec<u8> = v.iter().flat_map(|x| {
            let s = ((x * 32767.0) as i16).to_le_bytes();
            [s[0], s[1], s[0], s[1]]
        }).collect();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + dados.len() as u32).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&taxa.to_le_bytes());
        b.extend_from_slice(&(taxa * 4).to_le_bytes());
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&(dados.len() as u32).to_le_bytes());
        b.extend_from_slice(&dados);
        let (lido, t) = ler_wav(&b).unwrap();
        assert_eq!(t, taxa);
        assert_eq!(lido.len(), v.len());
        assert!((lido[5000] - v[5000]).abs() < 1e-3);
        assert!(ler_wav(b"isto nao e um wav de verdade, so um texto qualquer aqui").is_none());
    }

    #[test]
    fn fala_no_plano_comeca_no_de_e_some_ao_apagar() {
        let mut p: Plano = serde_json::from_value(json!({"id": "005", "segundos": 5.0})).unwrap();
        let r = definir(&mut p, "p10", "l1.wav", 1.0, 1.0, vec![0.0, 1.0, 1.0, 0.0]);
        assert_eq!(r["de"], 1.0);
        assert_eq!(boca_no_tempo(&p, "p10", 0.5), 0.0);
        assert!(boca_no_tempo(&p, "p10", 1.0 + 1.5 / QPS) > 0.99);
        assert_eq!(boca_no_tempo(&p, "p11", 1.05), 0.0, "outra peça não fala");
        assert_eq!(boca_no_tempo(&p, "p10", 3.0), 0.0, "depois do som a boca fecha");
        let m = mistura_da_boca(&p, "p10", 1.0 + 1.5 / QPS);
        assert!(m.iter().any(|(c, _)| c == "V4"));
        assert!(m.iter().map(|(_, w)| *w).sum::<f32>() <= 1.0);
        // pôr de novo o mesmo som troca, não duplica
        definir(&mut p, "p10", "l1.wav", 2.0, 0.5, vec![1.0]);
        assert_eq!(falas(&p).len(), 1);
        assert_eq!(apagar(&mut p, "p10", None), 1);
        assert!(!p.extra.contains_key("falas"));
    }
}
