//! O "esqueleto" do projeto: o arquivo `.cena` (JSON) que você, a IA e o Blender leem e escrevem.
//!
//! Coordenadas são guardadas como no Blender: metros, Z para cima, giro em graus.
//! A janela 3D (Bevy) usa Y para cima; as funções `blender_para_bevy` e `bevy_para_blender` fazem a troca.
//! É a mesma troca que o importador glTF do Blender faz, então uma peça posta aqui cai no mesmo lugar lá.

use bevy::math::{EulerRot, Mat3, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use serde_json::{Map, Value};

pub const FORMATO: &str = "criador-cena";
pub const VERSAO: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Cena {
    #[serde(default = "formato_padrao")]
    pub formato: String,
    #[serde(default = "versao_padrao")]
    pub versao: u32,
    #[serde(default)]
    pub nome: String,
    #[serde(default = "unidades_padrao")]
    pub unidades: String,
    #[serde(default = "eixos_padrao")]
    pub eixos: String,
    #[serde(default)]
    pub notas: String,
    #[serde(default)]
    pub mundo: Mundo,
    /// Fichas de personagem ("Criar um Sim"): corpo, cores, roupa, proporções, acessórios.
    #[serde(default)]
    pub elenco: Vec<Ficha>,
    /// Planos com a ficha "o que fazer nesta cena", a câmera e o que cada personagem faz.
    #[serde(default)]
    pub planos: Vec<Plano>,
    /// Quadros por segundo do filme.
    #[serde(default = "fps_padrao")]
    pub fps: f32,
    /// O que se sabe do Blender: arquivo, cenas, coleções, ações, ossos, render (fase 2).
    #[serde(default)]
    pub blender: Map<String, Value>,
    /// Qualquer outro campo que alguém (ou a IA) acrescentar é preservado ao salvar.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn fps_padrao() -> f32 {
    30.0
}

fn formato_padrao() -> String {
    FORMATO.into()
}
fn versao_padrao() -> u32 {
    VERSAO
}
fn unidades_padrao() -> String {
    "metro".into()
}
fn eixos_padrao() -> String {
    "Blender: X direita, Y fundo, Z para cima; giro em graus".into()
}

impl Default for Cena {
    fn default() -> Self {
        Cena {
            formato: formato_padrao(),
            versao: versao_padrao(),
            nome: "Sem nome".into(),
            unidades: unidades_padrao(),
            eixos: eixos_padrao(),
            notas: String::new(),
            mundo: Mundo::default(),
            elenco: vec![],
            planos: vec![],
            fps: fps_padrao(),
            blender: Map::new(),
            extra: Map::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Mundo {
    #[serde(default)]
    pub pecas: Vec<Peca>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Uma peça posta no mundo (prédio, banco, carro...).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Peca {
    pub id: String,
    pub nome: String,
    /// Id do catálogo (ex.: "a-frame-cabin-6cb550") ou "arquivo" para um modelo avulso.
    pub modelo: String,
    /// Caminho do arquivo 3D no disco.
    pub arquivo: String,
    /// Posição da origem do modelo, em metros, eixos do Blender.
    pub pos: [f32; 3],
    /// Giro em graus (X, Y, Z do Blender, ordem XYZ). Quase sempre só o Z muda.
    #[serde(default)]
    pub giro: [f32; 3],
    #[serde(default = "um")]
    pub escala: f32,
    /// Esticada em cada eixo da própria peça (X, Y, Z do Blender), por cima da escala: [2, 1, 1] = o dobro do comprimento.
    #[serde(default = "um3", skip_serializing_if = "eh_um3")]
    pub esticar: [f32; 3],
    /// Grupo (como no Figma): clicar numa peça do grupo seleciona todas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grupo: Option<String>,
    /// Coleção do Blender onde a peça vai cair.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colecao: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notas: String,
    /// Personagem: a ficha do elenco que esta peça usa (corpo, cores, roupa, acessórios).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ficha: Option<String>,
    /// Pose do esqueleto (para qualquer peça com os 31 ossos, inclusive as que vieram do Blender).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pose: Option<Pose>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn um() -> f32 {
    1.0
}
pub fn um3() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}
fn eh_um3(v: &[f32; 3]) -> bool {
    v.iter().all(|x| (x - 1.0).abs() < 1e-6)
}

impl Peca {
    /// A esticada nos eixos locais do Bevy (X do Blender = X, Y do Blender = Z, Z do Blender = Y).
    pub fn esticar_bevy(&self) -> Vec3 {
        Vec3::new(self.esticar[0], self.esticar[2], self.esticar[1]).max(Vec3::splat(0.0001))
    }
}

/// Pose = uma pose da biblioteca (`nome`) + ajustes osso a osso por cima.
/// Graus nos eixos do osso no repouso: X = lado esquerdo do personagem, Y = para cima, Z = para a frente.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Pose {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nome: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ossos: BTreeMap<String, [f32; 3]>,
    /// Deslocamento do osso em metros (ex.: quadril para baixo ao sentar).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub loc: BTreeMap<String, [f32; 3]>,
    /// Expressão do rosto (código ou nome do kit de rosto: "M4", "Pavor", "J6"...). Precisa do personagem preparado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expressao: Option<String>,
    /// 0,25 sutil · 0,5 moderada · 0,75 forte · 1 exagerada (padrão 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intensidade: Option<f32>,
}

/// Ficha de personagem, como no "Criar um Sim".
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Ficha {
    pub id: String,
    pub nome: String,
    /// Id do corpo no catálogo (personagem Polyfork) e o arquivo dele.
    pub corpo: String,
    pub arquivo: String,
    /// Troca de cores: cor de origem → cor nova (hex sRGB, como o `recolorir` do Blender).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cores: BTreeMap<String, String>,
    /// Partes de roupa escondidas (ex.: "attach-coat", "attach-hair").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ocultar: Vec<String>,
    /// 1 = tamanho original do corpo.
    #[serde(default = "um")]
    pub altura: f32,
    /// Tamanho da cabeça (1 = original).
    #[serde(default = "um")]
    pub cabeca: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub acessorios: Vec<Acessorio>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notas: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Algo preso a um osso: boné na cabeça, relógio no pulso, lanterna na mão.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Acessorio {
    pub nome: String,
    pub modelo: String,
    pub arquivo: String,
    pub osso: String,
    /// Posição em metros a partir do osso (eixos do osso: X esquerda do personagem, Y cima, Z frente).
    #[serde(default)]
    pub pos: [f32; 3],
    #[serde(default)]
    pub giro: [f32; 3],
    #[serde(default = "um")]
    pub escala: f32,
}

impl Cena {
    pub fn ficha(&self, id: &str) -> Option<&Ficha> {
        self.elenco.iter().find(|f| f.id == id)
    }
    pub fn ficha_mut(&mut self, id: &str) -> Option<&mut Ficha> {
        self.elenco.iter_mut().find(|f| f.id == id)
    }
    /// Escala final de uma peça (a altura da ficha multiplica a escala da peça).
    pub fn escala_final(&self, p: &Peca) -> f32 {
        let altura = p.ficha.as_deref().and_then(|f| self.ficha(f)).map(|f| f.altura).unwrap_or(1.0);
        (p.escala * altura).max(0.0001)
    }
    /// Escala nos três eixos locais do Bevy (escala × altura da ficha × esticada).
    pub fn escala_vec(&self, p: &Peca) -> Vec3 {
        Vec3::splat(self.escala_final(p)) * p.esticar_bevy()
    }
    /// Ids das peças do mesmo grupo (ou só a própria, sem grupo).
    pub fn membros(&self, id: &str) -> Vec<String> {
        match self.peca(id).and_then(|p| p.grupo.clone()) {
            Some(g) => self.mundo.pecas.iter().filter(|p| p.grupo.as_deref() == Some(g.as_str())).map(|p| p.id.clone()).collect(),
            None => vec![id.to_string()],
        }
    }
    /// Um nome de grupo que ninguém usa ainda ("g1", "g2"...).
    pub fn novo_grupo(&self) -> String {
        let mut n = 1;
        loop {
            let g = format!("g{n}");
            if !self.mundo.pecas.iter().any(|p| p.grupo.as_deref() == Some(g.as_str())) {
                return g;
            }
            n += 1;
        }
    }
}

impl Cena {
    pub fn ler(caminho: &std::path::Path) -> Result<Cena, String> {
        let texto = std::fs::read_to_string(caminho).map_err(|e| format!("não consegui ler {}: {e}", caminho.display()))?;
        let invalida = |e: serde_json::Error| format!("o arquivo {} não é uma cena válida: {e}", caminho.display());
        // caminhos `{pasta}/...` viram as pastas deste computador (ver portatil.rs)
        let mut v: serde_json::Value = serde_json::from_str(&texto).map_err(invalida)?;
        crate::portatil::do_arquivo(&mut v, caminho.parent());
        let cena: Cena = serde_json::from_value(v).map_err(invalida)?;
        Ok(cena)
    }

    pub fn salvar(&self, caminho: &std::path::Path) -> Result<(), String> {
        if let Some(pasta) = caminho.parent() {
            std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
        }
        // sem o caminho do disco de quem salvou: abre em outro computador (ver portatil.rs)
        let mut v = serde_json::to_value(self).map_err(|e| e.to_string())?;
        crate::portatil::para_arquivo(&mut v, caminho.parent());
        let texto = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
        // Grava num temporário e troca, para nunca deixar um arquivo pela metade.
        let tmp = caminho.with_extension("cena.tmp");
        std::fs::write(&tmp, texto).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, caminho).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn peca(&self, id: &str) -> Option<&Peca> {
        self.mundo.pecas.iter().find(|p| p.id == id)
    }

    pub fn peca_mut(&mut self, id: &str) -> Option<&mut Peca> {
        self.mundo.pecas.iter_mut().find(|p| p.id == id)
    }

    /// Próximo id livre: p1, p2, p3...
    pub fn novo_id(&self) -> String {
        let maior = self
            .mundo
            .pecas
            .iter()
            .filter_map(|p| p.id.strip_prefix('p').and_then(|n| n.parse::<u32>().ok()))
            .max()
            .unwrap_or(0);
        format!("p{}", maior + 1)
    }
}

// ------------------------------------------------------------------ troca de eixos

/// Blender (x, y, z) com Z para cima → Bevy (x, z, -y) com Y para cima.
pub fn blender_para_bevy(p: [f32; 3]) -> Vec3 {
    Vec3::new(p[0], p[2], -p[1])
}

pub fn bevy_para_blender(v: Vec3) -> [f32; 3] {
    [v.x, -v.z, v.y]
}

const C: Mat3 = Mat3::from_cols_array(&[
    // colunas: imagem de X, Y, Z do Blender no espaço do Bevy
    1.0, 0.0, 0.0, //
    0.0, 0.0, -1.0, //
    0.0, 1.0, 0.0,
]);

/// Giro em graus (Euler XYZ do Blender) → rotação no Bevy.
pub fn giro_para_bevy(g: [f32; 3]) -> Quat {
    let rb = Mat3::from_euler(
        EulerRot::ZYX,
        g[2].to_radians(),
        g[1].to_radians(),
        g[0].to_radians(),
    );
    Quat::from_mat3(&(C * rb * C.transpose())).normalize()
}

pub fn arredonda(v: f32) -> f32 {
    // "+ 0.0" troca o -0.0 por 0.0
    (v * 1000.0).round() / 1000.0 + 0.0
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn eixos_ida_e_volta() {
        let p = [1.5, -2.0, 3.25];
        assert_eq!(bevy_para_blender(blender_para_bevy(p)), p);
    }

    #[test]
    fn giro_z_vira_giro_y_no_bevy() {
        let q = giro_para_bevy([0.0, 0.0, 90.0]);
        // No Blender, girar 90° em Z leva o X (direita) para o Y (fundo).
        let x_girado = q * Vec3::X;
        let esperado = blender_para_bevy([0.0, 1.0, 0.0]);
        assert!((x_girado - esperado).length() < 1e-5, "{x_girado:?} != {esperado:?}");
    }

    #[test]
    fn campos_desconhecidos_sobrevivem() {
        let texto = r#"{"nome":"t","mundo":{"pecas":[{"id":"p1","nome":"a","modelo":"m","arquivo":"f","pos":[0,0,0],"cor":"azul"}]},"luz":"tarde"}"#;
        let c: Cena = serde_json::from_str(texto).unwrap();
        let volta = serde_json::to_string(&c).unwrap();
        assert!(volta.contains("\"cor\":\"azul\""));
        assert!(volta.contains("\"luz\":\"tarde\""));
    }

    #[test]
    fn novo_id_sequencial() {
        let mut c = Cena::default();
        assert_eq!(c.novo_id(), "p1");
        c.mundo.pecas.push(Peca {
            id: "p7".into(),
            nome: "x".into(),
            modelo: "m".into(),
            arquivo: "f".into(),
            pos: [0.0; 3],
            giro: [0.0; 3],
            escala: 1.0,
            esticar: crate::cena::um3(),
            grupo: None,
            colecao: None,
            notas: String::new(),
            ficha: None,
            pose: None,
            extra: Map::new(),
        });
        assert_eq!(c.novo_id(), "p8");
    }
}


// ------------------------------------------------------------------ planos (direção)

/// Um plano do roteiro: a ficha "o que fazer nesta cena", a câmera e o que cada personagem faz.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Plano {
    pub id: String,
    #[serde(default)]
    pub titulo: String,
    pub segundos: f32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub locacao: String,
    /// O que acontece no plano.
    #[serde(default)]
    pub o_que_acontece: String,
    /// Fala ou narração que cai neste plano.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fala: String,
    /// Ids das peças (personagens) que aparecem.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quem: Vec<String>,
    #[serde(default)]
    pub camera: CameraPlano,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub acoes: Vec<Acao>,
    /// Céu, branco na tela, fumaça, multidão correndo.
    #[serde(default, skip_serializing_if = "Efeitos::vazio")]
    pub efeitos: Efeitos,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub falta_fazer: Vec<Tarefa>,
    /// Pedido escrito pela pessoa para a IA.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub pedido_ia: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notas: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Efeitos do plano. Os tempos são segundos do plano; entre duas chaves o valor muda em linha reta.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Efeitos {
    /// Céu ficando branco: [[t, 0 a 1]] (0 = céu de sempre, 1 = branco ofuscante).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ceu: Vec<[f32; 2]>,
    /// Exposição em "stops", como no Blender: [[t, 0 a 8]]. Subir até 7 = o branco engole a tela.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exposicao: Vec<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fumaca: Vec<Fumaca>,
    /// A multidão (quem veio andando do Blender) larga o que fazia e corre para um lado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multidao: Option<Multidao>,
    /// Borrão de movimento (0 a 1): o que passa rápido pela câmera borra, como num filme. Com a câmera seguindo o
    /// carro, o fundo borra e dá a sensação de velocidade.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub borrao: Option<f32>,
}

impl Efeitos {
    pub fn vazio(&self) -> bool {
        self.ceu.is_empty() && self.exposicao.is_empty() && self.fumaca.is_empty() && self.multidao.is_none() && self.borrao.is_none()
    }
}

/// Bolinhas cinza facetadas subindo e crescendo (fumaça low poly, como a `fumaca()` do EP001).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Fumaca {
    /// De onde sai [x, y, z], em metros.
    pub origem: [f32; 3],
    /// Primeira bolinha sai em (segundos do plano).
    #[serde(default)]
    pub de: f32,
    /// Última bolinha sai em.
    pub ate: f32,
    #[serde(default = "fumaca_n")]
    pub bolinhas: u32,
    /// Quanto cada bolinha sobe (m).
    #[serde(default = "fumaca_altura")]
    pub altura: f32,
    #[serde(default = "fumaca_cor")]
    pub cor: String,
}
fn fumaca_n() -> u32 {
    14
}
fn fumaca_altura() -> f32 {
    3.0
}
fn fumaca_cor() -> String {
    "#8a8a8a".into()
}

/// Cada bolinha: sobe e cresce em 70 quadros (a 30 qps), depois some em 10.
pub const FUMACA_SOBE: f32 = 70.0 / 30.0;
pub const FUMACA_SOME: f32 = 10.0 / 30.0;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Multidao {
    /// Para onde correm (giro em graus, como o das peças: 90 = leste, +X).
    #[serde(default = "multidao_giro")]
    pub giro: f32,
    /// Cada um anda entre estes metros em `segundos` (sorteado, sempre igual para a mesma pessoa).
    #[serde(default = "multidao_distancia")]
    pub distancia: [f32; 2],
    /// Desvio para o lado (m).
    #[serde(default = "multidao_espalhar")]
    pub espalhar: f32,
    #[serde(default = "multidao_segundos")]
    pub segundos: f32,
    #[serde(default = "multidao_animacao")]
    pub animacao: String,
}
fn multidao_giro() -> f32 {
    90.0
}
fn multidao_distancia() -> [f32; 2] {
    [10.0, 16.0]
}
fn multidao_espalhar() -> f32 {
    1.0
}
fn multidao_segundos() -> f32 {
    6.0
}
fn multidao_animacao() -> String {
    "Run".into()
}

/// Valor de chaves [[t, v]] no segundo t (linha reta entre chaves; fora delas, a chave mais perto). None sem chaves.
pub fn valor_nas_chaves(chaves: &[[f32; 2]], t: f32) -> Option<f32> {
    let mut ord: Vec<[f32; 2]> = chaves.to_vec();
    ord.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap_or(std::cmp::Ordering::Equal));
    let (pri, ult) = (ord.first()?, ord.last()?);
    if t <= pri[0] {
        return Some(pri[1]);
    }
    if t >= ult[0] {
        return Some(ult[1]);
    }
    let w = ord.windows(2).find(|w| t >= w[0][0] && t <= w[1][0])?;
    let k = (t - w[0][0]) / (w[1][0] - w[0][0]).max(1e-5);
    Some(w[0][1] + (w[1][1] - w[0][1]) * k)
}

/// Número "sorteado" de 0 a 1, sempre igual para a mesma chave (o Blender usa a mesma conta: FNV-1a).
pub fn sorte(chave: &str) -> f32 {
    let mut h: u32 = 2166136261;
    for b in chave.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(16777619);
    }
    h as f32 / 4294967296.0
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Tarefa {
    pub texto: String,
    #[serde(default)]
    pub feito: bool,
    /// Segundo do plano em que a nota foi escrita (modo Assistir).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t: Option<f32>,
    /// O que a IA respondeu ou fez sobre a nota.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub resposta: String,
}

/// Câmera do plano: posições no tempo, com entrada e saída suaves entre elas.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CameraPlano {
    /// Lente em mm (sensor de 36 mm na altura do quadro 9:16, como o Blender em "Auto").
    #[serde(default = "lente_padrao")]
    pub lente: f32,
    #[serde(default)]
    pub chaves: Vec<ChaveCamera>,
    /// Câmera na mão: 0 = parada, 1 = bem tremida.
    #[serde(default, skip_serializing_if = "eh_zero")]
    pub tremor: f32,
    /// Foco (profundidade de campo): [[t, metros até o que está nítido]]. Vazio = tudo nítido.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub foco: Vec<[f32; 2]>,
    /// Abertura f/ (menor = fundo mais borrado). Só vale com foco.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub abertura: Option<f32>,
    /// Câmera presa numa peça (o carro): as posições gravadas passam a ser em volta dela, e ela vai junto quando a peça
    /// anda. O mundo passa em volta, como numa filmagem de carro.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seguir: Option<String>,
    /// Seguindo: a câmera também vira quando a peça faz curva (presa no capô). Sem isto, só vai junto, sem virar.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub girar_junto: bool,
}

fn lente_padrao() -> f32 {
    35.0
}
fn eh_zero(v: &f32) -> bool {
    *v == 0.0
}

impl Default for CameraPlano {
    fn default() -> Self {
        CameraPlano { lente: lente_padrao(), chaves: vec![], tremor: 0.0, foco: vec![], abertura: None, seguir: None, girar_junto: false }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ChaveCamera {
    /// Segundos desde o começo do plano.
    pub t: f32,
    pub pos: [f32; 3],
    pub alvo: [f32; 3],
}

/// O que um personagem faz no plano: andar por uma trilha, tocar uma animação, mudar de pose.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Acao {
    pub peca: String,
    /// Começa em (segundos do plano).
    #[serde(default)]
    pub de: f32,
    /// Termina em (padrão: fim do plano).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ate: Option<f32>,
    /// Pontos [x, y] no chão, em metros. Vazio = fica no lugar.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trilha: Vec<[f32; 2]>,
    /// Altura (z) em cada ponto da trilha (ex.: descer a escada do metrô). Vazio = no chão de sempre.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alturas: Vec<f32>,
    /// Veículo: faz a trilha de ré (a traseira vai na frente e a luz branca acende).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub re: bool,
    /// Altura do terreno a cada metro da trilha, medida pelo Criador (o Blender usa os mesmos números).
    /// Vale quando não há `alturas`. `z` vazio = não segue o terreno (não há terreno, ou a pessoa está em cima de outra coisa).
    #[serde(default, skip_serializing_if = "ChaoDaTrilha::vazio")]
    pub chao: ChaoDaTrilha,
    /// "Walk", "Run" ou "Idle". Com trilha e sem animação, anda (Walk).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animacao: Option<String>,
    /// Pose por cima (ex.: mão dada enquanto anda). Só os ossos citados mudam durante a animação.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pose: Option<Pose>,
}

/// Perfil do chão embaixo de uma trilha (um valor por metro). `chave` diz de que trilha e terreno ele foi medido.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ChaoDaTrilha {
    #[serde(default)]
    pub chave: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub z: Vec<f32>,
    /// Só veículos: altura do chão debaixo das rodas da esquerda e da direita, a cada meio metro da curva que o carro
    /// faz (`direcao::PASSO_RODAS`), começando 3 m antes dela.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub esq: Vec<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dir: Vec<f32>,
    /// Do meio do carro até o eixo das rodas, e do meio até a roda de um lado (metros).
    #[serde(default, skip_serializing_if = "zero")]
    pub meio_eixo: f32,
    #[serde(default, skip_serializing_if = "zero")]
    pub meia_bitola: f32,
}

fn zero(v: &f32) -> bool {
    *v == 0.0
}

impl ChaoDaTrilha {
    pub fn vazio(&self) -> bool {
        self.chave.is_empty() && self.z.is_empty()
    }
}

impl Peca {
    /// Firmeza do chão que esta peça faz, de 0 a 100 %. 100 = nada afunda (padrão);
    /// menos = carro e pessoas que andam por cima afundam um pouco (neve, lama, areia fofa).
    pub fn firmeza(&self) -> f32 {
        self.extra.get("firmeza").and_then(|v| v.as_f64()).map(|f| (f as f32).clamp(0.0, 100.0)).unwrap_or(100.0)
    }

    /// Terreno travado: o clique do mouse atravessa (não seleciona nem arrasta sem querer). Terreno nasce travado;
    /// `extra.travado = false` destrava.
    pub fn travado(&self) -> bool {
        crate::cenarios::eh_terreno(self) && self.extra.get("travado").and_then(|v| v.as_bool()).unwrap_or(true)
    }

    /// Escondida na janela pelo olho da lista "Na cena" (só no Criador).
    pub fn oculta(&self) -> bool {
        self.extra.get("oculta").and_then(|v| v.as_bool()).unwrap_or(false)
    }

    pub fn mudar_oculta(&mut self, sim: bool) {
        if sim {
            self.extra.insert("oculta".into(), Value::Bool(true));
        } else {
            self.extra.remove("oculta");
        }
    }

    pub fn mudar_firmeza(&mut self, f: f32) {
        let f = (f.clamp(0.0, 100.0) * 10.0).round() / 10.0;
        if f >= 100.0 {
            self.extra.remove("firmeza");
        } else {
            self.extra.insert("firmeza".into(), Value::from(f as f64));
        }
    }
}

impl Cena {
    pub fn plano(&self, id: &str) -> Option<&Plano> {
        self.planos.iter().find(|p| p.id == id)
    }
    pub fn plano_mut(&mut self, id: &str) -> Option<&mut Plano> {
        self.planos.iter_mut().find(|p| p.id == id)
    }
}

#[cfg(test)]
mod testes_efeitos {
    use super::{sorte, valor_nas_chaves};

    #[test]
    fn sorte_igual_ao_blender() {
        // valores calculados pela `sorte` do criador_ponte.py
        assert!((sorte("b3:d") - 0.120_268_17).abs() < 1e-6);
        assert!((sorte("004:0:5:s") - 0.150_451_89).abs() < 1e-6);
    }

    #[test]
    fn chaves_em_linha_reta() {
        let c = [[1.0, 0.0], [3.0, 1.0]];
        assert_eq!(valor_nas_chaves(&c, 0.0), Some(0.0));
        assert!((valor_nas_chaves(&c, 2.0).unwrap() - 0.5).abs() < 1e-6);
        assert_eq!(valor_nas_chaves(&c, 9.0), Some(1.0));
        assert_eq!(valor_nas_chaves(&[], 1.0), None);
    }
}
