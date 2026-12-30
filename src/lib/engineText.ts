import type { Lang } from "../i18n";

/** German texts for the English strings the health check engine returns
 * (optregistry.rs, optimizer.rs, tweaks.rs revert errors). Exact matches
 * first, then patterns for formatted messages; anything unknown stays
 * English, so a missing entry never hides information. */
const DE: Record<string, string> = {
  "The saved process level changed. Review the preview again.": "Die gespeicherte Prozessstufe hat sich geändert. Prüfe die Vorschau erneut.",
  "RestartApps could not be read.": "RestartApps konnte nicht gelesen werden.",
  "Service dependencies could not be read.": "Die Dienstabhängigkeiten konnten nicht gelesen werden.",
  "The existing priority is not a DWORD and was left unchanged.": "Der vorhandene Prioritätswert ist kein DWORD und wurde nicht geändert.",
  "IFEO: The priority has changed.": "Die Priorität wurde inzwischen geändert.",
  "The program was already closed.": "Das Programm war schon geschlossen.",
  "This process belongs to AD HyperOptimize.": "Dieser Prozess gehört zu AD HyperOptimize.",
  "This PC has too much memory for it.": "Das geht nicht, weil dieser PC zu viel Arbeitsspeicher dafür hat.",
  "This entry no longer exists.": "Diesen Eintrag gibt es nicht mehr.",
  "Another change is still running.": "Eine andere Änderung läuft noch.",
  "Windows did not keep the change.": "Windows hat die Änderung nicht übernommen.",
  "Changing background processes requires administrator rights.": "Zum Ändern der Hintergrundprozesse braucht die App Administratorrechte.",
  "Turns off Memory integrity (HVCI). Independent tests measured a few percent more average FPS without it and much more in some CPU-bound games; many games show no difference. It weakens protection against kernel attacks.":
    "Schaltet die Speicher-Integrität (HVCI) aus. Unabhängige Tests maßen ohne sie im Schnitt einige Prozent mehr FPS und in manchen CPU-lastigen Spielen deutlich mehr; viele Spiele zeigen keinen Unterschied. Schwächt den Schutz vor Angriffen auf den Kernel.",
  "Only for gaming PCs where you accept the security trade-off; some anti-cheat or work policies require it on. Never applied automatically; measure FPS before and after.":
    "Nur für Gaming-PCs, wenn du die Sicherheits-Abwägung in Kauf nimmst; manche Anti-Cheats oder Arbeitsrichtlinien verlangen sie eingeschaltet. Nie automatisch; FPS vorher und nachher messen.",
  "Memory integrity is locked by UEFI or set by Group Policy; the app does not change it.":
    "Die Speicher-Integrität ist per UEFI gesperrt oder per Gruppenrichtlinie gesetzt; die App ändert sie nicht.",
  "Memory integrity is not on, so there is nothing to turn off.":
    "Die Speicher-Integrität ist nicht eingeschaltet, es gibt also nichts auszuschalten.",
  "The NVIDIA Control Panel is not installed. Get it from the Microsoft Store (\"NVIDIA Control Panel\") or use the NVIDIA App.":
    "Die NVIDIA-Systemsteuerung ist nicht installiert. Im Microsoft Store („NVIDIA Control Panel“) holen oder die NVIDIA App verwenden.",
  "Windows blocks this setting for apps (UCPD protection), so nothing was changed. Set it with Group Policy instead: gpedit.msc > Computer Configuration > Administrative Templates > Windows Components > Widgets > Allow Widgets = Disabled.":
    "Windows sperrt diese Einstellung für Programme (UCPD-Schutz), daher wurde nichts geändert. Stattdessen per Gruppenrichtlinie setzen: gpedit.msc > Computerkonfiguration > Administrative Vorlagen > Windows-Komponenten > Widgets > Widgets zulassen = Deaktiviert.",
  "Windows blocks this setting for apps (UCPD protection), so nothing was changed. Turn it off in Settings > Personalization > Taskbar > Widgets.":
    "Windows sperrt diese Einstellung für Programme (UCPD-Schutz), daher wurde nichts geändert. Stattdessen unter Einstellungen > Personalisierung > Taskleiste > Widgets ausschalten.",
  // ── optregistry: benefit / when ───────────────────────────────────────────
  "Windows treats the hardware clock as UTC instead of local time. Your selected time zone stays the same.":
    "Windows liest die Hardware-Uhr als UTC statt als Ortszeit. Deine eingestellte Zeitzone bleibt erhalten.",
  "Useful for dual boot if the other operating system also uses UTC and the clock jumps when you switch systems.":
    "Sinnvoll bei Dual-Boot, wenn das andere Betriebssystem UTC nutzt und die Uhr nach dem Wechsel um eine oder mehrere Stunden falsch geht.",
  "Lets you open Task Manager again if a policy for your account blocks it.":
    "Hebt die Sperre auf, wenn Windows beim Öffnen meldet, dass der Task-Manager durch den Administrator deaktiviert wurde.",
  "Re-enables Command Prompt (cmd.exe) and batch files if this user policy blocks them.":
    "Gibt die Eingabeaufforderung (cmd.exe) und Batchdateien wieder frei, wenn die Richtlinie für dein Konto sie sperrt.",
  "Lets you open Registry Editor (regedit.exe) again if this user policy blocks it. Registry access permissions stay the same.":
    "Hebt die Startsperre für regedit.exe in deinem Konto auf. Welche Registrierungsschlüssel du bearbeiten darfst, bleibt unverändert.",
  "Restores access to Control Panel and Windows Settings if this user policy blocks them.":
    "Gibt die Systemsteuerung und die Windows-Einstellungen wieder frei, wenn die Richtlinie für dein Konto den Zugriff sperrt.",
  "Only needed if access is blocked. Policies managed by your organization can override this local setting.":
    "Nur nötig, wenn der Zugriff gesperrt ist. Auf verwalteten PCs kann deine Organisation die Sperre erneut setzen.",
  "Explorer blocks launches of every executable name on this account's blocklist. Other launchers can still start those programs.":
    "Der Explorer verweigert den Start aller Programme, deren Dateiname auf deiner Sperrliste steht. Andere Programme können diese Dateien weiterhin starten.",
  "Review existing entries before enabling the list. An empty list blocks nothing.":
    "Prüfe vor dem Einschalten die vorhandenen Einträge. Eine leere Liste sperrt nichts.",
  "Stops the Office 2016 Telemetry Agent from logging usage and uploading its logs for this account.":
    "Der Telemetrie-Agent von Office 2016 zeichnet für dein Konto keine Nutzungsdaten mehr auf und lädt seine Protokolle nicht mehr hoch.",
  "Applies to the legacy Telemetry Dashboard. Restart Office after changing the policy.":
    "Betrifft das alte Office-Telemetriedashboard. Starte Office nach der Änderung neu.",
  "Asks Microsoft 365 Apps to send neither required nor optional diagnostic data for this account.":
    "Gibt Microsoft 365 für dein Konto vor, weder erforderliche noch optionale Diagnosedaten zu senden.",
  "Requires an Office edition that supports this policy. Restart Office for it to take effect.":
    "Wirkt in Office-Editionen, die diese Richtlinie unterstützen, nach dem nächsten Start der Office-Apps.",
  "Turns off the Copilot built into older Windows versions for this account. The separate Copilot app stays installed.":
    "Schaltet den in ältere Windows-Versionen integrierten Copilot für dein Konto ab. Die separate Copilot-App bleibt installiert.",
  "Use this for the legacy Windows integration. Edge has its own setting.":
    "Für die ältere Windows-Integration. Die Seitenleiste von Edge hat einen eigenen Schalter.",
  "Hides the Edge sidebar for all users, including Copilot and the other sidebar apps.":
    "Blendet die Edge-Seitenleiste für alle Konten auf diesem PC aus, einschließlich Copilot und aller anderen Apps in der Leiste.",
  "Applies to Edge versions that support the sidebar policy.":
    "Für Edge-Versionen, die die Richtlinie für die Seitenleiste unterstützen.",
  "Prevents Windows Recall from saving screen snapshots on this PC.":
    "Verhindert, dass Windows Recall Momentaufnahmen deines Bildschirms auf diesem PC speichert.",
  "Only relevant on Copilot+ PCs that support Recall.":
    "Nur auf Copilot+ PCs mit Unterstützung für Windows Recall relevant.",
  "Restores Windows Game Mode: Windows prioritises the game and Windows Update does not install drivers or show restart notifications while you play.":
    "Stellt den Windows-Spielmodus wieder her: Windows bevorzugt das Spiel, und Windows Update installiert während des Spielens keine Treiber und zeigt keine Neustart-Hinweise.",
  "Only relevant when Game Mode was turned off; it is on by default.":
    "Nur relevant, wenn der Spielmodus ausgeschaltet wurde; standardmäßig ist er an.",
  "Stops Game Bar capture from recording in the background, which uses the GPU video encoder and disk while you play.":
    "Beendet die Hintergrundaufnahme der Game Bar, die während des Spielens den Video-Encoder der GPU und die Festplatte nutzt.",
  "Helps when background recording/capture was enabled. Turn it back on if you use Game Bar clips.":
    "Hilft, wenn die Hintergrundaufnahme eingeschaltet war. Wieder einschalten, wenn du Game-Bar-Clips nutzt.",
  "Makes cursor movement independent of mouse speed, so aim is consistent. Does not change FPS.":
    "Macht die Zeigerbewegung unabhängig von der Mausgeschwindigkeit, damit das Zielen gleichmäßig ist. Ändert die FPS nicht.",
  "Useful for mouse-aimed games. Changes how the desktop cursor feels, so it is never applied automatically.":
    "Sinnvoll für Spiele, in denen mit der Maus gezielt wird. Verändert das Gefühl des Mauszeigers am Desktop, deshalb nie automatisch.",
  "Lets the GPU schedule its own work. Required for DLSS Frame Generation; otherwise effects range from small gains to none or regressions depending on game and driver.":
    "Lässt die GPU ihre Arbeit selbst planen. Pflicht für DLSS Frame Generation; sonst reicht die Wirkung je nach Spiel und Treiber von kleinen Gewinnen über keine bis zu Verschlechterungen.",
  "Needs a GPU and driver that support it (WDDM 2.7+). Support cannot be confirmed before restart, so it is never applied automatically.":
    "Braucht eine GPU und einen Treiber, die es unterstützen (WDDM 2.7+). Die Unterstützung lässt sich erst nach dem Neustart bestätigen, deshalb nie automatisch.",
  "Keeps CPU clocks higher at idle, which can reduce ramp-up latency. On modern CPUs Balanced already boosts quickly; gains are usually small and power use rises.":
    "Hält die CPU-Takte im Leerlauf höher, was die Hochlaufzeit verkürzen kann. Moderne CPUs takten auch mit „Ausbalanciert“ schnell hoch; der Gewinn ist meist klein, der Stromverbrauch steigt.",
  "Desktops only. Not offered on laptops or systems without the High performance plan (Modern Standby).":
    "Nur für Desktop-PCs. Wird auf Laptops und Systemen ohne Höchstleistungsplan (Modern Standby) nicht angeboten.",
  "Restores TCP receive-window auto-tuning to the Windows default. A disabled or restricted level limits download throughput on fast connections.":
    "Stellt das automatische Anpassen des TCP-Empfangsfensters auf den Windows-Standard zurück. Eine abgeschaltete oder eingeschränkte Stufe bremst Downloads auf schnellen Leitungen.",
  "Only relevant when auto-tuning was changed from Normal.":
    "Nur relevant, wenn das Autotuning von „Normal“ geändert wurde.",
  "Restores Receive Side Scaling, which spreads network processing across CPU cores. It is on by default.":
    "Stellt Receive Side Scaling wieder her, das die Netzwerkverarbeitung auf mehrere CPU-Kerne verteilt. Standardmäßig an.",
  "Only relevant when RSS was turned off.": "Nur relevant, wenn RSS ausgeschaltet wurde.",
  "Deletes hiberfil.sys and frees disk space roughly the size of a large part of your RAM. Also disables Fast Startup.":
    "Löscht hiberfil.sys und gibt Speicherplatz in der Größenordnung eines großen Teils deines RAMs frei. Schaltet auch den Schnellstart ab.",
  "Offered only on desktops whose system drive is low on space. Not a performance change.":
    "Wird nur Desktop-PCs mit knappem Platz auf dem Systemlaufwerk angeboten. Keine Leistungsänderung.",
  "Can fix flickering, black screens or stutter caused by Multiplane Overlay on some driver/monitor combinations.":
    "Kann Flackern, schwarze Bildschirme oder Ruckler beheben, die Multiplane Overlay bei manchen Treiber-/Monitor-Kombinationen verursacht.",
  "Only if you actually see those symptoms. Reportedly ignored on newer Windows builds.":
    "Nur wenn du diese Symptome wirklich hast. Neuere Windows-Builds ignorieren es Berichten zufolge.",
  "Can fix USB devices that disconnect or lag after idle.":
    "Kann USB-Geräte reparieren, die nach Leerlauf die Verbindung verlieren oder verzögert reagieren.",
  "Only for that problem; desktops only. Applies to the current power plan.":
    "Nur bei diesem Problem und nur auf Desktop-PCs. Gilt für den aktuellen Energieplan.",
  "Makes shutdown a full shutdown. Helps dual-boot setups and drivers that misbehave after Fast Startup.":
    "Macht Herunterfahren zu einem vollständigen Herunterfahren. Hilft bei Dual-Boot und Treibern, die nach dem Schnellstart Probleme machen.",
  "Only for those cases. Already implied by disabling hibernation.":
    "Nur in diesen Fällen. Ist bei abgeschaltetem Ruhezustand bereits enthalten.",
  "No reliable evidence of a performance gain.": "Kein verlässlicher Beleg für einen Leistungsgewinn.",
  "Only affects threads registered with the multimedia scheduler; most games do not register.":
    "Betrifft nur Threads, die beim Multimedia-Scheduler registriert sind; die meisten Spiele tun das nicht.",
  "Only affects threads that register with the MMCSS \"Games\" task.":
    "Betrifft nur Threads, die sich bei der MMCSS-Aufgabe „Games“ registrieren.",
  "0x26 is the same scheduling as the Windows client default.":
    "0x26 entspricht der Standard-Planung von Windows-Client-Systemen.",
  "Power throttling targets background apps; a foreground game is not throttled. Harmful on laptops and hybrid CPUs.":
    "Die Energiedrosselung trifft Hintergrund-Apps; ein Spiel im Vordergrund wird nicht gedrosselt. Schädlich auf Laptops und CPUs mit P- und E-Kernen.",
  "Effect not established; global flags are largely ignored for modern DX12/flip-model games.":
    "Wirkung nicht belegt; moderne DX12-/Flip-Model-Spiele ignorieren die globalen Werte weitgehend.",
  "Per-game compatibility settings are the reliable control.":
    "Zuverlässig steuern lässt es sich über die Kompatibilitätseinstellungen des einzelnen Spiels.",
  "Startup apps launch sooner after sign-in. No effect on games.":
    "Autostart-Programme starten nach der Anmeldung früher. Keine Wirkung auf Spiele.",
  "Changes how Windows looks or behaves; not a performance change.":
    "Ändert Aussehen oder Verhalten von Windows; keine Leistungsänderung.",
  "Turns off shell animations and shadows. No measurable gain on GPUs from the last decade.":
    "Schaltet Animationen und Schatten der Oberfläche ab. Auf GPUs der letzten zehn Jahre kein messbarer Gewinn.",
  "Menus open faster.": "Menüs öffnen sich schneller.",
  "Fewer Game Bar pop-ups.": "Weniger Game-Bar-Einblendungen.",
  "Prefetching costs little on SSDs and still helps on hard disks; not offered when a hard disk is present.":
    "Prefetching kostet auf SSDs wenig und hilft Festplatten weiterhin; wird nicht angeboten, wenn eine Festplatte verbaut ist.",
  "Slows or breaks Start menu, Outlook and Settings search.":
    "Verlangsamt oder stört die Suche in Startmenü, Outlook und Einstellungen.",
  "Windows already disables short names on new non-system volumes; old installers may need them.":
    "Windows schaltet Kurznamen auf neuen Nicht-System-Laufwerken bereits ab; alte Installer brauchen sie eventuell.",
  "Stops Edge background apps after the last window closes. WebView2 is unaffected.": "Beendet Edge-Hintergrund-Apps, wenn das letzte Fenster geschlossen wird. WebView2 bleibt unverändert.",
  "Background extensions and their notifications stop when Edge closes.": "Hintergrunderweiterungen und ihre Benachrichtigungen stoppen beim Schließen von Edge.",
  "Stops Windows from reopening restartable apps at the next sign-in.": "Windows öffnet deine Apps nach der nächsten Anmeldung nicht mehr von selbst.",
  "After a restart you need to reopen those apps yourself.": "Nach einem Neustart musst du diese Apps selbst wieder öffnen.",
  "Hides personalized website recommendations in the Start menu for this account.": "Blendet persönliche Website-Empfehlungen im Startmenü für dieses Konto aus.",
  "Other recommendations remain visible.": "Andere Empfehlungen bleiben sichtbar.",
  "Requires Windows 11 Pro, Enterprise or Education, build 22621.1928 or later.": "Erfordert Windows 11 Pro, Enterprise oder Education ab Build 22621.1928.",
  "Clear the shader cache only if graphics glitches or crashes appear after an update. Expect some stutter while shaders recompile.": "Leere den Shader-Cache nur bei Grafikfehlern oder Abstürzen nach einem Update. Bis die Shader neu kompiliert sind, kann es ruckeln.",
  "Stops Edge from preloading at sign-in.": "Edge lädt nach der Anmeldung nicht mehr vor.",
  "Edge will show \"managed by your organization\".": "Edge zeigt danach „Von Ihrer Organisation verwaltet“.",
  "Fax is manual-start and idle when unused.": "Fax startet manuell und ist ungenutzt im Leerlauf.",
  "Often absent on Windows 11.": "Fehlt unter Windows 11 oft.",
  "Stops offline map updates.": "Beendet Updates der Offlinekarten.",
  "Breaks repair of moved-file shortcuts on network shares.":
    "Verknüpfungen zu verschobenen Dateien auf Netzwerkfreigaben werden nicht mehr repariert.",
  "Breaks Windows Insider builds.": "Windows-Insider-Builds funktionieren nicht mehr.",
  "Diagnostics Hub collector used by Visual Studio; idle otherwise.":
    "Diagnosehub-Sammeldienst für Visual Studio; sonst im Leerlauf.",
  "Reduces data collection or ads; not a performance change.":
    "Weniger Datensammlung oder Werbung; keine Leistungsänderung.",
  "Feedback Hub diagnostics stop working.": "Diagnosedaten im Feedback-Hub funktionieren nicht mehr.",
  "Also removes File Explorer search suggestions.": "Entfernt auch die Suchvorschläge im Datei-Explorer.",
  "Stops sharing update data with other PCs.": "Teilt keine Update-Daten mehr mit anderen PCs.",
  "Updates for several PCs on one network may download more data.":
    "Bei mehreren PCs im selben Netz laden Updates eventuell mehr Daten herunter.",
  "Crash reports for troubleshooting are no longer created.":
    "Absturzberichte zur Fehlersuche werden nicht mehr erstellt.",
  "Removes the Widgets board and its news feed.": "Entfernt das Widget-Board und seinen Newsfeed.",
  "Removes search highlights.": "Entfernt die Suchhighlights.",
  "Stops media and USB drives from starting programs on insert (security hygiene).":
    "Medien und USB-Laufwerke starten beim Einstecken keine Programme mehr (Sicherheitsgewohnheit).",
  "Keeps all cores unparked.": "Hält alle Kerne aktiv.",
  "Defeats the core parking AMD dual-CCD X3D and Intel hybrid CPUs rely on to keep games on the right cores; High performance plans already unpark cores.":
    "Hebelt das Core Parking aus, mit dem AMD-Dual-CCD-X3D- und Intel-Hybrid-CPUs Spiele auf den richtigen Kernen halten; Höchstleistungspläne aktivieren die Kerne bereits.",
  "The services are already manual-start; forcing them off can break Game Pass and Xbox sign-in.":
    "Die Dienste starten bereits manuell; sie zwangsweise abzuschalten kann Game Pass und die Xbox-Anmeldung stören.",
  "TCPNoDelay is not read by Windows; games set Nagle per socket, and most shooters (incl. Rainbow Six Siege) use UDP.":
    "Windows liest TCPNoDelay nicht; Spiele setzen Nagle pro Socket, und die meisten Shooter (auch Rainbow Six Siege) nutzen UDP.",
  "Only matters for servers exhausting ports.": "Betrifft nur Server, denen die Ports ausgehen.",
  "Only affects the SMB file-sharing server.": "Betrifft nur den SMB-Dateifreigabe-Server.",
  "Windows does not reserve 20 % bandwidth; this is a long-standing myth.":
    "Windows reserviert keine 20 % Bandbreite; das ist ein alter Mythos.",
  "Already disabled by default on Windows 10/11 client editions.":
    "Auf Windows-10/11-Client-Editionen standardmäßig bereits deaktiviert.",
  "Already manual-start by default.": "Startet standardmäßig bereits manuell.",
  "No measurable effect with modern memory management.":
    "Mit moderner Speicherverwaltung kein messbarer Effekt.",
  "Since Windows 10 1803 last-access updates are system-managed and already off on most volumes.":
    "Seit Windows 10 1803 verwaltet das System die Zugriffszeitstempel selbst; auf den meisten Laufwerken sind sie bereits aus.",
  "The Cortana app was retired.": "Die Cortana-App wurde eingestellt.",
  "Windows 11 removed this global setting; it only works on Windows 10.":
    "Windows 11 hat diese globale Einstellung entfernt; sie wirkt nur unter Windows 10.",

  // ── optregistry: eligibility ───────────────────────────────────────────────
  "Not for laptops or battery-powered systems.": "Nicht für Laptops oder akkubetriebene Systeme.",
  "Only applies to Windows 10.": "Gilt nur für Windows 10.",
  "This system has no High performance power plan (Modern Standby).":
    "Dieses System hat keinen Höchstleistungsplan (Modern Standby).",
  "No dedicated GPU detected.": "Keine dedizierte GPU erkannt.",
  "A hard disk is present; prefetching still helps it.": "Eine Festplatte ist verbaut; Prefetching hilft ihr weiterhin.",
  "Not suitable for AMD dual-CCD X3D CPUs.": "Nicht geeignet für AMD-Dual-CCD-X3D-CPUs.",
  "Not suitable for CPUs with performance and efficiency cores.": "Nicht geeignet für CPUs mit P- und E-Kernen.",
  "The system drive has enough free space.": "Auf dem Systemlaufwerk ist genug Platz frei.",

  // ── optimizer: diagnosis ───────────────────────────────────────────────────
  "A previous attempt did not finish. Check the undo history.":
    "Ein früherer Versuch wurde nicht abgeschlossen. Prüfe den Rückgängig-Verlauf.",
  "Retired: no measurable benefit.": "Ausgemustert: kein messbarer Nutzen.",
  "This setting does not exist on this system.": "Diese Einstellung gibt es auf diesem System nicht.",
  "An equivalent or stronger setting is already active.": "Eine gleichwertige oder stärkere Einstellung ist bereits aktiv.",
  "Applied. No proven performance benefit; keep it only if you want its side effect.":
    "Angewendet. Kein belegter Leistungsnutzen; nur behalten, wenn du den Nebeneffekt willst.",
  "Only some of its values are set. Undo and apply again to repair it.":
    "Nur ein Teil der Werte ist gesetzt. Zum Reparieren rückgängig machen und neu anwenden.",
  "Correctly configured.": "Richtig eingestellt.",
  "The current state cannot be read on this system.": "Der aktuelle Zustand lässt sich auf diesem System nicht auslesen.",
  "Not part of one-click optimization.": "Nicht Teil der Ein-Klick-Optimierung.",
  "Not needed on this system.": "Auf diesem System nicht nötig.",
  "Needs administrator rights.": "Braucht Administratorrechte.",
  "Unknown optimization.": "Unbekannte Optimierung.",

  // ── optimizer: apply / reset outcomes ──────────────────────────────────────
  "The setting was confirmed in Windows; it takes effect after a restart.":
    "Die Einstellung wurde in Windows bestätigt; sie wirkt nach einem Neustart.",
  "The setting was confirmed in Windows; some programs pick it up after you sign out.":
    "Die Einstellung wurde in Windows bestätigt; manche Programme übernehmen sie erst nach dem Abmelden.",
  "The setting was confirmed in Windows.": "Die Einstellung wurde in Windows bestätigt.",
  "The command ran, but Windows offers no way to read this setting back.":
    "Der Befehl lief, aber Windows bietet keine Möglichkeit, diese Einstellung zurückzulesen.",
  "Reset; the original value was confirmed in Windows.":
    "Zurückgesetzt; der Originalwert wurde in Windows bestätigt.",
  "The original value is identical to this setting (Windows default); nothing to change.":
    "Der Originalwert entspricht dieser Einstellung (Windows-Standard); nichts zu ändern.",
  "Still active after the reset: another tool, a policy or another page of this app sets it again.":
    "Nach dem Zurücksetzen weiter aktiv: Ein anderes Programm, eine Richtlinie oder eine andere Seite dieser App setzt den Wert erneut.",
  "Only partly reset. Check the undo history.": "Nur teilweise zurückgesetzt. Prüfe den Rückgängig-Verlauf.",
  "Reset ran; Windows offers no way to read this setting back.":
    "Zurücksetzen lief; Windows bietet keine Möglichkeit, diese Einstellung zurückzulesen.",
  "The setting could not be read back.": "Die Einstellung ließ sich nicht zurücklesen.",
  "Already applied.": "Bereits angewendet.",

  // ── optimizer: gaming setup checks ─────────────────────────────────────────
  "Memory speed": "RAM-Takt",
  "Windows did not report the configured memory speed.": "Windows hat den eingestellten RAM-Takt nicht gemeldet.",
  "The rated speed comes from the modules' part number. Enable XMP (Intel) or EXPO/DOCP (AMD) in the BIOS, then check stability. Faster memory mainly helps CPU-bound games.":
    "Der Nenntakt stammt aus der Teilenummer der Module. XMP (Intel) bzw. EXPO/DOCP (AMD) im BIOS einschalten und danach die Stabilität prüfen. Schnellerer RAM hilft vor allem CPU-limitierten Spielen.",
  "The part number does not reveal the kit's rating. If the label on your modules shows a higher speed, enable XMP/EXPO in the BIOS.":
    "Die Teilenummer verrät den Nenntakt des Kits nicht. Steht auf dem Etikett der Module ein höherer Takt, XMP/EXPO im BIOS einschalten.",
  "The part number does not reveal the kit's rating; this speed is above the standard base speeds.":
    "Die Teilenummer verrät den Nenntakt des Kits nicht; dieser Takt liegt über den Standard-Grundtakten.",
  "Display refresh rate": "Bildwiederholrate",
  "The active displays could not be read.": "Die aktiven Bildschirme ließen sich nicht auslesen.",
  "Displays run at their highest refresh rate": "Die Bildschirme laufen mit ihrer höchsten Bildwiederholrate",
  "Optimizations for windowed games: on": "Optimierungen für Spiele im Fenstermodus: an",
  "DirectX 10/11 games in windowed or borderless mode use the modern presentation model (lower latency, Auto HDR and VRR in windowed mode).":
    "DirectX-10/11-Spiele im Fenster- oder randlosen Modus nutzen das moderne Darstellungsmodell (geringere Latenz, Auto HDR und VRR im Fenstermodus).",
  "Optimizations for windowed games: off": "Optimierungen für Spiele im Fenstermodus: aus",
  "Turning it on lets DirectX 10/11 games in windowed or borderless mode use the modern presentation model, with lower latency. Turn it off again if a game misbehaves.":
    "Eingeschaltet nutzen DirectX-10/11-Spiele im Fenster- oder randlosen Modus das moderne Darstellungsmodell mit geringerer Latenz. Wieder ausschalten, wenn ein Spiel Probleme macht.",
  "Optimizations for windowed games: Windows default": "Optimierungen für Spiele im Fenstermodus: Windows-Standard",
  "Not set explicitly. Check it under Settings > Display > Graphics; it can lower latency for DirectX 10/11 games in windowed or borderless mode.":
    "Nicht ausdrücklich gesetzt. Unter Einstellungen > Anzeige > Grafik prüfen; es kann die Latenz von DirectX-10/11-Spielen im Fenster- oder randlosen Modus senken.",
  "Variable refresh rate for all games: on": "Variable Bildwiederholrate für alle Spiele: an",
  "Games without their own VRR support also use G-SYNC/FreeSync.": "Auch Spiele ohne eigene VRR-Unterstützung nutzen G-SYNC/FreeSync.",
  "Variable refresh rate for all games: off": "Variable Bildwiederholrate für alle Spiele: aus",
  "Only useful if your monitor supports G-SYNC, FreeSync or VRR: then games without their own VRR support can use it too.":
    "Nur sinnvoll, wenn dein Monitor G-SYNC, FreeSync oder VRR unterstützt: Dann können es auch Spiele ohne eigene VRR-Unterstützung nutzen.",
  "Resizable BAR": "Resizable BAR",
  "Only NVIDIA GPUs can be checked here (via nvidia-smi). For AMD, see Smart Access Memory in AMD Software or the BIOS.":
    "Hier lassen sich nur NVIDIA-GPUs prüfen (über nvidia-smi). Bei AMD unter Smart Access Memory in der AMD Software oder im BIOS nachsehen.",
  "nvidia-smi did not report the BAR1 size.": "nvidia-smi hat die BAR1-Größe nicht gemeldet.",
  "Resizable BAR is active": "Resizable BAR ist aktiv",
  "Resizable BAR is off": "Resizable BAR ist aus",

  // ── optimizer: system checks ───────────────────────────────────────────────
  "Plan the update to the next Windows version.": "Plane das Update auf die nächste Windows-Version.",
  "Below about 10% free space, Windows updates and the page file can fail. Free up space with Cleanup or Disk analyzer.":
    "Unter etwa 10 % freiem Platz können Windows-Updates und die Auslagerungsdatei scheitern. Mit Bereinigung oder Festplattenanalyse Platz schaffen.",
  "The page file is disabled": "Die Auslagerungsdatei ist abgeschaltet",
  "Without a page file, programs can crash when memory runs out and no crash dumps are written. Re-enable automatic management under Advanced perf tweaks.":
    "Ohne Auslagerungsdatei können Programme abstürzen, wenn der Speicher voll ist, und es werden keine Absturzabbilder geschrieben. Die automatische Verwaltung unter den Leistungsoptimierungen wieder einschalten.",
  "Microsoft Defender real-time protection is off": "Der Echtzeitschutz von Microsoft Defender ist aus",
  "Turn it back on unless another antivirus is active. It is not a meaningful gaming bottleneck on modern PCs.":
    "Wieder einschalten, sofern kein anderer Virenschutz aktiv ist. Auf modernen PCs bremst er Spiele nicht nennenswert.",
  "Power saver plan is active on a desktop": "Auf einem Desktop-PC ist der Energiesparplan aktiv",
  "Power saver limits CPU clocks. Switch to Balanced or High performance under Power plan.":
    "Der Energiesparplan begrenzt die CPU-Takte. Unter Energieplan auf „Ausbalanciert“ oder „Höchstleistung“ wechseln.",
  "Windows runs from a hard disk": "Windows läuft von einer Festplatte",
  "A hard disk is the biggest bottleneck for boot and load times. No setting can fix that; an SSD can.":
    "Eine Festplatte ist die größte Bremse für Start- und Ladezeiten. Keine Einstellung behebt das, eine SSD schon.",
  "Current games commonly need 16 GB. No setting can replace memory.":
    "Aktuelle Spiele brauchen meist 16 GB. Keine Einstellung ersetzt Arbeitsspeicher.",
  "The graphics driver is more than a year old. New drivers often fix game issues; update from the vendor or the Drivers tool.":
    "Der Grafiktreiber ist über ein Jahr alt. Neue Treiber beheben oft Spielprobleme; beim Hersteller oder über das Treiber-Tool aktualisieren.",
  "A previous apply was interrupted. Open the undo history to restore those entries.":
    "Ein früheres Anwenden wurde unterbrochen. Im Rückgängig-Verlauf die betroffenen Einträge wiederherstellen.",
  "The health check is only available on Windows.": "Der Systemcheck ist nur unter Windows verfügbar.",
  "Only available on Windows.": "Nur unter Windows verfügbar.",
  // ── catalogs and messages shown on the tool pages ─────────────────────────
  "Microsoft Telemetry (Connected User Experiences)":
    "Sendet Nutzungs- und Diagnosedaten an Microsoft.",
  "WAP Push - Telemetry Routing":
    "Leitet Push-Nachrichten für Geräteverwaltung und Telemetrie weiter.",
  "Offline Maps - automatic updates":
    "Aktualisiert Offline-Karten automatisch.",
  "Legacy Fax Service":
    "Alter Faxdienst, heute kaum noch gebraucht.",
  "Remote Registry Access - security risk":
    "Erlaubt Zugriff auf die Registry über das Netzwerk; ein Sicherheitsrisiko.",
  "Retail Demo Mode - not needed on a normal PC":
    "Vorführmodus für Geschäfte, auf einem normalen PC unnötig.",
  "Windows Insider Service":
    "Wird nur für Windows-Insider-Vorabversionen gebraucht.",
  "Windows Media Player library sharing on the network":
    "Gibt die Media-Player-Bibliothek im Netzwerk frei.",
  "Wallet - only used by apps with a wallet feature":
    "Brieftasche; nur für Apps mit Brieftaschen-Funktion.",
  "Work Folders - syncs files with a company server":
    "Arbeitsordner; gleicht Dateien mit einem Firmenserver ab.",
  "Host for Windows AI components - Windows AI features may stop working":
    "Dienst für Windows-KI-Komponenten. Ohne ihn funktionieren KI-Funktionen von Windows möglicherweise nicht mehr.",
  "Windows Health and Optimized Experiences - monitors the device in the background":
    "Überwacht das Gerät im Hintergrund.",
  "Microsoft Usage and Quality Insights - also used for personalized offers":
    "Wertet Nutzung und Qualität aus, auch für personalisierte Angebote.",
  "Sends app compatibility telemetry to Microsoft. Runs daily and generates disk I/O.":
    "Sendet Daten zur App-Kompatibilität an Microsoft. Läuft täglich und belastet das Laufwerk.",
  "Collects program telemetry for Microsoft and generates disk I/O.":
    "Sammelt Programmdaten für Microsoft und belastet das Laufwerk.",
  "Sends telemetry events about energy use and sustainability features.":
    "Sendet Daten zu Energieverbrauch und Nachhaltigkeitsfunktionen.",
  "Regularly reports which Windows features are used.":
    "Meldet regelmäßig, welche Windows-Funktionen genutzt werden.",
  "Updates the appcompat telemetry database, pure data collection for Microsoft.":
    "Aktualisiert die Datenbank zur App-Kompatibilität; reine Datensammlung für Microsoft.",
  "Scans startup programs for Microsoft analysis after login.":
    "Untersucht nach der Anmeldung die Autostart-Programme für Auswertungen von Microsoft.",
  "CEIP telemetry: Sends system usage data to Microsoft. Runs hourly.":
    "Sendet Nutzungsdaten für das Programm zur Verbesserung der Benutzerfreundlichkeit an Microsoft. Läuft stündlich.",
  "Sends USB device data as part of the Customer Experience Improvement Program.":
    "Sendet Daten über USB-Geräte für das Programm zur Verbesserung der Benutzerfreundlichkeit.",
  "Profiles disk I/O patterns in the background, generates load with no user benefit.":
    "Wertet im Hintergrund Laufwerkszugriffe aus; erzeugt Last ohne Nutzen für dich.",
  "Windows System Assessment Tool, runs benchmarks in the background and generates CPU/disk load.":
    "Windows-Leistungsbewertung; führt im Hintergrund Benchmarks aus und belastet CPU und Laufwerk.",
  "Automatically downloads offline map updates for the Windows Maps app.":
    "Lädt automatisch Offline-Karten für die Karten-App herunter.",
  "Sends notifications from the Windows Maps app.":
    "Zeigt Benachrichtigungen der Karten-App an.",
  "Collects detailed network diagnostic data, background overhead with no discernible benefit.":
    "Sammelt ausführliche Netzwerk-Diagnosedaten ohne erkennbaren Nutzen.",
  "Sends queued error reports to Microsoft. Unnecessary when Windows Error Reporting is disabled.":
    "Sendet gesammelte Fehlerberichte an Microsoft. Unnötig, wenn die Fehlerberichterstattung aus ist.",
  "Checks Push-to-Install Store tasks at login, irrelevant for non-enterprise.":
    "Prüft bei der Anmeldung, ob Store-Apps aus der Ferne installiert werden sollen; privat meist unnötig.",
  "Sends detailed device inventory data to Microsoft (Device Census).":
    "Sendet ausführliche Gerätedaten an Microsoft (Device Census).",
  "Sends user-related device data to Microsoft.":
    "Sendet benutzerbezogene Gerätedaten an Microsoft.",
  "Feedback/telemetry client task (Siuf): uploads user feedback diagnostics in the background.":
    "Lädt im Hintergrund Diagnosedaten zum Benutzer-Feedback hoch.",
  "Feedback/telemetry client task (Siuf, scenario download): downloads feedback-scenario payloads.":
    "Lädt Vorgaben für Feedback-Umfragen herunter.",
  "Give access to / Share":
    "Zugriff gewähren / Freigeben",
  "Network sharing submenu on files and folders":
    "Untermenü zur Netzwerkfreigabe bei Dateien und Ordnern.",
  "Cast to Device":
    "Wiedergeben auf Gerät",
  "Streams media to a Chromecast or DLNA device":
    "Überträgt Medien an ein Chromecast- oder DLNA-Gerät.",
  "Previous Versions":
    "Vorgängerversionen",
  "Restore from shadow copies / File History":
    "Stellt Dateien aus Schattenkopien oder dem Dateiversionsverlauf wieder her.",
  "Scan with Microsoft Defender":
    "Mit Microsoft Defender überprüfen",
  "Adds Defender scan to every right-click":
    "Prüft Dateien per Rechtsklick mit Defender.",
  "Include in Library":
    "In Bibliothek aufnehmen",
  "Adds folders to Windows libraries":
    "Fügt Ordner zu Windows-Bibliotheken hinzu.",
  "Pin to Start":
    "An „Start“ anheften",
  "Pin to Start menu option on apps":
    "Heftet Apps an das Startmenü an.",
  "Edit with Paint 3D":
    "Mit Paint 3D bearbeiten",
  "Adds Paint 3D to image file right-click":
    "Zeigt Paint 3D beim Rechtsklick auf Bilder.",
  "Open with (extra submenu)":
    "Öffnen mit (zusätzliches Untermenü)",
  "Secondary Open With submenu for all files":
    "Zweites „Öffnen mit“-Untermenü für alle Dateien.",
  "OneDrive - Sync status":
    "OneDrive: Synchronisierungsstatus",
  "OneDrive file sync overlay and context menu":
    "Symbole und Menüeinträge für synchronisierte Dateien.",
  "OneDrive - Folder sync":
    "OneDrive: Ordner",
  "OneDrive folder sync status icons":
    "Statussymbole für synchronisierte Ordner.",
  "Send to - Bluetooth":
    "Senden an: Bluetooth",
  "Bluetooth option in Send To submenu":
    "Bluetooth-Eintrag im Menü „Senden an“.",
  "Restore to previous version":
    "Vorherige Version wiederherstellen",
  "File-level shadow copy restore (duplicate of Previous Versions)":
    "Stellt einzelne Dateien wieder her; doppelt zu „Vorgängerversionen“.",
  "Annotate in Windows Ink when right-clicking images":
    "Öffnet Bilder per Rechtsklick in Windows Ink.",
  "Enabled":
    "Eingeschaltet",
  "Disabled":
    "Ausgeschaltet",
  "Already enabled":
    "War schon eingeschaltet",
  "Already disabled":
    "War schon ausgeschaltet",
  "Key not found":
    "Eintrag nicht gefunden",
  "Key not found, may not be installed":
    "Eintrag nicht gefunden, vermutlich nicht installiert",
  "Unknown context menu entry":
    "Unbekannter Kontextmenü-Eintrag",
  "Windows Temp":
    "Temporäre Windows-Dateien",
  "C:\\Windows\\Temp, safe to clear; in-use files are skipped automatically.":
    "C:\\Windows\\Temp. Kann gelöscht werden; benutzte Dateien werden übersprungen.",
  "User Temp":
    "Temporäre Dateien deines Kontos",
  "%TEMP%, safe to clear; in-use files are skipped automatically.":
    "%TEMP%. Kann gelöscht werden; benutzte Dateien werden übersprungen.",
  "Windows Update download cache":
    "Heruntergeladene Windows-Updates",
  "SoftwareDistribution\\Download, already-installed update payloads.":
    "Installationsdateien von Updates. Windows lädt sie bei Bedarf neu.",
  "Rebuilt on demand; first game launches recompile shaders (brief stutter once).":
    "Wird automatisch neu erstellt. Spiele können beim ersten Start danach kurz ruckeln.",
  "Thumbnail cache":
    "Miniaturansichten",
  "Explorer rebuilds thumbnails as folders are opened.":
    "Der Explorer erstellt sie beim Öffnen der Ordner neu.",
  "Crash dumps (WER)":
    "Absturzberichte",
  "Old crash reports. Keep if you're actively debugging a problem.":
    "Alte Absturzberichte. Behalte sie, wenn du gerade einen Fehler suchst.",
  "Chrome HTTP cache":
    "Chrome-Cache",
  "Close Chrome first. Pages reload slower once.":
    "Vorher Chrome schließen. Seiten laden danach einmal langsamer.",
  "Edge HTTP cache":
    "Edge-Cache",
  "Close Edge first. Pages reload slower once.":
    "Vorher Edge schließen. Seiten laden danach einmal langsamer.",
  "Brave HTTP cache":
    "Brave-Cache",
  "Close Brave first. Cookies, bookmarks and passwords are kept.":
    "Vorher Brave schließen. Cookies, Lesezeichen und Passwörter bleiben erhalten.",
  "Firefox HTTP cache":
    "Firefox-Cache",
  "Local cache entries only. Bookmarks, cookies and history are kept.":
    "Nur der lokale Cache. Lesezeichen, Cookies und Chronik bleiben erhalten.",
  "Game DVR background capture off, Game Mode on, 1:1 mouse movement, and the High performance plan on desktops. Retired scheduler myths are no longer part of it.":
    "Hintergrundaufnahme aus, Spielmodus an, Mausbewegung 1:1 und auf Desktop-PCs der Energieplan „Höchstleistung“.",
  "Game DVR off (OBS records instead), Game Mode on, High performance plan on desktops, fewer Windows tips.":
    "Windows-Aufnahme aus (OBS nimmt auf), Spielmodus an, auf Desktop-PCs „Höchstleistung“ und weniger Windows-Tipps.",
  "Workstation / Productivity":
    "Arbeit / Produktivität",
  "Startup apps and menus open sooner, less telemetry and ads, High performance plan on desktops.":
    "Autostart-Apps und Menüs öffnen schneller, weniger Telemetrie und Werbung, auf Desktop-PCs „Höchstleistung“.",
  "No restore point was created. You can still undo the changes in the history.":
    "Es wurde kein Wiederherstellungspunkt erstellt. Im Verlauf kannst du die Änderungen trotzdem rückgängig machen.",
  "Synthetic benchmarks barely show such settings; the real effect shows in frame times in the game. Two single runs already differ by measurement noise, only repeated FPS measurements show a real difference.":
    "Synthetische Benchmarks zeigen solche Einstellungen kaum, der echte Effekt zeigt sich in den Frametimes im Spiel. Zwei einzelne Läufe unterscheiden sich schon durch Messrauschen; nur wiederholte FPS-Messungen zeigen einen echten Unterschied.",
  "Restore point created.":
    "Wiederherstellungspunkt erstellt.",
  "Set Boot Menu Timeout to 0":
    "Wartezeit im Startmenü für Betriebssysteme auf 0 setzen",
  "Sets the boot menu timeout to 0 seconds. With several boot entries the menu no longer waits; with a single Windows installation the menu is not shown at all, so nothing changes.":
    "Setzt die Wartezeit auf 0 Sekunden. Bei mehreren Betriebssystemen wartet das Menü nicht mehr; bei nur einem Windows erscheint es ohnehin nicht, dann ändert sich nichts.",
  "Only with several boot entries: the menu wait time is skipped. You can no longer choose another entry at startup.":
    "Nur bei mehreren Betriebssystemen: Die Wartezeit entfällt, du kannst beim Start aber kein anderes mehr auswählen.",
  "Use all CPU cores at startup":
    "Alle CPU-Kerne beim Start nutzen",
  "Removes a processor limit set in msconfig. By default Windows uses all cores.":
    "Hebt eine in msconfig gesetzte Kernbegrenzung auf. Normalerweise nutzt Windows alle Kerne.",
  "Only matters if a core limit was set in msconfig; otherwise nothing changes.":
    "Wirkt nur, wenn in msconfig eine Kernbegrenzung gesetzt war; sonst ändert sich nichts.",
  "Use the standard boot menu":
    "Normales Startmenü für Betriebssysteme nutzen",
  "Sets bootmenupolicy to 'standard' (modern boot menu). 'legacy' forces the old F8 menu and slows startup.":
    "Stellt das moderne Startmenü ein („standard“). „legacy“ erzwingt das alte F8-Menü und bremst den Start.",
  "Only matters if the legacy menu was enabled; restores the Windows default.":
    "Wirkt nur, wenn das alte Menü aktiv war; stellt den Windows-Standard wieder her.",
  "Turn off driver test mode (TESTSIGNING)":
    "Treiber-Testmodus ausschalten (TESTSIGNING)",
  "Ensures TESTSIGNING is disabled (unsigned drivers blocked). Protects boot time from rogue drivers.":
    "Schaltet den Testmodus aus, damit Windows Treiber ohne gültige Signatur wieder blockiert.",
  "Security: unsigned test drivers are blocked again.":
    "Sicherheit: Testsignierte Treiber werden wieder blockiert.",
  "The application no longer exists":
    "Das Programm gibt es nicht mehr",
  "The installation folder no longer exists":
    "Den Installationsordner gibt es nicht mehr",
  "The linked program no longer exists":
    "Das verknüpfte Programm gibt es nicht mehr",
  "The shared file no longer exists":
    "Die gemeinsam genutzte Datei gibt es nicht mehr",
  "The file of this Explorer extension no longer exists":
    "Die Datei dieser Explorer-Erweiterung gibt es nicht mehr",
  "The startup program no longer exists":
    "Das Autostart-Programm gibt es nicht mehr",
  "No entries selected.":
    "Keine Einträge ausgewählt.",
  "Uninstaller completed":
    "Deinstallation abgeschlossen",
  "Uninstaller completed; Windows restart required":
    "Deinstallation abgeschlossen. Bitte starte den PC neu.",
  "Process not found (already terminated?)":
    "Prozess nicht gefunden, vermutlich ist er schon beendet.",
  "The process could not be ended. Restart the app as administrator and try again.":
    "Der Prozess ließ sich nicht beenden. Starte die App als Administrator neu und versuche es noch einmal.",
  "Select at least one core.":
    "Wähle mindestens einen Kern aus.",
  "A permanent priority requires administrator rights.":
    "Eine dauerhafte Priorität braucht Adminrechte.",
  "Invalid priority. RealTime cannot be set permanently.":
    "Ungültige Priorität. „RealTime“ geht nicht dauerhaft.",
  "Changing scheduled tasks requires administrator rights.":
    "Zum Ändern geplanter Aufgaben braucht die App Adminrechte.",
  "Startup entries for all users require administrator rights.":
    "Autostart-Einträge für alle Benutzer brauchen Adminrechte.",
  "Timer request removed and previous state restored":
    "Timer-Einstellung entfernt, vorheriger Zustand wiederhergestellt",
  "No AD HyperOptimize timer task is active":
    "Es ist keine Timer-Einstellung dieser App aktiv",
  "Legacy timer request removed; original registry value was not recorded":
    "Alte Timer-Einstellung entfernt; der ursprüngliche Wert war nicht gespeichert",
  "Interrupt affinity restored, reboot required":
    "Interrupt-Zuordnung wiederhergestellt. Bitte starte den PC neu.",
  "MSI change undone, reboot required":
    "MSI-Änderung rückgängig gemacht. Bitte starte den PC neu.",
  "No connected physical adapters found; nothing was reset":
    "Kein verbundener Netzwerkadapter gefunden, nichts wurde zurückgesetzt",
  "Nothing to kill":
    "Es gibt nichts zu beenden",
  "No active game boost; nothing to restore":
    "Kein Boost aktiv, nichts wiederherzustellen",
  "All boosts stopped":
    "Alle Boosts beendet",
  "Ultimate Performance plan activated":
    "Energieplan „Ultimative Leistung“ aktiviert",
  "Automatic": "Automatisch",
  "Automatic (delayed)": "Automatisch (verzögert)",
  "Manual": "Manuell",
  "Running": "Läuft",
  "Stopped": "Beendet",
  "Paused": "Angehalten",
  "Healthy":
    "In Ordnung",
  "Warning":
    "Warnung",
  "Unhealthy":
    "Fehlerhaft",
  "Recycle Bin":
    "Papierkorb",
  "Permanently deletes everything in your recycle bin. Check it first if you are unsure.":
    "Löscht alles in deinem Papierkorb endgültig. Schau vorher hinein, wenn du unsicher bist.",
  "Graphics shader cache":
    "Shader-Cache der Grafikkarte",
  "Opera and Opera GX cache":
    "Cache von Opera und Opera GX",
  "Close Opera first. Cookies, bookmarks and passwords are kept.":
    "Vorher Opera schließen. Cookies, Lesezeichen und Passwörter bleiben erhalten.",
  "Discord cache":
    "Discord-Cache",
  "Close Discord first. You stay signed in; images load slower once.":
    "Vorher Discord schließen. Du bleibst angemeldet; Bilder laden danach einmal langsamer.",
  "Steam browser cache":
    "Browser-Cache von Steam",
  "Close Steam first. You stay signed in; the store loads slower once.":
    "Vorher Steam schließen. Du bleibst angemeldet; der Shop lädt danach einmal langsamer.",
  "Steam shader cache":
    "Shader-Cache von Steam",
  "Steam downloads it again when needed. Games may stutter briefly on the next start.":
    "Steam lädt ihn bei Bedarf neu. Spiele können beim nächsten Start kurz ruckeln.",
  "AMD driver setup files":
    "Installationsdateien von AMD-Treibern",
  "Unpacked installers in C:\\AMD. The installed driver is not affected.":
    "Entpackte Installationsdateien in C:\\AMD. Der installierte Treiber bleibt unverändert.",
  "Administrator rights required. Restart the app as administrator.":
    "Dafür braucht die App Adminrechte. Starte sie als Administrator neu.",
  "Select at least one driver.":
    "Wähle mindestens einen Treiber aus.",
  "Succeeded":
    "Erfolgreich",
  "SucceededWithErrors":
    "Mit Fehlern abgeschlossen",
  "Failed":
    "Fehlgeschlagen",
  "Aborted":
    "Abgebrochen",
  "NotStarted":
    "Nicht gestartet",
  "InProgress":
    "Läuft noch",
  "NothingToDo":
    "Keine passenden Treiber gefunden",
  "PC gaming platform, library, multiplayer, workshop":
    "Spieleplattform mit Bibliothek, Mehrspieler und Workshop",
  "Voice, video & text chat for gaming communities":
    "Sprach-, Video- und Textchat für Spieler",
  "NVIDIA driver updates, Game Ready drivers and overlay":
    "Treiber-Updates und Overlay für NVIDIA-Karten",
  "AMD GPU driver suite, Radeon overlay & performance tuning":
    "Treiber, Overlay und Leistungseinstellungen für AMD-Karten",
  "Intel GPU driver & performance overlay":
    "Treiber und Leistungsanzeige für Intel-Grafik",
  "Electronic Arts game launcher (replaces Origin)":
    "Launcher für EA-Spiele (Nachfolger von Origin)",
  "Blizzard launcher, WoW, Overwatch 2, Diablo IV":
    "Blizzard-Launcher für WoW, Overwatch 2 und Diablo IV",
  "Epic Games store, free games every week":
    "Epic-Games-Store mit wöchentlichen Gratisspielen",
  "DRM-free game platform, unified library":
    "Spiele ohne Kopierschutz, gemeinsame Bibliothek",
  "Game Pass, cloud gaming & Xbox social features":
    "Game Pass, Cloud-Gaming und Xbox-Freunde",
  "Ubisoft game launcher":
    "Launcher für Ubisoft-Spiele",
  "Low-latency voice chat, preferred in competitive gaming":
    "Sprachchat mit geringer Verzögerung, beliebt im E-Sport",
  "Open-source low-latency voice chat":
    "Quelloffener Sprachchat mit geringer Verzögerung",
  "Fast, widely compatible browser":
    "Schneller Browser mit hoher Kompatibilität",
  "Privacy-focused open-source browser":
    "Quelloffener Browser mit Fokus auf Datenschutz",
  "Built-in ad & tracker blocker, Chromium-based":
    "Browser mit eingebautem Werbe- und Tracking-Blocker",
  "Free file archiver, zip, rar, 7z and more":
    "Kostenloses Packprogramm für ZIP, RAR, 7z und mehr",
  "Plays anything, every video & audio format":
    "Spielt fast jedes Video- und Audioformat ab",
  "Free streaming & recording, Twitch, YouTube":
    "Kostenlos streamen und aufnehmen, z. B. für Twitch und YouTube",
  "Screenshot & screen recorder with annotation tools":
    "Bildschirmfotos und Aufnahmen mit Bearbeitung",
  "Advanced text/code editor":
    "Texteditor mit vielen Funktionen, auch für Code",
  "Instant file search, finds files in milliseconds":
    "Findet Dateien sofort nach Namen",
  "RAR & ZIP archiver":
    "Packprogramm für RAR und ZIP",
  "GPU overclocking, fan curves & in-game overlay":
    "Übertakten, Lüfterkurven und Anzeige im Spiel",
  "Deep hardware monitoring, sensors, voltages, clocks":
    "Ausführliche Hardware-Überwachung: Sensoren, Spannungen, Takte",
  "CPU, RAM & motherboard info":
    "Infos zu CPU, RAM und Mainboard",
  "Detailed GPU specifications & sensor monitoring":
    "Technische Daten und Sensoren der Grafikkarte",
  "SSD & HDD speed benchmark":
    "Misst die Geschwindigkeit von SSD und HDD",
  "GPU stress test & burn-in tool":
    "Belastungstest für die Grafikkarte",
  "System information & hardware overview":
    "Übersicht über System und Hardware",
};

const hz = (s: string) =>
  s.replace(/ \(up to (\d+) Hz possible\)/g, " (bis $1 Hz möglich)").replace(/ Hz at /g, " Hz bei ");

type Pattern = [RegExp, (m: RegExpMatchArray, tr: (s: string) => string) => string];

const DE_PATTERNS: Pattern[] = [
  [/^Retired: no measurable benefit\. (.*) Reset restores the original values\.$/s,
    (m, tr) => `Ausgemustert: kein messbarer Nutzen. ${tr(m[1])} Zurücksetzen stellt die Originalwerte wieder her.`],
  [/^Applied, but not suitable here: (.*)$/s, (m, tr) => `Angewendet, passt aber nicht zu diesem PC: ${tr(m[1])}`],
  [/^Applied, but not recommended: (.*) Consider undoing it\.$/s,
    (m, tr) => `Angewendet, aber nicht empfohlen: ${tr(m[1])} Rückgängig machen erwägen.`],
  [/^Applied by this app earlier, but Windows no longer has that value \(changed by Windows, a driver, or another tool\)\. Undo closes the old entry and restores the values from before\.$/,
    () => "Früher von dieser App angewendet, aber Windows hat den Wert nicht mehr (geändert durch Windows, einen Treiber oder ein anderes Programm). Rückgängig schließt den alten Eintrag und stellt die vorherigen Werte wieder her."],
  [/^Applied by this app earlier, but Windows no longer has that value \(changed by Windows, a driver, or another tool\)\. Undo restores the values from before; apply it again afterwards if you still want it\.$/,
    () => "Früher von dieser App angewendet, aber Windows hat den Wert nicht mehr (geändert durch Windows, einen Treiber oder ein anderes Programm). Rückgängig stellt die vorherigen Werte wieder her; danach erneut anwenden, wenn du es weiter willst."],
  [/^Already covered by the applied "(.*)" tweak\.$/, (m) => `Bereits durch den angewendeten Tweak „${m[1]}“ abgedeckt.`],
  [/^The change could not be confirmed: Windows reports "(.*)"\. Use Undo to restore the previous values\.$/,
    (m) => `Die Änderung ließ sich nicht bestätigen: Windows meldet „${m[1]}“. Mit Rückgängig die vorherigen Werte wiederherstellen.`],
  [/^Memory runs at (\d+) MT\/s, the kit is rated for (\d+) MT\/s$/, (m) => `Der RAM läuft mit ${m[1]} MT/s, das Kit ist für ${m[2]} MT/s ausgelegt`],
  [/^Memory runs at its rated (\d+) MT\/s$/, (m) => `Der RAM läuft mit seinem Nenntakt von ${m[1]} MT/s`],
  [/^Matches the (\d+) MT\/s encoded in the part number, so XMP\/EXPO \(or equivalent\) is active\.$/,
    (m) => `Entspricht den ${m[1]} MT/s aus der Teilenummer, XMP/EXPO (oder Gleichwertiges) ist also aktiv.`],
  [/^Memory runs at (\d+) MT\/s, a standard base speed$/, (m) => `Der RAM läuft mit ${m[1]} MT/s, einem Standard-Grundtakt`],
  [/^Memory runs at (\d+) MT\/s$/, (m) => `Der RAM läuft mit ${m[1]} MT/s`],
  [/^(\d+) display\(s\) run below their maximum refresh rate$/, (m) => `${m[1]} Bildschirm(e) laufen unter ihrer höchsten Bildwiederholrate`],
  [/^(.*)\. Choose the highest rate under Settings > Display > Advanced display\.$/s,
    (m) => `${hz(m[1])}. Unter Einstellungen > Anzeige > Erweiterte Anzeige die höchste Rate wählen.`],
  // "Name: 240 Hz at 1920×1080; Name: 60 Hz at …" (several displays)
  [/ Hz at \d+×\d+/, (m) => hz(m.input ?? "")],
  [/^BAR1 (\d+) MiB covers the (\d+) MiB of video memory\. The NVIDIA driver uses it per game where it helps\.$/,
    (m) => `BAR1 mit ${m[1]} MiB deckt die ${m[2]} MiB Grafikspeicher ab. Der NVIDIA-Treiber nutzt es pro Spiel, wo es hilft.`],
  [/^BAR1 is only (\d+) MiB\. .*$/s,
    (m) => `BAR1 hat nur ${m[1]} MiB. „Above 4G Decoding“ und „Re-Size BAR Support“ im BIOS einzuschalten (UEFI-Start, CSM aus) hilft manchen Spielen; der Treiber nutzt es nur pro Spiel, wo es hilft.`],
  [/^(.+) no longer receives security updates$/, (m) => `${m[1]} erhält keine Sicherheitsupdates mehr`],
  [/^Support for this version ended on (.+)\. Update to a supported Windows version; no tweak can replace security updates\.$/,
    (m) => `Der Support für diese Version endete am ${m[1]}. Auf eine unterstützte Windows-Version aktualisieren; kein Tweak ersetzt Sicherheitsupdates.`],
  [/^(.+) support ends on (.+)$/, (m) => `Der Support für ${m[1]} endet am ${m[2]}`],
  [/^System drive almost full \((\d+)% free\)$/, (m) => `Systemlaufwerk fast voll (${m[1]} % frei)`],
  [/^(\d+) GB of RAM$/, (m) => `${m[1]} GB RAM`],
  [/^(.+): driver from (.+)$/, (m) => `${m[1]}: Treiber vom ${m[2]}`],
  [/^(\d+) change\(s\) did not finish$/, (m) => `${m[1]} Änderung(en) nicht abgeschlossen`],
  [/^System detection failed: (.*)$/s, (m) => `Systemerkennung fehlgeschlagen: ${m[1]}`],
  [/^No restore point was created \((.*)\); no driver was installed\.$/s,
    (m) => `Es wurde kein Wiederherstellungspunkt erstellt (${m[1]}); kein Treiber wurde installiert.`],
  [/^No restore point was created \((.*)\)\. Nothing was changed\. Untick the restore point to apply without one\.$/s,
    (m) => `Es wurde kein Wiederherstellungspunkt erstellt (${m[1]}). Nichts wurde geändert. Den Haken beim Wiederherstellungspunkt entfernen, um ohne ihn anzuwenden.`],
  [/^(\d+) entries disabled$/, (m) => `${m[1]} Einträge ausgeschaltet`],
  [/^(\d+) entries re-enabled$/, (m) => `${m[1]} Einträge wieder eingeschaltet`],
  [/^(\d+) disabled, (\d+) errors: (.*)$/s, (m) => `${m[1]} ausgeschaltet, ${m[2]} nicht möglich: ${m[3]}`],
  [/^(\d+) re-enabled, (\d+) errors: (.*)$/s, (m) => `${m[1]} wieder eingeschaltet, ${m[2]} nicht möglich: ${m[3]}`],
  [/^(\d+) items removed(.*)$/s, (m) => `${m[1]} Einträge entfernt${m[2]}`],
  [/^Interrupts pinned to CPU (.+), reboot required$/, (m) => `Interrupts auf CPU ${m[1]} gelegt. Bitte starte den PC neu.`],
  [/^Page file: (.+), reboot required$/, (m) => `Auslagerungsdatei: ${m[1]}. Bitte starte den PC neu.`],
  [/^Power plan (.+) activated$/, () => "Energieplan aktiviert"],
  [/^(.+): (\S+) restored$/, (m) => `${m[1]}: ${m[2]} wiederhergestellt`],
  [/^(.+): (\S+) is already (.+)$/, (m) => `${m[1]}: ${m[2]} steht schon auf ${m[3]}`],
  [/^The task was not changed: (.*)$/s, (m) => `Die Aufgabe wurde nicht geändert: ${m[1]}`],
  [/^Startup entry not found: (.*)$/, (m) => `Autostart-Eintrag nicht gefunden: ${m[1]}`],
  [/^Removed permanent priority for (.+)$/, (m) => `Dauerhafte Priorität für ${m[1]} entfernt`],
  [/^(.+) is protected and cannot be stopped or restarted\.$/, (m) => `${m[1]} ist geschützt und kann weder beendet noch neu gestartet werden.`],
  [/^The protected service (.+) depends on (.+) and would also stop\.$/, (m) => `Der geschützte Dienst ${m[1]} hängt von ${m[2]} ab und würde ebenfalls beendet.`],
  [/^'(.+)' is a protected system process; priority and cores stay unchanged\.$/, (m) => `„${m[1]}“ ist ein geschützter Systemprozess. Priorität und Kerne bleiben unverändert.`],
  [/^'(.+)' is protected: Windows, your security or a game needs it\.$/, (m) => `„${m[1]}“ ist geschützt: Windows, deine Sicherheit oder ein Spiel braucht es.`],
  [/^The saved process level cannot be read.*$/s, () => "Die gespeicherte Stufe kann nicht gelesen werden. Nutze den Änderungsverlauf zum Zurücksetzen."],
  [/^'(.+)' is a protected system process and cannot get a permanent priority\.$/, (m) => `„${m[1]}“ ist ein geschützter Systemprozess und kann keine dauerhafte Priorität bekommen.`],
  [/^Profile '(.+)' could not be applied: all (\d+) settings failed \((.*)\)\. (.*)$/s, (m, tr) => `Das Profil konnte nicht angewendet werden, alle ${m[2]} Einstellungen sind fehlgeschlagen (${m[3]}). ${tr(m[4])}`],
  [/^(.+): the startup task is missing, unknown or managed by a policy\.$/, (m) => `${m[1]}: Die Autostart-Aufgabe fehlt, ist unbekannt oder wird durch eine Richtlinie verwaltet.`],
  [/^(\d+) of (\d+) apps installed$/, (m) => `${m[1]} von ${m[2]} Programmen installiert`],
  [/^winget exited with (-?\d+) \((0x[0-9A-F]+)\) \(WinGet internal error; retry the query\):\s*(.*)$/s, (m) => `WinGet hat einen internen Fehler gemeldet (${m[2]}). Versuche es erneut. ${m[3]}`.trim()],
  [/^Still needed by: (.+)$/, (m) => "Noch benötigt von: " + m[1]],
  [/^Installing (.+)…$/, (m) => `${m[1]} wird installiert…`],
  [/^Active now, but the setting could not be saved: (.*)$/s, (m) => `Jetzt aktiv, aber die Einstellung konnte nicht gespeichert werden: ${m[1]}`],
];

function translateDe(text: string): string {
  const exact = DE[text];
  if (exact !== undefined) return exact;
  for (const [re, fmt] of DE_PATTERNS) {
    const m = text.match(re);
    if (m) return fmt(m, translateDe);
  }
  return text;
}

/** Engine text in the UI language; unknown texts stay as they are. */
export function engineText(text: string | null | undefined, lang: Lang): string {
  if (!text) return "";
  return lang === "de" ? translateDe(text) : text;
}
