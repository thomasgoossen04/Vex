-- Neovim built-in LSP configuration for Vex (`vex lsp`)
vim.api.nvim_create_autocmd("FileType", {
  pattern = "vex",
  callback = function(args)
    local root = vim.fs.root(args.buf, { "vmm.toml", ".git" }) or vim.fn.getcwd()
    vim.lsp.start({
      name = "vex-lsp",
      cmd = { "vex", "lsp" },
      root_dir = root,
      on_attach = function(client, bufnr)
        -- Built-in completion (Neovim 0.11+) applies the `import ...;` edit of auto-import items.
        -- Completion plugins (nvim-cmp, blink.cmp) do that themselves, so stay out of their way.
        if vim.lsp.completion and not package.loaded["cmp"] and not package.loaded["blink.cmp"] then
          vim.lsp.completion.enable(true, client.id, bufnr, { autotrigger = true })
        end
      end,
    })
  end,
})
