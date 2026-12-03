//! Command-line tool for Open Bible Software.

mod import;
mod inspect;
mod layout;
mod search;
mod shape;

use std::process::ExitCode;

use obs_engine::{JobMode, Session};
use serde_json::Value;

const USAGE: &str = "usage: obs-cli <command> [args]

commands:
  run <command-id> [name=value ...|'{json}']   run an engine command, print JSON
  import <file.usfm|dir>... -o <out.obr> [--id ID] [--title T] [--abbrev A] [--lang L] [--rtl]
                                                import USFM to a resource file, print the Import report
  import <sword-dir|mods.d/NAME.conf> -o <out.obr> [--module NAME] [--id ID] ...
                                                import a SWORD module (Bible, Commentary, Lexicon, Dictionary)
  inspect <file.obr> [--unit ID] [--verse REF]  show a resource file's contents
  layout <file.obr> --unit ID [--width PX]       lay a unit out, report lines and timing
  index <file.obr>... [--out DIR]               build Search index caches (default: the app's cache folder)
  search <file.obr> [query] [--repeat N]        time a query on a Search index; no query runs the
                                                whole-Bible timing set (words/Strong's <= 100 ms, phrases <= 250 ms)
  shape [--size PX] [--svg OUT] [--smcp] <text>... shape text with the bundled fonts
  write-sample <file.obr>                       write a tiny sample Bible (for trying inspect)
  commands                                     list engine commands
  version                                      print the version
  help                                         show this message

examples:
  obs-cli run reference.parse text='jn 3:16-18; rom 5:8'
  obs-cli run text.transliterate text=ἀγάπη
  obs-cli search ~/.local/share/OpenBible/library/kjv-strongs.obr '\"in the beginning\"'";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut session = Session::new(JobMode::default_for_host());
    match args.first().map(String::as_str) {
        None | Some("help" | "-h" | "--help") => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some("version" | "-V" | "--version") => {
            println!("obs-cli {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("commands") => {
            for c in session.commands().iter() {
                let params: Vec<String> = c
                    .params
                    .iter()
                    .map(|p| {
                        let opt = if p.required { "" } else { "?" };
                        format!("{}{opt}:{}", p.name, p.kind.name())
                    })
                    .collect();
                println!("{:<22} {:<32} {}", c.id, c.label, params.join(" "));
            }
            ExitCode::SUCCESS
        }
        Some("run") => run(&mut session, &args[1..]),
        Some("import") => import::import(&args[1..]),
        Some("inspect") => inspect::inspect(&args[1..]),
        Some("layout") => layout::layout_cmd(&args[1..]),
        Some("index") => search::index(&args[1..]),
        Some("search") => search::search(&args[1..]),
        Some("shape") => shape::shape(&args[1..]),
        Some("write-sample") => inspect::write_sample(&args[1..]),
        Some(other) => {
            eprintln!("obs-cli: unknown command `{other}`\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn run(session: &mut Session, args: &[String]) -> ExitCode {
    let Some(id) = args.first() else {
        eprintln!("obs-cli run: missing command id (see `obs-cli commands`)");
        return ExitCode::from(2);
    };
    let Some(spec) = session.commands().get(id).copied() else {
        eprintln!("obs-cli: unknown command `{id}` (see `obs-cli commands`)");
        return ExitCode::from(2);
    };
    let rest = &args[1..];
    let params = if let [json] = rest
        && json.trim_start().starts_with('{')
    {
        match serde_json::from_str::<Value>(json) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("obs-cli: parameters are not valid JSON: {e}");
                return ExitCode::from(2);
            }
        }
    } else {
        let mut pairs = Vec::new();
        for a in rest {
            let Some((name, value)) = a.split_once('=') else {
                eprintln!("obs-cli: expected name=value, got `{a}`");
                return ExitCode::from(2);
            };
            pairs.push((name, value));
        }
        match spec.params_from_pairs(&pairs) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("obs-cli: {e}");
                return ExitCode::from(2);
            }
        }
    };
    match session.run(id, &params) {
        Ok(out) => {
            // Keys sorted in every build, as the egui build writes them (#424).
            match serde_json::to_string_pretty(&obs_model::canonical_json(&out)) {
                Ok(text) => println!("{text}"),
                Err(e) => println!("{out} ({e})"),
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("obs-cli: {e}");
            ExitCode::FAILURE
        }
    }
}
