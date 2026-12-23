# Builds the driver into driver\gps. Needs Visual Studio with C++, msbuild and nuget on the path.
# Собирает драйвер в driver\gps. Нужны Visual Studio с C++, msbuild и nuget в пути.
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot\src"
nuget restore packages.config -PackagesDirectory packages
foreach ($t in 'stampinf.exe', 'inf2cat.exe', 'tracewpp.exe') {
  $all = @(Get-ChildItem packages -Recurse -Filter $t | Where-Object { $_.FullName -notlike '*arm64*' })
  if ($all) { $all[0].FullName; $env:Path = $all[0].DirectoryName + ';' + $env:Path } else { "no $t" }
}
msbuild GeoshiftGps.vcxproj /p:Configuration=Release /p:Platform=x64 /m /v:m; if ($LASTEXITCODE) { exit 1 }
Get-ChildItem bin -Recurse -File | Select-Object FullName, Length
New-Item -ItemType Directory -Force ..\gps | Out-Null
foreach ($n in 'GeoshiftGps.dll', 'GeoshiftGps.inf', 'GeoshiftGps.cat') { Copy-Item "bin\x64\Release\GeoshiftGps\$n" ..\gps }
