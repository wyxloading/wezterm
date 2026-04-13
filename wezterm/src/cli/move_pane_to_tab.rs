use clap::Parser;
use mux::pane::PaneId;
use mux::tab::TabId;
use wezterm_client::client::Client;

#[derive(Debug, Parser, Clone)]
pub struct MovePaneToTab {
    /// Specify the pane that should be moved.
    /// The default is to use the current pane based on the
    /// environment variable WEZTERM_PANE.
    #[arg(long)]
    pane_id: Option<PaneId>,

    /// Specify the target tab to move the pane into.
    #[arg(long)]
    target_tab_id: TabId,
}

impl MovePaneToTab {
    pub async fn run(&self, client: Client) -> anyhow::Result<()> {
        let pane_id = client.resolve_pane_id(self.pane_id).await?;

        let response = client
            .move_pane_to_tab(codec::MovePaneToTab {
                pane_id,
                target_tab_id: self.target_tab_id,
            })
            .await?;

        log::debug!("Moved pane {} to tab {}", pane_id, response.tab_id);
        Ok(())
    }
}