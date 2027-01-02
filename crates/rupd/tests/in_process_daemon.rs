#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod cdc_clear_done;
mod clear_door;
#[path = "support/fake_github.rs"]
mod fake_github;
#[path = "support/in_process.rs"]
mod in_process;

mod a32_removed;
mod a8473b_drain;
mod a8473j_context_write_locked;
mod a8535_removed_agent;
mod a8645g_context_carries_the_pin;
mod a8646b_drift_note;
mod act1_acts_agree;
mod ax11690a_text_field_names;
mod ay25_agy_stalled_note;
mod dcl5_facts;
mod dcr1_cut_off_jobs;
mod decision_removal;
mod hm8660b_hot_reads;
mod hm9403a_delete_against_writes;
mod ho1_reported_scope_pickup;
mod hu11a_ci_step;
mod hu12a_github_channel;
mod hu12b_ci_report_apply;
mod hu13_ci_send;
mod hu20b_ci_resume_dispatch;
mod hu31_hum_model_replay;
mod hu71_ci_runner_bundled_hum;
mod ic8900c_idle_spool;
mod ic8900d_phone_desk_and_ci_step;
mod ic8900e_timers;
mod ih11660d_never_returning_item;
mod je10771a_ended_unpushed;
mod m2219_mcp_setting;
mod m8_project;
mod mc73_ssh_hosts;
mod mc86_install;
mod oc11668b_waiting_callers_add_no_threads;
mod pa14_made_records;
mod pd12537_pad_restore;
mod pu3_no_note;
mod pv11667a_terminal_write_returns_while_runs_is_held;
mod rah2_report_keys;
mod rcl_report_caveat_length;
mod ax13312a_progress_order;
mod rdt_report_field_types;
mod rn10730_report_delivery;
mod rp_report_proof;
mod rr8703a_removed_agent_methods;
mod rs9995_report_and_socket;
mod rte1_restore;
mod rwe_rail_wait_fresh;
mod saved_work;
mod scl11901_stopped_job;
mod scl11916_comma_list;
mod scl12256_user_clear;
mod scl8673_clear_finished;
mod sp8684d_gone_agent_line;
mod sp8684j_old_socket_queue;
mod store_migrations;
mod tf8931e_binary_output;
mod ts7_compaction_in_turn;
mod u3787a_pad_restore;
mod u7191h_restart_hold_model;
mod unk2_restart_keeps_agent_values;
mod unk2_restart_keeps_phone_sessions;
mod workstream_measurement;

#[test]
fn l89_every_test_file_runs_in_a_program() {
    let programs = [
        include_str!("../Cargo.toml"),
        include_str!("child_agents.rs"),
        include_str!("extension_host.rs"),
        include_str!("in_process_daemon.rs"),
        include_str!("spawned_daemon.rs"),
    ]
    .concat();
    for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "rs") {
            let name = path.file_stem().unwrap().to_str().unwrap();
            assert!(
                programs.contains(&format!("\nmod {name};"))
                    || programs.contains(&format!("\nname = \"{name}\"\n")),
                "no program runs tests/{name}.rs: add `mod {name};` to one of tests/child_agents.rs, tests/extension_host.rs, tests/in_process_daemon.rs, tests/spawned_daemon.rs"
            );
        }
    }
}
