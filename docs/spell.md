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

## Personal word list

"Add to dictionary" in the editor's right-click menu writes the word to `spell-words.txt` in the settings folder
(Linux: `~/.config/iron-sheets/spell-words.txt`), one word per line, UTF-8. These words are right in every language; a
lowercase entry also accepts the capitalised word. Settings > "Personal word list" shows the path, lists the words
(× removes one) and has a field to add words; "Open file" opens it in your editor and "Reveal in file manager" shows
the folder. After editing the file by hand, change any spell setting or restart to reload it.
