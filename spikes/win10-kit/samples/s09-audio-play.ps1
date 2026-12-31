# S9 — 播放音频（M5「谁在发声」样本）：循环播放一段合成正弦波 WAV
# 期望：audioscan sessions 里出现本进程（powershell）的 Active 会话且 Peak > 0；
#       audioscan mute <pid> on 之后 Peak 应归零（02 号文档 F5 验收点）
param(
    [int]$HoldSeconds = 120,
    [string]$Tag = "S9",
    [int]$Freq = 440,
    [string]$WavPath = ""
)

Add-Type -AssemblyName System.Media

$wav = if ($WavPath) { $WavPath } else { Join-Path $env:TEMP 'whothehell-spike-sine.wav' }
if (-not (Test-Path $wav)) {
    $rate = 44100
    $secs = 3
    $n = $rate * $secs
    $ms = New-Object System.IO.MemoryStream
    $bw = New-Object System.IO.BinaryWriter($ms)
    $dataSize = $n * 2
    $bw.Write([char[]]'RIFF'); $bw.Write([int32](36 + $dataSize)); $bw.Write([char[]]'WAVE')
    $bw.Write([char[]]'fmt '); $bw.Write([int32]16); $bw.Write([int16]1); $bw.Write([int16]1)
    $bw.Write([int32]$rate); $bw.Write([int32]($rate * 2)); $bw.Write([int16]2); $bw.Write([int16]16)
    $bw.Write([char[]]'data'); $bw.Write([int32]$dataSize)
    for ($i = 0; $i -lt $n; $i++) {
        $v = [int16]([math]::Sin(2 * [math]::PI * $Freq * $i / $rate) * 12000)
        $bw.Write($v)
    }
    $bw.Flush()
    [System.IO.File]::WriteAllBytes($wav, $ms.ToArray())
    $bw.Dispose(); $ms.Dispose()
}

$player = New-Object System.Media.SoundPlayer $wav
# SoundPlayer.PlayLooping 走 winmm 的 PlaySound → 会为进程创建一个 Active 的音频会话
$player.PlayLooping()
Write-Output ("[{0}] audio-play  pid={1}  wav={2} freq={3}Hz hold={4}s" -f $Tag, $PID, $wav, $Freq, $HoldSeconds)
$deadline = (Get-Date).AddSeconds($HoldSeconds)
while ((Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
$player.Stop()
