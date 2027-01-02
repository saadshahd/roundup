#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "support/child_run.rs"]
mod child_run;
#[path = "support/door_terminal.rs"]
mod door_terminal;
#[path = "support/door_terminals.rs"]
mod door_terminals;
#[path = "support/idle.rs"]
mod idle;
#[path = "support/left.rs"]
mod left;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;
mod saved_work;
#[path = "support/user_steer.rs"]
mod user_steer;

mod af17_stopping_signal;
mod af8717_agent_folders;
mod ai13571_agent_id_as_integer;
mod ax11208a_urgent_message;
mod ax11208c_stop_an_ended_agent;
mod ax11208d_prompt_to_a_long_turn;
mod ax11230b_continuation_todos;
mod ax11270a_urgent_restart;
mod ax11771a_door_interrupt_line;
mod cc10_no_handover;
mod cc2_builder_to_opus;
mod cc7_child_has_enter_worktree;
mod cn1_cn2_continues_start;
mod cne1_cne2_end_note_continuation;
mod con6_continue_on;
mod con8_live_pickup;
mod daemon_log;
mod door_actions;
mod door_writes;
mod drl11082_lost_children;
mod eo1b_unread_answer;
mod eo2c_resend_after_restart;
mod fp11764a_prompt_fanout;
mod ga11166_gone_agent_calls;
mod ga11166d_stop_no_op_log;
mod ga11485a_ended_run_signal;
mod h11153_handoff;
mod h7200_handoff;
mod ho10_unread_after_cut;
mod ho2_successor_handoff;
mod ho34_questions;
mod ia8643c_hot_methods;
mod ih11660b_set_aside_note;
mod na11545b_unreceipted_resend;
mod na11639a_prompt_after_restart;
mod na11693_prompt_after_respawn;
mod oap1_one_ask_one_pull;
mod order_base_changes;
mod order_steering;
mod pk15_pick_doors;
mod pq11081_prompt_under_load;
mod pu11_brief;
mod pu13_door_switch;
mod pu1_note;
mod pu2_pickup;
mod pu3_call_it_a_day;
mod pu4_pickup;
mod pu9_note_guard;
mod r8883_refused_orders;
mod rah_replacement_handoff;
mod rc9601_removal_retry;
mod rm9814_rail_move;
mod srr4_job_resume_inbox;
mod srr_replacement;
mod sw10496a_rolled_back_spawn_digest;
mod sw11629c_unreported_job;
mod ts19_prompt_queued;
mod ts20_prompt_after_resume;
mod ts21_prompt_after_resume_saw_turn_start;
mod ts24_prompt_status;
mod u7951a_restart_bounds_first_prompt;
