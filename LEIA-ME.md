# Criador de Cena 3D — como usar (fase 1)

Monta cenas como no modo construção do The Sims, com a IA ajudando ao mesmo tempo.
O plano completo está em [PLANO.md](PLANO.md).

## Abrir

**Sem compilar (Windows):** baixe o `CriadorDeCena3D-<versão>-windows-x64.zip` na aba **Releases** do GitHub,
descompacte em qualquer pasta e dê dois cliques em `CriadorDeCena3D.exe`. Na primeira vez abre uma cópia da cena de
exemplo **Vale do lago** (vale, lago, estrada de terra, cabana e acampamento, com um plano pronto para gravar). A outra
cena de exemplo é `demo/cenas/rua-do-bairro.cena`. Os 53 modelos de demonstração (Polyfork, CC BY 4.0, créditos em
`demo/CREDITOS.md`) vêm junto e o catálogo já abre com eles. Para os 3.251 modelos, baixe o pacote completo do
Polyfork (veja o README). Para montar o zip: `powershell -ExecutionPolicy Bypass -File scripts\empacotar.ps1`.

**Pelo código:** na pasta `criador`, rode:

```
cargo run
```

Na primeira vez demora alguns minutos para compilar. Das próximas vezes abre em segundos.

## A cara do programa

**Tela inicial.** O programa abre numa tela como a do AutoCAD: à esquerda **Abrir…**, **Novo** e **Cenário pronto…**;
no meio os projetos recentes em cartões, com foto, nome e há quanto tempo foram mexidos. Clique num cartão para abrir.
Dá para ver em lista, classificar por nome e pesquisar. A foto de cada projeto é tirada sozinha, pelo ângulo em que a
câmera estava (uns segundos depois de abrir e depois de salvar). **Aprendizagem** resume como usar cada parte.
O botão **Início** (aba Início) volta para essa tela a qualquer hora.

**Faixa de funções.** Em cima ficam as abas, como no AutoCAD, no Word e no Excel. Cada aba mostra os botões com ícone,
separados em grupos com o nome embaixo:

| Aba | Grupos e botões |
|---|---|
| **Início** | Projeto (Início, Novo, Abrir, Salvar, Salvar como) · Editar (Desfazer, Refazer) · Janelas (Cenários, Clima, Personagens, Poses, Planos) · IA (Copiar endereço) |
| **Construir** | Grade (Grade, tamanho, Encaixe) · Esticar pela ponta (Repartir, Inteiro) · Editar · Lugares (Cenários) |
| **Personagens** | Elenco (Personagens) · Corpo (Poses) |
| **Direção** | Planos · Editar |
| **Cenário e clima** | Lugares (Cenários) · Clima e luz (Clima e luzes, escolha rápida do clima) |
| **Blender** | Trazer (Trazer cena, Atualizar) · Mandar (Mandar cena, Abrir no Blender) · Ao vivo |
| **Ajuda** | Aprender (Atalhos, Guia, Guia de cenários) · Arquivos (Pasta das cenas) |

Botão com fundo azul quer dizer ligado (janela aberta, grade ligada). No canto direito das abas aparecem o nome do
arquivo, se a IA pode se ligar e se o Blender está ao vivo. Os ícones são da biblioteca Phosphor (licença MIT).

## Usar

- **Catálogo (esquerda):** busque em inglês (`bench`, `lamp`, `car`, `building`), escolha a aba ou o kit e clique no item.
  Ele segue o mouse, encaixado na grade e assentado no que estiver embaixo (chão, mesa, telhado). Clique para pôr.
- **Na cena (direita):** a lista das peças em árvore, como no Blender. As peças ficam nas suas **coleções** (a mesma
  coleção que vai para o Blender), e as iguais ficam juntas num grupo que abre e fecha ("Tall Pine Tree (235)").
  - **Clique** numa peça para ver e mudar nome, posição, giro, escala, coleção e notas. Clicar numa coleção ou num grupo
    escolhe todas as peças dele; **Ctrl+clique** junta à seleção.
  - **Olho:** esconde ou mostra a peça, o grupo ou a coleção na janela, para trabalhar. Como o olho do Blender, não
    tira nada do vídeo: na gravação do Criador (Gravar vídeo / Rascunho) e no render do Blender todas as peças aparecem.
    Peça escondida não é escolhida pelo clique na janela 3D.
  - **Busca** no topo: acha por nome, id, modelo ou coleção.
  - **Arraste** uma peça (ou as escolhidas, ou um grupo) até o nome de outra coleção para mudar de coleção.
  - **Dois cliques** no nome renomeiam a peça ou a coleção. O botão de pasta com "+" cria uma coleção nova com as peças
    escolhidas.
- **Notas da cena (direita, embaixo):** escreva o que é para fazer nesta cena. A IA lê e escreve aqui também.
- **Salvar:** a cena se salva sozinha poucos segundos depois de cada mudança (dá para desligar em `config.json`).
  O arquivo é um `.cena` (texto JSON) na pasta `cenas`.

O catálogo mostra **imagens** de cada modelo (botão **▦ imagens / ☰ lista**). As imagens são baixadas do Polyfork
só quando aparecem na tela e ficam guardadas em `cache-miniaturas` (8 de cada vez; as que estão na tela passam na frente).
Modelos sem imagem (os que vieram do Blender, os seus) ganham uma foto tirada pelo Blender em segundo plano
(`blender/miniaturas.py`, uns 15 s para 50 modelos). Enquanto chegam, o cartão diz "carregando…" e o topo mostra quantas
faltam; passando o mouse, a foto aparece grande. Se alguma falhar, o botão **↻** tenta de novo.
A aba **Personagens** tem todos os bonecos: os do Polyfork e as pessoas da Yala que vieram do Blender (Pessoa 00–45, Bia…).

| Tecla / mouse | O que faz |
|---|---|
| Clique no catálogo | pega a peça |
| Clique na cena | põe a peça / seleciona |
| **Ctrl+clique** | põe ou tira uma peça (ou o grupo dela) da seleção |
| **Alt+clique** | pega só uma peça de dentro de um grupo |
| **Ctrl+G / Ctrl+Shift+G** | agrupa / desagrupa as selecionadas |
| **Arrastar no vazio** | caixa azul: seleciona tudo o que estiver dentro (com Ctrl, soma) |
| **Ctrl+A** | seleciona tudo |
| Arrastar uma peça | move, assentando no que estiver embaixo; com várias selecionadas, **move todas juntas**; as pontas **encaixam** |
| **Puxar a bolinha da ponta** | estica a peça selecionada (Repartir ou Inteiro, na barra de cima) |
| R / Shift+R | gira (45° por padrão) todas as selecionadas |
| **+ / −** | aumenta / diminui o tamanho em 10% (também há botões −10%, +10%, ×2 e ½ no painel) |
| Alt | solta da grade e do encaixe |
| Shift+clique | põe várias iguais |
| Delete | apaga as selecionadas |
| Ctrl+D | duplica as selecionadas, logo ao lado |
| **Ctrl+C / Ctrl+V** | copia e cola **logo ao lado** do que foi copiado (pela largura dele), na mesma arrumação; um grupo copiado vira um grupo novo |
| **Ctrl+Shift+C / Ctrl+Shift+V** | pincel de formato: copia / aplica altura, giro e tamanho |
| Ctrl+Z / Ctrl+Y | desfaz / refaz (vale também para o que a IA fez) |
| Ctrl+S | salva |
| F | foca a câmera na peça |
| Esc | cancela / tira a seleção |
| Botão direito | gira a câmera |
| Botão do meio | move a câmera |
| Roda | aproxima / afasta |
| WASD ou setas | move a câmera |
| Q / E | gira a câmera |

## Ligar a IA (Claude) na janela

Com o Criador aberto, a barra de cima mostra `IA (MCP): http://127.0.0.1:7878/mcp`.
Para o Claude Code enxergar o Criador, rode uma vez no terminal:

```
claude mcp add --transport http criador-de-cena http://127.0.0.1:7878/mcp
```

Depois abra uma conversa nova. Peça, por exemplo:
*"Monta uma pracinha com 4 bancos em volta de uma fonte e me mostra uma foto."*
A IA usa as ferramentas `ler_projeto`, `buscar_catalogo`, `listar_kits`, `por`, `mover`, `apagar`, `selecionar`,
`camera`, `foto`, `notas_da_cena`, `salvar`, `abrir`, `desfazer`, `blender_listar`, `blender_trazer`,
`blender_enviar` e `tarefas`, e você vê tudo mexendo na tela.
A `foto` funciona mesmo com a janela minimizada (mostra só a cena; `com_interface` fotografa a janela inteira).
`por` e `mover` aceitam `olhar_para` (um ponto ou outra peça): a peça vira de frente para lá, sem conta de ângulo.
A conexão só aceita o seu próprio computador.

### Construir como no The Sims: encaixe, esticar e grupos

- **Encaixe** (barra de cima, ligado): ao arrastar uma parede, cerca ou muro, a ponta dela se junta à ponta da peça mais
  perto (até 45 cm). Em linha, ponta com ponta; em ângulo, fecha o canto sem buraco. Uma bolinha verde mostra a junta.
  Segure **Alt** para soltar. A multidão e os personagens ficam fora do encaixe.
- **Esticar**: a peça selecionada mostra duas **bolinhas azuis** nas pontas. Puxe uma:
  - **Repartir**: a peça se repete lado a lado conforme você puxa (cerca de 4 m puxada até 12 m = 3 cercas).
    As cópias ficam num **grupo**. Voltando o mouse, as cópias somem.
  - **Inteiro**: a peça estica sem repetir (um muro de tijolo fica com tijolos maiores). A outra ponta fica parada.
    O quanto ela esticou aparece no painel em **Esticar X Y Z** (1 = normal; o botão **1** volta ao normal).
  Escolha Repartir ou Inteiro na barra de cima. O Blender recebe a peça esticada igual.
- **Grupos** (como no Figma): selecione várias e aperte **Ctrl+G** (ou **Agrupar** no painel).
  Clicar numa peça do grupo pega o grupo inteiro (caixa roxa em volta); arrastar move todas; **Alt+clique** pega uma só;
  **Ctrl+Shift+G** desagrupa. Copiar e colar um grupo põe a cópia logo ao lado, já como um grupo novo.
  No Blender, cada objeto fica marcado com `criador_grupo`.
- A IA faz o mesmo: `mover` com `encaixar: true`, `esticar` (`comprimento`, `modo` repartir ou inteiro) e `grupo`.

### Pincel de formato (como o do Word)

Clique na peça que está certa e em **🖌 Copiar formato**; depois clique na peça que deve ficar igual.
Ela continua no mesmo lugar (X e Y) e recebe a **altura**, o **giro** e o **tamanho** (marque quais).
Com Shift, o pincel continua ligado para várias peças; botão direito desliga.
Exemplo: duplicou um banco e ele ficou um pouco mais alto? Copie o formato do banco certo e clique no outro.

Com várias peças selecionadas, o painel mostra **"Igualar à principal"** (altura, giro, tamanho ou tudo),
**Apagar todas**, **Duplicar todas** e o tamanho de todas de uma vez. A principal é a de caixa amarela; as outras ficam em laranja.

## Personagens (como o "Criar um Sim")

Botão **Personagens** na barra de cima:

- **+ Novo personagem**, depois escolha o **corpo** (qualquer personagem do catálogo: todos têm o mesmo esqueleto de 31 ossos).
- **Trocar boneco…**: abre a grade com a foto de **todos os bonecos** (Polyfork + pessoas da Yala), com busca.
  Clique num e o personagem (ex.: o Kaio) passa a usar esse corpo, na cena também, sem perder a pose.
  As cores, a roupa escondida e o rosto instalado eram do corpo antigo e voltam ao normal.
- **Altura** e **cabeça** com controles deslizantes.
- **Roupa**: desmarque uma parte (casaco, cabelo, rosto…) para escondê-la.
- **Cores**: cada cor do corpo aparece com a parte em que está; clique no quadrado da direita e escolha a cor nova.
- **Acessórios**: busque (ex.: `popsicle`, `flashlight`) e prenda a um osso (Head, LeftHand…), com posição, giro e escala.
- **Pôr na cena**: o personagem segue o mouse como qualquer peça.

Todos os personagens da mesma ficha mudam juntos quando você mexe na ficha.

### Pose

Clique num personagem. No painel da direita, em **Pose**:
- escolha uma pose da biblioteca (`poses.json`, que veio do `poses.py` do EP001: sentado, agachado, manivela, olhar_relogio…);
- **arraste as bolinhas** nas mãos (azul) e nos pés (laranja): o cotovelo e o joelho dobram sozinhos;
- **ajustar ossos** mostra os graus de cada osso para ajuste fino;
- **Guardar na biblioteca** salva a pose atual com um nome, para usar de novo.

Personagens que vieram do Blender também podem ser posados, se tiverem o esqueleto de 31 ossos.

### Criador de poses

Botão **Poses** na barra de cima (ou **Abrir o criador de poses** no painel do personagem). Selecione um personagem na cena.

- **Corpo**: um boneco desenhado com as 23 articulações. Clique numa para escolher (amarela = escolhida,
  laranja = já ajustada). Os sliders **Frente/trás**, **Girar** e **Inclinar de lado** giram a articulação;
  no **Quadril** também dá para **subir/descer** (sentar, agachar). **Desfazer ajuste** volta ao que a pose da
  biblioteca diz; **Zerar** deixa a articulação reta.
- **Na cena**, com a janela aberta, cada articulação vira uma **bolinha verde**. Clique para escolher e **arraste
  em volta dela** para girar (como o R do Blender, em volta do olhar da câmera). Com **Shift**, arrastar de lado
  gira em volta do "para cima" da tela e para cima/baixo em volta do "lado". As bolinhas azuis e laranja das
  mãos e pés continuam puxando o braço/perna inteiro.
- **Simétrico**: mexer um lado mexe o outro igual (como espelho).
- **Espelhar**: **Esq. → Dir.** copia o lado esquerdo do personagem para o direito, **Dir. → Esq.** o contrário,
  **Inverter** vira a pose toda.
- **Misturar**: escolha outra pose e quanto dela (ex.: 50% de `sentado` = meio sentado).
- **Biblioteca** por **categorias** (Básicas, Mãos, Sentado e chão, Ação, Olhar e reação…): duplo clique põe a pose
  no personagem; marcando uma, dá para **Usar**, **Atualizar** (grava a pose atual por cima), **Duplicar**,
  **Apagar**, **Renomear** e **Mudar categoria**. **Guardar** cria uma pose nova com nome e categoria.
- Tudo volta com **Ctrl+Z**. A biblioteca fica em `poses.json` e o Blender usa as mesmas poses.

### O que a IA faz com personagens

`criar_ficha`, `editar_ficha`, `ver_corpo` (paleta e partes), `elenco`, `por_ator`, `posar`, `listar_poses`,
`salvar_pose` (com `categoria`), `mao_em` (mão ou pé até um ponto ou até a mão de outro), `sentar` (num banco,
cadeira, mureta) e `maos_dadas`. Do criador de poses: `pose_atual` (graus e posição de cada articulação),
`girar_osso` (por nome do osso ou em português, somando ou exato, simétrico, ou em volta de um eixo do mundo),
`espelhar_pose`, `misturar_poses`, `renomear_pose` e `apagar_pose`.

### Rosto e movimentos (kits do THEIR RETURN)

Os kits que foram feitos no THEIR RETURN (`D:\Dev\THEIR RETURN\blender\rosto`, `movimentos` e `julia`) entram no
Criador para qualquer personagem:

- **69 expressões**: 5 de cada emoção (alegria, medo, tristeza, raiva, surpresa, nojo, confusão, desconfiança),
  14 extras, as 14 da Júlia (J1 a J14) e o neutro, mais 10 formas de boca para a fala (visemas). São misturas dos 51
  controles do rosto (sobrancelhas, olhos, olhar, boca, dentes, língua, lágrima, rubor, suor).
- **74 movimentos**: andar, correr, agachar, sentar, pegar, empurrar, pular, escalar, comemorar, frustrado, surpreso,
  apontar, com medo, acenar, negar, rolar, nadar, cair de joelhos, cruzar os braços… e os 18 da Júlia (celular, cama,
  porta). Cada movimento de atuação traz a expressão que combina (ex.: Comemorar → A5 Euforia).

**1. Instalar uma vez por personagem.** Em **Personagens**, escolha a ficha e clique **Instalar rosto e movimentos**.
O Blender põe o rosto e os movimentos no corpo (uns 25 s) e guarda em `personagens-prontos`; as próximas vezes são
instantâneas. Todos os personagens dessa ficha na cena passam a ter rosto. Trocar o corpo da ficha pede instalar de novo.

**2. Expressão.** Clique no personagem: em **Rosto e movimento**, escolha a expressão (a lista é separada por emoção,
com a cor de cada grupo; passe o mouse para ver a nota) e a intensidade (0,25 sutil · 0,5 moderada · 0,75 forte ·
1 exagerada). Ela fica guardada na pose da peça e vai junto para o Blender.

**3. Ver um movimento.** No mesmo painel, **Ver movimento** toca o movimento no lugar, repetindo, até clicar
**■ parar**. Serve para escolher antes de usar.

**4. Nos planos.** Em cada ação do plano há a lista de movimentos (os do corpo, Walk/Run/Idle, e os do kit, por grupo)
e a lista de expressões. A expressão vale a partir do "de" da ação e entra em 10 quadros, como no kit; uma ação sem
expressão continua com a de antes ("rosto: continua"). Movimento que não repete (Pular, Sentar, Surpreso…) para no
último quadro. Quando uma ação troca direto de um movimento para outro (Surpreso → Com Medo, Andar → Correr), o corpo
passa de um para o outro em 10 quadros: o novo vai entrando enquanto o antigo continua e sai (no Blender, a faixa nova
tem "blend in" de 10 quadros sobre a anterior). Escolher um movimento de atuação já põe a expressão que combina, se a ação ainda não tinha uma.

**5. Boca mexendo na fala.** A IA usa `fala {plano, peca, audio, de}`: o Criador ouve o arquivo de som daquela fala
(só a voz do personagem), mede o volume 30 vezes por segundo e guarda a curva no plano. A boca abre quando a voz sobe e
fecha quando cai. Não é sincronia letra por letra; é o abre-e-fecha no ritmo da voz, com a forma variando um pouco
(mais aberta, mais larga, mais redonda). A expressão do rosto continua valendo por cima, e o Blender recebe a mesma
animação. `de` é o segundo do plano em que o som começa; `forca` abre mais (1.3, grito) ou menos (0.6, fala baixa);
`fala {plano}` lista; `apagar: true` tira. WAV é lido direto; mp3 e outros passam pelo ffmpeg (`ffmpeg_exe` nas
configurações). Quem não aparece falando (narradora) não precisa de fala.

A IA usa `preparar_personagem`, `listar_expressoes`, `listar_movimentos`, `expressao`, `ver_movimento` e `acao`
(com `animacao` e `expressao`).

As listas são lidas dos próprios kits (`pasta_kits` no `config.json`): o que for acrescentado lá aparece aqui
(expressões na hora; movimentos novos depois de instalar de novo).

Limites: o rosto entra no lugar das pecinhas do rosto antigo (olhos, sobrancelhas e boca do Polyfork); dedos não
mexem; andar e correr do kit são "no lugar" (com trilha, o Criador move o personagem e casa o passo).

### No Blender

Cada personagem chega como **cópia de verdade** (dá para animar), na coleção `Elenco_<nome>`, com as cores trocadas,
a roupa escondida, os acessórios presos ao osso e a pose em quatérnio. As animações Idle, Walk e Run ficam no arquivo,
mas desligadas, para não passarem por cima da pose. Se um personagem que já era da Yala tiver animação, a animação
manda, e o Criador avisa.

## Cenários prontos, terrenos e clima

### Cenários prontos (botão **Cenários**)

A biblioteca fica na pasta `cenarios/`: um arquivo `.cena` e uma foto por lugar. Já vêm **33 lugares dos kits do Polyfork
montados** como na foto de cada kit: acampamento com lago, alpes com neve, vila medieval, floresta, faroeste, Halloween,
Día de Muertos, escritório, hospital, restaurante, Nova York, rua japonesa, fazenda, estádio, base espacial e outros.
Cada peça está solta: dá para mover, apagar e trocar.

- **Abrir como cena nova** faz uma cópia na pasta das cenas. O cenário guardado nunca muda.
- **Juntar** põe o cenário dentro da cena aberta, no ponto para onde a câmera olha (as peças chegam num grupo).
- **Guardar** (embaixo da janela) põe a cena aberta na biblioteca, com a foto do ângulo da câmera de agora.
  Planos e ligação com o Blender não vão junto: o cenário é só o lugar.

Para refazer os cenários dos kits (ou pegar um kit novo do Polyfork):

```
python conversores/kits_prontos.py baixar
python conversores/kits_prontos.py converter
python conversores/kits_prontos.py cores
```

Os 18 kits que o site ainda não entrega montados (aeroporto, cassino, vila de Natal, masmorra, Ilha de Páscoa, Japão
medieval, universidade e outros) entram **por receita**, na categoria "Kits Polyfork (por receita)":
`python conversores/kits_por_receita.py`. Todas as peças do kit vêm na cena, construções em roda e o resto no meio,
sobre o terreno do kit quando ele tem. Não é a arrumação da foto do site: é um ponto de partida para arrumar.

`converter` põe as peças no lugar (e as pessoas na pose da cena do kit); `cores` refaz cada peça com a cor, a estação e o
formato que ela tem na cena original (até 6 variações por modelo, guardadas em `conversores/cache/variantes`).

A pasta `cache-kits/` (1,3 GB) guarda os arquivos baixados; pode apagar depois de converter.

### Terrenos e montagem rápida (pela IA)

O passo a passo completo está em `CENARIOS.md` (a IA lê com `guia_cenarios`). Em resumo:

- `criar_terreno`: planície, colinas, montanhas, vale, ilha ou praia, com água, estradas niveladas e platôs para construir.
  O mesmo pedido dá sempre o mesmo terreno; outra semente dá outro. Vira um modelo em `meus-modelos/terrenos/`.
- `altura_do_chao`: mapa de alturas, para saber onde é água, plano ou morro.
- `area_do_chao`: áreas com quantidades próprias, sem nada, ou com plantação (milho, trigo, girassol, flores).
- `coisas_no_chao`: capim, pedrinhas e folhas caídas no terreno (é o mesmo que o grupo **Coisas no chão** da faixa).
- `espalhar`: floresta, pedras, mato: centenas de peças de uma vez, assentadas no terreno, fora das estradas.
- `fileira`: postes, cercas, árvores de rua, casas de frente para a rua.
- `esculpir`: os mesmos pincéis da aba Terreno (veja abaixo), pela IA: esculpir, `estrada`, `pintar` e a água (`lago`, `secar`, `mar`).
- Com terreno próprio, o chão liso da janela some (`mundo.chao = false` na cena).

### Aba **Terreno**: o editor do mundo

Uma aba só para o chão, como num editor de mapas de jogo. Os grupos, da esquerda para a direita:
**Terreno** (Mapa e os pincéis de esculpir), **Água**, **Estrada**, **Natureza** e **Chão**. Os pincéis funcionam no
terreno feito pelo **Mapa** ou pela IA (`criar_terreno`); sem terreno na cena, os botões ficam apagados.

**Mapa** (mapa de altura): uma imagem cinza vira o terreno (branco = mais alto, preto = mais baixo).

- Aceita PNG de 8 ou 16 bits (16 fica mais liso) e RAW de 16 bits quadrado (`.r16` / `.raw`, o formato da Unreal).
- Diga o **tamanho do lado** (até 2 km), a altura do **preto** e do **branco** em metros e, se quiser, o **mar**.
- **Lugar real**: baixe o mapa de altura do lugar num site de mapas de altura (há sites gratuitos feitos para isso, que
  entregam um PNG de 16 bits e dizem o tamanho e a diferença de altura) e use esses números aqui.
- O topo da imagem fica no fundo da cena (+Y). A imagem é copiada para `meus-modelos/terrenos/mapas/`.
- O terreno fica com até 160 quadrados de lado: detalhes menores que isso somem (é a cara low poly).
- A IA faz o mesmo com `criar_terreno {tamanho, mapa: {arquivo, baixo, alto}}`.

**Esculpir** (grupo Terreno):

- **Subir / Baixar**: segure o botão e passe o mouse; o chão sobe ou afunda embaixo do círculo amarelo.
- **Nivelar**: deixa o chão na altura de onde você apertou (bom para platôs e lugar de casa).
- **Suavizar**: tira bicos e degraus.
- **Rampa**: aperte num ponto, arraste e solte em outro: uma subida reta entre os dois.
- **tamanho** (raio do pincel, em metros) e **força** ficam ao lado dos botões. Esc sai do pincel; Ctrl+Z desfaz cada traço.

**Água**:

- **Lago**: clique num buraco e a água enche até a borda (até onde ela transbordaria). Se você esculpir em volta
  depois, o lago sobe ou desce junto. Em chão plano ou na encosta não junta água: cave antes com **Baixar**.
- **Secar**: clique num lago para tirar a água.
- **mar** (caixinha e altura ao lado dos botões): água no terreno inteiro até aquela altura; tudo o que fica
  abaixo vira mar e a beira vira areia. O terreno só é refeito quando você solta o número.

**Estrada**: clique no chão marcando os pontos (aparece uma linha laranja); **botão direito ou Enter** faz a estrada.
Backspace volta um ponto, Esc cancela. Ao lado: a **largura** (carro 7 a 8 m, trilha 2 a 3 m) e de quê (terra, asfalto,
pedra, areia). O chão se aplaina por onde ela passa, sem sobe-e-desce a cada morrinho, e nunca entra na água (vira aterro).
A faixa fica deitada no chão, ponto por ponto (nunca no ar de um lado num morro). Se depois o pincel passar por cima,
a estrada segura o leito dela: ao soltar o mouse o chão embaixo volta a ficar plano.

**Natureza**: **Plantar** põe, com o pincel, o que estiver escolhido ao lado (Árvores, Pedras ou Mato), nunca na água, na
estrada ou no barranco, e com espaço entre um e outro. **Arrancar** tira o que o Plantar põe. Cada traço é um Ctrl+Z.
As peças entram numa coleção com o nome do que foi plantado. **Assentar** põe no chão as árvores, pedras e mato
que ficaram no ar ou enterrados (casas e objetos não: podem estar de propósito num deque).

**Tudo acompanha o chão**: subir, baixar, nivelar, suavizar, rampa e estrada levam junto o que está pousado no chão
(árvore, pedra, casa...): cada peça anda o mesmo tanto que o chão andou embaixo dela. O que está no ar (mais de 1 m)
fica onde está. Plantar e `espalhar` medem o chão pela grade do terreno, não pela imagem da janela.

**Mouse › Selecionar** (primeiro botão da aba): sai de qualquer pincel e o mouse volta a clicar e arrastar as peças
(o mesmo que Esc).

**Chão**: **Pintar** pinta o chão com a cor escolhida (grama, terra, areia ou pedra; "automático" volta à cor que sai
sozinha). O capim e as pedrinhas acompanham a cor pintada.

A cor que sai sozinha: pedra no barranco, areia na beira da água (mar ou lago), neve no alto (nas paletas com neve),
grama no resto. A estrada acompanha o chão.

**Terreno travado**: o terreno nasce travado. Clicar nele é como clicar no vazio (começa a caixa de seleção), ele não
vai junto quando você arrasta outras peças e a caixa azul não o pega (um Delete não apaga o chão sem querer). Para
mover o terreno com o mouse, escolha-o na lista e desmarque **Travado** no painel. Capim, plantações e as trilhas dos carros
se acertam sozinhos depois de cada traço.

Por dentro: a grade de alturas fica num arquivo pequeno `.alturas` ao lado do terreno (em `meus-modelos/terrenos/`),
e o modelo vira `...-esculpido.glb` (é ele que vai para o Blender). Essa grade é o mesmo tipo de dado que a Unreal usa
para o terreno (Landscape). Pedir `criar_terreno` de novo com o mesmo nome começa do zero.

### Clima e luzes (botão **Clima**)

Na janela **Clima**, a caixinha do alto escolhe o clima pronto. Um clima troca de uma vez o céu, o sol, a luz do ambiente, a neblina, a chuva e a claridade:
dia, madrugada, amanhecer, manhã, verão, calor seco, tarde dourada, pôr do sol, anoitecer, noite, lua cheia, nublado,
frio, neblina, chuva, chuva forte, tempestade, noite de chuva forte, noite com névoa, **ventania**, **neve caindo**,
**nevasca**, **inverno (neve no chão)** e **noite de neve**.

Na mesma janela ficam os ajustes finos:

- **Chuva** e **Chão molhado**: os riscos caem em volta da câmera; molhado deixa tudo mais escuro e brilhante (as luzes riscam o asfalto).
- **Vento** e **Vento vem de**: as plantas reagem em três movimentos. O **tronco enverga** num arco só a partir do pé,
  os **galhos** sobem e descem (quanto mais longe do tronco, mais) e as **pontas** tremem. A rajada atravessa a mata e
  chega em cada árvore num momento; árvore alta balança devagar, mato balança depressa. Com o vento em 1 (ventania) o
  topo de uma árvore inclina até uns 30°; 0,2 a 0,4 é uma brisa. A chuva e a neve caem de lado. A direção é como a do
  sol: 0 = vem da frente, 90 = vem da direita. Uma peça pode ficar parada com `vento: false` (ou mexer mais, com um número).
- **Respingos** (aparecem sozinhos com a chuva): a gota bate, abre um anel de água e joga gotinhas. Só onde a chuva chega:
  em cima do telhado sim, embaixo dele não.
- **Poças**: água nos lugares planos do chão, sem nada em cima, refletindo o céu e as luzes.
- **Folhas voando**: folhas soltas rodando, na direção e na força do **Vento**. O clima **tempestade** já vem com tudo
  isso; **chuva**, **chuva forte** e **noite de chuva forte** vêm com poças, e **ventania** com folhas. O Blender recebe
  as mesmas gotas, poças e folhas nos mesmos lugares.
- **Neve caindo** e **Neve no chão**: flocos descendo devagar em volta da câmera; o chão e os terrenos ficam brancos (no
  Blender, a neve fica no alto de tudo: telhados, copas, capôs). Misture com vento para nevasca.
- **Neblina ao longe**, sol (força, altura, de onde vem), luz do ambiente e claridade da foto.
- **Luzes**: escolha uma pronta (poste, cobertura de posto, loja acesa, janela, farol, celular, fogueira, neon, lanterna)
  e ponha onde a câmera olha; depois ajuste cor, força, alcance e lugar. De noite, cada luz vira uma ilha de claridade.
- **Névoa**: caixas de névoa de verdade (em volume), para pôr entre as árvores ou rente ao chão.

### Estilo da imagem (grupo **Estilo**, aba Cenário e clima)

Uma opção a mais de visual, por cena. O padrão continua **Normal** (a imagem como sempre foi); os outros só valem
quando você escolhe:

- **Pixel**: pixel art. Pixels grandes, poucos tons de claro e escuro e pontilhado, com cara de jogo antigo.
  Ajuste "pixels na altura" (menos = pixels maiores; 180 é o padrão) e os "tons" (menos = mais antigo).
- **Desenho**: contorno de tinta em volta das coisas, como desenho animado.
- **Pixel + linha**: os dois juntos.

Vale na janela, na foto da IA e no **vídeo gravado pelo Criador**; o Blender não usa (o render do Blender sai normal).
Fica guardado na cena. A IA usa a ferramenta `estilo` (ex.: `estilo {modo: "pixel"}`; `estilo {padrao: true}` volta ao normal).
Ideia vinda do projeto *diorama* (sloemo01, MIT), feita do zero no Criador.

### Acender as peças (postes, lanternas, fogueiras, carros)

Na aba **Cenário e clima**, grupo **Luzes das peças**:

- **Acender**: escolha a peça na cena e clique. O programa olha o modelo, acha onde fica a lâmpada (a cabeça do poste, a
  ponta do braço, o meio da fogueira, a frente do carro) e prende a luz **na peça**. Mover, copiar, espalhar ou guardar
  num cenário leva a luz junto, e quando um plano faz a peça andar (o carro na trilha) a luz anda, vira e inclina com ela,
  no Criador e no Blender. A lâmpada ganha uma bolinha acesa com halo. Poste de fiação (utility, power ou telephone
  pole) não tem lâmpada: a luz vai no alto do poste, não na ponta do fio.
- **Acender iguais**: acende todas as peças do mesmo modelo (todos os postes da rua de uma vez).
- **Escolher ponto**: você decide de onde a luz sai. Clique no botão e depois no lugar exato da peça (qualquer peça,
  até uma parede ou uma pessoa). A luz fica presa naquele ponto. Shift+clique põe mais pontos na mesma peça;
  botão direito ou Esc sai. Se a peça já estava acesa, só o lugar muda (a cor e a força ficam).
  A IA faz o mesmo com `acender {id, ponto: [x,y,z]}` (lugar na cena) e `somar: true` para mais pontos.
- **No painel Peça (à direita), parte Luz**: os mesmos botões (Acender, Escolher ponto, Tirar luz) e os ajustes da luz
  da peça escolhida: ligada, cor, força, até onde chega, para onde vai (todo lado, o chão, a frente) e o **Lugar da
  lâmpada** em números (X, Y, altura a partir do pé da peça). Arraste os números para levar a bolinha acesa para onde
  quiser, inclusive para dentro de um globo. "Bolinha acesa" muda o tamanho do brilho (0 tira a bolinha).
- **Desligar / Ligar**: apaga sem tirar a luz da peça. **Tirar luz** remove.
- **No painel Peça (à direita), parte Luz**: os mesmos botões e os ajustes da luz da peça escolhida. Em **Lugar da
  lâmpada**, arraste os números (X, Y, altura) para levar a bolinha acesa para onde quiser, até para dentro de um globo.
  Também dá para trocar a cor, a força, o alcance, para onde a luz vai e o tamanho da bolinha.
- **Luz solta**: para luz que não é de uma peça (loja por dentro, cobertura do posto, celular no rosto).

O jeito da luz sai do nome e da altura do modelo: poste (foco para baixo, quente), poste de luz branca, abajur ou
lanterna (para todo lado), fogueira, tocha e vela (laranja, tremendo), neon, tela, janela e faróis de carro (dois focos
para a frente). De dia a luz quase não aparece: escolha um clima de noite. Só as 8 primeiras luzes fazem sombra, para
não pesar. Pela IA: `acender {id | ids | modelo, como}`. Com várias peças escolhidas, a parte **Luz** do painel
da direita (acender, tirar, cor, força, ligar) vale para todas, não só para a principal. A luz fica em `peca.luz` e vai para o Blender com a bolinha.

Tudo isso fica guardado na cena (`mundo.clima`, `mundo.luzes`, `mundo.nevoas`) e **vai para o Blender**: sol e céu do clima,
luzes de ponto e foco, chuva animada, névoa em volume e materiais molhados com reflexo. Enquanto a cena tiver clima, os sóis que
já estavam no arquivo do Blender ficam escondidos; tirando o clima (voltar para Dia), eles voltam.

Pela IA: `clima`, `luz` e `nevoa`.

## Planos (direção)

Botão **Planos** na barra de cima. Cada plano é a ficha "o que fazer nesta cena":

- **Título, duração, locação, o que acontece, fala.**
- **Linha do tempo**: ▶ toca, ⏮ volta, e o controle deslizante vai a qualquer instante.
  **pela câmera (9:16)** mostra o quadro do vídeo, com a faixa da legenda marcada.
- **Câmera**: lente (mm) e "na mão" (tremor). Para gravar uma posição: desligue "pela câmera", enquadre com o mouse,
  ponha o tempo no segundo certo e clique **Gravar a vista**. Entre duas posições a câmera vai suave (grua, push-in,
  travelling). **ir** leva a câmera livre para uma posição gravada, para ajustar.
- **Quem faz o quê**: para cada personagem, de que segundo a que segundo, a animação (Walk, Run, Idle), uma pose por cima
  (ex.: mão dada enquanto anda) e a **trilha**: clique **desenhar** e depois no chão, um ponto por clique;
  botão direito ou Enter termina. O passo da caminhada acompanha a velocidade (1,4 m por passo andando, 2,6 correndo).
- **Efeitos** (iguais na foto do Criador e no render do Blender; "+" grava uma chave no segundo atual):
  - **Céu branco**: 0 = céu de sempre, 1 = branco ofuscante (no Blender também clareia a luz do céu).
  - **Exposição**: em stops, como no Blender; subir até 7 = o branco engole a tela.
  - **Foco (m)**: distância do que fica nítido; o resto borra. **Abertura f/** menor borra mais (1,4 borra muito).
  - **+ fumaça**: bolinhas cinza subindo e crescendo de um ponto (x, y, z), entre dois segundos.
  - **Multidão corre**: quem veio andando do Blender larga o que fazia e corre para o lado do giro (90° = leste).
- **Falta fazer** (lista com caixinhas) e **Pedido para a IA**.
- **Resumo do plano**: o programa escreve em português como o plano se desenrola.
- **Conferir este plano / Conferir tudo**: rosto fora do quadro ou na área da legenda, fala maior que o plano,
  trilha rápida demais para andar, câmera dentro de um objeto, personagem flutuando, arquivo sumido, o que falta fazer,
  e peças que andam sozinhas no Blender (multidão, carros) e caem no quadro.

### Coisas no chão (capim, pedrinhas e folhas)

Na aba **Cenário e clima**, grupo **Coisas no chão**, há três controles: **Capim**, **Pedrinhas** e **Folhas**. Um bom
começo é 60 %, 50 % e 40 %; no outono, folhas em 100 %.

- Cada coisa nasce sozinha no lugar certo, pela cor do terreno: capim na grama (em manchas, com a cor dela), pedrinhas na
  terra e na **beira da rua**, folhas quase em todo lugar. Nada nasce debaixo de casa, calçada, água ou neve.
- O capim **balança** no vento do clima. A neve no chão vai cobrindo tudo.
- Não são peças: não aparecem na lista, não pesam no arquivo e não dá para clicar nelas. Só aparecem em cima de
  **terreno**. Para mato alto, arbusto e pedra grande, use peças do catálogo.
- Vão para o Blender iguais, nos mesmos lugares, até uns 45 m em volta das câmeras dos planos.

### Áreas do chão (chão limpo, mato alto, campo de milho...)

Na aba **Cenário e clima**, botão **Áreas**: pedaços do terreno com as suas próprias quantidades. Fora das áreas valem os
três controles da faixa.

1. Escolha um jeito: **Sem nada**, Grama cheia, Mato alto, Chão de folhas, Cascalho, **Milho**, Milho seco, Trigo,
   Girassóis ou Flores.
2. Clique no chão marcando o contorno. **Dois cantos** já fazem um retângulo; com mais pontos, a forma que quiser.
   Backspace volta um ponto, **botão direito ou Enter** termina, Esc cancela.
3. Clique no nome da área na lista para ajustar: capim (até 200 %) e altura dele, pedrinhas, folhas, plantação, o quanto o
   campo é **cheio**, **altura das plantas** e **rumo das fileiras**. Dá para desenhar o contorno de novo sem perder os ajustes.

- Onde duas áreas se cruzam, vale a **última**: um caminho no meio do milho é uma área "Sem nada" por cima dele.
- Não nasce no asfalto, na água nem embaixo de peças. Árvores que já estavam lá continuam: apague as que sobrarem.
- As plantas balançam no vento e vão para o Blender iguais. Elas não desviam de quem passa: para o carro ou a pessoa
  atravessar, faça um caminho "Sem nada".
- Na IA: `area_do_chao`. Os modelos das plantas saem de `conversores/plantas_do_chao.py`.

### Carro andando (sensação de velocidade)

1. Ponha o carro e dê a ele uma **ação** com trilha no plano (Planos › Quem faz o quê; os carros aparecem na lista junto
   com os personagens). Ele dirige pela trilha no tempo da ação, como um carro de verdade (contas do Crucible):
   - a trilha vira uma **curva suave** que passa pelos pontos (sem quinas);
   - ele **acelera e freia**: se a ação começa no início do plano, já entra andando; se começa depois, sai do parado; se
     acaba antes do fim do plano, freia até parar; se vai até o fim, sai andando. Nas curvas diminui um pouco;
   - as **quatro rodas ficam no chão**: o Criador mede o terreno debaixo de cada lado do carro, na curva que ele faz, e o
     carro inclina com a rua (subida, descida e rua caída para o lado);
   - só a **carroceria** balança por cima das rodas (afunda ao acelerar e frear, inclina na curva, no máximo uns 2°);
   - as **rodas da frente viram** com a curva.
   - **luz de freio**: acende sozinha quando ele freia e enquanto espera parado. Com os **faróis** ligados (Acender), a
     lanterna vermelha fica acesa fraca o tempo todo. O Criador acha as lanternas pintadas no modelo; se o carro não tem,
     põe duas atrás;
   - **de ré**: marque "de ré" na ação (na IA: `acao` com `re=true`). O carro faz a trilha com a traseira na frente, as
     rodas giram para trás e a **luz branca** acende meio segundo antes. Para uma manobra, faça duas ações: uma para a
     frente que acaba antes do fim do plano e, depois dela, outra de ré, com a trilha começando onde o carro parou;
   - **água nas rodas**: com poças no clima, a roda que passa numa poça **espirra água** para os lados; na rua molhada e
     acima de uns 15 km/h, fica uma névoa atrás dos pneus.
2. As **rodas giram** sozinhas conforme a distância andada (nos carros do catálogo que têm rodas separadas, que são a
   maioria; a de dentro da curva gira menos) e o carro **sacoleja** de leve quando anda. Num terreno, o Criador mede o chão a cada metro da trilha: o
   carro (e quem anda a pé) fica **colado no chão** e o carro **inclina na ladeira**. Se mudar a trilha ou o terreno,
   ele mede de novo sozinho.
   **Chão mole:** na aba **Cenário › Chão**, o controle **Firmeza** (ícone de pegadas) vai de 0 a 100 %. Sem nada
   escolhido ele muda o terreno; com peças escolhidas, muda elas. Em 100 % nada afunda; abaixo disso, quem anda por cima
   afunda (100 % − firmeza)² × a própria altura: 80 % é neve fofa (a van afunda ~7 cm), 50 % é lama funda (~46 cm),
   0 % atravessa o chão. O Blender recebe o mesmo.
3. Em **Câmera › Seguir**, escolha o carro: as posições gravadas da câmera passam a ser em volta dele e a câmera vai junto.
   O carro fica no quadro e o **mundo passa em volta**. **vira junto** prende a câmera no carro também nas curvas.
   Para gravar uma posição, enquadre o carro com a câmera livre e clique **Gravar a vista**: ela fica guardada em volta dele.
4. Em **Efeitos › Borrão de movimento**, suba para 0,5 a 1: o fundo que passa rápido borra, como num filme.

Funciona igual no render do Blender. O jeito de dirigir (e a ideia de dobrar as plantas no sombreador) vem do Crucible
(codepawl/crucible, licença MIT, em `licencas/crucible-MIT.txt`), refeitos para o Criador e para a ponte. Dica: estrada comprida com postes e árvores em fileira dos lados (`fileira`) dá mais
coisa passando, e mais sensação de velocidade.

### Assistir: o vídeo dos planos

**Direção › Assistir** (ou o botão **Assistir** na janela Planos) abre uma faixa fixa embaixo e passa **todos os
planos em sequência**, pela câmera de cada um, como se fosse o vídeo pronto. Não é uma gravação: é a cena de agora,
então o que você ou a IA mudar aparece na hora, mesmo com o vídeo tocando. Enquanto ele está aberto, a grade, as
trilhas e as caixas de seleção ficam escondidas, para a imagem ficar igual à do vídeo.

Na faixa:

- **em cima**: o plano que está passando (número e título); no meio **⏮ ▶ ⏭** (a tecla espaço também toca e pausa) e
  o tempo no vídeo inteiro; à direita **repetir**, **pela câmera** (desligue para olhar em volta com a câmera livre no
  mesmo momento), **Nota aqui** e o **X** que fecha;
- a **fala** do plano, como legenda;
- a **linha do tempo** com todos os planos lado a lado (o atual em azul): clique ou arraste para ir a qualquer momento;
  as bolinhas amarelas são notas abertas (passe o mouse para ler);
- os **planos em miniatura**, com foto: clique vai para o plano, dois cliques abrem a ficha dele em Planos, e o número
  amarelo é quantas notas abertas ele tem. O cartão **+ Plano** cria um plano novo com a vista atual da câmera livre.
  As fotos saem sozinhas enquanto o vídeo passa (na primeira vez, assista uma vez inteira) e são refeitas quando o
  plano muda;
- à direita, as **notas do plano** que está passando.

**Notas para a IA.** Viu algo errado? Clique **Nota aqui**: o vídeo pausa e a nota guarda o plano e o segundo exato.
Escreva e aperte Enter. O botão do segundo (ex.: **1,5 s**) volta àquele momento; a caixinha marca como resolvida.

A IA lê as notas com `notas_planos`: vai ao momento (`ver_plano {plano, t}` + foto), corrige e responde. A nota fica
riscada e a resposta aparece em azul embaixo ("IA: ..."). Assim você assiste, anota, pede para a IA corrigir e assiste
de novo.

A multidão e os carros da Yala **andam no Criador** como no Blender. Se ela mudar a animação no Blender, use
**Blender → Atualizar do Blender (sem perder o que fiz)**. Uma pessoa da multidão também pode ganhar ação no plano
(parar, olhar os braços, esbarrar); no Blender isso só muda os quadros daquele plano.
Para subir ou descer (escada do metrô), a trilha aceita altura: `[[x, y, z], ...]`.

No **Blender**, cada plano vira um trecho da linha do tempo (o 001 começa no quadro 1, o próximo logo depois),
com a câmera `Cam_Plano_<id>` trocada por marcador, os personagens andando nas trilhas (faixas NLA de Walk/Run no ritmo
do passo) e a pose por cima numa faixa "Criador_Pose". Em **Mandar para o Blender**, marque
**Renderizar começo, meio e fim de cada plano** para receber uma folha com os quadros renderizados pelo Blender.

A IA usa `planos`, `criar_plano`, `editar_plano`, `camera_plano` (também foco e abertura), `efeitos_plano`
(céu, exposição, fumaça, multidão), `acao`, `ver_plano`, `resumo_plano` e `conferir`;
a `foto` sai em 9:16 quando o plano está aberto pela câmera, igual ao render.

### Cenas portáteis (abrir em outro computador)

O `.cena` não guarda o caminho do disco de quem fez a cena. Cada modelo, personagem, acessório, som e fala que está
numa pasta conhecida vai como `{nome}/resto`, por exemplo `{meus-modelos}/terrenos/serra.glb` ou
`{polyfork}/prop/tall-pine-tree.glb`. Ao abrir, cada nome vira a pasta DESTE computador, a do `config.json`:

| nome | pasta (config.json) |
|---|---|
| `{projeto}` | a pasta do Criador de Cena 3D |
| `{meus-modelos}` | `pastas_meus_modelos` (a primeira; as outras são `{meus-modelos-2}`...) |
| `{polyfork}` | `pasta_polyfork` |
| `{kits}` | `pasta_kits` |
| `{personagens}` | `pasta_personagens_prontos` |
| `{cache-blender}`, `{cache-conversoes}` | as pastas de cache |
| `{cenarios}`, `{cenas}`, `{render}` | biblioteca de cenários, cenas e vídeos |
| `{cena}` | a pasta do próprio `.cena` (ex.: sons guardados ao lado da cena) |

Vale a pasta mais funda: um arquivo em `meus-modelos` vira `{meus-modelos}/...`, não `{projeto}/meus-modelos/...`.
Arquivos fora dessas pastas continuam com o caminho completo.

Cenas antigas, com `D:\...`, continuam abrindo. Se o arquivo não existe neste computador, o Criador procura a mesma
pasta conhecida dentro do caminho (`...\meus-modelos\terrenos\x.glb`) e usa a daqui. Ao salvar de novo, a cena já
fica portátil. Dentro do programa nada muda: só o arquivo `.cena`.

O Blender lê o `.cena` direto (`criador_ponte.py`, função `ler_cena`) e acha as mesmas pastas no `config.json` do
projeto. Para levar uma cena a outro computador, leve junto os modelos que ela usa: os seus ficam em `meus-modelos`,
e os do Polyfork vêm do pacote Polyfork.

### Gravar o vídeo direto no Criador (sem o Blender)

Aba **Direção**, grupo **Vídeo**:
- **formato** (ao lado): **9:16** em pé (celular: Reels, TikTok, Shorts), **16:9** deitado (YouTube) ou
  **9:16 + 16:9**, os dois de uma vez na mesma gravação: duas câmeras seguem a câmera do plano no mesmo quadro,
  então os dois vídeos saem iguais no tempo. A lente vale na altura: o 16:9 mostra a mesma altura e mais dos lados.
  O 16:9 ganha `-16x9` no nome (`plano-001-16x9.mp4`, `<cena>-16x9.mp4`). Pela IA: `gravar_video {formato: "os_dois"}`.
- **Gravar vídeo**: grava todos os planos em 1080×1920 (ou 1920×1080), quadro a quadro pela câmera de cada plano, no fps da cena.
  Sai igual ao que a janela e a `foto` mostram (clima, luzes, efeitos, multidão, rostos e movimentos), sem a interface
  nem as guias. Um MP4 por plano (`plano-001.mp4`...) e um com todos juntos (`<cena>.mp4`).
- **Rascunho**: o mesmo na metade do tamanho (540×960 / 960×540), para conferir rápido.
- **Pasta**: abre `saida-render/<cena>`. Gravar de novo substitui os arquivos.

A imagem (na janela, na `foto` e no vídeo) tem luz e sombra caprichadas:
- **Sombras do sol** mais nítidas perto da câmera e com borda suave.
- **Sombra de contato**: pés, rodas e objetos encostados ficam presos no chão.
- **Cantos escurecidos** (oclusão de ambiente): frestas, encontro de paredes, debaixo de toldos e portas de aço.
- **Luz do céu**: a luz do ambiente vem mais de cima, com um toque da cor do céu, e menos de baixo. Rostos e
  volumes ganham forma (nariz, queixo, dobras). A força e a cor continuam as do clima.
- **Bordas lisas** (SMAA).
Cada cena guarda o seu ajuste, na janela **Clima e luzes**, parte **Imagem (luz e sombra)** (volta com Ctrl+Z):
- **Claridade nas sombras** (padrão 130%): clareia o que não pega sol (rostos de lado, interiores, debaixo de toldos).
- **Cantos escuros** (padrão médios): de "sem" a "fortes".
- **Luz vem do céu** (padrão 80%): 0% = luz chapada, igual de todo lado; 100% = toda de cima, com mais volume.
- **Sombra de contato**: liga e desliga. **Voltar ao padrão** desfaz tudo.
- **Brilho das luzes**: halo em volta de postes, faróis e neon. "Sozinho" liga só em clima escuro; de dia fica
  desligado, porque acinzenta o céu branco.
- **Reflexo no molhado** (experimental, desligado): o chão molhado espelha a cena. Ainda não presta: de dia
  as sombras do sol somem e a imagem lava; de noite as cores mudam e quase não reflete. Fica para depois.
- **Janela leve**: se a janela ficar lenta, ela perde os efeitos pesados; a foto e o vídeo continuam com tudo.
  (Medido sem limite de quadros: 150 quadros/s antes, 137 com tudo ligado na cena de 708 peças. Não pesou.)
A IA ajusta sozinha com `imagem {claridade, cantos, luz_do_ceu, contato}` quando acha que precisa (rosto escuro,
imagem chapada, cena de suspense) e confere com `foto`. Para a cena inteira mais clara ou escura, continua valendo
**Claridade da foto** (exposição) do clima. O Blender não usa esse ajuste.
Se a janela ficar pesada, `imagem_caprichada: false` em `config.json` volta à imagem de antes.

**Sons** (botão no grupo Vídeo) abre a janela **Sons do vídeo**:
- **➕ Música…**: vale para o vídeo inteiro. Nasce baixa (35%), repetindo se for curta, entrando em 0,5 s e saindo
  em 1,5 s no fim do vídeo.
- **➕ Efeito…** (porta, passo, trovão): abra o plano e pare no segundo certo; o efeito fica preso ali e vai junto
  se o plano mudar de lugar.
- Na lista: onde (vídeo inteiro ou plano), segundo em que começa, volume, repetir, apagar. Volta com Ctrl+Z.
A janela do Criador não toca som: grave um **Rascunho** para ouvir. Pela IA: `som {arquivo, tipo, plano, de, volume...}`.

**Legenda** (caixinha ao lado): escreve a fala da ficha de cada plano embaixo, na imagem, enquanto a voz toca
(sem som de fala, o plano inteiro). Texto comprido vai em pedaços. Pela IA: `gravar_video {legenda: true}`.

Enquanto grava, o botão vira **Parar** e aparece a barra com o tempo que falta. Na Avenida viva (7 planos, 28 s)
levou uns 20 s. A imagem é a do Criador (tempo real), não a do Cycles: luz rebatida, reflexos e materiais
que só existem no `.blend` continuam sendo coisa do Blender. As falas dos planos (`fala`) entram no vídeo no segundo de cada uma, junto com a boca mexendo; planos sem fala ficam em silêncio. Se um arquivo de som sumiu, o vídeo sai sem ele e o aviso aparece no fim.
Pela IA: `gravar_video {planos?, escala?, juntar?}`, depois `gravar_video {situacao: true}` (ou `parar: true`).

## Abrir qualquer 3D

No catálogo, **Importar arquivo 3D…** (ou ponha os arquivos na pasta `meus-modelos`, aba **Meus**):

| Formato | Como entra |
|---|---|
| GLB, glTF | direto |
| FBX, OBJ, PLY, STL, USD (usd, usda, usdc, usdz), Alembic (.abc), .blend | o Blender converte para GLB na primeira vez que você usa |
| .skp (SketchUp) | o Blender converte, usando a extensão **OpenSKP Import/Export** (já instalada no Blender 5.3; sem ela o Criador avisa que falta instalar). Componentes e grupos viram malha comum |
| .bbmodel (Blockbench) | cubos, grupos girados, faces com UV e as texturas que vêm dentro do arquivo |

Os convertidos ficam em `cache-conversoes` e só são refeitos se o arquivo mudar.
Ao converter, o Criador mede o tamanho e avisa quando parece estar em milímetros (comum em STL): use escala 0,001.
OBJ e STL não guardam cor por vértice, então os modelos do Polyfork chegam brancos nesses formatos.
O Collada (.dae) não entra: o Blender 5 não lê mais esse formato.
Exemplos de cada formato estão em `meus-modelos/exemplos`.

Em `meus-modelos/new-era` estão 89 móveis do **3D New Era AI** (licença MIT ou Apache-2.0, avisos na pasta): casa e
arquitetura no tamanho real (camas, sofás, mesas, cozinha, banheiro, portas, janelas, escada, piscina, carro, árvore),
gerados pelo código do catálogo deles, mais a poltrona Win e a cadeira Ares com textura de foto. `indice.json` traz o
nome, a categoria e o tamanho de cada um.

### Modelos com botões (Polyfork)

Todo modelo do Polyfork é um programa. Clique numa peça e, em **Botões do modelo**, clique **Mostrar os botões**.
Aparecem as escolhas do próprio modelo (cor, estação, portas abertas, teto levantado, desgaste…) e os "prontos".
Escolha e clique **Aplicar**: o modelo é gerado de novo só para aquela peça. **Voltar ao original** desfaz.

Por segurança, o modelo JS roda no Node numa caixa fechada: só lê a pasta `conversores`, só grava no cache dela,
não abre outros programas e não usa a internet. O modelo é baixado só de `polyfork.dev/cdn/`.
A licença do Polyfork permite usar e modificar os modelos no seu projeto; não permite revender o arquivo como asset.

A IA usa `formatos`, `importar_arquivo`, `botoes_modelo` e `aplicar_botoes`.

## Criar um modelo novo com a IA (sand3d)

Quando falta um objeto no catálogo (uma banca de jornal, um ponto de ônibus, um carrinho de pipoca), peça para a IA
**modelar**. Ela escreve um programa curto em [sand3d](https://github.com/Sandflow-ai/sand3d) — uma biblioteca feita
para IA descrever objetos 3D peça por peça ("caixa", "furo", "arredondar a borda de cima", "porta com dobradiça") —
e o Blender transforma em modelo:

1. a IA lê o vocabulário (`guia_modelar`) e escreve o programa;
2. `modelar_3d` roda o programa no Blender (sem abrir janela), faz o GLB em metros e tira uma foto;
3. o modelo entra no catálogo, aba **Meus**, com a foto como miniatura (arquivos em `meus-modelos/criados-com-ia`);
4. a IA põe na cena com `por`, como qualquer outro modelo.

Se o programa tiver erro, a resposta diz a linha e o que a sand3d esperava (ex.: os nomes das bordas que existem).
Para ajustar ("mais alta", "verde"), a IA pega o programa de volta com `programa_do_modelo`, muda e manda de novo
**com o mesmo nome**: as peças da cena passam sozinhas para a versão nova. As versões antigas ficam guardadas
(`nome--assinatura.glb`, `.py` e `.png`); o catálogo mostra só a mais nova.

### Modelar você mesmo (aba Construir → Modelar)

O botão **Modelar** (ícone de cubo, grupo "Modelos") abre uma janela com o programa do modelo à esquerda e a foto
à direita:

- **Nome**: com o mesmo nome de um modelo seu, as peças da cena passam para a versão nova ao fazer de novo.
- **Começar de**: um programa em branco (um caixote, em metros), um dos **seus modelos** (abre o programa dele)
  ou um **exemplo da sand3d** (luminária, cadeira, portão... estes estão em milímetros).
- Mude números e textos no programa e clique em **Fazer** (ou Ctrl+Enter). O Blender monta por trás; em alguns
  segundos aparece a foto, o tamanho em metros e os triângulos. Se der erro, a janela mostra a linha e o motivo.
- **Pôr na cena**: o modelo segue o mouse; clique no chão para colocar.

A IA e você usam o mesmo caminho: o que a IA fez com `modelar_3d` aparece em "Começar de → Meus modelos".

Para combinar com o Meio-Dia, a IA segue as regras de `blender/vendor/sand3d-docs/criador.md`: frente para -Y,
low poly (`s3d.facets(8)`), cores chapadas, medidas reais.

A sand3d (Apache-2.0) está copiada, sem mudanças, em `blender/vendor/sand3d`, com a licença ao lado; não precisa
instalar nada, ela usa o Blender que você já tem. O programa roda dentro do Blender no seu computador, como os
conversores — só a IA ligada ao Criador (endereço local) pode pedir.

## Receitas de objetos (botão **Receitas**, grupo "Modelos")

Um objeto descrito em texto: uma lista de peças simples com medidas em metros (caixa, cilindro, cone, esfera, rosca,
torno, extrusão, corpo de carro, tubo, plano, terreno) e um kit de arquitetura (torre, telhado, fachada com janelas,
água-furtada, ameias, contraforte, casca). O Criador confere a receita, monta o modelo na hora, **sem o Blender**,
e ele cai na aba **Meus** do catálogo. É o formato `construct-scene` do
[Construct](https://github.com/rtmandreyev/construct), reescrito em Rust dentro do Criador: as receitas do Construct
(castelo, farol, Porsche, Sagrada Família...) abrem aqui.

- A janela tem as receitas guardadas à esquerda, o texto no meio e o resultado à direita (tamanho, peças,
  triângulos, ou cada problema com onde está e como consertar).
- **Conferir e montar** (Ctrl+Enter) guarda a receita e monta. Se a receita mudar, as peças da cena feitas com ela
  passam para a versão nova sozinhas.
- **Pôr na cena**: o modelo segue o mouse; clique no chão.
- **Aberto para o que vier**: um `.json` posto em `meus-modelos/receitas` vira modelo ao abrir o Criador, sem mexer
  no programa. Os modelos ficam em `meus-modelos/construidos`.
- Cores e materiais: `"look": {"color": "#rrggbb", "finish": "wood"}` em cada peça. Os acabamentos são paint,
  brushed, chrome, wood, rubber, plastic, glass, light, stone, fabric e metal; `glow` acima de 0,5 faz a peça brilhar.
  O campo `materials` pinta várias peças de uma vez pelo nome (`"roda-*"`). Peça com nome de vidro (janela,
  para-brisa) vira vidro; pneu vira borracha. As janelas das fachadas e das torres saem de vidro escuro.
- A IA usa `receita_formato` (como escrever), `construir` (confere, monta e, com x e y, põe na cena) e `receitas`
  (lista, ou devolve uma para mudar).
- **Movimentos:** o que não para (`motion`: hélice girando, pêndulo balançando, boia subindo e descendo) toca
  sozinho na cena, no relógio do plano quando há um (a gravação sai igual toda vez). O que abre uma vez
  (`articulations`: porta, tampa, gaveta, capô) tem o controle **Aberto** (0 a 1) no painel da peça e o `aberto`
  da ferramenta `mover`. Num plano, uma ação na peça com animação `abrir` ou `fechar` (ou `abrir:<id>` para uma
  só) abre a partir do "de"; com "até", estica a abertura até lá. O GLB leva as animações `open`, `open:<id>`
  e `idle`, iguais às do Construct, e abre assim no Blender e em outros programas.
- Ainda não: o `pulse` (piscar o brilho) fica parado; os pontinhos de poeira e brilho do Construct não entram no
  modelo sólido.

O que o Criador acrescenta ao formato (e o Construct não lê): `look.finish`, `look.metallic`, `look.roughness` e
`materials` dentro da receita; `role`, `certainty` e `stage` são opcionais aqui. O Construct é Apache-2.0; o aviso
de licença dele está em `criador/terceiros/construct/`.

## Blender (ida e volta)

Menu **Blender** na barra de cima:

- **Trazer uma cena do Blender…** escolha o `.blend` e depois a cena. Cada objeto vira uma peça no Criador
  (modelos repetidos são exportados uma vez só) e a cena abre sozinha. Câmeras, luzes, coleções, animações e
  esqueletos vão junto, guardados no `.cena`. Os modelos ficam no catálogo, aba **Do Blender**.
  Névoa e outros volumes ficam só no Blender (a lista deles vai em `blender.volumes_fora`).
  O arquivo do Blender **não é alterado**.
- **Mandar esta cena para o Blender…** monta a cena no Blender e salva num `.blend` **novo** em `saida-blender/`.
  Se a cena veio do Blender, usa o mesmo arquivo e a mesma cena como base:
  - objeto da Yala que você moveu → só muda de lugar (materiais e tudo o mais ficam iguais);
  - peça nova do catálogo → entra como instância, na coleção "Criador" (ou na coleção que você escrever na peça);
  - objeto da Yala que você apagou → **escondido** na coleção "Criador_Removidos", nunca apagado.
  Com "prévia" marcada, o Blender renderiza uma foto do mesmo ângulo da janela do Criador.
- **Abrir o último .blend no Blender** abre o arquivo gerado.

Tempos medidos: avenida do EP001 (735 objetos, 372 peças) vem em 5 s e volta em 4 s.

### Ao vivo

No Blender, aba **Criador**, botão **Ao vivo com o Criador** (com o Criador aberto). A partir daí:
- mexeu no Criador (mover, girar, tamanho, peça nova, apagar, Ctrl+Z) → aparece no Blender em até 1/4 de segundo;
- mexeu no Blender (mover, girar, escala de uma peça que veio do Criador) → aparece no Criador, e o Ctrl+Z do Criador desfaz;
- quem está arrastando ganha: o outro lado não puxa a peça de volta no meio do movimento.

A barra de cima do Criador mostra **● Blender ao vivo** quando a ligação está ativa.
O ao vivo mexe na cena aberta do Blender, mas não salva o arquivo (salve no Blender como sempre)
e não remonta os planos: para a linha do tempo dos planos, use **Mandar para o Blender**.

### Para a Yala, dentro do Blender

Instale `blender/criador_ponte.py` como add-on (Editar › Preferências › Add-ons › Instalar do disco).
Na Vista 3D, tecla **N**, aba **Criador**:
- **Importar .cena**: monta a cena do Criador na cena aberta.
- **Atualizar do Criador**: lê de novo o mesmo `.cena` depois que alguém mexeu no Criador.
- **Exportar para .cena**: manda a cena aberta para o Criador.

## Suas configurações (`criador/config.json`)

| Campo | O que é |
|---|---|
| `pasta_polyfork` | onde estão os modelos Polyfork |
| `ffmpeg_exe` | o ffmpeg: lê falas em mp3 e outros formatos e grava os vídeos dos planos |
| `catalogo_polyfork` | o índice `catalog.json` |
| `pastas_meus_modelos` | pastas com os seus GLB/glTF (aba "Meus") |
| `pasta_cenas` | onde as cenas são salvas |
| `grade` | tamanho da grade em metros |
| `giro_tecla_r` | quanto o R gira, em graus |
| `porta_mcp` | porta da IA (padrão 7878) |
| `salvar_sozinho` | salva sozinho depois de cada mudança |
| `cor_ceu`, `cor_chao` | cores da janela |
| `pasta_cenarios` | biblioteca de cenários prontos (.cena + foto) |
| `arquivo_poses` | a biblioteca de poses (`poses.json`) |
| `pasta_conversores` | o conversor dos modelos JS (`conversores`, com o three 0.180.0) |
| `node_exe` | o Node.js |
| `pasta_cache_conversoes` | os GLB convertidos de outros formatos |
| `arquivos_importados` | arquivos 3D avulsos que você importou |
| `blender_exe` | o programa do Blender |
| `script_ponte` | o add-on da ponte (`blender/criador_ponte.py`) |
| `pasta_blender_saida` | onde saem os `.blend` gerados |
| `pasta_render` | onde saem os vídeos gravados pelo Criador (`saida-render`) |
| `janela_leve` | a janela sem os efeitos pesados; foto e vídeo continuam caprichados (caixinha em Clima e luzes) |
| `imagem_caprichada` | luz e sombra caprichadas na janela, foto e vídeo (`false` = imagem de antes, mais leve) |
| `pasta_cache_blender` | modelos que vieram do Blender |

## O arquivo `.cena`

Texto JSON, com coordenadas iguais às do Blender (metros, Z para cima, giro em graus):

```json
{
  "formato": "criador-cena",
  "nome": "Avenida",
  "notas": "Plano 001: Kaio e Bia andando na calçada sul",
  "mundo": { "pecas": [
    { "id": "p1", "nome": "Banco", "modelo": "park-bench-1a2b3c",
      "arquivo": "D:\\Dev\\THEIR RETURN\\Estudo\\modelos-3d\\polyfork\\prop\\park-bench-1a2b3c.glb",
      "pos": [2.0, 0.0, 0.0], "giro": [0, 0, 90], "escala": 1.0, "colecao": "Avenida" }
  ]},
  "elenco": [], "planos": [], "blender": {}
}
```

`elenco`, `planos` e `blender` já existem no arquivo e serão preenchidos nas próximas fases.
Qualquer campo a mais que você ou a IA acrescentarem é mantido ao salvar.

## O que ficou resolvido (13/11/2026)

- **A multidão da Yala anda no Criador** igual ao Blender (antes ficava parada).
- **Os planos 004 a 007 do EP001 estão montados** na cena `mundo-meio-dia-Avenida_Viva.cena`, com os efeitos
  (fumaça, céu branco, multidão correndo, foco, branco engolindo a tela). O render do Blender bate com as fotos do Criador.
  Pequenas diferenças: o guarda-sol sai alaranjado no Blender e branco no Criador; o céu branco clareia um pouco menos
  no Criador.

## O que ainda não faz (próximas fases)

- Outros efeitos (chuva, fogo, partículas) ainda são feitos no Blender; anote em "Falta fazer".
- Não há troca de roupa entre corpos diferentes (cada corpo tem a própria roupa; dá para esconder partes e trocar cores).
- Câmeras e luzes do Blender vêm só como informação no `.cena` (a fase 4 vai mostrá-las e editá-las).
- Criar personagem, poses, mão e pé por arraste (fase 3).
- Planos, câmera 9:16 e checagem antes do render (fase 4).
- Abrir modelos JS, FBX, OBJ, .blend (fase 5).
- Miniaturas no catálogo (por enquanto, só o nome).
