// Criador de Cena 3D — modelos em JS do Polyfork → GLB.
//
// O Criador roda este arquivo assim (permissões fechadas: só lê os conversores e o cache, só grava no cache, sem rede):
//   node --permission --allow-fs-read=<conversores> --allow-fs-read=<cache> --allow-fs-write=<cache> polyfork.mjs info  <modulo.mjs>
//   node --permission ... polyfork.mjs gerar <modulo.mjs> <saida.glb> '<json dos botões>'
//   node --permission ... polyfork.mjs lote  <lista.json>      (vários de uma vez: [{modulo, saida, botoes}])
//
// info  → imprime CRIADOR>{"params":..., "presets":...}
// gerar → monta createAsset(botões), exporta com o GLTFExporter do three e imprime CRIADOR>{"fim":"gerar", ...}

import { writeFileSync, readFileSync, existsSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
// Sem rede para o modelo: o porteiro recusa módulos de rede e as funções globais de rede somem.
import './porteiro.mjs';

for (const nome of ['fetch', 'WebSocket', 'EventSource', 'XMLHttpRequest']) {
  Object.defineProperty(globalThis, nome, {
    value: () => {
      throw new Error(`o modelo tentou usar ${nome}, que o Criador não permite`);
    },
    configurable: false,
    writable: false,
  });
}

// O GLTFExporter usa FileReader para montar o .glb; o Node não tem, então um mínimo resolve.
if (typeof globalThis.FileReader === 'undefined') {
  globalThis.FileReader = class {
    readAsArrayBuffer(blob) {
      blob.arrayBuffer().then((buf) => {
        this.result = buf;
        this.onload?.({ target: this });
        this.onloadend?.({ target: this });
      });
    }
    readAsDataURL(blob) {
      blob.arrayBuffer().then((buf) => {
        this.result = 'data:' + (blob.type || 'application/octet-stream') + ';base64,' + Buffer.from(buf).toString('base64');
        this.onload?.({ target: this });
        this.onloadend?.({ target: this });
      });
    }
  };
}

const avisar = (o) => console.log('CRIADOR>' + JSON.stringify(o));

async function principal() {
  const [cmd, modulo, saida, botoesJson] = process.argv.slice(2);
  if (!cmd || !modulo) throw new Error('uso: info <modulo.mjs> | gerar <modulo.mjs> <saida.glb> <json> | lote <lista.json>');
  if (cmd === 'lote') {
    // muitos modelos num processo só (os cenários dos kits pedem milhares de variações de cor)
    const THREE = await import('three');
    const { GLTFExporter } = await import('three/addons/exporters/GLTFExporter.js');
    const lista = JSON.parse(readFileSync(modulo, 'utf8'));
    let feitos = 0;
    let erros = 0;
    for (const item of lista) {
      try {
        if (!existsSync(item.saida)) {
          const mod = await import(pathToFileURL(item.modulo).href);
          const criar = mod.createAsset ?? mod.default;
          if (typeof criar !== 'function') throw new Error('o módulo não exporta createAsset()');
          const cena = new THREE.Scene();
          cena.add(criar(item.botoes ?? {}));
          cena.updateMatrixWorld(true);
          const glb = await new GLTFExporter().parseAsync(cena, { binary: true, onlyVisible: true });
          writeFileSync(item.saida, Buffer.from(glb));
        }
        feitos += 1;
      } catch (e) {
        erros += 1;
        avisar({ erro: String(e?.message ?? e), modulo: item.modulo });
      }
      if ((feitos + erros) % 100 === 0) avisar({ etapa: 'lote', feitos, erros, total: lista.length });
    }
    avisar({ fim: 'lote', feitos, erros, total: lista.length });
    return;
  }
  const m = await import(pathToFileURL(modulo).href);

  if (cmd === 'info') {
    avisar({ fim: 'info', params: m.params ?? {}, presets: m.presets ?? {}, partes: Object.keys(m.rig ?? {}) });
    return;
  }
  if (cmd !== 'gerar') throw new Error('comando desconhecido: ' + cmd);

  const THREE = await import('three');
  const { GLTFExporter } = await import('three/addons/exporters/GLTFExporter.js');
  const botoes = botoesJson ? JSON.parse(botoesJson) : {};
  const criar = m.createAsset ?? m.default;
  if (typeof criar !== 'function') throw new Error('o módulo não exporta createAsset()');
  const objeto = criar(botoes);
  const cena = new THREE.Scene();
  cena.add(objeto);
  cena.updateMatrixWorld(true);
  const exportador = new GLTFExporter();
  const glb = await exportador.parseAsync(cena, { binary: true, onlyVisible: true });
  writeFileSync(saida, Buffer.from(glb));
  let triangulos = 0;
  objeto.traverse((o) => {
    if (o.isMesh && o.geometry) {
      const g = o.geometry;
      triangulos += (g.index ? g.index.count : g.attributes.position.count) / 3;
    }
  });
  avisar({ fim: 'gerar', saida, botoes, triangulos: Math.round(triangulos) });
}

principal().catch((e) => {
  avisar({ erro: String(e?.message ?? e) });
  process.exit(1);
});
