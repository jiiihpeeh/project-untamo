use std::env;
use std::fs;
use std::process::ExitCode;

use tola_minify::{JavaScriptKind, minify_javascript};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: untamo-js-minifier <input.js> <output.js>");
        return ExitCode::from(2);
    }
    let source = match fs::read_to_string(&args[1]) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("failed to read {}: {error}", args[1]);
            return ExitCode::from(1);
        }
    };
    let minified = match minify_javascript(&source, JavaScriptKind::Module) {
        Ok(minified) => minified,
        Err(error) => {
            eprintln!("JavaScript minification failed: {error}");
            return ExitCode::from(1);
        }
    };
    if let Err(error) = fs::write(&args[2], minified) {
        eprintln!("failed to write {}: {error}", args[2]);
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minifies_module_glue_with_default_export_alias() {
        let source = "export class A { f() { return 1; } }\nfunction initSync() {}\nasync function __wbg_init() {}\nexport { initSync, __wbg_init as default };\n";
        let output = minify_javascript(source, JavaScriptKind::Module).expect("minify");
        assert!(output.len() < source.len());
        assert!(output.contains("export"));
        assert!(output.contains("as default"));
    }
}
