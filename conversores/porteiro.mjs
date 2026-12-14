// Porteiro: recusa que o modelo JS carregue módulos de rede, de processos ou de threads.
// (O "--permission" do Node 24 bloqueia arquivos e programas, mas não a rede.)
// Usa module.registerHooks, que roda na mesma thread (o --permission bloqueia threads extras).
import { registerHooks } from 'node:module';

const PROIBIDOS = new Set([
  'http', 'https', 'http2', 'net', 'tls', 'dgram', 'dns', 'child_process', 'worker_threads', 'cluster', 'inspector',
]);

registerHooks({
  resolve(especificador, contexto, proximo) {
    const nome = especificador.replace(/^node:/, '').split('/')[0];
    if (PROIBIDOS.has(nome)) {
      throw new Error(`o modelo tentou usar "${especificador}", que o Criador não permite`);
    }
    if (/^(https?|data):/.test(especificador)) {
      throw new Error(`o modelo tentou carregar código de fora: ${especificador}`);
    }
    return proximo(especificador, contexto);
  },
});
