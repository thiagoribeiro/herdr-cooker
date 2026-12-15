//! The agents, attempts, auto-merge, automations and the autopilot: one `mod` line for each of its test files.
macro_rules! agents {
    () => {
        mod after;
        mod after_far;
        mod after_more;
        mod after_queued;
        mod agent_access;
        mod agent_efforts;
        mod agent_helpers;
        mod agent_kinds;
        mod agent_kinds_flow;
        mod agent_models;
        mod agent_start_failed;
        mod agent_start_prompt;
        mod agent_versions;
        mod archive_repos;
        mod attempts;
        mod attempts_more;
        mod attempts_rest;
        mod attempts_settings;
        mod auto_merge;
        mod auto_merge_line;
        mod automations;
        mod automations_command;
        mod automations_condition;
        mod automations_far;
        mod automations_firing;
        mod automations_list;
        mod automations_open;
        mod automations_place;
        mod automations_rest;
        mod automations_triggers;
        mod autopilot;
        mod autopilot_board;
        mod autopilot_turn;
        mod autopilot_wake;
        mod decisions;
    };
}
