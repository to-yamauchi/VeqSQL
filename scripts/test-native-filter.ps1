param(
    [Parameter(Mandatory=$true)][int]$TargetProcessId,
    [Parameter(Mandatory=$true)][string]$ExpectedLabel
)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName UIAutomationClient
$processCondition = [System.Windows.Automation.PropertyCondition]::new(
    [System.Windows.Automation.AutomationElement]::ProcessIdProperty, $TargetProcessId)
$deadline = [DateTime]::UtcNow.AddSeconds(12)
$dialog = $null
do {
    $windows = [System.Windows.Automation.AutomationElement]::RootElement.FindAll(
        [System.Windows.Automation.TreeScope]::Children, $processCondition)
    foreach ($window in $windows) {
        if ($window.Current.ClassName -eq '#32770') { $dialog = $window; break }
    }
    if (-not $dialog) { Start-Sleep -Milliseconds 100 }
} while (-not $dialog -and [DateTime]::UtcNow -lt $deadline)
if (-not $dialog) { throw 'Isolated application file dialog was not found' }
try {
    $elements = $dialog.FindAll([System.Windows.Automation.TreeScope]::Descendants,
        [System.Windows.Automation.Condition]::TrueCondition)
    $found = $false
    foreach ($element in $elements) {
        if ($element.Current.Name -and $element.Current.Name.Contains($ExpectedLabel)) { $found = $true; break }
    }
    @{ matched = $found } | ConvertTo-Json -Compress
} finally {
    $pattern = $null
    if ($dialog.TryGetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern, [ref]$pattern)) {
        $pattern.Close()
    } else {
        throw 'Could not close isolated application file dialog'
    }
}
