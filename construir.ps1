# Compila a DLL da barra e depois o programa, que leva a DLL embutida.
Set-Location $PSScriptRoot
# Sem isto o programa sairia com as pastas de quem compilou escritas dentro. Substitui o .cargo\config.toml, entao repete o crt-static.
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$env:CARGO_ENCODED_RUSTFLAGS = @('-C', 'target-feature=+crt-static', "--remap-path-prefix=$cargo=cargo", "--remap-path-prefix=$PSScriptRoot=pear-glass") -join [char]0x1f
cargo build --release --locked -p liquid_tap; if ($LASTEXITCODE) { exit 1 }
(Get-Item app\src\tap.rs).LastWriteTime = Get-Date
cargo build --release --locked -p liquid-windows; exit $LASTEXITCODE
