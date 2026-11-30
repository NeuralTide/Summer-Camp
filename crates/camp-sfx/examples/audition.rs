//! Plays every cue in order, or the ones named on the command line, so the
//! set can be checked by ear:
//!
//! ```sh
//! cargo run -p camp-sfx --example audition            # all cues
//! cargo run -p camp-sfx --example audition tap wrong  # just these
//! ```

use std::time::Duration;

use camp_sfx::{Cue, PlayOutcome, Sfx};

fn main() {
    let sfx = Sfx::new();
    if !sfx.has_output() {
        eprintln!("no audio output device (or CAMP_SFX_DISABLE is set)");
        return;
    }
    let names: Vec<String> = std::env::args().skip(1).collect();
    let cues: Vec<Cue> = if names.is_empty() {
        Cue::ALL.to_vec()
    } else {
        names
            .iter()
            .filter_map(|name| {
                let cue = Cue::from_id(name);
                if cue.is_none() {
                    eprintln!("unknown cue {name:?}");
                }
                cue
            })
            .collect()
    };
    for cue in cues {
        let outcome = sfx.play(cue);
        println!("{:<16} {outcome:?}", cue.id());
        if outcome == PlayOutcome::Played {
            std::thread::sleep(Duration::from_millis(1800));
        }
    }
}
