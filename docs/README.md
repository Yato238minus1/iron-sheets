# Documentation

| Document | Contents |
|-|-|
| [guide.md](guide.md) | User guide: editing, Markdown, Typst, shortcuts, workspaces, collaboration, settings |
| [features.md](features.md) | Implementation details, feature capabilities, and performance benchmarks |
| [extensions.md](extensions.md) | Compile-time cargo features, runtime modules, and settings switches |
| [plugins.md](plugins.md) | Writing, building, and installing sandboxed WASM plugins |
| [plugin-api.md](plugin-api.md) | Full plugin ABI reference (`api = 1`, `api_minor = 1`) |
| [adr/plugins-extensible-api.md](adr/plugins-extensible-api.md) | Architecture record for the extensible plugin API |
| [optional-syntaxes.md](optional-syntaxes.md) | Adding extra syntect syntax definitions |
| [spell.md](spell.md) | Spell-checking dictionaries and configuration |
| [themes.md](themes.md) | Custom themes and colour tokens |
| [translating.md](translating.md) | Localization with Project Fluent (`crates/app-core/lang/`) |
| [release.md](release.md) | Release workflow, packaging, and in-app updater |

## Local issue and plan tracking (`scripts/open-work.py`)

When local `docs/issues/` or `docs/plans/` notes are present in a checkout, `scripts/open-work.py --check` validates their status headers:

- **Issues (`docs/issues/*.md`)**: one `Status:` line immediately after `Where:` — `open`, `deferred (<trigger>)`, `needs-user`, `needs-hardware`, or `contract`. Multi-item files may tag bullets with `- [open]`, `- [deferred: <trigger>]`, `- [needs-user]`, or `- [needs-hardware]`.
- **Plans (`docs/plans/*.md`)**: line 3 is `Status YYYY-MM-DD: done | partial | not started | closed` (optional short summary). Slice tables carry a `Status` column (`done`, `open`, `dropped`, `needs-user`, `needs-hardware`).

```sh
scripts/open-work.py            # list open issues and unfinished plans (when present)
scripts/open-work.py --count    # summary count per status
scripts/open-work.py --check    # validate status headers (run by CI)
```
