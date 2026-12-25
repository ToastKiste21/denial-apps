//! What the pages under Connections keep beside what NetworkManager, dmail
//! and BlueZ report, and what they read for as long as they show.

use gpui::Context;

use super::Settings;
use super::hotspot::HotspotPage;

#[derive(Default)]
pub(super) struct Links {
    pub hotspot: HotspotPage,
}

impl Settings {
    /// Starts what the shown page reads, and stops what another one read.
    pub(super) fn follow_links(&mut self, cx: &mut Context<Self>) {
        self.follow_hotspot(cx);
    }
}
