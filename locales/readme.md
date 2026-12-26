# Localization

`<language>.json`, a BCP-47 language tag ([list](https://partnerhub.warnermediagroup.com/metadata/languages)).
The app reads them from `./.d_merge/locales` (the settings can tell another directory): the file of the chosen language (by default that of the OS),
`ja-JP.json` then `ja.json`, else English. English is the doc comment of each `I18nKey` (`crates/gui/gui_shared/src/i18n.rs`).

## Rules

- Reuse a key first. One likely to be reused is named for no page from the start.
- Keys in alphabetical order (checked by a test).
- Names: `*_label`, `*_hover`, `*_hint`.
- `directory` (`dir` in labels), never `folder`.
- `behavior`, `actor` stay English.
- A long hover: a sentence or two, then `# Note` / `# Example` / ... with `- items` and `` `paths` `` (Markdown).
