[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$OutputRoot,
    [string]$Toolchain = '1.95.0'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)

$sourceRoot = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$target = 'x86_64-pc-windows-msvc'
$root = [System.IO.Path]::GetFullPath($OutputRoot)
if (Test-Path -LiteralPath $root) { throw 'Choose a fresh output directory.' }

function Check-Native([string]$Step) {
    if ($LASTEXITCODE -ne 0) { throw "$Step exited with code $LASTEXITCODE" }
}

function Record-Cargo([string]$Log, [string[]]$ArgsToCargo) {
    & cargo "+$Toolchain" @ArgsToCargo 2>&1 |
        Tee-Object -LiteralPath (Join-Path $artifact $Log)
    Check-Native "cargo $($ArgsToCargo[0])"
}

function Confirm-LintDelta([string[]]$PackageArgs) {
    # Keep the pinned upstream diagnostics visible without repairing unrelated
    # phonemizers or suppressing whole classes of warnings in new code.
    $expected = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'windows-drama3-clippy-base.txt') |
        Where-Object { $_ -and !$_.StartsWith('#') }
    $lintJson = Join-Path $artifact 'clippy.jsonl'
    & cargo "+$Toolchain" clippy @PackageArgs --lib --bin uccharan --test drama3 --message-format=json -- --cap-lints warn 1> $lintJson 2> (Join-Path $artifact 'lint.log')
    Check-Native 'cargo clippy'
    $actual = @(foreach ($line in (Get-Content -LiteralPath $lintJson -Encoding utf8)) {
        $entry = ConvertFrom-Json -InputObject $line -AsHashtable
        if ($entry.reason -eq 'compiler-message' -and $entry.message.level -eq 'warning') {
            $spans = @($entry.message.spans | Where-Object { $_.is_primary })
            if ($spans.Count -ne 1 -or !$entry.message.code) { throw 'Unclassified Clippy diagnostic.' }
            $span = $spans[0]
            '{0}:{1}:{2}:{3}' -f $span.file_name.Replace('\','/'), $span.line_start, $span.column_start, $entry.message.code.code
        }
    })
    $changes = @(Compare-Object -ReferenceObject @($expected | Sort-Object) -DifferenceObject @($actual | Sort-Object))
    if ($changes.Count -gt 0) {
        $changes | Format-Table -AutoSize
        throw 'Clippy findings differ from the pinned upstream baseline.'
    }
    "No new diagnostics. $($actual.Count) pre-existing findings matched exactly." |
        Tee-Object -LiteralPath (Join-Path $artifact 'lint-delta.log')
}

function Get-PeImports([string]$Binary) {
    $image = [System.IO.File]::ReadAllBytes($Binary)
    $pe = [BitConverter]::ToUInt32($image, 0x3c)
    $optional = $pe + 24
    if ([BitConverter]::ToUInt32($image, $pe) -ne 0x4550 -or
        [BitConverter]::ToUInt16($image, $pe + 4) -ne 0x8664 -or
        [BitConverter]::ToUInt16($image, $optional) -ne 0x20b -or
        [BitConverter]::ToUInt32($image, $optional + 108) -lt 14) {
        throw 'Expected a Windows x86_64 PE image with data directories.'
    }
    if ([BitConverter]::ToUInt32($image, $optional + 112 + 13 * 8) -ne 0) {
        throw 'Unexpected delay-load imports in the preview executable.'
    }
    $sections = $optional + [BitConverter]::ToUInt16($image, $pe + 20)
    $sectionCount = [BitConverter]::ToUInt16($image, $pe + 6)
    $fileOffset = {
        param([uint32]$Rva)
        for ($i = 0; $i -lt $sectionCount; $i++) {
            $section = $sections + 40 * $i
            $base = [BitConverter]::ToUInt32($image, $section + 12)
            $size = [BitConverter]::ToUInt32($image, $section + 16)
            if ($Rva -ge $base -and $Rva -lt ([long]$base + $size)) {
                return [int]($Rva - $base + [BitConverter]::ToUInt32($image, $section + 20))
            }
        }
        throw 'Invalid import offset in the preview executable.'
    }
    $importsRva = [BitConverter]::ToUInt32($image, $optional + 120)
    $importsBytes = [BitConverter]::ToUInt32($image, $optional + 124)
    $first = & $fileOffset $importsRva
    for ($entry = $first; $entry + 20 -le $first + $importsBytes; $entry += 20) {
        $name = [BitConverter]::ToUInt32($image, $entry + 12)
        if ($name -eq 0 -and $entry -gt $first) { return }
        $start = & $fileOffset $name
        $end = [Array]::IndexOf($image, [byte]0, $start)
        if ($end -le $start -or $end -gt $start + 128) { throw 'Invalid PE import name.' }
        [System.Text.Encoding]::ASCII.GetString($image, $start, $end - $start)
    }
    throw 'Missing terminator in the PE import table.'
}

function Confirm-StaticCrt([string]$Binary) {
    $imports = @(Get-PeImports $Binary)
    if ($imports | Where-Object { $_ -match '^(vcruntime|msvcp|concrt|api-ms-win-crt|ucrtbase|msvcrt)' }) {
        throw 'A dynamic Microsoft C/C++ runtime import remains in the preview executable.'
    }
    $imports | Sort-Object -Unique
}

Push-Location $sourceRoot
try {
    $source = (git rev-parse --verify HEAD).Trim()
    Check-Native 'resolve source revision'
    $tree = (git rev-parse 'HEAD^{tree}').Trim()
    Check-Native 'resolve source tree'
    if ($env:GITHUB_SHA -and $source -cne $env:GITHUB_SHA) { throw 'Checked-out revision differs from the workflow revision.' }
    $dirty = @(git status --porcelain=v1)
    Check-Native 'check source tree'
    if ($dirty.Count -ne 0) { throw 'Build the artifact from a clean, committed checkout.' }

    New-Item -ItemType Directory -Path $root | Out-Null
    $artifact = (New-Item -ItemType Directory -Path (Join-Path $root 'artifact')).FullName
    $empty = (New-Item -ItemType Directory -Path (Join-Path $root 'empty-runtime-data')).FullName
    $env:CARGO_TARGET_DIR = Join-Path $root 'target'
    $env:CARGO_TERM_COLOR = 'never'
    $env:CARGO_INCREMENTAL = '0'
    $env:UCCHARAN_OFFLINE = '1'
    $env:UCCHARAN_DATA_DIR = $empty
    $env:XDG_CACHE_HOME = $empty

    $rust = @(& rustc "+$Toolchain" -Vv)
    Check-Native 'query rustc'
    if ($rust -notcontains "host: $target") { throw "This job requires the $target host toolchain." }
    $cargoVersion = (& cargo "+$Toolchain" -V).Trim()
    Check-Native 'query Cargo'
    $runtimeDeps = @(& cargo "+$Toolchain" tree --offline --locked -p uccharan --no-default-features --target $target -e normal)
    Check-Native 'query normal runtime features'
    if ($runtimeDeps.Count -ne 1 -or $runtimeDeps[0] -notmatch '^uccharan v1\.2\.2 ') {
        throw 'Review the changed package version or runtime dependency tree before packaging.'
    }
    $runtimeDeps | Set-Content -LiteralPath (Join-Path $artifact 'runtime-dependencies.txt') -Encoding utf8

    Record-Cargo 'format.log' @('fmt','--all','--','--check')
    $package = @('--offline','--locked','-p','uccharan','--no-default-features','--target',$target)
    Confirm-LintDelta $package
    Record-Cargo 'test.log' (@('test') + $package + @('--test','drama3'))
    $releaseFlags = '-C target-feature=+crt-static'
    $previousFlags = $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS
    try {
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = $releaseFlags
        Record-Cargo 'build.log' (@('build') + $package + @('--release','--lib','--bin','uccharan'))
    } finally {
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = $previousFlags
    }

    $release = Join-Path $env:CARGO_TARGET_DIR "$target/release"
    foreach ($name in @('uccharan.exe','libuccharan.rlib')) {
        Copy-Item -LiteralPath (Join-Path $release $name) -Destination (Join-Path $artifact $name)
    }
    foreach ($name in @('LICENSE','NOTICE','DATA_LICENSES.md')) {
        Copy-Item -LiteralPath (Join-Path $sourceRoot $name) -Destination (Join-Path $artifact $name)
    }
    Copy-Item -LiteralPath (Join-Path $sourceRoot 'docs/drama3-profile.md') -Destination $artifact

    $exe = Join-Path $artifact 'uccharan.exe'
    Confirm-StaticCrt $exe | Set-Content -LiteralPath (Join-Path $artifact 'pe-imports.log') -Encoding utf8
    $en = @(& $exe --drama3-preview en-arpabet 0 4 bass 'B EY1 S' 'bass.')
    Check-Native 'smoke English'
    if ($en.Count -ne 2 -or $en[0] -cne 'documented_hosted_syntax' -or $en[1] -cne '<|phoneme_start|>B EY1 S<|phoneme_end|>.') { throw 'English payload did not match.' }
    $ru = @(& $exe --drama3-preview ru-draft 0 8 муку 0 'муку.')
    Check-Native 'smoke Russian'
    if ($ru.Count -ne 2 -or $ru[0] -cne 'linguistic_draft_only' -or $ru[1] -cne 'ˈmukʊ') { throw 'Russian preview did not match.' }
    if (@(Get-ChildItem -LiteralPath $empty -Force).Count -ne 0) { throw 'The offline smoke created or filled a pack cache.' }
    ($en + $ru) | Set-Content -LiteralPath (Join-Path $artifact 'smoke.log') -Encoding utf8

    [ordered]@{
        source_commit = $source
        source_tree = $tree
        target = $target
        cargo = $cargoVersion
        rustc = $rust
        features = 'no-default-features'
        release_rustflags = $releaseFlags
        dynamic_crt = $false
        language_data_download = $false
        local_engine_verified = $false
    } | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $artifact 'artifact.json') -Encoding utf8

    Get-ChildItem -LiteralPath $artifact -File | Sort-Object -Property Name | ForEach-Object {
        '{0}  {1}' -f (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash.ToLowerInvariant(), $_.Name
    } | Set-Content -LiteralPath (Join-Path $artifact 'SHA256SUMS.txt') -Encoding ascii
} finally {
    Pop-Location
}
