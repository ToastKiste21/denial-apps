//! What the pages under Connections, and Battery, keep beside what
//! NetworkManager, dmail, BlueZ and UPower report, and what they read for as
//! long as they show.

use gpui::Context;

use super::Settings;
use super::data_use::DataUse;
use super::flow::Reading;
use super::hotspot::HotspotPage;
use crate::mobile;

#[derive(Default)]
pub(super) struct Links {
    pub hotspot: HotspotPage,
    /// How the modem's start went, where the phone says; read with each
    /// change of dmail's, and every two seconds while Mobile network shows.
    pub modem: Option<mobile::Start>,
    /// The mobile data used this month, and what to do about it.
    pub data_use: DataUse,
    /// What flows into or out of the battery, while its page shows.
    pub flow: Reading,
}

impl Settings {
    /// Starts what the shown page reads, and stops what another one read.
    pub(super) fn follow_links(&mut self, cx: &mut Context<Self>) {
        self.follow_hotspot(cx);
        self.follow_flow(cx);
        self.follow_data_use(cx);
    }
}
