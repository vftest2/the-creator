# Bibliotecas de terceiros

## sand3d 1.6.3

- Origem: https://github.com/Sandflow-ai/sand3d (Sandflow), cópia de `src/sand3d` sem mudanças.
- Licença: Apache-2.0, texto completo em `sand3d-LICENSE`.
- `sand3d-docs/`: `api.md` e `guidelines.md` (as regras e o vocabulário que a IA lê pela ferramenta
  `guia_modelar`) e os programas de exemplo (`exemplos/`), também sem mudanças.
- `sand3d-docs/criador.md` é nosso: como usar a sand3d dentro do Criador de Cena.
- Usada só pelo comando `modelar` da ponte (`blender/criador_ponte.py`), dentro do Blender: precisa só do
  `bpy` do próprio Blender, nada para instalar.

Para atualizar: trocar a pasta `sand3d` e os arquivos de `sand3d-docs` (menos `criador.md`) pelos da versão nova
e rodar um modelo de teste pela ferramenta `modelar_3d`.
