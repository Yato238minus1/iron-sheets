$ErrorActionPreference = 'Stop'
$app = $env:IRON_SHEETS_APP; $in = $env:IRON_SHEETS_IN; $out = $env:IRON_SHEETS_OUT
$exe = @{ Word = 'WINWORD.EXE'; Excel = 'EXCEL.EXE'; PowerPoint = 'POWERPNT.EXE' }[$app]
function Find-Office { @(Get-CimInstance Win32_Process -Filter "Name='$exe'" | Where-Object { $_.CommandLine -match '-Embedding' } | ForEach-Object { $_.ProcessId }) }
$old = Find-Office
$a = New-Object -ComObject "$app.Application"
$new = @(Find-Office | Where-Object { $_ -notin $old })
if ($new.Count -eq 1) { Set-Content -LiteralPath $env:IRON_SHEETS_PID $new[0] }
$d = $null
$macros = $a.AutomationSecurity
try {
    $a.AutomationSecurity = 3
    switch ($app) {
        'Word' {
            $a.DisplayAlerts = 0
            $d = $a.Documents.Open($in, $false, $true, $false, '?')
            $d.ExportAsFixedFormat($out, 17)
        }
        'Excel' {
            $a.DisplayAlerts = $false
            $d = $a.Workbooks.Open($in, 0, $true, 5, '?')
            $d.ExportAsFixedFormat(0, $out)
        }
        'PowerPoint' {
            $d = $a.Presentations.Open($in, -1, 0, 0)
            $d.SaveAs($out, 32)
        }
    }
} finally {
    switch ($app) {
        'Word' { if ($d) { $d.Close([ref]0) }; $left = $a.Documents.Count }
        'Excel' { if ($d) { $d.Close($false) }; $left = $a.Workbooks.Count }
        'PowerPoint' { if ($d) { $d.Close() }; $left = $a.Presentations.Count }
    }
    $a.AutomationSecurity = $macros
    if ($left -eq 0) { $a.Quit() } else { $a.Visible = -1 }
    if (-not (Get-Process -Id $env:IRON_SHEETS_OWNER -ErrorAction SilentlyContinue)) {
        Remove-Item -LiteralPath (Split-Path $in) -Recurse -Force
    }
}
