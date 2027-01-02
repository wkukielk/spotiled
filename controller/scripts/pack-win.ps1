Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$match = Select-String -Path Cargo.toml -Pattern '^version = "(.*)"' | Select-Object -First 1
if (-not $match) { throw 'Could not find a version in Cargo.toml' }
$version = $match.Matches[0].Groups[1].Value

cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }

New-Item -ItemType Directory -Path publish -Force | Out-Null
Copy-Item -Path target/release/controller.exe -Destination publish

$vpkArgs = @(
	    'pack'
	    '--packId', 'spotiled-controller'
	    '--packTitle', 'spotiled controller'
	    '--packVersion', $version
	    '--packDir', 'publish'
	    '--mainExe', 'controller.exe'
	    '--icon', 'assets/icon.ico'
	    )
vpk @vpkArgs
if ($LASTEXITCODE -ne 0) {
	throw "vpk pack failed with exit code $LASTEXITCODE"
}
Remove-Item -Path publish -Recurse -Force
