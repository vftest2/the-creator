//! Miniaturas do catálogo: baixa a imagem de cada modelo do Polyfork só quando ela aparece na tela,
//! diminui para 160 px e guarda no disco (cache-miniaturas), para não baixar de novo.
//! Os modelos sem imagem (do Blender, os seus) ganham uma foto tirada pelo Blender (`blender/miniaturas.py`).
//! A fila é "o último pedido primeiro": o que está na tela agora passa na frente do que já rolou para fora.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Condvar, Mutex};

use bevy::prelude::*;
use bevy_egui::egui;

pub const LADO: u32 = 160;

#[derive(Clone)]
pub enum EstadoMini {
    Baixando,
    Pronta(PathBuf),
    Falhou,
}

#[derive(Resource)]
pub struct Miniaturas {
    pub pasta: PathBuf,
    pub estado: HashMap<String, EstadoMini>,
    pub texturas: HashMap<String, (Handle<Image>, egui::TextureId)>,
    pedidos: Arc<Fila>,
    locais: Arc<Fila>,
    prontas: Mutex<Receiver<(String, Result<PathBuf, String>)>>,
}

/// Fila em pilha: quem pediu por último sai primeiro.
#[derive(Default)]
pub struct Fila {
    itens: Mutex<Vec<(String, String)>>,
    tem: Condvar,
}

impl Fila {
    fn por(&self, id: String, url: String) {
        if let Ok(mut v) = self.itens.lock() {
            v.push((id, url));
            self.tem.notify_one();
        }
    }
    /// Espera ter algo e tira até `n` (os mais novos).
    fn tirar(&self, n: usize) -> Vec<(String, String)> {
        let Ok(mut v) = self.itens.lock() else { return vec![] };
        while v.is_empty() {
            v = match self.tem.wait(v) {
                Ok(v) => v,
                Err(_) => return vec![],
            };
        }
        let k = v.len().saturating_sub(n);
        let mut fora = v.split_off(k);
        fora.reverse();
        fora
    }
    pub fn tamanho(&self) -> usize {
        self.itens.lock().map(|v| v.len()).unwrap_or(0)
    }
}

impl Miniaturas {
    pub fn iniciar(pasta: &str, blender_exe: &str, script: PathBuf) -> Miniaturas {
        let pasta = PathBuf::from(pasta);
        let _ = std::fs::create_dir_all(&pasta);
        let (tx_ok, rx_ok) = channel();
        let pedidos = Arc::new(Fila::default());
        for _ in 0..8 {
            let fila = pedidos.clone();
            let tx_ok = tx_ok.clone();
            let pasta = pasta.clone();
            std::thread::spawn(move || loop {
                for (id, url) in fila.tirar(1) {
                    let _ = tx_ok.send((id.clone(), baixar(&pasta, &id, &url)));
                }
            });
        }
        // fotos pelo Blender: junta alguns pedidos e roda uma vez só (abrir o Blender leva uns segundos)
        let locais = Arc::new(Fila::default());
        {
            let fila = locais.clone();
            let pasta = pasta.clone();
            let exe = blender_exe.to_string();
            std::thread::spawn(move || {
                let mut n = 0;
                loop {
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    let lote = fila.tirar(24);
                    n += 1;
                    for (id, r) in fotografar(&pasta, &exe, &script, &lote, n) {
                        let _ = tx_ok.send((id, r));
                    }
                }
            });
        }
        Miniaturas { pasta, estado: HashMap::new(), texturas: HashMap::new(), pedidos, locais, prontas: Mutex::new(rx_ok) }
    }

    /// Quantas miniaturas ainda estão na fila (baixar + fotografar).
    pub fn na_fila(&self) -> usize {
        self.pedidos.tamanho() + self.locais.tamanho()
    }

    /// Pede a foto de um modelo sem imagem (o Blender tira). `glb` é o arquivo do modelo.
    pub fn pedir_local(&mut self, id: &str, glb: &str) {
        if self.estado.contains_key(id) {
            return;
        }
        let arq = self.arquivo(id);
        if arq.exists() {
            self.estado.insert(id.to_string(), EstadoMini::Pronta(arq));
            return;
        }
        let ext = Path::new(glb).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !(ext == "glb" || ext == "gltf") || !Path::new(glb).exists() {
            self.estado.insert(id.to_string(), EstadoMini::Falhou);
            return;
        }
        self.estado.insert(id.to_string(), EstadoMini::Baixando);
        self.locais.por(id.to_string(), glb.to_string());
    }

    /// Esquece as que falharam, para tentar de novo.
    pub fn tentar_de_novo(&mut self) {
        self.estado.retain(|_, e| !matches!(e, EstadoMini::Falhou));
    }

    pub fn arquivo(&self, id: &str) -> PathBuf {
        self.pasta.join(format!("{}.png", nome_seguro(id)))
    }

    /// Pede a miniatura (se ainda não tem). Só endereços do Polyfork.
    pub fn pedir(&mut self, id: &str, url: &str) {
        if self.estado.contains_key(id) {
            return;
        }
        let local = Path::new(url);
        if !url.starts_with("http") && local.exists() {
            // foto que o próprio Criador tirou (modelos feitos pela IA): usa direto
            self.estado.insert(id.to_string(), EstadoMini::Pronta(local.to_path_buf()));
            return;
        }
        let arq = self.arquivo(id);
        if arq.exists() {
            self.estado.insert(id.to_string(), EstadoMini::Pronta(arq));
            return;
        }
        if !url.starts_with("https://polyfork.dev/") {
            self.estado.insert(id.to_string(), EstadoMini::Falhou);
            return;
        }
        self.estado.insert(id.to_string(), EstadoMini::Baixando);
        self.pedidos.por(id.to_string(), url.to_string());
    }

    pub fn receber(&mut self) {
        let chegaram: Vec<_> = match self.prontas.lock() {
            Ok(rx) => rx.try_iter().collect(),
            Err(_) => return,
        };
        for (id, r) in chegaram {
            self.estado.insert(id, match r {
                Ok(p) => EstadoMini::Pronta(p),
                Err(_) => EstadoMini::Falhou,
            });
        }
    }
}

fn nome_seguro(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

fn baixar(pasta: &Path, id: &str, url: &str) -> Result<PathBuf, String> {
    let final_ = pasta.join(format!("{}.png", nome_seguro(id)));
    let tmp = pasta.join(format!("{}.baixando", nome_seguro(id)));
    let ok = Command::new("curl")
        .args(["-fsSL", "--max-time", "25", "-o"])
        .arg(&tmp)
        .arg(url)
        .status()
        .map_err(|e| e.to_string())?
        .success();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
        return Err("download falhou".into());
    }
    // o formato vem do conteúdo, não da extensão (o temporário termina em ".baixando")
    let img = image::ImageReader::open(&tmp)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| e.to_string())
        .and_then(|r| r.decode().map_err(|e| e.to_string()));
    let _ = std::fs::remove_file(&tmp);
    let img = img?;
    img.thumbnail(LADO, LADO).save(&final_).map_err(|e| e.to_string())?;
    Ok(final_)
}

/// Roda o Blender uma vez para um lote de modelos; devolve o resultado de cada um.
fn fotografar(pasta: &Path, exe: &str, script: &Path, lote: &[(String, String)], n: usize) -> Vec<(String, Result<PathBuf, String>)> {
    let lista: Vec<serde_json::Value> = lote
        .iter()
        .map(|(id, glb)| serde_json::json!({"glb": glb, "png": pasta.join(format!("{}.png", nome_seguro(id))).display().to_string()}))
        .collect();
    let arq_lista = pasta.join(format!("_lote-{}-{n}.json", std::process::id()));
    let rodou = std::fs::write(&arq_lista, serde_json::Value::Array(lista).to_string())
        .map_err(|e| e.to_string())
        .and_then(|_| {
            let mut cmd = Command::new(exe);
            cmd.arg("-b").arg("--factory-startup").arg("--python").arg(script).arg("--").arg(&arq_lista);
            cmd.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000); // sem janela preta
            }
            cmd.status().map_err(|e| e.to_string())
        });
    let _ = std::fs::remove_file(&arq_lista);
    lote.iter()
        .map(|(id, _)| {
            let png = pasta.join(format!("{}.png", nome_seguro(id)));
            let r = match &rodou {
                Err(e) => Err(e.clone()),
                Ok(_) if png.exists() => Ok(png),
                Ok(_) => Err("o Blender não tirou a foto".into()),
            };
            (id.clone(), r)
        })
        .collect()
}

pub fn receber_miniaturas(mut m: ResMut<Miniaturas>) {
    m.receber();
}
