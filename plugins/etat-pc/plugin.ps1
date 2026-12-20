# Plugin « État du PC » pour Proxboard.
# Paramètres reçus en variables d'environnement : $env:PD_DISQUE, $env:PD_SEUIL
# Le script écrit UN objet JSON sur la sortie standard (voir plugins\README.md).

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

try {
    $lecteur = if ($env:PD_DISQUE) { $env:PD_DISQUE.Trim().TrimEnd('\') } else { 'C:' }
    $seuil   = if ($env:PD_SEUIL) { [double]($env:PD_SEUIL -replace ',', '.') } else { 90 }

    $os     = Get-CimInstance Win32_OperatingSystem
    $cpu    = [math]::Round((Get-CimInstance Win32_Processor | Measure-Object -Property LoadPercentage -Average).Average)
    $disque = Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='$lecteur'"
    if (-not $disque) { throw "Lecteur $lecteur introuvable" }

    $ramTotal = [math]::Round($os.TotalVisibleMemorySize / 1MB, 1)   # Go
    $ramLibre = [math]::Round($os.FreePhysicalMemory / 1MB, 1)
    $ramUtil  = [math]::Round($ramTotal - $ramLibre, 1)
    $ramPct   = [math]::Round(100 * $ramUtil / $ramTotal)
    $dTotal   = [math]::Round($disque.Size / 1GB)
    $dLibre   = [math]::Round($disque.FreeSpace / 1GB)
    $dPct     = [math]::Round(100 * ($dTotal - $dLibre) / $dTotal)
    $uptime   = (Get-Date) - $os.LastBootUpTime

    $badge = if ($dPct -ge $seuil) { @{ texte = "DISQUE PLEIN"; couleur = "rouge" } }
             else                  { @{ texte = "EN LIGNE";     couleur = "vert"  } }

    @{
        titre      = $env:COMPUTERNAME
        sous_titre = $os.Caption
        badge      = $badge
        elements   = @(
            @{ type = "cercle"; valeur = $cpu; texte = "$cpu %"
               lignes = @(
                   @{ libelle = "Processeur";    valeur = "$cpu %" }
                   @{ libelle = "Allumé depuis"; valeur = "{0} j {1} h" -f $uptime.Days, $uptime.Hours }
                   @{ libelle = "Utilisateur";   valeur = $env:USERNAME }
               ) }
            @{ type = "barre"; libelle = "Mémoire"; valeur = $ramPct; texte = "$ramUtil / $ramTotal Go" }
            @{ type = "barre"; libelle = "Disque $lecteur"; valeur = $dPct; texte = "$dLibre Go libres"
               couleur = $(if ($dPct -ge $seuil) { "rouge" } else { "accent" }) }
        )
    } | ConvertTo-Json -Depth 8 -Compress
}
catch {
    # Convention : en cas d'erreur, renvoyer { "erreur": "message" }
    @{ erreur = $_.Exception.Message } | ConvertTo-Json -Compress
}
