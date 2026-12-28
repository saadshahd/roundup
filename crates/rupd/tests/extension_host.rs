#![allow(
    clippy::duplicate_mod,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "support/attested.rs"]
mod attested;

mod ep12_extension_mode_node;
mod ep14_service_supervision;
mod ep19_ask_to_extension;
mod ep1_attested;
mod ep23_extension_store;
mod ep30_board_panel;
mod ep33_drop_action;
mod ep38_no_process_outlives_daemon;
mod ep40_header_and_list;
mod ep46_off_control;
mod ep5_capability_approval;
mod ep8_panel_host;
mod ext_fixtures;
mod hu142_daemon_hears_again;
mod hu150_extension_groups;
mod hu151_group_names;
mod hu154_path_facts_fold;
mod hu202_panel_controls;
mod hu29_hum_bundled;
mod hu91_hum_restart;
mod hu9_extension_settings;
mod jr22_bundled_jira;
mod jr29_a_throwing_read_is_not_a_process_exit;
mod jr30_extension_reaches_agents;
mod jr32_bundled_extension_restarts;
mod unk2_restart_keeps_extension_answer;
