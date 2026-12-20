# Exemple de plugin pour Proxboard (ancien format, commande manuelle) : état de ce PC Windows.
# Préférer le paquet plugins\etat-pc\, détecté automatiquement par l'appli.
# Dans l'appli : ＋ → Source « Commande / script » →
#   powershell -NoProfile -ExecutionPolicy Bypass -File "<dossier de Proxboard>\plugins\exemple-pc.ps1"
# Le script doit seulement écrire du JSON sur la sortie standard.
# Format complet (manifeste, paramètres, éléments) : voir plugins\README.md.

[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

$os     = Get-CimInstance Win32_OperatingSystem
$cpu    = (Get-CimInstance Win32_Processor | Measure-Object -Property LoadPercentage -Average).Average
$disque = Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='C:'"

$ramTotal = [math]::Round($os.TotalVisibleMemorySize / 1MB, 1)          # Go
$ramLibre = [math]::Round($os.FreePhysicalMemory / 1MB, 1)
$ramPct   = [math]::Round(100 * ($ramTotal - $ramLibre) / $ramTotal)
$cTotal   = [math]::Round($disque.Size / 1GB)
$cLibre   = [math]::Round($disque.FreeSpace / 1GB)
$cPct     = [math]::Round(100 * ($cTotal - $cLibre) / $cTotal)
$uptime   = (Get-Date) - $os.LastBootUpTime

$badge = if ($cPct -ge 90) { @{ texte = "DISQUE PLEIN"; couleur = "rouge" } }
         else              { @{ texte = "EN LIGNE";     couleur = "vert"  } }

@{
    titre      = $env:COMPUTERNAME
    sous_titre = $os.Caption
    badge      = $badge
    elements   = @(
        @{ type = "cercle"; valeur = $cpu; texte = "$cpu %"
           lignes = @(
               @{ libelle = "Processeur";      valeur = "$cpu %" }
               @{ libelle = "Allumé depuis";   valeur = "{0} j {1} h" -f $uptime.Days, $uptime.Hours }
               @{ libelle = "Utilisateur";     valeur = $env:USERNAME }
           ) }
        @{ type = "barre"; libelle = "Mémoire"; valeur = $ramPct; texte = "$($ramTotal - $ramLibre) / $ramTotal Go" }
        @{ type = "barre"; libelle = "Disque C:"; valeur = $cPct; texte = "$cLibre Go libres" }
    )
} | ConvertTo-Json -Depth 6 -Compress
