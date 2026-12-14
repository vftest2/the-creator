# Guia de cenários: como montar um lugar rápido

Este é o plano de ação para a IA (e para você) montar um lugar inteiro no Criador em poucos passos.
Vale para floresta, planície, floresta com rua, vila, cidade, praia, interior. A ferramenta `guia_cenarios` devolve este texto.

Unidades em metros. Eixos do Blender: X direita, Y fundo, Z para cima. O centro do lugar fica em (0, 0).

## Antes de tudo: já existe pronto?

1. `listar_cenarios` mostra a biblioteca (pasta `cenarios/`): os 33 lugares dos kits do Polyfork já montados
   (acampamento com lago, alpes com neve, vila medieval, floresta, faroeste, Halloween, Día de Muertos, escritório,
   hospital, restaurante, cidade de Nova York, rua japonesa, fazenda, estádio, base espacial...) e os guardados aqui.
2. Se um deles serve, `usar_cenario {nome}` abre uma CÓPIA como cena nova. O cenário guardado nunca muda.
3. Para repetir um lugar ou juntar dois, `usar_cenario {nome, modo: "juntar", x, y, giro}` põe as peças na cena aberta.
4. Depois é só ajustar: mover, apagar, trocar peças, pôr personagens, mudar o clima.

Só monte do zero quando nada pronto servir.

## Montar do zero, em 7 passos

Faça nesta ordem. Cada passo é uma ou duas chamadas.

### 1. Terreno
`criar_terreno {nome, tipo, tamanho, relevo, semente, agua, paleta, caminhos, platos}`

- `tipo`: planicie, colinas, montanhas, vale, ilha, praia.
- `caminhos`: as estradas e trilhas JÁ entram aqui. O terreno nivela e pinta a faixa: `[{pontos:[[x,y],...], largura, tipo}]`
  com tipo terra, asfalto, pedra ou areia. Rua de carro: largura 7 a 8. Trilha: 2 a 3.
- `platos`: um para cada casa ou grupo de casas, senão a construção fica torta no morro: `[{centro:[x,y], raio}]`.
- Chamar de novo com o mesmo `nome` troca o terreno sem perder o resto (para acrescentar uma rua, por exemplo).
- Outra `semente` dá outro relevo. Não gostou do morro no lugar da casa? Troque a semente ou ponha um platô.
- Terreno de um lugar real (ou de qualquer imagem cinza): `criar_terreno {nome, tamanho, mapa: {arquivo, baixo, alto}}`.
- Estrada depois do terreno pronto: `esculpir {ferramenta:"estrada", pontos:[[x,y],...], largura, tipo}` aplaina o chão
  por onde ela passa (bom para acrescentar uma rua sem refazer o terreno). Pintar o chão: `esculpir {ferramenta:"pintar", x, y, raio, tinta}`.
- Para acertar um ponto sem refazer tudo, esculpa: `esculpir {ferramenta, x, y, raio, quanto}` com subir, baixar,
  nivelar (`altura`), suavizar ou rampa (`ate: [x, y]`, `altura_ate`). Cada chamada é um passo de desfazer.
- Água: `esculpir {ferramenta:"lago", x, y}` enche o buraco de (x, y) até a borda (cave antes com baixar);
  `{ferramenta:"secar", x, y}` tira; `{ferramenta:"mar", nivel: 0.5}` (ou `nivel: false`) põe ou tira o mar.
  O lago acompanha o chão se você esculpir em volta depois.
  Atenção: `criar_terreno` de novo com o mesmo `nome` começa do zero e perde o que foi esculpido.

### 2. Entender o chão
`altura_do_chao {min, max, passo}` devolve um mapa de alturas. Olhe onde é água (abaixo do nível), onde é plano e onde é morro.
Espere 2 segundos depois de criar o terreno (o modelo precisa carregar).

### 3. Construções e coisas grandes
`por {modelo, x, y, olhar_para}` assenta sozinho no terreno. Ponha as casas nos platôs, de frente para a rua (`olhar_para: [x,y]` de um ponto da rua).
Para uma rua de casas: `fileira {modelos:[...], pontos: a linha da rua, espacamento: 14, lado: 9, dos_dois_lados: true, olhar_para_a_linha: true}`.

### 4. Coisas em fila
`fileira` para postes (espaçamento 20 a 25, `lado` = metade da rua + 1), cercas, árvores de calçada, carros estacionados.

### 5. Natureza em massa
`espalhar {modelos, area, quantidade, distancia, evitar, altura, semente}`

- Sempre passe em `evitar` as estradas (`{caminho: os mesmos pontos, largura: largura + 5}`) e os platôs (`{centro, raio: raio + 3}`).
- Com água, passe `altura: [nível + 0.3, 999]` para nada nascer dentro dela.
- Faça em camadas, da maior para a menor, cada uma com outra semente:
  1. árvores grandes: distância 3 a 4;
  2. árvores pequenas e arbustos: distância 2;
  3. pedras, troncos, tufos de mato: distância 1.5, `longe_de_pecas: 1`.
- Misture 2 ou 3 modelos com `peso` para uns aparecerem mais.
- Floresta fechada: ~300 árvores por hectare (100 × 100 m). Bosque aberto: ~100. Campo com árvores soltas: ~15.

### 6. O ar da cena
- `clima {nome}`: dia, madrugada, amanhecer, manha, verao, calor_seco, tarde_dourada, por_do_sol, anoitecer, noite, luar,
  nublado, frio, neblina, chuva, chuva_forte, tempestade, noite_chuva, noite_nevoa, ventania, neve, nevasca, inverno,
  noite_neve. Qualquer valor pode ser ajustado por cima (`chuva`, `molhado`, `neblina`, `sol_altura`, `vento`,
  `vento_direcao`, `neve`, `neve_chao`...). Vento faz árvores, palmeiras e mato balançarem para o lado dele (e a chuva e a
  neve caírem de lado); `neve_chao` deixa o chão branco (no Blender, o alto de tudo).
- Carro andando: `acao {plano, peca: o carro, trilha, de, ate}` (as rodas giram e ele sacoleja sozinho). Passe a trilha
  só com [x, y]: o Criador mede o terreno a cada metro do caminho, o carro (e quem anda) fica colado no chão e o carro
  inclina na ladeira. Dar z nos pontos só serve para algo fora do terreno (escada, ponte, laje). Neve fofa, lama ou
  areia: `firmeza {valor}` (0 a 100 %; sem id muda os terrenos) faz o carro e quem anda afundarem
  (1 − firmeza)² × a própria altura — 80 % neve, 50 % lama funda. Depois
  `camera_plano {plano, seguir: o carro, chaves: em volta dele}` (o mundo passa em volta) e `efeitos_plano {plano, borrao: 0.7}`.
- `luz {como, x, y, z}`: poste, cobertura, loja, janela, farol, celular, fogueira, neon, lanterna. De noite, cada luz é uma ilha de claridade.
- `acender {modelo}` ou `{id}`: prende a luz nos postes, lanternas, fogueiras e carros que já estão na cena (acha a
  lâmpada no modelo). Depois de uma `fileira` de postes, `acender {modelo: o do poste}` acende a rua inteira.
- `acender {id, ponto: [x,y,z]}`: você escolhe de onde a luz sai (lugar na cena; fica preso na peça). Serve quando o
  lugar achado ficou errado ou a peça não é uma lâmpada (janela de uma casa, letreiro numa parede, lanterna na mão).
  `somar: true` acrescenta outro ponto; `como`, `cor`, `forca`, `direcao` (todos, baixo, frente) ajustam a luz.
- `nevoa {centro, tamanho, altura, densidade}`: névoa de verdade numa caixa (entre as árvores: altura 4 a 6, densidade 0.3 a 0.5).

### 7. Conferir e guardar
- `camera` + `foto` de cima (altura 40°, distância = tamanho do lugar) e de dentro (altura 8°, distância 20) para ver com os próprios olhos.
- Corrija o que estiver errado (árvore na rua, casa enterrada) antes de dizer que ficou pronto.
- `guardar_cenario {nome, categoria, descricao}` põe na biblioteca com a foto do ângulo atual. Categorias de costume:
  Florestas, Planícies, Cidades, Vilas, Praias e ilhas, Interiores.

## Receitas

Os ids são do catálogo (`buscar_catalogo` acha outros; os nomes estão em inglês).

### Planície
```
criar_terreno {nome:"Planície", tipo:"planicie", tamanho:[200,200], relevo:1.2, semente:1}
espalhar {modelos:["grass-tuft-5ccff0"], area:{min:[-95,-95],max:[95,95]}, quantidade:400, distancia:3}
espalhar {modelos:["birch-tree-181b33","broad-canopy-shade-tree-e7c4a2"], area:{min:[-95,-95],max:[95,95]}, quantidade:25, distancia:14, semente:2}
```

### Floresta
```
criar_terreno {nome:"Floresta", tipo:"colinas", tamanho:[150,150], relevo:8, semente:3}
espalhar {modelos:[{modelo:"tall-pine-tree-ab4108",peso:3},{modelo:"young-pine-0d7695",peso:2},"birch-tree-181b33"],
          area:{min:[-72,-72],max:[72,72]}, quantidade:600, distancia:3.2, afundar:0.1}
espalhar (pedras e troncos do kit nature-forest-kit-f29d6a), quantidade:120, distancia:2, longe_de_pecas:1, semente:2
nevoa {centro:[0,0,-1], tamanho:[150,150], altura:5, densidade:0.35}      (se a cena pedir)
```

### Floresta com rua
```
rua = [[-75,-20],[-25,-8],[10,-14],[40,5],[75,0]]
criar_terreno {nome:"Floresta com rua", tipo:"colinas", tamanho:[150,120], relevo:9, semente:7,
               caminhos:[{pontos:rua, largura:7, tipo:"asfalto"}]}
espalhar {... evitar:[{caminho:rua, largura:13}] ...}
fileira {modelos:["arc-street-lamp-bd9eab"], pontos:rua, espacamento:22, lado:5}
```

### Vila ou bairro
```
criar_terreno {tipo:"planicie", tamanho:[160,120], caminhos:[rua principal asfalto 8 m, ruas de terra 4 m], platos: um por quadra}
fileira {modelos:[casas do kit], pontos: a rua, espacamento:14, lado:10, dos_dois_lados:true, olhar_para_a_linha:true, sortear:true}
fileira (postes), fileira (árvores de calçada), espalhar (carros, bancos, lixeiras com distancia 6 e area = caminho da rua)
```

### Cidade
Comece por um cenário pronto: `usar_cenario {nome:"NYC City"}`, `"Japanese Suburban"` ou `"Neighborhood Pathways"`.
Para aumentar, junte o mesmo cenário ao lado com `modo:"juntar"` e outro `giro` (0, 90, 180, 270), encostando as ruas.

### Interior (escritório, hospital, restaurante)
Use o cenário pronto do kit e mexa nos móveis. Terreno não entra; o chão é o do próprio kit.

## Regras que evitam retrabalho

- Uma cena = um lugar. Guarde como cenário antes de pôr personagens e planos: assim o lugar serve para outros episódios.
- Sempre a mesma escala: adulto de 1,8 m, porta de 2,1 m, rua de 7 a 8 m, poste de 6 m.
- Kits combinam entre si (mesma paleta e escala). Misture kits com cuidado; confira na foto.
- `espalhar` com a mesma `semente` repete o resultado. Para refazer diferente, `desfazer` e troque a semente.
- Tudo o que a IA faz é um passo no Ctrl+Z da pessoa.
- Nos cenários dos kits as peças já vêm com a cor, a estação e o formato da cena original (`botoes` na peça), e as pessoas
  na pose em que estavam (sentadas, agachadas, carregando algo). Para mudar a cor de uma peça, `aplicar_botoes`.

## Onde ficam as coisas

- `cenarios/` : a biblioteca (um `.cena` e um `.png` por cenário).
- `meus-modelos/terrenos/` : os terrenos (os dos kits e os feitos por conta).
- `meus-modelos/kits/` : peças que só existiam dentro da cena montada de um kit (mato, pedras, árvores de enfeite).
- `conversores/kits_por_receita.py` : monta por receita os kits sem cena montada no site (categoria "Kits Polyfork (por receita)":
  todas as peças do kit em roda; servem de ponto de partida, não de lugar pronto).
- `conversores/kits_prontos.py` : refaz os cenários dos kits (`baixar`, `converter` e `cores`, nessa ordem).
- `conversores/cache/variantes/` : as peças dos kits refeitas com a cor de cada cena.
- `cache-kits/` : as cenas montadas baixadas do Polyfork (1,3 GB; pode apagar depois de converter).

Modelos do Polyfork: https://polyfork.dev, licença CC BY 4.0.
