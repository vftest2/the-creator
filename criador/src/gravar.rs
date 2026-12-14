//! Gravar vídeo dos planos direto no Criador (sem o Blender).
//!
//! Quadro a quadro: o relógio do plano para em cada quadro (k / fps), a cena se acerta por alguns ciclos,
//! uma câmera própria desenha numa imagem 9:16 (fora da janela, sem interface nem guias) e o quadro vai
//! cru para o FFmpeg, que faz um MP4 por plano. No fim, junta todos num vídeo só.
//! Com "9:16 + 16:9", duas câmeras seguem a câmera do plano no mesmo quadro (uma em pé, outra deitada) e
//! cada uma vai para o seu FFmpeg: os dois vídeos saem de uma vez só, iguais no tempo.
//! O tempo do programa (`Time`) também anda fixo durante a gravação, para fogo, chuva e vento baterem.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::time::TimeUpdateStrategy;
use bevy::window::{PresentMode, PrimaryWindow};

use crate::config::Config;
use crate::estado::{Doc, Registro};

/// Ciclos de espera em cada quadro antes de fotografar (a cena se acerta no tempo novo).
const ESPERA_QUADRO: u32 = 2;
/// No primeiro quadro de cada plano espera mais: clima, efeitos e luzes do plano novo entram.
const ESPERA_PLANO: u32 = 10;
/// Antes do primeiro quadro do vídeo: a câmera da gravação é nova e a placa de vídeo prepara os materiais para ela aos
/// poucos (sem isto os primeiros quadros saíam vazios, só com a cor da neblina).
const ESPERA_COMECO: f32 = 2.0;
/// Há quantos ciclos a placa de vídeo não tem nenhum material na fila de preparo, e quantos a gravação pede: no começo do
/// vídeo e na troca de plano. Não espera para sempre: um material com erro nunca sairia da fila.
static SEM_FILA: AtomicU32 = AtomicU32::new(0);
const CICLOS_SEM_FILA: [u32; 2] = [60, 8];
const ESPERA_MAXIMA: f32 = 60.0;

/// Conta, do lado da placa de vídeo, os ciclos sem material na fila.
pub fn registrar(app: &mut App) {
    if let Some(r) = app.get_sub_app_mut(bevy::render::RenderApp) {
        r.add_systems(
            bevy::render::Render,
            (|fila: Res<bevy::render::render_resource::PipelineCache>| {
                if fila.waiting_pipelines().next().is_some() {
                    SEM_FILA.store(0, Ordering::Relaxed);
                } else {
                    SEM_FILA.fetch_add(1, Ordering::Relaxed);
                }
            })
            .in_set(bevy::render::RenderSystems::Cleanup),
        );
    }
}
/// Quadros fotografados e ainda não entregues ao FFmpeg (cada um tem ~8 MB em 1080×1920).
const MAX_NO_CAMINHO: u32 = 6;

/// Em que formato(s) gravar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Formatos {
    /// 9:16, em pé (celular: Reels, TikTok, Shorts)
    #[default]
    Vertical,
    /// 16:9, deitado (YouTube, TV)
    Horizontal,
    /// os dois de uma vez, na mesma passada
    Os2,
}

impl Formatos {
    pub const TODOS: [Formatos; 3] = [Formatos::Vertical, Formatos::Horizontal, Formatos::Os2];
    pub fn nome(self) -> &'static str {
        match self {
            Formatos::Vertical => "9:16",
            Formatos::Horizontal => "16:9",
            Formatos::Os2 => "9:16 + 16:9",
        }
    }
    pub fn de(t: &str) -> Option<Formatos> {
        match t.trim().to_lowercase().replace(' ', "").as_str() {
            "9:16" | "vertical" | "empe" | "em_pe" => Some(Formatos::Vertical),
            "16:9" | "horizontal" | "deitado" => Some(Formatos::Horizontal),
            "9:16+16:9" | "16:9+9:16" | "os2" | "os_dois" | "osdois" | "ambos" | "dois" => Some(Formatos::Os2),
            _ => None,
        }
    }
    /// Cada formato a gravar: true = deitado (16:9).
    fn deitados(self) -> Vec<bool> {
        match self {
            Formatos::Vertical => vec![false],
            Formatos::Horizontal => vec![true],
            Formatos::Os2 => vec![false, true],
        }
    }
}

/// O que pedir: quais planos (vazio = todos), tamanho e se junta tudo num vídeo só.
#[derive(Clone, Debug)]
pub struct PedidoGravacao {
    pub planos: Vec<String>,
    /// 1.0 = 1080×1920 (igual ao render do Blender), 0.5 = 540×960 (rápido, para conferir).
    pub escala: f32,
    pub juntar: bool,
    /// Escreve a fala de cada plano embaixo, na imagem.
    pub legenda: bool,
    /// 9:16, 16:9 ou os dois de uma vez.
    pub formatos: Formatos,
}

/// Como terminou a última gravação.
#[derive(Clone, Debug)]
pub struct Resultado {
    pub ok: bool,
    pub texto: String,
    pub arquivos: Vec<PathBuf>,
    pub segundos: f32,
}

#[derive(Resource, Default)]
pub struct Gravacao {
    /// Pedido feito pela janela ou pela IA; começa no próximo ciclo.
    pub pedido: Option<PedidoGravacao>,
    pub parar: bool,
    trabalho: Option<Trabalho>,
    pub ultimo: Option<Resultado>,
    /// Janela "Sons do vídeo" aberta.
    pub sons_aberto: bool,
    /// Caixinha "Legenda" do grupo Vídeo.
    pub legenda: bool,
    /// Escolha "formato" do grupo Vídeo.
    pub formatos: Formatos,
}

impl Gravacao {
    pub fn gravando(&self) -> bool {
        self.trabalho.is_some()
    }

    /// (quadros prontos, total, plano atual, texto curto) enquanto grava.
    pub fn progresso(&self) -> Option<(u32, u32, String, String)> {
        let t = self.trabalho.as_ref()?;
        let feitos = t.feitos.load(Ordering::Relaxed);
        let plano = t.planos.get(t.i).map(|p| p.0.clone()).unwrap_or_default();
        let texto = match t.fase {
            Fase::Quadros => {
                let passou = t.inicio.elapsed().as_secs_f32();
                let falta = if feitos > 5 { passou / feitos as f32 * (t.total - feitos) as f32 } else { f32::NAN };
                if falta.is_finite() {
                    format!("plano {plano} · {feitos}/{} quadros · falta ~{}", t.total, duracao_em_texto(falta))
                } else {
                    format!("plano {plano} · {feitos}/{} quadros", t.total)
                }
            }
            Fase::Fechando => "terminando os vídeos…".into(),
            Fase::Juntando(_) => "juntando os planos num vídeo só…".into(),
        };
        Some((feitos, t.total, plano, texto))
    }

    pub fn situacao(&self) -> serde_json::Value {
        use serde_json::json;
        if let Some((feitos, total, plano, texto)) = self.progresso() {
            let t = self.trabalho.as_ref().unwrap();
            return json!({"gravando": true, "plano": plano, "quadros_prontos": feitos, "quadros_total": total, "situacao": texto,
                          "pasta": t.pasta.display().to_string()});
        }
        match &self.ultimo {
            Some(r) => json!({"gravando": false, "ok": r.ok, "resultado": r.texto, "segundos": (r.segundos * 10.0).round() / 10.0,
                              "arquivos": r.arquivos.iter().map(|a| a.display().to_string()).collect::<Vec<_>>()}),
            None => json!({"gravando": false, "resultado": "nenhuma gravação ainda"}),
        }
    }
}

fn duracao_em_texto(s: f32) -> String {
    if s < 60.0 { format!("{:.0} s", s.max(1.0)) } else { format!("{:.0} min {:02.0} s", (s / 60.0).floor(), s % 60.0) }
}

enum Fase {
    Quadros,
    /// Esperando os FFmpeg de cada plano terminarem.
    Fechando,
    /// Juntando os planos num vídeo só (um por formato).
    Juntando(Vec<JoinHandle<Result<(), String>>>),
}

/// O som de um plano: as falas (arquivo, segundo em que começa) e a duração do plano.
/// `None` quando nenhum plano da gravação tem fala (o vídeo sai mudo, como antes).
#[derive(Clone, Debug)]
pub struct Som {
    pub falas: Vec<Faixa>,
    pub segundos: f32,
}

/// Um som dentro de um plano: fala, música ou efeito.
#[derive(Clone, Debug, PartialEq)]
pub struct Faixa {
    pub arquivo: PathBuf,
    /// Segundo do plano em que o som começa (negativo: já vinha tocando do plano anterior).
    pub de: f32,
    pub volume: f32,
    /// Segundos para entrar aos poucos.
    pub entrar: f32,
    /// Segundo do próprio som em que ele começa a sair aos poucos, e em quanto tempo.
    pub sair_em: Option<f32>,
    pub sair: f32,
    /// Recomeça quando acaba.
    pub repetir: bool,
}

impl Faixa {
    pub fn fala(arquivo: PathBuf, de: f32) -> Faixa {
        Faixa { arquivo, de, volume: 1.0, entrar: 0.0, sair_em: None, sair: 0.0, repetir: false }
    }
}

/// Os argumentos do FFmpeg que põem as falas (ou silêncio) no vídeo mudo do plano.
pub fn args_do_som(video: &Path, som: &Som, destino: &Path) -> Vec<String> {
    let mut a: Vec<String> = vec!["-y".into(), "-v".into(), "error".into(), "-i".into(), video.display().to_string()];
    let falas: Vec<&Faixa> = som.falas.iter().filter(|f| f.de < som.segundos).collect();
    let mut filtro = String::new();
    if falas.is_empty() {
        a.extend(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"].map(String::from));
        filtro.push_str("[1:a]anull[som]");
    } else {
        for (i, f) in falas.iter().enumerate() {
            if f.repetir {
                a.extend(["-stream_loop".into(), "-1".into()]);
            }
            a.extend(["-i".into(), f.arquivo.display().to_string()]);
            // volume e entrar/sair aos poucos contam no tempo do próprio som, antes de cortar para o plano
            let mut jeito = String::new();
            if (f.volume - 1.0).abs() > 1e-3 {
                jeito.push_str(&format!("volume={:.3},", f.volume));
            }
            if f.entrar > 0.0 {
                jeito.push_str(&format!("afade=t=in:st=0:d={:.3},", f.entrar));
            }
            if let Some(em) = f.sair_em.filter(|_| f.sair > 0.0) {
                jeito.push_str(&format!("afade=t=out:st={:.3}:d={:.3},", em, f.sair));
            }
            // som que começa antes do plano: corta o começo; depois: espera até o segundo dele
            let tempo = if f.de < 0.0 {
                format!("atrim=start={:.3},asetpts=PTS-STARTPTS", -f.de)
            } else {
                format!("adelay={}:all=1", (f.de * 1000.0).round() as i64)
            };
            filtro.push_str(&format!("[{}:a]aresample=48000,aformat=channel_layouts=stereo,{jeito}{tempo}[f{i}];", i + 1));
        }
        for i in 0..falas.len() {
            filtro.push_str(&format!("[f{i}]"));
        }
        filtro.push_str(&format!("amix=inputs={}:normalize=0:duration=longest,apad[som]", falas.len()));
    }
    a.extend(["-filter_complex".into(), filtro]);
    a.extend(["-map", "0:v", "-map", "[som]", "-c:v", "copy", "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-t"].map(String::from));
    a.push(format!("{:.3}", som.segundos));
    a.extend(["-movflags", "+faststart"].map(String::from));
    a.push(destino.display().to_string());
    a
}

/// Põe o som no vídeo mudo e apaga o mudo.
fn por_som(ffmpeg: &str, mudo: &Path, som: &Som, destino: &Path) -> Result<(), String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(args_do_som(mudo, som, destino));
    sem_janela(&mut cmd);
    let saida = cmd.output().map_err(|e| format!("não consegui chamar o ffmpeg: {e}"))?;
    if !saida.status.success() {
        return Err(format!("o ffmpeg não pôs o som em {}: {}", destino.display(), String::from_utf8_lossy(&saida.stderr).trim()));
    }
    let _ = std::fs::remove_file(mudo);
    Ok(())
}

/// Um FFmpeg recebendo os quadros de um plano, na ordem.
struct Escritor {
    envio: Option<Sender<(u32, Image)>>,
    linha: Option<JoinHandle<Result<(), String>>>,
}

/// Um formato sendo gravado: a câmera dele, a imagem onde ela desenha e os vídeos que saem.
struct Saida {
    largura: u32,
    altura: u32,
    imagem: Handle<Image>,
    camera: Entity,
    /// O MP4 de cada plano, na ordem de `planos`.
    arquivos: Vec<PathBuf>,
    /// A legenda (.ass) de cada plano, na mesma ordem; None = sem legenda.
    legendas: Vec<Option<String>>,
    escritores: Vec<Escritor>,
    /// O MP4 com todos os planos juntos.
    completo: PathBuf,
}

struct Trabalho {
    /// (id, quadros, som)
    planos: Vec<(String, u32, Option<Som>)>,
    /// Um por formato (9:16, 16:9): todos fotografam o mesmo quadro.
    saidas: Vec<Saida>,
    /// Falas cujo arquivo de som não existe (o vídeo sai sem elas).
    avisos: Vec<String>,
    fps: f32,
    i: usize,
    quadro: u32,
    espera: u32,
    enviados: u32,
    feitos: Arc<AtomicU32>,
    total: u32,
    erro: Arc<Mutex<Option<String>>>,
    fase: Fase,
    juntar: bool,
    pasta: PathBuf,
    inicio: Instant,
    /// Como o relógio da direção estava antes (volta no fim).
    antes: (Option<String>, f32, bool, bool, bool),
    vsync_antes: Option<PresentMode>,
}

#[derive(Component)]
pub struct CameraGravacao;

fn nome_limpo(s: &str) -> String {
    let n: String = s.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if n.is_empty() { "cena".into() } else { n }
}

fn sem_janela(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // sem janela preta
    }
    let _ = cmd;
}

/// Abre o FFmpeg de um plano e a linha que entrega os quadros em ordem.
fn abrir_escritor(ffmpeg: &str, final_: &Path, som: Option<Som>, legenda: Option<String>, largura: u32, altura: u32, fps: f32, feitos: Arc<AtomicU32>, erro: Arc<Mutex<Option<String>>>) -> Result<Escritor, String> {
    // com som, a imagem vai primeiro para um arquivo mudo; o som entra depois
    let destino = if som.is_some() { final_.with_extension("mudo.mp4") } else { final_.to_path_buf() };
    let destino = destino.as_path();
    let log = destino.with_extension("log");
    let arq_log = std::fs::File::create(&log).map_err(|e| format!("não consegui criar {}: {e}", log.display()))?;
    // a legenda é um arquivo .ass ao lado do vídeo; o FFmpeg roda nessa pasta para o nome não ter "C:" nem barras
    let pasta = final_.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let arq_legenda = match &legenda {
        Some(texto) => {
            let nome = format!("{}.ass", final_.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
            std::fs::write(pasta.join(&nome), texto).map_err(|e| format!("não consegui gravar a legenda: {e}"))?;
            Some(nome)
        }
        None => None,
    };
    let mut cmd = Command::new(ffmpeg);
    cmd.current_dir(&pasta);
    cmd.args(["-y", "-v", "warning", "-f", "rawvideo", "-pix_fmt", "rgba", "-s"])
        .arg(format!("{largura}x{altura}"))
        .arg("-framerate")
        .arg(format!("{fps}"))
        .args(["-i", "-"]);
    if let Some(nome) = &arq_legenda {
        cmd.arg("-vf").arg(format!("ass={nome}"));
    }
    cmd.args(["-c:v", "libx264", "-preset", "medium", "-crf", "16", "-pix_fmt", "yuv420p", "-movflags", "+faststart"])
        .arg(destino)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::from(arq_log));
    sem_janela(&mut cmd);
    let mut filho = cmd.spawn().map_err(|e| format!("não consegui chamar o ffmpeg ({ffmpeg}): {e}"))?;
    let mut entrada = filho.stdin.take().ok_or("o ffmpeg não abriu a entrada")?;
    let (tx, rx): (Sender<(u32, Image)>, Receiver<(u32, Image)>) = channel();
    let destino = destino.to_path_buf();
    let final_ = final_.to_path_buf();
    let ffmpeg = ffmpeg.to_string();
    let linha = std::thread::spawn(move || -> Result<(), String> {
        let mut proximo = 0u32;
        let mut guardados: BTreeMap<u32, Image> = BTreeMap::new();
        let mut falha: Option<String> = None;
        for (k, img) in rx {
            guardados.insert(k, img);
            while let Some(img) = guardados.remove(&proximo) {
                if falha.is_none() {
                    let r = img
                        .try_into_dynamic()
                        .map_err(|e| format!("quadro {proximo} ilegível: {e:?}"))
                        .map(|d| d.to_rgba8())
                        .and_then(|rgba| {
                            if rgba.width() != largura || rgba.height() != altura {
                                return Err(format!("quadro {proximo} saiu {}×{} (esperava {largura}×{altura})", rgba.width(), rgba.height()));
                            }
                            entrada.write_all(rgba.as_raw()).map_err(|e| format!("o ffmpeg parou de receber quadros: {e}"))
                        });
                    if let Err(e) = r {
                        if let Ok(mut er) = erro.lock() {
                            er.get_or_insert(e.clone());
                        }
                        falha = Some(e);
                    }
                }
                feitos.fetch_add(1, Ordering::Relaxed);
                proximo += 1;
            }
        }
        drop(entrada);
        let status = filho.wait().map_err(|e| e.to_string())?;
        if let Some(e) = falha {
            return Err(e);
        }
        if !status.success() {
            let log = std::fs::read_to_string(destino.with_extension("log")).unwrap_or_default();
            let e = format!("o ffmpeg falhou em {}: {}", destino.display(), log.trim());
            if let Ok(mut er) = erro.lock() {
                er.get_or_insert(e.clone());
            }
            return Err(e);
        }
        let _ = std::fs::remove_file(destino.with_extension("log"));
        if let Some(nome) = &arq_legenda {
            let _ = std::fs::remove_file(pasta.join(nome));
        }
        if let Some(som) = som {
            if let Err(e) = por_som(&ffmpeg, &destino, &som, &final_) {
                if let Ok(mut er) = erro.lock() {
                    er.get_or_insert(e.clone());
                }
                return Err(e);
            }
        }
        Ok(())
    });
    Ok(Escritor { envio: Some(tx), linha: Some(linha) })
}

/// Junta os MP4 dos planos num só (sem refazer a imagem).
fn juntar_videos(ffmpeg: String, partes: Vec<PathBuf>, destino: PathBuf) -> JoinHandle<Result<(), String>> {
    std::thread::spawn(move || {
        let lista = destino.with_extension("lista.txt");
        let texto: String = partes.iter().map(|p| format!("file '{}'\n", p.display().to_string().replace('\\', "/").replace('\'', "'\\''"))).collect();
        std::fs::write(&lista, texto).map_err(|e| e.to_string())?;
        let mut cmd = Command::new(&ffmpeg);
        cmd.args(["-y", "-v", "error", "-f", "concat", "-safe", "0", "-i"]).arg(&lista).args(["-c", "copy", "-movflags", "+faststart"]).arg(&destino);
        sem_janela(&mut cmd);
        let saida = cmd.output().map_err(|e| format!("não consegui chamar o ffmpeg: {e}"))?;
        let _ = std::fs::remove_file(&lista);
        if !saida.status.success() {
            return Err(format!("o ffmpeg não juntou os planos: {}", String::from_utf8_lossy(&saida.stderr).trim()));
        }
        Ok(())
    })
}

/// O som de cada plano: falas, música e efeitos. Se nenhum tem som, todos ficam sem (vídeo mudo).
/// Se algum tem, os outros ganham silêncio: o vídeo completo junta os planos sem refazer, e todos precisam de som.
fn sons_dos_planos(doc: &Doc, ids: &[String], fps: f32) -> (Vec<Option<Som>>, Vec<String>) {
    let mut avisos = vec![];
    let sons: Vec<Som> = ids
        .iter()
        .map(|id| {
            let Some(p) = doc.cena.plano(id) else { return Som { falas: vec![], segundos: 0.0 } };
            let segundos = (p.segundos * fps).round().max(1.0) / fps;
            let mut falas = vec![];
            for f in crate::fala::falas(p) {
                let Some(audio) = f.get("audio").and_then(|v| v.as_str()) else { continue };
                let de = f.get("de").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                let arq = PathBuf::from(audio);
                if arq.is_file() {
                    falas.push(Faixa::fala(arq, de));
                } else {
                    avisos.push(format!("plano {id}: falta o som {audio}"));
                }
            }
            falas.extend(crate::sons::faixas_do_plano(&doc.cena, id, &mut avisos));
            Som { falas, segundos }
        })
        .collect();
    if sons.iter().all(|s| s.falas.is_empty()) {
        return (vec![None; ids.len()], avisos);
    }
    (sons.into_iter().map(Some).collect(), avisos)
}

/// Parte um texto em pedaços de até `max` letras, sem cortar palavra.
pub fn pedacos_da_legenda(texto: &str, max: usize) -> Vec<String> {
    let mut pedacos: Vec<String> = vec![];
    let mut atual = String::new();
    for palavra in texto.split_whitespace() {
        let cabe = atual.chars().count() + 1 + palavra.chars().count() <= max;
        if !atual.is_empty() && !cabe {
            pedacos.push(std::mem::take(&mut atual));
        }
        if !atual.is_empty() {
            atual.push(' ');
        }
        atual.push_str(palavra);
        // fim de frase fecha o pedaço se ele já tem um bom tamanho
        if atual.chars().count() >= max / 2 && palavra.ends_with(['.', '!', '?', '…']) {
            pedacos.push(std::mem::take(&mut atual));
        }
    }
    if !atual.is_empty() {
        pedacos.push(atual);
    }
    pedacos
}

fn tempo_ass(s: f32) -> String {
    let c = (s.max(0.0) * 100.0).round() as u32;
    format!("{}:{:02}:{:02}.{:02}", c / 360000, c / 6000 % 60, c / 100 % 60, c % 100)
}

/// A legenda do plano (formato .ass, quadro 1080×1920): o texto da ficha ("fala") aparece embaixo enquanto a voz
/// toca (do começo da primeira fala ao fim da última); sem som de fala, o plano inteiro. Texto comprido vai em
/// pedaços, cada um com o tempo proporcional ao tamanho. Sem texto, sem legenda.
pub fn legenda_do_plano(p: &crate::cena::Plano, fps: f32, deitado: bool) -> Option<String> {
    let texto = p.fala.trim();
    if texto.is_empty() {
        return None;
    }
    let dur = (p.segundos * fps).round().max(1.0) / fps;
    let (mut de, mut ate) = (f32::MAX, 0.0f32);
    for f in crate::fala::falas(p) {
        let a = f.get("de").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        let qps = f.get("qps").and_then(|v| v.as_f64()).unwrap_or(crate::fala::QPS as f64) as f32;
        let n = f.get("curva").and_then(|v| v.as_array()).map(|c| c.len()).unwrap_or(0) as f32;
        de = de.min(a);
        ate = ate.max(a + n / qps.max(1.0));
    }
    if de == f32::MAX || ate <= de {
        (de, ate) = (0.0, dur);
    }
    let (de, ate) = (de.clamp(0.0, dur), (ate + 0.25).min(dur));
    let pedacos = pedacos_da_legenda(texto, 64);
    let letras: usize = pedacos.iter().map(|x| x.chars().count()).sum::<usize>().max(1);
    // em pé: letra maior e mais para cima (fora dos botões do celular); deitado: embaixo, mais estreita
    let (rx, ry, fonte, lados, baixo) = if deitado { (1920, 1080, 54, 260, 70) } else { (1080, 1920, 62, 90, 330) };
    let mut ass = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {rx}\nPlayResY: {ry}\nWrapStyle: 0\nScaledBorderAndShadow: yes\n\n\
[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
Style: Fala,Arial,{fonte},&H00FFFFFF,&H00FFFFFF,&H00101010,&H80000000,-1,0,0,0,100,100,0,0,1,5,2,2,{lados},{lados},{baixo},1\n\n\
[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
    );
    let mut t = de;
    for ped in &pedacos {
        let fim = t + (ate - de) * ped.chars().count() as f32 / letras as f32;
        let limpo = ped.replace('{', "(").replace('}', ")").replace('\\', "/");
        ass.push_str(&format!("Dialogue: 0,{},{},Fala,,0,0,0,,{}\n", tempo_ass(t), tempo_ass(fim), limpo));
        t = fim;
    }
    Some(ass)
}

/// Confere o pedido e diz quantos quadros vai dar (para responder antes de começar).
pub fn conferir_pedido(doc: &Doc, p: &PedidoGravacao) -> Result<(Vec<String>, u32), String> {
    if doc.cena.planos.is_empty() {
        return Err("esta cena não tem planos: crie um em Direção › Planos".into());
    }
    let ids: Vec<String> = if p.planos.is_empty() { doc.cena.planos.iter().map(|x| x.id.clone()).collect() } else { p.planos.clone() };
    let mut total = 0;
    for id in &ids {
        let Some(pl) = doc.cena.plano(id) else { return Err(format!("não existe o plano {id}")) };
        total += (pl.segundos * doc.cena.fps).round().max(1.0) as u32;
    }
    Ok((ids, total * p.formatos.deitados().len() as u32))
}

/// Um passo da gravação por ciclo. Roda depois da câmera do plano (copia a câmera já no lugar).
#[allow(clippy::too_many_arguments)]
pub fn gravar(
    mut commands: Commands,
    mut grav: ResMut<Gravacao>,
    doc: Res<Doc>,
    config: Res<Config>,
    mut tempo: ResMut<crate::direcao::Tempo>,
    mut registro: ResMut<Registro>,
    mut imagens: ResMut<Assets<Image>>,
    mut estrategia: ResMut<TimeUpdateStrategy>,
    mut janelas: Query<&mut Window, With<PrimaryWindow>>,
    principal: Query<(&Transform, &Projection), (With<crate::construir::CameraPrincipal>, Without<CameraGravacao>)>,
    mut camera: Query<(&mut Transform, &mut Projection), With<CameraGravacao>>,
    filtro: Res<crate::estilo::FiltroAssentado>,
) {
    // ---------------------------------------------------------------- começar
    if let Some(pedido) = grav.pedido.take() {
        if grav.trabalho.is_some() {
            registro.add("Já está gravando: espere terminar ou pare antes.");
        } else {
            match comecar(&mut commands, &doc, &config, &pedido, &mut tempo, &mut imagens) {
                Ok(mut t) => {
                    *estrategia = TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / (t.fps as f64 * ESPERA_QUADRO as f64)));
                    if let Ok(mut j) = janelas.single_mut() {
                        t.vsync_antes = Some(j.present_mode);
                        j.present_mode = PresentMode::AutoNoVsync;
                    }
                    let tamanhos: Vec<String> = t.saidas.iter().map(|s| format!("{}×{}", s.largura, s.altura)).collect();
                    registro.add(format!("Gravando {} plano(s), {} quadros em {}…", t.planos.len(), t.total, tamanhos.join(" e ")));
                    grav.parar = false;
                    grav.trabalho = Some(t);
                }
                Err(e) => {
                    registro.add(format!("Não deu para gravar: {e}"));
                    grav.ultimo = Some(Resultado { ok: false, texto: e, arquivos: vec![], segundos: 0.0 });
                }
            }
            return;
        }
    }
    let Some(t) = grav.trabalho.as_mut() else { return };

    // as câmeras da gravação seguem a câmera do plano (cada uma acerta a proporção pela sua imagem:
    // a mesma lente na altura, então o 16:9 mostra a mesma altura e mais dos lados)
    if let Some((pt, pp)) = principal.iter().next() {
        for (mut ct, mut cp) in camera.iter_mut() {
            *ct = *pt;
            *cp = pp.clone();
        }
    }

    let erro = t.erro.lock().ok().and_then(|e| e.clone());
    if grav.parar || erro.is_some() {
        let texto = erro.unwrap_or_else(|| "gravação parada".into());
        terminar(&mut commands, &mut grav, &mut tempo, &mut estrategia, &mut janelas, &mut registro, false, texto);
        return;
    }
    let t = grav.trabalho.as_mut().unwrap();

    match &mut t.fase {
        Fase::Quadros => {
            if t.enviados.saturating_sub(t.feitos.load(Ordering::Relaxed)) >= MAX_NO_CAMINHO * t.saidas.len() as u32 {
                return; // o FFmpeg ainda está engolindo os anteriores
            }
            // o relógio fica parado no quadro: quem tocar o plano não anda sozinho
            let (id, n, _) = t.planos[t.i].clone();
            tempo.plano = Some(id.clone());
            tempo.t = t.quadro as f32 / t.fps;
            tempo.tocando = false;
            tempo.vista = true;
            tempo.sequencia = false;
            // com estilo (pixel, desenho), o filtro da câmera nova da gravação leva um tempo para ficar pronto:
            // antes disso os quadros sairiam vazios
            if !filtro.pronto() {
                return;
            }
            t.espera += 1;
            let precisa = if t.quadro == 0 { ESPERA_PLANO } else { ESPERA_QUADRO };
            if t.espera < precisa {
                return;
            }
            if t.quadro == 0 {
                let comeco = t.enviados == 0;
                let passou = t.inicio.elapsed().as_secs_f32();
                let fila = SEM_FILA.load(Ordering::Relaxed) < CICLOS_SEM_FILA[!comeco as usize] || !crate::miudezas::PRONTAS.load(Ordering::Relaxed);
                if comeco && passou < ESPERA_COMECO || fila && (passou < ESPERA_MAXIMA || !comeco && t.espera < 600) {
                    return;
                }
            }
            // fotografa este ciclo (uma foto por formato) e manda cada quadro para o FFmpeg do plano daquele formato
            let envios: Option<Vec<Sender<(u32, Image)>>> = t.saidas.iter().map(|s| s.escritores.last().and_then(|e| e.envio.clone())).collect();
            let Some(envios) = envios else { return };
            let k = t.quadro;
            for (s, envio) in t.saidas.iter().zip(envios) {
                let mut envio = Some(envio);
                commands.spawn(Screenshot::image(s.imagem.clone())).observe(move |ev: On<ScreenshotCaptured>| {
                    if let Some(tx) = envio.take() {
                        let _ = tx.send((k, ev.image.clone()));
                    }
                });
            }
            t.enviados += t.saidas.len() as u32;
            t.quadro += 1;
            t.espera = 0;
            if t.quadro >= n {
                // fecha a entrada deste plano (o FFmpeg termina quando os últimos quadros chegarem)
                for s in &mut t.saidas {
                    if let Some(e) = s.escritores.last_mut() {
                        e.envio = None;
                    }
                }
                t.i += 1;
                t.quadro = 0;
                if t.i >= t.planos.len() {
                    t.fase = Fase::Fechando;
                } else {
                    let som = t.planos[t.i].2.clone();
                    for s in &mut t.saidas {
                        match abrir_escritor(&config.ffmpeg_exe, &s.arquivos[t.i], som.clone(), s.legendas[t.i].clone(), s.largura, s.altura, t.fps, t.feitos.clone(), t.erro.clone()) {
                            Ok(e) => s.escritores.push(e),
                            Err(e) => {
                                if let Ok(mut er) = t.erro.lock() {
                                    er.get_or_insert(e);
                                }
                            }
                        }
                    }
                }
            }
        }
        Fase::Fechando => {
            if t.saidas.iter().flat_map(|s| &s.escritores).any(|e| e.linha.as_ref().is_some_and(|l| !l.is_finished())) {
                return;
            }
            for e in t.saidas.iter_mut().flat_map(|s| &mut s.escritores) {
                if let Some(Err(er)) = e.linha.take().map(|l| l.join().unwrap_or_else(|_| Err("a linha do ffmpeg caiu".into()))) {
                    if let Ok(mut x) = t.erro.lock() {
                        x.get_or_insert(er);
                    }
                }
            }
            if t.erro.lock().ok().is_some_and(|e| e.is_some()) {
                return; // o próximo ciclo termina com o erro
            }
            if t.juntar && t.planos.len() > 1 {
                let linhas = t.saidas.iter().map(|s| juntar_videos(config.ffmpeg_exe.clone(), s.arquivos.clone(), s.completo.clone())).collect();
                t.fase = Fase::Juntando(linhas);
            } else {
                let texto = format!("Vídeo pronto: {}", t.saidas.iter().flat_map(|s| &s.arquivos).map(|a| a.display().to_string()).collect::<Vec<_>>().join(", "));
                terminar(&mut commands, &mut grav, &mut tempo, &mut estrategia, &mut janelas, &mut registro, true, texto);
            }
        }
        Fase::Juntando(linhas) => {
            if linhas.iter().any(|l| !l.is_finished()) {
                return;
            }
            let Fase::Juntando(linhas) = std::mem::replace(&mut t.fase, Fase::Fechando) else { unreachable!() };
            let mut falhou = None;
            for l in linhas {
                if let Err(e) = l.join().unwrap_or_else(|_| Err("a linha do ffmpeg caiu".into())) {
                    falhou.get_or_insert(e);
                }
            }
            match falhou {
                None => {
                    let juntos: Vec<String> = t.saidas.iter().map(|s| s.completo.display().to_string()).collect();
                    let texto = format!("Vídeo pronto: {} (e um MP4 por plano na mesma pasta)", juntos.join(" e "));
                    terminar(&mut commands, &mut grav, &mut tempo, &mut estrategia, &mut janelas, &mut registro, true, texto);
                }
                Some(e) => {
                    if let Ok(mut x) = t.erro.lock() {
                        x.get_or_insert(e);
                    }
                }
            }
        }
    }
}

fn comecar(
    commands: &mut Commands,
    doc: &Doc,
    config: &Config,
    pedido: &PedidoGravacao,
    tempo: &mut crate::direcao::Tempo,
    imagens: &mut Assets<Image>,
) -> Result<Trabalho, String> {
    let (ids, total) = conferir_pedido(doc, pedido)?;
    let escala = pedido.escala.clamp(0.25, 2.0);
    // números pares: o H.264 em yuv420p pede
    let curto = ((1080.0 * escala / 2.0).round() as u32 * 2).max(2);
    let longo = ((1920.0 * escala / 2.0).round() as u32 * 2).max(2);
    let fps = if doc.cena.fps > 0.0 { doc.cena.fps } else { 24.0 };
    let base = doc.caminho.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "cena".into());
    let pasta = PathBuf::from(&config.pasta_render).join(nome_limpo(&base));
    std::fs::create_dir_all(&pasta).map_err(|e| format!("não consegui criar {}: {e}", pasta.display()))?;
    let (sons, avisos) = sons_dos_planos(doc, &ids, fps);
    let planos: Vec<(String, u32, Option<Som>)> = ids
        .iter()
        .zip(sons)
        .map(|(id, som)| {
            let n = doc.cena.plano(id).map(|p| (p.segundos * fps).round().max(1.0) as u32).unwrap_or(1);
            (id.clone(), n, som)
        })
        .collect();
    let feitos = Arc::new(AtomicU32::new(0));
    let erro = Arc::new(Mutex::new(None));
    let formato = bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb;
    let mut saidas = vec![];
    for deitado in pedido.formatos.deitados() {
        // o 9:16 mantém os nomes de sempre; o 16:9 ganha "-16x9" no fim
        let fim = if deitado { "-16x9" } else { "" };
        let (largura, altura) = if deitado { (longo, curto) } else { (curto, longo) };
        let arquivos: Vec<PathBuf> = ids.iter().map(|id| pasta.join(format!("plano-{}{fim}.mp4", nome_limpo(id)))).collect();
        let legendas: Vec<Option<String>> =
            ids.iter().map(|id| if pedido.legenda { doc.cena.plano(id).and_then(|p| legenda_do_plano(p, fps, deitado)) } else { None }).collect();
        let primeiro = abrir_escritor(&config.ffmpeg_exe, &arquivos[0], planos[0].2.clone(), legendas[0].clone(), largura, altura, fps, feitos.clone(), erro.clone())?;
        let imagem = imagens.add(Image::new_target_texture(largura, altura, formato, None));
        let camera = commands
            .spawn((
                Camera3d::default(),
                Camera { order: -2 - saidas.len() as isize, ..default() },
                bevy::camera::RenderTarget::Image(imagem.clone().into()),
                Transform::default(),
                CameraGravacao,
                Name::new(if deitado { "Câmera da gravação (16:9)" } else { "Câmera da gravação (9:16)" }),
            ))
            .id();
        saidas.push(Saida { largura, altura, imagem, camera, arquivos, legendas, escritores: vec![primeiro], completo: pasta.join(format!("{}{fim}.mp4", nome_limpo(&base))) });
    }
    let antes = (tempo.plano.clone(), tempo.t, tempo.tocando, tempo.vista, tempo.sequencia);
    Ok(Trabalho {
        planos,
        saidas,
        avisos,
        fps,
        i: 0,
        quadro: 0,
        espera: 0,
        enviados: 0,
        feitos,
        total,
        erro,
        fase: Fase::Quadros,
        juntar: pedido.juntar,
        pasta,
        inicio: Instant::now(),
        antes,
        vsync_antes: None,
    })
}

#[allow(clippy::too_many_arguments)]
fn terminar(
    commands: &mut Commands,
    grav: &mut Gravacao,
    tempo: &mut crate::direcao::Tempo,
    estrategia: &mut TimeUpdateStrategy,
    janelas: &mut Query<&mut Window, With<PrimaryWindow>>,
    registro: &mut Registro,
    ok: bool,
    texto: String,
) {
    let Some(mut t) = grav.trabalho.take() else { return };
    // fecha as entradas que sobraram (os FFmpeg terminam sozinhos, em segundo plano)
    for s in &mut t.saidas {
        for e in &mut s.escritores {
            e.envio = None;
        }
        commands.entity(s.camera).despawn();
    }
    *estrategia = TimeUpdateStrategy::Automatic;
    if let (Some(pm), Ok(mut j)) = (t.vsync_antes, janelas.single_mut()) {
        j.present_mode = pm;
    }
    (tempo.plano, tempo.t, tempo.tocando, tempo.vista, tempo.sequencia) = t.antes.clone();
    let segundos = t.inicio.elapsed().as_secs_f32();
    let mut arquivos: Vec<PathBuf> = vec![];
    if ok {
        for s in &t.saidas {
            if t.juntar && t.planos.len() > 1 {
                arquivos.push(s.completo.clone());
            }
            arquivos.extend(s.arquivos.iter().cloned());
        }
    }
    let texto = if t.avisos.is_empty() { texto } else { format!("{texto}. Atenção: {}", t.avisos.join("; ")) };
    registro.add(if ok { format!("{texto} ({})", duracao_em_texto(segundos)) } else { format!("Gravação não terminou: {texto}") });
    grav.parar = false;
    grav.ultimo = Some(Resultado { ok, texto, arquivos, segundos });
    let _ = t.pasta;
}

/// A pasta dos vídeos da cena aberta.
pub fn pasta_da_cena(config: &Config, doc: &Doc) -> PathBuf {
    let base = doc.caminho.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "cena".into());
    PathBuf::from(&config.pasta_render).join(nome_limpo(&base))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nomes_de_arquivo_sem_caracteres_ruins() {
        assert_eq!(nome_limpo("001"), "001");
        assert_eq!(nome_limpo("ep 1/plano:2"), "ep_1_plano_2");
        assert_eq!(nome_limpo(""), "cena");
    }

    #[test]
    fn som_das_falas_no_tempo_certo() {
        let som = Som { falas: vec![Faixa::fala(PathBuf::from("a.wav"), 1.5), Faixa::fala(PathBuf::from("b.wav"), -0.25), Faixa::fala(PathBuf::from("c.wav"), 9.0)], segundos: 4.0 };
        let a = args_do_som(Path::new("v.mudo.mp4"), &som, Path::new("v.mp4")).join(" ");
        assert!(a.contains("-i a.wav") && a.contains("-i b.wav"));
        assert!(!a.contains("c.wav"), "fala que começa depois do fim do plano fica fora");
        assert!(a.contains("adelay=1500:all=1"));
        assert!(a.contains("atrim=start=0.250"));
        assert!(a.contains("amix=inputs=2") && a.contains("-t 4.000"));
        let mudo = args_do_som(Path::new("v.mudo.mp4"), &Som { falas: vec![], segundos: 2.0 }, Path::new("v.mp4")).join(" ");
        assert!(mudo.contains("anullsrc"), "plano sem fala ganha silêncio");
    }

    #[test]
    fn musica_baixa_repetindo_e_saindo_aos_poucos() {
        let musica = Faixa { arquivo: PathBuf::from("m.mp3"), de: -3.0, volume: 0.35, entrar: 0.5, sair_em: Some(7.0), sair: 2.0, repetir: true };
        let a = args_do_som(Path::new("v.mudo.mp4"), &Som { falas: vec![musica], segundos: 6.0 }, Path::new("v.mp4")).join(" ");
        assert!(a.contains("-stream_loop -1 -i m.mp3"));
        assert!(a.contains("volume=0.350,afade=t=in:st=0:d=0.500,afade=t=out:st=7.000:d=2.000,atrim=start=3.000"));
    }

    #[test]
    fn legenda_no_tempo_da_fala() {
        let p: crate::cena::Plano = serde_json::from_value(serde_json::json!({
            "id": "001", "segundos": 6.0, "fala": "Oi. Tudo bem?",
            "falas": [{"peca": "p1", "audio": "x.wav", "de": 1.0, "qps": 30.0, "curva": vec![0.5; 60]}]
        }))
        .unwrap();
        let ass = legenda_do_plano(&p, 30.0, false).unwrap();
        assert!(legenda_do_plano(&p, 30.0, true).unwrap().contains("PlayResX: 1920\nPlayResY: 1080"));
        assert!(ass.contains("Dialogue: 0,0:00:01.00,0:00:03.25,Fala,,0,0,0,,Oi. Tudo bem?"), "{ass}");
        let sem: crate::cena::Plano = serde_json::from_value(serde_json::json!({"id": "002", "segundos": 2.0})).unwrap();
        assert!(legenda_do_plano(&sem, 30.0, false).is_none());
        let longos = pedacos_da_legenda("Uma frase bem comprida que não cabe numa linha só da tela do celular. E outra frase depois dela, também comprida.", 64);
        assert!(longos.len() >= 2 && longos.iter().all(|x| x.chars().count() <= 64));
    }

    #[test]
    fn tempo_em_texto() {
        assert_eq!(duracao_em_texto(42.0), "42 s");
        assert_eq!(duracao_em_texto(125.0), "2 min 05 s");
    }
}
