# CI only: adjust Packager.toml for Windows signing before `cargo packager`.
#
# With WINDOWS_CERTIFICATE (base64 .pfx) and WINDOWS_CERTIFICATE_PASSWORD set,
# imports the certificate into CurrentUser\My and points cargo-packager at its
# thumbprint; cargo-packager then signs the exe and both installers with
# signtool. Without them the installers ship unsigned and SmartScreen warns on
# first run. For Azure Trusted Signing or an HSM, set `sign-command` under
# [windows] instead (cargo-packager substitutes %1 with the file to sign).
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..\..')

if (-not $env:WINDOWS_CERTIFICATE) {
    Write-Host 'Windows: no signing certificate; installers will be unsigned'
    exit 0
}

$pfx = Join-Path $env:RUNNER_TEMP 'summer-camp-signing.pfx'
[IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:WINDOWS_CERTIFICATE))
$password = ConvertTo-SecureString -String $env:WINDOWS_CERTIFICATE_PASSWORD -Force -AsPlainText
$cert = Import-PfxCertificate -FilePath $pfx -CertStoreLocation Cert:\CurrentUser\My -Password $password
Remove-Item $pfx

$toml = Get-Content Packager.toml -Raw
# The checkout may use CRLF line endings; match either.
$keys = "[windows]`ncertificate-thumbprint = `"$($cert.Thumbprint)`"`ntimestamp-url = `"http://timestamp.digicert.com`"`ntsp = true"
$toml = $toml -replace '(?m)^\[windows\]\r?$', $keys
Set-Content -Path Packager.toml -Value $toml -NoNewline
Write-Host "Windows: signing with certificate $($cert.Thumbprint)"
