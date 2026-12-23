<#
Installs or removes the Geoshift virtual GPS driver. Needs administrator rights.
The driver runs in user mode. Windows asks for a trusted signature, so the script makes a certificate
that exists only on this computer, signs the driver with it and then deletes the private key:
nothing else can ever be signed with that certificate.

Устанавливает или удаляет драйвер виртуального GPS Geoshift. Нужны права администратора.
Драйвер работает в пользовательском режиме. Windows требует доверенную подпись, поэтому скрипт создаёт
сертификат только для этого компьютера, подписывает им драйвер и удаляет закрытый ключ:
подписать этим сертификатом что-то ещё будет невозможно.
#>
param([Parameter(Mandatory)][ValidateSet('install', 'remove', 'status')][string]$Action)
$ErrorActionPreference = 'Stop'
$hardwareId = 'Root\GeoshiftGps'
$subject = 'CN=Geoshift virtual GPS (this computer only)'
$stores = 'Cert:\LocalMachine\Root', 'Cert:\LocalMachine\TrustedPublisher'

function Get-Device { Get-CimInstance Win32_PnPEntity | Where-Object { $_.HardwareID -contains $hardwareId } }

if ($Action -eq 'status') {
    $d = Get-Device
    if (!$d) { 'absent' } elseif ($d.ConfigManagerErrorCode -eq 0) { 'installed' } else { "error $($d.ConfigManagerErrorCode)" }
    return
}
$admin = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (!$admin.IsInRole('Administrators') -and !$admin.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run as administrator / Запустите от имени администратора'
}

Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
public static class GeoshiftDevice {
    [StructLayout(LayoutKind.Sequential)]
    struct Info { public int Size; public Guid Class; public int Inst; public IntPtr Reserved; }
    [DllImport("setupapi.dll", SetLastError = true)] static extern IntPtr SetupDiCreateDeviceInfoList(ref Guid c, IntPtr w);
    [DllImport("setupapi.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool SetupDiCreateDeviceInfoW(IntPtr s, string name, ref Guid c, string text, IntPtr w, int flags, ref Info i);
    [DllImport("setupapi.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool SetupDiSetDeviceRegistryPropertyW(IntPtr s, ref Info i, int p, byte[] b, int size);
    [DllImport("setupapi.dll", SetLastError = true)] static extern bool SetupDiCallClassInstaller(int f, IntPtr s, ref Info i);
    [DllImport("setupapi.dll", SetLastError = true)] static extern bool SetupDiDestroyDeviceInfoList(IntPtr s);
    [DllImport("newdev.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool UpdateDriverForPlugAndPlayDevicesW(IntPtr w, string id, string inf, int flags, out bool reboot);
    static void Check(bool ok) { if (!ok) throw new Win32Exception(Marshal.GetLastWin32Error()); }
    public static void Create(string id) {
        Guid system = new Guid("4d36e97d-e325-11ce-bfc1-08002be10318");
        IntPtr set = SetupDiCreateDeviceInfoList(ref system, IntPtr.Zero);
        Check(set != new IntPtr(-1));
        try {
            Info info = new Info(); info.Size = Marshal.SizeOf(typeof(Info));
            Check(SetupDiCreateDeviceInfoW(set, "GeoshiftGps", ref system, null, IntPtr.Zero, 1, ref info));
            byte[] ids = Encoding.Unicode.GetBytes(id + "\0\0");
            Check(SetupDiSetDeviceRegistryPropertyW(set, ref info, 1, ids, ids.Length));
            Check(SetupDiCallClassInstaller(0x19, set, ref info));
        } finally { SetupDiDestroyDeviceInfoList(set); }
    }
    public static bool Update(string id, string inf) {
        bool reboot; Check(UpdateDriverForPlugAndPlayDevicesW(IntPtr.Zero, id, inf, 1, out reboot)); return reboot;
    }
}
'@

function Remove-Everything {
    foreach ($d in @(Get-Device)) { pnputil /remove-device $d.DeviceID | Out-Null }
    foreach ($i in Get-CimInstance Win32_PnPSignedDriver | Where-Object { $_.HardWareID -eq $hardwareId }) { pnputil /delete-driver $i.InfName /uninstall /force | Out-Null }
    foreach ($f in Get-ChildItem "$env:windir\INF\oem*.inf") {
        if (Select-String -Quiet -SimpleMatch 'Root\GeoshiftGps' $f.FullName) { pnputil /delete-driver $f.Name /uninstall /force | Out-Null }
    }
    foreach ($s in $stores + 'Cert:\LocalMachine\My') { Get-ChildItem $s | Where-Object Subject -eq $subject | Remove-Item }
}

if ($Action -eq 'remove') { Remove-Everything; 'removed'; return }

$source = Join-Path $PSScriptRoot 'gps'
if (!(Test-Path "$source\GeoshiftGps.inf")) { throw "Driver files not found: $source / Файлы драйвера не найдены" }
Remove-Everything
$work = Join-Path $env:windir "Temp\geoshift-gps-$PID"
Copy-Item $source $work -Recurse
try {
    $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject $subject -CertStoreLocation Cert:\LocalMachine\My -KeyExportPolicy NonExportable -NotAfter (Get-Date).AddYears(10)
    try {
        $public = Join-Path $work 'geoshift.cer'
        Export-Certificate -Cert $cert -FilePath $public | Out-Null
        foreach ($s in $stores) { Import-Certificate -FilePath $public -CertStoreLocation $s | Out-Null }
        $signed = Set-AuthenticodeSignature -FilePath "$work\GeoshiftGps.cat" -Certificate $cert -HashAlgorithm SHA256
        if ($signed.Status -ne 'Valid') { throw "Signature: $($signed.StatusMessage)" }
    } finally { Remove-Item "Cert:\LocalMachine\My\$($cert.Thumbprint)" -DeleteKey }
    [GeoshiftDevice]::Create($hardwareId)
    [GeoshiftDevice]::Update($hardwareId, "$work\GeoshiftGps.inf") | Out-Null
    Restart-Service lfsvc -Force -ErrorAction SilentlyContinue
    'installed'
} catch { Remove-Everything; throw } finally { Remove-Item $work -Recurse -Force }
