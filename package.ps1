$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath $PSScriptRoot
$previousFlags = $env:RUSTFLAGS
try {
    $hostInfo = rustc -vV
    if ($hostInfo -notcontains 'host: x86_64-pc-windows-gnu') {
        throw 'This packaging script needs the x86_64-pc-windows-gnu Rust toolchain.'
    }
    $env:RUSTFLAGS = '-C link-self-contained=yes'
    cargo test --locked
    if ($LASTEXITCODE -ne 0) { throw 'Tests failed.' }
    $resource = Join-Path $PSScriptRoot 'target\deskedge.res'
    Push-Location -LiteralPath 'assets'
    try {
        zig rc /fo $resource app.rc
        if ($LASTEXITCODE -ne 0) { throw 'Resource compilation failed.' }
    } finally { Pop-Location }
    cargo rustc --release --locked -- -C linker=rust-lld -C linker-flavor=ld.lld -C "link-arg=$resource"
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
    New-Item -ItemType Directory -Path dist -Force | Out-Null
    Copy-Item -LiteralPath 'target\release\deskedge.exe' -Destination 'dist\DeskEdge.exe'
    Copy-Item -LiteralPath 'assets\LICENSE-Lucide.txt' -Destination dist
    Get-FileHash -LiteralPath 'dist\DeskEdge.exe' -Algorithm SHA256
} finally {
    $env:RUSTFLAGS = $previousFlags
    Pop-Location
}
