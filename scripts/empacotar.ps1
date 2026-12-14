# Monta o zip para a aba Releases do GitHub: o executável pronto (sem precisar compilar), a ponte do Blender,
# os conversores, as poses, o pacote de demonstração (53 modelos + 2 cenas) e os textos.
#
#   powershell -ExecutionPolicy Bypass -File scripts\empacotar.ps1
#
# Compila com `cargo build --release` (se o executável ainda não existir ou estiver velho) e grava
# dist\CriadorDeCena3D-<versão>-windows-x64.zip. Nada é publicado: subir o zip na Release é com você.

$ErrorActionPreference = 'Stop'
$raiz = Split-Path -Parent $PSScriptRoot
Set-Location $raiz

$versao = (Select-String -Path 'criador\Cargo.toml' -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
$nome = "CriadorDeCena3D-$versao-windows-x64"
$exe = 'criador\target\release\criador_cena.exe'

# compila se faltar o executável ou se algum código for mais novo que ele
$velho = -not (Test-Path $exe)
if (-not $velho) {
    $quando = (Get-Item $exe).LastWriteTime
    $velho = @(Get-ChildItem 'criador\src' -Recurse -File | Where-Object { $_.LastWriteTime -gt $quando }).Count -gt 0
}
if ($velho) {
    Push-Location criador
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw 'a compilação falhou' }
    Pop-Location
}

$saida = Join-Path $raiz "dist\$nome"
if (Test-Path $saida) { Remove-Item $saida -Recurse -Force }
New-Item -ItemType Directory -Force $saida | Out-Null

Copy-Item $exe (Join-Path $saida 'CriadorDeCena3D.exe')
# só os arquivos do repositório nessas pastas (sem node_modules, caches, __pycache__)
foreach ($pasta in @('blender', 'conversores')) {
    foreach ($f in (git ls-files $pasta)) {
        $destino = Join-Path $saida $f
        New-Item -ItemType Directory -Force (Split-Path -Parent $destino) | Out-Null
        Copy-Item $f $destino
    }
}
Copy-Item 'demo' (Join-Path $saida 'demo') -Recurse
foreach ($f in @('poses.json', 'README.md', 'LEIA-ME.md', 'CENARIOS.md', 'LICENSE', 'NOTICE')) {
    if (Test-Path $f) { Copy-Item $f $saida }
}

@"
Criador de Cena 3D $versao (Windows 64 bits)

1. De dois cliques em CriadorDeCena3D.exe.
   Na primeira vez abre a cena de exemplo "Vale do lago" (uma copia, na pasta cenas\).
   A outra cena de exemplo fica em demo\cenas\rua-do-bairro.cena (Inicio > Abrir).
2. O config.json e criado ao lado do programa na primeira vez. Os 53 modelos de demonstracao
   ficam em demo\modelos (Polyfork, CC BY 4.0, veja demo\CREDITOS.md).
3. Opcional: FFmpeg (gravar video com som), Blender 5.x (render e personagens), Node.js (conversores).
   Aponte os caminhos no config.json se nao estiverem no PATH.

Guia completo: LEIA-ME.md (portugues) e README.md (ingles).

1. Double-click CriadorDeCena3D.exe. The first run opens a copy of the "Vale do lago" example scene.
2. config.json is created next to the program. The 53 demo models are in demo\modelos (Polyfork, CC BY 4.0).
3. Optional: FFmpeg, Blender 5.x, Node.js; set their paths in config.json if they are not on PATH.
"@ | Set-Content -Encoding utf8 (Join-Path $saida 'COMECE-AQUI.txt')

$zip = Join-Path $raiz "dist\$nome.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
# o tar do Windows grava o zip com barras normais (o Compress-Archive do PowerShell 5 grava '\\' e quebra em outros programas)
Push-Location (Split-Path -Parent $saida)
& "$env:SystemRoot\System32\tar.exe" -a -c -f $zip $nome
if ($LASTEXITCODE -ne 0) { throw 'não consegui criar o zip' }
Pop-Location
$mb = [math]::Round((Get-Item $zip).Length / 1MB, 1)
Write-Host "Pronto: $zip ($mb MB)"
