//! parser-gen CLI: emit or `--check` the committed DOT generated tables.
use std::path::PathBuf;

fn usage() -> String {
    format!(
        "parser-gen [--grammar FILE] [--out FILE] [--check|--stdout]\n\
         defaults: grammar={} out={}",
        parser_gen::default_grammar_path().display(),
        parser_gen::default_out_path().display()
    )
}

fn run() -> Result<(), String> {
    let mut grammar = parser_gen::default_grammar_path();
    let mut out = parser_gen::default_out_path();
    let mut check = false;
    let mut stdout = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--grammar" | "-g" => {
                grammar = PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--grammar requires a path".to_string())?,
                );
            }
            "--out" | "-o" => {
                out = PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--out requires a path".to_string())?,
                );
            }
            "--check" => check = true,
            "--stdout" => stdout = true,
            "--help" | "-h" => {
                println!("{}", usage());
                return Ok(());
            }
            other => return Err(format!("unknown argument '{other}'\n{}", usage())),
        }
    }
    if check && stdout {
        return Err("--check and --stdout are mutually exclusive".to_string());
    }
    if check {
        parser_gen::check(&grammar, &out)?;
        println!("parser-gen: {} is up to date", out.display());
        return Ok(());
    }
    let generated = parser_gen::generate_file(&grammar)?;
    if stdout {
        print!("{generated}");
        return Ok(());
    }
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    std::fs::write(&out, generated).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
    println!("parser-gen: wrote {}", out.display());
    Ok(())
}

fn main() {
    if let Err(err) = run() {
        eprintln!("parser-gen: {err}");
        std::process::exit(1);
    }
}
