### German interface texts. Each id is the id of the English text in en.ftl (docs/translating.md);
### a missing id shows the English text.

## crates/app-core/src/docs.rs

the-save-thread-is-not-running = der Speicher-Thread läuft nicht
the-file-is-not-valid-utf = die Datei ist kein gültiger UTF-8-Text, deine Version bleibt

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
pages-typ-embeds-show-compiled-pages = Seiten: .typ-Einbettungen zeigen kompilierte Seiten. Quelltext: den Typst-Code

## crates/ui-egui/src/preview/md/embed.rs

n-more-lines-2 =
    { $n ->
        [one] … { $n } weitere Zeile
       *[other] … { $n } weitere Zeilen
    }

## crates/ui-egui/src/preview/md/layout.rs

target-loading = » { $target } (wird geladen)

## crates/ui-egui/src/preview/md/play.rs

board-n-of-count = Ansicht { $n } von { $count }
next-board = Nächste Ansicht
not-animated-error = Nicht animiert: { $error }
pause = Anhalten
paused-because-drawing-it-takes-too = Angehalten, weil das Zeichnen zu lange dauert
play-the-boards = Ansichten abspielen
position = Position
previous-board = Vorherige Ansicht
the-drawing-library-crashed = die Zeichenbibliothek ist abgestürzt
the-drawing-thread-did-not-start = der Zeichen-Thread ist nicht gestartet

## crates/ui-egui/src/settings.rs

reset-every-option-and-shortcut-to-3 = Alle Optionen und Tastenkürzel auf den Standard zurücksetzen und die eigenen Werte dieses Arbeitsbereichs löschen? Das lässt sich nicht rückgängig machen.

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
checking = wird geprüft…
did-you-mean-folder = Meintest du { $folder }?
does-not-exist = existiert nicht
not-in-this-workspace = nicht in diesem Arbeitsbereich
remove-item = { $item } entfernen
reset-every-option-and-shortcut-to = Jede Option und jedes Tastenkürzel auf den Standard zurücksetzen
search-all-settings = Alle Einstellungen durchsuchen
search-settings = Einstellungen durchsuchen
command-name = Befehlsname
n-matching-options-in-other-pages =
    { $n ->
        [one] { $n } passende Option auf anderen Seiten
       *[other] { $n } passende Optionen auf anderen Seiten
    }

## crates/app-core/src/plugins/module.rs

n-new-plugins =
    { $n ->
        [one] { $n } neues Plugin
       *[other] { $n } neue Plugins
    }
plugin-command-id-is-not-available = Plugin-Befehl { $id } ist nicht verfügbar
plugin-name-stopped-reason = Plugin { $name } angehalten: { $reason }
uninstalled-plugin-name-its-folder-is = Plugin { $name } deinstalliert; der Ordner liegt im Papierkorb
cannot-uninstall-plugin-name-error = Plugin { $name } kann nicht deinstalliert werden: { $error }
plugins-are-turned-off-settings-plugins = Plugins sind ausgeschaltet (Einstellungen > Plugins)
plugins-cannot-start-their-thread-error = Plugins können ihren Thread nicht starten: { $error }
plugins-stopped = Plugins angehalten
retry = Erneut versuchen
review = Prüfen

## crates/app-core/src/settings_model.rs (plugins)

a-new-plugin-or-one-asking = Ein neues Plugin oder eines, das mehr Rechte verlangt, wartet auf Aktivieren
installed-plugins = Installierte Plugins
plugins = Plugins
run-sandboxed-wasm-plugins-from-the = Abgeschottete WASM-Plugins aus dem Ordner „plugins“ ausführen, jedes erst nach dem Aktivieren

## crates/ui-egui/src/settings.rs (plugins)

disabled = deaktiviert
enable = Aktivieren
enabled = aktiviert
enabled-2 = Aktiviert
failed-reason = fehlgeschlagen: { $reason }
ignore = Ignorieren
install-plugin = Plugin installieren …
install-plugin-2 = Plugin installieren
installed-plugin-name-but-old-is = Plugin { $name } installiert, aber { $old } ist noch installiert: { $error }
installing = Wird installiert…
installing-the-plugin-takes-too-long = Die Installation des Plugins dauert zu lange; sie wird vielleicht noch fertig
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
with-animation-effects-turned-off-in = Sind in Windows die Animationseffekte ausgeschaltet, gibt es auch hier keine Animationen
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

move-file-to-folder = Datei in Ordner verschieben …
go-to-line = Gehe zu Zeile …
editor-mode = Editormodus
insert-table = Tabelle einfügen
make-github-compatible = GitHub-kompatibel machen
convert-virtual-link-to-real-link = Virtuellen Link in echten Link umwandeln
keep-my-version = Meine Version behalten
reload-from-disk = Von der Festplatte neu laden
show-recent-messages = Letzte Meldungen anzeigen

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
note-names-titles-and-aliases-in = Notiznamen, Titel und Aliasse im Text erscheinen als Links; nichts wird geschrieben
virtual-links = Virtuelle Links
virtual-links-whole-words-word-starts = Virtuelle Links: ganze Wörter, Wortanfänge oder beliebige Wortteile
virtual-links-also-link-a-note = Virtuelle Links: auch den eigenen Namen und die Überschriften einer Notiz in dieser Notiz verlinken
virtual-links-headings-count-as-names = Virtuelle Links: Überschriften zählen als Namen und öffnen die Notiz dort
virtual-links-link-only-to-notes = Virtuelle Links: nur auf Notizen in diesen Ordnern verlinken; leer = alle
virtual-links-never-link-to-notes = Virtuelle Links: nie auf Notizen in diesen Ordnern verlinken
virtual-links-names-that-are-never = Virtuelle Links: Namen, die nie als Link angezeigt werden (jede Schreibweise)
virtual-links-only-text-in-the = Virtuelle Links: nur Text in derselben Groß- und Kleinschreibung wie der Notizname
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

## crates/ui-egui/src/newtab.rs, file_check.rs

reading-a-new-tab-file-failed = Eine Datei der Neuer-Tab-Seite konnte nicht gelesen werden
new-tab-image-folder-folder-error = Bildordner der Neuer-Tab-Seite { $folder }: { $error }
new-tab-background-image-file-error = Hintergrundbild der Neuer-Tab-Seite { $file }: { $error }
no-images-in-this-folder = keine Bilder in diesem Ordner
browse-folder = Ordner durchsuchen …

## crates/app-core/src/calendar.rs

add-a-folder-to-the-workspace = Füge dem Arbeitsbereich zuerst einen Ordner hinzu
calendar-is-off-settings-modules = Der Kalender ist ausgeschaltet (Einstellungen > Erweiterungen)
cannot-create-path-error = { $path } kann nicht erstellt werden: { $error }
daily-note-name = Name der Tagesnotiz
daily-note-template = Vorlage für Tagesnotizen
template-error = Vorlage: { $error }
template-larger-than-1-mib = Vorlage: größer als 1 MiB
template-not-a-file = Vorlage: keine Datei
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

name-undid-your-change-in-note = { $name } hat deine Änderung in { $note } rückgängig gemacht: { $what }
take-back = Zurücknehmen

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
moving-files-n-left = Dateien werden verschoben… noch { $n }
moving-to-the-trash-n-left = Wird in den Papierkorb verschoben… noch { $n }
copying-files-percent = Dateien werden kopiert … { $percent } %
updating-links-n-notes-left =
    { $n ->
        [one] Links werden aktualisiert … noch { $n } Notiz
       *[other] Links werden aktualisiert … noch { $n } Notizen
    }
not-finished-yet = Noch nicht fertig
not-everything-could-be-done = Nicht alles konnte erledigt werden.
a-file-is-still-being-moved = Eine Datei wird noch verschoben.
name-is-not-moved-yet = { $name } ist noch nicht verschoben.
the-window-closes-by-itself-when = Das Fenster schließt sich von selbst, sobald das fertig ist. Wenn du jetzt beendest, bleibt der Rest liegen: Dateien werden nicht kopiert, Links behalten den alten Namen.

## crates/app-core/src/command/edit.rs

the-caret-is-not-in-a = Die Schreibmarke steht in keiner Tabelle

## crates/app-core/src/command/github.rs

count-formulas-could-not-be-converted = { $count } Formeln konnten nicht in LaTeX umgewandelt werden, erste: { $formula }
made-github-compatible-count-changes-undo-2 = GitHub-kompatibel gemacht: { $count } Änderungen, Rückgängig stellt sie wieder her
the-note-could-not-be-changed = Die Notiz konnte nicht geändert werden: { $error }
the-index-is-busy-try-again = Der Index ist beschäftigt: versuche es gleich noch einmal
the-note-is-already-github-compatible = Die Notiz ist schon GitHub-kompatibel
the-note-is-read-only-2 = Die Notiz ist schreibgeschützt

## crates/app-core/src/command/files.rs

n-items =
    { $n ->
        [one] { $n } Eintrag
       *[other] { $n } Einträge
    }
there-is-no-other-folder-to = Es gibt keinen anderen Ordner als Ziel
move-to-folder = In Ordner verschieben
move-name-to = { $name } verschieben nach:
cannot-create-folder-error = Ordner kann nicht erstellt werden: { $error }
cannot-create-note-error = Notiz kann nicht erstellt werden: { $error }
cannot-move-to-trash-error = Verschieben in den Papierkorb nicht möglich: { $error }
cannot-open-file-manager-error = Dateimanager kann nicht geöffnet werden: { $error }
folder-name = Ordnername
invalid-name = Ungültiger Name
move-n-items-to-the-trash =
{ $n ->
[one] { $n } Element in den Papierkorb verschieben?
*[other] { $n } Elemente in den Papierkorb verschieben?
}
move-name-to-the-trash = „{ $name }“ in den Papierkorb verschieben?
move-to-trash = In den Papierkorb verschieben
moved-name-to-trash = { $name } in den Papierkorb verschoben
a-folder-name-in-the-path = Ein Ordnername im Pfad ist leer
a-name-must-not-end-with = Ein Name darf nicht mit einem Punkt oder Leerzeichen enden
and-are-not-names = "." und ".." sind keine Namen
not-allowed-in-a-name-chars = In einem Namen nicht erlaubt: { $chars }
reserved-name-on-windows = Unter Windows reservierter Name
not-a-file-extension-ext = Keine Dateiendung: { $ext }
new-folder = Neuer Ordner
new-name = Neuer Name
new-note = Neue Notiz
rename = Umbenennen
moved-n-items-to-trash =
    { $n ->
        [one] { $n } Element in den Papierkorb verschoben
       *[other] { $n } Elemente in den Papierkorb verschoben
    }

## crates/app-core/src/command/mod.rs

about-iron-sheets = Über iron sheets
add-folder-by-path = Ordner per Pfad hinzufügen …
add-folder-to-workspace = Ordner zum Arbeitsbereich hinzufügen …
cannot-open-path-error-2 = { $path } kann nicht geöffnet werden: { $error }
cannot-save-error = Speichern nicht möglich: { $error }
close-all-tabs = Alle Tabs schließen
close-tab = Tab schließen
close-tabs-to-the-right = Tabs rechts schließen
copy-path = Pfad kopieren
cycle-view-mode = Ansichtsmodus wechseln
delete-workspace = Arbeitsbereich löschen …
duplicate = Duplizieren
export-pdf = Als PDF exportieren …
daily-note = Tagesnotiz
find-and-replace = Suchen und ersetzen
find-in-note = In Notiz suchen
side-by-side = Nebeneinander
fix-spelling-at-the-caret = Rechtschreibung an der Schreibmarke korrigieren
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
search-file-names-and-contents = Dateinamen und Inhalte durchsuchen
search-file-names-and-note-contents = Dateinamen und Notizinhalte durchsuchen
quit = Beenden
reload-themes-and-snippets = Farbschemas und Snippets neu laden
rename-file = Datei umbenennen …
rename-workspace = Arbeitsbereich umbenennen …
rename-workspace-2 = Arbeitsbereich umbenennen
reopen-closed-tab = Geschlossenen Tab wieder öffnen
rescan-workspace = Arbeitsbereich neu einlesen
reset-zoom-and-font-sizes = Zoom und Schriftgrößen zurücksetzen
reveal-in-file-manager = Im Dateimanager zeigen
reveal-in-file-tree = Im Dateibaum zeigen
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
show-tags = Tags anzeigen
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
toggle-typewriter-mode = Schreibmaschinenmodus ein/aus
undo-remove-folder = Entfernen des Ordners rückgängig machen
unfold-all-headings = Alle Überschriften ausklappen
workspace-name = Name des Arbeitsbereichs
zoom-in = Vergrößern
zoom-out = Verkleinern

## crates/app-core/src/command/nav.rs

line-number-1-to-last = Zeilennummer (1 bis { $last })
go-to-line-2 = Gehe zu Zeile
iron-sheets-had-to-stop-error = iron sheets musste beendet werden: { $error }{"\u000A"}{"\u000A"}Wenn das bei jedem Start passiert, aktualisiere den Grafiktreiber. Einzelheiten stehen in { $path }
block-id-not-found-in-name = Block „^{ $id }“ in { $name } nicht gefunden
cannot-open-url-error = URL kann nicht geöffnet werden: { $error }
create = Erstellen
create-note = Notiz erstellen
created-path = { $path } erstellt
index-busy-link-to-note-not = Der Index ist noch beschäftigt: Link auf „{ $note }“ nicht geöffnet, bitte noch einmal klicken
only-http-https-and-mailto-links = Nur http-, https- und mailto-Links können geöffnet werden
path-is-a-folder = { $path } ist ein Ordner

## crates/app-core/src/command/save.rs

add-its-folder = Ordner hinzufügen
cannot-read-the-untitled-note = Die unbenannte Notiz kann nicht gelesen werden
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
deleted-on-disk-save-writes-them = Auf der Festplatte gelöscht; „Speichern“ schreibt sie neu:
save-before-quitting = Vor dem Beenden speichern?
name-changed-on-disk-and-is = { $name } wurde auf der Festplatte geändert und wird nicht mehr gespeichert
name-was-deleted-on-disk-and = { $name } wurde auf der Festplatte gelöscht und wird nicht mehr gespeichert
this-note-did-not-change-on = Diese Notiz hat sich auf der Festplatte nicht geändert
unsaved-text-is-kept-as-untitled = Ungespeicherter Text bleibt als unbenannte Notizen erhalten und wird beim nächsten Start angeboten:
these-notes-could-not-be-saved-2 = Diese Notizen konnten nicht gespeichert werden. Deinen Text vor dem Verschieben in den Papierkorb unter einem anderen Namen speichern?

## crates/app-core/src/command/tabs.rs

cannot-delete-path-error = { $path } kann nicht gelöscht werden: { $error }
n-tabs-with-unsaved-changes-were =
    { $n ->
        [one] { $n } Tab mit ungespeicherten Änderungen wurde behalten
       *[other] { $n } Tabs mit ungespeicherten Änderungen wurden behalten
    }
name-was-deleted-on-disk-save = { $name } wurde auf der Festplatte gelöscht. Vor dem Schließen wieder speichern?
save-changes-to-name = Änderungen an { $name } speichern?
save-name-before-closing = „{ $name }“ vor dem Schließen speichern?
save-before-closing = Vor dem Schließen speichern?
still-loading-note = Notiz wird noch geladen …

## crates/app-core/src/command/view.rs

appearance-is-fixed-while-professional-mode = Im Profimodus ist die Darstellung festgelegt
cannot-open-snippets-folder-error = Snippet-Ordner kann nicht geöffnet werden: { $error }
cannot-open-themes-folder-error = Farbschema-Ordner kann nicht geöffnet werden: { $error }
font-size-pt = Schriftgröße { $size } pt
typewriter-mode-off = Schreibmaschinenmodus aus
typewriter-mode-on = Schreibmaschinenmodus an
zoom-percent = Zoom { $percent } %

## crates/app-core/src/command/workspace.rs

name-shown-in-the-workspace-the = Name im Arbeitsbereich (der Ordner auf der Festplatte behält seinen Namen)
rename-folder-in-workspace = Ordner im Arbeitsbereich umbenennen
a-workspace-with-that-name-exists = Es gibt bereits einen Arbeitsbereich mit diesem Namen
added-path = { $path } hinzugefügt
cannot-create-workspace-error = Arbeitsbereich kann nicht erstellt werden: { $error }
cannot-delete-workspace-error = Arbeitsbereich kann nicht gelöscht werden: { $error }
cannot-rename-workspace-error = Arbeitsbereich kann nicht umbenannt werden: { $error }
delete = Löschen
delete-workspace-2 = Arbeitsbereich löschen
delete-workspace-name-your-files-are = Arbeitsbereich „{ $name }“ löschen? Deine Dateien bleiben unverändert.
folder-is-already-in-the-workspace = Der Ordner ist bereits im Arbeitsbereich
nothing-to-undo = Nichts rückgängig zu machen
path-is-no-longer-a-folder = { $path } ist kein Ordner mehr
path-is-not-a-folder = { $path } ist kein Ordner
removed-name-from-workspace = { $name } aus dem Arbeitsbereich entfernt
moved-name = { $name } verschoben
waiting-for-a-save-to-finish = Warten, bis eine Speicherung fertig ist …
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
could-not-delete-path-error = { $path } konnte nicht gelöscht werden: { $error }
could-not-delete-path-error-files = { $path } konnte nicht gelöscht werden: { $error }. Bereits gelöschte Dateien konnten nicht zurückgelegt werden; ihre Kopien liegen in { $backup }
could-not-make-the-backup-folder = der Sicherungsordner konnte nicht angelegt werden: { $error }
could-not-restore-path-error = { $path } konnte nicht wiederhergestellt werden: { $error }
discarded-path = { $path } verworfen
discarded-path-backup-backup = { $path } verworfen. Sicherung: { $backup }
no-discarded-file-to-restore = Keine verworfene Datei zum Wiederherstellen
not-a-backup-of-this-repository = Keine Sicherung dieses Repositorys
path-changed-since-it-was-discarded = { $path } wurde seit dem Verwerfen geändert und wird nicht überschrieben. Die Kopie liegt unter { $backup }
path-contains-another-git-repository-use = { $path } enthält ein weiteres Git-Repository; bitte ein Terminal verwenden
path-has-files-that-git-tracks = { $path } enthält Dateien, die Git verfolgt; bitte einzeln verwerfen
path-is-not-a-path-inside = „{ $path }“ ist kein Pfad im Repository
path-is-not-a-regular-file = { $path } ist keine normale Datei; nutze ein Terminal
path-is-over-50-mb-too = { $path } ist größer als 50 MB und zu groß für eine Sicherung; verwirf die Datei in einem Terminal
path-is-reached-through-a-symbolic = { $path } liegt hinter einem symbolischen Link; nutze ein Terminal
restored-path = { $path } wiederhergestellt
that-folder-has-no-files-to = Dieser Ordner enthält keine Dateien zum Verwerfen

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

editor-follow-the-link-at-the = Editor: Link an der Schreibmarke öffnen (Umschalt: neuer Tab)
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
editor-toggle-checkbox = Editor: Kontrollkästchen umschalten
editor-trigger-completion = Editor: Vervollständigung auslösen
editor-undo-last-cursor = Editor: Letzte Schreibmarke zurücknehmen
enter = Eingabe
enter-shift-enter-in-the-replace = Eingabe / Umschalt+Eingabe im Ersetzen-Feld
escape-with-several-carets = Esc bei mehreren Schreibmarken
find-bar-replace-all = Suchleiste: Alle ersetzen
follow-link-under-the-pointer-shift = Link unter dem Mauszeiger öffnen (Umschalt kehrt die Wahl „neuer Tab“ um)
indent-outdent-list-item-next-previous = Listenpunkt einrücken / ausrücken, nächste / vorherige Tabellenzelle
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
the-search-stopped-type-to-try = Die Suche wurde abgebrochen. Tippe weiter, um es erneut zu versuchen.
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
the-file-could-not-be-loaded = die Datei konnte nicht geladen werden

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
unresolved = {" "}(nicht aufgelöst)

## crates/app-core/src/sidebar/moves.rs

a-delete-is-still-running-there = dort läuft noch ein Löschvorgang, bitte noch einmal versuchen
the-open-note-name-has-unsaved = die offene Notiz { $name } enthält nicht gespeicherten Text, zuerst speichern oder schließen
a-link-was-left-unchanged-the = ein Link blieb unverändert: der neue Name enthält # | [ ] ^ oder < >
a-path-was-left-unchanged-it = ein Pfad blieb unverändert: er entsteht erst beim Übersetzen oder seine Datei liegt jetzt in einem anderen Arbeitsbereichsordner
and-n-more-notes =
    { $n ->
        [one] … und { $n } weitere Notiz
       *[other] … und { $n } weitere Notizen
    }
cannot-move-a-folder-into-itself = Ein Ordner kann nicht in sich selbst verschoben werden
could-not-edit = konnte nicht bearbeitet werden
could-not-update-links-in-n =
    { $n ->
        [one] Links in { $n } Notiz konnten nicht aktualisiert werden: { $list }
       *[other] Links in { $n } Notizen konnten nicht aktualisiert werden: { $list }
    }
don-t-update = Nicht aktualisieren
links-in-n-online-only-notes =
    { $n ->
        [one] Links in { $n } nur online verfügbaren Notiz nicht geprüft
       *[other] Links in { $n } nur online verfügbaren Notizen nicht geprüft
    }
links-not-checked-still-indexing = Links nicht geprüft: Indizierung läuft noch
moved-name-to-folder = { $name } nach { $folder } verschoben
n-links =
    { $n ->
        [one] { $n } Link
       *[other] { $n } Links
    }
not-moved-the-workspace-changed-meanwhile = Nicht verschoben: Der Arbeitsbereich hat sich inzwischen geändert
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
internal-error = interner Fehler
its-paths-were-left-unchanged-a = die Pfade darin blieben unverändert: eine Klammer, ein Anführungszeichen, $ oder ` ist in dieser Notiz nicht geschlossen; rückgängig machen, schließen und die Datei noch einmal verschieben
waiting-until-the-index-has-read = Warten, bis der Index die letzten Änderungen gelesen hat…
waiting-until-the-links-of-the = Warten, bis die Links der letzten Verschiebung aktualisiert sind…
moved-n-items = 
    { $n ->
        [one] { $n } Element verschoben
       *[other] { $n } Elemente verschoben
    }
cannot-move-name-error = { $name } kann nicht verschoben werden: { $error }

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
n-online-only-files-not-searched =
    { $n ->
        [one] {" "}({ $n } nur online verfügbare Datei nicht durchsucht)
       *[other] {" "}({ $n } nur online verfügbare Dateien nicht durchsucht)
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

some-changes-go-unnoticed-raise-fs = Manche Änderungen bleiben unbemerkt: erhöhe fs.inotify.max_user_watches, dann Neu einlesen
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
sel-of-n-chars =
    { $n ->
        [one] { $sel } von { $n } Zeichen
       *[other] { $sel } von { $n } Zeichen
    }
sel-of-n-words =
    { $n ->
        [one] { $sel } von { $n } Wort
       *[other] { $sel } von { $n } Wörtern
    }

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
off-unfocused-panes-show-only-the = Aus: Bereiche ohne Fokus zeigen nur die Vorschau
a-single-newline-is-a-line = Ein einfacher Zeilenumbruch wird als Umbruch gezeigt (Obsidian); aus verbindet die Zeilen (CommonMark)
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
draw-as-one-glyph-the-editor = -> => != als ein Zeichen zeichnen (der Editor braucht eine Ligaturschrift)
ask = Fragen
ask-first-the-dialog-s-checkbox = Vorher nachfragen; abschaltbar über das Kontrollkästchen im Dialog
attachment-location = Speicherort für Anhänge
attachment-specific-folder = Bestimmter Ordner für Anhänge
attachment-subfolder-name = Name des Unterordners für Anhänge
attachments = Anhänge
auto = Automatisch
auto-close-brackets-and-quotes = Klammern und Anführungszeichen automatisch schließen
auto-detects-latex-or-typst-per-2 = „Automatisch“ erkennt LaTeX oder Typst je Formel; .typ-Notizen bleiben Typst
autosave = Automatisch speichern
autosave-delay-ms = Verzögerung für automatisches Speichern (ms)
background-of-text-fields-and-of = Hintergrund von Textfeldern und der Tableiste
behind-the-text-only = Nur hinter dem Text
big-notes = Große Notizen
block-quotes-in-the-editor = Blockzitate im Editor
bold-text-in-the-editor = Fetter Text im Editor
calendar = Kalender
calendar-name-pattern-such-as-yyyy = Kalender: Namensmuster wie YYYY-MM-DD (Moment.js-Platzhalter); / legt Unterordner an
calendar-folder-under-the-first-workspace = Kalender: Ordner im ersten Arbeitsbereichsordner; leer = dieser Ordner selbst
calendar-note-whose-text-starts-a-2 = Kalender: Notiz, deren Text eine neue Tagesnotiz beginnt; leer = eine Datumsüberschrift
calendar-workspace-folder-of-the-daily = Kalender: Arbeitsbereichsordner der Tagesnotizen und der Vorlage; leer = der erste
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
colour-files-from-the-snippets-folder-2 = Farbdateien aus dem Snippet-Ordner, nach Namen über das Farbschema gelegt
colour-code-blocks-in-preview-by = Codeblöcke in der Vorschau nach Sprache färben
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
built-in-theme-or-a-file = Eingebautes Farbschema oder eine Datei aus dem Farbschema-Ordner; jedes hat Hell und Dunkel
light-or-dark-variant-of-the = Helle oder dunkle Variante des Farbschemas, oder wie das System
default-view-mode = Standard-Ansichtsmodus
diagrams = Diagramme
dictionary-folders = {"    "}Wörterbuchordner
check-spelling-inside-quotation-marks = {"    "}Rechtschreibung in Anführungszeichen prüfen
check-spelling-in-quote-callouts = {"    "}Rechtschreibung in Zitat-Callouts prüfen
check-partly-formatted-words-whole = {"    "}Teilweise formatierte Wörter als Ganzes prüfen
spell-check-check-cre-ate-as = Rechtschreibprüfung: **Er**stellen als Erstellen prüfen; aus: jeden Teil für sich
spell-check-also-check-words-between-2 = Rechtschreibprüfung: auch Wörter zwischen Anführungszeichen prüfen
spell-check-also-check-quote-and-2 = Rechtschreibprüfung: auch > [!quote]- und > [!cite]-Callouts prüfen
dot-files-and-folders-in-the = Dateien und Ordner mit führendem Punkt im Dateibaum
dropdown-arrows-and-the-fade-in = Aufklapppfeile und das Einblenden von Menüs
choose-source-live-or-preview-per = Quelltext, Live oder Vorschau je Hälfte wählen; aus: Quelltext | Vorschau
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
left-out-of-everything-search-included = Überall ausgelassen, auch in der Suche; Glob-Muster wie node_modules, *.bak
hidden-from-tree-and-quick-open = Im Dateibaum und Schnellöffnen ausgeblendet, aber indiziert, Links gehen (Glob-Muster)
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
names-in-the-tree-and-on = Namen im Dateibaum und auf Tabs ohne diese Endungen
ellipsis-position = Position der Auslassungspunkte (%)
where-long-names-are-shortened-0 = Wo lange Namen gekürzt werden: 0 am Anfang, 100 am Ende
highlight-the-visible-part-of-big = Den sichtbaren Teil großer Notizen hervorheben
highlighting-size-limit-kib = Größengrenze für Hervorhebung (KiB)
show-a-hovered-note-link-in = Notiz unter dem Mauszeiger als Popup zeigen: mit Strg, immer oder nie
how-long-the-caret-glides-to = Wie lange die Schreibmarke zur neuen Stelle gleitet (skaliert mit der Animationsgeschwindigkeit)
how-long-the-trail-lags-behind = Wie lange die Spur der Schreibmarke nachläuft (0 = keine Spur)
how-note-shows-inline-collapsed-to-2 = Wie ![[Notiz]] erscheint: eingebettet, eingeklappt auf den Titel oder als Link
how-solid-the-smear-is-next = Wie deckend die Spur direkt an der Schreibmarke ist
idle-time-before-a-note-is = Wartezeit ohne Eingabe, bevor eine Notiz gespeichert wird
dimmed-images-behind-an-empty-tab = Abgeblendete Bilder hinter einem leeren Tab, je Tab zufällig gewählt
extensions-offered-for-a-new-note = Endungen für eine neue Notiz; die zuletzt benutzte ist vorausgewählt
inline = Eingebettet
inline-code-and-fences-in-the = Inline-Code und Codeblöcke im Editor
inline-html = Inline-HTML
insert-spaces-for-tab = Leerzeichen statt Tab einfügen
complete-typst-symbols-or-latex-commands = Typst-Symbole oder LaTeX-Befehle in $...$ vervollständigen; Tab oder Enter übernimmt
interface = Oberfläche
italic-text-in-the-editor = Kursiver Text im Editor
kanban-boards = Kanban-Boards
keep-the-caret-line-at-a-2 = Die Zeile der Schreibmarke beim Tippen auf fester Höhe halten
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
ligatures-also-in-code-the-preview = Ligaturen: auch in Code (die Vorschau braucht die Editorschrift)
ligatures-in-code = {"    "}Ligaturen in Code
ligatures-in-preview = {"    "}Ligaturen in der Vorschau
ligatures-as-arrows-in-preview-text = Ligaturen: -> => != als Pfeile im Vorschautext; Kopieren behält den getippten Text
lilex-ligatures = Lilex (Ligaturen)
line-and-column = Zeile und Spalte
line-breaks-as-typed = Zeilenumbrüche wie getippt
link-colour = Linkfarbe
link-only = Nur Link
links = Links
links-in-the-editor-the-preview = Links im Editor, in der Vorschau und in der Oberfläche
double-click-on-a-table-opens = Doppelklick auf eine Tabelle öffnet ihren Quelltext
live-double-click-a-table-cell = Live: Doppelklick in eine Tabellenzelle zeigt das Markdown der Tabelle
linux-a-middle-click-pastes-the-2 = Linux: ein Mittelklick fügt die primäre Auswahl ein; aus: nichts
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
syntax-for-symbols-inserted-into-an = Syntax für Symbole in einer leeren Formel (Formelsyntax Automatisch)
maximum-embed-depth = Maximale Einbettungstiefe
maximum-embed-height-rows = Maximale Einbettungshöhe (Zeilen)
note-embeds-show-at-most-this-2 = ![[Notiz]]-Einbettungen zeigen höchstens so viele Zeilen
page-embed-width-of-pane = Breite eingebetteter Seiten (% des Bereichs)
maximum-width-of-embedded-pdf-and = Höchstbreite eingebetteter PDF- und Typst-Seiten
default-page-embed-height-px-0 = Standardhöhe eingebetteter Seiten (px, 0 = Originalgröße)
height-of-pdf-and-typst-pages = Höhe von PDF- und Typst-Seiten ohne Größenangabe; 0 = ihre eigene
mermaid-blocks-as-images-off-shows = ```mermaid-Blöcke als Bilder; aus: der Code wird gezeigt
d2-blocks-as-images-off-shows = ```d2-Blöcke als Bilder; aus: der Code wird gezeigt
middle-click-pastes-the-selection = Mittelklick fügt die Auswahl ein
minimap = Minimap
minimap-width = {"    "}Breite der Minimap
minimap-zoom = {"    "}Zoom der Minimap
overview-of-the-note-at-the = Übersicht der Notiz am rechten Editorrand; Klicken oder Ziehen scrollt
on-a-block-per-word-in = An: ein Block pro Wort in seiner Farbe. Aus: ein Balken pro Zeile
render-characters-as-blocks = {"    "}Zeichen als Blöcke darstellen
width-of-the-minimap-in-points = Breite der Minimap in Punkten
size-of-minimap-rows-1-lines = Größe der Minimap-Zeilen: 1 = Zeilen 2 Punkte hoch, Zeichen 1 Punkt breit
month-grid-in-the-sidebar-a = Monatsansicht in der Seitenleiste; ein Klick auf einen Tag öffnet seine Tagesnotiz
mouse-back-forward-buttons = Maustasten Zurück/Vor
mouse-buttons-4-and-5-go = Maustasten 4 und 5 gehen im Verlauf des Tabs zurück und vor
mouse-wheel-scrolling-in-all-panes = Scrollen mit dem Mausrad in allen Bereichen (1 = Standard)
name = Name
add-this-extension-to-the-list = Diese Endung zur Liste hinzufügen
always-use-this-option = Diese Option immer verwenden
file-extension = Dateiendung
other-extension = Andere Endung
name-shown-to-collaborators = Dein Name beim gemeinsamen Bearbeiten
never = Nie
new-tab-background-images = Hintergrundbilder für neue Tabs
new-note-extensions = Endungen für neue Notizen
new-tab-page = Seite für neue Tabs
new-tab-quotes = Zitate in neuen Tabs
nn-dot-a-space-before-the-2 = $NN dot $ (ein Leerzeichen vor dem schließenden $) ist auch eine Formel
note-embeds-are-editable-down-to = ![[Notiz]]-Einbettungen sind bis zu dieser Tiefe bearbeitbar; 0 = schreibgeschützt
big-notes-highlight-around-the-viewport = Große Notizen: nur um den sichtbaren Bereich hervorheben; aus: einfacher Text
notes-with-front-matter-kanban-plugin-2 = Notizen mit dem Front-Matter kanban-plugin erscheinen in der Vorschau als Board
number-colour = Farbe für Zahlen
number-of-indexed-notes-indexing-progress = Anzahl der indizierten Notizen (der Fortschritt der Indizierung erscheint immer)
numbers-in-the-editor = Zahlen im Editor
off = Aus
off-gives-a-horizontal-scroll-bar = Aus: waagerechte Bildlaufleiste
off-the-system-browser-on-a-2 = Aus: der Systembrowser. An: ein Browser-Tab in eigenem Fenster
on-save = Beim Speichern
on-tab-types-spaces-off-tab = An: Tab schreibt Leerzeichen. Aus: Tab schreibt ein Tabulatorzeichen
open-links-in-a-new-tab = Links in einem neuen Tab öffnen
open-completion-when-typing-or-ctrl = Vervollständigung beim Tippen von [[ oder # öffnen; Strg+Leertaste öffnet sie immer
open-web-links-in-a-browser = Weblinks in einem Browser-Tab öffnen
optional-ttf-or-otf-file-used-2 = Optionale TTF- oder OTF-Datei stattdessen, auch für fett und kursiv
order-and-visibility-of-sidebar-views = Reihenfolge und Sichtbarkeit der Seitenleisten-Ansichten; ausgeblendete bleiben in der Palette
outline-the-file-of-the-link = Die Datei des Links unter der Schreibmarke umranden, sonst ihren nächsten sichtbaren Ordner
page-preview-on-hover = Seitenvorschau beim Daraufzeigen
panes-views = Bereiche & Ansichten
plain-text-in-the-editor = Einfacher Text im Editor
points = Punkte
light-theme-default-fonts-no-caret = Helles Farbschema, Standardschriften, keine Cursorspur und keine Neuer-Tab-Extras; unten anpassbar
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
follow-the-system-s-animation-setting = Der Animationseinstellung des Systems folgen
unchanged = Unverändert
professional-mode-uses-the-default-fonts = Der Profimodus nutzt die Standardschriften und -schriftgrößen
professional-mode-ignores-your-colours-theme = Der Profimodus ignoriert deine Farben, die Farbschema-Datei und Snippets
professional-mode-turns-the-caret-trail = Der Profimodus schaltet die Spur der Schreibmarke aus
professional-mode-hides-the-f12-performance = Der Profimodus blendet die F12-Leistungsanzeige aus
professional-mode-hides-the-new-tab = Der Profimodus blendet Hintergrundbild und Zitat in neuen Tabs aus
quote-colour = Farbe für Zitate
quotes-file = Zitatdatei
re-render-diagrams = Diagramme neu zeichnen
render-d2-diagrams = D2-Diagramme darstellen
readable-line-length-in-editor = Lesbare Zeilenlänge im Editor
recording-cancelled = Aufnahme abgebrochen
underline-unknown-words-in-the-markdown = Unbekannte Wörter im Markdown-Editor unterstreichen; Rechtsklick zeigt Vorschläge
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
scroll-space-below-the-last-line-2 = Scrollbarer Platz unter der letzten Zeile als Anteil der Ansichtshöhe (0 = aus)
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
show-kbd-sup-mark-and-similar = <kbd>, <sup>, <mark> und ähnliche Tags als Formatierung zeigen
show-line-numbers = Zeilennummern zeigen
indent-guides = Einrückungslinien
thin-vertical-lines-at-each-indent = Dünne senkrechte Linien auf jeder Einrückungsebene in Quelltext und Live
show-non-note-files = Dateien zeigen, die keine Notizen sind
branch-in-the-status-bar-file = Branch in der Statusleiste, Dateistatus und Änderungsmarken am Rand (System-git)
shown-at-your-caret-in-shared = Erscheint an deiner Schreibmarke in geteilten Notizen; leer = Guest mit kurzer Kennung
shown-for-the-active-note = Für die aktive Notiz gezeigt
sidebar-views = Ansichten der Seitenleiste
sidebar-toggle-left-of-back-and = Seitenleisten-Schalter links von „Zurück“ und „Vorwärts“; Strg+B bleibt
the-arrows-left-of-the-tabs = Die Pfeile links der Tabs; Alt+Links und Alt+Rechts bleiben
name-hidden-show-it-again-in = { $name } ausgeblendet. Wieder einblenden unter Einstellungen > { $section }
snippets = Snippets
source-button = {"    "}Quelltext-Schaltfläche
wrap-the-editor-in-a-centred = Den Editor in einer zentrierten, 900 px breiten Spalte umbrechen
source-split-and-preview-the-view = Quelltext, Geteilt und Vorschau; das Menü „Ansicht“ und die Befehlspalette bleiben
source-view-shows-the-embedded-note = Die Quelltextansicht zeigt die eingebettete Notiz in einem Kasten unter ihrer ![[...]]-Zeile
spaces-per-indent-level-a-tab = Leerzeichen pro Einrückungsebene; ein Tabulatorzeichen wird so breit gezeichnet
specific-folder = Bestimmter Ordner
spell-check = Rechtschreibprüfung
spell-check-a-word-is-right = Rechtschreibprüfung: Ein Wort gilt als richtig, wenn eines der ausgewählten Wörterbücher es kennt
spell-check-languages = {"    "}Sprachen der Rechtschreibprüfung
download-dictionaries = {"    "}Wörterbücher herunterladen
personal-word-list = {"    "}Persönliche Wortliste
spell-check-download-a-libreoffice-hunspell = Rechtschreibprüfung: ein Hunspell-Wörterbuch von LibreOffice in den Konfigurationsordner laden
spell-check-words-from-add-to = Rechtschreibprüfung: Wörter aus „Zum Wörterbuch hinzufügen“, eines pro Zeile (Wort/Endungen für Formen)
spell-check-folders-with-xx-xx = Rechtschreibprüfung: Ordner mit Paaren xx_XX.dic + .aff; ein früherer Ordner gewinnt
split-button = {"    "}Geteilt-Schaltfläche
split-view-a-mode-for-each = Geteilte Ansicht: ein Modus je Hälfte
startup-session = Start & Sitzung
status-bar = Statusleiste
sidebar-button = Schaltfläche „Seitenleiste“
status-bar-cursor-position = Statusleiste: Position der Schreibmarke
status-bar-note-count = Statusleiste: Anzahl der Notizen
status-bar-save-state = Statusleiste: Speicherstatus
status-bar-word-and-character-count = Statusleiste: Wörter und Zeichen
status-bar-workspace-name = Statusleiste: Name des Arbeitsbereichs
string-colour = Farbe für Zeichenketten
strings-in-the-editor = Zeichenketten im Editor
strong-colour = Farbe für fetten Text
stronger-text-and-border-colours-always = Kräftigere Text- und Rahmenfarben; immer an, solange Windows ein Kontrastdesign verwendet
subfolder-of-the-note-s-folder = Unterordner im Ordner der Notiz
sym-name = #sym.name
symbol-panel-insert-mode = Einfügemodus im Symbolbereich
synchronized-scroll-alignment = Ausrichtung beim synchronen Scrollen
synchronized-scrolling = Synchrones Scrollen
synchronized-scrolling-the-view-menu-and = Synchrones Scrollen; das Menü „Ansicht“ und die Befehlspalette bleiben
syntax-labels-in-the-source-view = Syntaxbeschriftungen auch in der Quelltextansicht
syntax-labels-only-in-auto-mode = Syntaxbeschriftungen nur im Modus Automatisch
tab-bar = Tableiste
tab-width = Tabbreite
tag-colour = Farbe für Tags
tags-in-the-editor = Tags im Editor
new-tab-quotes-one-per-line = Zitate für neue Tabs, eines pro Zeile, optional „ - Autor“; leer = eingebaute
text-size-of-the-interface-in = Textgröße der Oberfläche in Punkten; der UI-Zoom skaliert alles zusätzlich
draw-the-editor-caret-in-the = Die Schreibmarke des Editors auch in der Vorschau zeichnen
the-interface-growing-or-shrinking-to = Die Oberfläche wächst oder schrumpft fließend auf den neuen Zoom
the-labels-switched-on-above-next = Die oben eingeschalteten Beschriftungen auch neben dem Quelltext der Formeln im Editor
live-mode-markdown-rendered-outside-the = Live-Modus: Markdown außerhalb der Zeile der Schreibmarke dargestellt; aus: kein Live-Modus
the-menu-bar-becomes-the-title = Die Menüleiste wird zur Titelleiste, ohne Systemrahmen
the-next-to-the-tabs-ctrl = Das + neben den Tabs; Strg+T bleibt
the-sidebar-sliding-out-and-in = Die Seitenleiste gleitet mit Strg+B heraus und herein
the-text-caret-gliding-to-its = Die Schreibmarke gleitet an ihre neue Stelle und blinkt weich
the-workspace-button-the-workspace-menu = Die Schaltfläche des Arbeitsbereichs; das Menü Arbeitsbereich bleibt
thickness-of-the-smear-s-tail = Dicke der Spur im Verhältnis zur Höhe der Schreibmarke, 0 bis 1
new-tab-button = Schaltfläche „Neuer Tab“
back-and-forward-buttons = Schaltflächen „Zurück“ und „Vorwärts“
sync-button = Schaltfläche „Sync“
view-mode-buttons = Schaltflächen für den Ansichtsmodus
top-of-viewport = Oberer Rand der Ansicht
bottom-of-viewport = Unterer Rand der Ansicht
trail-length-ms = Länge der Spur (ms)
trail-opacity = Deckkraft der Spur
trail-width-fraction-of-caret-height = Breite der Spur (Anteil der Höhe der Schreibmarke)
typewriter-caret-height-fraction-of-viewport = Höhe der Schreibmarke im Schreibmaschinenmodus (Anteil der Ansichtshöhe)
typewriter-mode = Schreibmaschinenmodus
typing = Tippen
typing-or-adds-the-closing-one = Tippen von ( [ {"{"} " ' ` oder $ fügt das schließende Zeichen an
typst-math-in-and = Typst-Formeln in $...$ und $$...$$
ubuntu-sans-serif = Ubuntu (serifenlos)
ui-font-size = Schriftgröße der Oberfläche
ui-zoom = UI-Zoom
unfocused-panes-keep-their-view-mode = Bereiche ohne Fokus behalten ihren Ansichtsmodus
up-down-pick-a-completion-off = Hoch/Runter wählen eine Vervollständigung; aus: sie bewegen die Schreibmarke
update-links-on-rename = Links beim Umbenennen anpassen
use-editor-font-in-preview = Editorschrift in der Vorschau verwenden
use-system-fonts = Systemschriften verwenden
used-by-specific-folder-a-path = Für „Bestimmter Ordner“: ein Pfad auf der Festplatte
used-by-subfolder-of-the-note = Für „Unterordner im Ordner der Notiz“; Standard: assets
caret-height-from-0-1-top = Höhe der Schreibmarke von 0.1 (oben) bis 0.9 (unten); 0.5 ist mittig
view-mode-switch-the-live-button = Ansichtsschalter: Schaltfläche „Live“ (Markdown, mit der Erweiterung Live-Vorschau)
view-mode-switch-the-preview-button = Ansichtsschalter: Schaltfläche „Vorschau“
view-mode-switch-the-source-button = Ansichtsschalter: Schaltfläche „Quelltext“
view-mode-switch-the-split-button = Ansichtsschalter: Schaltfläche „Geteilt“
view-used-when-a-note-is = Ansicht beim Öffnen einer Notiz
what-clicking-a-symbol-inserts = Was ein Klick auf ein Symbol einfügt
where-pasted-images-are-saved = Wohin eingefügte Bilder gespeichert werden
which-point-stays-aligned-in-split = Welcher Punkt in der geteilten Ansicht ausgerichtet bleibt: oben, Schreibmarke oder unten
while-typing = Beim Tippen
redraw-mermaid-d2-after-a-typing = Mermaid/D2 nach einer Tipppause oder beim Speichern neu zeichnen; Fehler behalten das letzte Bild
whole-line = Ganze Zeile
whole-line-fills-the-row-behind-2 = „Ganze Zeile“ füllt bei Codeblöcken die ganze Zeilenbreite, wie in Live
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
unsaved-text-could-not-be-kept = Ungespeicherter Text konnte nicht aufbewahrt werden.

## crates/ui-egui/src/aux_window.rs

close = Schließen

## crates/ui-egui/src/collab.rs

connected = Verbunden
connecting-to-the-host = Verbindung zum Host wird hergestellt …
closes-the-copy-and-deletes-it = Schließt die Kopie und löscht sie aus dem geteilten Ordner
everyone-who-joined-is-disconnected = Alle, die beigetreten sind, werden getrennt
hosting-note = Teilt Notiz
joined-note = Notiz beigetreten
anyone-with-the-ticket-can-join-2 = Wer das Ticket hat, kann beitreten und bearbeiten; es enthält deine IP-Adressen. Teilen beenden macht es ungültig.
failed-why = Fehlgeschlagen: { $why }
join = Beitreten
leave = Verlassen
starting-the-network = Netzwerk wird gestartet …
stop-sharing = Teilen beenden
host-left-why = Host gegangen ({ $why })
waiting-for-guests = Warte auf Gäste
## crates/ui-egui/src/command.rs

cannot-copy-to-the-clipboard-error = Kopieren in die Zwischenablage nicht möglich: { $error }
copied-as-file = Als Datei kopiert

## crates/ui-egui/src/dialogs.rs

type-a-line-number = Gib eine Zeilennummer ein
move = Verschieben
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

new-window = Neues Fenster
not-saved-to-a-folder-yet = Noch in keinem Ordner gespeichert (Strg+S)
release-to-open-in-a-new = Loslassen, um in einem neuen Fenster zu öffnen
split-right = Rechts teilen
split-down = Unten teilen
split-left = Links teilen
split-up = Oben teilen
focus-next-pane = Nächsten Bereich fokussieren
focus-previous-pane = Vorherigen Bereich fokussieren
move-tab-to-next-pane = Tab in den nächsten Bereich verschieben
move-tab-to-previous-pane = Tab in den vorherigen Bereich verschieben
move-tab-to-the-main-area = Tab in den Hauptbereich verschieben
move-tab-to-the-sidebar = Tab in die Seitenleiste verschieben
move-tab-to-the-right-sidebar = Tab in die rechte Seitenleiste verschieben
move-tab-to-new-window = Tab in neues Fenster verschieben
toggle-right-sidebar = Rechte Seitenleiste ein/aus
reset-pane-layout = Bereichsaufteilung zurücksetzen
panes = Bereiche
resize-the-panes = Größe der Bereiche ändern
the-right-sidebar-is-empty-move = Die rechte Seitenleiste ist leer; verschiebe zuerst einen Tab oder eine Ansicht dorthin
the-tab-is-already-alone-in = Der Tab ist bereits allein in seinem Fenster
nothing-to-move-the-tab-is = Nichts zu verschieben: Der Tab ist allein in seinem Bereich oder schon dort
unsaved-changes-in-name-answer-in = Ungespeicherte Änderungen in { $name }: bitte im Hauptfenster antworten
view-panel = Bereich { $view }

## crates/ui-egui/src/editor/ctxmenu.rs

add-to-workspace-dictionary = Zum Wörterbuch des Arbeitsbereichs hinzufügen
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
no-misspelled-word-at-or-before = Kein falsch geschriebenes Wort an oder vor der Schreibmarke
no-alignment = Keine Ausrichtung
no-suggestions = Keine Vorschläge
open-in-new-tab = In neuem Tab öffnen
open-link = Link öffnen
paste = Einfügen
paste-as-plain-text = Als reinen Text einfügen
select-all = Alles auswählen
strikethrough = Durchgestrichen
table = Tabelle
callout = Callout
code-block = Codeblock
foldable-section = Ausklappbarer Abschnitt
formula-block = Formelblock
front-matter = Front-Matter
mermaid-diagram = Mermaid-Diagramm
task = Aufgabe
moving-name = { $name } wird verschoben…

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
images-can-be-pasted-into-markdown = Bilder lassen sich nur in Markdown- und Typst-Notizen einfügen
save-the-note-first-to-paste = Speichere die Notiz zuerst, um Bilder einzufügen
the-note-has-changed-paste-the = Die Notiz wurde geändert: Füge das Bild nach dem Speichern noch einmal ein
until-the-note-is-saved-only = Bis die Notiz gespeichert ist, wird nur das letzte Bild behalten
saved-name-but-its-note-is = { $name } gespeichert, aber die Notiz ist nicht mehr da oder schreibgeschützt: Link nicht eingefügt
saved-name-but-the-link-could = { $name } gespeichert, aber der Link konnte nicht eingefügt werden
the-attachment-folder-is-outside-the = Der Anhangsordner liegt außerhalb des Arbeitsbereichs: Der Bildlink wird in der Vorschau nicht aufgelöst

## crates/ui-egui/src/editor/find.rs

find = Suchen
match-case-2 = Groß-/Kleinschreibung beachten
next = Weiter
previous = Zurück
regular-expression = Regulärer Ausdruck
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
mermaid-diagram-is-not-drawn-completely = Mermaid-Diagramm ist nicht vollständig dargestellt: { $what }
a-line-of-text-in-it = eine Textzeile darin ist länger als { $n } Zeichen
no-diagram = kein Diagramm
d2-diagram-could-not-be-rendered = D2-Diagramm konnte nicht dargestellt werden: { $error }
formula-too-long-to-render-size = Formel zu lang zum Darstellen ({ $size } KB, Grenze { $limit } KB)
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
copied-count-images-from-your-disk = { $count } Bilder von deinem Datenträger kopiert
count-pasted-images-could-not-be = { $count } eingefügte Bilder konnten nicht gespeichert werden: { $error }
live-preview-is-off-above-size = Die Live-Vorschau ist über { $size } KB aus (die Hervorhebungsgrenze): Die Notiz wird als Quelltext gezeigt
note-editor = Notizeditor
paste-refused-size-mb-is-above = Einfügen abgelehnt: { $size } MB liegt über der Grenze von { $limit } MB
pasted = Eingefügt
the-paste-was-dropped-the-editor = Einfügen verworfen: der Editor hat den Fokus verloren
pasting-waiting-for-the-clipboard = Einfügen: warte auf die Zwischenablage…
the-clipboard-did-not-answer-pasted = Die Zwischenablage hat nicht geantwortet: als reiner Text eingefügt
that-undo-step-is-outside-this = Dieser Rückgängig-Schritt liegt außerhalb dieses eingebetteten Abschnitts: Öffne die Notiz, um ihn rückgängig zu machen

## crates/ui-egui/src/editor/wiki.rs

listing-files = Dateien werden aufgelistet …
listing-headings = Überschriften werden aufgelistet …

## crates/ui-egui/src/git_dialogs.rs

back-to-the-text = Zurück zur Textstelle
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

## crates/ui-egui/src/menu.rs

move-to-folder-2 = In Ordner verschieben …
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
n-replaced = { $n } ersetzt
n-replaced-more-remain = { $n } ersetzt, weitere sind übrig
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
no-text-layer-scanned-pdf-nothing = Keine Textebene (gescanntes PDF): nichts zu durchsuchen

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
cannot-start-the-renderer-error = Renderer kann nicht starten: { $error }
edit-drawing-source-ctrl-e = Quelltext der Zeichnung bearbeiten (Strg+E)
edit-externally = Extern bearbeiten
empty-excalidraw-drawing = Leere Excalidraw-Zeichnung
rendering-failed-unexpectedly = Darstellung unerwartet fehlgeschlagen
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
main-board = Hauptansicht
open-in-new-window = In neuem Fenster öffnen
rendered-as-name = Dargestellt als { $name }
show-in-source = Im Quelltext zeigen
updating-preview = Vorschau wird aktualisiert …

## crates/ui-egui/src/preview/md/d2_files.rs

the-workspace-folders-have-no-such = die Arbeitsbereichsordner haben keine solche Datei, oder sie ist größer als 1 MB

## crates/ui-egui/src/preview/md/d2_limits.rs

a-formula-in-the-diagram-is = eine Formel im Diagramm ist zu tief verschachtelt
a-text-in-the-diagram-has = ein Text im Diagramm hat zu viele ineinander liegende Zitate oder Listen
a-text-in-the-diagram-is = ein Text im Diagramm ist länger als 8 kB, 1000 Zeilen oder 20000 Tabellenzellen
a-text-with-variables-cannot-itself = ein Text mit Variablen kann nicht selbst in einer Variable stehen
a-text-with-variables-in-an = ein Text mit Variablen in einer importierten Datei kann nicht zu mehreren Formen oder Verbindungen gehören
the-diagram-has-too-many-or = das Diagramm hat zu viele oder zu lange Namen
the-diagram-is-nested-too-deeply = das Diagramm ist zu tief verschachtelt
the-texts-and-tables-in-the = die Texte und Tabellen im Diagramm sind zusammen länger als 32 kB

## crates/ui-egui/src/preview/md/d2_picture.rs

drawing-it-takes-too-long = das Zeichnen dauert zu lange
only-one-board-is-shown-without = Nur eine Ansicht ist zu sehen, ohne die Animation: { $error }
the-boards-change-without-a-transition = Die Ansichten wechseln ohne Übergang: { $error }
there-is-nothing-to-draw = es gibt nichts zu zeichnen

## crates/ui-egui/src/preview/md/d2_render.rs

a-diagram-can-import-64-files = ein Diagramm kann höchstens 64 Dateien importieren
the-imported-files-are-larger-than = die importierten Dateien sind zusammen größer als 1 MB
there-is-no-theme-id = es gibt kein Farbschema { $id }

## crates/ui-egui/src/preview/md/d2_scene.rs

the-diagram-is-too-large = das Diagramm ist zu groß

## crates/ui-egui/src/preview/md/diagram.rs

diagram = Diagramm

## crates/ui-egui/src/preview/md/layout.rs

embed-cycle = (Einbettungsschleife)
excalidraw-drawing-could-not-be-rendered = Excalidraw-Zeichnung konnte nicht dargestellt werden: { $error }
footnote-name = Fußnote { $name }

## crates/ui-egui/src/preview/md/mermaid.rs

mermaid-is-not-built-in-cargo = Mermaid ist nicht eingebaut (Cargo-Feature `mermaid`)
d2-is-not-built-in-cargo = D2 ist nicht eingebaut (Cargo-Feature `d2`)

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
id-missing = { $id } (fehlt)
jump-to-heading = Zu { $heading } springen
low-contrast-ratio-1 = geringer Kontrast ({ $ratio }:1)
matches-no-note-name = passt zu keinem Notiznamen
matches-nothing = trifft nichts
move-name-down = { $name } nach unten verschieben
move-name-up = { $name } nach oben verschieben
ms-ms-to-load = {" "}(lädt in { $ms } ms)
no-dictionary-found-in-these-folders = Kein Wörterbuch in diesen Ordnern gefunden.
no-dictionary-used-from-this-folder = aus diesem Ordner wird kein Wörterbuch verwendet
no-matching-command = Kein passender Befehl
none-in-the-snippets-folder = keine im Snippet-Ordner
not-usable-error = {" "}(nicht nutzbar: { $error })
open-the-folder-with-your-snippet = Den Ordner mit deinen Snippet-Dateien im Dateimanager öffnen
open-the-folder-with-your-theme = Den Ordner mit deinen Farbschema-Dateien im Dateimanager öffnen
press-keys-to-find-their-command = Tasten drücken, um ihren Befehl zu finden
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

has-a-note = , hat eine Notiz
next-month-page-down = Nächster Monat (Bild ab)
previous-month-page-up = Vorheriger Monat (Bild auf)
today = Heute

## crates/ui-egui/src/sidebar/files.rs

adds-this-folder-to-the-workspace = Fügt diesen Ordner als eigenen Stammordner zum Arbeitsbereich hinzu
renames-it-in-the-workspace-only = Benennt nur im Arbeitsbereich um, nicht auf der Festplatte
move-down = Nach unten
move-up = Nach oben
add-folder = Ordner hinzufügen
add-folder-to-workspace-2 = Ordner zum Arbeitsbereich hinzufügen
ascending = Aufsteigend
can-t-read-folder-error = Ordner kann nicht gelesen werden: { $error }
collapse-all = Alle einklappen
collapse-all-folders-in-the-file = Alle Ordner im Dateibaum einklappen
copied-n-items-paste-them-into =
{ $n ->
[one] { $n } Element kopiert: füge es in einen Ordner des Dateibaums ein
*[other] { $n } Elemente kopiert: füge sie in einen Ordner des Dateibaums ein
}
copy-n-items =
{ $n ->
[one] { $n } Element kopieren
*[other] { $n } Elemente kopieren
}
move-n-items-to-trash =
{ $n ->
[one] { $n } Element in den Papierkorb
*[other] { $n } Elemente in den Papierkorb
}
nothing-to-paste-copy-files-or = Nichts zum Einfügen: kopiere zuerst Dateien oder Ordner im Dateibaum
could-not-drag-name-out-error = { $name } konnte nicht herausgezogen werden: { $error }
date-created = Erstellungsdatum
date-modified = Änderungsdatum
descending = Absteigend
dragging-out-of-the-window-is = Herausziehen aus dem Fenster wird hier nicht unterstützt: im Menü des Eintrags „Als Datei kopieren“ wählen und im Dateimanager einfügen
empty = (leer)
no-folders-in-this-workspace-yet = Noch keine Ordner in diesem Arbeitsbereich.
order = Reihenfolge
reveal-active-note = Aktive Notiz zeigen
show-only-this-folder = Nur diesen Ordner zeigen
hide-from-tree-and-quick-open = Im Dateibaum und Schnellöffnen ausblenden; Links funktionieren weiter
left-out-of-the-tree-the = Aus Dateibaum, Index, Links und Suche ausgelassen
cannot-exclude-pattern-add-a-pattern = { $pattern } lässt sich nicht ausschließen: Muster unter Einstellungen > Ausschlussmuster eintragen
cannot-hide-pattern-add-a-pattern-2 = { $pattern } lässt sich nicht ausblenden: Muster unter Einstellungen > Ausgeblendete Ordner eintragen
excluded-pattern-settings-exclude-patterns = Ausgeschlossen: { $pattern } (Einstellungen > Ausschlussmuster)
hidden-pattern-settings-hidden-folders = Ausgeblendet: { $pattern } (Einstellungen > Ausgeblendete Ordner)
hide-button = Schaltfläche ausblenden
hide-sidebar = Seitenleiste ausblenden
show-sidebar = Seitenleiste einblenden
show-the-whole-tree-esc = Ganzen Baum zeigen (Esc)
show-only-these-n-folders = Nur diese { $n } Ordner zeigen
ctrl-click-folders-to-pick-them = Ordner mit Strg+Klick auswählen
stop-showing-this-folder = Diesen Ordner nicht mehr zeigen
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
delete-the-untracked-folder-name-ignored = Den unversionierten Ordner { $name } löschen? Ignorierte Dateien darin bleiben.
delete-this-untracked-file-a-copy = Diese unversionierte Datei löschen (eine Kopie bleibt)
delete-this-untracked-folder-a-copy = Diesen unversionierten Ordner löschen (eine Kopie bleibt)
bring-back-the-deleted-file = Gelöschte Datei zurückholen
bring-back-the-deleted-file-name = Die gelöschte Datei { $name } zurückholen? Sie kehrt zur zuletzt vorgemerkten oder committeten Version zurück.
bring-back = Zurückholen
bring-back-deleted-file = Gelöschte Datei zurückholen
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
change-the-last-commit-git-commit = Den letzten Commit ändern (git commit --amend)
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

link-to-name = Link zu { $name }
no-note-with-this-name-in = Keine Notiz mit diesem Namen im Arbeitsbereich

## crates/ui-egui/src/sidebar/mod.rs

changes-commit-push-and-pull = Änderungen, Commit, Push und Pull
file-tree = Dateibaum
file-tree-n = Dateibaum { $n }
find-a-typst-symbol = Ein Typst-Symbol finden
headings-of-the-open-note = Überschriften der offenen Notiz
links-and-backlinks-of-the-open = Links und Rückverweise der offenen Notiz
tags-of-the-workspace-and-their = Tags des Arbeitsbereichs und ihre Notizanzahl
month-grid-and-daily-notes = Monatsraster und Tagesnotizen
more-views = Weitere Ansichten
outline = Gliederung
panels-of-your-plugins = Bereiche deiner Plugins
search = Suche
symbols = Symbole
tags = Tags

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
click-to-turn-off = Klicken zum Ausschalten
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
git-not-found-install-it-for = git nicht gefunden: installiere es für Branch und Dateistatus
this-file-changed-on-disk = Diese Datei wurde auf der Festplatte geändert
this-file-was-deleted-on-disk = Diese Datei wurde auf der Festplatte gelöscht
try-saving-again = Erneut speichern
upstream-upstream-sync = Upstream: { $upstream } ({ $sync })
working-tree-clean = Arbeitsverzeichnis sauber
workspace-name-switch-or-manage-workspaces = Arbeitsbereich „{ $name }“: Arbeitsbereiche wechseln oder verwalten
write-the-file-again-from-my = Die Datei erneut aus meiner Version schreiben
keep-my-version-undo-shows-the = Meine Version behalten; Rückgängig zeigt die auf der Festplatte
typst-errors-click-to-go-to = Typst-Fehler: Klick führt zum ersten
take-the-version-on-disk-undo = Die Version von der Festplatte nehmen; Rückgängig holt meine zurück
recent-messages = Letzte Meldungen
no-messages-yet-2 = Noch keine Meldungen.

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
click-to-view = Klicken zum Ansehen
close-all = Alle schließen
close-others = Andere schließen
editor-and-preview-side-by-side = Editor und Vorschau nebeneinander
editor-with-the-markdown-rendered-outside = Editor mit dargestelltem Markdown (außer in der Zeile der Schreibmarke)
empty-note-start-typing = Leere Notiz (einfach lostippen)
forward = Vorwärts
left-half = Linke Hälfte
live = Live
mode = Modus
new-note-2 = Neue Notiz …
new-tab-click-to-use-it = Neuer Tab: Klicken zum Verwenden
open-in-system-browser = Im Systembrowser öffnen
open-tabs = Offene Tabs
recent-notes = Zuletzt geöffnete Notizen
right-half = Rechte Hälfte
split = Geteilt
split-divider = Trennlinie
start-typing-to-begin-an-untitled = Tippe los, um eine unbenannte Notiz zu beginnen.
sync = Sync
sync-scrolling = Synchrones Scrollen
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

## crates/ui-egui/src/typst_ui/ide.rs

defined-in-name = Definiert in { $name }
name-is-part-of-typst-s = { $name } gehört zur Standardbibliothek von Typst
no-definition-found = Keine Definition gefunden
opening-path = { $path } wird geöffnet …
path-is-outside-the-workspace = { $path } liegt außerhalb des Arbeitsbereichs

## crates/ui-egui/src/typst_ui/preview.rs

that-text-comes-from-name = Dieser Text stammt aus { $name }
cannot-open-the-save-dialog = Der Speichern-Dialog kann nicht geöffnet werden
compile-failed-n-errors =
    { $n ->
        [one] Kompilieren fehlgeschlagen: { $n } Fehler
       *[other] Kompilieren fehlgeschlagen: { $n } Fehler
    }
compiling = wird kompiliert …
compiled-in-ms-ms = Kompiliert in { $ms } ms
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
insert-as = Einfügen als:
inserts = Fügt α ein
inserts-alpha = Fügt alpha ein
inserts-sym-alpha = Fügt #sym.alpha ein
alpha-in-math-sym-alpha-elsewhere = alpha in Mathe, sonst #sym.alpha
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
only-n-pages-load-at-a = Es laden nur { $n } Seiten gleichzeitig
the-browser-could-not-start = Der Browser konnte nicht starten
the-browser-is-iron-sheets-itself = Der Browser ist iron-sheets selbst, gestartet mit --webview-helper (IRON_SHEETS_WEBVIEW nennt ein anderes Hilfsprogramm). Er braucht WebKitGTK 4.1 unter Linux und die WebView2-Laufzeit unter Windows.
the-page-is-shown-in-a = Die Seite wird in einem eigenen Browserfenster gezeigt.
this-page-stopped-working = Diese Seite wurde unerwartet beendet
type-a-web-address-and-press = Gib eine Webadresse ein und drücke die Eingabetaste. Die Seite öffnet sich in einem eigenen Fenster.
web-address = Webadresse
web-page = Webseite

## crates/ui-egui/src/webtab_win.rs

browser-error = Browser: { $error }
it-needs-the-webview2-runtime-part = Er braucht die WebView2-Laufzeit (Teil von Windows 11 und Edge).
this-page-shows-in-the-main = Diese Seite wird im Hauptfenster gezeigt
type-a-web-address-and-press-2 = Gib eine Webadresse ein und drücke die Eingabetaste.

## crates/ui-egui/src/settings.rs (display of core values)

default = Standard

## crates/ui-egui/src/sidebar/tags.rs

no-tags-in-this-workspace-yet = Noch keine Tags in diesem Arbeitsbereich.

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
built-in-fast-or-typst-pages = Eingebaut (schnell) oder Typst (Seiten wie beim PDF-Export)
markdown-preview-engine = Markdown-Vorschau
scroll-space-above-the-first-line-2 = Scrollbarer Platz über der ersten Zeile als Anteil der Ansichtshöhe (0 = aus)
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
not-in-the-file-because-they = Nicht in der Datei, weil sie nicht geladen sind: { $names }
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
export-cancelled-after-n-of-m = Export nach { $n } von { $m } Dateien abgebrochen
export-failed-after-n-of-m = Export nach { $n } von { $m } Dateien fehlgeschlagen: { $error }
cancel-export = Export abbrechen
stopping-the-export = Export wird abgebrochen...
exported-n-pictures-not-found-first =
    { $n ->
        [one] Exportiert, { $n } Bild nicht gefunden ({ $name }): { $path }
       *[other] Exportiert, { $n } Bilder nicht gefunden (zuerst: { $name }): { $path }
    }
this-page-cannot-be-drawn = Diese Seite kann nicht gezeichnet werden
the-text-of-this-page-cannot = Der Text dieser Seite kann nicht gelesen werden
export-stopped-the-note-has-compile = Export angehalten: die Notiz hat Kompilierfehler (siehe Vorschau)
back-alt-left = Zurück (Alt+Links)
forward-alt-right = Vorwärts (Alt+Rechts)
hides-n-files-or-folders =
    { $n ->
        [one] verbirgt { $n } Datei oder Ordner
       *[other] verbirgt { $n } Dateien oder Ordner
    }

## crates/app-core/src/command/mod.rs, settings_model.rs (view mode, new tab)

no-note-to-open-yet = Noch keine Notiz zum Öffnen
open-random-note = Zufällige Notiz öffnen
a-row-in-an-empty-tab = Eine Zeile im leeren Tab und ein Eintrag in der Befehlspalette
how-many-recently-opened-notes-an = Wie viele zuletzt geöffnete Notizen ein leerer Tab auflistet; 0 blendet die Liste aus
recent-notes-in-an-empty-tab = Zuletzt geöffnete Notizen im leeren Tab
cycling-skips-hidden-view-modes = Wechseln überspringt ausgeblendete Ansichtsmodi
cycle-view-mode-skips-modes-whose = „Ansichtsmodus wechseln“ überspringt Modi mit ausgeblendeter Schaltfläche
show-open-random-note = „Zufällige Notiz öffnen“ anzeigen
view-for-untitled-notes = Ansicht für unbenannte Notizen
view-for-new-untitled-notes-while = Ansicht für neue unbenannte Notizen, solange der Standard Vorschau ist
index-busy-try-again = Der Index ist noch beschäftigt: bitte erneut versuchen

## crates/app-core/src/update.rs, crates/ui-egui/src/update.rs (updater)

automatic-updates = Automatische Updates
check-and-notify = Suchen und benachrichtigen
download-and-install-automatically = Automatisch herunterladen und installieren
check-github-for-a-new-release = Einmal am Tag auf GitHub nach einer neuen Version suchen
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
colour-of-your-caret-and-name = Farbe deines Cursors und Namens in geteilten Notizen; leer = für dich gewählt
off-other-people-s-carets-do = Aus: die Cursor der anderen sind nicht animiert
your-caret-colour = Deine Cursorfarbe
a-shared-folder = ein freigegebener Ordner
a-shared-note = eine freigegebene Notiz
name-kind-joining-connects-to-its = { $name } ({ $kind }). Beitreten verbindet dich mit dem Host und teilt ihm deine IP-Adresse mit.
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
hosting-folder = Teilt Ordner
join-a-share = Einer Freigabe beitreten
joined-folder = Ordner beigetreten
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
details = Details
nothing-is-shared = Nichts geteilt
share = Teilen
share-folder-2 = Ordner teilen
share-this-note = Diese Notiz teilen
show-name-s-caret = Den Cursor von { $name } zeigen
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
could-not-unregister-iron-sheets-links = iron-sheets-Links konnten nicht abgemeldet werden: { $error }
failed-error = Fehlgeschlagen: { $error }
iron-sheets-links-are-no-longer = iron-sheets-Links sind nicht mehr registriert
not-registered = Nicht registriert
registered-for-another-program-program = Für ein anderes Programm registriert: { $program }
registered-iron-sheets-links-open-in = Registriert: iron-sheets-Links öffnen sich in diesem Programm
unregister = Abmelden
registered-for-another-program-program-2 = für ein anderes Programm registriert: { $program }
the-program-file-is-gone = die Programmdatei fehlt
xdg-mime-not-found = xdg-mime nicht gefunden
restart-iron-sheets = iron sheets neu starten
cannot-restart-error = Neustart nicht möglich: { $error }
cannot-restart-the-program-file-is = Neustart nicht möglich: die Programmdatei fehlt
it-does-not-start-with-iron = er beginnt nicht mit iron-sheets://open?
it-is-not-correctly-encoded = er ist nicht richtig kodiert
it-is-a-join-link-without = er ist ein Beitritts-Link ohne Ticket
it-names-no-file-path = er nennt keine Datei (path=)
it-names-no-workspace-folder-root = er nennt keinen Arbeitsbereichsordner (root=)
its-line-is-not-a-number = seine Zeile ist keine Zahl ab 1
its-path-leaves-the-workspace-folder = sein Pfad verlässt den Arbeitsbereichsordner
no-home-folder = kein Home-Ordner
not-supported-on-this-system = auf diesem System nicht unterstützt
path-is-not-in-a-workspace = { $path } liegt in keinem Arbeitsbereichsordner
the-link-needs-a-workspace-folder = Der Link braucht einen Arbeitsbereichsordner namens { $root }: füge ihn hinzu und öffne den Link dann erneut
the-worker-stopped = der Hintergrundprozess wurde beendet
this-link-joins-a-live-share = Dieser Link tritt einer Live-Freigabe bei: dieser Build von iron sheets hat keine Live-Freigabe
copy-iron-sheets-link = iron-sheets-Link kopieren
custom = Eigene
custom-search-address = {"    "}Eigene Suchadresse
iron-sheets-links = iron-sheets-Links
let-the-system-open-iron-sheets = Das System iron-sheets://-Links in diesem Programm öffnen lassen
register-iron-sheets-links = iron-sheets-Links registrieren
search-engine = Suchmaschine
for-custom-s-stands-for-the = Für „Eigene“: %s steht für die Suchwörter, z. B. https://example.org/search?q=%s
searches-address-bar-text-in-a = Sucht Text aus der Adresszeile eines Browser-Tabs, der keine Webadresse ist
set-a-search-address-with-s = Lege unter Einstellungen, Allgemein eine Suchadresse mit %s für die Suchwörter fest
your-git-version-is-old-update = Dein git { $version } ist alt; aktualisiere es selbst, falls Probleme auftreten.
the-link-names-a-heading-and = Der Link nennt eine Überschrift und eine Zeile: er öffnet bei der Überschrift
the-program-s-path-cannot-be = der Pfad des Programms lässt sich nicht in einen Desktop-Eintrag schreiben

## crates/app-core/src/command/mod.rs, view.rs (Help menu)

regex-help = Hilfe zu regulären Ausdrücken

## crates/app-core/src/settings_model.rs (deleted notes)

keep-the-tab-of-a-deleted = Tab einer gelöschten Notiz behalten
a-deleted-note-s-tab-stays = Der Tab einer gelöschten Notiz bleibt offen und zeigt die Neuer-Tab-Seite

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
also-draw-other-people-s-carets = Die Cursor der anderen auch in der Markdown-Vorschau zeichnen
delete-the-copy = Kopie löschen
keep-the-copy = Kopie behalten
show-other-people-s-carets-in = Textcursor der anderen in der Vorschau zeigen
mark-other-people-s-carets-on = Textcursor der anderen auf der Bildlaufleiste markieren
mark-other-people-s-carets-on-2 = Die Cursor der anderen auf der Bildlaufleiste des Editors markieren
what-happens-to-your-copy-when = Was mit deiner Kopie geschieht, wenn jemand das Teilen mit dir beendet
when-a-host-stops-sharing = Wenn ein Host das Teilen beendet
copy-a-join-link-iron-sheets = Einen Beitrittslink kopieren (iron-sheets://join)
copy-link = Link kopieren
follow = Folgen
ticket-or-iron-sheets-join-link = Ticket oder iron-sheets://join-Link
link-copied-opening-it-offers-to = Link kopiert: wer ihn öffnet, kann der Freigabe beitreten
open-the-note-name-is-on = Die Notiz öffnen, in der { $name } ist, und mit { $name } scrollen
or-scroll-yourself-or-press-esc = Oder selbst scrollen oder Esc drücken
password = Passwort
password-optional = Passwort (optional)
password-protected = Passwortgeschützt
share-this-folder-live = Diesen Ordner live teilen
share-this-note-live = Diese Notiz live teilen
stop-following = Nicht mehr folgen
host-stopped-sharing = Host teilt nicht mehr
password-for-the-next-share-send = Passwort für die nächste Freigabe; schicke es getrennt vom Ticket
share-2 = Teilen...
share-notes-live-join-shares-follow = Notizen live teilen, Freigaben beitreten, anderen folgen
click-scroll-or-press-esc-to = Klicken, scrollen oder Esc drücken, um nicht mehr zu folgen
following-name = Du folgst { $name }
stopped-following-could-not-open-file = Folgen beendet: { $file } ließ sich nicht öffnen
the-password-needs-at-least-n = das Passwort braucht mindestens { $n } Zeichen
## crates/app-core/src/change_history.rs

in-a-shared-note-you-can = In einer geteilten Notiz kannst du nur deine eigenen Änderungen rückgängig machen und zurücknehmen, was der Host davon rückgängig gemacht hat
later-changes-by-others-touched-the = Spätere Änderungen anderer betreffen denselben Text: Rückgängig geht nur zusammen mit ihren
who-undid-name-s-change = { $who } hat die Änderung von { $name } rückgängig gemacht
who-undid-changes-by-names = { $who } hat Änderungen von { $names } rückgängig gemacht
who-undid-your-change = { $who } hat deine Änderung rückgängig gemacht
you-undid-name-s-change = Du hast die Änderung von { $name } rückgängig gemacht
you-undid-changes-by-names = Du hast Änderungen von { $names } rückgängig gemacht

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
deletes-stored-undo-histories-open-notes = Löscht gespeicherte Verläufe, die Rückgängig-Schritte offener Notizen und die Dateiänderungen
keep-undo-history-after-closing = Rückgängig-Verlauf nach dem Schließen behalten
undo-works-after-a-restart-unless-2 = Rückgängig geht auch nach einem Neustart, wenn kein anderes Programm die Notiz änderte; aus löscht ihn
from-is-now-to-another-program = { $from } ist jetzt { $to }: von einem anderen Programm umbenannt oder verschoben
restored-n-items-from-the-trash =
    { $n ->
        [one] { $n } Element aus dem Papierkorb wiederhergestellt
       *[other] { $n } Elemente aus dem Papierkorb wiederhergestellt
    }

## crates/ui-egui/src/sidebar/history.rs

changes-by = Änderungen von
everyone = Allen
keeps-all-later-edits = Behält alle späteren Änderungen
someone-else-s-step-only-the = Schritt einer anderen Person: nur der Host oder die Person selbst kann ihn rückgängig machen
undo-name-s-last-change = Letzte Änderung von { $name } rückgängig machen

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
restore-the-note-to-this-step = Die Notiz auf diesen Schritt zurücksetzen (als eine neue Änderung)
restore-from-trash = Aus dem Papierkorb wiederherstellen
restore-this-version = Diese Fassung wiederherstellen
restored-name = { $name } wiederhergestellt
restoring-from-the-trash = Wird aus dem Papierkorb wiederhergestellt…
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
a-program-is-still-running-in-2 = In einem Terminal läuft noch ein Programm. Wenn du diese Tabs schließt, wird es beendet.

## crates/ui-egui/src/terminal.rs

could-not-start-the-shell = Die Shell konnte nicht gestartet werden
or-press-enter = oder Enter drücken
restart = Neu starten
settings-extensions-terminal-shell-picks-another = Einstellungen > Erweiterungen > Terminal-Shell wählt ein anderes Programm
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
no-messages-yet = Noch keine Nachrichten
pdf-page-page = PDF-Seite { $page }
removes-the-comment-for-everyone-its = Entfernt den Kommentar für alle (können die Person, die kommentiert hat, oder der Host)
reply = Antworten
reply-enter-sends = Antwort: Enter sendet
resolve = Erledigt
send = Senden
the-commented-text-is-not-here = (der kommentierte Text ist hier noch nicht angekommen)
## crates/ui-egui/src/pdf/mod.rs (collab)

everyone-in-the-share-who-has = Alle in der Freigabe, die dieses PDF haben, sehen es
open-graph-view = Graphansicht öffnen
graph-attachments-and-missing-notes = Graph: Anhänge und fehlende Notizen
graph-colour-by-tag = Graph: nach Tag färben
graph-colour-groups = Farbgruppen im Graph
graph-show-orphans = Graph: Waisen zeigen
graph-tag-gravity = Graph: Tag-Anziehung
graph-always-animate = Graph: immer animieren
graph-view-the-nodes-keep-drifting-2 = Graphansicht: die Knoten treiben ständig; aus: nur, solange sich das Layout setzt
graph-view = Graphansicht
graph-view-notes-outside-every-group = Graphansicht: Notizen außerhalb aller Gruppen bekommen eine Farbe nach dem ersten Tag
graph-view-linked-files-that-are-2 = Graphansicht: verlinkte Dateien, die keine Notizen sind, und fehlende Notizen
graph-view-notes-with-the-same = Graphansicht: Notizen mit demselben ersten Tag oder derselben Farbgruppe ziehen sich an
graph-view-notes-without-links = Graphansicht: Notizen ohne Links
graph-view-a-query-and-a = Graphansicht: eine Abfrage und eine Farbe pro Zeile, z. B. tag:project #f28e2b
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

## ux3: find in selection, setting reset, line spacing, virtual link colour, calendar week, folder tooltips, new-tab pick

calendar-also-find-daily-notes-in = Kalender: Tagesnotizen auch in Unterordnern des Tagesnotizen-Ordners finden
calendar-the-column-the-weeks-start-2 = Kalender: mit welchem Tag die Wochen beginnen
calendar-language = {"    "}Sprache des Kalenders
calendar-language-of-the-month-and = Kalender: Sprache der Monats- und Wochentagsnamen
follow-the-calendar-language = Wie die Sprache des Kalenders
new-tab-buttons = Schaltflächen im neuen Tab
buttons-on-an-empty-tab-the = Schaltflächen in einem leeren Tab; Pfeile oder Ziehen ändern die Reihenfolge
add-a-button-search-the-palette = Schaltfläche hinzufügen: Befehle der Palette durchsuchen
on = Ein
current = Aktuell
open-settings-page = Einstellungen öffnen: { $page }
not-available-on-the-new-tab = auf der Seite „Neuer Tab“ nicht verfügbar
daily-notes-in-subfolders = {"    "}Tagesnotizen in Unterordnern
first-day-of-the-week = {"    "}Erster Tag der Woche
follow-the-app-language = Wie die App-Sprache
heading-line-spacing = {"    "}Zeilenabstand von Überschriften
hovering-a-folder-lists-the-notes = Beim Überfahren eines Ordners seine Notizen zeigen (die ersten 20)
line-height-as-a-multiple-of = Zeilenhöhe als Vielfaches der Schrift, im Editor und in der Vorschau
line-spacing = Zeilenabstand
list-line-spacing = {"    "}Zeilenabstand von Listen
row-height-inside-a-wrapped-line = Zeilenhöhe innerhalb einer umbrochenen Zeile (höchstens der Zeilenabstand)
rows-of-a-wrapped-line-are = Zeilen einer umbrochenen Zeile stehen so weit auseinander wie getrennte Zeilen
wrapped-line-spacing = {"    "}Zeilenabstand umbrochener Zeilen
wrapped-lines-use-the-same-spacing = {"    "}Umbrochene Zeilen mit gleichem Abstand
list-notes-in-folder-tooltips = Notizen im Ordner-Tooltip auflisten
monday = Montag
multiplies-the-line-spacing-on-bullet = Multipliziert den Zeilenabstand auf Zeilen von Aufzählungen, nummerierten Listen und Aufgabenlisten
multiplies-the-line-spacing-on-heading = Multipliziert den Zeilenabstand auf Überschriftenzeilen
new-tab-background-image = {"    "}Hintergrundbild im neuen Tab
new-tab-quote = {"    "}Zitat im neuen Tab
random-one-per-tab-a-chosen = Zufällig: eines pro Tab; ein gewähltes Zitat erscheint in jedem neuen Tab
random-one-per-tab-a-chosen-2 = Zufällig: eines pro Tab; ein gewähltes Bild erscheint in jedem neuen Tab
sunday = Sonntag
virtual-link-colour = Farbe virtueller Links
virtual-links-in-the-editor-and = Virtuelle Links im Editor und in der Vorschau; folgt der Linkfarbe, bis sie gesetzt ist
find-in-selection = In Auswahl suchen
open-a-new-tab-to-see = Öffnet einen neuen Tab, um die Neuer-Tab-Seite zu sehen
random = Zufällig
reset-to-default = Auf Standard zurücksetzen
no-notes-directly-in-this-folder = Keine Notizen direkt in diesem Ordner
git-author-name = {"    "}Git-Autorname
git-author-email = {"    "}Git-Autor-E-Mail
author-name-in-this-workspace = {"    "}Autorname in diesem Arbeitsbereich
author-email-in-this-workspace = {"    "}Autor-E-Mail in diesem Arbeitsbereich
repositories-in-the-git-panel = {"    "}Repositorys im Git-Bereich
look-for-repositories-only-in-these = {"    "}Repositorys nur in diesen Ordnern suchen
never-look-for-repositories-in-these = {"    "}In diesen Ordnern nie nach Repositorys suchen
git-name-on-commits-made-in-2 = Git: Name für Commits aus der App; leer = user.name von Git
git-email-on-commits-made-in-2 = Git: E-Mail für Commits aus der App; leer = user.email von Git
git-author-name-for-this-workspace = Git: Autorname nur für diesen Arbeitsbereich; leer = der oben
git-author-email-for-this-workspace = Git: Autor-E-Mail nur für diesen Arbeitsbereich; leer = die oben
git-untick-a-repository-to-hide-2 = Git: Haken entfernen, um ein Repository im Git-Bereich dieses Arbeitsbereichs auszublenden
git-use-only-repositories-in-these = Git: nur Repositorys in diesen Ordnern verwenden; leer = überall
git-ignore-repositories-in-these-folders = Git: Repositorys in diesen Ordnern ignorieren und nicht durchsuchen
no-repository-found-in-this-workspace = Kein Repository in diesem Arbeitsbereich gefunden.
turn-git-integration-on-to-see = Schalte die Git-Integration ein, um die Repositorys zu sehen.
commits-as-name-email = Commits als { $name } <{ $email }>
commits-as-name = Commits als { $name }
no-git-author-set = Kein Git-Autor gesetzt
every-repository-of-this-workspace-is = Alle Repositorys dieses Arbeitsbereichs sind ausgeblendet (Einstellungen, Erweiterungen, Git).
no-repository-in-the-folders-this = Kein Repository in den Ordnern, in denen dieser Arbeitsbereich sucht (Einstellungen, Erweiterungen, Git).
set-the-author-in-settings-extensions = Den Autor legst du in Einstellungen, Erweiterungen, Git fest
input = Eingabe
input-tick-events = Eingabe- und Tick-Ereignisse
network-domains = Netzwerk ({ $domains })
plugin-settings = Plugin-Einstellungen
theme-2 = Farbschema
theme-overrides = Farbschema-Überschreibungen
visual = visuell
visual-effects = visuelle Effekte

add = Hinzufügen
add-the-folders-names-to-the =
{ $n ->
[one] Den Ordner { $names } zum Arbeitsbereich hinzufügen?
*[other] Die Ordner { $names } zum Arbeitsbereich hinzufügen?
}
add-to-workspace = Zum Arbeitsbereich hinzufügen
copy-into-workspace = In den Arbeitsbereich kopieren
copy-names-into-folder-and-link =
{ $n ->
[one] { $names } nach { $folder } kopieren und verlinken oder die Originaldatei verlinken?
*[other] { $names } nach { $folder } kopieren und verlinken oder die Originaldateien verlinken?
}
link-the-original = Original verlinken
the-link-could-not-be-inserted = Der Link konnte nicht eingefügt werden
the-note-is-gone-or-read = Die Notiz fehlt oder ist schreibgeschützt: Link nicht eingefügt
ask-before-a-folder-dropped-on = Fragen, bevor ein auf das Fenster gezogener Ordner ein Arbeitsbereichsordner wird
confirm-before-adding-a-dropped-folder = Vor dem Hinzufügen eines hineingezogenen Ordners fragen
copy-into-the-attachment-location = In den Anhangsort kopieren
copy-them-to-the-attachment-location = An den Anhangsort kopieren, das Original verlinken oder jedes Mal fragen
files-dropped-into-a-note-from = Von außerhalb des Arbeitsbereichs in eine Notiz gezogene Dateien
link-the-original-file = Originaldatei verlinken
pulse-search-hits-when-jumping = Suchtreffer beim Springen aufblinken lassen
a-search-hit-you-jump-to-2 = Ein Suchtreffer, zu dem du springst, blinkt kurz auf
reveal-active-note-in-file-tree = Aktive Notiz im Dateibaum zeigen
reveal-the-opened-note-in-the = Geöffnete Notiz im Dateibaum zeigen
off-the-tree-stays-put-ctrl = Aus: der Dateibaum bleibt; Strg+Umschalt+R zeigt die Notiz bei Bedarf
editor-and-preview = Editor und Vorschau
highlight-the-target-of-a-hovered = Ziel eines Links unter dem Mauszeiger im Dateibaum hervorheben
outline-the-file-of-the-wiki-2 = Die Datei des Wiki-Links unter dem Mauszeiger umranden
the-preview-could-not-convert-this = Die Vorschau konnte diese Notiz nicht umwandeln: bearbeite sie, um es erneut zu versuchen

## crates/app-core/src/settings_model.rs, state.rs, command/mod.rs, crates/ui-egui/src/settings.rs, dialogs.rs (settings per workspace, export and import)

export-settings = Einstellungen exportieren...
import-settings = Einstellungen importieren...
export-settings-2 = Einstellungen exportieren
import-settings-2 = Einstellungen importieren
import-export = Import & Export
cannot-import-settings-error = Einstellungen können nicht importiert werden: { $error }
cannot-export-settings-error = Einstellungen können nicht exportiert werden: { $error }
no-native-file-dialog-available = Kein nativer Dateidialog verfügbar
replace-your-settings-with-an-exported = Deine Einstellungen durch eine exportierte Datei oder eine config.json ersetzen
settings-exported-to-path = Einstellungen exportiert nach { $path }
settings-imported = Einstellungen importiert
settings-imported-ignored-list = Einstellungen importiert; ignoriert: { $list }
save-your-settings-shortcuts-and-this = Deine Einstellungen, Tastenkürzel und die dieses Arbeitsbereichs in eine JSON-Datei schreiben
ignored-workspace-settings-list = Ignorierte Arbeitsbereich-Einstellungen: { $list }
all-workspaces = Alle Arbeitsbereiche
applies-to-all-workspaces = Gilt für alle Arbeitsbereiche
changes-apply-to = Änderungen gelten für:
follow-the-setting-for-all-workspaces = Wieder der Einstellung für alle Arbeitsbereiche folgen
set-for-this-workspace = Für diesen Arbeitsbereich gesetzt
this-workspace-name = Diesen Arbeitsbereich ({ $name })
use-the-value-for-all-workspaces = Wert für alle Arbeitsbereiche verwenden

## crates/app-core/src/command/mod.rs, crates/ui-egui/src/dock/, sidebar/trees.rs, collab.rs (file tree instances, live-share source)

open-another-file-tree = Weiteren Dateibaum öffnen
show-only-the-active-note-s = Im Dateibaum nur den Ordner der aktiven Notiz zeigen
shared-live-by-you-share = Von dir live geteilt: { $share }
shared-live-by-host-share = Live geteilt von { $host }: { $share }
joined-live-share-share = Beigetretene Live-Freigabe: { $share }
with-names = Mit { $names }
title-shared-live = { $title }, live geteilt
reading-the-notes = Notizen werden gelesen…

uninstall = Deinstallieren
uninstall-2 = Deinstallieren …
uninstall-plugin = Plugin deinstallieren
uninstall-name-its-folder-with-the = { $name } deinstallieren? Der Ordner mit den Daten, die das Plugin gespeichert hat, kommt in den Papierkorb.
replace-this-plugin-with-another-wasm = Dieses Plugin durch eine andere .wasm oder plugin.toml ersetzen
old-is-already-installed-replace-it = { $old } ist schon installiert. Durch { $new } ersetzen? Gespeicherte Daten und Berechtigungen bleiben erhalten.
confirm-before-replacing-a-plugin = Vor dem Ersetzen eines Plugins fragen
ask-when-a-plugin-you-install = Fragen, wenn ein Plugin, das du installierst, schon installiert ist
replace-plugin-name = Plugin { $name } ersetzen
replace-wasm = Ersetzen (.wasm)…
replaced-plugin-old-with-name = Plugin { $old } durch { $name } ersetzt
load-remote-content = Externe Inhalte laden?
only-http-and-https-content-can = Nur http- und https-Inhalte können geladen werden
open-url-nothing-from-host-is = { $url } öffnen? Von { $host } wird nichts geladen, bevor du es tust.
remote-content-in-folder-asks-again = Externe Inhalte in { $folder } fragen vor dem Öffnen wieder nach
remote-content-in-folder-opens-without = Externe Inhalte in { $folder } öffnen ohne Nachfrage (Einstellungen > Vorschau)
trust-this-folder-and-open = Diesem Ordner vertrauen und öffnen
trust-this-folder-and-load = Diesem Ordner vertrauen und laden
trust-this-workspace-and-load = Diesem Arbeitsbereich vertrauen und laden
trust-this-workspace-and-open = Diesem Arbeitsbereich vertrauen und öffnen
load-the-image-url-nothing-from = Das Bild { $url } laden? Von { $host } wird nichts geladen, bevor du es tust.
load-url-nothing-from-host-is = { $url } laden? Von { $host } wird nichts geladen, bevor du es tust.
open-url-in-the-browser-nothing = { $url } im Browser öffnen? Von { $host } wird nichts geladen, bevor du es tust.
remote-content-in-this-workspace-loads = Externe Inhalte in diesem Arbeitsbereich laden ohne Nachfrage (Einstellungen > Vorschau)
the-image-is-larger-than-20 = das Bild ist größer als 20 MB
the-server-answered-code = der Server antwortete mit { $code }
the-server-did-not-send-an = der Server hat kein Bild geschickt
the-server-redirects-to-an-address = der Server leitet auf eine Adresse ohne https um
the-server-redirects-to-an-address-2 = der Server leitet auf eine Adresse im lokalen Netzwerk um
notes-shared-by-others-always-ask = Von anderen geteilte Notizen fragen immer, bevor sie externe Inhalte laden
the-worker-crashed = der Hintergrundprozess ist abgestürzt
too-many-redirects = zu viele Weiterleitungen
cannot-load-the-image-error = Bild kann nicht geladen werden: { $error }
image-2 = Bild
loading-the-image-from-host = Bild von { $host } wird geladen
name-load-from-host = { $name } (von { $host } laden)
name-loading = { $name } (lädt)
name-retry = { $name } (erneut versuchen)
the-image-has-too-many-pixels = das Bild hat zu viele Pixel
embedded-pages-and-images-from-the = Eingebettete Seiten und Bilder aus dem Internet in Notizen dieser Ordner laden ohne Nachfrage
embedded-pages-iframes-videos-and-images = Eingebettete Seiten (iframes, Videos) und Bilder aus dem Internet laden ohne Nachfrage
trust-remote-content = Externen Inhalten vertrauen
trusted-folders = Vertrauenswürdige Ordner
load = Laden
open-in-browser = Im Browser öffnen
simplified-preview-no-scripts-styles-or = Vereinfachte Vorschau: keine Skripte, Stile oder externen Inhalte
too-large-for-the-simplified-preview = Zu groß für die vereinfachte Vorschau ({ $size } MB); öffne sie im Browser
kind-from-host-not-loaded = { $kind } von { $host }, nicht geladen
open-embedded-pages-here-without-asking = Eingebettete Seiten hier ohne Nachfrage öffnen
stop-trusting-remote-content = Externen Inhalten nicht mehr vertrauen
trust-remote-content-in-this-folder = Externen Inhalten in diesem Ordner vertrauen
folder-is-still-trusted-trust-remote = { $folder } bleibt vertrauenswürdig: „Externen Inhalten vertrauen“ oder ein übergeordneter Ordner vertraut ihm
no-text-in-this-page-source = Kein Text auf dieser Seite; die Quelltextansicht zeigt die Datei
the-preview-could-not-be-built = Die Vorschau konnte nicht erstellt werden; die Quelltextansicht zeigt die Datei
trusted-through-folder = Vertrauenswürdig über { $folder }

## UX pass: menus, context menus, dialogs, settings

clear-the-undo-history-of-all = Den Rückgängig-Verlauf aller offenen Notizen löschen? Das lässt sich nicht rückgängig machen.
keyboard-shortcuts = Tastenkürzel
open-readme = README öffnen
redo = Wiederholen
note-name-does-not-exist-create-2 = Die Notiz „{ $name }“ existiert nicht. { $file } in { $folder } anlegen?
hide-new-tab-images-and-quotes = {"    "}Bilder und Zitate im neuen Tab ausblenden
hide-the-caret-trail = {"    "}Spur der Schreibmarke ausblenden
hide-the-performance-overlay = {"    "}Leistungsanzeige ausblenden
ignore-colour-overrides-themes-and-snippets = {"    "}Eigene Farben, Farbschemata und Snippets ignorieren
math-typst = Mathe & Typst
palette-only = Nur in der Palette
use-default-fonts-and-sizes = {"    "}Standardschriften und -größen verwenden
delete-my-copy = Meine Kopie löschen
keep-my-copy = Meine Kopie behalten
keep-your-copy-of-the-folder = Deine Kopie des Ordners als eigene behalten oder löschen?
keep-your-copy-of-the-note = Deine Kopie der Notiz als eigene behalten oder löschen?
create-folder = Ordner anlegen
create-workspace = Arbeitsbereich anlegen
another-file-tree-in-a-new = Weiterer Dateibaum in neuem Fenster
main-area = Hauptbereich
main-window = Hauptfenster
move-to = Verschieben nach
right-sidebar = Rechte Seitenleiste
active-note = Aktive Notiz
check-for-updates-2 = Nach Updates suchen …
clear-undo-histories-2 = Rückgängig-Verläufe löschen …
command-palette-2 = Befehlspalette …
full-screen = Vollbild
import-export-settings = Einstellungen importieren / exportieren
leave-share = Freigabe verlassen
line-wrap = Zeilenumbruch
move-tab-to = Tab verschieben nach
new-folder-2 = Neuer Ordner …
next-pane = Nächster Bereich
next-view-mode = Nächster Ansichtsmodus
open-file-from-disk = Datei vom Datenträger öffnen …
open-note-2 = Notiz öffnen …
other-formats = Andere Formate …
pdf = PDF …
performance-overlay = Leistungsanzeige
previous-pane = Vorheriger Bereich
show-only-its-folder-in-the = Nur ihren Ordner im Dateibaum zeigen
undo-remove-folder-name = Entfernen von „{ $name }“ rückgängig machen
in-folder-2 = in { $folder }
bound = Belegt
changed-only = Nur geänderte
fixed-keys-n = Feste Tasten ({ $n })
key-action = { $key } – { $action }
more-n = Mehr ({ $n })
no-option-differs-from-its-default = Keine Option weicht vom Standard ab
options-n = Optionen ({ $n })
show-only-options-that-differ-from = Nur Optionen zeigen, die vom Standard abweichen
unbound-2 = Unbelegt
copy-as = Kopieren als
exclude-not-indexed-or-searched = Ausschließen (nicht indiziert oder durchsucht)
file-for-other-apps = Datei (für andere Programme)
hide-from-tree-still-indexed = Im Baum ausblenden (weiter indiziert)
in-this-workspace = In diesem Arbeitsbereich
iron-sheets-link = iron-sheets-Link
make-it-a-workspace-folder = Zum Ordner des Arbeitsbereichs machen
new-folder-here = Neuer Ordner hier …
new-note-here = Neue Notiz hier …
path = Pfad
remove-from-workspace-files-stay-on = Aus dem Arbeitsbereich entfernen (Dateien bleiben erhalten)
add-a-folder-with-your-notes = Füge einen Ordner mit deinen Notizen hinzu
start-an-untitled-note = Unbenannte Notiz beginnen
folder-folder = Ordner: { $folder }
in-folder-folder = Im Ordner: { $folder }
changed-settings = Geänderte Einstellungen
the-filter-searches-all-commands = Der Filter durchsucht alle Befehle
the-installation-stopped-unexpectedly = die Installation wurde unerwartet beendet

quick-search = Schnellsuche...
show-git = Git anzeigen
show-history = Verlauf anzeigen
show-plugins = Plugins anzeigen
text-copied = { $text } kopiert
copy-version = Version kopieren
iron-sheets-version-license-gpl-3-2 = iron sheets { $version }{"\u000A"}Lizenz: GPL-3.0-only.
third-party-licenses-file = Lizenzen von Drittanbietern: { $file }
command-is-not-available-here = { $command } ist hier nicht verfügbar
search-notes-for-text = Notizen nach „{ $text }“ durchsuchen
don-t-save = Nicht speichern
not-available = nicht verfügbar
open-to-the-right = Rechts öffnen
choose-folder = Ordner wählen …
daily-notes-folder-and-name-in = Ordner und Name der täglichen Notizen in den Einstellungen
untitled = Unbenannt
open-workspace-in-new-window = Arbeitsbereich in neuem Fenster öffnen …
switch-workspace-2 = Arbeitsbereich wechseln …
another-program-or-window-changed-these = Ein anderes Programm oder Fenster hat diese Notizen geändert. Deine Fassung vor dem Beenden unter einem anderen Namen speichern?
also-unsaved = Ebenfalls nicht gespeichert:
name-was-changed-elsewhere-or-cannot = { $name } wurde anderswo geändert oder lässt sich nicht speichern; „Speichern“ öffnet die Notiz.
switch-anyway = Trotzdem wechseln
the-folders-and-tabs-of-workspace = Die Ordner und Tabs des Arbeitsbereichs „{ $name }“ konnten nicht gespeichert werden. Beim Fortfahren gehen ihre letzten Änderungen verloren; deine Notizen bleiben unberührt.
cannot-keep-a-copy-and-start = Kopie behalten und leer beginnen ging nicht: { $error }. Die Datei des Arbeitsbereichs „{ $name }“ bleibt unverändert.
workspace-not-saved = Arbeitsbereich nicht gespeichert
start-empty-keep-a-copy = Leer beginnen, Kopie behalten
the-file-of-this-workspace-cannot = Die Datei dieses Arbeitsbereichs kann nicht gelesen werden. Die Tabs dieses Fensters werden nicht behalten.
the-file-of-workspace-name-cannot = Die Datei des Arbeitsbereichs „{ $name }“ kann nicht gelesen werden: { $error }. Sie bleibt unverändert.
try-again = Erneut versuchen
workspace-cannot-be-read = Arbeitsbereich nicht lesbar
name-not-read = { $name } (nicht gelesen)
these-notes-could-not-be-saved = Diese Notizen konnten nicht gespeichert werden. Vor dem Beenden woanders speichern?
open-its-tabs = Seine Tabs öffnen
open-workspace-name = Arbeitsbereich „{ $name }“ öffnen
opened-the-first-n-the-others = Die ersten { $n } geöffnet; die anderen werden beim nächsten Start angeboten
quit-anyway = Trotzdem beenden
the-other-window-of-this-workspace = Das andere Fenster dieses Arbeitsbereichs ist geschlossen. Seine Tabs können hier geöffnet werden.
these-untitled-notes-are-in-no = Diese unbenannten Notizen stehen in keiner gespeicherten Sitzung, etwa nach einem Absturz. Öffnen?
this-untitled-note-is-open-in = Diese unbenannte Notiz ist in einem anderen Fenster offen
this-window-leaves-untitled-notes-in = Dieses Fenster lässt unbenannte Notizen in zuvor gezeigten Arbeitsbereichen zurück. Sie bleiben auf der Platte und werden beim nächsten Start angeboten.
untitled-notes-found = Unbenannte Notizen gefunden
untitled-notes-in-other-workspaces = Unbenannte Notizen in anderen Arbeitsbereichen
name-is-open-in-another-window = { $name } ist in einem anderen Fenster offen und wurde hier ausgelassen
the-untitled-notes-of-this-window = Die unbenannten Notizen dieses Fensters werden nicht behalten. Vor dem Beenden speichern?
the-workspace-is-open-in-another = Der Arbeitsbereich ist in einem anderen Fenster offen; schließe zuerst jenes Fenster
ask-at-the-next-start = Beim nächsten Start fragen
cannot-open-a-new-window-error = Neues Fenster kann nicht geöffnet werden: { $error }
n-app-starts =
    { $n ->
        [one] { $n } Programmstart
       *[other] { $n } Programmstarts
    }
n-days =
    { $n ->
        [one] { $n } Tag
       *[other] { $n } Tagen
    }
these-untitled-notes-were-not-opened = Diese unbenannten Notizen wurden seit { $time } nicht geöffnet oder geändert. In den Papierkorb verschieben?
this-workspace-is-also-open-in = Dieser Arbeitsbereich ist auch in einem anderen Fenster offen. Die Tabs dieses Fensters werden nicht behalten.
unused-untitled-notes = Ungenutzte unbenannte Notizen
current-2 = aktuell
enter-open-esc-close = Eingabe: öffnen  |  Esc: schließen
enter-switch-ctrl-enter-new-window = Eingabe: wechseln  |  Strg+Eingabe: neues Fenster  |  Esc: schließen
open-a-workspace-in-a-new = Arbeitsbereich in neuem Fenster öffnen …
switch-to-a-workspace = Zu einem Arbeitsbereich wechseln …
the-file-was-changed-by-another = die Datei wurde von einem anderen Programm geändert
app-starts = Programmstarts
ask-about-unused-untitled-notes-after = Ungenutzte unbenannte Notizen melden nach
count-app-starts-or-days-since = Programmstarts oder Tage seit der letzten Nutzung einer unbenannten Notiz zählen
counted-in = {"    "}Gezählt in
days = Tage
offers-to-move-untitled-notes-to = Bietet an, unbenannte Notizen, die so lange nicht geöffnet oder geändert wurden, in den Papierkorb zu verschieben; 0 = nie
select-folder = Ordner auswählen
unsaved-changes = Nicht gespeicherte Änderungen
name-second-window = { $name } (zweites Fenster)
copy-note-as-rich-text = Notiz formatiert kopieren
the-file-is-damaged-error = Die Datei ist beschädigt: { $error }
the-file-is-password-protected = Die Datei ist mit einem Passwort geschützt
the-file-is-too-large-to = Die Datei ist zu groß, um sie hier anzuzeigen
copied = Kopiert
copied-without-formatting-error = Ohne Formatierung kopiert: { $error }
copying-with-formatting-and-images = Kopiere mit Formatierung und Bildern …
n-sheets =
    { $n ->
        [one] { $n } Tabellenblatt
       *[other] { $n } Tabellenblätter
    }
spreadsheet = Tabelle
this-sheet-is-empty = Dieses Blatt ist leer
too-many-cells-the-rest-is = Zu viele Zellen: der Rest wird nicht angezeigt
the-selection-is-too-large-to = Die Auswahl ist zu groß zum Kopieren
nothing-to-copy-the-note-is = Nichts zu kopieren: die Notiz ist leer
copied-n-pictures-left-out =
    { $n ->
        [one] Kopiert, { $n } Bild ausgelassen
       *[other] Kopiert, { $n } Bilder ausgelassen
    }

## crates/app-core/src/collab/session/blobs.rs

not-a-plain-svg-image-scripts-2 = kein einfaches SVG-Bild (Skripte, Verweise nach außen und Tags mit Hunderten Attributen werden abgelehnt)
not-an-image-or-a-pdf = weder ein Bild noch ein PDF
the-content-does-not-match-the = der Inhalt passt nicht zum Dateityp
too-large = zu groß
too-many-files = zu viele Dateien

## crates/app-core/src/command/clash.rs

cannot-replace-name-error = { $name } kann nicht ersetzt werden: { $error }
decide-for-each-one = Einzeln entscheiden
folders-are-never-replaced = Ordner werden nie ersetzt
it-has-unsaved-changes-save-or = die Datei hat nicht gespeicherte Änderungen, zuerst speichern oder schließen
keep-both = Beide behalten
n-names-already-exist-in-folder =
    { $n ->
        [one] { $n } Name ist in { $folder } schon vorhanden.
       *[other] { $n } Namen sind in { $folder } schon vorhanden.
    }
name-already-exists = Name schon vorhanden
name-already-exists-in-folder = „{ $name }“ ist in { $folder } schon vorhanden.
replace-moves-the-old-file-to = Ersetzen verschiebt die alte Datei in den Papierkorb.
opening-the-file-manager = Dateimanager wird geöffnet...
dropped-or-pasted-name-already-exists = Name beim Ablegen oder Einfügen schon vorhanden
keep-both-adds-a-number-replace = „Beide behalten“ hängt eine Zahl an, „Ersetzen“ verschiebt die alte Datei in den Papierkorb; Ordner werden nie ersetzt
n-images-and-pdfs =
    { $n ->
        [one] { $n } Bild oder PDF
       *[other] { $n } Bilder und PDFs
    }
opening-the-system-dialog = Systemdialog wird geöffnet...

## live share: files

name-n-files-you-changed-stay =
    { $n ->
        [one] { $name }: { $n } hier geänderte Datei bleibt in { $path }
       *[other] { $name }: { $n } hier geänderte Dateien bleiben in { $path }
    }
name-is-not-in-the-file = { $name } steht nicht in der Dateiliste: ein geteilter Ordner dieses Namens wurde früher entfernt
the-host-sends-files-faster-than = der Host sendet Dateien schneller, als dieser Computer sie speichern kann
you-changed-this-file-so-the = die Datei wurde hier geändert, die Fassung des Hosts wird nicht übernommen
sharing-a-folder-also-sends-the = Beim Teilen eines Ordners werden auch die Bilder und PDFs darin und in Unterordnern gesendet
it-is-shared-live-stop-sharing = es wird gerade live geteilt, zuerst die Freigabe beenden
too-large-for-this-clipboard = zu groß für diese Zwischenablage
the-clipboard-thread-stopped = die Zwischenablage antwortet nicht mehr
the-clipboard-cannot-be-read = die Zwischenablage lässt sich nicht lesen

## crates/ui-egui/src/dock/area.rs

title-not-saved-any-more = { $title }, wird nicht mehr gespeichert
too-large-to-draw-as-a = Zu groß zum Zeichnen; die Quellansicht zeigt die Datei
empty-diagram-write-for-example-a = Leeres Diagramm. Zum Beispiel: a -> b
too-many-connections-from-lists = zu viele Verbindungen aus Listen
the-map-of-a-grid-does = die Karte eines Rasters passt nicht: { $name }
the-maps-of-all-layouts-together = die Karten aller Layouts zusammen sind zu groß
the-text-holds-signs-that-only = der Text enthält Zeichen, die nur iron sheets schreibt
a-list-has-to-be-a = eine Liste muss ein ganzes Ende einer Verbindung sein
what-not-in-the-built-in = { $what }: nicht im eingebauten D2 (neu in D2 0.11 oder 0.12)
what-the-built-in-d2-has = { $what }: diese Einstellung hat das eingebaute D2 nicht; weggelassen

cancelled = Abgebrochen
program-did-not-finish-its-output = { $program } hat seine Ausgabe nicht beendet
program-does-not-start-error = { $program } startet nicht: { $error }
program-error = { $program }: { $error }
program-returned-too-much-data = { $program } lieferte zu viele Daten
program-took-too-long-and-was = { $program } brauchte zu lange und wurde beendet
d2-is-already-formatted = D2 ist schon formatiert
d2-not-formatted-error = D2 nicht formatiert: { $error }
no-d2-diagram-at-the-caret = Kein D2-Diagramm am Cursor
too-large-to-format = Zu groß zum Formatieren
export-d2-diagram = D2-Diagramm exportieren...
format-d2 = D2 formatieren
no-d2-program-was-found-on = kein d2-Programm im PATH gefunden
the-chosen-program-does-not-answer = das gewählte Programm antwortet nicht wie D2
the-d2-program-is-version-version = das D2-Programm hat Version { $version }; nötig ist 0.10 oder neuer
the-d2-program-returned-no-picture = das D2-Programm lieferte kein Bild
the-path-of-the-d2-program = der Pfad des D2-Programms muss absolut sein
autoplay-d2-animations = D2-Animationen automatisch abspielen
d2-animation-speed = Geschwindigkeit der D2-Animationen
d2-default = D2-Standard
d2-diagrams = D2-Diagramme
d2-layout-engine = D2-Layout-Engine
d2-theme-dark = D2-Theme (dunkel)
d2-theme-light = D2-Theme (hell)
dark-mauve-default = Dark Mauve (Standard)
for-diagrams-that-name-none = Für Diagramme, die keines nennen
for-diagrams-that-name-none-tala = Für Diagramme, die keine nennen; TALA ist bei großen Diagrammen langsam
for-diagrams-that-name-none-while = Für Diagramme, die keines nennen, solange die App dunkel ist
hand-drawn-d2-diagrams = Handgezeichnete D2-Diagramme
m-2-twice-as-fast-0-5 = 2 = doppelt so schnell, 0,5 = halb so schnell; exportierte Dateien behalten die Geschwindigkeit des Diagramms
off-a-diagram-moves-only-after = Aus: Ein Diagramm bewegt sich erst, wenn du auf Abspielen drückst
sketch-look-for-diagrams-that-do = Skizzen-Stil für Diagramme, die selbst keinen wählen
play = Abspielen
d2-program = D2-Programm
d2-program-file = Datei des D2-Programms
empty-the-d2-found-on-path = Leer = das d2 aus dem PATH
only-for-diagrams-the-built-in = Nur für Diagramme, die die eingebaute Version nicht lesen kann
your-own-d2-program-draws-diagrams = Dein eigenes d2-Programm zeichnet Diagramme; es kann keine lokalen Dateien lesen, lädt aber Bilder aus dem Web
a-diagram-is-still-being-exported = Ein Diagramm wird noch exportiert
stop-the-export = Export stoppen
export-cancelled = Export abgebrochen
export-d2-diagram-2 = D2-Diagramm exportieren
exported-n-files-path-and-next = { $n } Dateien exportiert: { $path } und daneben
exporting = Wird exportiert...
exporting-the-diagram = Das Diagramm wird exportiert...
moves-when-the-diagram-sets-animate = Bewegt sich, wenn das Diagramm animate-interval setzt; sonst eine Datei pro Board
mp4-and-webm-need-ffmpeg-which = MP4 und WebM brauchen ffmpeg, das nicht gefunden wurde
one-file-per-board = Eine Datei pro Board
one-page-per-board-with-links = Eine Seite pro Board, mit Links
plays-all-boards-and-moving-edges = Spielt alle Boards und bewegte Kanten ab
the-export-stopped = der Export wurde beendet
ffmpeg-was-not-found-on-path = ffmpeg wurde im PATH nicht gefunden
the-animation-would-be-longer-than = Die Animation wäre länger als 10 Minuten
name-has-a-fixed-place-top = { $name } hat einen festen Platz (top, left). Die Layout-Engine { $engine } kann ihn nicht einhalten, das kann nur tala.
name-holds-other-shapes-and-has = { $name } enthält andere Formen und hat eine feste Breite oder Höhe. Die Layout-Engine { $engine } kann sie nicht einhalten, elk und tala können es.
name-is-to-stand-near-another = { $name } soll nahe bei einer anderen Form stehen. Die Layout-Engine { $engine } kann das nicht, das kann nur tala.
name-joins-a-shape-that-holds = { $name } verbindet eine Form, die andere enthält, mit sich selbst oder mit einer davon. Die Layout-Engine { $engine } kann das nicht gut zeichnen, elk und tala können es.
too-short-to-be-seen-as = Als Text zu kurz, um sichtbar zu sein: { $lines }
too-large-to-be-drawn-as = Zu groß, um als Text gezeichnet zu werden
error-your-d2-program-may-draw = { $error }. Dein d2-Programm kann es vielleicht zeichnen: Einstellungen, D2-Programm
the-animation-is-too-large = die Animation ist zu groß
d2-diagram = D2-Diagramm...
a-port-shows-its-label-as = ein Port zeigt seine Beschriftung als einfachen Text
what-d2-0-12-may-match = { $what }: D2 0.12 trifft hier vielleicht andere Formen als das eingebaute D2; schreibe den Wert direkt an die Form
style-fill-pattern-color-color-is = style.fill-pattern.color: { $color } ist keine Farbe
what-this-layout-draws-no-line = { $what }: dieses Layout zeichnet hier keine Linie

name-already-exists-so-the-new = { $name } existiert bereits, die neue Notiz heißt { $new }
open-the-existing-note = Vorhandene Notiz öffnen
binary-file-not-opened = keine Textdatei, nicht geöffnet
file-is-too-large-to-open = zu groß zum Öffnen
it-does-not-exist-any-more = existiert nicht (mehr)
the-file-or-its-folder-does = die Datei oder ihr Ordner existiert nicht (mehr)
no-permission = keine Berechtigung
read-only-file = schreibgeschützt
the-disk-is-full = der Datenträger ist voll

## crates/ui-egui/src/office_exact.rs

exact-view = Exakte Ansicht
program-could-not-show-the-file = { $program } konnte die Datei nicht anzeigen: { $error }
program-is-preparing-the-pages = { $program } bereitet die Seiten vor...
shows-the-pages-as-program-prints = Zeigt die Seiten so, wie { $program } sie druckt; { $program } muss installiert sein
this-file-was-downloaded-from-the = Diese Datei wurde aus dem Internet geladen. Wenn du ihr vertraust, lass sie zuerst in ihren Windows-Eigenschaften zu

another-program-is-using-the-clipboard = Ein anderes Programm benutzt die Zwischenablage. Füge noch einmal ein
a-diagram-is-still-being-exported-2 = Ein Diagramm wird noch exportiert. Wenn du jetzt beendest, wird der Export abgebrochen.
some-notes-are-not-saved-yet = Einige Notizen sind noch nicht gespeichert
extract-needs-one-selection-not-several = Auslagern braucht genau eine Auswahl, nicht mehrere
path-was-created-but-the-selection = { $path } wurde angelegt, aber die Auswahl wurde nicht ersetzt: Die Notiz hat sich inzwischen geändert
select-the-text-to-extract-first = Zuerst den auszulagernden Text markieren
template-not-a-text-file = Vorlage: keine Textdatei
template-not-inserted-the-note-changed = Vorlage nicht eingefügt: Die Notiz wurde inzwischen geändert oder geschlossen
template-the-file-is-empty = Vorlage: Die Datei ist leer
this-note-is-read-only = Diese Notiz ist schreibgeschützt
extract-selection-into-a-new-note = Auswahl in neue Notiz auslagern...
insert-template = Vorlage einfügen...
enter-insert-esc-close = Enter einfügen  |  Esc schließen
insert-a-template = Vorlage einfügen...
no-markdown-notes-in-the-template = Keine Markdown-Notizen im Vorlagenordner { $folder }
cannot-stop-error = Beenden nicht möglich: { $error }
this-link-joins-a-live-share-2 = Dieser Link tritt einer Live-Freigabe bei: schalte zuerst die Live-Zusammenarbeit unter Einstellungen > Erweiterungen ein
a-picture-of-all-notes-and = Ein Bild aller Notizen und der Links zwischen ihnen
a-shell-in-a-tab = Eine Shell in einem Tab
browser-tabs = Browser-Tabs
excalidraw-drawings = Excalidraw-Zeichnungen
office-documents-and-tables = Office-Dokumente und Tabellen
other-file-types = Andere Dateitypen
pdf-viewer = PDF-Ansicht
share-notes-with-other-people-and = Notizen mit anderen teilen und gemeinsam darin schreiben. Ausschalten beendet deine Freigaben; eine beigetretene Notiz bleibt als Kopie
show-excalidraw-files-and-their-embeds = Zeigt .excalidraw-Dateien und ihre Einbettungen als Zeichnungen. Aus: .excalidraw.md-Dateien sind einfache Notizen
show-pdf-files-in-tabs-notes = Zeigt PDF-Dateien in Tabs, Notizen und Seitenvorschauen
show-svg-files-and-svg-pictures = Zeigt .svg-Dateien und SVG-Bilder in Notizen. Aus: .svg-Dateien öffnen sich nicht als Text, und SVG-Bilder bleiben leer
show-word-excel-opendocument-csv-and = Zeigt Word-, Excel-, OpenDocument-, CSV- und ähnliche Dateien
svg-pictures = SVG-Bilder
web-pages-in-a-tab-off = Webseiten in einem Tab. Aus: Links öffnen sich im Systembrowser
browser-tabs-are-turned-off-settings = Browser-Tabs sind ausgeschaltet (Einstellungen > Erweiterungen)
a-link-to-another-place-cannot = ein Link auf einen anderen Ort kann nicht auf ein anderes Laufwerk verschoben werden
it-changed-while-it-was-copied = wurde während des Kopierens geändert
name-is-moved-but-the-original = { $name } ist verschoben, aber das Original ist noch da: { $error }
n-links-to-other-places-were =
    { $n ->
        [one] { $n } Link auf einen anderen Ort wurde ausgelassen: { $name }
       *[other] { $n } Links auf andere Orte wurden ausgelassen: { $name }, …
    }
move-tab-left = Tab nach links verschieben
move-tab-right = Tab nach rechts verschieben
one-place-to-the-left = Einen Platz nach links
one-place-to-the-right = Einen Platz nach rechts
git-cannot-read-name-error = Git kann { $name } nicht lesen: { $error }
a-program-is-still-running-in-3 = In einem Terminal läuft noch ein Programm. Beim Beenden wird es gestoppt.
quit-iron-sheets = Iron Sheets beenden?
