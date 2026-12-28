# Spell check: dictionaries and the personal word list

Spell check (cargo feature `spell`, Settings > Extensions > Spell check) uses Hunspell dictionaries. Nothing is bundled:
you download a language in Settings or put the files into a folder yourself.

## A dictionary is a pair of files

| file | content |
|-|-|
| `<id>.dic` | the word list; its first line is the number of words |
| `<id>.aff` | the affix rules (endings, compounds, suggestions) |

Both files have the same base name, and that name is the language id shown in Settings, for example `en_US.dic` +
`en_US.aff` = `en_US`. A `.dic` without its `.aff` next to it is ignored. Variants are just other base names in the same
folder (`de_DE`, `de_AT`, `de_CH`); there is no subfolder per language. Each language can be switched off in Settings
("Spell check languages"); a word is right if any switched-on language accepts it.

Encodings: UTF-8, ISO8859-1 and ISO8859-15, chosen by the `SET` line in the `.aff`. Without a `SET` line a file is
read as UTF-8 if it is valid UTF-8, else as ISO8859-1. A leading BOM is ignored. A dictionary in another encoding is
switched off with a notice; the other languages keep working.

## Folders, in search order

1. **The dictionaries folder of the settings folder**, always searched first. Downloads go here.
   - Linux: `~/.config/iron-sheets/hunspell`
   - Windows: `%APPDATA%\iron-sheets\config\hunspell`
   - With `IRON_SHEETS_HOME` set: `$IRON_SHEETS_HOME/config/hunspell`
2. **"Dictionary folders"** in Settings, top to bottom. `~` is your home folder. Defaults:
   - Linux: `~/.config/hunspell`, `/usr/share/hunspell`, `/usr/share/myspell` (where distribution packages such as
     `hunspell-en_us` or `hunspell-de` install them)
   - Windows: none

When the same id is in several folders, the first one wins.

## Adding a language

- **Download**: Settings > Extensions > Spell check > "Download dictionaries", pick a language. The `.aff` and `.dic`
  come from the [LibreOffice dictionaries](https://github.com/LibreOffice/dictionaries) repository at a fixed tag and
  are saved as `<id>.aff` + `<id>.dic` in the dictionaries folder above. A failed download says why and offers Retry.
  Downloaded languages are listed with "Remove", which deletes both files. Needs the `spell-download` feature (on by
  default).
- **By hand**: copy a `.dic` + `.aff` pair (from LibreOffice or Firefox extensions, unpack the `.oxt`/`.xpi`, a zip,
  or from your distribution) into one of the folders above, or add its folder to "Dictionary folders". Rename both
  files to the id you want to see. Settings picks it up when a spell setting changes or at the next start.

## Quotations

Quoted text is not checked by default: words between double quotes (`"…"`, `“…”`, `„…“`; a quote character inside a
code span does not count) and every line of a `> [!quote]` / `> [!cite]` callout get no underline. Settings >
Extensions > Spell check > "Check spelling inside quotation marks" and "Check spelling in quote callouts" (both off by
default) check them too. The type word of any callout (`[!NOTE]`, `[!quote]-`) is never underlined. Quotes are paired
within one line; a line belongs to a quote callout when the nearest callout header above it at its `>` depth (or an
enclosing one) is `[!quote]` or `[!cite]`, looked up at most 64 lines above. Editing a callout header, or splitting or
joining quote lines, rechecks the quote lines below it.

## Hyphenated words

A word with hyphens (`Adress-Daten`, `well-known`) is right when the dictionary accepts it as a whole, or the parts
joined without the hyphens (`Adressdaten`; only when every part after a hyphen starts with a capital letter, so
`Telefon-nummer` is still wrong), or each part on its own. A part counts as right on its own also in its
hyphen form, which German dictionaries list for compound first parts that are no words alone (`Adress-`, as in
"Adress- und Telefondaten"). Only the wrong parts are underlined. Suggestions are checked the same way, so a
suggestion you pick is not underlined again.

## Personal word list

"Add to dictionary" in the editor's right-click menu writes the word to `spell-words.txt` in the settings folder
(Linux: `~/.config/iron-sheets/spell-words.txt`), one entry per line, UTF-8. These words are right in every language; a
lowercase entry also accepts the capitalised word.

A word with its inflected forms is one entry: the word, a slash and the endings, separated by commas:

```text
zeilenbasiert/e,es,en,er,em
Gitarre/n
```

The first line accepts zeilenbasiert, zeilenbasierte, zeilenbasiertes, zeilenbasierten, zeilenbasierter and
zeilenbasiertem, and because the entry is lowercase also the capitalised forms (Zeilenbasierte at the start of a
sentence). The second accepts only Gitarre and Gitarren: an entry that starts with a capital letter matches only that
spelling. Type an entry like this
into the add field in Settings or into the file. An entry without a slash is just that word, as before. Settings > "Personal word list" shows the path, lists the words
(× removes one) and has a field to add words; "Open file" opens it in your editor and "Reveal in file manager" shows
the folder. A file edited by hand is read again at the next check.

"Add to workspace dictionary" writes the word to a list of the open workspace instead (`workspaces/<name>.words.txt` in the
settings folder, same format): it counts only there, in addition to the personal list, and moves and goes with the
workspace. Settings > "Personal word list" shows and edits that list while "Changes apply to" is set to This workspace.
