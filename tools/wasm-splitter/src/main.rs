use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

const MANIFEST_FILE: &str = "__wasm_split_manifest.json";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.len() != 6 {
        eprintln!(
            "usage: untamo-wasm-splitter <input.wasm> <output_dir> <main_out.wasm> <main_module.js> <loader.js>"
        );
        return ExitCode::from(2);
    }
    let input = match fs::read(&args[1]) {
        Ok(input) => input,
        Err(error) => {
            eprintln!("failed to read {}: {error}", args[1]);
            return ExitCode::from(1);
        }
    };
    let output_dir = Path::new(&args[2]);
    let manifest_path = output_dir.join(MANIFEST_FILE);

    let mut opts = wasm_split_cli_support::Options::new(&input);
    opts.output_dir = output_dir;
    opts.main_out_path = Path::new(&args[3]);
    opts.main_module = &args[4];
    opts.link_name = &args[5];
    opts.verbose = env::var_os("UNTAMO_WASM_SPLIT_VERBOSE").is_some();

    let split = match wasm_split_cli_support::transform(opts) {
        Ok(split) => split,
        Err(error) => {
            eprintln!("WASM splitting failed: {error:?}");
            return ExitCode::from(1);
        }
    };
    if let Err(error) = fs::create_dir_all(output_dir) {
        eprintln!("failed to create {}: {error}", output_dir.display());
        return ExitCode::from(1);
    }
    let manifest = match serde_json::to_string_pretty(&split.prefetch_map) {
        Ok(manifest) => manifest,
        Err(error) => {
            eprintln!("failed to serialize manifest: {error}");
            return ExitCode::from(1);
        }
    };
    if let Err(error) = fs::write(&manifest_path, manifest) {
        eprintln!("failed to write {}: {error}", manifest_path.display());
        return ExitCode::from(1);
    }
    println!(
        "Split WASM into main module and {} lazy chunk(s)",
        split.split_modules.len()
    );
    for module in split.split_modules {
        println!("  {}", module.display());
    }
    ExitCode::SUCCESS
}
