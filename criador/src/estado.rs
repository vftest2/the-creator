//! Estado compartilhado: o documento aberto (com desfazer/refazer), a seleção, o modo de trabalho e o registro.

use std::path::PathBuf;
use std::time::Instant;

use bevy::prelude::*;

use crate::cena::Cena;

const MAX_DESFAZER: usize = 200;

#[derive(Resource)]
pub struct Doc {
    pub cena: Cena,
    pub caminho: PathBuf,
    /// Sobe a cada mudança; a janela 3D se atualiza quando muda.
    pub revisao: u64,
    pub revisao_salva: u64,
    desfazer: Vec<Cena>,
    refazer: Vec<Cena>,
}

impl Doc {
    pub fn novo(cena: Cena, caminho: PathBuf) -> Doc {
        Doc { cena, caminho, revisao: 1, revisao_salva: 1, desfazer: vec![], refazer: vec![] }
    }

    /// Guarda o estado atual para poder desfazer, e então muda.
    pub fn editar(&mut self, f: impl FnOnce(&mut Cena)) {
        self.marcar_desfazer();
        f(&mut self.cena);
        self.revisao += 1;
    }

    /// Muda sem criar um passo de desfazer (ex.: durante um arraste, ou ao assentar depois de carregar).
    pub fn mexer(&mut self, f: impl FnOnce(&mut Cena)) {
        f(&mut self.cena);
        self.revisao += 1;
    }

    pub fn marcar_desfazer(&mut self) {
        if self.desfazer.last() != Some(&self.cena) {
            self.desfazer.push(self.cena.clone());
            if self.desfazer.len() > MAX_DESFAZER {
                self.desfazer.remove(0);
            }
        }
        self.refazer.clear();
    }

    pub fn desfazer(&mut self) -> bool {
        match self.desfazer.pop() {
            Some(anterior) => {
                let atual = std::mem::replace(&mut self.cena, anterior);
                self.refazer.push(atual);
                self.revisao += 1;
                true
            }
            None => false,
        }
    }

    pub fn refazer(&mut self) -> bool {
        match self.refazer.pop() {
            Some(proximo) => {
                let atual = std::mem::replace(&mut self.cena, proximo);
                self.desfazer.push(atual);
                self.revisao += 1;
                true
            }
            None => false,
        }
    }

    pub fn pode_desfazer(&self) -> bool {
        !self.desfazer.is_empty()
    }
    pub fn pode_refazer(&self) -> bool {
        !self.refazer.is_empty()
    }

    pub fn modificado(&self) -> bool {
        self.revisao != self.revisao_salva
    }

    pub fn salvar(&mut self) -> Result<(), String> {
        self.cena.salvar(&self.caminho)?;
        self.revisao_salva = self.revisao;
        Ok(())
    }

    /// Troca o documento inteiro (abrir/novo). Limpa o histórico.
    pub fn trocar(&mut self, cena: Cena, caminho: PathBuf) {
        // a revisão nunca repete: abrir duas cenas seguidas sem mexer na primeira dava o mesmo número,
        // e a janela 3D continuava mostrando a cena anterior
        let anterior = self.revisao;
        *self = Doc::novo(cena, caminho);
        self.revisao = anterior.wrapping_add(1_000_000);
        self.revisao_salva = self.revisao;
    }
}

/// Peças selecionadas: a principal (a última clicada, a do painel) e as outras junto com ela.
#[derive(Resource, Default)]
pub struct Selecao {
    pub id: Option<String>,
    pub outros: Vec<String>,
}

impl Selecao {
    /// Seleciona só esta (ou nenhuma).
    pub fn so(&mut self, id: Option<String>) {
        self.id = id;
        self.outros.clear();
    }
    /// Todas as selecionadas (a principal primeiro).
    pub fn todos(&self) -> Vec<String> {
        self.id.iter().cloned().chain(self.outros.iter().cloned()).collect()
    }
    pub fn contem(&self, id: &str) -> bool {
        self.id.as_deref() == Some(id) || self.outros.iter().any(|x| x == id)
    }
    pub fn definir(&mut self, mut ids: Vec<String>) {
        ids.dedup();
        self.id = if ids.is_empty() { None } else { Some(ids.remove(0)) };
        self.outros = ids;
    }
    pub fn quantas(&self) -> usize {
        self.id.iter().count() + self.outros.len()
    }
}

/// Retângulo azul da seleção por arraste (cantos na tela), para a interface desenhar.
#[derive(Resource, Default)]
pub struct CaixaSelecao(pub Option<(Vec2, Vec2)>);

/// Peças copiadas com Ctrl+C, e a largura delas juntas (a colagem cai logo ao lado).
#[derive(Resource, Default)]
pub struct AreaTransferencia(pub Vec<crate::cena::Peca>, pub f32);

/// Pincel de formato: altura, giro e tamanho de uma peça para aplicar em outras.
#[derive(Resource)]
pub struct Formato {
    pub copiado: Option<FormatoCopiado>,
    pub altura: bool,
    pub giro: bool,
    pub escala: bool,
}

#[derive(Clone, Debug)]
pub struct FormatoCopiado {
    pub de: String,
    pub z: f32,
    pub giro: [f32; 3],
    pub escala: f32,
    pub esticar: [f32; 3],
}

impl Default for Formato {
    fn default() -> Self {
        Formato { copiado: None, altura: true, giro: true, escala: true }
    }
}

impl Formato {
    pub fn copiar(&mut self, p: &crate::cena::Peca) {
        self.copiado = Some(FormatoCopiado { de: p.nome.clone(), z: p.pos[2], giro: p.giro, escala: p.escala, esticar: p.esticar });
    }
    /// Aplica o formato copiado: a peça fica onde está (X e Y), só muda o que estiver marcado.
    pub fn aplicar(&self, p: &mut crate::cena::Peca) -> bool {
        let Some(f) = &self.copiado else { return false };
        if self.altura {
            p.pos[2] = f.z;
        }
        if self.giro {
            p.giro = f.giro;
        }
        if self.escala {
            p.escala = f.escala;
            p.esticar = f.esticar;
        }
        true
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Modo {
    Normal,
    /// Escolheu algo no catálogo; o "fantasma" segue o mouse até o clique.
    Colocar { item_id: String, arquivo: String, giro: f32 },
    /// Arrastando uma peça já posta (e as outras selecionadas junto, na mesma arrumação).
    Arrastar { id: String, comecou: bool, inicio_cursor: Vec2, origens: Vec<(String, [f32; 3])> },
    /// Caixa azul de seleção (arrastando no vazio). Com Ctrl soma à seleção.
    Caixa { inicio: Vec2, somar: bool },
    /// Pincel de formato ligado: o próximo clique numa peça recebe o formato copiado.
    Pincel,
    /// Escolhendo de onde sai a luz: o clique num ponto de uma peça prende a luz ali.
    PontoDeLuz,
    /// Desenhando a trilha de uma ação: cada clique no chão é um ponto.
    Trilha { plano: String, acao: usize },
    /// Desenhando uma área do chão (`areas.rs`): cada clique é um ponto do contorno. `refazer`: a área que ganha contorno novo.
    AreaDoChao { jeito: usize, refazer: Option<String>, pontos: Vec<[f32; 2]> },
    /// Arrastando a mão ou o pé de um personagem (cinemática inversa).
    ArrastarAlca { id: String, membro: String, plano: Vec3 },
    /// Girando uma articulação no criador de poses (arrastar a bolinha verde).
    GirarOsso { id: String, osso: String, anterior: Vec2 },
    /// Puxando a alça da ponta de uma peça: repartir (cópias lado a lado) ou inteiro (estica o modelo).
    Esticar { id: String, lado: f32, inicio: Box<crate::cena::Peca>, copias: Vec<String>, grupo: Option<String>, ultimo: f32 },
    /// Esculpindo o terreno com o pincel (`esculpir.rs`): apertar e arrastar muda o chão.
    Esculpir,
}

#[derive(Resource)]
pub struct EstadoModo(pub Modo);

impl Default for EstadoModo {
    fn default() -> Self {
        EstadoModo(Modo::Normal)
    }
}

/// Registro curto do que aconteceu (inclusive o que a IA fez), mostrado na barra de baixo.
#[derive(Resource, Default)]
pub struct Registro {
    pub linhas: Vec<(Instant, String)>,
}

impl Registro {
    pub fn add(&mut self, texto: impl Into<String>) {
        let t = texto.into();
        info!("{t}");
        self.linhas.push((Instant::now(), t));
        if self.linhas.len() > 300 {
            self.linhas.remove(0);
        }
    }
    pub fn ultima(&self) -> Option<&str> {
        self.linhas.last().map(|(_, t)| t.as_str())
    }
}

/// Câmera que gira em volta de um ponto, como no The Sims.
#[derive(Resource)]
pub struct Orbita {
    /// Ponto olhado (espaço do Bevy).
    pub foco: Vec3,
    /// Graus. 0 = olhando de frente (do -Y do Blender para o +Y), como o 1 do teclado numérico no Blender.
    pub angulo: f32,
    /// Graus acima do horizonte.
    pub altura: f32,
    pub distancia: f32,
}

impl Default for Orbita {
    fn default() -> Self {
        Orbita { foco: Vec3::ZERO, angulo: 35.0, altura: 35.0, distancia: 18.0 }
    }
}

impl Orbita {
    pub fn transform(&self) -> Transform {
        let a = self.angulo.to_radians();
        let h = self.altura.clamp(-5.0, 89.0).to_radians();
        let dir = Vec3::new(h.cos() * a.sin(), h.sin(), h.cos() * a.cos());
        Transform::from_translation(self.foco + dir * self.distancia).looking_at(self.foco, Vec3::Y)
    }
}
