### English source catalogue, generated from the tr("..."), trn("...", "...", n) and tr_noop!("...")
### calls in crates/*/src by the test i18n::tests::english_catalogue_matches_the_sources. Do not edit:
### regenerate with  I18N_BLESS=1 cargo test -p iron-sheets-app-core i18n  (docs/translating.md).

## crates/app-core/src/applink.rs

add-folder = Add folder
cannot-open-the-iron-sheets-link = Cannot open the iron-sheets link: { $error }
checking = checking…
copied-link = Copied { $link }
could-not-register-iron-sheets-links = Could not register iron-sheets links: { $error }
could-not-unregister-iron-sheets-links = Could not unregister iron-sheets links: { $error }
failed-error = Failed: { $error }
iron-sheets-links-are-no-longer = iron-sheets links are no longer registered
iron-sheets-links-now-open-in = iron-sheets links now open in this program
it-does-not-start-with-iron = it does not start with iron-sheets://open?
it-is-a-join-link-without = it is a join link without a ticket
it-is-not-correctly-encoded = it is not correctly encoded
it-names-no-file-path = it names no file (path=)
it-names-no-workspace-folder-root = it names no workspace folder (root=)
its-line-is-not-a-number = its line is not a number from 1 on
its-path-leaves-the-workspace-folder = its path leaves the workspace folder
no-home-folder = no home folder
not-registered = Not registered
not-supported-on-this-system = not supported on this system
path-is-not-in-a-workspace = { $path } is not in a workspace folder
registered-for-another-program-program = Registered for another program: { $program }
registered-for-another-program-program-2 = registered for another program: { $program }
registered-iron-sheets-links-open-in = Registered: iron-sheets links open in this program
the-link-names-a-heading-and = The link names a heading and a line: it opens at the heading
the-link-needs-a-workspace-folder = The link needs a workspace folder named { $root }: add it, then open the link again
the-program-file-is-gone = the program file is gone
the-program-s-path-cannot-be = the program's path cannot be written into a desktop entry
the-worker-stopped = the worker stopped
this-link-joins-a-live-share = This link joins a live share: this build of iron sheets has no live share
xdg-mime-not-found = xdg-mime not found

## crates/app-core/src/calendar.rs

add-a-folder-to-the-workspace = Add a folder to the workspace first
calendar-is-off-settings-modules = Calendar is off (Settings, Modules)
cannot-create-path-error = Cannot create { $path }: { $error }
daily-note-name = Daily note name
daily-note-template = Daily note template
daily-notes-folder = Daily notes folder
daily-notes-folder-is-not-in = Daily notes folder is not in the workspace: using the first folder
setting-value-must-be-a-relative = { $setting }: "{ $value }" must be a relative path inside the first workspace folder
template-error = Template: { $error }
template-larger-than-1-mib = Template: larger than 1 MiB
template-not-a-file = Template: not a file

## crates/app-core/src/change_history.rs

cannot-restore-name-error = Cannot restore { $name }: { $error }
collaborator = Collaborator
command = Command
d = d
edit-refused-error = Edit refused: { $error }
from-is-now-to-another-program = { $from } is now { $to }: another program renamed or moved it
h = h
in-a-shared-note-you-can = In a shared note you can undo only your own changes and take back what the host undid of them
later-changes-by-others-touched-the = Later changes by others touched the same text: undo is not possible without undoing theirs
later-edits-n-changed-the-same = Later edits ({ $n }) changed the same text. Undo this step together with them? Nothing else changes.
m-1-min-ago = <1 min ago
min = min
n-unit-ago = { $n } { $unit } ago
nothing-to-undo-the-text-is = Nothing to undo: the text is unchanged
paste = Paste
replace-2 = Replace
restored-n-items-from-the-trash =
    { $n ->
        [one] Restored { $n } item from the trash
       *[other] Restored { $n } items from the trash
    }
restored-name-from-the-trash = Restored { $name } from the trash
restored-this-version = Restored this version
the-note-changed-meanwhile-pick-the = The note changed meanwhile: pick the step again
this-step-can-no-longer-be = This step can no longer be undone
typing = Typing
undid-n-steps = Undid { $n } steps
undid-the-step = Undid the step
undo-all-of-them = Undo all of them
undo-an-earlier-step = Undo an earlier step
undo-of-an-earlier-step = Undo of an earlier step
undo-redo = Undo/redo
who-undid-changes-by-names = { $who } undid changes by { $names }
who-undid-name-s-change = { $who } undid { $name }'s change
who-undid-your-change = { $who } undid your change
you-undid-changes-by-names = You undid changes by { $names }
you-undid-name-s-change = You undid { $name }'s change

## crates/app-core/src/child.rs

cancelled = Cancelled
program-did-not-finish-its-output = { $program } did not finish its output
program-does-not-start-error = { $program } does not start: { $error }
program-error = { $program }: { $error }
program-returned-too-much-data = { $program } returned too much data
program-took-too-long-and-was = { $program } took too long and was stopped

## crates/app-core/src/collab.rs

a-peer-s-change-does-not = a peer's change does not fit this note
a-shared-note-can-only-be = a shared note can only be joined into an empty note
bad-data-from-a-peer-error = bad data from a peer: { $error }
sharing-ended-reason = sharing ended: { $reason }
the-crdt-failed-on-a-peer = the CRDT failed on a peer's update
the-file-on-disk-could-not = the file on disk could not be taken in
the-file-on-disk-is-no = the file on disk is no longer valid text
the-note-is-already-shared = the note is already shared
the-note-is-not-shared = the note is not shared
the-note-is-read-only = the note is read-only
the-shared-text-and-the-note = the shared text and the note differ
too-large-to-share-limit-mb = too large to share (limit { $mb } MB)

## crates/app-core/src/collab/net.rs

bad-data-from-the-peer-error = bad data from the peer: { $error }
cannot-reach-the-host-error = cannot reach the host: { $error }
cannot-start-networking-error = cannot start networking: { $error }
connection-ended-error = connection ended: { $error }
the-host-did-not-answer-offline = the host did not answer (offline, or not sharing any more)
the-host-is-not-sharing-this = the host is not sharing this note any more
the-peer-left = the peer left
the-ticket-s-address-is-damaged = the ticket's address is damaged

## crates/app-core/src/collab/session.rs

cannot-create-a-file-in-path = cannot create a file in { $path }: { $error }
cannot-create-a-folder-in-path = cannot create a folder in { $path }: { $error }
cannot-create-path-error-2 = cannot create { $path }: { $error }
cannot-delete-path-error-2 = cannot delete { $path }: { $error }
cannot-open-path-error = cannot open { $path }: { $error }
cannot-retry-error = Cannot retry: { $error }
cannot-share-error = Cannot share: { $error }
cannot-share-save-the-note-as = Cannot share: save the note as a file first
cannot-stop-error = Cannot stop: { $error }
following-name-scroll-or-press-esc = Following { $name }: scroll or press Esc to stop
name-a-peer-joined = { $name }: a peer joined
name-connected-to-the-host = { $name }: connected to the host
name-could-not-sync-reason = { $name } could not sync: { $reason }
name-is-not-in-the-file = { $name } is not in the file list: you removed a shared folder of this name before
name-left-stopped-following = { $name } left: stopped following
name-n-files-not-taken-in = { $name }: { $n } files not taken in, first: { $first }
name-n-files-you-changed-stay =
    { $n ->
        [one] { $name }: { $n } file you changed stays in { $path }
       *[other] { $name }: { $n } files you changed stay in { $path }
    }
name-no-longer-shared-reason = { $name }: no longer shared: { $reason }
name-some-files-are-not-shared-2 = { $name }: some files are not shared (binary, too large, already shared, unsafe name or over the limit of { $max })
name-the-host-left-reason = { $name }: the host left ({ $reason })
name-the-host-stopped-sharing = { $name }: the host stopped sharing
name-the-host-stopped-sharing-file = { $name }: the host stopped sharing { $file }
name-the-peer-left-reason = { $name }: the peer left ({ $reason })
name-undid-your-change-in-note = { $name } undid your change in { $note }: { $what }
name-your-copy-stays-in-path = { $name }: your copy stays in { $path }
no-text-files-in-folder = no text files in { $folder }
only-text-notes-can-be-shared = only text notes can be shared
retry = Retry
sharing-ended = sharing ended
show = Show
stopped-following-could-not-open-file = Stopped following: could not open { $file }
stopped-following-name = Stopped following { $name }
take-back = Take back
the-active-note-is-not-shared = The active note is not shared
the-host-refused-reason = the host refused: { $reason }
the-host-runs-an-older-version = the host runs an older version of iron sheets: both sides need the same version
the-host-sends-files-faster-than = the host sends files faster than this computer can store them
the-note-was-closed = the note was closed
the-note-with-its-edit-history = the note with its edit history is too large to send
the-password-needs-at-least-n = the password needs at least { $n } characters
this-link-joins-a-live-share-2 = This link joins a live share: turn on Live collaboration in Settings > Extensions first
this-note-is-already-joined = this note is already joined
this-share-needs-a-newer-version = this share needs a newer version of iron sheets: update it to join
this-share-needs-a-password-enter = This share needs a password: enter it and press Join
too-many-wrong-passwords-wait-a = too many wrong passwords: wait a minute and try again
wrong-password = wrong password

## crates/app-core/src/collab/session/blobs.rs

not-a-plain-svg-image-scripts-2 = not a plain SVG image (scripts, links to other places and tags with hundreds of attributes are refused)
not-an-image-or-a-pdf = not an image or a PDF
the-content-does-not-match-the = the content does not match the file type
too-many-files = too many files
you-changed-this-file-so-the = you changed this file, so the host's version is not taken in

## crates/app-core/src/collab/session/blobs/tests.rs

too-large = too large

## crates/app-core/src/collab/session/talk.rs

cannot-comment-on-this-pdf-it = Cannot comment on this PDF: it could not be read or is larger than 256 MB
cannot-comment-on-this-pdf-share = Cannot comment on this PDF: share or join exactly one share, or put the PDF in the shared folder
cannot-send-not-connected-to-anyone = Cannot send: not connected to anyone in this share yet
comments-need-a-shared-note-share = Comments need a shared note: share it or join a share first
no-such-comment = no such comment
only-the-comment-s-author-or = Only the comment's author or the host can resolve it
select-the-text-to-comment-on = Select the text to comment on first
slow-down-at-most-n-messages = Slow down: at most { $n } messages or comments a second
still-reading-the-pdf-try-again = Still reading the PDF: try again in a moment
the-text-is-too-long-at = The text is too long (at most { $n } bytes)
too-many-comments-on-this-file = too many comments on this file
too-many-replies = too many replies

## crates/app-core/src/collab/wire.rs

not-an-iron-sheets-share-ticket = not an iron sheets share ticket
the-ticket-is-cut = the ticket is cut
the-ticket-is-cut-or-damaged = the ticket is cut or damaged
the-ticket-is-damaged = the ticket is damaged
the-ticket-is-from-an-older = the ticket is from an older version of iron sheets

## crates/app-core/src/command/clash.rs

cannot-replace-name-error = Cannot replace { $name }: { $error }
decide-for-each-one = Decide for each one
folders-are-never-replaced = Folders are never replaced
it-has-unsaved-changes-save-or = it has unsaved changes, save or close it first
it-is-shared-live-stop-sharing = it is shared live, stop sharing it first
keep-both = Keep both
n-names-already-exist-in-folder =
    { $n ->
        [one] { $n } name already exists in { $folder }.
       *[other] { $n } names already exist in { $folder }.
    }
name-already-exists = Name already exists
name-already-exists-in-folder = "{ $name }" already exists in { $folder }.
rename = Rename
replace-moves-the-old-file-to = Replace moves the old file to the trash.

## crates/app-core/src/command/copy.rs

a-file-is-still-being-moved = A file is still being moved.
add = Add
add-the-folders-names-to-the =
    { $n ->
        [one] Add the folder { $names } to the workspace?
       *[other] Add the folders { $names } to the workspace?
    }
add-to-workspace = Add to workspace
cannot-copy-error = Cannot copy: { $error }
cannot-copy-name-into-folder-error = Cannot copy { $name } into { $folder }: { $error }
copied-n-items-into-folder =
    { $n ->
        [one] Copied { $n } item into { $folder }
       *[other] Copied { $n } items into { $folder }
    }
copy-into-workspace = Copy into workspace
copy-names-into-folder-and-link =
    { $n ->
        [one] Copy { $names } into { $folder } and link it, or link the original file?
       *[other] Copy { $names } into { $folder } and link them, or link the original files?
    }
copying-files-percent = Copying files… { $percent }%
invalid-attachment-subfolder-name-using-assets = Invalid attachment subfolder name; using assets
link-the-original = Link the original
moving-files-n-left = Moving files… { $n } left
moving-to-the-trash-n-left = Moving to the trash… { $n } left
n-links-to-other-places-were =
    { $n ->
        [one] { $n } link to another place was left out: { $name }
       *[other] { $n } links to other places were left out: { $name }, …
    }
name-is-not-moved-yet = { $name } is not moved yet.
not-everything-could-be-done = Not everything could be done.
not-finished-yet = Not finished yet
quit-anyway = Quit anyway
restoring-from-the-trash = Restoring from the trash…
the-attachment-folder-must-be-an = The attachment folder must be an absolute path; using assets
the-link-could-not-be-inserted = The link could not be inserted
the-note-is-gone-or-read = The note is gone or read-only: link not inserted
the-window-closes-by-itself-when = The window closes by itself when this is done. If you quit now, the rest is left undone: files are not copied, links keep the old name.
updating-links-n-notes-left =
    { $n ->
        [one] Updating links… { $n } note left
       *[other] Updating links… { $n } notes left
    }

## crates/app-core/src/command/d2.rs

d2-is-already-formatted = D2 is already formatted
d2-not-formatted-error = D2 not formatted: { $error }
no-d2-diagram-at-the-caret = No D2 diagram at the caret
the-note-is-read-only-2 = The note is read-only
too-large-to-format = Too large to format

## crates/app-core/src/command/edit.rs

the-caret-is-not-in-a = The caret is not in a table

## crates/app-core/src/command/extract.rs

cannot-create-note-error = Cannot create note: { $error }
created-path = Created { $path }
extract-needs-one-selection-not-several = Extract needs one selection, not several
not-allowed-in-a-name-chars = Not allowed in a name: { $chars }
path-was-created-but-the-selection = { $path } was created, but the selection was not replaced: the note changed meanwhile
reveal-in-file-manager = Reveal in file manager
select-the-text-to-extract-first = Select the text to extract first
template-not-a-text-file = Template: not a text file
template-not-inserted-the-note-changed = Template not inserted: the note changed or was closed meanwhile
template-the-file-is-empty = Template: the file is empty
this-note-is-read-only = This note is read-only
untitled = Untitled

## crates/app-core/src/command/files.rs

a-folder-name-in-the-path = A folder name in the path is empty
a-name-must-not-end-with = A name must not end with a dot or a space
add-folder-2 = Add folder...
and-are-not-names = "." and ".." are not names
cannot-create-folder-error = Cannot create folder: { $error }
cannot-exclude-pattern-add-a-pattern = Cannot exclude { $pattern }: add a pattern in Settings > Exclude patterns
cannot-hide-pattern-add-a-pattern-2 = Cannot hide { $pattern }: add a pattern in Settings > Hidden folders
cannot-move-to-trash-error = Cannot move to trash: { $error }
cannot-open-file-manager-error = Cannot open file manager: { $error }
excluded-pattern-settings-exclude-patterns = Excluded: { $pattern } (Settings > Exclude patterns)
folder-name = Folder name
hidden-pattern-settings-hidden-folders = Hidden: { $pattern } (Settings > Hidden folders)
internal-error = internal error
invalid-name = Invalid name
move-n-items-to-the-trash =
    { $n ->
        [one] Move { $n } item to the trash?
       *[other] Move { $n } items to the trash?
    }
move-name-to = Move { $name } to:
move-name-to-the-trash = Move "{ $name }" to the trash?
move-to-folder = Move to folder
move-to-trash = Move to trash
moved-n-items-to-trash =
    { $n ->
        [one] Moved { $n } item to trash
       *[other] Moved { $n } items to trash
    }
moved-name-to-trash = Moved { $name } to trash
n-items =
    { $n ->
        [one] { $n } item
       *[other] { $n } items
    }
name = Name
name-already-exists-so-the-new = { $name } already exists, so the new note is { $new }
new-folder = New folder
new-name = New name
new-note = New note
not-a-file-extension-ext = Not a file extension: { $ext }
open-the-existing-note = Open the existing note
opening-the-file-manager = Opening the file manager...
reserved-name-on-windows = Reserved name on Windows
there-is-no-other-folder-to = There is no other folder to move it to
undo = Undo

## crates/app-core/src/command/github.rs

count-formulas-could-not-be-converted = { $count } formulas could not be converted to LaTeX, first: { $formula }
made-github-compatible-count-changes-undo-2 = Made GitHub compatible: { $count } changes, Undo restores them
the-index-is-busy-try-again = The index is busy: try again in a moment
the-note-could-not-be-changed = The note could not be changed: { $error }
the-note-is-already-github-compatible = The note is already GitHub compatible

## crates/app-core/src/command/mod.rs

a-link-to-another-place-cannot = a link to another place cannot change the drive
about-iron-sheets = About iron sheets
add-folder-by-path = Add folder by path...
add-folder-to-workspace = Add folder to workspace...
back = Back
backlinks = Backlinks
binary-file-not-opened = binary file, not opened
cannot-open-path-error-2 = Cannot open { $path }: { $error }
cannot-reload-path-error = Cannot reload { $path }: { $error }
cannot-save-error = Cannot save: { $error }
check-for-updates-2 = Check for updates...
clear = Clear
clear-the-undo-history-of-all = Clear the undo history of all open notes? This cannot be undone.
clear-undo-histories = Clear undo histories
clear-undo-histories-2 = Clear undo histories...
close-all-tabs = Close all tabs
close-tab = Close tab
close-tabs-to-the-right = Close tabs to the right
collapse-all-folders-in-the-file = Collapse all folders in the file tree
command-palette-2 = Command palette...
comment-on-the-selection = Comment on the selection
convert-drawing-to-math = Convert drawing to math
convert-virtual-link-to-real-link = Convert virtual link to real link
copy = Copy
copy-iron-sheets-link = Copy iron-sheets link
copy-note-as-rich-text = Copy note as rich text
copy-path = Copy path
cut = Cut
cycle-view-mode = Cycle view mode
daily-note = Daily note
dark-mode-dark = Dark mode: dark
dark-mode-follow-the-system = Dark mode: follow the system
dark-mode-light = Dark mode: light
delete-workspace = Delete workspace...
duplicate = Duplicate
export = Export...
export-d2-diagram = Export D2 diagram...
export-pdf = Export PDF...
export-settings = Export settings...
extract-selection-into-a-new-note = Extract selection into a new note...
file-is-too-large-to-open = file is too large to open
find-and-replace = Find and replace
find-in-note = Find in note
fix-spelling-at-the-caret = Fix spelling at the caret
focus-next-pane = Focus next pane
focus-previous-pane = Focus previous pane
focus-sidebar = Focus sidebar
fold-all-headings = Fold all headings
format-d2 = Format D2
forward = Forward
full-screen = Full screen
git-fetch = Git: fetch
git-file-history = Git: file history
git-initialize-repository = Git: initialize repository
git-manage-remotes = Git: manage remotes...
git-next-change = Git: next change
git-previous-change = Git: previous change
git-pull-fast-forward-only = Git: pull (fast-forward only)
git-push = Git: push
git-show-the-change-at-the = Git: show the change at the caret
git-stash = Git: stash...
git-switch-branch = Git: switch branch...
git-undo-last-discard = Git: undo last discard
go-to-line = Go to line...
graph-view = Graph view
import-settings = Import settings...
index-busy-try-again = Index busy: try again
insert-table = Insert table
insert-template = Insert template...
it-changed-while-it-was-copied = it changed while it was copied
it-does-not-exist-any-more = it does not exist (any more)
join-shared-note = Join shared note...
keep-my-version = Keep my version
keyboard-shortcuts = Keyboard shortcuts
larger-editor-and-preview-font = Larger editor and preview font
line-wrap = Line wrap
live-collaboration-panel = Live collaboration panel
live-preview-mode = Live preview mode
make-github-compatible = Make GitHub compatible
move-file-to-folder = Move file to folder...
move-file-to-trash = Move file to trash
move-tab-left = Move tab left
move-tab-right = Move tab right
move-tab-to-new-window = Move tab to new window
move-tab-to-next-pane = Move tab to next pane
move-tab-to-previous-pane = Move tab to previous pane
move-tab-to-the-main-area = Move tab to the main area
move-tab-to-the-right-sidebar = Move tab to the right sidebar
move-tab-to-the-sidebar = Move tab to the sidebar
navigate-back = Navigate back
navigate-forward = Navigate forward
new-browser-tab = New browser tab
new-folder-2 = New folder...
new-note-2 = New note...
new-tab = New tab
new-terminal = New terminal
new-untitled-note = New untitled note
new-workspace = New workspace...
new-workspace-2 = New workspace
next-pane = Next pane
next-tab = Next tab
next-view-mode = Next view mode
no-note-to-open-yet = No note to open yet
no-permission = no permission
open-another-file-tree = Open another file tree
open-file = Open file...
open-file-from-disk = Open file from disk...
open-graph-view = Open graph view
open-in-default-app = Open in default app
open-note-2 = Open note...
open-random-note = Open random note
open-readme = Open README
open-snippets-folder = Open snippets folder
open-themes-folder = Open themes folder
open-today-s-daily-note = Open today's daily note
open-workspace-in-new-window = Open workspace in new window...
path-copied = Path copied
performance-overlay = Performance overlay
plugins-open-folder = Plugins: open folder
plugins-reload = Plugins: reload
preview-full-width = Preview full width
preview-mode = Preview mode
previous-pane = Previous pane
previous-tab = Previous tab
professional-mode = Professional mode
quick-open = Quick open
quick-search = Quick search...
quit = Quit
read-only-file = read-only file
redo = Redo
regex-help = Regex help
reload-from-disk = Reload from disk
reload-themes-and-snippets = Reload themes and snippets
rename-file = Rename file...
rename-workspace = Rename workspace...
rename-workspace-2 = Rename workspace
reopen-closed-tab = Reopen closed tab
rescan-workspace = Rescan workspace
reset-pane-layout = Reset pane layout
reset-zoom-and-font-sizes = Reset zoom and font sizes
restart-iron-sheets = Restart iron sheets
reveal-active-note-in-file-tree = Reveal active note in file tree
right-sidebar = Right sidebar
save = Save
save-again = Save again
save-all = Save all
save-as = Save as...
search-file-names-and-contents = Search file names and contents
search-in-workspace = Search in workspace
select-all = Select all
settings = Settings...
share-folder = Share folder...
share-note = Share note
share-this-note-s-folder = Share this note's folder
show-calendar = Show calendar
show-change-history = Show change history
show-files = Show files
show-git = Show Git
show-git-changes = Show Git changes
show-history = Show history
show-links = Show links
show-only-the-active-note-s = Show only the active note's folder in the file tree
show-outline = Show outline
show-plugin-panels = Show plugin panels
show-plugins = Show plugins
show-recent-messages = Show recent messages
show-search = Show search
show-symbols = Show symbols
show-tags = Show tags
side-by-side = Side by side
sidebar = Sidebar
smaller-editor-and-preview-font = Smaller editor and preview font
source-mode = Source mode
split-down = Split down
split-left = Split left
split-mode = Split mode
split-right = Split right
split-up = Split up
stop-sharing-or-leave-this-note = Stop sharing or leave this note
switch-workspace-2 = Switch workspace...
synchronized-scrolling = Synchronized scrolling
table-align-column-center = Table: align column center
table-align-column-left = Table: align column left
table-align-column-right = Table: align column right
table-clear-column = Table: clear column
table-clear-row = Table: clear row
table-delete-column = Table: delete column
table-delete-row = Table: delete row
table-format = Table: format
table-insert-column-left = Table: insert column left
table-insert-column-right = Table: insert column right
table-insert-row-above = Table: insert row above
table-insert-row-below = Table: insert row below
table-remove-column-alignment = Table: remove column alignment
text-copied = { $text } copied
the-disk-is-full = the disk is full
the-file-or-its-folder-does = the file or its folder does not exist (any more)
toggle-fold-at-caret = Toggle fold at caret
toggle-fullscreen = Toggle fullscreen
toggle-line-wrap = Toggle line wrap
toggle-performance-overlay = Toggle performance overlay
toggle-preview-full-width = Toggle preview full width
toggle-professional-mode = Toggle professional mode
toggle-right-sidebar = Toggle right sidebar
toggle-sidebar = Toggle sidebar
toggle-synchronized-scrolling = Toggle synchronized scrolling
toggle-typewriter-mode = Toggle typewriter mode
typewriter-mode = Typewriter mode
undo-histories-and-the-file-change = Undo histories and the file-change list cleared
undo-remove-folder = Undo remove folder
unfold-all-headings = Unfold all headings
workspace-name = Workspace name
zoom-in = Zoom in
zoom-out = Zoom out

## crates/app-core/src/command/nav.rs

block-id-not-found-in-name = Block "^{ $id }" not found in { $name }
cannot-open-url-error = Cannot open URL: { $error }
create = Create
create-note = Create note
folder-is-still-trusted-trust-remote = { $folder } is still trusted: "Trust remote content" or a parent folder trusts it
go-to-line-2 = Go to line
heading-heading-not-found-in-name = Heading "{ $heading }" not found in { $name }
index-busy-link-to-note-not = Index busy: link to "{ $note }" not opened, click it again
line-number-1-to-last = Line number (1 to { $last })
load = Load
load-remote-content = Load remote content?
load-the-image-url-nothing-from = Load the image { $url }? Nothing from { $host } is loaded until you do.
load-url-nothing-from-host-is = Load { $url }? Nothing from { $host } is loaded until you do.
note-name-does-not-exist-create-2 = Note '{ $name }' does not exist. Create { $file } in { $folder }?
notes-shared-by-others-always-ask = Notes shared by others always ask before they load remote content
only-http-and-https-content-can = Only http and https content can be loaded
only-http-https-and-mailto-links = Only http, https and mailto links can be opened
open-2 = Open
open-in-browser = Open in browser
open-url-in-the-browser-nothing = Open { $url } in the browser? Nothing from { $host } is loaded until you do.
open-url-nothing-from-host-is = Open { $url }? Nothing from { $host } is loaded until you do.
path-is-a-folder = { $path } is a folder
remote-content-in-folder-asks-again = Remote content in { $folder } asks again before it opens
remote-content-in-folder-opens-without = Remote content in { $folder } opens without asking (Settings > Preview)
remote-content-in-this-workspace-loads = Remote content in this workspace loads without asking (Settings > Preview)
trust-this-folder-and-load = Trust this folder and load
trust-this-folder-and-open = Trust this folder and open
trust-this-workspace-and-load = Trust this workspace and load
trust-this-workspace-and-open = Trust this workspace and open

## crates/app-core/src/command/save.rs

add-its-folder = Add its folder
also-unsaved = Also unsaved:
another-program-or-window-changed-these = Another program or window changed these notes. Save yours under another name before quitting?
cannot-read-the-untitled-note = Cannot read the untitled note
cannot-save-path-error = Cannot save { $path }: { $error }
cannot-store-the-undo-history-error = Cannot store the undo history: { $error }
current-folder = Current folder
deleted-on-disk-save-writes-them = Deleted on disk; "Save" writes them again:
home-folder = Home folder
name-changed-on-disk-and-is = { $name } changed on disk and is not saved any more
name-was-changed-elsewhere-or-cannot = { $name } was changed elsewhere or cannot be saved; "Save" opens it.
name-was-deleted-on-disk-and = { $name } was deleted on disk and is not saved any more
path-already-exists-pick-another-name = { $path } already exists; pick another name
save-before-quitting = Save before quitting?
save-note-as = Save note as
saved = Saved
saved-as-path = Saved as { $path }
the-folder-does-not-exist = The folder does not exist
the-untitled-notes-of-this-window = The untitled notes of this window are not kept. Save before quitting?
these-notes-could-not-be-saved = These notes could not be saved. Save them somewhere else before quitting?
these-notes-could-not-be-saved-2 = These notes could not be saved. Save your text under another name before moving them to the trash?
this-file-cannot-be-written-back = This file cannot be written back
this-file-was-opened-read-only = This file was opened read-only (invalid UTF-8)
this-note-did-not-change-on = This note did not change on disk
unsaved-text-is-kept-as-untitled = Unsaved text is kept as untitled notes, offered at the next start:
untitled-notes-are-not-kept-because = Untitled notes are not kept because "Restore session" is off. Save before quitting?
waiting-for-a-save-to-finish = Waiting for a save to finish...
you-have-unsaved-changes-save-before = You have unsaved changes. Save before quitting?

## crates/app-core/src/command/tabs.rs

cannot-delete-path-error = Cannot delete { $path }: { $error }
n-tabs-with-unsaved-changes-were =
    { $n ->
        [one] { $n } tab with unsaved changes was kept
       *[other] { $n } tabs with unsaved changes were kept
    }
name-was-deleted-on-disk-save = { $name } was deleted on disk. Save it again before closing?
save-before-closing = Save before closing?
save-changes-to-name = Save changes to { $name }?
save-name-before-closing = Save "{ $name }" before closing?
still-loading-note = Still loading note…

## crates/app-core/src/command/view.rs

appearance-is-fixed-while-professional-mode = Appearance is fixed while professional mode is on
cannot-open-snippets-folder-error = Cannot open snippets folder: { $error }
cannot-open-themes-folder-error = Cannot open themes folder: { $error }
close = Close
copy-link = Copy link
copy-version = Copy version
font-size-pt = Font { $size } pt
iron-sheets-version-license-gpl-3-2 = iron sheets { $version }{"\u000A"}License: GPL-3.0-only.
third-party-licenses-file = Third-party licenses: { $file }
typewriter-mode-off = Typewriter mode off
typewriter-mode-on = Typewriter mode on
zoom-percent = Zoom { $percent } %

## crates/app-core/src/command/workspace.rs

a-workspace-with-that-name-exists = A workspace with that name exists
added-path = Added { $path }
cannot-create-workspace-error = Cannot create workspace: { $error }
cannot-delete-workspace-error = Cannot delete workspace: { $error }
cannot-keep-a-copy-and-start = Cannot keep a copy and start empty: { $error }. The file of workspace "{ $name }" is left as it is.
cannot-rename-workspace-error = Cannot rename workspace: { $error }
delete-workspace-2 = Delete workspace
delete-workspace-name-your-files-are = Delete workspace "{ $name }"? Your files are not touched.
folder-is-already-in-the-workspace = Folder is already in the workspace
moved-name = Moved { $name }
name-shown-in-the-workspace-the = Name shown in the workspace (the folder on disk keeps its name)
nothing-to-undo = Nothing to undo
path-is-no-longer-a-folder = { $path } is no longer a folder
path-is-not-a-folder = { $path } is not a folder
removed-name-from-workspace = Removed { $name } from workspace
rename-folder-in-workspace = Rename folder in workspace
rescanning = Rescanning...
save-changes-before-deleting-this-workspace = Save changes before deleting this workspace?
save-changes-before-switching-workspace = Save changes before switching workspace?
switch-anyway = Switch anyway
the-folder-is-already-in-the = The folder is already in the workspace
the-folders-and-tabs-of-workspace = The folders and tabs of workspace "{ $name }" could not be saved. Going on loses their latest changes; your notes are not touched.
the-workspace-is-open-in-another = The workspace is open in another window; close that one first
workspace-name-2 = Workspace "{ $name }"
workspace-name-not-found = Workspace "{ $name }" not found
workspace-not-saved = Workspace not saved

## crates/app-core/src/d2/arrange.rs

the-map-of-a-grid-does = the map of a grid does not fit: { $name }
the-maps-of-all-layouts-together = the maps of all layouts together are too large

## crates/app-core/src/d2/check.rs

a-diagram-can-import-64-files = a diagram can import 64 files at most
the-diagram-is-nested-too-deeply = the diagram is nested too deeply
the-imported-files-are-larger-than = the imported files are larger than 1 MB in all

## crates/app-core/src/d2/ends.rs

a-port-shows-its-label-as = a port shows its label as plain text

## crates/app-core/src/d2/format.rs

the-text-holds-signs-that-only = the text holds signs that only iron sheets writes

## crates/app-core/src/d2/limits.rs

a-text-in-the-diagram-has = a text in the diagram has too many quotes or lists in each other
a-text-in-the-diagram-is = a text in the diagram is longer than 8 kB, 1000 lines or 20000 table cells
a-text-with-variables-cannot-itself = a text with variables cannot itself stand in a variable
a-text-with-variables-in-an = a text with variables in an imported file cannot belong to several shapes or connections

## crates/app-core/src/d2/newer.rs

what-the-built-in-d2-has = { $what }: the built-in D2 has no such setting, left out

## crates/app-core/src/d2/own.rs

no-d2-program-was-found-on = no d2 program was found on PATH
the-chosen-program-does-not-answer = the chosen program does not answer like D2
the-d2-program-is-version-version = the D2 program is version { $version }; 0.10 or newer is needed
the-d2-program-returned-no-picture = the D2 program returned no picture
the-path-of-the-d2-program = the path of the D2 program must be absolute

## crates/app-core/src/d2/rewrite.rs

a-list-has-to-be-a = a list has to be a whole end of a connection
too-many-connections-from-lists = too many connections from lists
what-d2-0-12-may-match = { $what }: D2 0.12 may match other shapes here than the built-in D2; write the value on the shape itself
what-not-in-the-built-in = { $what }: not in the built-in D2 (new in D2 0.11 or 0.12)

## crates/app-core/src/dialogs.rs

cannot-start-directory-reader = cannot start directory reader

## crates/app-core/src/docs.rs

the-file-is-damaged-error = The file is damaged: { $error }
the-file-is-not-valid-utf = the file is not valid UTF-8 text, your version stays
the-file-is-password-protected = The file is password-protected
the-file-is-too-large-to = The file is too large to show here
the-save-thread-is-not-running = the save thread is not running

## crates/app-core/src/editor/find_model.rs

bad-regex = bad regex
n-replaced = { $n } replaced
n-replaced-more-remain = { $n } replaced, more remain
no-matches = No matches

## crates/app-core/src/editor/surfaces.rs

callout = Callout
code-block = Code block
foldable-section = Foldable section
formula-block = Formula block
front-matter = Front matter
mermaid-diagram = Mermaid diagram
table = Table
task = Task

## crates/app-core/src/git/backup.rs

could-not-back-up-path-error = could not back up { $path }: { $error }; nothing was discarded
could-not-delete-path-error = could not delete { $path }: { $error }
could-not-delete-path-error-files = could not delete { $path }: { $error }. Files already deleted could not be put back; their copies are in { $backup }
could-not-make-the-backup-folder = could not make the backup folder: { $error }
could-not-restore-path-error = could not restore { $path }: { $error }
discarded-path = Discarded { $path }
discarded-path-backup-backup = Discarded { $path }. Backup: { $backup }
no-discarded-file-to-restore = No discarded file to restore
not-a-backup-of-this-repository = Not a backup of this repository
path-changed-since-it-was-discarded = { $path } changed since it was discarded; not overwriting it. The copy is { $backup }
path-contains-another-git-repository-use = { $path } contains another Git repository; use a terminal
path-has-files-that-git-tracks = { $path } has files that Git tracks; discard them one by one
path-is-not-a-path-inside = '{ $path }' is not a path inside the repository
path-is-not-a-regular-file = { $path } is not a regular file; use a terminal
path-is-over-50-mb-too = { $path } is over 50 MB, too large to back up; discard it in a terminal
path-is-reached-through-a-symbolic = { $path } is reached through a symbolic link; use a terminal
restored-path = Restored { $path }
that-folder-has-no-files-to = That folder has no files to discard

## crates/app-core/src/git/lists.rs

hash-is-not-a-commit = '{ $hash }' is not a commit
this-version-is-larger-than-2 = This version is larger than 2 MiB and is not shown

## crates/app-core/src/git/mod.rs

add-remote = Add remote
amend = Amend
apply-stash = Apply stash
branches = Branches
commit = Commit
delete-branch = Delete branch
discard = Discard
drop-stash = Drop stash
enter-a-commit-message-first = Enter a commit message first
fetch = Fetch
git-is-not-running = Git is not running
history = History
in-folder = {" "}in { $folder }
init = Init
new-branch = New branch
op-failed-error = { $op } failed: { $error }
op-failed-error-run-git-command = { $op } failed: { $error }. Run `git { $command }` in a terminal{ $where }.
open-a-note-in-the-folder = Open a note in the folder first
open-a-note-inside-a-repository = Open a note inside a repository first
pop-stash = Pop stash
pull = Pull
push = Push
remote = Remote
remotes = Remotes
remove-remote = Remove remote
rename-remote = Rename remote
stage = Stage
stage-all = Stage all
stage-hunk = Stage hunk
stash = Stash
stash-and-switch = Stash and switch
stashes = Stashes
switch-branch = Switch branch
switching-to-branch-would-overwrite-your = Switching to { $branch } would overwrite your changes
that-file-has-no-changes-to = That file has no changes to discard
that-file-is-not-inside-the = That file is not inside the repository
this-folder-is-already-in-a = This folder is already in a Git repository
this-folder-is-not-in-a = This folder is not in a Git repository
this-note-is-not-in-a = This note is not in a Git repository
undo-discard = Undo discard
unstage = Unstage
unstage-hunk = Unstage hunk
wait-for-the-running-op-to = Wait for the running { $op } to finish

## crates/app-core/src/git/model.rs

ahead-n = ahead { $n }
behind-n = behind { $n }
head-detached = HEAD (detached)

## crates/app-core/src/git/ops.rs

added-remote-remote = Added remote { $remote }
applied-and-dropped-the-stash = Applied and dropped the stash
applied-the-stash = Applied the stash
created-and-switched-to-branch = Created and switched to { $branch }
deleted-branch-branch = Deleted branch { $branch }
dropped-the-stash = Dropped the stash
error-your-changes-are-back = { $error }; your changes are back
error-your-changes-stay-in-the = { $error }; your changes stay in the stash: { $why }
fetched = Fetched
git-does-not-know-who-you = Git does not know who you are ({ $key } is not set). Run in a terminal: git config --global user.name "Your Name" and git config --global user.email you@example.com
git-timed-out-check-the-working = git timed out; check the working tree
init-runs-before-the-repository-checks = Init runs before the repository checks
no-local-changes-to-stash = No local changes to stash
only-regular-files-that-are-not = Only regular files that are not in conflict can be staged by hunk
pushed = Pushed
removed-remote-remote = Removed remote { $remote }
renamed-remote-from-to-to = Renamed remote { $from } to { $to }
staged-all-changes = Staged all changes
staged-hunk-in-path = Staged hunk in { $path }
staged-path = Staged { $path }
stashed-your-changes-and-switched-to = Stashed your changes and switched to { $branch }
stashed-your-changes-untracked-files-too = Stashed your changes, untracked files too, and switched to { $branch }
switched-to-branch = Switched to { $branch }
the-stash-list-changed-reopen-it = The stash list changed: reopen it
the-switch-did-not-run = The switch did not run
this-file-is-not-in-the = This file is not in the index, or it has conflicts
this-file-is-not-in-the-2 = This file is not in the last commit: unstage the whole file
this-note-is-too-large-for = This note is too large for hunk staging; stage the whole file
unstaged-hunk-in-path = Unstaged hunk in { $path }
unstaged-path = Unstaged { $path }
why-the-stash-is-kept = { $why }. The stash is kept

## crates/app-core/src/git/process.rs

git-exited-with-status = git exited with { $status }
git-timed-out = git timed out
git-was-not-found = git was not found
nothing-staged-to-commit = Nothing staged to commit

## crates/app-core/src/git/safety.rs

could-not-create-the-empty-hooks = could not create the empty hooks folder in the cache
enter-a-name = Enter a name
enter-a-url-or-a-path = Enter a URL or a path
git-could-not-read-this-repository = Git: could not read this repository's config
git-the-remote-remote-runs-a = Git: the remote { $remote } runs a command; run git in a terminal
git-this-repository-s-own-config = Git: this repository's own config sets { $key }; run git in a terminal
name-is-not-a-valid-name = '{ $name }' is not a valid name
this-is-not-a-url = This is not a URL
this-url-would-run-a-command = This URL would run a command
use-letters-digits-and-only = Use letters, digits, - _ and . only

## crates/app-core/src/git/worker.rs

could-not-start-git = could not start git
could-not-start-git-error = could not start git: { $error }

## crates/app-core/src/git_hunks.rs

could-not-split-the-file-into = Could not split the file into lines
that-change-is-already-staged = That change is already staged
that-change-is-not-staged = That change is not staged
the-committed-version-is-a-binary = The committed version is a binary file
the-note-changed-since-this-change = The note changed since this change was shown; try again
the-staged-version-is-a-binary = The staged version is a binary file

## crates/app-core/src/instances.rs

ask-at-the-next-start = Ask at the next start
cannot-open-a-new-window-error = Cannot open a new window: { $error }
keep = Keep
n-app-starts =
    { $n ->
        [one] { $n } app start
       *[other] { $n } app starts
    }
n-days =
    { $n ->
        [one] { $n } day
       *[other] { $n } days
    }
open-its-tabs = Open its tabs
open-workspace-name = Open workspace "{ $name }"
opened-the-first-n-the-others = Opened the first { $n }; the others are offered at the next start
start-empty-keep-a-copy = Start empty, keep a copy
the-file-of-this-workspace-cannot = The file of this workspace cannot be read. The tabs of this window are not kept.
the-file-of-workspace-name-cannot = The file of workspace "{ $name }" cannot be read: { $error }. It is left as it is.
the-other-window-of-this-workspace = The other window of this workspace is closed. Its tabs can be opened here.
these-untitled-notes-are-in-no = These untitled notes are in no saved session, for example after a crash. Open them?
these-untitled-notes-were-not-opened = These untitled notes were not opened or changed for { $time }. Move them to the trash?
this-untitled-note-is-open-in = This untitled note is open in another window
this-window-leaves-untitled-notes-in = This window leaves untitled notes in workspaces it showed before. They stay on disk and are offered at the next start.
this-workspace-is-also-open-in = This workspace is also open in another window. The tabs of this window are not kept.
try-again = Try again
untitled-notes-found = Untitled notes found
untitled-notes-in-other-workspaces = Untitled notes in other workspaces
unused-untitled-notes = Unused untitled notes
workspace-cannot-be-read = Workspace cannot be read

## crates/app-core/src/keymap.rs

add-a-caret = Add a caret
alt-click = Alt+click
continue-list-quote-or-accept-autocomplete = Continue list / quote, or accept autocomplete
ctrl-click = Ctrl+click
editor-add-caret-above = Editor: add caret above
editor-add-caret-below = Editor: add caret below
editor-bold = Editor: bold
editor-copy-line-down = Editor: copy line down
editor-copy-line-up = Editor: copy line up
editor-copy-selection-or-line-alt = Editor: copy selection or line (Alt)
editor-cut-selection-or-line-alt = Editor: cut selection or line (Alt)
editor-find-and-replace = Editor: find and replace
editor-find-next = Editor: find next
editor-find-previous = Editor: find previous
editor-follow-the-link-at-the = Editor: follow the link at the caret (Shift: new tab)
editor-inline-code = Editor: inline code
editor-insert-link = Editor: insert link
editor-italic = Editor: italic
editor-move-line-down = Editor: move line down
editor-move-line-up = Editor: move line up
editor-select-all-occurrences = Editor: select all occurrences
editor-select-next-occurrence = Editor: select next occurrence
editor-toggle-checkbox = Editor: toggle checkbox
editor-trigger-completion = Editor: trigger completion
editor-undo-last-cursor = Editor: undo last cursor
enter = Enter
enter-shift-enter-in-the-replace = Enter / Shift+Enter in the replace field
escape-with-several-carets = Escape with several carets
find-bar-replace-all = Find bar: replace all
follow-link-under-the-pointer-shift = Follow link under the pointer (Shift flips the new-tab choice)
indent-outdent-list-item-next-previous = Indent / outdent list item, next / previous table cell
keep-only-the-primary-caret = Keep only the primary caret
replace-and-go-to-the-next = Replace and go to the next match / go to the previous match
tab-shift-tab = Tab / Shift+Tab
unknown-command-id-in-keybindings = unknown command "{ $id }" in keybindings

## crates/app-core/src/keys.rs

needs-ctrl-or-alt-only-function = needs Ctrl or Alt (only function keys can be used alone)

## crates/app-core/src/newtab.rs

a-journey-of-a-thousand-miles = A journey of a thousand miles begins with a single step.
he-who-has-a-why-to = He who has a why to live can bear almost any how.
it-is-not-that-we-have = It is not that we have a short time to live, but that we waste a lot of it.
knowing-yourself-is-the-beginning-of = Knowing yourself is the beginning of all wisdom.
quotes-file-file-error = Quotes file { $file }: { $error }
quotes-file-file-has-no-quotes = Quotes file { $file } has no quotes
simplicity-is-the-ultimate-sophistication = Simplicity is the ultimate sophistication.
the-only-thing-we-have-to = The only thing we have to fear is fear itself.
the-unexamined-life-is-not-worth = The unexamined life is not worth living.
we-are-what-we-repeatedly-do = We are what we repeatedly do. Excellence, then, is not an act, but a habit.
well-begun-is-half-done = Well begun is half done.
what-we-think-we-become = What we think, we become.

## crates/app-core/src/palette_model.rs

closed = closed
command-is-not-available-here = { $command } is not available here
command-uses-its-default-shortcut-again = { $command } uses its default shortcut again
create-note-name = Create note '{ $name }'
current-2 = current
enter-insert-esc-close = Enter insert  |  Esc close
enter-open-ctrl-enter-new-tab = Enter open  |  Ctrl+Enter new tab  |  Esc close
enter-open-esc-close = Enter open  |  Esc close
enter-run-alt-enter-set-shortcut = Enter run  |  Alt+Enter set shortcut  |  right-click more  |  Esc close
enter-search-esc-close = Enter search  |  Esc close
enter-switch-ctrl-enter-new-window = Enter switch  |  Ctrl+Enter new window  |  Esc close
folder = Folder
in-folder-2 = in { $folder }
indexing-n-notes =
    { $n ->
        [one] Indexing... { $n } note
       *[other] Indexing... { $n } notes
    }
insert-a-template = Insert a template...
n-notes =
    { $n ->
        [one] { $n } note
       *[other] { $n } notes
    }
no-markdown-notes-in-the-template = No Markdown notes in the template folder { $folder }
not-indexed = not indexed
not-saved-to-a-folder = not saved to a folder
open = open
open-a-workspace-in-a-new = Open a workspace in a new window...
open-note-type-for-commands-for = Open note (type > for commands, # for tags)
press-the-new-shortcut-for-command = Press the new shortcut for { $command } (Esc cancels)
recent = recent
run-a-command = Run a command...
search-a-tag = Search a tag...
search-file-names-and-note-contents = Search file names and note contents
search-notes-for-text = Search notes for '{ $text }'
shortcuts-of-command-removed = Shortcuts of { $command } removed
switch-to-a-workspace = Switch to a workspace...
the-search-stopped-type-to-try = The search stopped. Type to try again.

## crates/app-core/src/plugins/module.rs

cannot-open-plugins-folder-error = Cannot open plugins folder: { $error }
cannot-uninstall-plugin-name-error = Cannot uninstall plugin { $name }: { $error }
n-new-plugins =
    { $n ->
        [one] { $n } new plugin
       *[other] { $n } new plugins
    }
plugin-command-id-is-not-available = Plugin command { $id } is not available
plugin-name-stopped-reason = Plugin { $name } stopped: { $reason }
plugins-are-turned-off-settings-plugins = Plugins are turned off (Settings > Plugins)
plugins-cannot-start-their-thread-error = Plugins cannot start their thread: { $error }
plugins-stopped = Plugins stopped
review = Review
uninstalled-plugin-name-its-folder-is = Uninstalled plugin { $name }; its folder is in the trash

## crates/app-core/src/prefetch.rs

cannot-start-background-reader = cannot start background reader
is-a-folder = is a folder
the-file-could-not-be-loaded = the file could not be loaded

## crates/app-core/src/remote_images.rs

the-image-is-larger-than-20 = the image is larger than 20 MB
the-server-answered-code = the server answered { $code }
the-server-did-not-send-an = the server did not send an image
the-server-redirects-to-an-address = the server redirects to an address that is not https
the-server-redirects-to-an-address-2 = the server redirects to an address in the local network
the-worker-crashed = the worker crashed
too-many-redirects = too many redirects

## crates/app-core/src/restart.rs

cannot-restart-error = Cannot restart: { $error }
cannot-restart-the-program-file-is = Cannot restart: the program file is gone

## crates/app-core/src/saver.rs

the-file-was-changed-by-another = the file was changed by another program

## crates/app-core/src/services.rs

formula-too-long-to-render-size = Formula too long to render ({ $size } KB, limit { $limit } KB)

## crates/app-core/src/setting_cmds.rs

browser-tab = Browser tab
current = Current
empty-note-start-typing = Empty note (start typing)
label-applies-after-restart = { $label } (applies after restart)
off = Off
on = On
open-settings-page = Open settings: { $page }
professional-mode-is-on-appearance-settings = Professional mode is on: appearance settings apply when you turn it off

## crates/app-core/src/settings_model.rs

a-deleted-note-s-tab-stays = A deleted note's tab stays open and shows the new-tab page
a-gutter-left-of-the-source = A gutter left of the source editor
a-new-plugin-or-one-asking = A new plugin, or one asking for more permissions, waits for Enable
a-picture-of-all-notes-and = A picture of all notes and the links between them
a-row-in-an-empty-tab = A row in an empty tab and an entry in the command palette
a-search-hit-you-jump-to-2 = A search hit you jump to pulses briefly
a-shell-in-a-tab = A shell in a tab
a-single-newline-is-a-line = A single newline is a line break (Obsidian); off joins lines (CommonMark)
a-smear-behind-the-moving-caret = A smear behind the moving caret, like Zed or Neovide
accent = Accent
also-draw-other-people-s-carets = Also draw other people's carets in the Markdown preview
also-load-installed-fonts-for-typst = Also load installed fonts for Typst
always = Always
animate-other-people-s-carets = Animate other people's carets
animation-speed = Animation speed
animations = Animations
animations-caret = Animations: caret
animations-file-tree = Animations: file tree
animations-menus = Animations: menus
animations-sidebar-slide = Animations: sidebar slide
animations-zoom = Animations: zoom
any-part-of-a-word = Any part of a word
app-starts = App starts
appearance = Appearance
arrow-keys-navigate-completion-popup = Arrow keys navigate completion popup
ask = Ask
ask-about-unused-untitled-notes-after = Ask about unused untitled notes after
ask-before-a-folder-dropped-on = Ask before a folder dropped on the window becomes a workspace folder
ask-first-the-dialog-s-checkbox = Ask first; the dialog's checkbox turns this off
ask-when-a-plugin-you-install = Ask when a plugin you install is already installed
attachment-location = Attachment location
attachment-specific-folder = Attachment specific folder
attachment-subfolder-name = Attachment subfolder name
attachments = Attachments
author-email-in-this-workspace = {"    "}Author email in this workspace
author-name-in-this-workspace = {"    "}Author name in this workspace
auto = Auto
auto-close-brackets-and-quotes = Auto-close brackets and quotes
auto-detects-latex-or-typst-per-2 = Auto detects LaTeX or Typst per formula; .typ notes stay Typst
automatic = Automatic
automatic-updates = Automatic updates
autoplay-d2-animations = Autoplay D2 animations
autosave = Autosave
autosave-delay-ms = Autosave delay (ms)
back-and-forward-buttons = Back and forward buttons
background-of-text-fields-and-of = Background of text fields and of the tab strip
behind-the-text-only = Behind the text only
big-notes = Big notes
big-notes-highlight-around-the-viewport = Big notes: highlight around the viewport only; off: plain text
block-quotes-in-the-editor = Block quotes in the editor
bold-text-in-the-editor = Bold text in the editor
bottom-of-viewport = Bottom of viewport
branch-in-the-status-bar-file = Branch in the status bar, file badges and gutter diff marks (system git)
browser-tabs = Browser tabs
built-in = Built-in
built-in-fast-or-typst-pages = Built-in (fast) or Typst (pages like the PDF export)
built-in-theme-or-a-file = Built-in theme or a file from the themes folder; each has light and dark
buttons-on-an-empty-tab-the = Buttons on an empty tab; the arrows or dragging reorder them
calendar = Calendar
calendar-also-find-daily-notes-in = Calendar: also find daily notes in subfolders of the daily notes folder
calendar-folder-under-the-first-workspace = Calendar: folder under the first workspace folder; empty = the folder itself
calendar-language = {"    "}Calendar language
calendar-language-of-the-month-and = Calendar: language of the month and weekday names
calendar-name-pattern-such-as-yyyy = Calendar: name pattern such as YYYY-MM-DD (Moment.js tokens); / makes subfolders
calendar-note-whose-text-starts-a-2 = Calendar: note whose text starts a new daily note; empty = a date heading
calendar-the-column-the-weeks-start-2 = Calendar: the column the weeks start with
calendar-workspace-folder-of-the-daily = Calendar: workspace folder of the daily notes and template; empty = the first
caret = Caret
caret-glide-ms = Caret glide (ms)
caret-height-from-0-1-top = Caret height from 0.1 (top) to 0.9 (bottom); 0.5 is centred
caret-position = Caret position
caret-trail = Caret trail
character = Character
check-and-notify = Check and notify
check-github-for-a-new-release = Check GitHub for a new release once a day
check-partly-formatted-words-whole = {"    "}Check partly formatted words whole
check-spelling-in-quote-callouts = {"    "}Check spelling in quote callouts
check-spelling-inside-quotation-marks = {"    "}Check spelling inside quotation marks
choose-source-live-or-preview-per = Choose Source, Live or Preview per half; off: Source | Preview
clicking-a-folder-with-a-note = Clicking a folder with a note named like it (Foo/Foo.md) opens that note
code-block-background-in-source-view = Code block background in Source view
code-colour = Code colour
code-highlighting = Code highlighting
collaboration = Collaboration
collapsed = Collapsed
colors = Colors
colour-code-blocks-in-preview-by = Colour code blocks in Preview by language
colour-files-from-the-snippets-folder-2 = Colour files from the snippets folder, laid over the theme by name
colour-of-your-caret-and-name = Colour of your caret and name in shared notes; empty = picked for you
comment-colour = Comment colour
comments-in-the-editor = Comments in the editor
complete-links-and-tags-while-typing = Complete links and tags while typing
complete-typst-symbols-or-latex-commands = Complete Typst symbols or LaTeX commands inside $...$; Tab or Enter accepts
completion = Completion
confirm-before-adding-a-dropped-folder = Confirm before adding a dropped folder
confirm-before-moving-to-trash = Confirm before moving to trash
confirm-before-replacing-a-plugin = Confirm before replacing a plugin
conflict-shortcut-is-also-used-by = Conflict: { $shortcut } is also used by { $commands }
copy-into-the-attachment-location = Copy into the attachment location
copy-them-to-the-attachment-location = Copy them to the attachment location, link the original, or ask each time
count-app-starts-or-days-since = Count app starts or days since an untitled note was last used
counted-in = {"    "}Counted in
custom = Custom
custom-search-address = {"    "}Custom search address
custom-title-bar = Custom title bar
cycle-view-mode-skips-modes-whose = Cycle view mode skips modes whose button is turned off
cycling-skips-hidden-view-modes = Cycling skips hidden view modes
d2-animation-speed = D2 animation speed
d2-blocks-as-images-off-shows = ```d2 blocks as images; off shows the code
d2-default = D2 default
d2-diagrams = D2 diagrams
d2-layout-engine = D2 layout engine
d2-program = D2 program
d2-program-file = D2 program file
d2-theme-dark = D2 theme (dark)
d2-theme-light = D2 theme (light)
daily-note-name-2 = {"    "}Daily note name
daily-note-template-2 = {"    "}Daily note template
daily-notes-folder-2 = {"    "}Daily notes folder
daily-notes-in-subfolders = {"    "}Daily notes in subfolders
daily-notes-workspace-folder = {"    "}Daily notes workspace folder
dark-2 = Dark
dark-mauve-default = Dark Mauve (default)
dark-mode = Dark mode
dark-mode-while-professional-mode-is = Dark mode while professional mode is on
days = Days
default-page-embed-height-px-0 = Default page embed height (px, 0 = natural)
default-view-mode = Default view mode
delete-the-copy = Delete the copy
deletes-stored-undo-histories-open-notes = Deletes stored undo histories, open notes' undo steps and the file change list
diagrams = Diagrams
dictionary-folders = {"    "}Dictionary folders
dimmed-images-behind-an-empty-tab = Dimmed images behind an empty tab, one picked at random per tab
dot-files-and-folders-in-the = Dot files and folders in the tree
double-click-on-a-table-opens = Double-click on a table opens its source
download-and-install-automatically = Download and install automatically
download-dictionaries = {"    "}Download dictionaries
draw-as-one-glyph-the-editor = Draw -> => != as one glyph (the editor needs a ligature font)
draw-the-editor-caret-in-the = Draw the editor caret in the preview too
dropdown-arrows-and-the-fade-in = Dropdown arrows and the fade-in of menus
dropped-or-pasted-name-already-exists = Dropped or pasted name already exists
editable-embed-depth = Editable embed depth
editor = Editor
editor-and-preview = Editor and preview
editor-background = Editor background
editor-font = Editor font
editor-font-file = Editor font file
editor-font-size = Editor font size
editor-text = Editor text
ellipsis-position = Ellipsis position (%)
embedded-pages-and-images-from-the = Embedded pages and images from the internet in notes in these folders load without asking
embedded-pages-iframes-videos-and-images = Embedded pages (iframes, videos) and images from the internet load without asking
embeds = Embeds
embeds-hover = Embeds & hover
embeds-inside-embeds-are-drawn-down = Embeds inside embeds are drawn down to this depth
emphasis-colour = Emphasis colour
empty-the-d2-found-on-path = Empty = the d2 found on PATH
end-space-fraction-of-viewport = End space (fraction of viewport)
excalidraw-drawings = Excalidraw drawings
exclude-patterns = Exclude patterns
excluded-folders = {"    "}Excluded folders
excluded-words = {"    "}Excluded words
export-settings-2 = Export settings
extensions = Extensions
extensions-offered-for-a-new-note = Extensions offered for a new note; the last one used is preselected
fallback-math-syntax-for-empty-blocks = Fallback math syntax for empty blocks
families-that-ship-with-the-app = Families that ship with the app
file-tree = File tree
files = Files
files-and-folders-with-the-hidden = Files and folders with the hidden or system attribute, such as desktop.ini
files-dropped-into-a-note-from = Files dropped into a note from outside the workspace
files-links = Files & links
files-that-are-not-markdown-typst = Files that are not Markdown, Typst or images
first-day-of-the-week = {"    "}First day of the week
folder-indent-px = Folder indent (px)
folder-notes = Folder notes
folders-opening-and-closing-with-the = Folders opening and closing, with the arrow turning
follow-the-app-language = Follow the app language
follow-the-calendar-language = Follow the calendar language
follow-the-system = Follow the system
follow-the-system-s-animation-setting = Follow the system's animation setting
font = Font
for-custom-s-stands-for-the = For Custom: %s stands for the search words, e.g. https://example.org/search?q=%s
for-diagrams-that-name-none = For diagrams that name none
for-diagrams-that-name-none-tala = For diagrams that name none; TALA is slow on big diagrams
for-diagrams-that-name-none-while = For diagrams that name none, while the app is dark
general = General
git = Git
git-author-email = {"    "}Git author email
git-author-email-for-this-workspace = Git: author email for this workspace only; empty = the one above
git-author-name = {"    "}Git author name
git-author-name-for-this-workspace = Git: author name for this workspace only; empty = the one above
git-email-on-commits-made-in-2 = Git: email on commits made in the app; empty = Git's user.email
git-ignore-repositories-in-these-folders = Git: ignore repositories in these folders and do not search them
git-integration = Git integration
git-name-on-commits-made-in-2 = Git: name on commits made in the app; empty = Git's user.name
git-untick-a-repository-to-hide-2 = Git: untick a repository to hide it from this workspace's Git panel
git-use-only-repositories-in-these = Git: use only repositories in these folders; empty = everywhere
graph-always-animate = Graph: always animate
graph-attachments-and-missing-notes = Graph: attachments and missing notes
graph-colour-by-tag = Graph: colour by tag
graph-colour-groups = Graph colour groups
graph-show-orphans = Graph: show orphans
graph-tag-gravity = Graph: tag gravity
graph-view-a-query-and-a = Graph view: a query and a colour per line, e.g. tag:project #f28e2b
graph-view-linked-files-that-are-2 = Graph view: linked files that are not notes, and missing notes
graph-view-notes-outside-every-group = Graph view: notes outside every group get a colour by first tag
graph-view-notes-with-the-same = Graph view: notes with the same first tag or colour group pull together
graph-view-notes-without-links = Graph view: notes without links
graph-view-the-nodes-keep-drifting-2 = Graph view: the nodes keep drifting; off: only while settling
hand-drawn-d2-diagrams = Hand-drawn D2 diagrams
heading-colour = Heading colour
heading-line-spacing = {"    "}Heading line spacing
headings-in-the-editor-and-the = Headings in the editor and the preview
height-of-pdf-and-typst-pages = Height of PDF and Typst pages without a size; 0 = their own
hidden-folders = Hidden folders
hidden-from-tree-and-quick-open = Hidden from tree and quick open but indexed, so links work (globs)
hide-extensions-in-file-tree = Hide extensions in file tree
hide-files-hidden-by-the-os = Hide files hidden by the OS
hide-folder-notes = Hide folder notes
hide-new-tab-images-and-quotes = {"    "}Hide new-tab images and quotes
hide-the-caret-trail = {"    "}Hide the caret trail
hide-the-performance-overlay = {"    "}Hide the performance overlay
high-contrast = High contrast
higher-makes-every-transition-faster-lower = Higher makes every transition faster, lower slower (1 = default)
highlight-the-link-target-in-the = Highlight the link target in the tree
highlight-the-target-of-a-hovered = Highlight the target of a hovered link in the tree
highlight-the-visible-part-of-big = Highlight the visible part of big notes
highlighting-size-limit-kib = Highlighting size limit (KiB)
hovering-a-folder-lists-the-notes = Hovering a folder lists the notes inside it (the first 20)
how-far-each-folder-level-is = How far each folder level is indented in the file tree
how-long-the-caret-glides-to = How long the caret glides to its new place (scaled by Animation speed)
how-long-the-trail-lags-behind = How long the trail lags behind the caret (0 = no trail)
how-many-recently-opened-notes-an = How many recently opened notes an empty tab lists; 0 hides the list
how-note-shows-inline-collapsed-to-2 = How ![[note]] shows: inline, collapsed to its title, or as a link
how-solid-the-smear-is-next = How solid the smear is next to the caret
idle-time-before-a-note-is = Idle time before a note is saved
ignore-colour-overrides-themes-and-snippets = {"    "}Ignore colour overrides, themes and snippets
import-export = Import & export
import-settings-2 = Import settings
indent-guides = Indent guides
inline = Inline
inline-code-and-fences-in-the = Inline code and fences in the editor
inline-html = Inline HTML
insert-spaces-for-tab = Insert spaces for Tab
installed-plugins = Installed plugins
interface = Interface
iron-sheets-links = iron-sheets links
italic-text-in-the-editor = Italic text in the editor
kanban-boards = Kanban boards
keep-both-adds-a-number-replace = Keep both adds a number, Replace moves the old file to the trash; folders are never replaced
keep-the-caret-line-at-a-2 = Keep the caret line at a fixed height while typing
keep-the-copy = Keep the copy
keep-the-tab-of-a-deleted = Keep the tab of a deleted note
keep-undo-history-after-closing = Keep undo history after closing
keyboard = Keyboard
keyword-colour = Keyword colour
keywords-in-the-editor = Keywords in the editor
l-or-t-at-the-corner = "L" or "T" at the corner of each $...$ formula
label-display-math-with-its-syntax = Label display math with its syntax
label-inline-math-with-its-syntax = Label inline math with its syntax
language = Language
language-of-the-interface-automatic-follows = Language of the interface; Automatic follows the system language
larger-notes-are-highlighted-only-around = Larger notes are highlighted only around the viewport (or not at all, see below)
latex-or-typst-over-each-formula = "LaTeX" or "Typst" over each $$...$$ formula
layout = Layout
leave-the-folder-note-out-of = Leave the folder note out of its folder's rows
left-out-of-everything-search-included = Left out of everything, search included; globs such as node_modules, *.bak
lenient-inline-math = Lenient inline math
let-the-system-open-iron-sheets = Let the system open iron-sheets:// links in this program
ligatures = Ligatures
ligatures-also-in-code-the-preview = Ligatures: also in code (the preview needs the editor font)
ligatures-as-arrows-in-preview-text = Ligatures: -> => != as arrows in preview text; copying keeps the typed text
ligatures-in-code = {"    "}Ligatures in code
ligatures-in-preview = {"    "}Ligatures in preview
light-2 = Light
light-or-dark-variant-of-the = Light or dark variant of the theme, or follow the system
light-theme-default-fonts-no-caret = Light theme, default fonts, no caret trail or new-tab extras; adjustable below
lilex-ligatures = Lilex (ligatures)
line-and-column = Line and column
line-breaks-as-typed = Line breaks as typed
line-height-as-a-multiple-of = Line height as a multiple of the font's, in editor and preview
line-spacing = Line spacing
link-a-note-to-itself = {"    "}Link a note to itself
link-colour = Link colour
link-only = Link only
link-the-original-file = Link the original file
links = Links
links-in-the-editor-the-preview = Links in the editor, the preview and the interface
linux-a-middle-click-pastes-the-2 = Linux: a middle click pastes the primary selection; off: nothing
list-line-spacing = {"    "}List line spacing
list-notes-in-folder-tooltips = List notes in folder tooltips
live = Live
live-button = {"    "}Live button
live-collaboration = Live collaboration
live-double-click-a-table-cell = Live: double-click a table cell to show the table's Markdown
live-mode-markdown-rendered-outside-the = Live mode: Markdown rendered outside the caret line; off: no Live mode
live-preview = Live preview
look-for-repositories-only-in-these = {"    "}Look for repositories only in these folders
m-2-twice-as-fast-0-5 = 2 = twice as fast, 0.5 = half as fast; exported files keep the speed of the diagram
mark-other-people-s-carets-on = Mark other people's carets on the scroll bar
mark-other-people-s-carets-on-2 = Mark other people's carets on the editor's scroll bar
markdown-preview-engine = Markdown preview engine
markdown-preview-fills-the-pane-instead = Markdown preview fills the pane instead of a 900 px column
markup-colour = Markup colour
markup-punctuation-in-the-editor = Markup punctuation in the editor
master-switch-off-makes-every-transition = Master switch: off makes every transition instant, whatever the switches below say
match-case = {"    "}Match case
match-headings = {"    "}Match headings
match-words = {"    "}Match words
math = Math
math-autocomplete = Math autocomplete
math-colour = Math colour
math-in-the-editor = Math in the editor
math-syntax = Math syntax
math-typst = Math & Typst
maximum-embed-depth = Maximum embed depth
maximum-embed-height-rows = Maximum embed height (rows)
maximum-width-of-embedded-pdf-and = Maximum width of embedded PDF and Typst pages
mermaid-blocks-as-images-off-shows = ```mermaid blocks as images; off shows the code
middle-click-pastes-the-selection = Middle-click pastes the selection
minimap = Minimap
minimap-width = {"    "}Minimap width
minimap-zoom = {"    "}Minimap zoom
minimum-length = {"    "}Minimum length
monday = Monday
month-grid-in-the-sidebar-a = Month grid in the sidebar; a click on a day opens its daily note
mouse-back-forward-buttons = Mouse back/forward buttons
mouse-buttons-4-and-5-go = Mouse buttons 4 and 5 go back and forward in the tab's history
mouse-wheel-scrolling-in-all-panes = Mouse-wheel scrolling in all panes (1 = default)
multiplies-the-line-spacing-on-bullet = Multiplies the line spacing on bullet, numbered and task list lines
multiplies-the-line-spacing-on-heading = Multiplies the line spacing on heading lines
name-hidden-show-it-again-in = { $name } hidden. Show it again in Settings > { $section }
name-shown-to-collaborators = Name shown to collaborators
names-in-the-tree-and-on = Names in the tree and on tabs drop these extensions
never = Never
never-look-for-repositories-in-these = {"    "}Never look for repositories in these folders
new-note-extensions = New note extensions
new-tab-background-image = {"    "}New-tab background image
new-tab-background-images = New-tab background images
new-tab-button = New tab button
new-tab-buttons = New-tab buttons
new-tab-page = New-tab page
new-tab-quote = {"    "}New-tab quote
new-tab-quotes = New-tab quotes
new-tab-quotes-one-per-line = New-tab quotes, one per line, optional ' - author'; empty = built-in
nn-dot-a-space-before-the-2 = $NN dot $ (a space before the closing $) is a formula too
no-file-dialog-is-available-on = No file dialog is available on this system: type the path
no-native-file-dialog-available = No native file dialog available
note-embeds-are-editable-down-to = ![[Note]] embeds are editable down to this depth; 0 = read-only
note-embeds-show-at-most-this-2 = ![[Note]] embeds show at most this many rows
note-names-titles-and-aliases-in = Note names, titles and aliases in text show as links; nothing is written
notes-with-front-matter-kanban-plugin-2 = Notes with front matter kanban-plugin show as a board in Preview
number-colour = Number colour
number-of-indexed-notes-indexing-progress = Number of indexed notes (indexing progress always shows)
numbers-in-the-editor = Numbers in the editor
off-a-diagram-moves-only-after = Off: a diagram moves only after you press its play button
off-gives-a-horizontal-scroll-bar = Off gives a horizontal scroll bar
off-other-people-s-carets-do = Off: other people's carets do not animate
off-the-system-browser-on-a-2 = Off: the system browser. On: a browser tab in its own window
off-the-tree-stays-put-ctrl = Off: the tree stays put; Ctrl+Shift+R reveals the note on demand
off-unfocused-panes-show-only-the = Off: unfocused panes show only the preview
offers-to-move-untitled-notes-to = Offers to move untitled notes to the trash that were not opened or changed for so long; 0 = never
office-documents-and-tables = Office documents and tables
on-a-block-per-word-in = On: a block per word in its colour. Off: a bar per line
on-save = On save
on-tab-types-spaces-off-tab = On: Tab types spaces. Off: Tab types a tab character
only-for-diagrams-the-built-in = Only for diagrams the built-in version cannot read
only-these-folders = {"    "}Only these folders
open-completion-when-typing-or-ctrl = Open completion when typing [[ or #; Ctrl+Space always opens it
open-links-in-a-new-tab = Open links in a new tab
open-web-links-in-a-browser = Open web links in a browser tab
optional-ttf-or-otf-file-used-2 = Optional TTF or OTF file used instead, also for bold and italic
order-and-visibility-of-sidebar-views = Order and visibility of sidebar views; hidden ones stay in the palette
other-file-types = Other file types
outline-the-file-of-the-link = Outline the file of the link under the caret, or its nearest shown folder
outline-the-file-of-the-wiki-2 = Outline the file of the wiki link under the mouse pointer
overview-of-the-note-at-the = Overview of the note at the editor's right edge; click or drag to scroll
page-embed-width-of-pane = Page embed width (% of pane)
page-preview-on-hover = Page preview on hover
pages = Pages
pages-typ-embeds-show-compiled-pages = Pages: .typ embeds show compiled pages. Source: the Typst code
palette-only = Palette only
panes-views = Panes & views
pdf-viewer = PDF viewer
personal-word-list = {"    "}Personal word list
plain-text-in-the-editor = Plain text in the editor
plugins = Plugins
points = Points
preview = Preview
preview-button = {"    "}Preview button
preview-font = Preview font
preview-font-file = Preview font file
preview-font-size = Preview font size
preview-prose-uses-the-editor-font = Preview prose uses the editor font family instead of the preview font
professional-mode-hides-the-f12-performance = Professional mode hides the F12 performance overlay
professional-mode-hides-the-new-tab = Professional mode hides the new-tab background image and quote
professional-mode-ignores-your-colours-theme = Professional mode ignores your colours, theme file and snippets
professional-mode-turns-the-caret-trail = Professional mode turns the caret trail off
professional-mode-uses-the-default-fonts = Professional mode uses the default fonts and font sizes
professional-theme = {"    "}Professional theme
program-a-new-terminal-runs-empty = Program a new terminal runs; empty: your default shell ($SHELL, on Windows PowerShell)
pulse-search-hits-when-jumping = Pulse search hits when jumping
quick-open-also-lists-folders-opening = Quick open also lists folders; opening one shows it in the file tree
quote-colour = Quote colour
quotes-file = Quotes file
random-one-per-tab-a-chosen = Random: one per tab; a chosen quote shows on every new tab
random-one-per-tab-a-chosen-2 = Random: one per tab; a chosen image shows on every new tab
re-render-diagrams = Re-render diagrams
readable-line-length-in-editor = Readable line length in editor
recent-notes-in-an-empty-tab = Recent notes in an empty tab
recording-cancelled = Recording cancelled
redraw-mermaid-d2-after-a-typing = Redraw Mermaid/D2 after a typing pause or on save; errors keep the last picture
render-characters-as-blocks = {"    "}Render characters as blocks
render-d2-diagrams = Render D2 diagrams
render-math-in-markdown = Render math in Markdown
render-mermaid-diagrams = Render Mermaid diagrams
reopen-the-tabs-of-the-last = Reopen the tabs of the last session when a workspace opens
replace-your-settings-with-an-exported = Replace your settings with an exported file or a config.json
repositories-in-the-git-panel = {"    "}Repositories in the Git panel
restore-session = Restore session
reveal-the-opened-note-in-the = Reveal the opened note in the file tree
rewrite-links-to-a-note-or = Rewrite links to a note or folder that is renamed or moved
row-height-inside-a-wrapped-line = Row height inside a wrapped line (at most the line spacing)
rows-of-a-wrapped-line-are = Rows of a wrapped line are as far apart as separate lines
run-sandboxed-wasm-plugins-from-the = Run sandboxed WASM plugins from the plugins folder once you enable each
same-folder-as-the-note = Same folder as the note
save-changed-notes-automatically = Save changed notes automatically
save-your-settings-shortcuts-and-this = Save your settings, shortcuts and this workspace's settings to a JSON file
saved-unsaved-draft-read-only = Saved, Unsaved, Draft, Read-only
saving = Saving
scale-factor-of-the-whole-interface = Scale factor of the whole interface
scroll-source-and-preview-together = Scroll source and preview together
scroll-space-above-the-first-line-2 = Scroll space above the first line, as a viewport fraction (0 = off)
scroll-space-below-the-last-line-2 = Scroll space below the last line, as a viewport fraction (0 = off)
scroll-speed = Scroll speed
search-engine = Search engine
search-folders = Search folders
searches-address-bar-text-in-a = Searches address-bar text in a browser tab that is not a web address
selected-rows-selection-and-quote-bar = Selected rows, selection and quote bar
settings-exported-to-path = Settings exported to { $path }
settings-imported = Settings imported
settings-imported-ignored-list = Settings imported; ignored: { $list }
share-notes-with-other-people-and = Share notes with other people and write in them together. Turning it off ends your shares; a joined note stays as a copy
shift-flips-the-choice-for-one = Shift flips the choice for one click
shortcut-not-set-reason = { $shortcut } not set: { $reason }
shortcut-set-for-command = { $shortcut } set for { $command }
show-a-hovered-note-link-in = Show a hovered note link in a popup: with Ctrl, always or never
show-a-random-quote-at-the = Show a random quote at the bottom of an empty tab
show-cursor-in-preview = Show cursor in preview
show-embeds-in-source = Show embeds in Source
show-excalidraw-files-and-their-embeds = Show .excalidraw files and their embeds as drawings. Off: .excalidraw.md files are plain notes
show-hidden-files = Show hidden files
show-kbd-sup-mark-and-similar = Show <kbd>, <sup>, <mark> and similar tags as formatting
show-line-numbers = Show line numbers
show-non-note-files = Show non-note files
show-open-random-note = Show 'Open random note'
show-other-people-s-carets-in = Show other people's carets in the preview
show-pdf-files-in-tabs-notes = Show PDF files in tabs, notes and page previews
show-svg-files-and-svg-pictures = Show .svg files and SVG pictures in notes. Off: .svg files are not opened as text and SVG pictures stay empty
show-word-excel-opendocument-csv-and = Show Word, Excel, OpenDocument, CSV and similar files
shown-at-your-caret-in-shared = Shown at your caret in shared notes; empty = Guest and a short id
shown-for-the-active-note = Shown for the active note
sidebar-button = Sidebar button
sidebar-toggle-left-of-back-and = Sidebar toggle left of Back and Forward; Ctrl+B still works
sidebar-views = Sidebar views
size-of-minimap-rows-1-lines = Size of minimap rows: 1 = lines 2 points high, characters 1 point wide
sketch-look-for-diagrams-that-do = Sketch look for diagrams that do not choose one
snippets = Snippets
source = Source
source-button = {"    "}Source button
source-split-and-preview-the-view = Source, Split and Preview; the View menu and the palette stay
source-view-shows-the-embedded-note = Source view shows the embedded note in a box below its ![[...]] line
spaces-per-indent-level-a-tab = Spaces per indent level; a tab character is drawn this wide
specific-folder = Specific folder
spell-check = Spell check
spell-check-a-word-is-right = Spell check: a word is right if any checked dictionary accepts it
spell-check-also-check-quote-and-2 = Spell check: also check > [!quote] and > [!cite] callouts
spell-check-also-check-words-between-2 = Spell check: also check words between quotation marks
spell-check-check-cre-ate-as = Spell check: check **Cre**ate as Create; off: each part on its own
spell-check-download-a-libreoffice-hunspell = Spell check: download a LibreOffice Hunspell dictionary into the settings folder
spell-check-folders-with-xx-xx = Spell check: folders with xx_XX.dic + .aff pairs; an earlier folder wins
spell-check-languages = {"    "}Spell check languages
spell-check-words-from-add-to = Spell check: words from Add to dictionary, one per line (word/endings for forms)
split = Split
split-button = {"    "}Split button
split-view-a-mode-for-each = Split view: a mode for each half
startup-session = Startup & session
status-bar = Status bar
status-bar-cursor-position = Status bar: cursor position
status-bar-note-count = Status bar: note count
status-bar-save-state = Status bar: save state
status-bar-word-and-character-count = Status bar: word and character count
status-bar-workspace-name = Status bar: workspace name
string-colour = String colour
strings-in-the-editor = Strings in the editor
strong-colour = Strong colour
stronger-text-and-border-colours-always = Stronger text and border colours; always on while Windows uses a contrast theme
subfolder-of-the-note-s-folder = Subfolder of the note's folder
sunday = Sunday
svg-pictures = SVG pictures
sym-name = #sym.name
symbol-panel-insert-mode = Symbol panel insert mode
sync-button = Sync button
synchronized-scroll-alignment = Synchronized scroll alignment
synchronized-scrolling-the-view-menu-and = Synchronized scrolling; the View menu and the palette stay
syntax-for-symbols-inserted-into-an = Syntax for symbols inserted into an empty formula (Math syntax Auto)
syntax-labels-in-the-source-view = Syntax labels in the source view too
syntax-labels-only-in-auto-mode = Syntax labels only in Auto mode
tab-bar = Tab bar
tab-width = Tab width
tag-colour = Tag colour
tags-in-the-editor = Tags in the editor
terminal = Terminal
terminal-shell = Terminal shell
text-size-of-the-interface-in = Text size of the interface in points; UI zoom scales everything on top
the-arrows-left-of-the-tabs = The arrows left of the tabs; Alt+Left and Alt+Right stay
the-interface-growing-or-shrinking-to = The interface growing or shrinking to a new UI zoom
the-labels-switched-on-above-next = The labels switched on above, next to the formulas' source in the editor
the-menu-bar-becomes-the-title = The menu bar becomes the title bar, without the system frame
the-next-to-the-tabs-ctrl = The + next to the tabs; Ctrl+T stays
the-sidebar-sliding-out-and-in = The sidebar sliding out and in with Ctrl+B
the-text-caret-gliding-to-its = The text caret gliding to its new place and fading as it blinks
the-workspace-button-the-workspace-menu = The workspace button; the Workspace menu stays
theme = Theme
thickness-of-the-smear-s-tail = Thickness of the smear's tail relative to the caret height, 0 to 1
thin-vertical-lines-at-each-indent = Thin vertical lines at each indent level in Source and Live
today-path = Today: { $path }
today-path-the-name-does-not = Today: { $path } (the name does not pin down one day, so the default is used)
toolbars = Toolbars
top-of-viewport = Top of viewport
top-space-fraction-of-viewport = Top space (fraction of viewport)
trail-length-ms = Trail length (ms)
trail-opacity = Trail opacity
trail-width-fraction-of-caret-height = Trail width (fraction of caret height)
trust-remote-content = Trust remote content
trusted-folders = Trusted folders
typewriter-caret-height-fraction-of-viewport = Typewriter caret height (fraction of viewport)
typing-or-adds-the-closing-one = Typing ( [ {"{"} " ' ` or $ adds the closing one
typst = Typst
typst-embeds-show = Typst embeds show
typst-math-in-and = Typst math in $...$ and $$...$$
typst-pdf = Typst (PDF)
ubuntu-sans-serif = Ubuntu (sans-serif)
ui-font-size = UI font size
ui-zoom = UI zoom
unchanged = Unchanged
underline-unknown-words-in-the-markdown = Underline unknown words in the Markdown editor; right-click for suggestions
undo-works-after-a-restart-unless-2 = Undo works after a restart unless another program changed the note; off deletes it
unfocused-panes-keep-their-view-mode = Unfocused panes keep their view mode
up-down-pick-a-completion-off = Up/Down pick a completion; off, they move the caret
update-links-on-rename = Update links on rename
updates = Updates
use-default-fonts-and-sizes = {"    "}Use default fonts and sizes
use-editor-font-in-preview = Use editor font in preview
use-system-fonts = Use system fonts
used-by-specific-folder-a-path = Used by "Specific folder": a path on disk
used-by-subfolder-of-the-note = Used by "Subfolder of the note's folder"; default assets
view-for-new-untitled-notes-while = View for new untitled notes while the default is Preview
view-for-untitled-notes = View for untitled notes
view-mode-buttons = View mode buttons
view-mode-switch-the-live-button = View mode switch: the Live button (Markdown, with the Live preview extension)
view-mode-switch-the-preview-button = View mode switch: the Preview button
view-mode-switch-the-source-button = View mode switch: the Source button
view-mode-switch-the-split-button = View mode switch: the Split button
view-used-when-a-note-is = View used when a note is opened
virtual-link-colour = Virtual link colour
virtual-links = Virtual links
virtual-links-also-link-a-note = Virtual links: also link a note's own name and headings inside that note
virtual-links-headings-count-as-names = Virtual links: headings count as names and open the note there
virtual-links-in-the-editor-and = Virtual links in the editor and the preview; follows the link colour until set
virtual-links-link-only-to-notes = Virtual links: link only to notes in these folders; empty = all
virtual-links-names-that-are-never = Virtual links: names that are never shown as a link (any case)
virtual-links-never-link-to-notes = Virtual links: never link to notes in these folders
virtual-links-only-text-in-the = Virtual links: only text in the same case as the note name
virtual-links-shorter-names-in-characters = Virtual links: shorter names (in characters) are never matched
virtual-links-whole-words-word-starts = Virtual links: whole words, word starts, or any part of a word
web-pages-in-a-tab-off = Web pages in a tab. Off: links open in the system browser
what-clicking-a-symbol-inserts = What clicking a symbol inserts
what-happens-to-your-copy-when = What happens to your copy when someone stops sharing with you
when-a-host-stops-sharing = When a host stops sharing
where-long-names-are-shortened-0 = Where long names are shortened: 0 at the start, 100 at the end
where-pasted-images-are-saved = Where pasted images are saved
which-point-stays-aligned-in-split = Which point stays aligned in split view: top, caret line or bottom
while-typing = While typing
whole-line = Whole line
whole-line-fills-the-row-behind-2 = Whole line fills the row behind code blocks, as in Live
whole-words = Whole words
width-of-the-minimap-in-points = Width of the minimap in points
with-a-fixed-math-syntax-every = With a fixed math syntax every formula has it anyway
with-animation-effects-turned-off-in = With animation effects turned off in Windows, show no animations here either
with-ctrl = With Ctrl
word-starts = Word starts
workspace-root-folder-of-the-note = Workspace root folder of the note
wrap-long-lines = Wrap long lines
wrap-the-editor-in-a-centred = Wrap the editor in a centred 900 px column
wrapped-line-spacing = {"    "}Wrapped line spacing
wrapped-lines-use-the-same-spacing = {"    "}Wrapped lines use the same spacing
your-caret-colour = Your caret colour
your-own-d2-program-draws-diagrams = Your own d2 program draws diagrams; it cannot read local files, but it loads web pictures

## crates/app-core/src/sidebar/links_model.rs

backlinks-n = Backlinks ({ $n })
finding-backlinks = Finding backlinks…
indexing-workspace = Indexing workspace...
name-line-line = { $name } — line { $line }
no-links = No links
no-note-open = No note open.
none = None.
not-indexed-yet-or-not-a = Not indexed yet (or not a note).
outgoing-n = Outgoing ({ $n })
tags-n = Tags ({ $n })
unresolved = {" "}(unresolved)

## crates/app-core/src/sidebar/moves.rs

a-delete-is-still-running-there = a delete is still running there, try again
a-link-was-left-unchanged-the = a link was left unchanged: the new name has # | [ ] ^ or < >
a-path-was-left-unchanged-it = a path was left unchanged: it is put together at run time or its file is now in another workspace folder
and-n-more-notes =
    { $n ->
        [one] … and { $n } more note
       *[other] … and { $n } more notes
    }
cannot-move-a-folder-into-itself = Cannot move a folder into itself
cannot-move-name-error = Cannot move { $name }: { $error }
could-not-edit = could not edit
could-not-update-links-in-n =
    { $n ->
        [one] Could not update links in { $n } note: { $list }
       *[other] Could not update links in { $n } notes: { $list }
    }
don-t-update = Don't update
its-paths-were-left-unchanged-a = its paths were left unchanged: a bracket, a quote, $ or ` in this note is not closed; undo, close it and move the file again
links-in-n-online-only-notes =
    { $n ->
        [one] Links in { $n } online-only note not checked
       *[other] Links in { $n } online-only notes not checked
    }
links-not-checked-still-indexing = Links not checked: still indexing
moved-n-items =
    { $n ->
        [one] Moved { $n } item
       *[other] Moved { $n } items
    }
moved-name-to-folder = Moved { $name } to { $folder }
moving-name = Moving { $name }…
n-links =
    { $n ->
        [one] { $n } link
       *[other] { $n } links
    }
name-is-moved-but-the-original = { $name } is moved, but the original is still there: { $error }
not-moved-the-workspace-changed-meanwhile = Not moved: the workspace changed meanwhile
opened-and-edited-meanwhile-its-file = opened and edited meanwhile; its file changed on disk
read-only = read-only
reading-the-notes = Reading the notes…
renamed-from-to-to = Renamed { $from } to { $to }
the-open-note-name-has-unsaved = the open note { $name } has unsaved text, save or close it first
update = Update
update-links = Update links
update-links-in-n-notes =
    { $n ->
        [one] Update links in { $n } note?
       *[other] Update links in { $n } notes?
    }
updated-links-in-notes = Updated { $links } in { $notes }
waiting-until-the-index-has-read = Waiting until the index has read the last changes…
waiting-until-the-links-of-the = Waiting until the links of the last move are updated…

## crates/app-core/src/sidebar/search_model.rs

hits-in-files = { $hits } in { $files }
indexing-workspace-2 = indexing workspace...
invalid-regular-expression-error = Invalid regular expression: { $error }
limit-of-n-reached = {" "}(limit of { $n } reached)
n-files =
    { $n ->
        [one] { $n } file
       *[other] { $n } files
    }
n-hits =
    { $n ->
        [one] { $n } hit
       *[other] { $n } hits
    }
n-online-only-files-not-searched =
    { $n ->
        [one] {" "}({ $n } online-only file not searched)
       *[other] {" "}({ $n } online-only files not searched)
    }
no-results-for-query = No results for '{ $query }'
search-failed-error = Search failed: { $error }
searching = , searching...
type-to-search-all-notes = Type to search all notes

## crates/app-core/src/spell.rs

affix-file-error = affix file: { $error }
dictionary-file-error = dictionary file: { $error }
encoding-set-is-not-supported-utf = encoding { $set } is not supported (UTF-8, ISO8859-1 and ISO8859-15 are)
not-valid-utf-8-error = not valid UTF-8: { $error }
spell-check-cannot-remove-dictionary-id = Spell check: cannot remove dictionary { $id }: { $error }
spell-check-cannot-remove-word-from = Spell check: cannot remove "{ $word }" from { $path }: { $error }
spell-check-cannot-save-word-to = Spell check: cannot save "{ $word }" to { $path }: { $error }
spell-check-cannot-start-its-thread = Spell check: cannot start its thread: { $error }
spell-check-dictionary-id-failed-and = Spell check: dictionary { $id } failed and is switched off
spell-check-dictionary-id-not-used = Spell check: dictionary { $id } not used: { $error }
the-dictionary-parser-crashed = the dictionary parser crashed

## crates/app-core/src/spell/download.rs

the-file-is-larger-than-64 = the file is larger than 64 MB
the-server-did-not-send-a = the server did not send a Hunspell dictionary
url-error = { $url }: { $error }

## crates/app-core/src/state.rs

cannot-open-a-new-note-error = Cannot open a new note: { $error }
cannot-save-settings-error = Cannot save settings: { $error }
cannot-save-workspace-error = Cannot save workspace: { $error }
ignored-keybindings-list = Ignored keybindings: { $list }
ignored-workspace-settings-list = Ignored workspace settings: { $list }
name-is-open-in-another-window = { $name } is open in another window and was left out here

## crates/app-core/src/statusbar_model.rs

draft = Draft
error-message = Error: { $message }
file-watching-limit-reached = File watching limit reached
index-failed-rescan = index failed: Rescan
indexing-n-files =
    { $n ->
        [one] indexing... ({ $n } file)
       *[other] indexing... ({ $n } files)
    }
ln-line-col-col = Ln { $line }, Col { $col }
loading-syntax-highlighting = Loading syntax highlighting…
n-chars =
    { $n ->
        [one] { $n } char
       *[other] { $n } chars
    }
n-words =
    { $n ->
        [one] { $n } word
       *[other] { $n } words
    }
opening-link = Opening link…
read-only-2 = Read-only
save-failed = Save failed
saving-2 = Saving…
sel-of-n-chars =
    { $n ->
        [one] { $sel } of { $n } char
       *[other] { $sel } of { $n } chars
    }
sel-of-n-words =
    { $n ->
        [one] { $sel } of { $n } word
       *[other] { $sel } of { $n } words
    }
some-changes-go-unnoticed-raise-fs = Some changes go unnoticed: raise fs.inotify.max_user_watches, then Rescan
unsaved = Unsaved

## crates/app-core/src/terminal.rs

a-program-is-still-running-in = A program is still running in this terminal. Closing the tab ends it.
a-program-is-still-running-in-2 = A program is still running in a terminal. Closing these tabs ends it.
a-program-is-still-running-in-3 = A program is still running in a terminal. Quitting ends it.
close-terminal = Close terminal?
quit-iron-sheets = Quit Iron Sheets?
the-shell-did-not-start = The shell did not start

## crates/app-core/src/theme_load.rs

and-n-more = {" "}and { $n } more
cannot-reload-themes-error = Cannot reload themes: { $error }
dark = dark
light = light
snippet-error = Snippet: { $error }
snippet-name-problems = Snippet { $name }: { $problems }
theme-error = Theme: { $error }
theme-name = Theme { $name }
theme-name-problems = Theme { $name }: { $problems }
who-low-contrast-mode-name-ratio = { $who }: low contrast ({ $mode }): { $name } { $ratio }:1, needs { $min }:1{ $more }

## crates/app-core/src/theme_model.rs

bad-colour-value-for-key = bad colour "{ $value }" for { $key }
unknown-key-key = unknown key { $key }

## crates/app-core/src/update.rs

file-lists-no-checksum-for-asset = { $file } lists no checksum for { $asset }
iron-sheets-version-is-up-to = iron sheets { $version } is up to date
no-release-is-published-yet = no release is published yet
the-download-does-not-match-its = the download does not match its checksum (expected { $want }, got { $got })
the-download-is-larger-than-256 = the download is larger than 256 MB
the-release-has-no-version-tag = the release has no version tag
update-check-failed-error = Update check failed: { $error }

## crates/app-core/src/vlinks.rs

no-virtual-link-at-the-caret = No virtual link at the caret
virtual-links-cannot-start-its-thread = Virtual links: cannot start its thread: { $error }

## crates/app-core/src/webview.rs

browser-message = Browser: { $message }
browser-window-closed = Browser window closed
browser-window-crashed-code = Browser window crashed ({ $code })
browser-window-crashed-code-reason = Browser window crashed ({ $code }): { $reason }
cannot-start-the-browser-helper-error = Cannot start the browser helper: { $error }
cannot-start-the-browser-helper-path = Cannot start the browser helper { $path }: { $error }
exit-code-code = exit code { $code }
killed = killed
no-browser-helper-at-path = No browser helper at { $path }
not-a-web-address-address-only = Not a web address: { $address } (only http and https pages open in a browser tab)
set-a-search-address-with-s = Set a search address with %s for the search words in Settings, General
the-app-binary-cannot-be-started = The app binary cannot be started as the browser helper ({ $path })
the-browser-helper-could-not-load = The browser helper could not load a library: on Linux it needs WebKitGTK 4.1 (libwebkit2gtk-4.1)
the-browser-helper-did-not-open = The browser helper did not open its window in { $seconds } s
the-browser-helper-ended-before-its = The browser helper ended before its window opened ({ $code })
the-page-could-not-be-painted = The page could not be painted in the tab

## crates/ui-egui/src/app.rs

another-program-is-using-the-clipboard = Another program is using the clipboard. Paste again
indexing-could-not-start-no-threads = Indexing could not start: no threads available
no-native-file-dialog-available-using = No native file dialog available; using the built-in folder browser
no-native-file-dialog-available-using-2 = No native file dialog available; using Quick Open
no-system-font-for-script-installed = No system font for { $script } installed
nothing-to-copy-the-note-is = Nothing to copy: the note is empty
rescan = Rescan
unsaved-text-could-not-be-kept = Unsaved text could not be kept.

## crates/ui-egui/src/collab.rs

a-shared-folder = a shared folder
a-shared-note = a shared note
active-shares = Active shares
and-n-more-2 =
    { $n ->
        [one] and { $n } more
       *[other] and { $n } more
    }
anyone-with-the-ticket-can-join-2 = Anyone with the ticket can join and edit; it holds your IP addresses. Stop sharing revokes it.
cancel = Cancel
cannot-open-the-folder-dialog-error = Cannot open the folder dialog: { $error }
chat = Chat
chat-n = Chat ({ $n })
chat-opens-when-someone-has-joined = Chat opens when someone has joined
choose-the-folder-in-the-system = Choose the folder in the system file dialog
click-to-open-the-comment = Click to open the comment
closes-the-copies-and-deletes-the = Closes the copies and deletes the folder from the shared folder
closes-the-copy-and-deletes-it = Closes the copy and deletes it from the shared folder
comment = Comment
comment-enter-posts-shift-enter-starts = Comment: Enter posts, Shift+Enter starts a new line
comments-n = Comments ({ $n })
connected = Connected
connecting-to-the-host = Connecting to the host...
copy-a-join-link-iron-sheets = Copy a join link (iron-sheets://join)
delete-my-copy = Delete my copy
details = Details
everyone-who-joined-is-disconnected = Everyone who joined is disconnected
failed-why = Failed: { $why }
file-line-line = { $file }, line { $line }
file-line-line-quote = { $file }, line { $line }: { $quote }
follow = Follow
go-to = Go to
highlight = Highlight
highlight-by-name = Highlight by { $name }
host-left-why = Host left ({ $why })
host-stopped-sharing = Host stopped sharing
hosting-folder = Hosting folder
hosting-note = Hosting note
join = Join
join-a-share = Join a share
joined-folder = Joined folder
joined-live-share-share = Joined live share: { $share }
joined-note = Joined note
keep-my-copy = Keep my copy
keep-your-copy-of-the-folder = Keep your copy of the folder as your own, or delete it?
keep-your-copy-of-the-note = Keep your copy of the note as your own, or delete it?
leave = Leave
link-copied-opening-it-offers-to = Link copied: opening it offers to join the share
message-enter-sends-shift-enter-starts = Message: Enter sends, Shift+Enter starts a new line
n-here =
    { $n ->
        [one] { $n } here
       *[other] { $n } here
    }
n-images-and-pdfs =
    { $n ->
        [one] { $n } image or PDF
       *[other] { $n } images and PDFs
    }
n-more-on-other-files-of =
    { $n ->
        [one] { $n } more on other files of this share
       *[other] { $n } more on other files of this share
    }
n-of-at-most-max-bytes = { $n } of at most { $max } bytes
n-replies =
    { $n ->
        [one] { $n } reply
       *[other] { $n } replies
    }
n-skipped =
    { $n ->
        [one] { $n } skipped
       *[other] { $n } skipped
    }
n-unread-messages =
    { $n ->
        [one] { $n } unread message
       *[other] { $n } unread messages
    }
name-kind-joining-connects-to-its = { $name } ({ $kind }). Joining connects to its host and shares your IP address with them.
new-comment = New comment
no-messages-yet = No messages yet
no-shared-note-open = no shared note open
nothing-is-shared = Nothing is shared
open-the-note-name-is-on = Open the note { $name } is on and scroll with them
or-scroll-yourself-or-press-esc = Or scroll yourself, or press Esc
password = Password
password-for-the-next-share-send = Password for the next share; send it apart from the ticket
password-optional = Password (optional)
password-protected = Password protected
pdf-page-page = PDF page { $page }
removes-the-comment-for-everyone-its = Removes the comment for everyone (its author or the host can)
reply = Reply
reply-enter-sends = Reply: Enter sends
resolve = Resolve
send = Send
share = Share
share-folder-2 = Share folder
share-this-folder-live = Share this folder live
share-this-note = Share this note
share-this-note-live = Share this note live
shared-live-by-host-share = Shared live by { $host }: { $share }
shared-live-by-you-share = Shared live by you: { $share }
sharing-a-folder-also-sends-the = Sharing a folder also sends the images and PDFs in it and its subfolders
show-name-s-caret = Show { $name }'s caret
starting-the-network = Starting the network...
stop-following = Stop following
stop-sharing = Stop sharing
stopped-at-the-limit-of-max = stopped at the limit of { $max }
the-commented-text-is-not-here = (the commented text is not here yet)
ticket-or-iron-sheets-join-link = Ticket or iron-sheets://join link
waiting-for-guests = Waiting for guests
with-names = With { $names }
you = You

## crates/ui-egui/src/command.rs

a-diagram-is-still-being-exported-2 = A diagram is still being exported. If you quit now, the export is stopped.
cannot-copy-to-the-clipboard-error = Cannot copy to the clipboard: { $error }
copied-as-file = Copied as file
opening-the-system-dialog = Opening the system dialog...

## crates/ui-egui/src/d2_export.rs

a-diagram-is-still-being-exported = A diagram is still being exported
export-2 = Export
export-cancelled = Export cancelled
export-d2-diagram-2 = Export D2 diagram
export-failed-error = Export failed: { $error }
exported-n-files-path-and-next = Exported { $n } files: { $path } and next to it
exported-path = Exported: { $path }
exporting-the-diagram = Exporting the diagram...
moves-when-the-diagram-sets-animate = Moves when the diagram sets animate-interval; else one file per board
mp4-and-webm-need-ffmpeg-which = MP4 and WebM need ffmpeg, which was not found
not-in-the-file-because-they = Not in the file, because they are not loaded: { $names }
one-file-per-board = One file per board
one-page-per-board-with-links = One page per board, with links
plain-text = Plain text
plays-all-boards-and-moving-edges = Plays all boards and moving edges
stop-the-export = Stop the export
the-export-stopped = the export stopped

## crates/ui-egui/src/dialogs.rs

add-folder-to-workspace-2 = Add folder to workspace
add-this-extension-to-the-list = Add this extension to the list
always-use-this-option = Always use this option
browse = Browse…
cannot-export-settings-error = Cannot export settings: { $error }
cannot-import-settings-error = Cannot import settings: { $error }
choose-the-place-in-the-system = Choose the place in the system file dialog
create-folder = Create folder
create-workspace = Create workspace
do-not-show-again = Do not show again
don-t-save = Don't save
file-extension = File extension
filter-folders = Filter folders
finish-or-cancel-the-system-file = Finish or cancel the system file dialog first
folder-folder = Folder: { $folder }
folder-path = Folder path
go = Go
go-to-this-folder = Go to this folder
in-folder-folder = In folder: { $folder }
iron-sheets-had-to-stop-error = iron sheets had to stop: { $error }{"\u000A"}{"\u000A"}If this happens at every start, update the graphics driver. Details are in { $path }
loading = Loading...
move = Move
name-must-not-be-empty = Name must not be empty
no-folder-matches-the-filter = No folder matches the filter
no-native-file-dialog-available-pick = No native file dialog available; pick a folder from the list
not-a-folder = Not a folder
notes = Notes
open-file-2 = Open file
other-extension = Other extension
select-folder = Select folder
select-this-folder = Select this folder
type-a-line-number = Type a line number
unsaved-changes = Unsaved changes

## crates/ui-egui/src/dock/area.rs

another-file-tree-in-a-new = Another file tree in a new window
close-title = Close { $title }
drag-a-view-here-or-pick = Drag a view here, or pick one above
main-area = Main area
main-window = Main window
move-to = Move to
new-window = New window
not-saved-to-a-folder-yet = Not saved to a folder yet (Ctrl+S)
resize-the-panes = Resize the panes
title-not-saved-any-more = { $title }, not saved any more
title-shared-live = { $title }, shared live
view-panel = { $view } panel

## crates/ui-egui/src/dock/mod.rs

an-empty-tab-stays-in-the = An empty tab stays in the main window
nothing-to-move-the-tab-is = Nothing to move: the tab is alone in its pane or already there
release-to-open-in-a-new = Release to open in a new window
the-right-sidebar-is-empty-move = The right sidebar is empty; move a tab or a view there first
the-tab-is-already-alone-in = The tab is already alone in its window
unsaved-changes-in-name-answer-in = Unsaved changes in { $name }: answer in the main window

## crates/ui-egui/src/dock/windows.rs

could-not-open-a-window-its =
    { $n ->
        [one] Could not open a window; its { $n } tab moved to the main window (Move to new window in a tab's menu tries again)
       *[other] Could not open a window; its { $n } tabs moved to the main window (Move to new window in a tab's menu tries again)
    }

## crates/ui-egui/src/editor/ctxmenu.rs

add-to-dictionary = Add to dictionary
add-to-workspace-dictionary = Add to workspace dictionary
align-center = Align center
align-left = Align left
align-right = Align right
bold = Bold
clear-column = Clear column
clear-row = Clear row
code = Code
convert-to-real-link = Convert to real link
delete-column = Delete column
delete-row = Delete row
format = Format
format-table = Format table
insert-column-left = Insert column left
insert-column-right = Insert column right
insert-link = Insert link
insert-row-above = Insert row above
insert-row-below = Insert row below
insert-wiki-link = Insert wiki link
italic = Italic
looking-for-suggestions = Looking for suggestions...
no-alignment = No alignment
no-misspelled-word-at-or-before = No misspelled word at or before the caret
no-suggestions = No suggestions
open-in-new-tab = Open in new tab
open-link = Open link
paste-as-plain-text = Paste as plain text
strikethrough = Strikethrough

## crates/ui-egui/src/editor/embed.rs

cannot-open-pdf-error = Cannot open PDF: { $error }
cannot-read-the-note-error = Cannot read the note: { $error }
click-edit-the-embed-line-ctrl = Click: edit the embed line; Ctrl+click: open the note
collapse-name = Collapse { $name }
ctrl-click-to-open = Ctrl+click to open
embed-cycle-this-note-is-already = Embed cycle: this note is already shown above
embed-depth-limit-open-the-note = Embed depth limit: open the note to see it
encrypted-pdf = Encrypted PDF
expand-name = Expand { $name }
name-not-found = "{ $name }" not found
not-a-markdown-note-ctrl-click = Not a Markdown note: Ctrl+click the title to open it
open-externally = Open externally

## crates/ui-egui/src/editor/features.rs

could-not-save-the-pasted-image = Could not save the pasted image: { $error }
images-can-be-pasted-into-markdown = Images can be pasted into Markdown and Typst notes only
save-the-note-first-to-paste = Save the note first to paste images
saved-name-but-its-note-is = Saved { $name }, but its note is gone or read-only: link not inserted
saved-name-but-the-link-could = Saved { $name }, but the link could not be inserted
the-attachment-folder-is-outside-the = The attachment folder is outside the workspace: the image link will not resolve in the preview
the-note-has-changed-paste-the = The note has changed: paste the picture again after saving
until-the-note-is-saved-only = Until the note is saved, only the last picture is kept

## crates/ui-egui/src/editor/find.rs

find = Find
find-in-selection = Find in selection
match-case-2 = Match case
next = Next
previous = Previous
regular-expression = Regular expression
replace-all = Replace all
replace-with = Replace with
show-hide-replace = Show/hide replace

## crates/ui-egui/src/editor/fold.rs

fold-heading = Fold heading
unfold-heading = Unfold heading

## crates/ui-egui/src/editor/live.rs

add-column = Add column
add-row = Add row
column = Column
drag-to-move-click-for-more = Drag to move, click for more
edit-source = Edit source
more = More
row = Row

## crates/ui-egui/src/editor/mod.rs

cannot-link-name-rename-it-without = Cannot link "{ $name }": rename it without # | ^ [ ]
the-index-is-busy-drop-the = The index is busy: drop the file again

## crates/ui-egui/src/editor/view.rs

copied-count-images-from-your-disk = Copied { $count } images from your disk
count-pasted-images-could-not-be = { $count } pasted images could not be saved: { $error }
live-preview-is-off-above-size = Live preview is off above { $size } KB (the highlight limit): the note is shown as source
note-editor = Note editor
paste-refused-size-mb-is-above = Paste refused: { $size } MB is above the { $limit } MB limit
pasted = Pasted
pasting-waiting-for-the-clipboard = Pasting: waiting for the clipboard…
that-undo-step-is-outside-this = That undo step is outside this embedded section: open the note to undo it
the-clipboard-did-not-answer-pasted = The clipboard did not answer: pasted as plain text
the-paste-was-dropped-the-editor = The paste was dropped: the editor lost focus

## crates/ui-egui/src/editor/wiki.rs

listing-files = Listing files...
listing-headings = Listing headings...

## crates/ui-egui/src/file_check.rs

no-images-in-this-folder = no images in this folder

## crates/ui-egui/src/git_dialogs.rs

back-to-the-list = Back to the list
branch = Branch
cancel-rename = Cancel rename
create-branch-name = Create branch { $name }
create-branch-name-from-current = Create branch { $name } from { $current }
delete = Delete
delete-branch-name = Delete branch { $name }
delete-the-branch-name-only-a = Delete the branch { $name }? Only a fully merged branch can be deleted (git branch -d); git says no otherwise.
drop = Drop
drop-stash-index-message-its-changes = Drop stash@{"{"}{ $index }{"}"} ({ $message })? Its changes are gone for good unless you still have the commit id { $id }.
enter-apply-keeps-it-ctrl-enter = Enter: apply (keeps it)   Ctrl+Enter: pop   Alt+Delete: drop   Esc: close
enter-open-that-version-read-only = Enter: open that version, read-only   Esc: close   Newest { $n } commits, renames followed
enter-switch-or-create-alt-delete = Enter: switch or create   Alt+Delete: delete a merged branch   Esc: close
fetch-all = Fetch all
fetch-name = Fetch { $name }
fetching = Fetching...
history-of-name = History of { $name }
if-it-asks-for-a-password = If it asks for a password, run `git fetch` in a terminal.
include-untracked-files = Include untracked files
loading-branches = Loading branches...
loading-history = Loading history...
loading-remotes = Loading remotes...
loading-stashes = Loading stashes...
loading-this-version = Loading this version...
new-remote = New remote
new-remote-name = New remote name
no-branches-yet-commit-first-then = No branches yet: commit first, then branches appear here.
no-commits-touch-this-file-yet = No commits touch this file yet.
no-remotes-yet-add-one-below = No remotes yet. Add one below.
no-stashes-yet = No stashes yet.
read-only-this-version-is-not = Read-only: this version is not written to disk.
remote-name = Remote name
remote-url = Remote URL
remotes-of-repo = Remotes of { $repo }
remove = Remove
remove-remote-name = Remove remote { $name }
remove-the-remote-name-its-remote = Remove the remote { $name }? Its remote-tracking branches are deleted from this repository; the server is not touched.
rename-name-to = Rename { $name } to
rename-remote-name = Rename remote { $name }
rename-to-this-name = Rename to this name
stash-the-current-changes = Stash the current changes
stash-the-current-changes-as-message = Stash the current changes as { $message }
stashes-of-repo-filter-or-type = Stashes of { $repo }: filter, or type a message for a new stash
switch-branch-of-repo-or-type = Switch branch of { $repo }, or type a new branch name
the-current-branch-cannot-be-deleted = The current branch cannot be deleted: switch to another one first
this-version-is-empty = This version is empty.

## crates/ui-egui/src/git_hunk.rs

add-this-change-to-the-index = Add this change to the index, whatever else is staged
added-lines-lines =
    { $n ->
        [one] Added line { $lines }
       *[other] Added lines { $lines }
    }
change-in-the-note = Change in the note
changed-lines-lines =
    { $n ->
        [one] Changed line { $lines }
       *[other] Changed lines { $lines }
    }
changes-are-being-updated-try-again = Changes are being updated, try again in a moment
close-esc = Close (Esc)
deleted-n-lines-after-line-line =
    { $n ->
        [one] Deleted { $n } line after line { $line }
       *[other] Deleted { $n } lines after line { $line }
    }
n-more-lines =
    { $n ->
        [one] {"."}.. { $n } more line
       *[other] {"."}.. { $n } more lines
    }
next-change-in-this-note = Next change in this note
next-n = Next (N)
no-changes-against-the-last-commit = No changes against the last commit in this note
previous-change-in-this-note = Previous change in this note
previous-p = Previous (P)
put-the-last-commit-s-lines = Put the last commit's lines back in the note (Undo undoes it)
revert-hunk-r = Revert hunk (R)
stage-hunk-s = Stage hunk (S)
take-this-change-out-of-the = Take this change out of the index again
the-file-is-new-there-is = The file is new: there is nothing to revert to
the-file-is-not-in-the = The file is not in the index yet: stage the file first
unstage-hunk-u = Unstage hunk (U)

## crates/ui-egui/src/graph.rs

attachments-and-missing-notes = Attachments and missing notes
click-to-open-ctrl-click-in = Click to open, Ctrl+click in a new tab; drag to pin, right-click to release
depth = Depth
filter-name-tag-x-path-x = Filter: name, tag:x, path:x
global = Global
graph-notes-nodes-links-links = Graph: { $notes } nodes, { $links } links
indexing-notes = Indexing notes…
laying-out-the-graph = Laying out the graph…
local = Local
missing-note-click-to-create-it = Missing note: click to create it
no-folders-in-this-workspace-add = No folders in this workspace: add one to see its notes
no-links-between-notes-yet-turn = No links between notes yet: turn on Orphans to see every note
no-links-between-these-notes-yet = No links between these notes yet
no-notes-in-this-workspace = No notes in this workspace
no-notes-match-the-filter = No notes match the filter
open-a-note-to-see-its = Open a note to see its local graph
orphans = Orphans
tag-colours = Tag colours
tag-gravity = Tag gravity
the-graph-view-could-not-start = The graph view could not start its worker: { $error }
the-graph-view-could-not-start-2 = The graph view could not start

## crates/ui-egui/src/image_grip.rs

resize-image = Resize image

## crates/ui-egui/src/kanban.rs

add-card = Add card
add-lane = Add lane
add-lane-after = Add lane after
board-change-refused-error = Board change refused: { $error }
card-text = Card text
delete-lane = Delete lane
delete-this-lane-and-its-n =
    { $n ->
        [one] Delete this lane and its { $n } card?
       *[other] Delete this lane and its { $n } cards?
    }
lane-menu = Lane menu
move-lane-name = Move lane { $name }
rename-lane = Rename lane

## crates/ui-egui/src/menu.rs

active-note = Active note
d2-diagram = D2 diagram...
edit = Edit
editor-mode = Editor mode
file = File
help = Help
hide-sidebar = Hide sidebar
import-export-settings = Import / export settings
leave-share = Leave share
move-tab-to = Move tab to
move-to-folder-2 = Move to folder...
no-folders = No folders
one-place-to-the-left = One place to the left
one-place-to-the-right = One place to the right
other-formats = Other formats...
outline = Outline
panes = Panes
pdf = PDF...
remove-folder = Remove folder
rename-2 = Rename...
reveal-in-file-tree = Reveal in file tree
search = Search
show-only-its-folder-in-the = Show only its folder in the file tree
show-sidebar = Show sidebar
switch-workspace = Switch workspace
symbols = Symbols
tags = Tags
undo-remove-folder-name = Undo remove folder '{ $name }'
view = View
workspace = Workspace
zoom = Zoom

## crates/ui-egui/src/newtab.rs

new-tab-background-image-file-error = New-tab background image { $file }: { $error }
new-tab-image-folder-folder-error = New-tab image folder { $folder }: { $error }
reading-a-new-tab-file-failed = Reading a new-tab file failed

## crates/ui-egui/src/office_exact.rs

exact-view = Exact view
program-could-not-show-the-file = { $program } could not show the file: { $error }
program-is-preparing-the-pages = { $program } is preparing the pages...
shows-the-pages-as-program-prints = Shows the pages as { $program } prints them; { $program } must be installed
this-file-was-downloaded-from-the = This file was downloaded from the internet. If you trust it, allow it in its Windows properties first

## crates/ui-egui/src/os_clip.rs

the-clipboard-cannot-be-read = the clipboard cannot be read
the-clipboard-thread-stopped = the clipboard thread stopped
too-large-for-this-clipboard = too large for this clipboard

## crates/ui-egui/src/os_session.rs

some-notes-are-not-saved-yet = Some notes are not saved yet

## crates/ui-egui/src/palette.rs

not-available = not available
quick-switcher = Quick switcher
remove-shortcuts = Remove shortcuts
reset-shortcut-to-default = Reset shortcut to default
set-shortcut-alt-enter = Set shortcut… (Alt+Enter)

## crates/ui-egui/src/pdf/mod.rs

actual-size-100 = Actual size (100%)
cannot-start-pdf-renderer-error = Cannot start PDF renderer: { $error }
copy-link-to-page = Copy link to page
copy-link-to-selection = Copy link to selection
everyone-in-the-share-who-has = Everyone in the share who has this PDF sees it
find-in-pdf = Find in PDF
fit-height = Fit height
fit-page-height-to-pane = Fit page height to pane
fit-page-width-to-pane = Fit page width to pane
fit-width = Fit width
invert = Invert
invert-page-colors-for-dark-mode = Invert page colors for dark mode
n-pages-unreadable =
    { $n ->
        [one] { $n } page unreadable
       *[other] { $n } pages unreadable
    }
next-page = Next page
no-text-in-this-pdf = No text in this PDF
no-text-layer-scanned-pdf-nothing = No text layer (scanned PDF): nothing to search
open-in-the-default-app = Open in the default app
page-n = Page { $n }
page-n-of-m = Page { $n } of { $m }
page-number = Page number
password-protected-pdf-files-are-not = Password-protected PDF files are not supported.
pdf-has-no-pages = PDF has no pages
previous-page = Previous page
the-text-of-this-page-cannot = The text of this page cannot be read
this-page-cannot-be-drawn = This page cannot be drawn
thumbnails = Thumbnails
toggle-page-thumbnails = Toggle page thumbnails

## crates/ui-egui/src/plugin_pane.rs

no-plugin-provides-the-pane-pane = No plugin provides the pane { $pane }
plugin-name-is-not-enabled = Plugin { $name } is not enabled
reading-the-plugins-folder = Reading the plugins folder...
reload = Reload
settings-plugins = Settings > Plugins

## crates/ui-egui/src/preview/excalidraw.rs

cannot-show-drawing-error = Cannot show drawing: { $error }
cannot-show-image-error = Cannot show image: { $error }
cannot-start-the-renderer-error = Cannot start the renderer: { $error }
edit-drawing-source-ctrl-e = Edit drawing source (Ctrl+E)
edit-externally = Edit externally
empty-excalidraw-drawing = Empty Excalidraw drawing
fit = Fit
fit-the-drawing-to-the-pane = Fit the drawing to the pane
render-error-showing-previous-error = Render error (showing previous): { $error }
rendering-failed-unexpectedly = Rendering failed unexpectedly
this-drawing-has-no-visible-elements = This drawing has no visible elements.
view-source = View source

## crates/ui-egui/src/preview/markdown.rs

back-to-the-text = Back to the text
click-to-open-excalidraw-drawing = Click to open Excalidraw drawing
document-not-loaded = Document not loaded
footnote-name = Footnote { $name }
full-width = Full width
fullscreen = Fullscreen
image = Image
open-in-new-window = Open in new window
open-in-system-browser = Open in system browser
rendered-as-name = Rendered as { $name }
show-in-source = Show in source
updating-preview = Updating preview…

## crates/ui-egui/src/preview/md/d2_export.rs

ffmpeg-was-not-found-on-path = ffmpeg was not found on PATH
the-animation-would-be-longer-than = The animation would be longer than 10 minutes
too-large-to-be-drawn-as = Too large to be drawn as text
too-short-to-be-seen-as = Too short to be seen as text: { $lines }

## crates/ui-egui/src/preview/md/d2_features.rs

name-has-a-fixed-place-top = { $name } has a fixed place (top, left). The layout engine { $engine } cannot keep it, only tala can.
name-holds-other-shapes-and-has = { $name } holds other shapes and has a fixed width or height. The layout engine { $engine } cannot keep it, elk and tala can.
name-is-to-stand-near-another = { $name } is to stand near another shape. The layout engine { $engine } cannot do that, only tala can.
name-joins-a-shape-that-holds = { $name } joins a shape that holds others with itself or with one of them. The layout engine { $engine } cannot draw that well, elk and tala can.

## crates/ui-egui/src/preview/md/d2_file.rs

empty-diagram-write-for-example-a = Empty diagram. Write for example: a -> b
too-large-to-draw-as-a = Too large to draw as a diagram; Source view shows the file

## crates/ui-egui/src/preview/md/d2_files.rs

the-workspace-folders-have-no-such = the workspace folders have no such file, or it is larger than 1 MB

## crates/ui-egui/src/preview/md/d2_limits.rs

a-formula-in-the-diagram-is = a formula in the diagram is nested too deeply
the-diagram-has-too-many-or = the diagram has too many or too long names
the-texts-and-tables-in-the = the texts and tables in the diagram are longer than 32 kB in all

## crates/ui-egui/src/preview/md/d2_newer.rs

style-fill-pattern-color-color-is = style.fill-pattern.color: { $color } is not a colour

## crates/ui-egui/src/preview/md/d2_own.rs

error-your-d2-program-may-draw = { $error }. Your d2 program may draw it: Settings, D2 program
the-animation-is-too-large = the animation is too large

## crates/ui-egui/src/preview/md/d2_picture.rs

drawing-it-takes-too-long = drawing it takes too long
only-one-board-is-shown-without = Only one board is shown, without the animation: { $error }
the-boards-change-without-a-transition = The boards change without a transition: { $error }
there-is-nothing-to-draw = there is nothing to draw

## crates/ui-egui/src/preview/md/d2_render.rs

there-is-no-theme-id = there is no theme { $id }

## crates/ui-egui/src/preview/md/d2_scene.rs

the-diagram-is-too-large = the diagram is too large

## crates/ui-egui/src/preview/md/d2_tie.rs

what-this-layout-draws-no-line = { $what }: this layout draws no line here

## crates/ui-egui/src/preview/md/diagram.rs

diagram = Diagram
main-board = Main board

## crates/ui-egui/src/preview/md/embed.rs

n-more-lines-2 =
    { $n ->
        [one] … { $n } more line
       *[other] … { $n } more lines
    }

## crates/ui-egui/src/preview/md/html_file.rs

no-text-in-this-page-source = No text in this page; Source view shows the file
simplified-preview-no-scripts-styles-or = Simplified preview: no scripts, styles or remote content
the-preview-could-not-be-built = The preview could not be built; Source view shows the file
too-large-for-the-simplified-preview = Too large for the simplified preview ({ $size } MB); open it in the browser

## crates/ui-egui/src/preview/md/images.rs

the-image-has-too-many-pixels = the image has too many pixels

## crates/ui-egui/src/preview/md/layout.rs

embed-cycle = (embed cycle)
excalidraw-drawing-could-not-be-rendered = Excalidraw drawing could not be rendered: { $error }
kind-from-host-not-loaded = { $kind } from { $host }, not loaded
target-loading = » { $target } (loading)

## crates/ui-egui/src/preview/md/mermaid.rs

d2-diagram-could-not-be-rendered = D2 diagram could not be rendered: { $error }
mermaid-diagram-could-not-be-rendered = Mermaid diagram could not be rendered: { $error }
mermaid-diagram-is-not-drawn-completely = Mermaid diagram is not drawn completely: { $what }
mermaid-is-not-built-in-cargo = Mermaid is not built in (cargo feature `mermaid`)

## crates/ui-egui/src/preview/md/mermaid_render.rs

d2-is-not-built-in-cargo = D2 is not built in (cargo feature `d2`)

## crates/ui-egui/src/preview/md/mermaid_svg.rs

a-line-of-text-in-it = a line of text in it is longer than { $n } characters
no-diagram = no diagram

## crates/ui-egui/src/preview/md/play.rs

board-n-of-count = Board { $n } of { $count }
next-board = Next board
not-animated-error = Not animated: { $error }
pause = Pause
paused-because-drawing-it-takes-too = Paused, because drawing it takes too long
play = Play
play-the-boards = Play the boards
position = Position
previous-board = Previous board
the-drawing-library-crashed = the drawing library crashed
the-drawing-thread-did-not-start = the drawing thread did not start

## crates/ui-egui/src/preview/md/remote.rs

cannot-load-the-image-error = Cannot load the image: { $error }
image-2 = image
loading-the-image-from-host = Loading the image from { $host }
name-load-from-host = { $name } (load from { $host })
name-loading = { $name } (loading)
name-retry = { $name } (retry)

## crates/ui-egui/src/preview/md/rich.rs

copied = Copied
copied-n-pictures-left-out =
    { $n ->
        [one] Copied, { $n } picture left out
       *[other] Copied, { $n } pictures left out
    }
copied-without-formatting-error = Copied without formatting: { $error }
copying-with-formatting-and-images = Copying with formatting and images…

## crates/ui-egui/src/preview/mod.rs

cannot-start-image-decoder-error = Cannot start image decoder: { $error }
image-decoding-failed-unexpectedly = Image decoding failed unexpectedly

## crates/ui-egui/src/preview/popup.rs

no-preview-for-this-file-type = No preview for this file type
note-not-found = Note not found
note-too-large-to-preview = Note too large to preview

## crates/ui-egui/src/preview/typst.rs

pdf-export-is-not-built-in = PDF export is not built in (cargo feature `pdf`)
typst-support-is-not-built-in = Typst support is not built in (cargo feature `typst`).

## crates/ui-egui/src/regex_help.rs

a-literal = a literal $
a-or-b = a or b
a-special-character-as-plain-text = a special character as plain text
any-character-except-a-line-break = any character except a line break
as-few-as-possible = as few as possible
backreference-rejected-as-an-error = backreference: rejected as an error
capture-group-1-2 = capture group 1, 2, ...
digit-word-character-whitespace = digit, word character, whitespace
exactly-3-2-to-5-at = exactly 3, 2 to 5, at least 2
group-1-followed-by-x-1x = group 1 followed by x; $1x would mean a group named 1x
group-without-capture = group without capture
ignore-case-from-here-on = ignore case from here on
in-the-replacement-find-and-replace = In the replacement (find and replace)
instead-write-the-text-or-the = instead: write the text or the group again
line-break-a-match-may-span = line break (a match may span lines)
lookahead-match-x-as-well-keep = lookahead: match x as well, keep it with $1 in the replacement
lookbehind-match-x-as-well-keep = lookbehind: match x as well, keep it with $1 in the replacement
m-0-or-more-1-or-more = 0 or more, 1 or more, 0 or 1
named-capture-group = named capture group
not-a-digit-word-character-whitespace = not a digit, word character, whitespace
not-supported = Not supported
one-of-none-of-range = one of, none of, range
start-and-end-of-a-line = start and end of a line
syntax = Syntax
text-of-group-1-or-of = text of group 1 or of a named group
word-boundary = word boundary
workspace-search-and-find-in-the = Workspace search and find in the note use this syntax when Regular expression (.*) is on.

## crates/ui-egui/src/settings.rs

add-a-button-search-the-palette = Add a button: search the palette commands
add-then-press-enter = Add, then press Enter
all = All
all-shortcuts-reset-to-their-defaults = All shortcuts reset to their defaults
all-workspaces = All workspaces
applies-to-all-workspaces = Applies to all workspaces
automatic-2 = automatic
back-alt-left = Back (Alt+Left)
back-to-the-theme-theme-s = Back to the { $theme } theme's own colour
bound = Bound
browse-folder = Browse folder…
cannot-install-plugin-error = Cannot install plugin: { $error }
cannot-open-the-file-dialog-error = Cannot open the file dialog: { $error }
changed-only = Changed only
changed-settings = Changed settings
changes-apply-to = Changes apply to:
choose-a-language = Choose a language…
clear-the-search = Clear the search
command-name = Command name
commands-bound-to-shortcut = Commands bound to { $shortcut }
conflict-shortcut-is-used-by-commands = Conflict: { $shortcut } is used by { $commands }
default = Default
did-you-mean-folder = Did you mean { $folder }?
disabled = disabled
does-not-exist = does not exist
download-of-id-failed-error = Download of { $id } failed: { $error }
downloading-id = Downloading { $id }…
edit-item = Edit { $item }
enable = Enable
enabled = enabled
enabled-2 = Enabled
failed-reason = failed: { $reason }
filter-commands = Filter commands
find-by-shortcut = Find by shortcut
first-folder = First folder
fixed-keys-n = Fixed keys ({ $n })
follow-the-setting-for-all-workspaces = Follow the setting for all workspaces again
forward-alt-right = Forward (Alt+Right)
hides-n-files-or-folders =
    { $n ->
        [one] hides { $n } file or folder
       *[other] hides { $n } files or folders
    }
id-downloaded = { $id } (downloaded)
id-missing = { $id } (missing)
ignore = Ignore
input = input
input-tick-events = input & tick events
install-plugin = Install plugin…
install-plugin-2 = Install plugin
installed-plugin-name = Installed plugin { $name }
installed-plugin-name-but-old-is = Installed plugin { $name }, but { $old } is still installed: { $error }
installed-plugin-name-turn-plugins-on = Installed plugin { $name }; turn Plugins on in Settings > Plugins
installing = Installing…
installing-the-plugin-takes-too-long = Installing the plugin takes too long; it may still finish
jump-to-heading = Jump to { $heading }
key-action = { $key } - { $action }
low-contrast-ratio-1 = low contrast ({ $ratio }:1)
matches-no-note-name = matches no note name
matches-nothing = matches nothing
more-n = More ({ $n })
move-name-down = Move { $name } down
move-name-up = Move { $name } up
ms-ms-to-load = {" "}({ $ms } ms to load)
n-matching-options-in-other-pages =
    { $n ->
        [one] { $n } matching option in other pages
       *[other] { $n } matching options in other pages
    }
n-matching-shortcuts-in-keyboard =
    { $n ->
        [one] { $n } matching shortcut in Keyboard
       *[other] { $n } matching shortcuts in Keyboard
    }
network-domains = network ({ $domains })
no-dictionary-found-in-these-folders = No dictionary found in these folders.
no-dictionary-used-from-this-folder = no dictionary used from this folder
no-matching-command = No matching command
no-matching-option = No matching option
no-native-file-dialog-available-drop = No native file dialog available; drop plugin.toml or .wasm onto the window
no-option-differs-from-its-default = No option differs from its default
no-plugins-in-path = No plugins in { $path }
no-repository-found-in-this-workspace = No repository found in this workspace.
no-words-added-yet = No words added yet.
none-2 = none
none-in-the-snippets-folder = none in the snippets folder
not-approved = not approved
not-available-on-the-new-tab = not available on the new-tab page
not-in-this-workspace = not in this workspace
not-usable-error = {" "}(not usable: { $error })
old-is-already-installed-replace-it = { $old } is already installed. Replace it with { $new }? Its saved data and permissions are kept.
open-a-new-tab-to-see = Open a new tab to see the new-tab page
open-folder = Open folder
open-plugins-folder = Open plugins folder
open-the-folder-with-your-snippet = Open the folder with your snippet files in the file manager
open-the-folder-with-your-theme = Open the folder with your theme files in the file manager
options-n = Options ({ $n })
pasting-into-note-saves-path = Pasting into { $note } saves { $path }
plugin-plugin-toml-wasm = Plugin (plugin.toml, *.wasm)
plugin-settings = Plugin settings
press-a-shortcut-esc-cancels = Press a shortcut (Esc cancels)
press-keys-esc-cancels = Press keys (Esc cancels)
press-keys-to-find-their-command = Press keys to find their command
random = Random
read = read
read-notes = read notes
read-the-theme-and-snippet-files = Read the theme and snippet files again
reading-the-word-list = Reading the word list...
record = Record
record-a-shortcut-for-command = Record a shortcut for { $command }
register-iron-sheets-links = Register iron-sheets links
remove-item = Remove { $item }
remove-shortcut-from-command = Remove { $shortcut } from { $command }
removing-id = Removing { $id }…
replace-plugin-name = Replace plugin { $name }
replace-this-plugin-with-another-wasm = Replace this plugin with another .wasm or plugin.toml
replace-wasm = Replace (.wasm)…
replaced-plugin-old-with-name = Replaced plugin { $old } with { $name }
reset = Reset
reset-all = Reset all
reset-all-shortcuts = Reset all shortcuts
reset-command-to-its-default = Reset { $command } to its default
reset-every-option-and-shortcut-to = Reset every option and shortcut to its default
reset-every-option-and-shortcut-to-3 = Reset every option and shortcut to its default and clear this workspace's own values? This cannot be undone.
reset-to-default = Reset to default
search-all-settings = Search all settings
search-settings = Search settings
searching-the-folders = Searching the folders...
set-for-this-workspace = Set for this workspace
settings-2 = Settings
shortcut = Shortcut
show-only-options-that-differ-from = Show only options that differ from their default
slow-ms-ms-per-call = slow: { $ms } ms per call
the-filter-searches-all-commands = The filter searches all commands
the-installation-stopped-unexpectedly = the installation stopped unexpectedly
theme-2 = theme
theme-colour = { $theme } colour
theme-overrides = theme overrides
themes = Themes
this-workspace-name = This workspace ({ $name })
turn-git-integration-on-to-see = Turn Git integration on to see the repositories.
turn-plugins-on-to-load-them = Turn Plugins on to load them.
turn-spell-check-on-to-download = Turn Spell check on to download dictionaries.
turn-spell-check-on-to-edit = Turn Spell check on to edit the word list.
turn-spell-check-on-to-see = Turn Spell check on to see the dictionaries.
unbound = unbound
unbound-2 = Unbound
uninstall = Uninstall
uninstall-2 = Uninstall…
uninstall-name-its-folder-with-the = Uninstall { $name }? Its folder, with the data the plugin saved, goes to the trash.
uninstall-plugin = Uninstall plugin
unregister = Unregister
use-a-colour-picked-for-you = Use a colour picked for you
use-the-value-for-all-workspaces = Use the value for all workspaces
visual = visual
visual-effects = visual effects
wants-permissions = wants: { $permissions }
with-forms-the-word-a-slash = With forms: the word, a slash and the endings, e.g. zeilenbasiert/e,es,en,er,em
write = write
write-notes = write notes

## crates/ui-egui/src/sheet_view.rs

n-sheets =
    { $n ->
        [one] { $n } sheet
       *[other] { $n } sheets
    }
spreadsheet = Spreadsheet
the-selection-is-too-large-to = The selection is too large to copy
this-sheet-is-empty = This sheet is empty
too-many-cells-the-rest-is = Too many cells: the rest is not shown

## crates/ui-egui/src/sidebar/calendar.rs

add-a-folder-to-the-workspace-2 = Add a folder to the workspace to use daily notes.
calendar-is-off-settings-modules-2 = Calendar is off (Settings, Modules).
choose-folder = Choose folder...
daily-notes-folder-and-name-in = Daily notes folder and name in Settings
has-a-note = , has a note
next-month-page-down = Next month (Page Down)
previous-month-page-up = Previous month (Page Up)
today = Today

## crates/ui-egui/src/sidebar/files.rs

adds-this-folder-to-the-workspace = Adds this folder to the workspace as its own root
ascending = Ascending
can-t-read-folder-error = Can't read folder: { $error }
collapse-all = Collapse all
copied-n-items-paste-them-into =
    { $n ->
        [one] Copied { $n } item: paste it into a folder of the tree
       *[other] Copied { $n } items: paste them into a folder of the tree
    }
copy-as = Copy as
copy-n-items =
    { $n ->
        [one] Copy { $n } item
       *[other] Copy { $n } items
    }
could-not-drag-name-out-error = Could not drag { $name } out: { $error }
created-asc = Created, asc.
created-date = Created: { $date }
created-desc = Created, desc.
ctrl-click-folders-to-pick-them = Ctrl+click folders to pick them
date-created = Date created
date-modified = Date modified
descending = Descending
dragging-out-of-the-window-is = Dragging out of the window is not supported here: use Copy as file in the item's menu and paste in the file manager
empty = (empty)
exclude-not-indexed-or-searched = Exclude (not indexed or searched)
file-for-other-apps = File (for other apps)
hide-from-tree-and-quick-open = Hide from tree and quick open; links still work
hide-from-tree-still-indexed = Hide from tree (still indexed)
in-this-workspace = In this workspace
indexing-n-notes-2 =
    { $n ->
        [one] Indexing… { $n } note
       *[other] Indexing… { $n } notes
    }
iron-sheets-link = iron-sheets link
left-out-of-the-tree-the = Left out of the tree, the index, links and search
make-it-a-workspace-folder = Make it a workspace folder
modified-asc = Modified, asc.
modified-date = Modified: { $date }
modified-desc = Modified, desc.
move-down = Move down
move-n-items-to-trash =
    { $n ->
        [one] Move { $n } item to trash
       *[other] Move { $n } items to trash
    }
move-up = Move up
name-asc = Name, asc.
name-desc = Name, desc.
new-folder-here = New folder here...
new-note-here = New note here...
no-folders-in-this-workspace-yet = No folders in this workspace yet.
no-notes-directly-in-this-folder = No notes directly in this folder
nothing-to-paste-copy-files-or = Nothing to paste: copy files or folders in the tree first
open-embedded-pages-here-without-asking = Open embedded pages here without asking
open-to-the-right = Open to the right
order = Order
path = Path
remove-from-workspace-files-stay-on = Remove from workspace (files stay on disk)
renames-it-in-the-workspace-only = Renames it in the workspace only, not on disk
reveal-active-note = Reveal active note
share-2 = Share...
show-only-these-n-folders = Show only these { $n } folders
show-only-this-folder = Show only this folder
show-the-whole-tree-esc = Show the whole tree (Esc)
sort = Sort
sort-by = Sort by
sort-order = Sort: { $order }
stop-showing-this-folder = Stop showing this folder
stop-trusting-remote-content = Stop trusting remote content
trust-remote-content-in-this-folder = Trust remote content in this folder
trusted-through-folder = Trusted through { $folder }

## crates/ui-egui/src/sidebar/git.rs

a-copy-is-kept-first-in = A copy is kept first in { $folder } (Undo is offered afterwards).
add-a-folder-to-the-workspace-3 = Add a folder to the workspace to use Git.
ahead-of-behind-its-upstream = Ahead of / behind its upstream
ahead-of-behind-upstream = Ahead of / behind { $upstream }
amend-last-commit = Amend last commit
another-git-operation-is-running = Another Git operation is running
branches-2 = Branches...
bring-back = Bring back
bring-back-deleted-file = Bring back deleted file
bring-back-the-deleted-file = Bring back the deleted file
bring-back-the-deleted-file-name = Bring back the deleted file { $name }? It returns to its last staged or committed version.
change-the-last-commit-git-commit = Change the last commit (git commit --amend)
changes = Changes
commit-message = Commit message
commit-message-ctrl-enter-to-commit = Commit message (Ctrl+Enter to commit)
commit-n = Commit ({ $n })
commit-the-staged-files-ctrl-enter = Commit the staged files (Ctrl+Enter in the message box)
commits-as-name = Commits as { $name }
commits-as-name-email = Commits as { $name } <{ $email }>
delete-the-untracked-file-name = Delete the untracked file { $name }?
delete-the-untracked-folder-name-ignored = Delete the untracked folder { $name }? Ignored files inside it stay.
delete-this-untracked-file-a-copy = Delete this untracked file (a copy is kept)
delete-this-untracked-folder-a-copy = Delete this untracked folder (a copy is kept)
discard-changes = Discard changes
discard-name = Discard { $name }
discard-the-changes-a-copy-is = Discard the changes (a copy is kept)
discard-the-changes-in-name-the = Discard the changes in { $name }? The file goes back to its last staged or committed version.
enter-a-message = Enter a message
every-repository-of-this-workspace-is = Every repository of this workspace is hidden (Settings, Extensions, Git).
git-cannot-read-name-error = Git cannot read { $name }: { $error }
git-fetch-all-update-the-remote = git fetch --all: update the remote branches, change no file
git-init-in-this-folder = git init in this folder
git-is-off-settings-modules = Git is off (Settings, Modules).
git-push-needs-an-upstream-branch = git push; needs an upstream branch
initialize-repository = Initialize repository
initialize-repository-in-name = Initialize repository in { $name }
initializing = Initializing...
list-add-rename-or-remove-remotes = List, add, rename or remove remotes
loading-the-last-commit-s-message = Loading the last commit's message...
more-git-actions = More Git actions
no-git-author-set = No Git author set
no-repository-in-the-folders-this = No repository in the folders this workspace looks in (Settings, Extensions, Git).
not-staged = not staged
nothing-is-staged = Nothing is staged
nothing-left-to-stage = Nothing left to stage
pull-from-upstream = Pull from { $upstream }
push-to-upstream = Push to { $upstream }
remotes-2 = Remotes...
repository-name = Repository { $name }
run-git-command-in-a-terminal = Run `git { $command }` in a terminal.
save-apply-pop-or-drop-stashes = Save, apply, pop or drop stashes (git stash)
scanning-for-repositories = Scanning for repositories...
set-the-author-in-settings-extensions = Set the author in Settings, Extensions, Git
stage-every-change = Stage every change
stage-name = Stage { $name }
staged = staged
staged-changes = Staged Changes
stash-2 = Stash...
switch-create-or-delete-a-branch = Switch, create or delete a branch
the-folders-of-this-workspace-are = The folders of this workspace are not Git repositories.
the-git-program-was-not-found = The git program was not found. Install git to use this panel.
the-last-commit-is-already-on = The last commit is already on { $upstream }: amending it needs a force push.
the-last-commit-is-already-on-2 = The last commit is already on the upstream: amending it needs a force push.
the-note-has-unsaved-edits-in = The note has unsaved edits in the editor; it will report that the file changed on disk.
unstage-name = Unstage { $name }
working-tree-clean-nothing-to-commit = Working tree clean. Nothing to commit.
your-git-version-is-old-update = Your git { $version } is old; update it yourself if you see problems.

## crates/ui-egui/src/sidebar/history.rs

cannot-read-the-file-history-error = Cannot read the file history: { $error }
cannot-rebuild-this-step = Cannot rebuild this step.
changes-by = Changes by
copies-the-added-lines = Copies the added lines
created-name = Created { $name }
created-renamed-and-deleted-files = Created, renamed and deleted files
everyone = Everyone
file-changes = File changes
from-line-line = From line { $line }
keeps-all-later-edits = Keeps all later edits
keeps-all-later-edits-delete-in = Keeps all later edits; Delete in the list does the same
loading-the-file-history = Loading the file history…
loading-the-note = Loading the note…
loading-the-stored-undo-history = Loading the stored undo history…
moved-name-to-the-trash = Moved { $name } to the trash
name-was-deleted-outside = { $name } was deleted outside
no-file-changes-recorded-yet-creating = No file changes recorded yet: creating, renaming and deleting notes shows up here.
no-undo-steps-yet-edits-of = No undo steps yet: edits of this note show up here.
now-the-current-text = Now: the current text
older-steps-discarded-the-file-was = Older steps discarded: the file was changed by another program ({ $when })
rebuilding-this-step = Rebuilding this step…
redo-up-to-here = Redo up to here
rename-back = Rename back
restore-from-trash = Restore from trash
restore-the-note-to-this-step = Restore the note to this step (one new edit)
restore-this-version = Restore this version
restored-name = Restored { $name }
someone-else-s-step-only-the = Someone else's step: only the host or its author can undo it
timeline = Timeline
undo-name-s-last-change = Undo { $name }'s last change
undo-steps-of-the-open-note = Undo steps of the open note
undo-this-step = Undo this step
undone = Undone:{" "}
working-out-which-steps-to-undo = Working out which steps to undo…

## crates/ui-egui/src/sidebar/links.rs

link-to-name = Link to { $name }
no-note-with-this-name-in = No note with this name in the workspace

## crates/ui-egui/src/sidebar/mod.rs

changes-commit-push-and-pull = Changes, commit, push and pull
find-a-typst-symbol = Find a Typst symbol
graph = Graph
headings-of-the-open-note = Headings of the open note
links-and-backlinks-of-the-open = Links and backlinks of the open note
month-grid-and-daily-notes = Month grid and daily notes
more-views = More views
notes-and-their-links-coloured-by = Notes and their links, coloured by tag
panels-of-your-plugins = Panels of your plugins
share-notes-live-join-shares-follow = Share notes live, join shares, follow people
tags-of-the-workspace-and-their = Tags of the workspace and their note counts
undo-steps-of-the-open-note-2 = Undo steps of the open note and file changes

## crates/ui-egui/src/sidebar/outline.rs

document-not-loaded-2 = Document not loaded.
no-document-open = No document open.
no-headings = No headings.

## crates/ui-egui/src/sidebar/plugins.rs

no-plugin-panels = No plugin panels
no-rows-yet = No rows yet

## crates/ui-egui/src/sidebar/search.rs

clear-search = Clear search
whole-word = Whole word

## crates/ui-egui/src/sidebar/symbols.rs

typst-support-is-not-built-in-2 = Typst support is not built in (cargo feature `typst`), so the symbol panel is unavailable.

## crates/ui-egui/src/sidebar/tags.rs

no-tags-in-this-workspace-yet = No tags in this workspace yet.

## crates/ui-egui/src/sidebar/trees.rs

file-tree-n = File tree { $n }

## crates/ui-egui/src/skeleton.rs

loading-image = Loading image

## crates/ui-egui/src/statusbar.rs

cancel-export = Cancel export
changed-on-disk = Changed on disk
click-scroll-or-press-esc-to = Click, scroll or press Esc to stop following
click-to-switch-branch = Click to switch branch
click-to-turn-off = Click to turn off
close-notification = Close notification
close-the-tab = Close the tab
deleted-on-disk = Deleted on disk
detached-head = {" "}(detached HEAD)
dismiss-error = Dismiss error
editing-with-you-names = Editing with you: { $names }
exporting = Exporting...
following-name = Following { $name }
git-branch-branch-note-repo-repo = Git branch: { $branch }{ $note }{"\u000A"}Repo: { $repo }{"\u000A"}Status: { $status }
git-not-found-install-it-for = git not found: install it for branch and file status
git-unavailable = Git unavailable
keep-mine = Keep mine
keep-my-version-and-ignore-the = Keep my version and ignore the change on disk
keep-my-version-undo-shows-the = Keep my version; undo shows the one on disk
n-errors =
    { $n ->
        [one] { $n } error
       *[other] { $n } errors
    }
n-pages =
    { $n ->
        [one] { $n } page
       *[other] { $n } pages
    }
n-people =
    { $n ->
        [one] { $n } person
       *[other] { $n } people
    }
n-uncommitted-changes =
    { $n ->
        [one] { $n } uncommitted change
       *[other] { $n } uncommitted changes
    }
name-not-read = { $name } (not read)
name-second-window = { $name } (second window)
no-commits-yet = {" "}(no commits yet)
no-messages-yet-2 = No messages yet.
recent-messages = Recent messages
reload-the-file-from-disk-and = Reload the file from disk and discard my changes
save-failed-retry = Save failed – retry
scan-the-workspace-and-register-the = Scan the workspace and register the folders again
stopping-the-export = Stopping the export...
switch-git-branch = Switch Git branch
take-the-version-on-disk-undo = Take the version on disk; undo brings mine back
this-file-changed-on-disk = This file changed on disk
this-file-was-deleted-on-disk = This file was deleted on disk
try-saving-again = Try saving again
typst-errors-click-to-go-to = Typst errors: click to go to the first one
upstream-upstream-sync = Upstream: { $upstream } ({ $sync })
working-tree-clean = working tree clean
workspace-name-switch-or-manage-workspaces = Workspace "{ $name }": switch or manage workspaces
write-the-file-again-from-my = Write the file again from my version

## crates/ui-egui/src/tab_ui.rs

add-a-folder-with-your-notes = Add a folder with your notes
browser = Browser
browser-tab-click-to-show-it = Browser tab: click to show it
browser-tabs-are-not-in-this = Browser tabs are not in this build
browser-tabs-are-turned-off-settings = Browser tabs are turned off (Settings > Extensions)
can-t-open-name = Can't open { $name }
can-t-open-this-file-click = Can't open this file: click for details
click-to-edit = Click to edit
click-to-view = Click to view
close-all = Close all
close-others = Close others
editor-and-preview-side-by-side = Editor and preview side by side
editor-with-the-markdown-rendered-outside = Editor with the Markdown rendered outside the caret line
hide-button = Hide button
left-half = Left half
mode = Mode
new-tab-click-to-use-it = New tab: click to use it
open-tabs = Open tabs
plugins-are-not-in-this-build = Plugins are not in this build
recent-notes = Recent notes
right-half = Right half
split-divider = Split divider
start-an-untitled-note = Start an untitled note
start-typing-to-begin-an-untitled = Start typing to begin an untitled note.
sync = Sync
sync-scrolling = Sync scrolling
view-mode = View mode

## crates/ui-egui/src/terminal.rs

could-not-start-the-shell = Could not start the shell
or-press-enter = or press Enter
restart = Restart
settings-extensions-terminal-shell-picks-another = Settings > Extensions > Terminal shell picks another program
starting-shell = Starting shell...
the-shell-exited = The shell exited
the-shell-exited-with-code-code = The shell exited with code { $code }

## crates/ui-egui/src/theme.rs

cannot-use-font-file-path-error = Cannot use font file { $path }: { $error }
lilex-is-not-built-into-this = Lilex is not built into this binary (feature font-lilex); using Hack
not-a-file-or-larger-than = not a file, or larger than 64 MB
not-a-ttf-or-otf-font = not a TTF or OTF font

## crates/ui-egui/src/titlebar.rs

maximize = Maximize
minimize = Minimize
restore = Restore

## crates/ui-egui/src/to_math.rs

alternatives = Alternatives:
cannot-insert-into-the-drawing-error = Cannot insert into the drawing: { $error }
cannot-open-path-to-insert-the = Cannot open { $path } to insert the formula
click-a-symbol-to-correct-it = Click a symbol to correct it:
click-elements = Click elements
click-strokes-to-select-them = Click strokes to select them
convert = Convert
convert-all-to-math = Convert all to math
convert-handwritten-math-to-typst-or = Convert handwritten math to Typst or LaTeX
convert-to-math = Convert to math
convert-to-math-2 = Convert to math:
convert-to-math-click-elements = Convert to math: click elements
convert-to-math-lasso = Convert to math: lasso
convert-to-math-rectangle = Convert to math: rectangle
copied-the-formula = Copied the formula
copy-only-the-math-without-enter = Copy only the math, without $ (Enter)
copy-strokes-as-a-test-fixture = Copy strokes as a test fixture
drag-a-rectangle-around-the-formula = Drag a rectangle around the formula
draw-a-loop-around-the-formula = Draw a loop around the formula
end-of-the-note = (end of the note)
heading-not-found-inserted-the-formula = Heading not found; inserted the formula at the end of the note
insert = Insert
insert-into-drawing = Insert into drawing
insert-into-note = Insert into note...
inserted-the-formula-into-the-drawing = Inserted the formula into the drawing
inserted-the-formula-into-the-note = Inserted the formula into the note
lasso = Lasso
no-math-preview-in-this-build = No math preview in this build
note = Note:
nothing-recognised = Nothing recognised
preview-error = Preview: { $error }
reading-the-drawing = Reading the drawing...
recognise-again = Recognise again
recognising = Recognising...
recognition-data = Recognition data
recognition-failed-error = Recognition failed: { $error }
rectangle = Rectangle
select-again = Select again
select-handwritten-strokes-or-text-in = Select handwritten strokes or text in the drawing, then convert again.
the-drawing-changed-meanwhile-insert-again = The drawing changed meanwhile; insert again
the-drawing-is-closed-open-it = The drawing is closed; open it again to insert the formula
the-drawing-reader-stopped = the drawing reader stopped
the-recognizer-stopped = the recognizer stopped
to-math = To math
type-a-note-name = Type a note name
under-heading = Under heading:

## crates/ui-egui/src/typst_ui/ide.rs

defined-in-name = Defined in { $name }
name-is-part-of-typst-s = { $name } is part of Typst's standard library
no-definition-found = No definition found
path-is-outside-the-workspace = { $path } is outside the workspace

## crates/ui-egui/src/typst_ui/preview.rs

all-or-e-g-2-5 = all, or e.g. 2-5
an-export-of-this-note-is = An export of this note is still running
cannot-open-the-save-dialog = Cannot open the save dialog
compile-failed-n-errors =
    { $n ->
        [one] compile failed: { $n } error
       *[other] compile failed: { $n } errors
    }
compiled-in-ms-ms = Compiled in { $ms } ms
compiling = compiling...
copy-message = Copy message
export-cancelled-after-n-of-m = Export cancelled after { $n } of { $m } files
export-cancelled-the-note-was-closed = Export cancelled: the note was closed
export-failed-after-n-of-m = Export failed after { $n } of { $m } files: { $error }
export-stopped-the-note-has-compile = Export stopped: the note has compile errors (see the preview)
export-works-on-typst-and-markdown = Export works on Typst and Markdown notes
exported-n-pictures-not-found-first =
    { $n ->
        [one] Exported, { $n } picture not found ({ $name }): { $path }
       *[other] Exported, { $n } pictures not found (first: { $name }): { $path }
    }
fit-the-width-of-the-pane = Fit the width of the pane
markdown-from-the-html-export-equations = Markdown from the HTML export; equations as SVG files next to it
n-warnings =
    { $n ->
        [one] { $n } warning
       *[other] { $n } warnings
    }
no-source-location-at-that-position = No source location at that position
none-3 = None
one-file-with-all-pages = One file with all pages
one-image-per-page-name-1 = One image per page (name-1.png, name-2.png, ...)
opening-path = Opening { $path }...
page-range = Page range
pages-a-number-or-a-range = Pages: a number or a range like 2-5
png-images = PNG images
resolution-ppi = Resolution (ppi)
showing-last-good-pages = {" "}(showing last good pages)
standard = Standard
that-text-comes-from-name = That text comes from { $name }
the-compiled-document-as-pdf = The compiled document as PDF
the-document-s-text-in-reading = The document's text in reading order
the-preview-could-not-convert-this = The preview could not convert this note: edit it to try again
typst-error-error = Typst error: { $error }
typst-s-html-export-compiled-again = Typst's HTML export (compiled again for HTML)
vector-pages-one-file-per-page = Vector pages, one file per page unless merged

## crates/ui-egui/src/typst_ui/symbols.rs

alpha-in-math-sym-alpha-elsewhere = alpha in math, #sym.alpha elsewhere
candidates-appear-when-the-recognizer-is = Candidates appear when the recognizer is ready.
char = Char
clear-the-drawing = Clear the drawing
draw-a-symbol-here = Draw a symbol here
insert-as = Insert as:
inserts = Inserts α
inserts-alpha = Inserts alpha
inserts-sym-alpha = Inserts #sym.alpha
no-match-try-drawing-larger-or = No match. Try drawing larger or adding strokes.
no-symbols-match = No symbols match.
open-a-note-to-insert-a = Open a note to insert a symbol
preparing = Preparing...
redo-stroke = Redo stroke
redo-the-stroke-taken-back-ctrl = Redo the stroke taken back (Ctrl+Shift+Z)
search-symbols-by-name = Search symbols by name
thinking = Thinking...
undo-stroke = Undo stroke
undo-the-last-stroke-ctrl-z = Undo the last stroke (Ctrl+Z)

## crates/ui-egui/src/update.rs

checking-for-updates = Checking for updates…
download-install = Download & install
downloading-update-version-percent = Downloading update { $version }: { $percent }%
later = Later
open-release-page = Open release page
release-notes = Release notes
restart-now = Restart now
update-available-version = Update available: { $version }
update-failed-error = Update failed: { $error }
update-version-is-installed = Update { $version } is installed

## crates/ui-egui/src/webtab.rs

browser-helper-missing = Browser helper missing
copy-link-address = Copy link address
loaded = Loaded
only-n-pages-load-at-a = Only { $n } pages load at a time
open-link-in-new-browser-tab = Open link in new browser tab
open-link-in-system-browser = Open link in system browser
open-page-in-system-browser = Open page in system browser
recent-2 = Recent
reopen-window = Reopen window
show-the-browser-window = Show the browser window
show-window = Show window
starting-browser = Starting browser...
the-browser-could-not-start = The browser could not start
the-browser-is-iron-sheets-itself = The browser is iron-sheets itself started with --webview-helper (IRON_SHEETS_WEBVIEW names another helper program). It needs WebKitGTK 4.1 on Linux and the WebView2 runtime on Windows.
the-page-is-shown-in-a = The page is shown in a separate browser window.
this-page-stopped-working = This page stopped working
type-a-web-address-and-press = Type a web address and press Enter. The page opens in a separate window.
web-address = Web address
web-page = Web page

## crates/ui-egui/src/webtab_win.rs

browser-error = Browser: { $error }
it-needs-the-webview2-runtime-part = It needs the WebView2 runtime (part of Windows 11 and of Edge).
move-to-main-window = Move to main window
this-page-shows-in-the-main = This page shows in the main window
type-a-web-address-and-press-2 = Type a web address and press Enter.
