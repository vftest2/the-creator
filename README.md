# The Creator

A desktop 3D scene builder where you and an AI assistant work on the same scene at the same time.

You place pieces on a grid, the way you would in a house-building game. An AI assistant connected over
[MCP](https://modelcontextprotocol.io) sees the same scene, places and moves pieces, poses characters, and takes
photos of the result to check its own work. When the scene is ready, it goes to Blender for rendering or to
Unreal Engine as a level.

![The Creator window: the catalogue on the left, the scene in the middle, the pieces in the scene on the right](docs/criador-janela.png)

| | |
|---|---|
| ![A forest road at night in the rain, with a street lamp](docs/noite-de-chuva.png) | ![A wizard's tower on a floating island](docs/torre-do-mago.png) |

![The same storm, as seen in The Creator and as rendered in Blender](docs/tempestade-criador-e-blender.png)

### In motion

| | | |
|---|---|---|
| ![A car braking and reversing in the rain, splashing through a puddle](docs/carro-na-chuva.gif) | ![A walk through a corn field, a wheat field and flowers](docs/campos.gif) | ![A car driving down a country road while the grass moves in the wind](docs/estrada-com-vento.gif) |
| Rain, puddles and a car that brakes and reverses | Ground areas: corn, wheat and flowers | Driving along a road, with wind in the grass |

![Different trees swaying in a strong wind](docs/vento-nas-arvores.gif)

> The project was first called *Criador de Cena 3D*, and the program, its folders and the code still use the
> Portuguese name `criador`. The interface and the user guide are in Brazilian Portuguese. Help with an English translation is welcome.

## Why

Building a scene by writing coordinates in a script means nobody sees the result until the render, and an AI
assistant writing that script works blind. Here the scene is one plain JSON file (`.cena`) that three sides read
and write live: the person in the 3D window, the assistant through MCP, and Blender through a bridge add-on.

## What it does

- **Build**: catalogue with search and thumbnails, grid snapping, pieces that settle on the ground or on what is
  below them, end-to-end snapping for walls and fences, stretch and repeat, groups, undo.
- **Terrain and weather**: sculpting, roads, lakes, ground areas with grass and stones, wind, rain, storms, fog,
  time of day and lights.
- **Characters**: recolouring, proportions, attachments, a pose library, and face and movement kits.
- **Direction**: shots with a brief, camera, actions along paths, vehicles that drive, speech, and video output
  through ffmpeg.
- **AI through MCP**: a local MCP server (HTTP, `127.0.0.1` only) with about 80 tools: read the project, search the
  catalogue, place, move, snap, stretch, group, pose, set the camera, take a photo, save.
- **Blender, both ways**: send the scene to Blender, bring a Blender scene back, or keep both in sync live.
- **Unreal Engine**: export a scene as GLB models, a height map and a `cena.json`, with an importer script that
  builds the level and the Landscape.
- **Open most 3D formats**: GLB and glTF directly; FBX, OBJ, PLY, STL, USD, Alembic, `.blend` and `.skp` converted
  by Blender; Blockbench `.bbmodel`; and Polyfork's procedural JavaScript models, run in a locked-down Node process.
- **Model with AI**: the assistant writes a short [sand3d](https://github.com/Sandflow-ai/sand3d) program and
  Blender turns it into a model.

## Requirements

| Needed for | Program |
|---|---|
| Running the program | A recent stable [Rust](https://rustup.rs) (developed with 1.99) |
| Format conversion, sand3d modelling, rendering | [Blender](https://www.blender.org) 5.x |
| Polyfork JavaScript models | [Node.js](https://nodejs.org) 24 or newer |
| Video output and non-WAV speech audio | [ffmpeg](https://ffmpeg.org) |

Only Rust is required to open the program and build a scene from GLB files. Development so far has been on
Windows; other systems are untested.

## Run

**Without compiling (Windows):** download `CriadorDeCena3D-<version>-windows-x64.zip` from the
[Releases](../../releases) page, unzip it anywhere and double-click `CriadorDeCena3D.exe`. The first run opens a copy
of an example scene (a valley with a lake, a road, a cabin and a campsite) built only from the demo models that come
in the zip, so there is something to look at and change right away.

**From source:**

```sh
cd criador
cargo run
```

The first build takes several minutes because it compiles Bevy. To build the Release zip yourself:
`powershell -ExecutionPolicy Bypass -File scripts\empacotar.ps1` (it writes `dist\CriadorDeCena3D-<version>-windows-x64.zip`).

On first run the program writes `criador/config.json` with default folders inside this repository. Edit it to
point at your Blender executable (`blender_exe`) and at your model folders. To keep data somewhere else, set the
`CRIADOR_RAIZ` environment variable to that folder.

### Models

A small **demo pack** is included in `demo/`: 53 low-poly Polyfork models (trees, rocks, houses, cars, street and
campsite props, two animals; 7 MB, CC BY 4.0, credits in `demo/CREDITOS.md`) and two example scenes,
`demo/cenas/vale-do-lago.cena` and `demo/cenas/rua-do-bairro.cena`. When the full Polyfork pack is not in
`modelos/polyfork/`, the program uses the demo pack, so a fresh clone opens with a working catalogue. The example
scenes also open with the full pack, because the models keep the same names and folders.

For more, the scenes in the pictures and GIFs above use free models from the projects below; go there to get them.

| Source | What it has | Licence | Where it goes |
|---|---|---|---|
| [Polyfork](https://polyfork.dev) ([catalogue on GitHub](https://github.com/lucas-martinic/polyfork-catalog)) | About 4,000 low-poly GLB models (buildings, props, vehicles, characters, animals, terrain) and 41 themed kits | [CC BY 4.0](https://polyfork.dev/licensing) | Models in `modelos/polyfork/`, the index at `modelos/polyfork-catalog/catalog.json` |
| [3D New Era AI](https://github.com/leandrodaf/3d-new-era-ai) | Furniture generated from code: chairs, tables, sofas, shelves and more | MIT or Apache 2.0 | Any folder inside `meus-modelos/` |

- Put any other GLB or glTF files of your own in `meus-modelos/`. They appear in the **Meus** tab.
- The ready-made Polyfork kits can be downloaded and assembled into scenes with
  `python conversores/kits_prontos.py baixar`, then `converter` and `cores` (see `LEIA-ME.md`).
- Please keep the credits each source asks for when you publish work made with their models.

For the Polyfork JavaScript models, install the converter dependency once:

```sh
cd conversores
npm install
```

## Connect an AI assistant

With the program open, the top bar shows the MCP address, by default `http://127.0.0.1:7878/mcp`. For Claude Code:

```sh
claude mcp add --transport http criador-de-cena http://127.0.0.1:7878/mcp
```

Then ask for something like *"Build a small square with four benches around a fountain and show me a photo."*
Any MCP client that speaks HTTP can connect. The server only accepts connections from the same computer.

## Repository layout

| Path | What it is |
|---|---|
| `criador/` | The program: Rust, [Bevy](https://bevyengine.org) and egui |
| `blender/` | The Blender bridge (`criador_ponte.py`) and the bundled sand3d library |
| `conversores/` | Node and Python converters for Polyfork models and kits |
| `unreal/` | The Unreal Engine importer |
| `poses.json` | The character pose library |
| `LEIA-ME.md` | The full user guide (Portuguese) |
| `CENARIOS.md` | How to assemble a place quickly; the assistant reads it through the `guia_cenarios` tool |

## Status

Early and changing quickly. The `.cena` format is versioned, but it may still change between versions. There is
no automated test suite beyond a few unit tests, and no packaged release yet.

Scenes are portable: a `.cena` file stores model, character and sound paths relative to known folders
(`{meus-modelos}/terrenos/x.glb`, `{polyfork}/prop/tree.glb`, `{projeto}/...`), and each computer resolves those
names through its own `config.json`. Older scenes with full paths (`D:\...`) still open, and The Creator repairs
paths whose file is missing by looking for the same folder name on this computer. A scene still needs the models it
uses: the example scenes in `demo/cenas/` use only the demo pack; the larger library of ready-made scenes needs the
full Polyfork pack and is not in the repository yet.

## Contributing

Issues and pull requests are welcome, in English or Portuguese. Code identifiers and comments are in Portuguese;
please keep to that inside existing files.

## Licence

Apache License 2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE).

Parts derive from [Construct](https://github.com/rtmandreyev/construct) (Apache 2.0), and the repository bundles
[sand3d](https://github.com/Sandflow-ai/sand3d) (Apache 2.0). The driving model follows
[Crucible](https://github.com/codepawl/crucible) (MIT). The picture above shows
[Polyfork](https://polyfork.dev) models (CC BY 4.0); the models themselves are not included.
