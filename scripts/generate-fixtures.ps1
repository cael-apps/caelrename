[CmdletBinding()]
param(
    [string]$OutDir = ""
)

$ErrorActionPreference = "Stop"

$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot ".."))
if ([string]::IsNullOrWhiteSpace($OutDir)) {
    $OutDir = [System.IO.Path]::Combine($repoRoot, "fixtures", "generated")
}
$targetRoot = [System.IO.Path]::GetFullPath($OutDir)

# Guard against accidental traversal or deletion outside fixtures\generated
$expectedSuffix = [System.IO.Path]::Combine("fixtures", "generated")
if (-not $targetRoot.EndsWith($expectedSuffix, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "Refusing to clean unexpected fixture output path: $targetRoot"
}

function Remove-ReparsePointsAndDirectory {
    param([string]$RootPath)

    if (-not [System.IO.Directory]::Exists($RootPath)) {
        return
    }

    $rootAttr = [System.IO.File]::GetAttributes($RootPath)
    if (($rootAttr -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
        [System.IO.Directory]::Delete($RootPath, $false)
        return
    }

    # Enumerate and unlink any ReparsePoint entries before recursive delete
    $stack = New-Object 'System.Collections.Generic.Stack[string]'
    $stack.Push($RootPath)

    while ($stack.Count -gt 0) {
        $current = $stack.Pop()

        foreach ($file in [System.IO.Directory]::GetFiles($current)) {
            $attr = [System.IO.File]::GetAttributes($file)
            if (($attr -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
                [System.IO.File]::Delete($file)
            }
        }

        foreach ($sub in [System.IO.Directory]::GetDirectories($current)) {
            $attr = [System.IO.File]::GetAttributes($sub)
            if (($attr -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
                try {
                    [System.IO.Directory]::Delete($sub, $false)
                } catch {
                    [System.IO.File]::Delete($sub)
                }
            } else {
                $stack.Push($sub)
            }
        }
    }

    Remove-Item -LiteralPath $RootPath -Recurse -Force
}

function Add-UInt16LE {
    param([System.Collections.Generic.List[byte]]$List, [uint16]$Value)
    $List.AddRange([System.BitConverter]::GetBytes($Value))
}

function Add-UInt32LE {
    param([System.Collections.Generic.List[byte]]$List, [uint32]$Value)
    $List.AddRange([System.BitConverter]::GetBytes($Value))
}

function Add-UInt32BE {
    param([System.Collections.Generic.List[byte]]$List, [uint32]$Value)
    $bytes = [System.BitConverter]::GetBytes($Value)
    [System.Array]::Reverse($bytes)
    $List.AddRange($bytes)
}

function Add-UInt24BE {
    param([System.Collections.Generic.List[byte]]$List, [uint32]$Value)
    $List.Add([byte](($Value -shr 16) -band 0xFF))
    $List.Add([byte](($Value -shr 8) -band 0xFF))
    $List.Add([byte]($Value -band 0xFF))
}

function Write-SyntheticExifJpeg {
    param(
        [string]$Path,
        [string]$Make,
        [string]$Model,
        [string]$DateTimeExif,
        [string]$LensModel,
        [uint16]$Iso,
        [uint32]$Width,
        [uint32]$Height,
        [datetime]$UtcTimestamp
    )

    $heap = New-Object 'System.Collections.Generic.List[byte]'
    $heapBase = 128 # 8 (TIFF hdr) + 54 (IFD0: 4 entries) + 66 (SubIFD: 5 entries)

    function Add-IfdEntryAscii {
        param(
            [System.Collections.Generic.List[byte]]$Ifd,
            [uint16]$Tag,
            [string]$Text
        )
        $raw = [System.Text.Encoding]::ASCII.GetBytes($Text + [char]0)
        Add-UInt16LE $Ifd $Tag
        Add-UInt16LE $Ifd 2 # ASCII
        Add-UInt32LE $Ifd ([uint32]$raw.Length)
        if ($raw.Length -le 4) {
            $Ifd.AddRange($raw)
            for ($i = $raw.Length; $i -lt 4; $i++) {
                $Ifd.Add(0)
            }
        } else {
            $offset = [uint32]($heapBase + $heap.Count)
            Add-UInt32LE $Ifd $offset
            $heap.AddRange($raw)
            if (($heap.Count % 2) -ne 0) {
                $heap.Add(0)
            }
        }
    }

    function Add-IfdEntryShort {
        param(
            [System.Collections.Generic.List[byte]]$Ifd,
            [uint16]$Tag,
            [uint16]$Value
        )
        Add-UInt16LE $Ifd $Tag
        Add-UInt16LE $Ifd 3 # SHORT
        Add-UInt32LE $Ifd 1
        Add-UInt16LE $Ifd $Value
        Add-UInt16LE $Ifd 0
    }

    function Add-IfdEntryLong {
        param(
            [System.Collections.Generic.List[byte]]$Ifd,
            [uint16]$Tag,
            [uint32]$Value
        )
        Add-UInt16LE $Ifd $Tag
        Add-UInt16LE $Ifd 4 # LONG
        Add-UInt32LE $Ifd 1
        Add-UInt32LE $Ifd $Value
    }

    $tiff = New-Object 'System.Collections.Generic.List[byte]'
    # Little-endian TIFF header (8 bytes)
    $tiff.AddRange([byte[]]@(0x49, 0x49, 0x2A, 0x00, 0x08, 0x00, 0x00, 0x00))

    # IFD0 at offset 8 (4 entries, strictly ascending tags)
    Add-UInt16LE $tiff 4
    Add-IfdEntryAscii $tiff 0x010F $Make
    Add-IfdEntryAscii $tiff 0x0110 $Model
    Add-IfdEntryAscii $tiff 0x0132 $DateTimeExif
    Add-IfdEntryLong  $tiff 0x8769 62 # Exif SubIFD offset
    Add-UInt32LE $tiff 0 # Next IFD = none

    # Exif SubIFD at offset 62 (5 entries, strictly ascending tags)
    Add-UInt16LE $tiff 5
    Add-IfdEntryShort $tiff 0x8827 $Iso
    Add-IfdEntryAscii $tiff 0x9003 $DateTimeExif
    Add-IfdEntryLong  $tiff 0xA002 $Width
    Add-IfdEntryLong  $tiff 0xA003 $Height
    Add-IfdEntryAscii $tiff 0xA434 $LensModel
    Add-UInt32LE $tiff 0 # Next IFD = none

    $tiff.AddRange($heap)

    $jpeg = New-Object 'System.Collections.Generic.List[byte]'
    # SOI
    $jpeg.Add(0xFF)
    $jpeg.Add(0xD8)
    # APP1 marker + length (2 + 6 "Exif\0\0" + tiff.Count)
    $jpeg.Add(0xFF)
    $jpeg.Add(0xE1)
    $app1Len = 2 + 6 + $tiff.Count
    $jpeg.Add([byte](($app1Len -shr 8) -band 0xFF))
    $jpeg.Add([byte]($app1Len -band 0xFF))
    $jpeg.AddRange([byte[]]@(0x45, 0x78, 0x69, 0x66, 0x00, 0x00))
    $jpeg.AddRange($tiff)
    # EOI
    $jpeg.Add(0xFF)
    $jpeg.Add(0xD9)

    [System.IO.File]::WriteAllBytes($Path, $jpeg.ToArray())
    [System.IO.File]::SetLastWriteTimeUtc($Path, $UtcTimestamp)
}

function Write-SyntheticTaggedMp3 {
    param(
        [string]$Path,
        [string]$Title,
        [string]$Artist,
        [string]$Album,
        [string]$Track,
        [string]$Disc,
        [string]$Year,
        [string]$Genre
    )

    $frames = New-Object 'System.Collections.Generic.List[byte]'
    $pairs = @(
        @("TIT2", $Title),
        @("TPE1", $Artist),
        @("TALB", $Album),
        @("TRCK", $Track),
        @("TPOS", $Disc),
        @("TYER", $Year),
        @("TCON", $Genre)
    )

    foreach ($pair in $pairs) {
        $idBytes = [System.Text.Encoding]::ASCII.GetBytes($pair[0])
        $valBytes = [System.Text.Encoding]::ASCII.GetBytes($pair[1])
        $frameSize = [uint32](1 + $valBytes.Length)
        $frames.AddRange($idBytes)
        Add-UInt32BE $frames $frameSize
        $frames.Add(0x00) # flags byte 1
        $frames.Add(0x00) # flags byte 2
        $frames.Add(0x00) # ISO-8859-1 encoding
        $frames.AddRange($valBytes)
    }

    $tagLen = $frames.Count
    $out = New-Object 'System.Collections.Generic.List[byte]'
    # ID3v2.3 header
    $out.AddRange([System.Text.Encoding]::ASCII.GetBytes("ID3"))
    $out.Add(0x03) # major version
    $out.Add(0x00) # revision
    $out.Add(0x00) # flags
    # Synchsafe 28-bit size
    $out.Add([byte](($tagLen -shr 21) -band 0x7F))
    $out.Add([byte](($tagLen -shr 14) -band 0x7F))
    $out.Add([byte](($tagLen -shr 7) -band 0x7F))
    $out.Add([byte]($tagLen -band 0x7F))
    $out.AddRange($frames)

    # 4 consecutive valid 417-byte MPEG1 Layer III frames (128 kbps, 44.1 kHz, stereo)
    $mp3Frame = New-Object byte[] 417
    $mp3Frame[0] = 0xFF
    $mp3Frame[1] = 0xFB
    $mp3Frame[2] = 0x90
    $mp3Frame[3] = 0x00
    for ($i = 0; $i -lt 4; $i++) {
        $out.AddRange($mp3Frame)
    }

    [System.IO.File]::WriteAllBytes($Path, $out.ToArray())
}

function Write-SyntheticTaggedFlac {
    param(
        [string]$Path,
        [string]$Title,
        [string]$Artist,
        [string]$Album,
        [string]$Track,
        [string]$Disc,
        [string]$Year,
        [string]$Genre
    )

    $out = New-Object 'System.Collections.Generic.List[byte]'
    $out.AddRange([System.Text.Encoding]::ASCII.GetBytes("fLaC"))

    # STREAMINFO block (not last, type=0, length=34)
    $out.AddRange([byte[]]@(0x00, 0x00, 0x00, 0x22))
    $streamInfo = New-Object byte[] 34
    $headerBytes = [byte[]]@(
        0x10, 0x00, 0x10, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x0A, 0xC4, 0x42, 0xF0,
        0x00, 0x00, 0xAC, 0x44
    )
    [System.Array]::Copy($headerBytes, 0, $streamInfo, 0, $headerBytes.Length)
    $out.AddRange($streamInfo)

    # VORBIS_COMMENT block (last=0x84)
    $vc = New-Object 'System.Collections.Generic.List[byte]'
    $vendor = [System.Text.Encoding]::UTF8.GetBytes("CaelRename")
    Add-UInt32LE $vc ([uint32]$vendor.Length)
    $vc.AddRange($vendor)

    $comments = @(
        "ARTIST=$Artist",
        "ALBUM=$Album",
        "TITLE=$Title",
        "TRACKNUMBER=$Track",
        "DISCNUMBER=$Disc",
        "DATE=$Year",
        "GENRE=$Genre"
    )
    Add-UInt32LE $vc ([uint32]$comments.Count)
    foreach ($c in $comments) {
        $cb = [System.Text.Encoding]::UTF8.GetBytes($c)
        Add-UInt32LE $vc ([uint32]$cb.Length)
        $vc.AddRange($cb)
    }

    $out.Add(0x84) # is_last=1 | VORBIS_COMMENT(4)
    Add-UInt24BE $out ([uint32]$vc.Count)
    $out.AddRange($vc)

    [System.IO.File]::WriteAllBytes($Path, $out.ToArray())
}

Remove-ReparsePointsAndDirectory -RootPath $targetRoot
[System.IO.Directory]::CreateDirectory($targetRoot) | Out-Null

$utf8NoBom = [System.Text.UTF8Encoding]::new($false)

# 1. 01-photos-exif/ (8 valid APP1 EXIF JPEGs)
$photosDir = Join-Path $targetRoot "01-photos-exif"
[System.IO.Directory]::CreateDirectory($photosDir) | Out-Null

$photoSpecs = @(
    @{ Name = "IMG_0042.JPG";        Make = "NordicCam";   Model = "M42 Pro"; Date = "2026:03:12 08:14:22"; Lens = "35mm f/1.8";    Iso = 100;  W = 4000; H = 3000; Utc = [datetime]::new(2026, 3, 12, 8, 14, 22, [System.DateTimeKind]::Utc) },
    @{ Name = "IMG_0043.JPG";        Make = "NordicCam";   Model = "M42 Pro"; Date = "2026:04:08 11:25:09"; Lens = "35mm f/1.8";    Iso = 200;  W = 4000; H = 3000; Utc = [datetime]::new(2026, 4, 8, 11, 25, 9, [System.DateTimeKind]::Utc) },
    @{ Name = "DSC_0198.JPEG";       Make = "SolisOptics"; Model = "X100V";   Date = "2026:05:19 16:40:12"; Lens = "24-70mm f/2.8"; Iso = 400;  W = 6000; H = 4000; Utc = [datetime]::new(2026, 5, 19, 16, 40, 12, [System.DateTimeKind]::Utc) },
    @{ Name = "PXL_9912.JPG";        Make = "Kestrel";     Model = "R7";      Date = "2026:06:22 09:05:44"; Lens = "85mm f/1.4";    Iso = 160;  W = 6000; H = 4000; Utc = [datetime]::new(2026, 6, 22, 9, 5, 44, [System.DateTimeKind]::Utc) },
    @{ Name = "DCIM_1004.JPG";       Make = "Kestrel";     Model = "R7";      Date = "2026:07:14 14:18:30"; Lens = "24-70mm f/2.8"; Iso = 800;  W = 6000; H = 4000; Utc = [datetime]::new(2026, 7, 14, 14, 18, 30, [System.DateTimeKind]::Utc) },
    @{ Name = "IMG_0044 (1).JPG";    Make = "NordicCam";   Model = "M42 Pro"; Date = "2026:08:30 18:02:55"; Lens = "85mm f/1.4";    Iso = 640;  W = 4000; H = 3000; Utc = [datetime]::new(2026, 8, 30, 18, 2, 55, [System.DateTimeKind]::Utc) },
    @{ Name = "IMG_0045_COPY.JPG";   Make = "SolisOptics"; Model = "X100V";   Date = "2026:09:17 07:51:16"; Lens = "35mm f/1.8";    Iso = 1250; W = 6000; H = 4000; Utc = [datetime]::new(2026, 9, 17, 7, 51, 16, [System.DateTimeKind]::Utc) },
    @{ Name = "sunset_raw_01.JPG";   Make = "Kestrel";     Model = "R7";      Date = "2026:11:04 19:45:10"; Lens = "24-70mm f/2.8"; Iso = 1600; W = 6000; H = 4000; Utc = [datetime]::new(2026, 11, 4, 19, 45, 10, [System.DateTimeKind]::Utc) }
)

foreach ($p in $photoSpecs) {
    Write-SyntheticExifJpeg `
        -Path (Join-Path $photosDir $p.Name) `
        -Make $p.Make `
        -Model $p.Model `
        -DateTimeExif $p.Date `
        -LensModel $p.Lens `
        -Iso ([uint16]$p.Iso) `
        -Width ([uint32]$p.W) `
        -Height ([uint32]$p.H) `
        -UtcTimestamp $p.Utc
}

# 2. 02-music-audio/ (4 ID3v2.3 MP3 + 2 VorbisComment FLAC)
$musicDir = Join-Path $targetRoot "02-music-audio"
[System.IO.Directory]::CreateDirectory($musicDir) | Out-Null

$mp3Specs = @(
    @{ Name = "track01_rip.mp3";      Title = "Neon Harbor";    Artist = "Velvet Circuit"; Album = "Glass Horizons"; Track = "1"; Disc = "1"; Year = "2025"; Genre = "Synthwave" },
    @{ Name = "02_unknown_final.MP3"; Title = "Signal Drift";   Artist = "Velvet Circuit"; Album = "Glass Horizons"; Track = "2"; Disc = "1"; Year = "2025"; Genre = "Synthwave" },
    @{ Name = "audio_clip_3.mp3";     Title = "Midnight Glass"; Artist = "Velvet Circuit"; Album = "Glass Horizons"; Track = "3"; Disc = "1"; Year = "2025"; Genre = "Synthwave" },
    @{ Name = "bonus_demo_v2.mp3";    Title = "Horizon Echo";   Artist = "Velvet Circuit"; Album = "Glass Horizons"; Track = "4"; Disc = "1"; Year = "2025"; Genre = "Synthwave" }
)
foreach ($m in $mp3Specs) {
    Write-SyntheticTaggedMp3 `
        -Path (Join-Path $musicDir $m.Name) `
        -Title $m.Title -Artist $m.Artist -Album $m.Album `
        -Track $m.Track -Disc $m.Disc -Year $m.Year -Genre $m.Genre
}

$flacSpecs = @(
    @{ Name = "lossless_05.flac";     Title = "Glacier Light"; Artist = "Aurora Echo"; Album = "Northern Drift"; Track = "5"; Disc = "1"; Year = "2026"; Genre = "Ambient" },
    @{ Name = "master_06_FINAL.FLAC"; Title = "Frostline";     Artist = "Aurora Echo"; Album = "Northern Drift"; Track = "6"; Disc = "1"; Year = "2026"; Genre = "Ambient" }
)
foreach ($f in $flacSpecs) {
    Write-SyntheticTaggedFlac `
        -Path (Join-Path $musicDir $f.Name) `
        -Title $f.Title -Artist $f.Artist -Album $f.Album `
        -Track $f.Track -Disc $f.Disc -Year $f.Year -Genre $f.Genre
}

# 3. 03-web-messy-names/ (14 messy documents & Unicode filenames via [char] arrays)
$messyDir = Join-Path $targetRoot "03-web-messy-names"
[System.IO.Directory]::CreateDirectory($messyDir) | Out-Null

$nameCafe = "caf" + [char]0x00E9 + "_r" + [char]0x00E9 + "sum" + [char]0x00E9 + "_" + [char]0x00FC + "ber_test.TXT"
$nameJa = [string]([char[]]@(0x6771, 0x4EAC, 0x005F, 0x65C5, 0x884C, 0x005F, 0x30E1, 0x30E2)) + "_01.TXT"
$nameUk = [string]([char[]]@(0x043F, 0x0440, 0x0438, 0x0432, 0x0456, 0x0442, 0x005F, 0x0441, 0x0432, 0x0456, 0x0442, 0x005F, 0x043D, 0x043E, 0x0442, 0x0430, 0x0442, 0x043A, 0x0438)) + ".MD"
$nameAr = [string]([char[]]@(0x0645, 0x0644, 0x0641, 0x005F, 0x062A, 0x062C, 0x0631, 0x064A, 0x0628, 0x064A)) + "_01.TXT"

$messyNames = @(
    "   Quarterly Report (FINAL v2)  .PDF",
    "Meeting Notes   2026-04-15 [Draft].DOCX",
    "Hero Banner   (1920x1080)  COPY.PNG",
    "Product_Catalog__v3___FINAL.CSV",
    "Invoice #1042 - Acme Studio.PDF",
    "Release Notes (2026.08.01).MD",
    "userGuide_ScreenShot_01.JPEG",
    "My   Awesome   Slide Deck!!.PPTX",
    "budget_2026_Q3_rev2.XLSX",
    $nameCafe,
    $nameJa,
    $nameUk,
    $nameAr,
    "README"
)
foreach ($name in $messyNames) {
    $p = Join-Path $messyDir $name
    [System.IO.File]::WriteAllText($p, "Synthetic messy filename fixture.`n", $utf8NoBom)
}

# 4. 04-cycles-and-collisions/ (13 edge-case safety files)
$edgeDir = Join-Path $targetRoot "04-cycles-and-collisions"
[System.IO.Directory]::CreateDirectory($edgeDir) | Out-Null

$edgeFiles = [ordered]@{
    "a.txt"               = "Content of A`n"
    "b.txt"               = "Content of B`n"
    "c.txt"               = "Content of C`n"
    "alpha.txt"           = "Case-only alpha`n"
    "beta.txt"            = "Case-only beta`n"
    "gamma.txt"           = "Case-only gamma`n"
    "report_1.txt"        = "Collision test 1`n"
    "report_2.txt"        = "Collision test 2`n"
    "report_10.txt"       = "Collision test 10`n"
    "existing_locked.txt" = "Untouched existing target`n"
    "source_file.txt"     = "Rename me to existing_locked to test non-clobber`n"
    "safe_name.txt"       = "Try renaming to CON, ../evil, or trailing dot`n"
    ".hidden-notes.txt"   = "Hidden fixture file`n"
}
foreach ($kv in $edgeFiles.GetEnumerator()) {
    $fp = Join-Path $edgeDir $kv.Key
    [System.IO.File]::WriteAllText($fp, $kv.Value, $utf8NoBom)
}
$isWindowsOs = ([System.IO.Path]::DirectorySeparatorChar -eq '\')
if ($isWindowsOs) {
    $hiddenPath = Join-Path $edgeDir ".hidden-notes.txt"
    $existingAttr = [System.IO.File]::GetAttributes($hiddenPath)
    [System.IO.File]::SetAttributes($hiddenPath, $existingAttr -bor [System.IO.FileAttributes]::Hidden)
}

# 5. 05-nested-folders/ (3-level nested tree, 6 files)
$nestedDir = Join-Path $targetRoot "05-nested-folders"
$nestedSpecs = @(
    @("Project Alpha\01 Raw Assets",         "Draft_Logo_V1.SVG"),
    @("Project Alpha\01 Raw Assets",         "Draft_Banner_V2.PNG"),
    @("Project Alpha\02 Final Deliverables", "Client_Summary_FINAL.PDF"),
    @("Project Alpha\02 Final Deliverables", "Specs_Sheet_v4.MD"),
    @("Project Beta\Archive 2025",           "Old_Notes_01.TXT"),
    @("Project Beta\Archive 2025",           "Old_Notes_02.TXT")
)
foreach ($spec in $nestedSpecs) {
    $relDir = $spec[0] -replace '\\', [System.IO.Path]::DirectorySeparatorChar
    $dirPath = Join-Path $nestedDir $relDir
    [System.IO.Directory]::CreateDirectory($dirPath) | Out-Null
    [System.IO.File]::WriteAllText((Join-Path $dirPath $spec[1]), "Synthetic nested asset.`n", $utf8NoBom)
}

# 6. 06-large-batch-2500/ (2,500 files for virtualized diff table & batch Undo stress test)
$largeDir = Join-Path $targetRoot "06-large-batch-2500"
[System.IO.Directory]::CreateDirectory($largeDir) | Out-Null
$batchBytes = $utf8NoBom.GetBytes("synthetic batch item`n")
for ($i = 1; $i -le 2500; $i++) {
    $fname = ("batch_{0:D4}_sample_item.dat" -f $i)
    [System.IO.File]::WriteAllBytes((Join-Path $largeDir $fname), $batchBytes)
}

Write-Output "Generated CaelRename test fixtures in $targetRoot"
Write-Output "  01-photos-exif:           $($photoSpecs.Count) files (valid APP1 EXIF JPEGs)"
Write-Output "  02-music-audio:           $($mp3Specs.Count + $flacSpecs.Count) files ($($mp3Specs.Count) ID3v2.3 MP3, $($flacSpecs.Count) VorbisComment FLAC)"
Write-Output "  03-web-messy-names:       $($messyNames.Count) files (ASCII + Latin/CJK/Cyrillic/Arabic)"
Write-Output "  04-cycles-and-collisions: $($edgeFiles.Count) files (cycles, case-only, collisions, hidden)"
Write-Output "  05-nested-folders:        $($nestedSpecs.Count) files (3-level nested tree)"
Write-Output "  06-large-batch-2500:      2500 files"
