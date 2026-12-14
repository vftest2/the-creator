# sand3d no Criador de Cena

Você escreve um programa curto em sand3d (Python, `import sand3d as s3d`); o Criador roda no Blender,
exporta um GLB em metros, tira uma foto e põe o modelo no catálogo (aba "Meus", título = `nome`).
Depois use `por` com o `id_no_catalogo` devolvido para colocar na cena.

## O programa

- Escreva funções e deixe a principal por último, sem parâmetros obrigatórios (o Criador chama a última
  função assim). Ou defina `resultado = minha_funcao(...)` no fim, ou mande `chamar: "minha_funcao(w=900)"`.
- Não chame `s3d.export` nem `s3d.empty_scene`: o Criador faz isso.
- Milímetros por padrão. Para coisas grandes (prédio, banca, ponto de ônibus) comece com `s3d.units("m")`.
- Todo sólido nasce em z = 0, centrado em x e y: o modelo já sai "no chão", pronto para `por`.

## Para combinar com a cena (Meio-Dia, Polyfork)

- Frente do modelo para **-Y** (os modelos do Polyfork olham para -Y com giro 0; `por` com `olhar_para` vira certo).
- Estilo low poly: `s3d.facets(8)` antes do primeiro verbo deixa os círculos com 8 lados.
- Cores chapadas: `s3d.material(peca, "plastic", color="#rrggbb")` (ou `painted_metal`, `concrete`, `oak`, `glass`...).
  Cada peça com nome próprio fica com a sua cor no GLB.
- Medidas reais: uma pessoa tem ~1,75 m; banco de praça ~45 cm de assento; porta ~2,1 m.

## Juntas

`s3d.joint` (porta, gaveta, roda) vai nos "extras" do GLB. O Criador mostra o modelo na pose atual:
use `s3d.pose(peca, valor)` no programa para deixá-lo aberto ou fechado.

## Conferir

A resposta traz a foto, o tamanho em metros e os triângulos. Se algo saiu errado, a mensagem de erro diz a linha
do programa. Refazer com o mesmo `nome` cria uma versão nova; as peças da cena que usavam o modelo passam para
a versão nova (as antigas ficam guardadas no disco).
