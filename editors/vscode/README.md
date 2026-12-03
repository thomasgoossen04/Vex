# Vex Language for VS Code

Language support for the Vex programming language (`.vx`), powered directly by `vex lsp`.

## Features

- Syntax highlighting (`.vx`), including distinct styling for `///` doc comments and `@Attr` attributes
- Auto-indentation, bracket matching, and `///` doc-comment continuation on Enter
- Live diagnostics (errors, warnings including `W0003` unused doc comments, and greyed-out inactive `@if` branches)
- Hover types, signatures, and Markdown `///` documentation
- Context-aware completion (dot completion, enum variants, struct literals, module items, `@c_import` headers) with Markdown docs
- Signature help with doc comments
- Go-to-definition, find references, rename, document & workspace symbols
- Formatting (document, range, and on-type)
- `▶ Run main` and `▶ Run Test` CodeLenses

## Requirements

The `vex` compiler binary must be on your `PATH`, or configured via the `vex.lsp.path` setting.

## Building & Installing Locally

```bash
cd editors/vscode
npm install
npm run package
code --install-extension vex-lang-0.1.0.vsix
```

For development, open `editors/vscode` in VS Code and press **F5** to launch an Extension Development Host.
