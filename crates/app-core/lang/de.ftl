### German interface texts. Each id is the id of the English text in en.ftl (docs/translating.md);
### a missing id shows the English text.

## crates/app-core/src/docs.rs

the-save-thread-is-not-running = der Speicher-Thread läuft nicht

## crates/app-core/src/palette_model.rs

not-indexed = nicht indiziert

## crates/app-core/src/settings_model.rs

no-file-dialog-is-available-on = Auf diesem System gibt es keinen Dateidialog: gib den Pfad direkt ein

appearance = Darstellung
automatic = Automatisch
editor = Editor
extensions = Erweiterungen
files-links = Dateien & Links
general = Allgemein
keyboard = Tastatur
language = Sprache
language-of-the-interface-automatic-follows = Sprache der Oberfläche; Automatisch folgt der Systemsprache
preview = Vorschau
toolbars = Symbolleisten
typst = Typst

## crates/app-core/src/git/mod.rs

stash-and-switch = Stashen und wechseln
switching-to-branch-would-overwrite-your = Der Wechsel zu { $branch } würde deine Änderungen überschreiben

## crates/app-core/src/git/ops.rs

error-your-changes-are-back = { $error }; deine Änderungen sind wieder da
error-your-changes-stay-in-the = { $error }; deine Änderungen bleiben im Stash: { $why }
stashed-your-changes-and-switched-to = Änderungen gestasht und zu { $branch } gewechselt
stashed-your-changes-untracked-files-too = Änderungen samt unversionierter Dateien gestasht und zu { $branch } gewechselt
the-switch-did-not-run = Der Wechsel lief nicht

## crates/app-core/src/settings_model.rs (Typst embeds)

typst-embeds-show = Typst-Einbettungen zeigen
pages-embeds-and-hover-previews-of = Seiten: Einbettungen und Hover-Vorschauen von .typ-Dateien zeigen die kompilierten Seiten. Quelltext: Sie zeigen den Typst-Code

## crates/ui-egui/src/preview/md/embed.rs

n-more-lines-2 =
    { $n ->
        [one] … { $n } weitere Zeile
       *[other] … { $n } weitere Zeilen
    }

## crates/ui-egui/src/preview/md/layout.rs

target-loading = » { $target } (wird geladen)

## crates/ui-egui/src/settings.rs

label-applies-after-restart = { $label } (gilt nach einem Neustart)
n-matching-shortcuts-in-keyboard =
    { $n ->
        [one] { $n } passendes Kürzel unter Tastatur
       *[other] { $n } passende Kürzel unter Tastatur
    }
no-matching-option = Keine passende Option
reset-all = Alles zurücksetzen
add-then-press-enter = Eingeben und mit der Eingabetaste hinzufügen
browse = Durchsuchen …
cannot-open-the-file-dialog-error = Der Dateidialog lässt sich nicht öffnen: { $error }
choose-with-the-system-file-dialog = Mit dem Dateidialog des Systems auswählen
did-you-mean-folder = Meintest du { $folder }?
does-not-exist = existiert nicht
not-in-this-workspace = nicht in diesem Arbeitsbereich
remove-item = { $item } entfernen
reset-every-option-and-shortcut-to = Jede Option und jedes Tastenkürzel auf den Standard zurücksetzen
search-all-settings = Alle Einstellungen durchsuchen
search-settings = Einstellungen durchsuchen

## crates/app-core/src/plugins/module.rs

n-new-plugins =
    { $n ->
        [one] { $n } neues Plugin
       *[other] { $n } neue Plugins
    }
plugin-command-id-is-not-available = Plugin-Befehl { $id } ist nicht verfügbar
plugin-name-stopped-reason = Plugin { $name } angehalten: { $reason }
plugins-are-turned-off-settings-plugins = Plugins sind ausgeschaltet (Einstellungen > Plugins)
plugins-cannot-start-their-thread-error = Plugins können ihren Thread nicht starten: { $error }
plugins-stopped = Plugins angehalten
retry = Erneut versuchen
review = Prüfen

## crates/app-core/src/settings_model.rs (plugins)

a-plugin-asks-for-its-permissions = Ein Plugin nennt in seiner plugin.toml die Rechte, die es braucht; ein neues Plugin oder eines, das mehr Rechte verlangt, läuft erst nach dem Aktivieren. „Neu laden“ liest den Ordner erneut ein
installed-plugins = Installierte Plugins
plugins = Plugins
run-the-wasm-plugins-in-the = WASM-Plugins aus dem Ordner „plugins“ im Konfigurationsordner ausführen; jedes läuft erst, wenn du es unten aktivierst, abgeschottet und ohne Netzwerkzugriff

## crates/ui-egui/src/settings.rs (plugins)

disabled = deaktiviert
enable = Aktivieren
enabled = aktiviert
enabled-2 = Aktiviert
failed-reason = fehlgeschlagen: { $reason }
ignore = Ignorieren
install-plugin = Plugin installieren …
install-plugin-2 = Plugin installieren
no-native-file-dialog-available-drop = Kein Dateidialog des Systems verfügbar; ziehe plugin.toml oder eine .wasm-Datei ins Fenster
no-plugins-in-path = Keine Plugins in { $path }
not-approved = nicht freigegeben
open-folder = Ordner öffnen
open-plugins-folder = Plugin-Ordner öffnen
plugin-plugin-toml-wasm = Plugin (plugin.toml, *.wasm)
read = lesen
read-notes = Notizen lesen
reading-the-plugins-folder = Plugin-Ordner wird gelesen …
reload = Neu laden
slow-ms-ms-per-call = langsam: { $ms } ms pro Aufruf
turn-plugins-on-to-load-them = Schalte Plugins ein, um sie zu laden.
wants-permissions = möchte: { $permissions }
write = schreiben
write-notes = Notizen schreiben

## crates/ui-egui/src/plugin_pane.rs (plugins)

no-plugin-provides-the-pane-pane = Kein Plugin stellt den Bereich { $pane } bereit
plugin-name-is-not-enabled = Plugin { $name } ist nicht aktiviert

## crates/ui-egui/src/sidebar/plugins.rs (plugins)

no-plugin-panels = Keine Plugin-Bereiche
no-rows-yet = Noch keine Zeilen
settings-plugins = Einstellungen > Plugins

## crates/app-core/src/command/mod.rs

editor-mode = Editormodus
insert-table = Tabelle einfügen
convert-virtual-link-to-real-link = Virtuellen Link in echten Link umwandeln

## crates/app-core/src/settings_model.rs (virtual links)

any-part-of-a-word = Beliebiger Teil eines Worts
excluded-folders = {"    "}Ausgeschlossene Ordner
excluded-words = {"    "}Ausgeschlossene Wörter
link-a-note-to-itself = {"    "}Notiz auf sich selbst verlinken
match-case = {"    "}Groß-/Kleinschreibung beachten
match-headings = {"    "}Überschriften erkennen
match-words = {"    "}Wörter erkennen
minimum-length = {"    "}Mindestlänge
only-these-folders = {"    "}Nur diese Ordner
text-that-matches-a-note-name = Text, der einem Notiznamen, Titel oder Alias entspricht, wird im Editor (Strg+Klick) und in der Vorschau (Klick) als Link angezeigt. In die Notiz wird nichts geschrieben und es ist kein Rückverweis; der Befehl „Virtuellen Link in echten Link umwandeln“ schreibt [[...]]
virtual-links = Virtuelle Links
virtual-links-a-name-must-be = Virtuelle Links: Namen nur als ganzes Wort, am Wortanfang oder an beliebiger Stelle im Wort erkennen
virtual-links-also-link-a-note = Virtuelle Links: auch den eigenen Namen und die Überschriften einer Notiz in dieser Notiz verlinken
virtual-links-headings-of-all-notes = Virtuelle Links: Überschriften aller Notizen sind auch Namen; ein Treffer öffnet die Notiz an dieser Überschrift
virtual-links-link-only-to-notes-2 = Virtuelle Links: nur auf Notizen in diesen Ordnern verlinken, relativ zu ihrem Arbeitsbereichsordner; leer = alle
virtual-links-never-link-to-notes-2 = Virtuelle Links: nie auf Notizen in diesen Ordnern verlinken, relativ zu ihrem Arbeitsbereichsordner
larp-mode = Larp-Modus
larp-mode-hide-chrome-center-text = Larp-Modus: Oberfläche ausblenden, Text zentrieren und die Zeilen darüber leicht anstrahlen
experimental-visual-effects-and-views-off = Experimentelle visuelle Effekte und Ansichten; aus, solange der Profimodus aktiv ist
galaxy-graph = {"    "}Galaxie-Graph
galaxy-solar-systems = {"    "}Galaxie-Sonnensysteme
larp-mode-interactive-3d-gpu-galaxy = Larp-Modus: interaktiver 3D-GPU-Galaxie-Graph aller Notizen und Links um ein Schwarzes Loch
larp-mode-organize-note-clusters-into = Larp-Modus: Notizcluster in kreisende Sonnen, Planeten, Monde und Ringe gliedern
virtual-links-names-that-are-never = Virtuelle Links: Namen, die nie als Link angezeigt werden (jede Schreibweise)
virtual-links-only-text-with-the = Virtuelle Links: nur Text mit derselben Groß- und Kleinschreibung wie der Notizname
virtual-links-shorter-names-in-characters = Virtuelle Links: Namen mit weniger Zeichen werden nie erkannt
whole-words = Ganze Wörter
word-starts = Wortanfänge

## crates/app-core/src/vlinks.rs

no-virtual-link-at-the-caret = Kein virtueller Link an der Schreibmarke
virtual-links-cannot-start-its-thread = Virtuelle Links: Thread lässt sich nicht starten: { $error }

## crates/ui-egui/src/editor/ctxmenu.rs

convert-to-real-link = In echten Link umwandeln

sidebar = Seitenleiste
theme = Farbschema
zoom = Zoom

## crates/ui-egui/src/newtab.rs

the-quotes-file-could-not-be = Die Zitatdatei konnte nicht gelesen werden

## crates/app-core/src/calendar.rs

add-a-folder-to-the-workspace = Füge dem Arbeitsbereich zuerst einen Ordner hinzu
calendar-is-off-settings-modules = Der Kalender ist ausgeschaltet (Einstellungen > Erweiterungen)
cannot-create-path-error = { $path } kann nicht erstellt werden: { $error }
daily-note-name = Name der Tagesnotiz
daily-note-template = Vorlage für Tagesnotizen
daily-note-template-error = Vorlage für Tagesnotizen: { $error }
daily-note-template-larger-than-1 = Vorlage für Tagesnotizen: größer als 1 MiB
daily-note-template-not-a-file = Vorlage für Tagesnotizen: keine Datei
daily-notes-folder = Ordner für Tagesnotizen
daily-notes-folder-is-not-in = Der Ordner für Tagesnotizen liegt nicht im Arbeitsbereich; stattdessen wird der erste Ordner verwendet
setting-value-must-be-a-relative = { $setting }: „{ $value }“ muss ein relativer Pfad im ersten Arbeitsbereichsordner sein

## crates/app-core/src/collab.rs

a-peer-s-change-does-not = eine Änderung der Gegenseite passt nicht zu dieser Notiz
a-shared-note-can-only-be = einer geteilten Notiz kannst du nur mit einer leeren Notiz beitreten
bad-data-from-a-peer-error = fehlerhafte Daten von der Gegenseite: { $error }
sharing-ended-reason = Teilen beendet: { $reason }
the-crdt-failed-on-a-peer = das CRDT ist an einer Änderung der Gegenseite gescheitert
the-file-on-disk-could-not = die Datei auf der Festplatte konnte nicht übernommen werden
the-file-on-disk-is-no = die Datei auf der Festplatte ist kein gültiger Text mehr
the-note-is-already-shared = die Notiz wird bereits geteilt
the-note-is-not-shared = die Notiz wird nicht geteilt
the-note-is-read-only = die Notiz ist schreibgeschützt
the-shared-text-and-the-note = der geteilte Text und die Notiz weichen voneinander ab
too-large-to-share-limit-mb = zu groß zum Teilen (Grenze { $mb } MB)

## crates/app-core/src/collab/net.rs

bad-data-from-the-peer-error = fehlerhafte Daten von der Gegenseite: { $error }
cannot-reach-the-host-error = der Host ist nicht erreichbar: { $error }
cannot-start-networking-error = das Netzwerk kann nicht gestartet werden: { $error }
connection-ended-error = Verbindung beendet: { $error }
the-host-did-not-answer-offline = der Host hat nicht geantwortet (offline oder teilt nicht mehr)
the-host-is-not-sharing-this = der Host teilt diese Notiz nicht mehr
the-peer-left = die Gegenseite hat die Sitzung verlassen
the-ticket-s-address-is-damaged = die Adresse im Ticket ist beschädigt

## crates/app-core/src/collab/session.rs

cannot-create-a-file-in-path = in { $path } kann keine Datei erstellt werden: { $error }
cannot-create-path-error-2 = { $path } kann nicht erstellt werden: { $error }
cannot-delete-path-error-2 = { $path } kann nicht gelöscht werden: { $error }
cannot-open-path-error = { $path } kann nicht geöffnet werden: { $error }
cannot-retry-error = Erneuter Versuch nicht möglich: { $error }
cannot-share-error = Teilen nicht möglich: { $error }
cannot-share-save-the-note-as = Teilen nicht möglich: speichere die Notiz zuerst als Datei
name-a-peer-joined = { $name }: jemand ist beigetreten
name-connected-to-the-host = { $name }: mit dem Host verbunden
name-could-not-sync-reason = { $name } konnte nicht synchronisieren: { $reason }
name-the-host-left-reason = { $name }: der Host hat die Sitzung verlassen ({ $reason })
name-the-peer-left-reason = { $name }: die Gegenseite hat die Sitzung verlassen ({ $reason })
sharing-ended = Teilen beendet
show = Anzeigen
the-host-refused-reason = der Host hat abgelehnt: { $reason }
the-note-was-closed = die Notiz wurde geschlossen
the-note-with-its-edit-history = die Notiz ist mit ihrem Bearbeitungsverlauf zu groß zum Senden
this-note-is-already-joined = dieser Notiz bist du bereits beigetreten

## crates/app-core/src/collab/wire.rs

not-an-iron-sheets-share-ticket = kein Freigabe-Ticket von iron sheets
the-ticket-is-cut = das Ticket ist unvollständig
the-ticket-is-cut-or-damaged = das Ticket ist unvollständig oder beschädigt
the-ticket-is-damaged = das Ticket ist beschädigt

## crates/app-core/src/command/copy.rs

cannot-copy-error = Kopieren nicht möglich: { $error }
cannot-copy-name-into-folder-error = { $name } kann nicht nach { $folder } kopiert werden: { $error }
copied-n-items-into-folder =
{ $n ->
[one] { $n } Element nach { $folder } kopiert
*[other] { $n } Elemente nach { $folder } kopiert
}
copying-files-percent = Dateien werden kopiert … { $percent } %

## crates/app-core/src/command/edit.rs

the-caret-is-not-in-a = Die Schreibmarke steht in keiner Tabelle

## crates/app-core/src/command/files.rs

cannot-create-folder-error = Ordner kann nicht erstellt werden: { $error }
cannot-create-note-error = Notiz kann nicht erstellt werden: { $error }
cannot-move-to-trash-error = Verschieben in den Papierkorb nicht möglich: { $error }
cannot-open-file-manager-error = Dateimanager kann nicht geöffnet werden: { $error }
folder-name = Ordnername
invalid-name = Ungültiger Name
move-name-to-the-trash = „{ $name }“ in den Papierkorb verschieben?
move-to-trash = In den Papierkorb verschieben
moved-name-to-trash = { $name } in den Papierkorb verschoben
name-add-typ-for-a-typst = Name (mit .typ für eine Typst-Notiz)
not-a-file-extension-ext = Keine Dateiendung: { $ext }
new-folder = Neuer Ordner
new-name = Neuer Name
new-note = Neue Notiz
rename = Umbenennen

## crates/app-core/src/command/mod.rs

about-iron-sheets = Über iron sheets
add-folder-by-path = Ordner per Pfad hinzufügen …
add-folder-to-workspace = Ordner zum Arbeitsbereich hinzufügen …
cannot-open-path-error-2 = { $path } kann nicht geöffnet werden: { $error }
cannot-save-error = Speichern nicht möglich: { $error }
close-all-tabs = Alle Tabs schließen
close-tab = Tab schließen
close-tabs-to-the-right = Tabs rechts schließen
command-palette = Befehlspalette
copy-path = Pfad kopieren
cycle-view-mode = Ansichtsmodus wechseln
delete-workspace = Arbeitsbereich löschen …
export-pdf = Als PDF exportieren …
find-in-note = In Notiz suchen
focus-sidebar = Seitenleiste fokussieren
fold-all-headings = Alle Überschriften einklappen
git-fetch = Git: Fetch
git-file-history = Git: Dateiverlauf
git-initialize-repository = Git: Repository anlegen
git-manage-remotes = Git: Remotes verwalten …
git-next-change = Git: Nächste Änderung
git-previous-change = Git: Vorherige Änderung
git-pull-fast-forward-only = Git: Pull (nur Fast-Forward)
git-push = Git: Push
git-show-the-change-at-the = Git: Änderung an der Schreibmarke zeigen
git-stash = Git: Stash …
git-switch-branch = Git: Branch wechseln …
git-undo-last-discard = Git: Letztes Verwerfen rückgängig machen
join-shared-note = Geteilter Notiz beitreten …
larger-editor-and-preview-font = Größere Schrift in Editor und Vorschau
larp-open-galaxy-graph = Larp: Galaxie-Graph öffnen
larp-toggle-typewriter-mode = Larp: Schreibmaschinenmodus umschalten
live-preview-mode = Live-Vorschau
move-file-to-trash = Datei in den Papierkorb verschieben
navigate-back = Zurück
navigate-forward = Vorwärts
new-browser-tab = Neuer Browser-Tab
new-tab = Neuer Tab
new-untitled-note = Neue unbenannte Notiz
new-workspace = Neuer Arbeitsbereich …
new-workspace-2 = Neuer Arbeitsbereich
next-tab = Nächster Tab
open-file = Datei öffnen …
open-in-default-app = Mit Standard-App öffnen
open-snippets-folder = Snippet-Ordner öffnen
open-themes-folder = Farbschema-Ordner öffnen
open-today-s-daily-note = Heutige Tagesnotiz öffnen
path-copied = Pfad kopiert
plugins-open-folder = Plugins: Ordner öffnen
plugins-reload = Plugins: Neu laden
preview-mode = Vorschau
previous-tab = Vorheriger Tab
quick-open = Schnellöffnen
quit = Beenden
reload-themes-and-snippets = Farbschemas und Snippets neu laden
rename-file = Datei umbenennen …
rename-workspace = Arbeitsbereich umbenennen …
rename-workspace-2 = Arbeitsbereich umbenennen
reopen-closed-tab = Geschlossenen Tab wieder öffnen
rescan-workspace = Arbeitsbereich neu einlesen
reset-zoom-and-font-sizes = Zoom und Schriftgrößen zurücksetzen
reveal-in-file-manager = Im Dateimanager zeigen
save = Speichern
save-all = Alle speichern
save-as = Speichern unter …
search-in-workspace = Im Arbeitsbereich suchen
settings = Einstellungen …
share-note = Notiz teilen
show-calendar = Kalender anzeigen
show-files = Dateien anzeigen
show-git-changes = Git-Änderungen anzeigen
show-links = Links anzeigen
show-outline = Gliederung anzeigen
show-plugin-panels = Plugin-Bereiche anzeigen
show-search = Suche anzeigen
show-symbols = Symbole anzeigen
smaller-editor-and-preview-font = Kleinere Schrift in Editor und Vorschau
source-mode = Quelltext
split-mode = Geteilt
table-align-column-center = Tabelle: Spalte zentrieren
table-align-column-left = Tabelle: Spalte linksbündig
table-align-column-right = Tabelle: Spalte rechtsbündig
table-clear-column = Tabelle: Spalte leeren
table-clear-row = Tabelle: Zeile leeren
table-delete-column = Tabelle: Spalte löschen
table-delete-row = Tabelle: Zeile löschen
table-format = Tabelle: Formatieren
table-insert-column-left = Tabelle: Spalte links einfügen
table-insert-column-right = Tabelle: Spalte rechts einfügen
table-insert-row-above = Tabelle: Zeile darüber einfügen
table-insert-row-below = Tabelle: Zeile darunter einfügen
table-remove-column-alignment = Tabelle: Spaltenausrichtung entfernen
dark-mode = Dunkelmodus
dark-mode-dark = Dunkelmodus: dunkel
dark-mode-follow-the-system = Dunkelmodus: wie das System
dark-mode-light = Dunkelmodus: hell
toggle-fold-at-caret = Überschrift an der Schreibmarke ein-/ausklappen
toggle-line-wrap = Zeilenumbruch ein/aus
toggle-fullscreen = Vollbild ein/aus
toggle-performance-overlay = Leistungsanzeige ein/aus
toggle-preview-full-width = Vorschau in voller Breite ein/aus
toggle-professional-mode = Profimodus ein/aus
toggle-sidebar = Seitenleiste ein/aus
toggle-synchronized-scrolling = Synchrones Scrollen ein/aus
toggle-typewriter-mode = Schreibmaschinenmodus
undo-remove-folder = Entfernen des Ordners rückgängig machen
unfold-all-headings = Alle Überschriften ausklappen
workspace-name = Name des Arbeitsbereichs
zoom-in = Vergrößern
zoom-out = Verkleinern

## crates/app-core/src/command/nav.rs

cannot-open-url-error = URL kann nicht geöffnet werden: { $error }
create = Erstellen
create-note = Notiz erstellen
created-path = { $path } erstellt
index-busy-link-to-note-not = Der Index ist noch beschäftigt: Link auf „{ $note }“ nicht geöffnet, bitte noch einmal klicken
note-name-does-not-exist = Die Notiz „{ $name }“ existiert nicht.
only-http-https-and-mailto-links = Nur http-, https- und mailto-Links können geöffnet werden
path-is-a-folder = { $path } ist ein Ordner

## crates/app-core/src/command/save.rs

cannot-read-the-untitled-note = Die unbenannte Notiz kann nicht gelesen werden
cannot-reload-error = Neu laden nicht möglich: { $error }
cannot-save-path-error = { $path } kann nicht gespeichert werden: { $error }
current-folder = Aktueller Ordner
home-folder = Persönlicher Ordner
path-already-exists-pick-another-name = { $path } existiert bereits; wähle einen anderen Namen
save-note-as = Notiz speichern unter
saved = Gespeichert
saved-as-path = Gespeichert als { $path }
the-folder-does-not-exist = Der Ordner existiert nicht
this-file-cannot-be-written-back = Diese Datei kann nicht zurückgeschrieben werden
this-file-was-opened-read-only = Diese Datei wurde schreibgeschützt geöffnet (ungültiges UTF-8)
untitled-notes-are-not-kept-because = Unbenannte Notizen werden nicht behalten, weil „Sitzung wiederherstellen“ aus ist. Vor dem Beenden speichern?
you-have-unsaved-changes-save-before = Es gibt ungespeicherte Änderungen. Vor dem Beenden speichern?

## crates/app-core/src/command/tabs.rs

cannot-delete-path-error = { $path } kann nicht gelöscht werden: { $error }
n-tabs-with-unsaved-changes-were =
    { $n ->
        [one] { $n } Tab mit ungespeicherten Änderungen wurde behalten
       *[other] { $n } Tabs mit ungespeicherten Änderungen wurden behalten
    }
save-changes-to-name = Änderungen an { $name } speichern?
save-name-before-closing = „{ $name }“ vor dem Schließen speichern?
still-loading-note = Notiz wird noch geladen …

## crates/app-core/src/command/view.rs

appearance-is-fixed-while-professional-mode = Im Profimodus ist die Darstellung festgelegt
cannot-open-snippets-folder-error = Snippet-Ordner kann nicht geöffnet werden: { $error }
cannot-open-themes-folder-error = Farbschema-Ordner kann nicht geöffnet werden: { $error }
font-size-pt = Schriftgröße { $size } pt
larp-mode-is-off-while-professional = Der Larp-Modus ist aus, solange der Profimodus aktiv ist
turn-on-larp-mode-in-settings = Schalte den Larp-Modus unter Einstellungen > Erweiterungen ein
typewriter-mode-off = Schreibmaschinenmodus aus
typewriter-mode-on = Schreibmaschinenmodus an
zoom-percent = Zoom { $percent } %

## crates/app-core/src/command/workspace.rs

a-workspace-with-that-name-exists = Es gibt bereits einen Arbeitsbereich mit diesem Namen
added-path = { $path } hinzugefügt
cannot-create-workspace-error = Arbeitsbereich kann nicht erstellt werden: { $error }
cannot-delete-workspace-error = Arbeitsbereich kann nicht gelöscht werden: { $error }
cannot-rename-workspace-error = Arbeitsbereich kann nicht umbenannt werden: { $error }
delete = Löschen
delete-workspace-2 = Arbeitsbereich löschen
delete-workspace-name-your-files-are = Arbeitsbereich „{ $name }“ löschen? Deine Dateien bleiben unverändert.
folder-is-already-in-the-workspace = Der Ordner ist bereits im Arbeitsbereich
folder-overlaps-with-a-folder-already = Der Ordner überschneidet sich mit einem Ordner im Arbeitsbereich
nothing-to-undo = Nichts rückgängig zu machen
path-is-no-longer-a-folder = { $path } ist kein Ordner mehr
path-is-not-a-folder = { $path } ist kein Ordner
removed-name-from-workspace = { $name } aus dem Arbeitsbereich entfernt
rescanning = Wird neu eingelesen …
save-changes-before-deleting-this-workspace = Änderungen speichern, bevor dieser Arbeitsbereich gelöscht wird?
save-changes-before-switching-workspace = Änderungen vor dem Wechsel des Arbeitsbereichs speichern?
the-folder-is-already-in-the = Der Ordner ist bereits im Arbeitsbereich
undo = Rückgängig
workspace-name-2 = Arbeitsbereich „{ $name }“
workspace-name-not-found = Arbeitsbereich „{ $name }“ nicht gefunden

## crates/app-core/src/dialogs.rs

cannot-start-directory-reader = der Ordner kann nicht gelesen werden (Thread startet nicht)

## crates/app-core/src/editor/find_model.rs

bad-regex = ungültiger regulärer Ausdruck

## crates/app-core/src/git/backup.rs

could-not-back-up-path-error = { $path } konnte nicht gesichert werden: { $error }; nichts wurde verworfen
could-not-make-the-backup-folder = der Sicherungsordner konnte nicht angelegt werden: { $error }
could-not-restore-path-error = { $path } konnte nicht wiederhergestellt werden: { $error }
discarded-path = { $path } verworfen
discarded-path-backup-backup = { $path } verworfen. Sicherung: { $backup }
discarding-a-folder-is-not-supported = Ordner lassen sich nicht verwerfen; nutze dafür den Dateibaum
no-discarded-file-to-restore = Keine verworfene Datei zum Wiederherstellen
not-a-backup-of-this-repository = Keine Sicherung dieses Repositorys
path-changed-since-it-was-discarded = { $path } wurde seit dem Verwerfen geändert und wird nicht überschrieben. Die Kopie liegt unter { $backup }
path-is-not-a-path-inside = „{ $path }“ ist kein Pfad im Repository
path-is-not-a-regular-file = { $path } ist keine normale Datei; nutze ein Terminal
path-is-over-50-mb-too = { $path } ist größer als 50 MB und zu groß für eine Sicherung; verwirf die Datei in einem Terminal
path-is-reached-through-a-symbolic = { $path } liegt hinter einem symbolischen Link; nutze ein Terminal
restored-path = { $path } wiederhergestellt

## crates/app-core/src/git/lists.rs

hash-is-not-a-commit = „{ $hash }“ ist kein Commit
this-version-is-larger-than-2 = Diese Version ist größer als 2 MiB und wird nicht angezeigt

## crates/app-core/src/git/mod.rs

add-remote = Remote hinzufügen
amend = Commit ergänzen
apply-stash = Stash anwenden
branches = Branches
commit = Commit
delete-branch = Branch löschen
discard = Verwerfen
drop-stash = Stash löschen
enter-a-commit-message-first = Gib zuerst eine Commit-Nachricht ein
fetch = Fetch
git-is-not-running = Git läuft nicht
history = Verlauf
in-folder = {" "}in { $folder }
init = Repository anlegen
new-branch = Neuer Branch
op-failed-error = { $op } fehlgeschlagen: { $error }
op-failed-error-run-git-command = { $op } fehlgeschlagen: { $error }. Führe `git { $command }` in einem Terminal aus{ $where }.
open-a-note-in-the-folder = Öffne zuerst eine Notiz in diesem Ordner
open-a-note-inside-a-repository = Öffne zuerst eine Notiz in einem Repository
pop-stash = Stash anwenden und löschen
pull = Pull
push = Push
remote = Remote
remotes = Remotes
remove-remote = Remote entfernen
rename-remote = Remote umbenennen
stage = Stagen
stage-all = Alles stagen
stage-hunk = Abschnitt stagen
stash = Stash
stashes = Stashes
switch-branch = Branch wechseln
that-file-has-no-changes-to = Diese Datei hat keine Änderungen zum Verwerfen
that-file-is-not-inside-the = Diese Datei liegt nicht im Repository
this-folder-is-already-in-a = Dieser Ordner ist bereits in einem Git-Repository
this-folder-is-not-in-a = Dieser Ordner ist in keinem Git-Repository
this-note-is-not-in-a = Diese Notiz ist in keinem Git-Repository
undo-discard = Verwerfen rückgängig machen
unstage = Unstagen
unstage-hunk = Abschnitt unstagen
wait-for-the-running-op-to = Warte, bis „{ $op }“ abgeschlossen ist

## crates/app-core/src/git/model.rs

ahead-n = { $n } voraus
behind-n = { $n } hinterher
head-detached = HEAD (losgelöst)

## crates/app-core/src/git/ops.rs

added-remote-remote = Remote { $remote } hinzugefügt
applied-and-dropped-the-stash = Stash angewendet und gelöscht
applied-the-stash = Stash angewendet
created-and-switched-to-branch = { $branch } erstellt und dorthin gewechselt
deleted-branch-branch = Branch { $branch } gelöscht
dropped-the-stash = Stash gelöscht
fetched = Fetch abgeschlossen
git-does-not-know-who-you = Git weiß nicht, wer du bist ({ $key } ist nicht gesetzt). Führe in einem Terminal aus: git config --global user.name "Dein Name" und git config --global user.email du@example.com
git-timed-out-check-the-working = Zeitüberschreitung bei git; prüfe das Arbeitsverzeichnis
init-runs-before-the-repository-checks = Das Anlegen läuft vor den Repository-Prüfungen
no-local-changes-to-stash = Keine lokalen Änderungen zum Stashen
only-regular-files-that-are-not = Nur normale Dateien ohne Konflikt können abschnittsweise gestagt werden
pushed = Push abgeschlossen
removed-remote-remote = Remote { $remote } entfernt
renamed-remote-from-to-to = Remote { $from } in { $to } umbenannt
staged-all-changes = Alle Änderungen gestagt
staged-hunk-in-path = Abschnitt in { $path } gestagt
staged-path = { $path } gestagt
switched-to-branch = Zu { $branch } gewechselt
the-stash-list-changed-reopen-it = Die Stash-Liste hat sich geändert: öffne sie erneut
this-file-is-not-in-the = Diese Datei ist nicht im Index oder hat Konflikte
this-file-is-not-in-the-2 = Diese Datei ist nicht im letzten Commit: unstage die ganze Datei
this-note-is-too-large-for = Diese Notiz ist zu groß zum abschnittsweisen Stagen; stage die ganze Datei
unstaged-hunk-in-path = Abschnitt in { $path } unstaged
unstaged-path = { $path } unstaged
why-the-stash-is-kept = { $why }. Der Stash bleibt erhalten

## crates/app-core/src/git/process.rs

git-exited-with-status = git wurde mit { $status } beendet
git-timed-out = Zeitüberschreitung bei git
git-was-not-found = git wurde nicht gefunden
nothing-staged-to-commit = Nichts zum Committen gestagt

## crates/app-core/src/git/safety.rs

could-not-create-the-empty-hooks = der leere Hooks-Ordner im Cache konnte nicht angelegt werden
enter-a-name = Gib einen Namen ein
enter-a-url-or-a-path = Gib eine URL oder einen Pfad ein
git-could-not-read-this-repository = Git: die Konfiguration dieses Repositorys kann nicht gelesen werden
git-the-remote-remote-runs-a = Git: das Remote { $remote } führt einen Befehl aus; nutze git in einem Terminal
git-this-repository-s-own-config = Git: die eigene Konfiguration dieses Repositorys setzt { $key }; nutze git in einem Terminal
name-is-not-a-valid-name = „{ $name }“ ist kein gültiger Name
this-is-not-a-url = Das ist keine URL
this-url-would-run-a-command = Diese URL würde einen Befehl ausführen
use-letters-digits-and-only = Nur Buchstaben, Ziffern, - _ und . verwenden

## crates/app-core/src/git/worker.rs

could-not-start-git = git konnte nicht gestartet werden
could-not-start-git-error = git konnte nicht gestartet werden: { $error }

## crates/app-core/src/git_hunks.rs

could-not-split-the-file-into = Die Datei konnte nicht in Zeilen zerlegt werden
that-change-is-already-staged = Diese Änderung ist bereits gestagt
that-change-is-not-staged = Diese Änderung ist nicht gestagt
the-committed-version-is-a-binary = Die committete Version ist eine Binärdatei
the-note-changed-since-this-change = Die Notiz hat sich geändert, seit diese Änderung angezeigt wurde; versuche es erneut
the-staged-version-is-a-binary = Die gestagte Version ist eine Binärdatei

## crates/app-core/src/keymap.rs

add-a-caret = Schreibmarke hinzufügen
alt-click = Alt+Klick
continue-list-quote-or-accept-autocomplete = Liste / Zitat fortsetzen oder Vorschlag übernehmen
ctrl-click = Strg+Klick
editor-add-caret-above = Editor: Schreibmarke darüber hinzufügen
editor-add-caret-below = Editor: Schreibmarke darunter hinzufügen
editor-bold = Editor: Fett
editor-copy-line-down = Editor: Zeile nach unten kopieren
editor-copy-line-up = Editor: Zeile nach oben kopieren
editor-copy-selection-or-line-alt = Editor: Auswahl oder Zeile kopieren (Alt)
editor-cut-selection-or-line-alt = Editor: Auswahl oder Zeile ausschneiden (Alt)
editor-find-and-replace = Editor: Suchen und Ersetzen
editor-find-next = Editor: Weitersuchen
editor-find-previous = Editor: Rückwärts suchen
editor-inline-code = Editor: Inline-Code
editor-insert-link = Editor: Link einfügen
editor-italic = Editor: Kursiv
editor-move-line-down = Editor: Zeile nach unten verschieben
editor-move-line-up = Editor: Zeile nach oben verschieben
editor-select-all-occurrences = Editor: Alle Vorkommen auswählen
editor-select-next-occurrence = Editor: Nächstes Vorkommen auswählen
editor-trigger-completion = Editor: Vervollständigung auslösen
editor-undo-last-cursor = Editor: Letzte Schreibmarke zurücknehmen
enter = Eingabe
enter-shift-enter-in-the-replace = Eingabe / Umschalt+Eingabe im Ersetzen-Feld
escape-with-several-carets = Esc bei mehreren Schreibmarken
find-bar-replace-all = Suchleiste: Alle ersetzen
follow-link-under-the-pointer-shift = Link unter dem Mauszeiger öffnen (Umschalt kehrt die Wahl „neuer Tab“ um)
indent-outdent-list-item = Listenpunkt einrücken / ausrücken
keep-only-the-primary-caret = Nur die Hauptschreibmarke behalten
replace-and-go-to-the-next = Ersetzen und zum nächsten / vorherigen Treffer gehen
tab-shift-tab = Tab / Umschalt+Tab
unknown-command-id-in-keybindings = unbekannter Befehl „{ $id }“ in den Tastenkürzeln

## crates/app-core/src/keys.rs

needs-ctrl-or-alt-only-function = braucht Strg oder Alt (nur Funktionstasten funktionieren allein)

## crates/app-core/src/newtab.rs

a-journey-of-a-thousand-miles = Auch eine Reise von tausend Meilen beginnt mit einem einzigen Schritt.
he-who-has-a-why-to = Wer ein Warum zum Leben hat, erträgt fast jedes Wie.
it-is-not-that-we-have = Es ist nicht wenig Zeit, die wir haben, sondern es ist viel Zeit, die wir nicht nutzen.
knowing-yourself-is-the-beginning-of = Sich selbst zu kennen ist der Anfang aller Weisheit.
quotes-file-file-error = Zitatdatei { $file }: { $error }
quotes-file-file-has-no-quotes = Die Zitatdatei { $file } enthält keine Zitate
simplicity-is-the-ultimate-sophistication = Einfachheit ist die höchste Stufe der Vollendung.
the-only-thing-we-have-to = Das Einzige, was wir zu fürchten haben, ist die Furcht selbst.
the-unexamined-life-is-not-worth = Ein ungeprüftes Leben ist nicht lebenswert.
we-are-what-we-repeatedly-do = Wir sind, was wir wiederholt tun. Vortrefflichkeit ist daher keine Handlung, sondern eine Gewohnheit.
well-begun-is-half-done = Gut begonnen ist halb gewonnen.
what-we-think-we-become = Was wir denken, das werden wir.

## crates/app-core/src/palette_model.rs

closed = geschlossen
create-note-name = Notiz „{ $name }“ erstellen
enter-open-ctrl-enter-new-tab = Eingabe: öffnen  |  Strg+Eingabe: neuer Tab  |  Esc: schließen
enter-run-alt-enter-set-shortcut = Eingabe: ausführen  |  Alt+Eingabe: Tastenkürzel setzen  |  Rechtsklick: mehr  |  Esc: schließen
command-uses-its-default-shortcut-again = { $command } nutzt wieder sein Standard-Tastenkürzel
press-the-new-shortcut-for-command = Neues Tastenkürzel für { $command } drücken (Esc bricht ab)
shortcuts-of-command-removed = Tastenkürzel von { $command } entfernt
enter-search-esc-close = Eingabe: suchen  |  Esc: schließen
indexing-n-notes =
    { $n ->
        [one] Indizierung … { $n } Notiz
       *[other] Indizierung … { $n } Notizen
    }
n-notes =
    { $n ->
        [one] { $n } Notiz
       *[other] { $n } Notizen
    }
not-saved-to-a-folder = nicht in einem Ordner gespeichert
open = offen
open-note-type-for-commands-for = Notiz öffnen (> für Befehle, # für Tags)
recent = zuletzt
run-a-command = Befehl ausführen …
search-a-tag = Tag suchen …

## crates/app-core/src/plugins/module.rs

cannot-open-plugins-folder-error = Plugin-Ordner kann nicht geöffnet werden: { $error }

## crates/app-core/src/prefetch.rs

cannot-start-background-reader = der Lese-Thread kann nicht starten
is-a-folder = ist ein Ordner

## crates/app-core/src/sidebar/links_model.rs

backlinks = Rückverweise
backlinks-n = Rückverweise ({ $n })
finding-backlinks = Rückverweise werden gesucht …
indexing-workspace = Arbeitsbereich wird indiziert …
name-line-line = { $name } — Zeile { $line }
no-links = Keine Links
no-note-open = Keine Notiz geöffnet.
none = Keine.
not-indexed-yet-or-not-a = Noch nicht indiziert (oder keine Notiz).
outgoing-n = Ausgehend ({ $n })
tags-n = Tags ({ $n })
target-line-line = -> { $target } — Zeile { $line }
unresolved = {" "}(nicht aufgelöst)

## crates/app-core/src/sidebar/moves.rs

a-link-was-left-unchanged-the = ein Link blieb unverändert: der neue Name enthält # | [ ] ^ oder < >
cannot-move-a-folder-into-itself = Ein Ordner kann nicht in sich selbst verschoben werden
cannot-move-error = Verschieben nicht möglich: { $error }
could-not-edit = konnte nicht bearbeitet werden
could-not-update-links-in-n =
    { $n ->
        [one] Links in { $n } Notiz konnten nicht aktualisiert werden: { $list }
       *[other] Links in { $n } Notizen konnten nicht aktualisiert werden: { $list }
    }
don-t-update = Nicht aktualisieren
links-not-checked-still-indexing = Links nicht geprüft: Indizierung läuft noch
moved-name-to-folder = { $name } nach { $folder } verschoben
n-links =
    { $n ->
        [one] { $n } Link
       *[other] { $n } Links
    }
opened-and-edited-meanwhile-its-file = zwischendurch geöffnet und bearbeitet; die Datei wurde auf der Festplatte geändert
read-only = schreibgeschützt
update = Aktualisieren
update-links = Links aktualisieren
update-links-in-n-notes =
    { $n ->
        [one] Links in { $n } Notiz aktualisieren?
       *[other] Links in { $n } Notizen aktualisieren?
    }
updated-links-in-notes = { $links } in { $notes } aktualisiert

## crates/app-core/src/sidebar/search_model.rs

hits-in-files = { $hits } in { $files }
indexing-workspace-2 = Arbeitsbereich wird indiziert …
invalid-regular-expression-error = Ungültiger regulärer Ausdruck: { $error }
search-failed-error = Suche fehlgeschlagen: { $error }
limit-of-n-reached = {" "}(Grenze von { $n } erreicht)
n-files =
    { $n ->
        [one] { $n } Datei
       *[other] { $n } Dateien
    }
n-hits =
    { $n ->
        [one] { $n } Treffer
       *[other] { $n } Treffer
    }
no-results-for-query = Keine Ergebnisse für „{ $query }“
searching = , Suche läuft …
type-to-search-all-notes = Tippe, um alle Notizen zu durchsuchen

## crates/app-core/src/spell.rs

affix-file-error = Affix-Datei: { $error }
dictionary-file-error = Wörterbuchdatei: { $error }
encoding-set-is-not-supported-utf = Kodierung { $set } wird nicht unterstützt (nur UTF-8, ISO8859-1 und ISO8859-15)
not-valid-utf-8-error = kein gültiges UTF-8: { $error }
spell-check-cannot-save-word-to = Rechtschreibprüfung: „{ $word }“ kann nicht in { $path } gespeichert werden: { $error }
spell-check-cannot-start-its-thread = Rechtschreibprüfung: Thread kann nicht starten: { $error }
spell-check-dictionary-id-failed-and = Rechtschreibprüfung: Wörterbuch { $id } hat einen Fehler verursacht und wurde deaktiviert
spell-check-dictionary-id-not-used = Rechtschreibprüfung: Wörterbuch { $id } nicht verwendet: { $error }
spell-check-cannot-remove-dictionary-id = Rechtschreibprüfung: Wörterbuch { $id } kann nicht entfernt werden: { $error }
spell-check-cannot-remove-word-from = Rechtschreibprüfung: „{ $word }“ kann nicht aus { $path } entfernt werden: { $error }
the-file-is-larger-than-64 = die Datei ist größer als 64 MB
the-server-did-not-send-a = der Server hat kein Hunspell-Wörterbuch geschickt
url-error = { $url }: { $error }
the-dictionary-parser-crashed = der Wörterbuch-Parser ist abgestürzt

## crates/app-core/src/state.rs

cannot-open-a-new-note-error = Neue Notiz kann nicht geöffnet werden: { $error }
cannot-save-settings-error = Einstellungen können nicht gespeichert werden: { $error }
cannot-save-workspace-error = Arbeitsbereich kann nicht gespeichert werden: { $error }
ignored-keybindings-list = Ignorierte Tastenkürzel: { $list }

## crates/app-core/src/statusbar_model.rs

changes-in-some-folders-are-not = Änderungen in manchen Ordnern werden nicht erkannt. Erhöhe fs.inotify.max_user_watches (sysctl) und klicke dann auf „Neu einlesen“.
draft = Entwurf
error-message = Fehler: { $message }
file-watching-limit-reached = Grenze der Dateiüberwachung erreicht
index-failed-rescan = Indizierung fehlgeschlagen: Neu einlesen
indexing-n-files =
    { $n ->
        [one] Indizierung … ({ $n } Datei)
       *[other] Indizierung … ({ $n } Dateien)
    }
ln-line-col-col = Z { $line }, Sp { $col }
loading-syntax-highlighting = Syntaxhervorhebung wird geladen …
n-chars =
    { $n ->
        [one] { $n } Zeichen
       *[other] { $n } Zeichen
    }
n-words =
    { $n ->
        [one] { $n } Wort
       *[other] { $n } Wörter
    }
opening-link = Link wird geöffnet …
read-only-2 = Schreibgeschützt
save-failed = Speichern fehlgeschlagen
saving-2 = Wird gespeichert …
unsaved = Ungespeichert

## crates/app-core/src/theme_load.rs

and-n-more = {" "}und { $n } weitere
cannot-reload-themes-error = Farbschemas können nicht neu geladen werden: { $error }
dark = dunkel
light = hell
snippet-error = Snippet: { $error }
snippet-name-problems = Snippet { $name }: { $problems }
theme-error = Farbschema: { $error }
theme-name = Farbschema { $name }
theme-name-problems = Farbschema { $name }: { $problems }
who-low-contrast-mode-name-ratio = { $who }: geringer Kontrast ({ $mode }): { $name } { $ratio }:1, nötig sind { $min }:1{ $more }

## crates/app-core/src/theme_model.rs

bad-colour-value-for-key = ungültige Farbe „{ $value }“ für { $key }
unknown-key-key = unbekannter Schlüssel { $key }

## crates/app-core/src/webview.rs

browser-message = Browser: { $message }
browser-window-closed = Browserfenster geschlossen
browser-window-crashed-code = Browserfenster abgestürzt ({ $code })
browser-window-crashed-code-reason = Browserfenster abgestürzt ({ $code }): { $reason }
cannot-start-the-browser-helper-error = Der Browser-Helfer kann nicht starten: { $error }
cannot-start-the-browser-helper-path = Der Browser-Helfer { $path } kann nicht starten: { $error }
exit-code-code = Exit-Code { $code }
killed = abgebrochen
no-browser-helper-at-path = Kein Browser-Helfer unter { $path }
not-a-web-address-address-only = Keine Webadresse: { $address } (nur http- und https-Seiten öffnen sich in einem Browser-Tab)
the-app-binary-cannot-be-started = Die App kann nicht als Browser-Helfer gestartet werden ({ $path })
the-browser-helper-could-not-load = Der Browser-Helfer konnte eine Bibliothek nicht laden: Unter Linux braucht er WebKitGTK 4.1 (libwebkit2gtk-4.1)
the-browser-helper-did-not-open = Der Browser-Helfer hat sein Fenster nicht innerhalb von { $seconds } s geöffnet
the-browser-helper-ended-before-its = Der Browser-Helfer wurde beendet, bevor sich sein Fenster öffnete ({ $code })
the-page-could-not-be-painted = Die Seite konnte nicht im Tab gezeichnet werden

## crates/app-core/src/settings_model.rs (L2)

a-gutter-left-of-the-source = Eine Leiste links neben dem Quelltext-Editor
a-note-shown-in-a-dock = Eine Notiz in einem Bereich ohne Fokus behält Quelltext, Live oder Geteilt; aus: sie zeigt nur ihre Vorschau, bis du hineinklickst
a-single-newline-inside-a-paragraph = Ein einfacher Zeilenumbruch in einem Absatz wird als Zeilenumbruch gezeigt (Obsidian); aus: die Zeilen werden mit einem Leerzeichen verbunden (CommonMark)
a-smear-behind-the-moving-caret = Eine Spur hinter der Schreibmarke, wenn sie sich bewegt (wie in Zed oder Neovide)
accent = Akzent
also-load-installed-fonts-for-typst = Auch installierte Schriften für Typst laden
always = Immer
animation-speed = Animationsgeschwindigkeit
animations = Animationen
animations-caret = Animationen: Schreibmarke
animations-file-tree = Animationen: Dateibaum
animations-menus = Animationen: Menüs
animations-sidebar-slide = Animationen: Seitenleiste einblenden
animations-zoom = Animationen: Zoom
arrow-keys-navigate-completion-popup = Pfeiltasten steuern das Vervollständigungsmenü
arrows-and-operators-as-one-glyph = Pfeile und Operatoren als ein Zeichen: mit einer Ligaturschrift wie Lilex im Editor und als Unicode-Zeichen im Vorschautext; aus: jedes Zeichen wird einzeln gezeichnet
ask = Fragen
ask-first-the-dialog-s-checkbox = Vorher nachfragen; abschaltbar über das Kontrollkästchen im Dialog
attachment-location = Speicherort für Anhänge
attachment-specific-folder = Bestimmter Ordner für Anhänge
attachment-subfolder-name = Name des Unterordners für Anhänge
attachments = Anhänge
auto = Automatisch
auto-close-brackets-and-quotes = Klammern und Anführungszeichen automatisch schließen
auto-detects-latex-or-typst-per = „Automatisch“ erkennt LaTeX oder Typst für jede Formel, in $...$, $$...$$ und ```math; .typ-Notizen bleiben Typst
autosave = Automatisch speichern
autosave-delay-ms = Verzögerung für automatisches Speichern (ms)
background-of-text-fields-and-of = Hintergrund von Textfeldern und der Tableiste
behind-the-text-only = Nur hinter dem Text
big-notes = Große Notizen
block-quotes-in-the-editor = Blockzitate im Editor
bold-text-in-the-editor = Fetter Text im Editor
calendar = Kalender
calendar-file-name-without-md-yyyy-2 = Kalender: Dateiname ohne .md; YYYY, MM, DD und die übrigen Moment.js-Datumsplatzhalter (dddd Wochentag, Do 1st, MMMM Monat, WW ISO-Woche; [Text] bleibt wörtlich); der Name muss genau einen Tag bestimmen; / legt Unterordner an
calendar-folder-under-the-first-workspace = Kalender: Ordner im ersten Arbeitsbereichsordner; leer = dieser Ordner selbst
calendar-note-whose-text-starts-a = Kalender: Notiz, deren Text eine neue Tagesnotiz beginnt (Pfad im ersten Arbeitsbereichsordner); leer = eine Überschrift mit dem Datum
calendar-which-workspace-folder-holds-the = Kalender: welcher Arbeitsbereichsordner die Tagesnotizen und die Vorlage enthält; leer = der erste
caret = Schreibmarke
caret-glide-ms = Gleiten der Schreibmarke (ms)
caret-position = Position der Schreibmarke
caret-trail = Spur der Schreibmarke
character = Zeichen
clicking-a-folder-with-a-note = Ein Klick auf einen Ordner mit einer gleichnamigen Notiz (Foo/Foo.md) öffnet diese Notiz
code-block-background-in-source-view = Hintergrund von Codeblöcken in der Quelltextansicht
code-colour = Farbe für Code
code-highlighting = Code-Hervorhebung
collaboration = Zusammenarbeit
collapsed = Eingeklappt
colors = Farben
colour-files-from-the-snippets-folder = Farbdateien aus dem Snippet-Ordner, in Namensreihenfolge über das Farbschema gelegt
colours-fenced-code-blocks-in-preview = Färbt Codeblöcke in der Vorschau nach Sprache (Rust, Bash und viele mehr); aus: sie erscheinen als einfacher Text
comment-colour = Kommentarfarbe
comments-in-the-editor = Kommentare im Editor
complete-links-and-tags-while-typing = Links und Tags beim Tippen vervollständigen
completion = Vervollständigung
confirm-before-moving-to-trash = Vor dem Verschieben in den Papierkorb nachfragen
conflict-shortcut-is-also-used-by = Konflikt: { $shortcut } wird auch von { $commands } verwendet
custom-title-bar = Eigene Titelleiste
daily-note-name-2 = {"    "}Name der Tagesnotiz
daily-note-template-2 = {"    "}Vorlage für Tagesnotizen
daily-notes-folder-2 = {"    "}Ordner für Tagesnotizen
daily-notes-workspace-folder = {"    "}Arbeitsbereichsordner für Tagesnotizen
colours-of-the-app-default-a = Farben der App: Standard, ein eingebautes Farbschema oder eine Datei aus dem Farbschema-Ordner; jedes Farbschema hat eine helle und eine dunkle Variante
light-or-dark-variant-of-the = Helle oder dunkle Variante des Farbschemas, oder wie das System
default-view-mode = Standard-Ansichtsmodus
diagrams = Diagramme
dictionary-folders = {"    "}Wörterbuchordner
check-spelling-inside-quotation-marks = {"    "}Rechtschreibung in Anführungszeichen prüfen
check-spelling-in-quote-callouts = {"    "}Rechtschreibung in Zitat-Callouts prüfen
spell-check-also-check-words-between = Rechtschreibprüfung: auch Wörter zwischen doppelten Anführungszeichen ("…", “…”, „…“) prüfen; aus (Standard), wird zitierter Text nicht unterstrichen
spell-check-also-check-quote-and = Rechtschreibprüfung: auch > [!quote]- und > [!cite]-Callouts prüfen; aus (Standard), werden sie nicht unterstrichen
dot-files-and-folders-in-the = Dateien und Ordner mit führendem Punkt im Dateibaum
dropdown-arrows-and-the-fade-in = Aufklapppfeile und das Einblenden von Menüs
each-half-of-split-view-gets = Jede Hälfte der geteilten Ansicht bekommt einen eigenen Schalter (Quelltext, Live oder Vorschau), z. B. Live | Vorschau oder Quelltext | Live; aus: Geteilt ist Quelltext | Vorschau
editable-embed-depth = Tiefe bearbeitbarer Einbettungen
editor-background = Editor-Hintergrund
editor-font = Editorschrift
editor-font-file = Schriftdatei für den Editor
editor-font-size = Schriftgröße im Editor
editor-text = Editortext
embeds = Einbettungen
embeds-hover = Einbettungen & Hover-Vorschau
embeds-inside-embeds-are-drawn-down = Einbettungen in Einbettungen werden bis zu dieser Tiefe gezeichnet
emphasis-colour = Farbe für Hervorhebung
end-space-fraction-of-viewport = Platz unten (Anteil der Ansichtshöhe)
exclude-patterns = Ausschlussmuster
hidden-folders = Ausgeblendete Ordner
left-out-of-everything-tree-quick = Überall ausgelassen: Dateibaum, Schnellöffnen, Index, Links und Suche. Glob-Muster wie node_modules, *.bak, drafts/**
not-shown-in-the-tree-or = Nicht im Dateibaum und beim Schnellöffnen gezeigt, aber weiter indiziert, sodass Links und Einbettungen dorthin funktionieren (z. B. assets). Glob-Muster wie bei den Ausschlussmustern
search-folders = Ordner suchen
quick-open-also-lists-folders-opening = Schnellöffnen zeigt auch Ordner; ein gewählter Ordner wird im Dateibaum gezeigt
families-that-ship-with-the-app = Mitgelieferte Schriftfamilien
files = Dateien
files-that-are-not-markdown-typst = Dateien außer Markdown, Typst und Bildern
folder-notes = Ordnernotizen
folders-opening-and-closing-with-the = Ordner klappen mit drehendem Pfeil auf und zu
font = Schrift
git = Git
git-integration = Git-Integration
heading-colour = Farbe für Überschriften
headings-in-the-editor-and-the = Überschriften im Editor und in der Vorschau
hide-folder-notes = Ordnernotizen ausblenden
high-contrast = Hoher Kontrast
higher-makes-every-transition-faster-lower = Höher macht jeden Übergang schneller, niedriger langsamer (1 = Standard)
highlight-the-link-target-in-the = Linkziel im Dateibaum hervorheben
hide-extensions-in-file-tree = Dateiendungen im Dateibaum ausblenden
names-in-the-file-tree-are = Namen im Dateibaum erscheinen ohne diese Endungen: md, typ
ellipsis-position = Position der Auslassungspunkte (%)
where-a-long-name-in-the = Wo ein langer Name im Dateibaum gekürzt wird: 0 am Anfang, 100 am Ende
highlight-the-visible-part-of-big = Den sichtbaren Teil großer Notizen hervorheben
highlighting-size-limit-kib = Größengrenze für Hervorhebung (KiB)
hovering-a-link-to-a-note = Zeigt die Maus auf einen Link zu einer Notiz, erscheint die Notiz in einem Popup: nur mit gedrückter Strg-Taste, immer oder nie
how-long-the-caret-takes-to = Wie lange die Schreibmarke zu ihrer neuen Stelle gleitet (kleiner ist schneller; skaliert mit der Animationsgeschwindigkeit)
how-long-the-smear-s-tail = Wie lange die Spur der Schreibmarke nachläuft (0 = keine Spur; skaliert mit der Animationsgeschwindigkeit)
how-note-shows-inline-collapsed-to = Wie ![[Notiz]] erscheint: eingebettet, eingeklappt auf ihre Titelzeile (Klick klappt auf) oder nur als Link
how-solid-the-smear-is-next = Wie deckend die Spur direkt an der Schreibmarke ist
idle-time-before-a-note-is = Wartezeit ohne Eingabe, bevor eine Notiz gespeichert wird
images-shown-dimmed-behind-an-empty = Bilder, die abgeblendet hinter einem leeren Tab erscheinen; jeder neue Tab wählt eines zufällig und behält es
extensions-offered-next-to-the-name = Dateiendungen, die beim Anlegen einer Notiz neben dem Namen angeboten werden; die zuletzt benutzte ist vorausgewählt
inline = Eingebettet
inline-code-and-fences-in-the = Inline-Code und Codeblöcke im Editor
inline-html = Inline-HTML
insert-spaces-for-tab = Leerzeichen statt Tab einfügen
inside-a-popup-completes-typst-symbols = In $...$ vervollständigt ein Menü Typst-Symbole und -Funktionen oder LaTeX-Befehle; Tab oder Enter übernimmt, danach springt Tab zum nächsten Platzhalter
interface = Oberfläche
italic-text-in-the-editor = Kursiver Text im Editor
kanban-boards = Kanban-Boards
keep-the-caret-line-at-a = Die Zeile der Schreibmarke beim Tippen oder Bewegen auf einer festen Höhe in der Ansicht halten
keyword-colour = Farbe für Schlüsselwörter
keywords-in-the-editor = Schlüsselwörter im Editor
l-or-t-at-the-corner = „L“ oder „T“ an der Ecke jeder $...$-Formel
label-display-math-with-its-syntax = Abgesetzte Formeln mit ihrer Syntax beschriften
label-inline-math-with-its-syntax = Formeln im Text mit ihrer Syntax beschriften
larger-notes-are-highlighted-only-around = Größere Notizen werden nur um den sichtbaren Bereich hervorgehoben (oder gar nicht, siehe unten)
latex-or-typst-over-each-formula = „LaTeX“ oder „Typst“ über jeder $$...$$-Formel
layout = Layout
leave-the-folder-note-out-of = Die Ordnernotiz nicht im Inhalt ihres Ordners auflisten
lenient-inline-math = Großzügige Erkennung von Formeln im Text
ligatures = Ligaturen
ligatures-also-in-code-spans-and = Ligaturen: auch in Inline-Code und Codeblöcken (Editor und Vorschau; die Vorschau braucht dafür die Editorschrift)
ligatures-in-code = {"    "}Ligaturen in Code
ligatures-in-preview = {"    "}Ligaturen in der Vorschau
ligatures-show-in-preview-text-as = Ligaturen: -> => <= >= != <-> <=> im Vorschautext als Pfeile und Operatoren zeigen; beim Kopieren kommen die getippten Zeichen heraus
lilex-ligatures = Lilex (Ligaturen)
line-and-column = Zeile und Spalte
line-breaks-as-typed = Zeilenumbrüche wie getippt
link-colour = Linkfarbe
link-only = Nur Link
links = Links
links-in-the-editor-the-preview = Links im Editor, in der Vorschau und in der Oberfläche
double-click-on-a-table-opens = Doppelklick auf eine Tabelle öffnet ihren Quelltext
live-a-double-click-in-a = Live: ein Doppelklick in eine Tabellenzelle zeigt das Markdown der Tabelle. Aus: er markiert das Wort in der Zelle
linux-a-middle-click-pastes-the = Linux: ein Mittelklick fügt den zuletzt irgendwo auf dem Desktop markierten Text ein (die primäre Auswahl). Aus: er fügt nichts ein
live-button = {"    "}Live-Schaltfläche
live-preview = Live-Vorschau
markdown-preview-fills-the-pane-instead = Die Markdown-Vorschau füllt den Bereich statt einer 900 px breiten Spalte
markup-colour = Farbe für Auszeichnungen
markup-punctuation-in-the-editor = Markdown-Zeichen im Editor
master-switch-off-makes-every-transition = Hauptschalter: Aus schaltet alle Übergänge ab, unabhängig von den Schaltern darunter
math = Mathematik
math-autocomplete = Formeln vervollständigen
math-colour = Farbe für Formeln
math-in-the-editor = Formeln im Editor
math-syntax = Formelsyntax
fallback-math-syntax-for-empty-blocks = Formelsyntax für leere Formeln
with-math-syntax-auto-a-symbol = Bei Formelsyntax Auto lässt sich in einer leeren Formel ($$ $$) keine Syntax erkennen; ein dort eingefügtes Symbol wird in dieser geschrieben
maximum-embed-depth = Maximale Einbettungstiefe
maximum-embed-height-rows = Maximale Einbettungshöhe (Zeilen)
note-embeds-show-at-most-this = ![[Notiz]]-Einbettungen zeigen höchstens so viele Zeilen: im Editor scrollt der Kasten, die Vorschau endet mit einem Link zur Notiz
page-embed-width-of-pane = Breite eingebetteter Seiten (% des Bereichs)
embedded-pdf-and-typst-pages-are = Eingebettete PDF- und Typst-Seiten sind höchstens so breit, im Editor wie in der Vorschau
default-page-embed-height-px-0 = Standardhöhe eingebetteter Seiten (px, 0 = Originalgröße)
height-of-embedded-pdf-and-typst = Höhe eingebetteter PDF- und Typst-Seiten ohne #height= oder |BxH-Größe; 0 behält die eigene Größe der Seite
mermaid-blocks-as-images-off-shows = ```mermaid-Blöcke als Bilder; aus: der Code wird gezeigt
middle-click-pastes-the-selection = Mittelklick fügt die Auswahl ein
month-grid-in-the-sidebar-clicking = Monatsansicht in der Seitenleiste; ein Klick auf einen Tag öffnet oder erstellt seine Tagesnotiz (Befehl: „Heutige Tagesnotiz öffnen“)
mouse-back-forward-buttons = Maustasten Zurück/Vor
mouse-buttons-4-and-5-go = Maustasten 4 und 5 gehen im Verlauf des Tabs zurück und vor
mouse-wheel-scrolling-in-all-panes = Scrollen mit dem Mausrad in allen Bereichen (1 = Standard)
name = Name
add-this-extension-to-the-list = Diese Endung zur Liste hinzufügen
file-extension = Dateiendung
other-extension = Andere Endung
name-shown-to-collaborators = Dein Name beim gemeinsamen Bearbeiten
never = Nie
new-tab-background-images = Hintergrundbilder für neue Tabs
new-note-extensions = Endungen für neue Notizen
new-tab-page = Seite für neue Tabs
new-tab-quotes = Zitate in neuen Tabs
nn-dot-is-a-formula-too = $NN dot $ ist auch eine Formel (einfache Wörter mit einem Leerzeichen vor dem schließenden $, wie Typst-Symbolnamen); aus: solcher Text bleibt Text, so wie „$PATH are $“. Markdown selbst wertet ein $ nach einem Leerzeichen nie als Ende
note-embeds-can-be-edited-in = ![[Notiz]]-Einbettungen lassen sich bis zu dieser Tiefe direkt bearbeiten; 0 zeigt sie schreibgeschützt
notes-above-the-size-limit-highlighted = Notizen über der Größengrenze: nur um den sichtbaren Bereich hervorgehoben (Markdown). Aus: sie erscheinen als einfacher Text
notes-with-front-matter-kanban-plugin = Notizen mit dem Front-Matter kanban-plugin erscheinen in der Vorschau als Board; aus: sie erscheinen als einfaches Markdown
number-colour = Farbe für Zahlen
number-of-indexed-notes-indexing-progress = Anzahl der indizierten Notizen (der Fortschritt der Indizierung erscheint immer)
numbers-in-the-editor = Zahlen im Editor
off = Aus
off-gives-a-horizontal-scroll-bar = Aus: waagerechte Bildlaufleiste
off-the-system-browser-on-a = Aus: der Systembrowser. An: ein Browser-Tab, dessen Seite in einem eigenen Fenster erscheint
on-save = Beim Speichern
on-tab-types-spaces-off-tab = An: Tab schreibt Leerzeichen. Aus: Tab schreibt ein Tabulatorzeichen
open-links-in-a-new-tab = Links in einem neuen Tab öffnen
open-the-completion-popup-automatically-when = Das Vervollständigungsmenü automatisch beim Tippen von [[ oder # öffnen; Strg+Leertaste öffnet es immer an der Schreibmarke
open-web-links-in-a-browser = Weblinks in einem Browser-Tab öffnen
optional-ttf-or-otf-file-used = Optionale TTF- oder OTF-Datei, die stattdessen verwendet wird; wird nur gelesen, wenn gesetzt. Fett und kursiv nutzen dieselbe Datei
order-and-visibility-of-the-views-2 = Reihenfolge und Sichtbarkeit der Ansichten im Kopf der Seitenleiste; ausgeblendete Ansichten bleiben in der Befehlspalette und im Menü „Ansicht“
outline-the-file-of-the-link = Die Datei des Links unter der Schreibmarke umranden, sonst ihren nächsten sichtbaren Ordner
page-preview-on-hover = Seitenvorschau beim Daraufzeigen
panes-views = Bereiche & Ansichten
plain-text-in-the-editor = Einfacher Text im Editor
points = Punkte
present-the-app-clean-light-theme = Die App schlicht präsentieren: helles Farbschema, Standardschriften und -größen, keine Spur der Schreibmarke, keine Leistungsanzeige und keine Extras in neuen Tabs (jeder Punkt lässt sich unten abwählen). Deine Einstellungen bleiben gespeichert; UI-Zoom und hoher Kontrast (Barrierefreiheit) bleiben erhalten
preview-button = {"    "}Vorschau-Schaltfläche
preview-font = Vorschauschrift
preview-font-file = Schriftdatei für die Vorschau
preview-font-size = Schriftgröße in der Vorschau
preview-full-width = Vorschau in voller Breite
preview-prose-uses-the-editor-font = Vorschautext nutzt dieselbe Schriftfamilie wie der Editor statt der Vorschauschrift
professional-mode = Profimodus
professional-theme = {"    "}Farbschema im Profimodus
dark-mode-while-professional-mode-is = Dunkelmodus, solange der Profimodus an ist
follow-the-system = Wie das System
unchanged = Unverändert
default-fonts-and-sizes = {"    "}Standardschriften und -größen
professional-mode-uses-the-default-fonts = Der Profimodus nutzt die Standardschriften und -schriftgrößen
no-colour-overrides-themes-or-snippets = {"    "}Keine eigenen Farben, Farbschemas oder Snippets
professional-mode-ignores-your-colours-theme = Der Profimodus ignoriert deine Farben, die Farbschema-Datei und Snippets
no-caret-trail = {"    "}Keine Spur der Schreibmarke
professional-mode-turns-the-caret-trail = Der Profimodus schaltet die Spur der Schreibmarke aus
no-performance-overlay = {"    "}Keine Leistungsanzeige
professional-mode-hides-the-f12-performance = Der Profimodus blendet die F12-Leistungsanzeige aus
no-new-tab-image-or-quotes = {"    "}Kein Bild und kein Zitat in neuen Tabs
professional-mode-hides-the-new-tab = Der Profimodus blendet Hintergrundbild und Zitat in neuen Tabs aus
no-larp-mode = {"    "}Kein Larp-Modus
professional-mode-turns-larp-mode-off = Der Profimodus schaltet den Larp-Modus aus
quote-colour = Farbe für Zitate
quotes-file = Zitatdatei
re-render-mermaid-diagrams = Mermaid-Diagramme neu zeichnen
readable-line-length-in-editor = Lesbare Zeilenlänge im Editor
recording-cancelled = Aufnahme abgebrochen
red-underline-under-unknown-words-in = Rote Unterstreichung unter unbekannten Wörtern im Markdown-Quelltext-Editor (nicht in Code, Formeln, Links, Tags oder Front-Matter); Rechtsklick auf ein Wort zeigt Vorschläge. Nutzt die Hunspell-Wörterbücher aus den Ordnern unten; es werden keine mitgeliefert
render-math-in-markdown = Formeln in Markdown darstellen
render-mermaid-diagrams = Mermaid-Diagramme darstellen
reopen-the-tabs-of-the-last = Die Tabs der letzten Sitzung wieder öffnen, wenn ein Arbeitsbereich geöffnet wird
restore-session = Sitzung wiederherstellen
rewrite-links-to-a-note-or = Links auf eine Notiz oder einen Ordner anpassen, die umbenannt oder verschoben werden
same-folder-as-the-note = Derselbe Ordner wie die Notiz
save-changed-notes-automatically = Geänderte Notizen automatisch speichern
saved-unsaved-draft-read-only = Gespeichert, Ungespeichert, Entwurf, Schreibgeschützt
saving = Speichern
scale-factor-of-the-whole-interface = Skalierungsfaktor der gesamten Oberfläche
scroll-source-and-preview-together = Quelltext und Vorschau gemeinsam scrollen
scroll-speed = Scrollgeschwindigkeit
scrollable-space-below-the-last-line = Scrollbarer Platz unter der letzten Zeile im Editor und in der Vorschau als Anteil der Ansichtshöhe (0 = aus)
selected-rows-selection-and-quote-bar = Ausgewählte Zeilen, Auswahl und Zitatbalken
shift-flips-the-choice-for-one = Umschalt kehrt die Wahl für einen Klick um
shortcut-not-set-reason = { $shortcut } nicht gesetzt: { $reason }
shortcut-set-for-command = { $shortcut } für { $command } gesetzt
show-a-random-quote-at-the = Ein zufälliges Zitat unten in einem leeren Tab zeigen
show-cursor-in-preview = Schreibmarke in der Vorschau zeigen
show-embeds-in-source = Einbettungen im Quelltext zeigen
show-hidden-files = Versteckte Dateien zeigen
hide-files-hidden-by-the-os = Vom System versteckte Dateien ausblenden
files-and-folders-with-the-hidden = Dateien und Ordner mit dem Attribut „versteckt“ oder „System“, etwa desktop.ini
folder-indent-px = Ordner-Einrückung (px)
how-far-each-folder-level-is = Wie weit jede Ordnerebene im Dateibaum eingerückt wird
show-kbd-ctrl-kbd-as-a = <kbd>Strg</kbd> als Taste und <sup>, <sub>, <mark>, <u>, <s>, <b>, <i>, <code> als Formatierung in Vorschau und Live-Vorschau zeigen; aus: die Tags erscheinen wie geschrieben
show-line-numbers = Zeilennummern zeigen
indent-guides = Einrückungslinien
thin-vertical-lines-at-each-indentation = Dünne senkrechte Linien auf jeder Einrückungsebene (Tabulatorbreite) im Quelltext- und Live-Editor
show-non-note-files = Dateien zeigen, die keine Notizen sind
show-the-active-branch-and-dirty = Den aktiven Branch und die Zahl der Änderungen in der Statusleiste zeigen, Dateistatus im Dateibaum und Änderungsmarken in der Editor-Spalte (nutzt das System-git)
shown-at-your-caret-in-shared = Erscheint an deiner Schreibmarke in geteilten Notizen; leer = „Guest“
shown-for-the-active-note = Für die aktive Notiz gezeigt
sidebar-views = Ansichten der Seitenleiste
shows-and-hides-the-sidebar-left = Blendet die Seitenleiste ein und aus, links vom Menü „Datei“; Strg+B und das Menü „Ansicht“ bleiben
the-arrows-left-of-the-tabs = Die Pfeile links der Tabs; Alt+Links und Alt+Rechts bleiben
name-hidden-show-it-again-in = { $name } ausgeblendet. Wieder einblenden unter Einstellungen > { $section }
snippets = Snippets
source-button = {"    "}Quelltext-Schaltfläche
source-live-and-the-split-editor = Quelltext, Live und der Editor der geteilten Ansicht brechen in einer zentrierten, 900 px breiten Spalte um wie die Vorschau; „Vorschau in voller Breite ein/aus“ schaltet beides ab
source-split-and-preview-the-view = Quelltext, Geteilt und Vorschau; das Menü „Ansicht“ und die Befehlspalette bleiben
source-view-shows-the-embedded-note = Die Quelltextansicht zeigt die eingebettete Notiz in einem Kasten unter ihrer ![[...]]-Zeile
spaces-per-indent-level-tab-shift = Leerzeichen pro Einrückungsebene (Tab, Umschalt+Tab, Listen); ein Tabulatorzeichen wird im Editor und in der Vorschau so breit gezeichnet
specific-folder = Bestimmter Ordner
spell-check = Rechtschreibprüfung
spell-check-a-word-is-right = Rechtschreibprüfung: Ein Wort gilt als richtig, wenn eines der ausgewählten Wörterbücher es kennt
spell-check-languages = {"    "}Sprachen der Rechtschreibprüfung
download-dictionaries = {"    "}Wörterbücher herunterladen
personal-word-list = {"    "}Persönliche Wortliste
spell-check-downloads-the-libreoffice-hunspell = Rechtschreibprüfung: Lädt das Hunspell-Wörterbuch von LibreOffice für eine Sprache in den Wörterbuchordner des Konfigurationsordners, der vor den Ordnern oben durchsucht wird
spell-check-words-you-added-with-2 = Rechtschreibprüfung: Wörter, die du mit „Zum Wörterbuch hinzufügen“ aufgenommen hast; sie gelten in jeder Sprache als richtig. Ein Eintrag pro Zeile in dieser Datei; ein Wort mit seinen Formen ist das Wort, ein Schrägstrich und die Endungen: zeilenbasiert/e,es,en,er,em
spell-check-folders-searched-for-xx = Rechtschreibprüfung: Ordner, die nach Paaren xx_XX.dic + xx_XX.aff durchsucht werden (UTF-8, ISO8859-1 oder ISO8859-15); ~ ist dein persönlicher Ordner; liegt eine Sprache in mehreren Ordnern, gewinnt der frühere
split-button = {"    "}Geteilt-Schaltfläche
split-view-a-mode-for-each = Geteilte Ansicht: ein Modus je Hälfte
startup-session = Start & Sitzung
status-bar = Statusleiste
menu-bar-sidebar-button = Menüleiste: Schaltfläche „Seitenleiste“
status-bar-cursor-position = Statusleiste: Position der Schreibmarke
status-bar-note-count = Statusleiste: Anzahl der Notizen
status-bar-save-state = Statusleiste: Speicherstatus
status-bar-word-and-character-count = Statusleiste: Wörter und Zeichen
status-bar-workspace-name = Statusleiste: Name des Arbeitsbereichs
string-colour = Farbe für Zeichenketten
strings-in-the-editor = Zeichenketten im Editor
strong-colour = Farbe für fetten Text
stronger-text-and-border-colours = Kräftigere Text- und Rahmenfarben
subfolder-of-the-note-s-folder = Unterordner im Ordner der Notiz
sym-name = #sym.name
symbol-panel-insert-mode = Einfügemodus im Symbolbereich
symbols-fonts = Symbole & Schriften
synchronized-scroll-alignment = Ausrichtung beim synchronen Scrollen
synchronized-scrolling = Synchrones Scrollen
synchronized-scrolling-the-view-menu-and = Synchrones Scrollen; das Menü „Ansicht“ und die Befehlspalette bleiben
syntax-labels-in-the-source-view = Syntaxbeschriftungen auch in der Quelltextansicht
syntax-labels-only-in-auto-mode = Syntaxbeschriftungen nur im Modus Automatisch
tab-bar = Tableiste
tab-width = Tabbreite
tag-colour = Farbe für Tags
tags-in-the-editor = Tags im Editor
text-file-for-the-new-tab-2 = Textdatei mit den Zitaten für neue Tabs, eines pro Zeile, optional „ - Autor“; leer = eingebaute Zitate
text-size-of-the-interface-in = Textgröße der Oberfläche in Punkten; der UI-Zoom skaliert alles zusätzlich
the-editor-s-caret-is-drawn = Die Schreibmarke des Editors erscheint auch in der Vorschau: im Text, in einer Tabellenzelle, neben dem Symbol einer Formel; ein Mermaid-Diagramm umrahmt die Beschriftung auf der Zeile der Schreibmarke
the-interface-growing-or-shrinking-to = Die Oberfläche wächst oder schrumpft fließend auf den neuen Zoom
the-labels-switched-on-above-next = Die oben eingeschalteten Beschriftungen auch neben dem Quelltext der Formeln im Editor
the-live-view-mode-one-editor = Der Ansichtsmodus „Live“: ein Editor, der Markdown außer in der Zeile der Schreibmarke dargestellt zeigt. Aus: kein Live-Modus; Tabs darin zeigen den Quelltext
the-menu-bar-becomes-the-window = Die Menüleiste wird zur Titelleiste des Fensters, ohne Systemrahmen. Gilt nach einem Neustart
the-next-to-the-tabs-ctrl = Das + neben den Tabs; Strg+T bleibt
the-sidebar-sliding-out-and-in = Die Seitenleiste gleitet mit Strg+B heraus und herein
the-text-caret-gliding-to-its = Die Schreibmarke gleitet an ihre neue Stelle und blinkt weich
the-workspace-button-the-workspace-menu = Die Schaltfläche des Arbeitsbereichs; das Menü Arbeitsbereich bleibt
thickness-of-the-smear-s-tail = Dicke der Spur im Verhältnis zur Höhe der Schreibmarke, 0 bis 1
title-bar = Titelleiste
toolbar-new-tab-button = Symbolleiste: Schaltfläche „Neuer Tab“
toolbar-back-and-forward-buttons = Symbolleiste: Schaltflächen „Zurück“ und „Vorwärts“
toolbar-sync-button = Symbolleiste: Schaltfläche „Sync“
toolbar-view-mode-buttons = Symbolleiste: Schaltflächen für den Ansichtsmodus
top-of-viewport = Oberer Rand der Ansicht
trail-length-ms = Länge der Spur (ms)
trail-opacity = Deckkraft der Spur
trail-width-fraction-of-caret-height = Breite der Spur (Anteil der Höhe der Schreibmarke)
typewriter-caret-height-fraction-of-viewport = Höhe der Schreibmarke im Schreibmaschinenmodus (Anteil der Ansichtshöhe)
typewriter-mode = Schreibmaschinenmodus
typewriter-mode-2 = {"    "}Schreibmaschinenmodus
typing = Tippen
typing-or-adds-the-closing-one = Tippen von ( [ {"{"} " ' ` oder $ fügt das schließende Zeichen an
typst-math-in-and = Typst-Formeln in $...$ und $$...$$
ubuntu-sans-serif = Ubuntu (serifenlos)
ui-font-size = Schriftgröße der Oberfläche
ui-zoom = UI-Zoom
unfocused-panes-keep-their-view-mode = Bereiche ohne Fokus behalten ihren Ansichtsmodus
up-and-down-choose-an-item = Pfeil hoch und runter wählen einen Eintrag, solange das Menü offen ist; aus: Sie bewegen die Schreibmarke und schließen das Menü (Strg+N und Strg+P steuern es immer)
update-links-on-rename = Links beim Umbenennen anpassen
use-editor-font-in-preview = Editorschrift in der Vorschau verwenden
use-system-fonts = Systemschriften verwenden
used-by-specific-folder-a-path = Für „Bestimmter Ordner“: ein Pfad auf der Festplatte
used-by-subfolder-of-the-note = Für „Unterordner im Ordner der Notiz“; Standard: assets
vertical-position-of-the-caret-in = Senkrechte Position der Schreibmarke im Schreibmaschinenmodus von 0.1 (oben) bis 0.9 (unten); 0.5 ist mittig
view-mode-switch-the-live-button = Ansichtsschalter: Schaltfläche „Live“ (Markdown, mit der Erweiterung Live-Vorschau)
view-mode-switch-the-preview-button = Ansichtsschalter: Schaltfläche „Vorschau“
view-mode-switch-the-source-button = Ansichtsschalter: Schaltfläche „Quelltext“
view-mode-switch-the-split-button = Ansichtsschalter: Schaltfläche „Geteilt“
view-used-when-a-note-is = Ansicht beim Öffnen einer Notiz
what-clicking-a-symbol-inserts = Was ein Klick auf ein Symbol einfügt
where-pasted-images-are-saved = Wohin eingefügte Bilder gespeichert werden
which-point-in-split-view-stays = Welcher Punkt in der geteilten Ansicht ausgerichtet bleibt: der obere Rand des Bereichs oder die Zeile der Schreibmarke
while-typing = Beim Tippen
while-typing-after-a-short-pause = Beim Tippen: nach einer kurzen Pause. Beim Speichern: das letzte Bild bleibt, bis die Notiz gespeichert wird (automatisches Speichern zählt). Ein Syntaxfehler behält das letzte Bild und zeigt die Meldung darunter
whole-line = Ganze Zeile
whole-line-fills-the-row-behind = „Ganze Zeile“ füllt bei Codeblöcken die ganze Zeilenbreite, wie in Live; auch im Editor der geteilten Ansicht
with-a-fixed-math-syntax-every = Mit einer festen Formelsyntax hat jede Formel sie ohnehin
with-ctrl = Mit Strg
workspace-root-folder-of-the-note = Arbeitsbereichsordner der Notiz
wrap-long-lines = Lange Zeilen umbrechen

## crates/ui-egui/src/app.rs

cannot-install-plugin-error = Plugin kann nicht installiert werden: { $error }
cannot-reload-path-error = { $path } kann nicht neu geladen werden: { $error }
indexing-could-not-start-no-threads = Indizierung konnte nicht starten: keine Threads verfügbar
installed-plugin-name = Plugin { $name } installiert
installed-plugin-name-turn-plugins-on = Plugin { $name } installiert; schalte Plugins in Einstellungen > Plugins ein
no-native-file-dialog-available-using = Kein Dateidialog des Systems verfügbar; der eingebaute Ordnerbrowser wird verwendet
no-native-file-dialog-available-using-2 = Kein Dateidialog des Systems verfügbar; Schnellöffnen wird verwendet
no-system-font-for-script-installed = Keine Systemschrift für { $script } installiert
rescan = Neu einlesen

## crates/ui-egui/src/aux_window.rs

close = Schließen

## crates/ui-egui/src/collab.rs

connected-edits-sync-live = Verbunden: Änderungen werden live abgeglichen
connecting-to-the-host = Verbindung zum Host wird hergestellt …
copy-ticket = Ticket kopieren
closes-the-copy-and-deletes-it = Schließt die Kopie und löscht sie aus dem geteilten Ordner
everyone-who-joined-is-disconnected = Alle, die beigetreten sind, werden getrennt
hosting-you-share-this-note = Gastgeber: Du teilst diese Notiz
joined-a-copy-of-someone-else = Beigetreten: eine Kopie der Notiz von jemand anderem
joined-live = Live beigetreten
nobody-has-joined-yet = noch niemand beigetreten
role-with-names = { $role }, mit { $names }
send-it-to-the-people-you = Schicke es den Personen, mit denen du bearbeiten willst
shared-live-by-you = Von dir live geteilt
the-others-have-not-said-who = (die anderen haben ihren Namen noch nicht genannt)
the-ticket-is-a-password-everyone = Das Ticket ist ein Passwort: Alle, die es haben, können beitreten und diese Notiz bearbeiten, solange du sie teilst. Es enthält deine IP-Adressen. Nur „Teilen beenden“ macht es ungültig; „Erneut versuchen“ lässt es gültig.
failed-why = Fehlgeschlagen: { $why }
join = Beitreten
leave = Verlassen
starting-the-network = Netzwerk wird gestartet …
stop-sharing = Teilen beenden
the-host-left-why-edits-made = Der Host ist gegangen ({ $why }). Jetzt gemachte Änderungen werden beim Wiederverbinden zusammengeführt.
waiting-for-someone-to-join-with = Warten, bis jemand mit dem Ticket beitritt
you-me = Du ({ $me })

## crates/ui-egui/src/command.rs

cannot-copy-to-the-clipboard-error = Kopieren in die Zwischenablage nicht möglich: { $error }
copied-as-file = Als Datei kopiert

## crates/ui-egui/src/dialogs.rs

cancel = Abbrechen
do-not-show-again = Nicht mehr anzeigen
folder = Ordner
folder-path = Ordnerpfad
go = Los
go-to-this-folder = Zu diesem Ordner gehen
loading = Wird geladen …
name-must-not-be-empty = Der Name darf nicht leer sein
choose-the-place-in-the-system = Den Ort im Dateidialog des Systems wählen
filter-folders = Ordner filtern
finish-or-cancel-the-system-file = Schließe zuerst den Dateidialog des Systems
no-folder-matches-the-filter = Kein Ordner passt zum Filter
no-native-file-dialog-available-pick = Kein Dateidialog des Systems verfügbar; wähle einen Ordner aus der Liste
not-a-folder = Kein Ordner
notes = Notizen
select-this-folder = Diesen Ordner wählen

## crates/ui-egui/src/dock.rs

an-empty-tab-stays-in-the = Ein leerer Tab bleibt im Hauptfenster
close-title = { $title } schließen
could-not-open-a-window-its =
    { $n ->
        [one] Fenster konnte nicht geöffnet werden; sein { $n } Tab wurde ins Hauptfenster verschoben („In neues Fenster verschieben“ im Tab-Menü versucht es erneut)
       *[other] Fenster konnte nicht geöffnet werden; seine { $n } Tabs wurden ins Hauptfenster verschoben („In neues Fenster verschieben“ im Tab-Menü versucht es erneut)
    }
drag-a-view-here-or-pick = Ziehe eine Ansicht hierher oder wähle oben eine aus
move-to-main-window = Ins Hauptfenster verschieben

move-to-new-window = In neues Fenster verschieben
move-to-the-main-area = In den Hauptbereich verschieben
move-to-the-sidebar = In die Seitenleiste verschieben
new-window = Neues Fenster
not-saved-to-a-folder-yet = Noch in keinem Ordner gespeichert (Strg+S)
release-to-move-to-the-sidebar = Loslassen, um in die Seitenleiste zu verschieben
release-to-open-in-a-new = Loslassen, um in einem neuen Fenster zu öffnen
shared = geteilt
the-tab-is-already-alone-in = Der Tab ist bereits allein in seinem Fenster
unsaved-changes-in-name-answer-in = Ungespeicherte Änderungen in { $name }: bitte im Hauptfenster antworten
view-panel = Bereich { $view }

## crates/ui-egui/src/editor/ctxmenu.rs

add-to-dictionary = Zum Wörterbuch hinzufügen
align-center = Zentriert ausrichten
align-left = Links ausrichten
align-right = Rechts ausrichten
bold = Fett
clear-column = Spalte leeren
clear-row = Zeile leeren
code = Code
copy = Kopieren
cut = Ausschneiden
delete-column = Spalte löschen
delete-row = Zeile löschen
format = Format
format-table = Tabelle formatieren
highlight = Hervorheben
insert-column-left = Spalte links einfügen
insert-column-right = Spalte rechts einfügen
insert-link = Link einfügen
insert-row-above = Zeile darüber einfügen
insert-row-below = Zeile darunter einfügen
insert-wiki-link = Wiki-Link einfügen
italic = Kursiv
looking-for-suggestions = Suche nach Vorschlägen …
no-alignment = Keine Ausrichtung
no-suggestions = Keine Vorschläge
open-in-new-tab = In neuem Tab öffnen
open-link = Link öffnen
paste = Einfügen
paste-as-plain-text = Als reinen Text einfügen
select-all = Alles auswählen
strikethrough = Durchgestrichen
table = Tabelle

## crates/ui-egui/src/editor/embed.rs

cannot-read-the-note-error = Die Notiz kann nicht gelesen werden: { $error }
click-edit-the-embed-line-ctrl = Klick: Einbettungszeile bearbeiten; Strg+Klick: Notiz öffnen
embed-cycle-this-note-is-already = Einbettungsschleife: diese Notiz wird oben bereits gezeigt
embed-depth-limit-open-the-note = Einbettungstiefe erreicht: Öffne die Notiz, um sie zu sehen
heading-heading-not-found-in-name = Überschrift „{ $heading }“ in { $name } nicht gefunden
name-not-found = „{ $name }“ nicht gefunden
not-a-markdown-note-ctrl-click = Keine Markdown-Notiz: Strg+Klick auf den Titel öffnet sie

## crates/ui-egui/src/editor/features.rs

could-not-save-the-pasted-image = Das eingefügte Bild konnte nicht gespeichert werden: { $error }
save-the-note-first-to-paste = Speichere die Notiz zuerst, um Bilder einzufügen
saved-name-but-its-note-is = { $name } gespeichert, aber die Notiz ist nicht mehr da oder schreibgeschützt: Link nicht eingefügt
saved-name-but-the-link-could = { $name } gespeichert, aber der Link konnte nicht eingefügt werden
the-attachment-folder-is-outside-the = Der Anhangsordner liegt außerhalb des Arbeitsbereichs: Der Bildlink wird in der Vorschau nicht aufgelöst

## crates/ui-egui/src/editor/find.rs

find = Suchen
match-case-2 = Groß-/Kleinschreibung beachten
next = Weiter
previous = Zurück
regular-expression = Regulärer Ausdruck
replace = Ersetzen …
replace-2 = Ersetzen
replace-all = Alle ersetzen
replace-with = Ersetzen durch
show-hide-replace = Ersetzen ein-/ausblenden

## crates/ui-egui/src/editor/fold.rs

fold-heading = Überschrift einklappen
unfold-heading = Überschrift ausklappen

## crates/ui-egui/src/editor/live.rs

add-column = Spalte hinzufügen
add-row = Zeile hinzufügen
column = Spalte
drag-to-move-click-for-more = Ziehen zum Verschieben, Klicken für weitere Aktionen
edit-source = Quelltext bearbeiten
mermaid-diagram-could-not-be-rendered = Mermaid-Diagramm konnte nicht dargestellt werden: { $error }
more = Mehr
row = Zeile

## crates/ui-egui/src/editor/mod.rs

cannot-link-name-rename-it-without = „{ $name }“ kann nicht verlinkt werden: Benenne die Datei ohne # | ^ [ ] um
the-index-is-busy-drop-the = Der Index ist beschäftigt: Lege die Datei noch einmal ab

## crates/ui-egui/src/editor/paste_image.rs

invalid-attachment-subfolder-name-using-assets = Ungültiger Name für den Anhang-Unterordner; assets wird verwendet
the-attachment-folder-must-be-an = Der Anhangsordner muss ein absoluter Pfad sein; assets wird verwendet

## crates/ui-egui/src/editor/view.rs

edit-refused-error = Bearbeitung abgelehnt: { $error }
live-preview-is-off-above-size = Die Live-Vorschau ist über { $size } KB aus (die Hervorhebungsgrenze): Die Notiz wird als Quelltext gezeigt
note-editor = Notizeditor
paste-refused-size-mb-is-above = Einfügen abgelehnt: { $size } MB liegt über der Grenze von { $limit } MB
that-undo-step-is-outside-this = Dieser Rückgängig-Schritt liegt außerhalb dieses eingebetteten Abschnitts: Öffne die Notiz, um ihn rückgängig zu machen

## crates/ui-egui/src/editor/wiki.rs

listing-files = Dateien werden aufgelistet …

## crates/ui-egui/src/git_dialogs.rs

back-to-the-list = Zurück zur Liste
branch = Branch
cancel-rename = Umbenennen abbrechen
create-branch-name = Branch { $name } erstellen
create-branch-name-from-current = Branch { $name } von { $current } erstellen
delete-branch-name = Branch { $name } löschen
delete-the-branch-name-only-a = Branch { $name } löschen? Nur ein vollständig gemergter Branch kann gelöscht werden (git branch -d); sonst lehnt git ab.
drop = Verwerfen
drop-stash-index-message-its-changes = stash@{"{"}{ $index }{"}"} ({ $message }) verwerfen? Die Änderungen gehen verloren, es sei denn, du hast dir die Commit-ID { $id } notiert.
enter-apply-keeps-it-ctrl-enter = Eingabe: anwenden (bleibt erhalten)   Strg+Eingabe: anwenden und löschen   Alt+Entf: verwerfen   Esc: schließen
enter-open-that-version-read-only = Eingabe: diese Version schreibgeschützt öffnen   Esc: schließen   Die neuesten { $n } Commits, Umbenennungen werden verfolgt
enter-switch-or-create-alt-delete = Eingabe: wechseln oder erstellen   Alt+Entf: gemergten Branch löschen   Esc: schließen
fetch-all = Alle fetchen
fetch-name = { $name } fetchen
fetching = Fetch läuft …
history-of-name = Verlauf von { $name }
if-it-asks-for-a-password = Wenn nach einem Passwort gefragt wird, führe `git fetch` in einem Terminal aus.
include-untracked-files = Unversionierte Dateien einschließen
loading-branches = Branches werden geladen …
loading-history = Verlauf wird geladen …
loading-remotes = Remotes werden geladen …
loading-stashes = Stashes werden geladen …
loading-this-version = Diese Version wird geladen …
new-remote = Neues Remote
new-remote-name = Neuer Remote-Name
no-branches-yet-commit-first-then = Noch keine Branches – sie erscheinen nach dem ersten Commit.
no-commits-touch-this-file-yet = Noch kein Commit betrifft diese Datei.
no-remotes-yet-add-one-below = Noch keine Remotes. Füge unten eines hinzu.
no-stashes-yet = Noch keine Stashes.
read-only-this-version-is-not = Schreibgeschützt: Diese Version wird nicht auf die Festplatte geschrieben.
remote-name = Remote-Name
remote-url = Remote-URL
remotes-of-repo = Remotes von { $repo }
remove = Entfernen
remove-remote-name = Remote { $name } entfernen
remove-the-remote-name-its-remote = Remote { $name } entfernen? Seine Remote-Tracking-Branches werden aus diesem Repository gelöscht; der Server bleibt unberührt.
rename-name-to = { $name } umbenennen in
rename-remote-name = Remote { $name } umbenennen
rename-to-this-name = In diesen Namen umbenennen
stash-the-current-changes = Aktuelle Änderungen stashen
stash-the-current-changes-as-message = Aktuelle Änderungen als „{ $message }“ stashen
stashes-of-repo-filter-or-type = Stashes von { $repo }: filtern oder eine Nachricht für einen neuen Stash eingeben
switch-branch-of-repo-or-type = Branch von { $repo } wechseln oder einen neuen Branch-Namen eingeben
the-current-branch-cannot-be-deleted = Der aktuelle Branch kann nicht gelöscht werden: Wechsle zuerst zu einem anderen
this-version-is-empty = Diese Version ist leer.

## crates/ui-egui/src/git_hunk.rs

add-this-change-to-the-index = Diese Änderung zum Index hinzufügen, unabhängig davon, was sonst gestagt ist
added-lines-lines =
    { $n ->
        [one] Zeile { $lines } hinzugefügt
       *[other] Zeilen { $lines } hinzugefügt
    }
change-in-the-note = Änderung in der Notiz
changed-lines-lines =
    { $n ->
        [one] Zeile { $lines } geändert
       *[other] Zeilen { $lines } geändert
    }
changes-are-being-updated-try-again = Änderungen werden aktualisiert, versuche es gleich noch einmal
close-esc = Schließen (Esc)
deleted-n-lines-after-line-line =
    { $n ->
        [one] { $n } Zeile nach Zeile { $line } gelöscht
       *[other] { $n } Zeilen nach Zeile { $line } gelöscht
    }
n-more-lines =
    { $n ->
        [one] {"."}.. { $n } weitere Zeile
       *[other] {"."}.. { $n } weitere Zeilen
    }
next-change-in-this-note = Nächste Änderung in dieser Notiz
next-n = Weiter (N)
no-changes-against-the-last-commit = Keine Änderungen gegenüber dem letzten Commit in dieser Notiz
previous-change-in-this-note = Vorherige Änderung in dieser Notiz
previous-p = Zurück (P)
put-the-last-commit-s-lines = Die Zeilen des letzten Commits wieder in die Notiz setzen (lässt sich rückgängig machen)
revert-hunk-r = Abschnitt zurücksetzen (R)
stage-hunk-s = Abschnitt stagen (S)
take-this-change-out-of-the = Diese Änderung wieder aus dem Index nehmen
the-file-is-new-there-is = Die Datei ist neu: Es gibt nichts zum Zurücksetzen
the-file-is-not-in-the = Die Datei ist noch nicht im Index: Stage zuerst die Datei
unstage-hunk-u = Abschnitt unstagen (U)

## crates/ui-egui/src/image_grip.rs

resize-image = Bildgröße ändern

## crates/ui-egui/src/kanban.rs

add-card = Karte hinzufügen
add-lane = Spalte hinzufügen
add-lane-after = Spalte danach hinzufügen
board-change-refused-error = Board-Änderung abgelehnt: { $error }
card-text = Kartentext
delete-lane = Spalte löschen
delete-this-lane-and-its-n =
    { $n ->
        [one] Diese Spalte und ihre { $n } Karte löschen?
       *[other] Diese Spalte und ihre { $n } Karten löschen?
    }
lane-menu = Spaltenmenü
move-lane-name = Spalte { $name } verschieben
rename-lane = Spalte umbenennen

## crates/ui-egui/src/larp/galaxy.rs

add-notes-to-populate-the-galaxy = Füge Notizen hinzu, um die Galaxie zu füllen
building-galaxy = Galaxie wird aufgebaut …
filter-notes = Notizen filtern …
galaxy-graph-is-turned-off = Der Galaxie-Graph ist ausgeschaltet
glow = Leuchten
in-n-in-out-n-out = { $in_n } ein · { $out_n } aus
labels = Beschriftungen
moon = Mond
notes-notes-links-links = { $notes } Notizen · { $links } Links
notes-notes-systems-systems-links-links = { $notes } Notizen · { $systems } Systeme · { $links } Links
open-settings = Einstellungen öffnen
pause = Pause
planet = Planet
play = Start
preparing-galaxy = Galaxie wird vorbereitet …
professional-mode-keeps-visual-extras-off = Der Profimodus hält visuelle Effekte aus, bis du ihn abschaltest oder den Larp-Modus erlaubst.
reset-view = Ansicht zurücksetzen
rogue-star = Einzelstern
solar-systems = Sonnensysteme
sun = Sonne
turn-off-professional-mode = Profimodus ausschalten
turn-on-larp-mode-and-galaxy = Schalte den Larp-Modus und den Galaxie-Graphen unter Einstellungen > Erweiterungen ein.

## crates/ui-egui/src/larp/typewriter.rs

exit = Verlassen
exit-typewriter-mode = Schreibmaschinenmodus verlassen
start-writing-or-exit-back-to = Einfach losschreiben oder zum Arbeitsbereich zurückkehren.
typewriter-mode-esc-to-exit = Schreibmaschinenmodus · Esc zum Verlassen

## crates/ui-egui/src/menu.rs

edit = Bearbeiten
file = Datei
help = Hilfe
no-folders = Keine Ordner
remove-folder = Ordner entfernen
switch-workspace = Arbeitsbereich wechseln
view = Ansicht
workspace = Arbeitsbereich

## crates/ui-egui/src/palette.rs

no-matches = Keine Treffer
remove-shortcuts = Tastenkürzel entfernen
reset-shortcut-to-default = Tastenkürzel auf Standard zurücksetzen
set-shortcut-alt-enter = Tastenkürzel setzen… (Alt+Eingabe)
quick-switcher = Schnellwechsler

## crates/ui-egui/src/pdf/mod.rs

no-text-in-this-pdf = Kein Text in diesem PDF
n-pages-unreadable =
    { $n ->
        [one] { $n } Seite nicht lesbar
       *[other] { $n } Seiten nicht lesbar
    }
this-pdf-has-no-text-layer = Dieses PDF hat keine Textebene (zum Beispiel ein Scan), daher gibt es nichts zu durchsuchen

actual-size-100 = Originalgröße (100 %)
cannot-open-pdf-error = PDF kann nicht geöffnet werden: { $error }
cannot-start-pdf-renderer-error = PDF-Renderer kann nicht starten: { $error }
copied-link = { $link } kopiert
copy-link-to-page = Link zur Seite kopieren
copy-link-to-selection = Link zur Auswahl kopieren
ctrl-click-to-open = Strg+Klick zum Öffnen
encrypted-pdf = Verschlüsseltes PDF
find-in-pdf = Im PDF suchen
fit-page-width-to-pane = Seitenbreite in den Bereich einpassen
fit-width = Breite einpassen
fit-height = Höhe einpassen
fit-page-height-to-pane = Seitenhöhe in den Bereich einpassen
invert = Invertieren
invert-page-colors-for-dark-mode = Seitenfarben für den Dunkelmodus invertieren
next-page = Nächste Seite
open-externally = Extern öffnen
open-in-the-default-app = In der Standard-App öffnen
page-n = Seite { $n }
page-n-of-m = Seite { $n } von { $m }
collapse-name = { $name } einklappen
expand-name = { $name } ausklappen
page-number = Seitennummer
password-protected-pdf-files-are-not = Passwortgeschützte PDF-Dateien werden nicht unterstützt.
pdf-has-no-pages = PDF hat keine Seiten
previous-page = Vorherige Seite
thumbnails = Miniaturansichten
toggle-page-thumbnails = Miniaturansichten ein-/ausblenden

## crates/ui-egui/src/preview/excalidraw.rs

cannot-show-drawing-error = Zeichnung kann nicht angezeigt werden: { $error }
cannot-start-excalidraw-renderer-error = Excalidraw-Renderer kann nicht starten: { $error }
edit-drawing-source-ctrl-e = Quelltext der Zeichnung bearbeiten (Strg+E)
edit-externally = Extern bearbeiten
empty-excalidraw-drawing = Leere Excalidraw-Zeichnung
excalidraw-rendering-failed-unexpectedly = Excalidraw-Darstellung unerwartet fehlgeschlagen
fit = Einpassen
fit-the-drawing-to-the-pane = Zeichnung in den Bereich einpassen
render-error-showing-previous-error = Darstellungsfehler (die letzte Fassung wird gezeigt): { $error }
source = Quelltext
this-drawing-has-no-visible-elements = Diese Zeichnung hat keine sichtbaren Elemente.
view-source = Quelltext ansehen

## crates/ui-egui/src/preview/markdown.rs

click-to-open-excalidraw-drawing = Klicken, um die Excalidraw-Zeichnung zu öffnen
document-not-loaded = Dokument nicht geladen
full-width = Volle Breite
fullscreen = Vollbild
image = Bild
open-in-new-window = In neuem Fenster öffnen
rendered-as-name = Dargestellt als { $name }
show-in-source = Im Quelltext zeigen
updating-preview = Vorschau wird aktualisiert …

## crates/ui-egui/src/preview/md/diagram.rs

diagram = Diagramm

## crates/ui-egui/src/preview/md/layout.rs

embed-cycle = (Einbettungsschleife)
excalidraw-drawing-could-not-be-rendered = Excalidraw-Zeichnung konnte nicht dargestellt werden: { $error }
footnote-name = Fußnote { $name }

## crates/ui-egui/src/preview/md/mermaid.rs

mermaid-is-not-built-in-cargo = Mermaid ist nicht eingebaut (Cargo-Feature `mermaid`)

## crates/ui-egui/src/preview/mod.rs

cannot-show-image-error = Bild kann nicht angezeigt werden: { $error }
cannot-start-image-decoder-error = Bilddecoder kann nicht starten: { $error }
image-decoding-failed-unexpectedly = Bilddekodierung unerwartet fehlgeschlagen

## crates/ui-egui/src/preview/popup.rs

no-preview-for-this-file-type = Keine Vorschau für diesen Dateityp
note-not-found = Notiz nicht gefunden
note-too-large-to-preview = Notiz zu groß für die Vorschau

## crates/ui-egui/src/preview/typst.rs

pdf-export-is-not-built-in = PDF-Export ist nicht eingebaut (Cargo-Feature `pdf`)
typst-support-is-not-built-in = Typst-Unterstützung ist nicht eingebaut (Cargo-Feature `typst`).

## crates/ui-egui/src/settings.rs

edit-item = { $item } bearbeiten

all-shortcuts-reset-to-their-defaults = Alle Tastenkürzel auf den Standard zurückgesetzt
back-to-the-theme-theme-s = Zurück zur eigenen Farbe des Farbschemas { $theme }
clear = Leeren
clear-the-search = Suche leeren
command = Befehl
commands-bound-to-shortcut = Befehle auf { $shortcut }
conflict-shortcut-is-used-by-commands = Konflikt: { $shortcut } wird verwendet von { $commands }
filter-commands = Befehle filtern
find-by-shortcut = Nach Kürzel suchen
first-folder = Erster Ordner
fixed-key-action = Fest: { $key } – { $action }
id-missing = { $id } (fehlt)
jump-to-heading = Zu { $heading } springen
low-contrast-ratio-1 = geringer Kontrast ({ $ratio }:1)
move-name-down = { $name } nach unten verschieben
move-name-up = { $name } nach oben verschieben
ms-ms-to-load = {" "}(lädt in { $ms } ms)
no-dictionary-found-in-these-folders = Kein Wörterbuch in diesen Ordnern gefunden.
no-matching-command = Kein passender Befehl
none-in-the-snippets-folder = keine im Snippet-Ordner
not-usable-error = {" "}(nicht nutzbar: { $error })
open-the-folder-with-your-snippet = Den Ordner mit deinen Snippet-Dateien im Dateimanager öffnen
open-the-folder-with-your-theme = Den Ordner mit deinen Farbschema-Dateien im Dateimanager öffnen
press-a-key-combination-to-list = Drücke eine Tastenkombination, um die Befehle darauf aufzulisten
press-a-shortcut-esc-cancels = Kürzel drücken (Esc bricht ab)
press-keys-esc-cancels = Tasten drücken (Esc bricht ab)
professional-mode-is-on-appearance-settings = Der Profimodus ist an: Darstellungseinstellungen gelten, wenn du ihn ausschaltest
read-the-theme-and-snippet-files = Farbschema- und Snippet-Dateien erneut lesen
record = Aufnehmen
record-a-shortcut-for-command = Ein Kürzel für { $command } aufnehmen
remove-shortcut-from-command = { $shortcut } von { $command } entfernen
reset = Zurücksetzen
reset-all-shortcuts = Alle Kürzel zurücksetzen
reset-command-to-its-default = { $command } auf den Standard zurücksetzen
searching-the-folders = Ordner werden durchsucht …
shortcut = Kürzel
theme-colour = Farbe { $theme }
themes = Farbschemas
turn-spell-check-on-to-see = Schalte die Rechtschreibprüfung ein, um die Wörterbücher zu sehen.
turn-spell-check-on-to-download = Schalte die Rechtschreibprüfung ein, um Wörterbücher herunterzuladen.
turn-spell-check-on-to-edit = Schalte die Rechtschreibprüfung ein, um die Wortliste zu bearbeiten.
with-forms-the-word-a-slash = Mit Formen: das Wort, ein Schrägstrich und die Endungen, z. B. zeilenbasiert/e,es,en,er,em
choose-a-language = Sprache wählen …
download-of-id-failed-error = Herunterladen von { $id } fehlgeschlagen: { $error }
downloading-id = { $id } wird heruntergeladen …
id-downloaded = { $id } (heruntergeladen)
removing-id = { $id } wird entfernt …
no-words-added-yet = Noch keine Wörter hinzugefügt.
open-file-2 = Datei öffnen
reading-the-word-list = Wortliste wird gelesen …
unbound = nicht belegt

## crates/ui-egui/src/sidebar/calendar.rs

april = April
august = August
december = Dezember
february = Februar
fr = Fr
has-a-note = , hat eine Notiz
january = Januar
july = Juli
june = Juni
march = März
may = Mai
mo = Mo
next-month-page-down = Nächster Monat (Bild ab)
november = November
october = Oktober
previous-month-page-up = Vorheriger Monat (Bild auf)
sa = Sa
september = September
su = So
th = Do
today = Heute
tu = Di
we = Mi

## crates/ui-egui/src/sidebar/files.rs

add-folder = Ordner hinzufügen
add-folder-to-workspace-2 = Ordner zum Arbeitsbereich hinzufügen
ascending = Aufsteigend
can-t-read-folder-error = Ordner kann nicht gelesen werden: { $error }
collapse-all = Alle einklappen
collapse-all-folders-in-the-file = Alle Ordner im Dateibaum einklappen
copy-as-file = Als Datei kopieren
could-not-drag-name-out-error = { $name } konnte nicht herausgezogen werden: { $error }
date-created = Erstellungsdatum
date-modified = Änderungsdatum
descending = Absteigend
dragging-out-of-the-window-is = Herausziehen aus dem Fenster wird hier nicht unterstützt: im Menü des Eintrags „Als Datei kopieren“ wählen und im Dateimanager einfügen
empty = (leer)
no-folders-in-this-workspace-yet = Noch keine Ordner in diesem Arbeitsbereich.
order = Reihenfolge
remove-folder-from-workspace = Ordner aus dem Arbeitsbereich entfernen
reveal-active-note = Aktive Notiz zeigen
show-only-this-folder = Nur diesen Ordner zeigen
hide-folder = Ordner ausblenden
exclude-folder = Ordner ausschließen
not-shown-in-the-tree-or-2 = Nicht im Dateibaum und beim Schnellöffnen gezeigt; Links dorthin funktionieren weiter
left-out-of-the-tree-the = Aus Dateibaum, Index, Links und Suche ausgelassen
cannot-exclude-pattern-add-a-pattern = { $pattern } lässt sich nicht ausschließen: Muster unter Einstellungen > Ausschlussmuster eintragen
cannot-hide-pattern-add-a-pattern-2 = { $pattern } lässt sich nicht ausblenden: Muster unter Einstellungen > Ausgeblendete Ordner eintragen
excluded-pattern-settings-exclude-patterns = Ausgeschlossen: { $pattern } (Einstellungen > Ausschlussmuster)
hidden-pattern-settings-hidden-folders = Ausgeblendet: { $pattern } (Einstellungen > Ausgeblendete Ordner)
hide-button = Schaltfläche ausblenden
hide-sidebar = Seitenleiste ausblenden
show-sidebar = Seitenleiste einblenden
show-the-whole-tree-esc = Ganzen Baum zeigen (Esc)
sort = Sortieren
sort-by = Sortieren nach
sort-order = Sortierung: { $order }

## crates/ui-egui/src/sidebar/git.rs

a-copy-is-kept-first-in = Vorher wird eine Kopie in { $folder } abgelegt; danach lässt sich der Schritt rückgängig machen.
add-a-folder-to-the-workspace-2 = Füge dem Arbeitsbereich einen Ordner hinzu, um Tagesnotizen zu nutzen.
ahead-of-behind-its-upstream = Voraus / hinter dem Upstream
ahead-of-behind-upstream = Voraus / hinter { $upstream }
amend-last-commit = Letzten Commit ergänzen
another-git-operation-is-running = Eine andere Git-Operation läuft
changes = Änderungen
commit-message = Commit-Nachricht
commit-message-ctrl-enter-to-commit = Commit-Nachricht (Strg+Eingabe zum Committen)
commit-n = Committen ({ $n })
commit-the-staged-files-ctrl-enter = Die gestagten Dateien committen (Strg+Eingabe im Nachrichtenfeld)
delete-the-untracked-file-name = Die unversionierte Datei { $name } löschen?
delete-this-untracked-file-a-copy = Diese unversionierte Datei löschen (eine Kopie bleibt)
discard-changes = Änderungen verwerfen
discard-name = { $name } verwerfen
discard-the-changes-a-copy-is = Die Änderungen verwerfen (eine Kopie bleibt)
discard-the-changes-in-name-the = Die Änderungen in { $name } verwerfen? Die Datei kehrt zu ihrer zuletzt gestagten oder committeten Version zurück.
enter-a-message = Gib eine Nachricht ein
git-fetch-all-update-the-remote = git fetch --all: die Remote-Branches aktualisieren, keine Datei ändern
git-init-in-this-folder = git init in diesem Ordner
git-is-off-settings-modules = Git ist ausgeschaltet (Einstellungen > Erweiterungen).
git-push-needs-an-upstream-branch = git push; braucht einen Upstream-Branch
initialize-repository = Repository anlegen
initialize-repository-in-name = Repository in { $name } anlegen
initializing = Wird angelegt …
list-add-rename-or-remove-remotes = Remotes auflisten, hinzufügen, umbenennen oder entfernen
loading-the-last-commit-s-message = Nachricht des letzten Commits wird geladen …
more-git-actions = Weitere Git-Aktionen
not-staged = nicht gestagt
nothing-is-staged = Nichts ist gestagt
nothing-left-to-stage = Nichts mehr zu stagen
pull-from-upstream = Pull von { $upstream }
push-to-upstream = Push nach { $upstream }
replace-the-last-commit-its-message = Den letzten Commit ersetzen: Seine Nachricht wird ins Feld geladen, gestagte Dateien kommen dazu (git commit --amend)
repository-name = Repository { $name }
run-git-command-in-a-terminal = Führe `git { $command }` in einem Terminal aus.
save-apply-pop-or-drop-stashes = Stashes speichern, anwenden, poppen oder verwerfen (git stash)
scanning-for-repositories = Suche nach Repositorys …
stage-every-change = Jede Änderung stagen
stage-name = { $name } stagen
staged = gestagt
staged-changes = Gestagte Änderungen
stash-2 = Stash …
switch-create-or-delete-a-branch = Branch wechseln, erstellen oder löschen
the-folders-of-this-workspace-are = Die Ordner dieses Arbeitsbereichs sind keine Git-Repositorys.
the-git-program-was-not-found = Das Programm git wurde nicht gefunden. Installiere git, um diesen Bereich zu nutzen.
the-last-commit-is-already-on = Der letzte Commit ist schon auf { $upstream }: Ergänzen erfordert einen Force-Push.
the-last-commit-is-already-on-2 = Der letzte Commit ist schon auf dem Upstream: Ergänzen erfordert einen Force-Push.
the-note-has-unsaved-edits-in = Die Notiz hat ungespeicherte Änderungen im Editor; er meldet dann, dass sich die Datei auf der Festplatte geändert hat.
unstage-name = { $name } unstagen
working-tree-clean-nothing-to-commit = Arbeitsverzeichnis sauber. Nichts zu committen.

## crates/ui-egui/src/sidebar/links.rs

no-note-with-this-name-in = Keine Notiz mit diesem Namen im Arbeitsbereich

## crates/ui-egui/src/sidebar/mod.rs

changes-commit-push-and-pull = Änderungen, Commit, Push und Pull
file-tree = Dateibaum
find-a-typst-symbol = Ein Typst-Symbol finden
headings-of-the-open-note = Überschriften der offenen Notiz
links-and-backlinks-of-the-open = Links und Rückverweise der offenen Notiz
month-grid-and-daily-notes = Monatsraster und Tagesnotizen
more-views = Weitere Ansichten
outline = Gliederung
panels-of-your-plugins = Bereiche deiner Plugins
search = Suche
search-the-workspace = Den Arbeitsbereich durchsuchen
symbols = Symbole

## crates/ui-egui/src/sidebar/outline.rs

document-not-loaded-2 = Dokument nicht geladen.
no-document-open = Kein Dokument offen.
no-headings = Keine Überschriften.

## crates/ui-egui/src/sidebar/search.rs

clear-search = Suche leeren
whole-word = Ganzes Wort

## crates/ui-egui/src/sidebar/symbols.rs

typst-support-is-not-built-in-2 = Typst-Unterstützung ist nicht eingebaut (Cargo-Feature `typst`), daher ist der Symbolbereich nicht verfügbar.

## crates/ui-egui/src/skeleton.rs

loading-image = Bild wird geladen

## crates/ui-egui/src/statusbar.rs

add-folder-2 = Ordner hinzufügen …
changed-on-disk = Auf der Festplatte geändert
click-to-switch-branch = Klicken, um den Branch zu wechseln
close-the-tab = Den Tab schließen
customisation-is-hidden-click-to-turn = Anpassungen sind ausgeblendet. Klicken zum Ausschalten
deleted-on-disk = Auf der Festplatte gelöscht
detached-head = {" "}(losgelöster HEAD)
dismiss-error = Fehler ausblenden
editing-with-you-names = Gemeinsam mit dir: { $names }
git-branch-branch-note-repo-repo = Git-Branch: { $branch }{ $note }{"\u000A"}Repository: { $repo }{"\u000A"}Status: { $status }
git-unavailable = Git nicht verfügbar
keep = Behalten
keep-mine = Meine behalten
keep-my-version-and-ignore-the = Meine Version behalten und die Änderung auf der Festplatte ignorieren
n-people =
    { $n ->
        [one] { $n } Person
       *[other] { $n } Personen
    }
n-uncommitted-changes =
    { $n ->
        [one] { $n } nicht committete Änderung
       *[other] { $n } nicht committete Änderungen
    }
no-commits-yet = {" "}(noch keine Commits)
reload-the-file-from-disk-and = Die Datei von der Festplatte neu laden und meine Änderungen verwerfen
save-again = Erneut speichern
save-failed-retry = Speichern fehlgeschlagen – erneut versuchen
scan-the-workspace-and-register-the = Den Arbeitsbereich durchsuchen und die Ordner neu registrieren
switch-git-branch = Git-Branch wechseln
system-git-executable-was-not-found = Das Git-Programm des Systems wurde nicht gefunden; installiere git, um Branch und Dateistatus zu sehen
this-file-changed-on-disk = Diese Datei wurde auf der Festplatte geändert
this-file-was-deleted-on-disk = Diese Datei wurde auf der Festplatte gelöscht
try-saving-again = Erneut speichern
upstream-upstream-sync = Upstream: { $upstream } ({ $sync })
working-tree-clean = Arbeitsverzeichnis sauber
workspace-name-switch-or-manage-workspaces = Arbeitsbereich „{ $name }“: Arbeitsbereiche wechseln oder verwalten
write-the-file-again-from-my = Die Datei erneut aus meiner Version schreiben

## crates/ui-egui/src/tab_ui.rs

back = Zurück
browser = Browser
browser-tab = Browser-Tab
browser-tab-click-to-show-it = Browser-Tab: Klicken zum Anzeigen
browser-tabs-are-not-in-this = Browser-Tabs sind in diesem Build nicht enthalten
plugins-are-not-in-this-build = Plugins sind in diesem Build nicht enthalten
can-t-open-name = { $name } kann nicht geöffnet werden
can-t-open-this-file-click = Diese Datei kann nicht geöffnet werden: Klicken für Details
click-to-edit = Klicken zum Bearbeiten
click-to-open = Klicken zum Öffnen
click-to-view = Klicken zum Ansehen
close-all = Alle schließen
close-others = Andere schließen
editor-and-preview-side-by-side = Editor und Vorschau nebeneinander
editor-only = Nur Editor
editor-with-the-markdown-rendered-outside = Editor mit dargestelltem Markdown (außer in der Zeile der Schreibmarke)
empty-note-start-typing = Leere Notiz (einfach lostippen)
galaxy = Galaxie
galaxy-graph-2 = Galaxie-Graph
galaxy-graph-click-to-show-it = Galaxie-Graph: Klicken zum Anzeigen
forward = Vorwärts
left-half = Linke Hälfte
live = Live
mode = Modus
new-note-2 = Neue Notiz …
new-tab-click-to-use-it = Neuer Tab: Klicken zum Verwenden
open-in-system-browser = Im Systembrowser öffnen
open-note = Notiz öffnen
open-tabs = Offene Tabs
preview-only = Nur Vorschau
recent-notes = Zuletzt geöffnete Notizen
right-half = Rechte Hälfte
split = Geteilt
split-divider = Trennlinie
start-typing-to-begin-an-untitled = Tippe los, um eine unbenannte Notiz zu beginnen.
sync = Sync
sync-scrolling = Synchrones Scrollen
this-workspace-has-no-folders-yet = Dieser Arbeitsbereich hat noch keine Ordner
view-mode = Ansichtsmodus

## crates/ui-egui/src/theme.rs

cannot-use-font-file-path-error = Schriftdatei { $path } nicht nutzbar: { $error }
lilex-is-not-built-into-this = Lilex ist in diesem Build nicht enthalten (Feature font-lilex); stattdessen wird Hack verwendet
not-a-file-or-larger-than = keine Datei oder größer als 64 MB
not-a-ttf-or-otf-font = keine TTF- oder OTF-Schrift

## crates/ui-egui/src/titlebar.rs

maximize = Maximieren
minimize = Minimieren
restore = Wiederherstellen

## crates/ui-egui/src/to_math.rs

convert-drawing-to-math = Zeichnung in Mathematik umwandeln
all = Alles
alternatives = Alternativen:
cannot-insert-into-the-drawing-error = Einfügen in die Zeichnung nicht möglich: { $error }
cannot-open-path-to-insert-the = { $path } kann zum Einfügen der Formel nicht geöffnet werden
click-a-symbol-to-correct-it = Klicke ein Symbol an, um es zu korrigieren:
click-elements = Elemente anklicken
click-strokes-to-select-them = Striche anklicken, um sie auszuwählen
convert = Umwandeln
convert-all-to-math = Alles in Mathematik umwandeln
convert-handwritten-math-to-typst-or = Handschriftliche Mathematik in Typst oder LaTeX umwandeln
convert-to-math = In Mathematik umwandeln
convert-to-math-2 = In Mathematik umwandeln:
convert-to-math-click-elements = In Mathematik umwandeln: Elemente anklicken
convert-to-math-lasso = In Mathematik umwandeln: Lasso
convert-to-math-rectangle = In Mathematik umwandeln: Rechteck
copied-the-formula = Formel kopiert
copy-only-the-math-without-enter = Nur die Mathematik kopieren, ohne $ (Enter)
copy-strokes-as-a-test-fixture = Striche als Testdaten kopieren
drag-a-rectangle-around-the-formula = Ziehe ein Rechteck um die Formel
draw-a-loop-around-the-formula = Zeichne eine Schleife um die Formel
end-of-the-note = (Ende der Notiz)
insert = Einfügen
insert-into-drawing = In die Zeichnung einfügen
insert-into-note = In Notiz einfügen …
inserted-the-formula-into-the-drawing = Formel in die Zeichnung eingefügt
inserted-the-formula-into-the-note = Formel in die Notiz eingefügt
lasso = Lasso
no-math-preview-in-this-build = Keine Formelvorschau in diesem Build
note = Notiz:
nothing-recognised = Nichts erkannt
preview-error = Vorschau: { $error }
reading-the-drawing = Zeichnung wird gelesen …
recognising = Wird erkannt …
recognition-data = Erkennungsdaten
recognition-failed-error = Erkennung fehlgeschlagen: { $error }
rectangle = Rechteck
select-again = Erneut auswählen
select-handwritten-strokes-or-text-in = Wähle handschriftliche Striche oder Text in der Zeichnung aus und wandle dann erneut um.
the-drawing-changed-meanwhile-insert-again = Die Zeichnung hat sich inzwischen geändert; bitte erneut einfügen
the-recognizer-stopped = die Erkennung wurde beendet
to-math = Mathematik
type-a-note-name = Notizname eingeben
under-heading = Unter Überschrift:
recognise-again = Erneut erkennen
heading-not-found-inserted-the-formula = Überschrift nicht gefunden; Formel am Ende der Notiz eingefügt
the-drawing-is-closed-open-it = Die Zeichnung ist geschlossen; öffne sie erneut, um die Formel einzufügen
the-drawing-reader-stopped = das Lesen der Zeichnung wurde beendet

## crates/ui-egui/src/typst_ui/preview.rs

cannot-open-the-save-dialog = Der Speichern-Dialog kann nicht geöffnet werden
compile-failed-n-errors =
    { $n ->
        [one] Kompilieren fehlgeschlagen: { $n } Fehler
       *[other] Kompilieren fehlgeschlagen: { $n } Fehler
    }
compiling = wird kompiliert …
copy-message = Meldung kopieren
fit-the-width-of-the-pane = An die Breite des Bereichs anpassen
n-errors =
    { $n ->
        [one] { $n } Fehler
       *[other] { $n } Fehler
    }
n-pages =
    { $n ->
        [one] { $n } Seite
       *[other] { $n } Seiten
    }
n-warnings =
    { $n ->
        [one] { $n } Warnung
       *[other] { $n } Warnungen
    }
no-source-location-at-that-position = Keine Quelltextstelle an dieser Position
showing-last-good-pages = {" "}(letzte fehlerfreie Seiten werden gezeigt)

## crates/ui-egui/src/typst_ui/symbols.rs

candidates-appear-when-the-recognizer-is = Kandidaten erscheinen, sobald die Erkennung bereit ist.
char = Zeichen
clear-the-drawing = Zeichnung leeren
draw-a-symbol-here = Zeichne hier ein Symbol
no-match-try-drawing-larger-or = Kein Treffer. Zeichne größer oder mit mehr Strichen.
no-symbols-match = Keine passenden Symbole.
open-a-note-to-insert-a = Öffne eine Notiz, um ein Symbol einzufügen
preparing = Wird vorbereitet …
redo-stroke = Strich wiederherstellen
redo-the-stroke-taken-back-ctrl = Den zurückgenommenen Strich wiederherstellen (Strg+Umschalt+Z)
search-symbols-by-name = Symbole nach Namen suchen
thinking = Wird erkannt …
undo-stroke = Strich rückgängig
undo-the-last-stroke-ctrl-z = Den letzten Strich rückgängig machen (Strg+Z)

## crates/ui-egui/src/webtab.rs

browser-helper-missing = Browser-Hilfsprogramm fehlt
copy-link-address = Linkadresse kopieren
loaded = Geladen
open-link-in-new-browser-tab = Link in neuem Browser-Tab öffnen
open-link-in-system-browser = Link im Systembrowser öffnen
open-page-in-system-browser = Seite im Systembrowser öffnen
reopen-window = Fenster erneut öffnen
show-the-browser-window = Das Browserfenster zeigen
show-window = Fenster zeigen
starting-browser = Browser wird gestartet …
the-browser-is-iron-sheets-itself = Der Browser ist iron-sheets selbst, gestartet mit --webview-helper (IRON_SHEETS_WEBVIEW nennt ein anderes Hilfsprogramm). Er braucht WebKitGTK 4.1 unter Linux und die WebView2-Laufzeit unter Windows.
the-page-is-shown-in-a = Die Seite wird in einem eigenen Browserfenster gezeigt.
type-a-web-address-and-press = Gib eine Webadresse ein und drücke die Eingabetaste. Die Seite öffnet sich in einem eigenen Fenster.
web-address = Webadresse
web-page = Webseite

## crates/ui-egui/src/webtab_win.rs

browser-error = Browser: { $error }
it-needs-the-webview2-runtime-part = Er braucht die WebView2-Laufzeit (Teil von Windows 11 und Edge).
the-browser-could-not-start = Der Browser konnte nicht starten
this-page-shows-in-the-main = Diese Seite wird im Hauptfenster gezeigt
type-a-web-address-and-press-2 = Gib eine Webadresse ein und drücke die Eingabetaste.

## crates/ui-egui/src/settings.rs (display of core values)

default = Standard

## crates/ui-egui/src/sidebar/files.rs (tree sort)

created-asc = Erstellt, aufsteigend
created-desc = Erstellt, absteigend
modified-asc = Geändert, aufsteigend
modified-desc = Geändert, absteigend
name-asc = Name, aufsteigend
name-desc = Name, absteigend

## crates/ui-egui (ids renumbered by the merge)

dark-2 = Dunkel
light-2 = Hell
none-2 = keine
settings-2 = Einstellungen
calendar-is-off-settings-modules-2 = Der Kalender ist ausgeschaltet (Einstellungen > Erweiterungen).
rename-2 = Umbenennen …
add-a-folder-to-the-workspace-3 = Füge dem Arbeitsbereich einen Ordner hinzu, um Git zu nutzen.
branches-2 = Branches …
remotes-2 = Remotes …
recent-2 = Zuletzt geöffnet
indexing-n-notes-2 =
    { $n ->
        [one] Indizierung … { $n } Notiz
       *[other] Indizierung … { $n } Notizen
    }
export = Exportieren …
built-in = Eingebaut
built-in-the-fast-native-preview = Eingebaut: die schnelle native Vorschau. Typst (PDF): die Notiz wird nach Typst umgewandelt und als Seiten gezeigt, wie ihr PDF-Export, mit Suche, Zoom und Klick zur Quelle
markdown-preview-engine = Markdown-Vorschau
scrollable-space-above-the-first-line = Scrollbarer Platz über der ersten Zeile im Editor und in der Vorschau als Anteil der Ansichtshöhe (0 = aus)
today-path = Heute: { $path }
today-path-the-name-does-not = Heute: { $path } (der Name legt keinen einzelnen Tag fest, daher gilt das Standardformat)
top-space-fraction-of-viewport = Platz oben (Anteil der Ansichtshöhe)
typst-pdf = Typst (PDF)
pasting-into-note-saves-path = Einfügen in { $note } speichert { $path }
all-or-e-g-2-5 = alle, oder z. B. 2-5
export-2 = Exportieren
export-failed-error = Export fehlgeschlagen: { $error }
export-works-on-typst-and-markdown = Exportieren ist nur für Typst- und Markdown-Notizen möglich
exported-path = Exportiert: { $path }
markdown-from-the-html-export-equations = Markdown aus dem HTML-Export; Formeln als SVG-Dateien daneben
none-3 = Keiner
one-file-with-all-pages = Eine Datei mit allen Seiten
one-image-per-page-name-1 = Ein Bild pro Seite (name-1.png, name-2.png, ...)
page-range = Seitenbereich
pages = Seiten
pages-a-number-or-a-range = Seiten: eine Zahl oder ein Bereich wie 2-5
plain-text = Reiner Text
png-images = PNG-Bilder
resolution-ppi = Auflösung (ppi)
standard = Standard
the-compiled-document-as-pdf = Das kompilierte Dokument als PDF
the-document-s-text-in-reading = Der Text des Dokuments in Lesereihenfolge
typst-error-error = Typst-Fehler: { $error }
typst-s-html-export-compiled-again = Typsts HTML-Export (wird dafür erneut kompiliert)
vector-pages-one-file-per-page = Vektorseiten, eine Datei pro Seite, sofern nicht zusammengefasst
an-export-of-this-note-is = Ein Export dieser Notiz läuft noch
export-cancelled-the-note-was-closed = Export abgebrochen: die Notiz wurde geschlossen
export-stopped-the-note-has-compile = Export angehalten: die Notiz hat Kompilierfehler (siehe Vorschau)
the-index-is-busy-export-again = Der Index ist noch beschäftigt: bitte gleich noch einmal exportieren
also-in-place = Auch in { $place }
back-alt-left = Zurück (Alt+Links)
forward-alt-right = Vorwärts (Alt+Rechts)
typst-in-markdown-notes = Typst in Markdown-Notizen

## crates/app-core/src/command/mod.rs, settings_model.rs (view mode, new tab)

no-note-to-open-yet = Noch keine Notiz zum Öffnen
open-random-note = Zufällige Notiz öffnen
a-row-in-an-empty-tab = Eine Zeile im leeren Tab und ein Eintrag in der Befehlspalette
ctrl-e-skips-hidden-view-buttons = Strg+E überspringt ausgeblendete Ansichtsschaltflächen
cycle-view-mode-leaves-out-the = „Ansichtsmodus wechseln“ lässt die Modi aus, deren Schaltfläche ausgeblendet ist; aus: alle Modi werden durchlaufen
show-open-random-note = „Zufällige Notiz öffnen“ anzeigen
untitled-notes-when-the-default-view = Unbenannte Notizen, wenn die Standardansicht Vorschau ist
view-for-a-new-untitled-note-2 = Ansicht für eine neue unbenannte Notiz, solange der Standard-Ansichtsmodus Vorschau ist, damit du hineintippen kannst; Live ohne die Live-Vorschau-Erweiterung ist Quelltext
index-busy-try-again = Der Index ist noch beschäftigt: bitte erneut versuchen

## crates/app-core/src/update.rs, crates/ui-egui/src/update.rs (updater)

check-for-updates = Nach Updates suchen
automatic-updates = Automatische Updates
check-and-notify = Suchen und benachrichtigen
download-and-install-automatically = Automatisch herunterladen und installieren
looks-for-a-new-release-on = Sucht höchstens einmal am Tag nach einer neuen Version auf GitHub, nachdem das Fenster erschienen ist; „Nach Updates suchen“ in der Befehlspalette sucht sofort
updates = Updates
file-lists-no-checksum-for-asset = { $file } enthält keine Prüfsumme für { $asset }
iron-sheets-version-is-up-to = iron sheets { $version } ist aktuell
the-download-does-not-match-its = der Download passt nicht zu seiner Prüfsumme (erwartet { $want }, erhalten { $got })
the-download-is-larger-than-256 = der Download ist größer als 256 MB
the-release-has-no-version-tag = das Release hat kein Versions-Tag
update-check-failed-error = Suche nach Updates fehlgeschlagen: { $error }
checking-for-updates = Suche nach Updates …
download-install = Herunterladen & installieren
downloading-update-version-percent = Update { $version } wird heruntergeladen: { $percent } %
later = Später
open-release-page = Versionsseite öffnen
release-notes = Versionshinweise
restart-now = Jetzt neu starten
update-available-version = Update verfügbar: { $version }
update-failed-error = Update fehlgeschlagen: { $error }
update-version-is-installed = Update { $version } ist installiert

## collab: Ordner teilen, Fenster, Caret-Farben

cannot-create-a-folder-in-path = Ordner in { $path } kann nicht angelegt werden: { $error }
no-text-files-in-folder = keine Textdateien in { $folder }
the-active-note-is-not-shared = Die aktive Notiz ist nicht geteilt
the-ticket-is-from-an-older = das Ticket stammt aus einer älteren Version von iron sheets
share-folder = Ordner teilen …
share-this-note-s-folder = Ordner dieser Notiz teilen
stop-sharing-or-leave-this-note = Teilen beenden oder diese Notiz verlassen
animate-other-people-s-carets = Cursor anderer Personen animieren
everyone-in-a-shared-note-sees = Alle in einer geteilten Notiz sehen deinen Cursor und dein Namensfähnchen in dieser Farbe; leer = eine für dich gewählte Farbe
off-collaborators-carets-do-not-glide = Aus: die Cursor der anderen gleiten und blinken nicht; dein eigener Cursor behält seine Animation
your-caret-colour = Deine Cursorfarbe
active-shares = Aktive Freigaben
and-n-more-2 =
    { $n ->
        [one] und { $n } weitere
       *[other] und { $n } weitere
    }
cannot-open-the-folder-dialog-error = Der Ordnerdialog lässt sich nicht öffnen: { $error }
choose-the-folder-in-the-system = Wähle den Ordner im Dateidialog des Systems
closes-the-copies-and-deletes-the = Schließt die Kopien und löscht den Ordner aus dem geteilten Ordner
file-line-line = { $file }, Zeile { $line }
go-to = Hingehen
hosting-you-share-this-folder = Host: du teilst diesen Ordner
join-a-share = Einer Freigabe beitreten
joined-a-copy-of-someone-else-2 = Beigetreten: eine Kopie des Ordners einer anderen Person
live-collaboration = Live-Zusammenarbeit
n-here =
    { $n ->
        [one] { $n } hier
       *[other] { $n } hier
    }
n-skipped =
    { $n ->
        [one] { $n } übersprungen
       *[other] { $n } übersprungen
    }
no-shared-note-open = keine geteilte Notiz offen
notes-in-this-share = Notizen in dieser Freigabe
nothing-is-shared-share-a-note = Nichts ist geteilt. Teile oben eine Notiz oder einen Ordner oder füge unten ein Ticket ein, um beizutreten.
nothing-is-shared-yet-share-a = Noch nichts geteilt: teile zuerst eine Notiz oder einen Ordner
share = Teilen
share-folder-2 = Ordner teilen
share-this-note = Diese Notiz teilen
show-name-s-caret = Den Cursor von { $name } zeigen
ticket-copied-send-it-to-the = Ticket kopiert: schicke es den Personen, mit denen du bearbeiten willst
you = Du
automatic-2 = automatisch
use-a-colour-picked-for-you = Eine für dich gewählte Farbe verwenden
name-n-files-not-taken-in = { $name }: { $n } Dateien nicht übernommen, die erste: { $first }
name-some-files-are-not-shared-2 = { $name }: einige Dateien werden nicht geteilt (binär, zu groß, schon geteilt, unsicherer Name oder über der Grenze von { $max })
only-text-notes-can-be-shared = nur Textnotizen lassen sich teilen
stopped-at-the-limit-of-max = bei der Grenze von { $max } angehalten
cannot-open-the-iron-sheets-link = Der iron-sheets-Link lässt sich nicht öffnen: { $error }
could-not-register-iron-sheets-links = iron-sheets-Links konnten nicht registriert werden: { $error }
iron-sheets-links-now-open-in = iron-sheets-Links öffnen sich jetzt in diesem Programm
it-does-not-start-with-iron = er beginnt nicht mit iron-sheets://open?
it-is-not-correctly-encoded = er ist nicht richtig kodiert
it-names-no-file-path = er nennt keine Datei (path=)
it-names-no-workspace-folder-root = er nennt keinen Arbeitsbereichsordner (root=)
its-line-is-not-a-number = seine Zeile ist keine Zahl ab 1
its-path-leaves-the-workspace-folder = sein Pfad verlässt den Arbeitsbereichsordner
no-home-folder = kein Home-Ordner
not-supported-on-this-system = auf diesem System nicht unterstützt
path-is-not-in-a-workspace = { $path } liegt in keinem Arbeitsbereichsordner
show-folder = Ordner zeigen
the-link-needs-a-workspace-folder = Der Link braucht einen Arbeitsbereichsordner namens { $root }: füge ihn hinzu und öffne den Link dann erneut
the-linked-file-does-not-exist = Die verlinkte Datei gibt es hier nicht: { $path }
the-worker-stopped = der Hintergrundprozess wurde beendet
copy-iron-sheets-link = iron-sheets-Link kopieren
custom = Eigene
custom-search-address = {"    "}Eigene Suchadresse
iron-sheets-links = iron-sheets-Links
lets-the-system-open-links-like = Lässt das System Links wie iron-sheets://open?root=Notes&path=a.md in diesem Programm öffnen. Windows: schreibt HKCU\Software\Classes\iron-sheets; Linux: schreibt ~/.local/share/applications/iron-sheets-links.desktop und ruft xdg-mime auf. Erst der Knopf schreibt etwas
register-iron-sheets-links = iron-sheets-Links registrieren
search-engine = Suchmaschine
used-when-the-search-engine-is = Gilt, wenn die Suchmaschine „Eigene“ ist; %s steht für die Suchwörter, z. B. https://example.org/search?q=%s
words-typed-in-a-browser-tab = Wörter in der Adresszeile eines Browser-Tabs, die keine Webadresse sind, werden hier gesucht
set-a-search-address-with-s = Lege unter Einstellungen, Allgemein eine Suchadresse mit %s für die Suchwörter fest
your-git-version-is-old-update = Dein git { $version } ist alt; aktualisiere es selbst, falls Probleme auftreten.
the-link-names-a-heading-and = Der Link nennt eine Überschrift und eine Zeile: er öffnet bei der Überschrift
the-program-s-path-cannot-be = der Pfad des Programms lässt sich nicht in einen Desktop-Eintrag schreiben

## crates/app-core/src/command/mod.rs, view.rs (Help menu)

regex-help = Hilfe zu regulären Ausdrücken
readme = README

## crates/app-core/src/settings_model.rs (deleted notes)

keep-the-tab-of-a-deleted = Tab einer gelöschten Notiz behalten
a-note-deleted-while-open-leaves = Wird eine geöffnete Notiz gelöscht, bleibt ihr Tab mit der Neuer-Tab-Seite offen, statt sich zu schließen

## crates/ui-egui/src/regex_help.rs

a-literal = ein wörtliches $
a-or-b = a oder b
a-special-character-as-plain-text = ein Sonderzeichen als normaler Text
any-character-except-a-line-break = ein beliebiges Zeichen außer einem Zeilenumbruch
as-few-as-possible = so wenige wie möglich
backreference-rejected-as-an-error = Rückverweis: wird als Fehler abgelehnt
capture-group-1-2 = Gruppe 1, 2, ... (wird gemerkt)
digit-word-character-whitespace = Ziffer, Wortzeichen, Leerraum
exactly-3-2-to-5-at = genau 3, 2 bis 5, mindestens 2
group-1-followed-by-x-1x = Gruppe 1 gefolgt von x; $1x hieße eine Gruppe namens 1x
group-without-capture = Gruppe, die nicht gemerkt wird
ignore-case-from-here-on = ab hier Groß-/Kleinschreibung ignorieren
in-the-replacement-find-and-replace = Im Ersetzungstext (Suchen und Ersetzen)
instead-write-the-text-or-the = stattdessen: den Text oder die Gruppe noch einmal schreiben
line-break-a-match-may-span = Zeilenumbruch (ein Treffer darf über Zeilen gehen)
lookahead-match-x-as-well-keep = Lookahead: x mit suchen und im Ersetzungstext mit $1 behalten
lookbehind-match-x-as-well-keep = Lookbehind: x mit suchen und im Ersetzungstext mit $1 behalten
m-0-or-more-1-or-more = 0 oder mehr, 1 oder mehr, 0 oder 1
named-capture-group = benannte Gruppe
not-a-digit-word-character-whitespace = keine Ziffer, kein Wortzeichen, kein Leerraum
not-supported = Nicht unterstützt
one-of-none-of-range = eines davon, keines davon, Bereich
start-and-end-of-a-line = Anfang und Ende einer Zeile
syntax = Syntax
text-of-group-1-or-of = Text von Gruppe 1 oder einer benannten Gruppe
word-boundary = Wortgrenze
workspace-search-and-find-in-the = Die Suche im Arbeitsbereich und das Suchen in der Notiz verwenden diese Syntax, wenn Regulärer Ausdruck (.*) an ist.

## crates/ui-egui/src/sidebar/files.rs (row dates)

created-date = Erstellt: { $date }
modified-date = Geändert: { $date }

## crates/ui-egui/src/statusbar.rs (toasts)

close-notification = Benachrichtigung schließen

## crates/app-core/src/update.rs (no release)

no-release-is-published-yet = es ist noch keine Version veröffentlicht

## collaboration: password, end of a share, follow, presence (collab2a)

following-name-scroll-or-press-esc = { $name } wird gefolgt: scrollen oder Esc drücken, um aufzuhören
name-left-stopped-following = { $name } ist gegangen: Folgen beendet
name-no-longer-shared-reason = { $name }: nicht mehr geteilt: { $reason }
name-the-host-stopped-sharing = { $name }: der Host hat das Teilen beendet
name-the-host-stopped-sharing-file = { $name }: der Host teilt { $file } nicht mehr
name-your-copy-stays-in-path = { $name }: deine Kopie bleibt in { $path }
stopped-following-name = { $name } wird nicht mehr gefolgt
the-host-runs-an-older-version = der Host nutzt eine ältere Version von iron sheets: beide Seiten brauchen dieselbe Version
this-share-needs-a-newer-version = diese Freigabe braucht eine neuere Version von iron sheets: zum Beitreten aktualisieren
this-share-needs-a-password-enter = Diese Freigabe braucht ein Passwort: eingeben und auf Beitreten drücken
too-many-wrong-passwords-wait-a = zu viele falsche Passwörter: eine Minute warten und erneut versuchen
wrong-password = falsches Passwort
live-collaboration-panel = Bereich „Live-Zusammenarbeit“
collaborators-carets-in-a-shared-note = Die Textcursor der anderen in einer geteilten Notiz erscheinen auch in der Markdown-Vorschau, in ihren Farben
delete-the-copy = Kopie löschen
keep-the-copy = Kopie behalten
show-other-people-s-carets-in = Textcursor der anderen in der Vorschau zeigen
what-happens-to-your-copy-of = Was mit deiner Kopie einer Notiz oder eines Ordners geschieht, wenn jemand das Teilen mit dir beendet
when-a-host-stops-sharing = Wenn ein Host das Teilen beendet
always-do-this = Immer so machen
an-iron-sheets-join-link-with = Ein iron-sheets://join-Link mit dem Ticket: wer ihn öffnet, bekommt das Beitrittsfeld ausgefüllt
changeable-in-settings-when-a-host = Änderbar in den Einstellungen: Wenn ein Host das Teilen beendet
copy-link = Link kopieren
delete-copy = Kopie löschen
delete-your-copy-of-the-folder = Deine Kopie des Ordners löschen oder als deine eigene behalten?
delete-your-copy-of-the-note = Deine Kopie der Notiz löschen oder als deine eigene behalten?
follow = Folgen
join-a-shared-note-or-folder-2 = Einer geteilten Notiz oder einem Ordner beitreten: Ticket oder iron-sheets://join-Link einfügen
keep-copy = Kopie behalten
link-copied-whoever-opens-it-gets = Link kopiert: wer ihn öffnet, bekommt das Beitrittsfeld ausgefüllt
open-the-note-name-is-on = Die Notiz öffnen, in der { $name } ist, und mit { $name } scrollen
or-scroll-yourself-or-press-esc = Oder selbst scrollen oder Esc drücken
password = Passwort
password-optional = Passwort (optional)
password-protected-guests-need-the-ticket = Passwortgeschützt: Gäste brauchen das Ticket und das Passwort
share-this-folder-live-set-a = Diesen Ordner live teilen; wer ein Passwort will, setzt es vorher im Bereich Zusammenarbeit
share-this-note-live-set-a = Diese Notiz live teilen; wer ein Passwort will, setzt es vorher im Bereich Zusammenarbeit
stop-following = Nicht mehr folgen
the-host-stopped-sharing-delete-your = Der Host hat das Teilen beendet. Deine Kopie löschen oder als deine eigene behalten.
used-by-the-next-share-guests = Gilt für die nächste Freigabe. Gäste brauchen es zusätzlich zum Ticket: auf anderem Weg als das Ticket mitteilen
share-2 = Teilen...
share-notes-live-join-shares-follow = Notizen live teilen, Freigaben beitreten, anderen folgen
click-scroll-or-press-esc-to = Klicken, scrollen oder Esc drücken, um nicht mehr zu folgen
following-name = Du folgst { $name }
stopped-following-could-not-open-file = Folgen beendet: { $file } ließ sich nicht öffnen
the-password-needs-at-least-n = das Passwort braucht mindestens { $n } Zeichen
## crates/app-core/src/change_history.rs

cannot-restore-name-error = { $name } kann nicht wiederhergestellt werden: { $error }
collaborator = Mitarbeiter
d = T.
h = Std.
later-edits-n-changed-the-same = Spätere Änderungen ({ $n }) haben denselben Text geändert. Diesen Schritt zusammen mit ihnen rückgängig machen? Sonst ändert sich nichts.
min = Min.
n-unit-ago = vor { $n } { $unit }
m-1-min-ago = vor <1 Min.
nothing-to-undo-the-text-is = Nichts rückgängig zu machen: der Text ist unverändert
restored-name-from-the-trash = { $name } aus dem Papierkorb wiederhergestellt
restored-this-version = Diese Fassung wiederhergestellt
the-note-changed-meanwhile-pick-the = Die Notiz hat sich inzwischen geändert: wähle den Schritt erneut
this-step-can-no-longer-be = Dieser Schritt lässt sich nicht mehr rückgängig machen
undid-n-steps = { $n } Schritte rückgängig gemacht
undid-the-step = Schritt rückgängig gemacht
undo-all-of-them = Alle rückgängig machen
undo-an-earlier-step = Früheren Schritt rückgängig machen
undo-of-an-earlier-step = Rückgängig eines früheren Schritts
undo-redo = Rückgängig/Wiederholen
clear-undo-histories = Rückgängig-Verläufe löschen
show-change-history = Änderungsverlauf anzeigen
undo-histories-and-the-file-change = Rückgängig-Verläufe und Liste der Dateiänderungen gelöscht
cannot-store-the-undo-history-error = Der Rückgängig-Verlauf kann nicht gespeichert werden: { $error }
deletes-the-stored-undo-histories-the = Löscht die gespeicherten Rückgängig-Verläufe, die Rückgängig-Schritte der offenen Notizen und die Liste der Dateiänderungen
keep-undo-history-after-closing = Rückgängig-Verlauf nach dem Schließen behalten
stores-each-note-s-undo-steps = Speichert die Rückgängig-Schritte jeder Notiz im Cache, damit Rückgängig auch nach einem Neustart funktioniert; nur solange die Notiz nicht von einem anderen Programm geändert wurde. Aus löscht die gespeicherten Verläufe

## crates/ui-egui/src/sidebar/history.rs

cannot-read-the-file-history-error = Der Dateiverlauf kann nicht gelesen werden: { $error }
cannot-rebuild-this-step = Dieser Schritt lässt sich nicht rekonstruieren.
copies-the-added-lines = Kopiert die hinzugefügten Zeilen
created-name = { $name } erstellt
created-renamed-and-deleted-files = Erstellte, umbenannte und gelöschte Dateien
file-changes = Dateiänderungen
from-line-line = Ab Zeile { $line }
keeps-all-later-edits-delete-in = Behält alle späteren Änderungen; Entf in der Liste tut dasselbe
loading-the-file-history = Dateiverlauf wird geladen…
loading-the-note = Notiz wird geladen…
loading-the-stored-undo-history = Gespeicherter Rückgängig-Verlauf wird geladen…
moved-name-to-the-trash = { $name } in den Papierkorb verschoben
name-was-deleted-outside = { $name } wurde außerhalb gelöscht
no-file-changes-recorded-yet-creating = Noch keine Dateiänderungen: Erstellen, Umbenennen und Löschen von Notizen erscheint hier.
no-undo-steps-yet-edits-of = Noch keine Rückgängig-Schritte: Änderungen an dieser Notiz erscheinen hier.
now-the-current-text = Jetzt: der aktuelle Text
older-steps-discarded-the-file-was = Ältere Schritte verworfen: die Datei wurde von einem anderen Programm geändert ({ $when })
open-2 = Öffnen
rebuilding-this-step = Schritt wird rekonstruiert…
redo-up-to-here = Bis hierher wiederholen
rename-back = Zurückbenennen
renamed-from-to-to = { $from } in { $to } umbenannt
replaces-the-note-with-its-text = Ersetzt die Notiz durch ihren Text direkt nach diesem Schritt, als eine neue Änderung
restore-from-trash = Aus dem Papierkorb wiederherstellen
restore-this-version = Diese Fassung wiederherstellen
restored-name = { $name } wiederhergestellt
restoring-from-the-trash = Wird aus dem Papierkorb wiederhergestellt…
this-note-s-undo-steps-are = Die Rückgängig-Schritte dieser Notiz verwaltet die Zusammenarbeitssitzung.
timeline = Zeitleiste
undo-steps-of-the-open-note = Rückgängig-Schritte der offenen Notiz
undo-this-step = Diesen Schritt rückgängig machen
working-out-which-steps-to-undo = Ermittle, welche Schritte rückgängig gemacht werden…
undone = Rückgängig:{" "}
undo-steps-of-the-open-note-2 = Rückgängig-Schritte der offenen Notiz und Dateiänderungen
## crates/app-core/src/terminal.rs (and the terminal command, setting and tab)

new-terminal = Neues Terminal
terminal-shell = Terminal-Shell
program-a-new-terminal-runs-empty = Programm, das ein neues Terminal startet; leer: deine Standard-Shell ($SHELL, unter Windows PowerShell)
the-shell-did-not-start = Die Shell ist nicht gestartet
terminal = Terminal
close-terminal = Terminal schließen?
a-program-is-still-running-in = In diesem Terminal läuft noch ein Programm. Wenn du den Tab schließt, wird es beendet.

## crates/ui-egui/src/terminal.rs

could-not-start-the-shell = Die Shell konnte nicht gestartet werden
or-press-enter = oder Enter drücken
restart = Neu starten
settings-general-terminal-shell-picks-another = Einstellungen > Allgemein > Terminal-Shell wählt ein anderes Programm
starting-shell = Shell wird gestartet...
the-shell-exited = Die Shell wurde beendet
the-shell-exited-with-code-code = Die Shell wurde mit Code { $code } beendet

## crates/app-core/src/collab/session/talk.rs

cannot-comment-on-this-pdf-share = Dieses PDF kann nicht kommentiert werden: teile oder tritt genau einer Freigabe bei, oder lege das PDF in den geteilten Ordner
cannot-comment-on-this-pdf-it = Dieses PDF kann nicht kommentiert werden: es ließ sich nicht lesen oder ist größer als 256 MB
cannot-send-not-connected-to-anyone = Senden nicht möglich: noch mit niemandem in dieser Freigabe verbunden
comments-need-a-shared-note-share = Kommentare brauchen eine geteilte Notiz: teile sie oder tritt einer Freigabe bei
no-such-comment = diesen Kommentar gibt es nicht mehr
select-the-text-to-comment-on = Markiere zuerst den Text, den du kommentieren willst
still-reading-the-pdf-try-again = Das PDF wird noch gelesen: versuche es gleich noch einmal
the-text-is-too-long-at = Der Text ist zu lang (höchstens { $n } Bytes)
only-the-comment-s-author-or = Nur die Person, die kommentiert hat, oder der Host kann den Kommentar erledigen
slow-down-at-most-n-messages = Langsamer: höchstens { $n } Nachrichten oder Kommentare pro Sekunde
too-many-comments-on-this-file = zu viele Kommentare in dieser Datei
too-many-replies = zu viele Antworten

## crates/app-core/src/command/mod.rs (collab)

comment-on-the-selection = Auswahl kommentieren

## crates/ui-egui/src/collab.rs (chat and comments)

chat = Chat
chat-n = Chat ({ $n })
chat-opens-when-someone-has-joined = Der Chat öffnet sich, sobald jemand beigetreten ist
click-to-open-the-comment = Klicken öffnet den Kommentar
comment = Kommentieren
comment-enter-posts-shift-enter-starts = Kommentar: Enter veröffentlicht, Umschalt+Enter beginnt eine neue Zeile
comments-n = Kommentare ({ $n })
everyone-in-this-share-sees-the = Alle in dieser Freigabe sehen die Kommentare; sie verschwinden, wenn die Freigabe endet.
file-line-line-quote = { $file }, Zeile { $line }: { $quote }
highlight-by-name = Hervorhebung von { $name }
message-enter-sends-shift-enter-starts = Nachricht: Enter sendet, Umschalt+Enter beginnt eine neue Zeile
n-more-on-other-files-of =
    { $n ->
        [one] { $n } weiterer in anderen Dateien dieser Freigabe
       *[other] { $n } weitere in anderen Dateien dieser Freigabe
    }
n-of-at-most-max-bytes = { $n } von höchstens { $max } Bytes
n-replies =
    { $n ->
        [one] { $n } Antwort
       *[other] { $n } Antworten
    }
n-unread-messages =
    { $n ->
        [one] { $n } ungelesene Nachricht
       *[other] { $n } ungelesene Nachrichten
    }
new-comment = Neuer Kommentar
no-messages-yet-chat-is-kept = Noch keine Nachrichten. Der Chat liegt nur im Speicher, solange diese Freigabe läuft: nichts wird gespeichert.
pdf-page-page = PDF-Seite { $page }
removes-the-comment-for-everyone-its = Entfernt den Kommentar für alle (können die Person, die kommentiert hat, oder der Host)
reply = Antworten
reply-enter-sends = Antwort: Enter sendet
resolve = Erledigt
send = Senden
the-commented-text-is-not-here = (der kommentierte Text ist hier noch nicht angekommen)
visible-to-everyone-in-the-share = Für alle in der Freigabe sichtbar, solange sie läuft; er verschwindet, wenn die Freigabe endet.

## crates/ui-egui/src/pdf/mod.rs (collab)

everyone-in-the-share-who-has = Alle in der Freigabe, die dieses PDF haben, sehen es
open-graph-view = Graphansicht öffnen
graph-attachments-and-missing-notes = Graph: Anhänge und fehlende Notizen
graph-colour-by-tag = Graph: nach Tag färben
graph-colour-groups = Farbgruppen im Graph
graph-show-orphans = Graph: Waisen zeigen
graph-tag-gravity = Graph: Tag-Anziehung
graph-view = Graphansicht
graph-view-a-note-outside-every = Graphansicht: eine Notiz außerhalb aller Farbgruppen bekommt eine feste Farbe für ihren ersten Tag
graph-view-linked-files-that-are = Graphansicht: verlinkte Dateien, die keine Notizen sind, und Links auf Notizen, die es noch nicht gibt
graph-view-notes-with-the-same = Graphansicht: Notizen mit demselben ersten Tag oder derselben Farbgruppe ziehen sich an
graph-view-notes-without-links = Graphansicht: Notizen ohne Links
graph-view-one-group-per-line = Graphansicht: eine Gruppe pro Zeile, eine Abfrage und eine Farbe, z. B. tag:project #f28e2b, path:journal #4e79a7 oder ein Namensteil; die erste passende Gruppe färbt eine Notiz
attachments-and-missing-notes = Anhänge und fehlende Notizen
click-to-open-ctrl-click-in = Klicken zum Öffnen, Strg+Klick in einem neuen Tab; ziehen zum Anheften, Rechtsklick zum Lösen
depth = Tiefe
filter-name-tag-x-path-x = Filter: Name, tag:x, path:x
global = Global
graph-notes-nodes-links-links = Graph: { $notes } Knoten, { $links } Links
indexing-notes = Notizen werden indiziert…
laying-out-the-graph = Graph wird angeordnet…
local = Lokal
missing-note-click-to-create-it = Fehlende Notiz: klicken, um sie anzulegen
no-folders-in-this-workspace-add = Keine Ordner in diesem Arbeitsbereich: füge einen hinzu, um seine Notizen zu sehen
no-links-between-notes-yet-turn = Noch keine Links zwischen Notizen: schalte Waisen ein, um jede Notiz zu sehen
no-links-between-these-notes-yet = Noch keine Links zwischen diesen Notizen
no-notes-in-this-workspace = Keine Notizen in diesem Arbeitsbereich
no-notes-match-the-filter = Keine Notiz passt zum Filter
open-a-note-to-see-its = Öffne eine Notiz, um ihren lokalen Graph zu sehen
orphans = Waisen
tag-colours = Tag-Farben
tag-gravity = Tag-Anziehung
graph = Graph
notes-and-their-links-coloured-by = Notizen und ihre Links, nach Tag gefärbt
the-graph-view-could-not-start = Die Graphansicht konnte ihren Hintergrund-Thread nicht starten: { $error }
the-graph-view-could-not-start-2 = Die Graphansicht konnte nicht starten
