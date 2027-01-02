#![allow(
    clippy::duplicate_mod,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "support/left.rs"]
mod left;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

mod a10171c_note_wakes_idle_owner;
mod a5335b_restart_resumes_no_finished_child;
mod a8473c_slow_start_ack;
mod a8473f_run_survives_daemon;
mod af15_removed_terminal;
mod af30_numeric_pad_name;
mod af35_pad_exists;
mod af38_agent_id_terminal_read;
mod af39_removed_agent_id_terminal_read;
mod amg10_ended_agent_processes;
mod amg12_earlier_run_processes;
mod amg3_memory_guard_note;
mod aw_waits;
mod b28_messages_failure;
mod b50_note_inbox;
mod b54_terminal_read_scope;
mod b56b_wake_deadline;
mod d1_attached;
mod dc12684c_caller_sites;
mod dcl2_workstream_state;
mod hu2_extension_call_at_start;
mod hw11669_hang_watchdog;
mod jr25_extension_network;
mod launch_choices;
mod mit_message_id_as_text;
mod pa42_pad_name_is_agent_name;
mod ps8_terminal_list;
mod ro3_overview_gate;
mod sa11346a_repeated_name;
mod srr10252b_stopped_reviewer_by_name;
mod st_start_settings;
mod swb11068b_retried_spawn;
mod sweep_rupd_harness;
mod t9432_kill_date;
mod ta11456_terminal_agent_id;
mod ti13135_terminal_id_as_integer;
mod tis_todo_id_as_text;
mod ts16_wake_on_starting;
mod u10290a_door_relays_child_prompt;
mod u11246_engines;
mod u7694a_png_limit_over_socket;
