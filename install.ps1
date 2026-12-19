function Install-SuperMotion {
    $savedErrorAction = $ErrorActionPreference
    $savedProgress = $ProgressPreference
    $savedProtocol = [Net.ServicePointManager]::SecurityProtocol
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = $savedProtocol -bor [Net.SecurityProtocolType]::Tls12
    try {
        Invoke-Install
    } finally {
        $ErrorActionPreference = $savedErrorAction
        $ProgressPreference = $savedProgress
        [Net.ServicePointManager]::SecurityProtocol = $savedProtocol
    }
}

function Invoke-Install {
    $versionPattern = '\A[0-9][0-9A-Za-z.-]*\z'
    $noRelease = 'no release has been published yet, so there is no prebuilt supermotion to install. Build it with Rust instead: cargo install --locked --git https://github.com/SuperNSH/supermotion supermotion'
    $base = 'https://github.com/SuperNSH/supermotion'
    if ($env:SUPERMOTION_BASE_URL) { $base = $env:SUPERMOTION_BASE_URL.TrimEnd('/') }
    $installDir = Join-Path $env:LOCALAPPDATA 'Programs\supermotion'
    if ($env:SUPERMOTION_INSTALL_DIR) { $installDir = $env:SUPERMOTION_INSTALL_DIR }

    $architecture = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
    if ($architecture -ne [System.Runtime.InteropServices.Architecture]::X64) {
        throw "no prebuilt supermotion for Windows $architecture (published: Windows on x64). Build it with Rust instead: cargo install --locked --git https://github.com/SuperNSH/supermotion supermotion"
    }

    if ($env:SUPERMOTION_VERSION) {
        $version = $env:SUPERMOTION_VERSION.TrimStart('v')
        if ($version -notmatch $versionPattern) {
            throw "'$env:SUPERMOTION_VERSION' is not a release version. Use one that starts with a digit and has only letters, digits, '.' and '-', such as 0.1.0"
        }
    } else {
        $request = [System.Net.HttpWebRequest]::Create("$base/releases/latest")
        $request.AllowAutoRedirect = $false
        try {
            $response = $request.GetResponse()
        } catch [System.Net.WebException] {
            $failure = $_.Exception.Response
            if ($failure -and [int]$failure.StatusCode -eq 404) { throw $noRelease }
            throw "could not reach $base/releases/latest: $($_.Exception.Message). Check your connection, or set SUPERMOTION_VERSION to a release such as 0.1.0"
        }
        try {
            $code = [int]$response.StatusCode
            $raw = ([string]$response.Headers['Location'] -split '/')[-1]
        } finally {
            $response.Close()
        }
        $version = $raw.TrimStart('v')
        if ($code -ne 302 -or $version -notmatch $versionPattern) { throw $noRelease }
    }
    $tag = "v$version"

    $archive = "supermotion-$version-x86_64-pc-windows-msvc.zip"
    $work = Join-Path ([System.IO.Path]::GetTempPath()) ([System.Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $work | Out-Null
    $staged = Join-Path $installDir ".supermotion.$PID.tmp"
    try {
        $archivePath = Join-Path $work $archive
        $url = "$base/releases/download/$tag/$archive"
        Get-ReleaseFile -Uri $url -Path $archivePath -Tag $tag
        Get-ReleaseFile -Uri "$url.sha256" -Path "$archivePath.sha256" -Tag $tag
        $line = Get-Content -Path "$archivePath.sha256" -TotalCount 1
        $expected = ([string]$line -split '\s+')[0]
        if ($expected -cnotmatch '\A[0-9a-f]{64}\z') {
            throw "$archive.sha256 does not hold a 64-character SHA-256, so nothing was installed. Run the installer again; if it repeats, report it at https://github.com/SuperNSH/supermotion/issues"
        }
        $actual = (Get-FileHash -Algorithm SHA256 -Path $archivePath).Hash.ToLowerInvariant()
        if ($actual -ne $expected) {
            throw "the checksum of $archive does not match $archive.sha256, so nothing was installed. Run the installer again; if it repeats, report it at https://github.com/SuperNSH/supermotion/issues"
        }
        Expand-Archive -Path $archivePath -DestinationPath $work -Force
        New-Item -ItemType Directory -Path $installDir -Force | Out-Null
        Copy-Item -Path (Join-Path $work 'supermotion.exe') -Destination $staged -Force
        Move-Item -Path $staged -Destination (Join-Path $installDir 'supermotion.exe') -Force
    } finally {
        Remove-Item -Recurse -Force $work
        if (Test-Path $staged) { Remove-Item -Force $staged }
    }
    Write-Output "installed $(Join-Path $installDir 'supermotion.exe') (supermotion $version)"

    Add-UserPath -Directory $installDir

    if ($env:FFMPEG -or (Get-Command ffmpeg -ErrorAction SilentlyContinue)) {
        Write-Output 'ffmpeg: found'
    } else {
        Write-Output 'ffmpeg: not found. Install it for inspect, <Video> clips and --encoder ffmpeg. <Video> needs ffmpeg 5.1 or newer: winget install Gyan.FFmpeg, or choco install ffmpeg'
    }
    if ($env:NSH -or (Get-Command nsh -ErrorAction SilentlyContinue)) {
        Write-Output 'nsh: found'
    } else {
        Write-Output 'nsh: not found. Install NSH from https://nsh.dev for supermotion preview'
    }
}

function Get-ReleaseFile([string]$Uri, [string]$Path, [string]$Tag) {
    try {
        Invoke-WebRequest -Uri $Uri -OutFile $Path -UseBasicParsing
    } catch {
        throw "could not download $Uri. Check that release $Tag exists (SUPERMOTION_VERSION) and that you are online"
    }
}

function Add-UserPath([string]$Directory) {
    $wanted = $Directory.TrimEnd('\')
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
    try {
        $current = [string]$key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        $entries = @($current -split ';' | Where-Object { $_ })
        if ($entries | Where-Object { $_.TrimEnd('\') -ieq $wanted }) { return }
        $kind = [Microsoft.Win32.RegistryValueKind]::ExpandString
        if ($key.GetValueNames() -contains 'Path') { $kind = $key.GetValueKind('Path') }
        $key.SetValue('Path', (($entries + $wanted) -join ';'), $kind)
    } finally {
        $key.Close()
    }
    $env:Path = "$env:Path;$wanted"
    Write-Output "added $wanted to your user PATH; open a new terminal to use supermotion"
}

Install-SuperMotion
