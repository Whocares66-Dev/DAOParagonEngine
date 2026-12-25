# Build the optional Windows Vulkan backend alongside the release executable.
[CmdletBinding()]
param([string]$Work = (Join-Path $PSScriptRoot '..\build\nrd'))
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$sdk = Join-Path $Work 'NRD'
$build = Join-Path $Work 'sdk-build'
$bridge = Join-Path $Work 'bridge-build'
$release = Join-Path $root 'target\release'
$revision = '8f54396289a53da32c52e979c9d87ea596d25503'
function Invoke-NrdBuildStep([string]$Program,[string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program failed with exit code $LASTEXITCODE" }
}
if (!(Test-Path -LiteralPath $sdk)) {
    Invoke-NrdBuildStep git @('init',$sdk)
    Invoke-NrdBuildStep git @('-C',$sdk,'fetch','--depth','1','https://github.com/NVIDIA-RTX/NRD.git',$revision)
    Invoke-NrdBuildStep git @('-C',$sdk,'checkout','--detach','FETCH_HEAD')
}
if ((git -C $sdk rev-parse HEAD) -ne $revision) { throw "Unexpected NRD revision at $sdk. Supply an empty -Work directory." }
Invoke-NrdBuildStep cmake @('-S',$sdk,'-B',$build,'-A','x64','-DNRD_NRI=ON','-DNRD_EMBEDS_DXIL_SHADERS=OFF',
    '-DNRD_EMBEDS_DXBC_SHADERS=OFF','-DNRD_SUPPORTS_QUAD_INTRINSICS=OFF','-DNRD_NORMAL_ENCODING=2')
Invoke-NrdBuildStep cmake @('--build',$build,'--config','Release','--parallel','5')
Invoke-NrdBuildStep cmake @('-S',"$root\native\nrd",'-B',$bridge,'-A','x64',"-DSDK=$sdk","-DBUILD=$build")
Invoke-NrdBuildStep cmake @('--build',$bridge,'--config','Release')
New-Item -ItemType Directory -Path $release -Force | Out-Null
Copy-Item -LiteralPath "$bridge\Release\ParagonNRD.dll","$sdk\_Bin\Release\NRD.dll","$sdk\_Bin\Release\NRI.dll" -Destination $release
Copy-Item -LiteralPath "$sdk\LICENSE.txt" -Destination "$release\NRD-LICENSE.txt"
Copy-Item -LiteralPath "$build\_deps\nri-src\LICENSE.txt" -Destination "$release\NRI-LICENSE.txt"
