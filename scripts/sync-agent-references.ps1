param(
    [switch]$Update
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$manifestPath = Join-Path $PSScriptRoot "agent-references.json"
$entries = Get-Content -Raw -LiteralPath $manifestPath | ConvertFrom-Json
$targetRoot = Join-Path $root "references"

New-Item -ItemType Directory -Force -Path $targetRoot | Out-Null

foreach ($entry in $entries) {
    $destination = Join-Path $targetRoot $entry.name
    $url = "https://github.com/$($entry.repository).git"
    $gitDir = Join-Path $destination ".git"

    if (-not (Test-Path -LiteralPath $gitDir)) {
        if (Test-Path -LiteralPath $destination) {
            throw "Refusing to overwrite non-git directory: $destination"
        }
        Write-Host "Cloning $($entry.repository) -> references/$($entry.name)"
        git -c core.longpaths=true clone --config core.longpaths=true --depth 1 --single-branch --branch $entry.branch $url $destination
        if ($LASTEXITCODE -ne 0) {
            throw "Git clone failed for $($entry.repository)"
        }
        git -C $destination config core.longpaths true
    }
    elseif ($Update) {
        Write-Host "Updating $($entry.name)"
        git -C $destination fetch --depth 1 origin $entry.branch
        if ($LASTEXITCODE -ne 0) {
            throw "Git fetch failed for $($entry.repository)"
        }
        git -C $destination checkout --detach FETCH_HEAD
        if ($LASTEXITCODE -ne 0) {
            throw "Git checkout failed for $($entry.repository)"
        }
    }

    $commit = git -C $destination rev-parse --short=12 HEAD
    if ($LASTEXITCODE -ne 0) {
        throw "Cannot read commit for $($entry.repository)"
    }
    Write-Output ("{0}`t{1}@{2}" -f $entry.name, $entry.repository, $commit)
}
