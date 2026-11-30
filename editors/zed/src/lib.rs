//! Starts the language server. The command is named as the server is in `extension.toml`: the one in
//! Zed's settings (`lsp.<name>.binary.path`, with optional `arguments`), or else the one on the
//! project's `PATH`.

use zed_extension_api::settings::LspSettings;
use zed_extension_api::{self as zed, LanguageServerId, Result};

struct Extension;

impl zed::Extension for Extension {
    fn new() -> Self {
        Extension
    }

    fn language_server_command(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<zed::Command> {
        let name = language_server_id.as_ref();
        let binary = LspSettings::for_worktree(name, worktree).ok().and_then(|settings| settings.binary);
        let command = match binary.as_ref().and_then(|b| b.path.clone()) {
            Some(path) => path,
            None => worktree.which(name).ok_or_else(|| {
                format!("`{name}` is not on PATH. Add it, or set `lsp.{name}.binary.path` in Zed's settings.")
            })?,
        };
        let args = binary.and_then(|b| b.arguments).unwrap_or_else(|| vec!["lsp".to_string()]);
        Ok(zed::Command { command, args, env: worktree.shell_env() })
    }
}

zed::register_extension!(Extension);
