# Gera o .zip para distribuir em target\pronto, conferindo antes se nada pessoal ficou dentro do programa.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
powershell -NoProfile -ExecutionPolicy Bypass -File construir.ps1; if ($LASTEXITCODE) { exit 1 }
$exe = "$PSScriptRoot\target\release\PearGlass.exe"
$bytes = [IO.File]::ReadAllBytes($exe); $nome = Split-Path $env:USERPROFILE -Leaf
foreach ($e in [Text.Encoding]::GetEncoding(28591), [Text.Encoding]::Unicode) {
    foreach ($pula in 0, 1) {
        if ($e.GetString($bytes, $pula, $bytes.Length - $pula).IndexOf($nome, [StringComparison]::OrdinalIgnoreCase) -ge 0) { Write-Host 'ATENCAO: o nome do usuario esta no programa.'; exit 1 }
    }
}
$versao = [regex]::Match([IO.File]::ReadAllText("$PSScriptRoot\Cargo.toml"), '(?m)^version = "(.+?)"').Groups[1].Value
$saida = "$PSScriptRoot\target\pronto"; [void](New-Item -ItemType Directory -Force $saida)
$zip = "$saida\PearGlass-$versao.zip"
Compress-Archive -Force -DestinationPath $zip -Path $exe, README.md, README.pt-BR.md, NOVIDADES.md, LICENSE, TERCEIROS.txt
Write-Host "Pronto: $zip"; Write-Host "SHA-256: $((Get-FileHash $zip).Hash)"
