//! The one program: `herdr-cooker` and its subcommands. Argument routing only: everything lives in the library.
fn main() {
    sw::brand::mirror_old_env(); // an older version's HERDR_BOARD_* variables read as HERDR_COOKER_* (brand.rs)
    sw::temp::leave_task_env(); // a command a task's agent ran is the board's, not that task's (temp.rs)
    sw::board::run::term::take_kept(); // a board that reloaded kept its screen: said once, before any thread (run/term.rs)
    std::process::exit(sw::cli::main(std::env::args().skip(1).collect()));
}
