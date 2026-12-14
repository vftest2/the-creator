//! Sons do vídeo: música e efeitos sonoros, guardados na cena (`sons = [{id, arquivo, tipo, plano, de, volume,
//! entrar, sair, repetir, segundos}]`). Entram no vídeo gravado pelo Criador junto com as falas.
//!
//! - Música: costuma valer para o vídeo inteiro (`de` = segundo do vídeo), mais baixa que a voz, repetindo se for
//!   mais curta que o vídeo, entrando e saindo aos poucos.
//! - Efeito (porta, passo, trovão): preso a um plano (`plano` + `de` = segundo dentro dele); se o plano mudar de
//!   lugar ou de duração, o efeito vai junto.
//!
//! A janela do Criador não toca som: ouça no vídeo gravado (o Rascunho sai rápido).

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::cena::Cena;
use crate::estado::{Doc, Registro};
use crate::gravar::Faixa;

#[derive(Clone, Debug, PartialEq)]
pub struct SomDaCena {
    pub id: String,
    pub arquivo: String,
    /// "musica" ou "efeito"
    pub tipo: String,
    /// Preso a um plano (`de` conta dentro dele); sem plano, `de` é o segundo do vídeo inteiro.
    pub plano: Option<String>,
    pub de: f32,
    pub volume: f32,
    /// Segundos para entrar e sair aos poucos.
    pub entrar: f32,
    pub sair: f32,
    pub repetir: bool,
    /// Duração do arquivo (medida ao pôr; 0 = não sei).
    pub segundos: f32,
}

impl SomDaCena {
    fn de_json(v: &Value) -> Option<SomDaCena> {
        let num = |k: &str, p: f32| v.get(k).and_then(|x| x.as_f64()).map(|x| x as f32).unwrap_or(p);
        let tipo = v.get("tipo").and_then(|x| x.as_str()).unwrap_or("efeito").to_string();
        let musica = tipo == "musica";
        Some(SomDaCena {
            id: v.get("id")?.as_str()?.to_string(),
            arquivo: v.get("arquivo")?.as_str()?.to_string(),
            plano: v.get("plano").and_then(|x| x.as_str()).filter(|s| !s.is_empty()).map(String::from),
            de: num("de", 0.0),
            volume: num("volume", if musica { 0.35 } else { 1.0 }).clamp(0.0, 4.0),
            entrar: num("entrar", if musica { 0.5 } else { 0.0 }).max(0.0),
            sair: num("sair", if musica { 1.5 } else { 0.0 }).max(0.0),
            repetir: v.get("repetir").and_then(|x| x.as_bool()).unwrap_or(musica),
            segundos: num("segundos", 0.0),
            tipo,
        })
    }

    fn json(&self) -> Value {
        let r = |x: f32| (x as f64 * 100.0).round() / 100.0;
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("arquivo".into(), json!(self.arquivo));
        m.insert("tipo".into(), json!(self.tipo));
        if let Some(p) = &self.plano {
            m.insert("plano".into(), json!(p));
        }
        m.insert("de".into(), json!(r(self.de)));
        m.insert("volume".into(), json!(r(self.volume)));
        m.insert("entrar".into(), json!(r(self.entrar)));
        m.insert("sair".into(), json!(r(self.sair)));
        m.insert("repetir".into(), json!(self.repetir));
        m.insert("segundos".into(), json!(r(self.segundos)));
        Value::Object(m)
    }

    pub fn nome(&self) -> String {
        Path::new(&self.arquivo).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| self.arquivo.clone())
    }
}

pub fn da_cena(cena: &Cena) -> Vec<SomDaCena> {
    cena.extra.get("sons").and_then(|v| v.as_array()).map(|l| l.iter().filter_map(SomDaCena::de_json).collect()).unwrap_or_default()
}

pub fn guardar(cena: &mut Cena, sons: &[SomDaCena]) {
    if sons.is_empty() {
        cena.extra.remove("sons");
    } else {
        cena.extra.insert("sons".into(), Value::Array(sons.iter().map(|s| s.json()).collect()));
    }
}

fn id_novo(sons: &[SomDaCena]) -> String {
    let n = sons.iter().filter_map(|s| s.id.trim_start_matches('s').parse::<u32>().ok()).max().unwrap_or(0) + 1;
    format!("s{n}")
}

/// (onde começa no vídeo inteiro, duração) de cada plano, na ordem da cena, com os quadros arredondados como na gravação.
pub fn linha_do_tempo(cena: &Cena) -> Vec<(String, f32, f32)> {
    let fps = if cena.fps > 0.0 { cena.fps } else { 24.0 };
    let mut inicio = 0.0;
    cena.planos
        .iter()
        .map(|p| {
            let d = (p.segundos * fps).round().max(1.0) / fps;
            let x = (p.id.clone(), inicio, d);
            inicio += d;
            x
        })
        .collect()
}

/// As faixas de música e efeito que caem dentro de um plano, com o tempo contado a partir do começo dele.
/// Devolve também os avisos (arquivo sumido, plano que não existe).
pub fn faixas_do_plano(cena: &Cena, plano: &str, avisos: &mut Vec<String>) -> Vec<Faixa> {
    let linha = linha_do_tempo(cena);
    let total: f32 = linha.iter().map(|l| l.2).sum();
    let Some((_, comeco, dur)) = linha.iter().find(|l| l.0 == plano).cloned() else { return vec![] };
    let mut faixas = vec![];
    for s in da_cena(cena) {
        // onde o som começa no vídeo inteiro
        let no_video = match &s.plano {
            Some(p) => match linha.iter().find(|l| &l.0 == p) {
                Some(l) => l.1 + s.de,
                None => {
                    let a = format!("som {} ({}): o plano {p} não existe mais", s.id, s.nome());
                    if !avisos.contains(&a) {
                        avisos.push(a);
                    }
                    continue;
                }
            },
            None => s.de,
        };
        let de = no_video - comeco;
        let acaba_sozinho = !s.repetir && s.segundos > 0.0;
        if de >= dur || (acaba_sozinho && de + s.segundos <= 0.0) {
            continue;
        }
        if !Path::new(&s.arquivo).is_file() {
            let a = format!("falta o som {}", s.arquivo);
            if !avisos.contains(&a) {
                avisos.push(a);
            }
            continue;
        }
        // sai aos poucos no fim do som ou, se ele passa do fim do vídeo (ou repete), no fim do vídeo
        let ate_o_fim_do_video = total - no_video;
        let sair_em = if s.sair <= 0.0 {
            None
        } else if acaba_sozinho && s.segundos < ate_o_fim_do_video {
            Some((s.segundos - s.sair).max(0.0))
        } else {
            Some((ate_o_fim_do_video - s.sair).max(0.0))
        };
        faixas.push(Faixa { arquivo: PathBuf::from(&s.arquivo), de, volume: s.volume, entrar: s.entrar, sair_em, sair: s.sair, repetir: s.repetir });
    }
    faixas
}

/// Põe um som novo na cena (mede a duração do arquivo). Devolve o som posto.
pub fn por(cena: &mut Cena, arquivo: &str, tipo: &str, plano: Option<&str>, de: f32, ffmpeg: &str) -> Result<SomDaCena, String> {
    if !Path::new(arquivo).is_file() {
        return Err(format!("não achei o arquivo de som {arquivo}"));
    }
    if let Some(p) = plano {
        if cena.plano(p).is_none() {
            return Err(format!("não existe o plano {p}"));
        }
    }
    let tipo = if tipo == "musica" || tipo == "música" { "musica" } else { "efeito" };
    let segundos = crate::fala::duracao_do_som(Path::new(arquivo), ffmpeg)?;
    let mut sons = da_cena(cena);
    let base = json!({"id": id_novo(&sons), "arquivo": arquivo, "tipo": tipo, "de": de, "segundos": segundos});
    let mut s = SomDaCena::de_json(&base).ok_or("som inválido")?;
    s.plano = plano.map(String::from);
    sons.push(s.clone());
    guardar(cena, &sons);
    Ok(s)
}

// ---------------------------------------------------------------- IA

pub fn ferramentas() -> Value {
    let num = |d: &str| json!({"type":"number","description":d});
    json!([
        {"name":"som","description":"Música e efeitos sonoros do vídeo gravado pelo Criador (gravar_video); as falas dos personagens continuam em `fala`. Sem argumentos lista os sons e a linha do tempo dos planos. Com 'arquivo' põe um som novo: tipo 'musica' (padrão para o vídeo inteiro: volume 0.35, repete se for curta, entra em 0.5 s e sai em 1.5 s no fim do vídeo) ou 'efeito' (porta, passo, trovão: dê 'plano' e 'de' = segundo dentro do plano; volume 1). Com 'id' muda só o que vier; apagar=true tira. Música embaixo de fala: volume 0.2 a 0.35; sozinha: 0.6 a 0.8. A janela não toca som: grave um rascunho (gravar_video {escala:0.5}) para ouvir.",
         "inputSchema":{"type":"object","properties":{
            "arquivo":{"type":"string","description":"caminho do som (wav, mp3, m4a, ogg...)"},
            "tipo":{"type":"string","enum":["musica","efeito"]},
            "plano":{"type":"string","description":"prende o som a um plano ('de' conta dentro dele); '' solta (o 'de' passa a ser o segundo do vídeo inteiro)"},
            "de":num("segundo em que começa (no plano, ou no vídeo inteiro sem plano)"),
            "volume":num("0 a 4 (1 = como o arquivo)"),
            "entrar":num("segundos para entrar aos poucos"),
            "sair":num("segundos para sair aos poucos (no fim do som, ou no fim do vídeo se ele for mais longo ou repetir)"),
            "repetir":{"type":"boolean","description":"recomeça quando acaba, até o fim do vídeo"},
            "id":{"type":"string","description":"som já posto, para mudar ou apagar"},
            "apagar":{"type":"boolean"}}}},
    ])
}

fn resumo(cena: &Cena) -> Value {
    let total: f32 = linha_do_tempo(cena).iter().map(|l| l.2).sum();
    json!({
        "sons": da_cena(cena).iter().map(|s| s.json()).collect::<Vec<_>>(),
        "planos": linha_do_tempo(cena).iter().map(|(id, a, d)| json!({"plano": id, "comeca_em": (*a as f64 * 100.0).round() / 100.0, "segundos": d})).collect::<Vec<_>>(),
        "video_segundos": total,
    })
}

pub fn executar(a: &Value, doc: &mut Doc, config: &crate::config::Config, registro: &mut Registro) -> Result<Value, String> {
    let texto = |k: &str| a.get(k).and_then(|v| v.as_str());
    let num = |k: &str| a.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
    let mudar = |s: &mut SomDaCena| {
        if let Some(v) = num("de") { s.de = v }
        if let Some(v) = num("volume") { s.volume = v.clamp(0.0, 4.0) }
        if let Some(v) = num("entrar") { s.entrar = v.max(0.0) }
        if let Some(v) = num("sair") { s.sair = v.max(0.0) }
        if let Some(v) = a.get("repetir").and_then(|v| v.as_bool()) { s.repetir = v }
    };
    if let Some(id) = texto("id") {
        let mut sons = da_cena(&doc.cena);
        let Some(i) = sons.iter().position(|s| s.id == id) else { return Err(format!("não existe o som {id}")) };
        if a.get("apagar").and_then(|v| v.as_bool()) == Some(true) {
            let s = sons.remove(i);
            doc.editar(|c| guardar(c, &sons));
            registro.add(format!("IA tirou o som {}", s.nome()));
            return Ok(json!({"apagado": id}));
        }
        if let Some(p) = texto("plano") {
            if !p.is_empty() && doc.cena.plano(p).is_none() {
                return Err(format!("não existe o plano {p}"));
            }
            sons[i].plano = if p.is_empty() { None } else { Some(p.to_string()) };
        }
        mudar(&mut sons[i]);
        let r = sons[i].json();
        doc.editar(|c| guardar(c, &sons));
        registro.add(format!("IA ajustou o som {}", sons[i].nome()));
        return Ok(json!({"som": r}));
    }
    let Some(arquivo) = texto("arquivo") else { return Ok(resumo(&doc.cena)) };
    let plano = texto("plano").filter(|p| !p.is_empty());
    let tipo = texto("tipo").unwrap_or(if plano.is_some() { "efeito" } else { "musica" });
    let mut r = Err(String::new());
    let ffmpeg = config.ffmpeg_exe.clone();
    doc.editar(|c| {
        r = por(c, arquivo, tipo, plano, num("de").unwrap_or(0.0), &ffmpeg).map(|s| {
            let mut sons = da_cena(c);
            if let Some(x) = sons.iter_mut().find(|x| x.id == s.id) {
                mudar(x);
            }
            let v = sons.iter().find(|x| x.id == s.id).map(|x| x.json()).unwrap_or(Value::Null);
            guardar(c, &sons);
            v
        });
    });
    let v = r?;
    registro.add(format!("IA pôs o som {}", Path::new(arquivo).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
    Ok(json!({"som": v, "video_segundos": linha_do_tempo(&doc.cena).iter().map(|l| l.2).sum::<f32>()}))
}

// ---------------------------------------------------------------- janela

/// A janela "Sons do vídeo": lista, volume, onde começa, e os botões de pôr música e efeito.
pub fn janela(ctx: &bevy_egui::egui::Context, aberta: &mut bool, doc: &mut Doc, config: &crate::config::Config, registro: &mut Registro, tempo: &crate::direcao::Tempo) {
    use bevy_egui::egui;
    let mut fica = *aberta;
    egui::Window::new("Sons do vídeo").open(&mut fica).default_width(560.0).show(ctx, |ui| {
        ui.weak("Música e efeitos entram no vídeo gravado (Gravar vídeo ou Rascunho), junto com as falas. A janela não toca som.");
        let filtro = ["wav", "mp3", "m4a", "ogg", "flac", "aac"];
        ui.horizontal(|ui| {
            if ui.button("➕ Música…").on_hover_text("vale para o vídeo inteiro: baixa, repetindo, entrando e saindo aos poucos").clicked() {
                if let Some(arq) = rfd::FileDialog::new().add_filter("Som", &filtro).pick_file() {
                    let mut r = Err(String::new());
                    doc.editar(|c| r = por(c, &arq.display().to_string(), "musica", None, 0.0, &config.ffmpeg_exe));
                    registro.add(match r {
                        Ok(s) => format!("Música posta: {}", s.nome()),
                        Err(e) => format!("Não consegui pôr a música: {e}"),
                    });
                }
            }
            let plano = tempo.plano.clone().filter(|p| doc.cena.plano(p).is_some());
            let dica = match &plano {
                Some(p) => format!("entra no plano {p}, no segundo {:.1} (onde o tempo está agora)", tempo.t),
                None => "abra um plano (Direção › Planos ou Assistir) e pare no segundo certo: o efeito entra ali".to_string(),
            };
            if ui.add_enabled(plano.is_some(), egui::Button::new("➕ Efeito…")).on_hover_text(dica).on_disabled_hover_text("abra um plano e pare no segundo certo: o efeito entra ali").clicked() {
                if let Some(arq) = rfd::FileDialog::new().add_filter("Som", &filtro).pick_file() {
                    let mut r = Err(String::new());
                    let de = (tempo.t * 100.0).round() / 100.0;
                    doc.editar(|c| r = por(c, &arq.display().to_string(), "efeito", plano.as_deref(), de, &config.ffmpeg_exe));
                    registro.add(match r {
                        Ok(s) => format!("Efeito posto: {}", s.nome()),
                        Err(e) => format!("Não consegui pôr o efeito: {e}"),
                    });
                }
            }
        });
        ui.separator();
        let atuais = da_cena(&doc.cena);
        if atuais.is_empty() {
            ui.weak("Nenhum som ainda.");
            return;
        }
        let mut sons = atuais.clone();
        let mut apagar = None;
        let mut comecou = false;
        let ids_planos: Vec<String> = doc.cena.planos.iter().map(|p| p.id.clone()).collect();
        egui::Grid::new("sons-do-video").num_columns(7).striped(true).show(ui, |ui| {
            for t in ["", "Som", "Onde", "Começa", "Volume", "Repete", ""] {
                ui.weak(t);
            }
            ui.end_row();
            for (i, s) in sons.iter_mut().enumerate() {
                let ver = |r: egui::Response| r.drag_started() || (r.changed() && !r.dragged());
                ui.label(if s.tipo == "musica" { "🎵" } else { "🔊" });
                let falta = !Path::new(&s.arquivo).is_file();
                let nome = if falta { format!("⚠ {}", s.nome()) } else { s.nome() };
                ui.label(nome).on_hover_text(format!("{}\n{:.1} s{}", s.arquivo, s.segundos, if falta { "\no arquivo sumiu" } else { "" }));
                let mut onde = s.plano.clone();
                egui::ComboBox::from_id_salt(("som-plano", i)).width(92.0).selected_text(onde.clone().map(|p| format!("plano {p}")).unwrap_or_else(|| "vídeo inteiro".into())).show_ui(ui, |ui| {
                    ui.selectable_value(&mut onde, None, "vídeo inteiro");
                    for p in &ids_planos {
                        ui.selectable_value(&mut onde, Some(p.clone()), format!("plano {p}"));
                    }
                });
                if onde != s.plano {
                    s.plano = onde;
                    comecou = true;
                }
                comecou |= ver(ui.add(egui::DragValue::new(&mut s.de).speed(0.05).suffix(" s")).on_hover_text("segundo em que começa: dentro do plano, ou do vídeo inteiro"));
                comecou |= ver(ui.add(egui::Slider::new(&mut s.volume, 0.0..=2.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0))));
                comecou |= ver(ui.checkbox(&mut s.repetir, ""));
                if ui.small_button("🗑").on_hover_text("tirar este som").clicked() {
                    apagar = Some(i);
                }
                ui.end_row();
            }
        });
        if let Some(i) = apagar {
            sons.remove(i);
            comecou = true;
        }
        if sons != atuais {
            if comecou {
                doc.marcar_desfazer();
            }
            doc.mexer(|c| guardar(c, &sons));
        }
    });
    *aberta = fica;
}

#[cfg(test)]
mod testes {
    use super::*;

    fn cena_com_planos() -> Cena {
        let mut c = Cena::default();
        c.fps = 30.0;
        for (id, s) in [("001", 4.0), ("002", 6.0)] {
            c.planos.push(serde_json::from_value(json!({"id": id, "segundos": s})).unwrap());
        }
        c
    }

    #[test]
    fn som_guardado_e_lido_de_volta() {
        let mut c = cena_com_planos();
        let s = SomDaCena::de_json(&json!({"id": "s1", "arquivo": "a.mp3", "tipo": "musica"})).unwrap();
        assert!((s.volume - 0.35).abs() < 1e-6 && s.repetir, "música nasce baixa e repetindo");
        guardar(&mut c, &[s.clone()]);
        assert_eq!(da_cena(&c), vec![s]);
        guardar(&mut c, &[]);
        assert!(c.extra.get("sons").is_none());
        let e = SomDaCena::de_json(&json!({"id": "s2", "arquivo": "b.wav", "tipo": "efeito"})).unwrap();
        assert!((e.volume - 1.0).abs() < 1e-6 && !e.repetir);
    }

    #[test]
    fn faixas_caem_no_plano_certo() {
        let mut c = cena_com_planos();
        // o próprio arquivo de teste serve de "som" (só precisa existir)
        let existe = file!().replace('\\', "/");
        let arq = if Path::new(&existe).is_file() { existe } else { std::env::current_exe().unwrap().display().to_string() };
        guardar(
            &mut c,
            &[
                SomDaCena::de_json(&json!({"id": "s1", "arquivo": arq, "tipo": "musica", "de": 1.0, "sair": 2.0})).unwrap(),
                SomDaCena::de_json(&json!({"id": "s2", "arquivo": arq, "tipo": "efeito", "plano": "002", "de": 0.5, "segundos": 1.0})).unwrap(),
            ],
        );
        let mut avisos = vec![];
        let p1 = faixas_do_plano(&c, "001", &mut avisos);
        assert_eq!(p1.len(), 1, "no plano 001 só a música");
        assert!((p1[0].de - 1.0).abs() < 1e-4);
        // música que repete sai aos poucos no fim do vídeo (10 s): começa em 1 s, então 7 s depois de começar
        assert!((p1[0].sair_em.unwrap() - 7.0).abs() < 1e-3);
        let p2 = faixas_do_plano(&c, "002", &mut avisos);
        assert_eq!(p2.len(), 2);
        assert!((p2[0].de + 3.0).abs() < 1e-4, "a música já vinha tocando há 3 s");
        assert!((p2[1].de - 0.5).abs() < 1e-4, "o efeito entra meio segundo depois do corte");
        assert!(avisos.is_empty());
    }
}
