# Compila Horizon en release y su instalador, deja el instalador en dist\ listo para Releases
# y actualiza version.txt.
#   .\scripts\build-installer.ps1
# cargo escribe su progreso en stderr: no se usa ErrorActionPreference = 'Stop' (en Windows
# PowerShell 5.1 lo tomaría por un error); se mira el código de salida de cada paso.
Set-Location -ErrorAction Stop (Split-Path -Parent $PSScriptRoot)

Write-Host 'Compilando Horizon...'
cargo build --release -p horizon-dsoverlay
if ($LASTEXITCODE -ne 0) { throw 'Falló la compilación de Horizon' }

Write-Host 'Compilando el instalador...'
cargo build --release -p horizon-setup
if ($LASTEXITCODE -ne 0) { throw 'Falló la compilación del instalador' }

New-Item -ItemType Directory -Force dist -ErrorAction Stop | Out-Null
$out = 'dist\HorizonDsOverlay-Setup.exe'
Copy-Item 'target\release\HorizonDsOverlay-Setup.exe' $out -Force -ErrorAction Stop

# Huella SHA-256 para pegarla en las notas de la versión.
$hash = (Get-FileHash $out -Algorithm SHA256).Hash
"$hash  HorizonDsOverlay-Setup.exe" | Out-File -Encoding ascii 'dist\HorizonDsOverlay-Setup.exe.sha256'
$size = [math]::Round((Get-Item $out).Length / 1MB, 1)
# version.txt en la raíz del repositorio: es lo que lee el actualizador de Horizon. Se sube a
# GitHub (rama main) DESPUÉS de publicar la Release con el instalador, para que nadie reciba el
# aviso antes de que la descarga exista.
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
[IO.File]::WriteAllText((Join-Path (Get-Location) 'version.txt'), "$version`nsha256 $($hash.ToLower())`n")
Write-Host "Listo: $out ($size MB)"
Write-Host "version.txt: $version"
Write-Host "SHA-256: $hash"
