//! Rune UI preview and headless PNG snapshot runner.
//!
//! Headless snapshots:
//! ```sh
//! cargo run --example rune_preview --features rune-ui -- --snap target/rune-preview.png
//! cargo run --example rune_preview --features rune-ui -- --snap target/rune-preview-activity.png --scene activity
//! ```

fn main() {
    rune::run(lupit_phase_expander::rune_ui::app_spec());
}
