//! Cenas portáteis: o `.cena` não guarda o caminho do disco de quem fez a cena.
//!
//! Ao salvar, cada caminho de arquivo (modelo, personagem, acessório, som, fala) que fica dentro de uma pasta conhecida
//! vira `{nome}/resto`, por exemplo `{meus-modelos}/terrenos/x.glb` ou `{projeto}/cache-blender/...`. Ao abrir, o nome
//! volta a ser a pasta DESTE computador (a do config.json). Assim a cena abre em outro computador, em outra letra de
//! disco ou com o projeto em outra pasta.
//!
//! Cenas antigas (com `D:\...`) continuam abrindo: se o arquivo não existe, procura a mesma pasta conhecida no caminho
//! (`...\meus-modelos\terrenos\x.glb`) e tenta a daqui. Dentro do programa tudo continua com o caminho completo: só o
//! arquivo `.cena` muda.
//!
//! O Blender lê o `.cena` direto: a ponte (criador_ponte.py) acha as mesmas pastas no config.json do projeto.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde_json::Value;
#[cfg(test)]
use serde_json::json;

/// As pastas conhecidas deste computador: (nome, pasta). Definidas uma vez ao abrir o programa.
static RAIZES: RwLock<Vec<(String, PathBuf)>> = RwLock::new(Vec::new());

/// Campos que guardam caminho de arquivo, em qualquer lugar da cena.
const CHAVES: [&str; 3] = ["arquivo", "corpo_original", "audio"];

/// Guarda as pastas conhecidas a partir do config (chamar ao abrir o programa).
pub fn definir(config: &crate::config::Config) {
    let mut v: Vec<(String, PathBuf)> = vec![("projeto".into(), crate::config::raiz())];
    for (i, p) in config.pastas_meus_modelos.iter().enumerate() {
        v.push((if i == 0 { "meus-modelos".into() } else { format!("meus-modelos-{}", i + 1) }, PathBuf::from(p)));
    }
    for (nome, p) in [
        ("polyfork", &config.pasta_polyfork),
        ("kits", &config.pasta_kits),
        ("personagens", &config.pasta_personagens_prontos),
        ("cache-blender", &config.pasta_cache_blender),
        ("cache-conversoes", &config.pasta_cache_conversoes),
        ("cenarios", &config.pasta_cenarios),
        ("cenas", &config.pasta_cenas),
        ("render", &config.pasta_render),
    ] {
        v.push((nome.into(), PathBuf::from(p)));
    }
    definir_raizes(v);
}

/// Troca a lista de pastas conhecidas (os testes usam direto).
pub fn definir_raizes(v: Vec<(String, PathBuf)>) {
    let v = v.into_iter().filter(|(_, p)| !p.as_os_str().is_empty()).collect();
    if let Ok(mut r) = RAIZES.write() {
        *r = v;
    }
}

fn raizes(pasta_cena: Option<&Path>) -> Vec<(String, PathBuf)> {
    let mut v = RAIZES.read().map(|r| r.clone()).unwrap_or_default();
    if let Some(p) = pasta_cena.filter(|p| !p.as_os_str().is_empty()) {
        v.push(("cena".into(), p.to_path_buf()));
    }
    v
}

/// Caminho para comparar: barras para a frente, sem barra no fim, letras minúsculas (no Windows o disco não liga).
fn normal(p: &str) -> String {
    p.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

fn absoluto(s: &str) -> bool {
    let b = s.as_bytes();
    (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')) || s.starts_with('/') || s.starts_with("\\\\")
}

/// `D:\Dev\...\meus-modelos\terrenos\x.glb` → `{meus-modelos}/terrenos/x.glb` (a pasta conhecida mais funda ganha).
pub fn encurtar_caminho(s: &str, raizes: &[(String, PathBuf)]) -> Option<String> {
    if !absoluto(s) {
        return None;
    }
    let n = normal(s);
    let mut melhor: Option<(usize, &str)> = None;
    for (nome, p) in raizes {
        let r = normal(&p.to_string_lossy());
        if r.is_empty() || !n.starts_with(&r) || n.as_bytes().get(r.len()) != Some(&b'/') {
            continue;
        }
        if melhor.is_none_or(|m| r.len() > m.0) {
            melhor = Some((r.len(), nome));
        }
    }
    let (tam, nome) = melhor?;
    // o resto com as letras originais (só as barras mudam)
    let resto = s.replace('\\', "/")[tam + 1..].to_string();
    Some(format!("{{{nome}}}/{resto}"))
}

/// `{meus-modelos}/terrenos/x.glb` → a pasta daqui + o resto. Nome desconhecido: None (fica como está).
pub fn expandir_caminho(s: &str, raizes: &[(String, PathBuf)]) -> Option<String> {
    let resto = s.strip_prefix('{')?;
    let (nome, resto) = resto.split_once('}')?;
    let resto = resto.trim_start_matches(['/', '\\']);
    let (_, pasta) = raizes.iter().find(|(n, _)| n == nome)?;
    let mut p = pasta.clone();
    for parte in resto.split(['/', '\\']).filter(|x| !x.is_empty()) {
        p.push(parte);
    }
    Some(p.display().to_string())
}

/// Caminho antigo de outro computador que não existe aqui: acha o nome de uma pasta conhecida dentro dele
/// (`...\meus-modelos\terrenos\x.glb`) e tenta a mesma coisa na pasta daqui.
pub fn consertar_caminho(s: &str, raizes: &[(String, PathBuf)]) -> Option<String> {
    if !absoluto(s) || Path::new(s).exists() {
        return None;
    }
    let n = normal(s);
    let original = s.replace('\\', "/");
    let mut candidatos: Vec<(usize, PathBuf)> = vec![];
    for (_, pasta) in raizes {
        let Some(fim) = pasta.file_name().map(|f| f.to_string_lossy().to_lowercase()) else { continue };
        let marca = format!("/{fim}/");
        // da ocorrência mais à direita para a esquerda (a pasta mais perto do arquivo vale mais)
        let mut ate = n.len();
        while let Some(i) = n[..ate].rfind(&marca) {
            let resto = &original[i + marca.len()..];
            let mut p = pasta.clone();
            for parte in resto.split('/').filter(|x| !x.is_empty()) {
                p.push(parte);
            }
            candidatos.push((resto.len(), p));
            ate = i;
        }
    }
    // o candidato com o resto mais curto é o mais específico; vale o primeiro que existe
    candidatos.sort_by_key(|c| c.0);
    candidatos.into_iter().find(|(_, p)| p.exists()).map(|(_, p)| p.display().to_string())
}

fn andar(v: &mut Value, f: &mut dyn FnMut(&str) -> Option<String>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                match x {
                    Value::String(s) if CHAVES.contains(&k.as_str()) => {
                        if let Some(novo) = f(s) {
                            *s = novo;
                        }
                    }
                    _ => andar(x, f),
                }
            }
        }
        Value::Array(a) => {
            for x in a {
                andar(x, f);
            }
        }
        _ => {}
    }
}

/// Antes de gravar o `.cena` (que fica em `pasta_cena`): caminhos viram `{nome}/...`. As pastas em si NÃO vão no
/// arquivo (diriam o nome das pastas de quem fez a cena); o Blender lê do config.json do projeto.
pub fn para_arquivo(v: &mut Value, pasta_cena: Option<&Path>) {
    let r = raizes(pasta_cena);
    if r.is_empty() {
        return;
    }
    andar(v, &mut |s| encurtar_caminho(s, &r));
}

/// Depois de ler o `.cena` (que está em `pasta_cena`): `{nome}/...` vira a pasta daqui e caminhos velhos que não
/// existem aqui são consertados quando dá. Devolve quantos caminhos foram consertados.
pub fn do_arquivo(v: &mut Value, pasta_cena: Option<&Path>) -> usize {
    if let Value::Object(m) = v {
        m.remove("raizes");
    }
    let r = raizes(pasta_cena);
    if r.is_empty() {
        return 0;
    }
    let mut consertados = 0;
    andar(v, &mut |s| {
        if s.starts_with('{') {
            return expandir_caminho(s, &r);
        }
        let c = consertar_caminho(s, &r);
        consertados += c.is_some() as usize;
        c
    });
    consertados
}

#[cfg(test)]
mod testes {
    use super::*;

    fn raizes_de(base: &Path) -> Vec<(String, PathBuf)> {
        vec![
            ("projeto".into(), base.to_path_buf()),
            ("meus-modelos".into(), base.join("meus-modelos")),
            ("polyfork".into(), PathBuf::from(r"E:\Coisas\polyfork")),
        ]
    }

    #[test]
    fn encurta_pela_pasta_mais_funda_e_volta_igual() {
        let r = raizes_de(Path::new(r"D:\Dev\Criador de cena 3d"));
        let a = r"D:\Dev\Criador de cena 3d\meus-modelos\terrenos\Serra.glb";
        let curto = encurtar_caminho(a, &r).unwrap();
        assert_eq!(curto, "{meus-modelos}/terrenos/Serra.glb");
        assert_eq!(encurtar_caminho(r"d:/dev/criador de cena 3d/cache-blender/x.glb", &r).unwrap(), "{projeto}/cache-blender/x.glb");
        assert_eq!(encurtar_caminho(r"e:\coisas\polyfork\nature\tree.glb", &r).unwrap(), "{polyfork}/nature/tree.glb");
        // fora das pastas conhecidas, ou já relativo: fica como está
        assert!(encurtar_caminho(r"F:\outro\a.wav", &r).is_none());
        assert!(encurtar_caminho("meus/terreno", &r).is_none());
        // "meus-modelos-velho" não é a pasta "meus-modelos"
        assert_eq!(encurtar_caminho(r"D:\Dev\Criador de cena 3d\meus-modelos-velho\a.glb", &r).unwrap(), "{projeto}/meus-modelos-velho/a.glb");
        // em outro computador o mesmo texto vira a pasta de lá
        let outro = raizes_de(Path::new(r"C:\Users\Ana\criador"));
        let p = expandir_caminho(&curto, &outro).unwrap();
        assert_eq!(Path::new(&p), Path::new(r"C:\Users\Ana\criador\meus-modelos\terrenos\Serra.glb"));
        assert!(expandir_caminho("{desconhecida}/a.glb", &outro).is_none());
    }

    #[test]
    fn cena_vai_e_volta_e_caminho_velho_se_conserta() {
        let tmp = std::env::temp_dir().join(format!("criador-portatil-{}", std::process::id()));
        let modelo = tmp.join("meus-modelos").join("terrenos").join("t.glb");
        std::fs::create_dir_all(modelo.parent().unwrap()).unwrap();
        std::fs::write(&modelo, b"glb").unwrap();
        definir_raizes(raizes_de(&tmp));
        let mut v = json!({
            "mundo": {"pecas": [{"id": "p1", "arquivo": modelo.display().to_string(), "nome": "D:\\nao-e-caminho"}]},
            "elenco": [{"arquivo": modelo.display().to_string(), "acessorios": [{"arquivo": modelo.display().to_string()}]}],
            "planos": [{"falas": [{"audio": r"F:\sons\a.wav"}]}]
        });
        para_arquivo(&mut v, Some(&tmp.join("cenas")));
        assert_eq!(v["mundo"]["pecas"][0]["arquivo"], "{meus-modelos}/terrenos/t.glb");
        assert_eq!(v["elenco"][0]["acessorios"][0]["arquivo"], "{meus-modelos}/terrenos/t.glb");
        assert_eq!(v["mundo"]["pecas"][0]["nome"], "D:\\nao-e-caminho", "só os campos de arquivo mudam");
        assert_eq!(v["planos"][0]["falas"][0]["audio"], r"F:\sons\a.wav");
        assert!(v.get("raizes").is_none(), "as pastas de quem salvou não vão no arquivo");
        do_arquivo(&mut v, Some(&tmp.join("cenas")));
        assert_eq!(Path::new(v["mundo"]["pecas"][0]["arquivo"].as_str().unwrap()), modelo.as_path());
        // cena antiga de outro computador, com o caminho completo de lá
        let mut velha = json!({"mundo": {"pecas": [{"arquivo": r"Z:\Projetos\Criador\meus-modelos\terrenos\t.glb"}]}});
        assert_eq!(do_arquivo(&mut velha, None), 1);
        assert_eq!(Path::new(velha["mundo"]["pecas"][0]["arquivo"].as_str().unwrap()), modelo.as_path());
        let _ = std::fs::remove_dir_all(&tmp);
        definir_raizes(vec![]);
    }
}
