# Handoff: oxicaster

Stand: 2026-12-23. `oxicaster dump` und die nur lesende App sind fertig. Die Dumps vom echten Gerät liegen lokal in `/dumps/`, ein bereinigter in `tests/fixtures/streamer-x.reports`. Bestätigt sind Gain (Mic, Headset, Wireless) und Mute. Schritt 2 ist für das Mic erledigt: Mix-Pegel aller Quellen und Effekte des Mic sind per USB-Mitschnitt der RØDECaster App belegt, und oxicaster zeigt sie an. Schritt 3 ist fertig (Issue #2): oxicaster stellt Gain, Mix-Pegel, Kopplung und die Effekte von Mic, Headset und Wireless samt Advanced, Depth, Sparkle und Punch ein. Jede Einstellung wurde am echten Gerät verändert (die Kopplung nur an USB 2), im Dump gab es nie eine andere Änderung, und nach dem Zurückstellen war er gleich dem Anfang. Dass geschriebene Werte einen Stromausfall überstehen, nehmen wir an; Felix hat diese Prüfung gestrichen.

## Idee

Native Rust-App für Linux, die das RØDE Streamer X einstellt: **Gain, Mix-Pegel, Effekte, eventuell Pads**. Physische Fader hat das Gerät nicht. RØDE bietet die nötige „RØDECaster App“ nur für Windows und macOS an. Die Einstellungen bleiben laut Felix im Gerät gespeichert.

Außerhalb des Umfangs: Firmware-Updates (Risiko, das Gerät unbrauchbar zu machen) und UNIFY/Multitrack.

Name: `oxicaster` (Rust-Oxid + Caster), am 2026-12-23 frei auf crates.io und im AUR. Die README braucht den Hinweis „inoffiziell, nicht mit RØDE verbunden“; RØDE-Logo und „Rode“ im Namen bleiben draußen.

## Entscheidungen

Stand 2026-12-23:

- Das Protokoll schreiben wir selbst. Aus OpenStentor (MPL-2.0) kommt kein Code, nur Fakten; sein Decoder dient außerhalb des Repos als Gegenprobe.
- Den Handshake hat Felix freigegeben, sonst keine Nachricht. Den ersten Dump startet er selbst.
- Vorerst kein Schutz gegen Einfrieren: Hängt das Gerät nach dem Schließen, wird es aus- und eingesteckt. Der Kernel-Quirk bleibt die Alternative; `usbhid` ist hier fest im Kernel, er muss also als `usbhid.quirks=0x19f7:0x0038:0x400` in die Kernel-Zeile (Limine), nicht nach `modprobe.d`.
- GUI-Toolkit ist `gpui`, dazu `gpui_remote` für die Headless-Prüfung.
- Lizenz ist `MIT OR Apache-2.0`.
- Releases: Repo öffentlich, 0.1.0 als erste Version, nur x86_64, als deb, Flatpak, AppImage und tar.gz. Der Tag veröffentlicht direkt. Signiert mit eigenem GPG-Schlüssel (`packaging/release-key.asc`) und GitHub-Attestation; Ablauf in `CONTRIBUTING.md`.
- App-ID ist `io.github.cebor.oxicaster`. Icon: Stimme mit Motorfader, von Felix gewählt.
- Das Schreiben ist geplant und von Felix bestätigt, der Spec steht in [Issue #2](https://github.com/cebor/oxicaster/issues/2). Freigegebene Gruppen stehen in `APPROVED` (`src/device.rs`); Agenten schreiben nur, wenn Felix den konkreten Test erlaubt.

## Plan

Die erste Etappe (Schritt 1 und eine nur lesende Oberfläche) steht als Spec in den GitHub-Issues. Sie zieht die Anzeige aus Schritt 4 vor.

1. **`oxicaster dump`**: Session öffnen, Zustandsbaum lesen, als JSON ausgeben. Fertig, wenn zwei Dumps ohne Änderung am Gerät dieselbe Struktur haben und `CHANNEL`- und `INPUTSOURCE`-Knoten enthalten.
2. **Abgleich mit der RØDECaster App**: Dump, einen Regler in der VM verstellen, erneut Dump, vergleichen. Fertig, wenn jede Eigenschaft, die Schritt 3 schreiben soll, am Streamer X mit Pfad, Typ, Bereich und Umrechnung belegt ist.
3. **Schreiben**: Gain, Mix-Pegel, Effekte. Fertig, wenn jeder geschriebene Wert in einem frischen Dump steht.
4. **Oberfläche**: fertig, siehe `DESIGN.md`. Danach Pads. Das Laden von Sounds kommt zuletzt.

## Sicherheitsregeln

Schreibzugriffe auf das echte Gerät erst nach Felix' Zustimmung.

- **Report 1 sendet ausschließlich `N` (0x4E).** Laut rodey startet `U` (0x55) einen Firmware-Flash und `M` (0x4D) den Update-Modus. Im Code als festen Befehl anlegen, nicht als freies Byte.
- **Schreiben nur über eine Allowlist**, und nur auf Eigenschaften, die der Knoten im aktuellen Dump schon hat. Blindes Schreiben hat beim Pro II dauerhaft falsche Eigenschaften angelegt.
- **Knoten zur Laufzeit im Baum suchen** (Name plus `inputId`/`channelInputSource`). Die festen Indizes in CasterManager dienen nur zum Gegenprüfen.
- **Sofort und durchgehend lesen.** Der Dump beginnt direkt nach dem Öffnen der Session; bei verzögertem Lesen fehlt sein Anfang. Laut CasterManager kann das Gerät einfrieren, wenn Reports ungelesen bleiben, auch nach dem Schließen des Handles. Gegenmittel dort: Hintergrunddienst und Kernel-Quirk `HID_QUIRK_ALWAYS_POLL`.
- **Roh-Dumps nicht committen**, bevor sie geprüft sind: Der Baum enthält die Seriennummer und möglicherweise Netzwerkdaten.

## Gerät

Am Gerät geprüft, nur passiv gelesen:

| USB-ID | Inhalt |
|---|---|
| `19f7:0038` | Audio, Massenspeicher (Interface 5), **Steuerung: HID-Interface 6**, Tastatur-HID (Interface 7) |
| `19f7:0051` | Video/HDMI-Audio, eigenes HID (Interface 7, Zweck unbekannt) |

- Der Deskriptor von Interface 6 (Usage Page `0xFF00`) passt zum dokumentierten Protokoll: Report 1 raus und 2 rein mit je 63 Byte, Report 3 raus und 4 rein mit je 255 Byte.
- `bcdDevice` ist `0x0121`, vermutlich Firmware 1.2.1 (die neueste am 2026-12-23).
- Das hidraw-Gerät über VID, PID und Interface suchen; die Nummer (zuletzt `hidraw9`) wechselt.
- Im Multitrack-Modus meldet sich das Gerät laut CasterManager als `19f7:0055` statt `0038`.

**Zugriff:** `/dev/hidraw*` des Geräts gehört root. Auf Felix' Rechner gibt seit 2026-12-23 diese Regel in `/etc/udev/rules.d/70-oxicaster.rules` den Zugriff frei:

```
KERNEL=="hidraw*", SUBSYSTEM=="hidraw", ATTRS{idVendor}=="19f7", ATTRS{idProduct}=="0038", TAG+="uaccess"
```

## Protokoll

RØDE veröffentlicht keine Spezifikation, soweit gefunden. Alles hier stammt aus Reverse Engineering, überwiegend an **RØDECaster Pro II und Duo**. Handshake und Baum funktionieren am Streamer X genauso (eigene Dumps, 2026-12-23).

- Das Gerät hält einen JUCE-`ValueTree` und gleicht ihn über `ValueTreeSynchroniser`-Nachrichten ab.
- Nachricht = `u32` Länge (little-endian) + Inhalt, in 255-Byte-Blöcke zerlegt.
- Start: `N` auf Report 1, dann `AD 10 A7 B0` als Nachricht auf Report 3. Antwort ist der komplette Baum auf Report 4, danach kommen nur Änderungen.
- Eigene Schreibzugriffe meldet das Gerät laut rodey nicht an denselben Client zurück; zur Kontrolle neu dumpen.
- rodeys „Objekt-IDs“ sind Kind-Indizes ab der Wurzel: `01 01 01 01 1C` bedeutet „Eigenschaft geändert (`01`), Pfad der Länge 1 (`01 01`), Index 28 (`01 1C`)“.

### Am eigenen Streamer X belegt (Dumps vom 2026-12-23)

Der Baum hat 359 Knoten, 222 davon direkt unter der Wurzel. Zwischen den beiden Dumps hat Felix drei Dinge verstellt, und genau drei Eigenschaften haben sich geändert:

| Bedienung | Knoten | Eigenschaft | Änderung |
|---|---|---|---|
| Mic leiser gedreht | `INPUTSOURCE` mit `inputId` 0 | `inputMicrophoneGain` (int) | 54 → 46 |
| Mute-Taste an | `EMERGENCYMUTE` | `emergencyMuteActive` (bool) | false → true |
| Pads auf Seite 2 | `GUI` | `selectedBank` (int) | 0 → 1 |

- Die Mute-Taste ändert `channelOutputMute` nicht. Laut Felix kommt `emergencyMuteActive` wohl bei jedem gewählten Kanal. Danach meldet das Gerät dreimal `mutePressed` false → false, an den `SOLOMUTEBUTTON`-Knoten 93, 94 und 95 unter `PHYSICALINTERFACE`. Stumm ist dabei laut Felix nur das Mic, alles andere bleibt hörbar.
- Nach dem ersten Dump lief der Ton weiter, und die Regler reagierten auch nach dem Schließen.
- Die Knoten-Indizes und die Reihenfolge der Kanalquellen unten stimmen mit dem Dump überein. Ausnahme sind die Mix-Pegel sowie HDMI und USB 2, siehe unten.
- Ein dritter Dump nach dem Zurückstellen zeigt wieder 54, `false` und 0. Die Struktur ist in allen drei Dumps gleich.
- Mic-Gain: Der Rohwert ist der Wert in dB. 54 stand laut Felix so in der RØDECaster App; das Gerät selbst zeigt keinen Gain an. Die App zeigt Änderungen live.
- Gain-Bereiche, von Felix am Regler ausgefahren: Mic 0 bis 76, Headset 0 bis 40, Wireless -24 bis 12.
- Der Gain-Regler wirkt auf den gewählten Eingang. Beim Wechsel von Mic auf Headset ging `systemChannelSelected` (Knoten `SYSTEM`) von 0 auf 1, danach änderte der Regler `inputMicrophoneGain` von `INPUTSOURCE` mit `inputId` 1 (15 → 14 → 15, live in der App gesehen).
- Wireless ist Eingang 2 und hat ebenfalls `inputMicrophoneGain` (`inputId` 2). Der Regler änderte ihn live von 0 auf 12. Dass auch dieser Wert in dB ist, ist angenommen, nicht belegt.
- Vor dem Wechsel des Eingangs meldet das Gerät den Gain noch einmal mit gleichem Wert (15 → 15, 0 → 0). Eine Meldung allein heißt also nicht, dass sich etwas geändert hat.

### Was die RØDECaster App sendet (USB-Mitschnitt vom 2026-12-23, Firmware 1.2.1)

Die App öffnet die Session mit denselben zwei Nachrichten wie oxicaster. Danach sendet sie je Änderung eine Nachricht „Eigenschaft geändert“; das Gerät meldet diese nicht zurück, nur Werte, die es selbst dabei ändert.

Felix hat jeden Fader einzeln bewegt, die Kopplung vorher gelöst (Headset und Wireless gekoppelt):

| Quelle | Stream-Pegel: `STREAMERXSTREAMMIX.streammixmixLevel` (double 0–1) | Kopfhörer-Pegel: `MIX.mixLevelWithAnchor` (Text) |
|---|---|---|
| Mic | 179 | 59 |
| Headset | 180 | 69 |
| Wireless | 181 | 79 |
| Pads | 182 | 169 |
| USB 1 | 183 | 129 |
| HDMI | 184 | 139 |
| USB 2 | 185 | 149 |

- Stream-Pegel: ganz unten 0,0, ganz oben 1,0 (am Mic ausgefahren), in Schritten von 0,01. Die Werte sind auf f32 gerundet und als double gesendet. Die Pfeile an den Fadern der App markieren etwa 0,71; laut OpenStentor (`values.md`, Pro II) ist 0,709 die Marke für 0 dB.
- Der Kopfhörer-Pegel ist ein Text wie `0.71|-1`: Pegel 0 bis 1, dann ein Anker (Bedeutung offen, bisher immer -1).
- Das Kettensymbol ist `MIX.mixLink` am selben Knoten wie der Kopfhörer-Pegel. Gekoppelt schreibt die App bei jeder Bewegung beide Pegel auf denselben Wert; das Gerät koppelt sie nicht selbst, soweit im Mitschnitt zu sehen. Beim Koppeln selbst schreibt sie nur `mixLink`; beide Pegel standen dabei gleich, das Koppeln ungleicher Pegel ist also nicht beobachtet.
- Den aktiven Eingang (Mic, Headset, Wireless) wählt die App mit `systemChannelSelected` 0, 1 oder 2 (int, Knoten `SYSTEM`). Je Wechsel sendet sie genau diese eine Nachricht. Am echten Gerät mit oxicaster bestätigt (2026-12-23): Nach dem Wechsel auf Headset und auf Wireless wich im Dump nur dieser Wert ab, nach dem Zurückstellen nichts. oxicaster schreibt ihn beim Umschalten und folgt ihm, wenn am Gerät umgeschaltet wird.
- Die 120 `MIX`-Knoten (59–178) sind 12 Blöcke zu je 10, ein Block je Eingang; der erste im Block ist der Kopfhörer-Mix. Die Stream-Knoten stehen dagegen in der Reihenfolge der `CHANNEL`-Knoten. Beides zusammen ergibt: Eingang 8 ist HDMI und 9 ist USB 2, umgekehrt zu CasterManager. Unabhängig von der Reihenfolge der Fader belegt: Vor allen Bewegungen zeigte die App HDMI gekoppelt und USB 2 entkoppelt, und im Dump davor war `mixLink` an 139 `true` und an 149 `false`.
- Die Pegel-Knoten haben kein Merkmal, das die Quelle nennt; sie unterscheiden sich nur durch die Position. oxicaster findet sie deshalb über die Position unter den gleichnamigen Knoten und zeigt sie nur, wenn der Baum so aufgebaut ist wie im Dump (`src/settings.rs`).
- Pegel in dB: OpenStentor hat eine am Pro II gemessene Tabelle (`values.md`, 4.1). Am Streamer X unbestätigt, oxicaster zeigt deshalb Prozent.
- Ein Dump nach der Sitzung wich vom Dump davor nur in den sechs Werten ab, die der Mitschnitt vorhersagte.
- Beim Verbinden schreibt die App von sich aus. Beobachtet: Kopfhörer-Pegel Mic sowie Stream-Pegel USB 1 und USB 2 von 0 auf 0,71, `channelAdvancedProcessing` an `CHANNEL` 37 auf `true`.
- Effektschalter des Mic, alle an `CHANNEL` mit `channelInputSource` 0: High-Pass `hpfOn`, De-Esser `deesserOn`, Noise Gate `noiseGateOn`, Compressor `compressorOn`, EQ `eqOn`, Aural Exciter (Ax) und Big Bottom (BB) gemeinsam `aphexOn`, Panorama `channelPanOn`. Jeder Klick sendet genau eine Nachricht.
- Die Effektregler liegen am selben `CHANNEL`-Knoten, alle double 0 bis 1 (Rohwert `x`). An jedem Regler wurden beide Enden und ein Zwischenwert in der App abgelesen (Ausnahmen in der Tabelle):

| Eigenschaft | Anzeige bei 0 bis 1 | Umrechnung |
|---|---|---|
| `hpfFrequency` | 20 bis 200 Hz | quadratisch |
| `hpfSlope` | 6 bis 24 dB/Okt | linear, Stufen zu 6 (1/3 ist 12) |
| `noiseGateThreshold`, `compressorThreshold`, `deesserThreshold` | -60 bis 0 dB | linear |
| `noiseGateAttack` | 0,1 bis 1000 ms | logarithmisch |
| `noiseGateHold` | 50 bis 2000 ms | nur Enden abgelesen, laut OpenStentor logarithmisch |
| `noiseGateRelease`, `deesserRelease` | 50 bis 2000 ms | logarithmisch |
| `noiseGateRange` | 0 bis -100 dB, 0 ist 0 dB | `-(100 - round(100·√(1 - x)))`, Formel aus OpenStentor, trifft alle abgelesenen Werte |
| `noiseGateHysteresis` | 0 bis 100 % | linear |
| `compressorRatio` | 1,5 bis 4,5 | quadratisch |
| `deesserRatio` | 1 bis 10 | quadratisch |
| `compressorAttack`, `deesserAttack` | 0,1 bis 10 ms | logarithmisch |
| `compressorRelease` | 5 bis 200 ms | logarithmisch |
| `compressorGain` | 0 bis 9 dB | linear |
| `deesserGain` | 0 bis 9 dB | nur Enden abgelesen |
| `deesserFrequency` | 1000 bis 8000 Hz | logarithmisch |
| `eqHighBell` / `eqMidBell` / `eqLowShelf` | 2000 bis 12000 / 200 bis 2000 / 20 bis 200 Hz | quadratisch |
| `eqHighGain`, `eqMidGain`, `eqLowGain` | -12 bis 12 dB | linear, 0,5 ist 0 dB |
| `aphexBBTune` | 60 bis 312 Hz | quadratisch |
| `aphexAETune` | 600 bis 5000 Hz | quadratisch |
| `aphexBBDrive`, `aphexAEMix` | 0 bis 100 % | linear |
| `channelPan` | 100 % links bis 100 % rechts | 0,5 ist Mitte |

  Quadratisch heißt `min + (max - min)·x²`, logarithmisch `min·(max/min)^x`. Alle Werte sendet die App auf f32 gerundet. Beim Ziehen rundet sie auf 0,01, bei `hpfSlope` auf Drittel und bei `noiseGateRange` anders (vermutlich auf ganze dB); Standardwerte wie 0,527 liegen dazwischen. Nicht bewegt: die EQ-Bandschalter und `eq*Q`.
- **Vorsicht:** Der Instrument-Schalter (Gitarrensymbol) schreibt nur `INPUTSOURCE.inputMicrophoneType`: an = 1, aus = 3. Das Gerät lädt daraufhin eine Voreinstellung für diesen Typ und meldet sie:
  - Typ 1: `inputType` 1, `inputInstrumentGain` 20, `channelBypassProcessing` `true`, Depth 0,75, Sparkle 0,8, Punch 0,7 und die daraus folgenden Effektwerte.
  - Typ 3: `inputType` 0, `inputMicrophoneGain` **25**, Depth 0,7, Sparkle 0,75 und die daraus folgenden Effektwerte. `channelBypassProcessing` blieb `true`.
  - Aus- und Einschalten stellt den alten Zustand also nicht wieder her. Vorher war der Typ 0 bei `inputType` 0; die App hat ihn nicht wieder gesetzt. Laut OpenStentor ist 1 Instrument und 3 Kondensator (Gain 25 passt), 0 dort Line-in mit `inputType` 2, was für den Streamer X nicht zum Dump passt.
- Schalter „Processing“ ist `channelBypassProcessing`, umgekehrt: `true` heißt aus. Er ändert keine anderen Werte.
- P48 ist `INPUTSOURCE.inputPower` (int): 1 an, 0 aus. Das Gerät ändert dabei sonst nichts. Legt 48 V auf den Eingang, braucht in oxicaster eine Rückfrage.
- `+` und `-` am Level senden den Gain in Schritten von 1. Headset und Wireless nehmen ihn genauso an (von oxicaster geschrieben, im Dump gesehen).
- Ohne Advanced zeigt die App nur die Regler Depth, Sparkle und Punch (`channelDepth`, `channelSparkle`, `channelPunch`, double 0 bis 1). Die App sendet nur diesen einen Wert; das Gerät rechnet daraus die echten Effektwerte aus und meldet sie. Aus den Endpunkten und dem Wert bei 0,6 abgeleitet:

| Regler (0 bis 1) | Setzt |
|---|---|
| Depth `d` | `eqLowGain` und `eqHighGain` = 0,5 + 0,125·d, `eqMidGain` = 0,5 - 0,0625·d, `aphexBBDrive` = 0,9·d |
| Sparkle `s` | `aphexAEMix` = 0,9·s |
| Punch `p` | `compressorThreshold` = 0,7667 - 0,2667·p, `compressorGain` = p/3, `deesserThreshold` = 0,5833 - 0,0833·p, `noiseGateThreshold` = 0,25 + p/6, `noiseGateRange` = √(0,13·p) |

  Die Schalter wie `noiseGateOn` ändern sie nicht. Bei 0,6 ergeben sie **nicht** die Standardwerte von Advanced: Wer einen der drei Regler bewegt, verliert diese, bis Advanced aus- und die Effekte damit zurückgesetzt werden.

  Am echten Gerät mit oxicaster bestätigt (2026-12-23): Bei ausgeschaltetem Advanced ändert jeder der drei genau die Werte aus der Tabelle, sonst nichts. Einen Reset für die drei selbst gibt es nicht, soweit gefunden: Advanced aus und an setzt nur die Effektwerte zurück, Depth, Sparkle und Punch bleiben stehen. Ab Werk standen sie auf 0,6 (erster Dump, Headset und Wireless heute noch). Zurück zum Werkszustand also: alle drei auf 0,6, dann Advanced an, aus und nach Wunsch wieder an. Der Kanal des Mic ist danach gleich dem im ersten Dump. Der Knopf „Reset effects“ macht genau das, mit 300 ms Pause je Schritt, und lässt Advanced, wie es war; am echten Gerät mit Advanced an und aus getestet.
- **Vorsicht:** `channelAdvancedProcessing` auf `false` setzt die Effekte des Kanals zurück, und zwar im Gerät. Die App sendet nur diese eine Nachricht (vorher fragt sie nach), das Gerät meldet danach selbst die geänderten Werte. Im Mitschnitt waren das genau die 19 Regler, die vom Standard abwichen. Schalter setzt es ebenfalls zurück, alle auf an: Im Test mit oxicaster waren sieben aus, danach waren alle außer `channelPanOn` wieder an. Panorama (`channelPan`, `channelPanOn`) und `channelBypassProcessing` bleiben, wie sie sind; Advanced wieder einzuschalten ändert nichts. Laut Dump unterscheiden sich die Effektwerte des Mic von Headset und Wireless nur bei Noise Gate, Advanced (`channelAdvancedProcessing`) und `channelBypassProcessing`.
- Headset (`CHANNEL` 29) und Wireless (`CHANNEL` 30) haben dieselben Effekte. Am echten Gerät mit oxicaster bestätigt (2026-12-23): alle 30 Werte, 8 Schalter, Advanced sowie Depth, Sparkle und Punch, jeweils nur am eigenen Knoten; nach dem Zurückstellen wichen 0 von 3164 Einträgen ab. Ab Werk ist Advanced dort aus, Processing aus und das Noise Gate **aus**. Advanced aus schaltet es an wie alle anderen Schalter: Der Zustand „Advanced aus, Gate aus“ ist danach mit oxicaster nicht mehr erreichbar.
- **Pegel meldet das Gerät nicht.** Die 18 `METER`-Knoten stehen in allen Dumps auf 0 (12 Stück, stereo) oder 1 (6 Stück, mono), im Mitschnitt kam in 37 Minuten keine einzige Änderung. `GUI.broadcastMeters` ist laut AccessCaster (`PROPERTY_LIST_PRO2.md`) auf dem Pro II wirkungslos, und OpenStentor findet dort keinen Wert für die Gain-Reduktion. Die Live-Anzeigen kommen deshalb aus dem USB-Ton: PipeWire-Quelle am Gerät 19f7:0038, stereo, 48 kHz, das ist der Stream-Mix nach Effekten und Mix-Pegeln. Was Compressor, Gate und De-Esser tun, ist daraus geschätzt. Mit echter Stimme von Felix ausprobiert, die Anzeigen laufen.
- `inputColour` an `INPUTSOURCE` ist die Farbe der Quelle (ARGB als Text): Mic `d43580`, Headset `59dd20`, Wireless `00c0e0`, Pads `dd1919`, USB 1 `ff7a00`, HDMI `00b800`, USB 2 `7000ff`.
- Die App zeigt den Mic-Gain als „54dB“ an, also gleich dem Rohwert.

### Streamer X laut CasterManager (sonst unbestätigt)

| Regler | Knoten-Index | Eigenschaft | Bereich |
|---|---|---|---|
| Mic-Gain | 191 | `inputMicrophoneGain` (laut Dump int, nicht u32) | 0–76 dB, belegt |
| Headset-Gain | 192 | `inputMicrophoneGain` (laut Dump int, nicht u32) | 0–40 dB, belegt |
| Mix-Pegel USB 1 / USB 2 / Pads / HDMI | 182 / 184 / 187 / 188, **widerlegt**, siehe oben | `streammixmixLevel` (f64) | 0–1 |
| Effekte Mic / Headset | `CHANNEL` 28 / 29 | `noiseGate*`, `compressor*`, `deesser*`, `eq*`, `hpf*`, `aphex*` | f64 0–1, Schalter bool |

- Kanalquellen ab Werk, in Reihenfolge der `CHANNEL`-Knoten: 0 Mic, 1 Headset, 2 Wireless, 11 Pads, 7 USB 1, 8 USB 2/Chat, 9 HDMI. 8 und 9 sind laut Mitschnitt vertauscht.
- Pads: 4 pro Bank, 8 Bänke.
- Umrechnung der Effektwerte in dB/Hz/ms: `values.md` von OpenStentor, Abschnitte 5.1 und 5.2. Pads: Abschnitte 6 und 7.3.
- Sounds: `transferModeType = 2` blendet beim Pro II den Pad-Speicher als USB-Laufwerk ein, `0` beendet das.

**Widerspruch:** Bei `channelOutputMute` heißt `true` laut rodey „Ton an“, CasterManager schreibt `true` zum Stummschalten. Vor dem ersten Schreiben am Gerät klären.

## Quellen

| Projekt | Commit | Lizenz | Wofür |
|---|---|---|---|
| [OpenStentor](https://github.com/BaptGosse/OpenStentor) | `d3a26ac` | MPL-2.0 | Rust: `crates/protocol`, Sitzung in `crates/device/src/session.rs`; Werte in `docs/protocol/values.md` |
| [CasterManager](https://github.com/ernestoacostame/CasterManager) | `c01b150` | MIT | Einzige gefundene Quelle für den Streamer X: `src/backend/state_manager.py`, `patches/` |
| [rcp2-cli](https://github.com/x1h0/rcp2-cli) | `c2f5591` | MIT | Rust-CLI, Grundlage von CasterManager |
| [rodey](https://github.com/seanheiney/rodey) | `bc3e70a` | MIT | `docs/PROTOCOL.md`: Handshake und Gefahren |
| [AccessCaster](https://github.com/ShaunPreece/AccessCaster) | `1dd8fe8` | GPL-3.0 | `docs/RODECASTER_PROTOCOL.txt`; nur nachlesen, keinen Code übernehmen (oxicaster ist MIT/Apache) |

## Windows-VM für Schritt 2

Liegt in `~/vms/windows` (dockur/windows, Windows 11, QEMU 11.1). Die RØDECaster App ist installiert, USB-Passthrough und Mitschnitt funktionieren (2026-12-23).

```bash
cd ~/vms/windows
docker compose -f compose.yml up -d                          # ohne USB, http://127.0.0.1:8006
docker compose -f compose.yml -f compose.capture.yml up -d   # mit USB und Mitschnitt, ohne Netzwerk
docker compose down
```

`compose.capture.yml` reicht nur `19f7:0038` durch. QEMU schreibt den USB-Verkehr nach `storage/streamer-x.pcap`: So sehen wir, was die App je Regler sendet, ohne nach jedem Regler zu dumpen. Der Mitschnitt enthält Seriennummer und Ton, wächst um rund 100 MB je Minute, wird beim nächsten Start überschrieben und kommt nicht ins Repo. Nur die HID-Pakete vom 2026-12-23, ohne Ton, liegen lokal in `/dumps/rode-app.pcap`.

Solange die VM mit USB läuft, fehlt der Streamer X unter Linux samt Audio; nach `docker compose down` ist er ohne Umstecken wieder da, nur die Freigabe per `setfacl` ist weg. App und `oxicaster` können also nur abwechselnd zugreifen. Firmware-Updates in der VM ablehnen, denn dockur unterstützt kein USB-Hotplug; ohne Netzwerk kann die App auch keine laden, solange sie keine mitbringt. Auch das Formatieren von Laufwerken ablehnen: Das Gerät meldet einen Massenspeicher.

Nach einem gescheiterten Firmware-Update hilft laut [RØDE](https://help.rode.com/hc/en-us/articles/8280402442255): P48-Taste beim Einstecken an USB 1 halten, auf dem erscheinenden Laufwerk `usb-update.img` löschen, neu einstecken, Update wiederholen (laut RØDE nur unter Windows 10).
