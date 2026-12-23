# Builds the widget's interface and the app, runs the tests, and puts the
# result in TugasReminder.exe. Quit the app from its tray menu first.
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$cargo = "$env:USERPROFILE\.cargo\bin\cargo.exe"
# Keeps your Windows user name out of the program: Rust puts file paths in it.
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~"
function Invoke-Step($what, [scriptblock]$run) {
    Write-Host "== $what"
    & $run
    if ($LASTEXITCODE -ne 0) { throw "$what failed" }
}
if (-not (Test-Path "$here\ui\node_modules")) { Invoke-Step 'Get the interface libraries' { npm --prefix "$here\ui" ci } }
Invoke-Step 'Build the interface' { npm --prefix "$here\ui" run build }
Invoke-Step 'Test' { & $cargo test --manifest-path "$here\src-tauri\Cargo.toml" }
Invoke-Step 'Build the app' { & $cargo build --release --manifest-path "$here\src-tauri\Cargo.toml" }
Copy-Item "$here\src-tauri\target\release\tugas-reminder.exe" "$here\TugasReminder.exe"
Write-Host "Done: $here\TugasReminder.exe"
