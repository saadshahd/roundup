#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "common/served.rs"]
mod common;
#[path = "e2e/daemon.rs"]
#[allow(dead_code)]
mod daemon;
#[path = "common/doors.rs"]
mod doors;
mod evidence_support;
#[path = "common/launch_gate.rs"]
mod launch_gate;
#[path = "common/plugin_fixture.rs"]
mod plugin_fixture;
#[path = "e2e/removal.rs"]
mod removal;
#[path = "common/waiting.rs"]
mod waiting;

mod a34;
mod agy;
mod alert_levels;
mod cl;
mod codex;
mod d2_agent_status;
mod deliverables;
mod door_actions;
mod e12_model_boundary;
mod e2e;
mod e6_shim;
mod e8570_one_shots;
mod evidence;
mod i15;
mod instructions;
mod lc29;
mod lean_extras;
mod lk;
mod m12;
mod models;
mod naming;
mod o12;
mod opencode;
mod pad_rename;
mod pad_sources;
mod project_data;
mod project_start;
mod q11_plugins;
mod relaunch;
mod resume_work;
mod t15;
mod t27_refs;
mod u2694c_linked_content;
mod u4461;
mod u6248b_resume;
mod x17_scheme;
mod yolo_modes;
