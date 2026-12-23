param(
    [string]$Entrada = (Join-Path $PSScriptRoot "..\assets\logo.png"),
    [string]$Saida = (Join-Path $PSScriptRoot "..\assets\logo.ico")
)

# Gera o .ico usado pelo build.rs a partir da mesma logo exibida na interface e no PDF.
Add-Type -AssemblyName System.Drawing

$Entrada = (Resolve-Path $Entrada).Path
$Saida = [System.IO.Path]::GetFullPath($Saida)

$origem = [System.Drawing.Bitmap]::FromFile($Entrada)
$tamanhos = @(256, 128, 64, 48, 32, 24, 16)
$quadros = @()

try {
    foreach ($tamanho in $tamanhos) {
        $bmp = New-Object System.Drawing.Bitmap($tamanho, $tamanho, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        try {
            $g.Clear([System.Drawing.Color]::Transparent)
            $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
            $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality

            $atributos = New-Object System.Drawing.Imaging.ImageAttributes
            try {
                $atributos.SetWrapMode([System.Drawing.Drawing2D.WrapMode]::TileFlipXY)
                $destino = New-Object System.Drawing.Rectangle(0, 0, $tamanho, $tamanho)
                $g.DrawImage($origem, $destino, 0, 0, $origem.Width, $origem.Height, [System.Drawing.GraphicsUnit]::Pixel, $atributos)
            } finally {
                $atributos.Dispose()
            }
        } finally {
            $g.Dispose()
        }

        $stream = New-Object System.IO.MemoryStream
        try {
            $bmp.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
            $quadros += ,@($tamanho, $stream.ToArray())
        } finally {
            $stream.Dispose()
            $bmp.Dispose()
        }
    }
} finally {
    $origem.Dispose()
}

$arquivo = [System.IO.File]::Create($Saida)
$escritor = New-Object System.IO.BinaryWriter($arquivo)
try {
    $escritor.Write([uint16]0)
    $escritor.Write([uint16]1)
    $escritor.Write([uint16]$quadros.Count)

    $deslocamento = 6 + 16 * $quadros.Count
    foreach ($quadro in $quadros) {
        $tamanho = [int]$quadro[0]
        $dados = [byte[]]$quadro[1]
        $dimensao = if ($tamanho -eq 256) { 0 } else { $tamanho }

        $escritor.Write([byte]$dimensao)
        $escritor.Write([byte]$dimensao)
        $escritor.Write([byte]0)
        $escritor.Write([byte]0)
        $escritor.Write([uint16]1)
        $escritor.Write([uint16]32)
        $escritor.Write([uint32]$dados.Length)
        $escritor.Write([uint32]$deslocamento)
        $deslocamento += $dados.Length
    }

    foreach ($quadro in $quadros) {
        $escritor.Write([byte[]]$quadro[1])
    }
} finally {
    $escritor.Dispose()
    $arquivo.Dispose()
}

Write-Host "Icone gerado: $Saida ($((Get-Item $Saida).Length) bytes)"
