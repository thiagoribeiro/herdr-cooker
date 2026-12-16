//! The life of a task: its ending, fallback, finish, flow, gate, install, journal and lifecycle: one `mod` line for each of its test files.
macro_rules! tasks {
    () => {
        mod context_baseline;
        mod endings;
        mod fallback;
        mod fallback_more;
        mod fallback_rest;
        mod fallback_settings;
        mod fast;
        mod finish_commit;
        mod finish_missed;
        mod first_run;
        mod flow;
        mod flow_more;
        mod flow_rest;
        mod flow_sidebar_ids;
        mod flow_sidebar_tree;
        mod gate;
        mod gate_more;
        mod gate_rest;
        mod gate_rounds;
        mod guard;
        mod guard_rest;
        mod helpers;
        mod herdr_keys;
        mod home_folder;
        mod home_folder_more;
        mod housekeeping_once;
        mod install;
        mod journal;
        mod journal_context;
        mod journal_events;
        mod journal_timeline;
        mod journey;
        mod keeper_update;
        mod keys_list;
        mod lifecycle;
        mod lifecycle_more;
        mod lifecycle_popups;
        mod live_summary;
        mod procid;
    };
}
