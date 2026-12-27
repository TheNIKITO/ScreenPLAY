# Quanto um programa (e todos os filhos dele) gasta: memória do Gerenciador de Tarefas, CPU e placa de vídeo.
param([string]$Raizes, [int]$Segundos = 10)
$ErrorActionPreference = 'Stop'
$nucleos = [Environment]::ProcessorCount
function Arvore($todos, $raiz) { $ids = @($raiz); $novo = $true; while ($novo) { $novo = $false; foreach ($p in $todos) { if ($ids -notcontains $p.ProcessId -and $ids -contains $p.ParentProcessId) { $ids += $p.ProcessId; $novo = $true } } }; $ids }
$a = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, KernelModeTime, UserModeTime; $ta = [DateTime]::UtcNow
$gpu = @{}; $n = 0
$fim = $ta.AddSeconds($Segundos)
while ([DateTime]::UtcNow -lt $fim) { $n++; Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine | Where-Object { $_.UtilizationPercentage -gt 0 } | ForEach-Object { if ($_.Name -match '^pid_(\d+)_.*engtype_(.+)$') { $k = $Matches[1] + '|' + $Matches[2]; $gpu[$k] = [double]$gpu[$k] + $_.UtilizationPercentage } }; Start-Sleep -Milliseconds 400 }
$b = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, KernelModeTime, UserModeTime, PrivatePageCount; $tb = [DateTime]::UtcNow
$ws = @{}; Get-CimInstance Win32_PerfRawData_PerfProc_Process | ForEach-Object { $ws[[int]$_.IDProcess] = [double]$_.WorkingSetPrivate }
$gm = @{}; Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory | ForEach-Object { if ($_.Name -match '^pid_(\d+)_') { $gm[$Matches[1]] = [double]$gm[$Matches[1]] + $_.DedicatedUsage } }
$passou = ($tb - $ta).TotalSeconds * 1e7 * $nucleos
$total = 0; foreach ($p in $b) { $q = $a | Where-Object { $_.ProcessId -eq $p.ProcessId }; if ($q -and $p.ProcessId -ne 0) { $total += ($p.KernelModeTime + $p.UserModeTime) - ($q.KernelModeTime + $q.UserModeTime) } }
$sai = foreach ($r in $Raizes.Split(',')) { $ids = Arvore $b ([int]$r); $cpu = 0; $m = 0; $c = 0; $vm = 0; $g = @{}
  foreach ($i in $ids) { $p = $b | Where-Object { $_.ProcessId -eq $i }; $q = $a | Where-Object { $_.ProcessId -eq $i }; if ($p -and $q) { $cpu += ($p.KernelModeTime + $p.UserModeTime) - ($q.KernelModeTime + $q.UserModeTime) }; if ($p) { $c += $p.PrivatePageCount }; $m += $ws[[int]$i]; $vm += $gm["$i"]; foreach ($k in $gpu.Keys) { if ($k -like "$i|*") { $e = $k.Split('|')[1]; $g[$e] = [double]$g[$e] + $gpu[$k] / $n } } }
  [pscustomobject]@{ raiz = [int]$r; processos = $ids.Count; memoriaMB = [math]::Round($m / 1MB); reservadaMB = [math]::Round($c / 1MB); cpu = [math]::Round(100 * $cpu / $passou, 2); placaMB = [math]::Round($vm / 1MB); placa = ($g.Keys | Sort-Object | ForEach-Object { "$_ " + [math]::Round($g[$_], 1) + '%' }) -join ', ' } }
[pscustomobject]@{ pcInteiro = [math]::Round(100 * $total / $passou, 1); apps = @($sai) } | ConvertTo-Json -Depth 4 -Compress
