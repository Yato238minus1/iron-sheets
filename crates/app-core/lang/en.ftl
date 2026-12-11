### English source catalogue, generated from the tr("..."), trn("...", "...", n) and tr_noop!("...")
### calls in crates/*/src by the test i18n::tests::english_catalogue_matches_the_sources. Do not edit:
### regenerate with  I18N_BLESS=1 cargo test -p iron-sheets-app-core i18n  (docs/translating.md).

## crates/app-core/src/applink.rs

add-folder = Add folder
cannot-open-the-iron-sheets-link = Cannot open the iron-sheets link: { $error }
copied-link = Copied { $link }
could-not-register-iron-sheets-links = Could not register iron-sheets links: { $error }
iron-sheets-links-now-open-in = iron-sheets links now open in this program
it-does-not-start-with-iron = it does not start with iron-sheets://open?
it-is-not-correctly-encoded = it is not correctly encoded
it-names-no-file-path = it names no file (path=)
it-names-no-workspace-folder-root = it names no workspace folder (root=)
its-line-is-not-a-number = its line is not a number from 1 on
its-path-leaves-the-workspace-folder = its path leaves the workspace folder
no-home-folder = no home folder
not-supported-on-this-system = not supported on this system
path-is-not-in-a-workspace = { $path } is not in a workspace folder
show-folder = Show folder
the-link-names-a-heading-and = The link names a heading and a line: it opens at the heading
the-link-needs-a-workspace-folder = The link needs a workspace folder named { $root }: add it, then open the link again
the-linked-file-does-not-exist = The linked file does not exist here: { $path }
the-program-s-path-cannot-be = the program's path cannot be written into a desktop entry
the-worker-stopped = the worker stopped

## crates/app-core/src/calendar.rs

add-a-folder-to-the-workspace = Add a folder to the workspace first
calendar-is-off-settings-modules = Calendar is off (Settings, Modules)
cannot-create-path-error = Cannot create { $path }: { $error }
daily-note-name = Daily note name
daily-note-template = Daily note template
daily-note-template-error = Daily note template: { $error }
daily-note-template-larger-than-1 = Daily note template: larger than 1 MiB
daily-note-template-not-a-file = Daily note template: not a file
daily-notes-folder = Daily notes folder
daily-notes-folder-is-not-in = Daily notes folder is not in the workspace: using the first folder
setting-value-must-be-a-relative = { $setting }: "{ $value }" must be a relative path inside the first workspace folder

## crates/app-core/src/change_history.rs

cannot-restore-name-error = Cannot restore { $name }: { $error }
collaborator = Collaborator
command = Command
d = d
edit-refused-error = Edit refused: { $error }
h = h
later-edits-n-changed-the-same = Later edits ({ $n }) changed the same text. Undo this step together with them? Nothing else changes.
m-1-min-ago = <1 min ago
min = min
n-unit-ago = { $n } { $unit } ago
nothing-to-undo-the-text-is = Nothing to undo: the text is unchanged
paste = Paste
replace-2 = Replace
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
following-name-scroll-or-press-esc = Following { $name }: scroll or press Esc to stop
name-a-peer-joined = { $name }: a peer joined
name-connected-to-the-host = { $name }: connected to the host
name-could-not-sync-reason = { $name } could not sync: { $reason }
name-left-stopped-following = { $name } left: stopped following
name-n-files-not-taken-in = { $name }: { $n } files not taken in, first: { $first }
name-no-longer-shared-reason = { $name }: no longer shared: { $reason }
name-some-files-are-not-shared-2 = { $name }: some files are not shared (binary, too large, already shared, unsafe name or over the limit of { $max })
name-the-host-left-reason = { $name }: the host left ({ $reason })
name-the-host-stopped-sharing = { $name }: the host stopped sharing
name-the-host-stopped-sharing-file = { $name }: the host stopped sharing { $file }
name-the-peer-left-reason = { $name }: the peer left ({ $reason })
name-your-copy-stays-in-path = { $name }: your copy stays in { $path }
no-text-files-in-folder = no text files in { $folder }
only-text-notes-can-be-shared = only text notes can be shared
retry = Retry
sharing-ended = sharing ended
show = Show
stopped-following-could-not-open-file = Stopped following: could not open { $file }
stopped-following-name = Stopped following { $name }
the-active-note-is-not-shared = The active note is not shared
the-host-refused-reason = the host refused: { $reason }
the-host-runs-an-older-version = the host runs an older version of iron sheets: both sides need the same version
the-note-was-closed = the note was closed
the-note-with-its-edit-history = the note with its edit history is too large to send
the-password-needs-at-least-n = the password needs at least { $n } characters
this-note-is-already-joined = this note is already joined
this-share-needs-a-newer-version = this share needs a newer version of iron sheets: update it to join
this-share-needs-a-password-enter = This share needs a password: enter it and press Join
too-many-wrong-passwords-wait-a = too many wrong passwords: wait a minute and try again
wrong-password = wrong password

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

## crates/app-core/src/command/copy.rs

cannot-copy-error = Cannot copy: { $error }
cannot-copy-name-into-folder-error = Cannot copy { $name } into { $folder }: { $error }
copied-n-items-into-folder =
    { $n ->
        [one] Copied { $n } item into { $folder }
       *[other] Copied { $n } items into { $folder }
    }
copying-files-percent = Copying files… { $percent }%

## crates/app-core/src/command/edit.rs

the-caret-is-not-in-a = The caret is not in a table

## crates/app-core/src/command/files.rs

cannot-create-folder-error = Cannot create folder: { $error }
cannot-create-note-error = Cannot create note: { $error }
cannot-exclude-pattern-add-a-pattern = Cannot exclude { $pattern }: add a pattern in Settings > Exclude patterns
cannot-hide-pattern-add-a-pattern-2 = Cannot hide { $pattern }: add a pattern in Settings > Hidden folders
cannot-move-to-trash-error = Cannot move to trash: { $error }
cannot-open-file-manager-error = Cannot open file manager: { $error }
excluded-pattern-settings-exclude-patterns = Excluded: { $pattern } (Settings > Exclude patterns)
folder-name = Folder name
hidden-pattern-settings-hidden-folders = Hidden: { $pattern } (Settings > Hidden folders)
invalid-name = Invalid name
move-name-to-the-trash = Move "{ $name }" to the trash?
move-to-trash = Move to trash
moved-name-to-trash = Moved { $name } to trash
name = Name
new-folder = New folder
new-name = New name
new-note = New note
not-a-file-extension-ext = Not a file extension: { $ext }
rename = Rename

## crates/app-core/src/command/mod.rs

about-iron-sheets = About iron sheets
add-folder-by-path = Add folder by path...
add-folder-to-workspace = Add folder to workspace...
cannot-open-path-error-2 = Cannot open { $path }: { $error }
cannot-reload-path-error = Cannot reload { $path }: { $error }
cannot-save-error = Cannot save: { $error }
check-for-updates = Check for updates
clear-undo-histories = Clear undo histories
close-all-tabs = Close all tabs
close-tab = Close tab
close-tabs-to-the-right = Close tabs to the right
collapse-all-folders-in-the-file = Collapse all folders in the file tree
command-palette = Command palette
comment-on-the-selection = Comment on the selection
convert-drawing-to-math = Convert drawing to math
convert-virtual-link-to-real-link = Convert virtual link to real link
copy-iron-sheets-link = Copy iron-sheets link
copy-path = Copy path
copy-ticket = Copy ticket
cycle-view-mode = Cycle view mode
dark-mode = Dark mode
dark-mode-dark = Dark mode: dark
dark-mode-follow-the-system = Dark mode: follow the system
dark-mode-light = Dark mode: light
delete-workspace = Delete workspace...
editor-mode = Editor mode
export = Export...
export-pdf = Export PDF...
find-in-note = Find in note
focus-sidebar = Focus sidebar
fold-all-headings = Fold all headings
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
index-busy-try-again = Index busy: try again
insert-table = Insert table
join-shared-note = Join shared note...
larger-editor-and-preview-font = Larger editor and preview font
larp-open-galaxy-graph = Larp: Open Galaxy graph
larp-toggle-typewriter-mode = Larp: Toggle Typewriter mode
live-collaboration-panel = Live collaboration panel
live-preview-mode = Live preview mode
move-file-to-trash = Move file to trash
navigate-back = Navigate back
navigate-forward = Navigate forward
new-browser-tab = New browser tab
new-tab = New tab
new-terminal = New terminal
new-untitled-note = New untitled note
new-workspace = New workspace...
new-workspace-2 = New workspace
next-tab = Next tab
no-note-to-open-yet = No note to open yet
open-file = Open file...
open-graph-view = Open graph view
open-in-default-app = Open in default app
open-random-note = Open random note
open-snippets-folder = Open snippets folder
open-themes-folder = Open themes folder
open-today-s-daily-note = Open today's daily note
path-copied = Path copied
plugins-open-folder = Plugins: open folder
plugins-reload = Plugins: reload
preview-mode = Preview mode
previous-tab = Previous tab
quick-open = Quick open
quit = Quit
regex-help = Regex help
reload-themes-and-snippets = Reload themes and snippets
rename-file = Rename file...
rename-workspace = Rename workspace...
rename-workspace-2 = Rename workspace
reopen-closed-tab = Reopen closed tab
rescan-workspace = Rescan workspace
reset-zoom-and-font-sizes = Reset zoom and font sizes
reveal-in-file-manager = Reveal in file manager
save = Save
save-all = Save all
save-as = Save as...
search-in-workspace = Search in workspace
settings = Settings...
share-folder = Share folder...
share-note = Share note
share-this-note-s-folder = Share this note's folder
show-calendar = Show calendar
show-change-history = Show change history
show-files = Show files
show-git-changes = Show Git changes
show-links = Show links
show-outline = Show outline
show-plugin-panels = Show plugin panels
show-search = Show search
show-symbols = Show symbols
sidebar = Sidebar
smaller-editor-and-preview-font = Smaller editor and preview font
source-mode = Source mode
split-mode = Split mode
stop-sharing-or-leave-this-note = Stop sharing or leave this note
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
toggle-fold-at-caret = Toggle fold at caret
toggle-fullscreen = Toggle fullscreen
toggle-line-wrap = Toggle line wrap
toggle-performance-overlay = Toggle performance overlay
toggle-preview-full-width = Toggle preview full width
toggle-professional-mode = Toggle professional mode
toggle-sidebar = Toggle sidebar
toggle-synchronized-scrolling = Toggle synchronized scrolling
toggle-typewriter-mode = Toggle typewriter mode
undo-histories-and-the-file-change = Undo histories and the file-change list cleared
undo-remove-folder = Undo remove folder
unfold-all-headings = Unfold all headings
workspace-name = Workspace name
zoom = Zoom
zoom-in = Zoom in
zoom-out = Zoom out

## crates/app-core/src/command/nav.rs

cannot-open-url-error = Cannot open URL: { $error }
create = Create
create-note = Create note
created-path = Created { $path }
index-busy-link-to-note-not = Index busy: link to "{ $note }" not opened, click it again
note-name-does-not-exist = Note '{ $name }' does not exist.
only-http-https-and-mailto-links = Only http, https and mailto links can be opened
path-is-a-folder = { $path } is a folder

## crates/app-core/src/command/save.rs

cannot-read-the-untitled-note = Cannot read the untitled note
cannot-reload-error = Cannot reload: { $error }
cannot-save-path-error = Cannot save { $path }: { $error }
cannot-store-the-undo-history-error = Cannot store the undo history: { $error }
current-folder = Current folder
home-folder = Home folder
name-add-typ-for-a-typst = Name (add .typ for a Typst note)
path-already-exists-pick-another-name = { $path } already exists; pick another name
save-note-as = Save note as
saved = Saved
saved-as-path = Saved as { $path }
the-folder-does-not-exist = The folder does not exist
this-file-cannot-be-written-back = This file cannot be written back
this-file-was-opened-read-only = This file was opened read-only (invalid UTF-8)
untitled-notes-are-not-kept-because = Untitled notes are not kept because "Restore session" is off. Save before quitting?
you-have-unsaved-changes-save-before = You have unsaved changes. Save before quitting?

## crates/app-core/src/command/tabs.rs

cannot-delete-path-error = Cannot delete { $path }: { $error }
n-tabs-with-unsaved-changes-were =
    { $n ->
        [one] { $n } tab with unsaved changes was kept
       *[other] { $n } tabs with unsaved changes were kept
    }
save-changes-to-name = Save changes to { $name }?
save-name-before-closing = Save "{ $name }" before closing?
still-loading-note = Still loading note…

## crates/app-core/src/command/view.rs

appearance-is-fixed-while-professional-mode = Appearance is fixed while professional mode is on
cannot-open-snippets-folder-error = Cannot open snippets folder: { $error }
cannot-open-themes-folder-error = Cannot open themes folder: { $error }
font-size-pt = Font { $size } pt
larp-mode-is-off-while-professional = Larp mode is off while professional mode is on
readme = README
turn-on-larp-mode-in-settings = Turn on Larp mode in Settings > Extensions
typewriter-mode-off = Typewriter mode off
typewriter-mode-on = Typewriter mode on
zoom-percent = Zoom { $percent } %

## crates/app-core/src/command/workspace.rs

a-workspace-with-that-name-exists = A workspace with that name exists
added-path = Added { $path }
cannot-create-workspace-error = Cannot create workspace: { $error }
cannot-delete-workspace-error = Cannot delete workspace: { $error }
cannot-rename-workspace-error = Cannot rename workspace: { $error }
delete = Delete
delete-workspace-2 = Delete workspace
delete-workspace-name-your-files-are = Delete workspace "{ $name }"? Your files are not touched.
folder-is-already-in-the-workspace = Folder is already in the workspace
folder-overlaps-with-a-folder-already = Folder overlaps with a folder already in the workspace
nothing-to-undo = Nothing to undo
path-is-no-longer-a-folder = { $path } is no longer a folder
path-is-not-a-folder = { $path } is not a folder
removed-name-from-workspace = Removed { $name } from workspace
rescanning = Rescanning...
save-changes-before-deleting-this-workspace = Save changes before deleting this workspace?
save-changes-before-switching-workspace = Save changes before switching workspace?
the-folder-is-already-in-the = The folder is already in the workspace
undo = Undo
workspace-name-2 = Workspace "{ $name }"
workspace-name-not-found = Workspace "{ $name }" not found

## crates/app-core/src/dialogs.rs

cannot-start-directory-reader = cannot start directory reader

## crates/app-core/src/docs.rs

the-save-thread-is-not-running = the save thread is not running

## crates/app-core/src/editor/find_model.rs

bad-regex = bad regex

## crates/app-core/src/git/backup.rs

could-not-back-up-path-error = could not back up { $path }: { $error }; nothing was discarded
could-not-make-the-backup-folder = could not make the backup folder: { $error }
could-not-restore-path-error = could not restore { $path }: { $error }
discarded-path = Discarded { $path }
discarded-path-backup-backup = Discarded { $path }. Backup: { $backup }
discarding-a-folder-is-not-supported = Discarding a folder is not supported; use the file tree
no-discarded-file-to-restore = No discarded file to restore
not-a-backup-of-this-repository = Not a backup of this repository
path-changed-since-it-was-discarded = { $path } changed since it was discarded; not overwriting it. The copy is { $backup }
path-is-not-a-path-inside = '{ $path }' is not a path inside the repository
path-is-not-a-regular-file = { $path } is not a regular file; use a terminal
path-is-over-50-mb-too = { $path } is over 50 MB, too large to back up; discard it in a terminal
path-is-reached-through-a-symbolic = { $path } is reached through a symbolic link; use a terminal
restored-path = Restored { $path }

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
editor-inline-code = Editor: inline code
editor-insert-link = Editor: insert link
editor-italic = Editor: italic
editor-move-line-down = Editor: move line down
editor-move-line-up = Editor: move line up
editor-select-all-occurrences = Editor: select all occurrences
editor-select-next-occurrence = Editor: select next occurrence
editor-trigger-completion = Editor: trigger completion
editor-undo-last-cursor = Editor: undo last cursor
enter = Enter
enter-shift-enter-in-the-replace = Enter / Shift+Enter in the replace field
escape-with-several-carets = Escape with several carets
find-bar-replace-all = Find bar: replace all
follow-link-under-the-pointer-shift = Follow link under the pointer (Shift flips the new-tab choice)
indent-outdent-list-item = Indent / outdent list item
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
command-uses-its-default-shortcut-again = { $command } uses its default shortcut again
create-note-name = Create note '{ $name }'
enter-open-ctrl-enter-new-tab = Enter open  |  Ctrl+Enter new tab  |  Esc close
enter-run-alt-enter-set-shortcut = Enter run  |  Alt+Enter set shortcut  |  right-click more  |  Esc close
enter-search-esc-close = Enter search  |  Esc close
folder = Folder
indexing-n-notes =
    { $n ->
        [one] Indexing... { $n } note
       *[other] Indexing... { $n } notes
    }
n-notes =
    { $n ->
        [one] { $n } note
       *[other] { $n } notes
    }
not-indexed = not indexed
not-saved-to-a-folder = not saved to a folder
open = open
open-note-type-for-commands-for = Open note (type > for commands, # for tags)
press-the-new-shortcut-for-command = Press the new shortcut for { $command } (Esc cancels)
recent = recent
run-a-command = Run a command...
search-a-tag = Search a tag...
shortcuts-of-command-removed = Shortcuts of { $command } removed

## crates/app-core/src/plugins/module.rs

cannot-open-plugins-folder-error = Cannot open plugins folder: { $error }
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

## crates/app-core/src/prefetch.rs

cannot-start-background-reader = cannot start background reader
is-a-folder = is a folder

## crates/app-core/src/settings_model.rs

a-gutter-left-of-the-source = A gutter left of the source editor
a-note-deleted-while-open-leaves = A note deleted while open leaves its tab showing the new-tab page instead of closing it
a-note-shown-in-a-dock = A note shown in a dock pane without the focus keeps Source, Live or Split; off, it shows only its preview until you click into it
a-plugin-asks-for-its-permissions = A plugin asks for its permissions in its plugin.toml; a new plugin, or one that asks for more, waits for Enable. Reload reads the folder again
a-row-in-an-empty-tab = A row in an empty tab and an entry in the command palette
a-single-newline-inside-a-paragraph = A single newline inside a paragraph shows as a line break (Obsidian); off joins the lines with a space (CommonMark)
a-smear-behind-the-moving-caret = A smear behind the moving caret, like Zed or Neovide
accent = Accent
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
appearance = Appearance
arrow-keys-navigate-completion-popup = Arrow keys navigate completion popup
arrows-and-operators-as-one-glyph = Arrows and operators as one glyph: with a ligature font such as Lilex in the editor, and as Unicode glyphs in preview text; off draws every character on its own
ask = Ask
ask-first-the-dialog-s-checkbox = Ask first; the dialog's checkbox turns this off
attachment-location = Attachment location
attachment-specific-folder = Attachment specific folder
attachment-subfolder-name = Attachment subfolder name
attachments = Attachments
auto = Auto
auto-close-brackets-and-quotes = Auto-close brackets and quotes
auto-detects-latex-or-typst-per = Auto detects LaTeX or Typst per formula; inside $...$, $$...$$ and ```math; .typ notes stay Typst
automatic = Automatic
automatic-updates = Automatic updates
autosave = Autosave
autosave-delay-ms = Autosave delay (ms)
background-of-text-fields-and-of = Background of text fields and of the tab strip
behind-the-text-only = Behind the text only
big-notes = Big notes
block-quotes-in-the-editor = Block quotes in the editor
bold-text-in-the-editor = Bold text in the editor
built-in = Built-in
built-in-the-fast-native-preview = Built-in: the fast native preview. Typst (PDF): the note is converted to Typst and shown as pages, like its PDF export, with find, zoom and click-to-source
calendar = Calendar
calendar-file-name-without-md-yyyy-2 = Calendar: file name without .md; YYYY, MM, DD and the other Moment.js date tokens (dddd weekday, Do 1st, MMMM month, WW ISO week; [text] stays literal); the name must pin down one day; / makes subfolders
calendar-folder-under-the-first-workspace = Calendar: folder under the first workspace folder; empty = the folder itself
calendar-note-whose-text-starts-a = Calendar: note whose text starts a new daily note (path under the first workspace folder); empty = a heading with the date
calendar-which-workspace-folder-holds-the = Calendar: which workspace folder holds the daily notes and the template; empty = the first
caret = Caret
caret-glide-ms = Caret glide (ms)
caret-position = Caret position
caret-trail = Caret trail
character = Character
check-and-notify = Check and notify
check-spelling-in-quote-callouts = {"    "}Check spelling in quote callouts
check-spelling-inside-quotation-marks = {"    "}Check spelling inside quotation marks
clicking-a-folder-with-a-note = Clicking a folder with a note named like it (Foo/Foo.md) opens that note
code-block-background-in-source-view = Code block background in Source view
code-colour = Code colour
code-highlighting = Code highlighting
collaboration = Collaboration
collaborators-carets-in-a-shared-note = Collaborators' carets in a shared note are also drawn in the Markdown preview, in their colours
collapsed = Collapsed
colors = Colors
colour-files-from-the-snippets-folder = Colour files from the snippets folder, applied on top of the theme in name order
colours-fenced-code-blocks-in-preview = Colours fenced code blocks in Preview by language (Rust, Bash, and many more); off shows them as plain text
colours-of-the-app-default-a = Colours of the app: Default, a built-in theme or a file from the themes folder; every theme has a light and a dark variant
comment-colour = Comment colour
comments-in-the-editor = Comments in the editor
complete-links-and-tags-while-typing = Complete links and tags while typing
completion = Completion
confirm-before-moving-to-trash = Confirm before moving to trash
conflict-shortcut-is-also-used-by = Conflict: { $shortcut } is also used by { $commands }
ctrl-e-skips-hidden-view-buttons = Ctrl+E skips hidden view buttons
custom = Custom
custom-search-address = {"    "}Custom search address
custom-title-bar = Custom title bar
cycle-view-mode-leaves-out-the = Cycle view mode leaves out the modes whose button is turned off; off, it visits all modes
daily-note-name-2 = {"    "}Daily note name
daily-note-template-2 = {"    "}Daily note template
daily-notes-folder-2 = {"    "}Daily notes folder
daily-notes-workspace-folder = {"    "}Daily notes workspace folder
dark-2 = Dark
dark-mode-while-professional-mode-is = Dark mode while professional mode is on
default-fonts-and-sizes = {"    "}Default fonts and sizes
default-page-embed-height-px-0 = Default page embed height (px, 0 = natural)
default-view-mode = Default view mode
delete-the-copy = Delete the copy
deletes-the-stored-undo-histories-the = Deletes the stored undo histories, the undo steps of the open notes and the list of file changes
diagrams = Diagrams
dictionary-folders = {"    "}Dictionary folders
dot-files-and-folders-in-the = Dot files and folders in the tree
double-click-on-a-table-opens = Double-click on a table opens its source
download-and-install-automatically = Download and install automatically
download-dictionaries = {"    "}Download dictionaries
dropdown-arrows-and-the-fade-in = Dropdown arrows and the fade-in of menus
each-half-of-split-view-gets = Each half of Split view gets its own switch (Source, Live or Preview), e.g. Live | Preview or Source | Live; off, Split is Source | Preview
editable-embed-depth = Editable embed depth
editor = Editor
editor-background = Editor background
editor-font = Editor font
editor-font-file = Editor font file
editor-font-size = Editor font size
editor-text = Editor text
ellipsis-position = Ellipsis position (%)
embedded-pdf-and-typst-pages-are = Embedded PDF and Typst pages are at most this wide, in both the editor and the preview
embeds = Embeds
embeds-hover = Embeds & hover
embeds-inside-embeds-are-drawn-down = Embeds inside embeds are drawn down to this depth
emphasis-colour = Emphasis colour
end-space-fraction-of-viewport = End space (fraction of viewport)
everyone-in-a-shared-note-sees = Everyone in a shared note sees your caret and name flag in this colour; empty = a colour picked for you
exclude-patterns = Exclude patterns
excluded-folders = {"    "}Excluded folders
excluded-words = {"    "}Excluded words
experimental-visual-effects-and-views-off = Experimental visual effects and views; off while professional mode is on
extensions = Extensions
extensions-offered-next-to-the-name = Extensions offered next to the name when you create a note; the last one used is preselected
fallback-math-syntax-for-empty-blocks = Fallback math syntax for empty blocks
families-that-ship-with-the-app = Families that ship with the app
file-tree = File tree
files = Files
files-and-folders-with-the-hidden = Files and folders with the hidden or system attribute, such as desktop.ini
files-links = Files & links
files-that-are-not-markdown-typst = Files that are not Markdown, Typst or images
folder-indent-px = Folder indent (px)
folder-notes = Folder notes
folders-opening-and-closing-with-the = Folders opening and closing, with the arrow turning
follow-the-system = Follow the system
font = Font
galaxy-graph = {"    "}Galaxy graph
galaxy-solar-systems = {"    "}Galaxy solar systems
general = General
git = Git
git-integration = Git integration
graph-attachments-and-missing-notes = Graph: attachments and missing notes
graph-colour-by-tag = Graph: colour by tag
graph-colour-groups = Graph colour groups
graph-show-orphans = Graph: show orphans
graph-tag-gravity = Graph: tag gravity
graph-view = Graph view
graph-view-a-note-outside-every = Graph view: a note outside every colour group gets a fixed colour for its first tag
graph-view-linked-files-that-are = Graph view: linked files that are not notes, and links to notes that do not exist yet
graph-view-notes-with-the-same = Graph view: notes with the same first tag or colour group pull together
graph-view-notes-without-links = Graph view: notes without links
graph-view-one-group-per-line = Graph view: one group per line, a query and a colour, e.g. tag:project #f28e2b, path:journal #4e79a7 or a name part; the first matching group colours a note
heading-colour = Heading colour
headings-in-the-editor-and-the = Headings in the editor and the preview
height-of-embedded-pdf-and-typst = Height of embedded PDF and Typst pages without a #height= or |WxH size; 0 keeps the page's own size
hidden-folders = Hidden folders
hide-extensions-in-file-tree = Hide extensions in file tree
hide-files-hidden-by-the-os = Hide files hidden by the OS
hide-folder-notes = Hide folder notes
high-contrast = High contrast
higher-makes-every-transition-faster-lower = Higher makes every transition faster, lower slower (1 = default)
highlight-the-link-target-in-the = Highlight the link target in the tree
highlight-the-visible-part-of-big = Highlight the visible part of big notes
highlighting-size-limit-kib = Highlighting size limit (KiB)
hovering-a-link-to-a-note = Hovering a link to a note shows that note in a popup: only while Ctrl is held, always, or never
how-far-each-folder-level-is = How far each folder level is indented in the file tree
how-long-the-caret-takes-to = How long the caret takes to glide to its new place (lower is snappier, scaled by Animation speed)
how-long-the-smear-s-tail = How long the smear's tail lags behind the caret (0 = no trail, scaled by Animation speed)
how-note-shows-inline-collapsed-to = How ![[note]] shows: inline, collapsed to its title row (click to expand), or as a link only
how-solid-the-smear-is-next = How solid the smear is next to the caret
idle-time-before-a-note-is = Idle time before a note is saved
images-shown-dimmed-behind-an-empty = Images shown dimmed behind an empty tab; each new tab picks one at random and keeps it
indent-guides = Indent guides
inline = Inline
inline-code-and-fences-in-the = Inline code and fences in the editor
inline-html = Inline HTML
insert-spaces-for-tab = Insert spaces for Tab
inside-a-popup-completes-typst-symbols = Inside $...$ a popup completes Typst symbols and functions or LaTeX commands; Tab or Enter accepts, Tab then jumps to the next placeholder
installed-plugins = Installed plugins
interface = Interface
iron-sheets-links = iron-sheets links
italic-text-in-the-editor = Italic text in the editor
kanban-boards = Kanban boards
keep-the-caret-line-at-a = Keep the caret line at a fixed height in the viewport when typing or moving the caret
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
larp-mode = Larp mode
larp-mode-hide-chrome-center-text = Larp mode: hide chrome, center text, and cast an upward glow above the writing line
larp-mode-interactive-3d-gpu-galaxy = Larp mode: interactive 3D GPU galaxy graph of all notes and links around a black hole
larp-mode-organize-note-clusters-into = Larp mode: organize note clusters into orbiting suns, planets, moons, and rings
latex-or-typst-over-each-formula = "LaTeX" or "Typst" over each $$...$$ formula
layout = Layout
leave-the-folder-note-out-of = Leave the folder note out of its folder's rows
left-out-of-everything-tree-quick = Left out of everything: tree, quick open, index, links and search. Globs such as node_modules, *.bak, drafts/**
lenient-inline-math = Lenient inline math
lets-the-system-open-links-like = Lets the system open links like iron-sheets://open?root=Notes&path=a.md in this program. Windows: writes HKCU\Software\Classes\iron-sheets; Linux: writes ~/.local/share/applications/iron-sheets-links.desktop and runs xdg-mime. Nothing is written until you press the button
ligatures = Ligatures
ligatures-also-in-code-spans-and = Ligatures: also in code spans and code blocks (editor and preview; the preview needs the editor font to ligate)
ligatures-in-code = {"    "}Ligatures in code
ligatures-in-preview = {"    "}Ligatures in preview
ligatures-show-in-preview-text-as = Ligatures: show -> => <= >= != <-> <=> in preview text as arrows and operators; copying gives the typed characters
light-2 = Light
light-or-dark-variant-of-the = Light or dark variant of the theme, or follow the system
lilex-ligatures = Lilex (ligatures)
line-and-column = Line and column
line-breaks-as-typed = Line breaks as typed
link-a-note-to-itself = {"    "}Link a note to itself
link-colour = Link colour
link-only = Link only
links = Links
links-in-the-editor-the-preview = Links in the editor, the preview and the interface
linux-a-middle-click-pastes-the = Linux: a middle click pastes the text last selected anywhere on the desktop (the primary selection). Off: it pastes nothing
live = Live
live-a-double-click-in-a = Live: a double click in a table cell shows the table's Markdown. Off: it selects the word in the cell
live-button = {"    "}Live button
live-preview = Live preview
looks-for-a-new-release-on = Looks for a new release on GitHub at most once a day, after the window is shown; Check for updates in the command palette looks now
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
maximum-embed-depth = Maximum embed depth
maximum-embed-height-rows = Maximum embed height (rows)
menu-bar-sidebar-button = Menu bar: sidebar button
mermaid-blocks-as-images-off-shows = ```mermaid blocks as images; off shows the code
middle-click-pastes-the-selection = Middle-click pastes the selection
minimum-length = {"    "}Minimum length
month-grid-in-the-sidebar-clicking = Month grid in the sidebar; clicking a day opens or creates its daily note (command: Open today's daily note)
mouse-back-forward-buttons = Mouse back/forward buttons
mouse-buttons-4-and-5-go = Mouse buttons 4 and 5 go back and forward in the tab's history
mouse-wheel-scrolling-in-all-panes = Mouse-wheel scrolling in all panes (1 = default)
name-hidden-show-it-again-in = { $name } hidden. Show it again in Settings > { $section }
name-shown-to-collaborators = Name shown to collaborators
names-in-the-file-tree-are = Names in the file tree are shown without these extensions: md, typ
never = Never
new-note-extensions = New note extensions
new-tab-background-images = New-tab background images
new-tab-page = New-tab page
new-tab-quotes = New-tab quotes
nn-dot-is-a-formula-too = $NN dot $ is a formula too (plain words with a space before the closing $, as Typst symbol names are); off, such text stays text, as $PATH are $ should. Markdown itself never takes a $ after a space as a closer
no-caret-trail = {"    "}No caret trail
no-colour-overrides-themes-or-snippets = {"    "}No colour overrides, themes or snippets
no-file-dialog-is-available-on = No file dialog is available on this system: type the path
no-larp-mode = {"    "}No larp mode
no-new-tab-image-or-quotes = {"    "}No new-tab image or quotes
no-performance-overlay = {"    "}No performance overlay
not-shown-in-the-tree-or = Not shown in the tree or quick open, but still indexed, so links and embeds into them work (e.g. assets). Same globs as Exclude patterns
note-embeds-can-be-edited-in = ![[Note]] embeds can be edited in place down to this depth; 0 shows them read-only
note-embeds-show-at-most-this = ![[Note]] embeds show at most this many rows: the editor box scrolls, the preview ends with a link to the note
notes-above-the-size-limit-highlighted = Notes above the size limit: highlighted around the viewport only (Markdown). Off shows them as plain text
notes-with-front-matter-kanban-plugin = Notes with front matter kanban-plugin show as a board in Preview; off shows them as plain Markdown
number-colour = Number colour
number-of-indexed-notes-indexing-progress = Number of indexed notes (indexing progress always shows)
numbers-in-the-editor = Numbers in the editor
off = Off
off-collaborators-carets-do-not-glide = Off: collaborators' carets do not glide or blink; your own caret keeps its animation
off-gives-a-horizontal-scroll-bar = Off gives a horizontal scroll bar
off-the-system-browser-on-a = Off: the system browser. On: a browser tab, whose page shows in a separate window
on-save = On save
on-tab-types-spaces-off-tab = On: Tab types spaces. Off: Tab types a tab character
only-these-folders = {"    "}Only these folders
open-links-in-a-new-tab = Open links in a new tab
open-the-completion-popup-automatically-when = Open the completion popup automatically when typing [[ or #; Ctrl+Space always opens it at the caret
open-web-links-in-a-browser = Open web links in a browser tab
optional-ttf-or-otf-file-used = Optional TTF or OTF file used instead; read only when set. Bold and italic use the same file
order-and-visibility-of-the-views-2 = Order and visibility of the views in the sidebar header; hidden views stay in the palette and the View menu
outline-the-file-of-the-link = Outline the file of the link under the caret, or its nearest shown folder
page-embed-width-of-pane = Page embed width (% of pane)
page-preview-on-hover = Page preview on hover
pages = Pages
pages-embeds-and-hover-previews-of = Pages: embeds and hover previews of .typ files show the compiled pages. Source: they show the Typst code
panes-views = Panes & views
personal-word-list = {"    "}Personal word list
plain-text-in-the-editor = Plain text in the editor
plugins = Plugins
points = Points
present-the-app-clean-light-theme = Present the app clean: light theme, default fonts and sizes, no caret trail, perf overlay or new-tab extras (each can be left alone below). Your settings stay saved; UI zoom and high contrast (accessibility) are kept
preview = Preview
preview-button = {"    "}Preview button
preview-font = Preview font
preview-font-file = Preview font file
preview-font-size = Preview font size
preview-full-width = Preview full width
preview-prose-uses-the-editor-font = Preview prose uses the editor font family instead of the preview font
professional-mode = Professional mode
professional-mode-hides-the-f12-performance = Professional mode hides the F12 performance overlay
professional-mode-hides-the-new-tab = Professional mode hides the new-tab background image and quote
professional-mode-ignores-your-colours-theme = Professional mode ignores your colours, theme file and snippets
professional-mode-turns-larp-mode-off = Professional mode turns larp mode off
professional-mode-turns-the-caret-trail = Professional mode turns the caret trail off
professional-mode-uses-the-default-fonts = Professional mode uses the default fonts and font sizes
professional-theme = {"    "}Professional theme
program-a-new-terminal-runs-empty = Program a new terminal runs; empty: your default shell ($SHELL, on Windows PowerShell)
quick-open-also-lists-folders-opening = Quick open also lists folders; opening one shows it in the file tree
quote-colour = Quote colour
quotes-file = Quotes file
re-render-mermaid-diagrams = Re-render Mermaid diagrams
readable-line-length-in-editor = Readable line length in editor
recording-cancelled = Recording cancelled
red-underline-under-unknown-words-in = Red underline under unknown words in the Markdown source editor (not in code, math, links, tags or front matter); right-click a word for suggestions. Uses the Hunspell dictionaries found in the folders below; none are bundled
register-iron-sheets-links = Register iron-sheets links
render-math-in-markdown = Render math in Markdown
render-mermaid-diagrams = Render Mermaid diagrams
reopen-the-tabs-of-the-last = Reopen the tabs of the last session when a workspace opens
restore-session = Restore session
rewrite-links-to-a-note-or = Rewrite links to a note or folder that is renamed or moved
run-the-wasm-plugins-in-the = Run the WASM plugins in the plugins folder of the settings folder; each one runs only after you enable it below, sandboxed and without network
same-folder-as-the-note = Same folder as the note
save-changed-notes-automatically = Save changed notes automatically
saved-unsaved-draft-read-only = Saved, Unsaved, Draft, Read-only
saving = Saving
scale-factor-of-the-whole-interface = Scale factor of the whole interface
scroll-source-and-preview-together = Scroll source and preview together
scroll-speed = Scroll speed
scrollable-space-above-the-first-line = Scrollable space above the first line in the editor and preview, as a fraction of viewport height (0 = off)
scrollable-space-below-the-last-line = Scrollable space below the last line in the editor and preview, as a fraction of viewport height (0 = off)
search-engine = Search engine
search-folders = Search folders
selected-rows-selection-and-quote-bar = Selected rows, selection and quote bar
shift-flips-the-choice-for-one = Shift flips the choice for one click
shortcut-not-set-reason = { $shortcut } not set: { $reason }
shortcut-set-for-command = { $shortcut } set for { $command }
show-a-random-quote-at-the = Show a random quote at the bottom of an empty tab
show-cursor-in-preview = Show cursor in preview
show-embeds-in-source = Show embeds in Source
show-hidden-files = Show hidden files
show-kbd-ctrl-kbd-as-a = Show <kbd>Ctrl</kbd> as a key and <sup>, <sub>, <mark>, <u>, <s>, <b>, <i>, <code> as formatting in Preview and Live preview; off shows the tags as written
show-line-numbers = Show line numbers
show-non-note-files = Show non-note files
show-open-random-note = Show 'Open random note'
show-other-people-s-carets-in = Show other people's carets in the preview
show-the-active-branch-and-dirty = Show the active branch and dirty count in the status bar, file status badges in the tree, and diff markers in the editor gutter (uses system git)
shown-at-your-caret-in-shared = Shown at your caret in shared notes; empty = "Guest"
shown-for-the-active-note = Shown for the active note
shows-and-hides-the-sidebar-left = Shows and hides the sidebar, left of the File menu; Ctrl+B and the View menu stay
sidebar-views = Sidebar views
snippets = Snippets
source = Source
source-button = {"    "}Source button
source-live-and-the-split-editor = Source, Live and the Split editor wrap in a centred 900 px column like the preview; Toggle preview full width turns it off for both
source-split-and-preview-the-view = Source, Split and Preview; the View menu and the palette stay
source-view-shows-the-embedded-note = Source view shows the embedded note in a box below its ![[...]] line
spaces-per-indent-level-tab-shift = Spaces per indent level (Tab, Shift+Tab, lists); a tab character is painted this wide in the editor and the preview
specific-folder = Specific folder
spell-check = Spell check
spell-check-a-word-is-right = Spell check: a word is right if any checked dictionary accepts it
spell-check-also-check-quote-and = Spell check: also check > [!quote] and > [!cite] callouts; off (the default), they are not underlined
spell-check-also-check-words-between = Spell check: also check words between double quotes ("…", “…”, „…“); off (the default), quoted text is not underlined
spell-check-downloads-the-libreoffice-hunspell = Spell check: downloads the LibreOffice Hunspell dictionary of a language into the dictionaries folder of the settings folder, which is searched before the folders above
spell-check-folders-searched-for-xx = Spell check: folders searched for xx_XX.dic + xx_XX.aff pairs (UTF-8, ISO8859-1 or ISO8859-15); ~ is your home folder; an earlier folder wins when a language is in several
spell-check-languages = {"    "}Spell check languages
spell-check-words-you-added-with-2 = Spell check: words you added with Add to dictionary; they are right in every language. One entry per line in this file; a word with its forms is the word, a slash and the endings: zeilenbasiert/e,es,en,er,em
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
stores-each-note-s-undo-steps = Stores each note's undo steps next to the cache, so Undo still works after a restart; used only while the note was not changed by another program. Off deletes the stored histories
string-colour = String colour
strings-in-the-editor = Strings in the editor
strong-colour = Strong colour
stronger-text-and-border-colours = Stronger text and border colours
subfolder-of-the-note-s-folder = Subfolder of the note's folder
sym-name = #sym.name
symbol-panel-insert-mode = Symbol panel insert mode
symbols-fonts = Symbols & fonts
synchronized-scroll-alignment = Synchronized scroll alignment
synchronized-scrolling = Synchronized scrolling
synchronized-scrolling-the-view-menu-and = Synchronized scrolling; the View menu and the palette stay
syntax-labels-in-the-source-view = Syntax labels in the source view too
syntax-labels-only-in-auto-mode = Syntax labels only in Auto mode
tab-bar = Tab bar
tab-width = Tab width
tag-colour = Tag colour
tags-in-the-editor = Tags in the editor
terminal = Terminal
terminal-shell = Terminal shell
text-file-for-the-new-tab-2 = Text file for the new-tab quotes, one per line, optional ' - author'; empty = built-in quotes
text-size-of-the-interface-in = Text size of the interface in points; UI zoom scales everything on top
text-that-matches-a-note-name = Text that matches a note name, title or alias is shown as a link in the editor (Ctrl+click) and in Preview (click). Nothing is written to the note and it is not a backlink; the command Convert virtual link to real link writes [[...]]
the-arrows-left-of-the-tabs = The arrows left of the tabs; Alt+Left and Alt+Right stay
the-editor-s-caret-is-drawn = The editor's caret is drawn in the preview too: in the text, in a table cell, next to a formula's symbol; a Mermaid diagram outlines the label on the caret's line
the-interface-growing-or-shrinking-to = The interface growing or shrinking to a new UI zoom
the-labels-switched-on-above-next = The labels switched on above, next to the formulas' source in the editor
the-live-view-mode-one-editor = The Live view mode: one editor that shows the Markdown rendered outside the caret line. Off: no Live mode; tabs in it show Source
the-menu-bar-becomes-the-window = The menu bar becomes the window title bar, without the system frame. Applies after a restart
the-next-to-the-tabs-ctrl = The + next to the tabs; Ctrl+T stays
the-sidebar-sliding-out-and-in = The sidebar sliding out and in with Ctrl+B
the-text-caret-gliding-to-its = The text caret gliding to its new place and fading as it blinks
the-workspace-button-the-workspace-menu = The workspace button; the Workspace menu stays
theme = Theme
thickness-of-the-smear-s-tail = Thickness of the smear's tail relative to the caret height, 0 to 1
thin-vertical-lines-at-each-indentation = Thin vertical lines at each indentation level (tab width) in the Source and Live editor
title-bar = Title bar
today-path = Today: { $path }
today-path-the-name-does-not = Today: { $path } (the name does not pin down one day, so the default is used)
toolbar-back-and-forward-buttons = Toolbar: back and forward buttons
toolbar-new-tab-button = Toolbar: new tab button
toolbar-sync-button = Toolbar: sync button
toolbar-view-mode-buttons = Toolbar: view mode buttons
toolbars = Toolbars
top-of-viewport = Top of viewport
top-space-fraction-of-viewport = Top space (fraction of viewport)
trail-length-ms = Trail length (ms)
trail-opacity = Trail opacity
trail-width-fraction-of-caret-height = Trail width (fraction of caret height)
typewriter-caret-height-fraction-of-viewport = Typewriter caret height (fraction of viewport)
typewriter-mode = Typewriter mode
typewriter-mode-2 = {"    "}Typewriter mode
typing-or-adds-the-closing-one = Typing ( [ {"{"} " ' ` or $ adds the closing one
typst = Typst
typst-embeds-show = Typst embeds show
typst-in-markdown-notes = Typst in Markdown notes
typst-math-in-and = Typst math in $...$ and $$...$$
typst-pdf = Typst (PDF)
ubuntu-sans-serif = Ubuntu (sans-serif)
ui-font-size = UI font size
ui-zoom = UI zoom
unchanged = Unchanged
unfocused-panes-keep-their-view-mode = Unfocused panes keep their view mode
untitled-notes-when-the-default-view = Untitled notes when the default view is Preview
up-and-down-choose-an-item = Up and Down choose an item when the popup is open; off, they move the caret and close the popup (Ctrl+N and Ctrl+P always navigate it)
update-links-on-rename = Update links on rename
updates = Updates
use-editor-font-in-preview = Use editor font in preview
use-system-fonts = Use system fonts
used-by-specific-folder-a-path = Used by "Specific folder": a path on disk
used-by-subfolder-of-the-note = Used by "Subfolder of the note's folder"; default assets
used-when-the-search-engine-is = Used when the search engine is Custom; %s stands for the search words, e.g. https://example.org/search?q=%s
vertical-position-of-the-caret-in = Vertical position of the caret in typewriter mode, from 0.1 (top) to 0.9 (bottom); 0.5 is centred
view-for-a-new-untitled-note-2 = View for a new untitled note while the default view mode is Preview, so you can type into it; Live without the Live preview extension is Source
view-mode-switch-the-live-button = View mode switch: the Live button (Markdown, with the Live preview extension)
view-mode-switch-the-preview-button = View mode switch: the Preview button
view-mode-switch-the-source-button = View mode switch: the Source button
view-mode-switch-the-split-button = View mode switch: the Split button
view-used-when-a-note-is = View used when a note is opened
virtual-links = Virtual links
virtual-links-a-name-must-be = Virtual links: a name must be a whole word, the start of a word, or may be any part of a word
virtual-links-also-link-a-note = Virtual links: also link a note's own name and headings inside that note
virtual-links-headings-of-all-notes = Virtual links: headings of all notes are names too; a match opens the note at that heading
virtual-links-link-only-to-notes-2 = Virtual links: link only to notes in these folders, relative to their workspace folder; empty = all
virtual-links-names-that-are-never = Virtual links: names that are never shown as a link (any case)
virtual-links-never-link-to-notes-2 = Virtual links: never link to notes in these folders, relative to their workspace folder
virtual-links-only-text-with-the = Virtual links: only text with the same upper and lower case as the note name
virtual-links-shorter-names-in-characters = Virtual links: shorter names (in characters) are never matched
what-clicking-a-symbol-inserts = What clicking a symbol inserts
what-happens-to-your-copy-of = What happens to your copy of a note or folder someone stopped sharing with you
when-a-host-stops-sharing = When a host stops sharing
where-a-long-name-in-the = Where a long name in the file tree is shortened: 0 at the start, 100 at the end
where-pasted-images-are-saved = Where pasted images are saved
which-point-in-split-view-stays = Which point in split view stays aligned: the top of the pane or the caret line
while-typing = While typing
while-typing-after-a-short-pause = While typing: after a short pause. On save: the last picture stays until the note is saved (autosave counts). A syntax error keeps the last picture and shows the message below it
whole-line = Whole line
whole-line-fills-the-row-behind = Whole line fills the row behind a fenced code block, as in Live; also in the Split editor
whole-words = Whole words
with-a-fixed-math-syntax-every = With a fixed math syntax every formula has it anyway
with-ctrl = With Ctrl
with-math-syntax-auto-a-symbol = With Math syntax Auto, a symbol inserted into an empty formula ($$ $$) has nothing to detect the syntax from; it is written in this one
word-starts = Word starts
words-typed-in-a-browser-tab = Words typed in a browser tab's address bar that are not a web address are searched here
workspace-root-folder-of-the-note = Workspace root folder of the note
wrap-long-lines = Wrap long lines
your-caret-colour = Your caret colour

## crates/app-core/src/sidebar/links_model.rs

backlinks = Backlinks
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
target-line-line = -> { $target } — line { $line }
unresolved = {" "}(unresolved)

## crates/app-core/src/sidebar/moves.rs

a-link-was-left-unchanged-the = a link was left unchanged: the new name has # | [ ] ^ or < >
cannot-move-a-folder-into-itself = Cannot move a folder into itself
cannot-move-error = Cannot move: { $error }
could-not-edit = could not edit
could-not-update-links-in-n =
    { $n ->
        [one] Could not update links in { $n } note: { $list }
       *[other] Could not update links in { $n } notes: { $list }
    }
don-t-update = Don't update
links-not-checked-still-indexing = Links not checked: still indexing
moved-name-to-folder = Moved { $name } to { $folder }
n-links =
    { $n ->
        [one] { $n } link
       *[other] { $n } links
    }
opened-and-edited-meanwhile-its-file = opened and edited meanwhile; its file changed on disk
read-only = read-only
update = Update
update-links = Update links
update-links-in-n-notes =
    { $n ->
        [one] Update links in { $n } note?
       *[other] Update links in { $n } notes?
    }
updated-links-in-notes = Updated { $links } in { $notes }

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

## crates/app-core/src/statusbar_model.rs

changes-in-some-folders-are-not = Changes in some folders are not detected. Raise fs.inotify.max_user_watches (sysctl), then press Rescan.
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
unsaved = Unsaved

## crates/app-core/src/terminal.rs

a-program-is-still-running-in = A program is still running in this terminal. Closing the tab ends it.
close = Close
close-terminal = Close terminal?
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

cannot-install-plugin-error = Cannot install plugin: { $error }
indexing-could-not-start-no-threads = Indexing could not start: no threads available
installed-plugin-name = Installed plugin { $name }
installed-plugin-name-turn-plugins-on = Installed plugin { $name }; turn Plugins on in Settings > Plugins
no-native-file-dialog-available-using = No native file dialog available; using the built-in folder browser
no-native-file-dialog-available-using-2 = No native file dialog available; using Quick Open
no-system-font-for-script-installed = No system font for { $script } installed
rescan = Rescan

## crates/ui-egui/src/collab.rs

active-shares = Active shares
always-do-this = Always do this
an-iron-sheets-join-link-with = An iron-sheets://join link with the ticket: opening it fills in the join field
and-n-more-2 =
    { $n ->
        [one] and { $n } more
       *[other] and { $n } more
    }
cancel = Cancel
cannot-open-the-folder-dialog-error = Cannot open the folder dialog: { $error }
changeable-in-settings-when-a-host = Changeable in Settings: When a host stops sharing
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
connected-edits-sync-live = Connected: edits sync live
connecting-to-the-host = Connecting to the host...
copy-link = Copy link
delete-copy = Delete copy
delete-your-copy-of-the-folder = Delete your copy of the folder, or keep it as your own?
delete-your-copy-of-the-note = Delete your copy of the note, or keep it as your own?
everyone-in-this-share-sees-the = Everyone in this share sees the comments; they disappear when the share ends.
everyone-who-joined-is-disconnected = Everyone who joined is disconnected
failed-why = Failed: { $why }
file-line-line = { $file }, line { $line }
file-line-line-quote = { $file }, line { $line }: { $quote }
follow = Follow
go-to = Go to
highlight = Highlight
highlight-by-name = Highlight by { $name }
hosting-you-share-this-folder = Hosting: you share this folder
hosting-you-share-this-note = Hosting: you share this note
join = Join
join-a-share = Join a share
join-a-shared-note-or-folder-2 = Join a shared note or folder: paste its ticket or its iron-sheets://join link
joined-a-copy-of-someone-else = Joined: a copy of someone else's note
joined-a-copy-of-someone-else-2 = Joined: a copy of someone else's folder
joined-live = Joined live
keep-copy = Keep copy
leave = Leave
link-copied-whoever-opens-it-gets = Link copied: whoever opens it gets the join field filled in
message-enter-sends-shift-enter-starts = Message: Enter sends, Shift+Enter starts a new line
n-here =
    { $n ->
        [one] { $n } here
       *[other] { $n } here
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
new-comment = New comment
no-messages-yet-chat-is-kept = No messages yet. Chat is kept in memory only, while this share runs: nothing is saved.
no-shared-note-open = no shared note open
nobody-has-joined-yet = nobody has joined yet
notes-in-this-share = Notes in this share
nothing-is-shared-share-a-note = Nothing is shared. Share a note or a folder above, or paste a ticket below to join one.
nothing-is-shared-yet-share-a = Nothing is shared yet: share a note or a folder first
open-the-note-name-is-on = Open the note { $name } is on and scroll with them
or-scroll-yourself-or-press-esc = Or scroll yourself, or press Esc
password = Password
password-optional = Password (optional)
password-protected-guests-need-the-ticket = Password protected: guests need the ticket and the password
pdf-page-page = PDF page { $page }
removes-the-comment-for-everyone-its = Removes the comment for everyone (its author or the host can)
reply = Reply
reply-enter-sends = Reply: Enter sends
resolve = Resolve
role-with-names = { $role }, with { $names }
send = Send
send-it-to-the-people-you = Send it to the people you want to edit with
share = Share
share-folder-2 = Share folder
share-this-folder-live-set-a = Share this folder live; set a password in the collaboration panel first if you want one
share-this-note = Share this note
share-this-note-live-set-a = Share this note live; set a password in the collaboration panel first if you want one
shared-live-by-you = Shared live by you
show-name-s-caret = Show { $name }'s caret
starting-the-network = Starting the network...
stop-following = Stop following
stop-sharing = Stop sharing
stopped-at-the-limit-of-max = stopped at the limit of { $max }
the-commented-text-is-not-here = (the commented text is not here yet)
the-host-left-why-edits-made = The host left ({ $why }). Edits made now are merged on reconnect.
the-host-stopped-sharing-delete-your = The host stopped sharing. Delete your copy or keep it as your own.
the-others-have-not-said-who = (the others have not said who they are yet)
the-ticket-is-a-password-everyone = The ticket is a password: everyone who has it can join and edit this note while you share it. It holds your IP addresses. Stop sharing is the only way to revoke it; Retry keeps it valid.
ticket-copied-send-it-to-the = Ticket copied: send it to the people you want to edit with
used-by-the-next-share-guests = Used by the next share. Guests need it besides the ticket: tell it another way than the ticket
visible-to-everyone-in-the-share = Visible to everyone in the share while it runs; it disappears when the share ends.
waiting-for-someone-to-join-with = Waiting for someone to join with the ticket
you = You
you-me = You ({ $me })

## crates/ui-egui/src/command.rs

cannot-copy-to-the-clipboard-error = Cannot copy to the clipboard: { $error }
copied-as-file = Copied as file

## crates/ui-egui/src/dialogs.rs

add-folder-to-workspace-2 = Add folder to workspace
add-this-extension-to-the-list = Add this extension to the list
browse = Browse…
choose-the-place-in-the-system = Choose the place in the system file dialog
do-not-show-again = Do not show again
file-extension = File extension
filter-folders = Filter folders
finish-or-cancel-the-system-file = Finish or cancel the system file dialog first
folder-path = Folder path
go = Go
go-to-this-folder = Go to this folder
loading = Loading...
name-must-not-be-empty = Name must not be empty
no-folder-matches-the-filter = No folder matches the filter
no-native-file-dialog-available-pick = No native file dialog available; pick a folder from the list
not-a-folder = Not a folder
notes = Notes
other-extension = Other extension
select-this-folder = Select this folder

## crates/ui-egui/src/dock.rs

an-empty-tab-stays-in-the = An empty tab stays in the main window
close-title = Close { $title }
could-not-open-a-window-its =
    { $n ->
        [one] Could not open a window; its { $n } tab moved to the main window (Move to new window in a tab's menu tries again)
       *[other] Could not open a window; its { $n } tabs moved to the main window (Move to new window in a tab's menu tries again)
    }
drag-a-view-here-or-pick = Drag a view here, or pick one above
move-to-main-window = Move to main window
move-to-new-window = Move to new window
move-to-the-main-area = Move to the main area
move-to-the-sidebar = Move to the sidebar
new-window = New window
not-saved-to-a-folder-yet = Not saved to a folder yet (Ctrl+S)
release-to-move-to-the-sidebar = Release to move to the sidebar
release-to-open-in-a-new = Release to open in a new window
shared = shared
the-tab-is-already-alone-in = The tab is already alone in its window
unsaved-changes-in-name-answer-in = Unsaved changes in { $name }: answer in the main window
view-panel = { $view } panel

## crates/ui-egui/src/editor/ctxmenu.rs

add-to-dictionary = Add to dictionary
align-center = Align center
align-left = Align left
align-right = Align right
bold = Bold
clear-column = Clear column
clear-row = Clear row
code = Code
convert-to-real-link = Convert to real link
copy = Copy
cut = Cut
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
no-suggestions = No suggestions
open-in-new-tab = Open in new tab
open-link = Open link
paste-as-plain-text = Paste as plain text
select-all = Select all
strikethrough = Strikethrough
table = Table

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
heading-heading-not-found-in-name = Heading "{ $heading }" not found in { $name }
name-not-found = "{ $name }" not found
not-a-markdown-note-ctrl-click = Not a Markdown note: Ctrl+click the title to open it
open-externally = Open externally

## crates/ui-egui/src/editor/features.rs

could-not-save-the-pasted-image = Could not save the pasted image: { $error }
save-the-note-first-to-paste = Save the note first to paste images
saved-name-but-its-note-is = Saved { $name }, but its note is gone or read-only: link not inserted
saved-name-but-the-link-could = Saved { $name }, but the link could not be inserted
the-attachment-folder-is-outside-the = The attachment folder is outside the workspace: the image link will not resolve in the preview

## crates/ui-egui/src/editor/find.rs

find = Find
match-case-2 = Match case
next = Next
previous = Previous
regular-expression = Regular expression
replace = Replace…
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
mermaid-diagram-could-not-be-rendered = Mermaid diagram could not be rendered: { $error }
more = More
row = Row

## crates/ui-egui/src/editor/mod.rs

cannot-link-name-rename-it-without = Cannot link "{ $name }": rename it without # | ^ [ ]
the-index-is-busy-drop-the = The index is busy: drop the file again

## crates/ui-egui/src/editor/paste_image.rs

invalid-attachment-subfolder-name-using-assets = Invalid attachment subfolder name; using assets
the-attachment-folder-must-be-an = The attachment folder must be an absolute path; using assets

## crates/ui-egui/src/editor/view.rs

live-preview-is-off-above-size = Live preview is off above { $size } KB (the highlight limit): the note is shown as source
note-editor = Note editor
paste-refused-size-mb-is-above = Paste refused: { $size } MB is above the { $limit } MB limit
that-undo-step-is-outside-this = That undo step is outside this embedded section: open the note to undo it

## crates/ui-egui/src/editor/wiki.rs

listing-files = Listing files...

## crates/ui-egui/src/git_dialogs.rs

back-to-the-list = Back to the list
branch = Branch
cancel-rename = Cancel rename
create-branch-name = Create branch { $name }
create-branch-name-from-current = Create branch { $name } from { $current }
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

## crates/ui-egui/src/larp/galaxy.rs

add-notes-to-populate-the-galaxy = Add notes to populate the galaxy
building-galaxy = Building galaxy...
filter-notes = Filter notes...
galaxy-graph-is-turned-off = Galaxy graph is turned off
glow = Glow
in-n-in-out-n-out = { $in_n } in · { $out_n } out
labels = Labels
moon = Moon
notes-notes-links-links = { $notes } notes · { $links } links
notes-notes-systems-systems-links-links = { $notes } notes · { $systems } systems · { $links } links
open-note = Open note
open-settings = Open Settings
pause = Pause
planet = Planet
play = Play
preparing-galaxy = Preparing galaxy...
professional-mode-keeps-visual-extras-off = Professional mode keeps visual extras off until you turn it off or allow larp mode.
reset-view = Reset view
rogue-star = Rogue star
solar-systems = Solar systems
sun = Sun
turn-off-professional-mode = Turn off professional mode
turn-on-larp-mode-and-galaxy = Turn on Larp mode and Galaxy graph in Settings > Extensions.

## crates/ui-egui/src/larp/typewriter.rs

exit = Exit
exit-typewriter-mode = Exit Typewriter mode
start-writing-or-exit-back-to = Start writing or exit back to your workspace.
typewriter-mode-esc-to-exit = Typewriter mode · Esc to exit

## crates/ui-egui/src/menu.rs

edit = Edit
file = File
help = Help
hide-sidebar = Hide sidebar
no-folders = No folders
remove-folder = Remove folder
show-sidebar = Show sidebar
switch-workspace = Switch workspace
view = View
workspace = Workspace

## crates/ui-egui/src/newtab.rs

the-quotes-file-could-not-be = The quotes file could not be read

## crates/ui-egui/src/palette.rs

no-matches = No matches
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
open-in-the-default-app = Open in the default app
page-n = Page { $n }
page-n-of-m = Page { $n } of { $m }
page-number = Page number
password-protected-pdf-files-are-not = Password-protected PDF files are not supported.
pdf-has-no-pages = PDF has no pages
previous-page = Previous page
this-pdf-has-no-text-layer = This PDF has no text layer (for example a scan), so there is nothing to search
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
cannot-start-excalidraw-renderer-error = Cannot start Excalidraw renderer: { $error }
edit-drawing-source-ctrl-e = Edit drawing source (Ctrl+E)
edit-externally = Edit externally
empty-excalidraw-drawing = Empty Excalidraw drawing
excalidraw-rendering-failed-unexpectedly = Excalidraw rendering failed unexpectedly
fit = Fit
fit-the-drawing-to-the-pane = Fit the drawing to the pane
render-error-showing-previous-error = Render error (showing previous): { $error }
this-drawing-has-no-visible-elements = This drawing has no visible elements.
view-source = View source

## crates/ui-egui/src/preview/markdown.rs

click-to-open-excalidraw-drawing = Click to open Excalidraw drawing
document-not-loaded = Document not loaded
full-width = Full width
fullscreen = Fullscreen
image = Image
open-in-new-window = Open in new window
rendered-as-name = Rendered as { $name }
show-in-source = Show in source
updating-preview = Updating preview…

## crates/ui-egui/src/preview/md/diagram.rs

diagram = Diagram

## crates/ui-egui/src/preview/md/embed.rs

n-more-lines-2 =
    { $n ->
        [one] … { $n } more line
       *[other] … { $n } more lines
    }

## crates/ui-egui/src/preview/md/layout.rs

embed-cycle = (embed cycle)
excalidraw-drawing-could-not-be-rendered = Excalidraw drawing could not be rendered: { $error }
footnote-name = Footnote { $name }
target-loading = » { $target } (loading)

## crates/ui-egui/src/preview/md/mermaid.rs

mermaid-is-not-built-in-cargo = Mermaid is not built in (cargo feature `mermaid`)

## crates/ui-egui/src/preview/mod.rs

cannot-show-image-error = Cannot show image: { $error }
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

add-then-press-enter = Add, then press Enter
all-shortcuts-reset-to-their-defaults = All shortcuts reset to their defaults
also-in-place = Also in { $place }
automatic-2 = automatic
back = Back
back-alt-left = Back (Alt+Left)
back-to-the-theme-theme-s = Back to the { $theme } theme's own colour
cannot-open-the-file-dialog-error = Cannot open the file dialog: { $error }
choose-a-language = Choose a language…
choose-with-the-system-file-dialog = Choose with the system file dialog
clear = Clear
clear-the-search = Clear the search
click-to-edit = Click to edit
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
fixed-key-action = Fixed: { $key } - { $action }
forward = Forward
forward-alt-right = Forward (Alt+Right)
id-downloaded = { $id } (downloaded)
id-missing = { $id } (missing)
ignore = Ignore
install-plugin = Install plugin…
install-plugin-2 = Install plugin
jump-to-heading = Jump to { $heading }
label-applies-after-restart = { $label } (applies after restart)
low-contrast-ratio-1 = low contrast ({ $ratio }:1)
move-name-down = Move { $name } down
move-name-up = Move { $name } up
ms-ms-to-load = {" "}({ $ms } ms to load)
n-matching-shortcuts-in-keyboard =
    { $n ->
        [one] { $n } matching shortcut in Keyboard
       *[other] { $n } matching shortcuts in Keyboard
    }
no-dictionary-found-in-these-folders = No dictionary found in these folders.
no-matching-command = No matching command
no-matching-option = No matching option
no-native-file-dialog-available-drop = No native file dialog available; drop plugin.toml or .wasm onto the window
no-plugins-in-path = No plugins in { $path }
no-words-added-yet = No words added yet.
none-2 = none
none-in-the-snippets-folder = none in the snippets folder
not-approved = not approved
not-in-this-workspace = not in this workspace
not-usable-error = {" "}(not usable: { $error })
open-file-2 = Open file
open-folder = Open folder
open-plugins-folder = Open plugins folder
open-the-folder-with-your-snippet = Open the folder with your snippet files in the file manager
open-the-folder-with-your-theme = Open the folder with your theme files in the file manager
pasting-into-note-saves-path = Pasting into { $note } saves { $path }
plugin-plugin-toml-wasm = Plugin (plugin.toml, *.wasm)
press-a-key-combination-to-list = Press a key combination to list the commands bound to it
press-a-shortcut-esc-cancels = Press a shortcut (Esc cancels)
press-keys-esc-cancels = Press keys (Esc cancels)
professional-mode-is-on-appearance-settings = Professional mode is on: appearance settings apply when you turn it off
read = read
read-notes = read notes
read-the-theme-and-snippet-files = Read the theme and snippet files again
reading-the-word-list = Reading the word list...
record = Record
record-a-shortcut-for-command = Record a shortcut for { $command }
remove-item = Remove { $item }
remove-shortcut-from-command = Remove { $shortcut } from { $command }
removing-id = Removing { $id }…
reset = Reset
reset-all = Reset all
reset-all-shortcuts = Reset all shortcuts
reset-command-to-its-default = Reset { $command } to its default
reset-every-option-and-shortcut-to = Reset every option and shortcut to its default
search-all-settings = Search all settings
search-settings = Search settings
searching-the-folders = Searching the folders...
settings-2 = Settings
shortcut = Shortcut
slow-ms-ms-per-call = slow: { $ms } ms per call
theme-colour = { $theme } colour
themes = Themes
turn-plugins-on-to-load-them = Turn Plugins on to load them.
turn-spell-check-on-to-download = Turn Spell check on to download dictionaries.
turn-spell-check-on-to-edit = Turn Spell check on to edit the word list.
turn-spell-check-on-to-see = Turn Spell check on to see the dictionaries.
unbound = unbound
use-a-colour-picked-for-you = Use a colour picked for you
wants-permissions = wants: { $permissions }
with-forms-the-word-a-slash = With forms: the word, a slash and the endings, e.g. zeilenbasiert/e,es,en,er,em
write = write
write-notes = write notes

## crates/ui-egui/src/sidebar/calendar.rs

add-a-folder-to-the-workspace-2 = Add a folder to the workspace to use daily notes.
april = April
august = August
calendar-is-off-settings-modules-2 = Calendar is off (Settings, Modules).
december = December
february = February
fr = Fr
has-a-note = , has a note
january = January
july = July
june = June
march = March
may = May
mo = Mo
next-month-page-down = Next month (Page Down)
november = November
october = October
previous-month-page-up = Previous month (Page Up)
sa = Sa
september = September
su = Su
th = Th
today = Today
tu = Tu
we = We

## crates/ui-egui/src/sidebar/files.rs

ascending = Ascending
can-t-read-folder-error = Can't read folder: { $error }
collapse-all = Collapse all
copy-as-file = Copy as file
could-not-drag-name-out-error = Could not drag { $name } out: { $error }
created-asc = Created, asc.
created-date = Created: { $date }
created-desc = Created, desc.
date-created = Date created
date-modified = Date modified
descending = Descending
dragging-out-of-the-window-is = Dragging out of the window is not supported here: use Copy as file in the item's menu and paste in the file manager
empty = (empty)
exclude-folder = Exclude folder
hide-folder = Hide folder
indexing-n-notes-2 =
    { $n ->
        [one] Indexing… { $n } note
       *[other] Indexing… { $n } notes
    }
left-out-of-the-tree-the = Left out of the tree, the index, links and search
modified-asc = Modified, asc.
modified-date = Modified: { $date }
modified-desc = Modified, desc.
name-asc = Name, asc.
name-desc = Name, desc.
no-folders-in-this-workspace-yet = No folders in this workspace yet.
not-shown-in-the-tree-or-2 = Not shown in the tree or quick open; links into it still work
order = Order
remove-folder-from-workspace = Remove folder from workspace
rename-2 = Rename...
reveal-active-note = Reveal active note
share-2 = Share...
show-only-this-folder = Show only this folder
show-the-whole-tree-esc = Show the whole tree (Esc)
sort = Sort
sort-by = Sort by
sort-order = Sort: { $order }

## crates/ui-egui/src/sidebar/git.rs

a-copy-is-kept-first-in = A copy is kept first in { $folder } (Undo is offered afterwards).
add-a-folder-to-the-workspace-3 = Add a folder to the workspace to use Git.
ahead-of-behind-its-upstream = Ahead of / behind its upstream
ahead-of-behind-upstream = Ahead of / behind { $upstream }
amend-last-commit = Amend last commit
another-git-operation-is-running = Another Git operation is running
branches-2 = Branches...
changes = Changes
commit-message = Commit message
commit-message-ctrl-enter-to-commit = Commit message (Ctrl+Enter to commit)
commit-n = Commit ({ $n })
commit-the-staged-files-ctrl-enter = Commit the staged files (Ctrl+Enter in the message box)
delete-the-untracked-file-name = Delete the untracked file { $name }?
delete-this-untracked-file-a-copy = Delete this untracked file (a copy is kept)
discard-changes = Discard changes
discard-name = Discard { $name }
discard-the-changes-a-copy-is = Discard the changes (a copy is kept)
discard-the-changes-in-name-the = Discard the changes in { $name }? The file goes back to its last staged or committed version.
enter-a-message = Enter a message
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
not-staged = not staged
nothing-is-staged = Nothing is staged
nothing-left-to-stage = Nothing left to stage
pull-from-upstream = Pull from { $upstream }
push-to-upstream = Push to { $upstream }
remotes-2 = Remotes...
replace-the-last-commit-its-message = Replace the last commit: its message is loaded into the box, staged files join it (git commit --amend)
repository-name = Repository { $name }
run-git-command-in-a-terminal = Run `git { $command }` in a terminal.
save-apply-pop-or-drop-stashes = Save, apply, pop or drop stashes (git stash)
scanning-for-repositories = Scanning for repositories...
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
copies-the-added-lines = Copies the added lines
created-name = Created { $name }
created-renamed-and-deleted-files = Created, renamed and deleted files
file-changes = File changes
from-line-line = From line { $line }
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
open-2 = Open
rebuilding-this-step = Rebuilding this step…
redo-up-to-here = Redo up to here
rename-back = Rename back
renamed-from-to-to = Renamed { $from } to { $to }
replaces-the-note-with-its-text = Replaces the note with its text right after this step, as one new edit
restore-from-trash = Restore from trash
restore-this-version = Restore this version
restored-name = Restored { $name }
restoring-from-the-trash = Restoring from the trash…
this-note-s-undo-steps-are = This note's undo steps are kept by the collaboration session.
timeline = Timeline
undo-steps-of-the-open-note = Undo steps of the open note
undo-this-step = Undo this step
undone = Undone:{" "}
working-out-which-steps-to-undo = Working out which steps to undo…

## crates/ui-egui/src/sidebar/links.rs

no-note-with-this-name-in = No note with this name in the workspace

## crates/ui-egui/src/sidebar/mod.rs

changes-commit-push-and-pull = Changes, commit, push and pull
find-a-typst-symbol = Find a Typst symbol
graph = Graph
headings-of-the-open-note = Headings of the open note
links-and-backlinks-of-the-open = Links and backlinks of the open note
live-collaboration = Live collaboration
month-grid-and-daily-notes = Month grid and daily notes
more-views = More views
notes-and-their-links-coloured-by = Notes and their links, coloured by tag
outline = Outline
panels-of-your-plugins = Panels of your plugins
search = Search
search-the-workspace = Search the workspace
share-notes-live-join-shares-follow = Share notes live, join shares, follow people
symbols = Symbols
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

## crates/ui-egui/src/skeleton.rs

loading-image = Loading image

## crates/ui-egui/src/statusbar.rs

add-folder-2 = Add folder...
changed-on-disk = Changed on disk
click-scroll-or-press-esc-to = Click, scroll or press Esc to stop following
click-to-switch-branch = Click to switch branch
close-notification = Close notification
close-the-tab = Close the tab
customisation-is-hidden-click-to-turn = Customisation is hidden. Click to turn off
deleted-on-disk = Deleted on disk
detached-head = {" "}(detached HEAD)
dismiss-error = Dismiss error
editing-with-you-names = Editing with you: { $names }
following-name = Following { $name }
git-branch-branch-note-repo-repo = Git branch: { $branch }{ $note }{"\u000A"}Repo: { $repo }{"\u000A"}Status: { $status }
git-unavailable = Git unavailable
keep = Keep
keep-mine = Keep mine
keep-my-version-and-ignore-the = Keep my version and ignore the change on disk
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
no-commits-yet = {" "}(no commits yet)
reload-the-file-from-disk-and = Reload the file from disk and discard my changes
save-again = Save again
save-failed-retry = Save failed – retry
scan-the-workspace-and-register-the = Scan the workspace and register the folders again
switch-git-branch = Switch Git branch
system-git-executable-was-not-found = System git executable was not found; install git to see branch and file status
this-file-changed-on-disk = This file changed on disk
this-file-was-deleted-on-disk = This file was deleted on disk
try-saving-again = Try saving again
upstream-upstream-sync = Upstream: { $upstream } ({ $sync })
working-tree-clean = working tree clean
workspace-name-switch-or-manage-workspaces = Workspace "{ $name }": switch or manage workspaces
write-the-file-again-from-my = Write the file again from my version

## crates/ui-egui/src/tab_ui.rs

browser = Browser
browser-tab = Browser tab
browser-tab-click-to-show-it = Browser tab: click to show it
browser-tabs-are-not-in-this = Browser tabs are not in this build
can-t-open-name = Can't open { $name }
can-t-open-this-file-click = Can't open this file: click for details
click-to-open = Click to open
click-to-view = Click to view
close-all = Close all
close-others = Close others
editor-and-preview-side-by-side = Editor and preview side by side
editor-only = Editor only
editor-with-the-markdown-rendered-outside = Editor with the Markdown rendered outside the caret line
empty-note-start-typing = Empty note (start typing)
galaxy = Galaxy
galaxy-graph-2 = Galaxy graph
galaxy-graph-click-to-show-it = Galaxy graph: click to show it
hide-button = Hide button
left-half = Left half
mode = Mode
new-note-2 = New note...
new-tab-click-to-use-it = New tab: click to use it
open-in-system-browser = Open in system browser
open-tabs = Open tabs
plugins-are-not-in-this-build = Plugins are not in this build
preview-only = Preview only
recent-notes = Recent notes
right-half = Right half
split-divider = Split divider
start-typing-to-begin-an-untitled = Start typing to begin an untitled note.
sync = Sync
sync-scrolling = Sync scrolling
this-workspace-has-no-folders-yet = This workspace has no folders yet
view-mode = View mode

## crates/ui-egui/src/terminal.rs

could-not-start-the-shell = Could not start the shell
or-press-enter = or press Enter
restart = Restart
settings-general-terminal-shell-picks-another = Settings > General > Terminal shell picks another program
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

all = All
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

## crates/ui-egui/src/typst_ui/preview.rs

all-or-e-g-2-5 = all, or e.g. 2-5
an-export-of-this-note-is = An export of this note is still running
cannot-open-the-save-dialog = Cannot open the save dialog
compile-failed-n-errors =
    { $n ->
        [one] compile failed: { $n } error
       *[other] compile failed: { $n } errors
    }
compiling = compiling...
copy-message = Copy message
export-2 = Export
export-cancelled-the-note-was-closed = Export cancelled: the note was closed
export-failed-error = Export failed: { $error }
export-stopped-the-note-has-compile = Export stopped: the note has compile errors (see the preview)
export-works-on-typst-and-markdown = Export works on Typst and Markdown notes
exported-path = Exported: { $path }
fit-the-width-of-the-pane = Fit the width of the pane
markdown-from-the-html-export-equations = Markdown from the HTML export; equations as SVG files next to it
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
n-warnings =
    { $n ->
        [one] { $n } warning
       *[other] { $n } warnings
    }
no-source-location-at-that-position = No source location at that position
none-3 = None
one-file-with-all-pages = One file with all pages
one-image-per-page-name-1 = One image per page (name-1.png, name-2.png, ...)
page-range = Page range
pages-a-number-or-a-range = Pages: a number or a range like 2-5
plain-text = Plain text
png-images = PNG images
resolution-ppi = Resolution (ppi)
showing-last-good-pages = {" "}(showing last good pages)
standard = Standard
the-compiled-document-as-pdf = The compiled document as PDF
the-document-s-text-in-reading = The document's text in reading order
the-index-is-busy-export-again = The index is busy: export again in a moment
typst-error-error = Typst error: { $error }
typst-s-html-export-compiled-again = Typst's HTML export (compiled again for HTML)
vector-pages-one-file-per-page = Vector pages, one file per page unless merged

## crates/ui-egui/src/typst_ui/symbols.rs

candidates-appear-when-the-recognizer-is = Candidates appear when the recognizer is ready.
char = Char
clear-the-drawing = Clear the drawing
draw-a-symbol-here = Draw a symbol here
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
open-link-in-new-browser-tab = Open link in new browser tab
open-link-in-system-browser = Open link in system browser
open-page-in-system-browser = Open page in system browser
recent-2 = Recent
reopen-window = Reopen window
show-the-browser-window = Show the browser window
show-window = Show window
starting-browser = Starting browser...
the-browser-is-iron-sheets-itself = The browser is iron-sheets itself started with --webview-helper (IRON_SHEETS_WEBVIEW names another helper program). It needs WebKitGTK 4.1 on Linux and the WebView2 runtime on Windows.
the-page-is-shown-in-a = The page is shown in a separate browser window.
type-a-web-address-and-press = Type a web address and press Enter. The page opens in a separate window.
web-address = Web address
web-page = Web page

## crates/ui-egui/src/webtab_win.rs

browser-error = Browser: { $error }
it-needs-the-webview2-runtime-part = It needs the WebView2 runtime (part of Windows 11 and of Edge).
the-browser-could-not-start = The browser could not start
this-page-shows-in-the-main = This page shows in the main window
type-a-web-address-and-press-2 = Type a web address and press Enter.
